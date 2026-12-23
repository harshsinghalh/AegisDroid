use serde::{Deserialize, Serialize};

/// Discrete allowed idle auto-unload presets (minutes), matching `types/ipc.ts`.
pub const ALLOWED_IDLE_UNLOAD_MINUTES: [u32; 5] = [5, 15, 30, 60, 240];

/// Default idle auto-unload timeout in minutes.
pub const DEFAULT_IDLE_UNLOAD_MINUTES: u32 = 15;

/// Sanitizes an arbitrary stored idle timeout value into one of `[5, 15, 30, 60, 240]`.
/// Invalid, negative, zero, or unsupported values reset to [`DEFAULT_IDLE_UNLOAD_MINUTES`] (`15`).
#[must_use]
pub fn sanitize_idle_unload_minutes(raw: i64) -> u32 {
    if raw <= 0 {
        return DEFAULT_IDLE_UNLOAD_MINUTES;
    }
    let Ok(val) = u32::try_from(raw) else {
        return DEFAULT_IDLE_UNLOAD_MINUTES;
    };
    if ALLOWED_IDLE_UNLOAD_MINUTES.contains(&val) {
        val
    } else {
        DEFAULT_IDLE_UNLOAD_MINUTES
    }
}

/// Supported local/compatible AI backend kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AiBackendKind {
    #[default]
    Auto,
    Ollama,
    LmStudio,
    Jan,
    OpenAiCompatible,
    ManagedLlamaServer,
}

/// Operating mode selected in the AI bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AiMode {
    #[default]
    Auto,
    LocalGguf,
    VisionAgent,
    FastMacro,
}

/// Voice input transcription provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum VoiceProvider {
    #[default]
    WebSpeech,
    WhisperCpp,
}

/// High-level runtime state exposed to IPC (`Sleeping | Loading | Ready | Streaming | Error`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AiRuntimeState {
    #[default]
    Sleeping,
    Loading,
    Ready,
    Streaming,
    Error,
}

/// Model-scoped engine lifecycle state preventing stale transitions from leaking across models.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum EngineState {
    Sleeping,
    Downloading {
        #[serde(rename = "modelId")]
        model_id: String,
        fraction: f32,
    },
    Loading {
        #[serde(rename = "modelId")]
        model_id: String,
    },
    Ready {
        #[serde(rename = "modelId")]
        model_id: String,
    },
    Streaming {
        #[serde(rename = "modelId")]
        model_id: String,
    },
    Error {
        #[serde(rename = "modelId")]
        model_id: Option<String>,
        code: String,
        message: String,
    },
}

impl EngineState {
    /// Returns `true` if this state belongs to `chosen_model` (or is `Sleeping`).
    #[must_use]
    pub fn applies_to(&self, chosen_model: &str) -> bool {
        match self {
            Self::Sleeping => true,
            Self::Downloading { model_id, .. }
            | Self::Loading { model_id }
            | Self::Ready { model_id }
            | Self::Streaming { model_id } => model_id == chosen_model,
            Self::Error {
                model_id: Some(id), ..
            } => id == chosen_model,
            Self::Error { model_id: None, .. } => true,
        }
    }

    /// Maps the scoped state to the simplified [`AiRuntimeState`] badge.
    #[must_use]
    pub fn summary_state(&self) -> AiRuntimeState {
        match self {
            Self::Sleeping => AiRuntimeState::Sleeping,
            Self::Downloading { .. } | Self::Loading { .. } => AiRuntimeState::Loading,
            Self::Ready { .. } => AiRuntimeState::Ready,
            Self::Streaming { .. } => AiRuntimeState::Streaming,
            Self::Error { .. } => AiRuntimeState::Error,
        }
    }

    /// Returns the associated model ID if present.
    #[must_use]
    pub fn model_id(&self) -> Option<&str> {
        match self {
            Self::Sleeping => None,
            Self::Downloading { model_id, .. }
            | Self::Loading { model_id }
            | Self::Ready { model_id }
            | Self::Streaming { model_id } => Some(model_id.as_str()),
            Self::Error { model_id, .. } => model_id.as_deref(),
        }
    }
}

/// Configuration for local-first AI discovery, privacy, idle sleep, and voice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiConfig {
    pub backend: AiBackendKind,
    #[serde(alias = "customUrl")]
    pub base_url: Option<String>,
    #[serde(alias = "selectedModel")]
    pub model: Option<String>,
    pub mode: AiMode,
    pub idle_unload_minutes: u32,
    pub allow_remote: bool,
    pub voice_provider: VoiceProvider,
}

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            backend: AiBackendKind::Auto,
            base_url: None,
            model: None,
            mode: AiMode::Auto,
            idle_unload_minutes: DEFAULT_IDLE_UNLOAD_MINUTES,
            allow_remote: false,
            voice_provider: VoiceProvider::WebSpeech,
        }
    }
}

