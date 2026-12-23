use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use uuid::Uuid;
use vmm_core::error::{AegisError, AegisErrorCode, Result};

use crate::privacy::redact_secrets;
use crate::types::{
    AiActionProposal, AiProposedAction, DiffKind, DiffSegment, OcrTranslationBox, RiskLevel,
};

/// Metadata describing an Android screen capture bundled into grounding prompts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenContextMetadata {
    pub width: u32,
    pub height: u32,
    pub format: String,
    pub captured_at: String,
    pub sha256: Option<String>,
    pub byte_len: u64,
    pub active_package: Option<String>,
}

/// Flattened accessibility (`uiautomator`) node decoupled from `adb-fast` internals.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroundingNode {
    pub resource_id: String,
    pub text: String,
    pub content_desc: String,
    pub class_name: String,
    pub package_name: String,
    pub bounds: [i32; 4],
    pub clickable: bool,
    pub enabled: bool,
    pub depth: u32,
}

/// Builds a bounded, secret-redacted multimodal grounding prompt from screenshot metadata
/// and flattened accessibility nodes.
#[must_use]
pub fn build_grounding_prompt(
    user_prompt: &str,
    screen: Option<&ScreenContextMetadata>,
    nodes: &[GroundingNode],
    max_nodes: usize,
    max_context_chars: usize,
) -> String {
    let mut out = String::new();
    out.push_str("You are AegisDroid's local Android assistant. Respond with concise JSON action proposals when modifying the device.\n");
    if let Some(meta) = screen {
        out.push_str(&format!(
            "Screen: {}x{} {} ({} bytes), package={}\n",
            meta.width,
            meta.height,
            meta.format,
            meta.byte_len,
            meta.active_package.as_deref().unwrap_or("unknown")
        ));
    } else {
        out.push_str("Screen: unavailable\n");
    }

    out.push_str("Accessibility nodes:\n");
    for node in nodes.iter().take(max_nodes) {
        let text = redact_secrets(&node.text);
        let desc = redact_secrets(&node.content_desc);
        let line = format!(
            "- [d={} clickable={} enabled={}] id={} class={} bounds={:?} text=\"{}\" desc=\"{}\"\n",
            node.depth,
            node.clickable,
            node.enabled,
            node.resource_id,
            node.class_name,
            node.bounds,
            text,
            desc
        );
        if out.len().saturating_add(line.len()) > max_context_chars {
            out.push_str("- [truncated]\n");
            break;
        }
        out.push_str(&line);
    }

    out.push_str("User request: ");
    out.push_str(&redact_secrets(user_prompt));
    out
}

