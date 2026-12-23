use std::fmt;

use serde::{Deserialize, Serialize};

/// Canonical uppercase error codes shared across Rust crates and Tauri IPC.
pub struct AegisErrorCode;

impl AegisErrorCode {
    pub const WHPX_UNAVAILABLE: &'static str = "WHPX_UNAVAILABLE";
    pub const SHA256_MISMATCH: &'static str = "SHA256_MISMATCH";
    pub const SHA1_MISMATCH: &'static str = "SHA1_MISMATCH";
    pub const ADB_TIMEOUT: &'static str = "ADB_TIMEOUT";
    pub const AI_UNREACHABLE: &'static str = "AI_UNREACHABLE";
    pub const UNSUPPORTED_PLATFORM: &'static str = "UNSUPPORTED_PLATFORM";
    pub const INVALID_MANIFEST: &'static str = "INVALID_MANIFEST";
    pub const ZIP_SLIP_REJECTED: &'static str = "ZIP_SLIP_REJECTED";
    pub const API_LEVEL_MISMATCH: &'static str = "API_LEVEL_MISMATCH";
    pub const CONFIRMATION_REQUIRED: &'static str = "CONFIRMATION_REQUIRED";
    pub const SIDECAR_MISSING: &'static str = "SIDECAR_MISSING";
    pub const PROCESS_FAILED: &'static str = "PROCESS_FAILED";
    pub const IO_ERROR: &'static str = "IO_ERROR";
    pub const INVALID_INPUT: &'static str = "INVALID_INPUT";
}

/// Canonical serializable error envelope returned by all Tauri IPC commands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AegisError {
    pub code: String,
    pub message: String,
    pub recoverable: bool,
    pub remediation: Option<String>,
}

/// Convenience result alias using [`AegisError`].
pub type Result<T> = std::result::Result<T, AegisError>;

impl AegisError {
    /// Builds a new structured error envelope.
    #[must_use]
    pub fn new(
        code: impl Into<String>,
        message: impl Into<String>,
        recoverable: bool,
        remediation: Option<String>,
    ) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            recoverable,
            remediation,
        }
    }

    #[must_use]
    pub fn unsupported_platform(message: impl Into<String>) -> Self {
        Self::new(
            AegisErrorCode::UNSUPPORTED_PLATFORM,
            message,
            false,
            Some(
                "Run Android virtualization on Windows 10 22H2+ or Windows 11 x64 with Windows \
                 Hypervisor Platform (WHPX) enabled."
                    .to_owned(),
            ),
        )
    }

    #[must_use]
    pub fn whpx_unavailable(message: impl Into<String>) -> Self {
        Self::new(
            AegisErrorCode::WHPX_UNAVAILABLE,
            message,
            true,
            Some(
                "Enable Windows Hypervisor Platform in 'Turn Windows features on or off' (or run \
                 `dism /online /enable-feature /featurename:HypervisorPlatform /all`), confirm \
                 hardware virtualization is enabled in BIOS/UEFI, and reboot."
                    .to_owned(),
            ),
        )
    }

    #[must_use]
    pub fn invalid_manifest(message: impl Into<String>) -> Self {
        Self::new(AegisErrorCode::INVALID_MANIFEST, message, true, None)
    }

    #[must_use]
    pub fn invalid_input(message: impl Into<String>) -> Self {
        Self::new(AegisErrorCode::INVALID_INPUT, message, true, None)
    }

    #[must_use]
    pub fn process_failed(message: impl Into<String>) -> Self {
        Self::new(AegisErrorCode::PROCESS_FAILED, message, true, None)
    }

    #[must_use]
    pub fn sidecar_missing(message: impl Into<String>) -> Self {
        Self::new(
            AegisErrorCode::SIDECAR_MISSING,
            message,
            true,
            Some("Verify crosvm.exe is present beside the application executable.".to_owned()),
        )
    }
}

impl fmt::Display for AegisError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}] {}", self.code, self.message)
    }
}

impl std::error::Error for AegisError {}

impl From<std::io::Error> for AegisError {
    fn from(err: std::io::Error) -> Self {
        Self::new(AegisErrorCode::IO_ERROR, err.to_string(), true, None)
    }
}

impl From<serde_json::Error> for AegisError {
    fn from(err: serde_json::Error) -> Self {
        Self::new(
            AegisErrorCode::INVALID_MANIFEST,
            format!("JSON error: {err}"),
            true,
            None,
        )
    }
}
