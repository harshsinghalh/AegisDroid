import { act, fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { AiPromptBar } from "./AiPromptBar";
import { MetallicGlassSendButton, resetSendBtnRenderCounter } from "./MetallicGlassSendButton";
import { computePointerTracking } from "./sendButtonMath";

describe("MetallicGlassSendButton optics & zero-rerender contract", () => {
  it("guards atan2(0,0) without NaN and clamps proximity/halo accurately", () => {
    const origin = computePointerTracking(100, 100, 100, 100);
    expect(Number.isNaN(origin.angleRad)).toBe(false);
    expect(origin.angleRad).toBe(0);
    expect(origin.proximity).toBe(1);
    expect(origin.haloOpacity).toBeCloseTo(0.35, 5);

    const far = computePointerTracking(400, 100, 100, 100);
    expect(far.proximity).toBe(0);
    expect(far.haloOpacity).toBe(0);

    const half = computePointerTracking(220, 100, 100, 100);
    expect(half.proximity).toBeCloseTo(0.5, 4);
    expect(half.haloOpacity).toBeCloseTo(0.175, 4);
    expect(half.cssAngleDeg).toBeCloseTo(90, 2);
  });

  it("triggers ZERO React re-renders across 45 mousemove events", () => {
    resetSendBtnRenderCounter();
    const onSend = vi.fn();
    render(<MetallicGlassSendButton onSend={onSend} />);
    const btn = screen.getByTestId("metallic-send-button");
    btn.getBoundingClientRect = () =>
      ({ left: 100, top: 100, width: 40, height: 40, right: 140, bottom: 140, x: 100, y: 100, toJSON: () => {} }) as DOMRect;

    const initialRenders = window.__sendBtnRenders ?? 0;
    expect(initialRenders).toBeGreaterThan(0);

    act(() => {
      for (let i = 0; i < 45; i++) {
        const theta = (i / 45) * Math.PI * 2;
        window.dispatchEvent(
          new MouseEvent("mousemove", {
            clientX: 120 + Math.cos(theta) * 80,
            clientY: 120 + Math.sin(theta) * 80,
          }),
        );
      }
    });

    expect(window.__sendBtnRenders).toBe(initialRenders);
    expect(btn.style.getPropertyValue("--btn-angle")).toContain("deg");
  });

  it("collapses and expands AiPromptBar with Ctrl+Space", () => {
    render(<AiPromptBar />);
    expect(screen.getByTestId("ai-prompt-bar")).toBeTruthy();

    fireEvent.keyDown(window, { key: " ", code: "Space", ctrlKey: true });
    expect(screen.getByTestId("ai-bar-restore-pill")).toBeTruthy();

    fireEvent.keyDown(window, { key: " ", code: "Space", ctrlKey: true });
    expect(screen.getByTestId("ai-prompt-bar")).toBeTruthy();
  });
});
