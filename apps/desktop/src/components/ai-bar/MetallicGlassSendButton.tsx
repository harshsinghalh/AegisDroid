import { useEffect, useRef } from "react";
import { ArrowUp } from "lucide-react";
import { shortestAngleDelta, stepSpring, type SpringState } from "@/components/liquid-glass";
import { useAegisStore } from "@/store/useAegisStore";
import { getSakugaEngine } from "@/components/sakuga/engine";
import {
  SEND_BTN_MAX_HALO_OPACITY,
  computePointerTracking,
} from "./sendButtonMath";

export interface MetallicGlassSendButtonProps {
  onSend: () => void;
  disabled?: boolean;
  ariaLabel?: string;
}

const ANGLE_SPRING = { stiffness: 260, damping: 28, mass: 0.7 };
const PROX_SPRING = { stiffness: 220, damping: 26, mass: 0.8 };

let sendBtnRenderCounter = 0;

export function resetSendBtnRenderCounter(): void {
  sendBtnRenderCounter = 0;
  if (typeof window !== "undefined") {
    window.__sendBtnRenders = 0;
  }
}

/**
 * Metallic liquid-glass send control:
 * - 40×40px outer, 2.5px optical bezel ring, 35×35px #090A0D obsidian core
 * - 16px ArrowUp (1.8px round stroke) nudging -1.5px Y on hover and launching on send
 * - Direct DOM ref updates via rAF + damped spring — ZERO React re-renders per mousemove!
 */
