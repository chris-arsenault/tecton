use crate::domain::code_graph::{FileUnit, Language, MethodDef, TypeDef, TypeKind, strip_generics};
use crate::domain::manifest::RoleSpec;
use crate::domain::violation::Violation;
use crate::rules::contract::{EvaluationContext, RuleEvaluator};

pub struct LspAndIspRule;

impl RuleEvaluator for LspAndIspRule {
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
            let auth = comp.authorities.first().cloned();
            for ty in &unit.types {
                if matches!(ty.kind, TypeKind::Protocol | TypeKind::Trait) {
                    check_protocol_size(unit, ty, role, auth.as_deref(), out);
                } else {
                    let sub = SubtypeCheckCtx {
                        unit,
                        ty,
                        require_override: role.require_override,
                        authority: auth.as_deref(),
                    };
                    check_subclass_contracts(ctx, &sub, out);
                }
            }
        }
    }
}

struct SubtypeCheckCtx<'a> {
    unit: &'a FileUnit,
    ty: &'a TypeDef,
    require_override: bool,
    authority: Option<&'a str>,
}

impl SubtypeCheckCtx<'_> {
    fn requires_explicit_override(&self, method: &MethodDef, base_is_interface: bool) -> bool {
        if !self.require_override || base_is_interface || method.name == "constructor" {
            return false;
        }
        let supports_marker = matches!(self.unit.language, Language::Python | Language::TypeScript);
        supports_marker && !method.has_override_marker
    }
}

fn check_protocol_size(
    unit: &FileUnit,
    ty: &TypeDef,
    role: &RoleSpec,
    authority: Option<&str>,
    out: &mut Vec<Violation>,
) {
    let Some(max_methods) = role.max_protocol_methods else {
        return;
    };
    let count = ty
        .methods
        .iter()
        .filter(|m| !m.name.starts_with("__"))
        .count();
    if count > max_methods {
        out.push(Violation {
            rule_id: "ARCH-ISP-BLOATED".to_string(),
            principle: "SOLID — Interface Segregation".to_string(),
            file: unit.rel_path.clone(),
            line: ty.line,
            subject: Some(ty.name.clone()),
            summary: format!(
                "Interface '{}' declares {count} methods (max_protocol_methods = {max_methods})",
                ty.name
            ),
            explanation: "Wide protocols force implementers to depend on and stub methods they do not use.".to_string(),
            remedy: "Split the interface into narrower capability protocols aligned with distinct caller roles.".to_string(),
            authority: authority.map(str::to_string),
        });
    }
}

fn check_subclass_contracts(
    ctx: &EvaluationContext<'_>,
    sub: &SubtypeCheckCtx<'_>,
    out: &mut Vec<Violation>,
) {
    for base_raw in &sub.ty.bases {
        let base_name = strip_generics(base_raw);
        if is_stdlib_meta_base(base_name) {
            continue;
        }
        for (_, base_ty) in ctx.graph.lookup_types(base_name) {
            check_against_base_type(sub, base_ty, out);
        }
    }
}

fn is_stdlib_meta_base(base_name: &str) -> bool {
    matches!(
        base_name,
        "Protocol" | "ABC" | "BaseModel" | "Enum" | "StrEnum" | "IntEnum" | "Exception"
    )
}

fn check_against_base_type(sub: &SubtypeCheckCtx<'_>, base_ty: &TypeDef, out: &mut Vec<Violation>) {
    let base_is_interface = matches!(base_ty.kind, TypeKind::Protocol | TypeKind::Trait);
    for method in &sub.ty.methods {
        if method.name.starts_with("__") {
            continue;
        }
        let Some(base_method) = base_ty.methods.iter().find(|bm| bm.name == method.name) else {
            continue;
        };
        check_override_marker(sub, base_ty, method, base_is_interface, out);
        check_refused_or_stubbed(sub, base_ty, method, base_method, out);
        check_arity_precondition(sub, base_ty, method, base_method, out);
    }
}

