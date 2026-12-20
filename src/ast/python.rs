use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{Context, Result};
use tree_sitter::{Node, Parser};

use crate::ast::contract::LanguageExtractor;
use crate::ast::member_walk::ExprConfig;
use crate::ast::python_expr::{ModuleStringTables, walk_expressions_and_comments};
use crate::ast::python_types::{collect_decorators, extract_class};
use crate::domain::code_graph::{FileUnit, ImportEdge, Language, strip_generics};
use crate::domain::manifest::ProjectMeta;

pub struct PythonExtractor {
    python_roots: Vec<String>,
    expr_config: ExprConfig,
}

impl PythonExtractor {
    pub fn new(python_roots: Vec<String>) -> Self {
        Self {
            python_roots,
            expr_config: ExprConfig::default(),
        }
    }

    pub fn from_project(project: &ProjectMeta) -> Self {
        Self {
            python_roots: project.python_roots.clone(),
            expr_config: ExprConfig::from_project(project),
        }
    }

    pub fn derive_module_path(&self, rel_path: &str) -> Option<String> {
        let mut matched_suffix = None;
        for root in &self.python_roots {
            let prefix = format!("{}/", root.trim_end_matches('/'));
            if let Some(rest) = rel_path.strip_prefix(&prefix) {
                matched_suffix = Some(rest);
                break;
            }
        }
        let suffix = matched_suffix.unwrap_or(rel_path);
        let without_ext = suffix
            .strip_suffix(".pyi")
            .or_else(|| suffix.strip_suffix(".py"))?;
        let parts: Vec<&str> = without_ext.split('/').filter(|s| !s.is_empty()).collect();
        if parts.is_empty() {
            return None;
        }
        if parts.last() == Some(&"__init__") {
            (parts.len() > 1).then(|| parts[..parts.len() - 1].join("."))
        } else {
            Some(parts.join("."))
        }
    }
}

impl LanguageExtractor for PythonExtractor {
    fn supports(&self, path: &Path) -> bool {
        matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("py" | "pyi")
        )
    }

    fn extract(&self, rel_path: &str, source: &str) -> Result<FileUnit> {
        let mut parser = Parser::new();
        let language = tree_sitter_python::LANGUAGE.into();
        parser
            .set_language(&language)
            .context("failed to load tree-sitter-python grammar")?;
        let tree = parser
            .parse(source, None)
            .context("tree-sitter failed to parse Python source")?;

        let module_path = self.derive_module_path(rel_path);
        let is_init = rel_path.ends_with("/__init__.py") || rel_path == "__init__.py";
        let bytes = source.as_bytes();

        let mut unit = FileUnit {
            rel_path: rel_path.to_string(),
            language: Language::Python,
            module_path: module_path.clone(),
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

        let ctx = ModuleCtx {
            current_module: module_path.as_deref(),
            is_package_init: is_init,
            in_type_checking: false,
        };
        let root = tree.root_node();
        let tables = ModuleStringTables::collect(root, bytes, &self.expr_config);
        extract_top_level(root, bytes, ctx, &mut unit);
        walk_expressions_and_comments(root, bytes, &tables, &mut unit);

        Ok(unit)
    }
}

#[derive(Clone, Copy)]
struct ModuleCtx<'a> {
    current_module: Option<&'a str>,
    is_package_init: bool,
    in_type_checking: bool,
}

fn node_text<'a>(node: Node<'_>, bytes: &'a [u8]) -> &'a str {
    node.utf8_text(bytes).unwrap_or("")
}

fn line_of(node: Node<'_>) -> usize {
    node.start_position().row + 1
}

fn extract_top_level(parent: Node<'_>, bytes: &[u8], ctx: ModuleCtx<'_>, unit: &mut FileUnit) {
    let mut cursor = parent.walk();
    for child in parent.named_children(&mut cursor) {
        match child.kind() {
            "import_statement" => {
                extract_import_statement(
                    child,
                    bytes,
                    ctx.in_type_checking,
                    &mut unit.imports,
                    &mut unit.imported_aliases,
                );
            }
            "import_from_statement" => {
                extract_import_from(
                    child,
                    bytes,
                    ctx,
                    &mut unit.imports,
                    &mut unit.imported_aliases,
                );
            }
            "if_statement" => handle_top_level_if(child, bytes, ctx, unit),
            "class_definition" => {
                if let Some(ty) = extract_class(child, &[], bytes) {
                    unit.types.push(ty);
                }
                extract_nested_imports(child, bytes, ctx, unit);
            }
            "decorated_definition" => {
                handle_decorated_top_level(child, bytes, unit);
                extract_nested_imports(child, bytes, ctx, unit);
            }
            "function_definition" => {
                record_top_level_function(child, bytes, unit);
                extract_nested_imports(child, bytes, ctx, unit);
            }
            "type_alias_statement" => {
                if let Some(left) = child.child_by_field_name("left") {
                    let name = strip_generics(node_text(left, bytes));
                    if !name.is_empty() {
                        unit.identifiers.insert(name.to_string());
                    }
                }
            }
            _ => extract_nested_imports(child, bytes, ctx, unit),
        }
    }
}

