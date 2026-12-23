//! Local filesystem persistence under the user's app-data directory.
//! Zero telemetry, zero cloud sync. Atomic write-and-rename preserves state on crash.

use std::fs;
use std::path::{Path, PathBuf};

use input_engine::KeymapProfile;
use serde::Serialize;
use serde::de::DeserializeOwned;
use vmm_core::{AegisError, OverlayManager, Result};

use crate::ipc_types::{AppSettingsDto, ArmBridgeStatusDto, VmInstanceDto};

pub struct AppStorage {
    root: PathBuf,
    pub overlays: Option<OverlayManager>,
}

impl AppStorage {
    pub fn initialize() -> Self {
        let root = resolve_data_root();
        let _ = fs::create_dir_all(&root);
        let instances_dir = root.join("instances");
        let _ = fs::create_dir_all(&instances_dir);
        let _ = fs::create_dir_all(root.join("images"));
        let _ = fs::create_dir_all(root.join("sidecars"));
        let _ = fs::create_dir_all(root.join("arm-bridge"));
        let _ = fs::create_dir_all(root.join("arm-bridge-backup"));
        let _ = fs::create_dir_all(root.join("benchmarks"));
        Self {
            root,
            overlays: OverlayManager::new(instances_dir).ok(),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn images_dir(&self) -> PathBuf {
        self.root.join("images")
    }

    pub fn sidecars_dir(&self) -> PathBuf {
        self.root.join("sidecars")
    }

    pub fn arm_bridge_dir(&self) -> PathBuf {
        self.root.join("arm-bridge")
    }

    pub fn arm_bridge_backup_dir(&self) -> PathBuf {
        self.root.join("arm-bridge-backup")
    }

    pub fn settings_path(&self) -> PathBuf {
        self.root.join("settings.json")
    }

    pub fn instances_path(&self) -> PathBuf {
        self.root.join("instances.json")
    }

    pub fn keymaps_path(&self) -> PathBuf {
        self.root.join("keymaps.json")
    }

    pub fn arm_status_path(&self) -> PathBuf {
        self.root.join("arm-bridge-status.json")
    }

    pub fn load_settings(&self) -> Option<AppSettingsDto> {
        read_json(&self.settings_path())
    }

    pub fn save_settings(&self, settings: &AppSettingsDto) -> Result<()> {
        write_json_atomic(&self.settings_path(), settings)
    }

    pub fn load_instances(&self) -> Option<Vec<VmInstanceDto>> {
        read_json(&self.instances_path())
    }

    pub fn save_instances(&self, instances: &[VmInstanceDto]) -> Result<()> {
        write_json_atomic(&self.instances_path(), instances)
    }

    pub fn load_keymaps(&self) -> Option<Vec<KeymapProfile>> {
        read_json(&self.keymaps_path())
    }

    pub fn save_keymaps(&self, profiles: &[KeymapProfile]) -> Result<()> {
        write_json_atomic(&self.keymaps_path(), profiles)
    }

    pub fn load_arm_status(&self) -> Option<ArmBridgeStatusDto> {
        read_json(&self.arm_status_path())
    }

    pub fn save_arm_status(&self, status: &ArmBridgeStatusDto) -> Result<()> {
        write_json_atomic(&self.arm_status_path(), status)
    }

    pub fn image_file_path(&self, id: &str, url: &str) -> PathBuf {
        let ext = if url.contains(".iso") {
            "iso"
        } else {
            "zip"
        };
        self.images_dir().join(format!("{id}.{ext}"))
    }

    pub fn find_benchmark_json(&self) -> Option<PathBuf> {
        let candidates = [
            self.root.join("benchmarks").join("latest.json"),
            PathBuf::from("docs").join("benchmarks").join("latest.json"),
            std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|d| d.join("benchmarks").join("latest.json")))
                .unwrap_or_default(),
        ];
        candidates
            .into_iter()
            .find(|p| !p.as_os_str().is_empty() && p.is_file())
    }
}

fn resolve_data_root() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(base) = std::env::var_os("LOCALAPPDATA") {
            return PathBuf::from(base).join("AegisDroid");
        }
    }
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
        return PathBuf::from(xdg).join("AegisDroid");
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".local").join("share").join("AegisDroid");
    }
    std::env::temp_dir().join("AegisDroid")
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

fn write_json_atomic<T: Serialize + ?Sized>(path: &Path, value: &T) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    let encoded = serde_json::to_vec_pretty(value)?;
    fs::write(&tmp, encoded)?;
    fs::rename(&tmp, path).map_err(|err| {
        let _ = fs::remove_file(&tmp);
        AegisError::from(err)
    })
}
