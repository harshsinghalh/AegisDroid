use display_bridge::{FrameTelemetry, GraphicsMode, RefreshRate};
use serde::{Deserialize, Serialize};

/// Severity ordering for tuning recommendations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AdviceSeverity {
    Critical,
    Warning,
    Info,
}

/// Actionable recommendation returned by [`analyze_performance`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PerformanceAdvice {
    pub id: String,
    pub severity: AdviceSeverity,
    pub title: String,
    pub detail: String,
    pub recommended_action: String,
}

/// Host, guest memory, display, and AI state consumed by the advisor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdvisorInput {
    pub telemetry: FrameTelemetry,
    pub active_refresh_rate: RefreshRate,
    pub total_ram_mb: u64,
    pub available_ram_mb: u64,
    pub instance_ram_mb: u64,
    pub balloon_enabled: bool,
    pub balloon_reclaimed_mb: u64,
    pub whpx_present: bool,
    pub gpu_degraded_2d: bool,
    pub ai_loaded_ram_mb: u64,
    pub ai_idle_unload_minutes: u32,
}

/// Pure-Rust performance advisor returning prioritized tuning guidance.
#[must_use]
pub fn analyze_performance(input: &AdvisorInput) -> Vec<PerformanceAdvice> {
    let mut advice = Vec::new();

    if !input.whpx_present {
        advice.push(PerformanceAdvice {
            id: "whpx-missing".to_owned(),
            severity: AdviceSeverity::Critical,
            title: "WHPX is unavailable".to_owned(),
            detail: "Hardware-accelerated Android virtualization requires Windows Hypervisor Platform (WHPX)."
                .to_owned(),
            recommended_action: "Enable HypervisorPlatform on Windows 10 22H2+ / 11 x64 and reboot."
                .to_owned(),
        });
    }

    if input.gpu_degraded_2d || input.telemetry.active_backend == GraphicsMode::Software2d {
        advice.push(PerformanceAdvice {
            id: "gpu-software-fallback".to_owned(),
            severity: AdviceSeverity::Warning,
            title: "Running on 2D software framebuffer fallback".to_owned(),
            detail: "Hardware 3D acceleration is inactive, which lowers game frame rates and increases CPU load."
                .to_owned(),
            recommended_action:
                "Switch graphics mode to Auto / VulkanGfxstream once GPU drivers and gfxstream runtime are available."
                    .to_owned(),
        });
    }

    let target_hz = f64::from(input.active_refresh_rate.as_hz());
    let target_budget_ms = input.active_refresh_rate.target_frame_time_ms();
    if input.telemetry.fps_avg > 0.0
        && (input.telemetry.fps_avg < target_hz * 0.75
            || input.telemetry.frame_time_p95_ms > target_budget_ms * 1.5)
    {
        let next_cap = match input.active_refresh_rate {
            RefreshRate::Hz144 => RefreshRate::Hz120,
            RefreshRate::Hz120 => RefreshRate::Hz90,
            RefreshRate::Hz90 | RefreshRate::Hz60 => RefreshRate::Hz60,
        };
        if next_cap != input.active_refresh_rate {
            advice.push(PerformanceAdvice {
                id: "refresh-cap-tune".to_owned(),
                severity: AdviceSeverity::Warning,
                title: format!(
                    "Lower refresh cap from {} Hz to {} Hz",
                    input.active_refresh_rate.as_hz(),
                    next_cap.as_hz()
                ),
                detail: format!(
                    "Average FPS is {:.1} with p95 frame time {:.1} ms (target {:.1} ms).",
                    input.telemetry.fps_avg, input.telemetry.frame_time_p95_ms, target_budget_ms
                ),
                recommended_action: format!(
                    "Set display refresh cap to {} Hz to stabilize frame pacing and reduce jitter.",
                    next_cap.as_hz()
                ),
            });
        }
    }

    let host_ram_tight = input.available_ram_mb > 0 && input.available_ram_mb < 2_048;
    let instance_over_budget =
        input.total_ram_mb > 0 && input.instance_ram_mb > (input.total_ram_mb * 6) / 10;
    if host_ram_tight || instance_over_budget {
        let suggested_mb = (input.total_ram_mb / 2).clamp(2_048, 4_096);
        advice.push(PerformanceAdvice {
            id: "ram-cap-tuning".to_owned(),
            severity: AdviceSeverity::Warning,
            title: "Instance RAM allocation is tight for this host".to_owned(),
            detail: format!(
                "Instance requests {} MiB with {} MiB available out of {} MiB total host RAM.",
                input.instance_ram_mb, input.available_ram_mb, input.total_ram_mb
            ),
            recommended_action: format!(
                "Lower instance memory cap to ~{suggested_mb} MiB and keep idle balloon reclamation enabled."
            ),
        });
    }

    if !input.balloon_enabled {
        advice.push(PerformanceAdvice {
            id: "enable-balloon".to_owned(),
            severity: AdviceSeverity::Info,
            title: "Enable virtio-balloon idle reclamation".to_owned(),
            detail: "Automatic 2 s idle memory return is disabled, so idle Android caches stay pinned in host RAM."
                .to_owned(),
            recommended_action: "Turn on balloonPolicy.idleReclaimEnabled in settings.".to_owned(),
        });
    }

    if input.ai_loaded_ram_mb > 0 && (host_ram_tight || input.ai_idle_unload_minutes > 30) {
        advice.push(PerformanceAdvice {
            id: "ai-idle-sleep-hint".to_owned(),
            severity: if host_ram_tight {
                AdviceSeverity::Warning
            } else {
                AdviceSeverity::Info
            },
            title: "Free idle AI model memory".to_owned(),
            detail: format!(
                "Local AI holds ~{} MiB with idle timeout set to {} min.",
                input.ai_loaded_ram_mb, input.ai_idle_unload_minutes
            ),
            recommended_action: "Click Sleep AI now or lower idleUnloadMinutes to 15 min."
                .to_owned(),
        });
    }

    advice.sort_by_key(|item| item.severity);
    advice
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advisor_flags_2d_fallback_refresh_cap_ram_and_ai_sleep() {
        let input = AdvisorInput {
            telemetry: FrameTelemetry {
                fps_avg: 72.0,
                fps_1p_low: 41.0,
                fps_0p1_low: 30.0,
                frame_time_p50_ms: 13.8,
                frame_time_p95_ms: 21.0,
                jitter_std_dev_ms: 4.5,
                dropped_frames: 12,
                active_backend: GraphicsMode::Software2d,
                sparkline_ms: vec![13.8, 21.0],
            },
            active_refresh_rate: RefreshRate::Hz144,
            total_ram_mb: 8_192,
            available_ram_mb: 1_200,
            instance_ram_mb: 6_144,
            balloon_enabled: false,
            balloon_reclaimed_mb: 0,
            whpx_present: false,
            gpu_degraded_2d: true,
            ai_loaded_ram_mb: 1_600,
            ai_idle_unload_minutes: 60,
        };
        let list = analyze_performance(&input);
        let ids: Vec<&str> = list.iter().map(|a| a.id.as_str()).collect();
        assert!(ids.contains(&"whpx-missing"));
        assert!(ids.contains(&"gpu-software-fallback"));
        assert!(ids.contains(&"refresh-cap-tune"));
        assert!(ids.contains(&"ram-cap-tuning"));
        assert!(ids.contains(&"enable-balloon"));
        assert!(ids.contains(&"ai-idle-sleep-hint"));
        assert_eq!(list[0].severity, AdviceSeverity::Critical);
    }
}
