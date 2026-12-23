use std::fs::{self, File};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::process::{Child, Command};
use vmm_core::error::{AegisError, AegisErrorCode, Result};

use crate::privacy::validate_download_url;
use crate::types::OptionalSidecarSpec;

/// Verified upstream `llama.cpp` tag (`b13642`) documented in `PROJECT.md`.
pub const LLAMA_CPP_PINNED_TAG: &str = "b13642";
pub const LLAMA_VULKAN_FILENAME: &str = "llama-b13642-bin-win-vulkan-x64.zip";
pub const LLAMA_VULKAN_URL: &str = "https://github.com/ggml-org/llama.cpp/releases/download/b13642/llama-b13642-bin-win-vulkan-x64.zip";
pub const LLAMA_VULKAN_SIZE_BYTES: u64 = 31_158_122;
pub const LLAMA_VULKAN_SHA256: &str =
    "bc28e0f0d391e16449a807cea6ff3ab49b036aaab85c621f5e629d81a30db3b8";

pub const LLAMA_CPU_FILENAME: &str = "llama-b13642-bin-win-cpu-x64.zip";
pub const LLAMA_CPU_URL: &str = "https://github.com/ggml-org/llama.cpp/releases/download/b13642/llama-b13642-bin-win-cpu-x64.zip";
pub const LLAMA_CPU_SIZE_BYTES: u64 = 27_765_248;
pub const LLAMA_CPU_SHA256: &str =
    "fc193cab4a3bc2b927936e15d541736d66e7b29946ce5e64304bf9ea42aaafb6";

/// Verified upstream `whisper.cpp` tag (`b4938`) documented in `PROJECT.md`.
pub const WHISPER_CPP_PINNED_TAG: &str = "b4938";
pub const WHISPER_FILENAME: &str = "whisper-bin-x64.zip";
pub const WHISPER_URL: &str =
    "https://github.com/ggml-org/whisper.cpp/releases/download/b4938/whisper-bin-x64.zip";
pub const WHISPER_SIZE_BYTES: u64 = 8_361_840;
pub const WHISPER_SHA256: &str = "c2a4b60edb11f7e11a9191ffb50929535527d4d91c9903dbe3e554583bbbc63d";

const MIB: u64 = 1024 * 1024;
const GIB: u64 = 1024 * MIB;
const MOVE_STAGING_SUFFIX: &str = ".aegis-moving";
const MOVE_JOURNAL_FILENAME: &str = ".aegis-move-journal.json";

/// Returns the verified pinned catalog of optional on-demand sidecars.
#[must_use]
pub fn pinned_sidecar_specs() -> Vec<OptionalSidecarSpec> {
    vec![
        OptionalSidecarSpec {
            id: "llama-server-vulkan".to_owned(),
            name: "llama-server (Vulkan x64)".to_owned(),
            tag: LLAMA_CPP_PINNED_TAG.to_owned(),
            variant: "vulkan-x64".to_owned(),
            filename: LLAMA_VULKAN_FILENAME.to_owned(),
            url: LLAMA_VULKAN_URL.to_owned(),
            size_bytes: LLAMA_VULKAN_SIZE_BYTES,
            sha256: LLAMA_VULKAN_SHA256.to_owned(),
            installed: false,
            verified: false,
            note: "On-demand download (not bundled in installer). Sleeps automatically when idle."
                .to_owned(),
        },
        OptionalSidecarSpec {
            id: "llama-server-cpu".to_owned(),
            name: "llama-server (CPU x64 fallback)".to_owned(),
            tag: LLAMA_CPP_PINNED_TAG.to_owned(),
            variant: "cpu-x64".to_owned(),
            filename: LLAMA_CPU_FILENAME.to_owned(),
            url: LLAMA_CPU_URL.to_owned(),
            size_bytes: LLAMA_CPU_SIZE_BYTES,
            sha256: LLAMA_CPU_SHA256.to_owned(),
            installed: false,
            verified: false,
            note: "Fallback sidecar for hosts without Vulkan compute support.".to_owned(),
        },
        OptionalSidecarSpec {
            id: "whisper-cpp".to_owned(),
            name: "whisper.cpp (Voice x64)".to_owned(),
            tag: WHISPER_CPP_PINNED_TAG.to_owned(),
            variant: "cpu-x64".to_owned(),
            filename: WHISPER_FILENAME.to_owned(),
            url: WHISPER_URL.to_owned(),
            size_bytes: WHISPER_SIZE_BYTES,
            sha256: WHISPER_SHA256.to_owned(),
            installed: false,
            verified: false,
            note: "Optional local voice transcription; pairs with browser Web Speech fallback."
                .to_owned(),
        },
    ]
}

