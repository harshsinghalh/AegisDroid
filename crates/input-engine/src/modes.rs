use serde::{Deserialize, Serialize};
use vmm_core::error::{AegisError, Result};

use crate::touch::{TouchEvent, TouchPhase, clamp_unit};

/// Configuration for MOBA directional skill-shot casting via virtual drag.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillShotConfig {
    pub anchor_x: f32,
    pub anchor_y: f32,
    pub max_radius_norm: f32,
    pub cancel_radius_norm: f32,
    pub cancel_zone_center: Option<(f32, f32)>,
    pub cancel_zone_radius: f32,
    pub slot: u8,
    pub tracking_id: i32,
}

impl Default for SkillShotConfig {
    fn default() -> Self {
        Self {
            anchor_x: 0.74,
            anchor_y: 0.76,
            max_radius_norm: 0.14,
            cancel_radius_norm: 0.025,
            cancel_zone_center: None,
            cancel_zone_radius: 0.04,
            slot: 2,
            tracking_id: 200,
        }
    }
}

/// Active state of a MOBA skill-shot drag controller.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "state")]
pub enum SkillShotState {
    Idle,
    Aiming {
        x_norm: f32,
        y_norm: f32,
        offset_x: f32,
        offset_y: f32,
        left_cancel_ring: bool,
        cancelled: bool,
    },
}

/// Result returned when releasing a skill-shot cast.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillShotRelease {
    pub event: TouchEvent,
    pub cancelled: bool,
}

/// Pure-Rust state machine mapping directional aim vectors into clamped touch drags.
#[derive(Debug, Clone)]
pub struct SkillShotController {
    config: SkillShotConfig,
    state: SkillShotState,
    next_tracking_id: i32,
}

impl SkillShotController {
    pub fn new(config: SkillShotConfig) -> Result<Self> {
        if !config.max_radius_norm.is_finite() || config.max_radius_norm <= 0.0 {
            return Err(AegisError::invalid_input(
                "SkillShot maxRadiusNorm must be finite and positive.",
            ));
        }
        if !config.cancel_radius_norm.is_finite() || config.cancel_radius_norm < 0.0 {
            return Err(AegisError::invalid_input(
                "SkillShot cancelRadiusNorm must be finite and non-negative.",
            ));
        }
        let next_tracking_id = config.tracking_id.max(1);
        Ok(Self {
            config,
            state: SkillShotState::Idle,
            next_tracking_id,
        })
    }

    #[must_use]
    pub fn state(&self) -> &SkillShotState {
        &self.state
    }

    /// Starts holding the skill-shot button at its configured anchor center.
    pub fn begin(&mut self) -> TouchEvent {
        let tid = self.next_tracking_id;
        let x = clamp_unit(self.config.anchor_x);
        let y = clamp_unit(self.config.anchor_y);
        self.state = SkillShotState::Aiming {
            x_norm: x,
            y_norm: y,
            offset_x: 0.0,
            offset_y: 0.0,
            left_cancel_ring: false,
            cancelled: false,
        };
        TouchEvent {
            slot: self.config.slot,
            tracking_id: tid,
            x_norm: x,
            y_norm: y,
            pressure: 1.0,
            phase: TouchPhase::Down,
        }
    }

