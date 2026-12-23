# Changelog

Dates use UTC. Format follows Keep a Changelog style with plain engineering notes.

## [v0.1.0-alpha.2] - 2026-12-23

Hardens end-to-end backend wiring across `src-tauri`, the React desktop UI, and Windows `crosvm.exe` runtime DLL staging. Live Windows WHPX hardware verification remains pending.

### Changed
- **Desktop host (`apps/desktop/src-tauri/`)**:
  - Added atomic local JSON persistence (`storage.rs`) under app data for settings, instances, keymap profiles, and ARM bridge state.
  - Wired `OverlayManager` CoW qcow2 v3 overlay creation, cloning, and deletion on instance commands when a verified base image exists on disk.
  - Wired `CrosvmSupervisor` (`run-mp` + `JobObjectGuard`) into `start_instance` and `stop_instance` on Windows WHPX hosts.
  - Added streaming HTTPS downloader (`downloader.rs` via `reqwest` + `rustls-tls`) with `.part` guards, progress IPC events, and checksum checks for `llama-server`, `whisper.cpp`, and dual-manifest guest images.
  - Wired live `LoopbackAiClient` streaming completions in `ai_send_prompt` (with `CancellationToken` cancellation on `ai_sleep_now`), token checks in `ai_confirm_proposal`, real `arm_bridge_contract::import_local_archive` / `uninstall`, and reading `docs/benchmarks/latest.json` in `get_latest_benchmark_report`.
- **Desktop UI (`apps/desktop/src/`)**:
  - Persisted theme, Sakuga mode, AI config, and instance mutations through Tauri IPC while keeping `mock-ui-preview` honest outside Tauri.
  - Added `Refresh` endpoint discovery and `Download & Verify` actions for optional sidecars in Settings and guest images in Onboarding.
- **Windows packaging (`tools/crosvm/build-crosvm-windows.ps1`)**:
  - Added `dumpbin.exe /dependents` PE import audit recording imports into `manifest.json` and skipping unused debug CRT DLLs (`ucrtbased.dll`, `vcruntime140d.dll`, `vcruntime140_1d.dll`, `msvcp140d.dll`).

## [v0.1.0-alpha.1] - 2026-12-23

First public pre-release built and checked on Linux (Rust crates, React 18 desktop shell, headless Chrome 158 verification) with Windows packaging on GitHub Actions (`windows-latest`). Live Windows Hypervisor Platform (WHPX) hardware tests remain pending.

### Added
- **Core Rust workspace (`crates/*`)**:
  - `vmm-core`: WHPX preflight check, `crosvm run-mp` command builder enforcing Windows named-pipe and device-ordering invariants, pure-Rust GPT composite disk builder with mandatory 1 MiB `frp` partition, CoW qcow2 v3 overlay manager, `virtio-balloon` 2 s poll daemon, experimental snapshot metadata manager, Win32 Job Object (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`) and Unix process-group shutdown guard, and dual guest image manifest (`aosp-x86_64-api36` default and `bliss-os-x86_64-v16.9.7` optional).
  - `display-bridge`: GPU backend negotiator (`VulkanGfxstream`, `Dx12Angle`, `Software2d`), DXGI shared surface descriptor, 2D software framebuffer fallback, and 60/90/120/144 Hz frame pacer with parity fixtures.
  - `audio-bridge`: Lock-free SPSC PCM ring buffer with underrun/overrun tracking, Windows WASAPI adapter, and headless sink backend.
  - Workspace stubs and module layout for `input-engine`, `adb-fast`, `arm-bridge-contract`, `ai-runtime`, and `stress-bench` (completed in M2/M3).
- **Desktop shell (`apps/desktop/src/`)**:
  - Deep Obsidian default theme and Adaptive Light theme with local `Inter Variable` and `JetBrains Mono` fonts (zero CDN requests).
  - Liquid Glass optical pipeline (`core/` 7 modules, `gpu/maps.wgsl`, CSS/SVG fallback, `FilterBudgetTracker` capped at `<= 1.5 ms/frame`).
  - Scoped Sakuga VFX overlay (`canvas.sakuga-fx`, `window.SakugaFX` v2, 18 `--sk-*` tokens, `subtle` default, `prefers-reduced-motion` bypass).
  - Kites Motion draggable collapsing sidebar (`52 px` rail, `236 px` drawer, `[0..280 px]` rubber-banding, 50% snap, spring `420/36/0.8`).
  - Floating AI prompt bar (`Ctrl+Space`), Living Glow FFT voice wave, mode selector pill, and `MetallicGlassSendButton` with zero React re-renders on `mousemove`.
  - Honest `Awaiting WHPX guest` viewport, toggleable Keymap HUD and OCR overlay contracts, APK/XAPK/APKM dropzone, Settings (Appearance, Local AI `15 min` default idle unload + `Sleep AI`, empty ARM Bridge opt-in slot, Benchmarks), `ConfirmDiffModal` (`420 px`), and first-run dual-manifest onboarding modal.
- **Automation and documentation**:
  - `scripts/fetch-guest-image.ps1`, `scripts/run-stress-suite.ps1`, `scripts/verify-ui.mjs` (13 headless Chrome CDP scenarios), `scripts/capture-media.mjs` (`ui-shell-*` captures), and `scripts/update-readme.mjs` (marker injection plus Humanizer linter).
  - `docs/architecture.md`, `docs/benchmarks/latest.json`, `docs/media/ui-shell-*.png`, `README.md`, `CONTRIBUTING.md`, `.github/ISSUE_TEMPLATE/*`, and `.github/PULL_REQUEST_TEMPLATE.md`.

### Known limitations
- Windows binaries shipped in `v0.1.0-alpha.1` will be unsigned and trigger SmartScreen warnings. Verify downloads with `SHA256SUMS.txt` and GitHub build provenance.
- All WHPX hypervisor benchmarks and BlueStacks 5 comparisons are `null` (`pending_windows_whpx_hardware`).
- ARM64 translation blobs are not bundled; only an empty opt-in slot with SHA-256 verification exists.
- Android guest images and optional AI/voice sidecars (`llama-server` `b13642`, `whisper.cpp` `b4938`) download separately on first run.
- Tauri v2 backend (`apps/desktop/src-tauri/`), M2/M3 crate implementations, and Windows CI/release workflows land in M5 and M7.