/// Computes word-level diff segments (`Same | Removed | Added`) using LCS while
/// preserving whitespace, apostrophes, and `{{placeholder}}` tokens intact.
#[must_use]
pub fn compute_word_diff(old: &str, new: &str) -> Vec<DiffSegment> {
    let a = tokenize_words_preserving_ws(old);
    let b = tokenize_words_preserving_ws(new);
    let m = a.len();
    let n = b.len();

    let mut dp = vec![vec![0usize; n + 1]; m + 1];
    for i in (0..m).rev() {
        for j in (0..n).rev() {
            dp[i][j] = if a[i] == b[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }

    let mut segments = Vec::new();
    let (mut i, mut j) = (0usize, 0usize);
    while i < m && j < n {
        if a[i] == b[j] {
            push_diff_segment(&mut segments, DiffKind::Same, a[i]);
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            push_diff_segment(&mut segments, DiffKind::Removed, a[i]);
            i += 1;
        } else {
            push_diff_segment(&mut segments, DiffKind::Added, b[j]);
            j += 1;
        }
    }
    while i < m {
        push_diff_segment(&mut segments, DiffKind::Removed, a[i]);
        i += 1;
    }
    while j < n {
        push_diff_segment(&mut segments, DiffKind::Added, b[j]);
        j += 1;
    }
    segments
}

/// Renders word-diff segments into a readable inline preview string (`[-old-][+new+]`).
#[must_use]
pub fn format_diff_preview(segments: &[DiffSegment]) -> String {
    let mut out = String::new();
    for seg in segments {
        match seg.kind {
            DiffKind::Same => out.push_str(&seg.text),
            DiffKind::Removed => {
                out.push_str("[-");
                out.push_str(&seg.text);
                out.push_str("-]");
            }
            DiffKind::Added => {
                out.push_str("[+");
                out.push_str(&seg.text);
                out.push_str("+]");
            }
        }
    }
    out
}

fn push_diff_segment(out: &mut Vec<DiffSegment>, kind: DiffKind, text: &str) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = out.last_mut()
        && last.kind == kind
    {
        last.text.push_str(text);
        return;
    }
    out.push(DiffSegment {
        kind,
        text: text.to_owned(),
    });
}

fn tokenize_words_preserving_ws(input: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if input[i..].starts_with("{{")
            && let Some(end_rel) = input[i + 2..].find("}}")
        {
            let end = i + 2 + end_rel + 2;
            tokens.push(&input[i..end]);
            i = end;
            continue;
        }
        let ch = input[i..].chars().next().unwrap_or(' ');
        if ch.is_whitespace() {
            let start = i;
            i += ch.len_utf8();
            while i < bytes.len() {
                let next = input[i..].chars().next().unwrap_or('a');
                if next.is_whitespace() {
                    i += next.len_utf8();
                } else {
                    break;
                }
            }
            tokens.push(&input[start..i]);
        } else if ch.is_alphanumeric() || ch == '_' || ch == '\'' {
            let start = i;
            i += ch.len_utf8();
            while i < bytes.len() {
                if input[i..].starts_with("{{") {
                    break;
                }
                let next = input[i..].chars().next().unwrap_or(' ');
                if next.is_alphanumeric() || next == '_' || next == '\'' {
                    i += next.len_utf8();
                } else {
                    break;
                }
            }
            tokens.push(&input[start..i]);
        } else {
            let start = i;
            i += ch.len_utf8();
            tokens.push(&input[start..i]);
        }
    }
    tokens
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawProposal {
    id: Option<String>,
    title: Option<String>,
    summary: String,
    before_text: Option<String>,
    after_text: Option<String>,
    action: AiProposedAction,
}

/// Parses a JSON [`AiActionProposal`] (accepting optional fenced markdown blocks),
/// computes the real word-diff preview, and deterministically enforces confirmation gates
/// on risky actions (`AdbShell`, `InstallPackage`, `DeleteData`).
pub fn parse_action_proposal(raw_output: &str) -> Result<AiActionProposal> {
    let json_slice = extract_json_block(raw_output);
    let raw: RawProposal = serde_json::from_str(json_slice).map_err(|err| {
        AegisError::invalid_input(format!("Failed parsing AI action proposal JSON: {err}"))
    })?;

    let (risk_level, destructive, default_before, default_after) = classify_action(&raw.action);
    let requires_confirmation = matches!(
        raw.action,
        AiProposedAction::AdbShell { .. }
            | AiProposedAction::InstallPackage { .. }
            | AiProposedAction::DeleteData { .. }
    ) || destructive
        || risk_level >= RiskLevel::High;

    let before_text = raw.before_text.unwrap_or(default_before);
    let after_text = raw.after_text.unwrap_or(default_after);
    let diff = compute_word_diff(&before_text, &after_text);
    let diff_preview = format_diff_preview(&diff);
    let token = if requires_confirmation {
        Some(format!("confirm-{}", Uuid::new_v4()))
    } else {
        None
    };

    Ok(AiActionProposal {
        id: raw.id.unwrap_or_else(|| format!("prop-{}", Uuid::new_v4())),
        title: raw.title.unwrap_or_else(|| raw.summary.clone()),
        summary: raw.summary,
        risk_level,
        requires_confirmation,
        destructive,
        before_text,
        after_text,
        diff_preview,
        action: raw.action,
        confirmation_token: token,
    })
}

fn classify_action(action: &AiProposedAction) -> (RiskLevel, bool, String, String) {
    match action {
        AiProposedAction::TranslateOverlay { boxes } => (
            RiskLevel::Low,
            false,
            "Original screen text".to_owned(),
            format!("{} translated overlay box(es)", boxes.len()),
        ),
        AiProposedAction::KeymapPatch {
            profile_id,
            patch_json,
        } => (
            RiskLevel::Medium,
            false,
            format!("profile:{profile_id}"),
            patch_json.clone(),
        ),
        AiProposedAction::MacroRun {
            macro_name,
            steps_summary,
        } => (
            RiskLevel::Medium,
            false,
            format!("idle:{macro_name}"),
            steps_summary.clone(),
        ),
        AiProposedAction::InstallPackage { path, sha256 } => (
            RiskLevel::High,
            false,
            "Not installed".to_owned(),
            format!(
                "Install {path} (sha256: {})",
                sha256.as_deref().unwrap_or("unverified")
            ),
        ),
        AiProposedAction::DeleteData { target } => (
            RiskLevel::High,
            true,
            target.clone(),
            "[DELETED]".to_owned(),
        ),
        AiProposedAction::AdbShell { command } => {
            let lower = command.to_ascii_lowercase();
            let is_destructive = [
                "rm ",
                "rm-",
                "pm uninstall",
                "pm clear",
                "wipe",
                "format",
                "dd ",
                "reboot",
            ]
            .iter()
            .any(|pat| lower.contains(pat));
            (
                RiskLevel::High,
                is_destructive,
                "device:unchanged".to_owned(),
                command.clone(),
            )
        }
    }
}

/// Validates that a proposal requiring confirmation carries a matching token before execution.
pub fn verify_proposal_confirmation(
    proposal: &AiActionProposal,
    supplied_token: Option<&str>,
) -> Result<()> {
    if !proposal.requires_confirmation {
        return Ok(());
    }
    let Some(expected) = proposal.confirmation_token.as_deref() else {
        return Err(AegisError::new(
            AegisErrorCode::CONFIRMATION_REQUIRED,
            "Action requires explicit user confirmation before execution.",
            true,
            Some("Review the diff preview in ConfirmDiffModal and confirm.".to_owned()),
        ));
    };
    if supplied_token != Some(expected) {
        return Err(AegisError::new(
            AegisErrorCode::CONFIRMATION_REQUIRED,
            "Missing or mismatched confirmation token for risky AI action.",
            true,
            Some("Confirm the proposal explicitly via ConfirmDiffModal.".to_owned()),
        ));
    }
    Ok(())
}

/// Local keymap action kinds validated independently of concurrent `input-engine` internals.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeymapActionKind {
    Tap,
    Dpad,
    Swipe,
    SkillShot,
    FpsAimPan,
    Orbit,
    MacroTrigger,
}

