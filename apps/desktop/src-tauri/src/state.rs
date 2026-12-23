//! Shared application state managed by Tauri v2, backed by atomic local storage,
//! `vmm-core` `OverlayManager` + `CrosvmSupervisor`, and a process-scoped Win32 Job Object guard.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use ai_runtime::{AiActionProposal, pinned_sidecar_specs};
use chrono::Utc;
use input_engine::KeymapProfile;
use tokio_util::sync::CancellationToken;
use vmm_core::{CrosvmSupervisor, JobObjectGuard, default_guest_image_manifest, run_host_preflight};

use crate::ipc_types::{
    AiRuntimeStatusDto, AppSettingsDto, ArmBridgeStatusDto, GuestImageEntryDto,
    GuestImageManifestDto, HostPreflightDto, OptionalSidecarDto, VmInstanceDto,
};
use crate::storage::AppStorage;

pub struct AppState {
    pub storage: AppStorage,
    pub settings: Mutex<AppSettingsDto>,
    pub instances: Mutex<Vec<VmInstanceDto>>,
    pub keymap_profiles: Mutex<Vec<KeymapProfile>>,
    pub ai_status: Mutex<AiRuntimeStatusDto>,
    pub active_ai_cancel: Mutex<Option<CancellationToken>>,
    pub pending_proposals: Mutex<HashMap<String, AiActionProposal>>,
    pub arm_bridge: Mutex<ArmBridgeStatusDto>,
    pub arm_backup_descriptor: Mutex<Option<PathBuf>>,
    pub audio_muted: Mutex<bool>,
    pub audio_volume: Mutex<f32>,
    pub active_macro_abort: Mutex<bool>,
    pub job_guard: Mutex<Option<JobObjectGuard>>,
    pub supervisor: Option<Arc<CrosvmSupervisor>>,
}

impl AppState {
    pub fn initialize() -> Self {
        let storage = AppStorage::initialize();
        let bundled_crosvm = find_bundled_crosvm();
        let preflight = run_host_preflight(bundled_crosvm.as_deref());
        let job_guard = JobObjectGuard::new().ok();
        let supervisor = bundled_crosvm
            .and_then(|p| CrosvmSupervisor::new(p).ok())
            .map(Arc::new);

        let settings = storage.load_settings().unwrap_or_default();
        let audio_muted = settings.audio_muted;
        let audio_volume = settings.audio_volume;
        let idle_unload_minutes = settings.ai_config.idle_unload_minutes;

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

        let instances = storage.load_instances().unwrap_or(default_instances);
        let keymap_profiles = storage.load_keymaps().unwrap_or_default();
        let arm_bridge = storage.load_arm_status().unwrap_or(ArmBridgeStatusDto {
            installed: false,
            target_android_api: 36,
            manifest: None,
            error: None,
        });

        let ai_status = AiRuntimeStatusDto {
            idle_unload_minutes,
            ..AiRuntimeStatusDto::default()
        };

        Self {
            storage,
            settings: Mutex::new(settings),
            instances: Mutex::new(instances),
            keymap_profiles: Mutex::new(keymap_profiles),
            ai_status: Mutex::new(ai_status),
            active_ai_cancel: Mutex::new(None),
            pending_proposals: Mutex::new(HashMap::new()),
            arm_bridge: Mutex::new(arm_bridge),
            arm_backup_descriptor: Mutex::new(None),
            audio_muted: Mutex::new(audio_muted),
            audio_volume: Mutex::new(audio_volume),
            active_macro_abort: Mutex::new(false),
            job_guard: Mutex::new(job_guard),
            supervisor,
        }
    }

    pub fn shutdown_children(&self) {
        if let Ok(mut cancel) = self.active_ai_cancel.lock()
            && let Some(token) = cancel.take()
        {
            token.cancel();
        }
        if let Some(sup) = &self.supervisor {
            sup.shutdown_all();
        }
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
            .images
            .iter()
            .map(|e| {
                let mut dto = GuestImageEntryDto::from(e);
                let file_path = self.storage.image_file_path(&e.id, &e.download_url);
                if file_path.is_file() {
                    dto.installed = true;
                }
                dto
            })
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
            schema_version: 1,
            entries,
        }
    }

    pub fn build_sidecar_status_list(&self) -> Vec<OptionalSidecarDto> {
        let dir = self.storage.sidecars_dir();
        pinned_sidecar_specs()
            .iter()
            .map(|s| {
                let mut dto = OptionalSidecarDto::from(s);
                let path = dir.join(&s.filename);
                if path.is_file() {
                    dto.installed = true;
                    dto.verified = ai_runtime::verify_sidecar_artifact(&path, s).is_ok();
                }
                dto
            })
            .collect()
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