/// Computes lowercase hex SHA-256 and byte length by streaming a file from disk.
pub fn compute_file_sha256(path: &Path) -> Result<(u64, String)> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65_536];
    let mut total = 0u64;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total = total.saturating_add(n as u64);
    }
    Ok((total, hex::encode(hasher.finalize())))
}

/// Verifies a local sidecar archive matches the exact byte size and SHA-256 of `spec`.
pub fn verify_sidecar_artifact(path: &Path, spec: &OptionalSidecarSpec) -> Result<String> {
    validate_download_url(&spec.url)?;
    let (actual_size, actual_sha) = compute_file_sha256(path)?;
    if actual_size != spec.size_bytes {
        return Err(AegisError::new(
            AegisErrorCode::SHA256_MISMATCH,
            format!(
                "Sidecar '{}' size mismatch: expected {} bytes, got {} bytes.",
                spec.id, spec.size_bytes, actual_size
            ),
            true,
            Some("Delete the incomplete download and retry from the verified URL.".to_owned()),
        ));
    }
    if !actual_sha.eq_ignore_ascii_case(&spec.sha256) {
        return Err(AegisError::new(
            AegisErrorCode::SHA256_MISMATCH,
            format!(
                "Sidecar '{}' SHA-256 mismatch: expected {}, got {}.",
                spec.id, spec.sha256, actual_sha
            ),
            true,
            Some("The file was rejected and must not be executed.".to_owned()),
        ));
    }
    Ok(actual_sha)
}

/// Abstraction for fetching an allowlisted sidecar URL into a `.part` staging path.
#[async_trait]
pub trait SidecarDownloader: Send + Sync {
    async fn download_to_part(&self, url: &str, part_path: &Path) -> Result<()>;
}

/// Stages a sidecar through `<dest>.part`, enforces the outbound allowlist + exact size + SHA-256,
/// deletes `.part` on any error, and atomically renames into place only after verification.
pub async fn download_and_verify_sidecar(
    downloader: &dyn SidecarDownloader,
    spec: &OptionalSidecarSpec,
    dest_dir: &Path,
) -> Result<PathBuf> {
    validate_download_url(&spec.url)?;
    fs::create_dir_all(dest_dir)?;
    let final_path = dest_dir.join(&spec.filename);
    let part_path = dest_dir.join(format!("{}.part", spec.filename));

    if part_path.exists() {
        let _ = fs::remove_file(&part_path);
    }

    let download_res = downloader.download_to_part(&spec.url, &part_path).await;
    if let Err(err) = download_res {
        let _ = fs::remove_file(&part_path);
        return Err(err);
    }

    let verify_res = verify_sidecar_artifact(&part_path, spec);
    if let Err(err) = verify_res {
        let _ = fs::remove_file(&part_path);
        return Err(err);
    }

    fs::rename(&part_path, &final_path).map_err(|err| {
        let _ = fs::remove_file(&part_path);
        AegisError::from(err)
    })?;
    Ok(final_path)
}

/// Allocates an ephemeral loopback TCP port (`127.0.0.1:0`).
pub fn allocate_loopback_port() -> Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    Ok(port)
}

/// Launch configuration for managed `llama-server`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlamaServerLaunchConfig {
    pub binary_path: PathBuf,
    pub model_path: PathBuf,
    pub port: u16,
    pub context_size: u32,
    pub n_gpu_layers: i32,
    pub parallel_slots: u32,
    pub sleep_idle_seconds: u32,
    pub api_key: Option<String>,
    pub cache_ram_mb: u32,
    pub q8_kv: bool,
    pub no_repack: bool,
}

