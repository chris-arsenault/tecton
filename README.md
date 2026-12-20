# Tecton

Tecton is an AST-backed software architecture manifest, pre-edit orientation CLI, Clean Architecture & SOLID OOP verifier, and Arconis diagram bridge for AI-authored Python, Rust, and TypeScript repositories.

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

## Quickstart

Install `tecton` locally (prebuilt release binary with Cargo fallback):

```bash
curl --proto '=https' --tlsv1.2 -fsSL https://raw.githubusercontent.com/chris-arsenault/tecton/main/scripts/install.sh | bash
# or build directly from Git:
cargo install --git https://github.com/chris-arsenault/tecton.git --locked
```

Bootstrap a repository, map its components, and verify boundaries:

```bash
tecton init
tecton component set billing.domain \
  --role domain-value \
  --responsibility "Immutable invoice and ledger domain values" \
  --path "src/domain/**/*.rs"
tecton brief src/domain/invoice.rs
tecton check
```

Run in GitHub Actions:

```yaml
- uses: chris-arsenault/tecton@main
```

Install the portable coding-agent skill:

```bash
mkdir -p .agents/skills
cp -R /path/to/tecton/skills/tecton .agents/skills/tecton
```

## Documentation

| Topic | Link |
| ---- | ---- |
| Usage, installation & CI integration | [docs/usage.md](docs/usage.md) |
| Rule catalogue & linter boundary | [docs/rules.md](docs/rules.md) |
| Architecture | [docs/architecture.md](docs/architecture.md) |
| Architecture decisions | [docs/adr/README.md](docs/adr/README.md) |
| Portable agent skill | [skills/tecton/SKILL.md](skills/tecton/SKILL.md) |
| Backlog | [docs/backlog.md](docs/backlog.md) |
| Changelog | [CHANGELOG.md](CHANGELOG.md) |
| Agent guide | [AGENTS.md](AGENTS.md) |

## License

MIT — see [LICENSE](LICENSE).
