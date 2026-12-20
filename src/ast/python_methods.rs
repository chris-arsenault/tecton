use std::collections::BTreeSet;

use tree_sitter::Node;

use crate::domain::code_graph::MethodDef;

pub fn extract_method(node: Node<'_>, decorators: &[String], bytes: &[u8]) -> Option<MethodDef> {
    let name = node_text(node.child_by_field_name("name")?, bytes)
        .trim()
        .to_string();
    let has_override = decorators
        .iter()
        .any(|d| d == "override" || d.ends_with(".override"));
    let is_static_or_cls = decorators
        .iter()
        .any(|d| matches!(d.as_str(), "staticmethod" | "classmethod"));
    let is_property = decorators.iter().any(|d| is_property_decorator(d));
    let has_abs = decorators
        .iter()
        .any(|d| d == "abstractmethod" || d.ends_with(".abstractmethod"));
    let (required_arity, has_varargs) = node
        .child_by_field_name("parameters")
        .map(|p| count_python_arity(p, bytes, is_static_or_cls))
        .unwrap_or((0, false));

    let (is_empty_stub, raises_ni, usage) = node
        .child_by_field_name("body")
        .map(|b| inspect_method_body(b, bytes))
        .unwrap_or_default();

    Some(MethodDef {
        name,
        line: node.start_position().row + 1,
        required_arity,
        has_varargs,
        has_override_marker: has_override,
        is_staticmethod_or_classmethod: is_static_or_cls,
        is_property,
        is_abstract_or_not_implemented: has_abs || raises_ni,
        is_empty_stub,
        read_self_members: usage.reads,
        mutated_self_fields: usage.mutations,
        called_self_methods: usage.calls,
    })
}

fn node_text<'a>(node: Node<'_>, bytes: &'a [u8]) -> &'a str {
    node.utf8_text(bytes).unwrap_or("")
}

fn is_property_decorator(d: &str) -> bool {
    let leaf = d.rsplit('.').next().unwrap_or(d);
    matches!(leaf, "property" | "cached_property" | "setter")
}

#[derive(Default)]
struct SelfUsage {
    reads: BTreeSet<String>,
    mutations: BTreeSet<String>,
    calls: BTreeSet<String>,
}

fn inspect_method_body(body: Node<'_>, bytes: &[u8]) -> (bool, bool, SelfUsage) {
    let mut usage = SelfUsage::default();
    collect_self_usage(body, bytes, &mut usage);
    (
        check_python_stub_body(body),
        check_raises_not_implemented(body, bytes),
        usage,
    )
}

fn count_python_arity(params: Node<'_>, bytes: &[u8], is_static_or_cls: bool) -> (usize, bool) {
    let mut count = 0usize;
    let mut has_varargs = false;
    let mut seen_first = false;
    let mut after_star = false;

    let mut cursor = params.walk();
    for child in params.named_children(&mut cursor) {
        match child.kind() {
            "keyword_separator" => after_star = true,
            "positional_separator" => {}
            "list_splat_pattern" => {
                has_varargs = true;
                after_star = true;
            }
            "dictionary_splat_pattern" => has_varargs = true,
            other => {
                if !seen_first {
                    seen_first = true;
                    if is_receiver_param(child, bytes, is_static_or_cls) {
                        continue;
                    }
                }
                if !after_star && matches!(other, "identifier" | "typed_parameter") {
                    count += 1;
                }
            }
        }
    }
    (count, has_varargs)
}

fn is_receiver_param(param: Node<'_>, bytes: &[u8], is_static_or_cls: bool) -> bool {
    let txt = node_text(param, bytes);
    let p_name = txt.split(':').next().unwrap_or(txt).trim();
    (!is_static_or_cls && matches!(p_name, "self" | "cls")) || (is_static_or_cls && p_name == "cls")
}

fn check_python_stub_body(body: Node<'_>) -> bool {
    let mut cursor = body.walk();
    let stmts: Vec<Node<'_>> = body
        .named_children(&mut cursor)
        .filter(|n| n.kind() != "comment")
        .collect();
    stmts.is_empty()
        || stmts.iter().all(|stmt| match stmt.kind() {
            "pass_statement" | "ellipsis" => true,
            "expression_statement" => stmt
                .named_child(0)
                .is_some_and(|inner| matches!(inner.kind(), "ellipsis" | "string")),
            _ => false,
        })
}

fn check_raises_not_implemented(body: Node<'_>, bytes: &[u8]) -> bool {
    let mut cursor = body.walk();
    let stmts: Vec<Node<'_>> = body
        .named_children(&mut cursor)
        .filter(|n| {
            n.kind() != "comment"
                && !(n.kind() == "expression_statement"
                    && n.named_child(0).is_some_and(|c| c.kind() == "string"))
        })
        .collect();
    stmts.len() == 1
        && stmts[0].kind() == "raise_statement"
        && node_text(stmts[0], bytes).contains("NotImplementedError")
}

fn collect_self_usage(node: Node<'_>, bytes: &[u8], usage: &mut SelfUsage) {
    match node.kind() {
        "assignment" | "augmented_assignment" => {
            if let Some(left) = node.child_by_field_name("left")
                && let Some(attr) = self_mutated_target(left, bytes)
            {
                usage.mutations.insert(attr.to_string());
            }
            if let Some(right) = node.child_by_field_name("right") {
                collect_self_usage(right, bytes, usage);
            }
            return;
        }
        "call" => {
            if let Some(func) = node.child_by_field_name("function") {
                if let Some(mutated_field) = self_collection_mutation(func, bytes) {
                    usage.mutations.insert(mutated_field.to_string());
                    usage.reads.insert(mutated_field.to_string());
                } else if let Some(attr) = self_attribute_name(func, bytes) {
                    usage.calls.insert(attr.to_string());
                    if let Some(args) = node.child_by_field_name("arguments") {
                        collect_self_usage(args, bytes, usage);
                    }
                    return;
                }
            }
        }
        "attribute" => {
            if let Some(attr) = self_attribute_name(node, bytes) {
                usage.reads.insert(attr.to_string());
                return;
            }
        }
        "class_definition" | "function_definition" => return,
        _ => {}
    }

    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect_self_usage(child, bytes, usage);
    }
}

fn self_attribute_name<'a>(node: Node<'_>, bytes: &'a [u8]) -> Option<&'a str> {
    if node.kind() != "attribute" {
        return None;
    }
    let obj = node.child_by_field_name("object")?;
    let attr = node.child_by_field_name("attribute")?;
    (obj.kind() == "identifier" && node_text(obj, bytes) == "self").then(|| node_text(attr, bytes))
}

fn self_mutated_target<'a>(left: Node<'_>, bytes: &'a [u8]) -> Option<&'a str> {
    if let Some(attr) = self_attribute_name(left, bytes) {
        return Some(attr);
    }
    if left.kind() == "subscript"
        && let Some(val) = left.child_by_field_name("value")
    {
        return self_attribute_name(val, bytes);
    }
    None
}

fn self_collection_mutation<'a>(func: Node<'_>, bytes: &'a [u8]) -> Option<&'a str> {
    if func.kind() != "attribute" {
        return None;
    }
    let method = node_text(func.child_by_field_name("attribute")?, bytes);
    if !matches!(
        method,
        "append"
            | "extend"
            | "insert"
            | "pop"
            | "remove"
            | "clear"
            | "update"
            | "setdefault"
            | "add"
            | "discard"
            | "sort"
            | "reverse"
    ) {
        return None;
    }
    let obj = func.child_by_field_name("object")?;
    self_attribute_name(obj, bytes)
}
