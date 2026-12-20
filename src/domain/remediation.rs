use std::collections::{BTreeMap, BTreeSet};

use crate::domain::manifest::Manifest;
use crate::domain::matcher::CompiledComponentMatcher;
pub use crate::domain::violation::RemediationPlaybook;
use crate::domain::violation::Violation;

struct BuiltinSpec {
    priority: u8,
    phase: &'static str,
    diagnosis: &'static str,
    recipe: &'static [&'static str],
    forbidden: &'static [&'static str],
}

pub fn build_playbooks(
    violations: &[Violation],
    manifest: &Manifest,
    matcher: &CompiledComponentMatcher,
) -> BTreeMap<String, RemediationPlaybook> {
    let mut by_rule: BTreeMap<&str, Vec<&Violation>> = BTreeMap::new();
    for v in violations {
        by_rule.entry(v.rule_id.as_str()).or_default().push(v);
    }

    let mut out = BTreeMap::new();
    for (rule_id, items) in by_rule {
        let patterns = collect_relevant_patterns(items.as_slice(), manifest, matcher);
        let playbook = if let Some(spec) = builtin_spec(rule_id) {
            RemediationPlaybook {
                rule_id: rule_id.to_string(),
                priority: spec.priority,
                phase_label: spec.phase,
                principle: items[0].principle.clone(),
                diagnosis: spec.diagnosis.to_string(),
                solid_recipe: spec.recipe.iter().map(|s| (*s).to_string()).collect(),
                forbidden_bypasses: spec.forbidden.iter().map(|s| (*s).to_string()).collect(),
                reference_patterns: patterns,
            }
        } else {
            custom_mechanism_playbook(rule_id, items[0], patterns)
        };
        out.insert(rule_id.to_string(), playbook);
    }
    out
}

fn collect_relevant_patterns(
    items: &[&Violation],
    manifest: &Manifest,
    matcher: &CompiledComponentMatcher,
) -> Vec<String> {
    let mut roles = BTreeSet::new();
    for v in items {
        if let Some(comp_id) = matcher.owner_of(&v.file)
            && let Some(comp) = manifest.components.get(comp_id)
        {
            roles.insert(comp.role.as_str());
        }
    }
    manifest
        .patterns
        .iter()
        .filter(|(_, p)| roles.contains(p.role.as_str()))
        .map(|(pid, p)| {
            format!(
                "[{pid}] {} (role '{}') — contracts: {:?}, references: {:?}",
                p.title, p.role, p.contracts, p.references
            )
        })
        .collect()
}

fn custom_mechanism_playbook(
    rule_id: &str,
    sample: &Violation,
    reference_patterns: Vec<String>,
) -> RemediationPlaybook {
    RemediationPlaybook {
        rule_id: rule_id.to_string(),
        priority: 4,
        phase_label: "Phase 4 — Domain Mechanism Integrity",
        principle: sample.principle.clone(),
        diagnosis: sample.summary.clone(),
        solid_recipe: vec![
            sample.remedy.clone(),
            "Route all callers through the sanctioned domain adapter or contract in the owning inner component.".to_string(),
        ],
        forbidden_bypasses: vec![
            "Do NOT silence this check with inline comments (`# noqa`, `# type: ignore`, `#[allow(...)]`, `@ts-ignore`) or `[[exemptions]]`.".to_string(),
            "Do NOT alias or dynamically import the prohibited symbol to hide it from static AST inspection.".to_string(),
        ],
        reference_patterns,
    }
}

fn builtin_spec(rule_id: &str) -> Option<BuiltinSpec> {
    match rule_id {
        "ARCH-UNMAPPED"
        | "ARCH-MANIFEST-EMPTY"
        | "ARCH-MANIFEST-CONTRACT"
        | "ARCH-MANIFEST-PATTERN"
        | "ARCH-MANIFEST-DEP" => Some(manifest_spec()),
        "ARCH-TIER-BYPASS" => Some(tier_bypass_spec()),
        "ARCH-CYCLE-COMP" | "ARCH-CYCLE-MOD" => Some(cycle_spec()),
        "ARCH-DEP" | "ARCH-ENCAP" => Some(dep_and_encap_spec(rule_id)),
        "ARCH-OCP-TAG-SWITCH"
        | "ARCH-OCP-SWITCH"
        | "ARCH-OCP-DOWNCAST"
        | "ARCH-OCP-SELF-LOOKUP" => Some(ocp_spec(rule_id)),
        "ARCH-LSP-OVERRIDE" | "ARCH-LSP-REFUSED" | "ARCH-LSP-ARITY" | "ARCH-ISP-BLOATED"
        | "ARCH-ISP-STUB" => Some(lsp_isp_spec()),
        "ARCH-IMMUT" => Some(immut_spec()),
        "ARCH-SRP-COHESION" | "ARCH-SRP-ANEMIC" => Some(srp_spec()),
        "ARCH-QLTY-DUP" => Some(qlty_dup_spec()),
        "ARCH-LOD" => Some(lod_spec()),
        "ARCH-QLTY-NESTING" | "ARCH-QLTY-BOOL" => Some(qlty_flow_spec(rule_id)),
        "ARCH-SUPPRESS" => Some(suppress_spec()),
        _ => None,
    }
}

