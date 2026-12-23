import type { GlassMaterial } from "./materials";

export interface RefractionSample {
  dx: number;
  dy: number;
  fresnel: number;
  redOffset: [number, number];
  greenOffset: [number, number];
  blueOffset: [number, number];
}

/**
 * Schlick Fresnel approximation for glass-air interface.
 */
export function schlickFresnel(cosTheta: number, ior: number): number {
  const clamped = Math.min(1, Math.max(0, cosTheta));
  const f0 = ((1 - ior) / (1 + ior)) ** 2;
  return f0 + (1 - f0) * (1 - clamped) ** 5;
}

/**
 * Computes Snell-style edge refraction vector and RGB chromatic dispersion offsets
 * along an inward SDF surface normal.
 */
export function computeEdgeRefraction(
  normalX: number,
  normalY: number,
  edgeDepthPx: number,
  material: Pick<GlassMaterial, "ior" | "refractionHeight" | "refractionOffset" | "dispersion">,
): RefractionSample {
  const len = Math.hypot(normalX, normalY) || 1;
  const nx = normalX / len;
  const ny = normalY / len;

  const h = Math.max(1, material.refractionHeight);
  const t = Math.min(1, Math.max(0, 1 - Math.max(0, edgeDepthPx) / h));
  const slope = Math.sin(t * Math.PI * 0.5);

  const nRatio = 1 / Math.max(1.01, material.ior);
  const cosI = Math.min(1, Math.max(0, 1 - slope * 0.85));
  const sin2T = nRatio * nRatio * (1 - cosI * cosI);
  const deflect = sin2T >= 1 ? 1 : Math.sqrt(Math.max(0, sin2T));

  const mag = deflect * slope * material.refractionOffset * 0.25;
  const dx = nx * mag;
  const dy = ny * mag;

  const disp = material.dispersion * slope * 1.4;
  return {
    dx,
    dy,
    fresnel: schlickFresnel(cosI, material.ior),
    redOffset: [dx * (1 + disp * 0.14), dy * (1 + disp * 0.14)],
    greenOffset: [dx, dy],
    blueOffset: [dx * (1 - disp * 0.14), dy * (1 - disp * 0.14)],
  };
}
