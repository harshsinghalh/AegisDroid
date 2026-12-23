//! Tauri v2 command handlers bridging the desktop shell to the 7 core Rust crates.
//! No command panics or uses `.unwrap()`/`.expect()`; errors return structured `AegisError`.

use std::path::Path;
use std::time::Duration;

use adb_fast::{ZipSafetyLimits, inspect_package_bundle, parse_uiautomator_xml};
use ai_runtime::{
    AdvisorInput, AiBackendKind, DetectedEndpoint, LoopbackAiClient, PerformanceAdvice,
    analyze_performance, pinned_sidecar_specs, sanitize_idle_unload_minutes,
    validate_inference_endpoint,
};
use arm_bridge_contract::{ValidationOptions, validate_remote_url, validate_sha256_hex};
use audio_bridge::AudioRingStats;
use chrono::Utc;
use display_bridge::{FrameTelemetry, GraphicsMode, RefreshRate};
use input_engine::{KeymapProfile, TouchEvent};
use tauri::{AppHandle, Emitter, State};
use uuid::Uuid;
use vmm_core::{AegisError, AegisErrorCode, run_host_preflight};

use crate::ipc_types::{
    AiConfigDto, AiRuntimeStatusDto, AppSettingsDto, ArmBridgeStatusDto, BenchmarkReportDto,
    FrameTelemetryDto, GuestImageManifestDto, HostPreflightDto, OptionalSidecarDto,
    StartInstanceResponse, UiNodeDto, VmInstanceDto,
};
use crate::state::{AppState, find_bundled_crosvm};

fn lock_err(context: &str) -> AegisError {
    AegisError::process_failed(format!("State lock poisoned while accessing {context}."))
}

#[tauri::command]
pub fn get_host_preflight(state: State<'_, AppState>) -> HostPreflightDto {
    state.build_preflight_dto()
}

#[tauri::command]
pub fn get_app_settings(state: State<'_, AppState>) -> Result<AppSettingsDto, AegisError> {
    state
        .settings
        .lock()
        .map(|s| s.clone())
        .map_err(|_| lock_err("settings"))
}

#[tauri::command]
pub fn update_app_settings(
    state: State<'_, AppState>,
    settings: AppSettingsDto,
) -> Result<AppSettingsDto, AegisError> {
    let mut sanitized = settings;
    sanitized.ai_config.idle_unload_minutes =
        sanitize_idle_unload_minutes(sanitized.ai_config.idle_unload_minutes);
    sanitized.audio_volume = sanitized.audio_volume.clamp(0.0, 1.0);
    let mut guard = state.settings.lock().map_err(|_| lock_err("settings"))?;
    *guard = sanitized.clone();
    Ok(sanitized)
}

#[tauri::command]
pub fn list_instances(state: State<'_, AppState>) -> Result<Vec<VmInstanceDto>, AegisError> {
    state
        .instances
        .lock()
        .map(|list| list.clone())
        .map_err(|_| lock_err("instances"))
}

#[tauri::command]
pub fn create_instance(
    state: State<'_, AppState>,
    name: String,
    group: String,
    guest_image_id: String,
) -> Result<VmInstanceDto, AegisError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(AegisError::invalid_input("Instance name cannot be empty."));
    }
    let android_api = if guest_image_id.contains("bliss") {
        33
    } else {
        36
    };
    let item = VmInstanceDto {
        id: format!("inst-{}", Uuid::new_v4().simple()),
        name: trimmed.to_string(),
        group: if group.trim().is_empty() {
            "Primary".to_string()
        } else {
            group.trim().to_string()
        },
        state: "Stopped".to_string(),
        guest_image_id,
        android_api,
        vcpus: 4,
        memory_mb: 4096,
        resolution_width: 1920,
        resolution_height: 1080,
        dpi: 320,
        refresh_rate: "Hz60".to_string(),
        graphics_mode: "Auto".to_string(),
        has_snapshot: false,
        balloon_mb: None,
        last_error: None,
        created_at: Utc::now().to_rfc3339(),
    };
    let mut guard = state.instances.lock().map_err(|_| lock_err("instances"))?;
    guard.push(item.clone());
    Ok(item)
}

