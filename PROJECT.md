# Project: AegisDroid

> Rust-native Android emulator for Windows 10 22H2+ / Windows 11 x64 (WHPX) with Liquid Glass WebGPU optical shell, Kites Motion sidebar, Sakuga VFX, and local-first AI copilot.
> Target repository: `https://github.com/harshsinghalh/AegisDroid` (public, Apache-2.0)
> Pre-release target: `v0.1.0-alpha.1` (promoted to `v0.1.0` only after live Windows WHPX hardware verification passes)

## Architecture

- **Workspace root**: `/home/antigravity/AegisDroid`
- **License**: `Apache-2.0` (clean-room re-implementation of architectural patterns from `Open-Mobile-Emulator` [`GPL-2.0`] and `imaxisXD/iris` [`GPL-3.0-only`] — NO GPL source code copied verbatim; `crosvm` & `serapis/tools/crosvm/*.patch` are `BSD-3-Clause`; `serapis` is `Apache-2.0`; `rust-anything`, `sakuga-vfx`, `humanizer` are `MIT`).
- **Linux vs Windows compilation guardrail**: This devbox lacks `libwebkit2gtk-4.1-dev`, `libgtk-3-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`, `libsoup-3.0-dev`, `xdo`, `alsa`, `ffmpeg`, `mingw`, `makensis`, `cargo-xwin`, and `/dev/kvm`. Therefore:
  - Root `Cargo.toml` sets `default-members = ["crates/*"]` so local Linux `cargo test` and `cargo clippy --all-targets -- -D warnings` pass cleanly across all 8 core crates without GTK headers.
  - `apps/desktop/src-tauri` is built/checked in `ubuntu-latest` CI (with WebKit2GTK `-dev` libs installed) and in `windows-latest`/`windows-2025` CI (`cargo tauri build`).
  - Every `crates/*` crate uses clean `#[cfg(windows)]` for real Win32/WHPX/Job Object/DXGI/WASAPI/WM_INPUT/XInput APIs and honest `#[cfg(not(windows))]` implementations (no broken stubs, no fake metrics).