/// Builds verified loopback-bound `llama-server` CLI arguments.
/// Always enforces `--host 127.0.0.1` so the sidecar is never exposed externally.
pub fn build_llama_server_args(cfg: &LlamaServerLaunchConfig) -> Result<Vec<String>> {
    if cfg.port == 0 {
        return Err(AegisError::invalid_input(
            "llama-server port must be non-zero.",
        ));
    }
    if cfg.model_path.as_os_str().is_empty() {
        return Err(AegisError::invalid_input(
            "llama-server model path must not be empty.",
        ));
    }
    let slots = cfg.parallel_slots.clamp(1, 64);
    let ctx = cfg.context_size.clamp(2048, 1_048_576);

    let mut args = vec![
        "--host".to_owned(),
        "127.0.0.1".to_owned(),
        "--port".to_owned(),
        cfg.port.to_string(),
        "-m".to_owned(),
        cfg.model_path.display().to_string(),
        "-c".to_owned(),
        ctx.to_string(),
        "-ngl".to_owned(),
        cfg.n_gpu_layers.to_string(),
        "-np".to_owned(),
        slots.to_string(),
        "--sleep-idle-seconds".to_owned(),
        cfg.sleep_idle_seconds.to_string(),
        "--cache-ram".to_owned(),
        cfg.cache_ram_mb.to_string(),
    ];
    if cfg.q8_kv {
        args.push("--cache-type-k".to_owned());
        args.push("q8_0".to_owned());
        args.push("--cache-type-v".to_owned());
        args.push("q8_0".to_owned());
    }
    if cfg.no_repack {
        args.push("--no-repack".to_owned());
    }
    if let Some(key) = &cfg.api_key
        && !key.is_empty()
    {
        args.push("--api-key".to_owned());
        args.push(key.clone());
    }
    Ok(args)
}

/// Running managed `llama-server` process handle.
pub struct ManagedLlamaProcess {
    child: Child,
    port: u16,
}

impl ManagedLlamaProcess {
    /// Spawns `llama-server` bound strictly to `127.0.0.1:<port>`.
    pub fn spawn(cfg: &LlamaServerLaunchConfig) -> Result<Self> {
        if !cfg.binary_path.is_file() {
            return Err(AegisError::sidecar_missing(format!(
                "llama-server binary not found at '{}'.",
                cfg.binary_path.display()
            )));
        }
        let args = build_llama_server_args(cfg)?;
        let child = Command::new(&cfg.binary_path)
            .args(&args)
            .kill_on_drop(true)
            .spawn()
            .map_err(|err| {
                AegisError::process_failed(format!("Failed to launch llama-server: {err}"))
            })?;
        Ok(Self {
            child,
            port: cfg.port,
        })
    }

    #[must_use]
    pub fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}/v1", self.port)
    }

    #[must_use]
    pub fn pid(&self) -> Option<u32> {
        self.child.id()
    }

    /// Terminates the managed `llama-server` process and reaps it.
    pub async fn stop(&mut self) -> Result<()> {
        let _ = self.child.start_kill();
        let _ = self.child.wait().await;
        Ok(())
    }
}

/// Adaptive RAM budget controlling slots, KV cache quantization, and context memory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlamaBudget {
    pub light_mode: bool,
    pub slots: u32,
    pub context_per_slot: u32,
    pub cache_ram_mb: u32,
    pub no_repack: bool,
    pub q8_kv: bool,
}

impl LlamaBudget {
    /// Total context window passed to `llama-server -c`.
    #[must_use]
    pub fn total_context(&self) -> u32 {
        self.slots.saturating_mul(self.context_per_slot)
    }
}

/// Computes RAM-aware `llama-server` execution budgets across low, mid, and high memory hosts.
pub struct LlamaBudgetPlanner;

