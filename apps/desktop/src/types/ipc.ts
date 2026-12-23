export type AegisErrorCode =
  | "WHPX_UNAVAILABLE"
  | "SHA256_MISMATCH"
  | "SHA1_MISMATCH"
  | "ADB_TIMEOUT"
  | "AI_UNREACHABLE"
  | "UNSUPPORTED_PLATFORM"
  | "INVALID_MANIFEST"
  | "ZIP_SLIP_REJECTED"
  | "API_LEVEL_MISMATCH"
  | "CONFIRMATION_REQUIRED"
  | "SIDECAR_MISSING"
  | "PROCESS_FAILED";

export interface AegisError {
  code: AegisErrorCode | string;
  message: string;
  recoverable: boolean;
  remediation?: string;
}

export type ShellRuntimeMode = "tauri" | "mock-ui-preview";

export type HostPreflightState =
  | "ready"
  | "awaiting_whpx_host"
  | "whpx_disabled"
  | "unsupported_platform";

export interface HostPreflightReport {
  state: HostPreflightState;
  runtimeMode: ShellRuntimeMode;
  platform: string;
  arch: string;
  whpxPresent: boolean;
  hypervisorPresent: boolean;
  crosvmBundled: boolean;
  gpuName: string | null;
  memoryTotalMb: number | null;
  remediation: string | null;
  notes: string[];
}

export type VmInstanceState =
  | "Stopped"
  | "Starting"
  | "Running"
  | "Suspended"
  | "Stopping"
  | "Error";

export type RefreshRate = "Hz60" | "Hz90" | "Hz120" | "Hz144";
export type GraphicsMode = "Auto" | "VulkanGfxstream" | "Dx12Angle" | "Software2d";

export interface BalloonPolicy {
  pollIntervalMs: number;
  idleReclaimEnabled: boolean;
  targetFreeMb: number;
}

export interface VmInstanceConfig {
  id: string;
  name: string;
  group: string;
  state: VmInstanceState;
  guestImageId: string;
  androidApi: number;
  vcpus: number;
  memoryMb: number;
  resolutionWidth: number;
  resolutionHeight: number;
  dpi: number;
  refreshRate: RefreshRate;
  graphicsMode: GraphicsMode;
  hasSnapshot: boolean;
  balloonMb: number | null;
  lastError: string | null;
  createdAt: string;
}

export interface GuestImageEntry {
  id: string;
  name: string;
  channel: "default" | "optional" | "local";
  androidApi: number;
  version: string;
  url: string | null;
  sizeBytes: number | null;
  expectedSha1: string | null;
  expectedSha256: string | null;
  licenseId: string;
  notes: string;
  installed: boolean;
  verified: boolean;
}

export interface GuestImageManifest {
  schemaVersion: number;
  entries: GuestImageEntry[];
}

export interface FrameTelemetry {
  fpsAvg: number | null;
  fps1pLow: number | null;
  fps0p1Low: number | null;
  frameTimeP50Ms: number | null;
  frameTimeP95Ms: number | null;
  droppedFrames: number | null;
  activeBackend: string | null;
  sparklineMs: number[];
  status: "live" | "pending_windows_whpx_hardware";
}

export interface AudioRingStats {
  sampleRateHz: number;
  channels: number;
  bufferFrames: number;
  underruns: number;
  overruns: number;
  muted: boolean;
  volume: number;
}

export type KeyBindingKind =
  | "Tap"
  | "Dpad"
  | "Swipe"
  | "SkillShot"
  | "FpsAimPan"
  | "Orbit"
  | "MacroTrigger";

export interface KeyBinding {
  id: string;
  kind: KeyBindingKind;
  label: string;
  keyLabel: string;
  xNorm: number;
  yNorm: number;
  radiusNorm?: number;
}

export interface KeymapProfile {
  id: string;
  name: string;
  packageName: string;
  aspectRatio: string;
  opacity: number;
  locked: boolean;
  bindings: KeyBinding[];
}

export type MacroStepKind =
  | "Tap"
  | "Swipe"
  | "Key"
  | "WaitMs"
  | "WaitForNode"
  | "Loop";

export interface MacroStep {
  id: string;
  kind: MacroStepKind;
  description: string;
  durationMs?: number;
  selector?: string;
  iterations?: number;
}

export interface MacroProgram {
  id: string;
  name: string;
  steps: MacroStep[];
}

export interface TouchEventPayload {
  slot: number;
  trackingId: number;
  xNorm: number;
  yNorm: number;
  pressure: number;
  phase: "Down" | "Move" | "Up";
}

export interface UiNode {
  resourceId: string;
  text: string;
  contentDesc: string;
  className: string;
  packageName: string;
  bounds: [number, number, number, number];
  clickable: boolean;
  enabled: boolean;
  children: UiNode[];
}

export interface PackageBundlePlan {
  format: "Apk" | "Xapk" | "Apkm";
  fileName: string;
  sizeBytes: number;
  sha256: string;
  splitApks: string[];
  obbFiles: string[];
  valid: boolean;
  error?: string;
}

