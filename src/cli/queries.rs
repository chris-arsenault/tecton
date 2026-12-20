use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Result, bail};
use serde::Serialize;

use crate::ast::WorkspaceScanner;
use crate::cli::inspect::collect_component_edges;
use crate::domain::code_graph::CodeGraph;
use crate::domain::manifest::{Manifest, PatternSpec};
use crate::domain::matcher::CompiledComponentMatcher;

#[derive(Serialize)]
struct ComponentMetrics {
    id: String,
    role: String,
    tier: String,
    files: usize,
    lines: usize,
    types: usize,
    observed_dependencies: Vec<String>,
}

pub fn cmd_overview(repo_root: &Path, manifest: &Manifest, as_json: bool) -> Result<i32> {
    let scanner = WorkspaceScanner::from_manifest(manifest);
    let graph = scanner.scan(repo_root, manifest)?;
    let matcher = CompiledComponentMatcher::compile(manifest)?;
    let edges = collect_component_edges(&matcher, &graph);

    let mut rows = Vec::new();
    for (id, comp) in &manifest.components {
        let owned: Vec<_> = graph
            .files
            .values()
            .filter(|u| matcher.owner_of(&u.rel_path) == Some(id.as_str()))
            .collect();
        rows.push(ComponentMetrics {
            id: id.clone(),
            role: comp.role.clone(),
            tier: manifest.roles[&comp.role].tier.label().to_string(),
            files: owned.len(),
            lines: owned.iter().map(|u| u.line_count).sum(),
            types: owned.iter().map(|u| u.types.len()).sum(),
            observed_dependencies: edges
                .get(id)
                .map(|s| s.iter().cloned().collect())
                .unwrap_or_default(),
        });
    }

    if as_json {
        println!("{}", serde_json::to_string_pretty(&rows)?);
    } else {
        print_overview_table(manifest, graph.files.len(), &rows);
    }
    Ok(0)
}

fn print_overview_table(manifest: &Manifest, total_files: usize, rows: &[ComponentMetrics]) {
    println!(
        "Project: {} — {}",
        manifest.project.name, manifest.project.description
    );
    println!(
        "Scanned {total_files} source files across {} declared components and {} roles\n",
        manifest.components.len(),
        manifest.roles.len()
    );
    println!(
        "{:<30} {:<16} {:<24} {:>5} {:>6} {:>5}",
        "COMPONENT", "ROLE", "CLEAN ARCH TIER", "FILES", "LINES", "TYPES"
    );
    println!("{}", "-".repeat(92));
    for r in rows {
        println!(
            "{:<30} {:<16} {:<24} {:>5} {:>6} {:>5}",
            r.id, r.role, r.tier, r.files, r.lines, r.types
        );
    }
}

fn resolve_target_component(
    manifest: &Manifest,
    matcher: &CompiledComponentMatcher,
    graph: &CodeGraph,
    target: &str,
) -> Option<(String, Option<String>)> {
    if manifest.components.contains_key(target) {
        return Some((target.to_string(), None));
    }
    if let Some(owner) = matcher.owner_of(target) {
        return Some((owner.to_string(), Some(target.to_string())));
    }
    let clean = target.trim_start_matches("./");
    for path in graph.files.keys() {
        if (path == clean || path.ends_with(&format!("/{clean}")))
            && let Some(owner) = matcher.owner_of(path)
        {
            return Some((owner.to_string(), Some(path.clone())));
        }
    }
    None
}

#[derive(Serialize)]
struct BriefView<'a> {
    component: &'a str,
    matched_file: Option<String>,
    role: &'a str,
    tier: &'static str,
    role_summary: &'a str,
    responsibility: &'a str,
    public_contracts: &'a [String],
    immutability: String,
    polymorphic_roots: &'a [String],
    require_override: bool,
    allowed_outbound_components: Vec<String>,
    observed_outbound_components: Vec<String>,
    observed_inbound_components: Vec<String>,
    authorities: &'a [String],
    patterns: Vec<(&'a str, &'a PatternSpec)>,
}

pub fn cmd_brief(
    repo_root: &Path,
    manifest: &Manifest,
    target: &str,
    as_json: bool,
) -> Result<i32> {
    let scanner = WorkspaceScanner::from_manifest(manifest);
    let graph = scanner.scan(repo_root, manifest)?;
    let matcher = CompiledComponentMatcher::compile(manifest)?;
    let Some((comp_id, matched_file)) =
        resolve_target_component(manifest, &matcher, &graph, target)
    else {
        bail!("no declared component or owned file matched '{target}'");
    };
    let edges = collect_component_edges(&matcher, &graph);
    let view = build_brief_view(manifest, &comp_id, matched_file, &edges);

    if as_json {
        println!("{}", serde_json::to_string_pretty(&view)?);
    } else {
        print_brief_view(&view);
    }
    Ok(0)
}

