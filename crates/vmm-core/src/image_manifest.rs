use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha1::Digest as _;
use sha1::Sha1;
use sha2::Sha256;

use crate::error::{AegisError, AegisErrorCode, Result};

/// Digest algorithm declared by an upstream guest image manifest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChecksumAlgorithm {
    Sha1,
    Sha256,
}

/// Single verified guest system image entry in the dual first-run manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GuestImageEntry {
    pub id: String,
    pub label: String,
    pub default: bool,
    pub version: String,
    pub android_api: u32,
    pub download_url: String,
    pub checksum_algorithm: ChecksumAlgorithm,
    pub expected_checksum: String,
    pub size_bytes: u64,
    pub license: String,
    pub source_note: String,
    pub partitions: Vec<String>,
}

/// Dual-manifest catalog of verified upstream open-source Android guest images.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GuestImageManifest {
    pub schema_version: String,
    pub images: Vec<GuestImageEntry>,
}

/// Result of streaming checksum verification over a downloaded guest image file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifiedFileDigest {
    pub algorithm: ChecksumAlgorithm,
    pub verified_upstream_digest: String,
    pub local_sha256: String,
    pub bytes_read: u64,
}

/// Returns the default dual guest image manifest containing ONLY verified upstream entries.
///
/// Sources verified in Step 0 (`PROJECT.md`):
/// - AOSP x86_64 API 36 rev 2 from Google `sys-img2-3.xml` (`sha1`)
/// - Bliss OS `v16.9.7` Generic FOSS from SourceForge (`.iso.sha256`)
#[must_use]
pub fn default_guest_image_manifest() -> GuestImageManifest {
    GuestImageManifest {
        schema_version: "1.0.0".to_owned(),
        images: vec![
            GuestImageEntry {
                id: "aosp-x86_64-api36".to_owned(),
                label: "AOSP x86_64 System Image (API 36 rev 2)".to_owned(),
                default: true,
                version: "36_r02".to_owned(),
                android_api: 36,
                download_url: "https://dl.google.com/android/repository/sys-img/android/x86_64-36_r02.zip"
                    .to_owned(),
                checksum_algorithm: ChecksumAlgorithm::Sha1,
                expected_checksum: "829c076e8ff448a336097ae25a355b495ba36e2c".to_owned(),
                size_bytes: 844_217_077,
                license: "android-sdk-license".to_owned(),
                source_note:
                    "Verified against Google sys-img2-3.xml (sha1). Records local SHA-256 after verification. \
                     User-supplied Cuttlefish zip + build ID archives are also supported."
                        .to_owned(),
                partitions: vec![
                    "misc".to_owned(),
                    "boot_a".to_owned(),
                    "boot_b".to_owned(),
                    "init_boot_a".to_owned(),
                    "init_boot_b".to_owned(),
                    "vendor_boot_a".to_owned(),
                    "vendor_boot_b".to_owned(),
                    "vbmeta_a".to_owned(),
                    "vbmeta_b".to_owned(),
                    "super".to_owned(),
                    "userdata".to_owned(),
                    "metadata".to_owned(),
                    "frp".to_owned(),
                ],
            },
            GuestImageEntry {
                id: "bliss-os-x86_64-v16.9.7".to_owned(),
                label: "Bliss OS x86_64 v16.9.7 Generic FOSS (Optional)".to_owned(),
                default: false,
                version: "16.9.7".to_owned(),
                android_api: 33,
                download_url: "https://sourceforge.net/projects/blissos-x86/files/Official/BlissOS16/FOSS/Generic/Bliss-v16.9.7-x86_64-OFFICIAL-foss-20241011.iso/download"
                    .to_owned(),
                checksum_algorithm: ChecksumAlgorithm::Sha256,
                expected_checksum:
                    "735cb962ec6bd92b62eb82a812831a38d79a0dfdf12b7973d2d0f7ab001ba68e".to_owned(),
                size_bytes: 2_342_518_784,
                license: "Apache-2.0 / GPL-2.0 (upstream ISO components)".to_owned(),
                source_note:
                    "Verified against SourceForge upstream .iso.sha256. Direct image assembly is \
                     recommended because Bliss OS 16 AUTO_INSTALL prompts interactively."
                        .to_owned(),
                partitions: vec!["iso".to_owned(), "userdata".to_owned(), "frp".to_owned()],
            },
        ],
    }
}

/// RAII guard owning a temporary `.part` download file.
/// Automatically deletes the `.part` file on drop unless [`Self::commit_to`] succeeds.
pub struct DownloadPartGuard {
    part_path: PathBuf,
    committed: bool,
}

impl DownloadPartGuard {
    /// Wraps `part_path` so incomplete or corrupt downloads never remain on disk.
    #[must_use]
    pub fn new(part_path: PathBuf) -> Self {
        Self {
            part_path,
            committed: false,
        }
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.part_path
    }

    /// Streams checksum verification over the `.part` file and atomically renames it to `dest`
    /// only when the digest matches `expected_hex`.
    pub fn verify_and_commit(
        mut self,
        dest: &Path,
        algorithm: ChecksumAlgorithm,
        expected_hex: &str,
    ) -> Result<VerifiedFileDigest> {
        let verified = verify_file_checksum_streaming(&self.part_path, algorithm, expected_hex)?;
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::rename(&self.part_path, dest)?;
        self.committed = true;
        Ok(verified)
    }
}