/// Synthesized binding inside a [`KeymapProposal`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeymapBindingProposal {
    pub id: String,
    pub label: String,
    pub key: String,
    pub action_kind: KeymapActionKind,
    pub x_norm: f32,
    pub y_norm: f32,
    pub radius_norm: Option<f32>,
    pub end_x_norm: Option<f32>,
    pub end_y_norm: Option<f32>,
}

/// Structured HUD keymap proposal emitted by the auto-keymap synthesizer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeymapProposal {
    pub id: String,
    pub app_package: Option<String>,
    pub version: u32,
    pub bindings: Vec<KeymapBindingProposal>,
}

/// Trait enabling `input-engine` (or custom validators) to validate synthesized keymap proposals.
pub trait KeymapValidator {
    fn validate(&self, proposal: &KeymapProposal) -> Result<()>;
}

/// Default strict validator enforcing `[0.0, 1.0]` normalized coordinates, unique bindings,
/// and required per-action fields.
#[derive(Debug, Default)]
pub struct DefaultKeymapValidator;

impl KeymapValidator for DefaultKeymapValidator {
    fn validate(&self, proposal: &KeymapProposal) -> Result<()> {
        if proposal.id.trim().is_empty() {
            return Err(AegisError::invalid_input(
                "Keymap proposal id must not be empty.",
            ));
        }
        if proposal.bindings.is_empty() {
            return Err(AegisError::invalid_input(
                "Keymap proposal must include at least one binding.",
            ));
        }

        let mut seen_keys = HashSet::new();
        let mut seen_ids = HashSet::new();
        for b in &proposal.bindings {
            if b.id.trim().is_empty() || !seen_ids.insert(b.id.clone()) {
                return Err(AegisError::invalid_input(format!(
                    "Duplicate or empty binding id '{}'.",
                    b.id
                )));
            }
            let key_norm = b.key.trim().to_ascii_lowercase();
            if key_norm.is_empty() {
                return Err(AegisError::invalid_input(format!(
                    "Binding '{}' must specify a non-empty key.",
                    b.id
                )));
            }
            if !seen_keys.insert(key_norm.clone()) {
                return Err(AegisError::invalid_input(format!(
                    "Duplicate key binding '{key_norm}' in keymap proposal."
                )));
            }
            if !in_unit_range(b.x_norm) || !in_unit_range(b.y_norm) {
                return Err(AegisError::invalid_input(format!(
                    "Binding '{}' coordinates ({}, {}) are outside [0.0, 1.0].",
                    b.id, b.x_norm, b.y_norm
                )));
            }
            if let Some(r) = b.radius_norm
                && (!r.is_finite() || r <= 0.0 || r > 1.0)
            {
                return Err(AegisError::invalid_input(format!(
                    "Binding '{}' radius {r} must be in (0.0, 1.0].",
                    b.id
                )));
            }
            if let Some(ex) = b.end_x_norm
                && !in_unit_range(ex)
            {
                return Err(AegisError::invalid_input(format!(
                    "Binding '{}' endXNorm {ex} is outside [0.0, 1.0].",
                    b.id
                )));
            }
            if let Some(ey) = b.end_y_norm
                && !in_unit_range(ey)
            {
                return Err(AegisError::invalid_input(format!(
                    "Binding '{}' endYNorm {ey} is outside [0.0, 1.0].",
                    b.id
                )));
            }
            match b.action_kind {
                KeymapActionKind::Swipe => {
                    if b.end_x_norm.is_none() || b.end_y_norm.is_none() {
                        return Err(AegisError::invalid_input(format!(
                            "Swipe binding '{}' requires endXNorm and endYNorm.",
                            b.id
                        )));
                    }
                }
                KeymapActionKind::SkillShot | KeymapActionKind::Dpad => {
                    if !b.radius_norm.is_some_and(|r| r > 0.0 && r <= 1.0) {
                        return Err(AegisError::invalid_input(format!(
                            "Binding '{}' of kind {:?} requires radiusNorm in (0.0, 1.0].",
                            b.id, b.action_kind
                        )));
                    }
                }
                KeymapActionKind::Tap
                | KeymapActionKind::FpsAimPan
                | KeymapActionKind::Orbit
                | KeymapActionKind::MacroTrigger => {}
            }
        }
        Ok(())
    }
}

