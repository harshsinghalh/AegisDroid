use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use async_trait::async_trait;
use input_engine::{
    AbortToken, AspectRatio, AspectRemapMode, ControllerAction, ControllerButton,
    ControllerButtonBinding, ControllerConfig, ControllerNormalizer, ControllerState,
    DisplayExtent, FpsAimPanConfig, FpsAimPanController, KeyBinding, KeyBindingKind, KeymapProfile,
    MacroCompiler, MacroLimits, MacroProgram, MacroRunState, MacroRunner, MacroSink, MacroStep,
    MacroStepper, MouseButtonKind, MultiTouchSynthesizer, NodeQuery, NormalizedInputEvent,
    OrbitConfig, OrbitController, RawInputNormalizer, SkillShotConfig, SkillShotController,
    TouchEvent, TouchPhase, decode_raw_keyboard, decode_raw_mouse, evdev, win_raw_flags,
    xinput_bits,
};
use tempfile::TempDir;
use tokio::sync::Mutex;
use vmm_core::error::{AegisErrorCode, Result as AegisResult};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn multitouch_allocates_recycles_and_caps_ten_slots() -> TestResult {
    let mut synth = MultiTouchSynthesizer::new().with_btn_touch(true);
    let display = DisplayExtent::new(1920, 1080)?;

    let mut allocated = Vec::new();
    for owner in 0..10u64 {
        let (slot, tid) = synth.allocate_slot(owner)?;
        allocated.push((slot, tid));
    }
    assert_eq!(synth.active_count(), 10);
    assert!(synth.allocate_slot(99).is_err());

    let rel = synth
        .release_owner(3)
        .ok_or("expected release events for owner 3")?;
    assert!(
        rel.iter()
            .any(|e| e.code == evdev::ABS_MT_SLOT && e.value == 3)
    );
    assert!(
        rel.iter()
            .any(|e| e.code == evdev::ABS_MT_TRACKING_ID && e.value == -1)
    );
    let (reused_slot, _) = synth.allocate_slot(100)?;
    assert_eq!(reused_slot, 3);

    let mut fresh = MultiTouchSynthesizer::new();
    let move_ev = TouchEvent {
        slot: 0,
        tracking_id: 1,
        x_norm: 0.5,
        y_norm: 0.5,
        pressure: 1.0,
        phase: TouchPhase::Move,
    };
    assert!(fresh.process(&move_ev, display).is_err());

    let down_ev = TouchEvent {
        phase: TouchPhase::Down,
        ..move_ev
    };
    let mut btn_synth = MultiTouchSynthesizer::new().with_btn_touch(true);
    let down_out = btn_synth.process(&down_ev, display)?;
    assert!(
        down_out
            .iter()
            .any(|e| e.event_type == evdev::EV_KEY && e.code == evdev::BTN_TOUCH && e.value == 1)
    );
    let up_out = btn_synth.release_all();
    assert!(
        up_out
            .iter()
            .any(|e| e.event_type == evdev::EV_KEY && e.code == evdev::BTN_TOUCH && e.value == 0)
    );
    assert_eq!(btn_synth.active_count(), 0);
    Ok(())
}

#[test]
fn raw_input_decoding_and_normalization() {
    let normalizer = RawInputNormalizer::new(1.5);
    let raw_mouse = decode_raw_mouse(
        0,
        win_raw_flags::RI_MOUSE_LEFT_BUTTON_DOWN | win_raw_flags::RI_MOUSE_WHEEL,
        (-120i16) as u16,
        10,
        -4,
    );
    let norm = normalizer.normalize(&raw_mouse);
    assert!(norm.contains(&NormalizedInputEvent::PointerDelta { dx: 15.0, dy: -6.0 }));
    assert!(norm.contains(&NormalizedInputEvent::MouseButton {
        button: MouseButtonKind::Left,
        pressed: true
    }));
    assert!(norm.contains(&NormalizedInputEvent::MouseWheel {
        delta_x: 0.0,
        delta_y: -1.0
    }));

    let arrow = decode_raw_keyboard(0x48, win_raw_flags::RI_KEY_E0, 0x26);
    assert_eq!(
        normalizer.normalize(&arrow),
        vec![NormalizedInputEvent::KeyAction {
            key_label: "Up".to_owned(),
            scan_code: 0x48,
            extended: true,
            pressed: true,
        }]
    );
    let w_up = decode_raw_keyboard(0x11, win_raw_flags::RI_KEY_BREAK, 0x57);
    assert_eq!(
        normalizer.normalize(&w_up),
        vec![NormalizedInputEvent::KeyAction {
            key_label: "W".to_owned(),
            scan_code: 0x11,
            extended: false,
            pressed: false,
        }]
    );
}

