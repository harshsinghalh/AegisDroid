use std::path::PathBuf;

use display_bridge::{GraphicsMode, RefreshRate};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::{AegisError, Result};

/// Runtime lifecycle states matching TypeScript `VmLifecycleState`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum VmLifecycleState {
    #[default]
    Stopped,
    Starting,
    Running,
    Suspended,
    Stopping,
    Error,
}

/// Configuration for a single Android emulator instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VmInstanceConfig {
    pub id: Uuid,
    pub name: String,
    pub android_image_id: String,
    pub cpu_cores: u32,
    pub memory_mb: u64,
    pub resolution: (u32, u32),
    pub refresh_hz: RefreshRate,
    pub graphics_mode: GraphicsMode,
    pub balloon_enabled: bool,
    pub shared_dir: Option<PathBuf>,
}

/// Runtime state snapshot serialized over IPC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VmInstanceState {
    pub id: Uuid,
    pub name: String,
    pub state: VmLifecycleState,
    pub pid: Option<u32>,
    pub adb_port: u16,
    pub control_pipe: Option<String>,
    pub guest_ram_allocated_mb: u64,
    pub guest_ram_balloon_reclaimed_mb: u64,
    pub snapshot_count: u32,
    pub uptime_secs: u64,
}

/// Two-way virtio-console port mapped to a Windows named pipe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VirtioConsoleSpec {
    pub name: String,
    pub pipe_path: String,
}

/// Fully constructed `crosvm` invocation spec.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrosvmCommandSpec {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub control_pipe: String,
    pub consoles: Vec<VirtioConsoleSpec>,
    pub ignored_shared_dir_on_windows: bool,
}

/// Builder enforcing `serapis`-verified Windows `crosvm run-mp` invariants.
#[derive(Debug, Clone)]
pub struct CrosvmCommandBuilder {
    crosvm_exe: PathBuf,
    config: VmInstanceConfig,
    disk_path: Option<PathBuf>,
    kernel_path: Option<PathBuf>,
    initrd_path: Option<PathBuf>,
    kernel_params: Vec<String>,
    vsock_cid: Option<u32>,
    allow_gfxstream_opt_in: bool,
    consoles: Vec<VirtioConsoleSpec>,
    control_pipe_override: Option<String>,
}

impl CrosvmCommandBuilder {
    /// Creates a builder targeting `crosvm_exe` and `config`.
    #[must_use]
    pub fn new(crosvm_exe: PathBuf, config: VmInstanceConfig) -> Self {
        Self {
            crosvm_exe,
            config,
            disk_path: None,
            kernel_path: None,
            initrd_path: None,
            kernel_params: Vec::new(),
            vsock_cid: Some(3),
            allow_gfxstream_opt_in: false,
            consoles: Vec::new(),
            control_pipe_override: None,
        }
    }

    #[must_use]
    pub fn disk_image(mut self, path: PathBuf) -> Self {
        self.disk_path = Some(path);
        self
    }

    #[must_use]
    pub fn kernel(mut self, path: PathBuf) -> Self {
        self.kernel_path = Some(path);
        self
    }

    #[must_use]
    pub fn initrd(mut self, path: PathBuf) -> Self {
        self.initrd_path = Some(path);
        self
    }

    #[must_use]
    pub fn kernel_param(mut self, param: impl Into<String>) -> Self {
        self.kernel_params.push(param.into());
        self
    }

    #[must_use]
    pub fn vsock_cid(mut self, cid: u32) -> Self {
        self.vsock_cid = Some(cid);
        self
    }

    /// Explicitly opts into `backend=gfxstream` when the Windows build includes
    /// external `gfxstream_backend.lib` and `aemu`. Defaults to `backend=2d`.
    #[must_use]
    pub fn allow_gfxstream_opt_in(mut self, enabled: bool) -> Self {
        self.allow_gfxstream_opt_in = enabled;
        self
    }