fn check_override_marker(
    sub: &SubtypeCheckCtx<'_>,
    base_ty: &TypeDef,
    method: &MethodDef,
    base_is_interface: bool,
    out: &mut Vec<Violation>,
) {
    if sub.requires_explicit_override(method, base_is_interface) {
        let marker = if sub.unit.language == Language::TypeScript {
            "override"
        } else {
            "@override"
        };
        out.push(Violation {
            rule_id: "ARCH-LSP-OVERRIDE".to_string(),
            principle: "SOLID — Liskov Substitution".to_string(),
            file: sub.unit.rel_path.clone(),
            line: method.line,
            subject: Some(format!("{}.{}", sub.ty.name, method.name)),
            summary: format!(
                "Method '{}.{}' overrides '{}.{}' without `{marker}`",
                sub.ty.name, method.name, base_ty.name, method.name
            ),
            explanation: format!(
                "Explicit `{marker}` markers protect subtype contracts against silent signature drift when base classes evolve."
            ),
            remedy: format!("Annotate the overriding method with `{marker}`."),
            authority: sub.authority.map(str::to_string),
        });
    }
}

fn check_refused_or_stubbed(
    sub: &SubtypeCheckCtx<'_>,
    base_ty: &TypeDef,
    method: &MethodDef,
    base_method: &MethodDef,
    out: &mut Vec<Violation>,
) {
    if sub.ty.is_abstract {
        return;
    }
    let base_is_interface = matches!(base_ty.kind, TypeKind::Protocol | TypeKind::Trait);
    if method.is_abstract_or_not_implemented && !base_method.is_abstract_or_not_implemented {
        out.push(Violation {
            rule_id: "ARCH-LSP-REFUSED".to_string(),
            principle: "SOLID — Liskov Substitution (Refused Bequest)".to_string(),
            file: sub.unit.rel_path.clone(),
            line: method.line,
            subject: Some(format!("{}.{}", sub.ty.name, method.name)),
            summary: format!(
                "Subclass '{}' refuses inherited contract method '{}.{}' by raising NotImplementedError",
                sub.ty.name, base_ty.name, base_method.name
            ),
            explanation: "A subtype must be substitutable wherever its supertype is expected without throwing unexpected NotImplementedError.".to_string(),
            remedy: "Extract the optional capability into a separate narrow protocol (ISP) or provide a valid domain behavior.".to_string(),
            authority: sub.authority.map(str::to_string),
        });
    }
    if base_is_interface && (method.is_empty_stub || method.is_abstract_or_not_implemented) {
        out.push(Violation {
            rule_id: "ARCH-ISP-STUB".to_string(),
            principle: "SOLID — Interface Segregation".to_string(),
            file: sub.unit.rel_path.clone(),
            line: method.line,
            subject: Some(format!("{}.{}", sub.ty.name, method.name)),
            summary: format!(
                "Implementer '{}' stubs protocol method '{}.{}' with a no-op or NotImplementedError",
                sub.ty.name, base_ty.name, base_method.name
            ),
            explanation: "Empty or raising stubs on an interface implementation indicate the protocol bundles responsibilities this implementer does not support.".to_string(),
            remedy: format!(
                "Segregate '{}' into smaller protocols so implementers only bind to operations they genuinely fulfill.",
                base_ty.name
            ),
            authority: sub.authority.map(str::to_string),
        });
    }
}

fn check_arity_precondition(
    sub: &SubtypeCheckCtx<'_>,
    base_ty: &TypeDef,
    method: &MethodDef,
    base_method: &MethodDef,
    out: &mut Vec<Violation>,
) {
    if !base_method.has_varargs
        && !method.has_varargs
        && method.required_arity > base_method.required_arity
    {
        out.push(Violation {
            rule_id: "ARCH-LSP-ARITY".to_string(),
            principle: "SOLID — Liskov Substitution".to_string(),
            file: sub.unit.rel_path.clone(),
            line: method.line,
            subject: Some(format!("{}.{}", sub.ty.name, method.name)),
            summary: format!(
                "Override '{}.{}' requires {} positional parameter(s), strengthening precondition over '{}.{}' ({})",
                sub.ty.name,
                method.name,
                method.required_arity,
                base_ty.name,
                base_method.name,
                base_method.required_arity
            ),
            explanation: "Liskov Substitution forbids subtypes from demanding more mandatory arguments than their base contract.".to_string(),
            remedy: "Match the base method signature or make additional subtype parameters optional.".to_string(),
            authority: sub.authority.map(str::to_string),
        });
    }
}