impl LlamaBudgetPlanner {
    /// Plans a memory budget from host RAM (GiB), model disk size (bytes), and optional override.
    #[must_use]
    pub fn plan(
        host_ram_gb: u64,
        model_bytes: u64,
        light_mode_override: Option<bool>,
    ) -> LlamaBudget {
        let light_mode = light_mode_override.unwrap_or(host_ram_gb <= 8);
        let budget = if host_ram_gb <= 4 {
            LlamaBudget {
                light_mode: true,
                slots: 1,
                context_per_slot: 6_144,
                cache_ram_mb: 64,
                no_repack: true,
                q8_kv: true,
            }
        } else if host_ram_gb <= 8 || light_mode {
            if model_bytes <= 2 * GIB {
                LlamaBudget {
                    light_mode: true,
                    slots: 2,
                    context_per_slot: 6_144,
                    cache_ram_mb: 128,
                    no_repack: false,
                    q8_kv: true,
                }
            } else {
                LlamaBudget {
                    light_mode: true,
                    slots: 1,
                    context_per_slot: 6_144,
                    cache_ram_mb: 64,
                    no_repack: true,
                    q8_kv: true,
                }
            }
        } else if host_ram_gb < 12 {
            LlamaBudget {
                light_mode: false,
                slots: 2,
                context_per_slot: 6_144,
                cache_ram_mb: 256,
                no_repack: false,
                q8_kv: false,
            }
        } else {
            LlamaBudget {
                light_mode: false,
                slots: 4,
                context_per_slot: 6_144,
                cache_ram_mb: 512,
                no_repack: false,
                q8_kv: false,
            }
        };

        LlamaBudget {
            slots: budget.slots.clamp(1, 64),
            context_per_slot: budget.context_per_slot.clamp(2_048, 1_048_576),
            ..budget
        }
    }
}

/// GPU capabilities passed into [`LlamaGpuPlanner`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlamaGpuInfo {
    pub device_name: String,
    pub is_integrated: bool,
    pub is_software_rasterizer: bool,
    pub vram_total_bytes: u64,
    pub vram_free_bytes: u64,
    pub system_ram_bytes: u64,
}

/// Optional user/env GPU override.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GpuOverride {
    #[default]
    Auto,
    CpuOnly,
    ForceGpu {
        layers: Option<i32>,
    },
}

/// GPU layer offload and headroom plan preventing DWM/compositor starvation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlamaGpuPlan {
    pub use_gpu: bool,
    pub n_gpu_layers: i32,
    pub offload_kqv: bool,
    pub host_per_layer_embd: bool,
    pub reserved_headroom_bytes: u64,
    pub system_ram_reserve_bytes: u64,
    pub fallback_reason: Option<String>,
}

/// Plans Vulkan/GPU offload with DWM headroom reserves (`256–1024 MiB`) and CPU safe-mode fallback.
pub struct LlamaGpuPlanner;

impl LlamaGpuPlanner {
    pub const COMPUTE_OVERHEAD_BYTES: u64 = 256 * MIB;
    pub const DISCRETE_HEADROOM_MIN_BYTES: u64 = 512 * MIB;
    pub const DISCRETE_HEADROOM_MAX_BYTES: u64 = 1024 * MIB;
    pub const INTEGRATED_HEADROOM_BYTES: u64 = 768 * MIB;
    pub const INTEGRATED_SYSTEM_RAM_RESERVE_BYTES: u64 = 4 * GIB;