fn build_brief_view<'a>(
    manifest: &'a Manifest,
    comp_id: &'a str,
    matched_file: Option<String>,
    edges: &BTreeMap<String, BTreeSet<String>>,
) -> BriefView<'a> {
    let comp = &manifest.components[comp_id];
    let role = &manifest.roles[&comp.role];
    let observed_outbound: Vec<String> = edges
        .get(comp_id)
        .map(|s| s.iter().cloned().collect())
        .unwrap_or_default();
    let observed_inbound: Vec<String> = edges
        .iter()
        .filter(|(_, dsts)| dsts.contains(comp_id))
        .map(|(src, _)| src.clone())
        .collect();
    let patterns = manifest
        .patterns
        .iter()
        .filter(|(_, p)| p.role == comp.role)
        .map(|(id, p)| (id.as_str(), p))
        .collect();

    BriefView {
        component: comp_id,
        matched_file,
        role: &comp.role,
        tier: role.tier.label(),
        role_summary: &role.summary,
        responsibility: &comp.responsibility,
        public_contracts: &comp.public_contracts,
        immutability: format!("{:?}", role.immutability),
        polymorphic_roots: &role.polymorphic_roots,
        require_override: role.require_override,
        allowed_outbound_components: allowed_outbound_for(manifest, comp_id),
        observed_outbound_components: observed_outbound,
        observed_inbound_components: observed_inbound,
        authorities: &comp.authorities,
        patterns,
    }
}

fn allowed_outbound_for(manifest: &Manifest, comp_id: &str) -> Vec<String> {
    let comp = &manifest.components[comp_id];
    let role = &manifest.roles[&comp.role];
    manifest
        .components
        .iter()
        .filter(|(other_id, other_comp)| {
            *other_id != comp_id
                && !comp.forbid_depend_on.contains(*other_id)
                && (comp.may_depend_on.contains(*other_id)
                    || role.allows_role_dependency(
                        &other_comp.role,
                        &manifest.roles[&other_comp.role],
                    ))
        })
        .map(|(other_id, _)| other_id.clone())
        .collect()
}

fn print_brief_view(view: &BriefView<'_>) {
    println!(
        "Component: {} (role: {}, {})",
        view.component, view.role, view.tier
    );
    if let Some(f) = &view.matched_file {
        println!("Matched file: {f}");
    }
    println!("Responsibility: {}", view.responsibility);
    println!("Role contract:  {}", view.role_summary);
    if !view.public_contracts.is_empty() {
        println!("Public boundary: {}", view.public_contracts.join(", "));
    }
    println!(
        "OOP guarantees: immutability={}, require_@override={}, polymorphic_roots={:?}",
        view.immutability, view.require_override, view.polymorphic_roots
    );
    println!(
        "Allowed outbound:  {}",
        join_or_none(&view.allowed_outbound_components)
    );
    println!(
        "Observed outbound: {}",
        join_or_none(&view.observed_outbound_components)
    );
    println!(
        "Observed inbound:  {}",
        join_or_none(&view.observed_inbound_components)
    );
    if !view.authorities.is_empty() {
        println!("Authorities: {}", view.authorities.join(", "));
    }
    print_brief_patterns(view.role, &view.patterns);
}

fn print_brief_patterns(role: &str, patterns: &[(&str, &PatternSpec)]) {
    if patterns.is_empty() {
        return;
    }
    println!("\nApproved Extension Patterns for role '{role}':");
    for (pid, pat) in patterns {
        println!("  * [{pid}] {}", pat.title);
        println!("    When: {}", pat.when_to_use);
        if !pat.contracts.is_empty() {
            println!("    Contracts:  {}", pat.contracts.join(", "));
        }
        if !pat.references.is_empty() {
            println!("    References: {}", pat.references.join(", "));
        }
        for g in &pat.guarantees {
            println!("    Guarantee:  {g}");
        }
    }
}

fn join_or_none(items: &[String]) -> String {
    if items.is_empty() {
        "(none)".to_string()
    } else {
        items.join(", ")
    }
}

pub fn cmd_patterns(
    repo_root: &Path,
    manifest: &Manifest,
    role_filter: Option<&str>,
    as_json: bool,
) -> Result<i32> {
    let scanner = WorkspaceScanner::from_manifest(manifest);
    let graph = scanner.scan(repo_root, manifest)?;
    let matching: BTreeMap<&str, &PatternSpec> = manifest
        .patterns
        .iter()
        .filter(|(_, p)| role_filter.is_none_or(|r| p.role == r))
        .map(|(k, v)| (k.as_str(), v))
        .collect();

    if as_json {
        println!("{}", serde_json::to_string_pretty(&matching)?);
        return Ok(0);
    }
    for (id, pat) in matching {
        print_single_pattern(repo_root, &graph, id, pat);
    }
    Ok(0)
}

fn print_single_pattern(repo_root: &Path, graph: &CodeGraph, id: &str, pat: &PatternSpec) {
    println!("[{id}] {} (role: {})", pat.title, pat.role);
    println!("  When to use: {}", pat.when_to_use);
    for c in &pat.contracts {
        println!(
            "  Contract:  {c} {}",
            verify_locator_badge(repo_root, graph, c)
        );
    }
    for r in &pat.references {
        println!(
            "  Reference: {r} {}",
            verify_locator_badge(repo_root, graph, r)
        );
    }
    for g in &pat.guarantees {
        println!("  Guarantee: {g}");
    }
    if !pat.authorities.is_empty() {
        println!("  Authority: {}", pat.authorities.join(", "));
    }
    println!();
}

fn verify_locator_badge(repo_root: &Path, graph: &CodeGraph, locator: &str) -> &'static str {
    let ok = if let Some((path, sym)) = locator.split_once(':') {
        graph.file_declares_symbol(path, sym)
    } else {
        graph.files.contains_key(locator) || repo_root.join(locator).exists()
    };
    if ok { "[AST verified]" } else { "[MISSING]" }
}
