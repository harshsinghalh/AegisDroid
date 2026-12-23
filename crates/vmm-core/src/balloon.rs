use std::time::Duration;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::error::Result;

/// Default `virtio-balloon` polling interval in milliseconds (`2000 ms`).
pub const DEFAULT_BALLOON_POLL_MS: u64 = 2_000;

/// Policy governing aggressive idle host-RAM reclamation via `virtio-balloon`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BalloonPolicy {
    pub poll_interval_ms: u64,
    /// Target fraction of total guest RAM to reclaim when idle (`0.0..=0.8`).
    pub idle_target_fraction: f32,
    /// Minimum memory left untouched for the Android guest OS in MiB.
    pub active_floor_mb: u64,
    /// Minimum change in MiB required before issuing a balloon resize (hysteresis).
    pub hysteresis_mb: u64,
    /// Consecutive idle samples required before inflating the balloon aggressively.
    pub idle_ticks_before_reclaim: u32,
}

impl Default for BalloonPolicy {
    fn default() -> Self {
        Self {
            poll_interval_ms: DEFAULT_BALLOON_POLL_MS,
            idle_target_fraction: 0.50,
            active_floor_mb: 1024,
            hysteresis_mb: 64,
            idle_ticks_before_reclaim: 2,
        }
    }
}

/// Guest memory snapshot fed into [`BalloonDaemon`] on each poll tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BalloonObservation {
    pub guest_total_mb: u64,
    pub guest_current_target_mb: u64,
    pub is_idle: bool,
}

/// Telemetry emitted after a balloon policy evaluation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BalloonStats {
    pub guest_total_mb: u64,
    pub target_mb: u64,
    pub reclaimed_mb: u64,
    pub adjusted: bool,
    pub idle_streak: u32,
}

/// Injectable sink sending memory targets to `crosvm balloon` control transport.
#[async_trait]
pub trait BalloonTargetSink: Send + Sync {
    async fn observe(&self) -> Result<BalloonObservation>;
    async fn set_balloon_target_mb(&self, target_mb: u64) -> Result<()>;
}

/// Periodic `virtio-balloon` reclamation loop supporting cancellation and immediate reclaim.
#[derive(Debug, Clone)]
pub struct BalloonDaemon {
    policy: BalloonPolicy,
    idle_streak: u32,
}

impl BalloonDaemon {
    #[must_use]
    pub fn new(policy: BalloonPolicy) -> Self {
        Self {
            policy,
            idle_streak: 0,
        }
    }

    #[must_use]
    pub fn policy(&self) -> &BalloonPolicy {
        &self.policy
    }

    /// Computes desired guest RAM target (in MiB) given current observation.
    #[must_use]
    pub fn compute_target_mb(&self, obs: BalloonObservation, force_reclaim: bool) -> u64 {
        let floor = self.policy.active_floor_mb.min(obs.guest_total_mb);
        let should_reclaim = force_reclaim
            || (obs.is_idle && self.idle_streak >= self.policy.idle_ticks_before_reclaim);
        if should_reclaim {
            let fraction = f64::from(self.policy.idle_target_fraction.clamp(0.0, 0.8));
            let reclaimable = ((obs.guest_total_mb as f64) * fraction).round() as u64;
            obs.guest_total_mb.saturating_sub(reclaimable).max(floor)
        } else {
            obs.guest_total_mb
        }
    }

    /// Executes one poll iteration against `sink`.
    pub async fn tick(
        &mut self,
        sink: &dyn BalloonTargetSink,
        force_reclaim: bool,
    ) -> Result<BalloonStats> {
        let obs = sink.observe().await?;
        if obs.is_idle {
            self.idle_streak = self.idle_streak.saturating_add(1);
        } else {
            self.idle_streak = 0;
        }

        let desired = self.compute_target_mb(obs, force_reclaim);
        let delta = desired.abs_diff(obs.guest_current_target_mb);
        let adjusted = if force_reclaim {
            desired != obs.guest_current_target_mb
        } else {
            delta >= self.policy.hysteresis_mb
        };

        if adjusted {
            sink.set_balloon_target_mb(desired).await?;
        }

        let applied = if adjusted {
            desired
        } else {
            obs.guest_current_target_mb
        };

        Ok(BalloonStats {
            guest_total_mb: obs.guest_total_mb,
            target_mb: applied,
            reclaimed_mb: obs.guest_total_mb.saturating_sub(applied),
            adjusted,
            idle_streak: self.idle_streak,
        })
    }

