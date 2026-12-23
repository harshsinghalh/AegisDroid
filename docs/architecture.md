# AegisDroid architecture

AegisDroid is a Rust-native Android emulator for Windows 10 22H2+ and Windows 11 x64 using Windows Hypervisor Platform (WHPX), paired with a Tauri v2 desktop shell built in React 18, TypeScript, Tailwind CSS v4, and WebGPU. The workspace uses Apache-2.0 licensing with clean-room implementations of external architectural patterns.

## 1. Workspace layout and crate boundaries

Root `Cargo.toml` sets `default-members = ["crates/*"]` so Linux environments can build, test, and run Clippy across the 8 core Rust crates without installing GTK or WebKit2GTK development headers. `apps/desktop/src-tauri` is built in Ubuntu CI (with WebKit2GTK headers) and Windows CI (`cargo tauri build`).

| Crate | Purpose | Key modules / contracts |
| --- | --- | --- |
| `crates/vmm-core` | Windows `crosvm` WHPX supervisor, CoW overlays, GPT builder, balloon daemon, snapshots, Job Objects | `preflight`, `crosvm_cmd`, `overlay`, `gpt`, `balloon`, `snapshot`, `job_object`, `transport`, `image_manifest`, `supervisor`, `error` |
| `crates/display-bridge` | GPU backend negotiation, DXGI shared texture contract, 2D software framebuffer fallback, frame pacer | `types` (`RefreshRate`, `GraphicsMode`, `BackendNegotiator`), `dxgi`, `framebuffer`, `pacer` (`FrameTelemetry`) |
| `crates/audio-bridge` | Lock-free SPSC PCM ring buffer bridging host WASAPI and guest `virtio-snd` | `ring` (`PcmRingBuffer`, `AudioRingStats`), `backend` (`WasapiBackend` on Windows, `HeadlessSinkBackend` off-Windows) |
| `crates/input-engine` | Raw Win32 `WM_INPUT` to virtual multi-touch (`ABS_MT_*`), MOBA/FPS modes, HUD keymapper, macro engine, XInput | `KeymapProfile`, `KeyBinding`, `MacroProgram`, `TouchEvent`, `ControllerState` (M2 scope) |
| `crates/adb-fast` | Pure-Rust async ADB TCP client, `uiautomator` XML parser, APK/XAPK/APKM sideloader, `screencap` helper | `AdbClient`, `UiNode`, `PackageBundlePlan`, zip-slip-safe extractor, SHA-256 digest reporting (M2 scope) |
| `crates/arm-bridge-contract` | Opt-in ARM64-to-x86_64 translation manifest slot and verifier | `ArmBridgeManifest`, local archive or explicit URL import, `android_api` check, mandatory SHA-256 (zero bundled blobs) |
| `crates/ai-runtime` | Local OpenAI-compatible client, pinned sidecar descriptors, idle auto-unload, grounding, OCR contract, perf advisor | `AiBackendKind`, `AiConfig`, `AiRuntimeStatus`, `AiActionProposal`, `OcrTranslationBox`, `OptionalSidecarSpec` (M3 scope) |
| `crates/stress-bench` | Automated CLI for host summary, boot/resume, balloon idle, soak, multi-instance, zero-orphan, and AI unload checks | Emits `BenchmarkReport` matching `docs/benchmarks/latest.json` (`pending_windows_whpx_hardware` off-WHPX) |

`apps/desktop/src/` holds the React 18 UI shell. `apps/desktop/src-tauri/` hosts Tauri v2 IPC commands and Windows frameless/Acrylic/Mica hooks (M5 integration).

## 2. Virtualization engine and `crosvm` Windows invariants

AegisDroid builds `crosvm.exe` from pinned commit `80376d9fc557e3d6a43de84f43a93e49e535d5dd` in a cached `build-crosvm-windows` GitHub Actions job (M7). Upstream `google/crosvm` publishes no prebuilt Windows releases, and unauthenticated AOSP/CIPD prebuilt links return HTTP 404/405.

`vmm_core::crosvm_cmd::CrosvmCommandBuilder` enforces these Windows `crosvm` rules before spawning a VM:

1. Invoke `run-mp` instead of bare `run` when attaching `--block` devices.
2. Omit `--virtio-snd` on Windows so the broker auto-creates vhost-user `snd` backed by WASAPI.
3. Omit `--shared-dir` and `--net slirp` on Windows because they are Unix-only or crash at startup.
4. Bind `--socket` and two-way `virtio-console` ports to Windows named pipes (`\\.\pipe\<name>`), where `crosvm` acts as server and AegisDroid acts as client.
5. Emit `--block` arguments before `virtio-console` arguments (`b/171215421`).
6. Place the guest kernel path positionally at the end of `argv` without a `--kernel` flag.
7. Default `--gpu` to `backend=2d` unless `gfxstream` dependencies (`gfxstream_backend.lib` and `aemu`) are explicitly opted in.

### Composite GPT disk and mandatory `frp` partition

Android's `PersistentDataBlockService` opens `/dev/block/by-name/frp` during boot. Missing `frp` crashes `system_server`. `vmm_core::gpt::GptDiskBuilder` writes deterministic 512-byte-sector GPT images with protective MBR (`0x55AA`), 1 MiB alignment (`2048` sectors), IEEE CRC-32 checksums, and a 1 MiB `frp` partition alongside `misc`, `boot_{a,b}`, `init_boot_{a,b}`, `vendor_boot_{a,b}`, `vbmeta*`, `super`, `userdata`, and `metadata`.

`scripts/fetch-guest-image.ps1` emits a matching `<imageId>.gpt-layout.json` plan on Windows after verifying the downloaded archive.

### Process lifetime and zero-orphan teardown

`vmm_core::job_object::JobObjectGuard` wraps spawned child processes in a Win32 Job Object configured with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`. If the desktop host exits or crashes, the Windows kernel terminates `crosvm.exe` and any helper children automatically. On non-Windows hosts, `JobObjectGuard` tracks child PIDs and process groups and issues `SIGTERM` followed by `SIGKILL`.

### Snapshots and balloon memory reclamation

- **Balloon daemon**: `vmm_core::balloon::BalloonDaemon` polls every `2000 ms` and sends `virtio-balloon` target adjustments when guest apps go idle.
- **Snapshots**: `vmm_core::snapshot::SnapshotManager` stores atomic metadata and SHA-256 digests around `crosvm` suspend/resume commands. Because upstream `crosvm` marks snapshotting experimental with an unstable CBOR directory format, every snapshot record carries `experimental_upstream = true`.

## 3. Guest image dual manifest

Installers ship zero Android disk images. First-run setup pulls from two verified upstream entries (plus an opt-in local Cuttlefish zip import):

| Image ID | Channel | Upstream source | Size (bytes) | Upstream digest check | License |
| --- | --- | --- | ---: | --- | --- |
| `aosp-x86_64-api36` | Default | `https://dl.google.com/android/repository/sys-img/android/x86_64-36_r02.zip` | `844,217,077` | SHA-1 `829c076e8ff448a336097ae25a355b495ba36e2c` (records local SHA-256 after verification) | `android-sdk-license` |
| `bliss-os-x86_64-v16.9.7` | Optional | SourceForge `Bliss-v16.9.7-x86_64-OFFICIAL-foss-20241011.iso/download` | `2,342,518,784` | SHA-256 `735cb962ec6bd92b62eb82a812831a38d79a0dfdf12b7973d2d0f7ab001ba68e` | Apache-2.0 / GPL-2.0 upstream ISO components |

`fetch-guest-image.ps1` downloads into `.part` staging files, verifies free disk headroom (+2 GiB buffer), checks exact byte length and upstream checksum, deletes `.part` on any error, and avoids Bliss OS 16 `AUTO_INSTALL` because of interactive installer prompts.

## 4. Desktop optical shell and motion system

The frontend lives in `apps/desktop/src/` and bundles `Inter Variable` and `JetBrains Mono` locally via `@fontsource*`, keeping runtime network requests strictly zero CDN.

### Liquid Glass optical pipeline

Modeled on the embedded optical pipeline and parameters from `newtube-liquid-glass` (`refractionHeight: 20`, `refractionOffset: 66`, `dispersion: 0.34`, `tintAlpha: 0.045`, lens spring `dampingRatio: 0.78`, `stiffness: 520`):

