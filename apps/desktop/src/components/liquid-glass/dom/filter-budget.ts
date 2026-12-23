import type { GlassTier } from "@/types/ipc";
import { applyGlassTierAttribute, demoteGlassTier } from "../gpu/renderer";

export const GLASS_BUDGET_MS = 1.5;

export interface BudgetSnapshot {
  tier: GlassTier;
  movingAverageMs: number;
  lastSampleMs: number;
  overrunCount: number;
  budgetCapMs: number;
  degraded: boolean;
}

/**
 * Moving-window GPU pass budget tracker capped strictly at 1.5 ms/frame.
 * Automatically degrades active glass panels (webgpu -> css -> flat)
 * so UI chrome never steals frames from the Android game viewport.
 */
export class FilterBudgetTracker {
  private readonly windowSize: number;
  private readonly consecutiveLimit: number;
  private samples: number[] = [];
  private consecutiveOverruns = 0;
  private tier: GlassTier;
  private readonly listeners = new Set<(snapshot: BudgetSnapshot) => void>();

  constructor(initialTier: GlassTier = "css", windowSize = 12, consecutiveLimit = 3) {
    this.tier = initialTier;
    this.windowSize = Math.max(3, windowSize);
    this.consecutiveLimit = Math.max(1, consecutiveLimit);
  }

  getTier(): GlassTier {
    return this.tier;
  }

  setTier(tier: GlassTier): void {
    this.tier = tier;
    this.consecutiveOverruns = 0;
    this.samples = [];
    applyGlassTierAttribute(tier);
    this.emit(0);
  }

  recordPass(durationMs: number): BudgetSnapshot {
    const safeMs = Number.isFinite(durationMs) ? Math.max(0, durationMs) : 0;
    this.samples.push(safeMs);
    if (this.samples.length > this.windowSize) {
      this.samples.shift();
    }

    const avg = this.getMovingAverage();
    if (safeMs > GLASS_BUDGET_MS || avg > GLASS_BUDGET_MS) {
      this.consecutiveOverruns += 1;
    } else {
      this.consecutiveOverruns = 0;
    }

    if (this.consecutiveOverruns >= this.consecutiveLimit && this.tier !== "flat") {
      this.tier = demoteGlassTier(this.tier);
      this.consecutiveOverruns = 0;
      applyGlassTierAttribute(this.tier);
    }

    const snapshot = this.getSnapshot(safeMs);
    this.emit(safeMs);
    return snapshot;
  }

  triggerOverrun(sampleMs = 3.2, frames = this.consecutiveLimit): BudgetSnapshot {
    let snapshot = this.getSnapshot(0);
    for (let i = 0; i < Math.max(1, frames); i++) {
      snapshot = this.recordPass(sampleMs);
    }
    return snapshot;
  }

  getMovingAverage(): number {
    if (this.samples.length === 0) return 0;
    const sum = this.samples.reduce((acc, v) => acc + v, 0);
    return sum / this.samples.length;
  }

  getSnapshot(lastSampleMs = this.samples[this.samples.length - 1] ?? 0): BudgetSnapshot {
    return {
      tier: this.tier,
      movingAverageMs: Number(this.getMovingAverage().toFixed(3)),
      lastSampleMs: Number(lastSampleMs.toFixed(3)),
      overrunCount: this.consecutiveOverruns,
      budgetCapMs: GLASS_BUDGET_MS,
      degraded: this.tier !== "webgpu",
    };
  }

  subscribe(listener: (snapshot: BudgetSnapshot) => void): () => void {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  }

  reset(tier: GlassTier = "css"): void {
    this.setTier(tier);
  }

  private emit(lastSampleMs: number): void {
    const snap = this.getSnapshot(lastSampleMs);
    for (const listener of this.listeners) {
      listener(snap);
    }
  }
}

export const glassFilterBudget = new FilterBudgetTracker("css");

export function installGlassBudgetHooks(): () => void {
  if (typeof window === "undefined") return () => {};
  window.__triggerGlassBudgetOverrun = (sampleMs = 3.2, frames = 3) => {
    glassFilterBudget.triggerOverrun(sampleMs, frames);
  };
  window.__resetGlassBudget = () => {
    glassFilterBudget.reset("css");
  };
  return () => {
    delete window.__triggerGlassBudgetOverrun;
    delete window.__resetGlassBudget;
  };
}
