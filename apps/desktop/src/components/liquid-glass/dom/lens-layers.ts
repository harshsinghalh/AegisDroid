import type { CSSProperties } from "react";

/**
 * Z-order layering table guaranteeing glass overlays remain non-interactive
 * and never block keyboard focus, screen readers, sidebar drags, or Sakuga VFX.
 */
export const LENS_Z_INDEX = {
  viewport: 10,
  keymapHud: 20,
  ocrOverlay: 24,
  dropzone: 30,
  sidebar: 40,
  aiBar: 50,
  modal: 80,
  toast: 90,
  sakugaCanvas: 2147483000,
} as const;

export function nonInteractiveOverlayStyle(radiusPx?: number): CSSProperties {
  return {
    position: "absolute",
    inset: 0,
    pointerEvents: "none",
    userSelect: "none",
    borderRadius: radiusPx !== undefined ? `${Math.max(0, radiusPx)}px` : "inherit",
  };
}

export const NON_INTERACTIVE_ARIA = {
  "aria-hidden": true as const,
};
