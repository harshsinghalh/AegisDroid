use std::collections::BTreeMap;
use std::path::{Component, Path};

use serde::{Deserialize, Serialize};
use vmm_core::error::{AegisError, AegisErrorCode, Result};

/// Explicit source descriptor for an opt-in user-supplied ARM translation archive.
///
/// This crate contains zero proprietary binaries and zero hardcoded third-party mirror URLs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum ArmBridgeSource {
    LocalArchive { path: String },
    RemoteUrl { url: String },
}

/// Opt-in manifest contract (`translator.json`) for ARM64-to-x86_64 native translation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArmBridgeManifest {
    pub name: String,
    pub version: String,
    pub provider: String,
    pub android_api: u32,
    pub host_arch: String,
    pub guest_abis: Vec<String>,
    pub bridge_lib: String,
    #[serde(default)]
    pub props: BTreeMap<String, String>,
    pub source: ArmBridgeSource,
    pub expected_sha256: String,
    #[serde(default)]
    pub verified: bool,
    pub license_notice: String,
}

/// Runtime installation status surfaced to the desktop UI over IPC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArmBridgeStatus {
    pub installed: bool,
    pub target_android_api: u32,
    pub manifest: Option<ArmBridgeManifest>,
    pub error: Option<String>,
}

/// Validation policy options controlling loopback test allowances.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ValidationOptions {
    /// Allows `http://127.0.0.1`, `http://[::1]`, or `http://localhost` for local tests only.
    pub allow_loopback_http: bool,
}

/// Validates and normalizes an expected SHA-256 digest (strictly 64 ASCII hex characters).
pub fn validate_sha256_hex(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.len() != 64 || !trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(AegisError::invalid_manifest(
            "expectedSha256 must be exactly 64 hexadecimal characters.",
        ));
    }
    Ok(trimmed.to_ascii_lowercase())
}

/// Validates a user-provided remote URL: HTTPS required unless loopback test flag is enabled.
pub fn validate_remote_url(raw: &str, opts: &ValidationOptions) -> Result<()> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) || trimmed.contains('\0') {
        return Err(AegisError::invalid_manifest(
            "Remote ARM bridge URL is empty or contains invalid characters.",
        ));
    }

    let (scheme, rest) = trimmed.split_once("://").ok_or_else(|| {
        AegisError::invalid_manifest("Remote ARM bridge URL must specify a scheme (https://).")
    })?;
    let scheme_lower = scheme.to_ascii_lowercase();

    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() {
        return Err(AegisError::invalid_manifest(
            "Remote ARM bridge URL is missing a host name.",
        ));
    }
    if authority.contains('@') {
        return Err(AegisError::invalid_manifest(
            "Remote ARM bridge URL must not embed credentials.",
        ));
    }

    let host = extract_host(authority)?;

    match scheme_lower.as_str() {
        "https" => Ok(()),
        "http" if opts.allow_loopback_http && is_loopback_host(host) => Ok(()),
        "http" => Err(AegisError::invalid_manifest(
            "Remote ARM bridge URL must use HTTPS (plain HTTP is rejected).",
        )),
        other => Err(AegisError::invalid_manifest(format!(
            "Unsupported URL scheme '{other}' for ARM bridge source; only https:// is allowed."
        ))),
    }
}

fn extract_host(authority: &str) -> Result<&str> {
    if let Some(after_open) = authority.strip_prefix('[') {
        let (ipv6, tail) = after_open.split_once(']').ok_or_else(|| {
            AegisError::invalid_manifest("Malformed IPv6 host in remote ARM bridge URL.")
        })?;
        if !tail.is_empty() {
            let port = tail.strip_prefix(':').ok_or_else(|| {
                AegisError::invalid_manifest("Malformed port suffix in remote ARM bridge URL.")
            })?;
            if port.is_empty() || !port.chars().all(|c| c.is_ascii_digit()) {
                return Err(AegisError::invalid_manifest(
                    "Invalid port number in remote ARM bridge URL.",
                ));
            }
        }
        return Ok(ipv6);
    }

    if let Some((host, port)) = authority.rsplit_once(':') {
        if port.is_empty() || !port.chars().all(|c| c.is_ascii_digit()) {
            return Err(AegisError::invalid_manifest(
                "Invalid port number in remote ARM bridge URL.",
            ));
        }
        if host.is_empty() {
            return Err(AegisError::invalid_manifest(
                "Remote ARM bridge URL is missing a host name.",
            ));
        }
        return Ok(host);
    }

    Ok(authority)
}

