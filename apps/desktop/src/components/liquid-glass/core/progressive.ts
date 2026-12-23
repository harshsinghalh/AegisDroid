/**
 * Multi-stop progressive edge blur stack avoiding a single harsh backdrop cutoff.
 */
export interface ProgressiveBlurStop {
  blurPx: number;
  maskGradient: string;
}

export function createProgressiveBlurStops(
  maxBlurPx: number,
  edge: "top" | "bottom" | "left" | "right" = "bottom",
  steps = 4,
): ProgressiveBlurStop[] {
  const safeSteps = Math.max(2, Math.min(6, Math.round(steps)));
  const safeMax = Math.max(0, maxBlurPx);
  const dir =
    edge === "bottom"
      ? "to bottom"
      : edge === "top"
        ? "to top"
        : edge === "left"
          ? "to left"
          : "to right";

  const stops: ProgressiveBlurStop[] = [];
  for (let i = 0; i < safeSteps; i++) {
    const start = (i / safeSteps) * 100;
    const mid = ((i + 0.5) / safeSteps) * 100;
    const end = ((i + 1) / safeSteps) * 100;
    const ratio = (i + 1) / safeSteps;
    const blurPx = Number((safeMax * ratio * ratio).toFixed(2));
    stops.push({
      blurPx,
      maskGradient: `linear-gradient(${dir}, transparent ${start.toFixed(1)}%, black ${mid.toFixed(1)}%, black ${end.toFixed(1)}%)`,
    });
  }
  return stops;
}
