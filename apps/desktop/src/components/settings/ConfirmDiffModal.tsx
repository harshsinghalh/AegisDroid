import { useEffect, useMemo, useState } from "react";
import { AlertTriangle } from "lucide-react";
import { useAegisStore } from "@/store/useAegisStore";

export interface DiffSegment {
  kind: "same" | "removed" | "added";
  text: string;
}

/**
 * Simple word-level diff helper for previewing risky AI actions before execution.
 */
export function computeWordDiff(before: string, after: string): DiffSegment[] {
  const a = before.trim().length > 0 ? before.trim().split(/(\s+)/) : [];
  const b = after.trim().length > 0 ? after.trim().split(/(\s+)/) : [];

  const out: DiffSegment[] = [];
  const max = Math.max(a.length, b.length);
  for (let i = 0; i < max; i++) {
    const left = a[i];
    const right = b[i];
    if (left === right && left !== undefined) {
      out.push({ kind: "same", text: left });
    } else {
      if (left !== undefined) out.push({ kind: "removed", text: left });
      if (right !== undefined) out.push({ kind: "added", text: right });
    }
  }
  return out;
}

export interface ConfirmDiffModalProps {
  open: boolean;
  title: string;
  summary: string;
  beforeText?: string;
  afterText?: string;
  confirmLabel?: string;
  cancelLabel?: string;
  destructive?: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}

/**
 * 420px tactile confirmation modal with word-diff preview:
 * - Enter 0.24s (rising 16px + fade), Exit 0.20s, reduced-motion fade only
 * - Esc or dim-backdrop click cancels, Enter confirms
 * - Destructive red accent variant for risky actions
 */
export function ConfirmDiffModal({
  open,
  title,
  summary,
  beforeText = "",
  afterText = "",
  confirmLabel = "Confirm Action",
  cancelLabel = "Cancel",
  destructive = false,
  onConfirm,
  onCancel,
}: ConfirmDiffModalProps) {
  const reducedMotion = useAegisStore((s) => s.reducedMotion);
  const [rendered, setRendered] = useState(open);
  const [exiting, setExiting] = useState(false);

  useEffect(() => {
    if (open) {
      setRendered(true);
      setExiting(false);
      return;
    }
    if (!rendered) return;
    setExiting(true);
    const timer = window.setTimeout(() => {
      setRendered(false);
      setExiting(false);
    }, reducedMotion ? 120 : 200);
    return () => window.clearTimeout(timer);
  }, [open, rendered, reducedMotion]);

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (ev: KeyboardEvent) => {
      if (ev.key === "Escape") {
        ev.preventDefault();
        onCancel();
      } else if (ev.key === "Enter") {
        ev.preventDefault();
        onConfirm();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [open, onCancel, onConfirm]);

  const diff = useMemo(
    () => (beforeText || afterText ? computeWordDiff(beforeText, afterText) : []),
    [beforeText, afterText],
  );

  if (!rendered) return null;

  const animName = exiting
    ? reducedMotion
      ? "aegisFadeOut"
      : "aegisModalOut"
    : reducedMotion
      ? "aegisFadeIn"
      : "aegisModalIn";

  return (
    <div
      data-testid="confirm-diff-backdrop"
      onClick={onCancel}
      className="fixed inset-0 z-[80] flex items-center justify-center bg-black/60 p-4 backdrop-blur-sm"
      style={{
        animation: `${exiting ? "aegisFadeOut" : "aegisFadeIn"} ${exiting ? "0.20s" : "0.24s"} ease forwards`,
      }}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby="confirm-diff-title"
        data-testid="confirm-diff-modal"
        data-destructive={destructive ? "true" : "false"}
        onClick={(e) => e.stopPropagation()}
        className="w-full max-w-[420px] rounded-2xl border p-5 shadow-2xl"
        style={{
          width: "420px",
          backgroundColor: "var(--bg-elevated)",
          borderColor: destructive ? "rgba(248, 113, 113, 0.38)" : "var(--border-strong)",
          boxShadow: "var(--specular-inset), 0 24px 60px rgba(0, 0, 0, 0.6)",
          animation: `${animName} ${exiting ? "0.20s" : "0.24s"} cubic-bezier(0.22, 1, 0.36, 1) forwards`,
        }}
      >
        <div className="flex items-start gap-3">
          {destructive && (
            <div className="mt-0.5 flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-[var(--accent-danger-soft)] text-[var(--accent-danger)]">
              <AlertTriangle size={16} />
            </div>
          )}
          <div className="min-w-0">
            <h2
              id="confirm-diff-title"
              role="heading"
              aria-level={2}
              className="text-[15px] font-semibold tracking-tight text-[var(--ink-primary)]"
            >
              {title}
            </h2>
            <p className="mt-1 text-[12.5px] leading-relaxed text-[var(--ink-secondary)]">
              {summary}
            </p>
          </div>
        </div>

        {diff.length > 0 && (
          <div
            data-testid="confirm-word-diff"
            className="mt-4 rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-base)] p-3 font-mono text-[11.5px] leading-relaxed break-words"
          >
            {diff.map((seg, idx) => {
              if (seg.kind === "removed") {
                return (
                  <span
                    key={idx}
                    className="rounded px-0.5 line-through"
                    style={{
                      backgroundColor: "var(--accent-danger-soft)",
                      color: "var(--accent-danger)",
                    }}
                  >
                    {seg.text}
                  </span>
                );
              }
              if (seg.kind === "added") {
                return (
                  <span
                    key={idx}
                    className="rounded px-0.5"
                    style={{
                      backgroundColor: "var(--accent-emerald-soft)",
                      color: "var(--accent-emerald)",
                    }}
                  >
                    {seg.text}
                  </span>
                );
              }
              return <span key={idx}>{seg.text}</span>;
            })}
          </div>
        )}

        <div className="mt-5 flex items-center justify-end gap-2">
          <button
            type="button"
            onClick={onCancel}
            className="h-9 rounded-lg border border-[var(--border-hairline)] bg-transparent px-3.5 text-[12.5px] font-medium text-[var(--ink-secondary)] hover:bg-[var(--bg-hover)] hover:text-[var(--ink-primary)] transition-colors cursor-pointer"
          >
            {cancelLabel}
          </button>
          <button
            type="button"
            onClick={onConfirm}
            className="h-9 rounded-lg px-4 text-[12.5px] font-semibold transition-colors cursor-pointer"
            style={{
              backgroundColor: destructive ? "var(--accent-danger)" : "var(--accent-emerald)",
              color: destructive ? "#FFFFFF" : "var(--ink-on-accent)",
            }}
          >
            {confirmLabel}
          </button>
        </div>
      </div>
    </div>
  );
}
