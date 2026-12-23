use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{BufReader, Read, Write};
use std::path::{Component, Path, PathBuf};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;
use vmm_core::error::{AegisError, AegisErrorCode, Result};
use zip::ZipArchive;

use crate::manifest::{
    ArmBridgeManifest, ValidationOptions, validate_local_archive_path_str, validate_sha256_hex,
};

pub const TRANSLATOR_MANIFEST_FILE: &str = "translator.json";
const IO_CHUNK_SIZE: usize = 64 * 1024;
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
const DEFAULT_MAX_ENTRY_COUNT: usize = 2048;
const DEFAULT_MAX_ENTRY_BYTES: u64 = 512 * 1024 * 1024;
const DEFAULT_MAX_TOTAL_BYTES: u64 = 1024 * 1024 * 1024;

/// Size and entry bounds protecting archive inspection and extraction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArchiveLimits {
    pub max_entry_count: usize,
    pub max_entry_bytes: u64,
    pub max_total_bytes: u64,
}

impl Default for ArchiveLimits {
    fn default() -> Self {
        Self {
            max_entry_count: DEFAULT_MAX_ENTRY_COUNT,
            max_entry_bytes: DEFAULT_MAX_ENTRY_BYTES,
            max_total_bytes: DEFAULT_MAX_TOTAL_BYTES,
        }
    }
}

/// Summary of required ARM bridge directory layout checks inside a candidate archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveLayoutReport {
    pub has_translator_json: bool,
    pub has_bridge_lib: bool,
    pub expected_bridge_lib_path: String,
    pub init_rc_files: Vec<String>,
    pub entries: Vec<String>,
}

/// Persistent backup descriptor enabling clean rollback and uninstall.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupDescriptor {
    pub backup_id: String,
    pub created_at: String,
    pub target_dir: String,
    pub backup_dir: String,
    pub installed_files: Vec<String>,
    pub replaced_files: Vec<String>,
    pub archive_sha256: String,
    #[serde(default)]
    pub previous_props: BTreeMap<String, String>,
}

/// Outcome returned after a verified local ARM bridge archive import.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportResult {
    pub manifest: ArmBridgeManifest,
    pub computed_sha256: String,
    pub layout: ArchiveLayoutReport,
    pub backup: BackupDescriptor,
    pub backup_descriptor_path: String,
}

/// Summary returned after rolling back or uninstalling an ARM bridge slot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RollbackReport {
    pub removed_files: Vec<String>,
    pub restored_files: Vec<String>,
}

/// Validates a zip entry path strictly against zip-slip, backslashes, drive prefixes, and NUL bytes.
pub fn validate_entry_path(raw: &str) -> Result<PathBuf> {
    if raw.is_empty() {
        return Err(zip_slip("Archive entry path is empty."));
    }
    if raw.contains('\0') || raw.chars().any(char::is_control) {
        return Err(zip_slip(format!(
            "Archive entry contains forbidden control character: '{raw}'."
        )));
    }
    if raw.contains('\\') {
        return Err(zip_slip(format!(
            "Archive entry contains forbidden backslash: '{raw}'."
        )));
    }
    if raw.starts_with('/') {
        return Err(zip_slip(format!(
            "Archive entry uses an absolute path: '{raw}'."
        )));
    }
    let bytes = raw.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(zip_slip(format!(
            "Archive entry uses a Windows drive prefix: '{raw}'."
        )));
    }

    let mut clean = PathBuf::new();
    for seg in raw.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err(zip_slip(format!(
                "Archive entry attempts parent traversal: '{raw}'."
            )));
        }
        clean.push(seg);
    }

    if clean.as_os_str().is_empty() {
        return Err(zip_slip(format!(
            "Archive entry resolves to empty path: '{raw}'."
        )));
    }
    for comp in clean.components() {
        if !matches!(comp, Component::Normal(_)) {
            return Err(zip_slip(format!(
                "Archive entry contains non-normal component: '{raw}'."
            )));
        }
    }
    Ok(clean)
}

