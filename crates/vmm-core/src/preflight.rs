use std::path::Path;

use serde::{Deserialize, Serialize};

/// Host readiness report returned before guest VM creation or launch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostPreflightReport {
    pub os: String,
    pub arch: String,
    pub whpx_present: bool,
    pub whpx_error: Option<String>,
    pub kvm_present: bool,
    pub error_code: Option<String>,
    pub remediation: Option<String>,
    pub gpu_backend_candidates: Vec<String>,
    pub total_ram_mb: u64,
    pub available_ram_mb: u64,
    pub cpu_cores: u32,
    pub crosvm_path: Option<String>,
    pub crosvm_verified: bool,
}

/// Probes host OS, CPU cores, memory, hypervisor availability, and optional `crosvm` binary path.
#[must_use]
pub fn run_host_preflight(crosvm_candidate: Option<&Path>) -> HostPreflightReport {
    let cpu_cores = std::thread::available_parallelism()
        .map(|n| n.get() as u32)
        .unwrap_or(1);

    let (crosvm_path, crosvm_verified) = match crosvm_candidate {
        Some(path) if path.is_file() => (Some(path.display().to_string()), true),
        Some(path) => (Some(path.display().to_string()), false),
        None => (None, false),
    };

    #[cfg(windows)]
    {
        run_windows_preflight(cpu_cores, crosvm_path, crosvm_verified)
    }

    #[cfg(not(windows))]
    {
        run_non_windows_preflight(cpu_cores, crosvm_path, crosvm_verified)
    }
}

#[cfg(not(windows))]
fn run_non_windows_preflight(
    cpu_cores: u32,
    crosvm_path: Option<String>,
    crosvm_verified: bool,
) -> HostPreflightReport {
    let (total_ram_mb, available_ram_mb) = read_proc_meminfo_mb();
    let kvm_present = Path::new("/dev/kvm").exists();

    let mut gpu_backend_candidates = vec!["software2d".to_owned()];
    if Path::new("/dev/dri/renderD128").exists() {
        gpu_backend_candidates.insert(0, "vulkanGfxstream".to_owned());
    }

    HostPreflightReport {
        os: std::env::consts::OS.to_owned(),
        arch: std::env::consts::ARCH.to_owned(),
        whpx_present: false,
        whpx_error: Some(
            "Windows Hypervisor Platform (WHPX) is only available on Windows 10 22H2+ / Windows 11 x64."
                .to_owned(),
        ),
        kvm_present,
        error_code: Some(crate::error::AegisErrorCode::UNSUPPORTED_PLATFORM.to_owned()),
        remediation: Some(
            "Build and launch AegisDroid on Windows 10 22H2+ or Windows 11 x64 with WHPX enabled \
             to boot Android guests."
                .to_owned(),
        ),
        gpu_backend_candidates,
        total_ram_mb,
        available_ram_mb,
        cpu_cores,
        crosvm_path,
        crosvm_verified,
    }
}

#[cfg(not(windows))]
fn read_proc_meminfo_mb() -> (u64, u64) {
    let Ok(contents) = std::fs::read_to_string("/proc/meminfo") else {
        return (0, 0);
    };
    parse_proc_meminfo_mb(&contents)
}

#[cfg(any(not(windows), test))]
fn parse_proc_meminfo_mb(contents: &str) -> (u64, u64) {
    let mut total_kb = 0u64;
    let mut avail_kb = 0u64;
    for line in contents.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            total_kb = rest
                .split_whitespace()
                .next()
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
        } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
            avail_kb = rest
                .split_whitespace()
                .next()
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
        }
    }
    (total_kb / 1024, avail_kb / 1024)
}

