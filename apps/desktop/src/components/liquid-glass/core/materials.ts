/**
 * Physical Liquid Glass material presets.
 * Seeded from AegisDroid obsidian tokens and verified newtube-liquid-glass optics:
 * refractionHeight=20, refractionOffset=66, dispersion=0.34, blurRadius=1.15, tintAlpha=0.045.
 */
export interface GlassMaterial {
  id: "obsidian" | "chrome" | "capsule" | "lightGlass";
  ior: number;
  tintHex: string;
  tintAlpha: number;
  frostPx: number;
  saturationPct: number;
  blurRadius: number;
  dispersion: number;
  refractionHeight: number;
  refractionOffset: number;
  borderAlpha: number;
  innerShadowAlpha: number;
  outerShadowAlpha: number;
}

export const GLASS_MATERIALS: Record<GlassMaterial["id"], GlassMaterial> = {
  obsidian: {
    id: "obsidian",
    ior: 1.5,
    tintHex: "#191d26",
    tintAlpha: 0.045,
    frostPx: 20,
    saturationPct: 160,
    blurRadius: 1.15,
    dispersion: 0.34,
    refractionHeight: 20,
    refractionOffset: 66,
    borderAlpha: 0.09,
    innerShadowAlpha: 0.1,
    outerShadowAlpha: 0.18,
  },
  chrome: {
    id: "chrome",
    ior: 1.52,
    tintHex: "#e8edf5",
    tintAlpha: 0.08,
    frostPx: 14,
    saturationPct: 145,
    blurRadius: 1.15,
    dispersion: 0.34,
    refractionHeight: 20,
    refractionOffset: 66,
    borderAlpha: 0.275,
    innerShadowAlpha: 0.14,
    outerShadowAlpha: 0.2,
  },
  capsule: {
    id: "capsule",
    ior: 1.48,
    tintHex: "#101216",
    tintAlpha: 0.045,
    frostPx: 20,
    saturationPct: 160,
    blurRadius: 1.15,
    dispersion: 0.34,
    refractionHeight: 20,
    refractionOffset: 66,
    borderAlpha: 0.08,
    innerShadowAlpha: 0.1,
    outerShadowAlpha: 0.15,
  },
  lightGlass: {
    id: "lightGlass",
    ior: 1.46,
    tintHex: "#f5f8fd",
    tintAlpha: 0.573,
    frostPx: 20,
    saturationPct: 150,
    blurRadius: 1.15,
    dispersion: 0.22,
    refractionHeight: 20,
    refractionOffset: 66,
    borderAlpha: 0.353,
    innerShadowAlpha: 0.08,
    outerShadowAlpha: 0.12,
  },
};

export function getGlassMaterial(
  preset: GlassMaterial["id"],
  theme: "dark" | "light",
): GlassMaterial {
  if (theme === "light" && preset === "obsidian") {
    return GLASS_MATERIALS.lightGlass;
  }
  return GLASS_MATERIALS[preset];
}