fn manifest_spec() -> BuiltinSpec {
    BuiltinSpec {
        priority: 1,
        phase: "Phase 1 — Manifest & Boundary Integrity",
        diagnosis: "Every production file and public contract locator must resolve cleanly in the AST so Clean Architecture and SOLID rules apply with 100% coverage.",
        recipe: &[
            "Assign unmapped files to their true architectural component (`tecton component set ...`).",
            "Place files physically inside the package or crate matching their architectural role (delivery entrypoints belong in outer delivery packages, never inside domain packages).",
            "Update stale `public_contracts` or `[patterns.*]` locators to live AST symbols.",
        ],
        forbidden: &[
            "Do NOT assign an inner domain file to an outer `delivery` or `application` role just to excuse upward imports.",
            "Do NOT delete `require_component_coverage` or `public_contracts` lists.",
        ],
    }
}

fn tier_bypass_spec() -> BuiltinSpec {
    BuiltinSpec {
        priority: 1,
        phase: "Phase 1 — Manifest & Boundary Integrity",
        diagnosis: "An inner component declared `may_depend_on` pointing upward to an outer Clean Architecture tier, inverting the Dependency Rule.",
        recipe: &[
            "Remove the upward `may_depend_on` entry from the architecture manifest.",
            "Keep `foundation` and `domain-value` components strictly limited to immutable domain values, pure functions, and narrow contracts.",
            "Move code that consumes outer mechanisms, policies, or I/O outward into the appropriate higher-tier component, or invert via a narrow trait/protocol/interface defined in the inner tier.",
        ],
        forbidden: &[
            "Do NOT promote a pure `domain-value` component to `domain-policy`, `application`, or `delivery` simply to keep mixed responsibilities in one folder.",
            "Do NOT add upward `may_depend_on_roles` edges on `[roles.*]`.",
        ],
    }
}

fn cycle_spec() -> BuiltinSpec {
    BuiltinSpec {
        priority: 1,
        phase: "Phase 1 — Manifest & Boundary Integrity",
        diagnosis: "Two or more components or runtime modules depend on each other in a cycle (violating the Acyclic Dependencies Principle), preventing independent reasoning and testing.",
        recipe: &[
            "Inspect the cycle edges with `tecton graph --component <id>`.",
            "Extract shared immutable value types inward into a lower-tier component so both modules depend inward on values.",
            "Where an inner mechanism needs outer policy behavior, define a narrow `Protocol` / `trait` / `interface` (`<= max_protocol_methods`) in the inner module and pass the outer implementation in (Dependency Inversion).",
        ],
        forbidden: &[
            "Do NOT hide runtime cycles behind mid-function lazy imports.",
            "Do NOT merge distinct architectural tiers into one giant component to mask a cycle.",
        ],
    }
}

fn dep_and_encap_spec(rule_id: &str) -> BuiltinSpec {
    if rule_id == "ARCH-ENCAP" {
        BuiltinSpec {
            priority: 1,
            phase: "Phase 1 — Manifest & Boundary Integrity",
            diagnosis: "A caller reached past a component's declared `public_contracts` into an internal implementation module.",
            recipe: &[
                "Import through the target component's public facade/contract module (`tecton brief <target-component>`).",
                "If a shared value type genuinely belongs to cross-component vocabulary, move that value type inward into a lower-tier contract module.",
            ],
            forbidden: &[
                "Do NOT blindly expose every internal implementation module in `public_contracts`.",
            ],
        }
    } else {
        BuiltinSpec {
            priority: 1,
            phase: "Phase 1 — Manifest & Boundary Integrity",
            diagnosis: "An inner domain/application module imports directly from an outer or forbidden storage/delivery component (violating Clean Architecture & DIP).",
            recipe: &[
                "Run `tecton brief <component>` to inspect allowed outbound roles and tiers.",
                "Define a narrow domain `Protocol` / `trait` / `interface` in the inner component expressing only what the domain operation requires, and implement the concrete DB/HTTP/filesystem adapter in the outer layer.",
                "Move orchestration glue that coordinates outer subsystems up into the `application` or `delivery` composition root.",
            ],
            forbidden: &[
                "Do NOT carve out `*.adapters` subcomponents inside inner packages with `may_depend_on` exceptions to keep concrete infrastructure imports inside domain directories.",
                "Do NOT relabel an inner module's `role` to `delivery` while leaving it inside a domain package.",
            ],
        }
    }
}

