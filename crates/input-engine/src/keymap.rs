use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use vmm_core::error::{AegisError, Result};

use crate::touch::clamp_unit;

/// Binding action categories supported by the smart HUD keymapper.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeyBindingKind {
    Tap,
    Dpad,
    Swipe,
    SkillShot,
    FpsAimPan,
    Orbit,
    MacroTrigger,
}

/// Single keymap binding pinned in normalized viewport coordinates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyBinding {
    pub id: String,
    pub kind: KeyBindingKind,
    pub label: String,
    pub key_label: String,
    pub x_norm: f32,
    pub y_norm: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius_norm: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_x_norm: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_y_norm: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub macro_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub secondary_keys: Vec<String>,
}

/// Serializable keymap profile matching desktop IPC JSON (`packageName` alias supported).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeymapProfile {
    pub id: String,
    #[serde(default = "default_profile_name")]
    pub name: String,
    #[serde(alias = "packageName")]
    pub app_package: String,
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default = "default_aspect_ratio")]
    pub aspect_ratio: String,
    #[serde(default = "default_opacity")]
    pub opacity: f32,
    #[serde(default)]
    pub locked: bool,
    pub bindings: Vec<KeyBinding>,
}

fn default_profile_name() -> String {
    "Custom Keymap".to_owned()
}

const fn default_version() -> u32 {
    1
}

fn default_aspect_ratio() -> String {
    "16:9".to_owned()
}

const fn default_opacity() -> f32 {
    0.85
}

/// Duplicate key assignment conflict reported by [`KeymapProfile::detect_conflicts`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeybindConflict {
    pub key_label: String,
    pub binding_ids: Vec<String>,
    pub reason: String,
}

/// Aspect-ratio representation (e.g. `16:9`, `20:9`, `4:3`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AspectRatio {
    pub width: f32,
    pub height: f32,
}

impl AspectRatio {
    pub fn new(width: f32, height: f32) -> Result<Self> {
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return Err(AegisError::invalid_input(
                "Aspect ratio width and height must be finite and positive.",
            ));
        }
        Ok(Self { width, height })
    }

    pub fn parse(raw: &str) -> Result<Self> {
        let trimmed = raw.trim();
        let (w_str, h_str) = trimmed.split_once(':').ok_or_else(|| {
            AegisError::invalid_input(format!(
                "Invalid aspect ratio '{trimmed}'; expected 'W:H' such as '16:9'."
            ))
        })?;
        let width: f32 = w_str.trim().parse().map_err(|_| {
            AegisError::invalid_input(format!("Invalid aspect width in '{trimmed}'."))
        })?;
        let height: f32 = h_str.trim().parse().map_err(|_| {
            AegisError::invalid_input(format!("Invalid aspect height in '{trimmed}'."))
        })?;
        Self::new(width, height)
    }

    #[must_use]
    pub fn ratio(self) -> f32 {
        self.width / self.height
    }

    #[must_use]
    pub fn format_label(self) -> String {
        if (self.width.fract()).abs() < 1e-4 && (self.height.fract()).abs() < 1e-4 {
            format!("{}:{}", self.width as u32, self.height as u32)
        } else {
            format!("{:.2}:{:.2}", self.width, self.height)
        }
    }
}

/// Strategy for translating HUD coordinates between different display aspect ratios.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AspectRemapMode {
    /// Preserves the source aspect image centered inside target bounds (pillarbox/letterbox).
    Fit,
    /// Keeps normalized coordinates identical (full stretch).
    Stretch,
    /// Preserves normalized distance from nearest screen edge for HUD controls.
    AnchorEdges,
}

