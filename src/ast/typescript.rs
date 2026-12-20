use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{Context, Result};
use tree_sitter::{Node, Parser};

use crate::ast::comments::parse_comment_metadata;
use crate::ast::contract::LanguageExtractor;
use crate::ast::member_walk::{ExprConfig, StringTables};
use crate::ast::typescript_expr::{collect_ts_string_tables, inspect_ts_expr, unquote_ts_string};
use crate::ast::typescript_members::{
    extract_ts_field, extract_ts_heritage_bases, extract_ts_method, line_of, node_text,
    record_ts_member_chain,
};
use crate::domain::code_graph::{
    FileUnit, ImportEdge, Language, MethodDef, TypeDef, TypeKind, strip_generics,
};
use crate::domain::manifest::ProjectMeta;

#[derive(Default)]
pub struct TypeScriptExtractor {
    expr_config: ExprConfig,
}

impl TypeScriptExtractor {
    pub fn from_project(project: &ProjectMeta) -> Self {
        Self {
            expr_config: ExprConfig::from_project(project),
        }
    }
}

impl LanguageExtractor for TypeScriptExtractor {
    fn supports(&self, path: &Path) -> bool {
        matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("ts" | "tsx")
        )
    }

    fn extract(&self, rel_path: &str, source: &str) -> Result<FileUnit> {
        let mut parser = Parser::new();
        let language = if rel_path.ends_with(".tsx") {
            tree_sitter_typescript::LANGUAGE_TSX.into()
        } else {
            tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()
        };
        parser
            .set_language(&language)
            .context("failed to load tree-sitter-typescript grammar")?;
        let tree = parser
            .parse(source, None)
            .context("tree-sitter failed to parse TypeScript source")?;

        let bytes = source.as_bytes();
        let mut unit = FileUnit {
            rel_path: rel_path.to_string(),
            language: Language::TypeScript,
            module_path: Some(strip_ts_extension(rel_path).to_string()),
            line_count: source.lines().count(),
            imports: Vec::new(),
            types: Vec::new(),
            top_level_functions: Vec::new(),
            top_level_fn_param_types: Vec::new(),
            imported_aliases: BTreeSet::new(),
            inline_suppressions: Vec::new(),
            arconis_backlinks: Vec::new(),
            type_checks: Vec::new(),
            discriminator_branches: Vec::new(),
            tag_switches: Vec::new(),
            registry_lookups: Vec::new(),
            call_sites: Vec::new(),
            attribute_chains: Vec::new(),
            catalogue_instantiations: Vec::new(),
            stated_records: Vec::new(),
            identifiers: BTreeSet::new(),
        };

        let root = tree.root_node();
        let tables = collect_ts_string_tables(root, bytes, &self.expr_config);
        walk_ts_nodes(root, rel_path, bytes, &tables, &mut unit);
        Ok(unit)
    }
}

fn strip_ts_extension(path: &str) -> &str {
    for ext in [".d.ts", ".tsx", ".ts", ".jsx", ".js", ".mjs"] {
        if let Some(stripped) = path.strip_suffix(ext) {
            return stripped;
        }
    }
    path
}

fn walk_ts_nodes(
    node: Node<'_>,
    rel_path: &str,
    bytes: &[u8],
    tables: &StringTables<'_>,
    unit: &mut FileUnit,
) {
    match node.kind() {
        "comment" => {
            parse_comment_metadata(
                node_text(node, bytes),
                line_of(node),
                &mut unit.inline_suppressions,
                &mut unit.arconis_backlinks,
            );
            return;
        }
        "import_statement" | "export_statement" => {
            extract_ts_static_import(node, rel_path, bytes, unit);
        }
        "class_declaration"
        | "abstract_class_declaration"
        | "interface_declaration"
        | "enum_declaration" => extract_ts_type(node, bytes, &mut unit.types),
        "function_declaration" => extract_ts_function(node, bytes, unit),
        "identifier" | "type_identifier" | "property_identifier" => {
            let txt = node_text(node, bytes);
            if !txt.is_empty() {
                unit.identifiers.insert(txt.to_string());
            }
        }
        "member_expression" => record_ts_member_chain(node, bytes, &mut unit.attribute_chains),
        "call_expression" => {
            extract_ts_dynamic_import(node, rel_path, bytes, &mut unit.imports);
            inspect_ts_expr(node, bytes, tables, unit);
        }
        _ => inspect_ts_expr(node, bytes, tables, unit),
    }

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.is_named() || child.kind() == "comment" {
            walk_ts_nodes(child, rel_path, bytes, tables, unit);
        }
    }
}

fn extract_ts_static_import(node: Node<'_>, rel_path: &str, bytes: &[u8], unit: &mut FileUnit) {
    let Some(src) = node.child_by_field_name("source") else {
        return;
    };
    let full = node_text(node, bytes).trim_start();
    let is_type_only = full.starts_with("import type ") || full.starts_with("export type ");
    let raw = node_text(src, bytes).trim_matches(['"', '\'']).to_string();
    let resolved_module = resolve_ts_specifier(rel_path, &raw);
    let imported_names = collect_ts_imported_names(node, bytes, &mut unit.imported_aliases);
    unit.imports.push(ImportEdge {
        raw_target: raw,
        resolved_module,
        imported_names,
        line: line_of(node),
        is_type_only,
    });
}

