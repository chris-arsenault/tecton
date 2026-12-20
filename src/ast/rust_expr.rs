use std::collections::{BTreeMap, BTreeSet};

use tree_sitter::Node;

use crate::ast::member_walk::{
    ExprConfig, LookupSyntax, StringTables, collect_stated_record, extract_kv_pair_keys,
    is_inside_method_ancestor, line_of, node_text,
};

const RUST_LOGIC_KINDS: &[&str] = &[
    "closure_expression",
    "if_expression",
    "match_expression",
    "binary_expression",
    "for_expression",
    "while_expression",
    "loop_expression",
];
use crate::domain::code_graph::{
    CallOrAttrSite, CatalogueEntryLiteral, FileUnit, RegistryLookupSite, strip_generics,
};

const RUST_FN_KINDS: &[&str] = &["function_item"];
const RUST_IMPL_KINDS: &[&str] = &["impl_item"];
const RUST_LOOKUP: LookupSyntax = LookupSyntax {
    method_kinds: RUST_FN_KINDS,
    type_kinds: RUST_IMPL_KINDS,
    extract_literal: find_first_rust_string,
    extract_subject: extract_rust_field_subject,
};

pub fn collect_rust_string_tables<'a>(
    root: Node<'_>,
    bytes: &[u8],
    config: &'a ExprConfig,
) -> StringTables<'a> {
    let mut sets = BTreeMap::new();
    let mut dicts = BTreeMap::new();
    let mut cursor = root.walk();
    for item in root.named_children(&mut cursor) {
        if matches!(item.kind(), "const_item" | "static_item")
            && let (Some(name_n), Some(val_n)) = (
                item.child_by_field_name("name"),
                item.child_by_field_name("value"),
            )
        {
            let name = node_text(name_n, bytes).trim().to_string();
            if let Some(arr) = find_first_array_expr(val_n) {
                if let Some(lits) = extract_rust_string_array(arr, bytes) {
                    sets.insert(name, lits);
                } else if let Some(keys) = extract_kv_pair_keys(
                    arr,
                    "array_expression",
                    "tuple_expression",
                    unquote_rust_string,
                    bytes,
                ) {
                    dicts.insert(name, keys);
                }
            }
        }
    }
    StringTables {
        sets,
        dicts,
        config,
    }
}

