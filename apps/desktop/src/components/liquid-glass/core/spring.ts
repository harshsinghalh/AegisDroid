/**
 * Velocity-preserving interruptible critically damped spring solver.
 * Shared across the Kites Motion sidebar, sliding lens highlights, and MetallicGlassSendButton.
 */
export interface SpringConfig {
  stiffness: number;
  damping: number;
  mass?: number;
}

export interface SpringState {
  value: number;
  velocity: number;
  target: number;
}

export function stepSpring(
  state: SpringState,
  config: SpringConfig,
  dtSeconds: number,
  restEpsilon = 0.001,
): { state: SpringState; settled: boolean } {
  const mass = Math.max(0.01, config.mass ?? 1);
  const k = Math.max(0.01, config.stiffness);
  const d = Math.max(0, config.damping);
  const clampedDt = Math.min(0.064, Math.max(0, dtSeconds));

  if (clampedDt === 0) {
    const settledNow =
      Math.abs(state.value - state.target) <= restEpsilon &&
      Math.abs(state.velocity) <= restEpsilon;
    return { state, settled: settledNow };
  }

  // Fixed substeps guarantee stability under high stiffness across 60/120/144Hz monitors.
  const substeps = Math.max(1, Math.ceil(clampedDt / 0.004));
  const h = clampedDt / substeps;

  let x = state.value;
  let v = state.velocity;
  const target = state.target;

  for (let i = 0; i < substeps; i++) {
    const accel = (-k * (x - target) - d * v) / mass;
    v += accel * h;
    x += v * h;
  }

  const settled =
    Math.abs(x - target) <= restEpsilon && Math.abs(v) <= restEpsilon;

  if (settled) {
    return {
      state: { value: target, velocity: 0, target },
      settled: true,
    };
  }

  return {
    state: { value: x, velocity: v, target },
    settled: false,
  };
}

/**
 * Shortest signed angular delta in radians [-pi, pi] so rotational springs never spin 350°.
 */
export function shortestAngleDelta(currentRad: number, targetRad: number): number {
  let diff = (targetRad - currentRad) % (Math.PI * 2);
  if (diff > Math.PI) diff -= Math.PI * 2;
  if (diff < -Math.PI) diff += Math.PI * 2;
  return diff;
}

/**
 * Converts damping ratio + stiffness (as used in LiquidGlassBottomBar.kt) to absolute damping.
 */
export function dampingFromRatio(
  stiffness: number,
  dampingRatio: number,
  mass = 1,
): number {
  return 2 * Math.sqrt(Math.max(0.01, stiffness) * Math.max(0.01, mass)) * dampingRatio;
}
