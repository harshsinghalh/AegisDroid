//! Explicit IPC DTOs matching `apps/desktop/src/types/ipc.ts` 1:1 in camelCase.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use vmm_core::image_manifest::{ChecksumAlgorithm, GuestImageEntry as CoreGuestImageEntry};
use vmm_core::preflight::HostPreflightReport as CorePreflight;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostPreflightDto {
    pub state: String,
    pub runtime_mode: String,
    pub platform: String,
    pub arch: String,
    pub whpx_present: bool,
    pub hypervisor_present: bool,
    pub crosvm_bundled: bool,
    pub gpu_name: Option<String>,
    pub memory_total_mb: Option<u64>,
    pub remediation: Option<String>,
    pub notes: Vec<String>,
}

impl From<&CorePreflight> for HostPreflightDto {
    fn from(p: &CorePreflight) -> Self {
        let state = if p.whpx_present {
            "ready"
        } else if p.os == "windows" {
            "whpx_disabled"
        } else {
            "awaiting_whpx_host"
        };
        let mut notes = vec![format!(
            "Detected {} ({}) with {} CPU cores and {} MiB RAM ({} MiB available).",
            p.os, p.arch, p.cpu_cores, p.total_ram_mb, p.available_ram_mb
        )];
        if !p.whpx_present {
            notes.push("Zero synthetic FPS or gameplay frames are rendered off-WHPX.".to_string());
        }
        if let Some(err) = &p.whpx_error {
            notes.push(err.clone());
        }
        Self {
            state: state.to_string(),
            runtime_mode: "tauri".to_string(),
            platform: p.os.clone(),
            arch: p.arch.clone(),
            whpx_present: p.whpx_present,
            hypervisor_present: p.whpx_present || p.kvm_present,
            crosvm_bundled: p.crosvm_path.is_some(),
            gpu_name: p.gpu_backend_candidates.first().cloned(),
            memory_total_mb: Some(p.total_ram_mb),
            remediation: p.remediation.clone(),
            notes,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BalloonPolicyDto {
    pub poll_interval_ms: u64,
    pub idle_reclaim_enabled: bool,
    pub target_free_mb: u64,
}

impl Default for BalloonPolicyDto {
    fn default() -> Self {
        Self {
            poll_interval_ms: 2000,
            idle_reclaim_enabled: true,
            target_free_mb: 512,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VmInstanceDto {
    pub id: String,
    pub name: String,
    pub group: String,
    pub state: String,
    pub guest_image_id: String,
    pub android_api: u32,
    pub vcpus: u32,
    pub memory_mb: u64,
    pub resolution_width: u32,
    pub resolution_height: u32,
    pub dpi: u32,
    pub refresh_rate: String,
    pub graphics_mode: String,
    pub has_snapshot: bool,
    pub balloon_mb: Option<u64>,
    pub last_error: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartInstanceResponse {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<vmm_core::AegisError>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GuestImageEntryDto {
    pub id: String,
    pub name: String,
    pub channel: String,
    pub android_api: u32,
    pub version: String,
    pub url: Option<String>,
    pub size_bytes: Option<u64>,
    pub expected_sha1: Option<String>,
    pub expected_sha256: Option<String>,
    pub license_id: String,
    pub notes: String,
    pub installed: bool,
    pub verified: bool,
}

impl From<&CoreGuestImageEntry> for GuestImageEntryDto {
    fn from(e: &CoreGuestImageEntry) -> Self {
        let (expected_sha1, expected_sha256) = match e.checksum_algorithm {
            ChecksumAlgorithm::Sha1 => (Some(e.expected_checksum.clone()), None),
            ChecksumAlgorithm::Sha256 => (None, Some(e.expected_checksum.clone())),
        };
        Self {
            id: e.id.clone(),
            name: e.label.clone(),
            channel: if e.default {
                "default".to_string()
            } else {
                "optional".to_string()
            },
            android_api: e.android_api,
            version: e.version.clone(),
            url: if e.download_url.is_empty() {
                None
            } else {
                Some(e.download_url.clone())
            },
            size_bytes: Some(e.size_bytes),
            expected_sha1,
            expected_sha256,
            license_id: e.license.clone(),
            notes: e.source_note.clone(),
            installed: false,
            verified: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GuestImageManifestDto {
    pub schema_version: u32,
    pub entries: Vec<GuestImageEntryDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameTelemetryDto {
    pub fps_avg: Option<f64>,
    pub fps_1p_low: Option<f64>,
    pub fps_0p1_low: Option<f64>,
    pub frame_time_p50_ms: Option<f64>,
    pub frame_time_p95_ms: Option<f64>,
    pub dropped_frames: Option<u64>,
    pub active_backend: Option<String>,
    pub sparkline_ms: Vec<f32>,
    pub status: String,
}

impl FrameTelemetryDto {
    pub fn pending_whpx() -> Self {
        Self {
            fps_avg: None,
            fps_1p_low: None,
            fps_0p1_low: None,
            frame_time_p50_ms: None,
            frame_time_p95_ms: None,
            dropped_frames: None,
            active_backend: None,
            sparkline_ms: Vec::new(),
            status: "pending_windows_whpx_hardware".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiNodeDto {
    pub resource_id: String,
    pub text: String,
    pub content_desc: String,
    pub class_name: String,
    pub package_name: String,
    pub bounds: [i32; 4],
    pub clickable: bool,
    pub enabled: bool,
    pub children: Vec<UiNodeDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArmBridgeManifestDto {
    pub name: String,
    pub version: String,
    pub provider: String,
    pub android_api: u32,
    pub host_arch: String,
    pub guest_abis: Vec<String>,
    pub bridge_lib: String,
    pub props: BTreeMap<String, String>,
    pub source: String,
    pub expected_sha256: String,
    pub verified: bool,
    pub license_notice: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArmBridgeStatusDto {
    pub installed: bool,
    pub target_android_api: u32,
    pub manifest: Option<ArmBridgeManifestDto>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiConfigDto {
    pub backend: String,
    pub custom_url: String,
    pub selected_model: Option<String>,
    pub mode: String,
    pub idle_unload_minutes: u32,
    pub allow_remote: bool,
    pub voice_provider: String,
}

impl Default for AiConfigDto {
    fn default() -> Self {
        Self {
            backend: "Auto".to_string(),
            custom_url: String::new(),
            selected_model: None,
            mode: "Auto".to_string(),
            idle_unload_minutes: ai_runtime::DEFAULT_IDLE_UNLOAD_MINUTES,
            allow_remote: false,
            voice_provider: "WebSpeech".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiRuntimeStatusDto {
    pub state: String,
    pub active_backend: Option<String>,
    pub active_model: Option<String>,
    pub estimated_memory_mb: u64,
    pub last_error: Option<String>,
    pub idle_unload_minutes: u32,
}

impl Default for AiRuntimeStatusDto {
    fn default() -> Self {
        Self {
            state: "Sleeping".to_string(),
            active_backend: None,
            active_model: None,
            estimated_memory_mb: 0,
            last_error: None,
            idle_unload_minutes: ai_runtime::DEFAULT_IDLE_UNLOAD_MINUTES,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OptionalSidecarDto {
    pub id: String,
    pub name: String,
    pub tag: String,
    pub variant: String,
    pub url: String,
    pub size_bytes: u64,
    pub sha256: String,
    pub installed: bool,
    pub verified: bool,
    pub note: String,
}

impl From<&ai_runtime::OptionalSidecarSpec> for OptionalSidecarDto {
    fn from(s: &ai_runtime::OptionalSidecarSpec) -> Self {
        Self {
            id: s.id.clone(),
            name: s.name.clone(),
            tag: s.tag.clone(),
            variant: s.variant.clone(),
            url: s.url.clone(),
            size_bytes: s.size_bytes,
            sha256: s.sha256.clone(),
            installed: s.installed,
            verified: s.verified,
            note: s.note.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettingsDto {
    pub theme: String,
    pub sakuga_mode: String,
    pub ai_config: AiConfigDto,
    pub refresh_rate: String,
    pub graphics_mode: String,
    pub audio_muted: bool,
    pub audio_volume: f32,
    pub balloon_policy: BalloonPolicyDto,
}

impl Default for AppSettingsDto {
    fn default() -> Self {
        Self {
            theme: "dark".to_string(),
            sakuga_mode: "subtle".to_string(),
            ai_config: AiConfigDto::default(),
            refresh_rate: "Hz60".to_string(),
            graphics_mode: "Auto".to_string(),
            audio_muted: false,
            audio_volume: 0.85,
            balloon_policy: BalloonPolicyDto::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BenchmarkMetricDto {
    pub id: String,
    pub label: String,
    pub category: String,
    pub value: Option<f64>,
    pub unit: String,
    pub target: String,
    pub status: String,
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BenchmarkReportDto {
    pub schema_version: u32,
    pub generated_at: String,
    pub environment: String,
    pub overall_status: String,
    pub metrics: Vec<BenchmarkMetricDto>,
}

impl BenchmarkReportDto {
    pub fn pending_default() -> Self {
        Self {
            schema_version: 1,
            generated_at: "pending-capture".to_string(),
            environment: format!("{} ({})", std::env::consts::OS, std::env::consts::ARCH),
            overall_status: "pending_windows_whpx_hardware".to_string(),
            metrics: vec![
                BenchmarkMetricDto {
                    id: "cold-boot-ms".to_string(),
                    label: "Cold boot (5x median)".to_string(),
                    category: "hypervisor".to_string(),
                    value: None,
                    unit: "s".to_string(),
                    target: "< 6.0 s".to_string(),
                    status: "pending_windows_whpx_hardware".to_string(),
                    notes: "Run scripts/run-stress-suite.ps1 on Windows 10/11 x64 with WHPX."
                        .to_string(),
                },
                BenchmarkMetricDto {
                    id: "warm-resume-ms".to_string(),
                    label: "Warm snapshot resume".to_string(),
                    category: "hypervisor".to_string(),
                    value: None,
                    unit: "s".to_string(),
                    target: "< 1.5 s".to_string(),
                    status: "pending_windows_whpx_hardware".to_string(),
                    notes: "Pending live crosvm WHPX snapshot run.".to_string(),
                },
                BenchmarkMetricDto {
                    id: "balloon-idle-ram".to_string(),
                    label: "Idle balloon RAM reclaim".to_string(),
                    category: "memory".to_string(),
                    value: None,
                    unit: "MB".to_string(),
                    target: "2 s poll target".to_string(),
                    status: "pending_windows_whpx_hardware".to_string(),
                    notes: "Pending active virtio-balloon guest.".to_string(),
                },
                BenchmarkMetricDto {
                    id: "ai-sleep-ram".to_string(),
                    label: "AI runtime sleeping state".to_string(),
                    category: "ai_runtime".to_string(),
                    value: Some(0.0),
                    unit: "MB".to_string(),
                    target: "~0 MB when idle".to_string(),
                    status: "measured".to_string(),
                    notes: "No local model loaded at startup.".to_string(),
                },
            ],
        }
    }
}