export function MetallicGlassSendButton({
  onSend,
  disabled = false,
  ariaLabel = "Send prompt",
}: MetallicGlassSendButtonProps) {
  sendBtnRenderCounter += 1;
  if (typeof window !== "undefined") {
    window.__sendBtnRenders = sendBtnRenderCounter;
  }

  const reducedMotion = useAegisStore((s) => s.reducedMotion);
  const btnRef = useRef<HTMLButtonElement>(null);
  const reducedRef = useRef(reducedMotion);
  reducedRef.current = reducedMotion;

  useEffect(() => {
    const btn = btnRef.current;
    if (!btn) return;

    const angleState: SpringState = { value: 3.927, velocity: 0, target: 3.927 };
    const proxState: SpringState = { value: 0, velocity: 0, target: 0 };
    let rafId: number | null = null;
    let lastMs = performance.now();
    let launchTimer: number | null = null;

    const writeUniforms = (angleRad: number, proximity: number) => {
      const deg = ((angleRad * 180) / Math.PI + 90 + 3600) % 360;
      const haloOpacity = SEND_BTN_MAX_HALO_OPACITY * proximity;
      btn.style.setProperty("--btn-angle", `${deg.toFixed(2)}deg`);
      btn.style.setProperty("--btn-prox", proximity.toFixed(4));
      btn.style.setProperty("--btn-halo-opacity", haloOpacity.toFixed(4));
      btn.dataset.angleRad = angleRad.toFixed(4);
      btn.dataset.prox = proximity.toFixed(4);
    };

    writeUniforms(angleState.value, 0);

    const stepLoop = (now: number) => {
      rafId = null;
      const dt = Math.min(0.034, Math.max(0.001, (now - lastMs) / 1000));
      lastMs = now;

      if (reducedRef.current) {
        angleState.value = angleState.target;
        angleState.velocity = 0;
        proxState.value = proxState.target;
        proxState.velocity = 0;
        writeUniforms(angleState.value, proxState.value);
        return;
      }

      const nextAngle = stepSpring(angleState, ANGLE_SPRING, dt, 0.002);
      const nextProx = stepSpring(proxState, PROX_SPRING, dt, 0.002);

      angleState.value = nextAngle.state.value;
      angleState.velocity = nextAngle.state.velocity;
      proxState.value = nextProx.state.value;
      proxState.velocity = nextProx.state.velocity;

      writeUniforms(angleState.value, proxState.value);

      if (!nextAngle.settled || !nextProx.settled) {
        rafId = requestAnimationFrame(stepLoop);
      }
    };

    const scheduleTick = () => {
      if (rafId !== null) return;
      lastMs = performance.now();
      rafId = requestAnimationFrame(stepLoop);
    };

    const handlePointerMove = (ev: MouseEvent | PointerEvent) => {
      const rect = btn.getBoundingClientRect();
      if (rect.width === 0 || rect.height === 0) return;
      const cx = rect.left + rect.width * 0.5;
      const cy = rect.top + rect.height * 0.5;
      const sample = computePointerTracking(ev.clientX, ev.clientY, cx, cy);

      const delta = shortestAngleDelta(angleState.value, sample.angleRad);
      angleState.target = angleState.value + delta;
      proxState.target = sample.proximity;

      const hovered =
        ev.clientX >= rect.left &&
        ev.clientX <= rect.right &&
        ev.clientY >= rect.top &&
        ev.clientY <= rect.bottom;
      btn.dataset.hovered = hovered ? "true" : "false";

      if (reducedRef.current) {
        writeUniforms(sample.angleRad, sample.proximity);
      } else {
        // Immediately reflect rough angle for snappy frame-0 feedback while spring settles.
        writeUniforms(
          angleState.value + delta * 0.35,
          proxState.value + (sample.proximity - proxState.value) * 0.35,
        );
        scheduleTick();
      }
    };

    const handlePointerLeaveWindow = () => {
      proxState.target = 0;
      btn.dataset.hovered = "false";
      scheduleTick();
    };

    const handlePointerEnter = () => {
      btn.dataset.hovered = "true";
    };

    const handlePointerLeave = () => {
      btn.dataset.hovered = "false";
    };

    const handleClickAnim = () => {
      if (btn.disabled) return;
      btn.dataset.launching = "true";
      const rect = btn.getBoundingClientRect();
      getSakugaEngine().kira(rect.left + rect.width / 2, rect.top + rect.height / 2, {
        radius: 12,
        color: "#E8EDF5",
      });
      if (launchTimer !== null) window.clearTimeout(launchTimer);
      launchTimer = window.setTimeout(() => {
        if (btnRef.current) btnRef.current.dataset.launching = "false";
      }, 240);
    };

    window.addEventListener("mousemove", handlePointerMove, { passive: true });
    window.addEventListener("pointermove", handlePointerMove, { passive: true });
    document.addEventListener("mouseleave", handlePointerLeaveWindow);
    btn.addEventListener("mouseenter", handlePointerEnter);
    btn.addEventListener("mouseleave", handlePointerLeave);
    btn.addEventListener("click", handleClickAnim);

    return () => {
      if (rafId !== null) cancelAnimationFrame(rafId);
      if (launchTimer !== null) window.clearTimeout(launchTimer);
      window.removeEventListener("mousemove", handlePointerMove);
      window.removeEventListener("pointermove", handlePointerMove);
      document.removeEventListener("mouseleave", handlePointerLeaveWindow);
      btn.removeEventListener("mouseenter", handlePointerEnter);
      btn.removeEventListener("mouseleave", handlePointerLeave);
      btn.removeEventListener("click", handleClickAnim);
    };
  }, []);

  return (
    <button
      ref={btnRef}
      type="button"
      disabled={disabled}
      onClick={onSend}
      aria-label={ariaLabel}
      data-testid="metallic-send-button"
      data-hovered="false"
      data-launching="false"
      className="aegis-send-btn"
    >
      <span aria-hidden="true" className="aegis-send-btn-halo" />
      <span aria-hidden="true" className="aegis-send-btn-bezel" />
      <span className="aegis-send-btn-core">
        <span className="aegis-send-btn-arrow">
          <ArrowUp size={16} strokeWidth={1.8} />
        </span>
      </span>
    </button>
  );
}
