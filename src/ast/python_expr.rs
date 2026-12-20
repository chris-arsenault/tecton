use std::collections::{BTreeMap, BTreeSet};

use tree_sitter::Node;

use crate::ast::comments::parse_comment_metadata;
use crate::ast::member_walk::{ExprConfig, collect_stated_record};

const PYTHON_LOGIC_KINDS: &[&str] = &[
    "lambda",
    "conditional_expression",
    "binary_operator",
    "boolean_operator",
    "comparison_operator",
    "list_comprehension",
    "set_comprehension",
    "dictionary_comprehension",
    "generator_expression",
];
use crate::domain::code_graph::{
    AttributeChainSite, CallOrAttrSite, CatalogueEntryLiteral, DiscriminatorBranchSite, FileUnit,
    RegistryLookupSite, TagSwitchSite, TypeCheckSite,
};

pub struct ModuleStringTables<'a> {
    pub sets: BTreeMap<String, Vec<String>>,
    pub dicts: BTreeMap<String, Vec<String>>,
    pub config: &'a ExprConfig,
}

impl<'a> ModuleStringTables<'a> {
    pub fn collect(root: Node<'_>, bytes: &[u8], config: &'a ExprConfig) -> Self {
        let mut sets = BTreeMap::new();
        let mut dicts = BTreeMap::new();
        let mut cursor = root.walk();
        for stmt in root.named_children(&mut cursor) {
            let assign = if stmt.kind() == "expression_statement" {
                stmt.named_child(0).filter(|n| n.kind() == "assignment")
            } else {
                (stmt.kind() == "assignment").then_some(stmt)
            };
            if let Some(a) = assign {
                inspect_module_constant_assignment(a, bytes, &mut sets, &mut dicts);
            }
        }
        Self {
            sets,
            dicts,
            config,
        }
    }
}

fn inspect_module_constant_assignment(
    assign: Node<'_>,
    bytes: &[u8],
    sets: &mut BTreeMap<String, Vec<String>>,
    dicts: &mut BTreeMap<String, Vec<String>>,
) {
    let Some(left) = assign.child_by_field_name("left") else {
        return;
    };
    let Some(right) = assign.child_by_field_name("right") else {
        return;
    };
    if left.kind() != "identifier" {
        return;
    }
    let name = node_text(left, bytes).trim();
    if let Some(items) = extract_pure_string_sequence(right, bytes) {
        sets.insert(name.to_string(), items);
    } else if right.kind() == "dictionary"
        && let Some(keys) = extract_pure_string_dict_keys(right, bytes)
    {
        dicts.insert(name.to_string(), keys);
    }
}

fn extract_pure_string_sequence(node: Node<'_>, bytes: &[u8]) -> Option<Vec<String>> {
    let seq = if node.kind() == "call" {
        let fn_name = node_text(node.child_by_field_name("function")?, bytes).trim();
        if !matches!(fn_name, "frozenset" | "set" | "tuple") {
            return None;
        }
        node.child_by_field_name("arguments")?.named_child(0)?
    } else {
        node
    };
    if !matches!(seq.kind(), "tuple" | "set" | "list") {
        return None;
    }
    let mut out = Vec::new();
    let mut cursor = seq.walk();
    for item in seq.named_children(&mut cursor) {
        out.push(unquote_python_string(item, bytes)?);
    }
    (out.len() >= 2).then_some(out)
}

fn extract_pure_string_dict_keys(dict_node: Node<'_>, bytes: &[u8]) -> Option<Vec<String>> {
    let mut keys = Vec::new();
    let mut cursor = dict_node.walk();
    for pair in dict_node.named_children(&mut cursor) {
        if pair.kind() != "pair" {
            return None;
        }
        let key_node = pair.child_by_field_name("key")?;
        keys.push(unquote_python_string(key_node, bytes)?);
    }
    (keys.len() >= 2).then_some(keys)
}

pub fn walk_expressions_and_comments(
    node: Node<'_>,
    bytes: &[u8],
    tables: &ModuleStringTables<'_>,
    unit: &mut FileUnit,
) {
    if node.kind() == "comment" {
        parse_comment_metadata(
            node_text(node, bytes),
            line_of(node),
            &mut unit.inline_suppressions,
            &mut unit.arconis_backlinks,
        );
        return;
    }
    inspect_python_expr_node(node, bytes, tables, unit);
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.is_named() || child.kind() == "comment" {
            walk_expressions_and_comments(child, bytes, tables, unit);
        }
    }
}

