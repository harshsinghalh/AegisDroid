import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import {
  DEFAULT_IDLE_UNLOAD_MINUTES,
  DEFAULT_KEYMAP_PROFILES,
  VERIFIED_GUEST_IMAGES,
  VERIFIED_SIDECARS,
  type AegisError,
  type AiConfig,
  type AiEndpointInfo,
  type AiRuntimeStatus,
  type AppSettings,
  type ArmBridgeStatus,
  type AudioRingStats,
  type BenchmarkReport,
  type FrameTelemetry,
  type GuestImageManifest,
  type HostPreflightReport,
  type KeymapProfile,
  type OptionalSidecarSpec,
  type PackageBundlePlan,
  type ShellRuntimeMode,
  type VmInstanceConfig,
} from "@/types/ipc";

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && Boolean(window.__TAURI_INTERNALS__);
}

export function getRuntimeMode(): ShellRuntimeMode {
  return isTauriRuntime() ? "tauri" : "mock-ui-preview";
}

export function isAegisError(err: unknown): err is AegisError {
  if (typeof err !== "object" || err === null) return false;
  const candidate = err as Record<string, unknown>;
  return (
    typeof candidate.code === "string" &&
    typeof candidate.message === "string" &&
    typeof candidate.recoverable === "boolean"
  );
}

export function formatAegisError(err: unknown): AegisError {
  if (isAegisError(err)) return err;
  if (err instanceof Error) {
    return {
      code: "PROCESS_FAILED",
      message: err.message,
      recoverable: true,
    };
  }
  return {
    code: "PROCESS_FAILED",
    message: typeof err === "string" ? err : "Unexpected IPC error.",
    recoverable: true,
  };
}

export function isValidSha256Hex(value: string): boolean {
  return /^[0-9a-fA-F]{64}$/.test(value.trim());
}

export const SUPPORTED_PACKAGE_EXTENSIONS = [".apk", ".xapk", ".apkm"] as const;

export function classifyPackageExtension(fileName: string): "Apk" | "Xapk" | "Apkm" | null {
  const lower = fileName.trim().toLowerCase();
  if (lower.endsWith(".apk")) return "Apk";
  if (lower.endsWith(".xapk")) return "Xapk";
  if (lower.endsWith(".apkm")) return "Apkm";
  return null;
}

export function buildHonestMockPreflight(): HostPreflightReport {
  return {
    state: "awaiting_whpx_host",
    runtimeMode: "mock-ui-preview",
    platform: "browser-preview",
    arch: "x86_64",
    whpxPresent: false,
    hypervisorPresent: false,
    crosvmBundled: false,
    gpuName: null,
    memoryTotalMb: null,
    remediation:
      "Run AegisDroid on Windows 10 22H2+ or Windows 11 x64 with Windows Hypervisor Platform enabled to boot a guest VM.",
    notes: [
      "Standalone UI shell preview (no Tauri backend attached).",
      "Zero synthetic FPS or gameplay frames are rendered in preview mode.",
    ],
  };
}

export function buildHonestMockTelemetry(): FrameTelemetry {
  return {
    fpsAvg: null,
    fps1pLow: null,
    fps0p1Low: null,
    frameTimeP50Ms: null,
    frameTimeP95Ms: null,
    droppedFrames: null,
    activeBackend: null,
    sparklineMs: [],
    status: "pending_windows_whpx_hardware",
  };
}