/// Remaps a single normalized coordinate `(x_norm, y_norm)` from one aspect ratio to another.
#[must_use]
pub fn remap_point_aspect(
    x_norm: f32,
    y_norm: f32,
    from: AspectRatio,
    to: AspectRatio,
    mode: AspectRemapMode,
) -> (f32, f32) {
    let x = clamp_unit(x_norm);
    let y = clamp_unit(y_norm);
    let from_r = from.ratio();
    let to_r = to.ratio();

    if !from_r.is_finite() || !to_r.is_finite() || from_r <= 0.0 || to_r <= 0.0 {
        return (x, y);
    }

    match mode {
        AspectRemapMode::Stretch => (x, y),
        AspectRemapMode::Fit => {
            if to_r > from_r {
                // Wider target -> pillarboxed horizontally.
                let active_w = from_r / to_r;
                let offset_x = (1.0 - active_w) * 0.5;
                (clamp_unit(offset_x + x * active_w), y)
            } else if to_r < from_r {
                // Taller target -> letterboxed vertically.
                let active_h = to_r / from_r;
                let offset_y = (1.0 - active_h) * 0.5;
                (x, clamp_unit(offset_y + y * active_h))
            } else {
                (x, y)
            }
        }
        AspectRemapMode::AnchorEdges => {
            // Scale offset from nearest horizontal/vertical edge by ratio change to keep
            // corner HUD clusters tucked beside screen edges without drifting inward.
            let scale_x = from_r / to_r;
            let scale_y = to_r / from_r;
            let mapped_x = if to_r > from_r {
                if x < 0.5 {
                    x * scale_x
                } else {
                    1.0 - (1.0 - x) * scale_x
                }
            } else {
                x
            };
            let mapped_y = if to_r < from_r {
                if y < 0.5 {
                    y * scale_y
                } else {
                    1.0 - (1.0 - y) * scale_y
                }
            } else {
                y
            };
            (clamp_unit(mapped_x), clamp_unit(mapped_y))
        }
    }
}

impl KeymapProfile {
    /// Validates structural invariants, coordinates, opacity, and aspect ratio format.
    pub fn validate(&self) -> Result<()> {
        if self.id.trim().is_empty() {
            return Err(AegisError::invalid_input(
                "Keymap profile id cannot be empty.",
            ));
        }
        if self.app_package.trim().is_empty() {
            return Err(AegisError::invalid_input(
                "Keymap profile appPackage cannot be empty.",
            ));
        }
        if !self.opacity.is_finite() || !(0.0..=1.0).contains(&self.opacity) {
            return Err(AegisError::invalid_input(
                "Keymap profile opacity must be between 0.0 and 1.0.",
            ));
        }
        AspectRatio::parse(&self.aspect_ratio)?;

        let mut seen_ids = BTreeSet::new();
        for binding in &self.bindings {
            if binding.id.trim().is_empty() {
                return Err(AegisError::invalid_input("KeyBinding id cannot be empty."));
            }
            if !seen_ids.insert(binding.id.as_str()) {
                return Err(AegisError::invalid_input(format!(
                    "Duplicate KeyBinding id '{}'.",
                    binding.id
                )));
            }
            if binding.key_label.trim().is_empty() {
                return Err(AegisError::invalid_input(format!(
                    "KeyBinding '{}' has empty keyLabel.",
                    binding.id
                )));
            }
            validate_unit("xNorm", binding.x_norm, &binding.id)?;
            validate_unit("yNorm", binding.y_norm, &binding.id)?;
            if let Some(radius) = binding.radius_norm
                && (!radius.is_finite() || !(0.0..=1.0).contains(&radius) || radius <= 0.0)
            {
                return Err(AegisError::invalid_input(format!(
                    "KeyBinding '{}' radiusNorm must be in (0.0..=1.0].",
                    binding.id
                )));
            }
            if let Some(ex) = binding.end_x_norm {
                validate_unit("endXNorm", ex, &binding.id)?;
            }
            if let Some(ey) = binding.end_y_norm {
                validate_unit("endYNorm", ey, &binding.id)?;
            }
        }
        Ok(())
    }

