use serde::{Deserialize, Serialize};
use vmm_core::error::{AegisError, Result};

/// Canonical Linux `evdev` numeric constants for multi-touch Protocol B synthesis.
pub mod evdev {
    pub const EV_SYN: u16 = 0x00;
    pub const EV_KEY: u16 = 0x01;
    pub const EV_ABS: u16 = 0x03;

    pub const SYN_REPORT: u16 = 0x00;
    pub const BTN_TOUCH: u16 = 0x14a;

    pub const ABS_MT_SLOT: u16 = 0x2f;
    pub const ABS_MT_TOUCH_MAJOR: u16 = 0x30;
    pub const ABS_MT_POSITION_X: u16 = 0x35;
    pub const ABS_MT_POSITION_Y: u16 = 0x36;
    pub const ABS_MT_TRACKING_ID: u16 = 0x39;
    pub const ABS_MT_PRESSURE: u16 = 0x3a;

    pub const MAX_TOUCH_SLOTS: usize = 10;
    pub const MAX_PRESSURE: i32 = 255;
    pub const RELEASE_TRACKING_ID: i32 = -1;
}

/// Lifecycle phase of a single virtual touch contact.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TouchPhase {
    Down,
    Move,
    Up,
}

/// Normalized virtual touch contact event matching IPC payloads.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TouchEvent {
    pub slot: u8,
    pub tracking_id: i32,
    pub x_norm: f32,
    pub y_norm: f32,
    pub pressure: f32,
    pub phase: TouchPhase,
}

/// Linux `input_event` triplet (type, code, value) forwarded to `virtio-input`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EvdevEvent {
    pub event_type: u16,
    pub code: u16,
    pub value: i32,
}

impl EvdevEvent {
    #[must_use]
    pub const fn new(event_type: u16, code: u16, value: i32) -> Self {
        Self {
            event_type,
            code,
            value,
        }
    }

    #[must_use]
    pub const fn abs(code: u16, value: i32) -> Self {
        Self::new(evdev::EV_ABS, code, value)
    }

    #[must_use]
    pub const fn key(code: u16, value: i32) -> Self {
        Self::new(evdev::EV_KEY, code, value)
    }

    #[must_use]
    pub const fn syn_report() -> Self {
        Self::new(evdev::EV_SYN, evdev::SYN_REPORT, 0)
    }
}

/// Guest display dimensions used to scale normalized `[0.0..=1.0]` coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DisplayExtent {
    pub width: u32,
    pub height: u32,
}

impl DisplayExtent {
    /// Creates a validated display extent requiring non-zero width and height.
    pub fn new(width: u32, height: u32) -> Result<Self> {
        if width == 0 || height == 0 {
            return Err(AegisError::invalid_input(
                "Display extent width and height must be non-zero.",
            ));
        }
        Ok(Self { width, height })
    }

    /// Maps a normalized `[0.0..=1.0]` X coordinate into `[0..=width - 1]`.
    #[must_use]
    pub fn scale_x(self, x_norm: f32) -> i32 {
        scale_unit(x_norm, self.width.saturating_sub(1))
    }

    /// Maps a normalized `[0.0..=1.0]` Y coordinate into `[0..=height - 1]`.
    #[must_use]
    pub fn scale_y(self, y_norm: f32) -> i32 {
        scale_unit(y_norm, self.height.saturating_sub(1))
    }
}

/// Clamps any float to `[0.0..=1.0]`, replacing non-finite values with `0.0`.
#[must_use]
pub fn clamp_unit(value: f32) -> f32 {
    if !value.is_finite() {
        return 0.0;
    }
    value.clamp(0.0, 1.0)
}

fn scale_unit(value: f32, max_coord: u32) -> i32 {
    let clamped = clamp_unit(value);
    let max_i32 = i32::try_from(max_coord).unwrap_or(i32::MAX);
    let scaled = (f64::from(clamped) * f64::from(max_i32)).round();
    scaled.clamp(0.0, f64::from(max_i32)) as i32
}

