/**
 * Region-scoped shared backdrop registry mirroring newtube-liquid-glass LiquidGlassNavBridge.capture().
 * Tracks only panel bounding rects (never full-screen bitmap copies) with explicit dispose().
 */
export interface BackdropRegion {
  id: string;
  x: number;
  y: number;
  width: number;
  height: number;
  dpr: number;
  updatedAt: number;
}

export class SharedBackdropRegistry {
  private readonly regions = new Map<string, BackdropRegion>();
  private readonly listeners = new Set<(regions: readonly BackdropRegion[]) => void>();
  private disposed = false;

  capture(id: string, element: HTMLElement | null): BackdropRegion | null {
    if (this.disposed || !element || !element.isConnected) {
      return null;
    }
    const rect = element.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) {
      return null;
    }
    const dpr = typeof window !== "undefined" ? Math.min(2, window.devicePixelRatio || 1) : 1;
    const region: BackdropRegion = {
      id,
      x: Math.round(rect.left),
      y: Math.round(rect.top),
      width: Math.round(rect.width),
      height: Math.round(rect.height),
      dpr,
      updatedAt: performance.now(),
    };
    this.regions.set(id, region);
    this.emit();
    return region;
  }

  release(id: string): void {
    if (this.regions.delete(id)) {
      this.emit();
    }
  }

  getRegions(): readonly BackdropRegion[] {
    return Array.from(this.regions.values());
  }

  subscribe(listener: (regions: readonly BackdropRegion[]) => void): () => void {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  }

  private emit(): void {
    const snapshot = this.getRegions();
    for (const listener of this.listeners) {
      listener(snapshot);
    }
  }

  dispose(): void {
    this.disposed = true;
    this.regions.clear();
    this.listeners.clear();
  }
}

export const sharedBackdrop = new SharedBackdropRegistry();
