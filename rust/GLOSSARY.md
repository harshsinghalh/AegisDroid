# Domain Glossary (`AegisDroid`)

Canonical mapping from domain terms to exact Rust symbols, crate modules, and TypeScript IPC names. All IPC structs and enums serialize with `#[serde(rename_all = "camelCase")]`.

| Domain term | Meaning | Rust symbol & module | TypeScript name |
|---|---|---|---|
| Error envelope | Structured IPC error returned by all commands | `vmm_core::error::AegisError` | `AegisError` |
| Error code | Standard uppercase error identifier (`WHPX_UNAVAILABLE`, `SHA256_MISMATCH`, etc.) | `vmm_core::error::AegisErrorCode` | `AegisErrorCode` |
| Host preflight | Hardware/OS/WHPX/RAM/CPU/crosvm readiness report | `vmm_core::preflight::HostPreflightReport` | `HostPreflightReport` |
| VM instance config | Immutable + tunable settings for one emulator instance | `vmm_core::crosvm_cmd::VmInstanceConfig` | `VmInstanceConfig` |
| VM instance state | Runtime lifecycle snapshot of an emulator instance | `vmm_core::crosvm_cmd::VmInstanceState` | `VmInstanceState` |
| VM lifecycle | `Stopped \| Starting \| Running \| Suspended \| Stopping \| Error` | `vmm_core::crosvm_cmd::VmLifecycleState` | `VmLifecycleState` |
| Command builder | Validates and emits Windows `crosvm run-mp` argv | `vmm_core::crosvm_cmd::CrosvmCommandBuilder` | internal |
| Guest image manifest | Dual catalog of verified upstream guest system images | `vmm_core::image_manifest::GuestImageManifest` | `GuestImageManifest` |
| Guest image entry | Single image entry (AOSP API 36 default, Bliss OS v16.9.7 optional) | `vmm_core::image_manifest::GuestImageEntry` | `GuestImageEntry` |
| CoW overlay manager | Per-instance qcow2 v3 overlay lifecycle and atomic metadata | `vmm_core::overlay::OverlayManager` | internal |
| GPT disk builder | Pure-Rust 512B-sector GPT + `frp` partition writer | `vmm_core::gpt::GptDiskBuilder` | internal |
| Balloon policy | `virtio-balloon` 2s poll interval, hysteresis, active floor | `vmm_core::balloon::BalloonPolicy` | `BalloonPolicy` |
| Balloon daemon | Async idle host-RAM reclamation loop | `vmm_core::balloon::BalloonDaemon` | internal |
| Snapshot manager | Suspend/resume metadata and integrity hashes (experimental upstream) | `vmm_core::snapshot::SnapshotManager` | `SnapshotMetadata` |
| Job object guard | Win32 `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` / Unix PGID teardown RAII guard | `vmm_core::job_object::JobObjectGuard` | internal |
| Loopback transport | `127.0.0.1:0` control listener with LE `u64` session token auth | `vmm_core::transport::LoopbackControlServer` | internal |
| VM supervisor | Process lifecycle trait (`CrosvmSupervisor`, `DryRunSupervisor`) | `vmm_core::supervisor::VmSupervisor` | internal |
| Refresh rate cap | `Hz60 \| Hz90 \| Hz120 \| Hz144` target pacing cap | `display_bridge::types::RefreshRate` | `RefreshRate` |
| Graphics mode | `Auto \| VulkanGfxstream \| Dx12Angle \| Software2d` | `display_bridge::types::GraphicsMode` | `GraphicsMode` |
| Backend negotiator | Selects best host GPU backend with 2D software fallback | `display_bridge::types::BackendNegotiator` | `NegotiatedBackend` |
| DXGI shared surface | Shared texture handle and adapter metadata descriptor | `display_bridge::dxgi::DxgiSharedSurfaceDesc` | internal |
| 2D framebuffer | RGBA8/BGRA8 software fallback buffer with dirty-rect tracking | `display_bridge::framebuffer::SoftwareFramebuffer2d` | internal |
| Frame pacer | Rolling frame-time ring computing FPS avg, 1%/0.1% lows, jitter, sparkline | `display_bridge::pacer::FramePacer` | `FrameTelemetry` |
| Frame telemetry | Serialized display metrics pushed over IPC (<= 2 Hz) | `display_bridge::pacer::FrameTelemetry` | `FrameTelemetry` |
| PCM ring buffer | Lock-free SPSC audio buffer bridging WASAPI and `virtio-snd` | `audio_bridge::ring::PcmRingBuffer` | internal |
| Audio stats | Sample rate, channels, underruns, overruns, mute, volume | `audio_bridge::ring::AudioRingStats` | `AudioRingStats` |
| Audio backend | `WasapiBackend` (`#[cfg(windows)]`) / `HeadlessSinkBackend` | `audio_bridge::backend::AudioBackend` | internal |
| Keymap profile | HUD keymap bindings and conflict validation (M2) | `input_engine::KeymapProfile` | `KeymapProfile` |
| Macro program | Recorded/compiled automation AST (M2) | `input_engine::MacroProgram` | `MacroProgram` |
| ADB client | Pure-Rust async ADB protocol client (M2) | `adb_fast::AdbClient` | internal |
| UI tree node | Parsed `uiautomator` XML element tree (M2) | `adb_fast::UiNode` | `UiNode` |
| Package bundle plan | APK/XAPK/APKM zip-slip-safe install plan with SHA-256 (M2) | `adb_fast::PackageBundlePlan` | `PackageBundlePlan` |
| ARM bridge manifest | Opt-in ARM64-to-x86_64 translation slot manifest (M2) | `arm_bridge_contract::ArmBridgeManifest` | `ArmBridgeManifest` |
| AI runtime status | `Sleeping \| Loading \| Ready \| Streaming \| Error` + idle timer (M3) | `ai_runtime::AiRuntimeStatus` | `AiRuntimeStatus` |
| AI action proposal | Grounded agent proposal with risk level and diff preview (M3) | `ai_runtime::AiActionProposal` | `AiActionProposal` |
| OCR translation box | Region bounding box with source/translated text (M3) | `ai_runtime::OcrTranslationBox` | `OcrTranslationBox` |
| Benchmark report | Honest stress-bench JSON schema (`pending_windows_whpx_hardware` off-WHPX) (M3) | `stress_bench::BenchmarkReport` | `BenchmarkReport` |