fn inspect_python_expr_node(
    node: Node<'_>,
    bytes: &[u8],
    tables: &ModuleStringTables<'_>,
    unit: &mut FileUnit,
) {
    match node.kind() {
        "identifier" => {
            let txt = node_text(node, bytes);
            if !txt.is_empty() {
                unit.identifiers.insert(txt.to_string());
            }
        }
        "call" => {
            inspect_python_call(node, bytes, tables.config, unit);
            collect_stated_record(node, "function", PYTHON_LOGIC_KINDS, bytes, unit);
        }
        "subscript" => inspect_python_subscript(node, bytes, tables, unit),
        "attribute" => inspect_python_attribute(node, bytes, unit),
        "if_statement" => inspect_python_if_tag_switch(node, bytes, &mut unit.tag_switches),
        "comparison_operator" => inspect_python_comparison(node, bytes, tables, unit),
        "match_statement" => inspect_python_match(node, bytes, tables.config, unit),
        _ => {}
    }
}

fn node_text<'a>(node: Node<'_>, bytes: &'a [u8]) -> &'a str {
    node.utf8_text(bytes).unwrap_or("")
}

fn line_of(node: Node<'_>) -> usize {
    node.start_position().row + 1
}

fn inspect_python_attribute(node: Node<'_>, bytes: &[u8], unit: &mut FileUnit) {
    if let Some(attr) = node.child_by_field_name("attribute") {
        let attr_name = node_text(attr, bytes);
        if !attr_name.is_empty() {
            unit.call_sites.push(CallOrAttrSite {
                name: attr_name.to_string(),
                is_attribute: true,
                line: line_of(node),
            });
        }
    }
    let parent_is_attr = node.parent().is_some_and(|p| p.kind() == "attribute");
    if !parent_is_attr && let Some(segments) = unwind_attribute_chain(node, bytes) {
        let effective: Vec<String> = if segments.first().map(String::as_str) == Some("self") {
            segments.into_iter().skip(1).collect()
        } else {
            segments
        };
        if effective.len() >= 3 {
            unit.attribute_chains.push(AttributeChainSite {
                expression: node_text(node, bytes).to_string(),
                segments: effective,
                line: line_of(node),
            });
        }
    }
}

fn inspect_python_subscript(
    node: Node<'_>,
    bytes: &[u8],
    tables: &ModuleStringTables<'_>,
    unit: &mut FileUnit,
) {
    let Some(val) = node.child_by_field_name("value") else {
        return;
    };
    let Some(sub) = node.child_by_field_name("subscript") else {
        return;
    };
    let container = node_text(val, bytes).trim();
    if is_inside_class_method(node)
        && tables.config.matches_registry(container)
        && let Some(lit) = unquote_python_string(sub, bytes)
    {
        unit.registry_lookups.push(RegistryLookupSite {
            expression: node_text(node, bytes).trim().to_string(),
            key_literal: lit,
            line: line_of(node),
        });
    }
    if sub.kind() == "attribute" {
        let dict_keys = if val.kind() == "identifier" {
            tables.dicts.get(container).cloned()
        } else if val.kind() == "dictionary" {
            extract_pure_string_dict_keys(val, bytes)
        } else {
            None
        };
        if let Some(literals) = dict_keys {
            unit.tag_switches.push(TagSwitchSite {
                subject: node_text(sub, bytes).trim().to_string(),
                literals,
                line: line_of(node),
            });
        }
    }
}

fn is_inside_class_method(mut node: Node<'_>) -> bool {
    let mut saw_fn = false;
    while let Some(parent) = node.parent() {
        if parent.kind() == "function_definition" {
            saw_fn = true;
        } else if parent.kind() == "class_definition" && saw_fn {
            return true;
        }
        node = parent;
    }
    false
}

fn inspect_python_call(node: Node<'_>, bytes: &[u8], config: &ExprConfig, unit: &mut FileUnit) {
    let Some(func) = node.child_by_field_name("function") else {
        return;
    };
    let line = line_of(node);
    if func.kind() == "attribute" {
        inspect_tuple_index_lookup(node, func, line, bytes, &mut unit.registry_lookups);
        return;
    }
    if func.kind() != "identifier" {
        return;
    }
    let fn_name = node_text(func, bytes);
    unit.call_sites.push(CallOrAttrSite {
        name: fn_name.to_string(),
        is_attribute: false,
        line,
    });
    let Some(args) = node.child_by_field_name("arguments") else {
        return;
    };
    if fn_name == "isinstance"
        && let Some(second) = args.named_child(1)
    {
        for target in collect_type_targets(second, bytes) {
            unit.type_checks.push(TypeCheckSite {
                target_type: target,
                line,
            });
        }
    } else if fn_name
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_uppercase())
    {
        harvest_catalogue_key(
            fn_name,
            args,
            line,
            bytes,
            config,
            &mut unit.catalogue_instantiations,
        );
    }
}