    /// Updates aim using a direction offset `(dx, dy)` in normalized screen units from anchor.
    pub fn aim_vector(&mut self, dx: f32, dy: f32) -> Option<TouchEvent> {
        let SkillShotState::Aiming {
            left_cancel_ring, ..
        } = self.state.clone()
        else {
            return None;
        };

        let safe_dx = if dx.is_finite() { dx } else { 0.0 };
        let safe_dy = if dy.is_finite() { dy } else { 0.0 };
        let dist = (safe_dx * safe_dx + safe_dy * safe_dy).sqrt();

        let (clamped_dx, clamped_dy, clamped_dist) =
            if dist > self.config.max_radius_norm && dist > 0.0 {
                let scale = self.config.max_radius_norm / dist;
                (
                    safe_dx * scale,
                    safe_dy * scale,
                    self.config.max_radius_norm,
                )
            } else {
                (safe_dx, safe_dy, dist)
            };

        let x_norm = clamp_unit(self.config.anchor_x + clamped_dx);
        let y_norm = clamp_unit(self.config.anchor_y + clamped_dy);

        let now_left_ring = left_cancel_ring || clamped_dist > self.config.cancel_radius_norm;
        let in_center_cancel = now_left_ring && clamped_dist <= self.config.cancel_radius_norm;
        let in_explicit_cancel = self.config.cancel_zone_center.is_some_and(|(cx, cy)| {
            let dcx = x_norm - cx;
            let dcy = y_norm - cy;
            (dcx * dcx + dcy * dcy).sqrt() <= self.config.cancel_zone_radius.max(0.0)
        });
        let cancelled = in_center_cancel || in_explicit_cancel;

        self.state = SkillShotState::Aiming {
            x_norm,
            y_norm,
            offset_x: clamped_dx,
            offset_y: clamped_dy,
            left_cancel_ring: now_left_ring,
            cancelled,
        };

        Some(TouchEvent {
            slot: self.config.slot,
            tracking_id: self.next_tracking_id,
            x_norm,
            y_norm,
            pressure: 1.0,
            phase: TouchPhase::Move,
        })
    }

    /// Releases the skill shot, reporting whether the release landed in a cancel zone.
    pub fn release(&mut self) -> Option<SkillShotRelease> {
        let SkillShotState::Aiming {
            x_norm,
            y_norm,
            cancelled,
            ..
        } = self.state.clone()
        else {
            return None;
        };

        let tid = self.next_tracking_id;
        self.next_tracking_id = if tid == i32::MAX { 1 } else { tid + 1 };
        self.state = SkillShotState::Idle;

        Some(SkillShotRelease {
            event: TouchEvent {
                slot: self.config.slot,
                tracking_id: tid,
                x_norm,
                y_norm,
                pressure: 0.0,
                phase: TouchPhase::Up,
            },
            cancelled,
        })
    }

    /// Forces cancellation of an active skill shot back to idle.
    pub fn cancel(&mut self) -> Option<SkillShotRelease> {
        let mut released = self.release()?;
        released.cancelled = true;
        Some(released)
    }
}

/// Configuration for FPS mouse-lock aim-pan synthesis with sensitivity curve and re-centering.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FpsAimPanConfig {
    pub anchor_x: f32,
    pub anchor_y: f32,
    pub half_span_x: f32,
    pub half_span_y: f32,
    pub sensitivity_x: f32,
    pub sensitivity_y: f32,
    pub curve_exponent: f32,
    pub invert_y: bool,
    pub min_pitch_deg: f32,
    pub max_pitch_deg: f32,
    pub yaw_min_deg: Option<f32>,
    pub yaw_max_deg: Option<f32>,
    pub deg_per_norm: f32,
    pub recenter_margin_norm: f32,
    pub slot: u8,
    pub tracking_id: i32,
}

impl Default for FpsAimPanConfig {
    fn default() -> Self {
        Self {
            anchor_x: 0.62,
            anchor_y: 0.44,
            half_span_x: 0.22,
            half_span_y: 0.20,
            sensitivity_x: 0.0012,
            sensitivity_y: 0.0012,
            curve_exponent: 1.0,
            invert_y: false,
            min_pitch_deg: -85.0,
            max_pitch_deg: 85.0,
            yaw_min_deg: None,
            yaw_max_deg: None,
            deg_per_norm: 180.0,
            recenter_margin_norm: 0.02,
            slot: 3,
            tracking_id: 300,
        }
    }
}

