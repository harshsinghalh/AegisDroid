//! Opt-in ARM64-to-x86_64 native translation contract, manifest validator,
//! SHA-256 verifier, layout checker, and backup/rollback installer helper.
//!
//! Contains zero proprietary blobs and zero hardcoded third-party mirror URLs.

pub mod installer;
pub mod manifest;

pub use installer::{
    ArchiveLayoutReport, ArchiveLimits, BackupDescriptor, ImportResult, RollbackReport,
    TRANSLATOR_MANIFEST_FILE, import_local_archive, rollback_from_backup, uninstall,
    validate_entry_path, verify_archive_layout,
};
pub use manifest::{
    ArmBridgeManifest, ArmBridgeSource, ArmBridgeStatus, ValidationOptions,
    validate_bridge_lib_name, validate_local_archive_path_str, validate_remote_url,
    validate_sha256_hex,
};
