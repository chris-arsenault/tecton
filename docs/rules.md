# Rule Catalogue & Language Linter Split

## Responsibility Boundary

Tecton enforces multi-entity architectural boundaries, dependency direction, SOLID object-oriented design invariants, Arconis diagram links, and Qlty structural clone/control-flow extractions across Python, Rust, and TypeScript.

Native language linters (`ruff`, `clippy`, `eslint`) own single-function and single-file scalar metrics: cyclomatic/cognitive complexity, parameter counts, function length, file length, naming conventions, and formatting.

## Inverted Playbook-First Reporting

When `tecton check` detects findings, it emits an execution plan ordered from root-cause architectural inversions outward to local control-flow smells:

1. **Phase 1 — Manifest & Boundary Integrity** (`ARCH-UNMAPPED`, `ARCH-MANIFEST-*`, `ARCH-TIER-BYPASS`, `ARCH-CYCLE-*`, `ARCH-DEP`, `ARCH-ENCAP`)
2. **Phase 2 — SOLID Polymorphism** (`ARCH-OCP-*`, `ARCH-LSP-*`, `ARCH-ISP-*`)
3. **Phase 3 — Domain Immutability, Cohesion & DRY Extraction** (`ARCH-IMMUT`, `ARCH-SRP-*`, `ARCH-QLTY-DUP`, `ARCH-LOD`)
4. **Phase 4 — Composed Control Flow & Domain Mechanism Integrity** (`ARCH-QLTY-NESTING`, `ARCH-QLTY-BOOL`, `ARCH-SUPPRESS`, custom `[[rules]]`)

Each rule group renders its architectural diagnosis, non-bypass SOLID remediation steps, forbidden AST shortcuts, and matching `[patterns.*]` references from the manifest ahead of individual violation sites.

## Built-In Rules

| Rule ID | Principle | Enforcement Mechanism |
| ---- | ---- | ---- |
| `ARCH-UNMAPPED` | Manifest Coverage | Every source file under `project.require_component_coverage` belongs to a declared component. |
| `ARCH-MANIFEST-EMPTY` | Manifest Integrity | Every declared component matches at least one scanned source file. |
| `ARCH-MANIFEST-CONTRACT` | Manifest Integrity | Every `public_contracts` module or `path:Symbol` locator resolves in the live AST. |
| `ARCH-MANIFEST-PATTERN` | Manifest Integrity | Every `[patterns.*]` contract and reference locator resolves in the live AST. |
| `ARCH-MANIFEST-DEP` | Manifest Integrity | Every `may_depend_on` target names an existing component. |
| `ARCH-TIER-BYPASS` | Inward Tier Direction | `component.may_depend_on` authorizes peer or inward dependencies (`target_tier <= source_tier`) and rejects upward holes into outer tiers. |
| `ARCH-CYCLE-COMP` | Acyclic Dependencies (ADP) | Component runtime dependency graph forms a strict DAG (Tarjan strongly connected components). |
| `ARCH-CYCLE-MOD` | Acyclic Modules | Runtime module import graph across Python, Rust, and TypeScript contains zero circular import loops. |
| `ARCH-DEP` | Clean Architecture / DIP | Runtime imports obey Clean Architecture tier direction, role allow/forbid lists, and component `forbid_depend_on` rules. |
| `ARCH-ENCAP` | Component Encapsulation | External callers import only modules or symbols declared in a target component's `public_contracts`. |
| `ARCH-LOD` | Law of Demeter | Cross-object data navigation chains (`a.b.c.d`, excluding `self`/`this`, imported module aliases, and constant leaves) stay within `role.max_chain_depth`. |
| `ARCH-OCP-TAG-SWITCH` | Polymorphism over Tag Switching | On roles with `forbid_tag_switches = true`, rejects multi-branch string-tag dispatch (`if/elif`, `match`/`switch` on object fields, string-set membership, and string-keyed dispatch tables). |
| `ARCH-OCP-SWITCH` | Open/Closed Catalogue Dispatch | Harvests discriminator literals from polymorphic root instantiations and rejects external branching on those variant keys. |
| `ARCH-OCP-DOWNCAST` | Open/Closed Subtype Dispatch | Rejects `isinstance(x, ConcreteSubtype)` and `x instanceof ConcreteSubtype` checks outside the owning polymorphic role. |
| `ARCH-OCP-SELF-LOOKUP` | Variant Independence | Rejects methods inside polymorphic roles that index global registries (`project.registry_identifiers`) or variant key tuples to special-case siblings. |
| `ARCH-LSP-OVERRIDE` | Liskov Substitution | Subclass methods overriding a concrete base method carry explicit `@override` (Python) or `override` (TypeScript). |
| `ARCH-LSP-REFUSED` | Liskov Substitution | Concrete subclasses honor inherited base methods without stubbing them out with `NotImplementedError` / `Not implemented` throws. |
| `ARCH-LSP-ARITY` | Liskov Substitution | Overriding methods require no more mandatory positional arguments than the base contract. |
| `ARCH-ISP-BLOATED` | Interface Segregation | `Protocol`, `trait`, and `interface` declarations stay within `role.max_protocol_methods`. |
| `ARCH-ISP-STUB` | Interface Segregation | Concrete implementers fulfill every interface method without empty no-op bodies or `NotImplemented` throws. |
| `ARCH-IMMUT` | Value Immutability | Roles with `immutability = "frozen-types"` require transitively immutable types with zero mutable collection defaults or post-initializer `self`/`this` field and collection mutations. |
| `ARCH-SRP-COHESION` | Single Responsibility (LCOM4) | Stateful classes/structs and wide records stay within `role.max_stateful_lcom4` connected field-method components. |
| `ARCH-SRP-ANEMIC` | Rich Domain Model | Rejects wide anemic parameter-bag classes/structs unpacked procedurally by multiple free functions in the same module. |
| `ARCH-QLTY-DUP` | DRY -> SOLID Extraction | Runs pinned `qlty 0.641.0` duplication detection, deduplicates clone clusters, and prescribes same-module, intra-component, or cross-component SOLID extractions. |
| `ARCH-QLTY-NESTING` | Composed Control Flow | Wraps `qlty 0.641.0` deep control-flow nesting findings with Guard Clause and Composed Method remediation guidance. |
| `ARCH-QLTY-BOOL` | Named Domain Predicates | Wraps `qlty 0.641.0` compound boolean logic findings with Tell-Don't-Ask predicate extraction guidance. |
| `ARCH-SUPPRESS` | Verification Integrity | Rejects inline checker overrides (`# noqa`, `# type: ignore`, `# pyright: ignore`, `# tecton: ignore`, `#[allow(clippy::...)]`, `#[allow(dead_code)]`, `@ts-ignore`, `@ts-expect-error`, `eslint-disable`). |

## Custom Mechanism Rules (`[[rules]]`)

Repositories declare domain-specific mechanism invariants in `tecton.toml` using `[[rules]]` blocks matching `applies_to_components` or `applies_to_paths` and rejecting `forbid_imports`, `forbid_calls_or_attrs` (supporting leading `.attr` for method/attribute-only matching), or `forbid_identifiers`.
