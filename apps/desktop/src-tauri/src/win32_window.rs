//! Optional Windows DWM immersive dark mode and Mica/Acrylic backdrop hooks.
//! Falls back cleanly as a no-op on non-Windows targets.

use tauri::WebviewWindow;

#[cfg(windows)]
mod dwm {
    use core::ffi::c_void;

    pub const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
    pub const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;
    pub const DWMSBT_MAINWINDOW: i32 = 2;
    pub const DWMSBT_TRANSIENTWINDOW: i32 = 3;

    #[link(name = "dwmapi")]
    unsafe extern "system" {
        pub fn DwmSetWindowAttribute(
            hwnd: *mut c_void,
            dw_attribute: u32,
            pv_attribute: *const c_void,
            cb_attribute: u32,
        ) -> i32;
    }
}

/// Applies obsidian dark window chrome and optional Mica/Acrylic backdrop on Windows 10/11.
/// Failures (for example on Windows 10 builds without `DWMWA_SYSTEMBACKDROP_TYPE`) are ignored safely.
pub fn apply_native_window_chrome(window: &WebviewWindow, dark: bool, acrylic: bool) {
    #[cfg(windows)]
    {
        if let Ok(hwnd) = window.hwnd() {
            let raw_hwnd = hwnd.0;
            let use_dark: i32 = if dark { 1 } else { 0 };
            let backdrop: i32 = if acrylic {
                dwm::DWMSBT_TRANSIENTWINDOW
            } else {
                dwm::DWMSBT_MAINWINDOW
            };
            // SAFETY: `raw_hwnd` comes directly from Tauri's live window handle and both
            // attribute pointers remain valid `i32` values for the duration of the call.
            unsafe {
                let _ = dwm::DwmSetWindowAttribute(
                    raw_hwnd,
                    dwm::DWMWA_USE_IMMERSIVE_DARK_MODE,
                    (&use_dark as *const i32).cast(),
                    core::mem::size_of::<i32>() as u32,
                );
                let _ = dwm::DwmSetWindowAttribute(
                    raw_hwnd,
                    dwm::DWMWA_SYSTEMBACKDROP_TYPE,
                    (&backdrop as *const i32).cast(),
                    core::mem::size_of::<i32>() as u32,
                );
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (window, dark, acrylic);
    }
}
