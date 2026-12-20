use std::collections::{BTreeMap, BTreeSet};

use crate::domain::code_graph::FileUnit;
use crate::domain::manifest::ComponentSpec;
use crate::domain::violation::Violation;
use crate::rules::contract::{EvaluationContext, RuleEvaluator};

pub struct PolymorphismOcpRule;

impl RuleEvaluator for PolymorphismOcpRule {
    fn evaluate(&self, ctx: &EvaluationContext<'_>, out: &mut Vec<Violation>) {
        let model = PolymorphicCatalogModel::build(ctx);

        for (rel_path, unit) in &ctx.graph.files {
            let Some(comp_id) = ctx.matcher.owner_of(rel_path) else {
                continue;
            };
            let Some(comp) = ctx.manifest.components.get(comp_id) else {
                continue;
            };
            let Some(role) = ctx.manifest.roles.get(&comp.role) else {
                continue;
            };

            if role.forbid_tag_switches {
                emit_ocp_sites(
                    &TAG_SWITCH_RULE,
                    unit.tag_switches.iter().map(|sw| {
                        (
                            sw.line,
                            sw.subject.as_str(),
                            format!(
                                "Component '{comp_id}' switches on string tags {:?} via '{}'",
                                sw.literals, sw.subject
                            ),
                        )
                    }),
                    unit,
                    comp,
                    out,
                );
            }
            if model.polymorphic_roles.contains(comp.role.as_str()) {
                emit_ocp_sites(
                    &SELF_LOOKUP_RULE,
                    unit.registry_lookups.iter().map(|lk| {
                        (
                            lk.line,
                            lk.expression.as_str(),
                            format!(
                                "Polymorphic class method in '{comp_id}' hardcodes lookup '{}' on variant key '{}'",
                                lk.expression, lk.key_literal
                            ),
                        )
                    }),
                    unit,
                    comp,
                    out,
                );
            } else if !model.root_set.is_empty() {
                check_external_downcasts(unit, comp_id, comp, &model, out);
                check_external_key_switches(unit, comp_id, comp, &model, out);
            }
        }
    }
}

struct PolymorphicCatalogModel<'a> {
    polymorphic_roles: BTreeSet<&'a str>,
    root_set: BTreeSet<String>,
    concrete_subtypes: BTreeSet<String>,
    harvested_keys: BTreeMap<String, String>,
}

impl<'a> PolymorphicCatalogModel<'a> {
    fn build(ctx: &'a EvaluationContext<'_>) -> Self {
        let mut polymorphic_roles = BTreeSet::new();
        let mut all_roots = Vec::new();
        for (role_id, role) in &ctx.manifest.roles {
            if !role.polymorphic_roots.is_empty() {
                polymorphic_roles.insert(role_id.as_str());
                all_roots.extend(role.polymorphic_roots.iter().cloned());
            }
        }
        let root_set: BTreeSet<String> = all_roots.iter().cloned().collect();
        let concrete_subtypes = if all_roots.is_empty() {
            BTreeSet::new()
        } else {
            ctx.graph.transitive_subtypes(&all_roots)
        };
        let harvested_keys = harvest_keys(ctx, &polymorphic_roles, &root_set, &concrete_subtypes);
        Self {
            polymorphic_roles,
            root_set,
            concrete_subtypes,
            harvested_keys,
        }
    }
}

fn harvest_keys(
    ctx: &EvaluationContext<'_>,
    polymorphic_roles: &BTreeSet<&str>,
    root_set: &BTreeSet<String>,
    concrete_subtypes: &BTreeSet<String>,
) -> BTreeMap<String, String> {
    let mut known_types = root_set.clone();
    known_types.extend(concrete_subtypes.iter().cloned());
    let mut harvested = BTreeMap::new();
    for (rel_path, unit) in &ctx.graph.files {
        let Some(comp_id) = ctx.matcher.owner_of(rel_path) else {
            continue;
        };
        let Some(comp) = ctx.manifest.components.get(comp_id) else {
            continue;
        };
        if !polymorphic_roles.contains(comp.role.as_str()) {
            continue;
        }
        for entry in &unit.catalogue_instantiations {
            if known_types.contains(&entry.type_name) {
                harvested.insert(entry.key_literal.clone(), entry.type_name.clone());
            }
        }
    }
    harvested
}

