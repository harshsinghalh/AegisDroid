use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use tokio_util::sync::CancellationToken;
use vmm_core::error::Result;

use crate::types::{
    AiBackendKind, AiRuntimeStatus, DEFAULT_IDLE_UNLOAD_MINUTES, EngineState,
    sanitize_idle_unload_minutes,
};

/// Injectable monotonic/wall clock source for deterministic idle-unload testing.
pub trait Clock: Send + Sync {
    fn now_secs(&self) -> u64;
}

/// Real system clock backed by `SystemTime::UNIX_EPOCH`.
#[derive(Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_secs(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }
}

/// Deterministic test clock driven manually by tests and `stress-bench`.
#[derive(Debug, Default)]
pub struct ManualClock {
    now: AtomicU64,
}

impl ManualClock {
    #[must_use]
    pub fn new(initial_secs: u64) -> Self {
        Self {
            now: AtomicU64::new(initial_secs),
        }
    }

    pub fn advance_secs(&self, delta: u64) -> u64 {
        self.now.fetch_add(delta, Ordering::SeqCst) + delta
    }

    pub fn set_secs(&self, secs: u64) {
        self.now.store(secs, Ordering::SeqCst);
    }
}

impl Clock for ManualClock {
    fn now_secs(&self) -> u64 {
        self.now.load(Ordering::SeqCst)
    }
}

/// Async hook called when releasing model memory (e.g., terminating `llama-server`
/// or sending Ollama `keep_alive: 0`).
#[async_trait]
pub trait AiBackendLifecycle: Send + Sync {
    async fn unload_model(&self, model_id: &str) -> Result<()>;
}

/// Scoped token guarding an in-flight model load against stale completion after `sleep_ai()`.
#[derive(Debug, Clone)]
pub struct LoadTicket {
    pub model_id: String,
    pub generation: u64,
    pub cancel: CancellationToken,
}

/// Race-safe idle auto-unload and instant `"Sleep AI"` state machine.
pub struct IdleUnloadManager {
    clock: Arc<dyn Clock>,
    idle_unload_minutes: u32,
    state: EngineState,
    active_backend: Option<AiBackendKind>,
    active_model: Option<String>,
    estimated_memory_mb: u64,
    last_activity_secs: u64,
    generation: u64,
    in_flight_cancel: Option<CancellationToken>,
    last_error: Option<String>,
    sleep_count: u64,
}

impl IdleUnloadManager {
    /// Creates a sleeping manager with sanitized idle timeout (default `15` min).
    #[must_use]
    pub fn new(clock: Arc<dyn Clock>, raw_idle_minutes: i64) -> Self {
        let now = clock.now_secs();
        Self {
            clock,
            idle_unload_minutes: sanitize_idle_unload_minutes(raw_idle_minutes),
            state: EngineState::Sleeping,
            active_backend: None,
            active_model: None,
            estimated_memory_mb: 0,
            last_activity_secs: now,
            generation: 0,
            in_flight_cancel: None,
            last_error: None,
            sleep_count: 0,
        }
    }

    /// Creates a manager using [`SystemClock`] and default `15` min idle timeout.
    #[must_use]
    pub fn with_default_clock() -> Self {
        Self::new(
            Arc::new(SystemClock),
            i64::from(DEFAULT_IDLE_UNLOAD_MINUTES),
        )
    }

    /// Updates and sanitizes the idle unload preset (`[5, 15, 30, 60, 240]`, invalid -> `15`).
    pub fn set_idle_unload_minutes(&mut self, raw_minutes: i64) -> u32 {
        self.idle_unload_minutes = sanitize_idle_unload_minutes(raw_minutes);
        self.idle_unload_minutes
    }

    #[must_use]
    pub fn idle_unload_minutes(&self) -> u32 {
        self.idle_unload_minutes
    }

    #[must_use]
    pub fn state(&self) -> &EngineState {
        &self.state
    }

    #[must_use]
    pub fn estimated_memory_mb(&self) -> u64 {
        self.estimated_memory_mb
    }

    #[must_use]
    pub fn sleep_count(&self) -> u64 {
        self.sleep_count
    }

