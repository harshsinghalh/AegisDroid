/**
 * Mathematically concentric nested border radii.
 * Ensures inner panels remain visually parallel to outer rounded shells.
 */
export function innerRadius(outerRadius: number, padding: number): number {
  if (!Number.isFinite(outerRadius) || !Number.isFinite(padding)) {
    return 0;
  }
  return Math.max(0, outerRadius - Math.max(0, padding));
}

/**
 * Returns an array of nested radii walking inward through uniform or variable padding layers.
 */
export function nestedRadii(outerRadius: number, paddings: readonly number[]): number[] {
  const result: number[] = [];
  let current = Math.max(0, outerRadius);
  for (const pad of paddings) {
    current = innerRadius(current, pad);
    result.push(current);
  }
  return result;
}

/**
 * Clamps a capsule/pill radius to half of the shortest element dimension.
 */
export function pillRadius(width: number, height: number, maxRadius = 36): number {
  const minSide = Math.max(0, Math.min(width, height));
  return Math.min(maxRadius, minSide / 2);
}

/**
 * Computes optimal squircle outer radius given an inner corner radius and bezel/padding gap.
 */
export function outerRadius(inner: number, padding: number): number {
  return Math.max(0, inner) + Math.max(0, padding);
}
