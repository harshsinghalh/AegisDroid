use std::fs;
use std::path::PathBuf;

use ai_runtime::{
    DiffSegment, GpuOverride, HttpSseStreamParser, LlamaBudget, LlamaBudgetPlanner, LlamaGpuInfo,
    LlamaGpuPlan, LlamaGpuPlanner, SseEvent, VoiceIntent, compute_word_diff,
    route_voice_transcript, sanitize_idle_unload_minutes,
};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ParityCase {
    case_id: String,
    #[serde(rename = "fn")]
    func: String,
    input: serde_json::Value,
    expected: serde_json::Value,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SseInput {
    raw: String,
    chunk_size: usize,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SseExpected {
    status_code: u16,
    content: String,
    finish_reason: Option<String>,
    saw_done: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BudgetInput {
    host_ram_gb: u64,
    model_bytes: u64,
    light_mode_override: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GpuInput {
    gpu: Option<LlamaGpuInfo>,
    model_bytes: u64,
    model_layer_count: u32,
    prior_gpu_failure: bool,
    override_mode: GpuOverride,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct IdleInput {
    raw: i64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct IdleExpected {
    minutes: u32,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DiffInput {
    old: String,
    new: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DiffExpected {
    segments: Vec<DiffSegment>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct VoiceInput {
    transcript: String,
}

fn cases_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("rust")
        .join("parity")
        .join("ai-runtime")
        .join("cases.jsonl")
}

#[test]
fn replay_ai_runtime_parity_cases() -> Result<(), Box<dyn std::error::Error>> {
    let raw = fs::read_to_string(cases_path())?;
    let mut replayed = 0usize;

    for line in raw.lines().filter(|l| !l.trim().is_empty()) {
        let case: ParityCase = serde_json::from_str(line)?;
        match case.func.as_str() {
            "http_sse_parse" => {
                let input: SseInput = serde_json::from_value(case.input)?;
                let expected: SseExpected = serde_json::from_value(case.expected)?;
                let mut parser = HttpSseStreamParser::new();
                let mut content = String::new();
                let mut finish_reason = None;
                let mut saw_done = false;
                for chunk in input.raw.as_bytes().chunks(input.chunk_size.max(1)) {
                    for ev in parser.feed(chunk)? {
                        match ev {
                            SseEvent::Delta {
                                content: d,
                                finish_reason: fr,
                            } => {
                                content.push_str(&d);
                                if fr.is_some() {
                                    finish_reason = fr;
                                }
                            }
                            SseEvent::Done => saw_done = true,
                        }
                    }
                }
                for ev in parser.finish()? {
                    match ev {
                        SseEvent::Delta {
                            content: d,
                            finish_reason: fr,
                        } => {
                            content.push_str(&d);
                            if fr.is_some() {
                                finish_reason = fr;
                            }
                        }
                        SseEvent::Done => saw_done = true,
                    }
                }
                assert_eq!(
                    parser.status_code(),
                    Some(expected.status_code),
                    "{}",
                    case.case_id
                );
                assert_eq!(content, expected.content, "{}", case.case_id);
                assert_eq!(finish_reason, expected.finish_reason, "{}", case.case_id);
                assert_eq!(saw_done, expected.saw_done, "{}", case.case_id);
            }
            "llama_budget_plan" => {
                let input: BudgetInput = serde_json::from_value(case.input)?;
                let expected: LlamaBudget = serde_json::from_value(case.expected)?;
                let actual = LlamaBudgetPlanner::plan(
                    input.host_ram_gb,
                    input.model_bytes,
                    input.light_mode_override,
                );
                assert_eq!(actual, expected, "{}", case.case_id);
            }
            "llama_gpu_plan" => {
                let input: GpuInput = serde_json::from_value(case.input)?;
                let actual: LlamaGpuPlan = LlamaGpuPlanner::plan(
                    input.gpu.as_ref(),
                    input.model_bytes,
                    input.model_layer_count,
                    input.prior_gpu_failure,
                    input.override_mode,
                );
                assert_eq!(actual.use_gpu, case.expected["useGpu"], "{}", case.case_id);
                assert_eq!(
                    actual.n_gpu_layers, case.expected["nGpuLayers"],
                    "{}",
                    case.case_id
                );
                assert_eq!(
                    actual.offload_kqv, case.expected["offloadKqv"],
                    "{}",
                    case.case_id
                );
                assert_eq!(
                    actual.host_per_layer_embd, case.expected["hostPerLayerEmbd"],
                    "{}",
                    case.case_id
                );
                assert_eq!(
                    actual.reserved_headroom_bytes, case.expected["reservedHeadroomBytes"],
                    "{}",
                    case.case_id
                );
                assert_eq!(
                    actual.fallback_reason.as_deref(),
                    case.expected["fallbackReason"].as_str(),
                    "{}",
                    case.case_id
                );
            }
            "sanitize_idle_unload_minutes" => {
                let input: IdleInput = serde_json::from_value(case.input)?;
                let expected: IdleExpected = serde_json::from_value(case.expected)?;
                assert_eq!(
                    sanitize_idle_unload_minutes(input.raw),
                    expected.minutes,
                    "{}",
                    case.case_id
                );
            }
            "compute_word_diff" => {
                let input: DiffInput = serde_json::from_value(case.input)?;
                let expected: DiffExpected = serde_json::from_value(case.expected)?;
                assert_eq!(
                    compute_word_diff(&input.old, &input.new),
                    expected.segments,
                    "{}",
                    case.case_id
                );
            }
            "route_voice_transcript" => {
                let input: VoiceInput = serde_json::from_value(case.input)?;
                let expected: VoiceIntent = serde_json::from_value(case.expected)?;
                assert_eq!(
                    route_voice_transcript(&input.transcript),
                    expected,
                    "{}",
                    case.case_id
                );
            }
            other => {
                return Err(format!("unknown parity fn '{other}' in {}", case.case_id).into());
            }
        }
        replayed += 1;
    }

    assert_eq!(replayed, 23);
    Ok(())
}
