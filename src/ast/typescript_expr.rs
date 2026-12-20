use std::collections::{BTreeMap, BTreeSet};

use tree_sitter::Node;

use crate::ast::member_walk::{
    ExprConfig, LookupSyntax, StringTables, collect_stated_record, extract_kv_pair_keys,
    is_inside_method_ancestor, line_of, node_text,
};

const TS_LOGIC_KINDS: &[&str] = &[
    "arrow_function",
    "function_expression",
    "ternary_expression",
    "binary_expression",
];
use crate::domain::code_graph::{
    CallOrAttrSite, CatalogueEntryLiteral, FileUnit, RegistryLookupSite, TypeCheckSite,
    strip_generics,
};

const TS_METHOD_KINDS: &[&str] = &["method_definition"];
const TS_CLASS_KINDS: &[&str] = &["class_declaration", "abstract_class_declaration"];
const TS_LOOKUP: LookupSyntax = LookupSyntax {
    method_kinds: TS_METHOD_KINDS,
    type_kinds: TS_CLASS_KINDS,
    extract_literal: unquote_ts_string,
    extract_subject: ts_member_subject,
};

pub fn collect_ts_string_tables<'a>(
    root: Node<'_>,
    bytes: &[u8],
    config: &'a ExprConfig,
) -> StringTables<'a> {
    let mut sets = BTreeMap::new();
    let mut dicts = BTreeMap::new();
    let mut cursor = root.walk();
    for stmt in root.named_children(&mut cursor) {
        let decl = if stmt.kind() == "export_statement" {
            stmt.child_by_field_name("declaration").unwrap_or(stmt)
        } else {
            stmt
        };
        if matches!(decl.kind(), "lexical_declaration" | "variable_declaration") {
            collect_ts_declarators(decl, bytes, &mut sets, &mut dicts);
        }
    }
    StringTables {
        sets,
        dicts,
        config,
    }
}

fn collect_ts_declarators(
    decl: Node<'_>,
    bytes: &[u8],
    sets: &mut BTreeMap<String, Vec<String>>,
    dicts: &mut BTreeMap<String, Vec<String>>,
) {
    let mut cursor = decl.walk();
    for item in decl.named_children(&mut cursor) {
        if item.kind() != "variable_declarator" {
            continue;
        }
        let Some(name_node) = item.child_by_field_name("name") else {
            continue;
        };
        let Some(val_node) = item.child_by_field_name("value") else {
            continue;
        };
        if name_node.kind() != "identifier" {
            continue;
        }
        let name = node_text(name_node, bytes).trim().to_string();
        let val = unwrap_ts_expr(val_node, bytes);
        if let Some(seq) = extract_ts_string_set(val, bytes) {
            sets.insert(name, seq);
        } else if let Some(keys) = extract_ts_string_dict(val, bytes) {
            dicts.insert(name, keys);
        }
    }
}

pub fn unwrap_ts_expr<'a>(mut node: Node<'a>, bytes: &[u8]) -> Node<'a> {
    loop {
        if matches!(
            node.kind(),
            "as_expression" | "satisfies_expression" | "parenthesized_expression"
        ) && let Some(inner) = node.named_child(0)
        {
            node = inner;
            continue;
        }
        if node.kind() == "call_expression"
            && node
                .child_by_field_name("function")
                .is_some_and(|f| node_text(f, bytes).trim() == "Object.freeze")
            && let Some(args) = node.child_by_field_name("arguments")
            && let Some(inner) = args.named_child(0)
        {
            node = inner;
            continue;
        }
        return node;
    }
}

fn extract_ts_new_collection_arg<'a>(
    node: Node<'a>,
    ctor_name: &str,
    bytes: &[u8],
) -> Option<Node<'a>> {
    if node.kind() != "new_expression" {
        return None;
    }
    let ctor = node.child_by_field_name("constructor")?;
    if node_text(ctor, bytes).trim() != ctor_name {
        return None;
    }
    let first = node.child_by_field_name("arguments")?.named_child(0)?;
    Some(unwrap_ts_expr(first, bytes))
}

fn extract_ts_string_set(node: Node<'_>, bytes: &[u8]) -> Option<Vec<String>> {
    let target = extract_ts_new_collection_arg(node, "Set", bytes).unwrap_or(node);
    extract_ts_string_array(target, bytes)
}

fn extract_ts_string_array(arr: Node<'_>, bytes: &[u8]) -> Option<Vec<String>> {
    if arr.kind() != "array" {
        return None;
    }
    let mut items = Vec::new();
    let mut cursor = arr.walk();
    for el in arr.named_children(&mut cursor) {
        items.push(unquote_ts_string(el, bytes)?);
    }
    (items.len() >= 2).then_some(items)
}

fn extract_ts_string_dict(node: Node<'_>, bytes: &[u8]) -> Option<Vec<String>> {
    if node.kind() == "object" {
        return extract_ts_object_keys(node, bytes);
    }
    let arr = extract_ts_new_collection_arg(node, "Map", bytes)?;
    extract_kv_pair_keys(arr, "array", "array", unquote_ts_string, bytes)
}