    /// Begins a model load, issuing a generation-scoped [`LoadTicket`].
    pub fn begin_load(
        &mut self,
        backend: AiBackendKind,
        model_id: impl Into<String>,
    ) -> LoadTicket {
        if let Some(prev) = self.in_flight_cancel.take() {
            prev.cancel();
        }
        self.generation = self.generation.wrapping_add(1);
        let model = model_id.into();
        let cancel = CancellationToken::new();
        self.active_backend = Some(backend);
        self.active_model = Some(model.clone());
        self.state = EngineState::Loading {
            model_id: model.clone(),
        };
        self.last_error = None;
        self.last_activity_secs = self.clock.now_secs();
        self.in_flight_cancel = Some(cancel.clone());
        LoadTicket {
            model_id: model,
            generation: self.generation,
            cancel,
        }
    }

    /// Attempts to commit a completed load. Returns `false` if a newer load or `sleep_ai()`
    /// superseded `ticket`, preventing stale completions from waking the runtime.
    pub fn finish_load(&mut self, ticket: &LoadTicket, estimated_memory_mb: u64) -> bool {
        if ticket.generation != self.generation || ticket.cancel.is_cancelled() {
            return false;
        }
        if self.active_model.as_deref() != Some(ticket.model_id.as_str()) {
            return false;
        }
        self.in_flight_cancel = None;
        self.state = EngineState::Ready {
            model_id: ticket.model_id.clone(),
        };
        self.estimated_memory_mb = estimated_memory_mb;
        self.last_activity_secs = self.clock.now_secs();
        self.last_error = None;
        true
    }

    /// Records a scoped error if `ticket` is still current.
    pub fn fail_load(
        &mut self,
        ticket: &LoadTicket,
        code: impl Into<String>,
        message: impl Into<String>,
    ) -> bool {
        if ticket.generation != self.generation || ticket.cancel.is_cancelled() {
            return false;
        }
        self.in_flight_cancel = None;
        let msg = message.into();
        self.last_error = Some(msg.clone());
        self.estimated_memory_mb = 0;
        self.state = EngineState::Error {
            model_id: Some(ticket.model_id.clone()),
            code: code.into(),
            message: msg,
        };
        true
    }

    /// Marks the active ready model as streaming and returns a cancel token tied to `sleep_ai()`.
    pub fn begin_streaming(&mut self) -> Option<CancellationToken> {
        let model = self.active_model.clone()?;
        if !matches!(self.state, EngineState::Ready { .. }) {
            return None;
        }
        let cancel = CancellationToken::new();
        self.state = EngineState::Streaming { model_id: model };
        self.last_activity_secs = self.clock.now_secs();
        self.in_flight_cancel = Some(cancel.clone());
        Some(cancel)
    }

    /// Returns from streaming to ready when the generation still matches.
    pub fn finish_streaming(&mut self, generation_hint: u64) {
        if generation_hint != self.generation {
            return;
        }
        if let EngineState::Streaming { model_id } = &self.state {
            self.state = EngineState::Ready {
                model_id: model_id.clone(),
            };
            self.in_flight_cancel = None;
            self.last_activity_secs = self.clock.now_secs();
        }
    }

    #[must_use]
    pub fn current_generation(&self) -> u64 {
        self.generation
    }

    /// Records user or inference activity, resetting the idle countdown.
    pub fn touch_activity(&mut self) {
        self.last_activity_secs = self.clock.now_secs();
    }

    #[must_use]
    pub fn idle_seconds(&self) -> u64 {
        if matches!(self.state, EngineState::Sleeping) {
            return 0;
        }
        self.clock
            .now_secs()
            .saturating_sub(self.last_activity_secs)
    }

    #[must_use]
    pub fn unload_in_seconds(&self) -> u64 {
        if !matches!(self.state, EngineState::Ready { .. }) {
            return 0;
        }
        let threshold = u64::from(self.idle_unload_minutes).saturating_mul(60);
        threshold.saturating_sub(self.idle_seconds())
    }

