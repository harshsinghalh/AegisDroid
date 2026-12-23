# Architectural Decisions (`AegisDroid`)

Numbered decisions follow the `rust-anything` convention: entries are never renumbered or deleted. Later changes supersede earlier entries by adding a new ADR and linking it back.

## ADR-001: Clean-room Apache-2.0 licensing
Status: accepted (2026-12-23)

Context: `AegisDroid` studies architectural patterns from `google/crosvm` (`BSD-3-Clause`), `rakamhndra/serapis` (`Apache-2.0`, with `BSD-3-Clause` patches under `tools/crosvm/`), `erkamyaman/rust-anything` (`MIT`), `finktheartist/sakuga-vfx` (`MIT`), `blader/humanizer` (`MIT`), `115dkk/Open-Mobile-Emulator` (`GPL-2.0`), and `imaxisXD/iris` (`GPL-3.0-only`). Copying GPL code verbatim would force copyleft licensing onto the whole emulator.

Decision: License `AegisDroid` under `Apache-2.0` (`LICENSE`). Re-implement architectural patterns clean-room in Rust and TypeScript. Never copy source code verbatim from `Open-Mobile-Emulator` or `iris`. Document any `BSD-3-Clause` patches staged in `tools/crosvm/` with attribution.

Consequences: Clean permissive distribution, clear provenance for Windows binaries, and zero copyleft contamination. Requires independent implementation and verification of every subsystem.

## ADR-002: Linux/Windows workspace split via `default-members`
Status: accepted (2026-12-23)

Context: Local Linux development environments and headless build containers often lack `libwebkit2gtk-4.1-dev`, `libgtk-3-dev`, `libsoup-3.0-dev`, and `libayatana-appindicator3-dev` needed to link Tauri v2 (`apps/desktop/src-tauri`). Windows WHPX APIs also exist only on Windows.

Decision: Set `default-members = ["crates/*"]` in root `Cargo.toml` and keep `apps/desktop/src-tauri` out of the default Linux workspace graph until M5 configures CI with WebKit2GTK dev headers on `ubuntu-latest` and MSVC on `windows-latest`. Gate Windows-specific code cleanly behind `#[cfg(windows)]` with honest `#[cfg(not(windows))]` implementations (never faking a running Android guest).

Consequences: `cargo test --workspace --locked` and `cargo clippy --workspace --all-targets -- -D warnings` pass cleanly on Linux without GUI headers, while Windows CI compiles and checks real Win32/WHPX/DXGI/WASAPI code.

## ADR-003: Cached `build-crosvm-windows` CI job instead of fake prebuilt URLs
Status: accepted (2026-12-23)

Context: Upstream `google/crosvm` publishes zero GitHub releases or tags, AOSP prebuilts return HTTP 404, and CIPD returns HTTP 405 for Windows amd64 downloads. In addition, upstream `crosvm` HEAD still lacks Windows `2D` presenter framebuffer blitting (`StretchDIBits`/`WM_APP_PRESENT`), multi-display support, per-scanout touch sizing, and non-blocking named-pipe `WouldBlock` reads.

Decision: Build `crosvm.exe` in a cached `build-crosvm-windows` GitHub Actions job pinned to commit `80376d9fc557e3d6a43de84f43a93e49e535d5dd` with `--no-default-features --features "audio,balloon,document-features,gpu,qcow,usb,libvda-stub,virtio_wl,whpx,composite-disk"` and BSD-3-Clause patch files. Stage required runtime DLLs (`libslirp-0.dll`, `r8Brain.dll`, `VCRUNTIME140.dll`) alongside `crosvm.exe`, compute SHA-256 in CI, and bundle into the Windows release.

Consequences: Zero dead URLs or fabricated checksums. Initial CI run takes ~8 minutes; repeat runs hit the commit+patch-keyed cache.

## ADR-004: Windows `crosvm` `run-mp` flag invariants and validator
Status: accepted (2026-12-23)