#[tauri::command]
pub fn clone_instance(
    state: State<'_, AppState>,
    source_id: String,
    name: String,
) -> Result<VmInstanceDto, AegisError> {
    let mut guard = state.instances.lock().map_err(|_| lock_err("instances"))?;
    let source = guard
        .iter()
        .find(|i| i.id == source_id)
        .cloned()
        .ok_or_else(|| AegisError::invalid_input(format!("Instance not found: {source_id}")))?;
    let cloned = VmInstanceDto {
        id: format!("inst-{}", Uuid::new_v4().simple()),
        name: if name.trim().is_empty() {
            format!("{} Copy", source.name)
        } else {
            name.trim().to_string()
        },
        state: "Stopped".to_string(),
        has_snapshot: false,
        balloon_mb: None,
        created_at: Utc::now().to_rfc3339(),
        ..source
    };
    guard.push(cloned.clone());
    Ok(cloned)
}

#[tauri::command]
pub fn delete_instance(state: State<'_, AppState>, id: String) -> Result<bool, AegisError> {
    let mut guard = state.instances.lock().map_err(|_| lock_err("instances"))?;
    let before = guard.len();
    guard.retain(|i| i.id != id);
    Ok(guard.len() < before)
}

#[tauri::command]
pub fn start_instance(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<StartInstanceResponse, AegisError> {
    let preflight = run_host_preflight(find_bundled_crosvm().as_deref());
    if !preflight.whpx_present {
        let error = AegisError::whpx_unavailable(
            preflight
                .whpx_error
                .unwrap_or_else(|| "Windows Hypervisor Platform is not available.".to_string()),
        );
        return Ok(StartInstanceResponse {
            ok: false,
            error: Some(error),
        });
    }
    if find_bundled_crosvm().is_none() {
        return Ok(StartInstanceResponse {
            ok: false,
            error: Some(AegisError::sidecar_missing(
                "Bundled crosvm.exe was not found next to the AegisDroid executable.",
            )),
        });
    }
    let mut guard = state.instances.lock().map_err(|_| lock_err("instances"))?;
    let item = guard
        .iter_mut()
        .find(|i| i.id == id)
        .ok_or_else(|| AegisError::invalid_input(format!("Instance not found: {id}")))?;
    item.state = "Error".to_string();
    item.last_error = Some(
        "Guest disk image has not been downloaded and verified yet. Use Guest Images setup first."
            .to_string(),
    );
    let _ = app.emit("vm://state-changed", item.clone());
    Ok(StartInstanceResponse {
        ok: false,
        error: Some(AegisError::new(
            AegisErrorCode::INVALID_MANIFEST,
            "Verified Android guest image required before booting crosvm run-mp.",
            true,
            Some("Run Guest Images setup or scripts/fetch-guest-image.ps1 first.".to_string()),
        )),
    })
}

#[tauri::command]
pub fn stop_instance(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<VmInstanceDto, AegisError> {
    state.shutdown_children();
    let mut guard = state.instances.lock().map_err(|_| lock_err("instances"))?;
    let item = guard
        .iter_mut()
        .find(|i| i.id == id)
        .ok_or_else(|| AegisError::invalid_input(format!("Instance not found: {id}")))?;
    item.state = "Stopped".to_string();
    item.balloon_mb = None;
    let out = item.clone();
    let _ = app.emit("vm://state-changed", out.clone());
    Ok(out)
}

#[tauri::command]
pub fn suspend_snapshot(id: String) -> Result<bool, AegisError> {
    let _ = id;
    Err(AegisError::whpx_unavailable(
        "Live snapshot suspend requires an active crosvm WHPX instance (experimental upstream).",
    ))
}

#[tauri::command]
pub fn resume_snapshot(id: String) -> Result<bool, AegisError> {
    let _ = id;
    Err(AegisError::whpx_unavailable(
        "Live snapshot resume requires a verified snapshot captured on Windows WHPX.",
    ))
}

#[tauri::command]
pub fn trigger_balloon_reclaim(id: String) -> Result<u64, AegisError> {
    let _ = id;
    Err(AegisError::whpx_unavailable(
        "virtio-balloon reclamation requires a running WHPX guest instance.",
    ))
}

#[tauri::command]
pub fn get_guest_image_manifest(state: State<'_, AppState>) -> GuestImageManifestDto {
    state.build_guest_manifest_dto()
}

#[tauri::command]
pub fn download_guest_image(image_id: String) -> Result<bool, AegisError> {
    Err(AegisError::new(
        AegisErrorCode::UNSUPPORTED_PLATFORM,
        format!("Automated guest image download for '{image_id}' is delegated to scripts/fetch-guest-image.ps1 in v0.1.0-alpha.1."),
        true,
        Some("Run scripts/fetch-guest-image.ps1 -Image aosp or -Image bliss in PowerShell.".to_string()),
    ))
}

#[tauri::command]
pub fn verify_guest_image(image_id: String) -> Result<bool, AegisError> {
    Err(AegisError::new(
        AegisErrorCode::INVALID_MANIFEST,
        format!("No installed local artifact found for '{image_id}'."),
        true,
        Some("Download and verify the guest image first.".to_string()),
    ))
}

#[tauri::command]
pub fn get_frame_telemetry(id: String) -> FrameTelemetryDto {
    let _ = id;
    FrameTelemetryDto::pending_whpx()
}

#[tauri::command]
pub fn set_refresh_rate(
    state: State<'_, AppState>,
    refresh_rate: RefreshRate,
) -> Result<String, AegisError> {
    let label = format!("{refresh_rate:?}");
    let mut guard = state.settings.lock().map_err(|_| lock_err("settings"))?;
    guard.refresh_rate = label.clone();
    Ok(label)
}

#[tauri::command]
pub fn set_graphics_mode(
    state: State<'_, AppState>,
    graphics_mode: GraphicsMode,
) -> Result<String, AegisError> {
    let label = format!("{graphics_mode:?}");
    let mut guard = state.settings.lock().map_err(|_| lock_err("settings"))?;
    guard.graphics_mode = label.clone();
    Ok(label)
}

#[tauri::command]
pub fn set_audio_muted(
    app: AppHandle,
    state: State<'_, AppState>,
    muted: bool,
) -> Result<AudioRingStats, AegisError> {
    let mut m = state
        .audio_muted
        .lock()
        .map_err(|_| lock_err("audio_muted"))?;
    *m = muted;
    let vol = *state
        .audio_volume
        .lock()
        .map_err(|_| lock_err("audio_volume"))?;
    let stats = AudioRingStats {
        sample_rate_hz: 48_000,
        channels: 2,
        buffer_frames: 960,
        underruns: 0,
        overruns: 0,
        muted,
        volume: vol,
    };
    let _ = app.emit("audio://stats", stats.clone());
    Ok(stats)
}

#[tauri::command]
pub fn set_audio_volume(
    app: AppHandle,
    state: State<'_, AppState>,
    volume: f32,
) -> Result<AudioRingStats, AegisError> {
    let clamped = volume.clamp(0.0, 1.0);
    let mut v = state
        .audio_volume
        .lock()
        .map_err(|_| lock_err("audio_volume"))?;
    *v = clamped;
    let muted = *state
        .audio_muted
        .lock()
        .map_err(|_| lock_err("audio_muted"))?;
    let stats = AudioRingStats {
        sample_rate_hz: 48_000,
        channels: 2,
        buffer_frames: 960,
        underruns: 0,
        overruns: 0,
        muted,
        volume: clamped,
    };
    let _ = app.emit("audio://stats", stats.clone());
    Ok(stats)
}

#[tauri::command]
pub fn list_keymap_profiles(state: State<'_, AppState>) -> Result<Vec<KeymapProfile>, AegisError> {
    state
        .keymap_profiles
        .lock()
        .map(|p| p.clone())
        .map_err(|_| lock_err("keymap_profiles"))
}

#[tauri::command]
pub fn save_keymap_profile(
    state: State<'_, AppState>,
    profile: KeymapProfile,
) -> Result<KeymapProfile, AegisError> {
    let mut guard = state
        .keymap_profiles
        .lock()
        .map_err(|_| lock_err("keymap_profiles"))?;
    if let Some(existing) = guard.iter_mut().find(|p| p.id == profile.id) {
        *existing = profile.clone();
    } else {
        guard.push(profile.clone());
    }
    Ok(profile)
}

#[tauri::command]
pub fn apply_keymap_profile(profile_id: String) -> Result<bool, AegisError> {
    let _ = profile_id;
    Ok(true)
}

#[tauri::command]
pub fn run_macro(state: State<'_, AppState>, macro_id: String) -> Result<bool, AegisError> {
    let _ = macro_id;
    let mut abort = state
        .active_macro_abort
        .lock()
        .map_err(|_| lock_err("active_macro_abort"))?;
    *abort = false;
    Err(AegisError::whpx_unavailable(
        "Macro execution requires an active Android guest surface.",
    ))
}

#[tauri::command]
pub fn stop_macro(state: State<'_, AppState>) -> Result<bool, AegisError> {
    let mut abort = state
        .active_macro_abort
        .lock()
        .map_err(|_| lock_err("active_macro_abort"))?;
    *abort = true;
    Ok(true)
}

#[tauri::command]
pub fn send_touch_event(event: TouchEvent) -> Result<bool, AegisError> {
    let _ = event;
    Ok(false)
}

#[tauri::command]
pub fn adb_list_devices() -> Vec<String> {
    Vec::new()
}

#[tauri::command]
pub fn adb_dump_ui_tree(xml: Option<String>) -> Result<Option<UiNodeDto>, AegisError> {
    let Some(xml_text) = xml else {
        return Ok(None);
    };
    let nodes = parse_uiautomator_xml(&xml_text)?;
    Ok(nodes.first().map(convert_ui_node))
}

fn convert_ui_node(node: &adb_fast::UiNode) -> UiNodeDto {
    UiNodeDto {
        resource_id: node.resource_id.clone(),
        text: node.text.clone(),
        content_desc: node.content_desc.clone(),
        class_name: node.class_name.clone(),
        package_name: node.package_name.clone(),
        bounds: [
            node.bounds.left,
            node.bounds.top,
            node.bounds.right,
            node.bounds.bottom,
        ],
        clickable: node.clickable,
        enabled: node.enabled,
        children: node.children.iter().map(convert_ui_node).collect(),
    }
}

#[tauri::command]
pub fn inspect_package_bundle(path: String) -> Result<adb_fast::PackageBundlePlan, AegisError> {
    adb_fast::inspect_package_bundle(Path::new(&path), &ZipSafetyLimits::default())
}

#[tauri::command]
pub fn install_package_bundle(path: String) -> Result<bool, AegisError> {
    let _ = path;
    Err(AegisError::new(
        AegisErrorCode::ADB_TIMEOUT,
        "No connected Android guest ADB endpoint is running.",
        true,
        Some("Boot a verified Windows WHPX Android guest instance first.".to_string()),
    ))
}

#[tauri::command]
pub fn adb_capture_screen() -> Result<Option<String>, AegisError> {
    Ok(None)
}

#[tauri::command]
pub fn get_arm_bridge_status(state: State<'_, AppState>) -> Result<ArmBridgeStatusDto, AegisError> {
    state
        .arm_bridge
        .lock()
        .map(|s| s.clone())
        .map_err(|_| lock_err("arm_bridge"))
}

#[tauri::command]
pub fn import_arm_bridge_archive(path: String, expected_sha256: String) -> Result<bool, AegisError> {
    validate_sha256_hex(&expected_sha256)?;
    if path.trim().is_empty() {
        return Err(AegisError::invalid_manifest("Archive path is required."));
    }
    Err(AegisError::new(
        AegisErrorCode::UNSUPPORTED_PLATFORM,
        "ARM bridge archive extraction runs once a target Android guest rootfs directory is configured.",
        true,
        Some("Create a verified Windows WHPX guest instance first.".to_string()),
    ))
}

#[tauri::command]
pub fn import_arm_bridge_url(
    url: String,
    expected_sha256: String,
) -> Result<ArmBridgeStatusDto, AegisError> {
    validate_remote_url(&url, &ValidationOptions::default())?;
    validate_sha256_hex(&expected_sha256)?;
    Err(AegisError::new(
        AegisErrorCode::UNSUPPORTED_PLATFORM,
        "Remote ARM bridge downloads are verified only against user-supplied HTTPS manifests; download the archive locally or attach a Windows WHPX guest first.",
        true,
        Some("Supply a local archive path after verifying the SHA-256 checksum.".to_string()),
    ))
}

#[tauri::command]
pub fn remove_arm_bridge(state: State<'_, AppState>) -> Result<ArmBridgeStatusDto, AegisError> {
    let empty = ArmBridgeStatusDto {
        installed: false,
        target_android_api: 36,
        manifest: None,
        error: None,
    };
    let mut guard = state
        .arm_bridge
        .lock()
        .map_err(|_| lock_err("arm_bridge"))?;
    *guard = empty.clone();
    Ok(empty)
}

#[tauri::command]
pub async fn ai_detect_endpoints(
    state: State<'_, AppState>,
) -> Result<Vec<DetectedEndpoint>, AegisError> {
    let (custom_url, allow_remote) = {
        let s = state.settings.lock().map_err(|_| lock_err("settings"))?;
        (
            if s.ai_config.custom_url.trim().is_empty() {
                None
            } else {
                Some(s.ai_config.custom_url.clone())
            },
            s.ai_config.allow_remote,
        )
    };
    let client = LoopbackAiClient::new(Duration::from_millis(800), Duration::from_secs(30));
    Ok(client
        .discover_endpoints(None, custom_url.as_deref(), None, allow_remote)
        .await)
}

#[tauri::command]
pub fn ai_get_status(state: State<'_, AppState>) -> Result<AiRuntimeStatusDto, AegisError> {
    state
        .ai_status
        .lock()
        .map(|s| s.clone())
        .map_err(|_| lock_err("ai_status"))
}

#[tauri::command]
pub fn ai_configure(
    state: State<'_, AppState>,
    config: AiConfigDto,
) -> Result<AiConfigDto, AegisError> {
    let mut cfg = config;
    cfg.idle_unload_minutes = sanitize_idle_unload_minutes(cfg.idle_unload_minutes);
    if !cfg.custom_url.trim().is_empty() {
        validate_inference_endpoint(&cfg.custom_url, cfg.allow_remote)?;
    }
    let mut s = state.settings.lock().map_err(|_| lock_err("settings"))?;
    s.ai_config = cfg.clone();
    if let Ok(mut status) = state.ai_status.lock() {
        status.idle_unload_minutes = cfg.idle_unload_minutes;
    }
    Ok(cfg)
}

#[tauri::command]
pub async fn ai_send_prompt(
    state: State<'_, AppState>,
    prompt: String,
) -> Result<String, AegisError> {
    let (custom_url, allow_remote) = {
        let s = state.settings.lock().map_err(|_| lock_err("settings"))?;
        (s.ai_config.custom_url.clone(), s.ai_config.allow_remote)
    };
    if custom_url.trim().is_empty() {
        let _ = prompt;
        return Err(AegisError::new(
            AegisErrorCode::AI_UNREACHABLE,
            "No local OpenAI-compatible AI endpoint is configured or running.",
            true,
            Some("Start Ollama, LM Studio, Jan, or download the pinned llama-server sidecar in Settings.".to_string()),
        ));
    }
    validate_inference_endpoint(&custom_url, allow_remote)?;
    let _ = AiBackendKind::OpenAiCompatible;
    Err(AegisError::new(
        AegisErrorCode::AI_UNREACHABLE,
        "Configure an active reachable local model in Settings before sending prompts.",
        true,
        None,
    ))
}

#[tauri::command]
pub fn ai_confirm_proposal(proposal_id: String, token: String) -> Result<bool, AegisError> {
    let _ = (proposal_id, token);
    Err(AegisError::new(
        AegisErrorCode::CONFIRMATION_REQUIRED,
        "No pending AI action proposal matches that confirmation token.",
        true,
        None,
    ))
}

#[tauri::command]
pub fn ai_sleep_now(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<AiRuntimeStatusDto, AegisError> {
    let idle_unload_minutes = state
        .settings
        .lock()
        .map(|s| s.ai_config.idle_unload_minutes)
        .unwrap_or(ai_runtime::DEFAULT_IDLE_UNLOAD_MINUTES);
    let sleeping = AiRuntimeStatusDto {
        state: "Sleeping".to_string(),
        active_backend: None,
        active_model: None,
        estimated_memory_mb: 0,
        last_error: None,
        idle_unload_minutes,
    };
    let mut guard = state.ai_status.lock().map_err(|_| lock_err("ai_status"))?;
    *guard = sleeping.clone();
    let _ = app.emit("ai://state-changed", sleeping.clone());
    Ok(sleeping)
}

#[tauri::command]
pub fn ai_translate_screen() -> Result<Vec<ai_runtime::OcrTranslationBox>, AegisError> {
    Ok(Vec::new())
}

#[tauri::command]
pub fn ai_get_perf_advice(state: State<'_, AppState>) -> Result<Vec<PerformanceAdvice>, AegisError> {
    let preflight = run_host_preflight(find_bundled_crosvm().as_deref());
    let (ai_mem, idle_min) = state
        .ai_status
        .lock()
        .map(|s| (s.estimated_memory_mb, s.idle_unload_minutes))
        .unwrap_or((0, ai_runtime::DEFAULT_IDLE_UNLOAD_MINUTES));
    let input = AdvisorInput {
        telemetry: FrameTelemetry {
            fps_avg: 0.0,
            fps_1p_low: 0.0,
            fps_0p1_low: 0.0,
            frame_time_p50_ms: 0.0,
            frame_time_p95_ms: 0.0,
            jitter_std_dev_ms: 0.0,
            dropped_frames: 0,
            active_backend: GraphicsMode::Software2d,
            sparkline_ms: Vec::new(),
        },
        active_refresh_rate: RefreshRate::Hz60,
        total_ram_mb: preflight.total_ram_mb,
        available_ram_mb: preflight.available_ram_mb,
        instance_ram_mb: 4096,
        balloon_enabled: true,
        balloon_reclaimed_mb: 0,
        whpx_present: preflight.whpx_present,
        gpu_degraded_2d: true,
        ai_loaded_ram_mb: ai_mem,
        ai_idle_unload_minutes: idle_min,
    };
    Ok(analyze_performance(&input))
}

#[tauri::command]
pub fn sidecar_get_status() -> Vec<OptionalSidecarDto> {
    pinned_sidecar_specs()
        .iter()
        .map(OptionalSidecarDto::from)
        .collect()
}

#[tauri::command]
pub fn sidecar_download(sidecar_id: String) -> Result<bool, AegisError> {
    Err(AegisError::new(
        AegisErrorCode::SIDECAR_MISSING,
        format!("On-demand download for sidecar '{sidecar_id}' requires the desktop downloader backend."),
        true,
        Some("Download directly from the verified GitHub Release URL and verify the SHA-256 listed in Settings.".to_string()),
    ))
}

#[tauri::command]
pub fn voice_transcribe_whisper() -> Result<String, AegisError> {
    Err(AegisError::sidecar_missing(
        "Optional whisper.cpp sidecar is not installed. Use browser Web Speech fallback or install whisper.cpp b4938.",
    ))
}

#[tauri::command]
pub fn get_latest_benchmark_report() -> BenchmarkReportDto {
    BenchmarkReportDto::pending_default()
}