    #[must_use]
    pub fn plan(
        gpu: Option<&LlamaGpuInfo>,
        model_bytes: u64,
        model_layer_count: u32,
        prior_gpu_failure: bool,
        override_mode: GpuOverride,
    ) -> LlamaGpuPlan {
        if matches!(override_mode, GpuOverride::CpuOnly) {
            return Self::cpu_fallback("explicit_cpu_override");
        }
        if prior_gpu_failure {
            return Self::cpu_fallback("prior_gpu_failure_safe_mode");
        }
        let Some(info) = gpu else {
            return Self::cpu_fallback("no_gpu_detected");
        };
        if info.is_software_rasterizer {
            return Self::cpu_fallback("software_rasterizer_ignored");
        }

        let (dwm_headroom, sys_reserve, host_embd) = if info.is_integrated {
            (
                Self::INTEGRATED_HEADROOM_BYTES,
                Self::INTEGRATED_SYSTEM_RAM_RESERVE_BYTES,
                true,
            )
        } else {
            let discrete_dwm = if info.vram_total_bytes >= 6 * GIB {
                Self::DISCRETE_HEADROOM_MAX_BYTES
            } else {
                Self::DISCRETE_HEADROOM_MIN_BYTES
            };
            (discrete_dwm, 0, model_bytes > 2 * GIB)
        };

        let reserved_headroom = dwm_headroom;
        if let GpuOverride::ForceGpu { layers } = override_mode {
            return LlamaGpuPlan {
                use_gpu: true,
                n_gpu_layers: layers.unwrap_or(-1),
                offload_kqv: true,
                host_per_layer_embd: host_embd,
                reserved_headroom_bytes: reserved_headroom,
                system_ram_reserve_bytes: sys_reserve,
                fallback_reason: None,
            };
        }

        if info.is_integrated && info.system_ram_bytes <= sys_reserve {
            return Self::cpu_fallback("insufficient_ram_for_igpu_reserve");
        }

        let total_reserve = reserved_headroom.saturating_add(Self::COMPUTE_OVERHEAD_BYTES);
        let usable_vram = info.vram_free_bytes.saturating_sub(total_reserve);
        if usable_vram < 256 * MIB {
            return Self::cpu_fallback("insufficient_free_vram_after_headroom");
        }

        let n_gpu_layers = if usable_vram >= model_bytes || model_bytes == 0 {
            -1
        } else {
            let layers = model_layer_count.max(1) as f64;
            let fraction = (usable_vram as f64) / (model_bytes as f64);
            let fit = (layers * fraction).floor() as i32;
            fit.clamp(0, model_layer_count.min(i32::MAX as u32) as i32)
        };

        if n_gpu_layers == 0 {
            return Self::cpu_fallback("zero_layers_fit_in_vram");
        }

        LlamaGpuPlan {
            use_gpu: true,
            n_gpu_layers,
            offload_kqv: n_gpu_layers == -1,
            host_per_layer_embd: host_embd,
            reserved_headroom_bytes: reserved_headroom,
            system_ram_reserve_bytes: sys_reserve,
            fallback_reason: None,
        }
    }

    fn cpu_fallback(reason: &str) -> LlamaGpuPlan {
        LlamaGpuPlan {
            use_gpu: false,
            n_gpu_layers: 0,
            offload_kqv: false,
            host_per_layer_embd: true,
            reserved_headroom_bytes: 0,
            system_ram_reserve_bytes: 0,
            fallback_reason: Some(reason.to_owned()),
        }
    }
}

/// Phase recorded in the crash-safe 4-phase model move journal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ModelMovePhase {
    Copying,
    Held,
    Switching,
    Cleaning,
    Completed,
}

/// Persistent journal tracking crash-safe relocation of a verified GGUF model file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelMoveJournal {
    pub phase: ModelMovePhase,
    pub source_path: PathBuf,
    pub staging_path: PathBuf,
    pub dest_path: PathBuf,
    pub expected_size: u64,
    pub expected_sha256: String,
    pub phase_history: Vec<ModelMovePhase>,
}

