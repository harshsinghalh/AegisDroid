use std::fs;
use std::path::PathBuf;

use display_bridge::{
    BackendNegotiator, FramePacer, GraphicsMode, HostGraphicsCapabilities, RefreshRate,
};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ParityCase {
    case_id: String,
    #[serde(rename = "fn")]
    func: String,
    input: serde_json::Value,
    expected: serde_json::Value,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RepeatSpec {
    base_ms: f64,
    base_count: usize,
    tail_ms: Vec<f64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PacerInput {
    refresh_rate: RefreshRate,
    frame_times_ms: Option<Vec<f64>>,
    repeat: Option<RepeatSpec>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PacerExpected {
    fps_avg: f64,
    fps_1p_low: f64,
    fps_0p1_low: f64,
    frame_time_p50_ms: f64,
    frame_time_p95_ms: f64,
    jitter_std_dev_ms: f64,
    dropped_frames: u64,
    tol: f64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct NegotiateInput {
    requested: GraphicsMode,
    vulkan_gfxstream: bool,
    dx12_angle: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct NegotiateExpected {
    active_backend: GraphicsMode,
    degraded: bool,
}

fn cases_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("rust")
        .join("parity")
        .join("display-bridge")
        .join("cases.jsonl")
}

#[test]
fn replay_display_bridge_parity_cases() -> Result<(), Box<dyn std::error::Error>> {
    let raw = fs::read_to_string(cases_path())?;
    let mut replayed = 0usize;

    for line in raw.lines().filter(|l| !l.trim().is_empty()) {
        let case: ParityCase = serde_json::from_str(line)?;
        match case.func.as_str() {
            "frame_pacer_telemetry" => {
                let input: PacerInput = serde_json::from_value(case.input)?;
                let expected: PacerExpected = serde_json::from_value(case.expected)?;
                let mut pacer =
                    FramePacer::with_default_window(input.refresh_rate, GraphicsMode::Software2d);
                if let Some(samples) = input.frame_times_ms {
                    for ms in samples {
                        pacer.record_frame_ms(ms);
                    }
                } else if let Some(repeat) = input.repeat {
                    for _ in 0..repeat.base_count {
                        pacer.record_frame_ms(repeat.base_ms);
                    }
                    for ms in repeat.tail_ms {
                        pacer.record_frame_ms(ms);
                    }
                } else {
                    return Err(format!("{}: missing frame samples", case.case_id).into());
                }

                let actual = pacer.telemetry();
                let tol = expected.tol;
                assert!(
                    (actual.fps_avg - expected.fps_avg).abs() <= tol,
                    "{}: fps_avg {} != {}",
                    case.case_id,
                    actual.fps_avg,
                    expected.fps_avg
                );
                assert!(
                    (actual.fps_1p_low - expected.fps_1p_low).abs() <= tol,
                    "{}: fps_1p_low {} != {}",
                    case.case_id,
                    actual.fps_1p_low,
                    expected.fps_1p_low
                );
                assert!(
                    (actual.fps_0p1_low - expected.fps_0p1_low).abs() <= tol,
                    "{}: fps_0p1_low {} != {}",
                    case.case_id,
                    actual.fps_0p1_low,
                    expected.fps_0p1_low
                );
                assert!(
                    (actual.frame_time_p50_ms - expected.frame_time_p50_ms).abs() <= tol,
                    "{}: p50 {} != {}",
                    case.case_id,
                    actual.frame_time_p50_ms,
                    expected.frame_time_p50_ms
                );
                assert!(
                    (actual.frame_time_p95_ms - expected.frame_time_p95_ms).abs() <= tol,
                    "{}: p95 {} != {}",
                    case.case_id,
                    actual.frame_time_p95_ms,
                    expected.frame_time_p95_ms
                );
                assert!(
                    (actual.jitter_std_dev_ms - expected.jitter_std_dev_ms).abs() <= tol,
                    "{}: jitter {} != {}",
                    case.case_id,
                    actual.jitter_std_dev_ms,
                    expected.jitter_std_dev_ms
                );
                assert_eq!(
                    actual.dropped_frames, expected.dropped_frames,
                    "{}: dropped_frames mismatch",
                    case.case_id
                );
            }
            "backend_negotiate" => {
                let input: NegotiateInput = serde_json::from_value(case.input)?;
                let expected: NegotiateExpected = serde_json::from_value(case.expected)?;
                let caps = HostGraphicsCapabilities {
                    vulkan_gfxstream_available: input.vulkan_gfxstream,
                    dx12_angle_available: input.dx12_angle,
                    dxgi_shared_handle_supported: input.dx12_angle,
                    adapter_name: None,
                };
                let actual = BackendNegotiator::negotiate(input.requested, &caps);
                assert_eq!(
                    actual.active_backend, expected.active_backend,
                    "{}: backend mismatch",
                    case.case_id
                );
                assert_eq!(
                    actual.degraded, expected.degraded,
                    "{}: degraded flag mismatch",
                    case.case_id
                );
            }
            other => {
                return Err(format!("unknown parity fn {other}").into());
            }
        }
        replayed += 1;
    }

    assert!(
        replayed >= 8,
        "expected at least 8 display-bridge parity cases"
    );
    Ok(())
}
