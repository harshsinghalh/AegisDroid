use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::sidecar::{
    WHISPER_CPP_PINNED_TAG, WHISPER_FILENAME, WHISPER_SHA256, WHISPER_SIZE_BYTES, WHISPER_URL,
};
use crate::types::OptionalSidecarSpec;

/// Returns the verified pinned `whisper.cpp` `b4938` Windows x64 descriptor.
#[must_use]
pub fn whisper_cpp_pinned_spec() -> OptionalSidecarSpec {
    OptionalSidecarSpec {
        id: "whisper-cpp".to_owned(),
        name: "whisper.cpp (Voice x64)".to_owned(),
        tag: WHISPER_CPP_PINNED_TAG.to_owned(),
        variant: "cpu-x64".to_owned(),
        filename: WHISPER_FILENAME.to_owned(),
        url: WHISPER_URL.to_owned(),
        size_bytes: WHISPER_SIZE_BYTES,
        sha256: WHISPER_SHA256.to_owned(),
        installed: false,
        verified: false,
        note: "Optional local voice transcription; pairs with browser Web Speech fallback."
            .to_owned(),
    }
}

/// Structured command intent extracted from a voice transcript.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum VoiceIntent {
    SleepAi,
    TranslateScreen {
        #[serde(rename = "targetLang")]
        target_lang: Option<String>,
    },
    LaunchInstance {
        name: String,
    },
    RunMacro {
        name: String,
    },
    FreeRam,
    GeneralPrompt {
        text: String,
    },
}

/// Routes a voice transcript deterministically into an AegisDroid intent or general prompt.
#[must_use]
pub fn route_voice_transcript(transcript: &str) -> VoiceIntent {
    let cleaned = transcript
        .trim()
        .trim_matches(|c: char| matches!(c, '.' | '!' | '?' | ',' | ';'));
    let lower = cleaned.to_ascii_lowercase();
    if lower.is_empty() {
        return VoiceIntent::GeneralPrompt {
            text: String::new(),
        };
    }

    if matches!(
        lower.as_str(),
        "sleep ai" | "put ai to sleep" | "free ai memory" | "unload ai" | "sleep model"
    ) {
        return VoiceIntent::SleepAi;
    }

    if matches!(
        lower.as_str(),
        "free ram" | "free memory" | "reclaim ram" | "reclaim memory" | "balloon reclaim"
    ) {
        return VoiceIntent::FreeRam;
    }

    if lower == "translate screen" || lower == "translate this screen" {
        return VoiceIntent::TranslateScreen { target_lang: None };
    }
    if let Some(rest) = lower
        .strip_prefix("translate screen to ")
        .or_else(|| lower.strip_prefix("translate screen into "))
        .or_else(|| lower.strip_prefix("translate to "))
    {
        let lang = rest.trim();
        return VoiceIntent::TranslateScreen {
            target_lang: if lang.is_empty() {
                None
            } else {
                Some(lang.to_owned())
            },
        };
    }

    if let Some(rest) = strip_prefix_case_preserving(cleaned, "run macro ")
        .or_else(|| strip_prefix_case_preserving(cleaned, "execute macro "))
    {
        let name = rest.trim();
        if !name.is_empty() {
            return VoiceIntent::RunMacro {
                name: name.to_owned(),
            };
        }
    }

    if let Some(rest) = strip_prefix_case_preserving(cleaned, "launch ")
        .or_else(|| strip_prefix_case_preserving(cleaned, "start instance "))
        .or_else(|| strip_prefix_case_preserving(cleaned, "open instance "))
    {
        let name = rest.trim();
        if !name.is_empty() {
            return VoiceIntent::LaunchInstance {
                name: name.to_owned(),
            };
        }
    }

    VoiceIntent::GeneralPrompt {
        text: cleaned.to_owned(),
    }
}

fn strip_prefix_case_preserving<'a>(input: &'a str, prefix: &str) -> Option<&'a str> {
    let head = input.get(..prefix.len())?;
    if head.eq_ignore_ascii_case(prefix) {
        Some(&input[prefix.len()..])
    } else {
        None
    }
}

/// Builds command-line arguments for local `whisper-cli` offline audio transcription.
#[must_use]
pub fn build_whisper_cli_args(
    model_path: &Path,
    audio_wav_path: &Path,
    language: Option<&str>,
) -> Vec<String> {
    let mut args = vec![
        "-m".to_owned(),
        model_path.display().to_string(),
        "-f".to_owned(),
        audio_wav_path.display().to_string(),
        "--no-timestamps".to_owned(),
        "-nt".to_owned(),
    ];
    if let Some(lang) = language
        && !lang.trim().is_empty()
    {
        args.push("-l".to_owned());
        args.push(lang.trim().to_owned());
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_intent_router_maps_commands_and_fallback() {
        assert_eq!(route_voice_transcript("Sleep AI!"), VoiceIntent::SleepAi);
        assert_eq!(
            route_voice_transcript("Translate screen to English."),
            VoiceIntent::TranslateScreen {
                target_lang: Some("english".to_owned())
            }
        );
        assert_eq!(
            route_voice_transcript("Launch AOSP API 36"),
            VoiceIntent::LaunchInstance {
                name: "AOSP API 36".to_owned()
            }
        );
        assert_eq!(
            route_voice_transcript("Run macro Daily Login"),
            VoiceIntent::RunMacro {
                name: "Daily Login".to_owned()
            }
        );
        assert_eq!(route_voice_transcript("free ram"), VoiceIntent::FreeRam);
        assert_eq!(
            route_voice_transcript("How do I optimize FPS?"),
            VoiceIntent::GeneralPrompt {
                text: "How do I optimize FPS".to_owned()
            }
        );
    }
}
