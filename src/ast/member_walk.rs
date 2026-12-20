use std::collections::{BTreeMap, BTreeSet};

use tree_sitter::Node;

use crate::domain::code_graph::{
    AttributeChainSite, DiscriminatorBranchSite, FileUnit, MethodDef, RegistryLookupSite,
    StatedRecord, TagSwitchSite, strip_generics,
};
use crate::domain::manifest::{
    ProjectMeta, default_discriminator_fields, default_registry_identifiers,
};

#[derive(Debug, Clone)]
pub struct ExprConfig {
    pub discriminator_fields: BTreeSet<String>,
    pub registry_identifiers: Vec<String>,
}

impl Default for ExprConfig {
    fn default() -> Self {
        Self {
            discriminator_fields: default_discriminator_fields().into_iter().collect(),
            registry_identifiers: default_registry_identifiers(),
        }
    }
}

impl ExprConfig {
    pub fn from_project(project: &ProjectMeta) -> Self {
        Self {
            discriminator_fields: project.discriminator_fields.iter().cloned().collect(),
            registry_identifiers: project.registry_identifiers.clone(),
        }
    }

    pub fn is_discriminator(&self, field_name: &str) -> bool {
        self.discriminator_fields.contains(field_name)
    }

    pub fn matches_registry(&self, container: &str) -> bool {
        self.registry_identifiers
            .iter()
            .any(|id| container.contains(id.as_str()))
    }

    pub fn record_tag_and_discriminator(
        &self,
        subject: String,
        field_name: Option<&str>,
        literals: Vec<String>,
        line: usize,
        unit: &mut FileUnit,
    ) {
        if let Some(fname) = field_name
            && self.is_discriminator(fname)
            && !literals.is_empty()
        {
            unit.discriminator_branches.push(DiscriminatorBranchSite {
                field_name: fname.to_string(),
                compared_literals: literals.clone(),
                line,
            });
        }
        if literals.len() >= 2 {
            unit.tag_switches.push(TagSwitchSite {
                subject,
                literals,
                line,
            });
        }
    }

    pub fn record_table_lookup(
        &self,
        lookup: TableLookup<'_>,
        dicts: &BTreeMap<String, Vec<String>>,
        unit: &mut FileUnit,
    ) {
        if lookup.in_method
            && self.matches_registry(lookup.container)
            && let Some(lit) = lookup.literal_key
        {
            unit.registry_lookups.push(RegistryLookupSite {
                expression: lookup.expression,
                key_literal: lit,
                line: lookup.line,
            });
            return;
        }
        if let Some((subj, field_name)) = lookup.field_subject
            && let Some(keys) = dicts.get(lookup.container)
        {
            self.record_tag_and_discriminator(
                subj,
                Some(&field_name),
                keys.clone(),
                lookup.line,
                unit,
            );
        }
    }

    pub fn record_chained_if_tags(
        &self,
        node: Node<'_>,
        if_kind: &str,
        mut collect_cond: impl FnMut(Node<'_>, &mut BTreeMap<(String, String), BTreeSet<String>>),
        unit: &mut FileUnit,
    ) {
        if node.parent().is_some_and(|p| p.kind() == "else_clause") {
            return;
        }
        let mut by_subject: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
        let mut branches = 0usize;
        let mut curr = Some(node);
        while let Some(if_node) = curr {
            branches += 1;
            if let Some(cond) = if_node.child_by_field_name("condition") {
                collect_cond(cond, &mut by_subject);
            }
            curr = if_node
                .child_by_field_name("alternative")
                .and_then(|alt| alt.named_child(0))
                .filter(|n| n.kind() == if_kind);
        }
        if branches < 2 {
            return;
        }
        for ((subj, field), lits) in by_subject {
            if lits.len() >= 2 {
                self.record_tag_and_discriminator(
                    subj,
                    Some(&field),
                    lits.into_iter().collect(),
                    line_of(node),
                    unit,
                );
            }
        }
    }
}

pub struct StringTables<'a> {
    pub sets: BTreeMap<String, Vec<String>>,
    pub dicts: BTreeMap<String, Vec<String>>,
    pub config: &'a ExprConfig,
}

pub type LiteralExtractor = fn(Node<'_>, &[u8]) -> Option<String>;
pub type SubjectExtractor = fn(Node<'_>, &[u8]) -> Option<(String, String)>;

pub struct LookupSyntax {
    pub method_kinds: &'static [&'static str],
    pub type_kinds: &'static [&'static str],
    pub extract_literal: LiteralExtractor,
    pub extract_subject: SubjectExtractor,
}

