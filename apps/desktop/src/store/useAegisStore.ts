import { create } from "zustand";
import {
  buildDefaultAiConfig,
  buildDefaultAppSettings,
  buildDefaultAudioStats,
  buildDefaultEndpoints,
  buildDefaultMockInstances,
  buildEmptyArmBridgeStatus,
  buildHonestMockBenchmarks,
  buildHonestMockPreflight,
  buildHonestMockTelemetry,
  formatAegisError,
  ipc,
  isTauriRuntime,
  isValidSha256Hex,
} from "@/lib/ipc";
import {
  DEFAULT_KEYMAP_PROFILES,
  VERIFIED_GUEST_IMAGES,
  VERIFIED_SIDECARS,
  type AiActionProposal,
  type AiConfig,
  type AiEndpointInfo,
  type AiMode,
  type AiRuntimeStatus,
  type AppSettings,
  type ArmBridgeStatus,
  type AudioRingStats,
  type BenchmarkReport,
  type FrameTelemetry,
  type GlassTier,
  type GuestImageEntry,
  type HostPreflightReport,
  type IdleUnloadMinutes,
  type KeymapProfile,
  type NavSection,
  type OcrTranslationBox,
  type OptionalSidecarSpec,
  type PackageBundlePlan,
  type SakugaMode,
  type ThemeMode,
  type VmInstanceConfig,
} from "@/types/ipc";

export interface ToastItem {
  id: string;
  tone: "info" | "success" | "warn" | "error";
  title: string;
  detail?: string;
}

export interface ChatMessage {
  id: string;
  role: "user" | "assistant" | "system";
  mode: AiMode;
  text: string;
  timestamp: string;
}

export type AiAgentVisualPhase = "idle" | "thinking" | "tool" | "streaming" | "done";

export interface AegisStore {
  // Navigation & layout
  activeSection: NavSection;
  settingsTab: "appearance" | "ai" | "arm" | "benchmarks";
  sidebarFilter: "all" | "running" | "stopped" | "snapshots";
  sidebarOpen: boolean;
  sidebarWidth: number;
  aiBarOpen: boolean;
  onboardingOpen: boolean;
  glassTier: GlassTier;

  // Theme & motion
  theme: ThemeMode;
  sakugaMode: SakugaMode;
  reducedMotion: boolean;

  // Overlays
  keymapHudVisible: boolean;
  ocrOverlayVisible: boolean;
  screenLiveEnabled: boolean;
  ocrBoxes: OcrTranslationBox[];

  // Host & VM
  preflight: HostPreflightReport;
  instances: VmInstanceConfig[];
  selectedInstanceId: string | null;
  telemetry: FrameTelemetry;
  audioStats: AudioRingStats;
  guestImages: GuestImageEntry[];
  keymapProfiles: KeymapProfile[];
  activeKeymapId: string;
  queuedPackages: PackageBundlePlan[];

  // AI & Sidecars
  aiConfig: AiConfig;
  aiStatus: AiRuntimeStatus;
  aiPhase: AiAgentVisualPhase;
  aiEndpoints: AiEndpointInfo[];
  sidecars: OptionalSidecarSpec[];
  chatHistory: ChatMessage[];
  activeProposal: AiActionProposal | null;

  // ARM Bridge & Benchmarks
  armBridge: ArmBridgeStatus;
  benchmarks: BenchmarkReport;

  // Settings & feedback
  settings: AppSettings;
  toasts: ToastItem[];

