import { Package, UploadCloud } from "lucide-react";
import { LiquidChromeBadge, LiquidGlassPanel } from "@/components/liquid-glass";
import { ApkDropzone } from "@/components/viewport/ApkDropzone";
import { useAegisStore } from "@/store/useAegisStore";

export function AppsView() {
  const queuedPackages = useAegisStore((s) => s.queuedPackages);
  const preflight = useAegisStore((s) => s.preflight);

  return (
    <ApkDropzone>
      <div className="flex flex-1 min-h-0 flex-col p-5 pb-24 gap-4 overflow-y-auto aegis-scroll">
        <header className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h1 className="specular-heading text-[22px] font-semibold tracking-tight">
              Apps & Sideloader
            </h1>
            <p className="mt-0.5 text-[12.5px] text-[var(--ink-secondary)]">
              Pure-Rust zip-slip-safe installer planning for .apk, .xapk, and .apkm bundles.
            </p>
          </div>
          <LiquidChromeBadge tone={preflight.whpxPresent ? "emerald" : "muted"}>
            {preflight.whpxPresent ? "ADB ready" : "ADB awaiting guest"}
          </LiquidChromeBadge>
        </header>

        <LiquidGlassPanel outerRadius={16} padding={24}>
          <div className="flex flex-col items-center justify-center py-6 text-center">
            <UploadCloud size={28} className="mb-3 text-[var(--accent-emerald)]" />
            <p className="text-[14px] font-semibold text-[var(--ink-primary)]">
              Drag & drop .apk, .xapk, or .apkm files anywhere here
            </p>
            <p className="mt-1 text-[12px] text-[var(--ink-secondary)]">
              Computes SHA-256 plan previews and rejects unsupported extensions cleanly.
            </p>
          </div>
        </LiquidGlassPanel>

        <LiquidGlassPanel outerRadius={16} padding={16}>
          <h2 className="mb-3 text-[13.5px] font-semibold text-[var(--ink-primary)]">
            Sideload Queue ({queuedPackages.length})
          </h2>
          {queuedPackages.length === 0 ? (
            <div className="flex items-center gap-2 text-[12px] text-[var(--ink-muted)] py-3">
              <Package size={15} />
              <span>No packages queued yet.</span>
            </div>
          ) : (
            <div className="grid gap-2">
              {queuedPackages.map((pkg, idx) => (
                <div
                  key={`${pkg.sha256}-${idx}`}
                  className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-base)]/70 px-3.5 py-2.5 text-[12px]"
                >
                  <div>
                    <span className="font-medium text-[var(--ink-primary)]">{pkg.fileName}</span>
                    <span className="ml-2 font-mono text-[11px] text-[var(--ink-muted)]">
                      {pkg.format} · {Math.max(1, Math.round(pkg.sizeBytes / 1024))} KB
                    </span>
                  </div>
                  <span className="font-mono text-[10.5px] text-[var(--ink-secondary)]">
                    SHA-256: {pkg.sha256.slice(0, 16)}…
                  </span>
                </div>
              ))}
            </div>
          )}
        </LiquidGlassPanel>
      </div>
    </ApkDropzone>
  );
}
