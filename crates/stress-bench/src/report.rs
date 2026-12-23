use serde::{Deserialize, Serialize};

/// Canonical schema version emitted in JSON benchmark reports.
pub const BENCHMARK_SCHEMA_VERSION: &str = "1.0.0";

/// Honest status string used whenever live Windows WHPX hardware metrics are unavailable.
pub const STATUS_PENDING_WHPX: &str = "pending_windows_whpx_hardware";

/// Status string used when all required WHPX suites complete on real hardware.
pub const STATUS_VERIFIED_WHPX: &str = "verified_windows_whpx";

/// Status string for host-side state-machine benchmarks that do not load a live GGUF.
pub const STATUS_UNIT_STATE_MACHINE: &str = "unit_state_machine";

/// Single measured or pending metric entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MetricCell<T> {
    pub value: Option<T>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl<T> MetricCell<T> {
    #[must_use]
    pub fn pending(target: Option<&str>, unit: Option<&str>, note: Option<&str>) -> Self {
        Self {
            value: None,
            target: target.map(ToOwned::to_owned),
            unit: unit.map(ToOwned::to_owned),
            status: STATUS_PENDING_WHPX.to_owned(),
            note: note.map(ToOwned::to_owned),
        }
    }

    #[must_use]
    pub fn measured(
        value: T,
        target: Option<&str>,
        unit: Option<&str>,
        status: &str,
        note: Option<&str>,
    ) -> Self {
        Self {
            value: Some(value),
            target: target.map(ToOwned::to_owned),
            unit: unit.map(ToOwned::to_owned),
            status: status.to_owned(),
            note: note.map(ToOwned::to_owned),
        }
    }
}

/// Host environment snapshot included in [`BenchmarkReport`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BenchmarkEnvironment {
    pub os: String,
    pub os_version: String,
    pub cpu: String,
    pub cores: u32,
    pub ram_total_mb: u64,
    pub ram_available_mb: u64,
    pub gpu: String,
    pub kvm_present: bool,
    pub whpx_present: bool,
    pub capture_mode: String,
}

/// Host UI, CI, and local AI state-machine metrics section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeasuredHostUiMetrics {
    pub chrome_ui_heap_used_mb: MetricCell<f64>,
    pub metallic_btn_mousemove_rerenders: MetricCell<u64>,
    pub liquid_glass_pass_p95_ms: MetricCell<f64>,
    pub sidebar_drag_frame_p95_ms: MetricCell<f64>,
    pub rust_unit_tests_passed: MetricCell<u64>,
    pub parity_cases_passed: MetricCell<u64>,
    pub ai_unload_state_machine_latency_us: MetricCell<f64>,
    pub ai_unload_residual_state_mb: MetricCell<u64>,
}

impl Default for MeasuredHostUiMetrics {
    fn default() -> Self {
        Self {
            chrome_ui_heap_used_mb: MetricCell {
                value: None,
                target: Some("< 120".to_owned()),
                unit: Some("MB".to_owned()),
                status: "not_measured_by_cli".to_owned(),
                note: Some("Populated by scripts/verify-ui.mjs in headless Chrome.".to_owned()),
            },
            metallic_btn_mousemove_rerenders: MetricCell {
                value: None,
                target: Some("0".to_owned()),
                unit: Some("renders".to_owned()),
                status: "not_measured_by_cli".to_owned(),
                note: Some("Populated by scripts/verify-ui.mjs in headless Chrome.".to_owned()),
            },
            liquid_glass_pass_p95_ms: MetricCell {
                value: None,
                target: Some("<= 1.5".to_owned()),
                unit: Some("ms".to_owned()),
                status: "not_measured_by_cli".to_owned(),
                note: Some("Populated by scripts/verify-ui.mjs in headless Chrome.".to_owned()),
            },
            sidebar_drag_frame_p95_ms: MetricCell {
                value: None,
                target: Some("<= 16.67".to_owned()),
                unit: Some("ms".to_owned()),
                status: "not_measured_by_cli".to_owned(),
                note: Some("Populated by scripts/verify-ui.mjs in headless Chrome.".to_owned()),
            },
            rust_unit_tests_passed: MetricCell {
                value: None,
                target: None,
                unit: Some("count".to_owned()),
                status: "not_measured_by_cli".to_owned(),
                note: Some("Populated by cargo test in CI.".to_owned()),
            },
            parity_cases_passed: MetricCell {
                value: None,
                target: None,
                unit: Some("count".to_owned()),
                status: "not_measured_by_cli".to_owned(),
                note: Some("Populated by cargo test parity suites in CI.".to_owned()),
            },
            ai_unload_state_machine_latency_us: MetricCell {
                value: None,
                target: Some("< 1000".to_owned()),
                unit: Some("us".to_owned()),
                status: "not_run".to_owned(),
                note: None,
            },
            ai_unload_residual_state_mb: MetricCell {
                value: None,
                target: Some("0".to_owned()),
                unit: Some("MB".to_owned()),
                status: "not_run".to_owned(),
                note: None,
            },
        }
    }
}

