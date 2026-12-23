import { useEffect, useRef } from "react";
import { useAegisStore } from "@/store/useAegisStore";
import { getSakugaEngine } from "./engine";

/**
 * Single fixed pointer-events-none overlay canvas for restrained Sakuga VFX.
 * Wires AI status phases (thinking/tool/streaming/done) without stealing input focus.
 */
export function SakugaOverlay() {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const sakugaMode = useAegisStore((s) => s.sakugaMode);
  const theme = useAegisStore((s) => s.theme);
  const aiPhase = useAegisStore((s) => s.aiPhase);
  const setReducedMotion = useAegisStore((s) => s.setReducedMotion);

  useEffect(() => {
    const engine = getSakugaEngine();
    engine.setCanvas(canvasRef.current);
    engine.setMode(sakugaMode);
    engine.setTheme(theme);

    const onResize = () => {
      engine.setCanvas(canvasRef.current);
    };
    window.addEventListener("resize", onResize);

    const mq =
      typeof window.matchMedia === "function"
        ? window.matchMedia("(prefers-reduced-motion: reduce)")
        : null;
    if (mq) {
      setReducedMotion(mq.matches);
      const onChange = (ev: MediaQueryListEvent) => setReducedMotion(ev.matches);
      mq.addEventListener?.("change", onChange);
      return () => {
        mq.removeEventListener?.("change", onChange);
        window.removeEventListener("resize", onResize);
      };
    }

    return () => {
      window.removeEventListener("resize", onResize);
    };
  }, [setReducedMotion, sakugaMode, theme]);

  useEffect(() => {
    const engine = getSakugaEngine();
    engine.setMode(sakugaMode);
  }, [sakugaMode]);

  useEffect(() => {
    const engine = getSakugaEngine();
    engine.setTheme(theme);
  }, [theme]);

  useEffect(() => {
    if (aiPhase === "idle") return;
    const engine = getSakugaEngine();
    const cx = typeof window !== "undefined" ? window.innerWidth * 0.5 : 400;
    const cy = typeof window !== "undefined" ? window.innerHeight - 62 : 640;

    if (aiPhase === "thinking") {
      engine.auraSwirl(cx, cy, { color: "#C49BFF", radius: 22 });
    } else if (aiPhase === "tool") {
      engine.kutsunaBolt(cx, cy, { color: "#00FF88", length: 26 });
    } else if (aiPhase === "streaming") {
      engine.lines(cx, cy, { count: 5, length: 20 });
    } else if (aiPhase === "done") {
      engine.kira(cx, cy, { radius: 14 });
    }
  }, [aiPhase]);

  return (
    <canvas
      ref={canvasRef}
      className="sakuga-fx"
      aria-hidden="true"
      data-sakuga-mode={sakugaMode}
    />
  );
}