/// Relocates an owned verified model file through `Copying -> Held -> Switching -> Cleaning`
/// with `.aegis-moving` staging and full SHA-256 verification before removing the old file.
/// Rejects `.part` files outright.
pub fn move_model_journaled<H, S>(
    source_path: &Path,
    dest_dir: &Path,
    on_hold: H,
    on_switch: S,
) -> Result<ModelMoveJournal>
where
    H: FnOnce(&Path) -> Result<()>,
    S: FnOnce(&Path) -> Result<()>,
{
    let Some(file_name) = source_path.file_name().and_then(|n| n.to_str()) else {
        return Err(AegisError::invalid_input(
            "Model source path is missing a valid UTF-8 filename.",
        ));
    };
    if file_name.ends_with(".part") || file_name.ends_with(MOVE_STAGING_SUFFIX) {
        return Err(AegisError::invalid_input(
            "Partial or staging model files (.part / .aegis-moving) are never trusted or moved.",
        ));
    }
    if !source_path.is_file() {
        return Err(AegisError::invalid_input(format!(
            "Model source file not found: '{}'.",
            source_path.display()
        )));
    }

    fs::create_dir_all(dest_dir)?;
    let dest_path = dest_dir.join(file_name);
    let staging_path = dest_dir.join(format!("{file_name}{MOVE_STAGING_SUFFIX}"));
    let journal_path = dest_dir.join(MOVE_JOURNAL_FILENAME);

    let (expected_size, expected_sha256) = compute_file_sha256(source_path)?;

    let mut journal = ModelMoveJournal {
        phase: ModelMovePhase::Copying,
        source_path: source_path.to_path_buf(),
        staging_path: staging_path.clone(),
        dest_path: dest_path.clone(),
        expected_size,
        expected_sha256: expected_sha256.clone(),
        phase_history: vec![ModelMovePhase::Copying],
    };
    write_journal_atomic(&journal_path, &journal)?;

    // Phase 1: Copy (or hard-link on same filesystem) to .aegis-moving and verify SHA-256.
    if staging_path.exists() {
        let _ = fs::remove_file(&staging_path);
    }
    if fs::hard_link(source_path, &staging_path).is_err() {
        copy_and_sync(source_path, &staging_path)?;
    }
    let (staged_size, staged_sha) = compute_file_sha256(&staging_path)?;
    if staged_size != expected_size || !staged_sha.eq_ignore_ascii_case(&expected_sha256) {
        let _ = fs::remove_file(&staging_path);
        return Err(AegisError::new(
            AegisErrorCode::SHA256_MISMATCH,
            "Staged model copy failed SHA-256 verification; original file left intact.",
            true,
            None,
        ));
    }

    // Phase 2: Hold staged file before switching active pointer.
    journal.phase = ModelMovePhase::Held;
    journal.phase_history.push(ModelMovePhase::Held);
    write_journal_atomic(&journal_path, &journal)?;
    if let Err(err) = on_hold(&staging_path) {
        let _ = fs::remove_file(&staging_path);
        return Err(err);
    }

    // Phase 3: Promote staging file and switch runtime config pointer.
    journal.phase = ModelMovePhase::Switching;
    journal.phase_history.push(ModelMovePhase::Switching);
    write_journal_atomic(&journal_path, &journal)?;
    fs::rename(&staging_path, &dest_path)?;
    // Leave original source untouched if active switch fails.
    on_switch(&dest_path)?;

    // Phase 4: Re-verify destination SHA-256 before removing owned old source file.
    journal.phase = ModelMovePhase::Cleaning;
    journal.phase_history.push(ModelMovePhase::Cleaning);
    write_journal_atomic(&journal_path, &journal)?;

    let (dest_size, dest_sha) = compute_file_sha256(&dest_path)?;
    if dest_size != expected_size || !dest_sha.eq_ignore_ascii_case(&expected_sha256) {
        return Err(AegisError::new(
            AegisErrorCode::SHA256_MISMATCH,
            "Destination model failed final SHA-256 check; refusing to delete old file.",
            true,
            None,
        ));
    }

    if source_path != dest_path && source_path.exists() {
        fs::remove_file(source_path)?;
    }

    journal.phase = ModelMovePhase::Completed;
    journal.phase_history.push(ModelMovePhase::Completed);
    let _ = fs::remove_file(&journal_path);
    Ok(journal)
}

/// Removes orphaned `.part` or `.aegis-moving` staging files left behind by an interrupted run.
pub fn recover_incomplete_moves(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut removed = Vec::new();
    if !dir.is_dir() {
        return Ok(removed);
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.ends_with(".part")
            || name.ends_with(MOVE_STAGING_SUFFIX)
            || name == MOVE_JOURNAL_FILENAME
        {
            fs::remove_file(&path)?;
            removed.push(path);
        }
    }
    Ok(removed)
}

fn copy_and_sync(src: &Path, dst: &Path) -> Result<()> {
    let mut reader = File::open(src)?;
    let mut writer = File::create(dst)?;
    let mut buf = [0u8; 65_536];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        writer.write_all(&buf[..n])?;
    }
    writer.sync_all()?;
    Ok(())
}

