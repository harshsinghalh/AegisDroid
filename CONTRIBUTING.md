# Contributing to AegisDroid

Thanks for helping build AegisDroid. Follow the licensing boundaries, verification checks, and writing rules below before opening a pull request.

## License and clean-room rules

AegisDroid is licensed under Apache-2.0 (`LICENSE`).

- Do not copy source code verbatim from GPL projects (`Open-Mobile-Emulator`, `imaxisXD/iris`, or similar repositories). Study architectural patterns and re-implement them cleanly in Rust or TypeScript.
- Keep `BSD-3-Clause` attribution intact for any `crosvm` patch files under `tools/crosvm/`.
- Never commit proprietary ARM translation binaries (`libhoudini`, `libndk_translation`), Android system images, GGUF weights, or hardcoded unverified third-party mirrors.
- Never commit fabricated benchmark numbers, mocked Android gameplay screenshots, or placeholder checksums.

## Local setup and checks

### Rust crates (Linux and Windows)

Root `Cargo.toml` sets `default-members = ["crates/*"]` so core crates build and test on Linux without WebKit2GTK headers.

```bash
cargo test --workspace --locked
cargo clippy --workspace --all-targets -- -D warnings
```

Keep Windows-only Win32, WHPX, DXGI, WASAPI, `WM_INPUT`, and XInput APIs behind `#[cfg(windows)]` with clean non-Windows fallbacks. Use `#[serde(rename_all = "camelCase")]` on every IPC struct and enum crossing Tauri.

### Desktop shell and headless Chrome checks

Requires `bun` and Google Chrome/Chromium.

```bash
cd apps/desktop
bun install --frozen-lockfile
bun run typecheck
bun run test
bun run build
cd ../..
node scripts/verify-ui.mjs
node scripts/capture-media.mjs
```

### Documentation and Humanizer check

Update `README.md` marker blocks after changing `docs/benchmarks/latest.json` or `docs/media/`:

```bash
node scripts/update-readme.mjs
node scripts/update-readme.mjs --check
```

`--check` validates marker freshness, bans hype words and em-dash spam across Markdown and YAML templates, and verifies all 7 required disclosures in `README.md` under `## Known limitations`.

Lint commit messages before pushing:

```bash
git log -1 --pretty=%B | node scripts/update-readme.mjs --stdin-commit
```

## Media and benchmark honesty rules

- Prefix non-WHPX UI captures in `docs/media/` with `ui-shell-`.
- Prefix real Windows WHPX captures with `whpx-`.
- Leave unmeasured hypervisor and competitor fields in `docs/benchmarks/latest.json` as `null` with `status: "pending_windows_whpx_hardware"`.
- Submit real Windows WHPX run results through the **WHPX hardware benchmark** issue template.

## Architectural decisions

Record non-trivial design changes in `rust/DECISIONS.md` by appending a new numbered ADR. Do not renumber or delete prior ADRs. Keep `rust/GLOSSARY.md` synchronized with any new public Rust or TypeScript contract symbols.

## Pull requests

Run the applicable checks above, describe exact commands executed and any environment limits (for example, Linux without WHPX), and fill out `.github/PULL_REQUEST_TEMPLATE.md`.
