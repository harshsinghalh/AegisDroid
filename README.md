# AegisDroid

AegisDroid is a Rust-native Android emulator for Windows 10 22H2+ and Windows 11 x64 built on `crosvm` and Windows Hypervisor Platform (WHPX), paired with a Tauri v2 desktop shell and an opt-in local-first AI copilot.

Status: `v0.1.0-alpha.1` pre-release in progress. Core Rust virtualization crates and the React 18 desktop shell compile and pass tests on Linux; live Windows WHPX guest boot, soak testing, and GPU frame pacing remain pending on real Windows hardware.

## What AegisDroid includes

- **Rust virtualization core (`crates/vmm-core`, `display-bridge`, `audio-bridge`)**: `crosvm run-mp` command validation for Windows invariants, pure-Rust GPT composite disk builder with mandatory 1 MiB `frp` partition, copy-on-write qcow2 v3 overlays, 2 s `virtio-balloon` polling, Win32 Job Object (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`) shutdown, DXGI/Vulkan contract with 2D software framebuffer fallback, 60/90/120/144 Hz frame pacer, and lock-free WASAPI audio ring buffer.
- **Desktop optical shell (`apps/desktop/src/`)**: Deep Obsidian default theme and Adaptive Light theme with bundled `Inter Variable` and `JetBrains Mono` fonts (zero CDN requests), Liquid Glass WebGPU shader (`maps.wgsl`) with `<= 1.5 ms/frame` budget guard and CSS/flat fallback, scoped Sakuga VFX canvas respecting `prefers-reduced-motion`, Kites Motion draggable collapsing sidebar (`52 px` rail, `236 px` drawer), and a bottom-center AI prompt bar (`Ctrl+Space`) with Living Glow FFT voice wave and a zero-rerender `MetallicGlassSendButton`.
- **Local-first AI copilot**: Loopback-only by default (`allowRemote = false`), zero accounts, zero telemetry. Probes Ollama (`http://localhost:11434/v1`), LM Studio (`http://localhost:1234/v1`), Jan (`http://localhost:1337/v1`), or a custom URL. Optional pinned sidecars (`llama-server` `b13642` and `whisper.cpp` `b4938`) download on demand with SHA-256 verification. Idle auto-unload presets span `5`, `15` (default), `30`, `60`, and `240` minutes, with an instant `Sleep AI` control returning the runtime to `Sleeping (~0 MB)`.
- **Dual guest image manifest**: No Android disk image ships inside the installer. First-run setup pulls AOSP x86_64 API 36 rev 2 (`dl.google.com`, SHA-1 verified then SHA-256 recorded locally) by default, or optional Bliss OS `v16.9.7` Generic FOSS (SourceForge, SHA-256 verified), plus a local Cuttlefish zip import slot.
- **Input, ADB, and ARM slot**: Workspace boundaries define `input-engine`, `adb-fast` (APK/XAPK/APKM zip-slip-safe sideloading), and an empty opt-in `arm-bridge-contract` slot requiring user-supplied archives/URLs and SHA-256 digests.

## Quick start (Windows 10 22H2+ / Windows 11 x64)

1. Enable Windows Hypervisor Platform and hardware virtualization in UEFI/BIOS. In an administrator PowerShell window:

```powershell
Enable-WindowsOptionalFeature -Online -FeatureName HypervisorPlatform -All
```

2. Download the `v0.1.0-alpha.1` NSIS installer or portable `.exe` bundle plus `SHA256SUMS.txt` from [GitHub Releases](https://github.com/harshsinghalh/AegisDroid/releases).
3. Verify the file checksum before launching:

```powershell
Get-FileHash .\AegisDroid-setup.exe -Algorithm SHA256
```

   Pre-release builds are unsigned, so Windows SmartScreen may show an unknown publisher warning. Click **More info**, confirm the SHA-256 matches `SHA256SUMS.txt` and GitHub build provenance, then click **Run anyway**.
4. Fetch a guest image with `scripts/fetch-guest-image.ps1`:

```powershell
# Default: AOSP x86_64 API 36 rev 2 (requires accepting android-sdk-license)
.\scripts\fetch-guest-image.ps1 -ImageId aosp-x86_64-api36 -AcceptAndroidSdkLicense

# Optional: Bliss OS v16.9.7 Generic FOSS
.\scripts\fetch-guest-image.ps1 -ImageId bliss-os-x86_64-v16.9.7

# Preview without downloading
.\scripts\fetch-guest-image.ps1 -ImageId aosp-x86_64-api36 -DryRun
```

5. After running on real WHPX hardware, capture benchmarks via:

```powershell
.\scripts\run-stress-suite.ps1 -Suite all -CrosvmPath .\crosvm.exe -GuestImagePath .\guest-images\x86_64-36_r02.zip
```

## Benchmarks

Every hypervisor row and BlueStacks 5 comparison row stays `null` / `Pending` until real runs finish on Windows WHPX hardware. Linux numbers come strictly from headless Chrome 158 UI verification and Rust unit tests.

<!-- aegis:metrics:start -->
Snapshot generated: `2026-12-23T13:33:34.000Z` | Overall status: `pending_windows_whpx_hardware`

| Metric | Value | Target | Status |
| --- | --- | --- | --- |
| Chrome UI scenarios passed | 13 scenarios | 13/13 | `measured_linux_chrome` |
| Chrome UI JS heap used | 4.96 MB | < 120 MB | `measured_linux_chrome` |
| Metallic send mousemove rerenders | 0 renders | 0 renders | `measured_linux_chrome` |
| Liquid Glass budget cap (guard verified) | 1.5 ms | <= 1.5 ms | `measured_linux_chrome` |
| Sidebar drag frame p95 (SwiftShader CPU) | 383.3 ms | <= 16.67 ms (GPU) | `measured_linux_chrome` |
| Rust unit tests passed (M1 baseline) | 74 | all green | `measured_linux_ci` |
| Parity replay cases passed (M1 baseline) | 50 | all green | `measured_linux_ci` |
| Cold boot (5x median) | Pending | < 6000 ms | `pending_windows_whpx_hardware` |
| Warm snapshot resume (5x median) | Pending | < 1500 ms | `pending_windows_whpx_hardware` |
| Idle balloon reclaimed RAM | Pending | >= 50% idle reclaim | `pending_windows_whpx_hardware` |
| 30 min soak memory growth | Pending | < 50 MB | `pending_windows_whpx_hardware` |
| Multi-instance boot check | Pending | pass | `pending_windows_whpx_hardware` |
| Orphan processes after exit | Pending | 0 count | `pending_windows_whpx_hardware` |
| AI idle unload residual RAM | Pending | ~0 MB | `pending_windows_whpx_hardware` |
| BlueStacks 5 side-by-side | Pending | same WHPX PC | `pending_windows_whpx_hardware` |
<!-- aegis:metrics:end -->

## Screenshots and captures

All files prefixed `ui-shell-` were captured directly from the built React shell in headless Linux Chrome 158 with no Android guest running. Live Windows WHPX captures added later must use the `whpx-` prefix.

<!-- aegis:media:start -->
![Living Glow voice bar comparing silent obsidian rest against active FFT spectral edge bands.](docs/media/ui-shell-ai-bar-living-glow.png)
*Desktop shell UI verification (Linux headless Chrome; no Android guest running): Living Glow voice bar comparing silent obsidian rest against active FFT spectral edge bands.*

- [Interactive shell clip (ui-shell-interaction.webm)](docs/media/ui-shell-interaction.webm) (Desktop shell UI verification, Linux headless Chrome; no Android guest running)
![Keymap HUD control pins and empty OCR translation overlay contract over the viewport.](docs/media/ui-shell-keymap-hud.png)
*Desktop shell UI verification (Linux headless Chrome; no Android guest running): Keymap HUD control pins and empty OCR translation overlay contract over the viewport.*

![Adaptive light theme with dark ink contrast and light glass surface tokens.](docs/media/ui-shell-light-theme.png)
*Desktop shell UI verification (Linux headless Chrome; no Android guest running): Adaptive light theme with dark ink contrast and light glass surface tokens.*

![MetallicGlassSendButton close-up sweep across pointer angles with zero extra React re-renders.](docs/media/ui-shell-metallic-send-angles.png)
*Desktop shell UI verification (Linux headless Chrome; no Android guest running): MetallicGlassSendButton close-up sweep across pointer angles with zero extra React re-renders.*

![Default dark shell (obsidian canvas, Kites Motion sidebar, AI capsule, honest awaiting-WHPX viewport).](docs/media/ui-shell-obsidian-home.png)
*Desktop shell UI verification (Linux headless Chrome; no Android guest running): Default dark shell (obsidian canvas, Kites Motion sidebar, AI capsule, honest awaiting-WHPX viewport).*

![First-run dual-manifest guest image selector (AOSP API 36 default and optional Bliss OS v16.9.7).](docs/media/ui-shell-onboarding.png)
*Desktop shell UI verification (Linux headless Chrome; no Android guest running): First-run dual-manifest guest image selector (AOSP API 36 default and optional Bliss OS v16.9.7).*

![Reduced-motion mode respecting `prefers-reduced-motion: reduce`.](docs/media/ui-shell-reduced-motion.png)
*Desktop shell UI verification (Linux headless Chrome; no Android guest running): Reduced-motion mode respecting `prefers-reduced-motion: reduce`.*

![Local AI settings (15 min default idle unload, Sleep AI) and empty opt-in ARM bridge slot.](docs/media/ui-shell-settings-ai-arm.png)
*Desktop shell UI verification (Linux headless Chrome; no Android guest running): Local AI settings (15 min default idle unload, Sleep AI) and empty opt-in ARM bridge slot.*

![Sidebar contact sheet: expanded 236 px drawer, mid-drag tracking, and snapped 52 px icon rail.](docs/media/ui-shell-sidebar-drag-states.png)
*Desktop shell UI verification (Linux headless Chrome; no Android guest running): Sidebar contact sheet: expanded 236 px drawer, mid-drag tracking, and snapped 52 px icon rail.*
<!-- aegis:media:end -->

## Architecture summary

Read [docs/architecture.md](docs/architecture.md) for full crate responsibilities, `crosvm` Windows invariants, Liquid Glass WGSL fallback details, Sakuga `--sk-*` tokens, IPC schemas, and the 5-tier verification model. Architectural decision records live in [rust/DECISIONS.md](rust/DECISIONS.md), and symbol mappings live in [rust/GLOSSARY.md](rust/GLOSSARY.md).

## Build from source

### Prerequisites

- Rust stable (`rustc` 1.85+ with edition 2024 support)
- `bun` 1.2+ and Node.js 22+
- Google Chrome or Chromium (for `scripts/verify-ui.mjs` and `scripts/capture-media.mjs`)
- On Linux desktop builds of `apps/desktop/src-tauri`: WebKit2GTK and GTK3 development headers (excluded from root `default-members` so core crates build headless)
- On Windows: Visual Studio C++ Build Tools, Windows SDK, and `crosvm.exe` built from pinned commit `80376d9fc557e3d6a43de84f43a93e49e535d5dd`

### Commands

```bash
# Core Rust crates (Linux or Windows)
cargo test --workspace --locked
cargo clippy --workspace --all-targets -- -D warnings

# Desktop UI shell
cd apps/desktop
bun install --frozen-lockfile
bun run typecheck
bun run test
bun run build
cd ../..

# Headless Chrome 13-scenario verification and media capture
node scripts/verify-ui.mjs
node scripts/capture-media.mjs

# Documentation markers and Humanizer lint
node scripts/update-readme.mjs --check
```

## Known limitations

- **Unsigned binaries and Windows SmartScreen**: Release `.exe` installers and portable bundles are unsigned during `v0.1.0-alpha.1` because no code-signing certificate is configured. Windows SmartScreen displays a warning on first launch; confirm integrity with `SHA256SUMS.txt` and GitHub build provenance attestations.
- **Windows Hypervisor Platform requirement**: Running Android guests requires Windows 10 22H2+ or Windows 11 x64 with WHPX enabled (`HypervisorPresent=True`) and a DirectX 12 or Vulkan GPU. Linux KVM and macOS hypervisors are not supported in `v0.1.0-alpha.1`.
- **ARM64-to-x86_64 translation compatibility**: AegisDroid bundles zero proprietary ARM translation blobs (`libhoudini` or `libndk_translation`) and zero hardcoded third-party mirrors. Compatibility with ARM-only apps depends on supplying your own archive or URL through the opt-in slot with SHA-256 verification and a matching `android_api`.
- **Pending live-WHPX hardware verification**: Linux build machines lack WHPX and `/dev/kvm`. All hypervisor metrics (`coldBootMedian5xMs`, `warmSnapshotResumeMedian5xMs`, `idleBalloonReclaimedMb`, `soakMemoryGrowthMb`, `multiInstanceBootOk`, `orphanProcessesAfterExit`, `aiIdleUnloadResidualMb`) and BlueStacks 5 comparisons are `null` with `status: "pending_windows_whpx_hardware"`. No fabricated boot, FPS, RAM, or competitor numbers appear in this repository.
- **Pre-release status**: AegisDroid ships as a `v0.1.0-alpha.1` pre-release until live Windows WHPX boot, soak, multi-instance, zero-orphan teardown, and `whpx-*` media captures pass on physical hardware. Upstream `crosvm` snapshotting is also marked experimental.
- **External first-run downloads**: Guest images (default AOSP/Cuttlefish x86_64 API 36 rev 2 and optional Bliss OS `v16.9.7` Generic FOSS) and optional AI/voice sidecars (`llama-server` `b13642`, `whisper.cpp` `b4938`) are not bundled in the installer and download separately on first run with SHA-1 or SHA-256 verification.
- **Offline and voice input caveat**: Core operation uses zero accounts and zero telemetry, and local models run offline after download. Browser Web Speech API fallback depends on OS/browser speech services; fully offline voice transcription requires downloading the optional `whisper.cpp` `b4938` sidecar.

## License

Apache-2.0. See [LICENSE](LICENSE). See [CONTRIBUTING.md](CONTRIBUTING.md) for clean-room rules and contribution checks.