fn inspect_tuple_index_lookup(
    call: Node<'_>,
    func: Node<'_>,
    line: usize,
    bytes: &[u8],
    out: &mut Vec<RegistryLookupSite>,
) {
    if is_inside_class_method(call)
        && func
            .child_by_field_name("attribute")
            .is_some_and(|a| node_text(a, bytes) == "index")
        && let Some(obj) = func.child_by_field_name("object")
        && obj.kind() == "tuple"
    {
        let mut lits = Vec::new();
        collect_string_literals(obj, bytes, &mut lits);
        if lits.len() >= 2 {
            out.push(RegistryLookupSite {
                expression: node_text(call, bytes).trim().to_string(),
                key_literal: lits.join("|"),
                line,
            });
        }
    }
}

fn harvest_catalogue_key(
    fn_name: &str,
    args: Node<'_>,
    line: usize,
    bytes: &[u8],
    config: &ExprConfig,
    out: &mut Vec<CatalogueEntryLiteral>,
) {
    let mut cursor = args.walk();
    for arg in args.named_children(&mut cursor) {
        if arg.kind() == "keyword_argument"
            && arg
                .child_by_field_name("name")
                .is_some_and(|n| config.is_discriminator(node_text(n, bytes)))
            && let Some(val) = arg.child_by_field_name("value")
            && let Some(lit) = unquote_python_string(val, bytes)
        {
            out.push(CatalogueEntryLiteral {
                type_name: fn_name.to_string(),
                key_literal: lit,
                line,
            });
        }
    }
}

fn inspect_python_if_tag_switch(node: Node<'_>, bytes: &[u8], switches: &mut Vec<TagSwitchSite>) {
    let mut by_subject: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    if let Some(cond) = node.child_by_field_name("condition") {
        collect_subject_string_comparisons(cond, bytes, &mut by_subject);
    }
    let mut has_elif = false;
    let mut cursor = node.walk();
    for alt in node.children_by_field_name("alternative", &mut cursor) {
        if alt.kind() == "elif_clause" {
            has_elif = true;
            if let Some(cond) = alt.child_by_field_name("condition") {
                collect_subject_string_comparisons(cond, bytes, &mut by_subject);
            }
        }
    }
    if !has_elif {
        return;
    }
    for (subject, lits) in by_subject {
        if lits.len() >= 2 {
            switches.push(TagSwitchSite {
                subject,
                literals: lits.into_iter().collect(),
                line: line_of(node),
            });
        }
    }
}

fn collect_subject_string_comparisons(
    node: Node<'_>,
    bytes: &[u8],
    by_subject: &mut BTreeMap<String, BTreeSet<String>>,
) {
    if node.kind() == "comparison_operator" {
        let mut subject = None;
        let mut lits = Vec::new();
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            if matches!(child.kind(), "identifier" | "attribute") && subject.is_none() {
                subject = Some(node_text(child, bytes).trim().to_string());
            } else {
                collect_string_literals(child, bytes, &mut lits);
            }
        }
        if let Some(subj) = subject
            && !lits.is_empty()
        {
            by_subject.entry(subj).or_default().extend(lits);
        }
        return;
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect_subject_string_comparisons(child, bytes, by_subject);
    }
}

fn inspect_python_comparison(
    node: Node<'_>,
    bytes: &[u8],
    tables: &ModuleStringTables<'_>,
    unit: &mut FileUnit,
) {
    let raw_cmp = node_text(node, bytes);
    let is_membership = raw_cmp.contains(" in ");
    let mut disc_attr = None;
    let mut full_subject = None;
    let mut literals = Vec::new();
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if child.kind() == "attribute" && full_subject.is_none() {
            full_subject = Some(node_text(child, bytes).trim().to_string());
            if let Some(attr) = child.child_by_field_name("attribute") {
                let name = node_text(attr, bytes);
                if tables.config.is_discriminator(name) {
                    disc_attr = Some(name.to_string());
                }
            }
        } else if is_membership
            && child.kind() == "identifier"
            && let Some(set_items) = tables.sets.get(node_text(child, bytes).trim())
        {
            literals.extend(set_items.iter().cloned());
        } else {
            collect_string_literals(child, bytes, &mut literals);
        }
    }
    if let Some(field_name) = disc_attr
        && !literals.is_empty()
    {
        unit.discriminator_branches.push(DiscriminatorBranchSite {
            field_name,
            compared_literals: literals.clone(),
            line: line_of(node),
        });
    }
    if let Some(subject) = full_subject
        && literals.len() >= 2
    {
        unit.tag_switches.push(TagSwitchSite {
            subject,
            literals,
            line: line_of(node),
        });
    }
}