- **`core/` (7 modules)**: `concentric.ts` (`innerRadius = max(0, outer - padding)`), `materials.ts`, `morph-path.ts`, `union.ts`, `optics.ts`, `progressive.ts`, `spring.ts`.
- **`gpu/maps.wgsl` + `renderer.ts`**: WebGPU displacement, normal-map, and specular-rim shader loaded via Vite `?raw`. When `navigator.gpu` is absent or `prefers-reduced-transparency: reduce` matches, panels step down cleanly to `css` or `flat`.
- **`dom/shared-backdrop.ts`**: Region-scoped backdrop registry that avoids full-screen bitmap copies and releases listeners on unmount.
- **`dom/filter-budget.ts`**: `FilterBudgetTracker` enforces a strict `<= 1.5 ms/frame` GPU pass cap. Three consecutive overrun frames demote active panels (`webgpu` -> `css` -> `flat`) so UI chrome stays out of the Android game's frame budget.

### Sakuga VFX scoped overlay

`SakugaOverlay.tsx` mounts a single fixed `<canvas class="sakuga-fx">` with `pointer-events: none` and `z-index: 2147483000`. All 18 `--sk-*` CSS variables map to obsidian/platinum/emerald/violet tokens in dark mode and high-contrast slate/emerald tokens in adaptive light mode. `window.SakugaFX` exports version `2` with `auraSwirl`, `kutsunaBolt`, `lines`, `kira`, `ring`, and `puff`.

Default mode is `subtle` (`fxScale: 0.45`, katakana text popups disabled). When `prefers-reduced-motion: reduce` activates or Settings selects `off`, `SakugaFX.calm` turns `true`, particles stop allocating and drawing, and UI state updates continue without blocking.

### Kites Motion sidebar and AI composer bar

- **Sidebar (`components/sidebar/`)**: Far-left `52 px` matte-black `#07080B` icon rail paired with a `236 px` frosted drawer. Right-seam hover displays `ew-resize` cursor and handle; dragging tracks 1:1 with rubber-banding clamped to `[0..280 px]`. Content fades cleanly with `white-space: nowrap` to prevent label wrapping. Release below `118 px` (50%) snaps closed with spring `{ stiffness: 420, damping: 36, mass: 0.8 }`; dragging the collapsed rail edge reopens to `236 px`.
- **AI Prompt Bar (`components/ai-bar/`)**: Collapsible via `Ctrl+Space`. Styling uses `rgba(16, 18, 22, 0.86)`, `border-radius: 24px`, `1px solid rgba(255, 255, 255, 0.08)`, and `backdrop-filter: blur(20px) saturate(160%)`. Bottom perimeter canvas (`LivingGlowVoiceWave.tsx`) renders Web Audio API RMS/FFT bands (or deterministic test overrides via `window.__setVoiceBands`) that clear completely in silence.
- **`MetallicGlassSendButton.tsx`**: `40x40 px` outer ring, `2.5 px` metallic bezel, `35x35 px` `#090A0D` core, `16 px` arrow nudging `-1.5 px` on hover. Pointer tracking runs in a damped-spring `requestAnimationFrame` loop writing `--btn-angle`, `--btn-prox`, and `--btn-halo-opacity` via DOM refs only, producing zero React re-renders per `mousemove`. Uses pure CSS `@property` conic-gradient fallback when shaders are unavailable.

## 5. Local-first AI runtime and privacy model

AegisDroid defaults to loopback-only connections (`allowRemote = false`), zero accounts, and zero telemetry.

- **OpenAI-compatible providers**: Probes Ollama (`http://localhost:11434/v1`), LM Studio (`http://localhost:1234/v1`), Jan (`http://localhost:1337/v1`), and an optional user-supplied custom loopback URL.
- **On-demand pinned sidecars** (not bundled in the installer):
  - `llama.cpp` `b13642` Vulkan x64 (`31,158,122` bytes, SHA-256 `bc28e0f0d391e16449a807cea6ff3ab49b036aaab85c621f5e629d81a30db3b8`) and CPU x64 (`27,765,248` bytes, SHA-256 `fc193cab4a3bc2b927936e15d541736d66e7b29946ce5e64304bf9ea42aaafb6`).
  - `whisper.cpp` `b4938` x64 (`8,361,840` bytes, SHA-256 `c2a4b60edb11f7e11a9191ffb50929535527d4d91c9903dbe3e554583bbbc63d`).
