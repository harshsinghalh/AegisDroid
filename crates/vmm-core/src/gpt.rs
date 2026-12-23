use std::fs::OpenOptions;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{AegisError, Result};

/// Standard GPT logical sector size in bytes.
pub const SECTOR_SIZE: u64 = 512;

/// 1 MiB alignment in logical sectors (`2048 * 512 = 1,048,576`).
pub const ALIGN_SECTORS: u64 = 2048;

/// Number of entries in the GPT partition entry array.
pub const GPT_ENTRY_COUNT: u32 = 128;

/// Size in bytes of each GPT partition entry.
pub const GPT_ENTRY_SIZE: u32 = 128;

/// Number of sectors occupied by the 128-entry partition array (`16384 / 512 = 32`).
pub const GPT_ARRAY_SECTORS: u64 = 32;

/// Linux filesystem data type GUID (`0FC63DAF-8483-4772-8E79-3D69D8477DE4`) in UEFI mixed-endian order.
pub const LINUX_FS_DATA_TYPE_GUID: [u8; 16] = [
    0xAF, 0x3D, 0xC6, 0x0F, 0x83, 0x84, 0x72, 0x47, 0x8E, 0x79, 0x3D, 0x69, 0xD8, 0x47, 0x7D, 0xE4,
];

/// Input specification for one GPT partition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GptPartitionSpec {
    pub name: String,
    pub size_bytes: u64,
    pub type_guid: [u8; 16],
}

impl GptPartitionSpec {
    /// Creates a Linux filesystem data partition sized in MiB.
    #[must_use]
    pub fn linux_data_mib(name: impl Into<String>, size_mib: u64) -> Self {
        Self {
            name: name.into(),
            size_bytes: size_mib.saturating_mul(1024 * 1024),
            type_guid: LINUX_FS_DATA_TYPE_GUID,
        }
    }
}

/// Computed GPT partition entry with 1 MiB-aligned LBA range and deterministic GUID.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GptPartitionEntry {
    pub name: String,
    pub type_guid: [u8; 16],
    pub unique_guid: [u8; 16],
    pub first_lba: u64,
    pub last_lba: u64,
    pub size_bytes: u64,
}

/// Fully computed GPT layout ready to serialize or inspect.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GptDiskLayout {
    pub sector_size: u64,
    pub total_sectors: u64,
    pub total_bytes: u64,
    pub disk_guid: [u8; 16],
    pub partitions: Vec<GptPartitionEntry>,
}

/// Returns the default Android partition list matching `serapis` GPT bring-up requirements,
/// including the mandatory 1 MiB `frp` partition for `PersistentDataBlockService`.
#[must_use]
pub fn default_android_partitions() -> Vec<GptPartitionSpec> {
    vec![
        GptPartitionSpec::linux_data_mib("misc", 1),
        GptPartitionSpec::linux_data_mib("boot_a", 64),
        GptPartitionSpec::linux_data_mib("boot_b", 64),
        GptPartitionSpec::linux_data_mib("init_boot_a", 8),
        GptPartitionSpec::linux_data_mib("init_boot_b", 8),
        GptPartitionSpec::linux_data_mib("vendor_boot_a", 64),
        GptPartitionSpec::linux_data_mib("vendor_boot_b", 64),
        GptPartitionSpec::linux_data_mib("vbmeta_a", 1),
        GptPartitionSpec::linux_data_mib("vbmeta_b", 1),
        GptPartitionSpec::linux_data_mib("vbmeta_system_a", 1),
        GptPartitionSpec::linux_data_mib("vbmeta_system_b", 1),
        GptPartitionSpec::linux_data_mib("vbmeta_vendor_dlkm_a", 1),
        GptPartitionSpec::linux_data_mib("vbmeta_vendor_dlkm_b", 1),
        GptPartitionSpec::linux_data_mib("vbmeta_system_dlkm_a", 1),
        GptPartitionSpec::linux_data_mib("vbmeta_system_dlkm_b", 1),
        GptPartitionSpec::linux_data_mib("super", 8192),
        GptPartitionSpec::linux_data_mib("userdata", 2048),
        GptPartitionSpec::linux_data_mib("metadata", 64),
        // Mandatory 1 MiB FRP partition so PersistentDataBlockService does not crash system_server.
        GptPartitionSpec::linux_data_mib("frp", 1),
    ]
}

