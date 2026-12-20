---
name: tecton
description: >-
  Query, verify, and maintain a repository's software architecture manifest (`tecton.toml` or `architecture.toml`),
  Clean Architecture boundaries, SOLID OOP invariants, Qlty structural smells, and Arconis diagram links using `tecton`.
  Activate before adding or refactoring modules, onboarding a repository (`tecton init`), remediating architectural
  or SOLID violations, registering components or extension patterns, or syncing Arconis diagrams.
---

# Tecton Architecture & SOLID OOP Workflow

`tecton` is a zero-daemon AST architecture verifier and agent orientation CLI for Python, Rust, and TypeScript repositories.

## Responsibility Split with Language Linters

- **`tecton check`** owns multi-entity architectural boundaries and pinned `qlty 0.641.0` structural maintainability checks: component tiers & inward dependency direction (`ARCH-DEP`, `ARCH-TIER-BYPASS`), component/module acyclicity (`ARCH-CYCLE-COMP`, `ARCH-CYCLE-MOD`), public contract encapsulation (`ARCH-ENCAP`), Law of Demeter (`ARCH-LOD`), polymorphic Open/Closed dispatch vs tag switching (`ARCH-OCP-*`), Liskov substitution (`ARCH-LSP-*`), narrow protocols/traits/interfaces (`ARCH-ISP-*`), LCOM4 cohesion & anti-bag modeling (`ARCH-SRP-COHESION`, `ARCH-SRP-ANEMIC`), transitive domain value immutability (`ARCH-IMMUT`), structural duplication & control-flow smells (`ARCH-QLTY-DUP`, `ARCH-QLTY-NESTING`, `ARCH-QLTY-BOOL`), mechanism bans, and Arconis diagram link sync.
- **`tecton check` emits an inverted, playbook-first report:** Read `REMEDIATION EXECUTION ORDER`, `CORRECT (NON-BYPASS) REMEDIATION`, `FORBIDDEN SHORTCUTS`, and `REPO REFERENCE PATTERNS` at the head of each rule block before editing affected sites.
- **Native language linters (`ruff`, `clippy`, `eslint`)** own scalar single-function/file metrics: cyclomatic/cognitive complexity, parameter count, function/file length, naming, unused arguments, and formatting.

## Onboarding a Repository

If neither `tecton.toml` nor `architecture.toml` exists at the repository root:

```bash
tecton init
tecton component set <component.id> \
  --role <foundation|domain-value|domain-mechanism|domain-policy|application|delivery> \
  --responsibility "<single clear responsibility>" \
  --path "<repo-relative-glob>"
tecton check
```

## Pre-Edit Procedure

1. **Brief before editing:** Before modifying a module or adding a feature, run:
   ```bash
   tecton brief <path-or-component-id>
   ```
   Read its Clean Architecture tier, allowed outbound dependencies, `public_contracts`, OOP invariants (`immutability`, `polymorphic_roots`, `require_override`), and approved extension patterns.
2. **Inspect types and edges when refactoring:**
   ```bash
   tecton inspect <path-or-component-id>
   tecton graph --component <component-id>
   ```
3. **Verify incrementally:**
   ```bash
   tecton check --changed
   tecton check --component <component-id>
   ```

## Manifest Maintenance & Anti-Bypass Rules (Agent-Only Authoring)

- Maintain the manifest through `tecton` CLI mutators (`component set`, `component remove`, `pattern set`, `exempt add`), which validate path globs and live AST symbol locators before saving.
- **Never weaken architectural boundaries, punch upward `may_depend_on` tier holes (`ARCH-TIER-BYPASS`), relabel inner domain modules to outer delivery roles, loosen language linter thresholds, or add inline suppressions** (`# noqa`, `# type: ignore`, `# pyright: ignore`, `#[allow(...)]`, `@ts-ignore`, `eslint-disable`). `tecton check` diffs the manifest against Git `HEAD` and reports role/tier promotions, boundary widenings, and new exemptions.
- **Perform genuine SOLID refactorings rather than AST evasions:**
  - Do **not** slap `@dataclass(frozen=True)` or `readonly` onto mutable accumulators/caches that mutate embedded lists, maps, or sets in place (`ARCH-IMMUT` inspects collection mutations).
  - Do **not** replace string-tag `if/elif`/`switch`/`match` blocks with string `frozenset` constants (`x.kind in SPECIAL_KINDS`) or string-keyed callback/value dictionaries (`HANDLERS[x.kind]`); model variants as immutable polymorphic types overriding behavior methods (`@override` / `override` / trait `impl`).
  - Do **not** peel methods off a bloated class into procedural `fn(bag: WideInputs)` free functions or bundle 10+ local variables into an anemic parameter bag (`ARCH-SRP-ANEMIC`). Decompose into cohesive 3–6 field domain value objects owning their behavior.
  - Do **not** split `a.b.c.d` across two lines (`tmp = a.b; tmp.c.d`) to hide Law of Demeter coupling; add a Tell-Don't-Ask query/command method on `a`'s type.

## Remediation Execution Order

1. **Phase 1 — Manifest & Boundaries (`ARCH-UNMAPPED`, `ARCH-MANIFEST-*`, `ARCH-TIER-BYPASS`, `ARCH-CYCLE-*`, `ARCH-DEP`, `ARCH-ENCAP`):** Ensure 100% file coverage, break cycles from inner tiers outward by extracting pure value types inward, and invert outward dependencies behind narrow inner contracts (`<= max_protocol_methods`).
2. **Phase 2 — SOLID Polymorphism (`ARCH-OCP-*`, `ARCH-LSP-*`, `ARCH-ISP-*`):** Replace tag switches and concrete downcasts with polymorphic hierarchies and segregate wide interfaces.
3. **Phase 3 — Immutability, Cohesion & DRY Extractions (`ARCH-IMMUT`, `ARCH-SRP-*`, `ARCH-QLTY-DUP`, `ARCH-LOD`):** Make `frozen-types` roles transitively immutable, split `LCOM4 > 1` classes by field-method cluster, unify Qlty clone clusters via Template Method / Strategy / Value-Object constructors, and encapsulate multi-hop chains.
4. **Phase 4 — Control Flow & Mechanisms (`ARCH-QLTY-NESTING`, `ARCH-QLTY-BOOL`, `ARCH-SUPPRESS`, custom `[[rules]]`):** Flatten deep nesting with Guard Clauses + Composed Methods, move compound boolean logic into named domain predicates, and clear native language linters + `tecton arconis check`.
