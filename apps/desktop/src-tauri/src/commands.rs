//! Tauri v2 command handlers bridging the desktop shell to the 7 core Rust crates.
//! No command panics or uses `.unwrap()`/`.expect()`; errors return structured `AegisError`.

use std::path::Path;
use std::time::Duration;

use adb_fast::{ZipSafetyLimits, parse_uiautomator_xml};
use ai_runtime::{
    AdvisorInput, AiBackendKind, ChatCompletionRequest, ChatMessage, DetectedEndpoint,
    LoopbackAiClient, PerformanceAdvice, analyze_performance, download_and_verify_sidecar,
    pinned_sidecar_specs, sanitize_idle_unload_minutes, validate_inference_endpoint,
    verify_proposal_confirmation,
};
use arm_bridge_contract::{
    ArchiveLimits, ArmBridgeSource, ValidationOptions, import_local_archive, uninstall,
    validate_remote_url, validate_sha256_hex,
};
use audio_bridge::AudioRingStats;
use chrono::Utc;
use display_bridge::{FrameTelemetry, GraphicsMode, RefreshRate};
use input_engine::{KeymapProfile, TouchEvent};
use tauri::{AppHandle, Emitter, State};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;
use vmm_core::{
    AegisError, AegisErrorCode, VmInstanceConfig, VmSupervisor, default_guest_image_manifest,
    run_host_preflight, verify_file_checksum_streaming,
};

use crate::downloader::{ReqwestSidecarDownloader, download_and_verify_guest_image};
use crate::ipc_types::{
    AiConfigDto, AiRuntimeStatusDto, AppSettingsDto, ArmBridgeManifestDto, ArmBridgeStatusDto,
    BenchmarkMetricDto, BenchmarkReportDto, FrameTelemetryDto, GuestImageManifestDto,
    HostPreflightDto, OptionalSidecarDto, StartInstanceResponse, UiNodeDto, VmInstanceDto,
};
use crate::state::{AppState, find_bundled_crosvm};

fn lock_err(context: &str) -> AegisError {
    AegisError::process_failed(format!("State lock poisoned while accessing {context}."))
}

fn parse_refresh_rate(raw: &str) -> RefreshRate {
    match raw {
        "Hz90" => RefreshRate::Hz90,
        "Hz120" => RefreshRate::Hz120,
        "Hz144" => RefreshRate::Hz144,
        _ => RefreshRate::Hz60,
    }
}

fn parse_graphics_mode(raw: &str) -> GraphicsMode {
    match raw {
        "VulkanGfxstream" => GraphicsMode::VulkanGfxstream,
        "Dx12Angle" => GraphicsMode::Dx12Angle,
        "Software2d" => GraphicsMode::Software2d,
        _ => GraphicsMode::Auto,
    }
}

fn source_to_string(src: &ArmBridgeSource) -> String {
    match src {
        ArmBridgeSource::LocalArchive { path } => path.clone(),
        ArmBridgeSource::RemoteUrl { url } => url.clone(),
    }
}

