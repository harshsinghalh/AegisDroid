use serde::{Deserialize, Serialize};
use vmm_core::error::Result;

/// XInput gamepad button bitmask constants (`Xinput.h`).
pub mod xinput_bits {
    pub const DPAD_UP: u16 = 0x0001;
    pub const DPAD_DOWN: u16 = 0x0002;
    pub const DPAD_LEFT: u16 = 0x0004;
    pub const DPAD_RIGHT: u16 = 0x0008;
    pub const START: u16 = 0x0010;
    pub const BACK: u16 = 0x0020;
    pub const LEFT_THUMB: u16 = 0x0040;
    pub const RIGHT_THUMB: u16 = 0x0080;
    pub const LEFT_SHOULDER: u16 = 0x0100;
    pub const RIGHT_SHOULDER: u16 = 0x0200;
    pub const A: u16 = 0x1000;
    pub const B: u16 = 0x2000;
    pub const X: u16 = 0x4000;
    pub const Y: u16 = 0x8000;
}

/// Logical gamepad button identifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ControllerButton {
    DpadUp,
    DpadDown,
    DpadLeft,
    DpadRight,
    Start,
    Back,
    LeftThumb,
    RightThumb,
    LeftShoulder,
    RightShoulder,
    A,
    B,
    X,
    Y,
}

const BUTTON_TABLE: [(u16, ControllerButton); 14] = [
    (xinput_bits::DPAD_UP, ControllerButton::DpadUp),
    (xinput_bits::DPAD_DOWN, ControllerButton::DpadDown),
    (xinput_bits::DPAD_LEFT, ControllerButton::DpadLeft),
    (xinput_bits::DPAD_RIGHT, ControllerButton::DpadRight),
    (xinput_bits::START, ControllerButton::Start),
    (xinput_bits::BACK, ControllerButton::Back),
    (xinput_bits::LEFT_THUMB, ControllerButton::LeftThumb),
    (xinput_bits::RIGHT_THUMB, ControllerButton::RightThumb),
    (xinput_bits::LEFT_SHOULDER, ControllerButton::LeftShoulder),
    (xinput_bits::RIGHT_SHOULDER, ControllerButton::RightShoulder),
    (xinput_bits::A, ControllerButton::A),
    (xinput_bits::B, ControllerButton::B),
    (xinput_bits::X, ControllerButton::X),
    (xinput_bits::Y, ControllerButton::Y),
];

/// Raw XInput / HID controller snapshot.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ControllerState {
    pub left_stick_x: i16,
    pub left_stick_y: i16,
    pub right_stick_x: i16,
    pub right_stick_y: i16,
    pub left_trigger: u8,
    pub right_trigger: u8,
    pub buttons: u16,
}

/// Output action triggered by a mapped controller button.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum ControllerAction {
    Key { key_label: String },
    Touch { x_norm: f32, y_norm: f32 },
}

/// Button-to-key or button-to-touch binding entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ControllerButtonBinding {
    pub button: ControllerButton,
    pub action: ControllerAction,
}

/// Deadzone and trigger configuration for [`ControllerNormalizer`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ControllerConfig {
    pub left_deadzone: f32,
    pub right_deadzone: f32,
    pub trigger_threshold: f32,
    #[serde(default)]
    pub button_bindings: Vec<ControllerButtonBinding>,
}

impl Default for ControllerConfig {
    fn default() -> Self {
        Self {
            left_deadzone: 0.24,
            right_deadzone: 0.26,
            trigger_threshold: 0.12,
            button_bindings: Vec::new(),
        }
    }
}

/// Normalized controller snapshot with radial deadzone rescaling applied.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NormalizedControllerState {
    pub left_stick: (f32, f32),
    pub right_stick: (f32, f32),
    pub left_trigger: f32,
    pub right_trigger: f32,
    pub left_trigger_pressed: bool,
    pub right_trigger_pressed: bool,
    pub pressed_buttons: Vec<ControllerButton>,
    pub mapped_actions: Vec<ControllerAction>,
}

/// Applies radial deadzone filtering and smooth `[deadzone..=1.0] -> [0.0..=1.0]` rescaling.
#[must_use]
pub fn normalize_radial_stick(raw_x: i16, raw_y: i16, deadzone: f32) -> (f32, f32) {
    let x = if raw_x < 0 {
        f32::from(raw_x) / 32_768.0
    } else {
        f32::from(raw_x) / 32_767.0
    };
    let y = if raw_y < 0 {
        f32::from(raw_y) / 32_768.0
    } else {
        f32::from(raw_y) / 32_767.0
    };

    let dz = if deadzone.is_finite() {
        deadzone.clamp(0.0, 0.999)
    } else {
        0.0
    };

    let mag = (x * x + y * y).sqrt();
    if mag <= dz || mag == 0.0 {
        return (0.0, 0.0);
    }

    let clamped_mag = mag.min(1.0);
    let scaled_mag = ((clamped_mag - dz) / (1.0 - dz)).clamp(0.0, 1.0);
    let scale = scaled_mag / mag;
    (x * scale, y * scale)
}

