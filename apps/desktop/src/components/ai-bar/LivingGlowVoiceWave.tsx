import { useEffect, useRef } from "react";
import { useAegisStore } from "@/store/useAegisStore";

export interface LivingGlowVoiceWaveProps {
  active: boolean;
  onRmsSample?: (rms: number) => void;
  onMicError?: (message: string) => void;
}

const BAND_COUNT = 24;

/**
 * Clipped bottom-perimeter living aurora wave driven by real Web Audio API AnalyserNode
 * RMS/FFT bands (cool spectral silver-cyan -> emerald-violet -> pearl).
 * Recedes cleanly to pure dark obsidian in silence.
 * Exposes window.__setVoiceBands(bands) for deterministic Chrome verification.
 */
export function LivingGlowVoiceWave({
  active,
  onRmsSample,
  onMicError,
}: LivingGlowVoiceWaveProps) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const reducedMotion = useAegisStore((s) => s.reducedMotion);
  const overrideBandsRef = useRef<number[] | null>(null);
  const smoothedRef = useRef<number[]>(new Array(BAND_COUNT).fill(0));
  const onRmsRef = useRef(onRmsSample);
  const onMicErrorRef = useRef(onMicError);
  onRmsRef.current = onRmsSample;
  onMicErrorRef.current = onMicError;

  useEffect(() => {
    window.__setVoiceBands = (bands: number[] | null) => {
      if (!bands) {
        overrideBandsRef.current = null;
        return;
      }
      overrideBandsRef.current = bands.map((v) =>
        Number.isFinite(v) ? Math.min(1, Math.max(0, v)) : 0,
      );
    };
    return () => {
      delete window.__setVoiceBands;
    };
  }, []);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    let rafId: number | null = null;
    let disposed = false;
    let stream: MediaStream | null = null;
    let audioCtx: AudioContext | null = null;
    let analyser: AnalyserNode | null = null;
    let freqData: Uint8Array<ArrayBuffer> | null = null;

    const startAudio = async () => {
      if (!active || overrideBandsRef.current !== null) return;
      if (!navigator.mediaDevices || typeof navigator.mediaDevices.getUserMedia !== "function") {
        onMicErrorRef.current?.("Microphone API unavailable in this environment. Use text or Web Speech.");
        return;
      }
      try {
        stream = await navigator.mediaDevices.getUserMedia({ audio: true });
        if (disposed) {
          stream.getTracks().forEach((t) => t.stop());
          return;
        }
        const AudioCtor = window.AudioContext || (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
        if (!AudioCtor) return;
        audioCtx = new AudioCtor();
        const source = audioCtx.createMediaStreamSource(stream);
        analyser = audioCtx.createAnalyser();
        analyser.fftSize = 128;
        analyser.smoothingTimeConstant = 0.78;
        source.connect(analyser);
        freqData = new Uint8Array(new ArrayBuffer(analyser.frequencyBinCount));
      } catch {
        onMicErrorRef.current?.("Microphone permission denied. Falling back to text input.");
      }
    };

    void startAudio();

    const drawFrame = () => {
      if (disposed) return;
      const dpr = Math.min(2, window.devicePixelRatio || 1);
      const w = canvas.clientWidth || 560;
      const h = canvas.clientHeight || 44;
      if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
        canvas.width = Math.round(w * dpr);
        canvas.height = Math.round(h * dpr);
      }
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      ctx.clearRect(0, 0, w, h);

      const override = overrideBandsRef.current;
      let rms = 0;

      for (let i = 0; i < BAND_COUNT; i++) {
        let raw = 0;
        if (override && override.length > 0) {
          raw = override[Math.min(override.length - 1, Math.floor((i / BAND_COUNT) * override.length))];
        } else if (active && analyser && freqData) {
          if (i === 0) analyser.getByteFrequencyData(freqData);
          const bin = Math.min(freqData.length - 1, Math.floor((i / BAND_COUNT) * freqData.length * 0.7));
          raw = freqData[bin] / 255;
        }
        const prev = smoothedRef.current[i];
        const next = override ? raw : prev + (raw - prev) * (raw > prev ? 0.35 : 0.14);
        smoothedRef.current[i] = next < 0.005 ? 0 : next;
        rms += smoothedRef.current[i] * smoothedRef.current[i];
      }

      rms = Math.sqrt(rms / BAND_COUNT);
      onRmsRef.current?.(rms);
      canvas.dataset.rms = rms.toFixed(3);

      if (rms > 0.008 && (!reducedMotion || override)) {
        // Cool spectral silver-cyan -> emerald-violet -> pearl bottom-perimeter aurora
        const grad = ctx.createLinearGradient(0, h, w, h);
        grad.addColorStop(0.0, `rgba(123, 240, 255, ${(0.25 + rms * 0.65).toFixed(3)})`);
        grad.addColorStop(0.32, `rgba(0, 255, 136, ${(0.22 + rms * 0.6).toFixed(3)})`);
        grad.addColorStop(0.68, `rgba(196, 155, 255, ${(0.25 + rms * 0.65).toFixed(3)})`);
        grad.addColorStop(1.0, `rgba(232, 237, 245, ${(0.3 + rms * 0.6).toFixed(3)})`);

        ctx.save();
        ctx.beginPath();
        ctx.moveTo(0, h);
        const step = w / (BAND_COUNT - 1);
        for (let i = 0; i < BAND_COUNT; i++) {
          const x = i * step;
          const edgeWindow = Math.sin((i / (BAND_COUNT - 1)) * Math.PI);
          const amp = smoothedRef.current[i] * (h - 6) * (0.35 + 0.65 * edgeWindow);
          ctx.lineTo(x, h - Math.max(1.5, amp));
        }
        ctx.lineTo(w, h);
        ctx.closePath();
        ctx.fillStyle = grad;
        ctx.globalAlpha = Math.min(0.88, rms * 1.15);
        ctx.fill();

        // Crisp pearl edge highlight along wave crest
        ctx.beginPath();
        for (let i = 0; i < BAND_COUNT; i++) {
          const x = i * step;
          const edgeWindow = Math.sin((i / (BAND_COUNT - 1)) * Math.PI);
          const amp = smoothedRef.current[i] * (h - 6) * (0.35 + 0.65 * edgeWindow);
          if (i === 0) ctx.moveTo(x, h - Math.max(1.5, amp));
          else ctx.lineTo(x, h - Math.max(1.5, amp));
        }
        ctx.strokeStyle = "rgba(232, 237, 245, 0.72)";
        ctx.lineWidth = 1.4;
        ctx.stroke();
        ctx.restore();
      }

      rafId = requestAnimationFrame(drawFrame);
    };

    rafId = requestAnimationFrame(drawFrame);

    return () => {
      disposed = true;
      if (rafId !== null) cancelAnimationFrame(rafId);
      if (stream) stream.getTracks().forEach((t) => t.stop());
      void audioCtx?.close().catch(() => {});
    };
  }, [active, reducedMotion]);

  return (
    <canvas
      ref={canvasRef}
      data-testid="living-glow-wave"
      data-voice-active={active ? "true" : "false"}
      aria-hidden="true"
      className="pointer-events-none absolute inset-x-0 bottom-0 h-10 w-full"
    />
  );
}
