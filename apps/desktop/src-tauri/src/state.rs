//! Shared application state managed by Tauri v2, including the process-scoped
//! Win32 Job Object guard so exiting the host terminates every child process.

use std::path::PathBuf;
use std::sync::Mutex;

use chrono::Utc;
use input_engine::KeymapProfile;
use vmm_core::{JobObjectGuard, default_guest_image_manifest, run_host_preflight};

use crate::ipc_types::{
    AiRuntimeStatusDto, AppSettingsDto, ArmBridgeStatusDto, GuestImageEntryDto,
    GuestImageManifestDto, HostPreflightDto, VmInstanceDto,
};

pub struct AppState {
    pub settings: Mutex<AppSettingsDto>,
    pub instances: Mutex<Vec<VmInstanceDto>>,
    pub keymap_profiles: Mutex<Vec<KeymapProfile>>,
    pub ai_status: Mutex<AiRuntimeStatusDto>,
    pub arm_bridge: Mutex<ArmBridgeStatusDto>,
    pub audio_muted: Mutex<bool>,
    pub audio_volume: Mutex<f32>,
    pub active_macro_abort: Mutex<bool>,
    pub job_guard: Mutex<Option<JobObjectGuard>>,
}

impl AppState {
    pub fn initialize() -> Self {
        let preflight = run_host_preflight(find_bundled_crosvm().as_deref());
        let job_guard = JobObjectGuard::new().ok();
        let now = Utc::now().to_rfc3339();
        let default_instances = vec![
            VmInstanceDto {
                id: "inst-aosp-primary".to_string(),
                name: "AOSP API 36".to_string(),
                group: "Primary".to_string(),
                state: "Stopped".to_string(),
                guest_image_id: "aosp-x86_64-api36".to_string(),
                android_api: 36,
                vcpus: 4,
                memory_mb: 4096,
                resolution_width: 1920,
                resolution_height: 1080,
                dpi: 320,
                refresh_rate: "Hz60".to_string(),
                graphics_mode: "Auto".to_string(),
                has_snapshot: false,
                balloon_mb: None,
                last_error: if preflight.whpx_present {
                    None
                } else {
                    preflight.remediation.clone()
                },
                created_at: now.clone(),
            },
            VmInstanceDto {
                id: "inst-bliss-lab".to_string(),
                name: "Bliss OS 16.9".to_string(),
                group: "Testing".to_string(),
                state: "Stopped".to_string(),
                guest_image_id: "bliss-os-x86_64-v16.9.7".to_string(),
                android_api: 33,
                vcpus: 4,
                memory_mb: 4096,
                resolution_width: 1280,
                resolution_height: 720,
                dpi: 240,
                refresh_rate: "Hz60".to_string(),
                graphics_mode: "Auto".to_string(),
                has_snapshot: false,
                balloon_mb: None,
                last_error: None,
                created_at: now,
            },
        ];

        Self {
            settings: Mutex::new(AppSettingsDto::default()),
            instances: Mutex::new(default_instances),
            keymap_profiles: Mutex::new(Vec::new()),
            ai_status: Mutex::new(AiRuntimeStatusDto::default()),
            arm_bridge: Mutex::new(ArmBridgeStatusDto {
                installed: false,
                target_android_api: 36,
                manifest: None,
                error: None,
            }),
            audio_muted: Mutex::new(false),
            audio_volume: Mutex::new(0.85),
            active_macro_abort: Mutex::new(false),
            job_guard: Mutex::new(job_guard),
        }
    }

    pub fn shutdown_children(&self) {
        if let Ok(guard) = self.job_guard.lock()
            && let Some(job) = guard.as_ref()
        {
            job.terminate_all();
        }
    }

    pub fn build_preflight_dto(&self) -> HostPreflightDto {
        let report = run_host_preflight(find_bundled_crosvm().as_deref());
        HostPreflightDto::from(&report)
    }

    pub fn build_guest_manifest_dto(&self) -> GuestImageManifestDto {
        let manifest = default_guest_image_manifest();
        let mut entries: Vec<GuestImageEntryDto> = manifest
            .entries
            .iter()
            .map(GuestImageEntryDto::from)
            .collect();
        entries.push(GuestImageEntryDto {
            id: "cuttlefish-local-zip".to_string(),
            name: "Cuttlefish Local Image Zip".to_string(),
            channel: "local".to_string(),
            android_api: 36,
            version: "User-supplied".to_string(),
            url: None,
            size_bytes: None,
            expected_sha1: None,
            expected_sha256: None,
            license_id: "User-supplied artifact".to_string(),
            notes: "Import a local Cuttlefish image archive with build ID and expected SHA-256 (unauthenticated ci.android.com zips are unavailable).".to_string(),
            installed: false,
            verified: false,
        });
        GuestImageManifestDto {
            schema_version: manifest.schema_version,
            entries,
        }
    }
}

pub fn find_bundled_crosvm() -> Option<PathBuf> {
    let exe_dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let candidates = [
        exe_dir.join("crosvm").join("crosvm.exe"),
        exe_dir.join("crosvm.exe"),
        exe_dir.join("resources").join("crosvm").join("crosvm.exe"),
        exe_dir.join("crosvm"),
    ];
    candidates.into_iter().find(|path| path.is_file())
}