  // Actions
  bootstrap: () => Promise<void>;
  setActiveSection: (section: NavSection) => void;
  setSettingsTab: (tab: "appearance" | "ai" | "arm" | "benchmarks") => void;
  setSidebarFilter: (filter: "all" | "running" | "stopped" | "snapshots") => void;
  setSidebarOpen: (open: boolean) => void;
  setSidebarWidth: (width: number) => void;
  toggleAiBar: () => void;
  setAiBarOpen: (open: boolean) => void;
  setOnboardingOpen: (open: boolean) => void;
  setGlassTier: (tier: GlassTier) => void;
  setTheme: (theme: ThemeMode) => void;
  setSakugaMode: (mode: SakugaMode) => void;
  setReducedMotion: (reduced: boolean) => void;
  toggleKeymapHud: () => void;
  toggleOcrOverlay: () => void;
  toggleScreenLive: () => void;
  selectInstance: (id: string) => void;
  createInstance: (name: string, group?: string, guestImageId?: string) => void;
  deleteInstance: (id: string) => void;
  requestStartInstance: (id: string) => Promise<void>;
  downloadGuestImage: (imageId: string) => Promise<void>;
  updateKeymapOpacity: (profileId: string, opacity: number) => void;
  toggleKeymapLock: (profileId: string) => void;
  moveKeymapBinding: (profileId: string, bindingId: string, xNorm: number, yNorm: number) => void;
  addQueuedPackage: (plan: PackageBundlePlan) => void;
  setAiMode: (mode: AiMode) => void;
  setAiCustomUrl: (url: string) => void;
  setAiIdleUnloadMinutes: (minutes: IdleUnloadMinutes) => void;
  setAiVoiceProvider: (provider: "WebSpeech" | "WhisperCpp") => void;
  setAiPhase: (phase: AiAgentVisualPhase) => void;
  refreshAiEndpoints: () => Promise<void>;
  downloadSidecar: (sidecarId: OptionalSidecarSpec["id"]) => Promise<void>;
  sleepAiNow: () => Promise<void>;
  submitAiPrompt: (text: string) => void;
  requestDemoProposal: () => void;
  confirmActiveProposal: () => void;
  cancelActiveProposal: () => void;
  importArmBridgeUrl: (url: string, sha256: string) => Promise<void>;
  clearArmBridgeError: () => void;
  pushToast: (toast: Omit<ToastItem, "id">) => void;
  dismissToast: (id: string) => void;
}

const DEFAULT_SIDEBAR_WIDTH = 236;

