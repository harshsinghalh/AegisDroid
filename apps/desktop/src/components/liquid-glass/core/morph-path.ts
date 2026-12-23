import { sdRoundedBox, smin, type SdfRoundedRect } from "./union";

export interface MorphShapeSpec {
  width: number;
  height: number;
  radius: number;
}

/**
 * Interpolates two rounded-rect shapes cleanly and returns a rounded SVG path string.
 */
export function morphRoundedRectPath(
  from: MorphShapeSpec,
  to: MorphShapeSpec,
  t: number,
): string {
  const clamped = Math.min(1, Math.max(0, t));
  const w = Math.max(0, from.width + (to.width - from.width) * clamped);
  const h = Math.max(0, from.height + (to.height - from.height) * clamped);
  const rRaw = from.radius + (to.radius - from.radius) * clamped;
  const r = Math.min(Math.max(0, rRaw), Math.min(w, h) / 2);

  if (w === 0 || h === 0) return "";

  const f = (n: number) => n.toFixed(2);
  return [
    `M ${f(r)} 0`,
    `L ${f(w - r)} 0`,
    `A ${f(r)} ${f(r)} 0 0 1 ${f(w)} ${f(r)}`,
    `L ${f(w)} ${f(h - r)}`,
    `A ${f(r)} ${f(r)} 0 0 1 ${f(w - r)} ${f(h)}`,
    `L ${f(r)} ${f(h)}`,
    `A ${f(r)} ${f(r)} 0 0 1 0 ${f(h - r)}`,
    `L 0 ${f(r)}`,
    `A ${f(r)} ${f(r)} 0 0 1 ${f(r)} 0`,
    "Z",
  ].join(" ");
}

/**
 * Evaluates a contour sample ring for a smooth-union pair of rounded boxes,
 * producing a closed SVG path usable as a clip-path or fallback lens outline.
 */
export function buildSdfUnionSvgPath(
  a: SdfRoundedRect,
  b: SdfRoundedRect,
  smoothness = 14,
  segments = 48,
): string {
  const cx = (a.cx + b.cx) * 0.5;
  const cy = (a.cy + b.cy) * 0.5;
  const maxReach =
    Math.hypot(Math.abs(a.cx - b.cx) + a.halfW + b.halfW, Math.abs(a.cy - b.cy) + a.halfH + b.halfH) +
    smoothness;

  const pts: string[] = [];
  const count = Math.max(12, segments);

  for (let i = 0; i < count; i++) {
    const theta = (i / count) * Math.PI * 2;
    const dx = Math.cos(theta);
    const dy = Math.sin(theta);

    let lo = 0;
    let hi = maxReach;
    for (let iter = 0; iter < 14; iter++) {
      const mid = (lo + hi) * 0.5;
      const px = cx + dx * mid;
      const py = cy + dy * mid;
      const d = smin(
        sdRoundedBox(px - a.cx, py - a.cy, a.halfW, a.halfH, a.radius),
        sdRoundedBox(px - b.cx, py - b.cy, b.halfW, b.halfH, b.radius),
        smoothness,
      );
      if (d <= 0) lo = mid;
      else hi = mid;
    }
    const x = cx + dx * lo;
    const y = cy + dy * lo;
    pts.push(`${i === 0 ? "M" : "L"} ${x.toFixed(2)} ${y.toFixed(2)}`);
  }

  return `${pts.join(" ")} Z`;
}
