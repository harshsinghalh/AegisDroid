import { describe, expect, it } from "vitest";
import {
  SIDEBAR_DRAWER_DEFAULT_WIDTH,
  SIDEBAR_DRAWER_MAX_WIDTH,
  SIDEBAR_RAIL_WIDTH,
  SIDEBAR_SNAP_THRESHOLD,
  SIDEBAR_SPRING,
  computeDraggedDrawerWidth,
  computeDrawerContentOpacity,
  resolveSidebarSnapTarget,
} from "./constants";

describe("Kites Motion sidebar physics & geometry", () => {
  it("matches exact rail, drawer, clamp, threshold, and spring specifications", () => {
    expect(SIDEBAR_RAIL_WIDTH).toBe(52);
    expect(SIDEBAR_DRAWER_DEFAULT_WIDTH).toBe(236);
    expect(SIDEBAR_DRAWER_MAX_WIDTH).toBe(280);
    expect(SIDEBAR_SNAP_THRESHOLD).toBe(118);
    expect(SIDEBAR_SPRING).toEqual({ stiffness: 420, damping: 36, mass: 0.8 });
  });

  it("clamps and rubber-bands dragged widths cleanly within [0..280px]", () => {
    expect(computeDraggedDrawerWidth(-50)).toBe(0);
    expect(computeDraggedDrawerWidth(0)).toBe(0);
    expect(computeDraggedDrawerWidth(150)).toBe(150);
    expect(computeDraggedDrawerWidth(236)).toBe(236);
    const pulled = computeDraggedDrawerWidth(340);
    expect(pulled).toBeGreaterThan(236);
    expect(pulled).toBeLessThanOrEqual(280);
    expect(computeDraggedDrawerWidth(10000)).toBeLessThanOrEqual(280);
  });

  it("snaps closed below 50% threshold (118px) and open at or above it", () => {
    expect(resolveSidebarSnapTarget(0)).toBe(0);
    expect(resolveSidebarSnapTarget(117.9)).toBe(0);
    expect(resolveSidebarSnapTarget(118)).toBe(236);
    expect(resolveSidebarSnapTarget(260)).toBe(236);
  });

  it("fades drawer label opacity smoothly before narrow collapse", () => {
    expect(computeDrawerContentOpacity(0)).toBe(0);
    expect(computeDrawerContentOpacity(60)).toBe(0);
    expect(computeDrawerContentOpacity(120)).toBeGreaterThan(0);
    expect(computeDrawerContentOpacity(120)).toBeLessThan(1);
    expect(computeDrawerContentOpacity(236)).toBe(1);
  });
});