fn find_first_array_expr(node: Node<'_>) -> Option<Node<'_>> {
    if node.kind() == "array_expression" {
        return Some(node);
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if let Some(found) = find_first_array_expr(child) {
            return Some(found);
        }
    }
    None
}

fn extract_rust_string_array(arr: Node<'_>, bytes: &[u8]) -> Option<Vec<String>> {
    if arr.kind() != "array_expression" {
        return None;
    }
    let mut items = Vec::new();
    let mut cursor = arr.walk();
    for el in arr.named_children(&mut cursor) {
        items.push(unquote_rust_string(el, bytes)?);
    }
    (items.len() >= 2).then_some(items)
}

pub fn inspect_rust_expr(
    node: Node<'_>,
    bytes: &[u8],
    tables: &StringTables<'_>,
    unit: &mut FileUnit,
) {
    match node.kind() {
        "call_expression" => inspect_rust_call(node, bytes, tables, unit),
        "index_expression" => {
            if let Some(c) = node.named_child(0) {
                tables.record_lookup(&RUST_LOOKUP, (node, c, node.named_child(1)), bytes, unit);
            }
        }
        "struct_expression" => {
            inspect_rust_struct_literal(node, bytes, tables.config, unit);
            collect_stated_record(node, "name", RUST_LOGIC_KINDS, bytes, unit);
        }
        "macro_invocation" => inspect_rust_matches_macro(node, bytes, tables.config, unit),
        "match_expression" => record_rust_match_tags(node, bytes, tables.config, unit),
        "if_expression" => record_rust_if_tags(node, bytes, tables.config, unit),
        "binary_expression" => inspect_rust_eq_discriminator(node, bytes, tables.config, unit),
        _ => {}
    }
}

fn inspect_rust_call(node: Node<'_>, bytes: &[u8], tables: &StringTables<'_>, unit: &mut FileUnit) {
    let Some(func) = node.child_by_field_name("function") else {
        return;
    };
    let raw = node_text(func, bytes);
    let txt = strip_generics(raw);
    if !txt.is_empty() {
        unit.call_sites.push(CallOrAttrSite {
            name: txt.to_string(),
            is_attribute: raw.contains('.') || raw.contains("::"),
            line: line_of(node),
        });
    }
    if func.kind() != "field_expression" {
        return;
    }
    let (Some(recv), Some(method_n), Some(args)) = (
        func.child_by_field_name("value"),
        func.child_by_field_name("field"),
        node.child_by_field_name("arguments"),
    ) else {
        return;
    };
    let method = node_text(method_n, bytes);
    if method == "contains" {
        let subj = args
            .named_child(0)
            .and_then(|a| extract_rust_field_subject(a, bytes));
        tables.record_set_membership(
            (node, recv, subj),
            |n| find_first_array_expr(n).and_then(|a| extract_rust_string_array(a, bytes)),
            bytes,
            unit,
        );
    } else if method == "get" {
        tables.record_lookup(&RUST_LOOKUP, (node, recv, args.named_child(0)), bytes, unit);
    } else if method == "position"
        && is_inside_method_ancestor(node, RUST_FN_KINDS, RUST_IMPL_KINDS)
        && let Some(arr) = find_first_array_expr(recv)
        && let Some(items) = extract_rust_string_array(arr, bytes)
    {
        unit.registry_lookups.push(RegistryLookupSite {
            expression: node_text(node, bytes).trim().to_string(),
            key_literal: items.join("|"),
            line: line_of(node),
        });
    }
}

fn inspect_rust_struct_literal(
    node: Node<'_>,
    bytes: &[u8],
    config: &ExprConfig,
    unit: &mut FileUnit,
) {
    let Some(name_n) = node.child_by_field_name("name") else {
        return;
    };
    let type_name = strip_generics(node_text(name_n, bytes))
        .rsplit("::")
        .next()
        .unwrap_or("")
        .trim();
    if type_name.is_empty() {
        return;
    }
    let Some(body) = node.child_by_field_name("body") else {
        return;
    };
    let mut cursor = body.walk();
    for init in body.named_children(&mut cursor) {
        if init.kind() == "field_initializer"
            && let (Some(f), Some(v)) = (
                init.child_by_field_name("field"),
                init.child_by_field_name("value"),
            )
            && config.is_discriminator(node_text(f, bytes).trim())
            && let Some(lit) = find_first_rust_string(v, bytes)
        {
            unit.catalogue_instantiations.push(CatalogueEntryLiteral {
                type_name: type_name.to_string(),
                key_literal: lit,
                line: line_of(node),
            });
        }
    }
}

fn inspect_rust_matches_macro(
    node: Node<'_>,
    bytes: &[u8],
    config: &ExprConfig,
    unit: &mut FileUnit,
) {
    let Some(mac) = node.child_by_field_name("macro") else {
        return;
    };
    if node_text(mac, bytes).trim() != "matches" {
        return;
    }
    let raw = node_text(node, bytes);
    let Some(open) = raw.find(['(', '[', '{']) else {
        return;
    };
    let inner = raw[open + 1..raw.len().saturating_sub(1)].trim();
    let Some((subj_raw, pat_raw)) = inner.split_once(',') else {
        return;
    };
    let Some(field_name) = parse_text_field_leaf(subj_raw) else {
        return;
    };
    let literals = harvest_quoted_strings(pat_raw);
    config.record_tag_and_discriminator(
        subj_raw.trim().to_string(),
        Some(&field_name),
        literals,
        line_of(node),
        unit,
    );
}

fn parse_text_field_leaf(subj_raw: &str) -> Option<String> {
    let clean = subj_raw
        .trim()
        .trim_start_matches('&')
        .trim_end_matches(".as_str()")
        .trim_end_matches(".as_deref()");
    let (_, leaf) = clean.rsplit_once('.')?;
    (!leaf.contains('(') && !leaf.is_empty()).then(|| leaf.trim().to_string())
}

fn harvest_quoted_strings(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_str = false;
    let mut start = 0usize;
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\\' && in_str {
            i += 2;
            continue;
        }
        if bytes[i] == b'"' {
            if in_str {
                let s = &text[start..i];
                if !s.is_empty() {
                    out.push(s.to_string());
                }
                in_str = false;
            } else {
                in_str = true;
                start = i + 1;
            }
        }
        i += 1;
    }
    out
}