fn handle_top_level_if(node: Node<'_>, bytes: &[u8], ctx: ModuleCtx<'_>, unit: &mut FileUnit) {
    let is_tc = node.child_by_field_name("condition").is_some_and(|c| {
        let txt = node_text(c, bytes).trim();
        txt == "TYPE_CHECKING" || txt.ends_with(".TYPE_CHECKING")
    });
    if let Some(body) = node.child_by_field_name("consequence") {
        let next = ModuleCtx {
            in_type_checking: ctx.in_type_checking || is_tc,
            ..ctx
        };
        extract_top_level(body, bytes, next, unit);
    }
}

fn handle_decorated_top_level(node: Node<'_>, bytes: &[u8], unit: &mut FileUnit) {
    let decorators = collect_decorators(node, bytes);
    let Some(def) = node.child_by_field_name("definition") else {
        return;
    };
    match def.kind() {
        "class_definition" => {
            if let Some(ty) = extract_class(def, &decorators, bytes) {
                unit.types.push(ty);
            }
        }
        "function_definition" => record_top_level_function(def, bytes, unit),
        _ => {}
    }
}

fn record_top_level_function(node: Node<'_>, bytes: &[u8], unit: &mut FileUnit) {
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let fn_name = node_text(name_node, bytes).trim().to_string();
    unit.top_level_functions.push(fn_name.clone());
    let Some(params) = node.child_by_field_name("parameters") else {
        return;
    };
    let mut cursor = params.walk();
    for param in params.named_children(&mut cursor) {
        if let Some(ty_node) = param.child_by_field_name("type") {
            let clean = strip_generics(node_text(ty_node, bytes).trim());
            if !clean.is_empty() {
                unit.top_level_fn_param_types
                    .push((fn_name.clone(), clean.to_string()));
            }
        }
    }
}

fn extract_nested_imports(node: Node<'_>, bytes: &[u8], ctx: ModuleCtx<'_>, unit: &mut FileUnit) {
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        match child.kind() {
            "import_statement" => extract_import_statement(
                child,
                bytes,
                ctx.in_type_checking,
                &mut unit.imports,
                &mut unit.imported_aliases,
            ),
            "import_from_statement" => extract_import_from(
                child,
                bytes,
                ctx,
                &mut unit.imports,
                &mut unit.imported_aliases,
            ),
            _ => extract_nested_imports(child, bytes, ctx, unit),
        }
    }
}

fn extract_import_statement(
    node: Node<'_>,
    bytes: &[u8],
    is_type_only: bool,
    imports: &mut Vec<ImportEdge>,
    aliases: &mut BTreeSet<String>,
) {
    let mut cursor = node.walk();
    for name_node in node.children_by_field_name("name", &mut cursor) {
        let (target, bound) = match name_node.kind() {
            "aliased_import" => {
                let t = name_node
                    .child_by_field_name("name")
                    .map(|n| node_text(n, bytes))
                    .unwrap_or("");
                let a = name_node
                    .child_by_field_name("alias")
                    .map(|n| node_text(n, bytes))
                    .unwrap_or(t);
                (t, a)
            }
            _ => {
                let t = node_text(name_node, bytes);
                let root = t.split('.').next().unwrap_or(t);
                (t, root)
            }
        };
        if !bound.is_empty() {
            aliases.insert(bound.to_string());
        }
        if !target.is_empty() {
            imports.push(ImportEdge {
                raw_target: target.to_string(),
                resolved_module: target.to_string(),
                imported_names: Vec::new(),
                line: line_of(node),
                is_type_only,
            });
        }
    }
}

fn extract_import_from(
    node: Node<'_>,
    bytes: &[u8],
    ctx: ModuleCtx<'_>,
    imports: &mut Vec<ImportEdge>,
    aliases: &mut BTreeSet<String>,
) {
    let raw_module = node
        .child_by_field_name("module_name")
        .map(|n| node_text(n, bytes).trim())
        .unwrap_or("");
    let mut imported_names = Vec::new();
    let mut cursor = node.walk();
    for item in node.children_by_field_name("name", &mut cursor) {
        let (sym, bound) = match item.kind() {
            "aliased_import" => {
                let s = item
                    .child_by_field_name("name")
                    .map(|n| node_text(n, bytes))
                    .unwrap_or("");
                let a = item
                    .child_by_field_name("alias")
                    .map(|n| node_text(n, bytes))
                    .unwrap_or(s);
                (s, a)
            }
            _ => {
                let s = node_text(item, bytes);
                (s, s)
            }
        };
        if !bound.is_empty() {
            aliases.insert(bound.to_string());
        }
        if !sym.is_empty() {
            imported_names.push(sym.to_string());
        }
    }
    let resolved =
        resolve_relative_python_module(raw_module, ctx.current_module, ctx.is_package_init);
    imports.push(ImportEdge {
        raw_target: raw_module.to_string(),
        resolved_module: resolved,
        imported_names,
        line: line_of(node),
        is_type_only: ctx.in_type_checking,
    });
}

fn resolve_relative_python_module(
    raw_module: &str,
    current_module: Option<&str>,
    is_package_init: bool,
) -> String {
    let dots = raw_module.chars().take_while(|&c| c == '.').count();
    if dots == 0 {
        return raw_module.to_string();
    }
    let Some(curr) = current_module else {
        return raw_module.to_string();
    };
    let mut parts: Vec<&str> = curr.split('.').collect();
    let pops = if is_package_init {
        dots.saturating_sub(1)
    } else {
        dots
    };
    for _ in 0..pops {
        parts.pop();
    }
    let remainder = &raw_module[dots..];
    if !remainder.is_empty() {
        parts.extend(remainder.split('.'));
    }
    parts.join(".")
}
