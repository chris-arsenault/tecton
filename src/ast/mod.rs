pub mod comments;
pub mod contract;
pub mod member_walk;
pub mod python;
pub mod python_expr;
pub mod python_methods;
pub mod python_types;
pub mod rust;
pub mod rust_expr;
pub mod rust_members;
pub mod typescript;
pub mod typescript_expr;
pub mod typescript_members;

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{Context, Result};
use walkdir::WalkDir;

pub use crate::ast::contract::LanguageExtractor;
use crate::ast::python::PythonExtractor;
use crate::ast::rust::RustExtractor;
use crate::ast::typescript::TypeScriptExtractor;
use crate::domain::code_graph::{CodeGraph, FileUnit};
use crate::domain::manifest::Manifest;

pub struct WorkspaceScanner {
    extractors: Vec<Box<dyn LanguageExtractor>>,
}

impl WorkspaceScanner {
    pub fn from_manifest(manifest: &Manifest) -> Self {
        Self {
            extractors: vec![
                Box::new(PythonExtractor::from_project(&manifest.project)),
                Box::new(RustExtractor::from_project(&manifest.project)),
                Box::new(TypeScriptExtractor::from_project(&manifest.project)),
            ],
        }
    }

    pub fn scan(&self, repo_root: &Path, manifest: &Manifest) -> Result<CodeGraph> {
        self.scan_with_extra_roots(repo_root, manifest, &[])
    }

    pub fn scan_with_extra_roots(
        &self,
        repo_root: &Path,
        manifest: &Manifest,
        extra_roots: &[String],
    ) -> Result<CodeGraph> {
        let roots = collect_scan_roots(manifest, extra_roots);
        let mut seen_paths = BTreeSet::new();
        let mut units = Vec::new();

        for rel_root in roots {
            let full_root = if rel_root == "." {
                repo_root.to_path_buf()
            } else {
                repo_root.join(&rel_root)
            };
            if full_root.exists() {
                self.scan_single_root(repo_root, &full_root, &mut seen_paths, &mut units)?;
            }
        }
        Ok(CodeGraph::from_files(units))
    }

    fn scan_single_root(
        &self,
        repo_root: &Path,
        full_root: &Path,
        seen_paths: &mut BTreeSet<String>,
        units: &mut Vec<FileUnit>,
    ) -> Result<()> {
        let walker = WalkDir::new(full_root)
            .into_iter()
            .filter_entry(|e| !is_ignored_dir(e.file_name().to_str().unwrap_or("")));
        for entry in walker {
            let entry = entry?;
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path();
            let Some(extractor) = self.extractors.iter().find(|ex| ex.supports(path)) else {
                continue;
            };
            let rel = path
                .strip_prefix(repo_root)
                .unwrap_or(path)
                .to_string_lossy()
                .replace('\\', "/");
            if seen_paths.insert(rel.clone()) {
                let source = std::fs::read_to_string(path)
                    .with_context(|| format!("failed to read source file {rel}"))?;
                units.push(extractor.extract(&rel, &source)?);
            }
        }
        Ok(())
    }
}

fn collect_scan_roots(manifest: &Manifest, extra_roots: &[String]) -> BTreeSet<String> {
    let mut roots: BTreeSet<String> = manifest.project.scan_roots.iter().cloned().collect();
    roots.extend(extra_roots.iter().cloned());
    for glob in manifest
        .components
        .values()
        .flat_map(|c| c.paths.iter())
        .chain(
            manifest
                .rules
                .iter()
                .flat_map(|r| r.applies_to_paths.iter()),
        )
    {
        let prefix = static_glob_prefix(glob);
        if !prefix.is_empty() {
            roots.insert(prefix);
        }
    }
    if roots.is_empty() {
        roots.insert(".".to_string());
    }
    roots
}

fn static_glob_prefix(glob: &str) -> String {
    glob.split('/')
        .take_while(|seg| !seg.contains(['*', '?', '[']))
        .collect::<Vec<_>>()
        .join("/")
}

fn is_ignored_dir(name: &str) -> bool {
    matches!(
        name,
        ".git"
            | ".venv"
            | "node_modules"
            | "target"
            | "target-lambda"
            | "dist"
            | "__pycache__"
            | ".pytest_cache"
            | ".ruff_cache"
            | ".artifacts"
    )
}