fn is_loopback_host(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "::1"
}

/// Validates that `bridge_lib` is a single safe shared-library filename (no paths or traversal).
pub fn validate_bridge_lib_name(raw: &str) -> Result<()> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AegisError::invalid_manifest("bridgeLib cannot be empty."));
    }
    if trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || trimmed.contains('\0')
        || trimmed.contains(':')
    {
        return Err(AegisError::new(
            AegisErrorCode::ZIP_SLIP_REJECTED,
            format!("Unsafe bridgeLib filename '{trimmed}'."),
            true,
            None,
        ));
    }
    if !trimmed.ends_with(".so")
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        return Err(AegisError::invalid_manifest(format!(
            "bridgeLib '{trimmed}' must be a safe ASCII shared library filename ending in '.so'."
        )));
    }
    Ok(())
}

/// Rejects path traversal components (`..`) and NUL bytes in a user-supplied local archive path.
pub fn validate_local_archive_path_str(raw: &str) -> Result<()> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err(AegisError::invalid_manifest(
            "Local archive path cannot be empty or contain NUL bytes.",
        ));
    }
    if trimmed.contains("..") {
        return Err(AegisError::new(
            AegisErrorCode::ZIP_SLIP_REJECTED,
            format!("Local archive path contains parent traversal: '{trimmed}'."),
            true,
            None,
        ));
    }
    for comp in Path::new(trimmed).components() {
        if matches!(comp, Component::ParentDir) {
            return Err(AegisError::new(
                AegisErrorCode::ZIP_SLIP_REJECTED,
                format!("Local archive path attempts parent traversal: '{trimmed}'."),
                true,
                None,
            ));
        }
    }
    Ok(())
}

impl ArmBridgeManifest {
    /// Validates all manifest fields, SHA-256 format, source policy, and guest API level match.
    pub fn validate(&self, target_android_api: u32, opts: &ValidationOptions) -> Result<()> {
        if self.name.trim().is_empty() {
            return Err(AegisError::invalid_manifest(
                "ARM bridge name cannot be empty.",
            ));
        }
        if self.version.trim().is_empty() {
            return Err(AegisError::invalid_manifest(
                "ARM bridge version cannot be empty.",
            ));
        }
        if self.provider.trim().is_empty() {
            return Err(AegisError::invalid_manifest(
                "ARM bridge provider cannot be empty.",
            ));
        }
        if self.host_arch.trim().is_empty() {
            return Err(AegisError::invalid_manifest(
                "ARM bridge hostArch cannot be empty.",
            ));
        }
        if self.guest_abis.is_empty() || self.guest_abis.iter().any(|abi| abi.trim().is_empty()) {
            return Err(AegisError::invalid_manifest(
                "ARM bridge guestAbis must list at least one valid ABI.",
            ));
        }
        if self.license_notice.trim().is_empty() {
            return Err(AegisError::invalid_manifest(
                "ARM bridge licenseNotice is required.",
            ));
        }

        if self.android_api != target_android_api {
            return Err(AegisError::new(
                AegisErrorCode::API_LEVEL_MISMATCH,
                format!(
                    "ARM bridge androidApi ({}) does not match guest API level ({target_android_api}).",
                    self.android_api
                ),
                true,
                Some(
                    "Supply a translation archive built specifically for the guest Android API level."
                        .to_owned(),
                ),
            ));
        }

        validate_bridge_lib_name(&self.bridge_lib)?;
        validate_sha256_hex(&self.expected_sha256)?;

        match &self.source {
            ArmBridgeSource::LocalArchive { path } => validate_local_archive_path_str(path)?,
            ArmBridgeSource::RemoteUrl { url } => validate_remote_url(url, opts)?,
        }

        Ok(())
    }
}
