use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::crosvm_cmd::{
    CrosvmCommandBuilder, CrosvmCommandSpec, VmInstanceConfig, VmInstanceState, VmLifecycleState,
};
use crate::error::{AegisError, Result};
use crate::job_object::JobObjectGuard;

/// Recorded dry-run command for inspection without launching a guest VM.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlannedCommand {
    pub instance_id: Uuid,
    pub spec: CrosvmCommandSpec,
}

/// Lifecycle interface implemented by [`CrosvmSupervisor`] and [`DryRunSupervisor`].
#[async_trait]
pub trait VmSupervisor: Send + Sync {
    async fn start_instance(
        &self,
        config: &VmInstanceConfig,
        disk_image: PathBuf,
        kernel: Option<PathBuf>,
    ) -> Result<VmInstanceState>;

    async fn stop_instance(&self, instance_id: Uuid) -> Result<VmInstanceState>;

    async fn state(&self, instance_id: Uuid) -> Option<VmInstanceState>;
}

/// Honest non-WHPX supervisor that validates and records planned `crosvm run-mp` commands
/// and returns [`AegisError::unsupported_platform`] instead of pretending a guest is running.
#[derive(Debug, Default)]
pub struct DryRunSupervisor {
    crosvm_exe: PathBuf,
    planned: Mutex<Vec<PlannedCommand>>,
}

impl DryRunSupervisor {
    #[must_use]
    pub fn new(crosvm_exe: PathBuf) -> Self {
        Self {
            crosvm_exe,
            planned: Mutex::new(Vec::new()),
        }
    }

    /// Returns all validated commands captured during start attempts.
    #[must_use]
    pub fn planned_commands(&self) -> Vec<PlannedCommand> {
        self.planned.lock().map(|g| g.clone()).unwrap_or_default()
    }
}

#[async_trait]
impl VmSupervisor for DryRunSupervisor {
    async fn start_instance(
        &self,
        config: &VmInstanceConfig,
        disk_image: PathBuf,
        kernel: Option<PathBuf>,
    ) -> Result<VmInstanceState> {
        let mut builder = CrosvmCommandBuilder::new(self.crosvm_exe.clone(), config.clone())
            .disk_image(disk_image)
            .add_console("console");
        if let Some(k) = kernel {
            builder = builder.kernel(k);
        }
        let spec = builder.build_windows()?;
        let mut guard = self
            .planned
            .lock()
            .map_err(|_| AegisError::process_failed("planned command lock poisoned"))?;
        guard.push(PlannedCommand {
            instance_id: config.id,
            spec,
        });
        Err(AegisError::unsupported_platform(
            "Android guest execution requires Windows WHPX; command validated and recorded only.",
        ))
    }

    async fn stop_instance(&self, _instance_id: Uuid) -> Result<VmInstanceState> {
        Err(AegisError::unsupported_platform(
            "No live guest VM is running on this non-WHPX host.",
        ))
    }

    async fn state(&self, _instance_id: Uuid) -> Option<VmInstanceState> {
        None
    }
}

/// Real `crosvm.exe` supervisor attaching spawned processes to [`JobObjectGuard`].
/// On non-Windows hosts, `start_instance` returns `UNSUPPORTED_PLATFORM` honestly.
pub struct CrosvmSupervisor {
    crosvm_exe: PathBuf,
    job_guard: Arc<JobObjectGuard>,
    states: Mutex<Vec<VmInstanceState>>,
}

impl CrosvmSupervisor {
    pub fn new(crosvm_exe: PathBuf) -> Result<Self> {
        Ok(Self {
            crosvm_exe,
            job_guard: Arc::new(JobObjectGuard::new()?),
            states: Mutex::new(Vec::new()),
        })
    }

    /// Terminates all child processes attached to the supervisor's Job Object / tracker.
    pub fn shutdown_all(&self) {
        self.job_guard.terminate_all();
    }

