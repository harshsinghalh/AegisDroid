import type { GlassTier } from "@/types/ipc";
import mapsShaderSource from "./maps.wgsl?raw";

export interface GlassCapabilities {
  tier: GlassTier;
  webgpuAvailable: boolean;
  shaderLoaded: boolean;
  adapterInfo: string | null;
}

const FALLBACK_ORDER: readonly GlassTier[] = ["webgpu", "css", "flat"];

export function getMapsWgslSource(): string {
  return mapsShaderSource;
}

export function prefersReducedTransparency(): boolean {
  if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
    return false;
  }
  return window.matchMedia("(prefers-reduced-transparency: reduce)").matches;
}

export function demoteGlassTier(current: GlassTier): GlassTier {
  const idx = FALLBACK_ORDER.indexOf(current);
  if (idx === -1 || idx >= FALLBACK_ORDER.length - 1) return "flat";
  return FALLBACK_ORDER[idx + 1];
}

export async function probeGlassCapabilities(): Promise<GlassCapabilities> {
  if (prefersReducedTransparency()) {
    return {
      tier: "flat",
      webgpuAvailable: false,
      shaderLoaded: Boolean(mapsShaderSource),
      adapterInfo: "reduced-transparency",
    };
  }

  const nav = typeof navigator !== "undefined" ? navigator : undefined;
  if (!nav || !nav.gpu) {
    return {
      tier: "css",
      webgpuAvailable: false,
      shaderLoaded: Boolean(mapsShaderSource),
      adapterInfo: null,
    };
  }

  try {
    const adapter = await nav.gpu.requestAdapter({ powerPreference: "low-power" });
    if (!adapter) {
      return {
        tier: "css",
        webgpuAvailable: false,
        shaderLoaded: Boolean(mapsShaderSource),
        adapterInfo: null,
      };
    }

    const label = adapter.info?.description || adapter.info?.architecture || "webgpu-adapter";
    return {
      tier: "webgpu",
      webgpuAvailable: true,
      shaderLoaded: Boolean(mapsShaderSource),
      adapterInfo: label,
    };
  } catch {
    return {
      tier: "css",
      webgpuAvailable: false,
      shaderLoaded: Boolean(mapsShaderSource),
      adapterInfo: null,
    };
  }
}

export function applyGlassTierAttribute(tier: GlassTier): void {
  if (typeof document === "undefined") return;
  document.documentElement.setAttribute("data-glass-tier", tier);
}