fn is_zip_symlink(unix_mode: Option<u32>) -> bool {
    unix_mode.is_some_and(|m| (m & 0o170000) == 0o120000)
}

fn zip_slip(msg: impl Into<String>) -> AegisError {
    AegisError::new(AegisErrorCode::ZIP_SLIP_REJECTED, msg, true, None)
}

/// Checks required directory layout inside `archive_path`:
/// - `translator.json`
/// - `system/lib64/<bridge_lib>`
/// - at least one `system/etc/init/*.rc`
pub fn verify_archive_layout(
    archive_path: &Path,
    bridge_lib: &str,
    limits: &ArchiveLimits,
) -> Result<ArchiveLayoutReport> {
    let file = File::open(archive_path)?;
    let mut archive = ZipArchive::new(file).map_err(|err| {
        AegisError::invalid_manifest(format!("Invalid ARM bridge ZIP archive: {err}"))
    })?;

    if archive.len() > limits.max_entry_count {
        return Err(zip_slip(format!(
            "ARM bridge archive entry count ({}) exceeds limit ({}).",
            archive.len(),
            limits.max_entry_count
        )));
    }

    let expected_lib_path = format!("system/lib64/{bridge_lib}");
    let mut has_translator_json = false;
    let mut has_bridge_lib = false;
    let mut init_rc_files = Vec::new();
    let mut entries = Vec::new();
    let mut total_size = 0u64;

    for idx in 0..archive.len() {
        let entry = archive.by_index(idx).map_err(|err| {
            AegisError::invalid_manifest(format!("Failed reading archive entry #{idx}: {err}"))
        })?;
        let raw_name = entry.name().to_owned();
        if is_zip_symlink(entry.unix_mode()) {
            return Err(zip_slip(format!(
                "ARM bridge archive contains symlink entry '{raw_name}'."
            )));
        }
        if raw_name.starts_with('/') {
            return Err(zip_slip(format!(
                "ARM bridge archive uses absolute path '{raw_name}'."
            )));
        }
        let trimmed = raw_name.trim_end_matches('/');
        if trimmed.is_empty() && entry.is_dir() {
            continue;
        }
        let clean = validate_entry_path(trimmed)?;
        let slash = path_to_slash(&clean);

        if entry.size() > limits.max_entry_bytes {
            return Err(zip_slip(format!(
                "ARM bridge entry '{slash}' exceeds byte limit ({}).",
                limits.max_entry_bytes
            )));
        }
        total_size = total_size
            .checked_add(entry.size())
            .ok_or_else(|| zip_slip("Archive uncompressed size overflowed u64."))?;
        if total_size > limits.max_total_bytes {
            return Err(zip_slip(format!(
                "ARM bridge archive total size exceeds limit ({}).",
                limits.max_total_bytes
            )));
        }

        if entry.is_dir() {
            continue;
        }

        if slash == TRANSLATOR_MANIFEST_FILE {
            has_translator_json = true;
        } else if slash == expected_lib_path {
            has_bridge_lib = true;
        } else if slash.starts_with("system/etc/init/") && slash.ends_with(".rc") {
            init_rc_files.push(slash.clone());
        }
        entries.push(slash);
    }

    if !has_translator_json {
        return Err(AegisError::invalid_manifest(
            "ARM bridge archive is missing required root translator.json.",
        ));
    }
    if !has_bridge_lib {
        return Err(AegisError::invalid_manifest(format!(
            "ARM bridge archive is missing required library '{expected_lib_path}'."
        )));
    }
    if init_rc_files.is_empty() {
        return Err(AegisError::invalid_manifest(
            "ARM bridge archive is missing required init script under system/etc/init/*.rc.",
        ));
    }

    Ok(ArchiveLayoutReport {
        has_translator_json,
        has_bridge_lib,
        expected_bridge_lib_path: expected_lib_path,
        init_rc_files,
        entries,
    })
}

