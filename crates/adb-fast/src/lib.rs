//! Pure-Rust async ADB client, streaming `uiautomator` XML parser, zip-slip-safe
//! APK/XAPK/APKM sideloader, and validated screen capture helper.

pub mod protocol;
pub mod screencap;
pub mod sideloader;
pub mod uiautomator;

pub use protocol::{
    AdbClient, AdbClientConfig, AdbMessageHeader, AdbPacket, DeviceInfo, TcpAdbClient, adb_cmd,
    compute_adb_checksum, encode_sync_data, encode_sync_done, encode_sync_frame,
    encode_sync_path_cmd, encode_sync_quit, encode_sync_send, parse_adb_devices_output,
    parse_install_session_id, read_adb_packet, write_adb_packet,
};
pub use screencap::{
    DEFAULT_MAX_CAPTURE_BYTES, MAX_CAPTURE_DIMENSION, PNG_SIGNATURE, ScreenCapture,
    ScreenCaptureFormat, parse_png_dimensions,
};
pub use sideloader::{
    ExtractedBundle, PackageBundlePlan, PackageFormat, StagedInstallStep, ZipSafetyLimits,
    build_staged_install_steps, classify_package_extension, compute_file_sha256,
    extract_package_bundle, inspect_package_bundle, validate_archive_entry_path,
};
pub use uiautomator::{Rect, UiNode, find_nodes, parse_bounds, parse_uiautomator_xml};
