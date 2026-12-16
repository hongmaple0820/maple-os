/**
 * Browser / WebView2 Native Voice Engine (STT + TTS + Barge-in + Continuous Loop).
 *
 * Strictly honest capability detection: if SpeechRecognition or speechSynthesis is unavailable
 * in the host WebView, reports the real limitation instead of simulating transcripts or audio.
 */

export type VoiceLoopState = "idle" | "listening" | "thinking" | "speaking";

export interface VoiceCapabilities {
  sttSupported: boolean;
  ttsSupported: boolean;
  sttProvider: string;
  ttsProvider: string;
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

interface SpeechRecognitionErrorEventLike {
  error: string;
  message?: string;
}

interface SpeechRecognitionLike {
  lang: string;
  continuous: boolean;
  interimResults: boolean;
  maxAlternatives: number;
  onstart: (() => void) | null;
  onend: (() => void) | null;
  onerror: ((ev: SpeechRecognitionErrorEventLike) => void) | null;
  onresult: ((ev: SpeechRecognitionEventLike) => void) | null;
  start(): void;
  stop(): void;
  abort(): void;
}

type SpeechRecognitionCtor = new () => SpeechRecognitionLike;

function resolveSpeechRecognitionCtor(): SpeechRecognitionCtor | null {
  if (typeof window === "undefined") return null;
  const w = window as unknown as {
    SpeechRecognition?: SpeechRecognitionCtor;
    webkitSpeechRecognition?: SpeechRecognitionCtor;
  };
  return w.SpeechRecognition ?? w.webkitSpeechRecognition ?? null;
}

export function getVoiceCapabilities(): VoiceCapabilities {
  const sttCtor = resolveSpeechRecognitionCtor();
  const ttsOk = typeof window !== "undefined" && "speechSynthesis" in window;
  return {
    sttSupported: Boolean(sttCtor),
    ttsSupported: ttsOk,
    sttProvider: sttCtor ? "WebView SpeechRecognition" : "unavailable",
    ttsProvider: ttsOk ? "WebView speechSynthesis" : "unavailable",
  };
}

export function listSpeechVoices(): SpeechSynthesisVoice[] {
  if (typeof window === "undefined" || !("speechSynthesis" in window)) {
    return [];
  }
  try {
    return window.speechSynthesis.getVoices();
  } catch {
    return [];
  }
}

export interface VoiceSpeakOptions {
  lang: string;
  voiceName?: string | null;
  rate?: number;
  onStart?: () => void;
  onEnd?: () => void;
  onError?: (err: string) => void;
}

export function stopSpeechOutput(): void {
  if (typeof window === "undefined" || !("speechSynthesis" in window)) return;
  try {
    window.speechSynthesis.cancel();
  } catch {
    // ignore WebView cancel noise
  }
}

export function speakText(text: string, opts: VoiceSpeakOptions): boolean {
  const trimmed = text.trim();
  if (!trimmed) {
    opts.onEnd?.();
    return false;
  }
  if (typeof window === "undefined" || !("speechSynthesis" in window)) {
    opts.onError?.("Host WebView does not expose speechSynthesis TTS");
    opts.onEnd?.();
    return false;
  }

  try {
    window.speechSynthesis.cancel();
    const utter = new SpeechSynthesisUtterance(trimmed);
    utter.lang = opts.lang || "zh-CN";
    utter.rate = Math.max(0.6, Math.min(1.8, opts.rate ?? 1.0));
    if (opts.voiceName) {
      const voices = listSpeechVoices();
      const matched = voices.find((v) => v.name === opts.voiceName);
      if (matched) utter.voice = matched;
    }
    utter.onstart = () => opts.onStart?.();
    utter.onend = () => opts.onEnd?.();
    utter.onerror = (ev) => {
      opts.onError?.(ev.error || "TTS playback error");
      opts.onEnd?.();
    };
    window.speechSynthesis.speak(utter);
    return true;
  } catch (err) {
    opts.onError?.(err instanceof Error ? err.message : String(err));
    opts.onEnd?.();
    return false;
  }
}

export interface ListenCallbacks {
  lang: string;
  onStart?: () => void;
  onInterim?: (text: string) => void;
  onFinal: (text: string) => void;
  onEnd?: () => void;
  onError?: (errorCode: string, message: string) => void;
}

/**
 * Stateful voice recognition handle supporting clean single-turn capture,
 * continuous conversation loop restarts, and instant barge-in cancellation.
 */
export class VoiceListenerHandle {
  private rec: SpeechRecognitionLike | null = null;
  private active = false;
  private aborted = false;

  get isListening(): boolean {
    return this.active;
  }

  start(cb: ListenCallbacks): boolean {
    const Ctor = resolveSpeechRecognitionCtor();
    if (!Ctor) {
      cb.onError?.(
        "STT_UNSUPPORTED",
        "当前运行环境不支持浏览器/WebView2 SpeechRecognition 语音识别，可直接使用文字对话或外部语音输入法。"
      );
      return false;
    }

    // Barge-in: halt any ongoing TTS playback before listening
    stopSpeechOutput();
    this.abort();

    this.aborted = false;
    const rec = new Ctor();
    rec.lang = cb.lang || "zh-CN";
    rec.continuous = false;
    rec.interimResults = true;
    rec.maxAlternatives = 1;

    let finalEmitted = false;
    let latestTranscript = "";

    rec.onstart = () => {
      this.active = true;
      cb.onStart?.();
    };

    rec.onresult = (ev) => {
      if (this.aborted) return;
      let interim = "";
      let finalChunk = "";
      for (let i = ev.resultIndex; i < ev.results.length; i++) {
        const res = ev.results[i];
        const piece = res?.[0]?.transcript ?? "";
        if (res?.isFinal) {
          finalChunk += piece;
        } else {
          interim += piece;
        }
      }
      if (interim.trim()) {
        latestTranscript = interim.trim();
        cb.onInterim?.(latestTranscript);
      }
      if (finalChunk.trim() && !finalEmitted) {
        finalEmitted = true;
        latestTranscript = finalChunk.trim();
        cb.onFinal(latestTranscript);
      }
    };

    rec.onerror = (ev) => {
      this.active = false;
      if (this.aborted || ev.error === "aborted") return;
      const readable =
        ev.error === "not-allowed"
          ? "麦克风权限被拒绝，请在系统/浏览器中允许麦克风访问。"
          : ev.error === "no-speech"
            ? "未检测到语音输入。"
            : ev.message || `语音识别错误: ${ev.error}`;
      cb.onError?.(ev.error, readable);
    };

    rec.onend = () => {
      this.active = false;
      if (!this.aborted && !finalEmitted && latestTranscript.trim()) {
        finalEmitted = true;
        cb.onFinal(latestTranscript.trim());
      }
      cb.onEnd?.();
    };

    this.rec = rec;
    try {
      rec.start();
      return true;
    } catch (err) {
      this.active = false;
      cb.onError?.("START_FAILED", err instanceof Error ? err.message : String(err));
      return false;
    }
  }

  stop(): void {
    this.active = false;
    try {
      this.rec?.stop();
    } catch {
      // ignore stop after end
    }
  }

  abort(): void {
    this.aborted = true;
    this.active = false;
    try {
      this.rec?.abort();
    } catch {
      // ignore
    }
    this.rec = null;
  }
}