/// Copies a source file to a temp staging file while computing streaming SHA-256.
fn copy_and_hash_to_temp(src: &Path, staging_path: &Path) -> Result<String> {
    let input = File::open(src)?;
    let mut reader = BufReader::new(input);
    let mut out = File::create(staging_path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; IO_CHUNK_SIZE];

    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        out.write_all(&buf[..n])?;
    }
    out.flush()?;
    Ok(hex::encode(hasher.finalize()))
}

fn sha256_equal(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if ab.len() != bb.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in ab.iter().zip(bb.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Imports a user-supplied local ARM translation archive with SHA-256 verification,
/// guest API level matching, zip-slip protection, layout verification, backup creation,
/// and automatic temp cleanup / rollback on failure.
pub fn import_local_archive(
    archive_path: &Path,
    expected_sha256: &str,
    target_android_api: u32,
    install_root: &Path,
    backup_root: &Path,
    opts: &ValidationOptions,
    limits: &ArchiveLimits,
) -> Result<ImportResult> {
    let archive_path_str = archive_path.to_string_lossy();
    validate_local_archive_path_str(&archive_path_str)?;
    let expected_norm = validate_sha256_hex(expected_sha256)?;

    fs::create_dir_all(install_root)?;
    fs::create_dir_all(backup_root)?;

    let staging_path = install_root.join(format!(".arm-bridge-{}.part", Uuid::new_v4()));
    let result = run_staged_import(
        archive_path,
        &staging_path,
        &expected_norm,
        target_android_api,
        install_root,
        backup_root,
        opts,
        limits,
    );

    // Always remove the staging temp file regardless of outcome.
    let _ = fs::remove_file(&staging_path);
    result
}

#[allow(clippy::too_many_arguments)]
fn run_staged_import(
    archive_path: &Path,
    staging_path: &Path,
    expected_norm: &str,
    target_android_api: u32,
    install_root: &Path,
    backup_root: &Path,
    opts: &ValidationOptions,
    limits: &ArchiveLimits,
) -> Result<ImportResult> {
    let computed = copy_and_hash_to_temp(archive_path, staging_path)?;
    if !sha256_equal(&computed, expected_norm) {
        return Err(AegisError::new(
            AegisErrorCode::SHA256_MISMATCH,
            format!(
                "ARM bridge archive SHA-256 mismatch: expected {expected_norm}, computed {computed}."
            ),
            true,
            Some("Re-check the archive digest and confirm the file was not corrupted or tampered with.".to_owned()),
        ));
    }

    let manifest_raw = read_manifest_from_zip(staging_path)?;
    let mut manifest: ArmBridgeManifest = serde_json::from_slice(&manifest_raw).map_err(|err| {
        AegisError::invalid_manifest(format!(
            "Invalid translator.json in ARM bridge archive: {err}"
        ))
    })?;
    manifest.validate(target_android_api, opts)?;

    let layout = verify_archive_layout(staging_path, &manifest.bridge_lib, limits)?;

    let canonical_install = fs::canonicalize(install_root)?;
    let backup_id = format!("bak-{}", Uuid::new_v4());
    let backup_dir = backup_root.join(&backup_id);
    fs::create_dir_all(&backup_dir)?;
    let canonical_backup = fs::canonicalize(&backup_dir)?;

    let previous_props = read_existing_manifest_props(&canonical_install);
    let mut replaced_files = Vec::new();
    let mut installed_files = Vec::new();

    for rel_slash in &layout.entries {
        let rel = validate_entry_path(rel_slash)?;
        let dst = canonical_install.join(&rel);
        if dst.exists() && dst.is_file() {
            let bak_dst = canonical_backup.join(&rel);
            if let Some(parent) = bak_dst.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(&dst, &bak_dst)?;
            replaced_files.push(rel_slash.clone());
        }
        installed_files.push(rel_slash.clone());
    }

    let descriptor = BackupDescriptor {
        backup_id,
        created_at: Utc::now().to_rfc3339(),
        target_dir: canonical_install.to_string_lossy().into_owned(),
        backup_dir: canonical_backup.to_string_lossy().into_owned(),
        installed_files,
        replaced_files,
        archive_sha256: computed.clone(),
        previous_props,
    };

    let descriptor_path = canonical_backup.join("backup.json");
    write_json_atomic(&descriptor_path, &descriptor)?;

    if let Err(err) = extract_verified_zip(staging_path, &canonical_install, limits) {
        let _ = rollback_from_backup(&descriptor_path);
        return Err(err);
    }

    manifest.verified = true;
    manifest.expected_sha256 = computed.clone();
    write_json_atomic(&canonical_install.join(TRANSLATOR_MANIFEST_FILE), &manifest)?;

    Ok(ImportResult {
        manifest,
        computed_sha256: computed,
        layout,
        backup: descriptor,
        backup_descriptor_path: descriptor_path.to_string_lossy().into_owned(),
    })
}

fn read_manifest_from_zip(path: &Path) -> Result<Vec<u8>> {
    let file = File::open(path)?;
    let mut archive = ZipArchive::new(file).map_err(|err| {
        AegisError::invalid_manifest(format!("Invalid ARM bridge ZIP archive: {err}"))
    })?;
    let mut entry = archive.by_name(TRANSLATOR_MANIFEST_FILE).map_err(|_| {
        AegisError::invalid_manifest("ARM bridge archive is missing root translator.json.")
    })?;
    if is_zip_symlink(entry.unix_mode()) {
        return Err(zip_slip("translator.json must not be a symbolic link."));
    }
    let mut limited = (&mut entry).take(MAX_MANIFEST_BYTES.saturating_add(1));
    let mut buf = Vec::new();
    limited.read_to_end(&mut buf)?;
    if buf.len() as u64 > MAX_MANIFEST_BYTES {
        return Err(zip_slip("translator.json exceeds 1 MiB safety cap."));
    }
    Ok(buf)
}

fn extract_verified_zip(
    path: &Path,
    canonical_install: &Path,
    limits: &ArchiveLimits,
) -> Result<()> {
    let file = File::open(path)?;
    let mut archive = ZipArchive::new(file).map_err(|err| {
        AegisError::invalid_manifest(format!("Failed opening staged ARM bridge archive: {err}"))
    })?;

    let mut total_written = 0u64;
    for idx in 0..archive.len() {
        let mut entry = archive.by_index(idx).map_err(|err| {
            AegisError::invalid_manifest(format!("Failed reading entry #{idx}: {err}"))
        })?;
        let raw_name = entry.name().to_owned();
        if is_zip_symlink(entry.unix_mode()) {
            return Err(zip_slip(format!("Refusing symlink entry '{raw_name}'.")));
        }
        if raw_name.starts_with('/') {
            return Err(zip_slip(format!("Refusing absolute entry '{raw_name}'.")));
        }
        let trimmed = raw_name.trim_end_matches('/');
        if trimmed.is_empty() && entry.is_dir() {
            continue;
        }
        let rel = validate_entry_path(trimmed)?;
        let dst = canonical_install.join(&rel);
        if !dst.starts_with(canonical_install) {
            return Err(zip_slip(format!(
                "Entry '{raw_name}' escapes target install directory."
            )));
        }

        if entry.is_dir() {
            fs::create_dir_all(&dst)?;
            continue;
        }
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }

        let remaining = limits.max_total_bytes.saturating_sub(total_written);
        let cap = limits.max_entry_bytes.min(remaining);
        let mut limited = (&mut entry).take(cap.saturating_add(1));
        let mut out = File::create(&dst)?;
        let mut buf = [0u8; IO_CHUNK_SIZE];
        let mut written_entry = 0u64;
        loop {
            let n = limited.read(&mut buf)?;
            if n == 0 {
                break;
            }
            written_entry = written_entry.saturating_add(n as u64);
            if written_entry > cap {
                return Err(zip_slip(format!(
                    "Actual decompressed size of '{raw_name}' exceeded safety cap."
                )));
            }
            out.write_all(&buf[..n])?;
        }
        total_written = total_written.saturating_add(written_entry);
    }

    Ok(())
}

/// Restores overwritten files from backup and deletes newly installed files,
/// enforcing strict path containment inside `target_dir` and `backup_dir`.
pub fn rollback_from_backup(backup_descriptor_path: &Path) -> Result<RollbackReport> {
    let raw = fs::read_to_string(backup_descriptor_path)?;
    let descriptor: BackupDescriptor = serde_json::from_str(&raw)?;
    let target_dir = fs::canonicalize(&descriptor.target_dir)?;
    let backup_dir = fs::canonicalize(&descriptor.backup_dir)?;

    let mut removed_files = Vec::new();
    let mut restored_files = Vec::new();

    for rel_slash in &descriptor.installed_files {
        let rel = validate_entry_path(rel_slash)?;
        let path = target_dir.join(&rel);
        if !path.starts_with(&target_dir) {
            return Err(zip_slip(format!(
                "Backup descriptor entry escapes target directory: '{rel_slash}'."
            )));
        }
        if !descriptor.replaced_files.contains(rel_slash) && path.exists() && path.is_file() {
            fs::remove_file(&path)?;
            removed_files.push(rel_slash.clone());
            prune_empty_parents(&path, &target_dir);
        }
    }

    for rel_slash in &descriptor.replaced_files {
        let rel = validate_entry_path(rel_slash)?;
        let src = backup_dir.join(&rel);
        let dst = target_dir.join(&rel);
        if !src.starts_with(&backup_dir) || !dst.starts_with(&target_dir) {
            return Err(zip_slip(format!(
                "Backup restore entry escapes permitted directory: '{rel_slash}'."
            )));
        }
        if src.exists() && src.is_file() {
            if let Some(parent) = dst.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(&src, &dst)?;
            restored_files.push(rel_slash.clone());
        }
    }

    Ok(RollbackReport {
        removed_files,
        restored_files,
    })
}

/// Cleanly uninstalls an ARM bridge slot, restoring from `backup_descriptor_path` when present.
pub fn uninstall(
    install_root: &Path,
    backup_descriptor_path: Option<&Path>,
) -> Result<RollbackReport> {
    if let Some(desc_path) = backup_descriptor_path
        && desc_path.exists()
    {
        return rollback_from_backup(desc_path);
    }

    let mut removed_files = Vec::new();
    let manifest_path = install_root.join(TRANSLATOR_MANIFEST_FILE);
    if manifest_path.exists() {
        fs::remove_file(&manifest_path)?;
        removed_files.push(TRANSLATOR_MANIFEST_FILE.to_owned());
    }
    Ok(RollbackReport {
        removed_files,
        restored_files: Vec::new(),
    })
}

fn read_existing_manifest_props(install_root: &Path) -> BTreeMap<String, String> {
    let path = install_root.join(TRANSLATOR_MANIFEST_FILE);
    let Ok(raw) = fs::read_to_string(path) else {
        return BTreeMap::new();
    };
    let Ok(parsed) = serde_json::from_str::<ArmBridgeManifest>(&raw) else {
        return BTreeMap::new();
    };
    parsed.props
}

fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let encoded = serde_json::to_vec_pretty(value)?;
    let tmp = path.with_file_name(format!(
        ".{}.tmp",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("data.json")
    ));
    fs::write(&tmp, encoded)?;
    fs::rename(&tmp, path).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })?;
    Ok(())
}

fn prune_empty_parents(file_path: &Path, stop_at: &Path) {
    let mut current = file_path.parent();
    while let Some(dir) = current {
        if dir == stop_at || !dir.starts_with(stop_at) {
            break;
        }
        let is_empty = fs::read_dir(dir)
            .ok()
            .is_some_and(|mut it| it.next().is_none());
        if !is_empty {
            break;
        }
        if fs::remove_dir(dir).is_err() {
            break;
        }
        current = dir.parent();
    }
}

fn path_to_slash(path: &Path) -> String {
    path.components()
        .filter_map(|c| match c {
            Component::Normal(s) => s.to_str(),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}