impl Drop for DownloadPartGuard {
    fn drop(&mut self) {
        if !self.committed && self.part_path.exists() {
            let _ = fs::remove_file(&self.part_path);
        }
    }
}

/// Streams a file through both the requested upstream digest check (SHA-1 or SHA-256)
/// and local SHA-256 calculation. Returns `SHA1_MISMATCH` or `SHA256_MISMATCH` if the
/// file does not match `expected_hex`.
pub fn verify_file_checksum_streaming(
    path: &Path,
    algorithm: ChecksumAlgorithm,
    expected_hex: &str,
) -> Result<VerifiedFileDigest> {
    let normalized_expected = expected_hex.trim().to_ascii_lowercase();
    let expected_len = match algorithm {
        ChecksumAlgorithm::Sha1 => 40,
        ChecksumAlgorithm::Sha256 => 64,
    };
    if normalized_expected.len() != expected_len
        || !normalized_expected.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(AegisError::invalid_manifest(format!(
            "Invalid expected {algorithm:?} hex digest length or characters."
        )));
    }

    let file = File::open(path)?;
    let mut reader = BufReader::with_capacity(64 * 1024, file);
    let mut sha1_hasher = Sha1::new();
    let mut sha256_hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut bytes_read = 0u64;

    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        bytes_read = bytes_read.saturating_add(n as u64);
        if matches!(algorithm, ChecksumAlgorithm::Sha1) {
            sha1_hasher.update(&buf[..n]);
        }
        sha256_hasher.update(&buf[..n]);
    }

    let local_sha256 = hex::encode(sha256_hasher.finalize());
    let actual_upstream = match algorithm {
        ChecksumAlgorithm::Sha1 => hex::encode(sha1_hasher.finalize()),
        ChecksumAlgorithm::Sha256 => local_sha256.clone(),
    };

    if !constant_time_eq_ascii(actual_upstream.as_bytes(), normalized_expected.as_bytes()) {
        let code = match algorithm {
            ChecksumAlgorithm::Sha1 => AegisErrorCode::SHA1_MISMATCH,
            ChecksumAlgorithm::Sha256 => AegisErrorCode::SHA256_MISMATCH,
        };
        return Err(AegisError::new(
            code,
            format!(
                "Checksum mismatch for {}: expected {normalized_expected}, got {actual_upstream}",
                path.display()
            ),
            true,
            Some(
                "Delete any partial download and retry fetching from the upstream URL.".to_owned(),
            ),
        ));
    }

    Ok(VerifiedFileDigest {
        algorithm,
        verified_upstream_digest: actual_upstream,
        local_sha256,
        bytes_read,
    })
}

fn constant_time_eq_ascii(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn default_manifest_contains_only_verified_dual_entries() {
        let manifest = default_guest_image_manifest();
        assert_eq!(manifest.images.len(), 2);

        let aosp = &manifest.images[0];
        assert!(aosp.default);
        assert_eq!(aosp.id, "aosp-x86_64-api36");
        assert_eq!(aosp.size_bytes, 844_217_077);
        assert_eq!(aosp.checksum_algorithm, ChecksumAlgorithm::Sha1);
        assert_eq!(
            aosp.expected_checksum,
            "829c076e8ff448a336097ae25a355b495ba36e2c"
        );

        let bliss = &manifest.images[1];
        assert!(!bliss.default);
        assert_eq!(bliss.id, "bliss-os-x86_64-v16.9.7");
        assert_eq!(bliss.size_bytes, 2_342_518_784);
        assert_eq!(bliss.checksum_algorithm, ChecksumAlgorithm::Sha256);
        assert_eq!(
            bliss.expected_checksum,
            "735cb962ec6bd92b62eb82a812831a38d79a0dfdf12b7973d2d0f7ab001ba68e"
        );
    }

    #[test]
    fn streaming_sha1_and_sha256_verify_and_clean_part_on_mismatch()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let part = dir.path().join("image.zip.part");
        let dest = dir.path().join("image.zip");
        let payload = b"aegisdroid-verified-payload";
        {
            let mut f = File::create(&part)?;
            f.write_all(payload)?;
        }

        let expected_sha1 = hex::encode(Sha1::digest(payload));
        let expected_sha256 = hex::encode(Sha256::digest(payload));

        let digest =
            verify_file_checksum_streaming(&part, ChecksumAlgorithm::Sha1, &expected_sha1)?;
        assert_eq!(digest.verified_upstream_digest, expected_sha1);
        assert_eq!(digest.local_sha256, expected_sha256);
        assert_eq!(digest.bytes_read, payload.len() as u64);

        // Wrong digest must fail and delete the .part file.
        let guard = DownloadPartGuard::new(part.clone());
        let err = guard.verify_and_commit(&dest, ChecksumAlgorithm::Sha256, &"0".repeat(64));
        assert_eq!(
            err.err().map(|e| e.code),
            Some(AegisErrorCode::SHA256_MISMATCH.to_owned())
        );
        assert!(!part.exists(), ".part file must be removed after mismatch");
        assert!(!dest.exists());

        // Matching digest must commit atomically.
        {
            let mut f = File::create(&part)?;
            f.write_all(payload)?;
        }
        let guard = DownloadPartGuard::new(part.clone());
        let ok = guard.verify_and_commit(&dest, ChecksumAlgorithm::Sha256, &expected_sha256)?;
        assert_eq!(ok.local_sha256, expected_sha256);
        assert!(dest.exists());
        assert!(!part.exists());
        Ok(())
    }
}