#[test]
fn skillshot_explicit_cancel_zone_fps_yaw_bounds_and_orbit() -> TestResult {
    let mut skill = SkillShotController::new(SkillShotConfig {
        anchor_x: 0.7,
        anchor_y: 0.7,
        max_radius_norm: 0.15,
        cancel_radius_norm: 0.02,
        cancel_zone_center: Some((0.8, 0.7)),
        cancel_zone_radius: 0.03,
        ..SkillShotConfig::default()
    })?;
    let down = skill.begin();
    assert_eq!(down.phase, TouchPhase::Down);
    skill.aim_vector(0.10, 0.0);
    let rel = skill.release().ok_or("expected skill-shot release")?;
    assert!(rel.cancelled);
    assert_eq!(rel.event.phase, TouchPhase::Up);

    let mut fps = FpsAimPanController::new(FpsAimPanConfig {
        yaw_min_deg: Some(-45.0),
        yaw_max_deg: Some(45.0),
        deg_per_norm: 90.0,
        sensitivity_x: 0.01,
        ..FpsAimPanConfig::default()
    })?;
    assert!(fps.apply_delta(5.0, 0.0).is_empty());
    let (_, lock_evs) = fps.toggle_lock();
    assert_eq!(lock_evs.len(), 1);
    fps.apply_delta(200.0, 0.0);
    assert!((fps.snapshot().yaw_deg - 45.0).abs() < 0.01);
    let (_, unlock_evs) = fps.toggle_lock();
    assert_eq!(unlock_evs[0].phase, TouchPhase::Up);

    let mut orbit = OrbitController::new(OrbitConfig::default());
    assert!(orbit.drag_delta(10.0, 10.0).is_none());
    let d = orbit.start_drag(0.5, 0.5);
    assert_eq!(d.phase, TouchPhase::Down);
    let mv = orbit
        .drag_delta(100.0, -50.0)
        .ok_or("expected orbit drag event")?;
    assert!(mv.x_norm > 0.5 && mv.y_norm < 0.5);
    assert_eq!(
        orbit.end_drag().ok_or("expected orbit end")?.phase,
        TouchPhase::Up
    );
    Ok(())
}

#[test]
fn keymap_json_roundtrip_package_alias_conflicts_and_aspect_remap() -> TestResult {
    let ipc_json = r#"{
        "id": "profile-moba-template",
        "name": "MOBA",
        "packageName": "template.moba.hud",
        "aspectRatio": "16:9",
        "opacity": 0.78,
        "locked": false,
        "bindings": [
            { "id": "m-dpad", "kind": "Dpad", "label": "Move", "keyLabel": "WASD", "xNorm": 0.15, "yNorm": 0.74, "radiusNorm": 0.08 },
            { "id": "m-skill-w", "kind": "SkillShot", "label": "Skill W", "keyLabel": "w", "xNorm": 0.80, "yNorm": 0.61 }
        ]
    }"#;
    let profile: KeymapProfile = serde_json::from_str(ipc_json)?;
    profile.validate()?;
    let conflicts = profile.detect_conflicts();
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].key_label, "W");

    let remapped = profile.remap_aspect(AspectRatio::new(20.0, 9.0)?, AspectRemapMode::Fit)?;
    assert_eq!(remapped.aspect_ratio, "20:9");
    assert!(remapped.bindings[0].x_norm > profile.bindings[0].x_norm);

    let dir = TempDir::new()?;
    let path = dir.path().join("profiles").join("moba.json");
    profile.save_json(&path)?;
    let loaded = KeymapProfile::load_json(&path)?;
    assert_eq!(loaded, profile);

    let mut dup = profile;
    dup.bindings.push(KeyBinding {
        id: "dup-w".to_owned(),
        kind: KeyBindingKind::Tap,
        label: "Other".to_owned(),
        key_label: "W".to_owned(),
        x_norm: 0.5,
        y_norm: 0.5,
        radius_norm: None,
        end_x_norm: None,
        end_y_norm: None,
        macro_id: None,
        secondary_keys: Vec::new(),
    });
    assert_eq!(dup.detect_conflicts()[0].binding_ids.len(), 3);
    Ok(())
}

struct RecordingSink {
    touches: Mutex<Vec<TouchEvent>>,
    keys: Mutex<Vec<(String, bool)>>,
}

#[async_trait]
impl MacroSink for RecordingSink {
    async fn emit_touch(&self, event: TouchEvent) -> AegisResult<()> {
        self.touches.lock().await.push(event);
        Ok(())
    }

    async fn emit_key(&self, key_label: &str, pressed: bool) -> AegisResult<()> {
        self.keys.lock().await.push((key_label.to_owned(), pressed));
        Ok(())
    }
}

struct CountingQuery {
    appear_on_poll: usize,
    polls: AtomicUsize,
}

#[async_trait]
impl NodeQuery for CountingQuery {
    async fn node_exists(&self, selector: &str) -> AegisResult<bool> {
        let count = self.polls.fetch_add(1, Ordering::SeqCst) + 1;
        Ok(selector == "text=Play" && count >= self.appear_on_poll)
    }
}