- **Idle unload and Sleep AI**: Preset timeout choices are `5`, `15` (default), `30`, `60`, and `240` minutes. Clicking `Sleep AI` unloads active models and clears resident memory immediately (`Sleeping (~0 MB)`).
- **Risky action confirmation**: `ConfirmDiffModal` (`420 px` card) displays a word-level diff preview for high-risk proposals and supports `Escape`, backdrop cancel, and `Enter` confirm.
- **Voice caveat**: Web Speech API fallback depends on OS/browser speech services. Fully offline speech transcription requires installing the optional `whisper.cpp` `b4938` sidecar.

## 6. IPC contract and honest preview adapter

All IPC structs and enums serialize with `#[serde(rename_all = "camelCase")]`. Commands return `Result<T, AegisError>` using standard codes (`WHPX_UNAVAILABLE`, `SHA256_MISMATCH`, `SHA1_MISMATCH`, `ADB_TIMEOUT`, `AI_UNREACHABLE`, `UNSUPPORTED_PLATFORM`, `INVALID_MANIFEST`, `ZIP_SLIP_REJECTED`, `API_LEVEL_MISMATCH`, `CONFIRMATION_REQUIRED`, `SIDECAR_MISSING`, `PROCESS_FAILED`).

Command groups cover preflight/settings, VM lifecycle/snapshots/balloon, guest image manifests, display/audio telemetry (`<= 2 Hz`), keymaps/macros/touch, ADB/sideload/screencap, ARM bridge import/status, AI/sidecars/OCR/voice, and latest benchmark report. Full command and event names live in `PROJECT.md` and `rust/GLOSSARY.md`.

When `window.__TAURI_INTERNALS__` is absent (such as standalone headless Chrome preview), `apps/desktop/src/lib/ipc.ts` switches to `mock-ui-preview`, displaying `Awaiting WHPX guest` with `fpsAvg: null` and `pending_windows_whpx_hardware`. It never renders fake gameplay or invented FPS readings.

## 7. ARM64-to-x86_64 opt-in slot

No proprietary translation binaries (`libhoudini` or `libndk_translation`) and no hardcoded third-party mirror URLs exist anywhere in the repository or UI bundle. Users who supply their own archive or URL must pass a valid 64-character SHA-256 hex digest and matching `android_api` version before import succeeds.

## 8. Five-tier verification model

| Tier | Environment | Verified items |
| --- | --- | --- |
| T1 | Linux Rust | `cargo test` and `cargo clippy --all-targets -- -D warnings` on `crates/*`, plus `rust/parity/` replay suites |
| T2 | Linux Frontend + Chrome 158 | `bun run typecheck`, Vitest unit suite, Vite production build, 13-scenario CDP verification (`scripts/verify-ui.mjs`), `ui-shell-*` captures |
| T3 | Linux Docs + Scripts | `node scripts/update-readme.mjs --check`, `node --check scripts/*.mjs`, `jq` schema validation, `.ps1` static audit |
| T4 | GitHub Actions (`windows-latest`) | MSVC compile of `#[cfg(windows)]` hooks, cached `build-crosvm-windows`, NSIS setup `.exe` and portable `.exe`, `SHA256SUMS.txt`, provenance attestation, `v0.1.0-alpha.1` pre-release |
| T5 | Live Windows WHPX PC | Android boot, `< 6 s` cold boot, `< 1.5 s` warm resume, balloon reclaim, 30 to 60 min soak, multi-instance, zero-orphan teardown, AI idle unload, `whpx-*` captures |

Non-WHPX captures in `docs/media/` use the `ui-shell-` prefix. Live Windows WHPX captures added later must use `whpx-`. Every unmeasured hypervisor and competitor row in `docs/benchmarks/latest.json` stays `null` with `status: "pending_windows_whpx_hardware"`.
