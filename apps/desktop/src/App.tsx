import { useEffect } from "react";
import { MotionConfig } from "framer-motion";
import { X } from "lucide-react";
import { AiPromptBar } from "@/components/ai-bar/AiPromptBar";
import {
  applyGlassTierAttribute,
  glassFilterBudget,
  installGlassBudgetHooks,
  probeGlassCapabilities,
  sharedBackdrop,
} from "@/components/liquid-glass";
import { OnboardingModal } from "@/components/onboarding/OnboardingModal";
import { SakugaOverlay } from "@/components/sakuga/SakugaOverlay";
import { ConfirmDiffModal } from "@/components/settings/ConfirmDiffModal";
import { SettingsView } from "@/components/settings/SettingsView";
import { Sidebar } from "@/components/sidebar/Sidebar";
import { Viewport } from "@/components/viewport/Viewport";
import { AppsView } from "@/components/views/AppsView";
import { CopilotView } from "@/components/views/CopilotView";
import { KeymapsView } from "@/components/views/KeymapsView";
import { useAegisStore } from "@/store/useAegisStore";

export function App() {
  const activeSection = useAegisStore((s) => s.activeSection);
  const bootstrap = useAegisStore((s) => s.bootstrap);
  const setGlassTier = useAegisStore((s) => s.setGlassTier);
  const toasts = useAegisStore((s) => s.toasts);
  const dismissToast = useAegisStore((s) => s.dismissToast);
  const activeProposal = useAegisStore((s) => s.activeProposal);
  const confirmActiveProposal = useAegisStore((s) => s.confirmActiveProposal);
  const cancelActiveProposal = useAegisStore((s) => s.cancelActiveProposal);
  const theme = useAegisStore((s) => s.theme);

  useEffect(() => {
    document.documentElement.setAttribute("data-theme", theme);
  }, [theme]);

  useEffect(() => {
    void bootstrap();

    const unsubBudget = glassFilterBudget.subscribe((snap) => {
      setGlassTier(snap.tier);
    });
    const removeHooks = installGlassBudgetHooks();

    void probeGlassCapabilities().then((caps) => {
      glassFilterBudget.setTier(caps.tier);
      applyGlassTierAttribute(caps.tier);
      setGlassTier(caps.tier);
    });

    // Cursor-reactive specular heading CSS custom properties (ref-style, zero React re-renders).
    let rafId: number | null = null;
    let pendingX = 50;
    let pendingY = 30;
    const onMove = (ev: MouseEvent) => {
      pendingX = (ev.clientX / Math.max(1, window.innerWidth)) * 100;
      pendingY = (ev.clientY / Math.max(1, window.innerHeight)) * 100;
      if (rafId !== null) return;
      rafId = requestAnimationFrame(() => {
        rafId = null;
        document.documentElement.style.setProperty("--spec-x", `${pendingX.toFixed(1)}%`);
        document.documentElement.style.setProperty("--spec-y", `${pendingY.toFixed(1)}%`);
      });
    };
    window.addEventListener("mousemove", onMove, { passive: true });

    return () => {
      if (rafId !== null) cancelAnimationFrame(rafId);
      window.removeEventListener("mousemove", onMove);
      unsubBudget();
      removeHooks();
      sharedBackdrop.dispose();
    };
  }, [bootstrap, setGlassTier]);

  return (
    <MotionConfig reducedMotion="user">
      <div className="relative flex h-screen w-screen overflow-hidden bg-[var(--bg-base)] text-[var(--ink-primary)]">
        {/* Single fixed pointer-events-none Sakuga VFX overlay canvas */}
        <SakugaOverlay />

        {/* Kites Motion draggable collapsing sidebar */}
        <Sidebar />

        {/* Main architectural shell surface */}
        <main className="relative flex flex-1 min-w-0 min-h-0 flex-col overflow-hidden">
          {activeSection === "instances" && <Viewport />}
          {activeSection === "apps" && <AppsView />}
          {activeSection === "keymaps" && <KeymapsView />}
          {activeSection === "copilot" && <CopilotView />}
          {activeSection === "settings" && <SettingsView />}
        </main>

        {/* Bottom-center collapsible AI prompt & Living Glow voice bar */}
        <AiPromptBar />

        {/* First-run dual-manifest guest image selector (dismissible) */}
        <OnboardingModal />

        {/* Tactile 420px word-diff confirmation modal */}
        <ConfirmDiffModal
          open={Boolean(activeProposal)}
          title={activeProposal?.title ?? ""}
          summary={activeProposal?.summary ?? ""}
          beforeText={activeProposal?.beforeText ?? ""}
          afterText={activeProposal?.afterText ?? ""}
          destructive={activeProposal?.destructive ?? false}
          confirmLabel={activeProposal?.destructive ? "Apply Change" : "Confirm"}
          onConfirm={confirmActiveProposal}
          onCancel={cancelActiveProposal}
        />

        {/* Non-blocking toast rail */}
        {toasts.length > 0 && (
          <div
            aria-live="polite"
            className="pointer-events-none fixed top-4 right-4 z-[90] flex flex-col gap-2 max-w-[340px]"
          >
            {toasts.map((toast) => (
              <div
                key={toast.id}
                role="status"
                className="pointer-events-auto flex items-start justify-between gap-2 rounded-xl border px-3.5 py-2.5 text-[12px] shadow-xl backdrop-blur-md"
                style={{
                  backgroundColor: "var(--bg-elevated)",
                  borderColor:
                    toast.tone === "error"
                      ? "rgba(248,113,113,0.45)"
                      : toast.tone === "warn"
                        ? "rgba(245,185,97,0.4)"
                        : toast.tone === "success"
                          ? "rgba(0,255,136,0.35)"
                          : "var(--border-strong)",
                }}
              >
                <div className="min-w-0">
                  <div className="font-semibold text-[var(--ink-primary)]">{toast.title}</div>
                  {toast.detail && (
                    <div className="mt-0.5 text-[11px] leading-snug text-[var(--ink-secondary)]">
                      {toast.detail}
                    </div>
                  )}
                </div>
                <button
                  type="button"
                  onClick={() => dismissToast(toast.id)}
                  aria-label="Dismiss notification"
                  className="text-[var(--ink-muted)] hover:text-[var(--ink-primary)] cursor-pointer shrink-0"
                >
                  <X size={13} />
                </button>
              </div>
            ))}
          </div>
        )}
      </div>
    </MotionConfig>
  );
}

export default App;
