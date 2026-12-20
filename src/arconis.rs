use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{Context, Result};
use serde::Serialize;

pub use crate::arconis_emit::emit_arconis_layer;
use crate::ast::WorkspaceScanner;
use crate::domain::code_graph::CodeGraph;
use crate::domain::manifest::Manifest;

#[derive(Debug, Clone, Serialize)]
pub struct DiagramSourceRef {
    pub path: String,
    pub anchor: Option<String>,
    pub line: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiagramItem {
    pub id: String,
    pub kind: String,
    pub line: usize,
    pub sources: Vec<DiagramSourceRef>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ArconisCheckReport {
    pub diagram_path: String,
    pub linked_items: usize,
    pub missing_paths: Vec<String>,
    pub unresolved_anchors: Vec<String>,
    pub items_missing_backlink: Vec<String>,
    pub orphan_backlinks: Vec<String>,
}

impl ArconisCheckReport {
    pub fn is_clean(&self) -> bool {
        self.missing_paths.is_empty()
            && self.unresolved_anchors.is_empty()
            && self.items_missing_backlink.is_empty()
            && self.orphan_backlinks.is_empty()
    }
}

pub fn parse_arconis_items(raw: &str) -> (BTreeSet<String>, Vec<DiagramItem>) {
    let mut all_ids = BTreeSet::new();
    let mut linked_items = Vec::new();
    for (idx, line) in raw.lines().enumerate() {
        parse_single_arconis_line(line.trim(), idx + 1, &mut all_ids, &mut linked_items);
    }
    (all_ids, linked_items)
}

fn parse_single_arconis_line(
    trimmed: &str,
    line_no: usize,
    all_ids: &mut BTreeSet<String>,
    linked_items: &mut Vec<DiagramItem>,
) {
    if trimmed.is_empty() || trimmed.starts_with("//") {
        return;
    }
    if let Some((_, after_as)) = trimmed.rsplit_once(" as ")
        && let Some(conn_id) = after_as.split_whitespace().next()
        && is_identifier(conn_id)
    {
        all_ids.insert(conn_id.to_string());
    }
    let mut tokens = trimmed.split_whitespace();
    let (Some(kind), Some(id)) = (tokens.next(), tokens.next()) else {
        return;
    };
    if !is_arconis_item_kind(kind) || !is_identifier(id) {
        return;
    }
    all_ids.insert(id.to_string());
    let sources = extract_source_clauses(trimmed, line_no);
    if !sources.is_empty() {
        linked_items.push(DiagramItem {
            id: id.to_string(),
            kind: kind.to_string(),
            line: line_no,
            sources,
        });
    }
}

fn is_arconis_item_kind(kind: &str) -> bool {
    matches!(
        kind,
        "frame" | "card" | "node" | "text" | "note" | "topic" | "shape" | "slide" | "layer"
    )
}

fn is_identifier(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn extract_source_clauses(line: &str, line_no: usize) -> Vec<DiagramSourceRef> {
    let tokens = tokenize_arconis_line(line);
    let mut refs = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        if tokens[i] == "source"
            && let Some(path_tok) = tokens.get(i + 1)
            && path_tok.starts_with('"')
        {
            let (anchor, step) = read_optional_anchor(&tokens, i);
            refs.push(DiagramSourceRef {
                path: unquote(path_tok),
                anchor,
                line: line_no,
            });
            i += step;
        } else {
            i += 1;
        }
    }
    refs
}

fn read_optional_anchor(tokens: &[String], i: usize) -> (Option<String>, usize) {
    if tokens.get(i + 2).map(String::as_str) == Some("anchor")
        && let Some(anc_tok) = tokens.get(i + 3)
        && anc_tok.starts_with('"')
    {
        (Some(unquote(anc_tok)), 4)
    } else {
        (None, 2)
    }
}

fn tokenize_arconis_line(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = line.chars().peekable();
    while let Some(&ch) = chars.peek() {
        if ch.is_whitespace() || matches!(ch, '{' | '}') {
            chars.next();
        } else if ch == '"' {
            out.push(consume_quoted(&mut chars));
        } else {
            out.push(consume_word(&mut chars));
        }
    }
    out
}

fn consume_quoted(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    let mut s = String::new();
    if let Some(open) = chars.next() {
        s.push(open);
    }
    while let Some(c) = chars.next() {
        s.push(c);
        if c == '\\' {
            if let Some(esc) = chars.next() {
                s.push(esc);
            }
        } else if c == '"' {
            break;
        }
    }
    s
}

fn consume_word(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    let mut word = String::new();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() || matches!(c, '"' | '{' | '}') {
            break;
        }
        word.push(c);
        chars.next();
    }
    word
}

fn unquote(tok: &str) -> String {
    tok.trim_matches('"').to_string()
}

pub fn check_arconis_diagram(
    repo_root: &Path,
    diagram_rel_path: &str,
    manifest: &Manifest,
) -> Result<ArconisCheckReport> {
    let full_path = repo_root.join(diagram_rel_path);
    let raw = std::fs::read_to_string(&full_path)
        .with_context(|| format!("failed to read Arconis diagram at {}", full_path.display()))?;
    let (all_ids, linked_items) = parse_arconis_items(&raw);
    let extra_roots = collect_diagram_roots(&linked_items);
    let scanner = WorkspaceScanner::from_manifest(manifest);
    let graph = scanner.scan_with_extra_roots(repo_root, manifest, &extra_roots)?;

    let mut report = ArconisCheckReport {
        diagram_path: diagram_rel_path.to_string(),
        linked_items: linked_items.len(),
        ..Default::default()
    };
    let backlinks = index_backlinks(&graph, diagram_rel_path, &all_ids, &mut report);
    verify_diagram_items(repo_root, &linked_items, &graph, &backlinks, &mut report);
    Ok(report)
}

fn collect_diagram_roots(linked_items: &[DiagramItem]) -> Vec<String> {
    let mut roots: BTreeSet<String> = ["python", "crates", "packages", "frontend/src"]
        .into_iter()
        .map(str::to_string)
        .collect();
    for src in linked_items.iter().flat_map(|i| i.sources.iter()) {
        let top = src.path.split('/').next().unwrap_or(&src.path);
        if !top.is_empty() {
            roots.insert(top.to_string());
        }
    }
    roots.into_iter().collect()
}

fn index_backlinks(
    graph: &CodeGraph,
    diagram_rel_path: &str,
    all_ids: &BTreeSet<String>,
    report: &mut ArconisCheckReport,
) -> BTreeSet<String> {
    let mut seen_items = BTreeSet::new();
    for (file_path, unit) in &graph.files {
        for bl in unit
            .arconis_backlinks
            .iter()
            .filter(|b| b.diagram_path == diagram_rel_path)
        {
            seen_items.insert(bl.item_id.clone());
            if !all_ids.contains(&bl.item_id) {
                report.orphan_backlinks.push(format!(
                    "{file_path}:{}: backlink references missing item '#item={}' in {diagram_rel_path}",
                    bl.line, bl.item_id
                ));
            }
        }
    }
    seen_items
}

fn verify_diagram_items(
    repo_root: &Path,
    linked_items: &[DiagramItem],
    graph: &CodeGraph,
    backlinks: &BTreeSet<String>,
    report: &mut ArconisCheckReport,
) {
    let diagram_rel_path = report.diagram_path.clone();
    for item in linked_items {
        verify_single_diagram_item(repo_root, &diagram_rel_path, item, graph, report);
        if !backlinks.contains(&item.id) {
            let paths: Vec<&str> = item.sources.iter().map(|s| s.path.as_str()).collect();
            report.items_missing_backlink.push(format!(
                "{diagram_rel_path}:{}: item '{}' ({:?}) has no matching `Arconis: {diagram_rel_path}#item={}` comment in source",
                item.line, item.id, paths, item.id
            ));
        }
    }
}

fn verify_single_diagram_item(
    repo_root: &Path,
    diagram_rel_path: &str,
    item: &DiagramItem,
    graph: &CodeGraph,
    report: &mut ArconisCheckReport,
) {
    for src in &item.sources {
        if !repo_root.join(&src.path).exists() {
            report.missing_paths.push(format!(
                "{diagram_rel_path}:{}: item '{}' references missing path '{}'",
                src.line, item.id, src.path
            ));
        } else if let Some(anchor) = &src.anchor
            && graph.files.contains_key(&src.path)
            && !graph.file_declares_symbol(&src.path, anchor)
        {
            report.unresolved_anchors.push(format!(
                "{diagram_rel_path}:{}: item '{}' anchor '{}' not found in AST of '{}'",
                src.line, item.id, anchor, src.path
            ));
        }
    }
}
