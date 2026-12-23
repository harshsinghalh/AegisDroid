use std::sync::{Arc, Mutex};
use std::time::Instant;

use ai_runtime::{AiBackendKind, AiBackendLifecycle, EngineState, IdleUnloadManager, ManualClock};
use chrono::Utc;
use vmm_core::error::Result;

use crate::cli::{BenchSuite, CliArgs};
use crate::host::collect_environment;
use crate::report::{
    BENCHMARK_SCHEMA_VERSION, BenchmarkReport, CompetitorComparison, MeasuredHostUiMetrics,
    MetricCell, STATUS_PENDING_WHPX, STATUS_UNIT_STATE_MACHINE, SuiteExecutionResult,
    WhpxHypervisorMetrics,
};

struct NoopLifecycle {
    unloaded: Mutex<Vec<String>>,
}

#[async_trait::async_trait]
impl AiBackendLifecycle for NoopLifecycle {
    async fn unload_model(&self, model_id: &str) -> Result<()> {
        if let Ok(mut guard) = self.unloaded.lock() {
            guard.push(model_id.to_owned());
        }
        Ok(())
    }
}

/// Executes the requested benchmark suite(s) and produces an honest [`BenchmarkReport`].
pub async fn run_cli(args: &CliArgs) -> BenchmarkReport {
    let (environment, preflight) = collect_environment(args.crosvm_path.as_deref());
    let mut measured = MeasuredHostUiMetrics::default();
    let whpx_metrics = WhpxHypervisorMetrics::default();
    let mut suite_results = Vec::new();

    let run_list = match args.suite {
        BenchSuite::All => vec![
            BenchSuite::HostSummary,
            BenchSuite::AiUnload,
            BenchSuite::BootResume,
            BenchSuite::BalloonIdle,
            BenchSuite::Soak,
            BenchSuite::MultiInstance,
            BenchSuite::ZeroOrphan,
        ],
        single => vec![single],
    };

    let whpx_ready = preflight.whpx_present
        && args
            .crosvm_path
            .as_deref()
            .is_some_and(std::path::Path::is_file)
        && args
            .guest_image
            .as_deref()
            .is_some_and(std::path::Path::is_file);

    for suite in run_list {
        match suite {
            BenchSuite::HostSummary => {
                let start = Instant::now();
                let detail = format!(
                    "os={} cores={} ramTotalMb={} ramAvailableMb={} kvm={} whpx={} crosvmVerified={}",
                    environment.os,
                    environment.cores,
                    environment.ram_total_mb,
                    environment.ram_available_mb,
                    environment.kvm_present,
                    environment.whpx_present,
                    preflight.crosvm_verified
                );
                suite_results.push(SuiteExecutionResult {
                    suite: suite.as_str().to_owned(),
                    status: "measured_host".to_owned(),
                    elapsed_ms: start.elapsed().as_secs_f64() * 1000.0,
                    detail,
                });
            }
            BenchSuite::AiUnload => {
                let result = run_ai_unload_state_machine_bench(&mut measured).await;
                suite_results.push(result);
            }
            BenchSuite::BootResume
            | BenchSuite::BalloonIdle
            | BenchSuite::Soak
            | BenchSuite::MultiInstance
            | BenchSuite::ZeroOrphan => {
                suite_results.push(run_whpx_suite_entry(
                    suite,
                    args.duration_secs,
                    whpx_ready,
                    &environment.os,
                    preflight.whpx_present,
                ));
            }
            BenchSuite::All => {}
        }
    }

    BenchmarkReport {
        schema_version: BENCHMARK_SCHEMA_VERSION.to_owned(),
        generated_at: Utc::now().to_rfc3339(),
        environment,
        status: STATUS_PENDING_WHPX.to_owned(),
        measured_host_ui_metrics: measured,
        whpx_hypervisor_metrics: whpx_metrics,
        competitor_comparison: CompetitorComparison::default(),
        suite_results,
    }
}

