import { useEffect, useId, useRef, type CSSProperties, type ReactNode } from "react";
import { useAegisStore } from "@/store/useAegisStore";
import { innerRadius } from "./core/concentric";
import { NON_INTERACTIVE_ARIA, nonInteractiveOverlayStyle } from "./dom/lens-layers";
import { sharedBackdrop } from "./dom/shared-backdrop";

export interface LiquidGlassPanelProps {
  children: ReactNode;
  outerRadius?: number;
  padding?: number;
  className?: string;
  contentClassName?: string;
  style?: CSSProperties;
  "data-testid"?: string;
}

/**
 * Region-scoped Liquid Glass wrapper panel honoring concentric radii,
 * data-glass-tier degradation, and non-interactive specular lens overlays.
 */
export function LiquidGlassPanel({
  children,
  outerRadius = 16,
  padding = 0,
  className = "",
  contentClassName = "",
  style,
  "data-testid": testId,
}: LiquidGlassPanelProps) {
  const glassTier = useAegisStore((s) => s.glassTier);
  const id = useId();
  const panelRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const el = panelRef.current;
    if (!el) return;
    sharedBackdrop.capture(id, el);
    const ro = new ResizeObserver(() => {
      sharedBackdrop.capture(id, el);
    });
    ro.observe(el);
    return () => {
      ro.disconnect();
      sharedBackdrop.release(id);
    };
  }, [id]);

  const lensRadius = innerRadius(outerRadius, Math.min(1, padding));

  return (
    <div
      ref={panelRef}
      data-glass-tier={glassTier}
      data-testid={testId}
      className={`aegis-glass-panel ${className}`}
      style={{
        borderRadius: `${outerRadius}px`,
        padding: padding > 0 ? `${padding}px` : undefined,
        ...style,
      }}
    >
      <div
        {...NON_INTERACTIVE_ARIA}
        style={{
          ...nonInteractiveOverlayStyle(lensRadius),
          background:
            "linear-gradient(180deg, rgba(255,255,255,0.06) 0%, rgba(255,255,255,0) 32%)",
        }}
      />
      <div className={`relative z-[1] ${contentClassName}`}>{children}</div>
    </div>
  );
}