export interface ScreenCapture {
  width: number;
  height: number;
  format: "png" | "raw";
  capturedAt: string;
}

export interface ArmBridgeManifest {
  name: string;
  version: string;
  provider: string;
  androidApi: number;
  hostArch: string;
  guestAbis: string[];
  bridgeLib: string;
  props: Record<string, string>;
  source: string;
  expectedSha256: string;
  verified: boolean;
  licenseNotice: string;
}

export interface ArmBridgeStatus {
  installed: boolean;
  targetAndroidApi: number;
  manifest: ArmBridgeManifest | null;
  error: string | null;
}

export type AiBackendKind =
  | "Auto"
  | "Ollama"
  | "LmStudio"
  | "Jan"
  | "OpenAiCompatible"
  | "ManagedLlamaServer";

export type AiMode = "Auto" | "LocalGguf" | "VisionAgent" | "FastMacro";

export type AiRuntimeState = "Sleeping" | "Loading" | "Ready" | "Streaming" | "Error";

export type VoiceProvider = "WebSpeech" | "WhisperCpp";

export type IdleUnloadMinutes = 5 | 15 | 30 | 60 | 240;

export const IDLE_UNLOAD_PRESETS: readonly IdleUnloadMinutes[] = [5, 15, 30, 60, 240];
export const DEFAULT_IDLE_UNLOAD_MINUTES: IdleUnloadMinutes = 15;

export interface AiEndpointInfo {
  id: string;
  kind: AiBackendKind;
  label: string;
  url: string;
  reachable: boolean;
  models: string[];
  latencyMs: number | null;
}

export interface AiConfig {
  backend: AiBackendKind;
  customUrl: string;
  selectedModel: string | null;
  mode: AiMode;
  idleUnloadMinutes: IdleUnloadMinutes;
  allowRemote: boolean;
  voiceProvider: VoiceProvider;
}

export interface AiRuntimeStatus {
  state: AiRuntimeState;
  activeBackend: AiBackendKind | null;
  activeModel: string | null;
  estimatedMemoryMb: number;
  lastError: string | null;
  idleUnloadMinutes: IdleUnloadMinutes;
}

export interface AiActionProposal {
  id: string;
  title: string;
  summary: string;
  riskLevel: "low" | "medium" | "high";
  requiresConfirmation: boolean;
  destructive: boolean;
  beforeText: string;
  afterText: string;
  action: string;
}

export interface OcrTranslationBox {
  id: string;
  xNorm: number;
  yNorm: number;
  wNorm: number;
  hNorm: number;
  sourceText: string;
  translatedText: string;
  sourceLang: string;
  targetLang: string;
}

export interface OptionalSidecarSpec {
  id: "llama-server-vulkan" | "llama-server-cpu" | "whisper-cpp";
  name: string;
  tag: string;
  variant: "vulkan-x64" | "cpu-x64";
  url: string;
  sizeBytes: number;
  sha256: string;
  installed: boolean;
  verified: boolean;
  note: string;
}

export interface BenchmarkMetric {
  id: string;
  label: string;
  category: "ui_shell" | "hypervisor" | "memory" | "ai_runtime";
  value: number | null;
  unit: string;
  target: string;
  status: "measured" | "pending_windows_whpx_hardware";
  notes: string;
}

export interface BenchmarkReport {
  schemaVersion: number;
  generatedAt: string;
  environment: string;
  overallStatus: "pending_windows_whpx_hardware" | "verified";
  metrics: BenchmarkMetric[];
}

export type ThemeMode = "dark" | "light";
export type SakugaMode = "off" | "subtle" | "expressive";
export type GlassTier = "webgpu" | "css" | "flat";

export interface AppSettings {
  theme: ThemeMode;
  sakugaMode: SakugaMode;
  aiConfig: AiConfig;
  refreshRate: RefreshRate;
  graphicsMode: GraphicsMode;
  audioMuted: boolean;
  audioVolume: number;
  balloonPolicy: BalloonPolicy;
}

export interface NavItemIdMap {
  instances: "instances";
  apps: "apps";
  keymaps: "keymaps";
  copilot: "copilot";
  settings: "settings";
}
export type NavSection = keyof NavItemIdMap;

