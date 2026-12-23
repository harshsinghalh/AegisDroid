use std::fs::{self, File};
use std::io::{BufReader, Read, Write};
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use vmm_core::error::{AegisError, AegisErrorCode, Result};
use zip::ZipArchive;

const HASH_BUFFER_SIZE: usize = 64 * 1024;
const MAX_METADATA_JSON_BYTES: u64 = 4 * 1024 * 1024;

/// Supported Android package container formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PackageFormat {
    Apk,
    Xapk,
    Apkm,
}

/// Limits enforced while inspecting or extracting untrusted APK/XAPK/APKM archives.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZipSafetyLimits {
    pub max_entry_count: usize,
    pub max_entry_uncompressed_bytes: u64,
    pub max_total_uncompressed_bytes: u64,
    pub max_compression_ratio: f64,
    pub min_bytes_for_ratio_check: u64,
}

impl Default for ZipSafetyLimits {
    fn default() -> Self {
        Self {
            max_entry_count: 4096,
            max_entry_uncompressed_bytes: 4 * 1024 * 1024 * 1024,
            max_total_uncompressed_bytes: 8 * 1024 * 1024 * 1024,
            max_compression_ratio: 100.0,
            min_bytes_for_ratio_check: 64 * 1024,
        }
    }
}

/// Single step in a staged Android Package Manager install sequence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StagedInstallStep {
    pub phase: String,
    pub command: String,
    pub artifact: Option<String>,
    pub size_bytes: Option<u64>,
}

/// Verified package inspection summary and staged `pm install-*` plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageBundlePlan {
    pub format: PackageFormat,
    pub file_name: String,
    pub size_bytes: u64,
    pub sha256: String,
    pub package_name: Option<String>,
    pub version_name: Option<String>,
    pub version_code: Option<String>,
    pub split_apks: Vec<String>,
    pub obb_files: Vec<String>,
    pub install_steps: Vec<StagedInstallStep>,
    pub valid: bool,
    pub error: Option<String>,
}

/// Result of safely extracting an APK/XAPK/APKM bundle into a staging directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractedBundle {
    pub plan: PackageBundlePlan,
    pub output_dir: PathBuf,
    pub split_paths: Vec<PathBuf>,
    pub obb_paths: Vec<PathBuf>,
}

#[derive(Debug, Deserialize)]
struct XapkManifest {
    package_name: Option<String>,
    version_name: Option<String>,
    version_code: Option<serde_json::Value>,
    #[serde(default)]
    split_apks: Vec<XapkSplit>,
    #[serde(default)]
    expansions: Vec<XapkExpansion>,
}

#[derive(Debug, Deserialize)]
struct XapkSplit {
    file: String,
}

#[derive(Debug, Deserialize)]
struct XapkExpansion {
    file: String,
}

#[derive(Debug, Deserialize)]
struct ApkmInfo {
    pname: Option<String>,
    release_version: Option<String>,
    versioncode: Option<serde_json::Value>,
}

/// Detects package format from extension first, rejecting unsupported suffixes.
pub fn classify_package_extension(file_name: &str) -> Option<PackageFormat> {
    let lower = file_name.trim().to_ascii_lowercase();
    if lower.ends_with(".apk") {
        Some(PackageFormat::Apk)
    } else if lower.ends_with(".xapk") {
        Some(PackageFormat::Xapk)
    } else if lower.ends_with(".apkm") {
        Some(PackageFormat::Apkm)
    } else {
        None
    }
}

/// Computes streaming SHA-256 and exact byte length of a file on disk.
pub fn compute_file_sha256(path: &Path) -> Result<(String, u64)> {
    let file = File::open(path)?;
    let mut reader = BufReader::new(file);
    let mut hasher = Sha256::new();
    let mut buf = [0u8; HASH_BUFFER_SIZE];
    let mut total = 0u64;

    loop {
        let read = reader.read(&mut buf)?;
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
        total = total.saturating_add(read as u64);
    }

    Ok((hex::encode(hasher.finalize()), total))
}

