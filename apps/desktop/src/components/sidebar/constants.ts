/**
 * Exact Kites Motion Draggable Collapsing Sidebar physical & geometry tokens.
 */
export const SIDEBAR_RAIL_WIDTH = 52;
export const SIDEBAR_DRAWER_DEFAULT_WIDTH = 236;
export const SIDEBAR_DRAWER_MIN_WIDTH = 0;
export const SIDEBAR_DRAWER_MAX_WIDTH = 280;
export const SIDEBAR_SNAP_THRESHOLD = SIDEBAR_DRAWER_DEFAULT_WIDTH * 0.5; // 118px

export const SIDEBAR_SPRING = {
  stiffness: 420,
  damping: 36,
  mass: 0.8,
} as const;

/**
 * Applies rubber-banding past the default 236px expanded width, strictly clamped to [0..280px].
 */
export function computeDraggedDrawerWidth(rawWidth: number): number {
  if (!Number.isFinite(rawWidth)) return SIDEBAR_DRAWER_DEFAULT_WIDTH;
  if (rawWidth <= SIDEBAR_DRAWER_MIN_WIDTH) return SIDEBAR_DRAWER_MIN_WIDTH;
  if (rawWidth <= SIDEBAR_DRAWER_DEFAULT_WIDTH) return rawWidth;
  const overshoot = rawWidth - SIDEBAR_DRAWER_DEFAULT_WIDTH;
  const maxOvershoot = SIDEBAR_DRAWER_MAX_WIDTH - SIDEBAR_DRAWER_DEFAULT_WIDTH;
  const resisted = maxOvershoot * (1 - Math.exp(-overshoot / 68));
  return Math.min(SIDEBAR_DRAWER_MAX_WIDTH, SIDEBAR_DRAWER_DEFAULT_WIDTH + resisted);
}

/**
 * Returns snap target on drag release using the 50% (118px) threshold.
 */
export function resolveSidebarSnapTarget(currentWidth: number): number {
  return currentWidth < SIDEBAR_SNAP_THRESHOLD
    ? SIDEBAR_DRAWER_MIN_WIDTH
    : SIDEBAR_DRAWER_DEFAULT_WIDTH;
}

/**
 * Computes smooth label opacity across drawer width progress with zero wrapping jitter.
 */
export function computeDrawerContentOpacity(width: number): number {
  const start = 64;
  const end = 176;
  if (width <= start) return 0;
  if (width >= end) return 1;
  return (width - start) / (end - start);
}