    /// Builds a serializable IPC status snapshot.
    #[must_use]
    pub fn status(
        &self,
        detected_endpoints: Vec<crate::types::DetectedEndpoint>,
    ) -> AiRuntimeStatus {
        AiRuntimeStatus {
            state: self.state.summary_state(),
            scoped_state: self.state.clone(),
            active_backend: self.active_backend,
            active_model: self.active_model.clone(),
            idle_seconds: self.idle_seconds(),
            unload_in_seconds: self.unload_in_seconds(),
            estimated_memory_mb: self.estimated_memory_mb,
            idle_unload_minutes: self.idle_unload_minutes,
            last_error: self.last_error.clone(),
            detected_endpoints,
        }
    }

    /// Unloads the active model if the idle timer has expired while in `Ready`.
    /// Returns `Ok(true)` if an unload occurred.
    pub async fn check_idle_unload(&mut self, backend: &dyn AiBackendLifecycle) -> Result<bool> {
        if !matches!(self.state, EngineState::Ready { .. }) {
            return Ok(false);
        }
        let threshold = u64::from(self.idle_unload_minutes).saturating_mul(60);
        if self.idle_seconds() < threshold {
            return Ok(false);
        }
        self.sleep_ai(backend).await?;
        Ok(true)
    }

    /// Immediately cancels any in-flight load/stream, resets state to `Sleeping` (`0 MB`),
    /// increments generation to block stale completions, and requests backend unload.
    pub async fn sleep_ai(&mut self, backend: &dyn AiBackendLifecycle) -> Result<()> {
        self.generation = self.generation.wrapping_add(1);
        if let Some(token) = self.in_flight_cancel.take() {
            token.cancel();
        }
        let prev_model = self.active_model.take();
        self.active_backend = None;
        self.estimated_memory_mb = 0;
        self.last_error = None;
        self.state = EngineState::Sleeping;
        self.last_activity_secs = self.clock.now_secs();
        self.sleep_count = self.sleep_count.saturating_add(1);

        if let Some(model_id) = prev_model {
            backend.unload_model(&model_id).await?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct RecordingLifecycle {
        unloaded: Mutex<Vec<String>>,
    }

    #[async_trait]
    impl AiBackendLifecycle for RecordingLifecycle {
        async fn unload_model(&self, model_id: &str) -> Result<()> {
            if let Ok(mut guard) = self.unloaded.lock() {
                guard.push(model_id.to_owned());
            }
            Ok(())
        }
    }

    #[tokio::test]
    async fn idle_unload_triggers_at_exact_timeout_and_blocks_stale_load()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let clock = Arc::new(ManualClock::new(1_000));
        let lifecycle = RecordingLifecycle {
            unloaded: Mutex::new(Vec::new()),
        };
        let mut mgr = IdleUnloadManager::new(clock.clone(), 15);

        let ticket = mgr.begin_load(AiBackendKind::ManagedLlamaServer, "qwen2.5:3b");
        assert!(mgr.finish_load(&ticket, 2048));
        assert_eq!(mgr.estimated_memory_mb(), 2048);

        clock.advance_secs(15 * 60 - 1);
        assert!(!mgr.check_idle_unload(&lifecycle).await?);
        assert_eq!(mgr.unload_in_seconds(), 1);

        clock.advance_secs(1);
        assert!(mgr.check_idle_unload(&lifecycle).await?);
        assert_eq!(mgr.state(), &EngineState::Sleeping);
        assert_eq!(mgr.estimated_memory_mb(), 0);

        // Stale load completion after sleep must be rejected.
        let stale = mgr.begin_load(AiBackendKind::Ollama, "gemma3:1b");
        mgr.sleep_ai(&lifecycle).await?;
        assert!(stale.cancel.is_cancelled());
        assert!(!mgr.finish_load(&stale, 1024));
        assert_eq!(mgr.state(), &EngineState::Sleeping);

        let unloaded = lifecycle.unloaded.lock().map_err(|_| "mutex poisoned")?;
        assert_eq!(*unloaded, vec!["qwen2.5:3b", "gemma3:1b"]);
        Ok(())
    }
}
