use crate::domain::code_graph::{ArconisBacklink, SuppressionComment};

const SUPPRESSION_MARKERS: [&str; 12] = [
    "type: ignore",
    "type:ignore",
    "pyright:",
    "noqa",
    "ruff: noqa",
    "tecton: ignore",
    "tecton:ignore",
    "arch: ignore",
    "arch:ignore",
    "@ts-ignore",
    "@ts-expect-error",
    "eslint-disable",
];

pub fn parse_comment_metadata(
    comment_text: &str,
    line: usize,
    suppressions: &mut Vec<SuppressionComment>,
    backlinks: &mut Vec<ArconisBacklink>,
) {
    let trimmed = strip_comment_delimiters(comment_text);
    detect_suppression(trimmed, line, suppressions);
    detect_arconis_backlink(trimmed, line, backlinks);
}

fn strip_comment_delimiters(raw: &str) -> &str {
    raw.trim()
        .trim_start_matches('#')
        .trim_start_matches("//")
        .trim_start_matches("/*")
        .trim_end_matches("*/")
        .trim()
}

fn detect_suppression(trimmed: &str, line: usize, out: &mut Vec<SuppressionComment>) {
    let lower = trimmed.to_ascii_lowercase();
    if SUPPRESSION_MARKERS
        .iter()
        .any(|m| lower.starts_with(m) || lower.contains(&format!(" {m}")))
    {
        out.push(SuppressionComment {
            directive: trimmed.to_string(),
            line,
        });
    }
}

fn detect_arconis_backlink(trimmed: &str, line: usize, out: &mut Vec<ArconisBacklink>) {
    let Some(idx) = trimmed.find("Arconis:") else {
        return;
    };
    let after = trimmed[idx + "Arconis:".len()..].trim();
    let locator = after.split_whitespace().next().unwrap_or("");
    let Some((diagram, frag)) = locator.split_once("#item=") else {
        return;
    };
    let item_id =
        frag.trim_end_matches(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-');
    if !diagram.is_empty() && !item_id.is_empty() {
        out.push(ArconisBacklink {
            diagram_path: diagram.to_string(),
            item_id: item_id.to_string(),
            line,
        });
    }
}