/// Windows WHPX hypervisor metrics section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WhpxHypervisorMetrics {
    pub cold_boot_median5x_ms: MetricCell<f64>,
    pub warm_snapshot_resume_median5x_ms: MetricCell<f64>,
    pub idle_balloon_reclaimed_mb: MetricCell<f64>,
    pub soak_memory_growth_mb: MetricCell<f64>,
    pub multi_instance_boot_ok: MetricCell<bool>,
    pub orphan_processes_after_exit: MetricCell<u64>,
    pub ai_idle_unload_residual_mb: MetricCell<f64>,
}

impl Default for WhpxHypervisorMetrics {
    fn default() -> Self {
        Self {
            cold_boot_median5x_ms: MetricCell::pending(Some("< 6000"), Some("ms"), None),
            warm_snapshot_resume_median5x_ms: MetricCell::pending(Some("< 1500"), Some("ms"), None),
            idle_balloon_reclaimed_mb: MetricCell::pending(
                Some(">= 50% idle reclaim"),
                Some("MB"),
                None,
            ),
            soak_memory_growth_mb: MetricCell::pending(Some("< 50 over 30m"), Some("MB"), None),
            multi_instance_boot_ok: MetricCell::pending(None, None, None),
            orphan_processes_after_exit: MetricCell::pending(Some("0"), Some("count"), None),
            ai_idle_unload_residual_mb: MetricCell::pending(
                Some("~0"),
                Some("MB"),
                Some("Requires live llama-server GGUF process measurement.".to_owned()).as_deref(),
            ),
        }
    }
}

/// Honest placeholder for competitor comparisons.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompetitorEntry {
    pub status: String,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompetitorComparison {
    pub bluestacks5: CompetitorEntry,
}

impl Default for CompetitorComparison {
    fn default() -> Self {
        Self {
            bluestacks5: CompetitorEntry {
                status: STATUS_PENDING_WHPX.to_owned(),
                note: "No fabricated numbers. Populate only from side-by-side runs on identical WHPX hardware.".to_owned(),
            },
        }
    }
}

/// Per-suite execution summary entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SuiteExecutionResult {
    pub suite: String,
    pub status: String,
    pub elapsed_ms: f64,
    pub detail: String,
}

/// Canonical `BenchmarkReport` matching `docs/benchmarks/latest.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BenchmarkReport {
    pub schema_version: String,
    pub generated_at: String,
    pub environment: BenchmarkEnvironment,
    pub status: String,
    pub measured_host_ui_metrics: MeasuredHostUiMetrics,
    pub whpx_hypervisor_metrics: WhpxHypervisorMetrics,
    pub competitor_comparison: CompetitorComparison,
    pub suite_results: Vec<SuiteExecutionResult>,
}