fn extract_ts_object_keys(obj: Node<'_>, bytes: &[u8]) -> Option<Vec<String>> {
    let mut keys = Vec::new();
    let mut cursor = obj.walk();
    for pair in obj.named_children(&mut cursor) {
        if pair.kind() != "pair" {
            return None;
        }
        let key_node = pair.child_by_field_name("key")?;
        let key = if key_node.kind() == "property_identifier" {
            node_text(key_node, bytes).trim().to_string()
        } else {
            unquote_ts_string(key_node, bytes)?
        };
        keys.push(key);
    }
    (keys.len() >= 2).then_some(keys)
}

pub fn inspect_ts_expr(
    node: Node<'_>,
    bytes: &[u8],
    tables: &StringTables<'_>,
    unit: &mut FileUnit,
) {
    match node.kind() {
        "call_expression" => inspect_ts_call(node, bytes, tables, unit),
        "subscript_expression" => inspect_ts_subscript(node, bytes, tables, unit),
        "new_expression" => {
            inspect_ts_new_catalogue_entry(node, bytes, tables.config, unit);
            collect_stated_record(node, "constructor", TS_LOGIC_KINDS, bytes, unit);
        }
        "binary_expression" => inspect_ts_binary(node, bytes, tables.config, unit),
        "switch_statement" => record_ts_switch_tags(node, bytes, tables.config, unit),
        "if_statement" => record_ts_if_tags(node, bytes, tables.config, unit),
        _ => {}
    }
}

fn inspect_ts_call(node: Node<'_>, bytes: &[u8], tables: &StringTables<'_>, unit: &mut FileUnit) {
    record_ts_call_site(node, bytes, &mut unit.call_sites);
    let Some(func) = node.child_by_field_name("function") else {
        return;
    };
    if func.kind() != "member_expression" {
        return;
    }
    let (Some(obj), Some(prop), Some(args)) = (
        func.child_by_field_name("object"),
        func.child_by_field_name("property"),
        node.child_by_field_name("arguments"),
    ) else {
        return;
    };
    let method = node_text(prop, bytes);
    let first_arg = args.named_child(0);
    if matches!(method, "has" | "includes") {
        let subj = first_arg.and_then(|a| ts_member_subject(a, bytes));
        tables.record_set_membership(
            (node, unwrap_ts_expr(obj, bytes), subj),
            |n| extract_ts_string_array(n, bytes),
            bytes,
            unit,
        );
    } else if method == "get" {
        tables.record_lookup(&TS_LOOKUP, (node, obj, first_arg), bytes, unit);
    } else if method == "indexOf"
        && is_inside_method_ancestor(node, TS_METHOD_KINDS, TS_CLASS_KINDS)
    {
        let unwrapped = unwrap_ts_expr(obj, bytes);
        let lits = if unwrapped.kind() == "identifier" {
            tables.sets.get(node_text(unwrapped, bytes).trim()).cloned()
        } else {
            extract_ts_string_array(unwrapped, bytes)
        };
        if let Some(items) = lits {
            unit.registry_lookups.push(RegistryLookupSite {
                expression: node_text(node, bytes).trim().to_string(),
                key_literal: items.join("|"),
                line: line_of(node),
            });
        }
    }
}

fn inspect_ts_subscript(
    node: Node<'_>,
    bytes: &[u8],
    tables: &StringTables<'_>,
    unit: &mut FileUnit,
) {
    let (Some(obj), Some(idx)) = (
        node.child_by_field_name("object"),
        node.child_by_field_name("index"),
    ) else {
        return;
    };
    let unwrapped = unwrap_ts_expr(obj, bytes);
    if unwrapped.kind() == "object"
        && let Some((subj, prop)) = ts_member_subject(idx, bytes)
        && let Some(keys) = extract_ts_object_keys(unwrapped, bytes)
    {
        tables
            .config
            .record_tag_and_discriminator(subj, Some(&prop), keys, line_of(node), unit);
        return;
    }
    tables.record_lookup(&TS_LOOKUP, (node, unwrapped, Some(idx)), bytes, unit);
}

fn inspect_ts_new_catalogue_entry(
    node: Node<'_>,
    bytes: &[u8],
    config: &ExprConfig,
    unit: &mut FileUnit,
) {
    let Some(ctor) = node.child_by_field_name("constructor") else {
        return;
    };
    let type_name = strip_generics(node_text(ctor, bytes)).trim();
    if !type_name
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_uppercase())
    {
        return;
    }
    let Some(args) = node.child_by_field_name("arguments") else {
        return;
    };
    let mut cursor = args.walk();
    for arg in args.named_children(&mut cursor) {
        if arg.kind() == "object" {
            harvest_ts_object_discriminators(type_name, arg, line_of(node), bytes, config, unit);
        }
    }
}