/// Validates a zip entry path strictly against zip-slip traversal, drive letters,
/// backslashes, absolute paths, and NUL/control bytes.
pub fn validate_archive_entry_path(raw: &str) -> Result<PathBuf> {
    if raw.is_empty() {
        return Err(zip_slip_err("Archive contains an empty entry path."));
    }
    if raw.contains('\0') || raw.chars().any(char::is_control) {
        return Err(zip_slip_err(format!(
            "Archive entry contains forbidden control character: '{raw}'."
        )));
    }
    if raw.contains('\\') {
        return Err(zip_slip_err(format!(
            "Archive entry contains forbidden backslash separator: '{raw}'."
        )));
    }
    if raw.starts_with('/') {
        return Err(zip_slip_err(format!(
            "Archive entry uses an absolute path: '{raw}'."
        )));
    }
    if has_windows_drive_prefix(raw) {
        return Err(zip_slip_err(format!(
            "Archive entry contains a Windows drive prefix: '{raw}'."
        )));
    }

    let mut clean = PathBuf::new();
    for segment in raw.split('/') {
        if segment.is_empty() {
            continue;
        }
        if segment == ".." {
            return Err(zip_slip_err(format!(
                "Archive entry attempts parent directory traversal: '{raw}'."
            )));
        }
        if segment == "." {
            continue;
        }
        if has_windows_drive_prefix(segment) {
            return Err(zip_slip_err(format!(
                "Archive entry contains embedded drive prefix: '{raw}'."
            )));
        }
        clean.push(segment);
    }

    if clean.as_os_str().is_empty() {
        return Err(zip_slip_err(format!(
            "Archive entry resolves to an empty path: '{raw}'."
        )));
    }

    for comp in clean.components() {
        match comp {
            Component::Normal(_) => {}
            _ => {
                return Err(zip_slip_err(format!(
                    "Archive entry contains non-normal path component: '{raw}'."
                )));
            }
        }
    }

    Ok(clean)
}