/// Pure-Rust writer emitting deterministic 512-byte-sector GPT images with protective MBR,
/// primary and backup headers/arrays, 1 MiB alignment, and IEEE CRC-32 checksums.
#[derive(Debug, Clone)]
pub struct GptDiskBuilder {
    namespace: String,
    partitions: Vec<GptPartitionSpec>,
}

impl Default for GptDiskBuilder {
    fn default() -> Self {
        Self::new("aegisdroid-gpt-v1")
    }
}

impl GptDiskBuilder {
    /// Creates a new builder seeded by `namespace` for deterministic disk and partition GUIDs.
    #[must_use]
    pub fn new(namespace: impl Into<String>) -> Self {
        Self {
            namespace: namespace.into(),
            partitions: Vec::new(),
        }
    }

    /// Populates the builder with [`default_android_partitions`].
    #[must_use]
    pub fn with_android_defaults(mut self) -> Self {
        self.partitions = default_android_partitions();
        self
    }

    /// Appends a single partition specification.
    #[must_use]
    pub fn add_partition(mut self, spec: GptPartitionSpec) -> Self {
        self.partitions.push(spec);
        self
    }

    /// Computes the aligned GPT layout without writing to disk.
    pub fn build_layout(&self) -> Result<GptDiskLayout> {
        if self.partitions.is_empty() {
            return Err(AegisError::invalid_input(
                "GPT disk must contain at least one partition",
            ));
        }
        if self.partitions.len() > GPT_ENTRY_COUNT as usize {
            return Err(AegisError::invalid_input(format!(
                "GPT partition count {} exceeds limit {GPT_ENTRY_COUNT}",
                self.partitions.len()
            )));
        }

        let mut next_lba = ALIGN_SECTORS; // First 1 MiB reserved for MBR + primary GPT + alignment.
        let mut entries = Vec::with_capacity(self.partitions.len());
        for spec in &self.partitions {
            if spec.name.trim().is_empty() {
                return Err(AegisError::invalid_input("partition name cannot be empty"));
            }
            if spec.name.encode_utf16().count() > 36 {
                return Err(AegisError::invalid_input(format!(
                    "GPT partition name '{}' exceeds 36 UTF-16 code units",
                    spec.name
                )));
            }
            if spec.size_bytes == 0 {
                return Err(AegisError::invalid_input(format!(
                    "partition '{}' size must be non-zero",
                    spec.name
                )));
            }
            let sectors = spec.size_bytes.div_ceil(SECTOR_SIZE);
            let aligned_start = align_up(next_lba, ALIGN_SECTORS);
            let last_lba = aligned_start
                .checked_add(sectors - 1)
                .ok_or_else(|| AegisError::invalid_input("GPT LBA overflow"))?;
            let unique_guid = deterministic_guid(&format!("{}:part:{}", self.namespace, spec.name));
            entries.push(GptPartitionEntry {
                name: spec.name.clone(),
                type_guid: spec.type_guid,
                unique_guid,
                first_lba: aligned_start,
                last_lba,
                size_bytes: sectors * SECTOR_SIZE,
            });
            next_lba = align_up(last_lba + 1, ALIGN_SECTORS);
        }

        // Reserve space at end for backup partition array (32 sectors) + backup header (1 sector).
        let backup_tail = GPT_ARRAY_SECTORS + 1;
        let total_sectors = align_up(next_lba + backup_tail, ALIGN_SECTORS);
        let total_bytes = total_sectors
            .checked_mul(SECTOR_SIZE)
            .ok_or_else(|| AegisError::invalid_input("GPT disk byte size overflow"))?;

        Ok(GptDiskLayout {
            sector_size: SECTOR_SIZE,
            total_sectors,
            total_bytes,
            disk_guid: deterministic_guid(&format!("{}:disk", self.namespace)),
            partitions: entries,
        })
    }

