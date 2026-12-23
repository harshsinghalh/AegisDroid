use serde::{Deserialize, Serialize};

/// Win32 raw mouse flag constants (`winuser.h`), exposed cross-platform for deterministic decoding tests.
pub mod win_raw_flags {
    pub const MOUSE_MOVE_ABSOLUTE: u16 = 0x0001;

    pub const RI_MOUSE_LEFT_BUTTON_DOWN: u16 = 0x0001;
    pub const RI_MOUSE_LEFT_BUTTON_UP: u16 = 0x0002;
    pub const RI_MOUSE_RIGHT_BUTTON_DOWN: u16 = 0x0004;
    pub const RI_MOUSE_RIGHT_BUTTON_UP: u16 = 0x0008;
    pub const RI_MOUSE_MIDDLE_BUTTON_DOWN: u16 = 0x0010;
    pub const RI_MOUSE_MIDDLE_BUTTON_UP: u16 = 0x0020;
    pub const RI_MOUSE_BUTTON_4_DOWN: u16 = 0x0040;
    pub const RI_MOUSE_BUTTON_4_UP: u16 = 0x0080;
    pub const RI_MOUSE_BUTTON_5_DOWN: u16 = 0x0100;
    pub const RI_MOUSE_BUTTON_5_UP: u16 = 0x0200;
    pub const RI_MOUSE_WHEEL: u16 = 0x0400;
    pub const RI_MOUSE_HWHEEL: u16 = 0x0800;

    pub const RI_KEY_BREAK: u16 = 0x0001;
    pub const RI_KEY_E0: u16 = 0x0002;
    pub const RI_KEY_E1: u16 = 0x0004;

    pub const WHEEL_DELTA: f32 = 120.0;
}

/// Decoded button transitions and wheel deltas from a raw mouse packet.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawMouseButtons {
    pub left_down: bool,
    pub left_up: bool,
    pub right_down: bool,
    pub right_up: bool,
    pub middle_down: bool,
    pub middle_up: bool,
    pub x1_down: bool,
    pub x1_up: bool,
    pub x2_down: bool,
    pub x2_up: bool,
    pub wheel_delta: i16,
    pub hwheel_delta: i16,
}

/// Cross-platform representation of a raw OS mouse or keyboard event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum RawInputEvent {
    MouseMove {
        dx: i32,
        dy: i32,
        buttons: RawMouseButtons,
        absolute: bool,
    },
    Key {
        scan_code: u16,
        extended: bool,
        e1: bool,
        pressed: bool,
        virtual_key: Option<u16>,
    },
}

/// Canonical mouse button identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MouseButtonKind {
    Left,
    Right,
    Middle,
    X1,
    X2,
}

/// Normalized input events consumed by keymaps, FPS/MOBA controllers, and macro recording.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum NormalizedInputEvent {
    PointerDelta {
        dx: f32,
        dy: f32,
    },
    MouseButton {
        button: MouseButtonKind,
        pressed: bool,
    },
    MouseWheel {
        delta_x: f32,
        delta_y: f32,
    },
    KeyAction {
        key_label: String,
        scan_code: u16,
        extended: bool,
        pressed: bool,
    },
}

/// Decodes Win32 `usButtonFlags` and `usButtonData` into [`RawMouseButtons`].
#[must_use]
pub fn decode_raw_mouse_buttons(button_flags: u16, button_data: u16) -> RawMouseButtons {
    let signed_data = button_data as i16;
    RawMouseButtons {
        left_down: (button_flags & win_raw_flags::RI_MOUSE_LEFT_BUTTON_DOWN) != 0,
        left_up: (button_flags & win_raw_flags::RI_MOUSE_LEFT_BUTTON_UP) != 0,
        right_down: (button_flags & win_raw_flags::RI_MOUSE_RIGHT_BUTTON_DOWN) != 0,
        right_up: (button_flags & win_raw_flags::RI_MOUSE_RIGHT_BUTTON_UP) != 0,
        middle_down: (button_flags & win_raw_flags::RI_MOUSE_MIDDLE_BUTTON_DOWN) != 0,
        middle_up: (button_flags & win_raw_flags::RI_MOUSE_MIDDLE_BUTTON_UP) != 0,
        x1_down: (button_flags & win_raw_flags::RI_MOUSE_BUTTON_4_DOWN) != 0,
        x1_up: (button_flags & win_raw_flags::RI_MOUSE_BUTTON_4_UP) != 0,
        x2_down: (button_flags & win_raw_flags::RI_MOUSE_BUTTON_5_DOWN) != 0,
        x2_up: (button_flags & win_raw_flags::RI_MOUSE_BUTTON_5_UP) != 0,
        wheel_delta: if (button_flags & win_raw_flags::RI_MOUSE_WHEEL) != 0 {
            signed_data
        } else {
            0
        },
        hwheel_delta: if (button_flags & win_raw_flags::RI_MOUSE_HWHEEL) != 0 {
            signed_data
        } else {
            0
        },
    }
}

