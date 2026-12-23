use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;
use tokio::time::Instant;
use vmm_core::error::{AegisError, AegisErrorCode, Result};

use crate::touch::{TouchEvent, TouchPhase};

/// Safety limits enforced when validating and compiling macro programs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MacroLimits {
    pub max_depth: usize,
    pub max_total_steps: usize,
    pub max_loop_count: u32,
    pub max_wait_ms: u64,
    pub max_wait_for_node_timeout_ms: u64,
    pub max_swipe_steps: u16,
}

impl Default for MacroLimits {
    fn default() -> Self {
        Self {
            max_depth: 8,
            max_total_steps: 1024,
            max_loop_count: 1000,
            max_wait_ms: 300_000,
            max_wait_for_node_timeout_ms: 120_000,
            max_swipe_steps: 200,
        }
    }
}

/// High-level macro automation program.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MacroProgram {
    pub id: String,
    pub name: String,
    pub steps: Vec<MacroStep>,
}

/// Individual macro AST step supporting nested bounded loops and accessibility waits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum MacroStep {
    Tap {
        x_norm: f32,
        y_norm: f32,
        #[serde(default = "default_hold_ms")]
        hold_ms: u64,
    },
    Swipe {
        start_x: f32,
        start_y: f32,
        end_x: f32,
        end_y: f32,
        duration_ms: u64,
        #[serde(default = "default_swipe_steps")]
        steps: u16,
    },
    Key {
        key_label: String,
        #[serde(default = "default_hold_ms")]
        hold_ms: u64,
    },
    WaitMs {
        ms: u64,
    },
    WaitForNode {
        selector: String,
        timeout_ms: u64,
        #[serde(default = "default_poll_ms")]
        poll_interval_ms: u64,
    },
    Loop {
        count: u32,
        steps: Vec<MacroStep>,
    },
}

const fn default_hold_ms() -> u64 {
    40
}

const fn default_swipe_steps() -> u16 {
    8
}

const fn default_poll_ms() -> u64 {
    100
}

/// Deterministic flattened instruction emitted by [`MacroCompiler`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "op")]
pub enum CompiledOp {
    Touch {
        event: TouchEvent,
    },
    Key {
        key_label: String,
        pressed: bool,
    },
    SleepMs {
        ms: u64,
    },
    WaitForNode {
        selector: String,
        timeout_ms: u64,
        poll_interval_ms: u64,
    },
}

/// Flattened deterministic macro ready for replay or step-wise inspection.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompiledMacro {
    pub program_id: String,
    pub program_name: String,
    pub ops: Vec<CompiledOp>,
    pub estimated_duration_ms: u64,
}

/// Cooperative cancellation handle shared between caller and running macro.
#[derive(Clone, Default)]
pub struct AbortToken {
    aborted: Arc<AtomicBool>,
    notify: Arc<Notify>,
}

impl AbortToken {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn abort(&self) {
        self.aborted.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    #[must_use]
    pub fn is_aborted(&self) -> bool {
        self.aborted.load(Ordering::SeqCst)
    }

    /// Resolves as soon as [`Self::abort`] is called.
    pub async fn cancelled(&self) {
        loop {
            let notified = self.notify.notified();
            if self.is_aborted() {
                return;
            }
            notified.await;
            if self.is_aborted() {
                return;
            }
        }
    }
}

/// Accessibility / visual node lookup trait consumed by `WaitForNode`.
#[async_trait]
pub trait NodeQuery: Send + Sync {
    async fn node_exists(&self, selector: &str) -> Result<bool>;
}

/// Output sink receiving synthesized touch and key events from [`MacroRunner`].
#[async_trait]
pub trait MacroSink: Send + Sync {
    async fn emit_touch(&self, event: TouchEvent) -> Result<()>;
    async fn emit_key(&self, key_label: &str, pressed: bool) -> Result<()>;
}

/// Execution outcome of a macro run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MacroRunState {
    Running,
    Completed,
    Aborted,
    TimedOut,
}

/// Progress snapshot emitted while running a compiled macro.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MacroProgress {
    pub program_id: String,
    pub completed_ops: usize,
    pub total_ops: usize,
    pub state: MacroRunState,
}

/// Validates and deterministically unrolls a [`MacroProgram`] into [`CompiledMacro`].
pub struct MacroCompiler {
    limits: MacroLimits,
    slot: u8,
    base_tracking_id: i32,
}

impl Default for MacroCompiler {
    fn default() -> Self {
        Self::new(MacroLimits::default())
    }
}

impl MacroCompiler {
    #[must_use]
    pub const fn new(limits: MacroLimits) -> Self {
        Self {
            limits,
            slot: 8,
            base_tracking_id: 900,
        }
    }