    /// Writes a sparse GPT raw disk image (protective MBR, primary GPT, backup GPT) to `path`.
    pub fn write_sparse_image(&self, path: &Path) -> Result<GptDiskLayout> {
        let layout = self.build_layout()?;
        let mbr = encode_protective_mbr(layout.total_sectors);
        let entry_array = encode_partition_array(&layout.partitions);
        let array_crc = crc32fast::hash(&entry_array);

        let backup_header_lba = layout.total_sectors - 1;
        let backup_array_lba = layout.total_sectors - 1 - GPT_ARRAY_SECTORS;
        let first_usable_lba = 2 + GPT_ARRAY_SECTORS; // 34
        let last_usable_lba = backup_array_lba - 1;

        let primary_header = encode_gpt_header(
            1,
            backup_header_lba,
            first_usable_lba,
            last_usable_lba,
            layout.disk_guid,
            2,
            array_crc,
        );
        let backup_header = encode_gpt_header(
            backup_header_lba,
            1,
            first_usable_lba,
            last_usable_lba,
            layout.disk_guid,
            backup_array_lba,
            array_crc,
        );

        let mut file = OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .read(true)
            .open(path)?;
        file.set_len(layout.total_bytes)?;
        file.seek(SeekFrom::Start(0))?;
        file.write_all(&mbr)?;
        file.write_all(&primary_header)?;
        file.write_all(&entry_array)?;

        file.seek(SeekFrom::Start(backup_array_lba * SECTOR_SIZE))?;
        file.write_all(&entry_array)?;
        file.write_all(&backup_header)?;
        file.sync_all()?;
        Ok(layout)
    }
}

/// Validates a GPT disk image on disk: MBR `0x55AA`, `EFI PART` signatures, primary and backup
/// header/array IEEE CRC-32 checksums, 1 MiB partition alignment, non-overlap, and `frp` presence.
pub fn validate_gpt_image(path: &Path) -> Result<Vec<String>> {
    let mut file = std::fs::File::open(path)?;
    let file_len = file.metadata()?.len();
    if file_len < (2 + GPT_ARRAY_SECTORS + GPT_ARRAY_SECTORS + 1) * SECTOR_SIZE {
        return Err(AegisError::invalid_input("GPT image file is too small"));
    }
    let total_sectors = file_len / SECTOR_SIZE;

    let mut mbr = [0u8; 512];
    file.read_exact(&mut mbr)?;
    if mbr[510] != 0x55 || mbr[511] != 0xAA {
        return Err(AegisError::invalid_input(
            "protective MBR missing 0x55AA signature",
        ));
    }
    if mbr[446 + 4] != 0xEE {
        return Err(AegisError::invalid_input(
            "protective MBR missing 0xEE partition type",
        ));
    }

    let mut primary = [0u8; 512];
    file.read_exact(&mut primary)?;
    let primary_array_crc = validate_header_block(&primary, 1, total_sectors - 1)?;

    let mut primary_array = vec![0u8; (GPT_ARRAY_SECTORS * SECTOR_SIZE) as usize];
    file.read_exact(&mut primary_array)?;
    if crc32fast::hash(&primary_array) != primary_array_crc {
        return Err(AegisError::invalid_input(
            "primary GPT partition array CRC-32 mismatch",
        ));
    }

    let backup_array_lba = total_sectors - 1 - GPT_ARRAY_SECTORS;
    file.seek(SeekFrom::Start(backup_array_lba * SECTOR_SIZE))?;
    let mut backup_array = vec![0u8; (GPT_ARRAY_SECTORS * SECTOR_SIZE) as usize];
    file.read_exact(&mut backup_array)?;
    let mut backup = [0u8; 512];
    file.read_exact(&mut backup)?;

    let backup_array_crc = validate_header_block(&backup, total_sectors - 1, 1)?;
    if crc32fast::hash(&backup_array) != backup_array_crc {
        return Err(AegisError::invalid_input(
            "backup GPT partition array CRC-32 mismatch",
        ));
    }
    if primary_array != backup_array {
        return Err(AegisError::invalid_input(
            "primary and backup GPT arrays differ",
        ));
    }

    let mut names = Vec::new();
    let mut prev_last = 0u64;
    for chunk in primary_array.as_chunks::<{ GPT_ENTRY_SIZE as usize }>().0 {
        if chunk[0..16].iter().all(|&b| b == 0) {
            continue;
        }
        let first_lba = read_le_u64(&chunk[32..40]);
        let last_lba = read_le_u64(&chunk[40..48]);
        if !first_lba.is_multiple_of(ALIGN_SECTORS) {
            return Err(AegisError::invalid_input(format!(
                "partition at LBA {first_lba} is not 1 MiB aligned"
            )));
        }
        if first_lba <= prev_last || last_lba < first_lba {
            return Err(AegisError::invalid_input(
                "overlapping or inverted GPT partition range",
            ));
        }
        prev_last = last_lba;

        let name_units: Vec<u16> = chunk[56..128]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .take_while(|&u| u != 0)
            .collect();
        names.push(String::from_utf16_lossy(&name_units));
    }

    if !names.iter().any(|n| n == "frp") {
        return Err(AegisError::invalid_input(
            "GPT layout missing required 'frp' partition (PersistentDataBlockService)",
        ));
    }

    Ok(names)
}

