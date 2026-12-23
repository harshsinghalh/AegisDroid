import { Bot, ShieldCheck } from "lucide-react";
import { LiquidChromeBadge, LiquidGlassPanel } from "@/components/liquid-glass";
import { useAegisStore, type AiAgentVisualPhase } from "@/store/useAegisStore";

const PHASES: readonly AiAgentVisualPhase[] = ["idle", "thinking", "tool", "streaming", "done"];

export function CopilotView() {
  const aiStatus = useAegisStore((s) => s.aiStatus);
  const aiPhase = useAegisStore((s) => s.aiPhase);
  const setAiPhase = useAegisStore((s) => s.setAiPhase);
  const chatHistory = useAegisStore((s) => s.chatHistory);
  const sleepAiNow = useAegisStore((s) => s.sleepAiNow);
  const requestDemoProposal = useAegisStore((s) => s.requestDemoProposal);

  return (
    <div className="flex flex-1 min-h-0 flex-col p-5 pb-24 gap-4 overflow-y-auto aegis-scroll">
      <header className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="specular-heading text-[22px] font-semibold tracking-tight">
            Local AI Copilot
          </h1>
          <p className="mt-0.5 text-[12.5px] text-[var(--ink-secondary)]">
            Hybrid local runtime: Ollama, LM Studio, Jan, or on-demand llama-server b13642.
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <LiquidChromeBadge tone={aiStatus.state === "Sleeping" ? "emerald" : "violet"}>
            {aiStatus.state === "Sleeping"
              ? `Sleeping (~${aiStatus.estimatedMemoryMb} MB)`
              : aiStatus.state}
          </LiquidChromeBadge>
          <button
            type="button"
            onClick={() => void sleepAiNow()}
            className="h-8 rounded-full border border-[var(--border-hairline)] bg-[var(--bg-elevated)] px-3 text-[11.5px] font-medium hover:bg-[var(--bg-hover)] cursor-pointer"
          >
            Sleep AI
          </button>
        </div>
      </header>

      <LiquidGlassPanel outerRadius={16} padding={18}>
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h2 className="text-[13.5px] font-semibold text-[var(--ink-primary)]">
              Agent Visual Feedback & Confirm Preview
            </h2>
            <p className="text-[11.5px] text-[var(--ink-secondary)]">
              Trigger Sakuga VFX status beats or inspect the 420px word-diff confirmation modal.
            </p>
          </div>
          <div className="flex flex-wrap items-center gap-1.5">
            {PHASES.map((phase) => (
              <button
                key={phase}
                type="button"
                data-testid={`ai-phase-${phase}`}
                aria-pressed={aiPhase === phase}
                onClick={() => setAiPhase(phase)}
                className="h-7 rounded-full border px-2.5 text-[11px] font-mono capitalize cursor-pointer"
                style={{
                  borderColor: aiPhase === phase ? "var(--accent-violet)" : "var(--border-hairline)",
                  backgroundColor: aiPhase === phase ? "rgba(196,155,255,0.14)" : "var(--bg-base)",
                  color: aiPhase === phase ? "var(--accent-violet)" : "var(--ink-secondary)",
                }}
              >
                {phase}
              </button>
            ))}
            <button
              type="button"
              data-testid="open-confirm-modal-btn"
              onClick={requestDemoProposal}
              className="inline-flex h-7 items-center gap-1 rounded-full border border-[var(--border-strong)] bg-[var(--bg-elevated)] px-3 text-[11px] font-medium text-[var(--ink-primary)] hover:bg-[var(--bg-hover)] cursor-pointer ml-1"
            >
              <ShieldCheck size={12} />
              <span>Preview Diff Modal</span>
            </button>
          </div>
        </div>
      </LiquidGlassPanel>

      <LiquidGlassPanel outerRadius={16} padding={18} className="flex-1 min-h-[200px]">
        <h2 className="mb-3 flex items-center gap-1.5 text-[13.5px] font-semibold text-[var(--ink-primary)]">
          <Bot size={15} className="text-[var(--accent-emerald)]" />
          Session Transcript
        </h2>
        {chatHistory.length === 0 ? (
          <p className="text-[12.5px] text-[var(--ink-muted)]">
            Press <kbd className="rounded bg-white/10 px-1.5 py-0.5 font-mono text-[11px]">Ctrl+Space</kbd> to toggle the floating AI bar below and send a local prompt.
          </p>
        ) : (
          <div className="grid gap-2.5">
            {chatHistory.map((msg) => (
              <div
                key={msg.id}
                className="rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-base)]/75 px-3.5 py-2.5 text-[12.5px]"
              >
                <div className="mb-1 flex items-center justify-between font-mono text-[10.5px] text-[var(--ink-muted)]">
                  <span>{msg.role === "user" ? "You" : "AegisDroid"}</span>
                  <span>{msg.mode}</span>
                </div>
                <p className="leading-relaxed text-[var(--ink-primary)]">{msg.text}</p>
              </div>
            ))}
          </div>
        )}
      </LiquidGlassPanel>
    </div>
  );
}