Context: Based on `serapis` Windows bring-up evidence and `crosvm` source inspection:
1. Bare `run --block` panics on Windows because block devices require the broker (`run-mp`).
2. Passing `--virtio-snd` exits `0xe0000097` on Windows (omitting it lets the broker auto-create vhost-user `snd` + WASAPI).
3. `--shared-dir` and `--net slirp` are unsupported or crash on Windows.
4. `--socket` and two-way `virtio-console` ports must use `\\.\pipe\<name>` (crosvm is server, host is client).
5. Block devices must appear before virtio-console devices (`b/171215421`).
6. Guest kernel path is positional at the end (no `--kernel` flag).
7. Composite disks require `--features composite-disk`; `--gpu backend=gfxstream` requires external `gfxstream_backend.lib` + `aemu`, so default to `backend=2d` unless explicitly opted in.

Decision: Encode all invariants in `vmm_core::CrosvmCommandBuilder` and enforce them with `validate_windows_argv()` plus unit tests rejecting every forbidden flag.

Consequences: Prevents silent runtime exit codes on Windows and keeps flag generation deterministic and testable on Linux.

## ADR-005: Pure-Rust GPT composite disk builder with `frp` partition
Status: accepted (2026-12-23)

Context: Android's `PersistentDataBlockService` opens `/dev/block/by-name/frp` during boot; omitting `frp` crashes `system_server`. Shelling out to external partitioners on Windows is fragile and harder to test deterministically.

Decision: Implement `vmm_core::GptDiskBuilder` in pure Rust using 512-byte sectors, 1 MiB alignment, deterministic UEFI GUIDs, IEEE CRC-32 checksums (`crc32fast`), protective MBR (`0x55AA`), primary and backup GPT headers/arrays, and a 1 MiB `frp` partition alongside `misc`, `boot_{a,b}`, `init_boot_{a,b}`, `vendor_boot_{a,b}`, `vbmeta*`, `super`, `userdata`, and `metadata`.

Consequences: Cross-platform deterministic disk layout generation verified by unit tests on Linux without admin privileges or external tools.

## ADR-006: Win32 Job Object zero-orphan shutdown
Status: accepted (2026-12-23)

Context: `serapis` terminates child trees with `taskkill /T /F`, which cannot guarantee zero orphans if the supervisor process crashes abruptly.

