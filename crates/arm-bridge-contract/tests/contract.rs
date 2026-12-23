use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;

use arm_bridge_contract::{
    ArchiveLimits, ArmBridgeManifest, ArmBridgeSource, ValidationOptions, import_local_archive,
    rollback_from_backup, uninstall, validate_bridge_lib_name, validate_remote_url,
    validate_sha256_hex, verify_archive_layout,
};
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use vmm_core::error::AegisErrorCode;
use zip::write::{SimpleFileOptions, ZipWriter};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn sha256_of_file(path: &std::path::Path) -> TestResult<String> {
    let bytes = fs::read(path)?;
    Ok(hex::encode(Sha256::digest(bytes)))
}

fn sample_manifest(api: u32, expected_sha: &str, bridge_lib: &str) -> ArmBridgeManifest {
    let mut props = BTreeMap::new();
    props.insert("ro.enable.native.bridge.exec".to_owned(), "1".to_owned());
    ArmBridgeManifest {
        name: "Synthetic Contract Fixture".to_owned(),
        version: "1.0.0".to_owned(),
        provider: "user-supplied".to_owned(),
        android_api: api,
        host_arch: "x86_64".to_owned(),
        guest_abis: vec!["arm64-v8a".to_owned()],
        bridge_lib: bridge_lib.to_owned(),
        props,
        source: ArmBridgeSource::LocalArchive {
            path: "fixture.zip".to_owned(),
        },
        expected_sha256: expected_sha.to_owned(),
        verified: false,
        license_notice: "User-supplied synthetic unit test archive only.".to_owned(),
    }
}