impl StringTables<'_> {
    pub fn record_lookup(
        &self,
        syntax: &LookupSyntax,
        nodes: (Node<'_>, Node<'_>, Option<Node<'_>>),
        bytes: &[u8],
        unit: &mut FileUnit,
    ) {
        let (expr_node, container_node, Some(key_node)) = nodes else {
            return;
        };
        self.config.record_table_lookup(
            TableLookup {
                container: node_text(container_node, bytes).trim(),
                expression: node_text(expr_node, bytes).trim().to_string(),
                line: line_of(expr_node),
                in_method: is_inside_method_ancestor(
                    expr_node,
                    syntax.method_kinds,
                    syntax.type_kinds,
                ),
                literal_key: (syntax.extract_literal)(key_node, bytes),
                field_subject: (syntax.extract_subject)(key_node, bytes),
            },
            &self.dicts,
            unit,
        );
    }

    pub fn record_set_membership(
        &self,
        nodes: (Node<'_>, Node<'_>, Option<(String, String)>),
        inline_extract: impl FnOnce(Node<'_>) -> Option<Vec<String>>,
        bytes: &[u8],
        unit: &mut FileUnit,
    ) {
        let (call_node, recv_node, Some((subj, field_name))) = nodes else {
            return;
        };
        let literals = if recv_node.kind() == "identifier" {
            self.sets.get(node_text(recv_node, bytes).trim()).cloned()
        } else {
            inline_extract(recv_node)
        };
        if let Some(items) = literals {
            self.config.record_tag_and_discriminator(
                subj,
                Some(&field_name),
                items,
                line_of(call_node),
                unit,
            );
        }
    }
}

pub struct TableLookup<'a> {
    pub container: &'a str,
    pub expression: String,
    pub line: usize,
    pub in_method: bool,
    pub literal_key: Option<String>,
    pub field_subject: Option<(String, String)>,
}

pub fn extract_kv_pair_keys(
    list: Node<'_>,
    list_kind: &str,
    pair_kind: &str,
    unquote: fn(Node<'_>, &[u8]) -> Option<String>,
    bytes: &[u8],
) -> Option<Vec<String>> {
    if list.kind() != list_kind {
        return None;
    }
    let mut keys = Vec::new();
    let mut cursor = list.walk();
    for entry in list.named_children(&mut cursor) {
        if entry.kind() != pair_kind {
            return None;
        }
        let k = entry.named_child(0)?;
        keys.push(unquote(k, bytes)?);
    }
    (keys.len() >= 2).then_some(keys)
}

pub fn collect_stated_record(
    node: Node<'_>,
    callee_field: &str,
    logic_kinds: &[&str],
    bytes: &[u8],
    unit: &mut FileUnit,
) {
    let (start, end) = (node.start_position().row, node.end_position().row);
    if start == end || subtree_has_kind(node, logic_kinds) {
        return;
    }
    let Some(callee) = node.child_by_field_name(callee_field) else {
        return;
    };
    let builds = strip_generics(node_text(callee, bytes)).trim();
    if !builds.is_empty() {
        unit.stated_records.push(StatedRecord {
            builds: builds.to_string(),
            lines: (start + 1, end + 1),
        });
    }
}

fn subtree_has_kind(node: Node<'_>, kinds: &[&str]) -> bool {
    let mut cursor = node.walk();
    kinds.contains(&node.kind())
        || node
            .children(&mut cursor)
            .any(|c| subtree_has_kind(c, kinds))
}

pub fn is_inside_method_ancestor(
    mut node: Node<'_>,
    method_kinds: &[&str],
    type_kinds: &[&str],
) -> bool {
    let mut saw_fn = false;
    while let Some(parent) = node.parent() {
        let kind = parent.kind();
        if method_kinds.contains(&kind) {
            saw_fn = true;
        } else if saw_fn && type_kinds.contains(&kind) {
            return true;
        }
        node = parent;
    }
    false
}

pub struct MemberSyntaxSpec {
    pub self_keyword: &'static str,
    pub member_kind: &'static str,
    pub object_field: &'static str,
    pub property_field: &'static str,
    pub assign_kinds: &'static [&'static str],
    pub mutators: &'static [&'static str],
}

