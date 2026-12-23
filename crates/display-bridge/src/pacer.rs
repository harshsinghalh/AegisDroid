use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use crate::types::{GraphicsMode, RefreshRate};

/// Default number of rolling frame samples kept by [`FramePacer`].
pub const DEFAULT_WINDOW_CAPACITY: usize = 240;

/// Maximum sparkline points serialized in [`FrameTelemetry`].
pub const MAX_SPARKLINE_SAMPLES: usize = 60;

/// Serialized display performance telemetry pushed over IPC (throttled <= 2 Hz).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameTelemetry {
    pub fps_avg: f64,
    pub fps_1p_low: f64,
    pub fps_0p1_low: f64,
    pub frame_time_p50_ms: f64,
    pub frame_time_p95_ms: f64,
    pub jitter_std_dev_ms: f64,
    pub dropped_frames: u64,
    pub active_backend: GraphicsMode,
    pub sparkline_ms: Vec<f32>,
}

/// Rolling frame-time ring buffer computing steady-state FPS, lows, percentiles, and jitter.
#[derive(Debug, Clone)]
pub struct FramePacer {
    target_rate: RefreshRate,
    active_backend: GraphicsMode,
    capacity: usize,
    samples_ms: VecDeque<f64>,
    dropped_frames: u64,
}

impl FramePacer {
    /// Creates a new pacer targeting `target_rate` with a rolling window of `capacity` frames.
    #[must_use]
    pub fn new(target_rate: RefreshRate, active_backend: GraphicsMode, capacity: usize) -> Self {
        let cap = capacity.max(1);
        Self {
            target_rate,
            active_backend,
            capacity: cap,
            samples_ms: VecDeque::with_capacity(cap),
            dropped_frames: 0,
        }
    }

    /// Creates a pacer using [`DEFAULT_WINDOW_CAPACITY`].
    #[must_use]
    pub fn with_default_window(target_rate: RefreshRate, active_backend: GraphicsMode) -> Self {
        Self::new(target_rate, active_backend, DEFAULT_WINDOW_CAPACITY)
    }

    /// Changes the active refresh-rate pacing target without clearing telemetry.
    pub fn set_refresh_rate(&mut self, target_rate: RefreshRate) {
        self.target_rate = target_rate;
    }

    #[must_use]
    pub const fn refresh_rate(&self) -> RefreshRate {
        self.target_rate
    }

    /// Updates the reported active graphics backend.
    pub fn set_active_backend(&mut self, active_backend: GraphicsMode) {
        self.active_backend = active_backend;
    }

    /// Returns the remaining sleep duration in milliseconds to hit the configured refresh cap.
    /// Returns `0.0` if the frame already met or exceeded its budget.
    #[must_use]
    pub fn pace_sleep_ms(&self, frame_work_ms: f64) -> f64 {
        let budget = self.target_rate.target_frame_time_ms();
        let work = if frame_work_ms.is_finite() && frame_work_ms >= 0.0 {
            frame_work_ms
        } else {
            budget
        };
        (budget - work).max(0.0)
    }

    /// Records a single completed frame duration in milliseconds.
    /// Non-finite or non-positive durations are ignored safely.
    pub fn record_frame_ms(&mut self, frame_ms: f64) {
        if !frame_ms.is_finite() || frame_ms <= 0.0 {
            return;
        }
        if self.samples_ms.len() == self.capacity {
            self.samples_ms.pop_front();
        }
        self.samples_ms.push_back(frame_ms);

        // Count a frame as dropped when it exceeds 1.5x the target frame budget.
        let drop_threshold_ms = self.target_rate.target_frame_time_ms() * 1.5;
        if frame_ms > drop_threshold_ms {
            self.dropped_frames = self.dropped_frames.saturating_add(1);
        }
    }

    /// Clears recorded samples and resets dropped frame counter.
    pub fn reset(&mut self) {
        self.samples_ms.clear();
        self.dropped_frames = 0;
    }