    #[must_use]
    pub fn add_console(mut self, name: impl Into<String>) -> Self {
        let port_name = name.into();
        let pipe_path = format!(r"\\.\pipe\aegisdroid-{}-{port_name}", self.config.id);
        self.consoles.push(VirtioConsoleSpec {
            name: port_name,
            pipe_path,
        });
        self
    }

    #[must_use]
    pub fn control_pipe(mut self, pipe: impl Into<String>) -> Self {
        self.control_pipe_override = Some(pipe.into());
        self
    }

    /// Builds and validates the Windows `crosvm run-mp` command line.
    ///
    /// Invariants enforced:
    /// - Uses `run-mp` subcommand (never bare `run` with `--block`).
    /// - Passes `--hypervisor whpx`.
    /// - Places all `--block` devices before virtio-console devices (`b/171215421`).
    /// - Uses `\\.\pipe\...` for `--socket` and `type=namedpipe` virtio-consoles.
    /// - Omits `--virtio-snd`, `--shared-dir`, and `--net slirp` on Windows.
    /// - Places guest kernel path as the final positional argument (never `--kernel`).
    pub fn build_windows(self) -> Result<CrosvmCommandSpec> {
        if self.config.cpu_cores == 0 {
            return Err(AegisError::invalid_input("cpu_cores must be >= 1"));
        }
        if self.config.memory_mb < 256 {
            return Err(AegisError::invalid_input("memory_mb must be >= 256"));
        }
        let (width, height) = self.config.resolution;
        if width == 0 || height == 0 {
            return Err(AegisError::invalid_input(
                "resolution dimensions must be > 0",
            ));
        }

        let control_pipe = self
            .control_pipe_override
            .unwrap_or_else(|| format!(r"\\.\pipe\aegisdroid-{}-crosvm", self.config.id));

        let mut args = vec![
            "run-mp".to_owned(),
            "--hypervisor".to_owned(),
            "whpx".to_owned(),
            "--cpus".to_owned(),
            self.config.cpu_cores.to_string(),
            "--mem".to_owned(),
            self.config.memory_mb.to_string(),
            "--socket".to_owned(),
            control_pipe.clone(),
        ];

        // Windows crosvm requires block devices to precede virtio-console devices.
        if let Some(disk) = &self.disk_path {
            args.push("--block".to_owned());
            args.push(format!("path={},direct=false", disk.display()));
        }

        // Two-way consoles use Windows named pipes (crosvm is server, host is client).
        for console in &self.consoles {
            args.push("--serial".to_owned());
            args.push(format!(
                "type=namedpipe,hardware=virtio-console,path={}",
                console.pipe_path
            ));
        }

        if let Some(cid) = self.vsock_cid {
            args.push("--vsock".to_owned());
            args.push(format!("cid={cid}"));
        }

        if self.config.balloon_enabled {
            args.push("--balloon".to_owned());
        }

        let gpu_backend = match self.config.graphics_mode {
            GraphicsMode::VulkanGfxstream if self.allow_gfxstream_opt_in => "gfxstream",
            GraphicsMode::Auto | GraphicsMode::Dx12Angle | GraphicsMode::Software2d => "2d",
            GraphicsMode::VulkanGfxstream => "2d",
        };
        args.push("--gpu".to_owned());
        args.push(format!(
            "backend={gpu_backend},displays=[{{mode=windowed[{width},{height}],dpi=[320,320]}}]"
        ));

        args.push("--display-window-keyboard".to_owned());
        args.push("--display-window-mouse".to_owned());
        args.push("--input".to_owned());
        args.push("multi-touch[path=display]".to_owned());

        if let Some(initrd) = &self.initrd_path {
            args.push("--initrd".to_owned());
            args.push(initrd.display().to_string());
        }

        if !self.kernel_params.is_empty() {
            args.push("--params".to_owned());
            args.push(self.kernel_params.join(" "));
        }

        // Note: intentionally omit `--virtio-snd`, `--shared-dir`, and `--net slirp` on Windows.
        let ignored_shared_dir_on_windows = self.config.shared_dir.is_some();

        if let Some(kernel) = &self.kernel_path {
            args.push(kernel.display().to_string());
        }

        validate_windows_argv(&args)?;

        Ok(CrosvmCommandSpec {
            program: self.crosvm_exe,
            args,
            control_pipe,
            consoles: self.consoles,
            ignored_shared_dir_on_windows,
        })
    }
}

