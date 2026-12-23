import { Gamepad2, Lock, Unlock } from "lucide-react";
import { LiquidChromeBadge, LiquidGlassPanel } from "@/components/liquid-glass";
import { useAegisStore } from "@/store/useAegisStore";

export function KeymapsView() {
  const profiles = useAegisStore((s) => s.keymapProfiles);
  const activeKeymapId = useAegisStore((s) => s.activeKeymapId);
  const toggleKeymapHud = useAegisStore((s) => s.toggleKeymapHud);
  const toggleKeymapLock = useAegisStore((s) => s.toggleKeymapLock);
  const updateKeymapOpacity = useAegisStore((s) => s.updateKeymapOpacity);
  const setActiveSection = useAegisStore((s) => s.setActiveSection);

  return (
    <div className="flex flex-1 min-h-0 flex-col p-5 pb-24 gap-4 overflow-y-auto aegis-scroll">
      <header className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="specular-heading text-[22px] font-semibold tracking-tight">
            Keymaps & Macros
          </h1>
          <p className="mt-0.5 text-[12.5px] text-[var(--ink-secondary)]">
            Aspect-normalized multi-touch bindings for WASD D-pad, mouse aim-pan, and MOBA skill shots.
          </p>
        </div>
        <button
          type="button"
          onClick={() => {
            setActiveSection("instances");
            toggleKeymapHud();
          }}
          className="inline-flex h-8 items-center gap-1.5 rounded-full border border-[var(--border-strong)] bg-[var(--bg-elevated)] px-3 text-[12px] font-medium text-[var(--ink-primary)] hover:bg-[var(--bg-hover)] cursor-pointer"
        >
          <Gamepad2 size={13.5} className="text-[var(--accent-emerald)]" />
          <span>Open HUD Overlay</span>
        </button>
      </header>

      <div className="grid gap-4 max-w-[820px]">
        {profiles.map((profile) => {
          const active = profile.id === activeKeymapId;
          return (
            <LiquidGlassPanel key={profile.id} outerRadius={16} padding={18}>
              <div className="flex flex-wrap items-center justify-between gap-3 mb-3">
                <div className="flex items-center gap-2">
                  <h2 className="text-[14px] font-semibold text-[var(--ink-primary)]">
                    {profile.name}
                  </h2>
                  <LiquidChromeBadge tone={active ? "emerald" : "muted"}>
                    {profile.aspectRatio}
                  </LiquidChromeBadge>
                </div>
                <div className="flex items-center gap-3">
                  <label className="flex items-center gap-1.5 text-[11.5px] text-[var(--ink-secondary)]">
                    <span>Opacity</span>
                    <input
                      type="range"
                      min={0.15}
                      max={1}
                      step={0.05}
                      value={profile.opacity}
                      onChange={(e) => updateKeymapOpacity(profile.id, Number(e.target.value))}
                      className="w-20 accent-[#00FF88]"
                    />
                  </label>
                  <button
                    type="button"
                    onClick={() => toggleKeymapLock(profile.id)}
                    className="inline-flex h-7 items-center gap-1 rounded-full border border-[var(--border-hairline)] px-2.5 text-[11px] cursor-pointer"
                  >
                    {profile.locked ? <Lock size={11} /> : <Unlock size={11} />}
                    <span>{profile.locked ? "Locked" : "Editable"}</span>
                  </button>
                </div>
              </div>

              <div className="grid grid-cols-2 sm:grid-cols-4 gap-2">
                {profile.bindings.map((b) => (
                  <div
                    key={b.id}
                    className="rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-base)]/75 px-3 py-2 text-[11.5px]"
                  >
                    <div className="font-mono font-semibold text-[var(--accent-cyan)]">
                      {b.keyLabel}
                    </div>
                    <div className="text-[var(--ink-primary)] mt-0.5">{b.label}</div>
                    <div className="font-mono text-[10px] text-[var(--ink-muted)] mt-0.5 tabular-nums">
                      ({b.xNorm.toFixed(2)}, {b.yNorm.toFixed(2)})
                    </div>
                  </div>
                ))}
              </div>
            </LiquidGlassPanel>
          );
        })}
      </div>
    </div>
  );
}
