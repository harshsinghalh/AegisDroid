import { dampingFromRatio } from "../core/spring";

/**
 * Sliding lens spring constants ported directly from
 * newtube-liquid-glass/integration/LiquidGlassBottomBar.kt
 * (dampingRatio = 0.78, stiffness = 520).
 */
export const SLIDING_LENS_SPRING = {
  type: "spring" as const,
  stiffness: 520,
  damping: dampingFromRatio(520, 0.78, 1),
  mass: 1,
  dampingRatio: 0.78,
};

/**
 * Instant zero-motion transition when prefers-reduced-motion is active.
 */
export const REDUCED_MOTION_TRANSITION = {
  duration: 0,
};

export function getLensTransition(reducedMotion: boolean) {
  return reducedMotion ? REDUCED_MOTION_TRANSITION : SLIDING_LENS_SPRING;
}
