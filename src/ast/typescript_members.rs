use std::collections::BTreeSet;

use tree_sitter::Node;

use crate::ast::member_walk::MemberSyntaxSpec;
pub use crate::ast::member_walk::{line_of, node_text};
use crate::ast::typescript_expr::unwrap_ts_expr;
use crate::domain::code_graph::{AttributeChainSite, MethodDef, strip_generics};

const TS_MEMBER_SYNTAX: MemberSyntaxSpec = MemberSyntaxSpec {
    self_keyword: "this",
    member_kind: "member_expression",
    object_field: "object",
    property_field: "property",
    assign_kinds: &["assignment_expression", "augmented_assignment_expression"],
    mutators: &[
        "push", "pop", "shift", "unshift", "splice", "sort", "reverse", "set", "add", "delete",
        "clear", "fill",
    ],
};

pub fn record_ts_member_chain(node: Node<'_>, bytes: &[u8], out: &mut Vec<AttributeChainSite>) {
    TS_MEMBER_SYNTAX.record_member_chain(node, bytes, out);
}

pub fn extract_ts_heritage_bases(node: Node<'_>, bytes: &[u8]) -> Vec<String> {
    let mut bases = Vec::new();
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if matches!(child.kind(), "class_heritage" | "extends_type_clause") {
            collect_heritage_identifiers(child, bytes, &mut bases);
        }
    }
    bases
}

fn collect_heritage_identifiers(node: Node<'_>, bytes: &[u8], out: &mut Vec<String>) {
    if matches!(node.kind(), "type_identifier" | "identifier") {
        let parent_is_args = node.parent().is_some_and(|p| p.kind() == "type_arguments");
        if !parent_is_args {
            let clean = strip_generics(node_text(node, bytes)).trim();
            if !clean.is_empty() && !out.iter().any(|b| b == clean) {
                out.push(clean.to_string());
            }
        }
        return;
    }
    if node.kind() == "type_arguments" {
        return;
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect_heritage_identifiers(child, bytes, out);
    }
}

pub struct TsFieldInfo {
    pub name: String,
    pub is_readonly: bool,
    pub has_mutable_container: bool,
}

pub fn extract_ts_field(member: Node<'_>, bytes: &[u8]) -> Option<TsFieldInfo> {
    let name_node = member.child_by_field_name("name")?;
    let name = node_text(name_node, bytes).trim().to_string();
    if name.is_empty() {
        return None;
    }
    let mut cursor = member.walk();
    let is_readonly = member.children(&mut cursor).any(|c| c.kind() == "readonly");
    let has_mutable_val = member
        .child_by_field_name("value")
        .is_some_and(|v| is_ts_mutable_initializer(v, bytes));
    let has_mutable_ty = member
        .child_by_field_name("type")
        .is_some_and(|t| is_ts_mutable_collection_type(t, bytes));
    Some(TsFieldInfo {
        name,
        is_readonly,
        has_mutable_container: has_mutable_val || has_mutable_ty,
    })
}

fn is_ts_mutable_initializer(val_node: Node<'_>, bytes: &[u8]) -> bool {
    if val_node.kind() == "call_expression"
        && val_node
            .child_by_field_name("function")
            .is_some_and(|f| node_text(f, bytes).trim() == "Object.freeze")
    {
        return false;
    }
    if matches!(val_node.kind(), "as_expression" | "satisfies_expression")
        && node_text(val_node, bytes).trim_end().ends_with("as const")
    {
        return false;
    }
    let unwrapped = unwrap_ts_expr(val_node, bytes);
    if unwrapped.kind() == "array" {
        return true;
    }
    if unwrapped.kind() == "new_expression"
        && let Some(ctor) = unwrapped.child_by_field_name("constructor")
    {
        let name = strip_generics(node_text(ctor, bytes)).trim();
        return matches!(name, "Map" | "Set" | "WeakMap" | "WeakSet" | "Array");
    }
    false
}

