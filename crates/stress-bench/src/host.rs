use std::path::Path;

use vmm_core::{HostPreflightReport, run_host_preflight};

use crate::report::BenchmarkEnvironment;

/// Collects genuine host OS, CPU, RAM, `/dev/kvm`, and WHPX metadata.
#[must_use]
pub fn collect_environment(
    crosvm_path: Option<&Path>,
) -> (BenchmarkEnvironment, HostPreflightReport) {
    let preflight = run_host_preflight(crosvm_path);

    let os_version = read_os_version(&preflight.os);
    let cpu = read_cpu_model(&preflight.arch);
    let gpu = detect_gpu_label(&preflight);
    let capture_mode = if preflight.whpx_present {
        "windows_whpx_hardware".to_owned()
    } else {
        "linux_ui_and_unit_only".to_owned()
    };

    let env = BenchmarkEnvironment {
        os: std::env::consts::OS.to_owned(),
        os_version,
        cpu,
        cores: preflight.cpu_cores,
        ram_total_mb: preflight.total_ram_mb,
        ram_available_mb: preflight.available_ram_mb,
        gpu,
        kvm_present: preflight.kvm_present,
        whpx_present: preflight.whpx_present,
        capture_mode,
    };
    (env, preflight)
}

fn read_os_version(preflight_os: &str) -> String {
    #[cfg(target_os = "linux")]
    {
        let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease")
            .ok()
            .map(|s| s.trim().to_owned());
        let pretty = std::fs::read_to_string("/etc/os-release")
            .ok()
            .and_then(|s| {
                s.lines()
                    .find_map(|line| line.strip_prefix("PRETTY_NAME="))
                    .map(|val| val.trim_matches('"').to_owned())
            });
        match (pretty, kernel) {
            (Some(p), Some(k)) => format!("{p} (kernel {k})"),
            (None, Some(k)) => format!("kernel {k}"),
            (Some(p), None) => p,
            (None, None) => preflight_os.to_owned(),
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        preflight_os.to_owned()
    }
}

fn read_cpu_model(arch: &str) -> String {
    #[cfg(target_os = "linux")]
    {
        if let Ok(cpuinfo) = std::fs::read_to_string("/proc/cpuinfo") {
            for line in cpuinfo.lines() {
                if let Some(rest) = line.strip_prefix("model name")
                    && let Some((_, val)) = rest.split_once(':')
                {
                    let name = val.trim();
                    if !name.is_empty() {
                        return name.to_owned();
                    }
                }
            }
        }
        arch.to_owned()
    }
    #[cfg(windows)]
    {
        std::env::var("PROCESSOR_IDENTIFIER").unwrap_or_else(|_| arch.to_owned())
    }
    #[cfg(all(not(target_os = "linux"), not(windows)))]
    {
        arch.to_owned()
    }
}

fn detect_gpu_label(preflight: &HostPreflightReport) -> String {
    if preflight.whpx_present {
        if preflight
            .gpu_backend_candidates
            .iter()
            .any(|b| b == "vulkanGfxstream" || b == "dx12Angle")
        {
            "hardware-candidate (query DXGI adapter on live WHPX run)".to_owned()
        } else {
            "software2d".to_owned()
        }
    } else if Path::new("/dev/dri/renderD128").exists() {
        "drm-renderD128 (non-WHPX host)".to_owned()
    } else {
        "software/headless".to_owned()
    }
}
