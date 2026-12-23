import { Languages } from "lucide-react";
import { useAegisStore } from "@/store/useAegisStore";

/**
 * Toggleable Live OCR / Translation Overlay contract.
 * Displays real OCR boxes from Rust/ai-runtime when attached; otherwise shows an honest empty contract badge.
 */
export function OcrTranslatorOverlay() {
  const ocrOverlayVisible = useAegisStore((s) => s.ocrOverlayVisible);
  const ocrBoxes = useAegisStore((s) => s.ocrBoxes);

  if (!ocrOverlayVisible) return null;

  return (
    <div
      data-testid="ocr-translator-overlay"
      className="pointer-events-none absolute inset-0 z-[24] overflow-hidden rounded-[inherit]"
    >
      {ocrBoxes.length === 0 ? (
        <div className="absolute top-3 left-3 flex items-center gap-2 rounded-full border border-[var(--border-hairline)] bg-[var(--bg-elevated)]/92 px-3 py-1.5 text-[11px] text-[var(--ink-secondary)] backdrop-blur-md">
          <Languages size={13} className="text-[var(--accent-cyan)]" />
          <span>OCR / Translate ready — awaiting live guest frame</span>
        </div>
      ) : (
        ocrBoxes.map((box) => (
          <div
            key={box.id}
            className="absolute rounded-md border border-[var(--accent-cyan)]/60 bg-[var(--bg-base)]/88 px-2 py-1 text-[11px] text-[var(--ink-primary)]"
            style={{
              left: `${box.xNorm * 100}%`,
              top: `${box.yNorm * 100}%`,
              width: `${box.wNorm * 100}%`,
              minHeight: `${box.hNorm * 100}%`,
            }}
          >
            {box.translatedText}
          </div>
        ))
      )}
    </div>
  );
}