fn is_ts_mutable_collection_type(type_ann: Node<'_>, bytes: &[u8]) -> bool {
    let raw = node_text(type_ann, bytes).trim_start_matches(':').trim();
    if raw.starts_with("readonly ") || raw.starts_with("Readonly<") {
        return false;
    }
    let root_ty = strip_generics(raw).trim();
    if matches!(
        root_ty,
        "Map" | "Set" | "WeakMap" | "WeakSet" | "Array" | "Record"
    ) {
        return true;
    }
    raw.ends_with("[]")
}

pub fn extract_ts_method(member: Node<'_>, bytes: &[u8]) -> Option<MethodDef> {
    let name_node = member.child_by_field_name("name")?;
    let name = node_text(name_node, bytes).trim().to_string();
    if name.is_empty() {
        return None;
    }
    let mods = scan_ts_method_modifiers(member);
    let (required_arity, has_varargs) = count_ts_params(member.child_by_field_name("parameters"));
    let body = member.child_by_field_name("body");
    let is_sig = matches!(
        member.kind(),
        "method_signature" | "abstract_method_signature"
    );
    let is_empty_stub = !is_sig && body.is_some_and(is_empty_statement_block);
    let is_refused = member.kind() == "abstract_method_signature"
        || body.is_some_and(|b| throws_not_implemented(b, bytes));

    let mut method = MethodDef {
        name,
        line: line_of(member),
        required_arity,
        has_varargs,
        has_override_marker: mods.has_override,
        is_staticmethod_or_classmethod: mods.is_static,
        is_property: mods.is_accessor,
        is_abstract_or_not_implemented: is_sig || is_refused,
        is_empty_stub,
        read_self_members: BTreeSet::new(),
        mutated_self_fields: BTreeSet::new(),
        called_self_methods: BTreeSet::new(),
    };
    if let Some(b) = body {
        TS_MEMBER_SYNTAX.walk_self_usage(b, bytes, &mut method);
    }
    Some(method)
}

struct TsMethodMods {
    has_override: bool,
    is_static: bool,
    is_accessor: bool,
}

fn scan_ts_method_modifiers(member: Node<'_>) -> TsMethodMods {
    let mut mods = TsMethodMods {
        has_override: false,
        is_static: false,
        is_accessor: false,
    };
    let mut cursor = member.walk();
    for child in member.children(&mut cursor) {
        match child.kind() {
            "override_modifier" | "override" => mods.has_override = true,
            "static" => mods.is_static = true,
            "get" | "set" => mods.is_accessor = true,
            _ => {}
        }
    }
    mods
}

fn count_ts_params(params_node: Option<Node<'_>>) -> (usize, bool) {
    let Some(params) = params_node else {
        return (0, false);
    };
    let mut arity = 0usize;
    let mut has_varargs = false;
    let mut cursor = params.walk();
    for param in params.named_children(&mut cursor) {
        if param_contains_rest(param) {
            has_varargs = true;
        } else if param.kind() == "required_parameter"
            && param.child_by_field_name("value").is_none()
        {
            arity += 1;
        }
    }
    (arity, has_varargs)
}

fn param_contains_rest(param: Node<'_>) -> bool {
    let mut cursor = param.walk();
    param
        .named_children(&mut cursor)
        .any(|c| c.kind() == "rest_pattern")
}

fn is_empty_statement_block(block: Node<'_>) -> bool {
    let mut cursor = block.walk();
    !block
        .named_children(&mut cursor)
        .any(|c| c.kind() != "comment")
}

fn throws_not_implemented(block: Node<'_>, bytes: &[u8]) -> bool {
    let mut cursor = block.walk();
    let mut stmts = block
        .named_children(&mut cursor)
        .filter(|c| c.kind() != "comment");
    let Some(first) = stmts.next() else {
        return false;
    };
    if stmts.next().is_some() || first.kind() != "throw_statement" {
        return false;
    }
    let lower = node_text(first, bytes).to_ascii_lowercase();
    lower.contains("notimplemented") || lower.contains("not implemented")
}
