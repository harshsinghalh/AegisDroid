/**
 * 2D signed-distance-field smooth-min union primitives for Liquid Glass shape blending.
 */

export function sdRoundedBox(
  px: number,
  py: number,
  halfW: number,
  halfH: number,
  radius: number,
): number {
  const r = Math.min(Math.max(0, radius), Math.min(halfW, halfH));
  const qx = Math.abs(px) - halfW + r;
  const qy = Math.abs(py) - halfH + r;
  const outsideX = Math.max(qx, 0);
  const outsideY = Math.max(qy, 0);
  const outside = Math.hypot(outsideX, outsideY);
  const inside = Math.min(Math.max(qx, qy), 0);
  return outside + inside - r;
}

/**
 * Polynomial smooth minimum (smin) for organic glass meniscus unions.
 */
export function smin(a: number, b: number, k = 12): number {
  if (k <= 0) return Math.min(a, b);
  const h = Math.max(k - Math.abs(a - b), 0) / k;
  return Math.min(a, b) - h * h * k * 0.25;
}

/**
 * Smooth union of two rounded rectangles positioned in local coordinates.
 */
export interface SdfRoundedRect {
  cx: number;
  cy: number;
  halfW: number;
  halfH: number;
  radius: number;
}

export function sdUnionRoundedRects(
  px: number,
  py: number,
  a: SdfRoundedRect,
  b: SdfRoundedRect,
  smoothness = 14,
): number {
  const da = sdRoundedBox(px - a.cx, py - a.cy, a.halfW, a.halfH, a.radius);
  const db = sdRoundedBox(px - b.cx, py - b.cy, b.halfW, b.halfH, b.radius);
  return smin(da, db, smoothness);
}
