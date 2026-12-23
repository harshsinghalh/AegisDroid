use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::{AegisError, Result};

/// Magic bytes identifying a QEMU qcow2 image header (`"QFI\xfb"`).
pub const QCOW2_MAGIC: [u8; 4] = *b"QFI\xfb";

/// qcow2 format version 3.
pub const QCOW2_VERSION_3: u32 = 3;

/// Default cluster bits (`16` = 64 KiB clusters).
pub const DEFAULT_CLUSTER_BITS: u32 = 16;

/// Size in bytes of the fixed qcow2 v3 header.
pub const QCOW2_V3_HEADER_LEN: u32 = 104;

/// Parsed summary of a qcow2 v3 header for validation and tests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Qcow2HeaderInfo {
    pub magic: [u8; 4],
    pub version: u32,
    pub cluster_bits: u32,
    pub virtual_size_bytes: u64,
    pub l1_size: u32,
    pub refcount_order: u32,
    pub header_length: u32,
    pub backing_file: Option<String>,
}

/// Persistent metadata stored per emulator instance overlay.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceMetadata {
    pub id: Uuid,
    pub slug: String,
    pub name: String,
    pub base_image_path: PathBuf,
    pub overlay_path: PathBuf,
    pub virtual_size_bytes: u64,
    pub created_at: DateTime<Utc>,
    pub cloned_from: Option<Uuid>,
}

/// Manages per-instance CoW qcow2 v3 overlays and atomic JSON metadata.
#[derive(Debug, Clone)]
pub struct OverlayManager {
    root_dir: PathBuf,
}

impl OverlayManager {
    /// Creates an overlay manager rooted at `root_dir`.
    pub fn new(root_dir: PathBuf) -> Result<Self> {
        fs::create_dir_all(&root_dir)?;
        Ok(Self { root_dir })
    }

    #[must_use]
    pub fn root_dir(&self) -> &Path {
        &self.root_dir
    }

