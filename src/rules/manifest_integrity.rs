use std::collections::{BTreeMap, BTreeSet};

use crate::domain::violation::Violation;
use crate::rules::contract::{EvaluationContext, RuleEvaluator};

pub struct ManifestIntegrityRule;

impl RuleEvaluator for ManifestIntegrityRule {
    fn evaluate(&self, ctx: &EvaluationContext<'_>, out: &mut Vec<Violation>) {
        check_components_integrity(ctx, out);
        check_component_tier_bypasses(ctx, out);
        check_unmapped_files(ctx, out);
        check_patterns_integrity(ctx, out);
    }
}

fn check_components_integrity(ctx: &EvaluationContext<'_>, out: &mut Vec<Violation>) {
    let mut owned_counts: BTreeMap<&str, usize> = BTreeMap::new();
    for rel_path in ctx.graph.files.keys() {
        if let Some(owner) = ctx.matcher.owner_of(rel_path) {
            *owned_counts.entry(owner).or_default() += 1;
        }
    }

    for (comp_id, comp) in &ctx.manifest.components {
        if owned_counts.get(comp_id.as_str()).copied().unwrap_or(0) == 0 {
            out.push(Violation {
                rule_id: "ARCH-MANIFEST-EMPTY".to_string(),
                principle: "Manifest Integrity".to_string(),
                file: ctx.manifest_rel_path.clone(),
                line: 1,
                subject: Some(comp_id.clone()),
                summary: format!("Component '{comp_id}' matched zero source files"),
                explanation: format!(
                    "Declared paths {:?} did not match any scanned Python, Rust, or TypeScript files.",
                    comp.paths
                ),
                remedy: "Update the component path globs or remove the stale component from the manifest.".to_string(),
                authority: None,
            });
        }

        for contract in &comp.public_contracts {
            if !contract_exists_in_component(ctx, comp_id, contract) {
                out.push(Violation {
                    rule_id: "ARCH-MANIFEST-CONTRACT".to_string(),
                    principle: "Manifest Integrity".to_string(),
                    file: ctx.manifest_rel_path.clone(),
                    line: 1,
                    subject: Some(format!("{comp_id}:{contract}")),
                    summary: format!(
                        "Public contract '{contract}' on component '{comp_id}' could not be resolved in AST"
                    ),
                    explanation: "Every public_contracts entry must match an existing module, file, or top-level symbol owned by the component.".to_string(),
                    remedy: "Update public_contracts to match the live module or symbol name.".to_string(),
                    authority: None,
                });
            }
        }
    }
}

fn check_component_tier_bypasses(ctx: &EvaluationContext<'_>, out: &mut Vec<Violation>) {
    for (comp_id, comp) in &ctx.manifest.components {
        let Some(src_role) = ctx.manifest.roles.get(&comp.role) else {
            continue;
        };
        for dep_id in &comp.may_depend_on {
            let Some(dst_comp) = ctx.manifest.components.get(dep_id) else {
                out.push(Violation {
                    rule_id: "ARCH-MANIFEST-DEP".to_string(),
                    principle: "Manifest Integrity".to_string(),
                    file: ctx.manifest_rel_path.clone(),
                    line: 1,
                    subject: Some(format!("{comp_id} -> {dep_id}")),
                    summary: format!(
                        "Component '{comp_id}' lists unknown target '{dep_id}' in `may_depend_on`"
                    ),
                    explanation: "Every `may_depend_on` entry must name a declared component."
                        .to_string(),
                    remedy: "Remove the stale dependency or declare the target component."
                        .to_string(),
                    authority: None,
                });
                continue;
            };
            let Some(dst_role) = ctx.manifest.roles.get(&dst_comp.role) else {
                continue;
            };
            if dst_role.tier > src_role.tier {
                out.push(Violation {
                    rule_id: "ARCH-TIER-BYPASS".to_string(),
                    principle: "Clean Architecture — Inward Tier Direction".to_string(),
                    file: ctx.manifest_rel_path.clone(),
                    line: 1,
                    subject: Some(format!("{comp_id} -> {dep_id}")),
                    summary: format!(
                        "Component '{comp_id}' (role '{}', {}) cannot override inward direction via `may_depend_on` -> '{dep_id}' (role '{}', {})",
                        comp.role,
                        src_role.tier.label(),
                        dst_comp.role,
                        dst_role.tier.label()
                    ),
                    explanation: "`may_depend_on` may only authorize peer/inward dependencies (`target_tier <= source_tier`). Punching upward dependency exceptions from an inner tier into an outer tier breaks Clean Architecture.".to_string(),
                    remedy: "Extract pure value types/protocols inward, or move outer mechanism/policy consumers into a higher-tier component.".to_string(),
                    authority: comp.authorities.first().cloned(),
                });
            }
        }
    }
}

