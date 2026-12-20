use crate::domain::code_graph::{FileUnit, ImportEdge};
use crate::domain::manifest::{ComponentSpec, RoleSpec};
use crate::domain::violation::Violation;
use crate::rules::contract::{EvaluationContext, RuleEvaluator};

pub struct DependencyAndEncapsulationRule;

impl RuleEvaluator for DependencyAndEncapsulationRule {
    fn evaluate(&self, ctx: &EvaluationContext<'_>, out: &mut Vec<Violation>) {
        for (rel_path, unit) in &ctx.graph.files {
            let Some(src_id) = ctx.matcher.owner_of(rel_path) else {
                continue;
            };
            let Some(src_comp) = ctx.manifest.components.get(src_id) else {
                continue;
            };
            let Some(src_role) = ctx.manifest.roles.get(&src_comp.role) else {
                continue;
            };
            let src = SourceOwner {
                id: src_id,
                comp: src_comp,
                role: src_role,
                unit,
            };
            evaluate_unit_dependencies(ctx, &src, out);
            check_law_of_demeter(&src, out);
        }
    }
}

struct SourceOwner<'a> {
    id: &'a str,
    comp: &'a ComponentSpec,
    role: &'a RoleSpec,
    unit: &'a FileUnit,
}

fn evaluate_unit_dependencies(
    ctx: &EvaluationContext<'_>,
    src: &SourceOwner<'_>,
    out: &mut Vec<Violation>,
) {
    for edge in &src.unit.imports {
        check_forbidden_external_import(ctx, src, edge, out);
        for dst_file in ctx.graph.resolve_import_target_file(edge) {
            check_resolved_target(ctx, src, edge, dst_file, out);
        }
    }
}

fn check_resolved_target(
    ctx: &EvaluationContext<'_>,
    src: &SourceOwner<'_>,
    edge: &ImportEdge,
    dst_file: &str,
    out: &mut Vec<Violation>,
) {
    let Some(dst_id) = ctx.matcher.owner_of(dst_file) else {
        return;
    };
    if dst_id == src.id {
        return;
    }
    let Some(dst_comp) = ctx.manifest.components.get(dst_id) else {
        return;
    };
    let Some(dst_role) = ctx.manifest.roles.get(&dst_comp.role) else {
        return;
    };

    let forbidden = src.comp.forbid_depend_on.iter().any(|f| f == dst_id);
    let allowed = src.comp.may_depend_on.iter().any(|a| a == dst_id)
        || src.role.allows_role_dependency(&dst_comp.role, dst_role);

    if forbidden || !allowed {
        out.push(build_dep_violation(
            src, dst_id, dst_comp, dst_role, edge.line,
        ));
        return;
    }

    if !dst_comp.public_contracts.is_empty()
        && !import_satisfies_public_contracts(ctx, dst_file, edge, dst_comp)
    {
        out.push(build_encap_violation(src, dst_id, dst_comp, dst_file, edge));
    }
}

fn build_dep_violation(
    src: &SourceOwner<'_>,
    dst_id: &str,
    dst_comp: &ComponentSpec,
    dst_role: &RoleSpec,
    line: usize,
) -> Violation {
    Violation {
        rule_id: "ARCH-DEP".to_string(),
        principle: "Clean Architecture / DIP".to_string(),
        file: src.unit.rel_path.clone(),
        line,
        subject: Some(format!("{} -> {dst_id}", src.id)),
        summary: format!(
            "Component '{}' (role '{}', {}) cannot depend on '{dst_id}' (role '{}', {})",
            src.id,
            src.comp.role,
            src.role.tier.label(),
            dst_comp.role,
            dst_role.tier.label(),
        ),
        explanation: format!(
            "'{}' owns: {}. '{dst_id}' owns: {}. Dependencies must point inward toward stable domain contracts and values.",
            src.id, src.comp.responsibility, dst_comp.responsibility,
        ),
        remedy: "Invert the dependency via a protocol/contract in an inner role, or move the orchestration to an outer process/application component.".to_string(),
        authority: src
            .comp
            .authorities
            .first()
            .or_else(|| dst_comp.authorities.first())
            .cloned(),
    }
}