fn write_journal_atomic(path: &Path, journal: &ModelMoveJournal) -> Result<()> {
    let tmp = path.with_extension("json.tmp");
    let bytes = serde_json::to_vec_pretty(journal)?;
    let mut file = File::create(&tmp)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn pinned_sidecars_match_verified_project_md_hashes() {
        let specs = pinned_sidecar_specs();
        assert_eq!(specs.len(), 3);
        let vulkan = &specs[0];
        assert_eq!(vulkan.size_bytes, 31_158_122);
        assert_eq!(
            vulkan.sha256,
            "bc28e0f0d391e16449a807cea6ff3ab49b036aaab85c621f5e629d81a30db3b8"
        );
        let cpu = &specs[1];
        assert_eq!(cpu.size_bytes, 27_765_248);
        assert_eq!(
            cpu.sha256,
            "fc193cab4a3bc2b927936e15d541736d66e7b29946ce5e64304bf9ea42aaafb6"
        );
        let whisper = &specs[2];
        assert_eq!(whisper.tag, "b4938");
        assert_eq!(whisper.size_bytes, 8_361_840);
        assert_eq!(
            whisper.sha256,
            "c2a4b60edb11f7e11a9191ffb50929535527d4d91c9903dbe3e554583bbbc63d"
        );
    }

    #[test]
    fn budget_and_gpu_planners_respect_tiers_and_safe_mode() {
        let low = LlamaBudgetPlanner::plan(4, GIB, None);
        assert_eq!(low.slots, 1);
        assert_eq!(low.cache_ram_mb, 64);
        assert!(low.no_repack && low.q8_kv && low.light_mode);

        let mid_compact = LlamaBudgetPlanner::plan(8, 1_500 * MIB, None);
        assert_eq!(mid_compact.slots, 2);
        assert_eq!(mid_compact.cache_ram_mb, 128);
        assert!(mid_compact.q8_kv && mid_compact.light_mode);

        let high = LlamaBudgetPlanner::plan(16, 4 * GIB, None);
        assert_eq!(high.slots, 4);
        assert_eq!(high.cache_ram_mb, 512);
        assert!(!high.light_mode);

        let discrete = LlamaGpuInfo {
            device_name: "RTX 3050".to_owned(),
            is_integrated: false,
            is_software_rasterizer: false,
            vram_total_bytes: 4 * GIB,
            vram_free_bytes: 3_500 * MIB,
            system_ram_bytes: 16 * GIB,
        };
        let gpu_plan =
            LlamaGpuPlanner::plan(Some(&discrete), 2 * GIB, 32, false, GpuOverride::Auto);
        assert!(gpu_plan.use_gpu);
        assert_eq!(gpu_plan.n_gpu_layers, -1);
        assert_eq!(gpu_plan.reserved_headroom_bytes, 512 * MIB);

        let safe_fallback =
            LlamaGpuPlanner::plan(Some(&discrete), 2 * GIB, 32, true, GpuOverride::Auto);
        assert!(!safe_fallback.use_gpu);
        assert_eq!(safe_fallback.n_gpu_layers, 0);
        assert_eq!(
            safe_fallback.fallback_reason.as_deref(),
            Some("prior_gpu_failure_safe_mode")
        );
    }

    #[test]
    fn journaled_model_move_completes_all_four_phases_and_rejects_part()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let src_dir = tempdir()?;
        let dst_dir = tempdir()?;
        let part = src_dir.path().join("model.gguf.part");
        fs::write(&part, b"partial")?;
        assert!(move_model_journaled(&part, dst_dir.path(), |_| Ok(()), |_| Ok(())).is_err());

        let src = src_dir.path().join("tiny.gguf");
        fs::write(&src, b"verified-gguf-payload")?;
        let mut saw_hold = false;
        let mut saw_switch = false;
        let journal = move_model_journaled(
            &src,
            dst_dir.path(),
            |p| {
                saw_hold = p.exists();
                Ok(())
            },
            |p| {
                saw_switch = p.exists();
                Ok(())
            },
        )?;
        assert!(saw_hold && saw_switch);
        assert_eq!(
            journal.phase_history,
            vec![
                ModelMovePhase::Copying,
                ModelMovePhase::Held,
                ModelMovePhase::Switching,
                ModelMovePhase::Cleaning,
                ModelMovePhase::Completed
            ]
        );
        assert!(!src.exists());
        assert!(dst_dir.path().join("tiny.gguf").is_file());
        Ok(())
    }

    #[test]
    fn llama_server_args_bind_loopback_with_sleep_idle()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let cfg = LlamaServerLaunchConfig {
            binary_path: PathBuf::from("llama-server.exe"),
            model_path: PathBuf::from("models/tiny.gguf"),
            port: 18080,
            context_size: 6144,
            n_gpu_layers: -1,
            parallel_slots: 1,
            sleep_idle_seconds: 900,
            api_key: Some("secret".to_owned()),
            cache_ram_mb: 64,
            q8_kv: true,
            no_repack: true,
        };
        let args = build_llama_server_args(&cfg)?;
        assert!(args.windows(2).any(|w| w == ["--host", "127.0.0.1"]));
        assert!(args.windows(2).any(|w| w == ["--port", "18080"]));
        assert!(
            args.windows(2)
                .any(|w| w == ["--sleep-idle-seconds", "900"])
        );
        assert!(args.windows(2).any(|w| w == ["--api-key", "secret"]));
        assert!(args.contains(&"--no-repack".to_owned()));
        Ok(())
    }

    struct MockDownloader {
        payload: Vec<u8>,
    }

    #[async_trait]
    impl SidecarDownloader for MockDownloader {
        async fn download_to_part(&self, _url: &str, part_path: &Path) -> Result<()> {
            fs::write(part_path, &self.payload)?;
            Ok(())
        }
    }

    #[tokio::test]
    async fn sidecar_download_verifies_sha256_deletes_part_and_blocks_disallowed_hosts()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let payload = b"verified-sidecar-bytes".to_vec();
        let sha = hex::encode(Sha256::digest(&payload));
        let good_spec = OptionalSidecarSpec {
            id: "test-sidecar".to_owned(),
            name: "Test".to_owned(),
            tag: "v1".to_owned(),
            variant: "cpu-x64".to_owned(),
            filename: "test.zip".to_owned(),
            url: "https://github.com/ggml-org/llama.cpp/releases/download/b13642/test.zip"
                .to_owned(),
            size_bytes: payload.len() as u64,
            sha256: sha,
            installed: false,
            verified: false,
            note: String::new(),
        };

        let ok_dl = MockDownloader {
            payload: payload.clone(),
        };
        let installed = download_and_verify_sidecar(&ok_dl, &good_spec, dir.path()).await?;
        assert!(installed.is_file());
        assert!(!dir.path().join("test.zip.part").exists());

        // Corrupted payload must fail with SHA256_MISMATCH and remove .part.
        let bad_dl = MockDownloader {
            payload: b"corrupted-sidecar-byte".to_vec(),
        };
        let err = download_and_verify_sidecar(&bad_dl, &good_spec, dir.path()).await;
        assert!(err.is_err());
        assert!(!dir.path().join("test.zip.part").exists());

        // Disallowed host rejected before touching downloader.
        let mut evil_spec = good_spec.clone();
        evil_spec.url = "https://untrusted.example.com/test.zip".to_owned();
        assert!(
            download_and_verify_sidecar(&ok_dl, &evil_spec, dir.path())
                .await
                .is_err()
        );

        // Recovery cleans orphaned staging artifacts without removing verified model files.
        let keep = dir.path().join("keep.gguf");
        let orphan_part = dir.path().join("stale.gguf.part");
        let orphan_move = dir.path().join("stale.gguf.aegis-moving");
        fs::write(&keep, b"ok")?;
        fs::write(&orphan_part, b"part")?;
        fs::write(&orphan_move, b"move")?;
        let removed = recover_incomplete_moves(dir.path())?;
        assert_eq!(removed.len(), 2);
        assert!(keep.is_file());
        assert!(!orphan_part.exists());
        assert!(!orphan_move.exists());
        Ok(())
    }
}
