import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { ChevronDown, Eye, Mic, MicOff, Sparkles, X } from "lucide-react";
import { useAegisStore } from "@/store/useAegisStore";
import type { AiMode } from "@/types/ipc";
import { LivingGlowVoiceWave } from "./LivingGlowVoiceWave";
import { MetallicGlassSendButton } from "./MetallicGlassSendButton";

const AI_MODES: ReadonlyArray<{ id: AiMode; label: string }> = [
  { id: "Auto", label: "Auto" },
  { id: "LocalGguf", label: "Local GGUF" },
  { id: "VisionAgent", label: "Vision Agent" },
  { id: "FastMacro", label: "Fast Macro" },
];

/**
 * Floating bottom-center collapsible AI Prompt & Living Glow Voice Bar.
 * Toggled by Ctrl+Space (with compact restore pill when collapsed).
 */
export function AiPromptBar() {
  const aiBarOpen = useAegisStore((s) => s.aiBarOpen);
  const toggleAiBar = useAegisStore((s) => s.toggleAiBar);
  const screenLiveEnabled = useAegisStore((s) => s.screenLiveEnabled);
  const toggleScreenLive = useAegisStore((s) => s.toggleScreenLive);
  const aiConfig = useAegisStore((s) => s.aiConfig);
  const aiStatus = useAegisStore((s) => s.aiStatus);
  const setAiMode = useAegisStore((s) => s.setAiMode);
  const submitAiPrompt = useAegisStore((s) => s.submitAiPrompt);

  const [prompt, setPrompt] = useState("");
  const [voiceActive, setVoiceActive] = useState(false);
  const [micHint, setMicHint] = useState<string | null>(null);
  const [modeMenuOpen, setModeMenuOpen] = useState(false);
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const recognitionRef = useRef<SpeechRecognitionLike | null>(null);

  useEffect(() => {
    const onKeyDown = (ev: globalThis.KeyboardEvent) => {
      if (ev.ctrlKey && (ev.code === "Space" || ev.key === " ")) {
        ev.preventDefault();
        toggleAiBar();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [toggleAiBar]);

  useEffect(() => {
    if (aiBarOpen) {
      textareaRef.current?.focus();
    }
  }, [aiBarOpen]);

  useEffect(() => {
    const el = textareaRef.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${Math.min(112, Math.max(24, el.scrollHeight))}px`;
  }, [prompt]);

  const stopSpeech = () => {
    try {
      recognitionRef.current?.stop();
    } catch {
      // ignore stop errors
    }
    recognitionRef.current = null;
  };

  const toggleVoice = () => {
    if (voiceActive) {
      setVoiceActive(false);
      stopSpeech();
      return;
    }
    setMicHint(null);
    setVoiceActive(true);

    const SpeechCtor = window.SpeechRecognition || window.webkitSpeechRecognition;
    if (SpeechCtor) {
      try {
        const rec = new SpeechCtor();
        rec.continuous = false;
        rec.interimResults = true;
        rec.lang = "en-US";
        rec.onresult = (ev) => {
          let transcript = "";
          for (let i = ev.resultIndex; i < ev.results.length; i++) {
            transcript += ev.results[i][0]?.transcript ?? "";
          }
          if (transcript) setPrompt(transcript);
        };
        rec.onerror = () => {
          setMicHint("Web Speech unavailable; type or enable whisper.cpp sidecar.");
        };
        rec.onend = () => {
          recognitionRef.current = null;
        };
        recognitionRef.current = rec;
        rec.start();
      } catch {
        setMicHint("Voice capture fallback active. Ready for local whisper.cpp.");
      }
    } else {
      setMicHint(
        aiConfig.voiceProvider === "WhisperCpp"
          ? "Using whisper.cpp b4938 contract (install under Settings -> Local AI)."
          : "Web Speech API unavailable here; install optional whisper.cpp b4938.",
      );
    }
  };

  const handleSend = () => {
    if (!prompt.trim()) return;
    submitAiPrompt(prompt);
    setPrompt("");
    setModeMenuOpen(false);
  };

  const handleKeyDown = (ev: KeyboardEvent<HTMLTextAreaElement>) => {
    if (ev.key === "Enter" && !ev.shiftKey) {
      ev.preventDefault();
      handleSend();
    }
  };

  const currentModeLabel =
    AI_MODES.find((m) => m.id === aiConfig.mode)?.label ?? "Auto";

  if (!aiBarOpen) {
    return (
      <div className="pointer-events-none fixed bottom-4 inset-x-0 flex justify-center z-50">
        <button
          type="button"
          onClick={toggleAiBar}
          data-testid="ai-bar-restore-pill"
          className="pointer-events-auto aegis-ai-capsule flex items-center gap-2 px-4 py-2 text-[12px] font-medium text-[var(--ink-primary)] cursor-pointer hover:brightness-110 transition"
        >
          <Sparkles size={13} className="text-[var(--accent-emerald)]" />
          <span>AI Bar</span>
          <kbd className="rounded bg-white/10 px-1.5 py-0.5 font-mono text-[10px] text-[var(--ink-secondary)]">
            Ctrl+Space
          </kbd>
        </button>
      </div>
    );
  }

  return (
    <div className="pointer-events-none fixed bottom-4 left-0 right-0 flex flex-col items-center px-4 z-50">
      {micHint && (
        <div
          role="status"
          className="pointer-events-auto mb-2 flex items-center gap-2 rounded-full border border-[var(--border-hairline)] bg-[var(--bg-elevated)] px-3 py-1 text-[11px] text-[var(--ink-secondary)]"
        >
          <span>{micHint}</span>
          <button
            type="button"
            aria-label="Dismiss voice notice"
            onClick={() => setMicHint(null)}
            className="text-[var(--ink-muted)] hover:text-[var(--ink-primary)] cursor-pointer"
          >
            <X size={12} />
          </button>
        </div>
      )}

      <div
        data-testid="ai-prompt-bar"
        className="pointer-events-auto aegis-ai-capsule relative w-full max-w-[700px]"
      >
        {/* Living Glow Voice Wave strictly clipped along bottom perimeter */}
        <div
          aria-hidden="true"
          className="pointer-events-none absolute inset-0 overflow-hidden rounded-[24px]"
        >
          <LivingGlowVoiceWave
            active={voiceActive}
            onMicError={(msg) => setMicHint(msg)}
          />
        </div>

        <div className="relative z-[1] flex items-end gap-2 px-3 py-2">
          {/* Screen Live context chip */}
          <button
            type="button"
            onClick={toggleScreenLive}
            aria-pressed={screenLiveEnabled}
            className="mb-1 flex h-8 shrink-0 items-center gap-1.5 rounded-full px-2.5 text-[11.5px] font-medium whitespace-nowrap transition-colors cursor-pointer"
            style={{
              backgroundColor: screenLiveEnabled
                ? "var(--accent-emerald-soft)"
                : "rgba(255,255,255,0.05)",
              color: screenLiveEnabled
                ? "var(--accent-emerald)"
                : "var(--ink-secondary)",
              border: "1px solid var(--border-hairline)",
            }}
            title="Attach live Android viewport context"
          >
            <Eye size={13} strokeWidth={1.8} />
            <span>Screen Live</span>
          </button>

          {/* Auto-growing prompt input */}
          <textarea
            ref={textareaRef}
            rows={1}
            value={prompt}
            onChange={(e) => setPrompt(e.target.value)}
            onKeyDown={handleKeyDown}
            placeholder={
              aiStatus.state === "Sleeping"
                ? "Ask local copilot, generate keymap, or translate screen..."
                : "Message AegisDroid copilot..."
            }
            aria-label="AI prompt"
            data-testid="ai-prompt-input"
            className="mb-1 min-h-[24px] max-h-[112px] flex-1 resize-none bg-transparent py-1 text-[13.5px] leading-6 text-[var(--ink-primary)] placeholder:text-[var(--ink-muted)] outline-none"
          />

          {/* Living Glow Voice Input toggle */}
          <button
            type="button"
            onClick={toggleVoice}
            aria-label={voiceActive ? "Stop voice input" : "Start voice input"}
            aria-pressed={voiceActive}
            data-testid="voice-toggle-btn"
            className="mb-0.5 flex h-9 w-9 shrink-0 items-center justify-center rounded-full border transition-colors cursor-pointer"
            style={{
              borderColor: voiceActive
                ? "var(--accent-emerald)"
                : "var(--border-hairline)",
              backgroundColor: voiceActive
                ? "var(--accent-emerald-soft)"
                : "rgba(255,255,255,0.04)",
              color: voiceActive
                ? "var(--accent-emerald)"
                : "var(--ink-secondary)",
            }}
            title={
              aiConfig.voiceProvider === "WhisperCpp"
                ? "Voice input (whisper.cpp b4938)"
                : "Voice input (Web Speech fallback)"
            }
          >
            {voiceActive ? <MicOff size={15} /> : <Mic size={15} />}
          </button>

          {/* Mode / Model selector pill */}
          <div className="relative mb-0.5 shrink-0">
            <button
              type="button"
              onClick={() => setModeMenuOpen((v) => !v)}
              aria-haspopup="listbox"
              aria-expanded={modeMenuOpen}
              data-testid="ai-mode-pill"
              className="flex h-9 items-center gap-1 rounded-full border border-[var(--border-hairline)] bg-white/[0.04] px-3 text-[11.5px] font-medium whitespace-nowrap text-[var(--ink-primary)] hover:bg-white/[0.08] transition-colors cursor-pointer"
            >
              <span>{currentModeLabel}</span>
              <ChevronDown size={12} className="opacity-70" />
            </button>

            {modeMenuOpen && (
              <div
                role="listbox"
                aria-label="AI mode"
                className="absolute bottom-full right-0 mb-2 z-[60] w-36 rounded-xl border border-[var(--border-strong)] bg-[var(--bg-elevated)] p-1 shadow-xl"
              >
                {AI_MODES.map((m) => (
                  <button
                    key={m.id}
                    type="button"
                    role="option"
                    aria-selected={aiConfig.mode === m.id}
                    onClick={() => {
                      setAiMode(m.id);
                      setModeMenuOpen(false);
                    }}
                    className="flex w-full items-center justify-between rounded-lg px-2.5 py-1.5 text-[12px] cursor-pointer hover:bg-[var(--bg-hover)]"
                    style={{
                      color:
                        aiConfig.mode === m.id
                          ? "var(--accent-emerald)"
                          : "var(--ink-primary)",
                    }}
                  >
                    <span>{m.label}</span>
                  </button>
                ))}
              </div>
            )}
          </div>

          {/* Exact Metallic Liquid-Glass Send Control */}
          <MetallicGlassSendButton
            onSend={handleSend}
            disabled={false}
            ariaLabel="Send AI prompt"
          />
        </div>
      </div>
    </div>
  );
}