fn write_valid_archive(
    archive_path: &std::path::Path,
    api: u32,
    bridge_lib: &str,
    embedded_sha: Option<&str>,
) -> TestResult<String> {
    let dummy_sha =
        embedded_sha.unwrap_or("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let manifest = sample_manifest(api, dummy_sha, bridge_lib);
    let manifest_json = serde_json::to_vec_pretty(&manifest)?;

    let f = File::create(archive_path)?;
    let mut z = ZipWriter::new(f);
    let opts = SimpleFileOptions::default();
    z.start_file("translator.json", opts)?;
    z.write_all(&manifest_json)?;
    z.start_file(format!("system/lib64/{bridge_lib}"), opts)?;
    z.write_all(b"synthetic-bridge-placeholder-bytes")?;
    z.start_file("system/etc/init/bridge.rc", opts)?;
    z.write_all(b"on property:sys.boot_completed=1\n")?;
    z.finish()?;

    sha256_of_file(archive_path)
}

#[test]
fn manifest_validation_rules() -> TestResult {
    let good_sha = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    assert_eq!(validate_sha256_hex(&good_sha.to_uppercase())?, good_sha);
    assert!(validate_sha256_hex("").is_err());
    assert!(validate_sha256_hex("deadbeef").is_err());
    assert!(validate_sha256_hex(&"z".repeat(64)).is_err());

    assert!(
        validate_remote_url(
            "https://example.invalid/pkg.zip",
            &ValidationOptions::default()
        )
        .is_ok()
    );
    assert!(
        validate_remote_url(
            "http://example.invalid/pkg.zip",
            &ValidationOptions::default()
        )
        .is_err()
    );
    assert!(
        validate_remote_url(
            "http://127.0.0.1:8080/pkg.zip",
            &ValidationOptions::default()
        )
        .is_err()
    );
    assert!(
        validate_remote_url(
            "http://127.0.0.1:8080/pkg.zip",
            &ValidationOptions {
                allow_loopback_http: true
            }
        )
        .is_ok()
    );
    assert!(
        validate_remote_url(
            "ftp://example.invalid/pkg.zip",
            &ValidationOptions::default()
        )
        .is_err()
    );
    assert!(
        validate_remote_url(
            "https://user:pass@example.invalid/pkg.zip",
            &ValidationOptions::default()
        )
        .is_err()
    );

    assert!(validate_bridge_lib_name("libtest_bridge.so").is_ok());
    assert!(validate_bridge_lib_name("../evil.so").is_err());
    assert!(validate_bridge_lib_name("sub/lib.so").is_err());
    assert!(validate_bridge_lib_name("lib.dll").is_err());

    let Err(mismatch) = sample_manifest(34, good_sha, "libtest_bridge.so")
        .validate(36, &ValidationOptions::default())
    else {
        return Err("expected API_LEVEL_MISMATCH".into());
    };
    assert_eq!(mismatch.code, AegisErrorCode::API_LEVEL_MISMATCH);
    Ok(())
}

#[test]
fn layout_verification_rejects_missing_entries_and_zip_slip() -> TestResult {
    let dir = TempDir::new()?;

    let missing_rc = dir.path().join("missing_rc.zip");
    {
        let f = File::create(&missing_rc)?;
        let mut z = ZipWriter::new(f);
        let opts = SimpleFileOptions::default();
        z.start_file("translator.json", opts)?;
        z.write_all(b"{}")?;
        z.start_file("system/lib64/libtest_bridge.so", opts)?;
        z.write_all(b"lib")?;
        z.finish()?;
    }
    assert!(
        verify_archive_layout(&missing_rc, "libtest_bridge.so", &ArchiveLimits::default()).is_err()
    );

    let traversal = dir.path().join("traversal.zip");
    {
        let f = File::create(&traversal)?;
        let mut z = ZipWriter::new(f);
        z.start_file("../escape.so", SimpleFileOptions::default())?;
        z.write_all(b"bad")?;
        z.finish()?;
    }
    let Err(err) =
        verify_archive_layout(&traversal, "libtest_bridge.so", &ArchiveLimits::default())
    else {
        return Err("expected ZIP_SLIP_REJECTED".into());
    };
    assert_eq!(err.code, AegisErrorCode::ZIP_SLIP_REJECTED);
    Ok(())
}

#[test]
fn import_sha256_mismatch_removes_temp_files_and_api_mismatch_aborts() -> TestResult {
    let dir = TempDir::new()?;
    let archive = dir.path().join("bridge.zip");
    let actual_sha = write_valid_archive(&archive, 36, "libtest_bridge.so", None)?;

    let install_root = dir.path().join("install");
    let backup_root = dir.path().join("backups");

    let bad_sha = "f".repeat(64);
    let Err(err) = import_local_archive(
        &archive,
        &bad_sha,
        36,
        &install_root,
        &backup_root,
        &ValidationOptions::default(),
        &ArchiveLimits::default(),
    ) else {
        return Err("expected SHA256_MISMATCH".into());
    };
    assert_eq!(err.code, AegisErrorCode::SHA256_MISMATCH);
    let leftovers: Vec<_> = fs::read_dir(&install_root)?
        .filter_map(std::result::Result::ok)
        .collect();
    assert!(leftovers.is_empty(), "expected staging temp files removed");

    let Err(api_err) = import_local_archive(
        &archive,
        &actual_sha,
        33,
        &install_root,
        &backup_root,
        &ValidationOptions::default(),
        &ArchiveLimits::default(),
    ) else {
        return Err("expected API_LEVEL_MISMATCH".into());
    };
    assert_eq!(api_err.code, AegisErrorCode::API_LEVEL_MISMATCH);
    let leftovers2: Vec<_> = fs::read_dir(&install_root)?
        .filter_map(std::result::Result::ok)
        .collect();
    assert!(leftovers2.is_empty());
    Ok(())
}

#[test]
fn import_and_rollback_restore_preexisting_files_and_clean_new_files() -> TestResult {
    let dir = TempDir::new()?;
    let install_root = dir.path().join("install");
    let backup_root = dir.path().join("backups");
    fs::create_dir_all(install_root.join("system/etc/init"))?;
    let existing_rc = install_root.join("system/etc/init/bridge.rc");
    fs::write(&existing_rc, b"original-init-rc")?;

    let archive = dir.path().join("valid_bridge.zip");
    let archive_sha = write_valid_archive(&archive, 36, "libtest_bridge.so", None)?;

    let imported = import_local_archive(
        &archive,
        &archive_sha,
        36,
        &install_root,
        &backup_root,
        &ValidationOptions::default(),
        &ArchiveLimits::default(),
    )?;
    assert!(imported.manifest.verified);
    assert_eq!(imported.computed_sha256, archive_sha);
    assert_eq!(imported.manifest.expected_sha256, archive_sha);
    assert_eq!(
        imported.backup.replaced_files,
        vec!["system/etc/init/bridge.rc"]
    );
    assert!(install_root.join("system/lib64/libtest_bridge.so").exists());
    assert_eq!(
        fs::read(&existing_rc)?,
        b"on property:sys.boot_completed=1\n"
    );

    let part_files: Vec<_> = fs::read_dir(&install_root)?
        .filter_map(std::result::Result::ok)
        .filter(|e| e.file_name().to_string_lossy().ends_with(".part"))
        .collect();
    assert!(part_files.is_empty());

    let desc_path = std::path::PathBuf::from(&imported.backup_descriptor_path);
    let rolled = rollback_from_backup(&desc_path)?;
    assert!(
        rolled
            .removed_files
            .contains(&"system/lib64/libtest_bridge.so".to_owned())
    );
    assert!(rolled.removed_files.contains(&"translator.json".to_owned()));
    assert_eq!(rolled.restored_files, vec!["system/etc/init/bridge.rc"]);
    assert!(!install_root.join("system/lib64/libtest_bridge.so").exists());
    assert!(!install_root.join("system/lib64").exists());
    assert_eq!(fs::read(&existing_rc)?, b"original-init-rc");

    let manifest_path = install_root.join("translator.json");
    fs::write(&manifest_path, b"{}")?;
    let rep = uninstall(&install_root, None)?;
    assert_eq!(rep.removed_files, vec!["translator.json"]);
    assert!(!manifest_path.exists());

    let tampered_path = dir.path().join("tampered_backup.json");
    let tampered = arm_bridge_contract::BackupDescriptor {
        installed_files: vec!["../escape.txt".to_owned()],
        replaced_files: Vec::new(),
        ..imported.backup
    };
    fs::write(&tampered_path, serde_json::to_vec_pretty(&tampered)?)?;
    let Err(err) = rollback_from_backup(&tampered_path) else {
        return Err("expected ZIP_SLIP_REJECTED on tampered backup descriptor".into());
    };
    assert_eq!(err.code, AegisErrorCode::ZIP_SLIP_REJECTED);
    Ok(())
}