fn extract_ts_dynamic_import(
    node: Node<'_>,
    rel_path: &str,
    bytes: &[u8],
    imports: &mut Vec<ImportEdge>,
) {
    let Some(func) = node.child_by_field_name("function") else {
        return;
    };
    let is_dyn = func.kind() == "import" || node_text(func, bytes).trim() == "require";
    if !is_dyn {
        return;
    }
    let Some(args) = node.child_by_field_name("arguments") else {
        return;
    };
    let Some(first) = args.named_child(0) else {
        return;
    };
    let Some(raw) = unquote_ts_string(first, bytes) else {
        return;
    };
    imports.push(ImportEdge {
        resolved_module: resolve_ts_specifier(rel_path, &raw),
        raw_target: raw,
        imported_names: Vec::new(),
        line: line_of(node),
        is_type_only: false,
    });
}

fn resolve_ts_specifier(rel_path: &str, spec: &str) -> String {
    if !spec.starts_with("./") && !spec.starts_with("../") {
        return strip_ts_extension(spec).to_string();
    }
    let base_dir = rel_path.rsplit_once('/').map_or("", |(dir, _)| dir);
    let mut stack: Vec<&str> = base_dir.split('/').filter(|s| !s.is_empty()).collect();
    for seg in strip_ts_extension(spec).split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                stack.pop();
            }
            other => stack.push(other),
        }
    }
    stack.join("/")
}

fn collect_ts_imported_names(
    import_node: Node<'_>,
    bytes: &[u8],
    aliases: &mut BTreeSet<String>,
) -> Vec<String> {
    let mut names = Vec::new();
    collect_import_clause_nodes(import_node, bytes, &mut names, aliases);
    names
}

fn collect_import_clause_nodes(
    node: Node<'_>,
    bytes: &[u8],
    names: &mut Vec<String>,
    aliases: &mut BTreeSet<String>,
) {
    match node.kind() {
        "import_specifier" | "export_specifier" => {
            if let Some(name_node) = node.child_by_field_name("name") {
                let n = node_text(name_node, bytes).trim();
                if !n.is_empty() {
                    names.push(n.to_string());
                }
            }
            return;
        }
        "namespace_import" => {
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                if child.kind() == "identifier" {
                    aliases.insert(node_text(child, bytes).trim().to_string());
                }
            }
            return;
        }
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect_import_clause_nodes(child, bytes, names, aliases);
    }
}

fn extract_ts_type(node: Node<'_>, bytes: &[u8], types: &mut Vec<TypeDef>) {
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let kind = match node.kind() {
        "interface_declaration" => TypeKind::Protocol,
        "enum_declaration" => TypeKind::Enum,
        _ => TypeKind::Class,
    };
    let is_abstract = matches!(
        node.kind(),
        "interface_declaration" | "abstract_class_declaration"
    );
    let bases = extract_ts_heritage_bases(node, bytes);
    let members = extract_ts_body_members(node, bytes);
    let is_explicit_frozen = kind != TypeKind::Class || members.all_readonly;

    types.push(TypeDef {
        name: node_text(name_node, bytes).to_string(),
        kind,
        line: line_of(node),
        bases,
        decorators: Vec::new(),
        is_explicit_frozen,
        is_dataclass: false,
        is_abstract,
        declared_fields: members.fields,
        mutable_default_fields: members.mutable_fields,
        methods: members.methods,
    });
}

struct TsBodyMembers {
    fields: Vec<String>,
    mutable_fields: Vec<String>,
    all_readonly: bool,
    methods: Vec<MethodDef>,
}

impl TsBodyMembers {
    fn record_field(
        &mut self,
        member_kind: &str,
        info: crate::ast::typescript_members::TsFieldInfo,
    ) {
        if member_kind == "public_field_definition" {
            if !info.is_readonly {
                self.all_readonly = false;
            }
            if info.has_mutable_container {
                self.mutable_fields.push(info.name.clone());
            }
        }
        self.fields.push(info.name);
    }
}

fn extract_ts_body_members(type_node: Node<'_>, bytes: &[u8]) -> TsBodyMembers {
    let mut out = TsBodyMembers {
        fields: Vec::new(),
        mutable_fields: Vec::new(),
        all_readonly: true,
        methods: Vec::new(),
    };
    let Some(body) = type_node.child_by_field_name("body") else {
        return out;
    };
    let mut cursor = body.walk();
    for member in body.named_children(&mut cursor) {
        match member.kind() {
            "public_field_definition" | "property_signature" => {
                if let Some(info) = extract_ts_field(member, bytes) {
                    out.record_field(member.kind(), info);
                }
            }
            "method_definition" | "method_signature" | "abstract_method_signature" => {
                if let Some(m) = extract_ts_method(member, bytes) {
                    out.methods.push(m);
                }
            }
            _ => {}
        }
    }
    out
}

fn extract_ts_function(node: Node<'_>, bytes: &[u8], unit: &mut FileUnit) {
    let is_top_level = node
        .parent()
        .is_some_and(|p| matches!(p.kind(), "program" | "export_statement"));
    if !is_top_level {
        return;
    }
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let fn_name = node_text(name_node, bytes).to_string();
    unit.top_level_functions.push(fn_name.clone());
    let Some(params) = node.child_by_field_name("parameters") else {
        return;
    };
    let mut cursor = params.walk();
    for param in params.named_children(&mut cursor) {
        if let Some(type_ann) = param.child_by_field_name("type") {
            let clean = strip_generics(node_text(type_ann, bytes).trim_start_matches(':').trim());
            if !clean.is_empty() {
                unit.top_level_fn_param_types
                    .push((fn_name.clone(), clean.to_string()));
            }
        }
    }
}
