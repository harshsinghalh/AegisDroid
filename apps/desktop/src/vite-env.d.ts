/// <reference types="vite/client" />
/// <reference types="@webgpu/types" />

interface Window {
  __TAURI_INTERNALS__?: Record<string, unknown>;
  __sendBtnRenders?: number;
  __setVoiceBands?: (bands: number[] | null) => void;
  __triggerGlassBudgetOverrun?: (sampleMs?: number, frames?: number) => void;
  __resetGlassBudget?: () => void;
  SakugaFX?: import("./components/sakuga/engine").SakugaFXApi;
}

interface SpeechRecognitionAlternativeLike {
  transcript: string;
  confidence: number;
}

interface SpeechRecognitionResultLike {
  isFinal: boolean;
  length: number;
  [index: number]: SpeechRecognitionAlternativeLike;
}

interface SpeechRecognitionEventLike {
  resultIndex: number;
  results: {
    length: number;
    [index: number]: SpeechRecognitionResultLike;
  };
}

interface SpeechRecognitionLike {
  continuous: boolean;
  interimResults: boolean;
  lang: string;
  onresult: ((ev: SpeechRecognitionEventLike) => void) | null;
  onerror: ((ev: { error: string }) => void) | null;
  onend: (() => void) | null;
  start(): void;
  stop(): void;
}

interface Window {
  SpeechRecognition?: new () => SpeechRecognitionLike;
  webkitSpeechRecognition?: new () => SpeechRecognitionLike;
}
