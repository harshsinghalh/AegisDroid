import { useState, type ChangeEvent } from "react";
import {
  Activity,
  Bot,
  Moon,
  ShieldCheck,
  Sliders,
  Sparkles,
  Sun,
  Upload,
} from "lucide-react";
import { LiquidChromeBadge, LiquidGlassPanel, glassFilterBudget } from "@/components/liquid-glass";
import { useAegisStore } from "@/store/useAegisStore";
import {
  IDLE_UNLOAD_PRESETS,
  type IdleUnloadMinutes,
  type SakugaMode,
} from "@/types/ipc";

function formatIdleLabel(minutes: IdleUnloadMinutes): string {
  if (minutes < 60) return `${minutes} min`;
  if (minutes === 60) return "1 hour";
  return `${minutes / 60} hours`;
}

function formatBytesMb(bytes: number): string {
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

/**
 * Unified Settings panel covering:
 * - Appearance (Obsidian / Adaptive Light + Sakuga VFX off|subtle|expressive + Liquid Glass tier)
 * - Local AI (Ollama :11434, LM Studio :1234, Jan :1337, custom URL, pinned b13642/b4938 sidecars,
 *   idle unload [5,15,30,60,240] default 15m, instant Sleep AI button)
 * - ARM Bridge opt-in empty slot (zero hardcoded proprietary URLs or blobs, SHA-256 validation)
 * - Benchmarks (honest latest.json schema)
 */
export function SettingsView() {
  const settingsTab = useAegisStore((s) => s.settingsTab);
  const setSettingsTab = useAegisStore((s) => s.setSettingsTab);
  const theme = useAegisStore((s) => s.theme);
  const setTheme = useAegisStore((s) => s.setTheme);
  const sakugaMode = useAegisStore((s) => s.sakugaMode);
  const setSakugaMode = useAegisStore((s) => s.setSakugaMode);
  const glassTier = useAegisStore((s) => s.glassTier);
  const reducedMotion = useAegisStore((s) => s.reducedMotion);

  const aiConfig = useAegisStore((s) => s.aiConfig);
  const aiStatus = useAegisStore((s) => s.aiStatus);
  const aiEndpoints = useAegisStore((s) => s.aiEndpoints);
  const sidecars = useAegisStore((s) => s.sidecars);
  const setAiCustomUrl = useAegisStore((s) => s.setAiCustomUrl);
  const setAiIdleUnloadMinutes = useAegisStore((s) => s.setAiIdleUnloadMinutes);
  const setAiVoiceProvider = useAegisStore((s) => s.setAiVoiceProvider);
  const sleepAiNow = useAegisStore((s) => s.sleepAiNow);

  const armBridge = useAegisStore((s) => s.armBridge);
  const importArmBridgeUrl = useAegisStore((s) => s.importArmBridgeUrl);
  const clearArmBridgeError = useAegisStore((s) => s.clearArmBridgeError);
  const benchmarks = useAegisStore((s) => s.benchmarks);
  const pushToast = useAegisStore((s) => s.pushToast);

  const [armUrl, setArmUrl] = useState("");
  const [armSha256, setArmSha256] = useState("");
  const [selectedLocalArchive, setSelectedLocalArchive] = useState<string | null>(null);

  const handleLocalArchivePick = (ev: ChangeEvent<HTMLInputElement>) => {
    const file = ev.target.files?.[0];
    if (!file) return;
    setSelectedLocalArchive(file.name);
    pushToast({
      tone: "info",
      title: "Archive selected locally",
      detail: `${file.name} — enter expected SHA-256 and run on Tauri Windows host to verify.`,
    });
  };

  return (
    <div className="flex flex-1 min-h-0 flex-col p-5 pb-24 gap-4 overflow-y-auto aegis-scroll">
      <header className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="specular-heading text-[22px] font-semibold tracking-tight">
            Settings
          </h1>
          <p className="mt-0.5 text-[12.5px] text-[var(--ink-secondary)]">
            Local-only preferences. Zero accounts, zero telemetry.
          </p>
        </div>

        <div className="flex flex-wrap gap-1.5 rounded-full border border-[var(--border-hairline)] bg-[var(--bg-elevated)] p-1">
          {[
            { id: "appearance" as const, label: "Appearance", icon: Sliders },
            { id: "ai" as const, label: "Local AI", icon: Bot },
            { id: "arm" as const, label: "ARM Bridge", icon: ShieldCheck },
            { id: "benchmarks" as const, label: "Benchmarks", icon: Activity },
          ].map(({ id, label, icon: Icon }) => {
            const active = settingsTab === id;
            return (
              <button
                key={id}
                type="button"
                data-testid={`settings-tab-${id}`}
                onClick={() => setSettingsTab(id)}
                className="inline-flex h-7 items-center gap-1.5 rounded-full px-3 text-[12px] font-medium whitespace-nowrap transition-colors cursor-pointer"
                style={{
                  backgroundColor: active ? "var(--bg-active)" : "transparent",
                  color: active ? "var(--ink-primary)" : "var(--ink-secondary)",
                }}
              >
                <Icon size={13} />
                <span>{label}</span>
              </button>
            );
          })}
        </div>
      </header>

      {/* Appearance & Motion */}
      {settingsTab === "appearance" && (
        <div className="grid gap-4 max-w-[780px]">
          <LiquidGlassPanel outerRadius={16} padding={18}>
            <div className="flex flex-wrap items-center justify-between gap-4">
              <div>
                <h2 className="text-[14px] font-semibold text-[var(--ink-primary)]">Theme</h2>
                <p className="mt-0.5 text-[12px] text-[var(--ink-secondary)]">
                  Deep Obsidian default or Adaptive Light glass surface.
                </p>
              </div>
              <div className="flex gap-2">
                <button
                  type="button"
                  data-testid="theme-dark-btn"
                  aria-pressed={theme === "dark"}
                  onClick={() => setTheme("dark")}
                  className="inline-flex h-9 items-center gap-1.5 rounded-lg border px-3 text-[12.5px] font-medium cursor-pointer"
                  style={{
                    borderColor: theme === "dark" ? "var(--accent-emerald)" : "var(--border-hairline)",
                    backgroundColor: theme === "dark" ? "var(--accent-emerald-soft)" : "var(--bg-base)",
                    color: theme === "dark" ? "var(--accent-emerald)" : "var(--ink-primary)",
                  }}
                >
                  <Moon size={14} /> Obsidian
                </button>
                <button
                  type="button"
                  data-testid="theme-light-btn"
                  aria-pressed={theme === "light"}
                  onClick={() => setTheme("light")}
                  className="inline-flex h-9 items-center gap-1.5 rounded-lg border px-3 text-[12.5px] font-medium cursor-pointer"
                  style={{
                    borderColor: theme === "light" ? "var(--accent-emerald)" : "var(--border-hairline)",
                    backgroundColor: theme === "light" ? "var(--accent-emerald-soft)" : "var(--bg-base)",
                    color: theme === "light" ? "var(--accent-emerald)" : "var(--ink-primary)",
                  }}
                >
                  <Sun size={14} /> Light
                </button>
              </div>
            </div>
          </LiquidGlassPanel>

          <LiquidGlassPanel outerRadius={16} padding={18}>
            <div className="flex flex-wrap items-center justify-between gap-4">
              <div>
                <h2 className="flex items-center gap-1.5 text-[14px] font-semibold text-[var(--ink-primary)]">
                  <Sparkles size={14} className="text-[var(--accent-violet)]" />
                  Sakuga VFX
                </h2>
                <p className="mt-0.5 text-[12px] text-[var(--ink-secondary)]">
                  Scoped top canvas overlay. Respects OS prefers-reduced-motion ({reducedMotion ? "reduced" : "normal"}).
                </p>
              </div>
              <div className="flex gap-1.5 rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-base)] p-1">
                {(["off", "subtle", "expressive"] as SakugaMode[]).map((m) => (
                  <button
                    key={m}
                    type="button"
                    data-testid={`sakuga-mode-${m}`}
                    aria-pressed={sakugaMode === m}
                    onClick={() => setSakugaMode(m)}
                    className="h-7 rounded-md px-3 text-[12px] font-medium capitalize cursor-pointer"
                    style={{
                      backgroundColor: sakugaMode === m ? "var(--bg-active)" : "transparent",
                      color: sakugaMode === m ? "var(--ink-primary)" : "var(--ink-secondary)",
                    }}
                  >
                    {m}
                  </button>
                ))}
              </div>
            </div>
          </LiquidGlassPanel>

          <LiquidGlassPanel outerRadius={16} padding={18}>
            <div className="flex flex-wrap items-center justify-between gap-4">
              <div>
                <h2 className="text-[14px] font-semibold text-[var(--ink-primary)]">
                  Liquid Glass Optical Budget
                </h2>
                <p className="mt-0.5 text-[12px] text-[var(--ink-secondary)]">
                  Automatic fallback ladder protects Android frame pacing (&lt;= 1.5 ms/frame cap).
                </p>
              </div>
              <div className="flex items-center gap-2">
                <LiquidChromeBadge tone={glassTier === "webgpu" ? "emerald" : glassTier === "css" ? "platinum" : "warn"}>
                  Tier: {glassTier}
                </LiquidChromeBadge>
                <button
                  type="button"
                  onClick={() => glassFilterBudget.reset("css")}
                  className="h-8 rounded-lg border border-[var(--border-hairline)] px-2.5 text-[11.5px] text-[var(--ink-secondary)] hover:text-[var(--ink-primary)] cursor-pointer"
                >
                  Reset tier
                </button>
              </div>
            </div>
          </LiquidGlassPanel>
        </div>
      )}

      {/* Local AI Settings */}
      {settingsTab === "ai" && (
        <div className="grid gap-4 max-w-[820px]">
          <LiquidGlassPanel outerRadius={16} padding={18}>
            <div className="flex flex-wrap items-center justify-between gap-4">
              <div>
                <h2 className="text-[14px] font-semibold text-[var(--ink-primary)]">
                  Runtime Memory & Sleep Control
                </h2>
                <p className="mt-0.5 text-[12px] text-[var(--ink-secondary)]">
                  Unloads local models automatically after idle timeout so gaming gets full RAM/VRAM.
                </p>
              </div>
              <div className="flex flex-wrap items-center gap-2.5">
                <span data-testid="ai-status-badge">
                  <LiquidChromeBadge tone={aiStatus.state === "Sleeping" ? "emerald" : "violet"}>
                    {aiStatus.state === "Sleeping"
                      ? `Sleeping (~${aiStatus.estimatedMemoryMb} MB)`
                      : `${aiStatus.state} (${aiStatus.estimatedMemoryMb} MB)`}
                  </LiquidChromeBadge>
                </span>
                <button
                  type="button"
                  data-testid="sleep-ai-btn"
                  onClick={() => void sleepAiNow()}
                  className="h-9 rounded-lg border border-[var(--border-strong)] bg-[var(--bg-base)] px-3.5 text-[12px] font-semibold text-[var(--ink-primary)] hover:bg-[var(--bg-hover)] cursor-pointer"
                >
                  Sleep AI / Free AI VRAM/RAM Now
                </button>
              </div>
            </div>

            <div className="mt-4 flex flex-wrap items-center justify-between gap-4 border-t border-[var(--border-hairline)] pt-4">
              <label
                htmlFor="idle-unload-select"
                className="text-[12.5px] font-medium text-[var(--ink-primary)]"
              >
                Free memory after (idle auto-unload)
              </label>
              <select
                id="idle-unload-select"
                data-testid="idle-unload-select"
                value={aiConfig.idleUnloadMinutes}
                onChange={(e) => setAiIdleUnloadMinutes(Number(e.target.value) as IdleUnloadMinutes)}
                className="h-9 rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-base)] px-3 font-mono text-[12px] text-[var(--ink-primary)] outline-none"
              >
                {IDLE_UNLOAD_PRESETS.map((m) => (
                  <option key={m} value={m}>
                    {formatIdleLabel(m)}
                  </option>
                ))}
              </select>
            </div>
          </LiquidGlassPanel>

          <LiquidGlassPanel outerRadius={16} padding={18}>
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div>
                <h2 className="text-[14px] font-semibold text-[var(--ink-primary)]">
                  Local OpenAI-Compatible Endpoints
                </h2>
                <p className="mt-0.5 text-[12px] text-[var(--ink-secondary)]">
                  Loopback-only by default. Remote endpoints require explicit opt-in.
                </p>
              </div>
              <button
                type="button"
                data-testid="refresh-endpoints-btn"
                onClick={() => void useAegisStore.getState().refreshAiEndpoints()}
                className="h-8 rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-base)] px-3 text-[11.5px] font-medium text-[var(--ink-primary)] hover:bg-[var(--bg-hover)] cursor-pointer"
              >
                Refresh
              </button>
            </div>
            <div className="mt-3 grid gap-2">
              {aiEndpoints.map((ep) => (
                <div
                  key={ep.id}
                  className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-base)]/70 px-3.5 py-2.5 text-[12px]"
                >
                  <div>
                    <span className="font-medium text-[var(--ink-primary)]">{ep.label}</span>
                    <span className="ml-2 font-mono text-[11px] text-[var(--ink-muted)]">{ep.url}</span>
                  </div>
                  <LiquidChromeBadge tone={ep.reachable ? "emerald" : "muted"}>
                    {ep.reachable ? "Connected" : "Offline"}
                  </LiquidChromeBadge>
                </div>
              ))}
            </div>

            <div className="mt-3">
              <label className="block text-[11.5px] font-medium text-[var(--ink-secondary)] mb-1">
                Custom loopback URL
              </label>
              <input
                type="url"
                value={aiConfig.customUrl}
                onChange={(e) => setAiCustomUrl(e.target.value)}
                placeholder="http://127.0.0.1:8080/v1"
                className="h-9 w-full rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-base)] px-3 font-mono text-[12px] text-[var(--ink-primary)] outline-none focus:border-[var(--accent-cyan)]"
              />
            </div>

            <div className="mt-4 flex flex-wrap items-center justify-between gap-3 border-t border-[var(--border-hairline)] pt-3">
              <span className="text-[12px] font-medium text-[var(--ink-primary)]">
                Voice transcription provider
              </span>
              <div className="flex gap-1.5">
                {(["WebSpeech", "WhisperCpp"] as const).map((vp) => (
                  <button
                    key={vp}
                    type="button"
                    aria-pressed={aiConfig.voiceProvider === vp}
                    onClick={() => setAiVoiceProvider(vp)}
                    className="h-8 rounded-lg border px-3 text-[11.5px] font-medium cursor-pointer"
                    style={{
                      borderColor: aiConfig.voiceProvider === vp ? "var(--accent-emerald)" : "var(--border-hairline)",
                      backgroundColor: aiConfig.voiceProvider === vp ? "var(--accent-emerald-soft)" : "var(--bg-base)",
                      color: aiConfig.voiceProvider === vp ? "var(--accent-emerald)" : "var(--ink-secondary)",
                    }}
                  >
                    {vp === "WebSpeech" ? "Web Speech (fallback)" : "whisper.cpp (b4938)"}
                  </button>
                ))}
              </div>
            </div>
          </LiquidGlassPanel>

          <LiquidGlassPanel outerRadius={16} padding={18}>
            <h2 className="text-[14px] font-semibold text-[var(--ink-primary)]">
              Optional On-Demand Sidecars
            </h2>
            <p className="mt-0.5 text-[12px] text-[var(--ink-secondary)]">
              Not bundled in the installer. Downloads verify upstream SHA-256 digests.
            </p>
            <div className="mt-3 grid gap-2.5">
              {sidecars.map((sc) => (
                <div
                  key={sc.id}
                  className="rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-base)]/70 p-3 text-[12px]"
                >
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <span className="font-semibold text-[var(--ink-primary)]">
                      {sc.name} · <span className="font-mono text-[var(--accent-cyan)]">{sc.tag}</span>
                    </span>
                    <div className="flex items-center gap-2">
                      <span className="font-mono text-[11px] tabular-nums text-[var(--ink-muted)]">
                        {formatBytesMb(sc.sizeBytes)}
                      </span>
                      {sc.installed && sc.verified ? (
                        <LiquidChromeBadge tone="emerald">Verified</LiquidChromeBadge>
                      ) : (
                        <button
                          type="button"
                          data-testid={`download-sidecar-${sc.id}`}
                          onClick={() => void useAegisStore.getState().downloadSidecar(sc.id)}
                          className="h-7 rounded-lg border border-[var(--border-strong)] bg-[var(--bg-elevated)] px-2.5 text-[11px] font-medium text-[var(--ink-primary)] hover:bg-[var(--bg-hover)] cursor-pointer"
                        >
                          Download &amp; Verify
                        </button>
                      )}
                    </div>
                  </div>
                  <p className="mt-1 text-[11.5px] text-[var(--ink-secondary)]">{sc.note}</p>
                  <p className="mt-1 font-mono text-[10.5px] text-[var(--ink-muted)] break-all">
                    SHA-256: {sc.sha256}
                  </p>
                </div>
              ))}
            </div>
          </LiquidGlassPanel>
        </div>
      )}

      {/* ARM Bridge Opt-In Empty Slot */}
      {settingsTab === "arm" && (
        <div className="grid gap-4 max-w-[780px]">
          <LiquidGlassPanel outerRadius={16} padding={18} data-testid="arm-bridge-panel">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div>
                <h2 className="text-[14px] font-semibold text-[var(--ink-primary)]">
                  ARM64 → x86_64 Translation Bridge (Opt-In Slot)
                </h2>
                <p className="mt-0.5 text-[12px] text-[var(--ink-secondary)]">
                  Empty by default. AegisDroid ships zero proprietary translation blobs and zero hardcoded third-party mirrors.
                </p>
              </div>
              <LiquidChromeBadge tone={armBridge.installed ? "emerald" : "muted"}>
                {armBridge.installed ? "Verified" : "Empty slot"}
              </LiquidChromeBadge>
            </div>

            {armBridge.error && (
              <div
                role="alert"
                data-testid="arm-bridge-error"
                className="mt-3 rounded-xl border border-[var(--accent-danger)]/40 bg-[var(--accent-danger-soft)] px-3.5 py-2.5 text-[12px] text-[var(--accent-danger)]"
              >
                {armBridge.error}
              </div>
            )}

            <div className="mt-4 grid gap-3">
              <div>
                <label className="block text-[11.5px] font-medium text-[var(--ink-secondary)] mb-1">
                  Local archive picker (optional)
                </label>
                <label className="inline-flex h-9 items-center gap-2 rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-base)] px-3 text-[12px] text-[var(--ink-primary)] hover:bg-[var(--bg-hover)] cursor-pointer">
                  <Upload size={13.5} />
                  <span>{selectedLocalArchive ?? "Choose local archive (.zip / .tar.gz)"}</span>
                  <input
                    type="file"
                    accept=".zip,.tar,.gz,.tgz"
                    onChange={handleLocalArchivePick}
                    className="sr-only"
                  />
                </label>
              </div>

              <div>
                <label
                  htmlFor="arm-url-input"
                  className="block text-[11.5px] font-medium text-[var(--ink-secondary)] mb-1"
                >
                  User-supplied archive URL
                </label>
                <input
                  id="arm-url-input"
                  data-testid="arm-url-input"
                  type="url"
                  value={armUrl}
                  onChange={(e) => {
                    setArmUrl(e.target.value);
                    clearArmBridgeError();
                  }}
                  placeholder="https://your-host.example/arm-bridge.zip"
                  className="h-9 w-full rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-base)] px-3 font-mono text-[12px] text-[var(--ink-primary)] outline-none focus:border-[var(--accent-cyan)]"
                />
              </div>

              <div>
                <label
                  htmlFor="arm-sha-input"
                  className="block text-[11.5px] font-medium text-[var(--ink-secondary)] mb-1"
                >
                  Expected SHA-256 (64 hex chars required)
                </label>
                <input
                  id="arm-sha-input"
                  data-testid="arm-sha-input"
                  type="text"
                  value={armSha256}
                  onChange={(e) => {
                    setArmSha256(e.target.value);
                    clearArmBridgeError();
                  }}
                  placeholder="Enter exact 64-character SHA-256 digest"
                  className="h-9 w-full rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-base)] px-3 font-mono text-[12px] text-[var(--ink-primary)] outline-none focus:border-[var(--accent-cyan)]"
                />
              </div>

              <div>
                <button
                  type="button"
                  data-testid="arm-validate-btn"
                  onClick={() => void importArmBridgeUrl(armUrl, armSha256)}
                  className="h-9 rounded-lg border border-[var(--border-strong)] bg-[var(--bg-elevated)] px-4 text-[12.5px] font-medium text-[var(--ink-primary)] hover:bg-[var(--bg-hover)] cursor-pointer"
                >
                  Validate & Import Slot
                </button>
              </div>
            </div>
          </LiquidGlassPanel>
        </div>
      )}

      {/* Benchmarks (Honest latest.json schema) */}
      {settingsTab === "benchmarks" && (
        <div className="grid gap-4 max-w-[820px]">
          <LiquidGlassPanel outerRadius={16} padding={18} data-testid="benchmarks-panel">
            <div className="flex flex-wrap items-center justify-between gap-2 mb-3">
              <div>
                <h2 className="text-[14px] font-semibold text-[var(--ink-primary)]">
                  Benchmark Report ({benchmarks.environment})
                </h2>
                <p className="text-[12px] text-[var(--ink-secondary)]">
                  All unmeasured hypervisor rows stay null until real Windows WHPX runs complete.
                </p>
              </div>
              <LiquidChromeBadge tone={benchmarks.overallStatus === "verified" ? "emerald" : "warn"}>
                {benchmarks.overallStatus === "verified"
                  ? "Verified"
                  : "Pending WHPX hardware"}
              </LiquidChromeBadge>
            </div>

            <div className="overflow-x-auto">
              <table className="w-full text-left text-[12px]">
                <thead>
                  <tr className="border-b border-[var(--border-hairline)] text-[11px] uppercase tracking-wider text-[var(--ink-muted)]">
                    <th className="py-2 pr-3 font-medium">Metric</th>
                    <th className="py-2 pr-3 font-medium">Value</th>
                    <th className="py-2 pr-3 font-medium">Target</th>
                    <th className="py-2 font-medium">Status</th>
                  </tr>
                </thead>
                <tbody>
                  {benchmarks.metrics.map((m) => (
                    <tr key={m.id} className="border-b border-[var(--border-hairline)]/60 last:border-0">
                      <td className="py-2.5 pr-3">
                        <div className="font-medium text-[var(--ink-primary)]">{m.label}</div>
                        <div className="text-[11px] text-[var(--ink-muted)]">{m.notes}</div>
                      </td>
                      <td className="py-2.5 pr-3 font-mono tabular-nums text-[var(--ink-primary)] whitespace-nowrap">
                        {m.value !== null ? `${m.value} ${m.unit}` : "Pending"}
                      </td>
                      <td className="py-2.5 pr-3 font-mono text-[11px] text-[var(--ink-secondary)] whitespace-nowrap">
                        {m.target}
                      </td>
                      <td className="py-2.5 whitespace-nowrap">
                        <span
                          className="font-mono text-[11px]"
                          style={{
                            color: m.status === "measured" ? "var(--accent-emerald)" : "var(--accent-warn)",
                          }}
                        >
                          {m.status}
                        </span>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </LiquidGlassPanel>
        </div>
      )}
    </div>
  );
}
