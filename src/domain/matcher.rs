use anyhow::{Context, Result};
use globset::{GlobBuilder, GlobMatcher};

use crate::domain::manifest::Manifest;

struct CompiledComponentEntry {
    id: String,
    includes: Vec<(GlobMatcher, usize)>,
    excludes: Vec<GlobMatcher>,
}

pub struct CompiledComponentMatcher {
    entries: Vec<CompiledComponentEntry>,
}

impl CompiledComponentMatcher {
    pub fn compile(manifest: &Manifest) -> Result<Self> {
        let mut entries = Vec::with_capacity(manifest.components.len());
        for (id, spec) in &manifest.components {
            let mut includes = Vec::with_capacity(spec.paths.len());
            for pattern in &spec.paths {
                let glob = GlobBuilder::new(pattern)
                    .literal_separator(true)
                    .build()
                    .with_context(|| format!("invalid glob '{pattern}' on component '{id}'"))?;
                includes.push((glob.compile_matcher(), specificity_score(pattern)));
            }
            let mut excludes = Vec::with_capacity(spec.exclude_paths.len());
            for pattern in &spec.exclude_paths {
                let glob = GlobBuilder::new(pattern)
                    .literal_separator(true)
                    .build()
                    .with_context(|| {
                        format!("invalid exclude glob '{pattern}' on component '{id}'")
                    })?;
                excludes.push(glob.compile_matcher());
            }
            entries.push(CompiledComponentEntry {
                id: id.clone(),
                includes,
                excludes,
            });
        }
        Ok(Self { entries })
    }

    pub fn owner_of(&self, rel_path: &str) -> Option<&str> {
        let mut best: Option<(&str, usize)> = None;
        for entry in &self.entries {
            if entry.excludes.iter().any(|m| m.is_match(rel_path)) {
                continue;
            }
            for (matcher, score) in &entry.includes {
                if matcher.is_match(rel_path)
                    && best.is_none_or(|(_, best_score)| *score > best_score)
                {
                    best = Some((entry.id.as_str(), *score));
                }
            }
        }
        best.map(|(id, _)| id)
    }
}

fn specificity_score(pattern: &str) -> usize {
    let literal_chars = pattern
        .chars()
        .filter(|c| !matches!(c, '*' | '?' | '[' | ']'))
        .count();
    let segments = pattern.split('/').count();
    let wildcard_penalty = if pattern.contains("**") { 0 } else { 200 };
    let exact_bonus = if !pattern.contains('*') && !pattern.contains('?') {
        500
    } else {
        0
    };
    exact_bonus + wildcard_penalty + segments * 20 + literal_chars
}