/// Normalizes an analog `[0..=255]` trigger into `[0.0..=1.0]` with threshold activation.
#[must_use]
pub fn normalize_trigger(raw: u8, threshold: f32) -> (f32, bool) {
    let th = if threshold.is_finite() {
        threshold.clamp(0.0, 0.999)
    } else {
        0.0
    };
    let value = f32::from(raw) / 255.0;
    if value <= th {
        (0.0, false)
    } else {
        let scaled = ((value - th) / (1.0 - th)).clamp(0.0, 1.0);
        (scaled, true)
    }
}

/// Stateless normalizer converting raw [`ControllerState`] into [`NormalizedControllerState`].
#[derive(Debug, Clone)]
pub struct ControllerNormalizer {
    config: ControllerConfig,
}

impl Default for ControllerNormalizer {
    fn default() -> Self {
        Self::new(ControllerConfig::default())
    }
}

impl ControllerNormalizer {
    #[must_use]
    pub fn new(config: ControllerConfig) -> Self {
        Self { config }
    }

    #[must_use]
    pub fn normalize(&self, state: &ControllerState) -> NormalizedControllerState {
        let left_stick = normalize_radial_stick(
            state.left_stick_x,
            state.left_stick_y,
            self.config.left_deadzone,
        );
        let right_stick = normalize_radial_stick(
            state.right_stick_x,
            state.right_stick_y,
            self.config.right_deadzone,
        );
        let (left_trigger, left_trigger_pressed) =
            normalize_trigger(state.left_trigger, self.config.trigger_threshold);
        let (right_trigger, right_trigger_pressed) =
            normalize_trigger(state.right_trigger, self.config.trigger_threshold);

        let pressed_buttons: Vec<ControllerButton> = BUTTON_TABLE
            .iter()
            .filter_map(|(bit, btn)| ((state.buttons & bit) != 0).then_some(*btn))
            .collect();

        let mapped_actions = self
            .config
            .button_bindings
            .iter()
            .filter(|b| pressed_buttons.contains(&b.button))
            .map(|b| b.action.clone())
            .collect();

        NormalizedControllerState {
            left_stick,
            right_stick,
            left_trigger,
            right_trigger,
            left_trigger_pressed,
            right_trigger_pressed,
            pressed_buttons,
            mapped_actions,
        }
    }
}

/// Platform polling abstraction for XInput or HID controllers.
pub trait ControllerPoller: Send {
    /// Polls controller slot `index` (`0..=3`), returning `Ok(None)` when disconnected.
    fn poll(&mut self, index: u32) -> Result<Option<ControllerState>>;
}

/// Real Windows XInput adapter compiled only on Windows targets.
#[cfg(windows)]
pub mod xinput {
    use vmm_core::error::{AegisError, Result};
    use windows_sys::Win32::Foundation::ERROR_DEVICE_NOT_CONNECTED;
    use windows_sys::Win32::UI::Input::XboxController::{XINPUT_STATE, XInputGetState};

    use super::{ControllerPoller, ControllerState};

    /// Polls connected Xbox-compatible controllers through `XInputGetState`.
    #[derive(Debug, Default)]
    pub struct XInputPoller;

    impl XInputPoller {
        #[must_use]
        pub const fn new() -> Self {
            Self
        }
    }

    impl ControllerPoller for XInputPoller {
        fn poll(&mut self, index: u32) -> Result<Option<ControllerState>> {
            if index > 3 {
                return Err(AegisError::invalid_input(format!(
                    "XInput user index {index} must be in 0..=3."
                )));
            }
            // SAFETY: `XINPUT_STATE` is a plain-old-data C struct of integers.
            let mut state: XINPUT_STATE = unsafe { std::mem::zeroed() };
            // SAFETY: `state` is initialized and valid for the duration of the FFI call.
            let code = unsafe { XInputGetState(index, &mut state) };
            if code == ERROR_DEVICE_NOT_CONNECTED {
                return Ok(None);
            }
            if code != 0 {
                return Err(AegisError::process_failed(format!(
                    "XInputGetState({index}) failed with Win32 error {code}."
                )));
            }
            let pad = state.Gamepad;
            Ok(Some(ControllerState {
                left_stick_x: pad.sThumbLX,
                left_stick_y: pad.sThumbLY,
                right_stick_x: pad.sThumbRX,
                right_stick_y: pad.sThumbRY,
                left_trigger: pad.bLeftTrigger,
                right_trigger: pad.bRightTrigger,
                buttons: pad.wButtons,
            }))
        }
    }
}