fn validate_header_block(header: &[u8; 512], expected_curr: u64, expected_bak: u64) -> Result<u32> {
    if &header[0..8] != b"EFI PART" {
        return Err(AegisError::invalid_input(
            "GPT header missing 'EFI PART' signature",
        ));
    }
    let header_size = read_le_u32(&header[12..16]) as usize;
    if header_size != 92 {
        return Err(AegisError::invalid_input(format!(
            "unexpected GPT header size {header_size}"
        )));
    }
    let stored_crc = read_le_u32(&header[16..20]);
    let mut copy = [0u8; 92];
    copy.copy_from_slice(&header[0..92]);
    copy[16..20].fill(0);
    if crc32fast::hash(&copy) != stored_crc {
        return Err(AegisError::invalid_input("GPT header CRC-32 mismatch"));
    }
    if read_le_u64(&header[24..32]) != expected_curr {
        return Err(AegisError::invalid_input("GPT header current_lba mismatch"));
    }
    if read_le_u64(&header[32..40]) != expected_bak {
        return Err(AegisError::invalid_input("GPT header backup_lba mismatch"));
    }
    Ok(read_le_u32(&header[88..92]))
}

fn encode_protective_mbr(total_sectors: u64) -> [u8; 512] {
    let mut mbr = [0u8; 512];
    let entry = &mut mbr[446..462];
    entry[0] = 0x00; // non-bootable
    entry[1] = 0x00;
    entry[2] = 0x02;
    entry[3] = 0x00;
    entry[4] = 0xEE; // GPT protective partition
    entry[5] = 0xFF;
    entry[6] = 0xFF;
    entry[7] = 0xFF;
    entry[8..12].copy_from_slice(&1u32.to_le_bytes());
    let span = total_sectors.saturating_sub(1).min(u64::from(u32::MAX)) as u32;
    entry[12..16].copy_from_slice(&span.to_le_bytes());
    mbr[510] = 0x55;
    mbr[511] = 0xAA;
    mbr
}

fn encode_partition_array(partitions: &[GptPartitionEntry]) -> Vec<u8> {
    let mut buf = vec![0u8; (GPT_ENTRY_COUNT * GPT_ENTRY_SIZE) as usize];
    for (idx, part) in partitions.iter().enumerate() {
        let base = idx * GPT_ENTRY_SIZE as usize;
        let slot = &mut buf[base..base + GPT_ENTRY_SIZE as usize];
        slot[0..16].copy_from_slice(&part.type_guid);
        slot[16..32].copy_from_slice(&part.unique_guid);
        slot[32..40].copy_from_slice(&part.first_lba.to_le_bytes());
        slot[40..48].copy_from_slice(&part.last_lba.to_le_bytes());
        slot[48..56].copy_from_slice(&0u64.to_le_bytes()); // attributes
        for (i, unit) in part.name.encode_utf16().take(36).enumerate() {
            let off = 56 + i * 2;
            slot[off..off + 2].copy_from_slice(&unit.to_le_bytes());
        }
    }
    buf
}