/// Real Windows WHPX preflight probing `WinHvPlatform.dll` dynamically via `LoadLibraryW` +
/// `GetProcAddress("WHvGetCapability")`, memory via `GlobalMemoryStatusEx`, CPU count via
/// `GetNativeSystemInfo`, and Windows build number via registry `CurrentBuildNumber`.
///
/// Loading `WinHvPlatform.dll` dynamically avoids loader crashes on older Windows installs
/// where the WHPX feature is disabled.
///
/// NOTE: MSVC CI verification required.
#[cfg(windows)]
fn run_windows_preflight(
    fallback_cores: u32,
    crosvm_path: Option<String>,
    crosvm_verified: bool,
) -> HostPreflightReport {
    use windows_sys::Win32::Foundation::FreeLibrary;
    use windows_sys::Win32::System::Hypervisor::{
        WHV_CAPABILITY, WHV_CAPABILITY_CODE, WHvCapabilityCodeHypervisorPresent,
    };
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows_sys::Win32::System::SystemInformation::{
        GetNativeSystemInfo, GlobalMemoryStatusEx, MEMORYSTATUSEX, SYSTEM_INFO,
    };

    type WHvGetCapabilityFn = unsafe extern "system" fn(
        capabilitycode: WHV_CAPABILITY_CODE,
        capabilitybuffer: *mut core::ffi::c_void,
        capabilitybuffersizeinbytes: u32,
        writtensizeinbytes: *mut u32,
    ) -> i32;

    let mut mem = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..unsafe { std::mem::zeroed() }
    };
    // SAFETY: `mem.dwLength` is initialized to the exact struct size.
    let (total_ram_mb, available_ram_mb) = if unsafe { GlobalMemoryStatusEx(&mut mem) } != 0 {
        (
            mem.ullTotalPhys / (1024 * 1024),
            mem.ullAvailPhys / (1024 * 1024),
        )
    } else {
        (0, 0)
    };

    let mut sys_info: SYSTEM_INFO = unsafe { std::mem::zeroed() };
    // SAFETY: valid mutable pointer to `SYSTEM_INFO`.
    unsafe { GetNativeSystemInfo(&mut sys_info) };
    let cpu_cores = if sys_info.dwNumberOfProcessors > 0 {
        sys_info.dwNumberOfProcessors
    } else {
        fallback_cores
    };

    let dll_name: Vec<u16> = "WinHvPlatform.dll\0".encode_utf16().collect();
    let (whpx_present, whpx_error) = unsafe {
        let module = LoadLibraryW(dll_name.as_ptr());
        if module.is_null() {
            (
                false,
                Some(
                    "WinHvPlatform.dll could not be loaded (WHPX feature not installed)."
                        .to_owned(),
                ),
            )
        } else {
            let proc = GetProcAddress(module, c"WHvGetCapability".as_ptr().cast());
            let outcome = match proc {
                None => (
                    false,
                    Some("WHvGetCapability export missing in WinHvPlatform.dll.".to_owned()),
                ),
                Some(fp) => {
                    let whv_get_cap: WHvGetCapabilityFn = std::mem::transmute(fp);
                    let mut cap: WHV_CAPABILITY = std::mem::zeroed();
                    let mut written = 0u32;
                    let hr = whv_get_cap(
                        WHvCapabilityCodeHypervisorPresent,
                        (&mut cap as *mut WHV_CAPABILITY).cast(),
                        std::mem::size_of::<WHV_CAPABILITY>() as u32,
                        &mut written,
                    );
                    if hr >= 0 && cap.HypervisorPresent != 0 {
                        (true, None)
                    } else if hr >= 0 {
                        (
                            false,
                            Some("WHPX reported HypervisorPresent=false.".to_owned()),
                        )
                    } else {
                        (
                            false,
                            Some(format!(
                                "WHvGetCapability failed with HRESULT 0x{:08x}.",
                                hr as u32
                            )),
                        )
                    }
                }
            };
            FreeLibrary(module);
            outcome
        }
    };

    let build_number = read_windows_build_number();
    let os_label = match build_number {
        Some(n) => format!("windows (build {n})"),
        None => "windows".to_owned(),
    };

    let (error_code, remediation) = if whpx_present {
        (None, None)
    } else {
        (
            Some(crate::error::AegisErrorCode::WHPX_UNAVAILABLE.to_owned()),
            Some(
                "Enable Windows Hypervisor Platform via 'Turn Windows features on or off' or run \
                 `dism /online /enable-feature /featurename:HypervisorPlatform /all`, enable \
                 VT-x/AMD-V in BIOS/UEFI, and reboot."
                    .to_owned(),
            ),
        )
    };

    HostPreflightReport {
        os: os_label,
        arch: std::env::consts::ARCH.to_owned(),
        whpx_present,
        whpx_error,
        kvm_present: false,
        error_code,
        remediation,
        gpu_backend_candidates: vec![
            "software2d".to_owned(),
            "dx12Angle".to_owned(),
            "vulkanGfxstream".to_owned(),
        ],
        total_ram_mb,
        available_ram_mb,
        cpu_cores,
        crosvm_path,
        crosvm_verified,
    }
}

#[cfg(windows)]
fn read_windows_build_number() -> Option<u32> {
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};

    let subkey: Vec<u16> = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\0"
        .encode_utf16()
        .collect();
    let value: Vec<u16> = "CurrentBuildNumber\0".encode_utf16().collect();
    let mut buf = [0u16; 32];
    let mut size = (buf.len() * std::mem::size_of::<u16>()) as u32;
    // SAFETY: valid null-terminated UTF-16 key/value names and bounded output buffer.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            subkey.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if status != 0 {
        return None;
    }
    let len = (size as usize) / std::mem::size_of::<u16>();
    let text = String::from_utf16_lossy(&buf[..len.min(buf.len())]);
    text.trim_end_matches('\0').trim().parse::<u32>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_proc_meminfo_values_to_mib() {
        let sample = "\
MemTotal:       16384000 kB
MemFree:         2048000 kB
MemAvailable:   12288000 kB
";
        assert_eq!(parse_proc_meminfo_mb(sample), (16_000, 12_000));
    }

    #[cfg(not(windows))]
    #[test]
    fn linux_preflight_honestly_reports_no_whpx() {
        let report = run_host_preflight(None);
        assert!(!report.whpx_present);
        assert_eq!(
            report.error_code.as_deref(),
            Some(crate::error::AegisErrorCode::UNSUPPORTED_PLATFORM)
        );
        assert!(report.cpu_cores >= 1);
        assert!(report.remediation.is_some());
    }
}
