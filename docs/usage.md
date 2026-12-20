# Usage, Installation & CI Integration

Tecton ships as a standalone static binary (`tecton`), a Cargo crate, a composite GitHub Action, and a portable coding-agent skill.

## Local Installation

### Prebuilt Release Binary (Linux x86_64/aarch64, macOS Apple Silicon)

[scripts/install.sh](../scripts/install.sh) downloads the requested GitHub Release archive, verifies its SHA-256 digest against `SHA256SUMS`, and installs `tecton` into `~/.local/bin` (configurable via `TECTON_INSTALL_DIR` and `TECTON_VERSION`), falling back to `cargo install` when building an unreleased revision:

```bash
curl --proto '=https' --tlsv1.2 -fsSL https://raw.githubusercontent.com/chris-arsenault/tecton/main/scripts/install.sh | bash
```

### Cargo Install from Git

```bash
cargo install --git https://github.com/chris-arsenault/tecton.git --locked
```

## GitHub Actions Integration

Add the composite action to any workflow job after `actions/checkout`:

```yaml
- uses: chris-arsenault/tecton@main
```

Optional inputs on [action.yml](../action.yml):

| Input | Purpose |
| ---- | ---- |
| `version` | Release tag (e.g. `v0.1.0` or `latest`) |
| `root` | Repository root directory to check |
| `manifest` | Custom manifest path relative to `root` |
| `args` | CLI arguments passed to `tecton` (set `""` to install on `PATH` without running immediately) |

On Linux `x86_64` and `aarch64`, `tecton` automatically downloads, SHA-256-verifies, and caches pinned `qlty 0.641.0` under `~/.cache/ahara/qlty-0.641.0` (overrideable via `TECTON_QLTY_BIN` or `TECTON_QLTY_CACHE_DIR`) whenever `.qlty/qlty.toml` is present at the Git root.

## Manifest Discovery & Initialization

When `--manifest` is omitted, `tecton` loads `tecton.toml` at `--root`, falling back automatically to `architecture.toml` if present.

Bootstrap a new repository with starter Clean Architecture roles (`foundation`, `domain-value`, `domain-mechanism`, `domain-policy`, `application`, `delivery`) and `.qlty/qlty.toml`:

```bash
tecton init [--name <project-name>]
```

## CLI Commands

```bash
# Pre-edit orientation and inspection
tecton overview [--json]
tecton brief <file-path-or-component-id> [--json]
tecton patterns [role-id] [--json]
tecton inspect <file-path-or-component-id> [--json]
tecton graph [--component <component-id>] [--json]

# Architecture, SOLID OOP, and Qlty verification
tecton check
tecton check --summary
tecton check --component <component-id>
tecton check --changed
tecton check --json

# CLI-validated manifest mutations
tecton component set <id> --role <role> --responsibility "<text>" --path "<glob>" [--contract <mod-or-sym>] [--allow <comp-id>] [--forbid <comp-or-mod>]
tecton component remove <id>
tecton pattern set <id> --role <role> --title "<title>" --when "<guidance>" [--contract <path:Symbol>] [--reference <path:Symbol>]
tecton exempt add --rule <RULE_ID> --target <path[:Symbol]> --reason "<architectural justification>"
tecton exempt list

# Arconis diagram integration
tecton arconis check [path/to/diagram.arconis]
tecton arconis emit [--layer architecture]
```