    /// Opens a Windows named-pipe client handle to `crosvm`'s control or console pipe.
    ///
    /// NOTE: MSVC CI verification required.
    #[cfg(windows)]
    pub fn open_named_pipe_client(
        pipe_path: &str,
    ) -> Result<windows_sys::Win32::Foundation::HANDLE> {
        use windows_sys::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::Storage::FileSystem::{CreateFileW, OPEN_EXISTING};

        let wide: Vec<u16> = format!("{pipe_path}\0").encode_utf16().collect();
        // SAFETY: valid null-terminated UTF-16 named-pipe path.
        let handle = unsafe {
            CreateFileW(
                wide.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                0,
                std::ptr::null(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(AegisError::process_failed(format!(
                "Failed to open named pipe '{pipe_path}' (crosvm acts as server)"
            )));
        }
        Ok(handle)
    }
}

#[async_trait]
impl VmSupervisor for CrosvmSupervisor {
    async fn start_instance(
        &self,
        config: &VmInstanceConfig,
        disk_image: PathBuf,
        kernel: Option<PathBuf>,
    ) -> Result<VmInstanceState> {
        #[cfg(not(windows))]
        {
            let _ = (&self.crosvm_exe, config, disk_image, kernel);
            Err(AegisError::unsupported_platform(
                "CrosvmSupervisor can only launch WHPX guests on Windows.",
            ))
        }

        #[cfg(windows)]
        {
            if !self.crosvm_exe.is_file() {
                return Err(AegisError::sidecar_missing(format!(
                    "crosvm binary not found at '{}'",
                    self.crosvm_exe.display()
                )));
            }
            let mut builder = CrosvmCommandBuilder::new(self.crosvm_exe.clone(), config.clone())
                .disk_image(disk_image)
                .add_console("console");
            if let Some(k) = kernel {
                builder = builder.kernel(k);
            }
            let spec = builder.build_windows()?;

            let child = tokio::process::Command::new(&spec.program)
                .args(&spec.args)
                .spawn()
                .map_err(|e| AegisError::process_failed(format!("failed to spawn crosvm: {e}")))?;
            let pid = child.id().ok_or_else(|| {
                AegisError::process_failed("spawned crosvm process exited before PID was read")
            })?;
            self.job_guard.assign_pid(pid)?;

            let state = VmInstanceState {
                id: config.id,
                name: config.name.clone(),
                state: VmLifecycleState::Starting,
                pid: Some(pid),
                adb_port: 5555,
                control_pipe: Some(spec.control_pipe),
                guest_ram_allocated_mb: config.memory_mb,
                guest_ram_balloon_reclaimed_mb: 0,
                snapshot_count: 0,
                uptime_secs: 0,
            };
            let mut guard = self
                .states
                .lock()
                .map_err(|_| AegisError::process_failed("supervisor state lock poisoned"))?;
            guard.retain(|s| s.id != config.id);
            guard.push(state.clone());
            Ok(state)
        }
    }

    async fn stop_instance(&self, instance_id: Uuid) -> Result<VmInstanceState> {
        let mut guard = self
            .states
            .lock()
            .map_err(|_| AegisError::process_failed("supervisor state lock poisoned"))?;
        let Some(entry) = guard.iter_mut().find(|s| s.id == instance_id) else {
            return Err(AegisError::invalid_input(
                "instance not tracked by supervisor",
            ));
        };
        entry.state = VmLifecycleState::Stopped;
        entry.pid = None;
        let out = entry.clone();
        drop(guard);
        self.job_guard.terminate_all();
        Ok(out)
    }

    async fn state(&self, instance_id: Uuid) -> Option<VmInstanceState> {
        self.states
            .lock()
            .ok()
            .and_then(|g| g.iter().find(|s| s.id == instance_id).cloned())
    }
}

#[cfg(test)]
mod tests {
    use display_bridge::{GraphicsMode, RefreshRate};

    use super::*;
    use crate::error::AegisErrorCode;

    #[tokio::test]
    async fn dry_run_supervisor_records_valid_cmd_and_honestly_refuses_boot() {
        let sup = DryRunSupervisor::new(PathBuf::from("crosvm.exe"));
        let cfg = VmInstanceConfig {
            id: Uuid::new_v4(),
            name: "DevInstance".to_owned(),
            android_image_id: "aosp-x86_64-api36".to_owned(),
            cpu_cores: 4,
            memory_mb: 4096,
            resolution: (1280, 720),
            refresh_hz: RefreshRate::Hz60,
            graphics_mode: GraphicsMode::Auto,
            balloon_enabled: true,
            shared_dir: None,
        };
        let err = sup
            .start_instance(
                &cfg,
                PathBuf::from("gpt.img"),
                Some(PathBuf::from("bzImage")),
            )
            .await
            .err();
        assert_eq!(
            err.map(|e| e.code),
            Some(AegisErrorCode::UNSUPPORTED_PLATFORM.to_owned())
        );
        let planned = sup.planned_commands();
        assert_eq!(planned.len(), 1);
        assert_eq!(planned[0].spec.args[0], "run-mp");
    }
}