- **Verified upstream dependency strategy (zero fabricated URLs or hashes)**:
  - **`crosvm.exe`**: No official prebuilt Windows release exists (`google/crosvm` has 0 releases/tags, AOSP prebuilts 404, CIPD 405). `release.yml` runs a cached `build-crosvm-windows` job at pinned commit `80376d9fc557e3d6a43de84f43a93e49e535d5dd` with `--no-default-features --features "audio,balloon,document-features,gpu,qcow,usb,libvda-stub,virtio_wl,whpx,composite-disk"` and BSD-3-Clause patches (2D presenter `StretchDIBits`/`WM_APP_PRESENT`, multi-display, per-scanout touch, non-blocking named pipe `WouldBlock`), staging `crosvm.exe` + runtime DLLs (`libslirp-0.dll`, `r8Brain.dll`, `VCRUNTIME140.dll`). SHA-256 is computed in CI from the built artifact.
  - **Windows `vmm-core` invariants** (verified from `serapis` & `crosvm` source):
    - Invoke `run-mp` (never bare `run` when attaching `--block`).
    - Omit `--virtio-snd` on Windows (broker auto-creates vhost-user `snd` + WASAPI).
    - Omit `--shared-dir` and `--net slirp` on Windows (Unix-only / crashes).
    - Control `--socket` and two-way virtio-consoles use `\\.\pipe\<name>` (crosvm is server, host is client).
    - GPT composite/raw disk builder includes `frp` partition (1 MiB) so `PersistentDataBlockService` does not crash `system_server`.
    - Bind Win32 Job Objects (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`) for zero-orphan shutdown (stronger than `taskkill /T /F`).
  - **AI Sidecar `llama.cpp` (on-demand download, NOT bundled in installer)**:
    - Verified tag: `b13642` (note: `releases/latest` `v1.2.0` has 0 Windows zips).
    - Vulkan x64: `https://github.com/ggml-org/llama.cpp/releases/download/b13642/llama-b13642-bin-win-vulkan-x64.zip` (`31,158,122` bytes, GitHub API `sha256: bc28e0f0d391e16449a807cea6ff3ab49b036aaab85c621f5e629d81a30db3b8`).
    - CPU x64 fallback: `https://github.com/ggml-org/llama.cpp/releases/download/b13642/llama-b13642-bin-win-cpu-x64.zip` (`27,765,248` bytes, GitHub API `sha256: fc193cab4a3bc2b927936e15d541736d66e7b29946ce5e64304bf9ea42aaafb6`).
    - Uses built-in `--sleep-idle-seconds` plus supervisor idle unload timer (`5..=240` min, default `15` min) and instant `"Sleep AI"` button.
  - **Voice Sidecar `whisper.cpp` (on-demand download, NOT bundled in installer)**:
    - Verified non-prerelease tag: `b4938`: `https://github.com/ggml-org/whisper.cpp/releases/download/b4938/whisper-bin-x64.zip` (`8,361,840` bytes, GitHub API `sha256: c2a4b60edb11f7e11a9191ffb50929535527d4d91c9903dbe3e554583bbbc63d`).
    - Pairs with frontend Web Speech API fallback.
  - **Guest Image Dual Manifest (first-run download, NOT bundled in installer)**:
    - Default: AOSP x86_64 System Image (API 36 rev 2) from `https://dl.google.com/android/repository/sys-img/android/x86_64-36_r02.zip` (`844,217,077` bytes, XML `sha1: 829c076e8ff448a336097ae25a355b495ba36e2c`, `android-sdk-license`; records computed SHA-256 locally after verifying upstream `sha1`). Also accepts user-supplied Cuttlefish zip + build ID (unauthenticated `ci.android.com` direct image zips returned empty/404).
    - Optional: Bliss OS x86_64 `v16.9.7` Generic FOSS from `https://sourceforge.net/projects/blissos-x86/files/Official/BlissOS16/FOSS/Generic/Bliss-v16.9.7-x86_64-OFFICIAL-foss-20241011.iso/download` (`2,342,518,784` bytes, upstream `.iso.sha256: 735cb962ec6bd92b62eb82a812831a38d79a0dfdf12b7973d2d0f7ab001ba68e`).
- **Frontend stack (offline-safe, zero CDN requests)**:
  - `react@18.3.1`, `react-dom@18.3.1`, `typescript@5.9.3`, `vite@6.4.6`, `@vitejs/plugin-react@4.7.0`, `tailwindcss@4.3.5` + `@tailwindcss/vite`, `framer-motion` (React 18 compatible, `12.x` or `15.x`), `lucide-react`, `zustand@5.1.1`, `@tauri-apps/api@2.13.0`, `@tauri-apps/cli@2.13.1`, `@webgpu/types`, `vitest@3.2.7`, `@testing-library/react`, `jsdom`, `@fontsource-variable/inter`, `@fontsource/jetbrains-mono`.
  - Skip `harshsinghalh/.-island-` (HTTP 403, user-confirmed). Combine `harshsinghalh/newtube-liquid-glass` tokens (`refractionHeight: 20`, `refractionOffset: 66`, `dispersion: 0.34`, `blurRadius: 1.15`, `tintAlpha: 0.045`, lens spring `dampingRatio: 0.78, stiffness: 520`, region-scoped capture, non-interactive overlay, `dispose()`) with embedded WebGPU `maps.wgsl` + `filter-budget.ts <= 1.5ms/frame` pipeline.
- **GitHub token note**: `gh` authenticates via a GitHub App token (`X-Oauth-Scopes` empty header). Repo creation, pushing `.github/workflows/*.yml`, and release upload will be tested immediately after Wave 1/2 once the repo exists.

## Code Layout

```
/home/antigravity/AegisDroid/
├── Cargo.toml                     # Workspace root (default-members = ["crates/*"], release LTO=fat, codegen-units=1, strip=symbols)
├── Cargo.lock                     # Committed workspace lockfile
├── LICENSE                        # Apache-2.0
├── PROJECT.md                     # This file
├── README.md                      # Humanizer-clean user documentation with honest Known limitations
├── CHANGELOG.md                   # Humanizer-clean v0.1.0-alpha.1 changelog
├── CONTRIBUTING.md                # Humanizer-clean contributor guide
├── rust/
│   ├── DECISIONS.md               # Numbered ADRs (rust-anything methodology, never renumbered)
│   ├── GLOSSARY.md                # Canonical domain-to-Rust/TS symbol map
│   └── parity/                    # Record/replay JSONL suites & test helpers
│       ├── README.md
│       ├── display-bridge/
│       ├── input-engine/
│       ├── adb-fast/
│       └── ai-runtime/
├── crates/
│   ├── vmm-core/                  # crosvm WHPX supervisor, run-mp flags, CoW qcow2, GPT+frp builder, balloon daemon, snapshots, Job Objects
│   ├── display-bridge/            # virtio-gpu/gfxstream/DXGI contract, 2D software fallback, 60/90/120/144Hz frame pacer & telemetry
│   ├── audio-bridge/              # Lock-free SPSC ring buffer & WASAPI <-> virtio-snd adapter
│   ├── input-engine/              # Raw WM_INPUT -> ABS_MT_*, MOBA skill-shot, FPS mouse-lock/aim-pan/orbit, HUD keymapper, macro engine, XInput
│   ├── adb-fast/                  # Pure-Rust async ADB client, uiautomator XML parser, APK/XAPK/APKM zip-slip-safe sideloader, screencap helper
│   ├── arm-bridge-contract/       # Opt-in ARM64->x86_64 manifest slot, local archive/URL import, SHA-256 verification (ZERO proprietary blobs)
│   ├── ai-runtime/                # OpenAI-compatible client (Ollama/LM Studio/Jan/llama-server), pinned sidecar manager, RAM/VRAM budget, idle unloader (5-240m, default 15m) + Sleep AI, vision/uiautomator grounding, word-diff confirm, auto-keymap, OCR contract, perf advisor, whisper.cpp manager
│   └── stress-bench/              # CLI runner (host-summary, boot-resume, balloon-idle, soak, multi-instance, zero-orphan, ai-unload, all) outputting honest JSON/Markdown
├── apps/
│   └── desktop/
│       ├── package.json / bun.lock / index.html / tsconfig.json / vite.config.ts / vitest.config.ts
│       ├── src-tauri/             # Tauri v2 Rust host, Cargo.toml, build.rs, tauri.conf.json, capabilities/, icons/, src/
│       └── src/
│           ├── lib/ipc.ts         # Tauri IPC wrapper + honest mock-ui-preview adapter (no fake gameplay/metrics)
│           ├── store/             # Zustand state stores
│           ├── styles/            # Obsidian + Adaptive Light CSS tokens, specular typography, @property conic fallback
│           └── components/
│               ├── liquid-glass/  # core/{concentric,materials,morph-path,union,optics,progressive,spring}.ts, gpu/maps.wgsl, dom/{shared-backdrop,filter-budget,lens-layers}.ts, react/control-motion.ts, LiquidChromeBadge.tsx
│               ├── sakuga/        # Scoped pointer-events-none overlay canvas, --sk-* obsidian overrides, prefers-reduced-motion calm bypass
│               ├── sidebar/       # Kites Motion 52px rail + 236px collapsible drawer ([0..280px], 50% snap, spring 420/36/0.8)
│               ├── ai-bar/        # Ctrl+Space Living Glow Voice Bar + MetallicGlassSendButton.tsx (40x40, 2.5px bezel, zero React rerenders)
│               ├── viewport/      # Honest awaiting-WHPX canvas, HUD keymap overlay, live OCR/translation overlay, APK/XAPK/APKM drop zone
│               ├── settings/      # Theme, Sakuga, AI endpoints/idle/Sleep AI/sidecars, ARM bridge opt-in slot, ConfirmDiffModal (420px)
│               └── onboarding/    # First-run dual-manifest guest image selector + WHPX preflight status
├── tools/
│   └── crosvm/                    # Pinned commit spec, BSD-3-Clause patch set, Windows MSVC build/stage PowerShell script
├── ci/
│   └── release/tauri.release.conf.json
├── scripts/
│   ├── fetch-guest-image.ps1      # Dual-manifest downloader, SHA-1/SHA-256 verifier, GPT+frp composite disk helper
│   ├── run-stress-suite.ps1       # Windows WHPX runner executing stress-bench -> docs/benchmarks/latest.json + .md
│   ├── verify-ui.mjs              # Headless Chrome CDP verifier (13 scenarios, zero-rerender, budget, light/dark, reduced-motion)
│   ├── capture-media.mjs          # Verified ui-shell-* screenshot/contact-sheet/WebM capturer (honest labels)
│   └── update-readme.mjs          # README marker injector + strict blader/humanizer v5.0.2 + ORIGINAL_REQUEST linter (--check)
├── docs/
│   ├── architecture.md
│   ├── benchmarks/latest.json     # Honest host/UI measurements + pending_windows_whpx_hardware markers
│   └── media/                     # Verified ui-shell-*.png / contact sheets (never fake WHPX gameplay!)
└── .github/
    ├── ISSUE_TEMPLATE/            # Bug, feature, WHPX hardware benchmark submission templates
    ├── PULL_REQUEST_TEMPLATE.md
    └── workflows/
        ├── ci.yml                 # Linux cargo test/clippy/parity + Ubuntu src-tauri check + frontend bun/tsc/build + Chrome UI tests + Humanizer lint
        └── release.yml            # CI gate -> cached build-crosvm-windows -> Windows MSVC cargo tauri build (NSIS + portable .exe) -> SHA256SUMS.txt -> attest-build-provenance -> v0.1.0-alpha.1 pre-release
```

## Feature Inventory

All 66 requirements (`F01`–`F66`) traced in full from `/home/antigravity/.agents/teamwork/ORIGINAL_REQUEST.md` via `/home/antigravity/.agents/teamwork/spec_miner_survey_3/handoff.md`:

| # | Feature | Description | Milestone | Source |
|---|---------|-------------|-----------|--------|
| F01 | Public GitHub repo `harshsinghalh/AegisDroid` | Create & push to `https://github.com/harshsinghalh/AegisDroid` | M7 | L13, L157, L164 |
| F02 | Root `Cargo.toml` & release profile | `lto=fat`, `codegen-units=1`, `strip=symbols`, `default-members=["crates/*"]` | M1 | L82, L85 |
| F03 | `rust/DECISIONS.md` | Numbered immutable ADRs (`rust-anything` methodology) | M1 | L28, L87 |
| F04 | `rust/GLOSSARY.md` | Canonical domain term -> Rust/TS symbol map | M1 | L28, L88 |
| F05 | `rust/parity/` suites | Deterministic `cases.jsonl`/`inputs.jsonl` record/replay regression suites | M1–M3 | L27, L29, L89 |
| F06 | `vmm-core` WHPX preflight | `HypervisorPresent=True` check + friendly remediation | M1 | L15, L126 |
| F07 | `vmm-core` `crosvm` supervisor | `run-mp`, named pipes, loopback tokenized socket, no `--virtio-snd`/`--shared-dir`/`--net slirp` on Win | M1 | L32–36, L91, L126 |
| F08 | `vmm-core` CoW qcow2 overlay manager | Per-instance overlay creation, clone, list, delete | M1 | L91, L126 |
| F09 | `vmm-core` GPT + `frp` composite disk builder | Pure-Rust GPT writer (512B sectors, 1 MiB align, CRC32, `frp` 1 MiB) | M1 | L36, L110 |
| F10 | `vmm-core` `virtio-balloon` daemon | 2s poll loop issuing idle RAM reclamation targets | M1 | L72, L91, L126 |
| F11 | `vmm-core` snapshot suspend/resume | Metadata + `crosvm` control commands (experimental upstream caveat documented) | M1 | L72, L91, L126 |
| F12 | `vmm-core` Win32 Job Object shutdown | `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` + Unix process-group teardown | M1 | L72, L91, L126 |
| F13 | `vmm-core` clean `#[cfg]` cross-platform build | Linux tests/clippy green; real Win32 under `#[cfg(windows)]` | M1 | L126 |
| F14 | `display-bridge` GPU/DXGI contract | Vulkan/DX12/gfxstream negotiation + DXGI shared texture handle | M1 | L34, L92, L127 |
| F15 | `display-bridge` 2D software framebuffer fallback | Automatic degraded-mode fallback | M1 | L92, L127 |
| F16 | `display-bridge` 60/90/120/144Hz frame pacer | Rolling FPS avg, 1% low, 0.1% low, jitter, sparkline | M1 | L92, L127 |
| F17 | `audio-bridge` WASAPI <-> `virtio-snd` ring | Lock-free SPSC ring buffer, underrun/overrun stats, `#[cfg(windows)]` WASAPI | M1 | L34, L94, L129 |
| F18 | `input-engine` `WM_INPUT` -> `ABS_MT_*` | Multi-touch slot synthesis + `#[cfg(windows)]` raw input hook | M2 | L93, L128 |
| F19 | `input-engine` MOBA/FPS modes | Skill-shot aim vectors, mouse-lock, aim-pan, orbit | M2 | L128 |
| F20 | `input-engine` smart HUD keymapper | Serializable profile JSON, conflict check, aspect normalization | M2 | L75, L93, L106 |
| F21 | `input-engine` macro engine | Record/compile/replay AST with wait-for-node, loops, abort | M2 | L75, L128 |
| F22 | `input-engine` XInput/HID controller | Normalizer + deadzones + `#[cfg(windows)]` XInput adapter | M2 | L128 |
| F23 | `adb-fast` pure-Rust async ADB client | CNXN/OPEN/OKAY/WRTE/CLSE/SYNC framing, shell, push, list | M2 | L95, L130 |
| F24 | `adb-fast` `uiautomator` XML parser | Structured node tree for AI grounding & macro selectors | M2 | L95, L130, L132 |
| F25 | `adb-fast` APK/XAPK/APKM sideloader | Zip-slip-safe extraction, SHA-256 display, `pm install-create/write/commit` plan | M2 | L95, L128 |
| F26 | `adb-fast` screen capture helper | `screencap -p`/raw capture with timeout & size guard | M2 | L130 |
| F27 | `arm-bridge-contract` opt-in slot | Manifest schema (`android_api` guard), local archive/URL import, SHA-256 check, ZERO blobs/hardcoded mirrors | M2 | L38, L96, L131, L172 |
| F28 | `ai-runtime` OpenAI-compatible client | Loopback HTTP/1.1 + SSE parser; Ollama `:11434`, LM Studio `:1234`, Jan `:1337`, custom URL | M3 | L42, L97, L132, L169 |
| F29 | `ai-runtime` pinned `llama-server` sidecar manager | `b13642` Vulkan/CPU descriptor + SHA-256 verify + journaled model move + RAM/VRAM budget planner | M3 | L42, L97, L132, L169 |
| F30 | `ai-runtime` idle auto-unload & Sleep AI | `[5, 15, 30, 60, 240]` min (default `15m`), cancel-safe `sleep_ai()`, Ollama `keep_alive: 0` | M3 | L43, L75, L97, L132 |
| F31 | `ai-runtime` vision + `uiautomator` grounding | Risky action flag + word-diff/preview confirmation token | M3 | L44, L75, L97, L132 |
| F32 | `ai-runtime` auto-keymap synthesizer | Generates `input-engine`-validated `KeymapProfile` proposals | M3 | L75, L132 |
| F33 | `ai-runtime` live OCR/translation contract | Region text boxes + local LLM translate adapter | M3 | L75, L132 |
| F34 | `ai-runtime` smart performance advisor | Concrete tuning advice from frame pacer/balloon/GPU/RAM telemetry | M3 | L132 |
| F35 | `ai-runtime` voice-to-action & `whisper.cpp` manager | `b4938` pinned descriptor + SHA-256 + transcript intent router | M3 | L132, L144, L173 |
| F36 | `ai-runtime` offline / zero-telemetry guard | Loopback-only by default (explicit opt-in for remote URL), outbound allowlist, zero analytics | M3 | L44, L73 |
| F37 | `stress-bench` CLI & JSON writer | All 7 modes + honest `pending_windows_whpx_hardware` off-WHPX | M3 | L98, L133, L151 |
| F38 | Design system (Obsidian + Adaptive Light) | `#050A14`/`#0B0E14`/`#141821`, hairline `0.09`, Inter Variable + JetBrains Mono, `#00FF88`/`#E8EDF5` | M4 | L74, L138, L173 |
| F39 | Liquid Glass `core/` (7 modules) | `concentric`, `materials`, `morph-path`, `union`, `optics`, `progressive`, `spring` | M4 | L60, L139 |
| F40 | Liquid Glass `gpu/maps.wgsl` + fallback | WebGPU shader + SVG/CSS fallback | M4 | L61, L139 |
| F41 | Liquid Glass `dom/` + `react/` + `<=1.5ms` budget | `shared-backdrop`, `filter-budget`, `lens-layers`, `control-motion` | M4 | L62, L139 |
| F42 | Liquid-Chrome Pill Badge & Specular Typography | Reusable component + cursor-reactive specular tokens | M4 | L145 |
| F43 | Sakuga VFX scoped overlay | `pointer-events-none` canvas, `window.SakugaFX`, 18 `--sk-*` obsidian vars, subtle-on, `prefers-reduced-motion` | M4 | L47–49, L108, L140, L173 |
| F44 | Kites Motion draggable collapsing sidebar | `52px` `#07080B` rail, `236px` drawer, `ew-resize`, `[0..280px]`, 50% snap, spring `420/36/0.8`, zero wrap | M4 | L50–55, L104, L141 |
| F45 | Floating AI Prompt & Voice Bar (`Ctrl+Space`) | Capsule `rgba(16,18,22,0.86)`, `blur(20px) saturate(160%)`, Living Glow RMS/FFT edge wave, Web Speech + `whisper.cpp`, Mode pill | M4 | L56–57, L105, L142–144 |
| F46 | `MetallicGlassSendButton.tsx` | `40x40`, `2.5px` bezel, `35x35` `#090A0D` core, `16px` `↑` (`-1.5px` hover), `θ=atan2`, `p=clamp(1-d/240,0,1)`, `#7BF0FF`/`#FFD29D`/`#C49BFF`, halo `0.35*p blur(10px)`, ZERO React rerenders per mousemove | M4 | L145 |
| F47 | Viewport + HUD Keymap + Translator + Dropzone | Honest awaiting-WHPX canvas, keymap pins, OCR overlay, APK/XAPK/APKM drop target | M4 | L106, L128, L132 |
| F48 | Settings & `ConfirmDiffModal` (`420px`) | Theme, Sakuga, AI endpoints/idle/Sleep AI/sidecars, ARM slot, destructive/diff preview confirm | M4 | L43–44, L131–132, L140, L172–173 |
| F49 | First-run dual-manifest onboarding | AOSP x86_64 default + Bliss OS optional, real URLs/hashes, WHPX preflight status | M4 | L38, L73, L110, L167 |
| F50 | Tauri v2 `src-tauri` IPC & Win32 hooks | All commands/events, Acrylic/Mica/frameless (`#[cfg(windows)]`), `Ctrl+Space`, drag-drop, Job Object exit | M5 | L100–101 |
| F51 | Tauri bundler & NSIS/portable config | `tauri.conf.json` + `ci/release/tauri.release.conf.json` (`crosvm.exe` resource, no LLM/ARM blobs) | M5, M7 | L16, L101, L121, L154 |
| F52 | `scripts/fetch-guest-image.ps1` | Dual-manifest downloader, SHA-1/SHA-256 verify, GPT+`frp` composite helper | M6 | L73, L110, L167 |
| F53 | `scripts/run-stress-suite.ps1` | Windows WHPX stress runner -> JSON + Markdown | M6 | L111, L133, L151 |
| F54 | `scripts/capture-media.mjs` & `scripts/verify-ui.mjs` | Node 22 WebSocket + Chrome CDP 13-scenario verifier & `ui-shell-*` media capture | M6 | L48, L112, L150–151 |
| F55 | `scripts/update-readme.mjs` + Humanizer linter | Marker injection + all 26 `blader/humanizer` v5.0.2 rules + `ORIGINAL_REQUEST` banned words + 7 disclosures | M6 | L67, L113, L158 |
| F56 | `docs/media/` verified captures | `ui-shell-*` screenshots/contact sheets/WebM (honestly labeled, zero fake gameplay) | M6 | L115, L151 |
| F57 | `docs/benchmarks/latest.json` | Honest measured Linux/Chrome UI metrics + `pending_windows_whpx_hardware` WHPX rows | M6 | L116, L133, L151 |
| F58 | `docs/architecture.md` | Deep technical reference (Humanizer clean) | M6 | L117 |
| F59 | `README.md`, `CHANGELOG.md`, `CONTRIBUTING.md`, `LICENSE` | Humanized docs + candid 7-item `Known limitations` | M6 | L122, L158 |
| F60 | `.github/ISSUE_TEMPLATE/*` + `PULL_REQUEST_TEMPLATE.md` | Bug, feature, WHPX benchmark report templates (Humanizer clean) | M6 | L158 |
| F61 | `.github/workflows/ci.yml` | Rust test/clippy/parity, Ubuntu `src-tauri` check, bun/tsc/build, Chrome UI tests, Humanizer lint | M7 | L120, L150 |
| F62 | `.github/workflows/release.yml` `build-crosvm-windows` | Cached pinned MSVC build + patches + DLL staging + computed SHA-256 | M7 | L121, L153, L170 |
| F63 | `.github/workflows/release.yml` Windows Tauri build | `windows-latest`/`windows-2025` NSIS setup `.exe` + portable `.exe` | M7 | L16, L121, L154, L165 |
| F64 | `SHA256SUMS.txt` + `actions/attest-build-provenance` | Checksums + provenance attestation (`id-token/attestations/contents: write`) | M7 | L16, L38, L121, L155, L170 |
| F65 | `v0.1.0-alpha.1` pre-release + SmartScreen notice | Published via `softprops/action-gh-release` or `gh release create --prerelease`, assets verified live | M7 | L16, L121, L156, L171 |
| F66 | Live WHPX hardware validation & `v0.1.0` promotion gate | Documented user handoff checklist (run off-box on Windows WHPX PC) | Post-alpha | L15, L72, L133, L151, L165, L171 |

## Milestones

| # | Name | Scope (Exclusive Ownership) | Dependencies | Status |
|---|------|-----------------------------|--------------|--------|
| M1 | Foundation & Core Virtualization | Root `Cargo.toml`/`Cargo.lock`/`LICENSE`, `rust/DECISIONS.md`, `rust/GLOSSARY.md`, `rust/parity/README.md`, `rust/parity/display-bridge/`, `crates/vmm-core/`, `crates/display-bridge/`, `crates/audio-bridge/`, plus minimal compiling crate stubs for M2/M3 | none | DONE_PENDING_AUDIT (29/29 pass) |
| M2 | Input, ADB, Sideloader & ARM Contract | `crates/input-engine/`, `crates/adb-fast/`, `crates/arm-bridge-contract/`, `rust/parity/input-engine/`, `rust/parity/adb-fast/` | M1 | IN_PROGRESS (`worker_m2_io`) |
| M3 | Local-First AI Runtime & Stress Bench | `crates/ai-runtime/`, `crates/stress-bench/`, `rust/parity/ai-runtime/` | M1 | IN_PROGRESS (`worker_m3_ai`) |
| M4 | Desktop Optical Shell & Motion UI | `apps/desktop/{package.json,bun.lock,index.html,tsconfig*.json,vite.config.ts,vitest.config.ts}`, `apps/desktop/src/` | none (uses typed mock adapter matching contracts) | DONE_PENDING_AUDIT (24/24 + Chrome smoke) |
| M5 | Tauri v2 Host Integration | `apps/desktop/src-tauri/` | M1, M2, M3, M4 | PLANNED |
| M6 | Scripts, Chrome Capture, Benchmarks & Humanized Docs | `scripts/`, `docs/`, `README.md`, `CHANGELOG.md`, `CONTRIBUTING.md`, `.github/ISSUE_TEMPLATE/`, `.github/PULL_REQUEST_TEMPLATE.md` | M4, M5 | IN_PROGRESS (`worker_m6_docs_scripts`) |
| M7 | CI/CD, Windows Packaging & `v0.1.0-alpha.1` Release | `tools/crosvm/`, `ci/release/`, `.github/workflows/{ci,release}.yml`, GitHub repo creation, push, live CI/release verification | M1–M6 | PLANNED |

## Interface Contracts

All IPC payloads use `#[serde(rename_all = "camelCase")]` in Rust matching TypeScript interfaces 1:1.

### Error Envelope (all Tauri commands)
- `AegisError { code: string, message: string, recoverable: boolean, remediation?: string }`
- Standard codes: `WHPX_UNAVAILABLE`, `SHA256_MISMATCH`, `SHA1_MISMATCH`, `ADB_TIMEOUT`, `AI_UNREACHABLE`, `UNSUPPORTED_PLATFORM`, `INVALID_MANIFEST`, `ZIP_SLIP_REJECTED`, `API_LEVEL_MISMATCH`, `CONFIRMATION_REQUIRED`, `SIDECAR_MISSING`, `PROCESS_FAILED`.

### Core Crate Types
- **`vmm-core`**:
  - `HostPreflightReport`, `VmInstanceConfig`, `VmInstanceState` (`Stopped | Starting | Running | Suspended | Stopping | Error`), `GuestImageManifest`, `GuestImageEntry` (`aosp-x86_64-api36` default, `bliss-os-x86_64-v16.9.7` optional), `BalloonPolicy { poll_interval_ms: 2000, ... }`, `Supervisor` trait (`CrosvmSupervisor` on Windows + `DryRunSupervisor` / `MockSupervisor`).
  - `GptDiskBuilder` producing 512-byte-sector GPT with `misc`, `boot_{a,b}`, `init_boot_{a,b}`, `vendor_boot_{a,b}`, `vbmeta*`, `super`, `userdata`, `metadata`, **`frp` (1 MiB)**.
- **`display-bridge`**:
  - `RefreshRate` (`Hz60 | Hz90 | Hz120 | Hz144`), `GraphicsMode` (`Auto | VulkanGfxstream | Dx12Angle | Software2d`), `FrameTelemetry` (`fpsAvg`, `fps1pLow`, `fps0p1Low`, `frameTimeP50Ms`, `frameTimeP95Ms`, `droppedFrames`, `activeBackend`, `sparklineMs`).
- **`audio-bridge`**:
  - Lock-free SPSC ring buffer (`PcmRingBuffer`), `AudioRingStats` (`sampleRateHz`, `channels`, `bufferFrames`, `underruns`, `overruns`, `muted`, `volume`).
- **`input-engine`**:
  - `KeymapProfile`, `KeyBinding` (`Tap | Dpad | Swipe | SkillShot | FpsAimPan | Orbit | MacroTrigger`), `MacroProgram`, `MacroStep` (`Tap | Swipe | Key | WaitMs | WaitForNode | Loop`), `TouchEvent` (`slot`, `trackingId`, `xNorm`, `yNorm`, `pressure`, `phase`), `ControllerState`.
- **`adb-fast`**:
  - `AdbClient` trait + pure-Rust async TCP client (`CNXN`/`OPEN`/`OKAY`/`WRTE`/`CLSE`/`SYNC`), `UiNode` (`resourceId`, `text`, `contentDesc`, `className`, `packageName`, `bounds`, `clickable`, `enabled`, `children`), `PackageBundlePlan` (`Apk | Xapk | Apkm`, `sha256`, `splitApks`, `obbFiles`), `ScreenCapture`.
- **`arm-bridge-contract`**:
  - `ArmBridgeManifest` (`name`, `version`, `provider`, `androidApi`, `hostArch`, `guestAbis`, `bridgeLib`, `props`, `source`, `expectedSha256`, `verified`, `licenseNotice`). Rejects API mismatch and checksum mismatch.
- **`ai-runtime`**:
  - `AiBackendKind` (`Auto | Ollama | LmStudio | Jan | OpenAiCompatible | ManagedLlamaServer`), `AiMode` (`Auto | LocalGguf | VisionAgent | FastMacro`), `AiConfig` (`idleUnloadMinutes: 5..=240`, default `15`, `allowRemote: false`, `voiceProvider: WebSpeech | WhisperCpp`), `AiRuntimeStatus` (`state: Sleeping | Loading | Ready | Streaming | Error`), `AiActionProposal` (`riskLevel`, `requiresConfirmation`, `diffPreview`, `action`), `OcrTranslationBox`, `OptionalSidecarSpec` (`llama-server` `b13642`, `whisper-cpp` `b4938`).
- **`stress-bench`**:
  - CLI: `stress-bench --suite <host-summary|boot-resume|balloon-idle|soak|multi-instance|zero-orphan|ai-unload|all> --out <path> [--duration-secs N]` -> `BenchmarkReport` matching honest `docs/benchmarks/latest.json` schema.

### Tauri v2 IPC (`apps/desktop/src-tauri` ↔ `apps/desktop/src/lib/ipc.ts`)
- Commands: `get_host_preflight`, `get_app_settings`, `update_app_settings`, `list_instances`, `create_instance`, `clone_instance`, `delete_instance`, `start_instance`, `stop_instance`, `suspend_snapshot`, `resume_snapshot`, `trigger_balloon_reclaim`, `get_guest_image_manifest`, `download_guest_image`, `verify_guest_image`, `get_frame_telemetry`, `set_refresh_rate`, `set_graphics_mode`, `set_audio_muted`, `set_audio_volume`, `list_keymap_profiles`, `save_keymap_profile`, `apply_keymap_profile`, `run_macro`, `stop_macro`, `send_touch_event`, `adb_list_devices`, `adb_dump_ui_tree`, `inspect_package_bundle`, `install_package_bundle`, `adb_capture_screen`, `get_arm_bridge_status`, `import_arm_bridge_archive`, `import_arm_bridge_url`, `remove_arm_bridge`, `ai_detect_endpoints`, `ai_get_status`, `ai_configure`, `ai_send_prompt`, `ai_confirm_proposal`, `ai_sleep_now`, `ai_translate_screen`, `ai_get_perf_advice`, `sidecar_get_status`, `sidecar_download`, `voice_transcribe_whisper`, `get_latest_benchmark_report`.
- Events: `preflight://updated`, `vm://state-changed`, `vm://balloon-stats`, `image://download-progress`, `display://telemetry`, `audio://stats`, `input://macro-progress`, `input://fps-lock-changed`, `adb://install-progress`, `arm-bridge://status`, `ai://token-chunk`, `ai://state-changed`, `ai://proposal`, `sidecar://progress`, `ocr://overlay-updated`, `sakuga://fx-event`.
- Standalone Chrome preview mode (`!window.__TAURI_INTERNALS__`) uses an explicit `mock-ui-preview` adapter showing disconnected/awaiting-WHPX state (never fake Android gameplay or fake FPS).

## Honest Labeling Rules
- Non-WHPX media files in `docs/media/` MUST start with `ui-shell-`.
- Live Windows WHPX captures (added later) MUST start with `whpx-`.
- `docs/benchmarks/latest.json` uses `status: "pending_windows_whpx_hardware"` and `value: null` for every unmeasured WHPX/BlueStacks metric.
- `README.md` & release notes must include all 7 mandatory disclosures under `## Known limitations`: unsigned SmartScreen warning, WHPX/OS/GPU requirements, ARM bridge opt-in slot, pending live-WHPX verification, pre-release `v0.1.0-alpha.1` status, external first-run downloads, and offline/voice Web Speech caveat.
