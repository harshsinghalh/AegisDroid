use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::error::{AegisError, Result};
use crate::overlay::write_json_atomic;

/// Caveat carried by every snapshot record because upstream `crosvm` snapshotting is experimental.
pub const UPSTREAM_SNAPSHOT_CAVEAT: &str = "Upstream google/crosvm marks snapshotting as highly experimental with an unstable CBOR \
     directory format and limited device coverage.";

/// Persistent metadata for one suspend/resume snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotMetadata {
    pub id: Uuid,
    pub instance_id: Uuid,
    pub label: String,
    pub snapshot_dir: PathBuf,
    pub manifest_sha256: Option<String>,
    pub total_bytes: u64,
    pub created_at: DateTime<Utc>,
    /// Always `true` until upstream `crosvm` stabilizes snapshot format and device coverage.
    pub experimental_upstream: bool,
    pub caveat: String,
}

/// Manages snapshot metadata and constructs `crosvm` suspend/resume control commands.
#[derive(Debug, Clone)]
pub struct SnapshotManager {
    root_dir: PathBuf,
}

impl SnapshotManager {
    pub fn new(root_dir: PathBuf) -> Result<Self> {
        fs::create_dir_all(&root_dir)?;
        Ok(Self { root_dir })
    }

    /// Builds the `crosvm snapshot take` argv targeting a Windows named pipe control socket.
    #[must_use]
    pub fn build_suspend_command(
        crosvm_exe: &Path,
        control_pipe: &str,
        snapshot_dir: &Path,
    ) -> Vec<String> {
        vec![
            crosvm_exe.display().to_string(),
            "snapshot".to_owned(),
            "take".to_owned(),
            snapshot_dir.display().to_string(),
            control_pipe.to_owned(),
        ]
    }

    /// Builds the `crosvm run-mp --restore` resume flag pair.
    #[must_use]
    pub fn build_resume_args(snapshot_dir: &Path) -> Vec<String> {
        vec!["--restore".to_owned(), snapshot_dir.display().to_string()]
    }

    /// Computes a deterministic SHA-256 digest across sorted snapshot files and records metadata.
    pub fn record_snapshot(
        &self,
        instance_id: Uuid,
        label: impl Into<String>,
        snapshot_dir: &Path,
    ) -> Result<SnapshotMetadata> {
        let id = Uuid::new_v4();
        let (digest, total_bytes) = if snapshot_dir.is_dir() {
            hash_directory(snapshot_dir)?
        } else {
            return Err(AegisError::invalid_input(format!(
                "snapshot directory '{}' does not exist",
                snapshot_dir.display()
            )));
        };

        let meta = SnapshotMetadata {
            id,
            instance_id,
            label: label.into(),
            snapshot_dir: snapshot_dir.to_path_buf(),
            manifest_sha256: Some(digest),
            total_bytes,
            created_at: Utc::now(),
            experimental_upstream: true,
            caveat: UPSTREAM_SNAPSHOT_CAVEAT.to_owned(),
        };
        write_json_atomic(&self.root_dir.join(format!("{id}.json")), &meta)?;
        Ok(meta)
    }

    /// Re-verifies the snapshot directory digest against stored metadata.
    pub fn verify_snapshot(&self, id: Uuid) -> Result<bool> {
        let path = self.root_dir.join(format!("{id}.json"));
        let raw = fs::read_to_string(path)?;
        let meta: SnapshotMetadata = serde_json::from_str(&raw)?;
        let Some(expected) = meta.manifest_sha256 else {
            return Ok(false);
        };
        let (actual, _) = hash_directory(&meta.snapshot_dir)?;
        Ok(actual == expected)
    }

    /// Lists all recorded snapshots sorted newest first.
    pub fn list_snapshots(&self) -> Result<Vec<SnapshotMetadata>> {
        let mut out = Vec::new();
        for entry in fs::read_dir(&self.root_dir)? {
            let p = entry?.path();
            if p.extension().and_then(|e| e.to_str()) == Some("json") {
                let raw = fs::read_to_string(p)?;
                out.push(serde_json::from_str(&raw)?);
            }
        }
        out.sort_by_key(|a: &SnapshotMetadata| std::cmp::Reverse(a.created_at));
        Ok(out)
    }
}

fn hash_directory(dir: &Path) -> Result<(String, u64)> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir)? {
        let p = entry?.path();
        if p.is_file() {
            files.push(p);
        }
    }
    files.sort();

    let mut hasher = Sha256::new();
    let mut total_bytes = 0u64;
    let mut buf = [0u8; 32 * 1024];

    for path in files {
        let rel = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        hasher.update(rel.as_bytes());
        hasher.update([0u8]);
        let mut reader = BufReader::new(File::open(&path)?);
        loop {
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            total_bytes = total_bytes.saturating_add(n as u64);
            hasher.update(&buf[..n]);
        }
    }
    Ok((hex::encode(hasher.finalize()), total_bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_verifies_and_detects_snapshot_tampering()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let snap_dir = dir.path().join("snap-a");
        fs::create_dir_all(&snap_dir)?;
        fs::write(snap_dir.join("vm.cbor"), b"snapshot-state-v1")?;

        let mgr = SnapshotManager::new(dir.path().join("meta"))?;
        let meta = mgr.record_snapshot(Uuid::new_v4(), "Checkpoint 1", &snap_dir)?;
        assert!(meta.experimental_upstream);
        assert!(mgr.verify_snapshot(meta.id)?);
        assert_eq!(mgr.list_snapshots()?.len(), 1);

        let cmd = SnapshotManager::build_suspend_command(
            Path::new("crosvm.exe"),
            r"\\.\pipe\aegis-1-crosvm",
            &snap_dir,
        );
        assert_eq!(cmd[1], "snapshot");
        assert_eq!(cmd[2], "take");

        fs::write(snap_dir.join("vm.cbor"), b"tampered")?;
        assert!(!mgr.verify_snapshot(meta.id)?);
        Ok(())
    }
}