fn ocp_spec(rule_id: &str) -> BuiltinSpec {
    let diag = if rule_id == "ARCH-OCP-SELF-LOOKUP" {
        "A domain base/entry class indexes a global registry (`BY_KEY[...]`, `REGISTRY[...]`) or variant tuple to special-case sibling entries, coupling the base abstraction to concrete variants."
    } else {
        "Behavior is dispatched procedurally by branching or indexing on string tags/discriminator keys (`if/elif`, `match`/`switch`, `x.tag in CONST_SET`, or `DICT[x.tag]`) instead of polymorphic objects."
    };
    BuiltinSpec {
        priority: 2,
        phase: "Phase 2 — SOLID Polymorphism (Open/Closed & Tell-Don't-Ask)",
        diagnosis: diag,
        recipe: &[
            "Model each variant axis as an immutable polymorphic type hierarchy (`@dataclass(frozen=True)` + `@override` in Python, `enum`/trait implementors in Rust, `readonly` class/discriminated-object implementations in TypeScript) whose variants own the behavior method directly.",
            "Mark every subtype override explicitly (`@override` in Python, `override` in TypeScript, trait `impl` in Rust).",
            "Move per-variant tuning parameters onto named fields of the variant itself so adding a new variant requires zero edits to caller dispatch logic.",
        ],
        forbidden: &[
            "Do NOT hoist string literals into a module set/tuple (`if x.kind in SPECIAL_KINDS:`) — `ARCH-OCP-TAG-SWITCH` tracks indirect string sets.",
            "Do NOT replace tag `if/else` or `switch` blocks with string-keyed callback or constant dictionaries (`HANDLERS[x.kind]`, `{'a': 1.0, 'b': 2.0}[this.mode]`).",
            "Do NOT split `if/elif` into sequential `if x.mode == 'a': ... if x.mode == 'b': ...` statements.",
        ],
    }
}

fn lsp_isp_spec() -> BuiltinSpec {
    BuiltinSpec {
        priority: 2,
        phase: "Phase 2 — SOLID Polymorphism (Liskov & Interface Segregation)",
        diagnosis: "A subtype or contract violates behavioral substitutability (missing `@override`/`override`, strengthened parameter arity, `NotImplementedError` refused bequest, or a bloated `Protocol`/`trait`/`interface` forcing no-op stubs).",
        recipe: &[
            "Split wide contracts into role-specific capability interfaces (`<= max_protocol_methods`) so implementers only depend on methods they genuinely fulfill.",
            "Remove inherited methods that a concrete subtype cannot honor by factoring a narrower base abstraction rather than throwing/panicking as a refused bequest.",
            "Keep overriding method signatures contravariant/compatible with the base contract and annotate with `@override` / `override`.",
        ],
        forbidden: &[
            "Do NOT return dummy zero/empty values or empty method bodies just to satisfy a bloated interface (`ARCH-ISP-STUB`).",
        ],
    }
}

fn immut_spec() -> BuiltinSpec {
    BuiltinSpec {
        priority: 3,
        phase: "Phase 3 — Domain Immutability, Cohesion & DRY Extraction",
        diagnosis: "A type in a `frozen-types` domain role is mutable—missing frozen/readonly semantics, inheriting mutable state, declaring mutable collection defaults (`default_factory=list|dict|set`), or mutating fields/collections in place.",
        recipe: &[
            "Declare pure value types as immutable (`@dataclass(frozen=True)` with `tuple[...]` in Python, immutable structs without interior mutability in Rust, `readonly` properties in TypeScript).",
            "Move transient builder/accumulator state into local variables inside a pure constructor/builder function that returns an immutable domain value object.",
        ],
        forbidden: &[
            "Do NOT slap `@dataclass(frozen=True)` or `readonly` onto a class whose methods mutate embedded lists, maps, or sets in place.",
            "Do NOT embed mutable cache maps inside frozen domain-value records.",
        ],
    }
}

fn srp_spec() -> BuiltinSpec {
    BuiltinSpec {
        priority: 3,
        phase: "Phase 3 — Domain Immutability, Cohesion & DRY Extraction",
        diagnosis: "A type bundles multiple unrelated responsibilities—either splitting into disconnected LCOM4 field-method islands (`ARCH-SRP-COHESION`) or stuffing 10+ fields into an anemic parameter bag unpacked by procedural free functions (`ARCH-SRP-ANEMIC`).",
        recipe: &[
            "Partition fields by which operations actually change and vary together into cohesive 3–6 field domain value objects.",
            "Attach each operation directly as a method on the smaller value object whose fields it uses (Rich Domain Model / Tell-Don't-Ask).",
        ],
        forbidden: &[
            "Do NOT silence `ARCH-SRP-COHESION` by peeling methods off a bloated class into top-level `fn(bag: WideInputs)` free functions (`ARCH-SRP-ANEMIC` catches peeled parameter bags).",
            "Do NOT add dummy field reads inside a method to artificially bridge disconnected LCOM4 clusters.",
            "Do NOT bundle 10+ local variables into a methodless scratchpad struct just to stay under a linter's `max-args` threshold.",
        ],
    }
}

