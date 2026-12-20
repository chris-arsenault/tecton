# Changelog

## [0.1.0] - 2026-12-19

### Added

- Standalone `tecton` CLI (`init`, `overview`, `brief`, `patterns`, `inspect`, `graph`, `check`, `component`, `pattern`, `exempt`, `arconis`) with `tecton.toml` and `architecture.toml` discovery.
- Embedded Tree-sitter AST extractors for Python, Rust (single-crate and multi-crate workspaces), and TypeScript/TSX.
- Clean Architecture and SOLID OOP rule suite covering component/module acyclicity, inward tier direction, public-contract encapsulation, Law of Demeter, polymorphic Open/Closed dispatch, Liskov substitution, Interface Segregation, LCOM4 cohesion, anti-anemic-bag modeling, transitive domain value immutability, and inline suppression bans.
- Self-bootstrapping, SHA-256-verified `qlty 0.641.0` structural maintainability integration (`ARCH-QLTY-DUP`, `ARCH-QLTY-NESTING`, `ARCH-QLTY-BOOL`) and inverted playbook-first agent remediation reporter.
- Bidirectional Arconis `.arconis` diagram link verification and architecture layer emission.
- Composite GitHub Action (`action.yml`), standalone installer (`scripts/install.sh`), cross-platform release workflow, and portable coding-agent skill (`skills/tecton/SKILL.md`).