fn in_unit_range(v: f32) -> bool {
    v.is_finite() && (0.0..=1.0).contains(&v)
}

/// Builds a prompt instructing a local model to propose a normalized keymap JSON layout.
#[must_use]
pub fn build_keymap_synthesis_prompt(
    app_package: Option<&str>,
    screen: Option<&ScreenContextMetadata>,
    nodes: &[GroundingNode],
    goal: &str,
) -> String {
    let base = build_grounding_prompt(goal, screen, nodes, 48, 8_192);
    format!(
        "{base}\nReturn JSON matching KeymapProposal {{id, appPackage, version, bindings:[{{id,label,key,actionKind,xNorm,yNorm,radiusNorm,endXNorm,endYNorm}}]}} with coordinates in [0.0, 1.0] for package={}.",
        app_package.unwrap_or("unknown")
    )
}

/// Parses and validates an auto-synthesized [`KeymapProposal`].
pub fn parse_and_validate_keymap_proposal(
    raw_output: &str,
    validator: &dyn KeymapValidator,
) -> Result<KeymapProposal> {
    let json_slice = extract_json_block(raw_output);
    let proposal: KeymapProposal = serde_json::from_str(json_slice).map_err(|err| {
        AegisError::invalid_input(format!("Failed parsing keymap proposal JSON: {err}"))
    })?;
    validator.validate(&proposal)?;
    Ok(proposal)
}