    /// Sanitizes an instance directory slug, rejecting path traversal or separators.
    pub fn validate_slug(slug: &str) -> Result<String> {
        let trimmed = slug.trim();
        if trimmed.is_empty() {
            return Err(AegisError::invalid_input("instance slug cannot be empty"));
        }
        if trimmed.contains("..")
            || trimmed.contains('/')
            || trimmed.contains('\\')
            || trimmed.contains('\0')
        {
            return Err(AegisError::invalid_input(format!(
                "instance slug '{trimmed}' contains forbidden path characters"
            )));
        }
        if !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(AegisError::invalid_input(format!(
                "instance slug '{trimmed}' must contain only ASCII letters, digits, '-', or '_'"
            )));
        }
        Ok(trimmed.to_owned())
    }

    fn instance_dir(&self, slug: &str) -> Result<PathBuf> {
        let clean = Self::validate_slug(slug)?;
        let path = self.root_dir.join(clean);
        if path.parent() != Some(self.root_dir.as_path()) {
            return Err(AegisError::invalid_input(
                "resolved instance path escaped root directory",
            ));
        }
        Ok(path)
    }

    /// Creates a new CoW qcow2 v3 overlay backed by `base_image_path`.
    pub fn create_instance(
        &self,
        slug: &str,
        name: impl Into<String>,
        base_image_path: &Path,
        virtual_size_bytes: u64,
    ) -> Result<InstanceMetadata> {
        let clean_slug = Self::validate_slug(slug)?;
        let dir = self.instance_dir(&clean_slug)?;
        if dir.exists() {
            return Err(AegisError::invalid_input(format!(
                "instance '{clean_slug}' already exists"
            )));
        }
        fs::create_dir_all(&dir)?;

        let overlay_path = dir.join("overlay.qcow2");
        if let Err(err) = write_qcow2_v3_header(&overlay_path, base_image_path, virtual_size_bytes)
        {
            let _ = fs::remove_dir_all(&dir);
            return Err(err);
        }

        let meta = InstanceMetadata {
            id: Uuid::new_v4(),
            slug: clean_slug,
            name: name.into(),
            base_image_path: base_image_path.to_path_buf(),
            overlay_path,
            virtual_size_bytes,
            created_at: Utc::now(),
            cloned_from: None,
        };
        write_json_atomic(&dir.join("instance.json"), &meta)?;
        Ok(meta)
    }

    /// Creates a new CoW overlay whose backing file points to an existing instance's overlay.
    pub fn clone_instance(
        &self,
        source_slug: &str,
        target_slug: &str,
        target_name: impl Into<String>,
    ) -> Result<InstanceMetadata> {
        let source = self.load_instance(source_slug)?;
        let clean_target = Self::validate_slug(target_slug)?;
        let dir = self.instance_dir(&clean_target)?;
        if dir.exists() {
            return Err(AegisError::invalid_input(format!(
                "target instance '{clean_target}' already exists"
            )));
        }
        fs::create_dir_all(&dir)?;

        let overlay_path = dir.join("overlay.qcow2");
        if let Err(err) = write_qcow2_v3_header(
            &overlay_path,
            &source.overlay_path,
            source.virtual_size_bytes,
        ) {
            let _ = fs::remove_dir_all(&dir);
            return Err(err);
        }

        let meta = InstanceMetadata {
            id: Uuid::new_v4(),
            slug: clean_target,
            name: target_name.into(),
            base_image_path: source.overlay_path,
            overlay_path,
            virtual_size_bytes: source.virtual_size_bytes,
            created_at: Utc::now(),
            cloned_from: Some(source.id),
        };
        write_json_atomic(&dir.join("instance.json"), &meta)?;
        Ok(meta)
    }

    /// Loads metadata for one instance.
    pub fn load_instance(&self, slug: &str) -> Result<InstanceMetadata> {
        let dir = self.instance_dir(slug)?;
        let raw = fs::read_to_string(dir.join("instance.json"))?;
        Ok(serde_json::from_str(&raw)?)
    }

    /// Lists all persisted instances sorted by slug.
    pub fn list_instances(&self) -> Result<Vec<InstanceMetadata>> {
        let mut items = Vec::new();
        for entry in fs::read_dir(&self.root_dir)? {
            let entry = entry?;
            let meta_path = entry.path().join("instance.json");
            if meta_path.is_file() {
                let raw = fs::read_to_string(meta_path)?;
                let parsed: InstanceMetadata = serde_json::from_str(&raw)?;
                items.push(parsed);
            }
        }
        items.sort_by(|a, b| a.slug.cmp(&b.slug));
        Ok(items)
    }

    /// Deletes an instance overlay directory safely after slug validation.
    pub fn delete_instance(&self, slug: &str) -> Result<()> {
        let dir = self.instance_dir(slug)?;
        if !dir.exists() {
            return Err(AegisError::invalid_input(format!(
                "instance '{slug}' does not exist"
            )));
        }
        fs::remove_dir_all(dir)?;
        Ok(())
    }
}