/// Decodes Win32 `RAWKEYBOARD` fields into a [`RawInputEvent::Key`].
#[must_use]
pub fn decode_raw_keyboard(make_code: u16, flags: u16, virtual_key: u16) -> RawInputEvent {
    RawInputEvent::Key {
        scan_code: make_code,
        extended: (flags & win_raw_flags::RI_KEY_E0) != 0,
        e1: (flags & win_raw_flags::RI_KEY_E1) != 0,
        pressed: (flags & win_raw_flags::RI_KEY_BREAK) == 0,
        virtual_key: if virtual_key == 0 {
            None
        } else {
            Some(virtual_key)
        },
    }
}

/// Decodes Win32 `RAWMOUSE` fields into a [`RawInputEvent::MouseMove`].
#[must_use]
pub fn decode_raw_mouse(
    us_flags: u16,
    us_button_flags: u16,
    us_button_data: u16,
    last_x: i32,
    last_y: i32,
) -> RawInputEvent {
    RawInputEvent::MouseMove {
        dx: last_x,
        dy: last_y,
        buttons: decode_raw_mouse_buttons(us_button_flags, us_button_data),
        absolute: (us_flags & win_raw_flags::MOUSE_MOVE_ABSOLUTE) != 0,
    }
}

/// Cross-platform normalizer turning [`RawInputEvent`] into canonical actions.
#[derive(Debug, Clone, Copy)]
pub struct RawInputNormalizer {
    pub pointer_scale: f32,
}

impl Default for RawInputNormalizer {
    fn default() -> Self {
        Self { pointer_scale: 1.0 }
    }
}

impl RawInputNormalizer {
    #[must_use]
    pub fn new(pointer_scale: f32) -> Self {
        let safe_scale = if pointer_scale.is_finite() && pointer_scale > 0.0 {
            pointer_scale
        } else {
            1.0
        };
        Self {
            pointer_scale: safe_scale,
        }
    }

    /// Converts a raw input event into zero or more normalized input actions.
    #[must_use]
    pub fn normalize(&self, event: &RawInputEvent) -> Vec<NormalizedInputEvent> {
        let mut out = Vec::new();
        match event {
            RawInputEvent::MouseMove {
                dx, dy, buttons, ..
            } => {
                if *dx != 0 || *dy != 0 {
                    out.push(NormalizedInputEvent::PointerDelta {
                        dx: (*dx as f32) * self.pointer_scale,
                        dy: (*dy as f32) * self.pointer_scale,
                    });
                }
                push_button(
                    &mut out,
                    MouseButtonKind::Left,
                    buttons.left_down,
                    buttons.left_up,
                );
                push_button(
                    &mut out,
                    MouseButtonKind::Right,
                    buttons.right_down,
                    buttons.right_up,
                );
                push_button(
                    &mut out,
                    MouseButtonKind::Middle,
                    buttons.middle_down,
                    buttons.middle_up,
                );
                push_button(
                    &mut out,
                    MouseButtonKind::X1,
                    buttons.x1_down,
                    buttons.x1_up,
                );
                push_button(
                    &mut out,
                    MouseButtonKind::X2,
                    buttons.x2_down,
                    buttons.x2_up,
                );
                if buttons.wheel_delta != 0 || buttons.hwheel_delta != 0 {
                    out.push(NormalizedInputEvent::MouseWheel {
                        delta_x: f32::from(buttons.hwheel_delta) / win_raw_flags::WHEEL_DELTA,
                        delta_y: f32::from(buttons.wheel_delta) / win_raw_flags::WHEEL_DELTA,
                    });
                }
            }
            RawInputEvent::Key {
                scan_code,
                extended,
                pressed,
                ..
            } => {
                let key_label = scan_code_to_label(*scan_code, *extended);
                out.push(NormalizedInputEvent::KeyAction {
                    key_label,
                    scan_code: *scan_code,
                    extended: *extended,
                    pressed: *pressed,
                });
            }
        }
        out
    }
}