/// Builds a compact JSON prompt asking a local LLM to translate OCR regions.
#[must_use]
pub fn build_translation_prompt(boxes: &[OcrTranslationBox], target_lang: &str) -> String {
    let items: Vec<serde_json::Value> = boxes
        .iter()
        .map(|b| {
            serde_json::json!({
                "id": b.id,
                "sourceLang": b.source_lang,
                "sourceText": redact_secrets(&b.source_text),
            })
        })
        .collect();
    format!(
        "Translate each item's sourceText into '{target_lang}'. Respond strictly with a JSON array of {{\"id\":\"...\",\"translatedText\":\"...\"}} objects.\n{}",
        serde_json::to_string(&items).unwrap_or_else(|_| "[]".to_owned())
    )
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TranslatedItem {
    id: String,
    translated_text: String,
}

/// Applies local LLM translation JSON back onto verified [`OcrTranslationBox`] entries.
pub fn parse_translation_response(
    raw_output: &str,
    original_boxes: &[OcrTranslationBox],
    target_lang: &str,
) -> Result<Vec<OcrTranslationBox>> {
    let json_slice = extract_json_block(raw_output);
    let items: Vec<TranslatedItem> = serde_json::from_str(json_slice).map_err(|err| {
        AegisError::invalid_input(format!("Failed parsing translation response JSON: {err}"))
    })?;

    let mut out = Vec::with_capacity(original_boxes.len());
    for orig in original_boxes {
        if !orig.bounds.is_valid() {
            return Err(AegisError::invalid_input(format!(
                "OCR box '{}' has out-of-range normalized bounds.",
                orig.id
            )));
        }
        let translated = items
            .iter()
            .find(|it| it.id == orig.id)
            .map(|it| it.translated_text.clone())
            .unwrap_or_else(|| orig.translated_text.clone());
        out.push(OcrTranslationBox {
            id: orig.id.clone(),
            bounds: orig.bounds,
            source_text: orig.source_text.clone(),
            translated_text: translated,
            source_lang: orig.source_lang.clone(),
            target_lang: target_lang.to_owned(),
            confidence: orig.confidence.clamp(0.0, 1.0),
        });
    }
    Ok(out)
}

fn extract_json_block(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some(after_fence) = trimmed.strip_prefix("```json")
        && let Some(end) = after_fence.rfind("```")
    {
        return after_fence[..end].trim();
    }
    if let Some(after_fence) = trimmed.strip_prefix("```")
        && let Some(end) = after_fence.rfind("```")
    {
        return after_fence[..end].trim();
    }
    trimmed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::NormRect;

    #[test]
    fn word_diff_handles_apostrophes_placeholders_and_updates() {
        let segs = compute_word_diff("don't press {{btn}} now", "don't tap {{btn}} later");
        assert!(
            segs.iter()
                .any(|s| s.kind == DiffKind::Same && s.text.contains("don't"))
        );
        assert!(
            segs.iter()
                .any(|s| s.kind == DiffKind::Same && s.text.contains("{{btn}}"))
        );
        assert!(
            segs.iter()
                .any(|s| s.kind == DiffKind::Removed && s.text == "press")
        );
        assert!(
            segs.iter()
                .any(|s| s.kind == DiffKind::Added && s.text == "tap")
        );
    }

    #[test]
    fn risky_actions_always_require_confirmation_token()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let raw = r#"```json
{"summary":"Run cleanup shell","action":{"kind":"adbShell","command":"pm clear com.example.game"}}
```"#;
        let prop = parse_action_proposal(raw)?;
        assert_eq!(prop.risk_level, RiskLevel::High);
        assert!(prop.destructive);
        assert!(prop.requires_confirmation);
        assert!(verify_proposal_confirmation(&prop, None).is_err());
        assert!(verify_proposal_confirmation(&prop, Some("wrong")).is_err());
        assert!(verify_proposal_confirmation(&prop, prop.confirmation_token.as_deref()).is_ok());
        Ok(())
    }

    #[test]
    fn keymap_validator_checks_bounds_duplicates_and_required_fields() {
        let validator = DefaultKeymapValidator;
        let valid = r#"{"id":"km-1","appPackage":"com.game","version":1,"bindings":[
            {"id":"b1","label":"Jump","key":"Space","actionKind":"Tap","xNorm":0.8,"yNorm":0.75},
            {"id":"b2","label":"Aim","key":"Q","actionKind":"SkillShot","xNorm":0.7,"yNorm":0.7,"radiusNorm":0.15}
        ]}"#;
        assert!(parse_and_validate_keymap_proposal(valid, &validator).is_ok());

        let oob = r#"{"id":"km-2","version":1,"bindings":[
            {"id":"b1","label":"Bad","key":"Space","actionKind":"Tap","xNorm":1.2,"yNorm":0.5}
        ]}"#;
        assert!(parse_and_validate_keymap_proposal(oob, &validator).is_err());

        let dup = r#"{"id":"km-3","version":1,"bindings":[
            {"id":"b1","label":"A","key":"e","actionKind":"Tap","xNorm":0.2,"yNorm":0.2},
            {"id":"b2","label":"B","key":"E","actionKind":"Tap","xNorm":0.3,"yNorm":0.3}
        ]}"#;
        assert!(parse_and_validate_keymap_proposal(dup, &validator).is_err());
    }

    #[test]
    fn translation_adapter_maps_responses_and_redacts_prompts()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let boxes = vec![OcrTranslationBox {
            id: "box-1".to_owned(),
            bounds: NormRect {
                x: 0.1,
                y: 0.2,
                w: 0.3,
                h: 0.1,
            },
            source_text: "開始".to_owned(),
            translated_text: String::new(),
            source_lang: "ja".to_owned(),
            target_lang: "en".to_owned(),
            confidence: 0.96,
        }];
        let prompt = build_translation_prompt(&boxes, "en");
        assert!(prompt.contains("開始"));
        let updated = parse_translation_response(
            r#"[{"id":"box-1","translatedText":"Start"}]"#,
            &boxes,
            "en",
        )?;
        assert_eq!(updated[0].translated_text, "Start");
        Ok(())
    }

    #[test]
    fn grounding_prompt_redacts_secrets_and_bounds_context() {
        let meta = ScreenContextMetadata {
            width: 1920,
            height: 1080,
            format: "png".to_owned(),
            captured_at: "2026-12-23T05:00:00Z".to_owned(),
            sha256: None,
            byte_len: 1234,
            active_package: Some("com.example.settings".to_owned()),
        };
        let nodes = vec![
            GroundingNode {
                resource_id: "com.example:id/token".to_owned(),
                text: "api_key=sk-1234567890abcdefghijklmnop".to_owned(),
                content_desc: "Login password=hunter2".to_owned(),
                class_name: "android.widget.EditText".to_owned(),
                package_name: "com.example.settings".to_owned(),
                bounds: [0, 0, 100, 50],
                clickable: true,
                enabled: true,
                depth: 2,
            },
            GroundingNode {
                resource_id: "com.example:id/overflow".to_owned(),
                text: "X".repeat(400),
                content_desc: String::new(),
                class_name: "android.widget.TextView".to_owned(),
                package_name: "com.example.settings".to_owned(),
                bounds: [0, 60, 100, 100],
                clickable: false,
                enabled: true,
                depth: 2,
            },
        ];
        let prompt = build_grounding_prompt("Tap save", Some(&meta), &nodes, 10, 420);
        assert!(!prompt.contains("sk-1234567890"));
        assert!(!prompt.contains("hunter2"));
        assert!(prompt.contains("[REDACTED]"));
        assert!(prompt.contains("[truncated]"));
    }
}
