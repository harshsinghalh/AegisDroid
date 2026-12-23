//! AegisDroid Tauri v2 library entry point.

pub mod commands;
pub mod downloader;
pub mod ipc_types;
pub mod state;
pub mod storage;
pub mod win32_window;

use tauri::{Manager, RunEvent};

use crate::state::AppState;
use crate::win32_window::apply_native_window_chrome;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app_result = tauri::Builder::default()
        .manage(AppState::initialize())
        .setup(|app| {
            if let Some(window) = app.get_webview_window("main") {
                apply_native_window_chrome(&window, true, false);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_host_preflight,
            commands::get_app_settings,
            commands::update_app_settings,
            commands::list_instances,
            commands::create_instance,
            commands::clone_instance,
            commands::delete_instance,
            commands::start_instance,
            commands::stop_instance,
            commands::suspend_snapshot,
            commands::resume_snapshot,
            commands::trigger_balloon_reclaim,
            commands::get_guest_image_manifest,
            commands::download_guest_image,
            commands::verify_guest_image,
            commands::get_frame_telemetry,
            commands::set_refresh_rate,
            commands::set_graphics_mode,
            commands::set_audio_muted,
            commands::set_audio_volume,
            commands::list_keymap_profiles,
            commands::save_keymap_profile,
            commands::apply_keymap_profile,
            commands::run_macro,
            commands::stop_macro,
            commands::send_touch_event,
            commands::adb_list_devices,
            commands::adb_dump_ui_tree,
            commands::inspect_package_bundle,
            commands::install_package_bundle,
            commands::adb_capture_screen,
            commands::get_arm_bridge_status,
            commands::import_arm_bridge_archive,
            commands::import_arm_bridge_url,
            commands::remove_arm_bridge,
            commands::ai_detect_endpoints,
            commands::ai_get_status,
            commands::ai_configure,
            commands::ai_send_prompt,
            commands::ai_confirm_proposal,
            commands::ai_sleep_now,
            commands::ai_translate_screen,
            commands::ai_get_perf_advice,
            commands::sidecar_get_status,
            commands::sidecar_download,
            commands::voice_transcribe_whisper,
            commands::get_latest_benchmark_report,
        ])
        .build(tauri::generate_context!());

    if let Ok(app) = app_result {
        app.run(|handle, event| {
            if matches!(event, RunEvent::Exit) {
                let state = handle.state::<AppState>();
                state.shutdown_children();
            }
        });
    }
}