fn record_rust_match_tags(node: Node<'_>, bytes: &[u8], config: &ExprConfig, unit: &mut FileUnit) {
    let Some(val) = node.child_by_field_name("value") else {
        return;
    };
    let Some((subj, field_name)) = extract_rust_field_subject(val, bytes) else {
        return;
    };
    let Some(body) = node.child_by_field_name("body") else {
        return;
    };
    let mut literals = Vec::new();
    let mut cursor = body.walk();
    for arm in body.named_children(&mut cursor) {
        if arm.kind() == "match_arm"
            && let Some(pat) = arm.child_by_field_name("pattern")
        {
            collect_rust_pattern_strings(pat, bytes, &mut literals);
        }
    }
    config.record_tag_and_discriminator(subj, Some(&field_name), literals, line_of(node), unit);
}

fn record_rust_if_tags(node: Node<'_>, bytes: &[u8], config: &ExprConfig, unit: &mut FileUnit) {
    config.record_chained_if_tags(
        node,
        "if_expression",
        |cond, by_subj| collect_rust_eq_cond(cond, bytes, by_subj),
        unit,
    );
}

fn collect_rust_eq_cond(
    node: Node<'_>,
    bytes: &[u8],
    out: &mut BTreeMap<(String, String), BTreeSet<String>>,
) {
    if node.kind() == "binary_expression"
        && node_text(node, bytes).contains("==")
        && let (Some(l), Some(r)) = (
            node.child_by_field_name("left"),
            node.child_by_field_name("right"),
        )
        && let Some(pair) = extract_rust_field_subject(l, bytes)
        && let Some(lit) = unquote_rust_string(r, bytes)
    {
        out.entry(pair).or_default().insert(lit);
        return;
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect_rust_eq_cond(child, bytes, out);
    }
}

fn inspect_rust_eq_discriminator(
    node: Node<'_>,
    bytes: &[u8],
    config: &ExprConfig,
    unit: &mut FileUnit,
) {
    if node_text(node, bytes).contains("==")
        && let (Some(l), Some(r)) = (
            node.child_by_field_name("left"),
            node.child_by_field_name("right"),
        )
        && let Some((subj, field_name)) = extract_rust_field_subject(l, bytes)
        && let Some(lit) = unquote_rust_string(r, bytes)
    {
        config.record_tag_and_discriminator(
            subj,
            Some(&field_name),
            vec![lit],
            line_of(node),
            unit,
        );
    }
}

fn extract_rust_field_subject(mut node: Node<'_>, bytes: &[u8]) -> Option<(String, String)> {
    while node.kind() == "reference_expression" {
        node = node.child_by_field_name("value")?;
    }
    if node.kind() == "field_expression" {
        let field = node.child_by_field_name("field")?;
        return Some((
            node_text(node, bytes).trim().to_string(),
            node_text(field, bytes).trim().to_string(),
        ));
    }
    if node.kind() == "call_expression"
        && let Some(func) = node.child_by_field_name("function")
        && func.kind() == "field_expression"
        && let (Some(inner_val), Some(method)) = (
            func.child_by_field_name("value"),
            func.child_by_field_name("field"),
        )
        && inner_val.kind() == "field_expression"
        && matches!(node_text(method, bytes), "as_str" | "as_deref")
    {
        let leaf = inner_val.child_by_field_name("field")?;
        return Some((
            node_text(node, bytes).trim().to_string(),
            node_text(leaf, bytes).trim().to_string(),
        ));
    }
    None
}

fn collect_rust_pattern_strings(node: Node<'_>, bytes: &[u8], out: &mut Vec<String>) {
    if let Some(s) = unquote_rust_string(node, bytes) {
        out.push(s);
        return;
    }
    if matches!(
        node.kind(),
        "tuple_pattern" | "slice_pattern" | "struct_pattern" | "tuple_struct_pattern"
    ) {
        return;
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect_rust_pattern_strings(child, bytes, out);
    }
}

fn find_first_rust_string(node: Node<'_>, bytes: &[u8]) -> Option<String> {
    if let Some(s) = unquote_rust_string(node, bytes) {
        return Some(s);
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if let Some(found) = find_first_rust_string(child, bytes) {
            return Some(found);
        }
    }
    None
}

fn unquote_rust_string(node: Node<'_>, bytes: &[u8]) -> Option<String> {
    if node.kind() != "string_literal" {
        return None;
    }
    let lit = node_text(node, bytes).trim().trim_matches('"');
    (!lit.is_empty()).then(|| lit.to_string())
}
