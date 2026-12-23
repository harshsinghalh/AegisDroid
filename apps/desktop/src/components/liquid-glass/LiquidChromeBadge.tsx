import type { ReactNode } from "react";

export interface LiquidChromeBadgeProps {
  children: ReactNode;
  tone?: "platinum" | "emerald" | "violet" | "warn" | "muted";
  className?: string;
}

const TONE_DOT: Record<NonNullable<LiquidChromeBadgeProps["tone"]>, string> = {
  platinum: "var(--ink-primary)",
  emerald: "var(--accent-emerald)",
  violet: "var(--accent-violet)",
  warn: "var(--accent-warn)",
  muted: "var(--ink-muted)",
};

/**
 * Companion Liquid-Chrome pill badge with concentric radius and specular hairline.
 */
export function LiquidChromeBadge({
  children,
  tone = "platinum",
  className = "",
}: LiquidChromeBadgeProps) {
  return (
    <span
      className={`inline-flex items-center gap-1.5 rounded-full px-2.5 py-0.5 text-[11px] font-medium tracking-tight whitespace-nowrap select-none ${className}`}
      style={{
        background:
          tone === "emerald"
            ? "var(--accent-emerald-soft)"
            : tone === "warn"
              ? "rgba(245, 185, 97, 0.14)"
              : "linear-gradient(180deg, rgba(255,255,255,0.10) 0%, rgba(255,255,255,0.03) 100%)",
        border: "1px solid var(--border-hairline)",
        boxShadow: "var(--specular-inset)",
        color:
          tone === "emerald"
            ? "var(--accent-emerald)"
            : tone === "warn"
              ? "var(--accent-warn)"
              : "var(--ink-primary)",
      }}
    >
      <span
        aria-hidden="true"
        className="h-1.5 w-1.5 rounded-full shrink-0"
        style={{ backgroundColor: TONE_DOT[tone] }}
      />
      {children}
    </span>
  );
}
