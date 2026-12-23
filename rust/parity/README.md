# Parity Record/Replay Suites (`rust-anything` methodology)

Each crate with hot-path pure-Rust logic keeps deterministic JSONL regression suites under `rust/parity/<crate>/`:

- `inputs.jsonl`: one JSON object per line describing the input scenario (`{"caseId": "...", "fn": "...", "args": [...]}`).
- `cases.jsonl`: one JSON object per line pairing the deterministic input with the expected exact output (`{"caseId": "...", "fn": "...", "input": {...}, "expected": {...}}`).

## Rules

1. Never hand-edit expected values in `cases.jsonl` just to silence a regression. Update expectations only when a deliberate spec change adds or supersedes an ADR in `rust/DECISIONS.md`.
2. Keep floating-point assertions explicit with tolerance documented per field (`tol`).
3. Replay tests live in each crate's `tests/parity.rs` and run automatically under `cargo test --workspace --locked`.

## Current Suites

| Directory | Crate | Coverage |
|---|---|---|
| `display-bridge/` | `display-bridge` | Frame pacer FPS avg, 1% low, 0.1% low, p50/p95, dropped frames, jitter, and backend negotiation fallback |
| `input-engine/` | `input-engine` | Planned in Milestone 2 |
| `adb-fast/` | `adb-fast` | Planned in Milestone 2 |
| `ai-runtime/` | `ai-runtime` | Planned in Milestone 3 |
