import type { SakugaMode, ThemeMode } from "@/types/ipc";

export interface SakugaTune {
  fxScale: number;
  stiffness: number;
  onTwos: boolean;
  sfxSize: number;
  accent: string;
  theme: string;
}

export interface SakugaPalette {
  fill: string;
  shade: string;
  shadeDeep: string;
  line: string;
  accent: string;
  ink: string;
  sfx: [string, string];
}

export interface SakugaEffectOptions {
  color?: string;
  radius?: number;
  scale?: number;
  count?: number;
  angle?: number;
  length?: number;
}

export interface SakugaParticleHandle {
  cancel: () => void;
  done: boolean;
}

export class SakugaSpring {
  x: number;
  v = 0;
  k: number;
  d: number;

  constructor(x = 0, k = 300, d = 20) {
    this.x = x;
    this.k = k;
    this.d = d;
  }

  step(target: number, dt: number, stiffnessScale = 1): number {
    const clampedDt = Math.min(0.034, Math.max(0, dt));
    const n = Math.max(1, Math.ceil(clampedDt / 0.008));
    const h = clampedDt / n;
    const k = this.k * stiffnessScale;
    const d = this.d * Math.sqrt(Math.max(0.01, stiffnessScale));
    for (let i = 0; i < n; i++) {
      const a = -k * (this.x - target) - d * this.v;
      this.v += a * h;
      this.x += this.v * h;
    }
    return this.x;
  }
}

interface LiveParticle {
  age: number;
  life: number;
  draw: (ctx: CanvasRenderingContext2D, progress: number) => void;
  handle: SakugaParticleHandle;
}

interface ScheduledTimer {
  remaining: number;
  fn: () => void;
}

export interface SakugaFXApi {
  readonly version: 2;
  paused: boolean;
  tune: SakugaTune;
  readonly P: SakugaPalette;
  readonly calm: boolean;
  readonly now: number;
  readonly activeCount: number;
  Spring: typeof SakugaSpring;
  applyTune: (partial?: Partial<SakugaTune>) => void;
  setMode: (mode: SakugaMode) => void;
  setTheme: (theme: ThemeMode) => void;
  setCanvas: (canvas: HTMLCanvasElement | null) => void;
  advance: (dtSeconds: number) => void;
  later: (ms: number, fn: () => void) => () => void;
  auraSwirl: (x: number, y: number, opts?: SakugaEffectOptions) => SakugaParticleHandle;
  kutsunaBolt: (x: number, y: number, opts?: SakugaEffectOptions) => SakugaParticleHandle;
  lines: (x: number, y: number, opts?: SakugaEffectOptions) => SakugaParticleHandle;
  kira: (x: number, y: number, opts?: SakugaEffectOptions) => SakugaParticleHandle;
  ring: (x: number, y: number, opts?: SakugaEffectOptions) => SakugaParticleHandle;
  puff: (x: number, y: number, opts?: SakugaEffectOptions) => SakugaParticleHandle;
  dispose: () => void;
}

const DARK_PALETTE: SakugaPalette = {
  fill: "#E8EDF5",
  shade: "rgba(196, 155, 255, 0.35)",
  shadeDeep: "rgba(15, 23, 42, 0.65)",
  line: "rgba(232, 237, 245, 0.45)",
  accent: "#00FF88",
  ink: "#090A0D",
  sfx: ["#E8EDF5", "#090A0D"],
};

const LIGHT_PALETTE: SakugaPalette = {
  fill: "#0E131D",
  shade: "rgba(91, 76, 230, 0.25)",
  shadeDeep: "rgba(15, 23, 42, 0.28)",
  line: "rgba(14, 19, 29, 0.42)",
  accent: "#059669",
  ink: "#F5F8FD",
  sfx: ["#0E131D", "#F5F8FD"],
};

const TAU = Math.PI * 2;
const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));

