import { useRef, type PointerEvent as ReactPointerEvent } from "react";
import { Crosshair, Lock, Unlock } from "lucide-react";
import { useAegisStore } from "@/store/useAegisStore";

/**
 * Toggleable HUD Keymap Overlay over the viewport slot.
 * Renders draggable control pins (WASD D-pad, mouse aim reticle, tap node),
 * opacity slider, and lock/edit toggle.
 */
export function KeymapHudOverlay() {
  const keymapHudVisible = useAegisStore((s) => s.keymapHudVisible);
  const keymapProfiles = useAegisStore((s) => s.keymapProfiles);
  const activeKeymapId = useAegisStore((s) => s.activeKeymapId);
  const updateKeymapOpacity = useAegisStore((s) => s.updateKeymapOpacity);
  const toggleKeymapLock = useAegisStore((s) => s.toggleKeymapLock);
  const moveKeymapBinding = useAegisStore((s) => s.moveKeymapBinding);

  const containerRef = useRef<HTMLDivElement>(null);
  const draggingPinRef = useRef<string | null>(null);

  const profile =
    keymapProfiles.find((p) => p.id === activeKeymapId) ?? keymapProfiles[0];

  if (!keymapHudVisible || !profile) return null;

  const handlePinDown = (ev: ReactPointerEvent<HTMLDivElement>, bindingId: string) => {
    if (profile.locked) return;
    ev.stopPropagation();
    ev.currentTarget.setPointerCapture(ev.pointerId);
    draggingPinRef.current = bindingId;
  };

  const handlePinMove = (ev: ReactPointerEvent<HTMLDivElement>, bindingId: string) => {
    if (draggingPinRef.current !== bindingId || profile.locked) return;
    const rect = containerRef.current?.getBoundingClientRect();
    if (!rect || rect.width === 0 || rect.height === 0) return;
    const xNorm = (ev.clientX - rect.left) / rect.width;
    const yNorm = (ev.clientY - rect.top) / rect.height;
    moveKeymapBinding(profile.id, bindingId, xNorm, yNorm);
  };

  const handlePinUp = (ev: ReactPointerEvent<HTMLDivElement>) => {
    if (ev.currentTarget.hasPointerCapture(ev.pointerId)) {
      ev.currentTarget.releasePointerCapture(ev.pointerId);
    }
    draggingPinRef.current = null;
  };

  return (
    <div
      ref={containerRef}
      data-testid="keymap-hud-overlay"
      className="pointer-events-none absolute inset-0 z-20 overflow-hidden rounded-[inherit]"
    >
      {/* Top inline control strip */}
      <div className="pointer-events-auto absolute top-3 right-3 flex items-center gap-3 rounded-full border border-[var(--border-hairline)] bg-[var(--bg-elevated)]/92 px-3 py-1.5 text-[11px] backdrop-blur-md">
        <span className="font-medium text-[var(--ink-primary)] whitespace-nowrap">
          {profile.name}
        </span>
        <label className="flex items-center gap-1.5 text-[var(--ink-secondary)] whitespace-nowrap">
          <span>Opacity</span>
          <input
            type="range"
            min={0.15}
            max={1}
            step={0.05}
            value={profile.opacity}
            aria-label="Keymap overlay opacity"
            onChange={(e) => updateKeymapOpacity(profile.id, Number(e.target.value))}
            className="w-16 accent-[#00FF88]"
          />
          <span className="font-mono tabular-nums w-7 text-right">
            {Math.round(profile.opacity * 100)}%
          </span>
        </label>
        <button
          type="button"
          onClick={() => toggleKeymapLock(profile.id)}
          aria-pressed={profile.locked}
          className="inline-flex items-center gap-1 rounded-full border border-[var(--border-hairline)] px-2 py-0.5 text-[11px] cursor-pointer hover:bg-[var(--bg-hover)]"
        >
          {profile.locked ? <Lock size={11} /> : <Unlock size={11} />}
          <span>{profile.locked ? "Locked" : "Edit"}</span>
        </button>
      </div>

      {/* Draggable control pins */}
      {profile.bindings.map((pin) => {
        const isDpad = pin.kind === "Dpad";
        const isAim = pin.kind === "FpsAimPan";
        return (
          <div
            key={pin.id}
            role="button"
            tabIndex={0}
            aria-label={`${pin.label} (${pin.keyLabel})`}
            data-testid={`keymap-pin-${pin.id}`}
            onPointerDown={(e) => handlePinDown(e, pin.id)}
            onPointerMove={(e) => handlePinMove(e, pin.id)}
            onPointerUp={handlePinUp}
            className="pointer-events-auto absolute -translate-x-1/2 -translate-y-1/2 flex flex-col items-center justify-center select-none touch-none"
            style={{
              left: `${(pin.xNorm * 100).toFixed(2)}%`,
              top: `${(pin.yNorm * 100).toFixed(2)}%`,
              opacity: profile.opacity,
              cursor: profile.locked ? "default" : "grab",
            }}
          >
            {isDpad ? (
              <div className="flex h-20 w-20 items-center justify-center rounded-full border border-[var(--accent-emerald)]/70 bg-[var(--bg-elevated)]/70 backdrop-blur-sm">
                <div className="grid grid-cols-3 gap-0.5 text-[9px] font-mono font-semibold text-[var(--ink-primary)]">
                  <span />
                  <span className="text-center">W</span>
                  <span />
                  <span className="text-center">A</span>
                  <span className="h-1.5 w-1.5 rounded-full bg-[var(--accent-emerald)] m-auto" />
                  <span className="text-center">D</span>
                  <span />
                  <span className="text-center">S</span>
                  <span />
                </div>
              </div>
            ) : isAim ? (
              <div className="flex h-14 w-14 items-center justify-center rounded-full border border-dashed border-[var(--accent-cyan)]/80 bg-[var(--bg-elevated)]/60 backdrop-blur-sm text-[var(--accent-cyan)]">
                <Crosshair size={20} strokeWidth={1.6} />
              </div>
            ) : (
              <div className="flex h-10 w-10 items-center justify-center rounded-full border border-[var(--border-strong)] bg-[var(--bg-elevated)]/82 font-mono text-[11px] font-semibold text-[var(--ink-primary)] backdrop-blur-sm">
                {pin.keyLabel}
              </div>
            )}
            <span className="mt-1 rounded bg-[var(--bg-base)]/80 px-1.5 py-0.5 font-mono text-[9.5px] text-[var(--ink-secondary)] whitespace-nowrap">
              {pin.label}
            </span>
          </div>
        );
      })}
    </div>
  );
}
