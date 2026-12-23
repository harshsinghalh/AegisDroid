//! Input engine for `AegisDroid`: raw Win32 `WM_INPUT` decoding and normalization,
//! multi-touch (`ABS_MT_*`) Protocol B synthesis, MOBA skill-shot and FPS mouse-lock
//! aim-pan/orbit state machines, smart HUD keymapping, deterministic macro compilation
//! and execution, and XInput/HID controller normalization.

pub mod controller;
pub mod keymap;
pub mod macros;
pub mod modes;
pub mod raw_input;
pub mod touch;

pub use controller::{
    ControllerAction, ControllerButton, ControllerButtonBinding, ControllerConfig,
    ControllerNormalizer, ControllerPoller, ControllerState, NormalizedControllerState,
    normalize_radial_stick, normalize_trigger, xinput_bits,
};
pub use keymap::{
    AspectRatio, AspectRemapMode, KeyBinding, KeyBindingKind, KeybindConflict, KeymapProfile,
    remap_point_aspect,
};
pub use macros::{
    AbortToken, CompiledMacro, CompiledOp, MacroCompiler, MacroLimits, MacroProgram, MacroProgress,
    MacroRunState, MacroRunner, MacroSink, MacroStep, MacroStepper, NodeQuery,
};
pub use modes::{
    FpsAimPanConfig, FpsAimPanController, FpsAimSnapshot, OrbitConfig, OrbitController,
    SkillShotConfig, SkillShotController, SkillShotRelease, SkillShotState,
    apply_sensitivity_curve,
};
pub use raw_input::{
    MouseButtonKind, NormalizedInputEvent, RawInputEvent, RawInputNormalizer, RawMouseButtons,
    decode_raw_keyboard, decode_raw_mouse, decode_raw_mouse_buttons, scan_code_to_label,
    win_raw_flags,
};
pub use touch::{
    DisplayExtent, EvdevEvent, MultiTouchSynthesizer, TouchEvent, TouchPhase, clamp_unit, evdev,
    scale_pressure, synthesize_touch_event,
};