pub fn node_text<'a>(node: Node<'_>, bytes: &'a [u8]) -> &'a str {
    node.utf8_text(bytes).unwrap_or("")
}

pub fn line_of(node: Node<'_>) -> usize {
    node.start_position().row + 1
}

impl MemberSyntaxSpec {
    pub fn walk_self_usage(&self, node: Node<'_>, bytes: &[u8], method: &mut MethodDef) {
        let kind = node.kind();
        if self.assign_kinds.contains(&kind) {
            if let Some(left) = node.child_by_field_name("left")
                && let Some(field) = self.root_self_member(left, bytes)
            {
                method.mutated_self_fields.insert(field);
            }
        } else if kind == "call_expression" {
            self.inspect_self_call(node, bytes, method);
        } else if kind == self.member_kind
            && !is_callee_of_call(node)
            && let Some(field) = self.direct_self_member(node, bytes)
        {
            method.read_self_members.insert(field);
        }

        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            self.walk_self_usage(child, bytes, method);
        }
    }

    fn inspect_self_call(&self, node: Node<'_>, bytes: &[u8], method: &mut MethodDef) {
        let Some(func) = node.child_by_field_name("function") else {
            return;
        };
        if let Some(called) = self.direct_self_member(func, bytes) {
            method.called_self_methods.insert(called);
            return;
        }
        if func.kind() == self.member_kind
            && let Some(obj) = func.child_by_field_name(self.object_field)
            && let Some(prop) = func.child_by_field_name(self.property_field)
            && let Some(field) = self.direct_self_member(obj, bytes)
        {
            let op = node_text(prop, bytes);
            if self.mutators.contains(&op) {
                method.mutated_self_fields.insert(field.clone());
                method.read_self_members.insert(field);
            }
        }
    }

    pub fn direct_self_member(&self, node: Node<'_>, bytes: &[u8]) -> Option<String> {
        if node.kind() != self.member_kind {
            return None;
        }
        let obj = node.child_by_field_name(self.object_field)?;
        let is_self =
            obj.kind() == self.self_keyword || node_text(obj, bytes).trim() == self.self_keyword;
        if !is_self {
            return None;
        }
        let prop = node.child_by_field_name(self.property_field)?;
        let name = node_text(prop, bytes).trim();
        (!name.is_empty()).then(|| name.to_string())
    }

    fn root_self_member(&self, mut node: Node<'_>, bytes: &[u8]) -> Option<String> {
        while matches!(node.kind(), "index_expression" | "subscript_expression") {
            node = node.named_child(0)?;
        }
        self.direct_self_member(node, bytes)
    }

    pub fn record_member_chain(
        &self,
        node: Node<'_>,
        bytes: &[u8],
        out: &mut Vec<AttributeChainSite>,
    ) {
        if !self.is_topmost_data_member(node) {
            return;
        }
        let Some(segments) = self.unwind_chain(node, bytes) else {
            return;
        };
        let effective: Vec<String> =
            if segments.first().map(String::as_str) == Some(self.self_keyword) {
                segments.into_iter().skip(1).collect()
            } else {
                segments
            };
        if effective.len() >= 3 {
            out.push(AttributeChainSite {
                expression: node_text(node, bytes).to_string(),
                segments: effective,
                line: line_of(node),
            });
        }
    }

    fn is_topmost_data_member(&self, node: Node<'_>) -> bool {
        if is_callee_of_call(node) {
            return false;
        }
        let Some(parent) = node.parent() else {
            return true;
        };
        if parent.kind() != self.member_kind {
            return true;
        }
        is_callee_of_call(parent)
    }

    fn unwind_chain(&self, node: Node<'_>, bytes: &[u8]) -> Option<Vec<String>> {
        let mut parts = Vec::new();
        let mut curr = node;
        while curr.kind() == self.member_kind {
            let prop = curr.child_by_field_name(self.property_field)?;
            parts.push(node_text(prop, bytes).to_string());
            curr = curr.child_by_field_name(self.object_field)?;
        }
        if curr.kind() != "identifier" && curr.kind() != self.self_keyword {
            return None;
        }
        parts.push(node_text(curr, bytes).to_string());
        parts.reverse();
        Some(parts)
    }
}

fn is_callee_of_call(node: Node<'_>) -> bool {
    node.parent().is_some_and(|p| {
        p.kind() == "call_expression" && p.child_by_field_name("function") == Some(node)
    })
}