/// Writes a spec-compliant minimal sparse qcow2 v3 file with a backing file reference.
pub fn write_qcow2_v3_header(
    overlay_path: &Path,
    backing_file: &Path,
    virtual_size_bytes: u64,
) -> Result<()> {
    if virtual_size_bytes == 0 {
        return Err(AegisError::invalid_input("virtual_size_bytes must be > 0"));
    }
    let backing_bytes = backing_file.to_string_lossy().into_owned().into_bytes();
    let backing_size = u32::try_from(backing_bytes.len())
        .map_err(|_| AegisError::invalid_input("backing file path exceeds u32 length"))?;
    let cluster_size = 1u64 << DEFAULT_CLUSTER_BITS;
    let max_backing = cluster_size as usize - QCOW2_V3_HEADER_LEN as usize;
    if backing_bytes.len() > max_backing {
        return Err(AegisError::invalid_input(
            "backing file path exceeds single qcow2 header cluster",
        ));
    }

    let l2_entries = cluster_size / 8;
    let l1_coverage = l2_entries
        .checked_mul(cluster_size)
        .ok_or_else(|| AegisError::invalid_input("qcow2 geometry overflow"))?;
    let l1_size_u64 = virtual_size_bytes.div_ceil(l1_coverage);
    let l1_size = u32::try_from(l1_size_u64)
        .map_err(|_| AegisError::invalid_input("virtual disk requires too many L1 entries"))?;
    let l1_bytes = u64::from(l1_size) * 8;
    let l1_clusters = l1_bytes.div_ceil(cluster_size).max(1);

    let refcount_table_offset = cluster_size;
    let refcount_block_offset = cluster_size * 2;
    let l1_table_offset = cluster_size * 3;
    let total_initial_clusters = 3 + l1_clusters;
    let file_len = total_initial_clusters * cluster_size;

    let mut header = [0u8; QCOW2_V3_HEADER_LEN as usize];
    header[0..4].copy_from_slice(&QCOW2_MAGIC);
    header[4..8].copy_from_slice(&QCOW2_VERSION_3.to_be_bytes());
    let backing_offset = u64::from(QCOW2_V3_HEADER_LEN);
    header[8..16].copy_from_slice(&backing_offset.to_be_bytes());
    header[16..20].copy_from_slice(&backing_size.to_be_bytes());
    header[20..24].copy_from_slice(&DEFAULT_CLUSTER_BITS.to_be_bytes());
    header[24..32].copy_from_slice(&virtual_size_bytes.to_be_bytes());
    header[32..36].copy_from_slice(&0u32.to_be_bytes()); // crypt_method = none
    header[36..40].copy_from_slice(&l1_size.to_be_bytes());
    header[40..48].copy_from_slice(&l1_table_offset.to_be_bytes());
    header[48..56].copy_from_slice(&refcount_table_offset.to_be_bytes());
    header[56..60].copy_from_slice(&1u32.to_be_bytes()); // refcount_table_clusters
    header[60..64].copy_from_slice(&0u32.to_be_bytes()); // nb_snapshots
    header[64..72].copy_from_slice(&0u64.to_be_bytes()); // snapshots_offset
    header[72..80].copy_from_slice(&0u64.to_be_bytes()); // incompatible_features
    header[80..88].copy_from_slice(&0u64.to_be_bytes()); // compatible_features
    header[88..96].copy_from_slice(&0u64.to_be_bytes()); // autoclear_features
    header[96..100].copy_from_slice(&4u32.to_be_bytes()); // refcount_order = 4 (16-bit)
    header[100..104].copy_from_slice(&QCOW2_V3_HEADER_LEN.to_be_bytes());

    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .read(true)
        .open(overlay_path)?;
    file.write_all(&header)?;
    file.write_all(&backing_bytes)?;

    // Cluster 1: refcount table pointing entry 0 -> refcount block in cluster 2.
    file.seek(SeekFrom::Start(refcount_table_offset))?;
    file.write_all(&refcount_block_offset.to_be_bytes())?;

    // Cluster 2: refcount block marking metadata clusters (header, rt, rb, L1) in use (refcount = 1).
    file.seek(SeekFrom::Start(refcount_block_offset))?;
    let max_entries = (cluster_size / 2) as usize;
    let used_clusters = (total_initial_clusters as usize).min(max_entries);
    let mut rb = vec![0u8; used_clusters * 2];
    for idx in 0..used_clusters {
        rb[idx * 2..idx * 2 + 2].copy_from_slice(&1u16.to_be_bytes());
    }
    file.write_all(&rb)?;

    // Extend file to cover the L1 table cluster(s) as zeroed sparse entries.
    file.set_len(file_len)?;
    file.sync_all()?;
    Ok(())
}