#[tokio::test]
async fn macro_validation_compiler_runner_and_abort() -> TestResult {
    let compiler = MacroCompiler::new(MacroLimits {
        max_depth: 2,
        max_total_steps: 20,
        max_loop_count: 10,
        ..MacroLimits::default()
    });

    let bomb = MacroProgram {
        id: "bomb".to_owned(),
        name: "Bomb".to_owned(),
        steps: vec![MacroStep::Loop {
            count: 5,
            steps: vec![MacroStep::Loop {
                count: 5,
                steps: vec![MacroStep::WaitMs { ms: 1 }],
            }],
        }],
    };
    assert!(compiler.validate(&bomb).is_err());

    let zero_timeout = MacroProgram {
        id: "bad-wait".to_owned(),
        name: "BadWait".to_owned(),
        steps: vec![MacroStep::WaitForNode {
            selector: "text=OK".to_owned(),
            timeout_ms: 0,
            poll_interval_ms: 10,
        }],
    };
    assert!(compiler.validate(&zero_timeout).is_err());

    let program = MacroProgram {
        id: "daily".to_owned(),
        name: "Daily Claim".to_owned(),
        steps: vec![
            MacroStep::WaitForNode {
                selector: "text=Play".to_owned(),
                timeout_ms: 500,
                poll_interval_ms: 5,
            },
            MacroStep::Loop {
                count: 2,
                steps: vec![MacroStep::Tap {
                    x_norm: 0.5,
                    y_norm: 0.8,
                    hold_ms: 0,
                }],
            },
            MacroStep::Key {
                key_label: "E".to_owned(),
                hold_ms: 0,
            },
        ],
    };
    let compiled = compiler.compile(&program)?;

    let mut stepper = MacroStepper::new(compiled.clone());
    let mut stepped = 0usize;
    while stepper.next_op().is_some() {
        stepped += 1;
    }
    assert_eq!(stepped, compiled.ops.len());
    assert_eq!(stepper.progress().state, MacroRunState::Completed);

    let sink = RecordingSink {
        touches: Mutex::new(Vec::new()),
        keys: Mutex::new(Vec::new()),
    };
    let query = CountingQuery {
        appear_on_poll: 2,
        polls: AtomicUsize::new(0),
    };
    let abort = AbortToken::new();
    let progress = MacroRunner::new()
        .run(&compiled, &sink, &query, &abort)
        .await?;
    assert_eq!(progress.state, MacroRunState::Completed);
    assert_eq!(sink.touches.lock().await.len(), 4);
    assert_eq!(sink.keys.lock().await.len(), 2);

    let never_query = CountingQuery {
        appear_on_poll: 999,
        polls: AtomicUsize::new(0),
    };
    let Err(err) = MacroRunner::new()
        .run(&compiled, &sink, &never_query, &AbortToken::new())
        .await
    else {
        return Err("expected ADB_TIMEOUT when node never appears".into());
    };
    assert_eq!(err.code, AegisErrorCode::ADB_TIMEOUT);

    let long_wait = compiler.compile(&MacroProgram {
        id: "wait".to_owned(),
        name: "Wait".to_owned(),
        steps: vec![MacroStep::WaitMs { ms: 60_000 }],
    })?;
    let token = Arc::new(AbortToken::new());
    let killer = Arc::clone(&token);
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        killer.abort();
    });
    let aborted = MacroRunner::new()
        .run(&long_wait, &sink, &query, &token)
        .await?;
    assert_eq!(aborted.state, MacroRunState::Aborted);
    Ok(())
}

#[test]
fn controller_normalizer_triggers_and_button_bindings() {
    let normalizer = ControllerNormalizer::new(ControllerConfig {
        left_deadzone: 0.2,
        right_deadzone: 0.25,
        trigger_threshold: 0.1,
        button_bindings: vec![
            ControllerButtonBinding {
                button: ControllerButton::A,
                action: ControllerAction::Key {
                    key_label: "Space".to_owned(),
                },
            },
            ControllerButtonBinding {
                button: ControllerButton::DpadUp,
                action: ControllerAction::Touch {
                    x_norm: 0.15,
                    y_norm: 0.65,
                },
            },
        ],
    });
    let state = ControllerState {
        left_stick_x: 20_000,
        left_stick_y: 20_000,
        right_stick_x: 0,
        right_stick_y: 0,
        left_trigger: 10,
        right_trigger: 255,
        buttons: xinput_bits::A | xinput_bits::DPAD_UP,
    };
    let norm = normalizer.normalize(&state);
    assert!(!norm.left_trigger_pressed);
    assert!(norm.right_trigger_pressed);
    assert!((norm.right_trigger - 1.0).abs() < 0.001);
    let mag = (norm.left_stick.0.powi(2) + norm.left_stick.1.powi(2)).sqrt();
    assert!((mag - 0.829).abs() < 0.01, "got mag={mag}");
    assert_eq!(norm.mapped_actions.len(), 2);
}
