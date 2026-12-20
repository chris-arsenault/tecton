use globset::{GlobBuilder, GlobSetBuilder};

use crate::domain::code_graph::FileUnit;
use crate::domain::manifest::MechanismRule;
use crate::domain::violation::Violation;
use crate::rules::contract::{EvaluationContext, RuleEvaluator};

pub struct MechanismAndIntegrityRule;

impl RuleEvaluator for MechanismAndIntegrityRule {
    fn evaluate(&self, ctx: &EvaluationContext<'_>, out: &mut Vec<Violation>) {
        if ctx.manifest.forbid_inline_suppressions() {
            check_inline_suppressions(ctx, out);
        }
        for rule in &ctx.manifest.rules {
            evaluate_single_mechanism_rule(ctx, rule, out);
        }
    }
}

fn check_inline_suppressions(ctx: &EvaluationContext<'_>, out: &mut Vec<Violation>) {
    for (rel_path, unit) in &ctx.graph.files {
        let in_scope =
            ctx.matcher.owner_of(rel_path).is_some() || ctx.manifest.is_in_scan_scope(rel_path);
        if !in_scope {
            continue;
        }
        for sup in &unit.inline_suppressions {
            out.push(Violation {
                rule_id: "ARCH-SUPPRESS".to_string(),
                principle: "Static Verification Integrity".to_string(),
                file: rel_path.clone(),
                line: sup.line,
                subject: Some(sup.directive.clone()),
                summary: format!("Inline checker override '{}' is forbidden", sup.directive),
                explanation: "Agents may not silence type checkers, linters, or architecture boundaries with inline comments.".to_string(),
                remedy: "Fix the underlying type/lint defect, or record a justified architectural exemption in architecture.toml if truly warranted.".to_string(),
                authority: None,
            });
        }
    }
}

fn evaluate_single_mechanism_rule(
    ctx: &EvaluationContext<'_>,
    rule: &MechanismRule,
    out: &mut Vec<Violation>,
) {
    let mut builder = GlobSetBuilder::new();
    for pat in &rule.applies_to_paths {
        if let Ok(g) = GlobBuilder::new(pat).literal_separator(true).build() {
            builder.add(g);
        }
    }
    let path_set = builder.build().ok();

    for (rel_path, unit) in &ctx.graph.files {
        let owner = ctx.matcher.owner_of(rel_path);
        let matches_comp = !rule.applies_to_components.is_empty()
            && owner.is_some_and(|o| rule.applies_to_components.iter().any(|c| c == o));
        let matches_path = !rule.applies_to_paths.is_empty()
            && path_set.as_ref().is_some_and(|s| s.is_match(rel_path));
        let global = rule.applies_to_components.is_empty() && rule.applies_to_paths.is_empty();

        if global || matches_comp || matches_path {
            check_forbidden_imports(unit, rule, out);
            check_forbidden_calls(unit, rule, out);
            check_forbidden_identifiers(unit, rule, out);
        }
    }
}

fn check_forbidden_imports(unit: &FileUnit, rule: &MechanismRule, out: &mut Vec<Violation>) {
    for edge in &unit.imports {
        let mut segments: Vec<&str> = edge.resolved_module.split(['.', ':']).collect();
        for name in &edge.imported_names {
            segments.push(name.as_str());
        }
        for banned in &rule.forbid_imports {
            let hit = edge.resolved_module == *banned
                || edge.resolved_module.starts_with(&format!("{banned}."))
                || segments.contains(&banned.as_str());
            if hit {
                out.push(Violation {
                    rule_id: rule.id.clone(),
                    principle: rule.principle.clone(),
                    file: unit.rel_path.clone(),
                    line: edge.line,
                    subject: Some(banned.clone()),
                    summary: rule.description.clone(),
                    explanation: format!(
                        "Import '{}' references prohibited module/symbol '{banned}'.",
                        edge.resolved_module
                    ),
                    remedy: rule.remedy.clone(),
                    authority: rule.authority.clone(),
                });
            }
        }
    }
}

fn check_forbidden_calls(unit: &FileUnit, rule: &MechanismRule, out: &mut Vec<Violation>) {
    for site in &unit.call_sites {
        let hit = rule.forbid_calls_or_attrs.iter().any(|b| {
            if let Some(attr_only) = b.strip_prefix('.') {
                site.is_attribute && site.name == attr_only
            } else {
                site.name == *b
            }
        });
        if hit {
            out.push(Violation {
                rule_id: rule.id.clone(),
                principle: rule.principle.clone(),
                file: unit.rel_path.clone(),
                line: site.line,
                subject: Some(site.name.clone()),
                summary: rule.description.clone(),
                explanation: format!(
                    "Call or attribute access '{}' violates rule '{}'.",
                    site.name, rule.id
                ),
                remedy: rule.remedy.clone(),
                authority: rule.authority.clone(),
            });
        }
    }
}

fn check_forbidden_identifiers(unit: &FileUnit, rule: &MechanismRule, out: &mut Vec<Violation>) {
    for banned in &rule.forbid_identifiers {
        if unit.identifiers.contains(banned) {
            out.push(Violation {
                rule_id: rule.id.clone(),
                principle: rule.principle.clone(),
                file: unit.rel_path.clone(),
                line: 1,
                subject: Some(banned.clone()),
                summary: rule.description.clone(),
                explanation: format!(
                    "Identifier '{banned}' appears in '{}', violating '{}'.",
                    unit.rel_path, rule.id
                ),
                remedy: rule.remedy.clone(),
                authority: rule.authority.clone(),
            });
        }
    }
}