    /// Validates macro bounds without expanding instructions.
    pub fn validate(&self, program: &MacroProgram) -> Result<()> {
        if program.id.trim().is_empty() {
            return Err(AegisError::invalid_input("Macro id cannot be empty."));
        }
        if program.steps.is_empty() {
            return Err(AegisError::invalid_input(
                "Macro must contain at least one step.",
            ));
        }
        let mut expanded_steps = 0usize;
        validate_steps(&program.steps, 0, &self.limits, &mut expanded_steps)
    }

    /// Validates and compiles a [`MacroProgram`] into a deterministic op list.
    pub fn compile(&self, program: &MacroProgram) -> Result<CompiledMacro> {
        self.validate(program)?;
        let mut ops = Vec::new();
        let mut estimated_ms = 0u64;
        let mut tracking_id = self.base_tracking_id.max(1);
        compile_steps(
            &program.steps,
            self.slot,
            &mut tracking_id,
            &mut ops,
            &mut estimated_ms,
        )?;
        Ok(CompiledMacro {
            program_id: program.id.clone(),
            program_name: program.name.clone(),
            ops,
            estimated_duration_ms: estimated_ms,
        })
    }
}

fn validate_steps(
    steps: &[MacroStep],
    depth: usize,
    limits: &MacroLimits,
    expanded_steps: &mut usize,
) -> Result<()> {
    if depth > limits.max_depth {
        return Err(AegisError::invalid_input(format!(
            "Macro nesting depth exceeds limit of {}.",
            limits.max_depth
        )));
    }
    for step in steps {
        *expanded_steps = expanded_steps.saturating_add(1);
        if *expanded_steps > limits.max_total_steps {
            return Err(AegisError::invalid_input(format!(
                "Macro expanded step count exceeds limit of {}.",
                limits.max_total_steps
            )));
        }
        match step {
            MacroStep::Tap {
                x_norm,
                y_norm,
                hold_ms,
            } => {
                check_coord("xNorm", *x_norm)?;
                check_coord("yNorm", *y_norm)?;
                check_wait(*hold_ms, limits.max_wait_ms, "Tap holdMs")?;
            }
            MacroStep::Swipe {
                start_x,
                start_y,
                end_x,
                end_y,
                duration_ms,
                steps: segs,
            } => {
                check_coord("startX", *start_x)?;
                check_coord("startY", *start_y)?;
                check_coord("endX", *end_x)?;
                check_coord("endY", *end_y)?;
                check_wait(*duration_ms, limits.max_wait_ms, "Swipe durationMs")?;
                if *segs == 0 || *segs > limits.max_swipe_steps {
                    return Err(AegisError::invalid_input(format!(
                        "Swipe steps must be between 1 and {}.",
                        limits.max_swipe_steps
                    )));
                }
            }
            MacroStep::Key { key_label, hold_ms } => {
                if key_label.trim().is_empty() {
                    return Err(AegisError::invalid_input(
                        "Macro Key step requires non-empty keyLabel.",
                    ));
                }
                check_wait(*hold_ms, limits.max_wait_ms, "Key holdMs")?;
            }
            MacroStep::WaitMs { ms } => {
                check_wait(*ms, limits.max_wait_ms, "WaitMs")?;
            }
            MacroStep::WaitForNode {
                selector,
                timeout_ms,
                poll_interval_ms,
            } => {
                if selector.trim().is_empty() {
                    return Err(AegisError::invalid_input(
                        "WaitForNode selector cannot be empty.",
                    ));
                }
                if *timeout_ms == 0 || *timeout_ms > limits.max_wait_for_node_timeout_ms {
                    return Err(AegisError::invalid_input(format!(
                        "WaitForNode timeoutMs must be finite and in 1..={}.",
                        limits.max_wait_for_node_timeout_ms
                    )));
                }
                if *poll_interval_ms == 0 || *poll_interval_ms > *timeout_ms {
                    return Err(AegisError::invalid_input(
                        "WaitForNode pollIntervalMs must be in 1..=timeoutMs.",
                    ));
                }
            }
            MacroStep::Loop {
                count,
                steps: inner,
            } => {
                if *count == 0 || *count > limits.max_loop_count {
                    return Err(AegisError::invalid_input(format!(
                        "Macro Loop count must be in 1..={}.",
                        limits.max_loop_count
                    )));
                }
                if inner.is_empty() {
                    return Err(AegisError::invalid_input(
                        "Macro Loop body cannot be empty.",
                    ));
                }
                // Count expanded steps accurately to block exponential loop nesting bombs.
                let mut single_iter_count = 0usize;
                validate_steps(inner, depth + 1, limits, &mut single_iter_count)?;
                let extra =
                    single_iter_count.saturating_mul(usize::try_from(*count).unwrap_or(usize::MAX));
                // Subtract 1 already counted for the Loop node itself.
                *expanded_steps = expanded_steps.saturating_sub(1).saturating_add(extra);
                if *expanded_steps > limits.max_total_steps {
                    return Err(AegisError::invalid_input(format!(
                        "Macro expanded step count exceeds limit of {}.",
                        limits.max_total_steps
                    )));
                }
            }
        }
    }
    Ok(())
}