fn has_windows_drive_prefix(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

fn is_zip_symlink(unix_mode: Option<u32>) -> bool {
    unix_mode.is_some_and(|mode| (mode & 0o170000) == 0o120000)
}

fn zip_slip_err(message: impl Into<String>) -> AegisError {
    AegisError::new(
        AegisErrorCode::ZIP_SLIP_REJECTED,
        message,
        true,
        Some(
            "Reject untrusted archives containing traversal paths, symlinks, or oversized entries."
                .to_owned(),
        ),
    )
}

fn check_zip_entry_sizes(
    name: &str,
    compressed_size: u64,
    uncompressed_size: u64,
    total_so_far: u64,
    limits: &ZipSafetyLimits,
) -> Result<u64> {
    if uncompressed_size > limits.max_entry_uncompressed_bytes {
        return Err(zip_slip_err(format!(
            "Archive entry '{name}' exceeds per-entry size cap ({uncompressed_size} > {}).",
            limits.max_entry_uncompressed_bytes
        )));
    }
    let next_total = total_so_far
        .checked_add(uncompressed_size)
        .ok_or_else(|| zip_slip_err("Archive total uncompressed size overflowed u64."))?;
    if next_total > limits.max_total_uncompressed_bytes {
        return Err(zip_slip_err(format!(
            "Archive total uncompressed size exceeds cap ({next_total} > {}).",
            limits.max_total_uncompressed_bytes
        )));
    }
    if uncompressed_size >= limits.min_bytes_for_ratio_check {
        let denom = compressed_size.max(1) as f64;
        let ratio = (uncompressed_size as f64) / denom;
        if ratio > limits.max_compression_ratio {
            return Err(zip_slip_err(format!(
                "Archive entry '{name}' exceeds compression ratio cap ({ratio:.1}x > {:.1}x).",
                limits.max_compression_ratio
            )));
        }
    }
    Ok(next_total)
}

/// Inspects an `.apk`, `.xapk`, or `.apkm` archive without extracting payload files,
/// enforcing zip-slip, symlink, entry-count, and zip-bomb checks and computing SHA-256.
pub fn inspect_package_bundle(path: &Path, limits: &ZipSafetyLimits) -> Result<PackageBundlePlan> {
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| AegisError::invalid_manifest("Package path has no valid UTF-8 file name."))?
        .to_owned();

    let ext_format = classify_package_extension(&file_name).ok_or_else(|| {
        AegisError::invalid_manifest(format!(
            "Unsupported package extension for '{file_name}'. Expected .apk, .xapk, or .apkm."
        ))
    })?;

    let (sha256, size_bytes) = compute_file_sha256(path)?;
    let file = File::open(path)?;
    let mut archive = ZipArchive::new(file).map_err(|err| {
        AegisError::invalid_manifest(format!("Invalid ZIP/package archive '{file_name}': {err}"))
    })?;

    if archive.len() > limits.max_entry_count {
        return Err(zip_slip_err(format!(
            "Archive contains {} entries, exceeding cap of {}.",
            archive.len(),
            limits.max_entry_count
        )));
    }

    let mut total_uncompressed = 0u64;
    let mut has_manifest_json = false;
    let mut has_info_json = false;
    let mut has_android_manifest = false;
    let mut apk_entries: Vec<(String, u64)> = Vec::new();
    let mut obb_entries: Vec<String> = Vec::new();

    for idx in 0..archive.len() {
        let entry = archive.by_index(idx).map_err(|err| {
            AegisError::invalid_manifest(format!("Failed reading archive entry #{idx}: {err}"))
        })?;
        let raw_name = entry.name().to_owned();
        if is_zip_symlink(entry.unix_mode()) {
            return Err(zip_slip_err(format!(
                "Archive entry '{raw_name}' is a symbolic link."
            )));
        }
        if raw_name.starts_with('/') {
            return Err(zip_slip_err(format!(
                "Archive entry uses an absolute path: '{raw_name}'."
            )));
        }
        // Directory entries end with '/'. Strip trailing slash only for validation.
        let trimmed = raw_name.trim_end_matches('/');
        if trimmed.is_empty() && entry.is_dir() {
            continue;
        }
        let clean = validate_archive_entry_path(trimmed)?;
        let clean_str = path_to_slash_string(&clean);

        total_uncompressed = check_zip_entry_sizes(
            &clean_str,
            entry.compressed_size(),
            entry.size(),
            total_uncompressed,
            limits,
        )?;

        if entry.is_dir() {
            continue;
        }

        let lower = clean_str.to_ascii_lowercase();
        if lower == "manifest.json" {
            has_manifest_json = true;
        } else if lower == "info.json" {
            has_info_json = true;
        } else if lower == "androidmanifest.xml" {
            has_android_manifest = true;
        } else if lower.ends_with(".apk") {
            apk_entries.push((clean_str, entry.size()));
        } else if lower.ends_with(".obb") {
            obb_entries.push(clean_str);
        }
    }

    let format = if ext_format == PackageFormat::Xapk || has_manifest_json {
        PackageFormat::Xapk
    } else if ext_format == PackageFormat::Apkm || has_info_json {
        PackageFormat::Apkm
    } else {
        PackageFormat::Apk
    };

    let mut package_name = None;
    let mut version_name = None;
    let mut version_code = None;
    let mut split_apks = Vec::new();
    let mut split_sizes: Vec<(String, u64)> = Vec::new();
    let mut obb_files = obb_entries;

    match format {
        PackageFormat::Apk => {
            if !has_android_manifest {
                return Err(AegisError::invalid_manifest(format!(
                    "APK '{file_name}' is missing AndroidManifest.xml."
                )));
            }
            split_apks.push(file_name.clone());
            split_sizes.push((file_name.clone(), size_bytes));
        }
        PackageFormat::Xapk => {
            if !has_manifest_json {
                return Err(AegisError::invalid_manifest(format!(
                    "XAPK '{file_name}' is missing manifest.json."
                )));
            }
            let manifest_bytes =
                read_bounded_entry(&mut archive, "manifest.json", MAX_METADATA_JSON_BYTES)?;
            let manifest: XapkManifest =
                serde_json::from_slice(&manifest_bytes).map_err(|err| {
                    AegisError::invalid_manifest(format!("Invalid XAPK manifest.json: {err}"))
                })?;
            package_name = manifest.package_name;
            version_name = manifest.version_name;
            version_code = manifest.version_code.map(json_scalar_to_string);

            if manifest.split_apks.is_empty() {
                split_sizes = apk_entries;
                split_apks = split_sizes.iter().map(|(n, _)| n.clone()).collect();
            } else {
                for split in manifest.split_apks {
                    let clean = path_to_slash_string(&validate_archive_entry_path(&split.file)?);
                    let sz = apk_entries
                        .iter()
                        .find(|(n, _)| n == &clean)
                        .map(|(_, s)| *s)
                        .ok_or_else(|| {
                            AegisError::invalid_manifest(format!(
                                "XAPK manifest references missing split APK '{clean}'."
                            ))
                        })?;
                    split_apks.push(clean.clone());
                    split_sizes.push((clean, sz));
                }
            }
            if !manifest.expansions.is_empty() {
                obb_files.clear();
                for exp in manifest.expansions {
                    let clean = path_to_slash_string(&validate_archive_entry_path(&exp.file)?);
                    obb_files.push(clean);
                }
            }
            if split_apks.is_empty() {
                return Err(AegisError::invalid_manifest(format!(
                    "XAPK '{file_name}' contains no APK payloads."
                )));
            }
        }
        PackageFormat::Apkm => {
            if !has_info_json {
                return Err(AegisError::invalid_manifest(format!(
                    "APKM '{file_name}' is missing info.json."
                )));
            }
            let info_bytes =
                read_bounded_entry(&mut archive, "info.json", MAX_METADATA_JSON_BYTES)?;
            let info: ApkmInfo = serde_json::from_slice(&info_bytes).map_err(|err| {
                AegisError::invalid_manifest(format!("Invalid APKM info.json: {err}"))
            })?;
            package_name = info.pname;
            version_name = info.release_version;
            version_code = info.versioncode.map(json_scalar_to_string);
            split_sizes = apk_entries;
            split_apks = split_sizes.iter().map(|(n, _)| n.clone()).collect();
            if split_apks.is_empty() {
                return Err(AegisError::invalid_manifest(format!(
                    "APKM '{file_name}' contains no split APK payloads."
                )));
            }
        }
    }

    let install_steps = build_staged_install_steps("<session>", &split_sizes)?;

    Ok(PackageBundlePlan {
        format,
        file_name,
        size_bytes,
        sha256,
        package_name,
        version_name,
        version_code,
        split_apks,
        obb_files,
        install_steps,
        valid: true,
        error: None,
    })
}