/// Snapshot of FPS camera orientation and touch cursor position.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FpsAimSnapshot {
    pub locked: bool,
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    pub cursor_x_norm: f32,
    pub cursor_y_norm: f32,
    pub recenter_count: u64,
}

/// FPS mouse-lock and aim-pan state machine with automatic edge re-centering.
#[derive(Debug, Clone)]
pub struct FpsAimPanController {
    config: FpsAimPanConfig,
    locked: bool,
    yaw_deg: f32,
    pitch_deg: f32,
    cursor_x: f32,
    cursor_y: f32,
    tracking_id: i32,
    recenter_count: u64,
}

impl FpsAimPanController {
    pub fn new(config: FpsAimPanConfig) -> Result<Self> {
        if config.min_pitch_deg > config.max_pitch_deg {
            return Err(AegisError::invalid_input(
                "FPS minPitchDeg must be <= maxPitchDeg.",
            ));
        }
        if config.half_span_x <= 0.0 || config.half_span_y <= 0.0 {
            return Err(AegisError::invalid_input(
                "FPS aim-pan half spans must be positive.",
            ));
        }
        if !config.curve_exponent.is_finite() || config.curve_exponent <= 0.0 {
            return Err(AegisError::invalid_input(
                "FPS curveExponent must be finite and positive.",
            ));
        }
        let anchor_x = clamp_unit(config.anchor_x);
        let anchor_y = clamp_unit(config.anchor_y);
        let tracking_id = config.tracking_id.max(1);
        Ok(Self {
            config,
            locked: false,
            yaw_deg: 0.0,
            pitch_deg: 0.0,
            cursor_x: anchor_x,
            cursor_y: anchor_y,
            tracking_id,
            recenter_count: 0,
        })
    }

    #[must_use]
    pub fn snapshot(&self) -> FpsAimSnapshot {
        FpsAimSnapshot {
            locked: self.locked,
            yaw_deg: self.yaw_deg,
            pitch_deg: self.pitch_deg,
            cursor_x_norm: self.cursor_x,
            cursor_y_norm: self.cursor_y,
            recenter_count: self.recenter_count,
        }
    }

    /// Toggles mouse-lock on/off, returning the touch events needed to engage or lift contact.
    pub fn toggle_lock(&mut self) -> (bool, Vec<TouchEvent>) {
        let target = !self.locked;
        let events = self.set_locked(target);
        (target, events)
    }

    /// Explicitly engages or releases mouse-lock.
    pub fn set_locked(&mut self, locked: bool) -> Vec<TouchEvent> {
        if self.locked == locked {
            return Vec::new();
        }
        self.locked = locked;
        if locked {
            self.cursor_x = clamp_unit(self.config.anchor_x);
            self.cursor_y = clamp_unit(self.config.anchor_y);
            vec![TouchEvent {
                slot: self.config.slot,
                tracking_id: self.tracking_id,
                x_norm: self.cursor_x,
                y_norm: self.cursor_y,
                pressure: 1.0,
                phase: TouchPhase::Down,
            }]
        } else {
            let tid = self.bump_tracking_id();
            vec![TouchEvent {
                slot: self.config.slot,
                tracking_id: tid,
                x_norm: self.cursor_x,
                y_norm: self.cursor_y,
                pressure: 0.0,
                phase: TouchPhase::Up,
            }]
        }
    }