struct OcpSiteRule {
    rule_id: &'static str,
    principle: &'static str,
    explanation: &'static str,
    remedy: &'static str,
}

const TAG_SWITCH_RULE: OcpSiteRule = OcpSiteRule {
    rule_id: "ARCH-OCP-TAG-SWITCH",
    principle: "SOLID — Open/Closed & Polymorphism over Tag Switching",
    explanation: "Dispatching behavior through `if/elif`, `match`, string sets, or string-keyed dicts replaces OOP polymorphism with procedural type-switching.",
    remedy: "Replace the string tag with a polymorphic strategy/catalogue class hierarchy or domain object method owning the variant behavior.",
};

const SELF_LOOKUP_RULE: OcpSiteRule = OcpSiteRule {
    rule_id: "ARCH-OCP-SELF-LOOKUP",
    principle: "SOLID — Open/Closed (Cross-Variant Coupling)",
    explanation: "A base catalogue class reaching into a global registry or hardcoded variant tuple couples the base contract to specific concrete entries.",
    remedy: "Override the method on the specialized entry subclass or pass the needed domain property on the entry itself.",
};

fn emit_ocp_sites<'a>(
    rule: &OcpSiteRule,
    sites: impl IntoIterator<Item = (usize, &'a str, String)>,
    unit: &FileUnit,
    comp: &ComponentSpec,
    out: &mut Vec<Violation>,
) {
    for (line, subject, summary) in sites {
        out.push(Violation {
            rule_id: rule.rule_id.to_string(),
            principle: rule.principle.to_string(),
            file: unit.rel_path.clone(),
            line,
            subject: Some(subject.to_string()),
            summary,
            explanation: rule.explanation.to_string(),
            remedy: rule.remedy.to_string(),
            authority: comp.authorities.first().cloned(),
        });
    }
}

fn check_external_downcasts(
    unit: &FileUnit,
    comp_id: &str,
    comp: &ComponentSpec,
    model: &PolymorphicCatalogModel<'_>,
    out: &mut Vec<Violation>,
) {
    for tc in &unit.type_checks {
        if model.concrete_subtypes.contains(&tc.target_type)
            && !model.root_set.contains(&tc.target_type)
        {
            out.push(Violation {
                rule_id: "ARCH-OCP-DOWNCAST".to_string(),
                principle: "SOLID — Open/Closed & Tell-Don't-Ask".to_string(),
                file: unit.rel_path.clone(),
                line: tc.line,
                subject: Some(tc.target_type.clone()),
                summary: format!(
                    "Component '{comp_id}' downcasts to concrete polymorphic subtype '{}'",
                    tc.target_type
                ),
                explanation: format!(
                    "'{}' is a concrete subtype in an open hierarchy. Checking concrete subtypes outside their owning catalogue forces callers to change when variants are added.",
                    tc.target_type
                ),
                remedy: "Define a polymorphic method on the base contract/entry class and invoke it directly.".to_string(),
                authority: comp.authorities.first().cloned(),
            });
        }
    }
}

fn check_external_key_switches(
    unit: &FileUnit,
    comp_id: &str,
    comp: &ComponentSpec,
    model: &PolymorphicCatalogModel<'_>,
    out: &mut Vec<Violation>,
) {
    for branch in &unit.discriminator_branches {
        for lit in &branch.compared_literals {
            if let Some(entry_type) = model.harvested_keys.get(lit) {
                out.push(Violation {
                    rule_id: "ARCH-OCP-SWITCH".to_string(),
                    principle: "SOLID — Open/Closed & Tell-Don't-Ask".to_string(),
                    file: unit.rel_path.clone(),
                    line: branch.line,
                    subject: Some(format!(".{} == \"{lit}\"", branch.field_name)),
                    summary: format!(
                        "Component '{comp_id}' branches on catalogue item key '{lit}' ({entry_type})"
                    ),
                    explanation: format!(
                        "Switching on `.{}` against catalogue key '{lit}' leaks variant specifics into '{comp_id}' (role '{}').",
                        branch.field_name, comp.role
                    ),
                    remedy: format!(
                        "Move the variant-specific rule onto `{entry_type}` in its catalogue and invoke it polymorphically."
                    ),
                    authority: comp.authorities.first().cloned(),
                });
            }
        }
    }
}