fn check_unmapped_files(ctx: &EvaluationContext<'_>, out: &mut Vec<Violation>) {
    for rel_path in ctx.graph.files.keys() {
        if ctx.manifest.requires_coverage_for(rel_path) && ctx.matcher.owner_of(rel_path).is_none()
        {
            out.push(Violation {
                rule_id: "ARCH-UNMAPPED".to_string(),
                principle: "Manifest Coverage".to_string(),
                file: rel_path.clone(),
                line: 1,
                subject: None,
                summary: format!("Source file '{rel_path}' is not owned by any declared component"),
                explanation: "Every production source file under `project.require_component_coverage` must belong to a component so Clean Architecture and SOLID role invariants apply uniformly.".to_string(),
                remedy: "Assign this file to an existing component's `paths` or register a new component with `tecton component set ...`.".to_string(),
                authority: None,
            });
        }
    }
}

fn check_patterns_integrity(ctx: &EvaluationContext<'_>, out: &mut Vec<Violation>) {
    for (pat_id, pat) in &ctx.manifest.patterns {
        for locator in pat.contracts.iter().chain(pat.references.iter()) {
            if !locator_resolves_in_graph(ctx, locator) {
                out.push(Violation {
                    rule_id: "ARCH-MANIFEST-PATTERN".to_string(),
                    principle: "Manifest Integrity".to_string(),
                    file: ctx.manifest_rel_path.clone(),
                    line: 1,
                    subject: Some(format!("{pat_id}:{locator}")),
                    summary: format!(
                        "Pattern '{pat_id}' references missing file or AST symbol '{locator}'"
                    ),
                    explanation: "Extension patterns guide agents before editing and must point to live contracts and reference implementations.".to_string(),
                    remedy: "Update the pattern locator (`path/to/file.py` or `path/to/file.py:Symbol`) to match current code.".to_string(),
                    authority: pat.authorities.first().cloned(),
                });
            }
        }
    }
}

fn contract_exists_in_component(
    ctx: &EvaluationContext<'_>,
    comp_id: &str,
    contract: &str,
) -> bool {
    let owned_files: Vec<&str> = ctx
        .graph
        .files
        .keys()
        .map(String::as_str)
        .filter(|p| ctx.matcher.owner_of(p) == Some(comp_id))
        .collect();
    let owned_set: BTreeSet<&str> = owned_files.iter().copied().collect();

    if let Some((target_mod_or_path, symbol)) = contract.split_once(':') {
        owned_files.iter().any(|&path| {
            let unit = &ctx.graph.files[path];
            (path == target_mod_or_path || unit.module_path.as_deref() == Some(target_mod_or_path))
                && ctx.graph.file_declares_symbol(path, symbol)
        })
    } else {
        owned_set.contains(contract)
            || owned_files.iter().any(|&path| {
                let unit = &ctx.graph.files[path];
                unit.module_path.as_deref() == Some(contract)
                    || unit
                        .module_path
                        .as_deref()
                        .is_some_and(|m| m.starts_with(&format!("{contract}.")))
                    || ctx.graph.file_declares_symbol(path, contract)
            })
    }
}

fn locator_resolves_in_graph(ctx: &EvaluationContext<'_>, locator: &str) -> bool {
    if let Some((path, symbol)) = locator.split_once(':') {
        ctx.graph.file_declares_symbol(path, symbol)
    } else {
        ctx.graph.files.contains_key(locator) || ctx.repo_root.join(locator).exists()
    }
}