impl AiConfig {
    /// Returns a copy with `idle_unload_minutes` sanitized to an allowed preset.
    #[must_use]
    pub fn sanitized(mut self) -> Self {
        self.idle_unload_minutes =
            sanitize_idle_unload_minutes(i64::from(self.idle_unload_minutes));
        self
    }
}

/// Discovery probe outcome for an OpenAI-compatible endpoint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedEndpoint {
    pub id: String,
    pub kind: AiBackendKind,
    pub label: String,
    pub url: String,
    pub reachable: bool,
    pub models: Vec<String>,
    pub latency_ms: Option<u64>,
}

/// Runtime status snapshot sent across Tauri IPC.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiRuntimeStatus {
    pub state: AiRuntimeState,
    pub scoped_state: EngineState,
    pub active_backend: Option<AiBackendKind>,
    pub active_model: Option<String>,
    pub idle_seconds: u64,
    pub unload_in_seconds: u64,
    pub estimated_memory_mb: u64,
    pub idle_unload_minutes: u32,
    pub last_error: Option<String>,
    pub detected_endpoints: Vec<DetectedEndpoint>,
}

/// Verified descriptor for an optional on-demand downloadable sidecar binary archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OptionalSidecarSpec {
    pub id: String,
    pub name: String,
    pub tag: String,
    pub variant: String,
    pub filename: String,
    pub url: String,
    pub size_bytes: u64,
    pub sha256: String,
    pub installed: bool,
    pub verified: bool,
    pub note: String,
}

/// Normalized rectangle in `[0.0, 1.0]` screen coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NormRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl NormRect {
    /// Returns `true` when all coordinates are finite and stay within `[0.0, 1.0]`.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.x.is_finite()
            && self.y.is_finite()
            && self.w.is_finite()
            && self.h.is_finite()
            && self.x >= 0.0
            && self.y >= 0.0
            && self.w >= 0.0
            && self.h >= 0.0
            && self.x + self.w <= 1.0001
            && self.y + self.h <= 1.0001
    }
}

/// Risk classification assigned to grounded AI action proposals.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RiskLevel {
    Low,
    Medium,
    High,
}

/// Live OCR and translation overlay box contract.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrTranslationBox {
    pub id: String,
    pub bounds: NormRect,
    pub source_text: String,
    pub translated_text: String,
    pub source_lang: String,
    pub target_lang: String,
    pub confidence: f32,
}

/// Concrete structured action proposed by the grounded AI assistant.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum AiProposedAction {
    KeymapPatch {
        profile_id: String,
        patch_json: String,
    },
    MacroRun {
        macro_name: String,
        steps_summary: String,
    },
    AdbShell {
        command: String,
    },
    InstallPackage {
        path: String,
        sha256: Option<String>,
    },
    TranslateOverlay {
        boxes: Vec<OcrTranslationBox>,
    },
    DeleteData {
        target: String,
    },
}

/// Grounded AI action proposal with deterministic risk assessment and confirmation token.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiActionProposal {
    pub id: String,
    pub title: String,
    pub summary: String,
    pub risk_level: RiskLevel,
    pub requires_confirmation: bool,
    pub destructive: bool,
    pub before_text: String,
    pub after_text: String,
    pub diff_preview: String,
    pub action: AiProposedAction,
    pub confirmation_token: Option<String>,
}

/// Word-level diff segment type for tactile confirmation modals.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DiffKind {
    Same,
    Removed,
    Added,
}

/// One contiguous segment emitted by [`crate::grounding::compute_word_diff`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffSegment {
    pub kind: DiffKind,
    pub text: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_idle_unload_presets_and_invalid_values() {
        assert_eq!(sanitize_idle_unload_minutes(5), 5);
        assert_eq!(sanitize_idle_unload_minutes(15), 15);
        assert_eq!(sanitize_idle_unload_minutes(30), 30);
        assert_eq!(sanitize_idle_unload_minutes(60), 60);
        assert_eq!(sanitize_idle_unload_minutes(240), 240);
        assert_eq!(sanitize_idle_unload_minutes(0), 15);
        assert_eq!(sanitize_idle_unload_minutes(-10), 15);
        assert_eq!(sanitize_idle_unload_minutes(17), 15);
        assert_eq!(sanitize_idle_unload_minutes(999), 15);
        assert_eq!(sanitize_idle_unload_minutes(i64::MAX), 15);
    }

    #[test]
    fn engine_state_scoping_prevents_cross_model_bleed() {
        let err = EngineState::Error {
            model_id: Some("model-a".to_owned()),
            code: "AI_UNREACHABLE".to_owned(),
            message: "down".to_owned(),
        };
        assert!(err.applies_to("model-a"));
        assert!(!err.applies_to("model-b"));
        assert!(EngineState::Sleeping.applies_to("model-b"));
        assert_eq!(err.summary_state(), AiRuntimeState::Error);
    }
}