/// Rejects known-broken or Unix-only Windows `crosvm` flags and ordering bugs.
pub fn validate_windows_argv(args: &[String]) -> Result<()> {
    let subcmd = args.first().map(String::as_str).unwrap_or("");
    let has_block = args
        .iter()
        .any(|a| a == "--block" || a.starts_with("--block="));
    if has_block && subcmd != "run-mp" {
        return Err(AegisError::invalid_input(format!(
            "Windows crosvm with --block must use 'run-mp' subcommand (got '{subcmd}')."
        )));
    }

    let mut first_serial_idx: Option<usize> = None;
    let mut last_block_idx: Option<usize> = None;

    for (idx, arg) in args.iter().enumerate() {
        let flag = arg.split('=').next().unwrap_or(arg);
        if matches!(
            flag,
            "--virtio-snd" | "--shared-dir" | "--kernel" | "--disk" | "--version"
        ) {
            return Err(AegisError::invalid_input(format!(
                "Forbidden Windows crosvm flag detected: '{flag}'."
            )));
        }
        if flag == "--net" {
            let next = args.get(idx + 1).map(String::as_str).unwrap_or("");
            if arg.contains("slirp") || next.contains("slirp") {
                return Err(AegisError::invalid_input(
                    "Forbidden Windows crosvm flag '--net slirp' detected.",
                ));
            }
        }
        if flag == "--audio" {
            let next = args.get(idx + 1).map(String::as_str).unwrap_or("");
            if arg.contains("null") || next == "null" {
                return Err(AegisError::invalid_input(
                    "Forbidden Windows crosvm flag '--audio null' detected.",
                ));
            }
        }
        if flag == "--gpu" {
            let val = arg
                .split_once('=')
                .map(|(_, v)| v)
                .or_else(|| args.get(idx + 1).map(String::as_str))
                .unwrap_or("");
            if val == "gfxstream" {
                return Err(AegisError::invalid_input(
                    "Bare '--gpu gfxstream' is invalid; use 'backend=2d' or 'backend=gfxstream'.",
                ));
            }
        }
        if flag == "--socket" {
            let val = arg
                .split_once('=')
                .map(|(_, v)| v)
                .or_else(|| args.get(idx + 1).map(String::as_str))
                .unwrap_or("");
            if !val.starts_with(r"\\.\pipe\") {
                return Err(AegisError::invalid_input(format!(
                    "Windows crosvm --socket must be a named pipe (got '{val}')."
                )));
            }
        }
        if flag == "--block" {
            last_block_idx = Some(idx);
        }
        if flag == "--serial" {
            let val = arg
                .split_once('=')
                .map(|(_, v)| v)
                .or_else(|| args.get(idx + 1).map(String::as_str))
                .unwrap_or("");
            if val.contains("virtio-console") {
                if !val.contains("type=namedpipe") {
                    return Err(AegisError::invalid_input(
                        "Windows virtio-console must use type=namedpipe.",
                    ));
                }
                first_serial_idx.get_or_insert(idx);
            }
        }
    }

    if let (Some(block_idx), Some(serial_idx)) = (last_block_idx, first_serial_idx)
        && block_idx > serial_idx
    {
        return Err(AegisError::invalid_input(
            "Windows crosvm requires all --block devices before virtio-console serial ports.",
        ));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_config() -> VmInstanceConfig {
        VmInstanceConfig {
            id: Uuid::nil(),
            name: "PixelTest".to_owned(),
            android_image_id: "aosp-x86_64-api36".to_owned(),
            cpu_cores: 4,
            memory_mb: 4096,
            resolution: (1280, 720),
            refresh_hz: RefreshRate::Hz120,
            graphics_mode: GraphicsMode::Auto,
            balloon_enabled: true,
            shared_dir: Some(PathBuf::from("C:\\shared")),
        }
    }

    #[test]
    fn windows_command_enforces_serapis_invariants() -> std::result::Result<(), AegisError> {
        let spec = CrosvmCommandBuilder::new(PathBuf::from("crosvm.exe"), sample_config())
            .disk_image(PathBuf::from("disk.img"))
            .add_console("console")
            .kernel(PathBuf::from("bzImage"))
            .kernel_param("androidboot.hardware=aegis")
            .build_windows()?;

        assert_eq!(spec.args[0], "run-mp");
        assert!(spec.ignored_shared_dir_on_windows);
        assert!(spec.args.iter().any(|a| a == "whpx"));
        assert!(spec.args.iter().any(|a| a == "--display-window-keyboard"));
        assert!(spec.args.iter().any(|a| a == "--display-window-mouse"));
        assert!(spec.args.iter().any(|a| a == "multi-touch[path=display]"));
        assert!(spec.args.iter().any(|a| a == "--balloon"));
        assert!(spec.args.iter().any(|a| a == "--vsock"));
        assert!(spec.args.iter().any(|a| a.starts_with("backend=2d")));
        assert_eq!(spec.args.last().map(String::as_str), Some("bzImage"));

        // Forbidden flags must never appear.
        for forbidden in ["--virtio-snd", "--shared-dir", "--kernel", "--disk"] {
            assert!(
                !spec.args.iter().any(|a| a.starts_with(forbidden)),
                "unexpected forbidden flag {forbidden}"
            );
        }
        let block_pos = spec.args.iter().position(|a| a == "--block");
        let serial_pos = spec.args.iter().position(|a| a == "--serial");
        assert!(block_pos < serial_pos, "--block must precede --serial");
        Ok(())
    }

    #[test]
    fn validator_rejects_forbidden_flags_and_wrong_order() {
        let cases: &[&[&str]] = &[
            &["run", "--block", "path=a.img"],
            &["run-mp", "--virtio-snd"],
            &["run-mp", "--shared-dir", "foo"],
            &["run-mp", "--net", "slirp"],
            &["run-mp", "--kernel", "bzImage"],
            &["run-mp", "--gpu", "gfxstream"],
            &["run-mp", "--socket", "C:\\tmp\\ctrl.sock"],
            &[
                "run-mp",
                "--serial",
                "type=namedpipe,hardware=virtio-console,path=\\\\.\\pipe\\a",
                "--block",
                "path=disk.img",
            ],
            &[
                "run-mp",
                "--serial",
                "type=unix-stream,hardware=virtio-console,path=/tmp/s",
            ],
        ];
        for argv in cases {
            let owned: Vec<String> = argv.iter().map(|s| (*s).to_owned()).collect();
            assert!(
                validate_windows_argv(&owned).is_err(),
                "validator should reject {argv:?}"
            );
        }
    }

    #[test]
    fn gfxstream_requires_explicit_opt_in() -> std::result::Result<(), AegisError> {
        let mut cfg = sample_config();
        cfg.graphics_mode = GraphicsMode::VulkanGfxstream;
        let default_spec =
            CrosvmCommandBuilder::new(PathBuf::from("crosvm.exe"), cfg.clone()).build_windows()?;
        assert!(
            default_spec
                .args
                .iter()
                .any(|a| a.starts_with("backend=2d"))
        );

        let opt_in_spec = CrosvmCommandBuilder::new(PathBuf::from("crosvm.exe"), cfg)
            .allow_gfxstream_opt_in(true)
            .build_windows()?;
        assert!(
            opt_in_spec
                .args
                .iter()
                .any(|a| a.starts_with("backend=gfxstream"))
        );
        Ok(())
    }
}