/// Parses and validates a qcow2 header from disk.
pub fn inspect_qcow2_header(path: &Path) -> Result<Qcow2HeaderInfo> {
    let mut file = File::open(path)?;
    let mut header = [0u8; QCOW2_V3_HEADER_LEN as usize];
    file.read_exact(&mut header)?;

    let magic = [header[0], header[1], header[2], header[3]];
    if magic != QCOW2_MAGIC {
        return Err(AegisError::invalid_input(
            "file does not start with QFI\\xfb magic",
        ));
    }

    let version = read_be_u32(&header[4..8]);
    let backing_offset = read_be_u64(&header[8..16]);
    let backing_size = read_be_u32(&header[16..20]);
    let cluster_bits = read_be_u32(&header[20..24]);
    let virtual_size_bytes = read_be_u64(&header[24..32]);
    let l1_size = read_be_u32(&header[36..40]);
    let refcount_order = read_be_u32(&header[96..100]);
    let header_length = read_be_u32(&header[100..104]);

    let backing_file =
        if backing_offset > 0 && backing_size > 0 {
            if backing_size > 65_536 {
                return Err(AegisError::invalid_input(
                    "qcow2 backing file length exceeds limit",
                ));
            }
            file.seek(SeekFrom::Start(backing_offset))?;
            let mut buf = vec![0u8; backing_size as usize];
            file.read_exact(&mut buf)?;
            Some(String::from_utf8(buf).map_err(|_| {
                AegisError::invalid_input("qcow2 backing file path is not valid UTF-8")
            })?)
        } else {
            None
        };

    Ok(Qcow2HeaderInfo {
        magic,
        version,
        cluster_bits,
        virtual_size_bytes,
        l1_size,
        refcount_order,
        header_length,
        backing_file,
    })
}

pub(crate) fn write_json_atomic<T: Serialize>(dest: &Path, value: &T) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(value)?;
    let tmp_name = format!(
        ".{}.tmp-{}",
        dest.file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("meta.json"),
        Uuid::new_v4()
    );
    let tmp_path = dest.with_file_name(tmp_name);
    let mut file = File::create(&tmp_path)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&tmp_path, dest)?;
    Ok(())
}

fn read_be_u32(slice: &[u8]) -> u32 {
    u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]])
}

fn read_be_u64(slice: &[u8]) -> u64 {
    u64::from_be_bytes([
        slice[0], slice[1], slice[2], slice[3], slice[4], slice[5], slice[6], slice[7],
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_path_traversal_slugs() {
        for bad in ["", "../escape", "a/b", "a\\b", "foo..bar", "bad slug"] {
            assert!(
                OverlayManager::validate_slug(bad).is_err(),
                "expected rejection for '{bad}'"
            );
        }
        assert!(OverlayManager::validate_slug("pixel-6_main").is_ok());
    }

    #[test]
    fn create_clone_list_delete_and_inspect_qcow2_v3()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let mgr = OverlayManager::new(dir.path().join("instances"))?;
        let base = dir.path().join("base.img");
        fs::write(&base, b"base")?;

        let twelve_gib = 12u64 * 1024 * 1024 * 1024;
        let primary = mgr.create_instance("primary-01", "Primary", &base, twelve_gib)?;
        let header = inspect_qcow2_header(&primary.overlay_path)?;
        assert_eq!(header.magic, *b"QFI\xfb");
        assert_eq!(header.version, 3);
        assert_eq!(header.cluster_bits, 16);
        assert_eq!(header.header_length, 104);
        assert_eq!(header.refcount_order, 4);
        assert_eq!(header.virtual_size_bytes, twelve_gib);
        assert_eq!(
            header.backing_file.as_deref(),
            Some(base.to_string_lossy().as_ref())
        );

        let clone = mgr.clone_instance("primary-01", "clone-01", "Clone")?;
        assert_eq!(clone.cloned_from, Some(primary.id));
        let clone_hdr = inspect_qcow2_header(&clone.overlay_path)?;
        assert_eq!(
            clone_hdr.backing_file.as_deref(),
            Some(primary.overlay_path.to_string_lossy().as_ref())
        );

        let list = mgr.list_instances()?;
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].slug, "clone-01");
        assert_eq!(list[1].slug, "primary-01");

        mgr.delete_instance("clone-01")?;
        assert_eq!(mgr.list_instances()?.len(), 1);
        Ok(())
    }
}
