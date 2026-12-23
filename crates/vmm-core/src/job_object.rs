use crate::error::Result;

/// Zero-orphan child process guard.
///
/// - **Windows (`#[cfg(windows)]`)**: owns a Win32 Job Object configured with
///   `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`. Closing the handle terminates all attached processes
///   even if the supervisor process crashes abruptly.
/// - **Unix (`#[cfg(unix)]`)**: tracks child PIDs and sends `SIGTERM` followed by `SIGKILL`
///   during [`Self::terminate_all`] or [`Drop`].
///
/// NOTE: Windows implementation requires MSVC CI verification.
pub struct JobObjectGuard {
    #[cfg(windows)]
    handle: windows_sys::Win32::Foundation::HANDLE,
    #[cfg(unix)]
    pids: std::sync::Mutex<Vec<u32>>,
}

#[cfg(windows)]
unsafe impl Send for JobObjectGuard {}
#[cfg(windows)]
unsafe impl Sync for JobObjectGuard {}

impl JobObjectGuard {
    /// Creates a new anonymous Job Object (Windows) or process tracker (Unix).
    pub fn new() -> Result<Self> {
        #[cfg(windows)]
        {
            use windows_sys::Win32::Foundation::CloseHandle;
            use windows_sys::Win32::System::JobObjects::{
                CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
                SetInformationJobObject,
            };

            // SAFETY: null security attrs & name create an anonymous job object owned here.
            let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
            if handle.is_null() {
                return Err(crate::error::AegisError::process_failed(
                    "CreateJobObjectW returned NULL",
                ));
            }
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ok = unsafe {
                SetInformationJobObject(
                    handle,
                    JobObjectExtendedLimitInformation,
                    (&mut info as *mut JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                    std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                )
            };
            if ok == 0 {
                unsafe {
                    CloseHandle(handle);
                }
                return Err(crate::error::AegisError::process_failed(
                    "SetInformationJobObject(JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE) failed",
                ));
            }
            Ok(Self { handle })
        }

        #[cfg(unix)]
        {
            Ok(Self {
                pids: std::sync::Mutex::new(Vec::new()),
            })
        }
    }

    /// Assigns a running child process ID to this guard.
    pub fn assign_pid(&self, pid: u32) -> Result<()> {
        if pid == 0 {
            return Err(crate::error::AegisError::invalid_input(
                "cannot assign PID 0",
            ));
        }
        #[cfg(windows)]
        {
            use windows_sys::Win32::Foundation::CloseHandle;
            use windows_sys::Win32::System::JobObjects::AssignProcessToJobObject;
            use windows_sys::Win32::System::Threading::{
                OpenProcess, PROCESS_SET_QUOTA, PROCESS_TERMINATE,
            };

            // SAFETY: opens minimal rights needed to assign the child to the job object and closes handle.
            let proc_handle = unsafe { OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid) };
            if proc_handle.is_null() {
                return Err(crate::error::AegisError::process_failed(format!(
                    "OpenProcess({pid}) failed"
                )));
            }
            let ok = unsafe { AssignProcessToJobObject(self.handle, proc_handle) };
            unsafe {
                CloseHandle(proc_handle);
            }
            if ok == 0 {
                return Err(crate::error::AegisError::process_failed(format!(
                    "AssignProcessToJobObject({pid}) failed"
                )));
            }
            Ok(())
        }

        #[cfg(unix)]
        {
            let mut guard = self.pids.lock().map_err(|_| {
                crate::error::AegisError::process_failed("PID tracker lock poisoned")
            })?;
            if !guard.contains(&pid) {
                guard.push(pid);
            }
            Ok(())
        }
    }

    /// Explicitly terminates all tracked child processes.
    pub fn terminate_all(&self) {
        #[cfg(windows)]
        {
            use windows_sys::Win32::System::JobObjects::TerminateJobObject;
            if !self.handle.is_null() {
                // SAFETY: `self.handle` is a valid owned Job Object handle.
                unsafe {
                    TerminateJobObject(self.handle, 1);
                }
            }
        }

        #[cfg(unix)]
        {
            let pids = match self.pids.lock() {
                Ok(mut guard) => std::mem::take(&mut *guard),
                Err(_) => return,
            };
            for pid in pids {
                unix_terminate_pid(pid);
            }
        }
    }

    /// Returns the number of tracked PIDs on Unix (Windows delegates tracking to the kernel).
    #[cfg(unix)]
    #[must_use]
    pub fn tracked_count(&self) -> usize {
        self.pids.lock().map(|g| g.len()).unwrap_or(0)
    }
}

impl Drop for JobObjectGuard {
    fn drop(&mut self) {
        #[cfg(windows)]
        {
            use windows_sys::Win32::Foundation::CloseHandle;
            if !self.handle.is_null() {
                // SAFETY: closing the handle with KILL_ON_JOB_CLOSE tears down all job processes.
                unsafe {
                    CloseHandle(self.handle);
                }
                self.handle = std::ptr::null_mut();
            }
        }

        #[cfg(unix)]
        {
            self.terminate_all();
        }
    }
}

#[cfg(unix)]
fn unix_terminate_pid(pid: u32) {
    const SIGTERM: i32 = 15;
    const SIGKILL: i32 = 9;
    unsafe extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
    }
    let Ok(raw_pid) = i32::try_from(pid) else {
        return;
    };
    if raw_pid <= 1 {
        return;
    }
    // SAFETY: positive PID > 1 targets only the specific child process.
    let rc = unsafe { kill(raw_pid, SIGTERM) };
    if rc == 0 {
        std::thread::sleep(std::time::Duration::from_millis(25));
        // Send SIGKILL if the process is still alive (kill(pid, 0) == 0).
        if unsafe { kill(raw_pid, 0) } == 0 {
            let _ = unsafe { kill(raw_pid, SIGKILL) };
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::process::Command;

    use super::*;

    #[test]
    fn unix_guard_terminates_child_on_drop() -> std::result::Result<(), Box<dyn std::error::Error>>
    {
        let mut child = Command::new("sleep").arg("30").spawn()?;
        let pid = child.id();
        {
            let guard = JobObjectGuard::new()?;
            guard.assign_pid(pid)?;
            assert_eq!(guard.tracked_count(), 1);
        }
        let status = child.wait()?;
        assert!(
            !status.success(),
            "child should be terminated when guard drops"
        );
        Ok(())
    }
}
