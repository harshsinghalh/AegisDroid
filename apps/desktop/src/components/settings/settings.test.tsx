import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useAegisStore } from "@/store/useAegisStore";
import { ConfirmDiffModal, computeWordDiff } from "./ConfirmDiffModal";
import { SettingsView } from "./SettingsView";

describe("ConfirmDiffModal & SettingsView behavior", () => {
  beforeEach(() => {
    useAegisStore.setState({
      settingsTab: "ai",
      aiConfig: {
        ...useAegisStore.getState().aiConfig,
        idleUnloadMinutes: 15,
      },
      aiStatus: {
        state: "Ready",
        activeBackend: "Ollama",
        activeModel: "llama3.2:3b",
        estimatedMemoryMb: 2100,
        lastError: null,
        idleUnloadMinutes: 15,
      },
      armBridge: {
        installed: false,
        targetAndroidApi: 36,
        manifest: null,
        error: null,
      },
    });
  });

  it("computes word-level diff segments and handles Esc, Enter, and backdrop cancel", () => {
    const diff = computeWordDiff("fps=60 mode=auto", "fps=120 mode=auto");
    expect(diff.some((s) => s.kind === "removed" && s.text === "fps=60")).toBe(true);
    expect(diff.some((s) => s.kind === "added" && s.text === "fps=120")).toBe(true);

    const onConfirm = vi.fn();
    const onCancel = vi.fn();
    render(
      <ConfirmDiffModal
        open
        title="Risky action"
        summary="Check diff"
        beforeText="fps=60"
        afterText="fps=120"
        destructive
        onConfirm={onConfirm}
        onCancel={onCancel}
      />,
    );

    const modal = screen.getByTestId("confirm-diff-modal");
    expect(modal.getAttribute("data-destructive")).toBe("true");
    expect(screen.getByTestId("confirm-word-diff").textContent).toContain("fps=120");

    fireEvent.keyDown(window, { key: "Escape" });
    expect(onCancel).toHaveBeenCalledTimes(1);

    fireEvent.keyDown(window, { key: "Enter" });
    expect(onConfirm).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByTestId("confirm-diff-backdrop"));
    expect(onCancel).toHaveBeenCalledTimes(2);
  });

  it("defaults AI idle auto-unload to 15 min and Sleep AI sets Sleeping (~0 MB)", async () => {
    render(<SettingsView />);
    const select = screen.getByTestId("idle-unload-select") as HTMLSelectElement;
    expect(select.value).toBe("15");

    fireEvent.click(screen.getByTestId("sleep-ai-btn"));
    await waitFor(() => {
      expect(screen.getByTestId("ai-status-badge").textContent).toContain("Sleeping (~0 MB)");
    });
  });

  it("keeps ARM Bridge slot empty by default and shows alert on invalid SHA-256", async () => {
    useAegisStore.setState({ settingsTab: "arm" });
    render(<SettingsView />);
    expect(screen.getByTestId("arm-bridge-panel").textContent).toContain("Empty slot");

    fireEvent.change(screen.getByTestId("arm-url-input"), {
      target: { value: "https://example.com/test.zip" },
    });
    fireEvent.change(screen.getByTestId("arm-sha-input"), {
      target: { value: "not-a-valid-sha" },
    });
    fireEvent.click(screen.getByTestId("arm-validate-btn"));

    await waitFor(() => {
      expect(screen.getByTestId("arm-bridge-error").textContent).toContain("SHA-256");
    });
  });
});