fn inspect_python_match(node: Node<'_>, bytes: &[u8], config: &ExprConfig, unit: &mut FileUnit) {
    let Some(subject) = node.child_by_field_name("subject") else {
        return;
    };
    let mut literals = Vec::new();
    if let Some(body) = node.child_by_field_name("body") {
        collect_match_arm_tag_literals(body, bytes, &mut literals);
    }
    if literals.len() >= 2 {
        unit.tag_switches.push(TagSwitchSite {
            subject: node_text(subject, bytes).trim().to_string(),
            literals: literals.clone(),
            line: line_of(node),
        });
    }
    if subject.kind() == "attribute"
        && let Some(attr) = subject.child_by_field_name("attribute")
    {
        let field_name = node_text(attr, bytes);
        if config.is_discriminator(field_name) && !literals.is_empty() {
            unit.discriminator_branches.push(DiscriminatorBranchSite {
                field_name: field_name.to_string(),
                compared_literals: literals,
                line: line_of(node),
            });
        }
    }
}

fn collect_match_arm_tag_literals(body: Node<'_>, bytes: &[u8], out: &mut Vec<String>) {
    let mut cursor = body.walk();
    for clause in body.named_children(&mut cursor) {
        if clause.kind() != "case_clause" {
            continue;
        }
        let mut pc = clause.walk();
        for child in clause.named_children(&mut pc) {
            if child.kind() == "case_pattern" {
                collect_scalar_case_tag_strings(child, bytes, out);
            }
        }
    }
}

fn collect_scalar_case_tag_strings(node: Node<'_>, bytes: &[u8], out: &mut Vec<String>) {
    if matches!(
        node.kind(),
        "list_pattern" | "tuple_pattern" | "dict_pattern" | "class_pattern" | "keyword_pattern"
    ) {
        return;
    }
    if let Some(s) = unquote_python_string(node, bytes) {
        out.push(s);
        return;
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect_scalar_case_tag_strings(child, bytes, out);
    }
}

fn collect_type_targets(node: Node<'_>, bytes: &[u8]) -> Vec<String> {
    match node.kind() {
        "identifier" => vec![node_text(node, bytes).to_string()],
        "attribute" => node
            .child_by_field_name("attribute")
            .map(|a| vec![node_text(a, bytes).to_string()])
            .unwrap_or_default(),
        "tuple" => {
            let mut out = Vec::new();
            let mut cursor = node.walk();
            for item in node.named_children(&mut cursor) {
                out.extend(collect_type_targets(item, bytes));
            }
            out
        }
        _ => Vec::new(),
    }
}

fn unwind_attribute_chain(node: Node<'_>, bytes: &[u8]) -> Option<Vec<String>> {
    let mut parts = Vec::new();
    let mut curr = node;
    while curr.kind() == "attribute" {
        let attr = curr.child_by_field_name("attribute")?;
        parts.push(node_text(attr, bytes).to_string());
        curr = curr.child_by_field_name("object")?;
    }
    if curr.kind() != "identifier" {
        return None;
    }
    parts.push(node_text(curr, bytes).to_string());
    parts.reverse();
    Some(parts)
}

fn collect_string_literals(node: Node<'_>, bytes: &[u8], out: &mut Vec<String>) {
    if let Some(s) = unquote_python_string(node, bytes) {
        out.push(s);
        return;
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect_string_literals(child, bytes, out);
    }
}

fn unquote_python_string(node: Node<'_>, bytes: &[u8]) -> Option<String> {
    let raw = (node.kind() == "string").then(|| node_text(node, bytes).trim())?;
    (!raw.starts_with("f\"") && !raw.starts_with("f'")).then(|| {
        raw.trim_start_matches(['r', 'b', 'u', 'R', 'B', 'U'])
            .trim_matches(['"', '\''])
            .to_string()
    })
}