fn compile_steps(
    steps: &[MacroStep],
    slot: u8,
    tracking_id: &mut i32,
    ops: &mut Vec<CompiledOp>,
    estimated_ms: &mut u64,
) -> Result<()> {
    for step in steps {
        match step {
            MacroStep::Tap {
                x_norm,
                y_norm,
                hold_ms,
            } => {
                let tid = next_tid(tracking_id);
                ops.push(CompiledOp::Touch {
                    event: TouchEvent {
                        slot,
                        tracking_id: tid,
                        x_norm: *x_norm,
                        y_norm: *y_norm,
                        pressure: 1.0,
                        phase: TouchPhase::Down,
                    },
                });
                if *hold_ms > 0 {
                    ops.push(CompiledOp::SleepMs { ms: *hold_ms });
                    *estimated_ms = estimated_ms.saturating_add(*hold_ms);
                }
                ops.push(CompiledOp::Touch {
                    event: TouchEvent {
                        slot,
                        tracking_id: tid,
                        x_norm: *x_norm,
                        y_norm: *y_norm,
                        pressure: 0.0,
                        phase: TouchPhase::Up,
                    },
                });
            }
            MacroStep::Swipe {
                start_x,
                start_y,
                end_x,
                end_y,
                duration_ms,
                steps: segs,
            } => {
                let tid = next_tid(tracking_id);
                let step_ms = (*duration_ms) / u64::from(*segs);
                ops.push(CompiledOp::Touch {
                    event: TouchEvent {
                        slot,
                        tracking_id: tid,
                        x_norm: *start_x,
                        y_norm: *start_y,
                        pressure: 1.0,
                        phase: TouchPhase::Down,
                    },
                });
                for i in 1..=*segs {
                    let t = f32::from(i) / f32::from(*segs);
                    if step_ms > 0 {
                        ops.push(CompiledOp::SleepMs { ms: step_ms });
                        *estimated_ms = estimated_ms.saturating_add(step_ms);
                    }
                    ops.push(CompiledOp::Touch {
                        event: TouchEvent {
                            slot,
                            tracking_id: tid,
                            x_norm: start_x + (end_x - start_x) * t,
                            y_norm: start_y + (end_y - start_y) * t,
                            pressure: 1.0,
                            phase: TouchPhase::Move,
                        },
                    });
                }
                ops.push(CompiledOp::Touch {
                    event: TouchEvent {
                        slot,
                        tracking_id: tid,
                        x_norm: *end_x,
                        y_norm: *end_y,
                        pressure: 0.0,
                        phase: TouchPhase::Up,
                    },
                });
            }
            MacroStep::Key { key_label, hold_ms } => {
                ops.push(CompiledOp::Key {
                    key_label: key_label.clone(),
                    pressed: true,
                });
                if *hold_ms > 0 {
                    ops.push(CompiledOp::SleepMs { ms: *hold_ms });
                    *estimated_ms = estimated_ms.saturating_add(*hold_ms);
                }
                ops.push(CompiledOp::Key {
                    key_label: key_label.clone(),
                    pressed: false,
                });
            }
            MacroStep::WaitMs { ms } => {
                ops.push(CompiledOp::SleepMs { ms: *ms });
                *estimated_ms = estimated_ms.saturating_add(*ms);
            }
            MacroStep::WaitForNode {
                selector,
                timeout_ms,
                poll_interval_ms,
            } => {
                ops.push(CompiledOp::WaitForNode {
                    selector: selector.clone(),
                    timeout_ms: *timeout_ms,
                    poll_interval_ms: *poll_interval_ms,
                });
                *estimated_ms = estimated_ms.saturating_add(*timeout_ms);
            }
            MacroStep::Loop {
                count,
                steps: inner,
            } => {
                for _ in 0..*count {
                    compile_steps(inner, slot, tracking_id, ops, estimated_ms)?;
                }
            }
        }
    }
    Ok(())
}

fn check_coord(name: &str, value: f32) -> Result<()> {
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        return Err(AegisError::invalid_input(format!(
            "Macro coordinate {name} must be finite and within [0.0..=1.0]."
        )));
    }
    Ok(())
}

