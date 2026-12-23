import { useRef, useState, type DragEvent, type ReactNode } from "react";
import { UploadCloud } from "lucide-react";
import { getSakugaEngine } from "@/components/sakuga/engine";
import { classifyPackageExtension, formatAegisError, ipc } from "@/lib/ipc";
import { useAegisStore } from "@/store/useAegisStore";

export interface ApkDropzoneProps {
  children: ReactNode;
}

/**
 * Viewport drag-and-drop handler accepting .apk, .xapk, and .apkm bundles.
 * Rejects unsupported extensions cleanly with a toast and displays SHA-256 preview plan.
 */
export function ApkDropzone({ children }: ApkDropzoneProps) {
  const [dragging, setDragging] = useState(false);
  const depthRef = useRef(0);
  const addQueuedPackage = useAegisStore((s) => s.addQueuedPackage);
  const pushToast = useAegisStore((s) => s.pushToast);

  const handleDragEnter = (ev: DragEvent<HTMLDivElement>) => {
    ev.preventDefault();
    depthRef.current += 1;
    if (!dragging) {
      setDragging(true);
      const rect = ev.currentTarget.getBoundingClientRect();
      getSakugaEngine().ring(rect.left + rect.width * 0.5, rect.top + rect.height * 0.5, {
        radius: 46,
        color: "#00FF88",
      });
    }
  };

  const handleDragOver = (ev: DragEvent<HTMLDivElement>) => {
    ev.preventDefault();
    ev.dataTransfer.dropEffect = "copy";
  };

  const handleDragLeave = (ev: DragEvent<HTMLDivElement>) => {
    ev.preventDefault();
    depthRef.current = Math.max(0, depthRef.current - 1);
    if (depthRef.current === 0) {
      setDragging(false);
    }
  };

  const handleDrop = async (ev: DragEvent<HTMLDivElement>) => {
    ev.preventDefault();
    depthRef.current = 0;
    setDragging(false);

    const file = ev.dataTransfer.files?.[0];
    if (!file) return;

    const ext = classifyPackageExtension(file.name);
    if (!ext) {
      pushToast({
        tone: "error",
        title: "Unsupported file format",
        detail: `Rejected "${file.name}". Drop .apk, .xapk, or .apkm packages only.`,
      });
      return;
    }

    try {
      const plan = await ipc.inspectPackageBundleMock(file);
      addQueuedPackage(plan);
      const rect = ev.currentTarget.getBoundingClientRect();
      getSakugaEngine().puff(rect.left + rect.width * 0.5, rect.top + rect.height * 0.5, {
        count: 6,
      });
      pushToast({
        tone: "success",
        title: `Queued ${plan.format}: ${plan.fileName}`,
        detail: `SHA-256: ${plan.sha256.slice(0, 16)}... (${Math.max(1, Math.round(plan.sizeBytes / 1024))} KB)`,
      });
    } catch (err) {
      const parsed = formatAegisError(err);
      pushToast({
        tone: "error",
        title: parsed.code,
        detail: parsed.message,
      });
    }
  };

  return (
    <div
      className="relative flex-1 min-h-0 flex flex-col"
      onDragEnter={handleDragEnter}
      onDragOver={handleDragOver}
      onDragLeave={handleDragLeave}
      onDrop={(ev) => void handleDrop(ev)}
      data-testid="apk-dropzone"
    >
      {children}

      {dragging && (
        <div
          data-testid="apk-dropzone-overlay"
          className="absolute inset-3 z-30 flex flex-col items-center justify-center rounded-2xl border-2 border-dashed border-[var(--accent-emerald)] bg-[var(--bg-base)]/90 backdrop-blur-md"
        >
          <UploadCloud size={32} className="mb-3 text-[var(--accent-emerald)]" />
          <p className="text-[14px] font-semibold text-[var(--ink-primary)]">
            Drop package to inspect & sideload
          </p>
          <p className="mt-1 font-mono text-[11.5px] text-[var(--ink-secondary)]">
            Accepts .apk · .xapk · .apkm (zip-slip checked + SHA-256 plan preview)
          </p>
        </div>
      )}
    </div>
  );
}
