pub mod contract;
pub mod cycles;
pub mod dependencies;
pub mod manifest_integrity;
pub mod mechanisms;
pub mod qlty;
pub mod solid_lsp_isp;
pub mod solid_ocp;
pub mod solid_srp;

use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

use anyhow::Result;

use crate::domain::code_graph::CodeGraph;
use crate::domain::manifest::Manifest;
use crate::domain::matcher::CompiledComponentMatcher;
use crate::domain::remediation::build_playbooks;
use crate::domain::violation::{CheckReport, Violation};
pub use crate::rules::contract::{EvaluationContext, RuleEvaluator};
use crate::rules::cycles::AcyclicDependenciesRule;
use crate::rules::dependencies::DependencyAndEncapsulationRule;
use crate::rules::manifest_integrity::ManifestIntegrityRule;
use crate::rules::mechanisms::MechanismAndIntegrityRule;
use crate::rules::qlty::{QltyMaintainabilityRule, qlty_active_for};
use crate::rules::solid_lsp_isp::LspAndIspRule;
use crate::rules::solid_ocp::PolymorphismOcpRule;
use crate::rules::solid_srp::SrpAndImmutabilityRule;

pub struct ArchitectureEngine {
    evaluators: Vec<Box<dyn RuleEvaluator>>,
}

impl Default for ArchitectureEngine {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Default)]
pub struct CheckFilter<'a> {
    pub component: Option<&'a str>,
    pub files: Option<&'a BTreeSet<String>>,
}

impl ArchitectureEngine {
    pub fn new() -> Self {
        Self {
            evaluators: vec![
                Box::new(ManifestIntegrityRule),
                Box::new(AcyclicDependenciesRule),
                Box::new(DependencyAndEncapsulationRule),
                Box::new(PolymorphismOcpRule),
                Box::new(LspAndIspRule),
                Box::new(SrpAndImmutabilityRule),
                Box::new(MechanismAndIntegrityRule),
                Box::new(QltyMaintainabilityRule),
            ],
        }
    }

    pub fn check(
        &self,
        repo_root: &Path,
        manifest_path: &Path,
        manifest: &Manifest,
        graph: &CodeGraph,
        filter: CheckFilter<'_>,
    ) -> Result<CheckReport> {
        let matcher = CompiledComponentMatcher::compile(manifest)?;
        let manifest_rel_path = manifest_path
            .strip_prefix(repo_root)
            .unwrap_or(manifest_path)
            .to_string_lossy()
            .replace('\\', "/");

        let ctx = EvaluationContext {
            repo_root,
            manifest_rel_path: manifest_rel_path.clone(),
            manifest,
            matcher: &matcher,
            graph,
        };

        let mut raw_violations = Vec::new();
        for evaluator in &self.evaluators {
            evaluator.evaluate(&ctx, &mut raw_violations);
        }

        let violations = filter_and_sort_violations(
            raw_violations,
            manifest,
            &matcher,
            &manifest_rel_path,
            &filter,
        );
        let manifest_notices =
            detect_git_head_manifest_drift(repo_root, &manifest_rel_path, manifest);
        let playbooks = build_playbooks(&violations, manifest, &matcher);
        let qlty_active = qlty_active_for(repo_root, &manifest.project.scan_roots);

        Ok(CheckReport {
            scanned_files: graph.files.len(),
            scanned_types: graph.files.values().map(|f| f.types.len()).sum(),
            evaluated_edges: graph.files.values().map(|f| f.imports.len()).sum(),
            qlty_active,
            manifest_notices,
            playbooks,
            violations,
        })
    }
}

fn filter_and_sort_violations(
    raw: Vec<Violation>,
    manifest: &Manifest,
    matcher: &CompiledComponentMatcher,
    manifest_rel_path: &str,
    filter: &CheckFilter<'_>,
) -> Vec<Violation> {
    let mut violations = Vec::new();
    let mut seen = BTreeSet::new();
    for v in raw {
        if !should_retain_violation(&v, manifest, matcher, manifest_rel_path, filter) {
            continue;
        }
        let dedup = (v.rule_id.clone(), v.file.clone(), v.line, v.subject.clone());
        if seen.insert(dedup) {
            violations.push(v);
        }
    }
    violations.sort_by(|a, b| {
        a.file
            .cmp(&b.file)
            .then(a.line.cmp(&b.line))
            .then(a.rule_id.cmp(&b.rule_id))
    });
    violations
}

fn should_retain_violation(
    v: &Violation,
    manifest: &Manifest,
    matcher: &CompiledComponentMatcher,
    manifest_rel_path: &str,
    filter: &CheckFilter<'_>,
) -> bool {
    if manifest.is_exempt(&v.rule_id, &v.file, v.subject.as_deref()) {
        return false;
    }
    if let Some(comp) = filter.component
        && matcher.owner_of(&v.file) != Some(comp)
        && v.subject.as_deref() != Some(comp)
    {
        return false;
    }
    filter
        .files
        .is_none_or(|changed| changed.contains(&v.file) || v.file == manifest_rel_path)
}

fn detect_git_head_manifest_drift(
    repo_root: &Path,
    manifest_rel_path: &str,
    current: &Manifest,
) -> Vec<String> {
    let Ok(out) = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .arg("show")
        .arg(format!("HEAD:{manifest_rel_path}"))
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    String::from_utf8(out.stdout)
        .ok()
        .and_then(|s| Manifest::from_toml_str(&s).ok())
        .map(|base| current.diff_weakened_against(&base))
        .unwrap_or_default()
}