/// Builds staged `pm install-create` / `pm install-write` / `pm install-commit` steps.
pub fn build_staged_install_steps(
    session_token: &str,
    split_sizes: &[(String, u64)],
) -> Result<Vec<StagedInstallStep>> {
    if split_sizes.is_empty() {
        return Err(AegisError::invalid_manifest(
            "Cannot build install plan with zero APK payloads.",
        ));
    }
    let total_size: u64 = split_sizes
        .iter()
        .try_fold(0u64, |acc, (_, sz)| acc.checked_add(*sz))
        .ok_or_else(|| AegisError::invalid_manifest("Total APK size overflowed u64."))?;

    let mut steps = Vec::with_capacity(split_sizes.len() + 2);
    steps.push(StagedInstallStep {
        phase: "create".to_owned(),
        command: format!("pm install-create -r -S {total_size}"),
        artifact: None,
        size_bytes: Some(total_size),
    });

    for (idx, (name, sz)) in split_sizes.iter().enumerate() {
        let safe_name = sanitize_pm_split_name(name)?;
        steps.push(StagedInstallStep {
            phase: "write".to_owned(),
            command: format!("pm install-write -S {sz} {session_token} {idx}_{safe_name} -"),
            artifact: Some(name.clone()),
            size_bytes: Some(*sz),
        });
    }

    steps.push(StagedInstallStep {
        phase: "commit".to_owned(),
        command: format!("pm install-commit {session_token}"),
        artifact: None,
        size_bytes: None,
    });

    Ok(steps)
}

/// Safely extracts an inspected bundle into `dest_dir`, enforcing real streaming byte caps
/// and removing all partial output if any archive violation or I/O error occurs.
pub fn extract_package_bundle(
    path: &Path,
    dest_dir: &Path,
    limits: &ZipSafetyLimits,
) -> Result<ExtractedBundle> {
    let plan = inspect_package_bundle(path, limits)?;
    fs::create_dir_all(dest_dir)?;
    let canonical_dest = fs::canonicalize(dest_dir)?;

    if plan.format == PackageFormat::Apk {
        let target = canonical_dest.join(&plan.file_name);
        validate_archive_entry_path(&plan.file_name)?;
        fs::copy(path, &target)?;
        return Ok(ExtractedBundle {
            plan,
            output_dir: canonical_dest,
            split_paths: vec![target],
            obb_paths: Vec::new(),
        });
    }

    let result = extract_zip_contents(path, &canonical_dest, limits, &plan);
    if result.is_err() {
        let _ = fs::remove_dir_all(&canonical_dest);
    }
    result
}

