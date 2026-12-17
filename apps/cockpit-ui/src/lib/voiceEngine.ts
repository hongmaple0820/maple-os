/**
 * Dual-Track Desktop Voice Engine:
 * 1. Backend Offline / OpenAI-Compatible Track:
 *    - `BackendVadRecorder`: captures microphone via WebAudio (`AudioContext`), runs real-time
 *      RMS energy VAD with configurable trailing silence cutoff, resamples to 16kHz Mono 16-bit
 *      PCM WAV, and delivers a clean `Blob` for `POST /api/voice/stt`.
 *    - `playAudioBlob`: plays synthesized audio returned by `POST /api/voice/tts` with instant
 *      `Esc` / barge-in cancellation.
 * 2. Browser Native Fallback Track:
 *    - `VoiceListenerHandle` (`SpeechRecognition`) & `speakText` (`speechSynthesis`).
 */

export type VoiceLoopState = "idle" | "listening" | "thinking" | "speaking";

export interface VoiceCapabilities {
  micCaptureSupported: boolean;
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
  const micOk =
    typeof navigator !== "undefined" &&
    Boolean(navigator.mediaDevices?.getUserMedia) &&
    typeof window !== "undefined" &&
    Boolean(
      window.AudioContext ||
        (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext
    );
  return {
    micCaptureSupported: micOk,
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

let activeAudioElement: HTMLAudioElement | null = null;
let activeAudioUrl: string | null = null;

export function stopBackendAudioOutput(): void {
  if (activeAudioElement) {
    try {
      activeAudioElement.onended = null;
      activeAudioElement.onerror = null;
      activeAudioElement.pause();
      activeAudioElement.src = "";
    } catch {
      // ignore pause errors
    }
    activeAudioElement = null;
  }
  if (activeAudioUrl) {
    try {
      URL.revokeObjectURL(activeAudioUrl);
    } catch {
      // ignore
    }
    activeAudioUrl = null;
  }
}

export function stopSpeechOutput(): void {
  stopBackendAudioOutput();
  if (typeof window === "undefined" || !("speechSynthesis" in window)) return;
  try {
    window.speechSynthesis.cancel();
  } catch {
    // ignore WebView cancel noise
  }
}

export function playAudioBlob(
  blob: Blob,
  opts: { onStart?: () => void; onEnd?: () => void; onError?: (err: string) => void }
): boolean {
  stopSpeechOutput();
  try {
    const url = URL.createObjectURL(blob);
    const audio = new Audio(url);
    activeAudioElement = audio;
    activeAudioUrl = url;

    audio.onplay = () => opts.onStart?.();
    audio.onended = () => {
      stopBackendAudioOutput();
      opts.onEnd?.();
    };
    audio.onerror = () => {
      stopBackendAudioOutput();
      opts.onError?.("Backend TTS audio playback failed");
      opts.onEnd?.();
    };

    void audio.play().catch((err) => {
      stopBackendAudioOutput();
      opts.onError?.(err instanceof Error ? err.message : String(err));
      opts.onEnd?.();
    });
    return true;
  } catch (err) {
    stopBackendAudioOutput();
    opts.onError?.(err instanceof Error ? err.message : String(err));
    opts.onEnd?.();
    return false;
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
    stopSpeechOutput();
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

/**
 * Linearly resamples mono Float32 PCM chunks to 16,000 Hz and encodes a standard 16-bit PCM WAV Blob.
 */
export function encodePcmToWav16k(chunks: Float32Array[], inputSampleRate: number): Blob {
  let totalInput = 0;
  for (const c of chunks) totalInput += c.length;
  const merged = new Float32Array(totalInput);
  let offset = 0;
  for (const c of chunks) {
    merged.set(c, offset);
    offset += c.length;
  }

  const targetRate = 16000;
  const ratio = inputSampleRate / targetRate;
  const outLength = Math.max(1, Math.round(merged.length / ratio));
  const resampled = new Float32Array(outLength);
  for (let i = 0; i < outLength; i++) {
    const pos = i * ratio;
    const idx = Math.floor(pos);
    const frac = pos - idx;
    const s0 = merged[Math.min(idx, merged.length - 1)] ?? 0;
    const s1 = merged[Math.min(idx + 1, merged.length - 1)] ?? s0;
    resampled[i] = s0 + (s1 - s0) * frac;
  }

  const dataByteLen = resampled.length * 2;
  const buffer = new ArrayBuffer(44 + dataByteLen);
  const view = new DataView(buffer);

  const writeStr = (pos: number, s: string) => {
    for (let i = 0; i < s.length; i++) {
      view.setUint8(pos + i, s.charCodeAt(i));
    }
  };

  writeStr(0, "RIFF");
  view.setUint32(4, 36 + dataByteLen, true);
  writeStr(8, "WAVE");
  writeStr(12, "fmt ");
  view.setUint32(16, 16, true); // PCM subchunk size
  view.setUint16(20, 1, true); // PCM format
  view.setUint16(22, 1, true); // mono
  view.setUint32(24, targetRate, true);
  view.setUint32(28, targetRate * 2, true); // byte rate
  view.setUint16(32, 2, true); // block align
  view.setUint16(34, 16, true); // 16-bit
  writeStr(36, "data");
  view.setUint32(40, dataByteLen, true);

  let p = 44;
  for (let i = 0; i < resampled.length; i++) {
    const clamped = Math.max(-1, Math.min(1, resampled[i] ?? 0));
    view.setInt16(p, clamped < 0 ? clamped * 0x8000 : clamped * 0x7fff, true);
    p += 2;
  }

  return new Blob([buffer], { type: "audio/wav" });
}

export interface VadRecordOptions {
  vadThreshold?: number;
  vadSilenceMs?: number;
  maxDurationMs?: number;
  noSpeechTimeoutMs?: number;
  onStart?: () => void;
  onLevel?: (rms: number, speechDetected: boolean) => void;
  onComplete: (wavBlob: Blob) => void;
  onEmpty?: () => void;
  onError?: (message: string) => void;
}

/**
 * WebAudio 16kHz WAV recorder with client-side RMS energy VAD auto-cutoff.
 * Works natively in WebView2/Chromium without relying on Google/browser cloud SpeechRecognition.
 */
export class BackendVadRecorder {
  private stream: MediaStream | null = null;
  private ctx: AudioContext | null = null;
  private processor: ScriptProcessorNode | null = null;
  private source: MediaStreamAudioSourceNode | null = null;
  private chunks: Float32Array[] = [];
  private sampleRate = 48000;
  private active = false;
  private aborted = false;
  private speechStarted = false;
  private lastSpeechAt = 0;
  private startedAt = 0;
  private opts: VadRecordOptions | null = null;

  get isRecording(): boolean {
    return this.active;
  }

  async start(opts: VadRecordOptions): Promise<boolean> {
    if (
      typeof navigator === "undefined" ||
      !navigator.mediaDevices?.getUserMedia
    ) {
      opts.onError?.("当前运行环境不支持麦克风音频采集 (getUserMedia 不可用)。");
      return false;
    }

    stopSpeechOutput();
    this.abort();

    this.aborted = false;
    this.chunks = [];
    this.speechStarted = false;
    this.opts = opts;

    const threshold = Math.max(0.003, Math.min(0.25, opts.vadThreshold ?? 0.018));
    const silenceMs = Math.max(300, Math.min(4000, opts.vadSilenceMs ?? 900));
    const maxDurationMs = opts.maxDurationMs ?? 30_000;
    const noSpeechTimeoutMs = opts.noSpeechTimeoutMs ?? 7_000;

    try {
      const stream = await navigator.mediaDevices.getUserMedia({
        audio: {
          channelCount: 1,
          echoCancellation: true,
          noiseSuppression: true,
          autoGainControl: true,
        },
      });
      if (this.aborted) {
        stream.getTracks().forEach((t) => t.stop());
        return false;
      }

      const AudioCtx =
        window.AudioContext ||
        (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
      const ctx = new AudioCtx();
      const source = ctx.createMediaStreamSource(stream);
      const processor = ctx.createScriptProcessor(4096, 1, 1);

      this.stream = stream;
      this.ctx = ctx;
      this.source = source;
      this.processor = processor;
      this.sampleRate = ctx.sampleRate || 48000;
      this.startedAt = performance.now();
      this.lastSpeechAt = this.startedAt;
      this.active = true;

      processor.onaudioprocess = (ev) => {
        if (!this.active || this.aborted) return;
        const input = ev.inputBuffer.getChannelData(0);
        const copy = new Float32Array(input.length);
        copy.set(input);
        this.chunks.push(copy);

        let sumSq = 0;
        for (let i = 0; i < copy.length; i++) {
          const v = copy[i] ?? 0;
          sumSq += v * v;
        }
        const rms = Math.sqrt(sumSq / Math.max(1, copy.length));
        const now = performance.now();

        if (rms >= threshold) {
          this.speechStarted = true;
          this.lastSpeechAt = now;
        }
        opts.onLevel?.(rms, this.speechStarted);

        const elapsed = now - this.startedAt;
        if (elapsed >= maxDurationMs) {
          this.finishAndEmit();
          return;
        }
        if (this.speechStarted && now - this.lastSpeechAt >= silenceMs) {
          this.finishAndEmit();
          return;
        }
        if (!this.speechStarted && elapsed >= noSpeechTimeoutMs) {
          this.cleanupNodes();
          this.active = false;
          opts.onEmpty?.();
        }
      };

      source.connect(processor);
      processor.connect(ctx.destination);
      opts.onStart?.();
      return true;
    } catch (err) {
      this.cleanupNodes();
      this.active = false;
      const msg =
        err instanceof Error && err.name === "NotAllowedError"
          ? "麦克风权限被拒绝，请在系统设置中允许 MapleOS 访问麦克风。"
          : err instanceof Error
            ? err.message
            : String(err);
      opts.onError?.(msg);
      return false;
    }
  }

  stop(): void {
    if (!this.active) return;
    this.finishAndEmit();
  }

  abort(): void {
    this.aborted = true;
    this.active = false;
    this.chunks = [];
    this.cleanupNodes();
  }

  private finishAndEmit(): void {
    if (!this.active) return;
    this.active = false;
    const captured = this.chunks;
    const rate = this.sampleRate;
    const hadSpeech = this.speechStarted;
    const cb = this.opts;
    this.chunks = [];
    this.cleanupNodes();

    if (this.aborted || !cb) return;
    if (captured.length === 0 || (!hadSpeech && captured.length < 3)) {
      cb.onEmpty?.();
      return;
    }
    const wav = encodePcmToWav16k(captured, rate);
    cb.onComplete(wav);
  }

  private cleanupNodes(): void {
    try {
      if (this.processor) {
        this.processor.onaudioprocess = null;
        this.processor.disconnect();
      }
      this.source?.disconnect();
    } catch {
      // ignore disconnect errors
    }
    this.processor = null;
    this.source = null;

    if (this.stream) {
      for (const track of this.stream.getTracks()) {
        try {
          track.stop();
        } catch {
          // ignore
        }
      }
      this.stream = null;
    }
    if (this.ctx) {
      void this.ctx.close().catch(() => {});
      this.ctx = null;
    }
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
 * Browser fallback SpeechRecognition handle (used when sttProvider === "browser").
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
        "当前运行环境不支持浏览器 SpeechRecognition；请在右侧「语音引擎」配置本地离线 Whisper 或 OpenAI 兼容端点。"
      );
      return false;
    }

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
