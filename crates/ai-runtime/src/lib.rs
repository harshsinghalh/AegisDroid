//! Local-first OpenAI-compatible AI client, incremental loopback HTTP/1.1 + SSE parser,
//! pinned on-demand `llama-server` / `whisper.cpp` sidecar manager, adaptive RAM/VRAM planners,
//! crash-safe 4-phase journaled model move, race-safe idle auto-unloader + `"Sleep AI"`,
//! vision/`uiautomator` grounding with word-diff confirmations, auto-keymap validation,
//! OCR translation overlay contract, smart performance advisor, and voice-to-action router.

pub mod advisor;
pub mod client;
pub mod grounding;
pub mod http_sse;
pub mod idle;
pub mod privacy;
pub mod sidecar;
pub mod types;
pub mod voice;

pub use advisor::{AdviceSeverity, AdvisorInput, PerformanceAdvice, analyze_performance};
pub use client::{
    ChatCompletionRequest, ChatCompletionResult, ChatMessage, JAN_DEFAULT_URL,
    LM_STUDIO_DEFAULT_URL, LoopbackAiClient, OLLAMA_DEFAULT_URL,
};
pub use grounding::{
    DefaultKeymapValidator, GroundingNode, KeymapActionKind, KeymapBindingProposal, KeymapProposal,
    KeymapValidator, ScreenContextMetadata, build_grounding_prompt, build_keymap_synthesis_prompt,
    build_translation_prompt, compute_word_diff, format_diff_preview, parse_action_proposal,
    parse_and_validate_keymap_proposal, parse_translation_response, verify_proposal_confirmation,
};
pub use http_sse::{
    HttpParseEvent, HttpResponseMeta, HttpSseStreamParser, IncrementalHttpParser,
    MAX_CHUNK_SIZE_LINE_BYTES, MAX_HEADER_BYTES, SseDeltaParser, SseEvent, encode_http_request,
};
pub use idle::{
    AiBackendLifecycle, Clock, IdleUnloadManager, LoadTicket, ManualClock, SystemClock,
};
pub use privacy::{
    ACCOUNTS_REQUIRED, ANALYTICS_ENABLED, DOWNLOAD_HOST_ALLOWLIST, ParsedUrl, TELEMETRY_ENABLED,
    is_loopback_host, parse_http_url, redact_secrets, validate_download_url,
    validate_inference_endpoint,
};
pub use sidecar::{
    GpuOverride, LLAMA_CPP_PINNED_TAG, LLAMA_CPU_FILENAME, LLAMA_CPU_SHA256, LLAMA_CPU_SIZE_BYTES,
    LLAMA_CPU_URL, LLAMA_VULKAN_FILENAME, LLAMA_VULKAN_SHA256, LLAMA_VULKAN_SIZE_BYTES,
    LLAMA_VULKAN_URL, LlamaBudget, LlamaBudgetPlanner, LlamaGpuInfo, LlamaGpuPlan, LlamaGpuPlanner,
    LlamaServerLaunchConfig, ManagedLlamaProcess, ModelMoveJournal, ModelMovePhase,
    SidecarDownloader, WHISPER_CPP_PINNED_TAG, WHISPER_FILENAME, WHISPER_SHA256,
    WHISPER_SIZE_BYTES, WHISPER_URL, allocate_loopback_port, build_llama_server_args,
    compute_file_sha256, download_and_verify_sidecar, move_model_journaled, pinned_sidecar_specs,
    recover_incomplete_moves, verify_sidecar_artifact,
};
pub use types::{
    ALLOWED_IDLE_UNLOAD_MINUTES, AiActionProposal, AiBackendKind, AiConfig, AiMode,
    AiProposedAction, AiRuntimeState, AiRuntimeStatus, DEFAULT_IDLE_UNLOAD_MINUTES,
    DetectedEndpoint, DiffKind, DiffSegment, EngineState, NormRect, OcrTranslationBox,
    OptionalSidecarSpec, RiskLevel, VoiceProvider, sanitize_idle_unload_minutes,
};
pub use voice::{
    VoiceIntent, build_whisper_cli_args, route_voice_transcript, whisper_cpp_pinned_spec,
};
