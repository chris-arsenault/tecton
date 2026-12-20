# Backlog

- Resolve TypeScript `tsconfig.json` `paths` aliases (such as `@/*` and workspace package names in `pnpm-workspace.yaml`) into `CodeGraph` import edges alongside relative `./` and `../` specifiers.
- Add prebuilt macOS `x86_64` and `aarch64` `qlty 0.641.0` archive checksums to `src/rules/qlty.rs` so macOS developers get zero-setup Qlty auto-provisioning matching Linux runners.
- Add `tecton discover` to suggest initial component groupings from directory trees and observed import clusters when onboarding large existing repositories.
