use std::fs;
use std::path::PathBuf;

use input_engine::{
    AspectRatio, AspectRemapMode, DisplayExtent, EvdevEvent, FpsAimPanConfig, FpsAimPanController,
    SkillShotConfig, SkillShotController, SkillShotState, TouchEvent, normalize_radial_stick,
    remap_point_aspect, synthesize_touch_event,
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
struct TouchInput {
    display: DisplayExtent,
    event: TouchEvent,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TouchExpected {
    events: Vec<EvdevEvent>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SkillShotInput {
    anchor_x: f32,
    anchor_y: f32,
    max_radius_norm: f32,
    cancel_radius_norm: f32,
    vectors: Vec<[f32; 2]>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SkillShotExpected {
    x_norm: f32,
    y_norm: f32,
    cancelled: bool,
    tol: f32,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FpsInput {
    anchor_x: f32,
    anchor_y: f32,
    half_span_x: f32,
    half_span_y: f32,
    sensitivity_x: f32,
    sensitivity_y: f32,
    curve_exponent: f32,
    min_pitch_deg: f32,
    max_pitch_deg: f32,
    deg_per_norm: f32,
    deltas: Vec<[f32; 2]>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FpsExpected {
    yaw_deg: f32,
    pitch_deg: f32,
    recenter_count: u64,
    tol: f32,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AspectInput {
    from: String,
    to: String,
    mode: AspectRemapMode,
    x_norm: f32,
    y_norm: f32,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AspectExpected {
    x_norm: f32,
    y_norm: f32,
    tol: f32,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StickInput {
    raw_x: i16,
    raw_y: i16,
    deadzone: f32,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StickExpected {
    x: f32,
    y: f32,
    tol: f32,
}

fn cases_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("rust")
        .join("parity")
        .join("input-engine")
        .join("cases.jsonl")
}

#[test]
fn replay_input_engine_parity_cases() -> Result<(), Box<dyn std::error::Error>> {
    let raw = fs::read_to_string(cases_path())?;
    let mut replayed = 0usize;

    for line in raw.lines().filter(|l| !l.trim().is_empty()) {
        let case: ParityCase = serde_json::from_str(line)?;
        match case.func.as_str() {
            "touch_synthesize" => {
                let input: TouchInput = serde_json::from_value(case.input)?;
                let expected: TouchExpected = serde_json::from_value(case.expected)?;
                let actual = synthesize_touch_event(&input.event, input.display)?;
                assert_eq!(actual, expected.events, "{}: evdev mismatch", case.case_id);
            }
            "skillshot_aim" => {
                let input: SkillShotInput = serde_json::from_value(case.input)?;
                let expected: SkillShotExpected = serde_json::from_value(case.expected)?;
                let mut ctrl = SkillShotController::new(SkillShotConfig {
                    anchor_x: input.anchor_x,
                    anchor_y: input.anchor_y,
                    max_radius_norm: input.max_radius_norm,
                    cancel_radius_norm: input.cancel_radius_norm,
                    ..SkillShotConfig::default()
                })?;
                ctrl.begin();
                for [vx, vy] in input.vectors {
                    ctrl.aim_vector(vx, vy);
                }
                match ctrl.state() {
                    SkillShotState::Aiming {
                        x_norm,
                        y_norm,
                        cancelled,
                        ..
                    } => {
                        assert!(
                            (*x_norm - expected.x_norm).abs() <= expected.tol,
                            "{}: x_norm {x_norm} != {}",
                            case.case_id,
                            expected.x_norm
                        );
                        assert!(
                            (*y_norm - expected.y_norm).abs() <= expected.tol,
                            "{}: y_norm {y_norm} != {}",
                            case.case_id,
                            expected.y_norm
                        );
                        assert_eq!(
                            *cancelled, expected.cancelled,
                            "{}: cancel flag mismatch",
                            case.case_id
                        );
                    }
                    SkillShotState::Idle => {
                        return Err(format!("{}: unexpected Idle state", case.case_id).into());
                    }
                }
            }
            "fps_aim_pan" => {
                let input: FpsInput = serde_json::from_value(case.input)?;
                let expected: FpsExpected = serde_json::from_value(case.expected)?;
                let mut ctrl = FpsAimPanController::new(FpsAimPanConfig {
                    anchor_x: input.anchor_x,
                    anchor_y: input.anchor_y,
                    half_span_x: input.half_span_x,
                    half_span_y: input.half_span_y,
                    sensitivity_x: input.sensitivity_x,
                    sensitivity_y: input.sensitivity_y,
                    curve_exponent: input.curve_exponent,
                    min_pitch_deg: input.min_pitch_deg,
                    max_pitch_deg: input.max_pitch_deg,
                    deg_per_norm: input.deg_per_norm,
                    ..FpsAimPanConfig::default()
                })?;
                ctrl.set_locked(true);
                for [dx, dy] in input.deltas {
                    ctrl.apply_delta(dx, dy);
                }
                let snap = ctrl.snapshot();
                assert!(
                    (snap.yaw_deg - expected.yaw_deg).abs() <= expected.tol,
                    "{}: yaw {} != {}",
                    case.case_id,
                    snap.yaw_deg,
                    expected.yaw_deg
                );
                assert!(
                    (snap.pitch_deg - expected.pitch_deg).abs() <= expected.tol,
                    "{}: pitch {} != {}",
                    case.case_id,
                    snap.pitch_deg,
                    expected.pitch_deg
                );
                assert_eq!(
                    snap.recenter_count, expected.recenter_count,
                    "{}: recenter mismatch",
                    case.case_id
                );
            }
            "keymap_aspect_remap" => {
                let input: AspectInput = serde_json::from_value(case.input)?;
                let expected: AspectExpected = serde_json::from_value(case.expected)?;
                let from = AspectRatio::parse(&input.from)?;
                let to = AspectRatio::parse(&input.to)?;
                let (ax, ay) = remap_point_aspect(input.x_norm, input.y_norm, from, to, input.mode);
                assert!(
                    (ax - expected.x_norm).abs() <= expected.tol,
                    "{}: x {ax} != {}",
                    case.case_id,
                    expected.x_norm
                );
                assert!(
                    (ay - expected.y_norm).abs() <= expected.tol,
                    "{}: y {ay} != {}",
                    case.case_id,
                    expected.y_norm
                );
            }
            "stick_deadzone" => {
                let input: StickInput = serde_json::from_value(case.input)?;
                let expected: StickExpected = serde_json::from_value(case.expected)?;
                let (ax, ay) = normalize_radial_stick(input.raw_x, input.raw_y, input.deadzone);
                assert!(
                    (ax - expected.x).abs() <= expected.tol,
                    "{}: x {ax} != {}",
                    case.case_id,
                    expected.x
                );
                assert!(
                    (ay - expected.y).abs() <= expected.tol,
                    "{}: y {ay} != {}",
                    case.case_id,
                    expected.y
                );
            }
            other => return Err(format!("unknown parity fn {other}").into()),
        }
        replayed += 1;
    }

    assert!(
        replayed >= 13,
        "expected at least 13 input-engine parity cases"
    );
    Ok(())
}