fn build_encap_violation(
    src: &SourceOwner<'_>,
    dst_id: &str,
    dst_comp: &ComponentSpec,
    dst_file: &str,
    edge: &ImportEdge,
) -> Violation {
    Violation {
        rule_id: "ARCH-ENCAP".to_string(),
        principle: "Encapsulation / Public Boundary".to_string(),
        file: src.unit.rel_path.clone(),
        line: edge.line,
        subject: Some(edge.resolved_module.clone()),
        summary: format!(
            "Component '{}' bypasses public contracts of '{dst_id}' by importing internal module '{dst_file}'",
            src.id
        ),
        explanation: format!(
            "Component '{dst_id}' encapsulates its internals behind declared public_contracts: {:?}.",
            dst_comp.public_contracts
        ),
        remedy: format!(
            "Import through one of '{dst_id}'s declared public contracts instead of reaching into private submodules."
        ),
        authority: dst_comp.authorities.first().cloned(),
    }
}

fn check_law_of_demeter(src: &SourceOwner<'_>, out: &mut Vec<Violation>) {
    let Some(max_depth) = src.role.max_chain_depth else {
        return;
    };
    for chain in &src.unit.attribute_chains {
        if let Some(root) = chain.segments.first()
            && src.unit.imported_aliases.contains(root)
        {
            continue;
        }
        if chain
            .segments
            .last()
            .is_some_and(|leaf| leaf.chars().all(|c| !c.is_ascii_lowercase()))
        {
            continue;
        }
        let hops = chain.segments.len().saturating_sub(1);
        if hops > max_depth {
            out.push(Violation {
                rule_id: "ARCH-LOD".to_string(),
                principle: "Law of Demeter / Encapsulation".to_string(),
                file: src.unit.rel_path.clone(),
                line: chain.line,
                subject: Some(chain.expression.clone()),
                summary: format!(
                    "Attribute navigation '{}' reaches across {} hops (role '{}' max_chain_depth = {max_depth})",
                    chain.expression, hops, src.comp.role
                ),
                explanation: "Reaching through nested object internals couples callers to transitive structure changes.".to_string(),
                remedy: "Delegate the query or behavior to a method on the immediate owning domain object (Tell-Don't-Ask).".to_string(),
                authority: src.comp.authorities.first().cloned(),
            });
        }
    }
}

fn check_forbidden_external_import(
    ctx: &EvaluationContext<'_>,
    src: &SourceOwner<'_>,
    edge: &ImportEdge,
    out: &mut Vec<Violation>,
) {
    for forbidden in &src.comp.forbid_depend_on {
        if ctx.manifest.components.contains_key(forbidden) {
            continue;
        }
        let matches_mod = edge.resolved_module == *forbidden
            || edge.resolved_module.starts_with(&format!("{forbidden}."))
            || edge.resolved_module.split('.').any(|seg| seg == forbidden);
        if matches_mod {
            out.push(Violation {
                rule_id: "ARCH-DEP".to_string(),
                principle: "Clean Architecture / DIP".to_string(),
                file: src.unit.rel_path.clone(),
                line: edge.line,
                subject: Some(edge.resolved_module.clone()),
                summary: format!(
                    "Component '{}' forbids importing module '{}'",
                    src.id, edge.resolved_module
                ),
                explanation: format!(
                    "Component '{}' ({}) explicitly forbids dependency on '{forbidden}'.",
                    src.id, src.comp.responsibility
                ),
                remedy:
                    "Remove the forbidden dependency or route through an approved domain adapter."
                        .to_string(),
                authority: src.comp.authorities.first().cloned(),
            });
        }
    }
}

fn import_satisfies_public_contracts(
    ctx: &EvaluationContext<'_>,
    dst_file: &str,
    edge: &ImportEdge,
    dst_comp: &ComponentSpec,
) -> bool {
    let dst_module = ctx
        .graph
        .files
        .get(dst_file)
        .and_then(|u| u.module_path.as_deref())
        .unwrap_or("");

    dst_comp
        .public_contracts
        .iter()
        .any(|contract| matches_single_contract(contract, dst_file, dst_module, edge, dst_comp))
}

fn matches_single_contract(
    contract: &str,
    dst_file: &str,
    dst_module: &str,
    edge: &ImportEdge,
    dst_comp: &ComponentSpec,
) -> bool {
    if let Some((mod_or_path, sym)) = contract.split_once(':') {
        let container_ok = dst_file == mod_or_path || dst_module == mod_or_path;
        container_ok
            && !edge.imported_names.is_empty()
            && edge.imported_names.iter().all(|n| {
                n == sym
                    || dst_comp
                        .public_contracts
                        .iter()
                        .any(|c| c == n || c.ends_with(&format!(":{n}")))
            })
    } else {
        dst_file == contract
            || dst_module == contract
            || edge.resolved_module == contract
            || (!edge.imported_names.is_empty()
                && edge
                    .imported_names
                    .iter()
                    .all(|n| dst_comp.public_contracts.contains(n)))
    }
}
