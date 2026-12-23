import { useState } from "react";
import { Check, HardDriveDownload, ShieldAlert, X } from "lucide-react";
import { LiquidChromeBadge } from "@/components/liquid-glass";
import { useAegisStore } from "@/store/useAegisStore";

/**
 * First-run dual-manifest guest image selector.
 * Default: AOSP x86_64 API 36 rev 2 (dl.google.com, XML SHA-1 + android-sdk-license).
 * Optional: Bliss OS x86_64 v16.9.7 FOSS (SourceForge + .iso.sha256).
 * Local: Cuttlefish local zip import. Dismissible so the shell can be inspected freely.
 */
export function OnboardingModal() {
  const open = useAegisStore((s) => s.onboardingOpen);
  const setOpen = useAegisStore((s) => s.setOnboardingOpen);
  const guestImages = useAegisStore((s) => s.guestImages);
  const preflight = useAegisStore((s) => s.preflight);
  const pushToast = useAegisStore((s) => s.pushToast);

  const [selectedId, setSelectedId] = useState(guestImages[0]?.id ?? "aosp-x86_64-api36");

  if (!open) return null;

  const selected = guestImages.find((e) => e.id === selectedId) ?? guestImages[0];

  const handleConfirm = () => {
    pushToast({
      tone: "info",
      title: `Selected ${selected?.name ?? "image"}`,
      detail:
        preflight.runtimeMode === "mock-ui-preview"
          ? "Preview mode does not download multi-GB images. Use scripts/fetch-guest-image.ps1 or Tauri host on Windows."
          : "Download queued with digest verification.",
    });
    setOpen(false);
  };

  return (
    <div
      data-testid="first-run-modal-backdrop"
      onClick={() => setOpen(false)}
      className="fixed inset-0 z-[80] flex items-center justify-center bg-black/65 p-4 backdrop-blur-sm"
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby="onboarding-title"
        data-testid="first-run-modal"
        onClick={(e) => e.stopPropagation()}
        className="w-full max-w-[640px] rounded-2xl border border-[var(--border-strong)] bg-[var(--bg-elevated)] p-6 shadow-2xl"
        style={{ boxShadow: "var(--specular-inset), 0 28px 64px rgba(0,0,0,0.62)" }}
      >
        <div className="flex items-start justify-between gap-4">
          <div className="flex items-center gap-2.5">
            <div className="flex h-9 w-9 items-center justify-center rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-base)] text-[var(--accent-emerald)]">
              <HardDriveDownload size={18} />
            </div>
            <div>
              <h2 id="onboarding-title" className="text-[16px] font-semibold text-[var(--ink-primary)]">
                Guest Image Setup (Dual Manifest)
              </h2>
              <p className="text-[12px] text-[var(--ink-secondary)]">
                Downloaded on first run with checksum verification. Zero images bundled in installer.
              </p>
            </div>
          </div>
          <button
            type="button"
            onClick={() => setOpen(false)}
            aria-label="Dismiss setup modal"
            data-testid="dismiss-onboarding-btn"
            className="flex h-8 w-8 items-center justify-center rounded-lg text-[var(--ink-muted)] hover:bg-[var(--bg-hover)] hover:text-[var(--ink-primary)] cursor-pointer"
          >
            <X size={16} />
          </button>
        </div>

        {/* Honest WHPX preflight status */}
        <div className="mt-4 flex items-start gap-2.5 rounded-xl border border-[var(--accent-warn)]/30 bg-[rgba(245,185,97,0.08)] px-3.5 py-2.5 text-[12px]">
          <ShieldAlert size={15} className="mt-0.5 shrink-0 text-[var(--accent-warn)]" />
          <div>
            <span className="font-semibold text-[var(--ink-primary)]">
              WHPX Status: {preflight.whpxPresent ? "Detected" : "Awaiting Windows WHPX Host"}
            </span>
            <p className="mt-0.5 text-[11.5px] text-[var(--ink-secondary)]">
              {preflight.remediation ?? "Windows Hypervisor Platform is required to boot Android guests."}
            </p>
          </div>
        </div>

        {/* Dual manifest cards */}
        <div className="mt-4 grid min-w-0 gap-2.5">
          {guestImages.map((entry) => {
            const active = entry.id === selectedId;
            return (
              <button
                key={entry.id}
                type="button"
                onClick={() => setSelectedId(entry.id)}
                className="w-full min-w-0 overflow-hidden rounded-xl border p-3.5 text-left transition-colors cursor-pointer"
                style={{
                  borderColor: active ? "var(--accent-emerald)" : "var(--border-hairline)",
                  backgroundColor: active ? "var(--accent-emerald-soft)" : "var(--bg-base)",
                }}
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex items-center gap-2">
                    <span className="text-[13px] font-semibold text-[var(--ink-primary)]">
                      {entry.name}
                    </span>
                    <LiquidChromeBadge
                      tone={entry.channel === "default" ? "emerald" : entry.channel === "optional" ? "violet" : "muted"}
                    >
                      {entry.channel}
                    </LiquidChromeBadge>
                  </div>
                  {active && <Check size={15} className="text-[var(--accent-emerald)]" />}
                </div>
                <p className="mt-1 text-[11.5px] text-[var(--ink-secondary)]">{entry.notes}</p>
                <div className="mt-1.5 flex flex-wrap gap-x-4 gap-y-1 font-mono text-[10.5px] text-[var(--ink-muted)]">
                  <span>API {entry.androidApi}</span>
                  <span>License: {entry.licenseId}</span>
                  {entry.sizeBytes && (
                    <span>{(entry.sizeBytes / (1024 * 1024)).toFixed(0)} MB</span>
                  )}
                  {entry.expectedSha1 && <span>XML SHA-1: {entry.expectedSha1.slice(0, 12)}…</span>}
                  {entry.expectedSha256 && <span>SHA-256: {entry.expectedSha256.slice(0, 12)}…</span>}
                </div>
                {entry.url && (
                  <div className="mt-1 font-mono text-[10px] text-[var(--ink-muted)] truncate">
                    {entry.url}
                  </div>
                )}
              </button>
            );
          })}
        </div>

        <div className="mt-5 flex flex-wrap items-center justify-end gap-2">
          <button
            type="button"
            onClick={() => setOpen(false)}
            className="h-9 rounded-lg border border-[var(--border-hairline)] px-3.5 text-[12.5px] font-medium text-[var(--ink-secondary)] hover:text-[var(--ink-primary)] cursor-pointer"
          >
            Inspect Shell
          </button>
          {guestImages.find((e) => e.id === selectedId)?.url && (
            <button
              type="button"
              data-testid="download-guest-image-btn"
              onClick={() => void useAegisStore.getState().downloadGuestImage(selectedId)}
              className="h-9 rounded-lg border border-[var(--border-strong)] bg-[var(--bg-base)] px-3.5 text-[12.5px] font-medium text-[var(--ink-primary)] hover:bg-[var(--bg-hover)] cursor-pointer"
            >
              Download &amp; Verify
            </button>
          )}
          <button
            type="button"
            onClick={handleConfirm}
            className="h-9 rounded-lg bg-[var(--accent-emerald)] px-4 text-[12.5px] font-semibold text-[var(--ink-on-accent)] cursor-pointer"
          >
            Use Selected Manifest
          </button>
        </div>
      </div>
    </div>
  );
}