/// Renders a clean, plain-language Markdown report free of AI filler phrasing.
#[must_use]
pub fn render_markdown_report(report: &BenchmarkReport) -> String {
    let env = &report.environment;
    let mut md = String::new();
    md.push_str("# AegisDroid benchmark report\n\n");
    md.push_str(&format!("Generated at `{}`.\n\n", report.generated_at));
    md.push_str(&format!("Overall status: `{}`.\n\n", report.status));

    md.push_str("## Environment\n\n");
    md.push_str("| Field | Value |\n");
    md.push_str("| --- | --- |\n");
    md.push_str(&format!("| OS | `{}` ({}) |\n", env.os, env.os_version));
    md.push_str(&format!("| CPU | {} ({} cores) |\n", env.cpu, env.cores));
    md.push_str(&format!(
        "| RAM | {} MiB total, {} MiB available |\n",
        env.ram_total_mb, env.ram_available_mb
    ));
    md.push_str(&format!("| GPU | {} |\n", env.gpu));
    md.push_str(&format!(
        "| KVM / WHPX | kvm={}, whpx={} |\n",
        env.kvm_present, env.whpx_present
    ));
    md.push_str(&format!("| Capture mode | `{}` |\n\n", env.capture_mode));

    md.push_str("## Measured host metrics\n\n");
    md.push_str("| Metric | Value | Target | Status |\n");
    md.push_str("| --- | --- | --- | --- |\n");
    push_metric_row(
        &mut md,
        "AI unload state machine latency",
        &report
            .measured_host_ui_metrics
            .ai_unload_state_machine_latency_us,
    );
    push_metric_row(
        &mut md,
        "AI unload residual state",
        &report.measured_host_ui_metrics.ai_unload_residual_state_mb,
    );
    md.push_str("\nNote: `unit_state_machine` checks run without loading a live GGUF file in `llama-server`.\n\n");

    md.push_str("## Windows WHPX metrics\n\n");
    md.push_str("| Metric | Value | Target | Status |\n");
    md.push_str("| --- | --- | --- | --- |\n");
    push_metric_row(
        &mut md,
        "Cold boot (5x median)",
        &report.whpx_hypervisor_metrics.cold_boot_median5x_ms,
    );
    push_metric_row(
        &mut md,
        "Warm snapshot resume (5x median)",
        &report
            .whpx_hypervisor_metrics
            .warm_snapshot_resume_median5x_ms,
    );
    push_metric_row(
        &mut md,
        "Idle balloon reclaimed",
        &report.whpx_hypervisor_metrics.idle_balloon_reclaimed_mb,
    );
    push_metric_row(
        &mut md,
        "Soak memory growth",
        &report.whpx_hypervisor_metrics.soak_memory_growth_mb,
    );
    push_metric_row(
        &mut md,
        "Multi-instance boot ok",
        &report.whpx_hypervisor_metrics.multi_instance_boot_ok,
    );
    push_metric_row(
        &mut md,
        "Orphan processes after exit",
        &report.whpx_hypervisor_metrics.orphan_processes_after_exit,
    );
    push_metric_row(
        &mut md,
        "Live AI idle unload residual",
        &report.whpx_hypervisor_metrics.ai_idle_unload_residual_mb,
    );
    md.push('\n');

    md.push_str("## Suite execution log\n\n");
    md.push_str("| Suite | Status | Elapsed ms | Detail |\n");
    md.push_str("| --- | --- | --- | --- |\n");
    for s in &report.suite_results {
        md.push_str(&format!(
            "| `{}` | `{}` | {:.3} | {} |\n",
            s.suite, s.status, s.elapsed_ms, s.detail
        ));
    }
    md.push('\n');

    md.push_str("## Competitor comparison\n\n");
    md.push_str(&format!(
        "BlueStacks 5: `{}`. {}\n",
        report.competitor_comparison.bluestacks5.status,
        report.competitor_comparison.bluestacks5.note
    ));
    md
}

fn push_metric_row<T: std::fmt::Display>(md: &mut String, label: &str, cell: &MetricCell<T>) {
    let val = match (&cell.value, cell.unit.as_deref()) {
        (Some(v), Some(u)) => format!("{v} {u}"),
        (Some(v), None) => format!("{v}"),
        (None, _) => "null".to_owned(),
    };
    let target = cell.target.as_deref().unwrap_or("N/A");
    md.push_str(&format!(
        "| {label} | `{val}` | {target} | `{}` |\n",
        cell.status
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_report_is_honest_and_free_of_banned_words() {
        let report = BenchmarkReport {
            schema_version: BENCHMARK_SCHEMA_VERSION.to_owned(),
            generated_at: "2026-12-23T05:20:00Z".to_owned(),
            environment: BenchmarkEnvironment {
                os: "linux".to_owned(),
                os_version: "kernel 6.18".to_owned(),
                cpu: "test-cpu".to_owned(),
                cores: 4,
                ram_total_mb: 15_360,
                ram_available_mb: 12_000,
                gpu: "software/headless".to_owned(),
                kvm_present: false,
                whpx_present: false,
                capture_mode: "linux_ui_and_unit_only".to_owned(),
            },
            status: STATUS_PENDING_WHPX.to_owned(),
            measured_host_ui_metrics: MeasuredHostUiMetrics::default(),
            whpx_hypervisor_metrics: WhpxHypervisorMetrics::default(),
            competitor_comparison: CompetitorComparison::default(),
            suite_results: vec![SuiteExecutionResult {
                suite: "ai-unload".to_owned(),
                status: STATUS_UNIT_STATE_MACHINE.to_owned(),
                elapsed_ms: 0.42,
                detail: "no live llama-server GGUF loaded".to_owned(),
            }],
        };

        let md = render_markdown_report(&report);
        assert!(md.contains("pending_windows_whpx_hardware"));
        assert!(md.contains("`null`"));
        assert!(md.contains("unit_state_machine"));
        assert!(md.contains("No fabricated numbers"));
        let lower = md.to_ascii_lowercase();
        for banned in [
            "delve",
            "tapestry",
            "testament",
            "seamless",
            "leverage",
            "harness",
            "revolutionary",
            "game-changing",
            "robust",
            "crucial",
            "pivotal",
        ] {
            assert!(
                !lower.contains(banned),
                "banned word '{banned}' in markdown"
            );
        }
    }
}