export const VERIFIED_SIDECARS: OptionalSidecarSpec[] = [
  {
    id: "llama-server-vulkan",
    name: "llama-server (Vulkan x64)",
    tag: "b13642",
    variant: "vulkan-x64",
    url: "https://github.com/ggml-org/llama.cpp/releases/download/b13642/llama-b13642-bin-win-vulkan-x64.zip",
    sizeBytes: 31158122,
    sha256: "bc28e0f0d391e16449a807cea6ff3ab49b036aaab85c621f5e629d81a30db3b8",
    installed: false,
    verified: false,
    note: "On-demand download (not bundled in installer). Sleeps automatically when idle.",
  },
  {
    id: "llama-server-cpu",
    name: "llama-server (CPU x64 fallback)",
    tag: "b13642",
    variant: "cpu-x64",
    url: "https://github.com/ggml-org/llama.cpp/releases/download/b13642/llama-b13642-bin-win-cpu-x64.zip",
    sizeBytes: 27765248,
    sha256: "fc193cab4a3bc2b927936e15d541736d66e7b29946ce5e64304bf9ea42aaafb6",
    installed: false,
    verified: false,
    note: "Use on hosts without Vulkan compute support.",
  },
  {
    id: "whisper-cpp",
    name: "whisper.cpp (Voice x64)",
    tag: "b4938",
    variant: "cpu-x64",
    url: "https://github.com/ggml-org/whisper.cpp/releases/download/b4938/whisper-bin-x64.zip",
    sizeBytes: 8361840,
    sha256: "c2a4b60edb11f7e11a9191ffb50929535527d4d91c9903dbe3e554583bbbc63d",
    installed: false,
    verified: false,
    note: "Optional local voice transcription; pairs with browser Web Speech fallback.",
  },
];

export const VERIFIED_GUEST_IMAGES: GuestImageEntry[] = [
  {
    id: "aosp-x86_64-api36",
    name: "AOSP x86_64 System Image (API 36 rev 2)",
    channel: "default",
    androidApi: 36,
    version: "API 36 rev 2",
    url: "https://dl.google.com/android/repository/sys-img/android/x86_64-36_r02.zip",
    sizeBytes: 844217077,
    expectedSha1: "829c076e8ff448a336097ae25a355b495ba36e2c",
    expectedSha256: null,
    licenseId: "android-sdk-license",
    notes: "Default manifest. Upstream XML publishes SHA-1; AegisDroid records computed SHA-256 locally after download.",
    installed: false,
    verified: false,
  },
  {
    id: "bliss-os-x86_64-v16.9.7",
    name: "Bliss OS x86_64 v16.9.7 (Generic FOSS)",
    channel: "optional",
    androidApi: 33,
    version: "16.9.7-foss-20241011",
    url: "https://sourceforge.net/projects/blissos-x86/files/Official/BlissOS16/FOSS/Generic/Bliss-v16.9.7-x86_64-OFFICIAL-foss-20241011.iso/download",
    sizeBytes: 2342518784,
    expectedSha1: null,
    expectedSha256: "735cb962ec6bd92b62eb82a812831a38d79a0dfdf12b7973d2d0f7ab001ba68e",
    licenseId: "Apache-2.0 / GPL-2.0 (mixed)",
    notes: "Optional community desktop Android ISO. Verified against upstream .iso.sha256.",
    installed: false,
    verified: false,
  },
  {
    id: "cuttlefish-local-zip",
    name: "Cuttlefish Local Image Zip",
    channel: "local",
    androidApi: 36,
    version: "User-supplied",
    url: null,
    sizeBytes: null,
    expectedSha1: null,
    expectedSha256: null,
    licenseId: "User-supplied artifact",
    notes: "Import a local Cuttlefish image archive with build ID and expected SHA-256 (unauthenticated ci.android.com zips are unavailable).",
    installed: false,
    verified: false,
  },
];

export const DEFAULT_KEYMAP_PROFILES: KeymapProfile[] = [
  {
    id: "profile-default-action",
    name: "Action HUD (Template)",
    packageName: "template.action.hud",
    aspectRatio: "16:9",
    opacity: 0.85,
    locked: false,
    bindings: [
      { id: "k-dpad", kind: "Dpad", label: "Move", keyLabel: "WASD", xNorm: 0.16, yNorm: 0.72, radiusNorm: 0.085 },
      { id: "k-aim", kind: "FpsAimPan", label: "Aim Pan", keyLabel: "Mouse", xNorm: 0.62, yNorm: 0.44, radiusNorm: 0.07 },
      { id: "k-tap-1", kind: "Tap", label: "Primary", keyLabel: "LMB", xNorm: 0.82, yNorm: 0.72 },
      { id: "k-tap-2", kind: "Tap", label: "Jump", keyLabel: "Space", xNorm: 0.89, yNorm: 0.56 },
    ],
  },
  {
    id: "profile-moba-template",
    name: "MOBA Skill-Shot (Template)",
    packageName: "template.moba.hud",
    aspectRatio: "16:9",
    opacity: 0.78,
    locked: true,
    bindings: [
      { id: "m-dpad", kind: "Dpad", label: "Move", keyLabel: "WASD", xNorm: 0.15, yNorm: 0.74, radiusNorm: 0.08 },
      { id: "m-skill-q", kind: "SkillShot", label: "Skill Q", keyLabel: "Q", xNorm: 0.74, yNorm: 0.76 },
      { id: "m-skill-w", kind: "SkillShot", label: "Skill W", keyLabel: "W", xNorm: 0.8, yNorm: 0.61 },
      { id: "m-macro", kind: "MacroTrigger", label: "Combo", keyLabel: "E", xNorm: 0.88, yNorm: 0.5 },
    ],
  },
];