    /// Applies raw pointer delta `(dx, dy)` while mouse-locked.
    pub fn apply_delta(&mut self, dx: f32, dy: f32) -> Vec<TouchEvent> {
        if !self.locked {
            return Vec::new();
        }

        let norm_dx =
            apply_sensitivity_curve(dx, self.config.sensitivity_x, self.config.curve_exponent);
        let raw_y = if self.config.invert_y { -dy } else { dy };
        let norm_dy =
            apply_sensitivity_curve(raw_y, self.config.sensitivity_y, self.config.curve_exponent);

        if norm_dx == 0.0 && norm_dy == 0.0 {
            return Vec::new();
        }

        let prev_yaw = self.yaw_deg;
        let prev_pitch = self.pitch_deg;

        let desired_yaw = prev_yaw + norm_dx * self.config.deg_per_norm;
        self.yaw_deg = match (self.config.yaw_min_deg, self.config.yaw_max_deg) {
            (Some(min_y), Some(max_y)) => desired_yaw.clamp(min_y, max_y),
            _ => desired_yaw.rem_euclid(360.0),
        };
        let effective_dx =
            if let (Some(_), Some(_)) = (self.config.yaw_min_deg, self.config.yaw_max_deg) {
                (self.yaw_deg - prev_yaw) / self.config.deg_per_norm.max(1e-5)
            } else {
                norm_dx
            };

        let desired_pitch = prev_pitch + norm_dy * self.config.deg_per_norm;
        self.pitch_deg = desired_pitch.clamp(self.config.min_pitch_deg, self.config.max_pitch_deg);
        let effective_dy = (self.pitch_deg - prev_pitch) / self.config.deg_per_norm.max(1e-5);

        if effective_dx == 0.0 && effective_dy == 0.0 {
            return Vec::new();
        }

        let min_x = clamp_unit(self.config.anchor_x - self.config.half_span_x)
            + self.config.recenter_margin_norm;
        let max_x = clamp_unit(self.config.anchor_x + self.config.half_span_x)
            - self.config.recenter_margin_norm;
        let min_y = clamp_unit(self.config.anchor_y - self.config.half_span_y)
            + self.config.recenter_margin_norm;
        let max_y = clamp_unit(self.config.anchor_y + self.config.half_span_y)
            - self.config.recenter_margin_norm;

        let target_x = self.cursor_x + effective_dx;
        let target_y = self.cursor_y + effective_dy;

        let needs_recenter =
            target_x <= min_x || target_x >= max_x || target_y <= min_y || target_y >= max_y;
        if needs_recenter {
            let old_tid = self.bump_tracking_id();
            let up = TouchEvent {
                slot: self.config.slot,
                tracking_id: old_tid,
                x_norm: self.cursor_x,
                y_norm: self.cursor_y,
                pressure: 0.0,
                phase: TouchPhase::Up,
            };
            let anchor_x = clamp_unit(self.config.anchor_x);
            let anchor_y = clamp_unit(self.config.anchor_y);
            let down = TouchEvent {
                slot: self.config.slot,
                tracking_id: self.tracking_id,
                x_norm: anchor_x,
                y_norm: anchor_y,
                pressure: 1.0,
                phase: TouchPhase::Down,
            };
            let clamped_dx = effective_dx.clamp(-self.config.half_span_x, self.config.half_span_x);
            let clamped_dy = effective_dy.clamp(-self.config.half_span_y, self.config.half_span_y);
            self.cursor_x = clamp_unit(anchor_x + clamped_dx);
            self.cursor_y = clamp_unit(anchor_y + clamped_dy);
            self.recenter_count = self.recenter_count.saturating_add(1);
            let mv = TouchEvent {
                slot: self.config.slot,
                tracking_id: self.tracking_id,
                x_norm: self.cursor_x,
                y_norm: self.cursor_y,
                pressure: 1.0,
                phase: TouchPhase::Move,
            };
            vec![up, down, mv]
        } else {
            self.cursor_x = clamp_unit(target_x);
            self.cursor_y = clamp_unit(target_y);
            vec![TouchEvent {
                slot: self.config.slot,
                tracking_id: self.tracking_id,
                x_norm: self.cursor_x,
                y_norm: self.cursor_y,
                pressure: 1.0,
                phase: TouchPhase::Move,
            }]
        }
    }

    fn bump_tracking_id(&mut self) -> i32 {
        let old = self.tracking_id;
        self.tracking_id = if old == i32::MAX { 1 } else { old + 1 };
        old
    }
}