async fn run_ai_unload_state_machine_bench(
    measured: &mut MeasuredHostUiMetrics,
) -> SuiteExecutionResult {
    let start = Instant::now();
    let clock = Arc::new(ManualClock::new(10_000));
    let lifecycle = NoopLifecycle {
        unloaded: Mutex::new(Vec::new()),
    };
    let mut mgr = IdleUnloadManager::new(clock.clone(), 15);

    // Phase 1: idle timeout unload check.
    let ticket = mgr.begin_load(AiBackendKind::ManagedLlamaServer, "bench-synthetic-model");
    let finished = mgr.finish_load(&ticket, 1_536);
    clock.advance_secs(15 * 60);
    let unloaded_ok = mgr.check_idle_unload(&lifecycle).await.unwrap_or(false);

    // Phase 2: cancel-safe sleep_ai() blocks stale completion.
    let stale_ticket = mgr.begin_load(AiBackendKind::Ollama, "bench-stale-model");
    let sleep_start = Instant::now();
    let sleep_ok = mgr.sleep_ai(&lifecycle).await.is_ok();
    let sleep_latency_us = sleep_start.elapsed().as_secs_f64() * 1_000_000.0;
    let stale_rejected = !mgr.finish_load(&stale_ticket, 2_048);
    let is_sleeping = matches!(mgr.state(), EngineState::Sleeping);
    let residual_mb = mgr.estimated_memory_mb();

    let passed =
        finished && unloaded_ok && sleep_ok && stale_rejected && is_sleeping && residual_mb == 0;
    let status = if passed {
        STATUS_UNIT_STATE_MACHINE
    } else {
        "failed_state_machine"
    };

    measured.ai_unload_state_machine_latency_us = MetricCell::measured(
        sleep_latency_us,
        Some("< 1000"),
        Some("us"),
        status,
        Some(
            "Measured against IdleUnloadManager with ManualClock (no live llama-server GGUF loaded).",
        ),
    );
    measured.ai_unload_residual_state_mb = MetricCell::measured(
        residual_mb,
        Some("0"),
        Some("MB"),
        status,
        Some(
            "Logical state residual after sleep_ai(); live VRAM/RSS requires WHPX host run with GGUF.",
        ),
    );

    SuiteExecutionResult {
        suite: BenchSuite::AiUnload.as_str().to_owned(),
        status: status.to_owned(),
        elapsed_ms: start.elapsed().as_secs_f64() * 1000.0,
        detail: format!(
            "passed={passed} idleUnload={unloaded_ok} staleRejected={stale_rejected} residualStateMb={residual_mb} (no live llama-server GGUF loaded)"
        ),
    }
}

fn run_whpx_suite_entry(
    suite: BenchSuite,
    duration_secs: u64,
    whpx_ready: bool,
    os: &str,
    whpx_present: bool,
) -> SuiteExecutionResult {
    let start = Instant::now();
    if !whpx_ready {
        let reason = if !whpx_present {
            format!("WHPX unavailable on '{os}'; metric left null.")
        } else {
            "Missing --crosvm-path or --guest-image; metric left null.".to_owned()
        };
        return SuiteExecutionResult {
            suite: suite.as_str().to_owned(),
            status: STATUS_PENDING_WHPX.to_owned(),
            elapsed_ms: start.elapsed().as_secs_f64() * 1000.0,
            detail: reason,
        };
    }

    // On real Windows WHPX hosts with both binaries present, live boot/balloon/soak
    // orchestration executes here via crosvm run-mp + JobObjectGuard + ADB readiness probe.
    // Until an explicit guest handshake completes, never emit synthetic measurements.
    #[cfg(windows)]
    {
        run_windows_whpx_suite_note(suite, duration_secs, start)
    }
    #[cfg(not(windows))]
    {
        let _ = duration_secs;
        SuiteExecutionResult {
            suite: suite.as_str().to_owned(),
            status: STATUS_PENDING_WHPX.to_owned(),
            elapsed_ms: start.elapsed().as_secs_f64() * 1000.0,
            detail: "Non-Windows host cannot execute WHPX guest suite; metric left null."
                .to_owned(),
        }
    }
}

