//! Automated stress-test CLI, host hardware metrics collector, AI unload
//! state-machine verifier, and honest `BenchmarkReport` JSON/Markdown writer.

pub mod cli;
pub mod host;
pub mod report;
pub mod runners;

pub use cli::{BenchSuite, CliArgs, USAGE, parse_args};
pub use host::collect_environment;
pub use report::{
    BENCHMARK_SCHEMA_VERSION, BenchmarkEnvironment, BenchmarkReport, CompetitorComparison,
    CompetitorEntry, MeasuredHostUiMetrics, MetricCell, STATUS_PENDING_WHPX,
    STATUS_UNIT_STATE_MACHINE, STATUS_VERIFIED_WHPX, SuiteExecutionResult, WhpxHypervisorMetrics,
    render_markdown_report,
};
pub use runners::run_cli;