fn slug_from_id(id: &str) -> String {
    let mut out: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    if out.is_empty() {
        out = "instance".to_string();
    }
    out.truncate(48);
    out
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
        sanitize_idle_unload_minutes(sanitized.ai_config.idle_unload_minutes.into());
    sanitized.audio_volume = sanitized.audio_volume.clamp(0.0, 1.0);
    state.storage.save_settings(&sanitized)?;
    let mut guard = state.settings.lock().map_err(|_| lock_err("settings"))?;
    *guard = sanitized.clone();
    if let Ok(mut ai_status) = state.ai_status.lock() {
        ai_status.idle_unload_minutes = sanitized.ai_config.idle_unload_minutes;
    }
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
    let id = format!("inst-{}", Uuid::new_v4().simple());
    let slug = slug_from_id(&id);

    // If a verified base image exists on disk, create a real CoW qcow2 v3 overlay immediately.
    let manifest = default_guest_image_manifest();
    if let Some(entry) = manifest.images.iter().find(|e| e.id == guest_image_id) {
        let base_path = state
            .storage
            .image_file_path(&entry.id, &entry.download_url);
        if base_path.is_file()
            && let Some(overlays) = &state.storage.overlays
        {
            let _ = overlays.create_instance(&slug, trimmed, &base_path, 12 * 1024 * 1024 * 1024);
        }
    }

    let item = VmInstanceDto {
        id,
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
    state.storage.save_instances(&guard)?;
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
    let new_id = format!("inst-{}", Uuid::new_v4().simple());
    let new_name = if name.trim().is_empty() {
        format!("{} Copy", source.name)
    } else {
        name.trim().to_string()
    };
    if let Some(overlays) = &state.storage.overlays {
        let _ = overlays.clone_instance(
            &slug_from_id(&source.id),
            &slug_from_id(&new_id),
            &new_name,
        );
    }
    let cloned = VmInstanceDto {
        id: new_id,
        name: new_name,
        state: "Stopped".to_string(),
        has_snapshot: false,
        balloon_mb: None,
        created_at: Utc::now().to_rfc3339(),
        ..source
    };
    guard.push(cloned.clone());
    state.storage.save_instances(&guard)?;
    Ok(cloned)
}

#[tauri::command]
pub fn delete_instance(state: State<'_, AppState>, id: String) -> Result<bool, AegisError> {
    if let Some(overlays) = &state.storage.overlays {
        let _ = overlays.delete_instance(&slug_from_id(&id));
    }
    let mut guard = state.instances.lock().map_err(|_| lock_err("instances"))?;
    let before = guard.len();
    guard.retain(|i| i.id != id);
    let deleted = guard.len() < before;
    if deleted {
        state.storage.save_instances(&guard)?;
    }
    Ok(deleted)
}

#[tauri::command]
pub async fn start_instance(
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
    let Some(supervisor) = state.supervisor.clone() else {
        return Ok(StartInstanceResponse {
            ok: false,
            error: Some(AegisError::sidecar_missing(
                "Bundled crosvm.exe was not found next to the AegisDroid executable.",
            )),
        });
    };

    let inst_snapshot = {
        let guard = state.instances.lock().map_err(|_| lock_err("instances"))?;
        guard
            .iter()
            .find(|i| i.id == id)
            .cloned()
            .ok_or_else(|| AegisError::invalid_input(format!("Instance not found: {id}")))?
    };

    let manifest = default_guest_image_manifest();
    let disk_path = manifest
        .images
        .iter()
        .find(|e| e.id == inst_snapshot.guest_image_id)
        .map(|e| state.storage.image_file_path(&e.id, &e.download_url))
        .filter(|p| p.is_file());

    let Some(guest_disk) = disk_path else {
        let mut guard = state.instances.lock().map_err(|_| lock_err("instances"))?;
        if let Some(item) = guard.iter_mut().find(|i| i.id == id) {
            item.state = "Error".to_string();
            item.last_error = Some(
                "Guest disk image has not been downloaded and verified yet. Use Guest Images setup first."
                    .to_string(),
            );
            let _ = app.emit("vm://state-changed", item.clone());
        }
        return Ok(StartInstanceResponse {
            ok: false,
            error: Some(AegisError::new(
                AegisErrorCode::INVALID_MANIFEST,
                "Verified Android guest image required before booting crosvm run-mp.",
                true,
                Some("Download the guest image from Guest Images setup or run scripts/fetch-guest-image.ps1.".to_string()),
            )),
        });
    };

    let vm_uuid = Uuid::new_v4();
    let cfg = VmInstanceConfig {
        id: vm_uuid,
        name: inst_snapshot.name.clone(),
        android_image_id: inst_snapshot.guest_image_id.clone(),
        cpu_cores: inst_snapshot.vcpus,
        memory_mb: inst_snapshot.memory_mb,
        resolution: (inst_snapshot.resolution_width, inst_snapshot.resolution_height),
        refresh_hz: parse_refresh_rate(&inst_snapshot.refresh_rate),
        graphics_mode: parse_graphics_mode(&inst_snapshot.graphics_mode),
        balloon_enabled: true,
        shared_dir: None,
    };

    match supervisor.start_instance(&cfg, guest_disk, None).await {
        Ok(_) => {
            let mut guard = state.instances.lock().map_err(|_| lock_err("instances"))?;
            if let Some(item) = guard.iter_mut().find(|i| i.id == id) {
                item.state = "Starting".to_string();
                item.last_error = None;
                let _ = app.emit("vm://state-changed", item.clone());
            }
            Ok(StartInstanceResponse {
                ok: true,
                error: None,
            })
        }
        Err(err) => {
            let mut guard = state.instances.lock().map_err(|_| lock_err("instances"))?;
            if let Some(item) = guard.iter_mut().find(|i| i.id == id) {
                item.state = "Error".to_string();
                item.last_error = Some(err.message.clone());
                let _ = app.emit("vm://state-changed", item.clone());
            }
            Ok(StartInstanceResponse {
                ok: false,
                error: Some(err),
            })
        }
    }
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
    let _ = state.storage.save_instances(&guard);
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
pub async fn download_guest_image(
    app: AppHandle,
    state: State<'_, AppState>,
    image_id: String,
) -> Result<GuestImageManifestDto, AegisError> {
    let manifest = default_guest_image_manifest();
    let entry = manifest
        .images
        .iter()
        .find(|e| e.id == image_id)
        .ok_or_else(|| {
            AegisError::invalid_manifest(format!("Unknown guest image ID: '{image_id}'."))
        })?;
    let dest = state
        .storage
        .image_file_path(&entry.id, &entry.download_url);
    download_and_verify_guest_image(
        &app,
        &entry.id,
        &entry.download_url,
        &dest,
        entry.size_bytes,
        entry.checksum_algorithm,
        &entry.expected_checksum,
    )
    .await?;

    let mut dto = state.build_guest_manifest_dto();
    if let Some(item) = dto.entries.iter_mut().find(|e| e.id == image_id) {
        item.installed = true;
        item.verified = true;
    }
    Ok(dto)
}

#[tauri::command]
pub fn verify_guest_image(state: State<'_, AppState>, image_id: String) -> Result<bool, AegisError> {
    let manifest = default_guest_image_manifest();
    let entry = manifest
        .images
        .iter()
        .find(|e| e.id == image_id)
        .ok_or_else(|| {
            AegisError::invalid_manifest(format!("Unknown guest image ID: '{image_id}'."))
        })?;
    let file_path = state
        .storage
        .image_file_path(&entry.id, &entry.download_url);
    if !file_path.is_file() {
        return Err(AegisError::new(
            AegisErrorCode::INVALID_MANIFEST,
            format!("No installed local artifact found for '{image_id}'."),
            true,
            Some("Download and verify the guest image first.".to_string()),
        ));
    }
    verify_file_checksum_streaming(
        &file_path,
        entry.checksum_algorithm,
        &entry.expected_checksum,
    )?;
    Ok(true)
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
    state.storage.save_settings(&guard)?;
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
    state.storage.save_settings(&guard)?;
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
    if let Ok(mut s) = state.settings.lock() {
        s.audio_muted = muted;
        let _ = state.storage.save_settings(&s);
    }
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
    if let Ok(mut s) = state.settings.lock() {
        s.audio_volume = clamped;
        let _ = state.storage.save_settings(&s);
    }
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
    state.storage.save_keymaps(&guard)?;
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
pub fn import_arm_bridge_archive(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
    expected_sha256: String,
) -> Result<ArmBridgeStatusDto, AegisError> {
    let result = import_local_archive(
        Path::new(path.trim()),
        expected_sha256.trim(),
        36,
        &state.storage.arm_bridge_dir(),
        &state.storage.arm_bridge_backup_dir(),
        &ValidationOptions::default(),
        &ArchiveLimits::default(),
    )?;

    let status = ArmBridgeStatusDto {
        installed: true,
        target_android_api: result.manifest.android_api,
        manifest: Some(ArmBridgeManifestDto {
            name: result.manifest.name,
            version: result.manifest.version,
            provider: result.manifest.provider,
            android_api: result.manifest.android_api,
            host_arch: result.manifest.host_arch,
            guest_abis: result.manifest.guest_abis,
            bridge_lib: result.manifest.bridge_lib,
            props: result.manifest.props,
            source: source_to_string(&result.manifest.source),
            expected_sha256: result.computed_sha256,
            verified: true,
            license_notice: result.manifest.license_notice,
        }),
        error: None,
    };

    if let Ok(mut backup) = state.arm_backup_descriptor.lock() {
        *backup = Some(Path::new(&result.backup_descriptor_path).to_path_buf());
    }
    let mut guard = state
        .arm_bridge
        .lock()
        .map_err(|_| lock_err("arm_bridge"))?;
    *guard = status.clone();
    let _ = state.storage.save_arm_status(&status);
    let _ = app.emit("arm-bridge://status", status.clone());
    Ok(status)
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
        "Download the ARM bridge archive locally and import it via import_arm_bridge_archive to inspect and verify against your expected SHA-256.",
        true,
        Some("Use the local archive picker after confirming the file SHA-256.".to_string()),
    ))
}

#[tauri::command]
pub fn remove_arm_bridge(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ArmBridgeStatusDto, AegisError> {
    let backup_path = state
        .arm_backup_descriptor
        .lock()
        .ok()
        .and_then(|mut g| g.take());
    let _ = uninstall(&state.storage.arm_bridge_dir(), backup_path.as_deref());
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
    let _ = state.storage.save_arm_status(&empty);
    let _ = app.emit("arm-bridge://status", empty.clone());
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
    cfg.idle_unload_minutes = sanitize_idle_unload_minutes(cfg.idle_unload_minutes.into());
    if !cfg.custom_url.trim().is_empty() {
        validate_inference_endpoint(&cfg.custom_url, cfg.allow_remote)?;
    }
    let mut s = state.settings.lock().map_err(|_| lock_err("settings"))?;
    s.ai_config = cfg.clone();
    state.storage.save_settings(&s)?;
    if let Ok(mut status) = state.ai_status.lock() {
        status.idle_unload_minutes = cfg.idle_unload_minutes;
    }
    Ok(cfg)
}

#[tauri::command]
pub async fn ai_send_prompt(
    app: AppHandle,
    state: State<'_, AppState>,
    prompt: String,
) -> Result<String, AegisError> {
    let trimmed = prompt.trim();
    if trimmed.is_empty() {
        return Err(AegisError::invalid_input("Prompt cannot be empty."));
    }

    let (custom_url, selected_model, allow_remote, idle_unload_minutes) = {
        let s = state.settings.lock().map_err(|_| lock_err("settings"))?;
        (
            s.ai_config.custom_url.trim().to_string(),
            s.ai_config.selected_model.clone(),
            s.ai_config.allow_remote,
            s.ai_config.idle_unload_minutes,
        )
    };

    let client = LoopbackAiClient::new(Duration::from_millis(800), Duration::from_secs(60));
    let endpoints = client
        .discover_endpoints(
            None,
            if custom_url.is_empty() {
                None
            } else {
                Some(&custom_url)
            },
            None,
            allow_remote,
        )
        .await;

    let Some(target) = endpoints.into_iter().find(|e| e.reachable) else {
        return Err(AegisError::new(
            AegisErrorCode::AI_UNREACHABLE,
            "No reachable local OpenAI-compatible AI endpoint found (Ollama, LM Studio, Jan, or custom URL).",
            true,
            Some("Start Ollama, LM Studio, Jan, or download the pinned llama-server sidecar in Settings.".to_string()),
        ));
    };

    let model = selected_model
        .filter(|m| !m.trim().is_empty())
        .or_else(|| target.models.first().cloned())
        .unwrap_or_else(|| "default".to_string());

    let cancel = CancellationToken::new();
    if let Ok(mut slot) = state.active_ai_cancel.lock() {
        if let Some(prev) = slot.replace(cancel.clone()) {
            prev.cancel();
        }
    }

    let streaming_status = AiRuntimeStatusDto {
        state: "Streaming".to_string(),
        active_backend: Some(format!("{:?}", target.kind)),
        active_model: Some(model.clone()),
        estimated_memory_mb: 0,
        last_error: None,
        idle_unload_minutes,
    };
    if let Ok(mut st) = state.ai_status.lock() {
        *st = streaming_status.clone();
    }
    let _ = app.emit("ai://state-changed", streaming_status);

    let req = ChatCompletionRequest {
        model: model.clone(),
        messages: vec![
            ChatMessage {
                role: "system".to_string(),
                content: "You are AegisDroid's local-first Android emulator assistant. Keep answers brief and concrete.".to_string(),
            },
            ChatMessage {
                role: "user".to_string(),
                content: trimmed.to_string(),
            },
        ],
        temperature: Some(0.2),
        max_tokens: Some(512),
        stream: true,
    };

    let app_for_chunks = app.clone();
    let result = client
        .chat_completions_stream(&target.url, None, req, allow_remote, &cancel, |chunk| {
            let _ = app_for_chunks.emit("ai://token-chunk", chunk.to_string());
        })
        .await;

    if let Ok(mut slot) = state.active_ai_cancel.lock() {
        *slot = None;
    }

    match result {
        Ok(res) => {
            let ready = AiRuntimeStatusDto {
                state: "Ready".to_string(),
                active_backend: Some(format!("{:?}", target.kind)),
                active_model: Some(model),
                estimated_memory_mb: 0,
                last_error: None,
                idle_unload_minutes,
            };
            if let Ok(mut st) = state.ai_status.lock() {
                *st = ready.clone();
            }
            let _ = app.emit("ai://state-changed", ready);
            Ok(res.content)
        }
        Err(err) => {
            let failed = AiRuntimeStatusDto {
                state: "Error".to_string(),
                active_backend: Some(format!("{:?}", target.kind)),
                active_model: Some(model),
                estimated_memory_mb: 0,
                last_error: Some(err.message.clone()),
                idle_unload_minutes,
            };
            if let Ok(mut st) = state.ai_status.lock() {
                *st = failed.clone();
            }
            let _ = app.emit("ai://state-changed", failed);
            let _ = AiBackendKind::OpenAiCompatible;
            Err(err)
        }
    }
}

#[tauri::command]
pub fn ai_confirm_proposal(
    state: State<'_, AppState>,
    proposal_id: String,
    token: String,
) -> Result<bool, AegisError> {
    let mut proposals = state
        .pending_proposals
        .lock()
        .map_err(|_| lock_err("pending_proposals"))?;
    let Some(proposal) = proposals.get(&proposal_id) else {
        return Err(AegisError::new(
            AegisErrorCode::CONFIRMATION_REQUIRED,
            "No pending AI action proposal matches that ID.",
            true,
            None,
        ));
    };
    verify_proposal_confirmation(proposal, Some(&token))?;
    proposals.remove(&proposal_id);
    Ok(true)
}

#[tauri::command]
pub fn ai_sleep_now(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<AiRuntimeStatusDto, AegisError> {
    if let Ok(mut slot) = state.active_ai_cancel.lock()
        && let Some(token) = slot.take()
    {
        token.cancel();
    }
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
pub fn sidecar_get_status(state: State<'_, AppState>) -> Vec<OptionalSidecarDto> {
    state.build_sidecar_status_list()
}

#[tauri::command]
pub async fn sidecar_download(
    app: AppHandle,
    state: State<'_, AppState>,
    sidecar_id: String,
) -> Result<OptionalSidecarDto, AegisError> {
    let spec = pinned_sidecar_specs()
        .into_iter()
        .find(|s| s.id == sidecar_id)
        .ok_or_else(|| {
            AegisError::new(
                AegisErrorCode::SIDECAR_MISSING,
                format!("Unknown optional sidecar ID: '{sidecar_id}'."),
                true,
                None,
            )
        })?;
    let downloader = ReqwestSidecarDownloader::new(app.clone(), &spec.id);
    download_and_verify_sidecar(&downloader, &spec, &state.storage.sidecars_dir()).await?;
    let mut dto = OptionalSidecarDto::from(&spec);
    dto.installed = true;
    dto.verified = true;
    let _ = app.emit(
        "sidecar://progress",
        serde_json::json!({
            "id": spec.id,
            "downloadedBytes": spec.size_bytes,
            "totalBytes": spec.size_bytes,
            "stage": "completed",
        }),
    );
    Ok(dto)
}

#[tauri::command]
pub fn voice_transcribe_whisper() -> Result<String, AegisError> {
    Err(AegisError::sidecar_missing(
        "Optional whisper.cpp sidecar is not installed. Use browser Web Speech fallback or install whisper.cpp b4938.",
    ))
}

#[tauri::command]
pub fn get_latest_benchmark_report(state: State<'_, AppState>) -> BenchmarkReportDto {
    let Some(path) = state.storage.find_benchmark_json() else {
        return BenchmarkReportDto::pending_default();
    };
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return BenchmarkReportDto::pending_default();
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return BenchmarkReportDto::pending_default();
    };

    let mut metrics = Vec::new();
    if let Some(obj) = val.get("measuredHostUiMetrics").and_then(|v| v.as_object()) {
        for (k, v) in obj {
            let value = v.get("value").and_then(|x| x.as_f64());
            let unit = v
                .get("unit")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let target = v
                .get("target")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let notes = v
                .get("note")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            metrics.push(BenchmarkMetricDto {
                id: k.clone(),
                label: k.clone(),
                category: "ui_shell".to_string(),
                value,
                unit,
                target,
                status: if value.is_some() {
                    "measured".to_string()
                } else {
                    "pending_windows_whpx_hardware".to_string()
                },
                notes,
            });
        }
    }
    if let Some(obj) = val.get("whpxHypervisorMetrics").and_then(|v| v.as_object()) {
        for (k, v) in obj {
            let value = v.get("value").and_then(|x| x.as_f64());
            let unit = v
                .get("unit")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let target = v
                .get("target")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            metrics.push(BenchmarkMetricDto {
                id: k.clone(),
                label: k.clone(),
                category: "hypervisor".to_string(),
                value,
                unit,
                target,
                status: v
                    .get("status")
                    .and_then(|x| x.as_str())
                    .unwrap_or("pending_windows_whpx_hardware")
                    .to_string(),
                notes: "Requires physical Windows 10/11 x64 WHPX hardware run.".to_string(),
            });
        }
    }

    if metrics.is_empty() {
        return BenchmarkReportDto::pending_default();
    }

    let os = val
        .get("environment")
        .and_then(|e| e.get("osVersion"))
        .and_then(|v| v.as_str())
        .unwrap_or("unknown");
    BenchmarkReportDto {
        schema_version: 1,
        generated_at: val
            .get("generatedAt")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown")
            .to_string(),
        environment: os.to_string(),
        overall_status: val
            .get("status")
            .and_then(|v| v.as_str())
            .unwrap_or("pending_windows_whpx_hardware")
            .to_string(),
        metrics,
    }
}
