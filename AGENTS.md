# Agent Guide

Tecton is a zero-daemon Rust CLI that enforces Clean Architecture boundaries, SOLID OOP invariants, Qlty structural maintainability, and Arconis diagram links across Python, Rust, and TypeScript repositories.

## Read first

| Topic | Link |
| ---- | ---- |
| Workspace overview and quickstart | [README.md](README.md) |
| Documentation index | [docs/README.md](docs/README.md) |
| Architecture and component tiers | [docs/architecture.md](docs/architecture.md) |
| Rule catalogue and linter split | [docs/rules.md](docs/rules.md) |
| CLI usage, installation and GitHub Action | [docs/usage.md](docs/usage.md) |
| Architecture decisions | [docs/adr/README.md](docs/adr/README.md) |
| Portable agent skill | [skills/tecton/SKILL.md](skills/tecton/SKILL.md) |
| Backlog | [docs/backlog.md](docs/backlog.md) |
| Changelog | [CHANGELOG.md](CHANGELOG.md) |

## Critical rules

- Brief every module before editing by running `cargo run --quiet -- brief <path-or-component>`.
- Maintain [tecton.toml](tecton.toml) exclusively through `tecton` CLI mutators (`component`, `pattern`, `exempt`) and keep `tecton check` at zero findings with `Qlty 0.641.0 active`.
- Keep `tecton.domain` pure: domain types (`Manifest`, `CodeGraph`, `Violation`, `CheckReport`) depend on zero Tree-sitter, subprocess, or CLI modules.
- Implement language-specific syntax parsing behind `LanguageExtractor` in `src/ast/` and share cross-language structural traversal through data-driven specifications (`MemberSyntaxSpec`).
- Implement architectural, SOLID, and structural checks behind `RuleEvaluator` in `src/rules/`, pairing every rule with a non-bypass remediation playbook in `src/domain/remediation.rs`.
- Leave single-function scalar metrics (cyclomatic/cognitive complexity, argument count, function/file length, formatting) to native language linters (`ruff`, `clippy`, `eslint`).
- Keep `unsafe_code = "forbid"`, zero `#[allow(...)]` attributes, and every function within `clippy.toml` thresholds (`cognitive-complexity-threshold = 10`, `too-many-arguments-threshold = 6`).
- Ship capabilities enabled by default without feature-disabling flags or external wrapper scripts.

## Code map

| Path | Purpose |
| ---- | ---- |
| `src/domain` | Manifest schema, Clean Architecture tiers, `CodeGraph`, LCOM4/immutability queries, `CheckReport`, and remediation playbooks |
| `src/ast` | Embedded Tree-sitter extractors for Python, Rust, and TypeScript (`LanguageExtractor`, `MemberSyntaxSpec`) |
| `src/rules` | `RuleEvaluator` pipeline for cycles, DIP, encapsulation, Law of Demeter, OCP, LSP, ISP, SRP, immutability, Qlty 0.641.0, and mechanisms |
| `src/arconis.rs`, `src/arconis_emit.rs` | Bidirectional `.arconis` source/anchor verifier and architecture canvas layer emitter |
| `src/cli` | `clap` CLI (`init`, `overview`, `brief`, `patterns`, `inspect`, `graph`, `check`, mutators, `arconis`) and playbook-first reporter |
| `tests/` | Integration tests across Python, Rust, TypeScript, Qlty duplication, Arconis sync, and self-dogfooding |
| `skills/tecton/SKILL.md` | Portable coding-agent skill distributed to consuming repositories |
| `action.yml`, `scripts/install.sh` | Composite GitHub Action and standalone release binary installer |

## Commands

| Command | Purpose |
| ---- | ---- |
| `make ci` | Format check, strict Clippy (`cognitive_complexity <= 10`), all tests, and self `tecton check` |
| `make format`, `make format-check` | Format Rust code or check formatting with `rustfmt` |
| `make lint` | Run `cargo clippy --locked --all-targets -- -D warnings -W clippy::cognitive_complexity` |
| `make test` | Run unit and multi-language integration tests |
| `make check` | Build release binary and run `./target/release/tecton check` on Tecton itself |
| `make install` | Install `tecton` locally via `cargo install --path . --locked --force` |
