use std::collections::BTreeSet;

use crate::domain::code_graph::{CodeGraph, FileUnit, TypeDef, TypeKind};
use crate::domain::manifest::{ComponentSpec, ImmutabilityPolicy, RoleSpec};
use crate::domain::violation::Violation;
use crate::rules::contract::{EvaluationContext, RuleEvaluator};

const WIDE_ANEMIC_MIN_FIELDS: usize = 10;

pub struct SrpAndImmutabilityRule;

impl RuleEvaluator for SrpAndImmutabilityRule {
    fn evaluate(&self, ctx: &EvaluationContext<'_>, out: &mut Vec<Violation>) {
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
            let owner = OwnerCtx {
                unit,
                comp_id,
                comp,
                role,
            };
            for ty in &unit.types {
                check_type_immutability(ctx, &owner, ty, out);
                check_type_cohesion(ctx, &owner, ty, out);
                check_anemic_parameter_bag(&owner, ty, out);
            }
        }
    }
}

struct OwnerCtx<'a> {
    unit: &'a FileUnit,
    comp_id: &'a str,
    comp: &'a ComponentSpec,
    role: &'a RoleSpec,
}

fn check_type_immutability(
    ctx: &EvaluationContext<'_>,
    owner: &OwnerCtx<'_>,
    ty: &TypeDef,
    out: &mut Vec<Violation>,
) {
    if owner.role.immutability == ImmutabilityPolicy::FrozenTypes
        && !ctx.graph.is_transitively_frozen(owner.unit, ty)
    {
        let mut details = format!(
            "Role '{}' enforces frozen domain types ({}) so domain values and shared state cannot be silently mutated across consumers.",
            owner.comp.role, owner.role.summary
        );
        if !ty.mutable_default_fields.is_empty() {
            details.push_str(&format!(
                " Mutable container default_factory detected on field(s): {:?}.",
                ty.mutable_default_fields
            ));
        }
        let in_place: BTreeSet<&str> = ty
            .methods
            .iter()
            .filter(|m| m.name != "__init__" && m.name != "constructor")
            .flat_map(|m| m.mutated_self_fields.iter().map(String::as_str))
            .collect();
        if !in_place.is_empty() {
            details.push_str(&format!(
                " In-place mutation detected on self field(s): {:?} (marking a mutable accumulator `@dataclass(frozen=True)` does not make it immutable).",
                in_place
            ));
        }
        out.push(Violation {
            rule_id: "ARCH-IMMUT".to_string(),
            principle: "Value Immutability / Clean Domain State".to_string(),
            file: owner.unit.rel_path.clone(),
            line: ty.line,
            subject: Some(ty.name.clone()),
            summary: format!(
                "Type '{}' in component '{}' (role '{}') must be genuinely immutable",
                ty.name, owner.comp_id, owner.comp.role
            ),
            explanation: details,
            remedy: "Use immutable value types (`@dataclass(frozen=True)` with tuples in Python, immutable structs in Rust, `readonly` properties in TypeScript) and pure functions returning new values—never mutate collections on `self`/`this`.".to_string(),
            authority: owner.comp.authorities.first().cloned(),
        });
    }
}

fn check_type_cohesion(
    ctx: &EvaluationContext<'_>,
    owner: &OwnerCtx<'_>,
    ty: &TypeDef,
    out: &mut Vec<Violation>,
) {
    let Some(max_lcom4) = owner.role.max_stateful_lcom4 else {
        return;
    };
    if matches!(
        ty.kind,
        TypeKind::Protocol | TypeKind::Trait | TypeKind::Enum
    ) {
        return;
    }
    let is_frozen = ctx.graph.is_transitively_frozen(owner.unit, ty);
    if is_frozen && ty.declared_fields.len() < 6 {
        return;
    }
    let clusters = CodeGraph::stateful_lcom4(ty);
    if clusters.len() > max_lcom4 {
        out.push(Violation {
            rule_id: "ARCH-SRP-COHESION".to_string(),
            principle: "SOLID — Single Responsibility (LCOM4 Cohesion)".to_string(),
            file: owner.unit.rel_path.clone(),
            line: ty.line,
            subject: Some(ty.name.clone()),
            summary: format!(
                "Class '{}' splits into {} disconnected field-method clusters (max_stateful_lcom4 = {max_lcom4})",
                ty.name,
                clusters.len()
            ),
            explanation: format!(
                "Instance methods partition into non-overlapping field groups: {:?}. Disjoint state islands indicate multiple responsibilities bundled into one class.",
                clusters
            ),
            remedy: "Extract each independent state cluster into its own focused value object or collaborator class.".to_string(),
            authority: owner.comp.authorities.first().cloned(),
        });
    }
}

fn check_anemic_parameter_bag(owner: &OwnerCtx<'_>, ty: &TypeDef, out: &mut Vec<Violation>) {
    if owner.role.max_stateful_lcom4.is_none()
        || !matches!(ty.kind, TypeKind::Class | TypeKind::Struct)
        || ty.is_abstract
        || ty.declared_fields.len() < WIDE_ANEMIC_MIN_FIELDS
    {
        return;
    }
    let own_methods = ty
        .methods
        .iter()
        .filter(|m| !m.name.starts_with("__"))
        .count();
    if own_methods > 1 {
        return;
    }
    let consumers: BTreeSet<&str> = owner
        .unit
        .top_level_fn_param_types
        .iter()
        .filter(|(_, p_ty)| p_ty == &ty.name)
        .map(|(fn_name, _)| fn_name.as_str())
        .collect();
    if consumers.len() >= 2 {
        let fn_list: Vec<&str> = consumers.into_iter().collect();
        out.push(Violation {
            rule_id: "ARCH-SRP-ANEMIC".to_string(),
            principle: "SOLID — Single Responsibility & Rich Domain Model".to_string(),
            file: owner.unit.rel_path.clone(),
            line: ty.line,
            subject: Some(ty.name.clone()),
            summary: format!(
                "Wide data bag '{}' bundles {} fields with {} method(s) while {} module functions ({:?}) unpack it procedurally",
                ty.name,
                ty.declared_fields.len(),
                own_methods,
                fn_list.len(),
                fn_list
            ),
            explanation: "Stuffing 10+ fields into an anemic parameter struct and peeling behavior off into free functions smuggles wide signatures and multiple responsibilities past cohesion and argument limits.".to_string(),
            remedy: "Decompose the wide bag into cohesive 3–6 field domain value objects that own their own behavior methods.".to_string(),
            authority: owner.comp.authorities.first().cloned(),
        });
    }
}
