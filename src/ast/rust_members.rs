use tree_sitter::Node;

use crate::ast::member_walk::MemberSyntaxSpec;
pub use crate::ast::member_walk::{line_of, node_text};
use crate::domain::code_graph::{AttributeChainSite, MethodDef, strip_generics};

const INTERIOR_MUTABILITY_TYPES: &[&str] = &[
    "RefCell",
    "Cell",
    "UnsafeCell",
    "OnceCell",
    "OnceLock",
    "Mutex",
    "RwLock",
    "AtomicBool",
    "AtomicI8",
    "AtomicI16",
    "AtomicI32",
    "AtomicI64",
    "AtomicIsize",
    "AtomicU8",
    "AtomicU16",
    "AtomicU32",
    "AtomicU64",
    "AtomicUsize",
    "AtomicPtr",
];

pub const RUST_MEMBER_SYNTAX: MemberSyntaxSpec = MemberSyntaxSpec {
    self_keyword: "self",
    member_kind: "field_expression",
    object_field: "value",
    property_field: "field",
    assign_kinds: &["assignment_expression", "compound_assignment_expr"],
    mutators: &[
        "push", "push_str", "pop", "insert", "remove", "extend", "clear", "retain", "truncate",
        "append",
    ],
};

pub fn walk_rust_self_usage(node: Node<'_>, bytes: &[u8], method: &mut MethodDef) {
    RUST_MEMBER_SYNTAX.walk_self_usage(node, bytes, method);
}

pub fn record_rust_field_chain(node: Node<'_>, bytes: &[u8], out: &mut Vec<AttributeChainSite>) {
    RUST_MEMBER_SYNTAX.record_member_chain(node, bytes, out);
}

pub fn has_interior_mutability(type_node: Node<'_>, bytes: &[u8]) -> bool {
    if matches!(type_node.kind(), "type_identifier" | "identifier") {
        let ident = node_text(type_node, bytes).trim();
        if INTERIOR_MUTABILITY_TYPES.contains(&ident) {
            return true;
        }
    }
    let mut cursor = type_node.walk();
    for child in type_node.named_children(&mut cursor) {
        if has_interior_mutability(child, bytes) {
            return true;
        }
    }
    false
}

pub fn collect_rust_fn_param_types(
    fn_name: &str,
    fn_node: Node<'_>,
    bytes: &[u8],
    out: &mut Vec<(String, String)>,
) {
    let Some(params) = fn_node.child_by_field_name("parameters") else {
        return;
    };
    let mut cursor = params.walk();
    for p in params.named_children(&mut cursor) {
        if p.kind() == "parameter"
            && let Some(ty_node) = p.child_by_field_name("type")
        {
            let clean = normalize_rust_param_type(node_text(ty_node, bytes));
            if !clean.is_empty() {
                out.push((fn_name.to_string(), clean));
            }
        }
    }
}

fn normalize_rust_param_type(raw: &str) -> String {
    let mut s = raw.trim().trim_start_matches('&').trim();
    if let Some(rest) = s.strip_prefix('\'') {
        s = rest
            .split_once(char::is_whitespace)
            .map_or("", |(_, after)| after.trim());
    }
    if let Some(rest) = s.strip_prefix("mut ") {
        s = rest.trim();
    }
    strip_generics(s)
        .rsplit("::")
        .next()
        .unwrap_or("")
        .trim()
        .to_string()
}