/// Applies a symmetric power-law sensitivity curve while preserving sign.
#[must_use]
pub fn apply_sensitivity_curve(delta: f32, sensitivity: f32, exponent: f32) -> f32 {
    if !delta.is_finite() || !sensitivity.is_finite() || !exponent.is_finite() || delta == 0.0 {
        return 0.0;
    }
    let mag = delta.abs().powf(exponent.max(0.01)) * sensitivity;
    mag.copysign(delta)
}

/// Configuration for camera orbit dragging.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrbitConfig {
    pub sensitivity_x: f32,
    pub sensitivity_y: f32,
    pub min_pitch_deg: f32,
    pub max_pitch_deg: f32,
    pub deg_per_norm: f32,
    pub slot: u8,
    pub tracking_id: i32,
}

impl Default for OrbitConfig {
    fn default() -> Self {
        Self {
            sensitivity_x: 0.001,
            sensitivity_y: 0.001,
            min_pitch_deg: -80.0,
            max_pitch_deg: 80.0,
            deg_per_norm: 180.0,
            slot: 4,
            tracking_id: 400,
        }
    }
}

/// Camera orbit touch-drag state machine.
#[derive(Debug, Clone)]
pub struct OrbitController {
    config: OrbitConfig,
    dragging: bool,
    cursor_x: f32,
    cursor_y: f32,
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    tracking_id: i32,
}

impl OrbitController {
    #[must_use]
    pub fn new(config: OrbitConfig) -> Self {
        let tid = config.tracking_id.max(1);
        Self {
            config,
            dragging: false,
            cursor_x: 0.5,
            cursor_y: 0.5,
            yaw_deg: 0.0,
            pitch_deg: 0.0,
            tracking_id: tid,
        }
    }

    #[must_use]
    pub fn is_dragging(&self) -> bool {
        self.dragging
    }

    pub fn start_drag(&mut self, x_norm: f32, y_norm: f32) -> TouchEvent {
        self.dragging = true;
        self.cursor_x = clamp_unit(x_norm);
        self.cursor_y = clamp_unit(y_norm);
        TouchEvent {
            slot: self.config.slot,
            tracking_id: self.tracking_id,
            x_norm: self.cursor_x,
            y_norm: self.cursor_y,
            pressure: 1.0,
            phase: TouchPhase::Down,
        }
    }

    pub fn drag_delta(&mut self, dx: f32, dy: f32) -> Option<TouchEvent> {
        if !self.dragging {
            return None;
        }
        let ndx = apply_sensitivity_curve(dx, self.config.sensitivity_x, 1.0);
        let ndy = apply_sensitivity_curve(dy, self.config.sensitivity_y, 1.0);
        self.yaw_deg = (self.yaw_deg + ndx * self.config.deg_per_norm).rem_euclid(360.0);
        self.pitch_deg = (self.pitch_deg + ndy * self.config.deg_per_norm)
            .clamp(self.config.min_pitch_deg, self.config.max_pitch_deg);
        self.cursor_x = clamp_unit(self.cursor_x + ndx);
        self.cursor_y = clamp_unit(self.cursor_y + ndy);
        Some(TouchEvent {
            slot: self.config.slot,
            tracking_id: self.tracking_id,
            x_norm: self.cursor_x,
            y_norm: self.cursor_y,
            pressure: 1.0,
            phase: TouchPhase::Move,
        })
    }

    pub fn end_drag(&mut self) -> Option<TouchEvent> {
        if !self.dragging {
            return None;
        }
        self.dragging = false;
        let tid = self.tracking_id;
        self.tracking_id = if tid == i32::MAX { 1 } else { tid + 1 };
        Some(TouchEvent {
            slot: self.config.slot,
            tracking_id: tid,
            x_norm: self.cursor_x,
            y_norm: self.cursor_y,
            pressure: 0.0,
            phase: TouchPhase::Up,
        })
    }
}