/// Scales normalized pressure `[0.0..=1.0]` into `[0..=MAX_PRESSURE]`.
#[must_use]
pub fn scale_pressure(pressure: f32) -> i32 {
    let clamped = clamp_unit(pressure);
    (f64::from(clamped) * f64::from(evdev::MAX_PRESSURE))
        .round()
        .clamp(0.0, f64::from(evdev::MAX_PRESSURE)) as i32
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ActiveSlot {
    owner_id: Option<u64>,
    tracking_id: i32,
}

/// Stateful Linux multi-touch Protocol B synthesizer managing 10 concurrent slots.
#[derive(Debug, Clone)]
pub struct MultiTouchSynthesizer {
    slots: [Option<ActiveSlot>; evdev::MAX_TOUCH_SLOTS],
    next_tracking_id: i32,
    emit_btn_touch: bool,
}

impl Default for MultiTouchSynthesizer {
    fn default() -> Self {
        Self::new()
    }
}

impl MultiTouchSynthesizer {
    /// Creates an empty synthesizer with 10 recyclable slots.
    #[must_use]
    pub fn new() -> Self {
        Self {
            slots: [None; evdev::MAX_TOUCH_SLOTS],
            next_tracking_id: 1,
            emit_btn_touch: false,
        }
    }

    /// Configures whether `EV_KEY / BTN_TOUCH` transitions are emitted on first down / last up.
    #[must_use]
    pub fn with_btn_touch(mut self, enabled: bool) -> Self {
        self.emit_btn_touch = enabled;
        self
    }

    /// Number of currently active touch slots.
    #[must_use]
    pub fn active_count(&self) -> usize {
        self.slots.iter().filter(|s| s.is_some()).count()
    }

    /// Returns the slot currently owned by `owner_id`, if any.
    #[must_use]
    pub fn slot_for_owner(&self, owner_id: u64) -> Option<u8> {
        self.slots
            .iter()
            .position(|entry| entry.and_then(|s| s.owner_id) == Some(owner_id))
            .and_then(|idx| u8::try_from(idx).ok())
    }

    /// Allocates the lowest available slot for `owner_id` and returns `(slot, tracking_id)`.
    pub fn allocate_slot(&mut self, owner_id: u64) -> Result<(u8, i32)> {
        if let Some(existing) = self.slot_for_owner(owner_id)
            && let Some(active) = self.slots[usize::from(existing)]
        {
            return Ok((existing, active.tracking_id));
        }
        let free_idx = self.slots.iter().position(Option::is_none).ok_or_else(|| {
            AegisError::invalid_input(format!(
                "All {} multi-touch slots are occupied.",
                evdev::MAX_TOUCH_SLOTS
            ))
        })?;
        let tracking_id = self.take_tracking_id();
        self.slots[free_idx] = Some(ActiveSlot {
            owner_id: Some(owner_id),
            tracking_id,
        });
        let slot = u8::try_from(free_idx)
            .map_err(|_| AegisError::invalid_input("Slot index overflow beyond u8 range."))?;
        Ok((slot, tracking_id))
    }

    /// Consumes and advances the monotonic non-negative tracking ID counter.
    pub fn take_tracking_id(&mut self) -> i32 {
        let id = self.next_tracking_id;
        self.next_tracking_id = if id == i32::MAX { 1 } else { id + 1 };
        id
    }

    /// Processes a [`TouchEvent`] with slot state tracking and emits `evdev` events.
    pub fn process(
        &mut self,
        event: &TouchEvent,
        display: DisplayExtent,
    ) -> Result<Vec<EvdevEvent>> {
        let slot_idx = validate_slot(event.slot)?;
        if display.width == 0 || display.height == 0 {
            return Err(AegisError::invalid_input(
                "Display extent width and height must be non-zero.",
            ));
        }

        let prev_active = self.active_count();
        let mut out = Vec::with_capacity(8);

        match event.phase {
            TouchPhase::Down => {
                let tracking_id = if event.tracking_id >= 0 {
                    event.tracking_id
                } else {
                    self.take_tracking_id()
                };
                self.slots[slot_idx] = Some(ActiveSlot {
                    owner_id: None,
                    tracking_id,
                });
                out.push(EvdevEvent::abs(evdev::ABS_MT_SLOT, i32::from(event.slot)));
                out.push(EvdevEvent::abs(evdev::ABS_MT_TRACKING_ID, tracking_id));
                out.push(EvdevEvent::abs(
                    evdev::ABS_MT_POSITION_X,
                    display.scale_x(event.x_norm),
                ));
                out.push(EvdevEvent::abs(
                    evdev::ABS_MT_POSITION_Y,
                    display.scale_y(event.y_norm),
                ));
                out.push(EvdevEvent::abs(
                    evdev::ABS_MT_PRESSURE,
                    scale_pressure(event.pressure),
                ));
                if self.emit_btn_touch && prev_active == 0 {
                    out.push(EvdevEvent::key(evdev::BTN_TOUCH, 1));
                }
                out.push(EvdevEvent::syn_report());
            }
            TouchPhase::Move => {
                if self.slots[slot_idx].is_none() {
                    return Err(AegisError::invalid_input(format!(
                        "Cannot emit Move for inactive touch slot {}.",
                        event.slot
                    )));
                }
                out.push(EvdevEvent::abs(evdev::ABS_MT_SLOT, i32::from(event.slot)));
                out.push(EvdevEvent::abs(
                    evdev::ABS_MT_POSITION_X,
                    display.scale_x(event.x_norm),
                ));
                out.push(EvdevEvent::abs(
                    evdev::ABS_MT_POSITION_Y,
                    display.scale_y(event.y_norm),
                ));
                out.push(EvdevEvent::abs(
                    evdev::ABS_MT_PRESSURE,
                    scale_pressure(event.pressure),
                ));
                out.push(EvdevEvent::syn_report());
            }
            TouchPhase::Up => {
                self.slots[slot_idx] = None;
                out.push(EvdevEvent::abs(evdev::ABS_MT_SLOT, i32::from(event.slot)));
                out.push(EvdevEvent::abs(
                    evdev::ABS_MT_TRACKING_ID,
                    evdev::RELEASE_TRACKING_ID,
                ));
                if self.emit_btn_touch && prev_active > 0 && self.active_count() == 0 {
                    out.push(EvdevEvent::key(evdev::BTN_TOUCH, 0));
                }
                out.push(EvdevEvent::syn_report());
            }
        }

        Ok(out)
    }

    /// Synthesizes a release sequence for every currently active slot.
    #[must_use]
    pub fn release_all(&mut self) -> Vec<EvdevEvent> {
        let mut out = Vec::new();
        let mut released_any = false;
        for (idx, slot) in self.slots.iter_mut().enumerate() {
            if slot.take().is_some() {
                released_any = true;
                out.push(EvdevEvent::abs(evdev::ABS_MT_SLOT, idx as i32));
                out.push(EvdevEvent::abs(
                    evdev::ABS_MT_TRACKING_ID,
                    evdev::RELEASE_TRACKING_ID,
                ));
            }
        }
        if released_any {
            if self.emit_btn_touch {
                out.push(EvdevEvent::key(evdev::BTN_TOUCH, 0));
            }
            out.push(EvdevEvent::syn_report());
        }
        out
    }

    /// Releases a single slot explicitly (used when recycling after owner disconnect).
    pub fn release_owner(&mut self, owner_id: u64) -> Option<Vec<EvdevEvent>> {
        let slot = self.slot_for_owner(owner_id)?;
        let prev_active = self.active_count();
        self.slots[usize::from(slot)] = None;
        let mut out = vec![
            EvdevEvent::abs(evdev::ABS_MT_SLOT, i32::from(slot)),
            EvdevEvent::abs(evdev::ABS_MT_TRACKING_ID, evdev::RELEASE_TRACKING_ID),
        ];
        if self.emit_btn_touch && prev_active > 0 && self.active_count() == 0 {
            out.push(EvdevEvent::key(evdev::BTN_TOUCH, 0));
        }
        out.push(EvdevEvent::syn_report());
        Some(out)
    }
}

/// Stateless conversion of a single [`TouchEvent`] to Protocol B `evdev` events.
pub fn synthesize_touch_event(
    event: &TouchEvent,
    display: DisplayExtent,
) -> Result<Vec<EvdevEvent>> {
    validate_slot(event.slot)?;
    if display.width == 0 || display.height == 0 {
        return Err(AegisError::invalid_input(
            "Display extent width and height must be non-zero.",
        ));
    }

    let mut out = Vec::with_capacity(6);
    out.push(EvdevEvent::abs(evdev::ABS_MT_SLOT, i32::from(event.slot)));

    match event.phase {
        TouchPhase::Down => {
            if event.tracking_id < 0 {
                return Err(AegisError::invalid_input(
                    "Down TouchEvent must use a non-negative trackingId.",
                ));
            }
            out.push(EvdevEvent::abs(
                evdev::ABS_MT_TRACKING_ID,
                event.tracking_id,
            ));
            out.push(EvdevEvent::abs(
                evdev::ABS_MT_POSITION_X,
                display.scale_x(event.x_norm),
            ));
            out.push(EvdevEvent::abs(
                evdev::ABS_MT_POSITION_Y,
                display.scale_y(event.y_norm),
            ));
            out.push(EvdevEvent::abs(
                evdev::ABS_MT_PRESSURE,
                scale_pressure(event.pressure),
            ));
        }
        TouchPhase::Move => {
            out.push(EvdevEvent::abs(
                evdev::ABS_MT_POSITION_X,
                display.scale_x(event.x_norm),
            ));
            out.push(EvdevEvent::abs(
                evdev::ABS_MT_POSITION_Y,
                display.scale_y(event.y_norm),
            ));
            out.push(EvdevEvent::abs(
                evdev::ABS_MT_PRESSURE,
                scale_pressure(event.pressure),
            ));
        }
        TouchPhase::Up => {
            out.push(EvdevEvent::abs(
                evdev::ABS_MT_TRACKING_ID,
                evdev::RELEASE_TRACKING_ID,
            ));
        }
    }

    out.push(EvdevEvent::syn_report());
    Ok(out)
}

fn validate_slot(slot: u8) -> Result<usize> {
    let idx = usize::from(slot);
    if idx >= evdev::MAX_TOUCH_SLOTS {
        return Err(AegisError::invalid_input(format!(
            "Touch slot {slot} exceeds maximum of {} slots (0..={}).",
            evdev::MAX_TOUCH_SLOTS,
            evdev::MAX_TOUCH_SLOTS - 1
        )));
    }
    Ok(idx)
}