    /// Runs the polling daemon until `cancel` is triggered.
    pub async fn run_until_cancelled(
        &mut self,
        sink: &dyn BalloonTargetSink,
        cancel: CancellationToken,
    ) -> Result<Vec<BalloonStats>> {
        let interval = Duration::from_millis(self.policy.poll_interval_ms.max(10));
        let mut history = Vec::new();
        loop {
            tokio::select! {
                () = cancel.cancelled() => break,
                () = tokio::time::sleep(interval) => {
                    let stats = self.tick(sink, false).await?;
                    history.push(stats);
                }
            }
        }
        Ok(history)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    struct MockSink {
        obs: Mutex<BalloonObservation>,
        writes: Mutex<Vec<u64>>,
    }

    #[async_trait]
    impl BalloonTargetSink for MockSink {
        async fn observe(&self) -> Result<BalloonObservation> {
            let guard = self
                .obs
                .lock()
                .map_err(|_| crate::error::AegisError::process_failed("lock poisoned"))?;
            Ok(*guard)
        }

        async fn set_balloon_target_mb(&self, target_mb: u64) -> Result<()> {
            let mut obs = self
                .obs
                .lock()
                .map_err(|_| crate::error::AegisError::process_failed("lock poisoned"))?;
            obs.guest_current_target_mb = target_mb;
            let mut writes = self
                .writes
                .lock()
                .map_err(|_| crate::error::AegisError::process_failed("lock poisoned"))?;
            writes.push(target_mb);
            Ok(())
        }
    }

    #[tokio::test]
    async fn daemon_reclaims_after_idle_streak_and_respects_floor_and_cancel()
    -> std::result::Result<(), crate::error::AegisError> {
        let sink = Arc::new(MockSink {
            obs: Mutex::new(BalloonObservation {
                guest_total_mb: 4096,
                guest_current_target_mb: 4096,
                is_idle: true,
            }),
            writes: Mutex::new(Vec::new()),
        });
        let policy = BalloonPolicy {
            poll_interval_ms: 15,
            idle_target_fraction: 0.50,
            active_floor_mb: 1536,
            hysteresis_mb: 64,
            idle_ticks_before_reclaim: 2,
        };
        let mut daemon = BalloonDaemon::new(policy);

        let first = daemon.tick(sink.as_ref(), false).await?;
        assert!(!first.adjusted, "first idle tick should wait for streak");
        let second = daemon.tick(sink.as_ref(), false).await?;
        assert!(second.adjusted);
        assert_eq!(second.target_mb, 2048);
        assert_eq!(second.reclaimed_mb, 2048);

        // Floor clamping check when fraction would drop below active_floor_mb.
        let floor_daemon = BalloonDaemon::new(BalloonPolicy {
            idle_target_fraction: 0.80,
            active_floor_mb: 1536,
            ..BalloonPolicy::default()
        });
        let clamped = floor_daemon.compute_target_mb(
            BalloonObservation {
                guest_total_mb: 4096,
                guest_current_target_mb: 4096,
                is_idle: true,
            },
            true,
        );
        assert_eq!(clamped, 1536);

        // Verify cooperative cancellation exits promptly.
        let token = CancellationToken::new();
        let stopper = token.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(25)).await;
            stopper.cancel();
        });
        let _ = daemon.run_until_cancelled(sink.as_ref(), token).await?;
        Ok(())
    }
}
