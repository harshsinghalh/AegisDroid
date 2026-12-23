import { describe, expect, it } from "vitest";
import {
  buildDefaultAiConfig,
  buildEmptyArmBridgeStatus,
  buildHonestMockBenchmarks,
  buildHonestMockPreflight,
  buildHonestMockTelemetry,
  classifyPackageExtension,
  formatAegisError,
  ipc,
  isValidSha256Hex,
} from "./ipc";
import {
  DEFAULT_IDLE_UNLOAD_MINUTES,
  IDLE_UNLOAD_PRESETS,
  VERIFIED_GUEST_IMAGES,
  VERIFIED_SIDECARS,
} from "@/types/ipc";

describe("ipc mock-ui-preview honesty & contract validation", () => {
  it("reports honest awaiting_whpx_host preflight with zero fake FPS", () => {
    const preflight = buildHonestMockPreflight();
    expect(preflight.state).toBe("awaiting_whpx_host");
    expect(preflight.runtimeMode).toBe("mock-ui-preview");
    expect(preflight.whpxPresent).toBe(false);

    const telemetry = buildHonestMockTelemetry();
    expect(telemetry.fpsAvg).toBeNull();
    expect(telemetry.fps1pLow).toBeNull();
    expect(telemetry.sparklineMs).toEqual([]);
    expect(telemetry.status).toBe("pending_windows_whpx_hardware");

    const benchmarks = buildHonestMockBenchmarks();
    expect(benchmarks.overallStatus).toBe("pending_windows_whpx_hardware");
    const whpxRows = benchmarks.metrics.filter((m) => m.category === "hypervisor");
    expect(whpxRows.length).toBeGreaterThan(0);
    for (const row of whpxRows) {
      expect(row.value).toBeNull();
      expect(row.status).toBe("pending_windows_whpx_hardware");
    }
  });

  it("defaults AI idle auto-unload to 15 minutes within [5, 15, 30, 60, 240]", () => {
    const cfg = buildDefaultAiConfig();
    expect(DEFAULT_IDLE_UNLOAD_MINUTES).toBe(15);
    expect(cfg.idleUnloadMinutes).toBe(15);
    expect(IDLE_UNLOAD_PRESETS).toEqual([5, 15, 30, 60, 240]);
    expect(cfg.allowRemote).toBe(false);
  });

  it("keeps ARM bridge slot empty by default and validates SHA-256 hex length", async () => {
    const status = buildEmptyArmBridgeStatus();
    expect(status.installed).toBe(false);
    expect(status.manifest).toBeNull();

    expect(isValidSha256Hex("a".repeat(64))).toBe(true);
    expect(isValidSha256Hex("deadbeef")).toBe(false);
    expect(isValidSha256Hex("z".repeat(64))).toBe(false);

    await expect(
      ipc.validateAndImportArmBridgeUrl("https://example.com/bridge.zip", "short"),
    ).rejects.toMatchObject({ code: "SHA256_MISMATCH" });
  });

  it("pins verified sidecars (llama-server b13642, whisper b4938) and dual guest manifest", () => {
    expect(VERIFIED_SIDECARS.find((s) => s.id === "llama-server-vulkan")?.tag).toBe("b13642");
    expect(VERIFIED_SIDECARS.find((s) => s.id === "llama-server-cpu")?.tag).toBe("b13642");
    expect(VERIFIED_SIDECARS.find((s) => s.id === "whisper-cpp")?.tag).toBe("b4938");

    const aosp = VERIFIED_GUEST_IMAGES.find((e) => e.id === "aosp-x86_64-api36");
    const bliss = VERIFIED_GUEST_IMAGES.find((e) => e.id === "bliss-os-x86_64-v16.9.7");
    expect(aosp?.url).toContain("dl.google.com");
    expect(aosp?.expectedSha1).toBe("829c076e8ff448a336097ae25a355b495ba36e2c");
    expect(bliss?.url).toContain("sourceforge.net");
    expect(bliss?.expectedSha256).toBe("735cb962ec6bd92b62eb82a812831a38d79a0dfdf12b7973d2d0f7ab001ba68e");
  });

  it("classifies supported package formats and formats AegisError envelopes", () => {
    expect(classifyPackageExtension("game.apk")).toBe("Apk");
    expect(classifyPackageExtension("bundle.XAPK")).toBe("Xapk");
    expect(classifyPackageExtension("splits.apkm")).toBe("Apkm");
    expect(classifyPackageExtension("readme.txt")).toBeNull();

    expect(formatAegisError(new Error("boom"))).toMatchObject({
      code: "PROCESS_FAILED",
      message: "boom",
      recoverable: true,
    });
  });
});
