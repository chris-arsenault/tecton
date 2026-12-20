use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Result, bail};
use serde::Serialize;

use crate::ast::WorkspaceScanner;
use crate::domain::code_graph::{CodeGraph, FileUnit};
use crate::domain::manifest::Manifest;
use crate::domain::matcher::CompiledComponentMatcher;

#[derive(Serialize)]
struct InspectTypeSummary {
    file: String,
    name: String,
    kind: String,
    line: usize,
    bases: Vec<String>,
    transitively_frozen: bool,
    methods: usize,
    override_methods: usize,
    stateful_lcom4: usize,
}

pub fn collect_component_edges(
    matcher: &CompiledComponentMatcher,
    graph: &CodeGraph,
) -> BTreeMap<String, BTreeSet<String>> {
    let mut edges: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (file, unit) in &graph.files {
        let Some(src) = matcher.owner_of(file) else {
            continue;
        };
        for imp in &unit.imports {
            for dst_file in graph.resolve_import_target_file(imp) {
                if let Some(dst) = matcher.owner_of(dst_file)
                    && dst != src
                {
                    edges
                        .entry(src.to_string())
                        .or_default()
                        .insert(dst.to_string());
                }
            }
        }
    }
    edges
}

pub fn cmd_inspect(
    repo_root: &Path,
    manifest: &Manifest,
    target: &str,
    as_json: bool,
) -> Result<i32> {
    let scanner = WorkspaceScanner::from_manifest(manifest);
    let graph = scanner.scan(repo_root, manifest)?;
    let matcher = CompiledComponentMatcher::compile(manifest)?;
    let matching_files = select_inspect_files(manifest, &matcher, &graph, target);
    if matching_files.is_empty() {
        bail!("no component or scanned source file matched '{target}'");
    }

    let (types, keys) = summarize_inspected_units(&graph, &matching_files);
    if as_json {
        println!("{}", serde_json::to_string_pretty(&types)?);
        return Ok(0);
    }
    print_inspect_report(target, matching_files.len(), &types, &keys);
    Ok(0)
}

fn select_inspect_files<'a>(
    manifest: &Manifest,
    matcher: &CompiledComponentMatcher,
    graph: &'a CodeGraph,
    target: &str,
) -> Vec<&'a FileUnit> {
    let clean = target.trim_start_matches("./");
    if manifest.components.contains_key(target) {
        graph
            .files
            .values()
            .filter(|u| matcher.owner_of(&u.rel_path) == Some(target))
            .collect()
    } else {
        graph
            .files
            .values()
            .filter(|u| u.rel_path == clean || u.rel_path.ends_with(&format!("/{clean}")))
            .collect()
    }
}

fn summarize_inspected_units(
    graph: &CodeGraph,
    files: &[&FileUnit],
) -> (Vec<InspectTypeSummary>, Vec<String>) {
    let mut types = Vec::new();
    let mut keys = Vec::new();
    for unit in files {
        for entry in &unit.catalogue_instantiations {
            keys.push(format!("{}('{}')", entry.type_name, entry.key_literal));
        }
        for ty in &unit.types {
            types.push(InspectTypeSummary {
                file: unit.rel_path.clone(),
                name: ty.name.clone(),
                kind: format!("{:?}", ty.kind),
                line: ty.line,
                bases: ty.bases.clone(),
                transitively_frozen: graph.is_transitively_frozen(unit, ty),
                methods: ty.methods.len(),
                override_methods: ty.methods.iter().filter(|m| m.has_override_marker).count(),
                stateful_lcom4: CodeGraph::stateful_lcom4(ty).len(),
            });
        }
    }
    (types, keys)
}

fn print_inspect_report(
    target: &str,
    file_count: usize,
    types: &[InspectTypeSummary],
    keys: &[String],
) {
    println!(
        "AST Inspection for '{target}' ({file_count} file(s), {} type(s)):",
        types.len()
    );
    for t in types {
        let base_str = if t.bases.is_empty() {
            String::new()
        } else {
            format!("({})", t.bases.join(", "))
        };
        println!(
            "  {}:{}  {}{} [{}]  frozen={}  methods={} (@override={})  stateful_lcom4={}",
            t.file,
            t.line,
            t.name,
            base_str,
            t.kind,
            t.transitively_frozen,
            t.methods,
            t.override_methods,
            t.stateful_lcom4
        );
    }
    if !keys.is_empty() {
        println!(
            "\nHarvested polymorphic catalogue keys ({}):\n  {}",
            keys.len(),
            keys.join(", ")
        );
    }
}

#[derive(Serialize)]
struct GraphEdgeRow {
    from: String,
    to: String,
    status: &'static str,
}

pub fn cmd_graph(
    repo_root: &Path,
    manifest: &Manifest,
    focus: Option<&str>,
    as_json: bool,
) -> Result<i32> {
    let scanner = WorkspaceScanner::from_manifest(manifest);
    let graph = scanner.scan(repo_root, manifest)?;
    let matcher = CompiledComponentMatcher::compile(manifest)?;
    let observed = collect_component_edges(&matcher, &graph);
    let rows = build_graph_rows(manifest, &observed, focus);

    if as_json {
        println!("{}", serde_json::to_string_pretty(&rows)?);
        return Ok(0);
    }
    for r in &rows {
        println!("  {:<28} -> {:<28} [{}]", r.from, r.to, r.status);
    }
    Ok(0)
}

fn build_graph_rows(
    manifest: &Manifest,
    observed: &BTreeMap<String, BTreeSet<String>>,
    focus: Option<&str>,
) -> Vec<GraphEdgeRow> {
    let mut rows = Vec::new();
    for (src_id, src_comp) in &manifest.components {
        let src_role = &manifest.roles[&src_comp.role];
        for (dst_id, dst_comp) in &manifest.components {
            if src_id == dst_id || focus.is_some_and(|f| src_id != f && dst_id != f) {
                continue;
            }
            let is_obs = observed.get(src_id).is_some_and(|s| s.contains(dst_id));
            let is_exp = src_comp.may_depend_on.contains(dst_id);
            let is_allowed = !src_comp.forbid_depend_on.contains(dst_id)
                && (is_exp
                    || src_role
                        .allows_role_dependency(&dst_comp.role, &manifest.roles[&dst_comp.role]));
            if let Some(status) = classify_graph_edge(is_obs, is_allowed, is_exp) {
                rows.push(GraphEdgeRow {
                    from: src_id.clone(),
                    to: dst_id.clone(),
                    status,
                });
            }
        }
    }
    rows
}

fn classify_graph_edge(is_obs: bool, is_allowed: bool, is_exp: bool) -> Option<&'static str> {
    if is_obs && is_allowed {
        Some("observed (allowed)")
    } else if is_obs {
        Some("VIOLATION (observed, forbidden)")
    } else if is_exp {
        Some("declared-only (unused)")
    } else {
        None
    }
}
