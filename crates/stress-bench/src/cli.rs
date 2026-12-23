use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Benchmark suite modes accepted by `--suite`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BenchSuite {
    HostSummary,
    BootResume,
    BalloonIdle,
    Soak,
    MultiInstance,
    ZeroOrphan,
    AiUnload,
    All,
}

impl BenchSuite {
    /// Parses a suite name from CLI input.
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "host-summary" => Ok(Self::HostSummary),
            "boot-resume" => Ok(Self::BootResume),
            "balloon-idle" => Ok(Self::BalloonIdle),
            "soak" => Ok(Self::Soak),
            "multi-instance" => Ok(Self::MultiInstance),
            "zero-orphan" => Ok(Self::ZeroOrphan),
            "ai-unload" => Ok(Self::AiUnload),
            "all" => Ok(Self::All),
            other => Err(format!(
                "Invalid suite '{other}'. Expected one of: host-summary, boot-resume, balloon-idle, soak, multi-instance, zero-orphan, ai-unload, all."
            )),
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::HostSummary => "host-summary",
            Self::BootResume => "boot-resume",
            Self::BalloonIdle => "balloon-idle",
            Self::Soak => "soak",
            Self::MultiInstance => "multi-instance",
            Self::ZeroOrphan => "zero-orphan",
            Self::AiUnload => "ai-unload",
            Self::All => "all",
        }
    }
}

/// Parsed CLI options for `stress-bench`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliArgs {
    pub suite: BenchSuite,
    pub out: PathBuf,
    pub duration_secs: u64,
    pub markdown_out: Option<PathBuf>,
    pub crosvm_path: Option<PathBuf>,
    pub guest_image: Option<PathBuf>,
    pub help: bool,
}

/// Usage string printed for `--help` / `-h`.
pub const USAGE: &str = "\
AegisDroid stress-bench CLI

Usage:
  stress-bench --suite <SUITE> --out <PATH> [OPTIONS]

Suites:
  host-summary | boot-resume | balloon-idle | soak | multi-instance | zero-orphan | ai-unload | all

Options:
  --suite <SUITE>           Suite to execute (required)
  --out <PATH>              Output JSON report path (required)
  --duration-secs <N>       Duration for soak/idle suites in seconds (default: 60)
  --markdown-out <PATH>     Optional Markdown report output path
  --crosvm-path <PATH>      Path to crosvm.exe for Windows WHPX runs
  --guest-image <PATH>      Path to Android composite/disk image for WHPX runs
  -h, --help                Print help
";

/// Parses raw argv (excluding program name) strictly without external CLI crates
/// so workspace `--locked` builds stay compatible with the M1 lockfile.
pub fn parse_args<I, S>(iter: I) -> Result<CliArgs, String>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let items: Vec<String> = iter.into_iter().map(Into::into).collect();
    let mut suite: Option<BenchSuite> = None;
    let mut out: Option<PathBuf> = None;
    let mut duration_secs: u64 = 60;
    let mut markdown_out: Option<PathBuf> = None;
    let mut crosvm_path: Option<PathBuf> = None;
    let mut guest_image: Option<PathBuf> = None;

    let mut i = 0usize;
    while i < items.len() {
        let arg = items[i].as_str();
        if arg == "-h" || arg == "--help" {
            return Ok(CliArgs {
                suite: BenchSuite::HostSummary,
                out: PathBuf::new(),
                duration_secs,
                markdown_out: None,
                crosvm_path: None,
                guest_image: None,
                help: true,
            });
        }

        let (flag, inline_val) = match arg.split_once('=') {
            Some((f, v)) => (f, Some(v.to_owned())),
            None => (arg, None),
        };

        let mut take_value = |name: &str| -> Result<String, String> {
            if let Some(v) = inline_val.clone() {
                if v.is_empty() {
                    return Err(format!("Flag '{name}' requires a non-empty value."));
                }
                return Ok(v);
            }
            i += 1;
            let Some(next) = items.get(i) else {
                return Err(format!("Flag '{name}' requires a value."));
            };
            Ok(next.clone())
        };

        match flag {
            "--suite" => {
                let val = take_value("--suite")?;
                suite = Some(BenchSuite::parse(&val)?);
            }
            "--out" => {
                out = Some(PathBuf::from(take_value("--out")?));
            }
            "--duration-secs" => {
                let val = take_value("--duration-secs")?;
                duration_secs = val
                    .parse::<u64>()
                    .map_err(|_| format!("Invalid --duration-secs value '{val}'."))?;
                if duration_secs == 0 {
                    return Err("--duration-secs must be greater than 0.".to_owned());
                }
            }
            "--markdown-out" => {
                markdown_out = Some(PathBuf::from(take_value("--markdown-out")?));
            }
            "--crosvm-path" => {
                crosvm_path = Some(PathBuf::from(take_value("--crosvm-path")?));
            }
            "--guest-image" => {
                guest_image = Some(PathBuf::from(take_value("--guest-image")?));
            }
            unknown => {
                return Err(format!(
                    "Unknown argument '{unknown}'. Run with --help for usage."
                ));
            }
        }
        i += 1;
    }

    let suite = suite.ok_or_else(|| "Missing required flag --suite.".to_owned())?;
    let out = out.ok_or_else(|| "Missing required flag --out.".to_owned())?;

    Ok(CliArgs {
        suite,
        out,
        duration_secs,
        markdown_out,
        crosvm_path,
        guest_image,
        help: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_flags_and_rejects_invalid_inputs() -> Result<(), String> {
        let parsed = parse_args([
            "--suite",
            "all",
            "--out",
            "out.json",
            "--duration-secs=120",
            "--markdown-out",
            "out.md",
            "--crosvm-path",
            "crosvm.exe",
            "--guest-image",
            "disk.img",
        ])?;
        assert_eq!(parsed.suite, BenchSuite::All);
        assert_eq!(parsed.out, PathBuf::from("out.json"));
        assert_eq!(parsed.duration_secs, 120);
        assert_eq!(parsed.markdown_out, Some(PathBuf::from("out.md")));
        assert_eq!(parsed.crosvm_path, Some(PathBuf::from("crosvm.exe")));
        assert_eq!(parsed.guest_image, Some(PathBuf::from("disk.img")));

        assert!(parse_args(["--suite", "unknown", "--out", "a.json"]).is_err());
        assert!(parse_args(["--suite", "all"]).is_err());
        assert!(parse_args(["--suite", "all", "--out", "a.json", "--bogus"]).is_err());
        assert!(parse_args(["--help"])?.help);
        Ok(())
    }
}