fn extract_zip_contents(
    path: &Path,
    canonical_dest: &Path,
    limits: &ZipSafetyLimits,
    plan: &PackageBundlePlan,
) -> Result<ExtractedBundle> {
    let file = File::open(path)?;
    let mut archive = ZipArchive::new(file).map_err(|err| {
        AegisError::invalid_manifest(format!("Failed opening package archive: {err}"))
    })?;

    if archive.len() > limits.max_entry_count {
        return Err(zip_slip_err("Archive entry count exceeded limit."));
    }

    let mut total_written = 0u64;
    let mut split_paths = Vec::new();
    let mut obb_paths = Vec::new();

    for idx in 0..archive.len() {
        let mut entry = archive.by_index(idx).map_err(|err| {
            AegisError::invalid_manifest(format!("Failed reading archive entry #{idx}: {err}"))
        })?;
        let raw_name = entry.name().to_owned();
        if is_zip_symlink(entry.unix_mode()) {
            return Err(zip_slip_err(format!(
                "Refusing symlink entry '{raw_name}'."
            )));
        }
        if raw_name.starts_with('/') {
            return Err(zip_slip_err(format!(
                "Archive entry uses an absolute path: '{raw_name}'."
            )));
        }
        let trimmed = raw_name.trim_end_matches('/');
        if trimmed.is_empty() && entry.is_dir() {
            continue;
        }
        let rel = validate_archive_entry_path(trimmed)?;
        let out_path = canonical_dest.join(&rel);
        if !out_path.starts_with(canonical_dest) {
            return Err(zip_slip_err(format!(
                "Resolved path escapes extraction directory: '{raw_name}'."
            )));
        }

        if entry.is_dir() {
            fs::create_dir_all(&out_path)?;
            continue;
        }
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent)?;
        }

        let remaining = limits
            .max_total_uncompressed_bytes
            .saturating_sub(total_written);
        let entry_cap = limits.max_entry_uncompressed_bytes.min(remaining);
        let mut limited_reader = (&mut entry).take(entry_cap.saturating_add(1));
        let mut out_file = File::create(&out_path)?;
        let mut buf = [0u8; HASH_BUFFER_SIZE];
        let mut written_entry = 0u64;

        loop {
            let n = limited_reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            written_entry = written_entry.saturating_add(n as u64);
            if written_entry > entry_cap {
                return Err(zip_slip_err(format!(
                    "Actual decompressed size of '{raw_name}' exceeded safety cap ({entry_cap} bytes)."
                )));
            }
            out_file.write_all(&buf[..n])?;
        }
        total_written = total_written.saturating_add(written_entry);

        let slash = path_to_slash_string(&rel);
        if plan.split_apks.iter().any(|s| s == &slash) {
            split_paths.push(out_path);
        } else if plan.obb_files.iter().any(|s| s == &slash) {
            obb_paths.push(out_path);
        }
    }

    Ok(ExtractedBundle {
        plan: plan.clone(),
        output_dir: canonical_dest.to_path_buf(),
        split_paths,
        obb_paths,
    })
}

fn read_bounded_entry(
    archive: &mut ZipArchive<File>,
    name: &str,
    max_bytes: u64,
) -> Result<Vec<u8>> {
    let mut entry = archive.by_name(name).map_err(|err| {
        AegisError::invalid_manifest(format!("Missing required archive entry '{name}': {err}"))
    })?;
    let mut limited = (&mut entry).take(max_bytes.saturating_add(1));
    let mut buf = Vec::new();
    limited.read_to_end(&mut buf)?;
    if buf.len() as u64 > max_bytes {
        return Err(zip_slip_err(format!(
            "Metadata entry '{name}' exceeds maximum size of {max_bytes} bytes."
        )));
    }
    Ok(buf)
}

fn sanitize_pm_split_name(raw: &str) -> Result<String> {
    let base = raw.rsplit('/').next().unwrap_or(raw);
    if base.is_empty()
        || !base
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        return Err(AegisError::invalid_input(format!(
            "Unsafe split APK filename for pm command: '{raw}'."
        )));
    }
    Ok(base.to_owned())
}

fn json_scalar_to_string(v: serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s,
        other => other.to_string(),
    }
}

fn path_to_slash_string(path: &Path) -> String {
    path.components()
        .filter_map(|c| match c {
            Component::Normal(s) => s.to_str(),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}