    /// Detects duplicate key assignments (case-insensitive) including `WASD` expansion.
    #[must_use]
    pub fn detect_conflicts(&self) -> Vec<KeybindConflict> {
        let mut by_key: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for binding in &self.bindings {
            for token in expand_key_tokens(binding) {
                by_key.entry(token).or_default().push(binding.id.clone());
            }
        }

        let mut conflicts = Vec::new();
        for (key_label, mut binding_ids) in by_key {
            binding_ids.sort();
            binding_ids.dedup();
            if binding_ids.len() > 1 {
                conflicts.push(KeybindConflict {
                    key_label: key_label.clone(),
                    reason: format!(
                        "Key '{key_label}' is assigned to multiple bindings ({})",
                        binding_ids.join(", ")
                    ),
                    binding_ids,
                });
            }
        }
        conflicts
    }

    /// Remaps every binding coordinate from this profile's aspect ratio to `target`.
    pub fn remap_aspect(&self, target: AspectRatio, mode: AspectRemapMode) -> Result<Self> {
        let source = AspectRatio::parse(&self.aspect_ratio)?;
        let mut next = self.clone();
        next.aspect_ratio = target.format_label();
        for binding in &mut next.bindings {
            let (nx, ny) = remap_point_aspect(binding.x_norm, binding.y_norm, source, target, mode);
            binding.x_norm = nx;
            binding.y_norm = ny;
            if let (Some(ex), Some(ey)) = (binding.end_x_norm, binding.end_y_norm) {
                let (nex, ney) = remap_point_aspect(ex, ey, source, target, mode);
                binding.end_x_norm = Some(nex);
                binding.end_y_norm = Some(ney);
            }
            if let Some(r) = binding.radius_norm
                && mode == AspectRemapMode::Fit
                && target.ratio() > source.ratio()
            {
                binding.radius_norm = Some(r * (source.ratio() / target.ratio()));
            }
        }
        Ok(next)
    }

    /// Serializes and atomically writes the profile JSON to `path`.
    pub fn save_json(&self, path: &Path) -> Result<()> {
        self.validate()?;
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let encoded = serde_json::to_vec_pretty(self)?;
        let tmp_name = format!(
            ".{}.tmp",
            path.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("keymap.json")
        );
        let tmp_path = path.with_file_name(tmp_name);
        fs::write(&tmp_path, encoded)?;
        fs::rename(&tmp_path, path).inspect_err(|_| {
            let _ = fs::remove_file(&tmp_path);
        })?;
        Ok(())
    }

    /// Reads, parses, and validates a profile JSON file from `path`.
    pub fn load_json(path: &Path) -> Result<Self> {
        let raw = fs::read_to_string(path)?;
        let profile: Self = serde_json::from_str(&raw)?;
        profile.validate()?;
        Ok(profile)
    }
}

fn validate_unit(field: &str, value: f32, binding_id: &str) -> Result<()> {
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        return Err(AegisError::invalid_input(format!(
            "KeyBinding '{binding_id}' {field} must be finite and within [0.0..=1.0]."
        )));
    }
    Ok(())
}

fn expand_key_tokens(binding: &KeyBinding) -> Vec<String> {
    let mut tokens = Vec::new();
    let main = binding.key_label.trim().to_ascii_uppercase();
    if binding.kind == KeyBindingKind::Dpad && main == "WASD" {
        tokens.extend(["W", "A", "S", "D"].into_iter().map(str::to_owned));
    } else if binding.kind == KeyBindingKind::Dpad && main == "ARROWS" {
        tokens.extend(
            ["UP", "DOWN", "LEFT", "RIGHT"]
                .into_iter()
                .map(str::to_owned),
        );
    } else if !main.is_empty() {
        tokens.push(main);
    }
    for sec in &binding.secondary_keys {
        let normalized = sec.trim().to_ascii_uppercase();
        if !normalized.is_empty() {
            tokens.push(normalized);
        }
    }
    tokens
}