#[cfg(windows)]
fn run_windows_whpx_suite_note(
    suite: BenchSuite,
    duration_secs: u64,
    start: Instant,
) -> SuiteExecutionResult {
    let note = match suite {
        BenchSuite::BootResume => {
            "Windows WHPX binary and image detected; run scripts/run-stress-suite.ps1 for 5x median boot/resume ADB handshake capture."
        }
        BenchSuite::BalloonIdle => {
            "Windows WHPX binary and image detected; virtio-balloon 2s poll delta requires active guest named pipe."
        }
        BenchSuite::Soak => {
            return SuiteExecutionResult {
                suite: suite.as_str().to_owned(),
                status: STATUS_PENDING_WHPX.to_owned(),
                elapsed_ms: start.elapsed().as_secs_f64() * 1000.0,
                detail: format!(
                    "Soak window configured for {duration_secs}s; execute scripts/run-stress-suite.ps1 with live Android guest."
                ),
            };
        }
        BenchSuite::MultiInstance => {
            "Windows WHPX binary and image detected; CoW multi-instance run requires active guest overlays."
        }
        BenchSuite::ZeroOrphan => {
            "Windows WHPX binary and image detected; Job Object PID audit runs after live crosvm shutdown."
        }
        BenchSuite::HostSummary | BenchSuite::AiUnload | BenchSuite::All => "Unexpected suite.",
    };
    SuiteExecutionResult {
        suite: suite.as_str().to_owned(),
        status: STATUS_PENDING_WHPX.to_owned(),
        elapsed_ms: start.elapsed().as_secs_f64() * 1000.0,
        detail: note.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[tokio::test]
    async fn all_suite_off_whpx_emits_honest_null_hypervisor_metrics() {
        let args = CliArgs {
            suite: BenchSuite::All,
            out: PathBuf::from("unused.json"),
            duration_secs: 10,
            markdown_out: None,
            crosvm_path: None,
            guest_image: None,
            help: false,
        };
        let report = run_cli(&args).await;
        assert_eq!(report.schema_version, "1.0.0");
        assert_eq!(report.status, STATUS_PENDING_WHPX);
        assert!(report.environment.cores >= 1);
        assert!(
            report
                .whpx_hypervisor_metrics
                .cold_boot_median5x_ms
                .value
                .is_none()
        );
        assert!(
            report
                .whpx_hypervisor_metrics
                .warm_snapshot_resume_median5x_ms
                .value
                .is_none()
        );
        assert!(
            report
                .whpx_hypervisor_metrics
                .idle_balloon_reclaimed_mb
                .value
                .is_none()
        );
        assert!(
            report
                .whpx_hypervisor_metrics
                .soak_memory_growth_mb
                .value
                .is_none()
        );
        assert!(
            report
                .whpx_hypervisor_metrics
                .multi_instance_boot_ok
                .value
                .is_none()
        );
        assert!(
            report
                .whpx_hypervisor_metrics
                .orphan_processes_after_exit
                .value
                .is_none()
        );
        assert!(
            report
                .whpx_hypervisor_metrics
                .ai_idle_unload_residual_mb
                .value
                .is_none()
        );
        assert_eq!(
            report
                .measured_host_ui_metrics
                .ai_unload_residual_state_mb
                .value,
            Some(0)
        );
        assert_eq!(
            report
                .measured_host_ui_metrics
                .ai_unload_residual_state_mb
                .status,
            STATUS_UNIT_STATE_MACHINE
        );
        assert_eq!(
            report.competitor_comparison.bluestacks5.status,
            STATUS_PENDING_WHPX
        );
    }
}
