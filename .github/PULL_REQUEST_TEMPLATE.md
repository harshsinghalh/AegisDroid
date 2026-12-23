## Summary

State what changed and why in plain terms.

## Verification

Check only commands you actually ran in this session:

- [ ] `cargo test --workspace --locked`
- [ ] `cargo clippy --workspace --all-targets -- -D warnings`
- [ ] `cd apps/desktop && bun run typecheck && bun run test && bun run build`
- [ ] `node scripts/verify-ui.mjs`
- [ ] `node scripts/update-readme.mjs --check`
- [ ] Live Windows WHPX run via `scripts/run-stress-suite.ps1` (leave unchecked if running on Linux)

## Checklist

- [ ] No GPL source code copied verbatim; Apache-2.0 clean-room rules followed
- [ ] No proprietary ARM translation blobs, Android images, or GGUF weights committed
- [ ] No fabricated WHPX metrics, fake gameplay screenshots, or placeholder checksums
- [ ] Non-WHPX captures use `ui-shell-`; live WHPX captures use `whpx-`
- [ ] New ADR appended to `rust/DECISIONS.md` if architecture changed