export const useAegisStore = create<AegisStore>((set, get) => ({
  activeSection: "instances",
  settingsTab: "appearance",
  sidebarFilter: "all",
  sidebarOpen: true,
  sidebarWidth: DEFAULT_SIDEBAR_WIDTH,
  aiBarOpen: true,
  onboardingOpen: false,
  glassTier: "css",

  theme: "dark",
  sakugaMode: "subtle",
  reducedMotion: false,

  keymapHudVisible: false,
  ocrOverlayVisible: false,
  screenLiveEnabled: true,
  ocrBoxes: [],

  preflight: buildHonestMockPreflight(),
  instances: buildDefaultMockInstances(),
  selectedInstanceId: "inst-aosp-primary",
  telemetry: buildHonestMockTelemetry(),
  audioStats: buildDefaultAudioStats(),
  guestImages: VERIFIED_GUEST_IMAGES,
  keymapProfiles: DEFAULT_KEYMAP_PROFILES,
  activeKeymapId: DEFAULT_KEYMAP_PROFILES[0].id,
  queuedPackages: [],

  aiConfig: buildDefaultAiConfig(),
  aiStatus: {
    state: "Sleeping",
    activeBackend: null,
    activeModel: null,
    estimatedMemoryMb: 0,
    lastError: null,
    idleUnloadMinutes: 15,
  },
  aiPhase: "idle",
  aiEndpoints: buildDefaultEndpoints(),
  sidecars: VERIFIED_SIDECARS,
  chatHistory: [],
  activeProposal: null,

  armBridge: buildEmptyArmBridgeStatus(),
  benchmarks: buildHonestMockBenchmarks(),

  settings: buildDefaultAppSettings(),
  toasts: [],

  bootstrap: async () => {
    const [
      preflight,
      settings,
      instances,
      manifest,
      profiles,
      armBridge,
      endpoints,
      sidecars,
      benchmarks,
      aiStatus,
    ] = await Promise.all([
      ipc.getHostPreflight(),
      ipc.getAppSettings(),
      ipc.listInstances(),
      ipc.getGuestImageManifest(),
      ipc.listKeymapProfiles(),
      ipc.getArmBridgeStatus(),
      ipc.aiDetectEndpoints(),
      ipc.sidecarGetStatus(),
      ipc.getLatestBenchmarkReport(),
      ipc.aiGetStatus(),
    ]);

    if (typeof document !== "undefined") {
      document.documentElement.setAttribute("data-theme", settings.theme);
    }

    const anyInstalled = manifest.entries.some((e) => e.installed);
    set({
      preflight,
      settings,
      theme: settings.theme,
      sakugaMode: settings.sakugaMode,
      aiConfig: settings.aiConfig,
      instances,
      selectedInstanceId: instances[0]?.id ?? null,
      guestImages: manifest.entries,
      keymapProfiles: profiles,
      activeKeymapId: profiles[0]?.id ?? "",
      armBridge,
      aiEndpoints: endpoints,
      sidecars,
      benchmarks,
      aiStatus,
      onboardingOpen: !anyInstalled && get().onboardingOpen,
    });
  },

  setActiveSection: (activeSection) => set({ activeSection }),
  setSettingsTab: (settingsTab) => set({ settingsTab }),
  setSidebarFilter: (sidebarFilter) => set({ sidebarFilter }),
  setSidebarOpen: (sidebarOpen) => set({ sidebarOpen }),
  setSidebarWidth: (sidebarWidth) => set({ sidebarWidth }),
  toggleAiBar: () => set((s) => ({ aiBarOpen: !s.aiBarOpen })),
  setAiBarOpen: (aiBarOpen) => set({ aiBarOpen }),
  setOnboardingOpen: (onboardingOpen) => set({ onboardingOpen }),
  setGlassTier: (glassTier) => set({ glassTier }),

  setTheme: (theme) => {
    if (typeof document !== "undefined") {
      document.documentElement.setAttribute("data-theme", theme);
    }
    const nextSettings = { ...get().settings, theme };
    set({ theme, settings: nextSettings });
    if (isTauriRuntime()) {
      void ipc.updateAppSettings(nextSettings).catch(() => {});
    }
  },

  setSakugaMode: (sakugaMode) => {
    const nextSettings = { ...get().settings, sakugaMode };
    set({ sakugaMode, settings: nextSettings });
    if (isTauriRuntime()) {
      void ipc.updateAppSettings(nextSettings).catch(() => {});
    }
  },

  setReducedMotion: (reducedMotion) => set({ reducedMotion }),
  toggleKeymapHud: () => set((s) => ({ keymapHudVisible: !s.keymapHudVisible })),
  toggleOcrOverlay: () => set((s) => ({ ocrOverlayVisible: !s.ocrOverlayVisible })),
  toggleScreenLive: () => set((s) => ({ screenLiveEnabled: !s.screenLiveEnabled })),
  selectInstance: (selectedInstanceId) => set({ selectedInstanceId }),

  createInstance: (name, group = "Primary", guestImageId = "aosp-x86_64-api36") => {
    const cleanName = name.trim() || `Instance ${get().instances.length + 1}`;
    const newInst: VmInstanceConfig = {
      id: `inst-${Date.now()}`,
      name: cleanName,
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
    };
    set((s) => ({
      instances: [...s.instances, newInst],
      selectedInstanceId: newInst.id,
    }));
    if (isTauriRuntime()) {
      void ipc
        .createInstance(cleanName, group, guestImageId)
        .then((persisted) => {
          set((s) => ({
            instances: s.instances.map((i) => (i.id === newInst.id ? persisted : i)),
            selectedInstanceId: persisted.id,
          }));
        })
        .catch(() => {});
    }
    get().pushToast({ tone: "info", title: `Created ${cleanName}`, detail: "Guest stopped until WHPX host attaches." });
  },

  deleteInstance: (id) => {
    set((s) => {
      const remaining = s.instances.filter((i) => i.id !== id);
      return {
        instances: remaining,
        selectedInstanceId: s.selectedInstanceId === id ? remaining[0]?.id ?? null : s.selectedInstanceId,
      };
    });
    if (isTauriRuntime()) {
      void ipc.deleteInstance(id).catch(() => {});
    }
  },

  requestStartInstance: async (id) => {
    const res = await ipc.startInstance(id);
    if (!res.ok && res.error) {
      get().pushToast({
        tone: "warn",
        title: res.error.code,
        detail: `${res.error.message}${res.error.remediation ? ` ${res.error.remediation}` : ""}`,
      });
    }
  },

  downloadGuestImage: async (imageId) => {
    try {
      const manifest = await ipc.downloadGuestImage(imageId);
      set({ guestImages: manifest.entries });
      get().pushToast({
        tone: "success",
        title: "Guest image verified",
        detail: `${imageId} downloaded and checksum verified.`,
      });
    } catch (err) {
      const parsed = formatAegisError(err);
      get().pushToast({
        tone: "warn",
        title: parsed.code,
        detail: parsed.message,
      });
    }
  },

  updateKeymapOpacity: (profileId, opacity) =>
    set((s) => ({
      keymapProfiles: s.keymapProfiles.map((p) =>
        p.id === profileId ? { ...p, opacity: Math.min(1, Math.max(0.15, opacity)) } : p,
      ),
    })),

  toggleKeymapLock: (profileId) =>
    set((s) => ({
      keymapProfiles: s.keymapProfiles.map((p) =>
        p.id === profileId ? { ...p, locked: !p.locked } : p,
      ),
    })),

  moveKeymapBinding: (profileId, bindingId, xNorm, yNorm) =>
    set((s) => ({
      keymapProfiles: s.keymapProfiles.map((p) =>
        p.id === profileId
          ? {
              ...p,
              bindings: p.bindings.map((b) =>
                b.id === bindingId
                  ? {
                      ...b,
                      xNorm: Math.min(0.96, Math.max(0.04, xNorm)),
                      yNorm: Math.min(0.94, Math.max(0.06, yNorm)),
                    }
                  : b,
              ),
            }
          : p,
      ),
    })),

  addQueuedPackage: (plan) =>
    set((s) => ({
      queuedPackages: [plan, ...s.queuedPackages].slice(0, 12),
    })),

  setAiMode: (mode) => {
    const aiConfig = { ...get().aiConfig, mode };
    set((s) => ({ aiConfig, settings: { ...s.settings, aiConfig } }));
    if (isTauriRuntime()) {
      void ipc.aiConfigure(aiConfig).catch(() => {});
    }
  },

  setAiCustomUrl: (customUrl) => {
    const aiConfig = { ...get().aiConfig, customUrl };
    set((s) => ({ aiConfig, settings: { ...s.settings, aiConfig } }));
    if (isTauriRuntime()) {
      void ipc.aiConfigure(aiConfig).catch(() => {});
    }
  },

  setAiIdleUnloadMinutes: (idleUnloadMinutes) => {
    const aiConfig = { ...get().aiConfig, idleUnloadMinutes };
    set((s) => ({
      aiConfig,
      aiStatus: { ...s.aiStatus, idleUnloadMinutes },
      settings: { ...s.settings, aiConfig },
    }));
    if (isTauriRuntime()) {
      void ipc.aiConfigure(aiConfig).catch(() => {});
    }
  },

  setAiVoiceProvider: (voiceProvider) => {
    const aiConfig = { ...get().aiConfig, voiceProvider };
    set((s) => ({ aiConfig, settings: { ...s.settings, aiConfig } }));
    if (isTauriRuntime()) {
      void ipc.aiConfigure(aiConfig).catch(() => {});
    }
  },

  setAiPhase: (aiPhase) => set({ aiPhase }),

  refreshAiEndpoints: async () => {
    const endpoints = await ipc.aiDetectEndpoints();
    set({ aiEndpoints: endpoints });
    const online = endpoints.filter((e) => e.reachable).length;
    get().pushToast({
      tone: online > 0 ? "success" : "info",
      title: online > 0 ? `${online} local endpoint(s) online` : "No local AI server detected",
      detail: "Checked Ollama (:11434), LM Studio (:1234), Jan (:1337), and custom URL.",
    });
  },

  downloadSidecar: async (sidecarId) => {
    try {
      const updated = await ipc.sidecarDownload(sidecarId);
      set((s) => ({
        sidecars: s.sidecars.map((sc) => (sc.id === updated.id ? updated : sc)),
      }));
      get().pushToast({
        tone: "success",
        title: "Sidecar verified",
        detail: `${updated.name} (${updated.tag}) passed SHA-256 verification.`,
      });
    } catch (err) {
      const parsed = formatAegisError(err);
      get().pushToast({
        tone: "warn",
        title: parsed.code,
        detail: parsed.message,
      });
    }
  },

  sleepAiNow: async () => {
    const idleUnloadMinutes = get().aiConfig.idleUnloadMinutes;
    const next = await ipc.aiSleepNow();
    set({
      aiPhase: "idle",
      aiStatus: {
        ...next,
        state: "Sleeping",
        activeBackend: null,
        activeModel: null,
        estimatedMemoryMb: 0,
        idleUnloadMinutes,
      },
    });
    get().pushToast({
      tone: "info",
      title: "AI Sleeping (~0 MB)",
      detail: "Idle unload completed; no local model or sidecar kept resident.",
    });
  },

  submitAiPrompt: (text) => {
    const trimmed = text.trim();
    if (!trimmed) return;
    const mode = get().aiConfig.mode;
    const userMsg: ChatMessage = {
      id: `msg-u-${Date.now()}`,
      role: "user",
      mode,
      text: trimmed,
      timestamp: new Date().toISOString(),
    };
    if (!isTauriRuntime()) {
      const replyMsg: ChatMessage = {
        id: `msg-a-${Date.now() + 1}`,
        role: "assistant",
        mode,
        text:
          "No local model endpoint is attached in preview mode. Connect Ollama (127.0.0.1:11434), LM Studio, Jan, or download the pinned llama-server b13642 sidecar under Settings -> Local AI.",
        timestamp: new Date().toISOString(),
      };
      set((s) => ({
        chatHistory: [...s.chatHistory, userMsg, replyMsg],
        aiPhase: "thinking",
      }));
      return;
    }

    set((s) => ({
      chatHistory: [...s.chatHistory, userMsg],
      aiPhase: "thinking",
    }));
    void ipc
      .aiSendPrompt(trimmed)
      .then((content) => {
        const replyMsg: ChatMessage = {
          id: `msg-a-${Date.now()}`,
          role: "assistant",
          mode,
          text: content,
          timestamp: new Date().toISOString(),
        };
        set((s) => ({
          chatHistory: [...s.chatHistory, replyMsg],
          aiPhase: "done",
        }));
      })
      .catch((err) => {
        const parsed = formatAegisError(err);
        const replyMsg: ChatMessage = {
          id: `msg-a-${Date.now()}`,
          role: "assistant",
          mode,
          text: `${parsed.code}: ${parsed.message}`,
          timestamp: new Date().toISOString(),
        };
        set((s) => ({
          chatHistory: [...s.chatHistory, replyMsg],
          aiPhase: "idle",
        }));
      });
  },

  requestDemoProposal: () =>
    set({
      activeProposal: {
        id: `prop-${Date.now()}`,
        title: "Apply keymap profile change",
        summary: "Preview diff before modifying active HUD touch coordinates.",
        riskLevel: "high",
        requiresConfirmation: true,
        destructive: true,
        beforeText: "refreshRate=Hz60 graphicsMode=Auto keymap=default_action",
        afterText: "refreshRate=Hz120 graphicsMode=VulkanGfxstream keymap=fps_precision",
        action: "apply_keymap_profile",
      },
    }),

  confirmActiveProposal: () => {
    const proposal = get().activeProposal;
    set({ activeProposal: null });
    if (proposal) {
      get().pushToast({
        tone: "success",
        title: "Action confirmed",
        detail: `${proposal.title} acknowledged.`,
      });
    }
  },

  cancelActiveProposal: () => {
    set({ activeProposal: null });
  },

  importArmBridgeUrl: async (url, sha256) => {
    const cleanUrl = url.trim();
    const cleanHash = sha256.trim();
    if (!cleanUrl || !isValidSha256Hex(cleanHash)) {
      const error = !cleanUrl
        ? "Archive URL is required before importing."
        : "Expected SHA-256 mismatch: enter a valid 64-character hex digest.";
      set((s) => ({ armBridge: { ...s.armBridge, error } }));
      return;
    }
    try {
      const status = await ipc.validateAndImportArmBridgeUrl(cleanUrl, cleanHash);
      set({ armBridge: status });
    } catch (err) {
      const parsed = formatAegisError(err);
      set((s) => ({ armBridge: { ...s.armBridge, error: `${parsed.code}: ${parsed.message}` } }));
    }
  },

  clearArmBridgeError: () =>
    set((s) => ({ armBridge: { ...s.armBridge, error: null } })),

  pushToast: (toast) => {
    const id = `toast-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`;
    set((s) => ({ toasts: [...s.toasts.slice(-3), { ...toast, id }] }));
  },

  dismissToast: (id) =>
    set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) })),
}));
