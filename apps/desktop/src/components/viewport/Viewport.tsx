import {
  Activity,
  Cpu,
  Gamepad2,
  HardDriveDownload,
  Languages,
  Play,
  ShieldAlert,
} from "lucide-react";
import { LiquidChromeBadge, LiquidGlassPanel } from "@/components/liquid-glass";
import { useAegisStore } from "@/store/useAegisStore";
import { ApkDropzone } from "./ApkDropzone";
import { KeymapHudOverlay } from "./KeymapHudOverlay";
import { OcrTranslatorOverlay } from "./OcrTranslatorOverlay";

/**
 * Honest architectural viewport card.
 * Explicitly displays "Awaiting WHPX guest" when disconnected — never fakes Android gameplay or FPS.
 */
export function Viewport() {
  const preflight = useAegisStore((s) => s.preflight);
  const instances = useAegisStore((s) => s.instances);
  const selectedInstanceId = useAegisStore((s) => s.selectedInstanceId);
  const telemetry = useAegisStore((s) => s.telemetry);
  const keymapHudVisible = useAegisStore((s) => s.keymapHudVisible);
  const ocrOverlayVisible = useAegisStore((s) => s.ocrOverlayVisible);
  const toggleKeymapHud = useAegisStore((s) => s.toggleKeymapHud);
  const toggleOcrOverlay = useAegisStore((s) => s.toggleOcrOverlay);
  const requestStartInstance = useAegisStore((s) => s.requestStartInstance);
  const setOnboardingOpen = useAegisStore((s) => s.setOnboardingOpen);
  const queuedPackages = useAegisStore((s) => s.queuedPackages);
  const glassTier = useAegisStore((s) => s.glassTier);

  const selected = instances.find((i) => i.id === selectedInstanceId) ?? instances[0] ?? null;

  return (
    <ApkDropzone>
      <div className="flex flex-1 min-h-0 flex-col p-5 pb-24 gap-4 overflow-y-auto aegis-scroll">
        {/* Top architectural header bar */}
        <header className="flex flex-wrap items-center justify-between gap-3">
          <div className="min-w-0">
            <h1 className="specular-heading text-[22px] font-semibold tracking-tight leading-tight">
              {selected ? selected.name : "Android Viewport"}
            </h1>
            <p className="mt-0.5 text-[12.5px] text-[var(--ink-secondary)]">
              {preflight.runtimeMode === "mock-ui-preview"
                ? "Desktop shell UI verification — awaiting Windows WHPX host"
                : preflight.state}
            </p>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <LiquidChromeBadge tone={preflight.whpxPresent ? "emerald" : "warn"}>
              {preflight.whpxPresent ? "WHPX ready" : "Awaiting WHPX"}
            </LiquidChromeBadge>

            <button
              type="button"
              onClick={toggleKeymapHud}
              aria-pressed={keymapHudVisible}
              data-testid="toggle-keymap-hud-btn"
              className="inline-flex h-8 items-center gap-1.5 rounded-full border px-3 text-[12px] font-medium whitespace-nowrap transition-colors cursor-pointer"
              style={{
                borderColor: keymapHudVisible ? "var(--accent-emerald)" : "var(--border-hairline)",
                backgroundColor: keymapHudVisible ? "var(--accent-emerald-soft)" : "var(--bg-elevated)",
                color: keymapHudVisible ? "var(--accent-emerald)" : "var(--ink-primary)",
              }}
            >
              <Gamepad2 size={13.5} />
              <span>Keymap HUD</span>
            </button>

            <button
              type="button"
              onClick={toggleOcrOverlay}
              aria-pressed={ocrOverlayVisible}
              data-testid="toggle-ocr-btn"
              className="inline-flex h-8 items-center gap-1.5 rounded-full border px-3 text-[12px] font-medium whitespace-nowrap transition-colors cursor-pointer"
              style={{
                borderColor: ocrOverlayVisible ? "var(--accent-cyan)" : "var(--border-hairline)",
                backgroundColor: ocrOverlayVisible ? "rgba(123,240,255,0.12)" : "var(--bg-elevated)",
                color: ocrOverlayVisible ? "var(--accent-cyan)" : "var(--ink-primary)",
              }}
            >
              <Languages size={13.5} />
              <span>OCR</span>
            </button>

            <button
              type="button"
              data-testid="open-onboarding-btn"
              onClick={() => setOnboardingOpen(true)}
              className="inline-flex h-8 items-center gap-1.5 rounded-full border border-[var(--border-hairline)] bg-[var(--bg-elevated)] px-3 text-[12px] font-medium whitespace-nowrap text-[var(--ink-primary)] hover:bg-[var(--bg-hover)] transition-colors cursor-pointer"
            >
              <HardDriveDownload size={13.5} />
              <span>Guest Images</span>
            </button>
          </div>
        </header>

        {/* Honest Architectural Viewport Stage */}
        <LiquidGlassPanel
          outerRadius={18}
          className="relative flex-1 min-h-[280px] flex flex-col overflow-hidden"
          contentClassName="flex flex-1 flex-col justify-between min-h-0"
          data-testid="viewport-stage"
        >
          <KeymapHudOverlay />
          <OcrTranslatorOverlay />

          <div className="flex flex-1 min-h-[260px] flex-col items-center justify-center px-6 py-10 text-center">
            <div className="mb-4 flex h-12 w-12 items-center justify-center rounded-2xl border border-[var(--border-hairline)] bg-[var(--bg-base)]/80">
              <ShieldAlert size={22} className="text-[var(--accent-warn)]" strokeWidth={1.7} />
            </div>
            <h2 className="text-[16px] font-semibold tracking-tight text-[var(--ink-primary)]">
              Awaiting WHPX guest
            </h2>
            <p className="mt-2 max-w-[460px] text-[13px] leading-relaxed text-[var(--ink-secondary)]">
              {preflight.remediation ??
                "No live Android guest surface is connected to this desktop shell."}
            </p>

            <div className="mt-5 flex flex-wrap items-center justify-center gap-2.5">
              <button
                type="button"
                onClick={() => selected && void requestStartInstance(selected.id)}
                className="inline-flex h-9 items-center gap-2 rounded-full border border-[var(--border-strong)] bg-[var(--bg-elevated)] px-4 text-[12.5px] font-medium text-[var(--ink-primary)] hover:bg-[var(--bg-hover)] transition-colors cursor-pointer"
              >
                <Play size={13.5} className="text-[var(--accent-emerald)]" />
                <span>Launch {selected?.name ?? "Instance"}</span>
              </button>
              <span className="font-mono text-[11px] text-[var(--ink-muted)]">
                Glass tier: <strong className="text-[var(--ink-primary)]">{glassTier}</strong> · Drop .apk/.xapk/.apkm here
              </span>
            </div>
          </div>

          {/* Honest bottom telemetry rail */}
          <div className="flex flex-wrap items-center justify-between gap-4 border-t border-[var(--border-hairline)] bg-[var(--bg-base)]/45 px-5 py-3 text-[11.5px]">
            <div className="flex flex-wrap items-center gap-5">
              <div className="flex items-center gap-2">
                <Activity size={13} className="text-[var(--ink-muted)]" />
                <span className="text-[var(--ink-muted)]">Frame pacing</span>
                <span className="font-mono tabular-nums text-[var(--ink-primary)]">
                  {telemetry.fpsAvg !== null ? `${telemetry.fpsAvg.toFixed(1)} FPS` : "Pending WHPX"}
                </span>
              </div>
              <div className="flex items-center gap-2">
                <Cpu size={13} className="text-[var(--ink-muted)]" />
                <span className="text-[var(--ink-muted)]">Profile</span>
                <span className="font-mono tabular-nums text-[var(--ink-primary)]">
                  {selected ? `${selected.vcpus} vCPU · ${selected.memoryMb} MB · ${selected.resolutionWidth}×${selected.resolutionHeight}` : "—"}
                </span>
              </div>
            </div>

            {/* Frame-pacer sparkline slot */}
            <div className="flex items-center gap-2">
              <div
                className="flex h-5 w-28 items-center justify-center rounded border border-[var(--border-hairline)] bg-[var(--bg-base)]/60 font-mono text-[10px] text-[var(--ink-muted)]"
                aria-label="Frame-pacer sparkline pending WHPX"
              >
                Pending WHPX
              </div>
            </div>
          </div>
        </LiquidGlassPanel>

        {/* Queued package drop feedback */}
        {queuedPackages.length > 0 && (
          <LiquidGlassPanel outerRadius={14} padding={12}>
            <div className="flex items-center justify-between text-[12px]">
              <span className="font-medium text-[var(--ink-primary)]">
                Queued sideload inspection ({queuedPackages.length})
              </span>
              <span className="font-mono text-[11px] text-[var(--ink-secondary)]">
                {queuedPackages[0].fileName} · {queuedPackages[0].sha256.slice(0, 12)}…
              </span>
            </div>
          </LiquidGlassPanel>
        )}
      </div>
    </ApkDropzone>
  );
}