fn qlty_dup_spec() -> BuiltinSpec {
    BuiltinSpec {
        priority: 3,
        phase: "Phase 3 — Domain Immutability, Cohesion & DRY Extraction",
        diagnosis: "Qlty AST analysis detected identical or structurally isomorphic code blocks duplicated across locations—indicating missing SOLID polymorphism, Template Method structure, or cohesive value-object constructors.",
        recipe: &[
            "YOU HAVE STRUCTURAL CODE DUPLICATION — PERFORM A SOLID EXTRACTION (NOT A PROCEDURAL MACRO):",
            "If duplication is across variant functions/types in the same domain role: extract a shared base/strategy method (**Template Method** or **Strategy Pattern**) and isolate only the varying formula behind polymorphic hooks or named value fields.",
            "If duplication is across two different components: extract the shared domain concept inward into a lower-tier component both may legally depend on (check `tecton brief <component>`), or invert via a narrow `Protocol` / `trait` / `interface`.",
            "If duplication is repeated multi-line value-object construction boilerplate: add cohesive domain defaults or named constructor methods on the value object itself.",
        ],
        forbidden: &[
            "Do NOT extract a procedural helper taking 6+ positional arguments or boolean `is_variant_b: bool` mode flags.",
            "Do NOT create a 10+ field anemic parameter bag to feed a shared procedural function (`ARCH-SRP-ANEMIC`).",
            "Do NOT cosmetically rename variables or reorder lines just to drop below Qlty's AST similarity mass threshold without unifying the duplicated responsibility.",
        ],
    }
}

fn lod_spec() -> BuiltinSpec {
    BuiltinSpec {
        priority: 3,
        phase: "Phase 3 — Domain Immutability, Cohesion & DRY Extraction",
        diagnosis: "Caller code reaches through multiple nested object internals (`a.b.c`), coupling callers to the transitive internal structure of collaborators (Law of Demeter violation).",
        recipe: &[
            "Add a meaningful domain query or command method on the immediate collaborator `a` (Tell-Don't-Ask) so `a` encapsulates its internal sub-objects.",
        ],
        forbidden: &[
            "Do NOT merely split `a.b.c` across two lines via a throwaway local variable (`tmp = a.b; tmp.c`) — that hides the syntax chain without encapsulating the structural coupling.",
        ],
    }
}

fn qlty_flow_spec(rule_id: &str) -> BuiltinSpec {
    if rule_id == "ARCH-QLTY-BOOL" {
        BuiltinSpec {
            priority: 4,
            phase: "Phase 4 — Composed Control Flow & Domain Predicates",
            diagnosis: "Qlty detected a compound boolean expression with 4+ binary operators, obscuring domain intent inside caller control flow.",
            recipe: &[
                "Extract the condition into a named predicate method on the owning domain object (e.g. `order.is_eligible_for(...)`).",
            ],
            forbidden: &[
                "Do NOT scatter raw multi-clause boolean algebra across orchestrator loops when the condition expresses a domain rule of an entity.",
            ],
        }
    } else {
        BuiltinSpec {
            priority: 4,
            phase: "Phase 4 — Composed Control Flow & Domain Predicates",
            diagnosis: "Qlty detected deeply nested control flow (`level >= 5`), indicating tangled responsibilities, missing guard clauses, or procedural branching inside loops.",
            recipe: &[
                "Flatten preconditions with early-return / `continue` **Guard Clauses**.",
                "Extract the inner loop body or branch into a focused **Composed Method** on the owning domain collaborator or polymorphic strategy.",
            ],
            forbidden: &[
                "Do NOT pass 6+ loop locals out into a disconnected procedural helper function—bind the extracted behavior to the cohesive domain object that owns that state.",
            ],
        }
    }
}

fn suppress_spec() -> BuiltinSpec {
    BuiltinSpec {
        priority: 4,
        phase: "Phase 4 — Domain Mechanism Integrity",
        diagnosis: "Source code contains an inline checker override (`# noqa`, `# type: ignore`, `# pyright: ignore`, `#[allow(clippy::...)]`, `@ts-ignore`, `eslint-disable`).",
        recipe: &[
            "Delete the inline suppression comment and fix the underlying type, lint, or architectural defect directly.",
        ],
        forbidden: &["Agents are strictly forbidden from silencing static verifiers inline."],
    }
}
