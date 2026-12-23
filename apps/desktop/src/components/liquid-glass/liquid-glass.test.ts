import { describe, expect, it } from "vitest";
import {
  FilterBudgetTracker,
  GLASS_BUDGET_MS,
  GLASS_MATERIALS,
  SharedBackdropRegistry,
  buildSdfUnionSvgPath,
  computeEdgeRefraction,
  createProgressiveBlurStops,
  dampingFromRatio,
  innerRadius,
  morphRoundedRectPath,
  nestedRadii,
  outerRadius,
  pillRadius,
  schlickFresnel,
  sdRoundedBox,
  sdUnionRoundedRects,
  shortestAngleDelta,
  smin,
  stepSpring,
} from "./index";

describe("liquid-glass core optics & geometry", () => {
  it("computes mathematically concentric inner radii clamped at zero", () => {
    expect(innerRadius(24, 6)).toBe(18);
    expect(innerRadius(10, 12)).toBe(0);
    expect(innerRadius(10, 10)).toBe(0);
    expect(innerRadius(Number.NaN, 4)).toBe(0);
    expect(nestedRadii(24, [4, 6, 20])).toEqual([20, 14, 0]);
    expect(outerRadius(18, 6)).toBe(24);
    expect(pillRadius(200, 40)).toBe(20);
    expect(pillRadius(200, 100)).toBe(36);
  });

  it("evaluates rounded-box SDF and smooth-min union smoothly", () => {
    expect(sdRoundedBox(0, 0, 10, 10, 2)).toBeLessThan(0);
    expect(sdRoundedBox(20, 0, 10, 10, 2)).toBeGreaterThan(0);
    expect(sdRoundedBox(10, 0, 10, 10, 2)).toBeCloseTo(0, 5);

    const minHard = Math.min(2, 2);
    const minSmooth = smin(2, 2, 12);
    expect(minSmooth).toBeLessThan(minHard);

    const u = sdUnionRoundedRects(
      0,
      0,
      { cx: -6, cy: 0, halfW: 8, halfH: 8, radius: 2 },
      { cx: 6, cy: 0, halfW: 8, halfH: 8, radius: 2 },
      10,
    );
    expect(u).toBeLessThan(0);

    const morph = morphRoundedRectPath(
      { width: 40, height: 40, radius: 20 },
      { width: 120, height: 48, radius: 12 },
      0.5,
    );
    expect(morph).toContain("M ");
    expect(morph.endsWith("Z")).toBe(true);

    const unionSvg = buildSdfUnionSvgPath(
      { cx: -5, cy: 0, halfW: 10, halfH: 10, radius: 3 },
      { cx: 5, cy: 0, halfW: 10, halfH: 10, radius: 3 },
      8,
      24,
    );
    expect(unionSvg.startsWith("M ")).toBe(true);
    expect(unionSvg.endsWith("Z")).toBe(true);
  });

  it("computes Snell edge refraction, Schlick Fresnel, and RGB chromatic dispersion", () => {
    const obsidian = GLASS_MATERIALS.obsidian;
    expect(obsidian.refractionHeight).toBe(20);
    expect(obsidian.refractionOffset).toBe(66);
    expect(obsidian.dispersion).toBe(0.34);
    expect(obsidian.blurRadius).toBe(1.15);
    expect(obsidian.tintAlpha).toBe(0.045);

    const grazing = schlickFresnel(0.05, 1.5);
    const normal = schlickFresnel(1, 1.5);
    expect(grazing).toBeGreaterThan(normal);

    const sample = computeEdgeRefraction(1, 0, 2, obsidian);
    expect(sample.dx).toBeGreaterThan(0);
    expect(sample.redOffset[0]).toBeGreaterThan(sample.greenOffset[0]);
    expect(sample.greenOffset[0]).toBeGreaterThan(sample.blueOffset[0]);
  });

  it("builds multi-stop progressive edge blur stacks", () => {
    const stops = createProgressiveBlurStops(16, "bottom", 4);
    expect(stops).toHaveLength(4);
    expect(stops[0].blurPx).toBeLessThan(stops[3].blurPx);
    expect(stops[3].blurPx).toBe(16);
  });

  it("solves critically damped springs and shortest angular deltas", () => {
    let s = { value: 0, velocity: 0, target: 100 };
    const cfg = { stiffness: 420, damping: 36, mass: 0.8 };
    for (let i = 0; i < 60; i++) {
      s = stepSpring(s, cfg, 1 / 60).state;
    }
    expect(s.value).toBeCloseTo(100, 1);

    expect(shortestAngleDelta(0.1, Math.PI * 2 - 0.1)).toBeCloseTo(-0.2, 4);
    expect(dampingFromRatio(520, 0.78, 1)).toBeCloseTo(35.573, 2);
  });

  it("degrades glass tier automatically when > 1.5ms/frame budget is exceeded", () => {
    const tracker = new FilterBudgetTracker("webgpu", 10, 3);
    expect(GLASS_BUDGET_MS).toBe(1.5);
    expect(tracker.getTier()).toBe("webgpu");

    // Passes within budget keep webgpu
    tracker.recordPass(0.9);
    tracker.recordPass(1.1);
    expect(tracker.getTier()).toBe("webgpu");

    // 3 consecutive passes above 1.5ms demote webgpu -> css
    tracker.triggerOverrun(2.4, 3);
    expect(tracker.getTier()).toBe("css");

    // 3 more consecutive overruns demote css -> flat
    tracker.triggerOverrun(2.8, 3);
    expect(tracker.getTier()).toBe("flat");

    // Never drops below flat
    tracker.triggerOverrun(5.0, 4);
    expect(tracker.getTier()).toBe("flat");
  });

  it("guards SharedBackdropRegistry against detached nodes and clears on dispose()", () => {
    const reg = new SharedBackdropRegistry();
    expect(reg.capture("missing", null)).toBeNull();
    const detached = document.createElement("div");
    expect(reg.capture("detached", detached)).toBeNull();
    reg.dispose();
    expect(reg.getRegions()).toEqual([]);
  });
});