fn push_button(out: &mut Vec<NormalizedInputEvent>, button: MouseButtonKind, down: bool, up: bool) {
    if down {
        out.push(NormalizedInputEvent::MouseButton {
            button,
            pressed: true,
        });
    }
    if up {
        out.push(NormalizedInputEvent::MouseButton {
            button,
            pressed: false,
        });
    }
}

/// Maps a Set 1 hardware scan code (with `E0` extended bit) to a canonical key label.
#[must_use]
pub fn scan_code_to_label(scan_code: u16, extended: bool) -> String {
    if extended {
        return match scan_code {
            0x48 => "Up".to_owned(),
            0x50 => "Down".to_owned(),
            0x4B => "Left".to_owned(),
            0x4D => "Right".to_owned(),
            0x1C => "NumEnter".to_owned(),
            0x1D => "RCtrl".to_owned(),
            0x38 => "RAlt".to_owned(),
            0x47 => "Home".to_owned(),
            0x4F => "End".to_owned(),
            0x49 => "PageUp".to_owned(),
            0x51 => "PageDown".to_owned(),
            0x52 => "Insert".to_owned(),
            0x53 => "Delete".to_owned(),
            _ => format!("ExtScan{scan_code:02X}"),
        };
    }

    match scan_code {
        0x01 => "Esc",
        0x02 => "1",
        0x03 => "2",
        0x04 => "3",
        0x05 => "4",
        0x06 => "5",
        0x07 => "6",
        0x08 => "7",
        0x09 => "8",
        0x0A => "9",
        0x0B => "0",
        0x0E => "Backspace",
        0x0F => "Tab",
        0x10 => "Q",
        0x11 => "W",
        0x12 => "E",
        0x13 => "R",
        0x14 => "T",
        0x15 => "Y",
        0x16 => "U",
        0x17 => "I",
        0x18 => "O",
        0x19 => "P",
        0x1C => "Enter",
        0x1D => "Ctrl",
        0x1E => "A",
        0x1F => "S",
        0x20 => "D",
        0x21 => "F",
        0x22 => "G",
        0x23 => "H",
        0x24 => "J",
        0x25 => "K",
        0x26 => "L",
        0x2A => "Shift",
        0x2C => "Z",
        0x2D => "X",
        0x2E => "C",
        0x2F => "V",
        0x30 => "B",
        0x31 => "N",
        0x32 => "M",
        0x36 => "RShift",
        0x38 => "Alt",
        0x39 => "Space",
        0x3B => "F1",
        0x3C => "F2",
        0x3D => "F3",
        0x3E => "F4",
        0x3F => "F5",
        0x40 => "F6",
        0x41 => "F7",
        0x42 => "F8",
        0x43 => "F9",
        0x44 => "F10",
        0x57 => "F11",
        0x58 => "F12",
        _ => return format!("Scan{scan_code:02X}"),
    }
    .to_owned()
}

/// Real Win32 `WM_INPUT` registration and `GetRawInputData` decoder.
#[cfg(windows)]
pub mod win32 {
    use std::ffi::c_void;
    use std::mem::size_of;

    use vmm_core::error::{AegisError, Result};
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::Input::{
        GetRawInputData, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RID_INPUT,
        RIDEV_INPUTSINK, RIM_TYPEKEYBOARD, RIM_TYPEMOUSE, RegisterRawInputDevices,
    };

    use super::{RawInputEvent, decode_raw_keyboard, decode_raw_mouse};

    const HID_USAGE_PAGE_GENERIC: u16 = 0x01;
    const HID_USAGE_GENERIC_MOUSE: u16 = 0x02;
    const HID_USAGE_GENERIC_KEYBOARD: u16 = 0x06;