export function buildHonestMockBenchmarks(): BenchmarkReport {
  return {
    schemaVersion: 1,
    generatedAt: "pending-capture",
    environment: "mock-ui-preview (non-WHPX shell)",
    overallStatus: "pending_windows_whpx_hardware",
    metrics: [
      {
        id: "cold-boot-ms",
        label: "Cold boot (5x median)",
        category: "hypervisor",
        value: null,
        unit: "s",
        target: "< 6.0 s",
        status: "pending_windows_whpx_hardware",
        notes: "Requires Windows 10/11 WHPX host running scripts/run-stress-suite.ps1.",
      },
      {
        id: "warm-resume-ms",
        label: "Warm snapshot resume",
        category: "hypervisor",
        value: null,
        unit: "s",
        target: "< 1.5 s",
        status: "pending_windows_whpx_hardware",
        notes: "Requires live crosvm WHPX snapshot run.",
      },
      {
        id: "fps-avg",
        label: "Sustained FPS / 1% low",
        category: "hypervisor",
        value: null,
        unit: "fps",
        target: "60 / 120 / 144 Hz paced",
        status: "pending_windows_whpx_hardware",
        notes: "No guest frames captured off-WHPX.",
      },
      {
        id: "balloon-idle-ram",
        label: "Idle balloon RAM reclaim",
        category: "memory",
        value: null,
        unit: "MB",
        target: "2 s poll target",
        status: "pending_windows_whpx_hardware",
        notes: "Requires active virtio-balloon guest.",
      },
      {
        id: "ai-sleep-ram",
        label: "AI runtime sleeping state",
        category: "ai_runtime",
        value: 0,
        unit: "MB",
        target: "~0 MB when idle",
        status: "measured",
        notes: "No local model loaded in default shell state.",
      },
      {
        id: "ui-filter-budget",
        label: "Liquid Glass frame budget cap",
        category: "ui_shell",
        value: 1.5,
        unit: "ms/frame",
        target: "<= 1.5 ms/frame",
        status: "measured",
        notes: "Automated fallback ladder demotes webgpu -> css -> flat on overrun.",
      },
    ],
  };
}

export function buildDefaultMockInstances(): VmInstanceConfig[] {
  return [
    {
      id: "inst-aosp-primary",
      name: "AOSP API 36",
      group: "Primary",
      state: "Stopped",
      guestImageId: "aosp-x86_64-api36",
      androidApi: 36,
      vcpus: 4,
      memoryMb: 4096,
      resolutionWidth: 1920,
      resolutionHeight: 1080,
      dpi: 320,
      refreshRate: "Hz60",
      graphicsMode: "Auto",
      hasSnapshot: false,
      balloonMb: null,
      lastError: null,
      createdAt: "2026-12-23T00:00:00Z",
    },
    {
      id: "inst-bliss-lab",
      name: "Bliss OS 16.9",
      group: "Testing",
      state: "Stopped",
      guestImageId: "bliss-os-x86_64-v16.9.7",
      androidApi: 33,
      vcpus: 4,
      memoryMb: 4096,
      resolutionWidth: 1280,
      resolutionHeight: 720,
      dpi: 240,
      refreshRate: "Hz60",
      graphicsMode: "Auto",
      hasSnapshot: false,
      balloonMb: null,
      lastError: null,
      createdAt: "2026-12-23T00:00:00Z",
    },
  ];
}

export function buildDefaultAiConfig(): AiConfig {
  return {
    backend: "Auto",
    customUrl: "",
    selectedModel: null,
    mode: "Auto",
    idleUnloadMinutes: DEFAULT_IDLE_UNLOAD_MINUTES,
    allowRemote: false,
    voiceProvider: "WebSpeech",
  };
}

export function buildDefaultAppSettings(): AppSettings {
  return {
    theme: "dark",
    sakugaMode: "subtle",
    aiConfig: buildDefaultAiConfig(),
    refreshRate: "Hz60",
    graphicsMode: "Auto",
    audioMuted: false,
    audioVolume: 0.85,
    balloonPolicy: {
      pollIntervalMs: 2000,
      idleReclaimEnabled: true,
      targetFreeMb: 512,
    },
  };
}

export function buildDefaultEndpoints(): AiEndpointInfo[] {
  return [
    {
      id: "ollama",
      kind: "Ollama",
      label: "Ollama",
      url: "http://127.0.0.1:11434/v1",
      reachable: false,
      models: [],
      latencyMs: null,
    },
    {
      id: "lm-studio",
      kind: "LmStudio",
      label: "LM Studio",
      url: "http://127.0.0.1:1234/v1",
      reachable: false,
      models: [],
      latencyMs: null,
    },
    {
      id: "jan",
      kind: "Jan",
      label: "Jan",
      url: "http://127.0.0.1:1337/v1",
      reachable: false,
      models: [],
      latencyMs: null,
    },
    {
      id: "managed-llama",
      kind: "ManagedLlamaServer",
      label: "Local GGUF sidecar (b13642)",
      url: "http://127.0.0.1:0/v1",
      reachable: false,
      models: [],
      latencyMs: null,
    },
  ];
}

export function buildEmptyArmBridgeStatus(): ArmBridgeStatus {
  return {
    installed: false,
    targetAndroidApi: 36,
    manifest: null,
    error: null,
  };
}

