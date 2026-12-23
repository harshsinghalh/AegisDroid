/**
 * Pure optical tracking math for MetallicGlassSendButton.
 * Guaranteed NaN-free even when pointer lies strictly on button center (dx=0, dy=0).
 */
export const SEND_BTN_PROXIMITY_RADIUS = 240;
export const SEND_BTN_MAX_HALO_OPACITY = 0.35;
export const CHROMA_OFFSET_DEG = 14;
export const CAUSTIC_OFFSET_DEG = 180;

export const CHROMA_COLORS = {
  cyan: "#7BF0FF",
  peach: "#FFD29D",
  violet: "#C49BFF",
  obsidianCore: "#090A0D",
} as const;

export interface SendButtonTrackingSample {
  angleRad: number;
  cssAngleDeg: number;
  distancePx: number;
  proximity: number;
  haloOpacity: number;
}

export function clamp01(value: number): number {
  if (!Number.isFinite(value)) return 0;
  return Math.min(1, Math.max(0, value));
}

export function computePointerTracking(
  pointerX: number,
  pointerY: number,
  centerX: number,
  centerY: number,
  radiusPx = SEND_BTN_PROXIMITY_RADIUS,
): SendButtonTrackingSample {
  const dx = pointerX - centerX;
  const dy = pointerY - centerY;
  const isOrigin = Math.abs(dx) < 1e-9 && Math.abs(dy) < 1e-9;
  const angleRad = isOrigin ? 0 : Math.atan2(dy, dx);
  const distancePx = isOrigin ? 0 : Math.hypot(dx, dy);
  const safeRadius = Math.max(1, radiusPx);
  const proximity = clamp01(1 - distancePx / safeRadius);
  // Convert math angle (0 = +X east) to CSS conic-gradient angle (0deg = -Y north).
  const cssAngleDeg = ((angleRad * 180) / Math.PI + 90 + 360) % 360;
  const haloOpacity = SEND_BTN_MAX_HALO_OPACITY * proximity;

  return {
    angleRad,
    cssAngleDeg,
    distancePx,
    proximity,
    haloOpacity,
  };
}
