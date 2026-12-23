//! Core virtualization supervisor for AegisDroid: WHPX preflight, verified dual
//! guest image manifest, Windows `crosvm run-mp` command builder, CoW qcow2 v3 overlay
//! manager, pure-Rust GPT+`frp` disk builder, `virtio-balloon` daemon, experimental
//! snapshot metadata, Win32 Job Object teardown, and loopback control transport.

pub mod balloon;
pub mod crosvm_cmd;
pub mod error;
pub mod gpt;
pub mod image_manifest;
pub mod job_object;
pub mod overlay;
pub mod preflight;
pub mod snapshot;
pub mod supervisor;
pub mod transport;

pub use balloon::{
    BalloonDaemon, BalloonObservation, BalloonPolicy, BalloonStats, BalloonTargetSink,
};
pub use crosvm_cmd::{
    CrosvmCommandBuilder, CrosvmCommandSpec, VirtioConsoleSpec, VmInstanceConfig, VmInstanceState,
    VmLifecycleState, validate_windows_argv,
};
pub use error::{AegisError, AegisErrorCode, Result};
pub use gpt::{
    GptDiskBuilder, GptDiskLayout, GptPartitionEntry, GptPartitionSpec, SECTOR_SIZE,
    default_android_partitions, validate_gpt_image,
};
pub use image_manifest::{
    ChecksumAlgorithm, DownloadPartGuard, GuestImageEntry, GuestImageManifest, VerifiedFileDigest,
    default_guest_image_manifest, verify_file_checksum_streaming,
};
pub use job_object::JobObjectGuard;
pub use overlay::{InstanceMetadata, OverlayManager, Qcow2HeaderInfo, inspect_qcow2_header};
pub use preflight::{HostPreflightReport, run_host_preflight};
pub use snapshot::{SnapshotManager, SnapshotMetadata};
pub use supervisor::{CrosvmSupervisor, DryRunSupervisor, PlannedCommand, VmSupervisor};
pub use transport::{LoopbackControlInfo, LoopbackControlServer, authenticate_loopback_client};