export function buildDefaultAudioStats(): AudioRingStats {
  return {
    sampleRateHz: 48000,
    channels: 2,
    bufferFrames: 960,
    underruns: 0,
    overruns: 0,
    muted: false,
    volume: 0.85,
  };
}

export async function callIpc<T>(
  cmd: string,
  args: Record<string, unknown> | undefined,
  fallback: () => T | Promise<T>,
): Promise<T> {
  if (!isTauriRuntime()) {
    return fallback();
  }
  try {
    return await invoke<T>(cmd, args);
  } catch (err) {
    throw formatAegisError(err);
  }
}

export async function listenIpc<T>(
  event: string,
  handler: (payload: T) => void,
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  return listen<T>(event, (ev) => handler(ev.payload));
}

export const ipc = {
  getHostPreflight: () =>
    callIpc<HostPreflightReport>("get_host_preflight", undefined, buildHonestMockPreflight),

  getAppSettings: () =>
    callIpc<AppSettings>("get_app_settings", undefined, buildDefaultAppSettings),

  updateAppSettings: (settings: AppSettings) =>
    callIpc<AppSettings>("update_app_settings", { settings }, () => settings),

  listInstances: () =>
    callIpc<VmInstanceConfig[]>("list_instances", undefined, buildDefaultMockInstances),

  createInstance: (name: string, group: string, guestImageId: string) =>
    callIpc<VmInstanceConfig>("create_instance", { name, group, guestImageId }, () => ({
      id: `inst-${Date.now()}`,
      name,
      group,
      state: "Stopped",
      guestImageId,
      androidApi: guestImageId.includes("bliss") ? 33 : 36,
      vcpus: 4,
      memoryMb: 4096,
      resolutionWidth: 1920,
      resolutionHeight: 1080,
      dpi: 320,
      refreshRate: "Hz60",
      graphicsMode: "Auto",
      hasSnapshot: false,
      balloonMb: null,
      lastError: null,
      createdAt: new Date().toISOString(),
    })),

  startInstance: (id: string) =>
    callIpc<{ ok: boolean; error?: AegisError }>("start_instance", { id }, () => {
      const error: AegisError = {
        code: "WHPX_UNAVAILABLE",
        message: "Cannot boot Android guest in mock-ui-preview mode.",
        recoverable: true,
        remediation: "Launch AegisDroid on Windows 10/11 x64 with WHPX enabled.",
      };
      return { ok: false, error };
    }),

  deleteInstance: (id: string) =>
    callIpc<boolean>("delete_instance", { id }, () => true),

  saveKeymapProfile: (profile: KeymapProfile) =>
    callIpc<KeymapProfile>("save_keymap_profile", { profile }, () => profile),

  getGuestImageManifest: () =>
    callIpc<GuestImageManifest>("get_guest_image_manifest", undefined, () => ({
      schemaVersion: 1,
      entries: VERIFIED_GUEST_IMAGES,
    })),

  downloadGuestImage: (imageId: string) =>
    callIpc<GuestImageManifest>("download_guest_image", { imageId }, () => {
      throw {
        code: "UNSUPPORTED_PLATFORM",
        message: "Guest image downloads run inside the AegisDroid Windows desktop app or scripts/fetch-guest-image.ps1.",
        recoverable: true,
      } satisfies AegisError;
    }),

  getFrameTelemetry: (id: string) =>
    callIpc<FrameTelemetry>("get_frame_telemetry", { id }, buildHonestMockTelemetry),

  listKeymapProfiles: () =>
    callIpc<KeymapProfile[]>("list_keymap_profiles", undefined, () => DEFAULT_KEYMAP_PROFILES),

  getArmBridgeStatus: () =>
    callIpc<ArmBridgeStatus>("get_arm_bridge_status", undefined, buildEmptyArmBridgeStatus),

  importArmBridgeArchive: (path: string, expectedSha256: string) =>
    callIpc<ArmBridgeStatus>("import_arm_bridge_archive", { path, expectedSha256 }, () => {
      throw {
        code: "UNSUPPORTED_PLATFORM",
        message: "Local ARM bridge archive import requires the Tauri desktop host.",
        recoverable: true,
      } satisfies AegisError;
    }),

  validateAndImportArmBridgeUrl: (url: string, expectedSha256: string) =>
    callIpc<ArmBridgeStatus>(
      "import_arm_bridge_url",
      { url, expectedSha256 },
      () => {
        const trimmedUrl = url.trim();
        const trimmedHash = expectedSha256.trim();
        if (!trimmedUrl) {
          throw {
            code: "INVALID_MANIFEST",
            message: "Archive URL is required.",
            recoverable: true,
          } satisfies AegisError;
        }
        if (!/^https?:\/\//.test(trimmedUrl)) {
          throw {
            code: "INVALID_MANIFEST",
            message: "URL must use http:// or https://.",
            recoverable: true,
          } satisfies AegisError;
        }
        if (!isValidSha256Hex(trimmedHash)) {
          throw {
            code: "SHA256_MISMATCH",
            message: "Expected SHA-256 must be exactly 64 hexadecimal characters.",
            recoverable: true,
            remediation: "Copy the full SHA-256 digest from your local translation package manifest.",
          } satisfies AegisError;
        }
        throw {
          code: "UNSUPPORTED_PLATFORM",
          message: "Preview mode cannot download or extract archives. Connect Tauri host on Windows to verify SHA-256.",
          recoverable: true,
        } satisfies AegisError;
      },
    ),

  aiDetectEndpoints: () =>
    callIpc<AiEndpointInfo[]>("ai_detect_endpoints", undefined, buildDefaultEndpoints),

  aiGetStatus: () =>
    callIpc<AiRuntimeStatus>("ai_get_status", undefined, () => ({
      state: "Sleeping",
      activeBackend: null,
      activeModel: null,
      estimatedMemoryMb: 0,
      lastError: null,
      idleUnloadMinutes: DEFAULT_IDLE_UNLOAD_MINUTES,
    })),

  aiConfigure: (config: AiConfig) =>
    callIpc<AiConfig>("ai_configure", { config }, () => config),

  aiSendPrompt: (prompt: string) =>
    callIpc<string>("ai_send_prompt", { prompt }, () => {
      throw {
        code: "AI_UNREACHABLE",
        message: "No local model endpoint is attached in preview mode. Connect Ollama (127.0.0.1:11434), LM Studio, Jan, or download the pinned llama-server b13642 sidecar under Settings -> Local AI.",
        recoverable: true,
      } satisfies AegisError;
    }),

  aiSleepNow: () =>
    callIpc<AiRuntimeStatus>("ai_sleep_now", undefined, () => ({
      state: "Sleeping",
      activeBackend: null,
      activeModel: null,
      estimatedMemoryMb: 0,
      lastError: null,
      idleUnloadMinutes: DEFAULT_IDLE_UNLOAD_MINUTES,
    })),

  sidecarGetStatus: () =>
    callIpc<OptionalSidecarSpec[]>("sidecar_get_status", undefined, () => VERIFIED_SIDECARS),

  sidecarDownload: (sidecarId: string) =>
    callIpc<OptionalSidecarSpec>("sidecar_download", { sidecarId }, () => {
      throw {
        code: "UNSUPPORTED_PLATFORM",
        message: "Sidecar downloads run inside the AegisDroid desktop app (with streaming SHA-256 verification).",
        recoverable: true,
      } satisfies AegisError;
    }),

  getLatestBenchmarkReport: () =>
    callIpc<BenchmarkReport>("get_latest_benchmark_report", undefined, buildHonestMockBenchmarks),

  inspectPackageBundleMock: async (file: File): Promise<PackageBundlePlan> => {
    const ext = classifyPackageExtension(file.name);
    if (!ext) {
      throw {
        code: "INVALID_MANIFEST",
        message: `Unsupported file type: ${file.name}. Only .apk, .xapk, and .apkm are accepted.`,
        recoverable: true,
      } satisfies AegisError;
    }
    let sha256 = "unavailable-in-insecure-context";
    if (typeof crypto !== "undefined" && crypto.subtle) {
      const buf = await file.arrayBuffer();
      const digest = await crypto.subtle.digest("SHA-256", buf);
      sha256 = Array.from(new Uint8Array(digest))
        .map((b) => b.toString(16).padStart(2, "0"))
        .join("");
    }
    return {
      format: ext,
      fileName: file.name,
      sizeBytes: file.size,
      sha256,
      splitApks: ext === "Apk" ? [file.name] : [],
      obbFiles: [],
      valid: true,
    };
  },
};