    /// Computes exact rolling telemetry from recorded samples.
    #[must_use]
    pub fn telemetry(&self) -> FrameTelemetry {
        let count = self.samples_ms.len();
        if count == 0 {
            return FrameTelemetry {
                fps_avg: 0.0,
                fps_1p_low: 0.0,
                fps_0p1_low: 0.0,
                frame_time_p50_ms: 0.0,
                frame_time_p95_ms: 0.0,
                jitter_std_dev_ms: 0.0,
                dropped_frames: self.dropped_frames,
                active_backend: self.active_backend,
                sparkline_ms: Vec::new(),
            };
        }

        let sum: f64 = self.samples_ms.iter().copied().sum();
        let mean_ms = sum / (count as f64);
        let fps_avg = if mean_ms > 0.0 { 1000.0 / mean_ms } else { 0.0 };

        let variance = self
            .samples_ms
            .iter()
            .map(|&v| {
                let d = v - mean_ms;
                d * d
            })
            .sum::<f64>()
            / (count as f64);
        let jitter_std_dev_ms = variance.sqrt();

        let mut sorted: Vec<f64> = self.samples_ms.iter().copied().collect();
        sorted.sort_by(f64::total_cmp);

        let frame_time_p50_ms = percentile_sorted(&sorted, 0.50);
        let frame_time_p95_ms = percentile_sorted(&sorted, 0.95);

        // 1% low and 0.1% low use the slowest ceil(N * fraction) frames.
        let fps_1p_low = tail_low_fps(&sorted, 0.01);
        let fps_0p1_low = tail_low_fps(&sorted, 0.001);

        let skip = count.saturating_sub(MAX_SPARKLINE_SAMPLES);
        let sparkline_ms = self
            .samples_ms
            .iter()
            .skip(skip)
            .map(|&v| v as f32)
            .collect();

        FrameTelemetry {
            fps_avg,
            fps_1p_low,
            fps_0p1_low,
            frame_time_p50_ms,
            frame_time_p95_ms,
            jitter_std_dev_ms,
            dropped_frames: self.dropped_frames,
            active_backend: self.active_backend,
            sparkline_ms,
        }
    }
}

fn percentile_sorted(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((q * (sorted.len() as f64)).ceil() as usize)
        .saturating_sub(1)
        .min(sorted.len() - 1);
    sorted[idx]
}

fn tail_low_fps(sorted_asc: &[f64], slowest_fraction: f64) -> f64 {
    if sorted_asc.is_empty() {
        return 0.0;
    }
    let take = ((sorted_asc.len() as f64) * slowest_fraction)
        .ceil()
        .max(1.0) as usize;
    let take = take.min(sorted_asc.len());
    let start = sorted_asc.len() - take;
    let avg_slow_ms = sorted_asc[start..].iter().copied().sum::<f64>() / (take as f64);
    if avg_slow_ms > 0.0 {
        1000.0 / avg_slow_ms
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_pacer_returns_zeroed_telemetry() {
        let pacer = FramePacer::with_default_window(RefreshRate::Hz60, GraphicsMode::Software2d);
        let t = pacer.telemetry();
        assert_eq!(t.fps_avg, 0.0);
        assert_eq!(t.fps_1p_low, 0.0);
        assert_eq!(t.dropped_frames, 0);
        assert!(t.sparkline_ms.is_empty());
    }

    #[test]
    fn invalid_samples_are_ignored_and_window_rolls() {
        let mut pacer = FramePacer::new(RefreshRate::Hz120, GraphicsMode::VulkanGfxstream, 4);
        pacer.record_frame_ms(f64::NAN);
        pacer.record_frame_ms(-5.0);
        pacer.record_frame_ms(0.0);
        pacer.record_frame_ms(f64::INFINITY);
        assert_eq!(pacer.telemetry().fps_avg, 0.0);

        for _ in 0..4 {
            pacer.record_frame_ms(100.0);
        }
        for _ in 0..4 {
            pacer.record_frame_ms(8.0);
        }
        let t = pacer.telemetry();
        assert!((t.fps_avg - 125.0).abs() < 1e-6);
        assert_eq!(t.dropped_frames, 4);
    }

    #[test]
    fn pace_sleep_clamps_to_zero_when_over_budget() {
        let pacer = FramePacer::with_default_window(RefreshRate::Hz60, GraphicsMode::Software2d);
        assert!((pacer.pace_sleep_ms(6.666_666_6) - 10.0).abs() < 1e-4);
        assert_eq!(pacer.pace_sleep_ms(20.0), 0.0);
    }
}