    /// Registers mouse and keyboard raw input devices for the given window handle.
    pub fn register_raw_input(hwnd: HWND, background_sink: bool) -> Result<()> {
        let flags = if background_sink { RIDEV_INPUTSINK } else { 0 };
        let devices = [
            RAWINPUTDEVICE {
                usUsagePage: HID_USAGE_PAGE_GENERIC,
                usUsage: HID_USAGE_GENERIC_MOUSE,
                dwFlags: flags,
                hwndTarget: hwnd,
            },
            RAWINPUTDEVICE {
                usUsagePage: HID_USAGE_PAGE_GENERIC,
                usUsage: HID_USAGE_GENERIC_KEYBOARD,
                dwFlags: flags,
                hwndTarget: hwnd,
            },
        ];

        let header_size = u32::try_from(size_of::<RAWINPUTDEVICE>())
            .map_err(|_| AegisError::process_failed("RAWINPUTDEVICE size overflow"))?;
        let count = u32::try_from(devices.len())
            .map_err(|_| AegisError::process_failed("RAWINPUTDEVICE count overflow"))?;

        // SAFETY: `devices` is a valid stack array of length `count` with initialized fields.
        let ok = unsafe { RegisterRawInputDevices(devices.as_ptr(), count, header_size) };
        if ok == 0 {
            return Err(AegisError::process_failed(format!(
                "RegisterRawInputDevices failed: {}",
                std::io::Error::last_os_error()
            )));
        }
        Ok(())
    }

    /// Reads and decodes a `WM_INPUT` `LPARAM` handle via `GetRawInputData`.
    pub fn decode_wm_input(raw_handle: HRAWINPUT) -> Result<Option<RawInputEvent>> {
        let header_size = u32::try_from(size_of::<RAWINPUTHEADER>())
            .map_err(|_| AegisError::process_failed("RAWINPUTHEADER size overflow"))?;
        let mut required_size: u32 = 0;

        // SAFETY: Querying required byte size passes null output buffer as specified by Win32 docs.
        let probe = unsafe {
            GetRawInputData(
                raw_handle,
                RID_INPUT,
                std::ptr::null_mut(),
                &mut required_size,
                header_size,
            )
        };
        if probe == u32::MAX || required_size == 0 {
            return Err(AegisError::process_failed(
                "GetRawInputData failed while querying buffer size.",
            ));
        }

        let mut buffer = vec![0u64; (usize::try_from(required_size).unwrap_or(0)).div_ceil(8)];
        let mut actual_size = required_size;

        // SAFETY: `buffer` is 8-byte aligned and holds at least `required_size` bytes.
        let copied = unsafe {
            GetRawInputData(
                raw_handle,
                RID_INPUT,
                buffer.as_mut_ptr().cast::<c_void>(),
                &mut actual_size,
                header_size,
            )
        };
        if copied == u32::MAX || copied < header_size {
            return Err(AegisError::process_failed(
                "GetRawInputData failed while copying input packet.",
            ));
        }

        if usize::try_from(copied).unwrap_or(0) < size_of::<RAWINPUTHEADER>() {
            return Ok(None);
        }

        // SAFETY: Buffer is aligned for `RAWINPUT` and verified to hold at least `RAWINPUTHEADER`.
        let raw = unsafe { &*(buffer.as_ptr().cast::<RAWINPUT>()) };
        match raw.header.dwType {
            t if t == RIM_TYPEMOUSE => {
                if usize::try_from(copied).unwrap_or(0)
                    < size_of::<RAWINPUTHEADER>()
                        + size_of::<windows_sys::Win32::UI::Input::RAWMOUSE>()
                {
                    return Ok(None);
                }
                // SAFETY: `dwType == RIM_TYPEMOUSE` and buffer length covers `RAWMOUSE`.
                let mouse = unsafe { raw.data.mouse };
                // SAFETY: Reading button union fields from Win32 `RAWMOUSE` ABI layout.
                let (button_flags, button_data) = unsafe {
                    (
                        mouse.Anonymous.Anonymous.usButtonFlags,
                        mouse.Anonymous.Anonymous.usButtonData,
                    )
                };
                Ok(Some(decode_raw_mouse(
                    mouse.usFlags,
                    button_flags,
                    button_data,
                    mouse.lLastX,
                    mouse.lLastY,
                )))
            }
            t if t == RIM_TYPEKEYBOARD => {
                if usize::try_from(copied).unwrap_or(0)
                    < size_of::<RAWINPUTHEADER>()
                        + size_of::<windows_sys::Win32::UI::Input::RAWKEYBOARD>()
                {
                    return Ok(None);
                }
                // SAFETY: `dwType == RIM_TYPEKEYBOARD` and buffer length covers `RAWKEYBOARD`.
                let kb = unsafe { raw.data.keyboard };
                Ok(Some(decode_raw_keyboard(kb.MakeCode, kb.Flags, kb.VKey)))
            }
            _ => Ok(None),
        }
    }
}