fn encode_gpt_header(
    current_lba: u64,
    backup_lba: u64,
    first_usable_lba: u64,
    last_usable_lba: u64,
    disk_guid: [u8; 16],
    partition_entry_lba: u64,
    partition_array_crc: u32,
) -> [u8; 512] {
    let mut h = [0u8; 512];
    h[0..8].copy_from_slice(b"EFI PART");
    h[8..12].copy_from_slice(&0x0001_0000u32.to_le_bytes()); // Revision 1.0
    h[12..16].copy_from_slice(&92u32.to_le_bytes()); // Header size
    h[24..32].copy_from_slice(&current_lba.to_le_bytes());
    h[32..40].copy_from_slice(&backup_lba.to_le_bytes());
    h[40..48].copy_from_slice(&first_usable_lba.to_le_bytes());
    h[48..56].copy_from_slice(&last_usable_lba.to_le_bytes());
    h[56..72].copy_from_slice(&disk_guid);
    h[72..80].copy_from_slice(&partition_entry_lba.to_le_bytes());
    h[80..84].copy_from_slice(&GPT_ENTRY_COUNT.to_le_bytes());
    h[84..88].copy_from_slice(&GPT_ENTRY_SIZE.to_le_bytes());
    h[88..92].copy_from_slice(&partition_array_crc.to_le_bytes());
    let crc = crc32fast::hash(&h[0..92]);
    h[16..20].copy_from_slice(&crc.to_le_bytes());
    h
}

fn align_up(value: u64, align: u64) -> u64 {
    if value == 0 {
        0
    } else {
        value.div_ceil(align) * align
    }
}

fn deterministic_guid(seed: &str) -> [u8; 16] {
    let hash = Sha256::digest(seed.as_bytes());
    let mut guid = [0u8; 16];
    guid.copy_from_slice(&hash[0..16]);
    // Set RFC 4122 version 5 and variant bits inside UEFI mixed-endian layout.
    guid[7] = (guid[7] & 0x0F) | 0x50;
    guid[8] = (guid[8] & 0x3F) | 0x80;
    guid
}

fn read_le_u32(slice: &[u8]) -> u32 {
    u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]])
}

fn read_le_u64(slice: &[u8]) -> u64 {
    u64::from_le_bytes([
        slice[0], slice[1], slice[2], slice[3], slice[4], slice[5], slice[6], slice[7],
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_and_validates_android_gpt_with_frp_and_crc32()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let img = dir.path().join("composite-raw.img");
        let builder = GptDiskBuilder::default().with_android_defaults();
        let layout1 = builder.write_sparse_image(&img)?;
        let layout2 = builder.build_layout()?;
        assert_eq!(
            layout1, layout2,
            "GPT GUIDs and LBA ranges must be deterministic"
        );

        let names = validate_gpt_image(&img)?;
        for required in [
            "misc",
            "boot_a",
            "boot_b",
            "init_boot_a",
            "init_boot_b",
            "vendor_boot_a",
            "vendor_boot_b",
            "vbmeta_a",
            "vbmeta_b",
            "super",
            "userdata",
            "metadata",
            "frp",
        ] {
            assert!(
                names.iter().any(|n| n == required),
                "missing partition {required}"
            );
        }
        let frp = layout1
            .partitions
            .iter()
            .find(|p| p.name == "frp")
            .ok_or("missing frp")?;
        assert_eq!(frp.size_bytes, 1024 * 1024);

        // Corrupting primary GPT header must fail CRC verification.
        {
            let mut f = OpenOptions::new().read(true).write(true).open(&img)?;
            f.seek(SeekFrom::Start(512 + 24))?;
            f.write_all(&[0xFF])?;
        }
        assert!(validate_gpt_image(&img).is_err());
        Ok(())
    }
}