Decision: Wrap child VM and sidecar processes in `vmm_core::JobObjectGuard`. On Windows, create an anonymous Job Object configured with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` via `CreateJobObjectW` + `SetInformationJobObject`, and attach spawned PIDs via `AssignProcessToJobObject`. On Unix, track spawned PIDs and process groups and issue `SIGTERM` followed by `SIGKILL` on `Drop`/shutdown.

Consequences: Hard kernel-enforced teardown on Windows even under supervisor crash or task kill, reducing orphan daemon risk to zero.

## ADR-007: Dual guest image manifest with upstream checksum verification
Status: accepted (2026-12-23)

Context: Shipping multi-gigabyte Android images inside the installer bloats downloads and creates redistribution issues (`android-sdk-license`). Direct unauthenticated Cuttlefish zip links on `ci.android.com` currently return empty/404, whereas Google's `sys-img2-3.xml` serves AOSP x86_64 API 36 rev 2 with a verified `sha1` digest (`829c076e8ff448a336097ae25a355b495ba36e2c`), and SourceForge serves Bliss OS `v16.9.7` Generic FOSS with an upstream `.iso.sha256` (`735cb962ec6bd92b62eb82a812831a38d79a0dfdf12b7973d2d0f7ab001ba68e`).

Decision: Ship a first-run dual manifest containing only those two verified upstream entries (plus explicit user-supplied Cuttlefish zip + build ID support). Stream-verify upstream `sha1` (AOSP) or `sha256` (Bliss OS), record computed local SHA-256 after verification, write to `.part` temp files, and delete `.part` on any error or checksum mismatch.

Consequences: Small installer, verifiable provenance, zero redistribution of licensed images, and safe recovery from interrupted downloads.

## ADR-008: CoW qcow2 v3 overlay manager with atomic metadata
Status: accepted (2026-12-23)

Context: Multi-instance workflows should avoid duplicating multi-gigabyte base Android system images per instance.

Decision: Implement `vmm_core::OverlayManager` with strict instance ID path-traversal sanitization, atomic temp-file-rename metadata persistence, and a minimal pure-Rust qcow2 v3 binary header writer (`QFI\xfb`, version 3, 64 KiB clusters, backing file offset/length, valid L1/refcount sizing) referencing the shared base image.

Consequences: Fast per-instance creation and cloning with minimal disk overhead and deterministic binary format validation on Linux.

## ADR-009: Experimental upstream `crosvm` snapshotting caveat
Status: accepted (2026-12-23)

Context: Upstream `google/crosvm` documentation marks snapshotting as highly experimental and unsupported with an unstable CBOR directory format and limited device coverage.

Decision: Implement `vmm_core::SnapshotManager` with atomic metadata, integrity SHA-256 checksums over snapshot artifacts, and `crosvm` suspend/resume command construction, while explicitly setting `experimental_upstream = true` on every snapshot record and documenting the upstream limitation in UI/docs.

Consequences: Enables warm-resume workflow design and testing without misleading users about upstream snapshot stability.

## ADR-010: Hybrid local-first AI runtime with `15m` default idle unload
Status: accepted (2026-12-23)

Context: Bundling multi-hundred-MB LLM binaries and weights bloats installers and keeps VRAM/RAM pinned when AI features are idle.

Decision: Pair a pure-Rust OpenAI-compatible client (loopback-first: Ollama, LM Studio, Jan, custom URL) with on-demand downloadable pinned sidecars (`llama.cpp` `b13642` Vulkan/CPU zips and `whisper.cpp` `b4938` zip, SHA-256 verified, not bundled in installer). Default idle auto-unload to `15` minutes (configurable `5..=240`), expose instant `"Sleep AI"`, and use `--sleep-idle-seconds` on `llama-server`. Keep `allow_remote = false` by default with zero telemetry.

Consequences: Small installer, ~0 MB idle AI footprint when unloaded, and verifiable offline operation after optional downloads.

## ADR-011: Opt-in ARM64-to-x86_64 translation contract (zero blobs)
Status: accepted (2026-12-23)

Context: Proprietary translation layers (`libhoudini`, `libndk_translation`) cannot be redistributed in a public Apache-2.0 repository.

Decision: Isolate ARM translation inside `crates/arm-bridge-contract` as an opt-in manifest slot accepting only user-supplied local archives or explicit user URLs with mandatory `android_api` compatibility checks and SHA-256 verification. Never commit binary blobs or hardcode unverified third-party mirrors.

Consequences: Clean legal posture and explicit user control over ARM ABI compatibility.

## ADR-012: Sideloader crate boundary and `v0.1.0-alpha.1` pre-release gate
Status: accepted (2026-12-23)

Context: `ORIGINAL_REQUEST.md` mentions APK/XAPK/APKM sideloading in both `adb-fast` and `input-engine` descriptions. Meanwhile, no live Windows WHPX hardware is available on the Linux build VM.

Decision: Place archive parsing, zip-slip-safe extraction, SHA-256 hashing, and `pm install-create/write/commit` planning exclusively inside `crates/adb-fast` (`src-tauri` forwards OS drop events and `apps/desktop/src/components/viewport/` renders the drop zone). Gate releases as `v0.1.0-alpha.1` pre-release with unsigned-binary SmartScreen notices, `SHA256SUMS.txt`, and build provenance until live Windows WHPX hardware benchmarks and `whpx-*` captures pass.

Consequences: Clear single-crate ownership for sideloading and honest release status with zero fabricated WHPX metrics.