fn harvest_ts_object_discriminators(
    type_name: &str,
    obj: Node<'_>,
    line: usize,
    bytes: &[u8],
    config: &ExprConfig,
    unit: &mut FileUnit,
) {
    let mut cursor = obj.walk();
    for pair in obj.named_children(&mut cursor) {
        if pair.kind() != "pair" {
            continue;
        }
        let (Some(k), Some(v)) = (
            pair.child_by_field_name("key"),
            pair.child_by_field_name("value"),
        ) else {
            continue;
        };
        let key_name = node_text(k, bytes).trim().trim_matches(['"', '\'']);
        if config.is_discriminator(key_name)
            && let Some(lit) = unquote_ts_string(v, bytes)
        {
            unit.catalogue_instantiations.push(CatalogueEntryLiteral {
                type_name: type_name.to_string(),
                key_literal: lit,
                line,
            });
        }
    }
}

fn record_ts_call_site(node: Node<'_>, bytes: &[u8], out: &mut Vec<CallOrAttrSite>) {
    let Some(func) = node.child_by_field_name("function") else {
        return;
    };
    let (name, is_attribute) = if func.kind() == "member_expression" {
        let Some(prop) = func.child_by_field_name("property") else {
            return;
        };
        (node_text(prop, bytes), true)
    } else {
        (strip_generics(node_text(func, bytes)), false)
    };
    if !name.is_empty() {
        out.push(CallOrAttrSite {
            name: name.to_string(),
            is_attribute,
            line: line_of(node),
        });
    }
}

fn inspect_ts_binary(node: Node<'_>, bytes: &[u8], config: &ExprConfig, unit: &mut FileUnit) {
    let raw = node_text(node, bytes);
    if raw.contains(" instanceof ") {
        record_ts_instanceof(node, bytes, &mut unit.type_checks);
        return;
    }
    if (raw.contains("===") || raw.contains("=="))
        && let (Some(left), Some(right)) = (
            node.child_by_field_name("left"),
            node.child_by_field_name("right"),
        )
        && let Some((subj, prop)) = ts_member_subject(left, bytes)
        && let Some(lit) = unquote_ts_string(right, bytes)
    {
        config.record_tag_and_discriminator(subj, Some(&prop), vec![lit], line_of(node), unit);
    }
}

fn record_ts_instanceof(node: Node<'_>, bytes: &[u8], out: &mut Vec<TypeCheckSite>) {
    if let Some(right) = node.child_by_field_name("right") {
        let target = strip_generics(node_text(right, bytes)).trim();
        if !target.is_empty() {
            out.push(TypeCheckSite {
                target_type: target.to_string(),
                line: line_of(node),
            });
        }
    }
}

fn record_ts_switch_tags(node: Node<'_>, bytes: &[u8], config: &ExprConfig, unit: &mut FileUnit) {
    let Some(val) = node.child_by_field_name("value") else {
        return;
    };
    let inner = unwrap_ts_expr(val, bytes);
    let Some((subj, prop)) = ts_member_subject(inner, bytes) else {
        return;
    };
    let Some(body) = node.child_by_field_name("body") else {
        return;
    };
    let mut literals = Vec::new();
    let mut cursor = body.walk();
    for clause in body.named_children(&mut cursor) {
        if clause.kind() == "switch_case"
            && let Some(case_val) = clause.child_by_field_name("value")
            && let Some(s) = unquote_ts_string(case_val, bytes)
        {
            literals.push(s);
        }
    }
    config.record_tag_and_discriminator(subj, Some(&prop), literals, line_of(node), unit);
}

fn record_ts_if_tags(node: Node<'_>, bytes: &[u8], config: &ExprConfig, unit: &mut FileUnit) {
    config.record_chained_if_tags(
        node,
        "if_statement",
        |cond, by_subj| collect_ts_string_eq(cond, bytes, by_subj),
        unit,
    );
}

fn collect_ts_string_eq(
    node: Node<'_>,
    bytes: &[u8],
    by_subject: &mut BTreeMap<(String, String), BTreeSet<String>>,
) {
    if node.kind() == "binary_expression" {
        let raw = node_text(node, bytes);
        if (raw.contains("===") || raw.contains("=="))
            && let (Some(left), Some(right)) = (
                node.child_by_field_name("left"),
                node.child_by_field_name("right"),
            )
            && let Some((subj, prop)) = ts_member_subject(left, bytes)
            && let Some(lit) = unquote_ts_string(right, bytes)
        {
            by_subject.entry((subj, prop)).or_default().insert(lit);
            return;
        }
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect_ts_string_eq(child, bytes, by_subject);
    }
}

fn ts_member_subject(node: Node<'_>, bytes: &[u8]) -> Option<(String, String)> {
    if node.kind() != "member_expression" {
        return None;
    }
    let prop = node.child_by_field_name("property")?;
    Some((
        node_text(node, bytes).trim().to_string(),
        node_text(prop, bytes).trim().to_string(),
    ))
}

pub fn unquote_ts_string(node: Node<'_>, bytes: &[u8]) -> Option<String> {
    (node.kind() == "string").then(|| {
        node_text(node, bytes)
            .trim()
            .trim_matches(['"', '\''])
            .to_string()
    })
}
