# Architecture

Tecton models a repository's declared architecture in `tecton.toml` (or `architecture.toml`) and verifies it against a unified structural `CodeGraph` extracted from live source trees via embedded Tree-sitter grammars and pinned `qlty 0.641.0`.

## Six-Tier Clean Architecture Model

Every role in a Tecton manifest binds to one of six inward-ordered Clean Architecture tiers (`LayerTier`):

1. `foundation` (tier 0) — primitives, shared contracts, and zero-dependency utilities.
2. `domain-value` (tier 1) — immutable domain records, specifications, and polymorphic value hierarchies.
3. `domain-mechanism` (tier 2) — domain algorithms, spatial/numerical kernels, and language/format adapters.
4. `domain-policy` (tier 3) — composable domain rules and policy evaluators.
5. `application` (tier 4) — use-case workflows and cross-component coordination.
6. `delivery` (tier 5) — CLI, HTTP, worker, and UI entrypoints.

Runtime dependencies flow inward (`target_tier <= source_tier`), constrained further by role allow/forbid lists, component `may_depend_on` / `forbid_depend_on` rules, and `public_contracts` encapsulation boundaries.

## Internal Component Structure

Tecton dogfoods its own manifest ([tecton.toml](../tecton.toml)) across five components:

| Component | Role (`LayerTier`) | Responsibility |
| ---- | ---- | ---- |
| `tecton.domain` | `domain` (`domain-value`) | `Manifest` schema and boundary-drift diffing against Git `HEAD`, `CompiledComponentMatcher`, language-neutral `CodeGraph` (import resolution, transitive subtype closure, LCOM4 connected components, transitive immutability), `CheckReport`, and remediation playbooks. |
| `tecton.ast` | `extractor` (`domain-mechanism`) | `WorkspaceScanner` and `LanguageExtractor` implementations for Python (`tree-sitter-python`), Rust (`tree-sitter-rust`, supporting single-crate and multi-crate workspaces), and TypeScript/TSX (`tree-sitter-typescript`), sharing member/chain traversal via `MemberSyntaxSpec`. |
| `tecton.rules` | `evaluator` (`domain-policy`) | `ArchitectureEngine` executing `RuleEvaluator` implementations for manifest integrity, cycles, dependencies & Law of Demeter, Open/Closed polymorphism, Liskov & Interface Segregation, SRP & immutability, self-bootstrapped `qlty 0.641.0` smells, and custom mechanisms. |
| `tecton.arconis` | `bridge` (`application`) | `.arconis` parser verifying `source` and `anchor` symbol targets and bidirectional `Arconis: <diagram>#item=<id>` comments, plus `arconis emit` canvas layer generation. |
| `tecton.cli` | `cli` (`delivery`) | `clap` command routing, `tecton init` starter scaffolding, AST-validated manifest mutators, and the inverted playbook-first terminal/JSON reporter. |

## Manifest Drift Detection

On every `tecton check`, `ArchitectureEngine` compares the working manifest against `HEAD:<manifest>` in Git and prints explicit `MANIFEST BOUNDARY DRIFT vs HEAD` notices whenever an edit adds exemptions, promotes a component to an outer tier, widens `may_depend_on` / `may_depend_on_roles`, removes `forbid_depend_on` / `public_contracts`, or relaxes `immutability` or `forbid_tag_switches`.

## Related Decisions

- [ADR 0001 — Embedded Tree-sitter AST Core Paired with Pinned Qlty and Native Linters](adr/0001-embedded-treesitter-and-pinned-qlty.md)
