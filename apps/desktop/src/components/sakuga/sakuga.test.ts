import { describe, expect, it, vi } from "vitest";
import { createSakugaEngine } from "./engine";

describe("SakugaFX v2 engine", () => {
  it("exposes v2 API with subtle defaults and dt <= 0.034 clamp", () => {
    const engine = createSakugaEngine();
    expect(engine.version).toBe(2);
    expect(engine.tune.fxScale).toBe(0.45);
    expect(engine.tune.sfxSize).toBe(0);
    expect(engine.calm).toBe(false);

    engine.paused = true;
    engine.auraSwirl(100, 100);
    expect(engine.activeCount).toBe(1);
    engine.advance(1.5); // clamped to 0.034s so effect stays alive
    expect(engine.now).toBeCloseTo(0.034, 4);
    expect(engine.activeCount).toBe(1);
    engine.dispose();
  });

  it("bypasses particle creation when mode === off while still firing later() timers", () => {
    const engine = createSakugaEngine();
    engine.paused = true;
    engine.setMode("off");
    expect(engine.calm).toBe(true);

    const handle = engine.kira(50, 50);
    expect(handle.done).toBe(true);
    expect(engine.activeCount).toBe(0);

    const cb = vi.fn();
    engine.later(50, cb);
    engine.advance(0.034);
    expect(cb).not.toHaveBeenCalled();
    engine.advance(0.034);
    expect(cb).toHaveBeenCalledTimes(1);
    engine.dispose();
  });
});