export function createSakugaEngine(): SakugaFXApi {
  let canvas: HTMLCanvasElement | null = null;
  let ctx: CanvasRenderingContext2D | null = null;
  let rafId: number | null = null;
  let lastFrameMs = 0;
  let elapsed = 0;
  let paused = false;
  let mode: SakugaMode = "subtle";
  let osReducedMotion = false;
  let palette: SakugaPalette = { ...DARK_PALETTE };

  const tune: SakugaTune = {
    fxScale: 0.45,
    stiffness: 1.0,
    onTwos: false,
    sfxSize: 0.0,
    accent: "#00FF88",
    theme: "Aegis Obsidian",
  };

  let particles: LiveParticle[] = [];
  let timers: ScheduledTimer[] = [];

  const mq =
    typeof window !== "undefined" && typeof window.matchMedia === "function"
      ? window.matchMedia("(prefers-reduced-motion: reduce)")
      : null;

  osReducedMotion = mq ? mq.matches : false;
  const onMotionChange = (ev: MediaQueryListEvent) => {
    osReducedMotion = ev.matches;
    if (isCalm()) {
      particles = [];
      clearCanvas();
    }
  };
  mq?.addEventListener?.("change", onMotionChange);

  function isCalm(): boolean {
    return osReducedMotion || mode === "off";
  }

  function resizeCanvas(): void {
    if (!canvas || typeof window === "undefined") return;
    const dpr = Math.min(2.5, window.devicePixelRatio || 1);
    const w = Math.max(1, Math.round(window.innerWidth));
    const h = Math.max(1, Math.round(window.innerHeight));
    if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
      canvas.width = Math.round(w * dpr);
      canvas.height = Math.round(h * dpr);
      ctx = canvas.getContext("2d");
      ctx?.setTransform(dpr, 0, 0, dpr, 0, 0);
    }
  }

  function clearCanvas(): void {
    if (!canvas || !ctx) return;
    const dpr = Math.min(2.5, (typeof window !== "undefined" && window.devicePixelRatio) || 1);
    ctx.clearRect(0, 0, canvas.width / dpr, canvas.height / dpr);
  }

  function effectiveScale(extra = 1): number {
    const modeMult = mode === "expressive" ? 1.5 : mode === "subtle" ? 1.0 : 0;
    return tune.fxScale * modeMult * extra;
  }

  function ensureRunning(): void {
    if (paused || rafId !== null || typeof requestAnimationFrame !== "function") return;
    if (particles.length === 0 && timers.length === 0) return;
    lastFrameMs = performance.now();
    rafId = requestAnimationFrame(tick);
  }

  function tick(nowMs: number): void {
    rafId = null;
    if (paused) return;
    const dt = clamp((nowMs - lastFrameMs) / 1000, 0, 0.034);
    lastFrameMs = nowMs;
    advance(dt);
    if (particles.length > 0 || timers.length > 0) {
      rafId = requestAnimationFrame(tick);
    }
  }

  function advance(dtSeconds: number): void {
    const dt = clamp(dtSeconds, 0, 0.034);
    elapsed += dt;

    // Advance scheduled timers even when calm === true so UI transitions never hang.
    if (timers.length > 0) {
      const due: Array<() => void> = [];
      const keep: ScheduledTimer[] = [];
      for (const timer of timers) {
        timer.remaining -= dt * 1000;
        if (timer.remaining <= 0) due.push(timer.fn);
        else keep.push(timer);
      }
      timers = keep;
      for (const fn of due) fn();
    }

    if (particles.length === 0) {
      clearCanvas();
      return;
    }

    if (isCalm()) {
      for (const p of particles) p.handle.done = true;
      particles = [];
      clearCanvas();
      return;
    }

    resizeCanvas();
    clearCanvas();

    const alive: LiveParticle[] = [];
    for (const p of particles) {
      if (p.handle.done) continue;
      p.age += dt;
      const progress = clamp(p.age / p.life, 0, 1);
      if (ctx) {
        ctx.save();
        p.draw(ctx, progress);
        ctx.restore();
      }
      if (p.age >= p.life) {
        p.handle.done = true;
      } else {
        alive.push(p);
      }
    }
    particles = alive;
  }

  function add(
    life: number,
    draw: (ctx: CanvasRenderingContext2D, progress: number) => void,
  ): SakugaParticleHandle {
    const handle: SakugaParticleHandle = {
      done: false,
      cancel() {
        handle.done = true;
      },
    };
    if (isCalm()) {
      handle.done = true;
      return handle;
    }
    particles.push({ age: 0, life: Math.max(0.08, life), draw, handle });
    ensureRunning();
    return handle;
  }

  function later(ms: number, fn: () => void): () => void {
    const entry: ScheduledTimer = { remaining: Math.max(0, ms), fn };
    timers.push(entry);
    ensureRunning();
    return () => {
      timers = timers.filter((t) => t !== entry);
    };
  }

  function auraSwirl(x: number, y: number, opts: SakugaEffectOptions = {}): SakugaParticleHandle {
    const s = effectiveScale(opts.scale ?? 1);
    const radius = (opts.radius ?? 26) * (0.7 + s * 0.6);
    const color = opts.color ?? "#C49BFF";
    return add(0.75, (c, t) => {
      const env = Math.sin(t * Math.PI);
      const start = t * TAU * 1.4;
      c.globalAlpha = 0.55 * env;
      c.strokeStyle = color;
      c.lineWidth = Math.max(0.8, 2.2 * s * (1 - t * 0.35));
      c.lineCap = "round";
      c.beginPath();
      c.arc(x, y, radius * (0.9 + t * 0.25), start, start + Math.PI * 1.15);
      c.stroke();
      c.globalAlpha = 0.32 * env;
      c.strokeStyle = palette.fill;
      c.beginPath();
      c.arc(x, y, radius * 0.72, -start, -start + Math.PI * 0.75);
      c.stroke();
    });
  }

  function kutsunaBolt(x: number, y: number, opts: SakugaEffectOptions = {}): SakugaParticleHandle {
    const s = effectiveScale(opts.scale ?? 1);
    const len = (opts.length ?? 28) * (0.75 + s);
    const color = opts.color ?? palette.accent;
    const baseAngle = opts.angle ?? -0.7;
    return add(0.28, (c, t) => {
      c.globalAlpha = (1 - t) * 0.85;
      c.strokeStyle = color;
      c.lineWidth = Math.max(1, 2.1 * s * (1 - t));
      c.lineCap = "round";
      c.beginPath();
      c.moveTo(x, y);
      const midX = x + Math.cos(baseAngle) * len * 0.5 + Math.sin(t * 25) * 4 * s;
      const midY = y + Math.sin(baseAngle) * len * 0.5 - Math.cos(t * 25) * 4 * s;
      const endX = x + Math.cos(baseAngle) * len * (0.6 + t * 0.5);
      const endY = y + Math.sin(baseAngle) * len * (0.6 + t * 0.5);
      c.lineTo(midX, midY);
      c.lineTo(endX, endY);
      c.stroke();
    });
  }

  function lines(x: number, y: number, opts: SakugaEffectOptions = {}): SakugaParticleHandle {
    const s = effectiveScale(opts.scale ?? 1);
    const count = Math.min(8, Math.max(3, opts.count ?? 5));
    const color = opts.color ?? palette.fill;
    const baseLen = (opts.length ?? 24) * (0.7 + s * 0.8);
    return add(0.32, (c, t) => {
      c.strokeStyle = color;
      c.lineCap = "round";
      for (let i = 0; i < count; i++) {
        const ang = (i / count) * TAU + 0.35;
        const inner = (8 + t * 28) * s + i * 1.5;
        const outer = inner + baseLen * (1 - t * 0.7);
        c.globalAlpha = (1 - t) * 0.45;
        c.lineWidth = Math.max(0.75, 1.5 * s * (1 - t));
        c.beginPath();
        c.moveTo(x + Math.cos(ang) * inner, y + Math.sin(ang) * inner);
        c.lineTo(x + Math.cos(ang) * outer, y + Math.sin(ang) * outer);
        c.stroke();
      }
    });
  }

  function kira(x: number, y: number, opts: SakugaEffectOptions = {}): SakugaParticleHandle {
    const s = effectiveScale(opts.scale ?? 1);
    const arm = (opts.radius ?? 14) * (0.65 + s * 0.9);
    const color = opts.color ?? palette.fill;
    return add(0.42, (c, t) => {
      const e = Math.sin(t * Math.PI);
      const r = arm * (0.4 + e * 0.85);
      c.translate(x, y);
      c.rotate(t * 0.35);
      c.globalAlpha = e * 0.88;
      c.fillStyle = color;
      c.beginPath();
      for (let i = 0; i < 4; i++) {
        const a = (i / 4) * TAU;
        const mid = a + Math.PI / 4;
        if (i === 0) c.moveTo(Math.cos(a) * r, Math.sin(a) * r);
        else c.lineTo(Math.cos(a) * r, Math.sin(a) * r);
        c.lineTo(Math.cos(mid) * r * 0.18, Math.sin(mid) * r * 0.18);
      }
      c.closePath();
      c.fill();
    });
  }

  function ring(x: number, y: number, opts: SakugaEffectOptions = {}): SakugaParticleHandle {
    const s = effectiveScale(opts.scale ?? 1);
    const maxR = (opts.radius ?? 36) * (0.75 + s * 0.65);
    const color = opts.color ?? palette.accent;
    return add(0.45, (c, t) => {
      const ease = 1 - (1 - t) ** 3;
      c.globalAlpha = (1 - t) * 0.65;
      c.strokeStyle = color;
      c.lineWidth = Math.max(0.75, 2.5 * s * (1 - t));
      c.beginPath();
      c.arc(x, y, maxR * ease, 0, TAU);
      c.stroke();
    });
  }

  function puff(x: number, y: number, opts: SakugaEffectOptions = {}): SakugaParticleHandle {
    const s = effectiveScale(opts.scale ?? 1);
    const count = Math.min(8, Math.max(4, opts.count ?? 6));
    const color = opts.color ?? palette.line;
    return add(0.48, (c, t) => {
      const ease = 1 - (1 - t) ** 2;
      c.fillStyle = color;
      for (let i = 0; i < count; i++) {
        const ang = (i / count) * TAU;
        const dist = (10 + ease * 26) * s;
        const pr = Math.max(0.5, 4.5 * s * (1 - t));
        c.globalAlpha = (1 - t) * 0.4;
        c.beginPath();
        c.arc(x + Math.cos(ang) * dist, y + Math.sin(ang) * dist, pr, 0, TAU);
        c.fill();
      }
    });
  }

  const api: SakugaFXApi = {
    version: 2,
    get paused() {
      return paused;
    },
    set paused(v: boolean) {
      paused = v;
      if (!paused) ensureRunning();
    },
    tune,
    get P() {
      return palette;
    },
    get calm() {
      return isCalm();
    },
    get now() {
      return elapsed;
    },
    get activeCount() {
      return particles.length;
    },
    Spring: SakugaSpring,
    applyTune(partial) {
      if (partial) Object.assign(tune, partial);
    },
    setMode(nextMode) {
      mode = nextMode;
      tune.fxScale = nextMode === "expressive" ? 0.85 : nextMode === "subtle" ? 0.45 : 0;
      if (isCalm()) {
        particles = [];
        clearCanvas();
      }
    },
    setTheme(theme) {
      palette = theme === "light" ? { ...LIGHT_PALETTE } : { ...DARK_PALETTE };
      tune.accent = palette.accent;
      tune.theme = theme === "light" ? "Aegis Light" : "Aegis Obsidian";
    },
    setCanvas(el) {
      canvas = el;
      ctx = el ? el.getContext("2d") : null;
      if (el) resizeCanvas();
    },
    advance,
    later,
    auraSwirl,
    kutsunaBolt,
    lines,
    kira,
    ring,
    puff,
    dispose() {
      if (rafId !== null && typeof cancelAnimationFrame === "function") {
        cancelAnimationFrame(rafId);
        rafId = null;
      }
      mq?.removeEventListener?.("change", onMotionChange);
      particles = [];
      timers = [];
      clearCanvas();
    },
  };

  return api;
}

let singleton: SakugaFXApi | null = null;

export function getSakugaEngine(): SakugaFXApi {
  if (!singleton) {
    singleton = createSakugaEngine();
  }
  if (typeof window !== "undefined") {
    window.SakugaFX = singleton;
  }
  return singleton;
}