fn check_wait(value: u64, max: u64, label: &str) -> Result<()> {
    if value > max {
        return Err(AegisError::invalid_input(format!(
            "{label} ({value} ms) exceeds maximum of {max} ms."
        )));
    }
    Ok(())
}

fn next_tid(counter: &mut i32) -> i32 {
    let tid = *counter;
    *counter = if tid == i32::MAX { 1 } else { tid + 1 };
    tid
}

/// Deterministic step-by-step cursor over a [`CompiledMacro`].
#[derive(Debug, Clone)]
pub struct MacroStepper {
    compiled: CompiledMacro,
    index: usize,
    aborted: bool,
}

impl MacroStepper {
    #[must_use]
    pub fn new(compiled: CompiledMacro) -> Self {
        Self {
            compiled,
            index: 0,
            aborted: false,
        }
    }

    pub fn abort(&mut self) {
        self.aborted = true;
    }

    pub fn next_op(&mut self) -> Option<&CompiledOp> {
        if self.aborted || self.index >= self.compiled.ops.len() {
            return None;
        }
        let op = self.compiled.ops.get(self.index);
        self.index = self.index.saturating_add(1);
        op
    }

    #[must_use]
    pub fn progress(&self) -> MacroProgress {
        let state = if self.aborted {
            MacroRunState::Aborted
        } else if self.index >= self.compiled.ops.len() {
            MacroRunState::Completed
        } else {
            MacroRunState::Running
        };
        MacroProgress {
            program_id: self.compiled.program_id.clone(),
            completed_ops: self.index,
            total_ops: self.compiled.ops.len(),
            state,
        }
    }
}

/// Async macro executor honoring cooperative abort tokens and `WaitForNode` timeouts.
#[derive(Debug, Default, Clone, Copy)]
pub struct MacroRunner;

impl MacroRunner {
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    pub async fn run(
        &self,
        compiled: &CompiledMacro,
        sink: &dyn MacroSink,
        query: &dyn NodeQuery,
        abort: &AbortToken,
    ) -> Result<MacroProgress> {
        let total_ops = compiled.ops.len();
        for (idx, op) in compiled.ops.iter().enumerate() {
            if abort.is_aborted() {
                return Ok(MacroProgress {
                    program_id: compiled.program_id.clone(),
                    completed_ops: idx,
                    total_ops,
                    state: MacroRunState::Aborted,
                });
            }

            match op {
                CompiledOp::Touch { event } => {
                    sink.emit_touch(event.clone()).await?;
                }
                CompiledOp::Key { key_label, pressed } => {
                    sink.emit_key(key_label, *pressed).await?;
                }
                CompiledOp::SleepMs { ms } => {
                    tokio::select! {
                        () = tokio::time::sleep(Duration::from_millis(*ms)) => {}
                        () = abort.cancelled() => {
                            return Ok(MacroProgress {
                                program_id: compiled.program_id.clone(),
                                completed_ops: idx,
                                total_ops,
                                state: MacroRunState::Aborted,
                            });
                        }
                    }
                }
                CompiledOp::WaitForNode {
                    selector,
                    timeout_ms,
                    poll_interval_ms,
                } => {
                    let deadline = Instant::now() + Duration::from_millis(*timeout_ms);
                    loop {
                        if abort.is_aborted() {
                            return Ok(MacroProgress {
                                program_id: compiled.program_id.clone(),
                                completed_ops: idx,
                                total_ops,
                                state: MacroRunState::Aborted,
                            });
                        }
                        if query.node_exists(selector).await? {
                            break;
                        }
                        if Instant::now() >= deadline {
                            return Err(AegisError::new(
                                AegisErrorCode::ADB_TIMEOUT,
                                format!(
                                    "Timed out after {timeout_ms} ms waiting for UI node '{selector}'."
                                ),
                                true,
                                Some(
                                    "Verify the target screen is visible or adjust the selector."
                                        .to_owned(),
                                ),
                            ));
                        }
                        let remaining = deadline.saturating_duration_since(Instant::now());
                        let wait = remaining.min(Duration::from_millis(*poll_interval_ms));
                        tokio::select! {
                            () = tokio::time::sleep(wait) => {}
                            () = abort.cancelled() => {
                                return Ok(MacroProgress {
                                    program_id: compiled.program_id.clone(),
                                    completed_ops: idx,
                                    total_ops,
                                    state: MacroRunState::Aborted,
                                });
                            }
                        }
                    }
                }
            }
        }

        Ok(MacroProgress {
            program_id: compiled.program_id.clone(),
            completed_ops: total_ops,
            total_ops,
            state: MacroRunState::Completed,
        })
    }
}
