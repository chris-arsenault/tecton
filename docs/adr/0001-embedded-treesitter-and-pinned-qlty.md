# 0001 — Embedded Tree-sitter AST Core Paired with Pinned Qlty and Native Linters

- Status: Accepted
- Date: 2026-12-19

## Context

AI coding agents author and refactor polyglot repositories (Python, Rust, TypeScript) quickly, which makes architectural boundary erosion, anemic parameter bags, fake `@dataclass(frozen=True)` accumulators, string-tag dispatch tables, and copy-pasted clone blocks a primary maintenance risk. At the same time, each language already has an authoritative fast linter (`ruff`, `clippy`, `eslint`) for single-function scalar metrics, and Ahara CI standardizes on pinned `qlty 0.641.0` for AST structural duplication and control-flow smell detection.

We needed a single, standalone architecture and SOLID OOP tool that agents query before editing (`brief`, `inspect`, `graph`) and run continuously (`check`) without background daemons, JVM/Python runtime dependencies, competing scalar metric definitions, or wrapper scripts.

## Decision

Build Tecton as a single static Rust binary embedding `tree-sitter-python`, `tree-sitter-rust`, and `tree-sitter-typescript` behind a pure `CodeGraph` domain model, auto-provisioning SHA-256-verified `qlty 0.641.0` for clone and control-flow smells and delegating single-function scalar metrics exclusively to native language linters, while rendering all findings through an inverted, playbook-first agent remediation report.

## Alternatives considered

- **External query engines (Semgrep, CodeQL, Joern, or Tach)** — rejected because they either cover only imports in a single language (Tach), require heavy external runtimes/databases (CodeQL, Joern), or cannot compute cross-file transitive subtype hierarchies, LCOM4 connected field-method components, and bidirectional Arconis diagram links in milliseconds.
- **Reimplementing scalar complexity/length/argument lints and AST clone hashing inside Tecton** — rejected because competing scalar metric definitions fight `ruff`, `clippy`, and `eslint`, while shelling out to the exact SHA-256-pinned `qlty 0.641.0` binary keeps local agent checks 100% aligned with CI engineering reports and wraps raw duplication clusters in component-aware SOLID extraction playbooks.

## Consequences

- `tecton` compiles to one portable binary with zero runtime daemons and scans polyglot repositories in milliseconds (plus ~0.5–1.5s when `qlty 0.641.0` runs).
- Consuming repositories get identical architectural, SOLID OOP, and structural duplication enforcement locally and via `uses: chris-arsenault/tecton@main` without copying wrapper scripts.
- Adding support for another language requires implementing one `LanguageExtractor` adapter into `FileUnit` while reusing every existing Clean Architecture, SOLID, Qlty, and Arconis evaluator unchanged.
