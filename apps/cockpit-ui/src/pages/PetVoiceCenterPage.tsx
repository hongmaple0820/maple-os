import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type {
  AgentDefinitionRecord,
  HudSettings,
  LlmProviderRecord,
  ProjectRecord,
} from "../contracts/types";
import type {
  InstalledPetPack,
  PetAgentBindingRecord,
  PetConversationTurnRecord,
  PetStageState,
  ScannedSessionItem,
  VoiceBackendCapabilities,
  VoiceBackendConfig,
  VoiceSttProvider,
  VoiceTtsProvider,
} from "../lib/apiTypes";
import type { DeckClient } from "../lib/client";
import { fmtClientLabel, fmtRelativeTime } from "../lib/format";
import { t, type Lang } from "../lib/i18n";
import { toggleWindow } from "../lib/tauriBridge";
import {
  BackendVadRecorder,
  getVoiceCapabilities,
  listSpeechVoices,
  playAudioBlob,
  speakText,
  stopSpeechOutput,
  VoiceListenerHandle,
  type VoiceLoopState,
} from "../lib/voiceEngine";
import { PetPackPlayer } from "../stage/PetPackPlayer";
import { PetSvg, WARDROBE_ACCESSORY_OPTIONS } from "../stage/PetSvg";

export interface VoiceWakeSignal {
  nonce: number;
  petId?: string | null;
  chord?: string;
  source?: string;
}

interface PetVoiceCenterPageProps {
  client: DeckClient | null;
  lang: Lang;
  petsState: PetStageState | null | undefined;
  petPacks: InstalledPetPack[];
  settings: HudSettings | undefined;
  agentDefinitions: AgentDefinitionRecord[];
  llmProviders: LlmProviderRecord[];
  sessions: ScannedSessionItem[];
  projects: ProjectRecord[];
  voiceWakeSignal?: VoiceWakeSignal | null;
  onUpdateSettings: (patch: Partial<HudSettings>) => Promise<void>;
  onRefresh: () => Promise<void>;
  onNotice: (msg: string) => void;
}

type PetCenterSideTab = "binding" | "engine" | "wardrobe";

const DEFAULT_PET_SETTINGS = {
  enabled: true,
  skin: "cyber",
  size: "md",
  x: -1,
  y: -1,
  autoBubble: true,
  showRing: true,
  interactive: true,
  accessories: {} as Record<string, string[]>,
  perPetSkin: {} as Record<string, string>,
};

function isSafeHotkeyChord(chord: string): boolean {
  const mods = chord
    .split("+")
    .map((s) => s.trim().toLowerCase())
    .filter((m) => ["ctrl", "control", "alt", "shift", "win", "super"].includes(m));
  return mods.length >= 2;
}

export const PetVoiceCenterPage: React.FC<PetVoiceCenterPageProps> = ({
  client,
  lang,
  petsState,
  petPacks,
  settings,
  agentDefinitions,
  llmProviders,
  sessions,
  projects,
  voiceWakeSignal,
  onUpdateSettings,
  onRefresh,
  onNotice,
}) => {
  const zh = lang === "zh";
  const stagePets = petsState?.pets ?? [];

  const [bindings, setBindings] = useState<PetAgentBindingRecord[]>([]);
  const [selectedPetId, setSelectedPetId] = useState<string>("pip");
  const [turns, setTurns] = useState<PetConversationTurnRecord[]>([]);
  const [sideTab, setSideTab] = useState<PetCenterSideTab>("binding");

  // Voice runtime state
  const voiceCaps = useMemo(() => getVoiceCapabilities(), []);
  const [backendVoiceCfg, setBackendVoiceCfg] = useState<VoiceBackendConfig | null>(null);
  const [backendVoiceCaps, setBackendVoiceCaps] = useState<VoiceBackendCapabilities | null>(null);
  const [vadLevel, setVadLevel] = useState(0);
  const [vadSpeechActive, setVadSpeechActive] = useState(false);

  // Voice engine form drafts
  const [engSttProvider, setEngSttProvider] = useState<VoiceSttProvider>("browser");
  const [engWhisperBin, setEngWhisperBin] = useState("");
  const [engWhisperModel, setEngWhisperModel] = useState("");
  const [engWhisperLang, setEngWhisperLang] = useState("zh");
  const [engWhisperGpu, setEngWhisperGpu] = useState(true);
  const [engSttBaseUrl, setEngSttBaseUrl] = useState("");
  const [engSttModel, setEngSttModel] = useState("whisper-1");
  const [engSttApiKey, setEngSttApiKey] = useState("");
  const [engTtsProvider, setEngTtsProvider] = useState<VoiceTtsProvider>("browser");
  const [engTtsBaseUrl, setEngTtsBaseUrl] = useState("");
  const [engTtsModel, setEngTtsModel] = useState("tts-1");
  const [engTtsVoice, setEngTtsVoice] = useState("alloy");
  const [engTtsSpeed, setEngTtsSpeed] = useState(1.0);
  const [engTtsApiKey, setEngTtsApiKey] = useState("");
  const [engPiperBin, setEngPiperBin] = useState("");
  const [engPiperModel, setEngPiperModel] = useState("");
  const [engVadSilenceMs, setEngVadSilenceMs] = useState(900);
  const [engVadThreshold, setEngVadThreshold] = useState(0.018);
  const [savingVoiceEngine, setSavingVoiceEngine] = useState(false);

  const [availableVoices, setAvailableVoices] = useState<SpeechSynthesisVoice[]>(() =>
    listSpeechVoices()
  );
  const [voiceState, setVoiceState] = useState<VoiceLoopState>("idle");
  const [interimText, setInterimText] = useState("");
  const [continuousVoice, setContinuousVoice] = useState(false);
  const [autoSpeak, setAutoSpeak] = useState(true);
  const [dispatchToSession, setDispatchToSession] = useState(false);
  const [draftText, setDraftText] = useState("");
  const [sending, setSending] = useState(false);
  const [petBusy, setPetBusy] = useState(false);

  // Summon & PetPack form state
  const [summonClient, setSummonClient] = useState("claude");
  const [packDirInput, setPackDirInput] = useState("");
  const [voiceHotkeyDraft, setVoiceHotkeyDraft] = useState(
    settings?.hotkeys?.voiceWake || "Ctrl+Alt+V"
  );

  // Binding form drafts
  const [bindName, setBindName] = useState("");
  const [bindPersona, setBindPersona] = useState("");
  const [bindDefId, setBindDefId] = useState("");
  const [bindRuntime, setBindRuntime] = useState("pip");
  const [bindProviderId, setBindProviderId] = useState("");
  const [bindModel, setBindModel] = useState("");
  const [bindSessionId, setBindSessionId] = useState("");
  const [bindProjectId, setBindProjectId] = useState("");
  const [bindVoiceLang, setBindVoiceLang] = useState("zh-CN");
  const [bindVoiceName, setBindVoiceName] = useState("");
  const [bindVoiceRate, setBindVoiceRate] = useState(1.0);
  const [savingBinding, setSavingBinding] = useState(false);

  const listenerRef = useRef<VoiceListenerHandle | null>(null);
  const vadRecorderRef = useRef<BackendVadRecorder | null>(null);
  const backendVoiceCfgRef = useRef<VoiceBackendConfig | null>(null);
  backendVoiceCfgRef.current = backendVoiceCfg;
  const backendVoiceCapsRef = useRef<VoiceBackendCapabilities | null>(null);
  backendVoiceCapsRef.current = backendVoiceCaps;
  const continuousRef = useRef(continuousVoice);
  continuousRef.current = continuousVoice;
  const autoSpeakRef = useRef(autoSpeak);
  autoSpeakRef.current = autoSpeak;
  const dispatchRef = useRef(dispatchToSession);
  dispatchRef.current = dispatchToSession;
  const selectedPetRef = useRef(selectedPetId);
  selectedPetRef.current = selectedPetId;
  const lastHandledWakeNonceRef = useRef<number>(0);
  const chatEndRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    listenerRef.current = new VoiceListenerHandle();
    vadRecorderRef.current = new BackendVadRecorder();
    const refreshVoices = () => setAvailableVoices(listSpeechVoices());
    refreshVoices();
    if (typeof window !== "undefined" && "speechSynthesis" in window) {
      window.speechSynthesis.addEventListener?.("voiceschanged", refreshVoices);
    }
    return () => {
      listenerRef.current?.abort();
      vadRecorderRef.current?.abort();
      stopSpeechOutput();
      if (typeof window !== "undefined" && "speechSynthesis" in window) {
        window.speechSynthesis.removeEventListener?.("voiceschanged", refreshVoices);
      }
    };
  }, []);

  const loadVoiceBackend = useCallback(async () => {
    if (!client) return;
    try {
      const res = await client.getVoiceConfig();
      setBackendVoiceCfg(res.config);
      setBackendVoiceCaps(res.capabilities);
      setEngSttProvider((res.config.sttProvider as VoiceSttProvider) || "browser");
      setEngWhisperBin(res.config.whisperBinPath || "");
      setEngWhisperModel(res.config.whisperModelPath || "");
      setEngWhisperLang(res.config.whisperLanguage || "zh");
      setEngWhisperGpu(res.config.whisperUseGpu);
      setEngSttBaseUrl(res.config.sttBaseUrl || "");
      setEngSttModel(res.config.sttModel || "whisper-1");
      setEngTtsProvider((res.config.ttsProvider as VoiceTtsProvider) || "browser");
      setEngTtsBaseUrl(res.config.ttsBaseUrl || "");
      setEngTtsModel(res.config.ttsModel || "tts-1");
      setEngTtsVoice(res.config.ttsVoice || "alloy");
      setEngTtsSpeed(res.config.ttsSpeed || 1.0);
      setEngPiperBin(res.config.piperBinPath || "");
      setEngPiperModel(res.config.piperModelPath || "");
      setEngVadSilenceMs(res.config.vadSilenceMs || 900);
      setEngVadThreshold(res.config.vadThreshold || 0.018);
    } catch {
      // keep browser fallback if daemon is older
    }
  }, [client]);

  useEffect(() => {
    void loadVoiceBackend();
  }, [loadVoiceBackend]);

  useEffect(() => {
    if (settings?.hotkeys?.voiceWake) {
      setVoiceHotkeyDraft(settings.hotkeys.voiceWake);
    }
  }, [settings?.hotkeys?.voiceWake]);

  const loadBindings = useCallback(async () => {
    if (!client) return;
    try {
      const res = await client.listPetBindings();
      setBindings(res.bindings);
    } catch {
      // keep existing bindings on transient failure
    }
  }, [client]);

  const loadHistory = useCallback(
    async (petId: string) => {
      if (!client || !petId) return;
      try {
        const res = await client.getPetHistory(petId, 60);
        setTurns(res.turns);
      } catch {
        setTurns([]);
      }
    },
    [client]
  );

  useEffect(() => {
    void loadBindings();
  }, [loadBindings]);

  useEffect(() => {
    void loadHistory(selectedPetId);
  }, [selectedPetId, loadHistory]);

  useEffect(() => {
    chatEndRef.current?.scrollIntoView({ behavior: "smooth" });
  }, [turns.length, interimText]);

  const activeBinding = useMemo(
    () => bindings.find((b) => b.petId === selectedPetId) ?? null,
    [bindings, selectedPetId]
  );

  const activeStagePet = useMemo(
    () => stagePets.find((p) => p.petId === selectedPetId) ?? stagePets[0] ?? null,
    [stagePets, selectedPetId]
  );

  // Sync binding editor drafts when switching selected pet or after binding save
  useEffect(() => {
    if (activeBinding) {
      setBindName(activeBinding.displayName);
      setBindPersona(activeBinding.personaPrompt);
      setBindDefId(activeBinding.agentDefinitionId ?? "");
      setBindRuntime(activeBinding.runtimeClient || selectedPetId);
      setBindProviderId(activeBinding.providerId ?? "");
      setBindModel(activeBinding.model ?? "");
      setBindSessionId(activeBinding.sessionId ?? "");
      setBindProjectId(activeBinding.projectId ?? "");
      setBindVoiceLang(activeBinding.voiceLang || "zh-CN");
      setBindVoiceName(activeBinding.voiceName ?? "");
      setBindVoiceRate(activeBinding.voiceRate || 1.0);
      setAutoSpeak(activeBinding.autoSpeak);
      setContinuousVoice(activeBinding.continuousVoice);
    } else {
      const stageMatch = stagePets.find((p) => p.petId === selectedPetId);
      setBindName(
        stageMatch?.displayName ||
          (selectedPetId === "pip" ? "小鹊 · Pip" : fmtClientLabel(selectedPetId))
      );
      setBindPersona("");
      setBindDefId("");
      setBindRuntime(stageMatch?.client || selectedPetId);
      setBindProviderId("");
      setBindModel("");
      setBindSessionId(stageMatch?.activeSessionId ?? "");
      setBindProjectId("");
      setBindVoiceLang(zh ? "zh-CN" : "en-US");
      setBindVoiceName("");
      setBindVoiceRate(1.0);
      setAutoSpeak(true);
      setContinuousVoice(false);
    }
  }, [activeBinding, selectedPetId, stagePets, zh]);

  const interruptVoice = useCallback(() => {
    listenerRef.current?.abort();
    vadRecorderRef.current?.abort();
    stopSpeechOutput();
    setInterimText("");
    setVadLevel(0);
    setVadSpeechActive(false);
    setVoiceState("idle");
  }, []);

  const startListeningRef = useRef<() => void>(() => {});

  const speakReplyUnified = useCallback(
    async (text: string, petId: string, onDone: () => void) => {
      const cfg = backendVoiceCfgRef.current;
      const caps = backendVoiceCapsRef.current;
      const useBackendTts =
        Boolean(client) &&
        cfg &&
        cfg.ttsProvider !== "browser" &&
        Boolean(caps?.activeTtsReady);

      if (useBackendTts && client) {
        try {
          setVoiceState("speaking");
          const { blob } = await client.synthesizeVoiceSpeech({
            text,
            petId,
            voice: bindVoiceName || cfg.ttsVoice || undefined,
            speed: bindVoiceRate || cfg.ttsSpeed || 1.0,
          });
          const started = playAudioBlob(blob, {
            onStart: () => setVoiceState("speaking"),
            onEnd: onDone,
            onError: (err) => {
              onNotice(err);
              onDone();
            },
          });
          if (!started) onDone();
          return;
        } catch (err) {
          onNotice(err instanceof Error ? err.message : String(err));
          // Fall back to browser speechSynthesis if available
        }
      }

      const started = speakText(text, {
        lang: bindVoiceLang || (zh ? "zh-CN" : "en-US"),
        voiceName: bindVoiceName || undefined,
        rate: bindVoiceRate,
        onStart: () => setVoiceState("speaking"),
        onEnd: onDone,
        onError: (err) => {
          onNotice(err);
          onDone();
        },
      });
      if (!started) onDone();
    },
    [client, bindVoiceLang, bindVoiceName, bindVoiceRate, onNotice, zh]
  );

  const submitConverse = useCallback(
    async (text: string, source: "text" | "voice", petIdOverride?: string) => {
      const clean = text.trim();
      const targetPet = (petIdOverride ?? selectedPetRef.current) || "pip";
      if (!client || !clean) return;
      setSending(true);
      setVoiceState("thinking");
      try {
        const res = await client.conversePet(targetPet, {
          text: clean,
          source,
          dispatchToSession: dispatchRef.current,
          sessionIdOverride: bindSessionId || undefined,
        });
        setDraftText("");
        setInterimText("");
        await loadHistory(targetPet);
        await onRefresh();

        const afterSpeak = () => {
          if (continuousRef.current) {
            setTimeout(() => startListeningRef.current(), 240);
          } else {
            setVoiceState("idle");
          }
        };

        if (autoSpeakRef.current && res.speakText) {
          await speakReplyUnified(res.speakText, targetPet, afterSpeak);
        } else if (continuousRef.current && source === "voice") {
          setTimeout(() => startListeningRef.current(), 240);
        } else {
          setVoiceState("idle");
        }
      } catch (err) {
        onNotice(err instanceof Error ? err.message : String(err));
        setVoiceState("idle");
      } finally {
        setSending(false);
      }
    },
    [client, bindSessionId, loadHistory, onRefresh, onNotice, speakReplyUnified]
  );

  const startListening = useCallback(() => {
    const cfg = backendVoiceCfgRef.current;
    const caps = backendVoiceCapsRef.current;
    const useBackendStt = Boolean(client) && cfg && cfg.sttProvider !== "browser";

    if (useBackendStt && client) {
      const rec = vadRecorderRef.current;
      if (!rec) return;
      if (rec.isRecording) {
        rec.stop();
        return;
      }
      if (!caps?.activeSttReady) {
        onNotice(
          caps?.notes?.[0] ||
            (zh
              ? `后端 STT (${cfg.sttProvider}) 尚未就绪，请在右侧「语音引擎」检查模型或端点路径。`
              : `Backend STT (${cfg.sttProvider}) not ready — check Voice Engine tab.`)
        );
        return;
      }
      void rec.start({
        vadThreshold: cfg.vadThreshold,
        vadSilenceMs: cfg.vadSilenceMs,
        onStart: () => {
          setVoiceState("listening");
          setVadSpeechActive(false);
          setInterimText(
            zh
              ? `16kHz VAD 录音中 (${cfg.sttProvider})，说完静音 ${cfg.vadSilenceMs}ms 自动断句…`
              : `Recording 16kHz WAV (${cfg.sttProvider}) with ${cfg.vadSilenceMs}ms VAD cutoff…`
          );
        },
        onLevel: (rms, speechDetected) => {
          setVadLevel(rms);
          setVadSpeechActive(speechDetected);
        },
        onComplete: (wavBlob) => {
          setVadLevel(0);
          setVadSpeechActive(false);
          setVoiceState("thinking");
          setInterimText(zh ? `正在识别语音 (${cfg.sttProvider})…` : `Transcribing (${cfg.sttProvider})…`);
          void client
            .transcribeVoiceAudio(wavBlob, bindVoiceLang || cfg.whisperLanguage)
            .then((stt) => {
              setInterimText("");
              if (!stt.text.trim()) {
                setVoiceState("idle");
                onNotice(zh ? "未识别到有效语音内容" : "Empty STT transcript");
                return;
              }
              void submitConverse(stt.text.trim(), "voice");
            })
            .catch((err) => {
              setInterimText("");
              setVoiceState("idle");
              onNotice(err instanceof Error ? err.message : String(err));
            });
        },
        onEmpty: () => {
          setVadLevel(0);
          setVadSpeechActive(false);
          setInterimText("");
          setVoiceState("idle");
          onNotice(zh ? "未检测到有效人声，已自动停止录音" : "No speech detected; recording stopped");
        },
        onError: (msg) => {
          setVadLevel(0);
          setVadSpeechActive(false);
          setInterimText("");
          setVoiceState("idle");
          onNotice(msg);
        },
      });
      return;
    }

    const handle = listenerRef.current;
    if (!handle) return;
    if (handle.isListening) {
      handle.stop();
      setVoiceState("idle");
      return;
    }
    const ok = handle.start({
      lang: bindVoiceLang || (zh ? "zh-CN" : "en-US"),
      onStart: () => {
        setVoiceState("listening");
        setInterimText("");
      },
      onInterim: (partial) => setInterimText(partial),
      onFinal: (finalText) => {
        setInterimText("");
        void submitConverse(finalText, "voice");
      },
      onEnd: () => {
        setVoiceState((cur) => (cur === "listening" ? "idle" : cur));
      },
      onError: (_code, msg) => {
        setInterimText("");
        setVoiceState("idle");
        onNotice(msg);
      },
    });
    if (!ok) {
      setVoiceState("idle");
    }
  }, [client, bindVoiceLang, zh, submitConverse, onNotice]);

  startListeningRef.current = startListening;

  // Esc key immediately interrupts ongoing TTS/STT (barge-in)
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && voiceState !== "idle") {
        interruptVoice();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [voiceState, interruptVoice]);

  const sttReadyOverall =
    backendVoiceCfg && backendVoiceCfg.sttProvider !== "browser"
      ? Boolean(backendVoiceCaps?.activeSttReady && voiceCaps.micCaptureSupported)
      : voiceCaps.sttSupported;

  const ttsReadyOverall =
    backendVoiceCfg && backendVoiceCfg.ttsProvider !== "browser"
      ? Boolean(backendVoiceCaps?.activeTtsReady)
      : voiceCaps.ttsSupported;

  // React to 3-way voice wake signals (Global Win32 hotkey, PetStripView SSE, or Ctrl+Alt+V)
  useEffect(() => {
    if (!voiceWakeSignal || voiceWakeSignal.nonce === lastHandledWakeNonceRef.current) return;
    lastHandledWakeNonceRef.current = voiceWakeSignal.nonce;
    if (voiceWakeSignal.petId) {
      setSelectedPetId(voiceWakeSignal.petId);
      selectedPetRef.current = voiceWakeSignal.petId;
    }
    if (sttReadyOverall) {
      setTimeout(() => startListeningRef.current(), 80);
    } else {
      onNotice(
        zh
          ? "已响应语音唤醒热键；请在右侧「语音引擎」配置本地离线 Whisper 或 OpenAI 兼容 STT，或直接输入文字。"
          : "Voice wake triggered; configure local Whisper or OpenAI-compatible STT in Voice Engine tab."
      );
    }
  }, [voiceWakeSignal, sttReadyOverall, onNotice, zh]);

  // Combine stage pets and persisted bindings into a unified multi-pet roster
  const rosterIds = useMemo(() => {
    const set = new Set<string>(["pip"]);
    for (const b of bindings) set.add(b.petId);
    for (const p of stagePets) set.add(p.petId);
    return Array.from(set);
  }, [bindings, stagePets]);

  const handleSaveBinding = async (e: React.FormEvent, summonAfter = false) => {
    e.preventDefault();
    if (!client) return;
    setSavingBinding(true);
    try {
      await client.upsertPetBinding({
        petId: selectedPetId,
        displayName: bindName.trim() || undefined,
        personaPrompt: bindPersona,
        agentDefinitionId: bindDefId || null,
        runtimeClient: bindRuntime.trim() || selectedPetId,
        providerId: bindProviderId || null,
        model: bindModel.trim() || null,
        sessionId: bindSessionId || null,
        projectId: bindProjectId || null,
        voiceLang: bindVoiceLang || "zh-CN",
        voiceName: bindVoiceName || null,
        voiceRate: bindVoiceRate,
        autoSpeak,
        continuousVoice,
        summonToStage: summonAfter,
      });
      await loadBindings();
      await onRefresh();
      onNotice(
        zh
          ? `已保存「${bindName || selectedPetId}」的 Agent 与语音配置`
          : `Saved Agent & voice binding for ${bindName || selectedPetId}`
      );
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setSavingBinding(false);
    }
  };

  const handleSaveVoiceHotkey = async () => {
    const chord = voiceHotkeyDraft.trim();
    if (!isSafeHotkeyChord(chord)) {
      onNotice(
        zh
          ? "全局语音快捷键必须至少包含 2 个修饰键（如 Ctrl+Alt+V），避免劫持系统快捷键。"
          : "Global voice hotkey must include at least 2 modifiers (e.g. Ctrl+Alt+V)."
      );
      return;
    }
    const curHotkeys = settings?.hotkeys ?? {
      enabled: true,
      chord: "Ctrl+Alt+Shift",
      leader: "Alt+Shift+M",
      voiceWake: "Ctrl+Alt+V",
      onlyWhenPending: true,
    };
    await onUpdateSettings({
      hotkeys: {
        ...curHotkeys,
        voiceWake: chord,
      },
    });
    onNotice(zh ? `全局语音唤醒快捷键已更新为 ${chord}` : `Voice wake hotkey saved: ${chord}`);
  };

  const doPetInteract = async (
    petId: string,
    action: "pet" | "feed" | "play" | "sleep" | "wake" | "dismiss"
  ) => {
    if (!client) return;
    setPetBusy(true);
    try {
      const res = await client.interactPet({ petId, action, lang });
      if (res.message) onNotice(res.message);
      await onRefresh();
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setPetBusy(false);
    }
  };

  const curPetSettings = settings?.pet ?? DEFAULT_PET_SETTINGS;
  const effectiveSkin = curPetSettings.perPetSkin?.[selectedPetId] || curPetSettings.skin || "cyber";
  const activeAccessories = curPetSettings.accessories?.[selectedPetId] ?? [];
  const activePack = effectiveSkin.startsWith("pack:")
    ? petPacks.find((pk) => pk.manifest.id === effectiveSkin.slice(5))
    : undefined;

  const updatePetSkin = (sk: string, applyGlobal: boolean) => {
    const nextPerPet = { ...(curPetSettings.perPetSkin ?? {}) };
    if (applyGlobal) {
      delete nextPerPet[selectedPetId];
      void onUpdateSettings({
        pet: { ...curPetSettings, skin: sk, perPetSkin: nextPerPet },
      });
    } else {
      nextPerPet[selectedPetId] = sk;
      void onUpdateSettings({
        pet: { ...curPetSettings, perPetSkin: nextPerPet },
      });
    }
  };

  const toggleAccessory = (accId: string) => {
    const cur = curPetSettings.accessories?.[selectedPetId] ?? [];
    const next = cur.includes(accId) ? cur.filter((x) => x !== accId) : [...cur, accId];
    void onUpdateSettings({
      pet: {
        ...curPetSettings,
        accessories: {
          ...(curPetSettings.accessories ?? {}),
          [selectedPetId]: next,
        },
      },
    });
  };

  return (
    <div style={{ display: "grid", gap: 14 }}>
      {/* Top Voice Wake & Continuous Speech Strip */}
      <div className="voice-strip">
        <div style={{ display: "flex", alignItems: "center", gap: 10, flexWrap: "wrap", minWidth: 0 }}>
          <span className={`voice-pulse-dot state-${voiceState}`} aria-hidden="true" />
          <div>
            <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
              <strong style={{ fontSize: 13 }}>
                {zh ? "多桌宠运行中心 · 语音对话" : "Multi-Pet & Voice Runtime"}
              </strong>
              <span className={`md-pill ${voiceState === "idle" ? "" : "live"}`}>
                {voiceState === "listening"
                  ? zh
                    ? "正在聆听…"
                    : "Listening…"
                  : voiceState === "thinking"
                    ? zh
                      ? "处理中…"
                      : "Thinking…"
                    : voiceState === "speaking"
                      ? zh
                        ? "语音播报中…"
                        : "Speaking…"
                      : zh
                        ? "语音待命"
                        : "Voice Idle"}
              </span>
              <span className={`md-pill ${sttReadyOverall ? "ok" : "warn"} mono`}>
                STT: {backendVoiceCfg?.sttProvider || "browser"} ({sttReadyOverall ? "Ready" : "Setup"})
              </span>
              <span className={`md-pill ${ttsReadyOverall ? "ok" : "warn"} mono`}>
                TTS: {backendVoiceCfg?.ttsProvider || "browser"} ({ttsReadyOverall ? "Ready" : "Setup"})
              </span>
              {voiceState === "listening" && vadLevel > 0 && (
                <span className={`md-pill mono ${vadSpeechActive ? "live" : ""}`}>
                  VAD {(vadLevel * 100).toFixed(1)}
                </span>
              )}
            </div>
            <div className="muted" style={{ fontSize: 11, marginTop: 2 }}>
              {interimText
                ? `🎙 ${interimText}`
                : zh
                  ? `全局语音唤醒快捷键：${settings?.hotkeys?.voiceWake || "Ctrl+Alt+V"} · Esc 一键打断朗读与录音`
                  : `Global wake chord: ${settings?.hotkeys?.voiceWake || "Ctrl+Alt+V"} · Press Esc to barge-in/stop`}
            </div>
          </div>
        </div>

        <div style={{ display: "flex", gap: 6, flexWrap: "wrap", alignItems: "center" }}>
          <button
            type="button"
            className={`md-btn sm ${voiceState === "listening" ? "danger" : "primary"}`}
            disabled={!client}
            onClick={() => startListening()}
          >
            {voiceState === "listening"
              ? zh
                ? "■ 停止聆听"
                : "■ Stop Mic"
              : zh
                ? "🎙 开始语音对话"
                : "🎙 Talk Now"}
          </button>
          <button
            type="button"
            className={`md-btn sm ${continuousVoice ? "primary" : ""}`}
            onClick={() => setContinuousVoice((v) => !v)}
          >
            {zh
              ? `持续语音: ${continuousVoice ? "开" : "关"}`
              : `Continuous: ${continuousVoice ? "ON" : "OFF"}`}
          </button>
          <button
            type="button"
            className={`md-btn sm ${autoSpeak ? "ok" : ""}`}
            onClick={() => setAutoSpeak((v) => !v)}
          >
            {zh
              ? `自动朗读: ${autoSpeak ? "开" : "关"}`
              : `Auto TTS: ${autoSpeak ? "ON" : "OFF"}`}
          </button>
          {voiceState !== "idle" && (
            <button type="button" className="md-btn sm danger" onClick={interruptVoice}>
              {zh ? "打断 (Esc)" : "Interrupt (Esc)"}
            </button>
          )}
          <button
            type="button"
            className="md-btn sm"
            onClick={() => void toggleWindow("pet-strip")}
          >
            {t(lang, "openPetStrip")}
          </button>
        </div>
      </div>

      {/* Multi-Pet Formation Roster */}
      <div className="card">
        <div className="card-head">
          <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
            <h2 className="card-title">
              {zh ? "多桌宠编队（点击切换当前对话与绑定对象）" : "Multi-Pet Roster"}
            </h2>
            <span className="md-pill tabular-nums">
              {stagePets.length} / 6 {zh ? "在台" : "on stage"}
            </span>
          </div>
          <div style={{ display: "flex", gap: 6, flexWrap: "wrap", alignItems: "center" }}>
            <select
              className="md-select"
              style={{ width: 150 }}
              value={summonClient}
              onChange={(e) => setSummonClient(e.target.value)}
            >
              {[
                "claude",
                "codex",
                "gemini",
                "dsh",
                "hermes",
                "agy",
                "opencode",
                "qwen",
                "cursor",
              ].map((c) => (
                <option key={c} value={c}>
                  {fmtClientLabel(c)}
                </option>
              ))}
            </select>
            <button
              type="button"
              className="md-btn sm primary"
              disabled={!client || petBusy}
              onClick={async () => {
                if (!client) return;
                setPetBusy(true);
                try {
                  const res = await client.interactPet({
                    action: "summon",
                    client: summonClient,
                    lang,
                  });
                  if (res.message) onNotice(res.message);
                  setSelectedPetId(summonClient);
                  await onRefresh();
                } catch (err) {
                  onNotice(err instanceof Error ? err.message : String(err));
                } finally {
                  setPetBusy(false);
                }
              }}
            >
              {zh ? "+ 召唤上台" : "+ Summon"}
            </button>
            <button
              type="button"
              className={`md-btn sm ${petsState?.focusShield ? "warn" : ""}`}
              onClick={() => {
                if (!client) return;
                void client
                  .setFocusShield(!petsState?.focusShield)
                  .then(() => onRefresh())
                  .catch((err) => onNotice(err instanceof Error ? err.message : String(err)));
              }}
            >
              {zh ? "心流护盾" : "Focus Shield"}: {petsState?.focusShield ? "ON" : "OFF"}
            </button>
          </div>
        </div>

        <div className="pet-roster-grid">
          {rosterIds.map((pid) => {
            const actor = stagePets.find((p) => p.petId === pid);
            const b = bindings.find((item) => item.petId === pid);
            const label =
              b?.displayName ||
              (actor?.displayName && actor.displayName.trim() !== "羽伴"
                ? actor.displayName
                : pid === "pip"
                  ? "小鹊 · Pip"
                  : fmtClientLabel(actor?.client || pid));
            const skin = curPetSettings.perPetSkin?.[pid] || curPetSettings.skin || "cyber";
            const acc = curPetSettings.accessories?.[pid] ?? [];
            const selected = selectedPetId === pid;
            return (
              <div
                key={pid}
                className={`pet-roster-card${selected ? " active" : ""}`}
                onClick={() => setSelectedPetId(pid)}
                role="button"
                tabIndex={0}
                onKeyDown={(e) => {
                  if (e.key === "Enter" || e.key === " ") {
                    e.preventDefault();
                    setSelectedPetId(pid);
                  }
                }}
              >
                <div className="session-top">
                  <div style={{ display: "flex", alignItems: "center", gap: 8, minWidth: 0 }}>
                    <PetSvg
                      skin={skin}
                      mood={actor?.mood ?? "idle"}
                      size={40}
                      accentHex={actor?.accentHex}
                      companionTag={pid}
                      client={actor?.client || b?.runtimeClient || pid}
                      emote={actor?.emote}
                      accessories={acc}
                    />
                    <div style={{ minWidth: 0 }}>
                      <div style={{ fontWeight: 650, fontSize: 12.5 }}>{label}</div>
                      <div className="muted mono" style={{ fontSize: 10.5 }}>
                        {actor ? `⚡${actor.energy ?? 85}% · ♥${actor.affection ?? 0}` : zh ? "离线配置" : "Saved"}
                        {b?.sessionId ? ` · sess:${b.sessionId.slice(0, 10)}` : ""}
                      </div>
                    </div>
                  </div>
                  <span className={`md-pill ${actor ? "ok" : ""}`}>
                    {actor ? actor.mood : zh ? "未上台" : "Off-stage"}
                  </span>
                </div>

                {actor && (
                  <div
                    style={{ display: "flex", gap: 4, flexWrap: "wrap", marginTop: 6 }}
                    onClick={(e) => e.stopPropagation()}
                  >
                    <button
                      type="button"
                      className="md-btn sm"
                      disabled={petBusy}
                      onClick={() => void doPetInteract(pid, "pet")}
                    >
                      {zh ? "摸头" : "Pet"}
                    </button>
                    <button
                      type="button"
                      className="md-btn sm"
                      disabled={petBusy}
                      onClick={() => void doPetInteract(pid, "feed")}
                    >
                      {zh ? "投喂" : "Feed"}
                    </button>
                    {stagePets.length >= 2 && (
                      <button
                        type="button"
                        className="md-btn sm"
                        disabled={petBusy}
                        onClick={() => void doPetInteract(pid, "play")}
                      >
                        {zh ? "互动" : "Play"}
                      </button>
                    )}
                    <button
                      type="button"
                      className="md-btn sm"
                      disabled={petBusy}
                      onClick={() =>
                        void doPetInteract(pid, actor.sleepManual ? "wake" : "sleep")
                      }
                    >
                      {actor.sleepManual ? (zh ? "唤醒" : "Wake") : zh ? "小憩" : "Sleep"}
                    </button>
                    {pid !== "pip" && (
                      <button
                        type="button"
                        className="md-btn sm danger"
                        disabled={petBusy}
                        onClick={() => void doPetInteract(pid, "dismiss")}
                      >
                        {zh ? "遣回" : "Dismiss"}
                      </button>
                    )}
                  </div>
                )}
              </div>
            );
          })}
        </div>
      </div>

      {/* Main Two-Column Workspace: Left = Voice/Text Conversation | Right = Agent Binding & Wardrobe */}
      <div className="two-col">
        {/* Left: Conversation & Voice Stream */}
        <div className="card pet-chat-panel">
          <div className="card-head">
            <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
              <h2 className="card-title">
                {zh ? `与「${bindName || selectedPetId}」语音 / 文字对话` : `Talk with ${bindName || selectedPetId}`}
              </h2>
              {bindSessionId && (
                <span className="md-pill live mono">sess:{bindSessionId.slice(0, 12)}</span>
              )}
            </div>
            <div style={{ display: "flex", gap: 6 }}>
              <button
                type="button"
                className="md-btn sm"
                disabled={!client}
                onClick={() => void submitConverse(zh ? "汇报状态" : "status", "text")}
              >
                {zh ? "播报实时状态" : "Live Status"}
              </button>
              <button
                type="button"
                className="md-btn sm danger"
                disabled={!client || turns.length === 0}
                onClick={async () => {
                  if (!client) return;
                  await client.clearPetHistory(selectedPetId);
                  setTurns([]);
                }}
              >
                {zh ? "清空记录" : "Clear"}
              </button>
            </div>
          </div>

          <div className="pet-chat-scroll">
            {turns.length === 0 ? (
              <div className="empty-box">
                {zh
                  ? "按快捷键 Ctrl+Alt+V 或点击上方「开始语音对话」，也可在下方直接打字。使用 /task 指令或勾选派发开关可直接下达给绑定 Agent 会话。"
                  : "Press Ctrl+Alt+V or click Talk Now to speak, or type below. Prefix with /task or toggle Session Dispatch to route instructions to the bound Agent session."}
              </div>
            ) : (
              turns.map((turn) => (
                <div
                  key={turn.id}
                  className={`md-chat-turn ${
                    turn.role === "user"
                      ? "is-user"
                      : turn.role === "system"
                        ? "is-system"
                        : "is-assistant"
                  }`}
                >
                  <div className="md-chat-turn-head">
                    <span className="md-pill">
                      {turn.role === "user"
                        ? turn.source === "voice"
                          ? zh
                            ? "🎙 语音输入"
                            : "🎙 Voice"
                          : zh
                            ? "文字"
                            : "Text"
                        : bindName || selectedPetId}
                    </span>
                    {turn.model && <span className="mono muted">{turn.model}</span>}
                    {turn.dispatchedSessionId && (
                      <span className="md-pill ok mono">
                        → {turn.dispatchedSessionId.slice(0, 12)}
                      </span>
                    )}
                    <span className="muted" style={{ marginLeft: "auto" }}>
                      {fmtRelativeTime(turn.createdAt, lang)}
                    </span>
                    {turn.role === "assistant" && ttsReadyOverall && (
                      <button
                        type="button"
                        className="md-btn sm"
                        onClick={() =>
                          void speakReplyUnified(turn.content, selectedPetId, () =>
                            setVoiceState("idle")
                          )
                        }
                        title={zh ? "朗读本条" : "Speak"}
                      >
                        🔊
                      </button>
                    )}
                  </div>
                  <div className="md-chat-body">{turn.content}</div>
                </div>
              ))
            )}
            <div ref={chatEndRef} />
          </div>

          <div className="pet-chat-composer">
            <label className="chip-toggle" style={{ marginBottom: 6 }}>
              <input
                type="checkbox"
                checked={dispatchToSession}
                onChange={(e) => setDispatchToSession(e.target.checked)}
              />
              <span>
                {zh
                  ? "直接派发为 Agent 会话任务（需绑定右侧目标会话，或在句首加 /task ）"
                  : "Dispatch directly to bound Agent session (or prefix /task )"}
              </span>
            </label>
            <div className="reply-row">
              <input
                className="md-input"
                value={draftText}
                disabled={sending}
                onChange={(e) => setDraftText(e.target.value)}
                placeholder={
                  zh
                    ? "输入对话或 /task 指令，回车发送…"
                    : "Type a message or /task instruction and press Enter…"
                }
                onKeyDown={(e) => {
                  if (e.key === "Enter" && !e.shiftKey) {
                    e.preventDefault();
                    void submitConverse(draftText, "text");
                  }
                }}
              />
              <button
                type="button"
                className="md-btn sm primary"
                disabled={sending || !draftText.trim() || !client}
                onClick={() => void submitConverse(draftText, "text")}
              >
                {sending ? "…" : zh ? "发送" : "Send"}
              </button>
            </div>
          </div>
        </div>

        {/* Right: Agent & Voice Binding + Wardrobe / PetPack v1 */}
        <div className="card">
          <div className="card-head">
            <div className="tab-strip">
              <button
                type="button"
                className={`md-btn sm ${sideTab === "binding" ? "primary" : ""}`}
                onClick={() => setSideTab("binding")}
              >
                {zh ? "Agent 与语音绑定" : "Agent & Voice Binding"}
              </button>
              <button
                type="button"
                className={`md-btn sm ${sideTab === "engine" ? "primary" : ""}`}
                onClick={() => setSideTab("engine")}
              >
                {zh ? "离线 Whisper / TTS 引擎" : "Whisper & TTS Engine"}
              </button>
              <button
                type="button"
                className={`md-btn sm ${sideTab === "wardrobe" ? "primary" : ""}`}
                onClick={() => setSideTab("wardrobe")}
              >
                {zh ? `衣橱与 PetPack (${petPacks.length})` : `Wardrobe & Packs (${petPacks.length})`}
              </button>
            </div>
          </div>

          {sideTab === "binding" && (
            <form onSubmit={(e) => void handleSaveBinding(e, false)} style={{ display: "grid", gap: 10 }}>
              <div className="form-grid">
                <input
                  className="md-input"
                  value={bindName}
                  onChange={(e) => setBindName(e.target.value)}
                  placeholder={zh ? "桌宠角色显示名" : "Pet display name"}
                />
                <input
                  className="md-input mono"
                  value={bindRuntime}
                  onChange={(e) => setBindRuntime(e.target.value)}
                  placeholder={zh ? "对应运行时（claude/codex/pip）" : "Runtime client"}
                />
                <select
                  className="md-select"
                  value={bindDefId}
                  onChange={(e) => {
                    const id = e.target.value;
                    setBindDefId(id);
                    const found = agentDefinitions.find((d) => d.id === id);
                    if (found) {
                      setBindRuntime(found.runtimeId);
                      if (found.model) setBindModel(found.model);
                      if (found.systemNotes && !bindPersona) setBindPersona(found.systemNotes);
                    }
                  }}
                >
                  <option value="">{zh ? "绑定 Agent 模板（可选）" : "Bind Agent Definition (optional)"}</option>
                  {agentDefinitions.map((d) => (
                    <option key={d.id} value={d.id}>
                      {d.name} ({d.role} · {d.runtimeId})
                    </option>
                  ))}
                </select>
                <select
                  className="md-select"
                  value={bindSessionId}
                  onChange={(e) => setBindSessionId(e.target.value)}
                >
                  <option value="">{zh ? "绑定目标会话（用于语音派单）" : "Bind Target Session (optional)"}</option>
                  {sessions.slice(0, 40).map((s) => (
                    <option key={s.id} value={s.id}>
                      [{fmtClientLabel(s.client)}] {s.title || s.id} ({s.phase})
                    </option>
                  ))}
                </select>
                <select
                  className="md-select"
                  value={bindProviderId}
                  onChange={(e) => setBindProviderId(e.target.value)}
                >
                  <option value="">{zh ? "对话 LLM 供应商（默认首个）" : "LLM Provider (default)"}</option>
                  {llmProviders
                    .filter((p) => p.enabled)
                    .map((p) => (
                      <option key={p.id} value={p.id}>
                        {p.name} ({p.defaultModel})
                      </option>
                    ))}
                </select>
                <input
                  className="md-input mono"
                  value={bindModel}
                  onChange={(e) => setBindModel(e.target.value)}
                  placeholder={zh ? "模型覆盖（可选）" : "Model override (optional)"}
                />
                <select
                  className="md-select"
                  value={bindProjectId}
                  onChange={(e) => setBindProjectId(e.target.value)}
                >
                  <option value="">{zh ? "关联项目（可选）" : "Link Project (optional)"}</option>
                  {projects.map((p) => (
                    <option key={p.id} value={p.id}>
                      {p.name}
                    </option>
                  ))}
                </select>
                <select
                  className="md-select"
                  value={bindVoiceLang}
                  onChange={(e) => setBindVoiceLang(e.target.value)}
                >
                  <option value="zh-CN">中文 (zh-CN)</option>
                  <option value="en-US">English (en-US)</option>
                  <option value="ja-JP">日本語 (ja-JP)</option>
                </select>
                <select
                  className="md-select"
                  value={bindVoiceName}
                  onChange={(e) => setBindVoiceName(e.target.value)}
                >
                  <option value="">{zh ? "系统默认音色" : "System Default Voice"}</option>
                  {availableVoices.slice(0, 40).map((v) => (
                    <option key={`${v.name}-${v.lang}`} value={v.name}>
                      {v.name} ({v.lang})
                    </option>
                  ))}
                </select>
                <div className="field-row">
                  <span style={{ fontSize: 11.5 }}>
                    {zh ? `语速 ${bindVoiceRate.toFixed(1)}x` : `Rate ${bindVoiceRate.toFixed(1)}x`}
                  </span>
                  <input
                    type="range"
                    min="0.6"
                    max="1.8"
                    step="0.1"
                    value={bindVoiceRate}
                    onChange={(e) => setBindVoiceRate(Number(e.target.value))}
                  />
                </div>
              </div>

              <textarea
                className="md-input"
                rows={3}
                value={bindPersona}
                onChange={(e) => setBindPersona(e.target.value)}
                placeholder={
                  zh
                    ? "角色人设与口吻提示词（留空使用 MapleOS 默认助手人设）…"
                    : "Character persona prompt…"
                }
              />

              <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                <button
                  type="submit"
                  className="md-btn sm primary"
                  disabled={savingBinding || !client}
                >
                  {savingBinding ? "…" : zh ? "保存绑定配置" : "Save Binding"}
                </button>
                {selectedPetId !== "pip" && (
                  <button
                    type="button"
                    className="md-btn sm"
                    disabled={savingBinding || !client}
                    onClick={(e) => void handleSaveBinding(e, true)}
                  >
                    {zh ? "保存并召唤上台" : "Save & Summon"}
                  </button>
                )}
              </div>

              {/* Global Voice Wake Hotkey Configuration */}
              <div style={{ borderTop: "1px solid var(--line)", paddingTop: 10, display: "grid", gap: 6 }}>
                <div className="muted" style={{ fontSize: 11.5 }}>
                  {zh
                    ? "全局语音唤醒热键（需至少 2 个修饰键，系统级触发直接拉起语音聆听）"
                    : "Global voice wake hotkey (requires >= 2 modifiers)"}
                </div>
                <div className="reply-row">
                  <input
                    className="md-input mono"
                    value={voiceHotkeyDraft}
                    onChange={(e) => setVoiceHotkeyDraft(e.target.value)}
                    placeholder="Ctrl+Alt+V"
                  />
                  <button
                    type="button"
                    className="md-btn sm"
                    onClick={() => void handleSaveVoiceHotkey()}
                  >
                    {zh ? "保存热键" : "Save Hotkey"}
                  </button>
                </div>
              </div>
            </form>
          )}

          {sideTab === "engine" && (
            <form
              onSubmit={async (e) => {
                e.preventDefault();
                if (!client) return;
                setSavingVoiceEngine(true);
                try {
                  const res = await client.saveVoiceConfig({
                    sttProvider: engSttProvider,
                    whisperBinPath: engWhisperBin,
                    whisperModelPath: engWhisperModel,
                    whisperLanguage: engWhisperLang,
                    whisperUseGpu: engWhisperGpu,
                    sttBaseUrl: engSttBaseUrl,
                    sttModel: engSttModel,
                    sttApiKey: engSttApiKey || undefined,
                    ttsProvider: engTtsProvider,
                    ttsBaseUrl: engTtsBaseUrl,
                    ttsModel: engTtsModel,
                    ttsVoice: engTtsVoice,
                    ttsSpeed: engTtsSpeed,
                    ttsApiKey: engTtsApiKey || undefined,
                    piperBinPath: engPiperBin,
                    piperModelPath: engPiperModel,
                    vadSilenceMs: engVadSilenceMs,
                    vadThreshold: engVadThreshold,
                  });
                  setBackendVoiceCfg(res.config);
                  setBackendVoiceCaps(res.capabilities);
                  setEngSttApiKey("");
                  setEngTtsApiKey("");
                  onNotice(
                    zh
                      ? `语音引擎配置已加密保存 (STT=${res.config.sttProvider}, TTS=${res.config.ttsProvider})`
                      : `Voice engine saved (STT=${res.config.sttProvider}, TTS=${res.config.ttsProvider})`
                  );
                } catch (err) {
                  onNotice(err instanceof Error ? err.message : String(err));
                } finally {
                  setSavingVoiceEngine(false);
                }
              }}
              style={{ display: "grid", gap: 10 }}
            >
              <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                <span className={`md-pill ${backendVoiceCaps?.whisperReady ? "ok" : ""}`}>
                  whisper-cli: {backendVoiceCaps?.whisperReady ? "Ready" : "Missing bin/model"}
                </span>
                <span className={`md-pill ${backendVoiceCaps?.openaiSttReady ? "ok" : ""}`}>
                  HTTP STT: {backendVoiceCaps?.openaiSttReady ? "Configured" : "Unset"}
                </span>
                <span className={`md-pill ${backendVoiceCaps?.piperReady ? "ok" : ""}`}>
                  piper-cli: {backendVoiceCaps?.piperReady ? "Ready" : "Missing bin/model"}
                </span>
                <span className={`md-pill ${backendVoiceCaps?.openaiTtsReady ? "ok" : ""}`}>
                  HTTP TTS: {backendVoiceCaps?.openaiTtsReady ? "Configured" : "Unset"}
                </span>
              </div>

              {backendVoiceCaps && backendVoiceCaps.notes.length > 0 && (
                <div className="notice-line warn" style={{ fontSize: 11 }}>
                  {backendVoiceCaps.notes.join(" · ")}
                </div>
              )}

              <strong style={{ fontSize: 12 }}>
                {zh ? "1. STT 语音识别引擎（16kHz WAV + 本地 VAD 断句）" : "1. STT Engine (16kHz WAV + Local VAD)"}
              </strong>
              <div className="form-grid">
                <select
                  className="md-select"
                  value={engSttProvider}
                  onChange={(e) => setEngSttProvider(e.target.value as VoiceSttProvider)}
                >
                  <option value="whisper-cli">{zh ? "本地离线 Whisper (whisper-cli / RTX CUDA)" : "Local Offline Whisper (whisper-cli)"}</option>
                  <option value="openai-compatible">{zh ? "OpenAI 兼容 STT (/v1/audio/transcriptions)" : "OpenAI-Compatible STT"}</option>
                  <option value="browser">{zh ? "浏览器原生 SpeechRecognition (兜底)" : "Browser SpeechRecognition (Fallback)"}</option>
                </select>
                <input
                  className="md-input mono"
                  value={engWhisperLang}
                  onChange={(e) => setEngWhisperLang(e.target.value)}
                  placeholder="Language: zh / en / auto"
                />
              </div>

              {engSttProvider === "whisper-cli" && (
                <div style={{ display: "grid", gap: 6 }}>
                  <input
                    className="md-input mono"
                    value={engWhisperBin}
                    onChange={(e) => setEngWhisperBin(e.target.value)}
                    placeholder={zh ? "whisper-cli.exe 绝对路径（留空自动探测 PATH）" : "whisper-cli path (blank = PATH)"}
                  />
                  <input
                    className="md-input mono"
                    value={engWhisperModel}
                    onChange={(e) => setEngWhisperModel(e.target.value)}
                    placeholder={zh ? "GGML 模型文件路径，如 E:\\models\\ggml-small.bin" : "GGML model file path (.bin)"}
                  />
                  <label className="chip-toggle">
                    <input
                      type="checkbox"
                      checked={engWhisperGpu}
                      onChange={(e) => setEngWhisperGpu(e.target.checked)}
                    />
                    <span>{zh ? "启用 GPU 加速（如 RTX 4060 CUDA；取消则附带 --no-gpu）" : "Enable GPU acceleration"}</span>
                  </label>
                </div>
              )}

              {engSttProvider === "openai-compatible" && (
                <div className="form-grid">
                  <input
                    className="md-input mono"
                    value={engSttBaseUrl}
                    onChange={(e) => setEngSttBaseUrl(e.target.value)}
                    placeholder="http://127.0.0.1:8080/v1 (faster-whisper / OpenAI)"
                  />
                  <input
                    className="md-input mono"
                    value={engSttModel}
                    onChange={(e) => setEngSttModel(e.target.value)}
                    placeholder="whisper-1"
                  />
                  <input
                    className="md-input"
                    type="password"
                    value={engSttApiKey}
                    onChange={(e) => setEngSttApiKey(e.target.value)}
                    placeholder={
                      backendVoiceCfg?.sttApiKeyConfigured
                        ? zh ? "STT API Key (已加密保存，留空保持不变)" : "STT API Key (saved)"
                        : zh ? "STT API Key（本地服务可留空）" : "STT API Key (optional)"
                    }
                  />
                </div>
              )}

              <div className="form-grid">
                <div className="field-row">
                  <span style={{ fontSize: 11 }}>
                    {zh ? `VAD 静音断句 ${engVadSilenceMs}ms` : `VAD Silence ${engVadSilenceMs}ms`}
                  </span>
                  <input
                    type="range"
                    min="400"
                    max="2500"
                    step="50"
                    value={engVadSilenceMs}
                    onChange={(e) => setEngVadSilenceMs(Number(e.target.value))}
                  />
                </div>
                <div className="field-row">
                  <span style={{ fontSize: 11 }}>
                    {zh ? `VAD 灵敏度 ${(engVadThreshold * 100).toFixed(1)}` : `VAD Threshold ${(engVadThreshold * 100).toFixed(1)}`}
                  </span>
                  <input
                    type="range"
                    min="0.005"
                    max="0.08"
                    step="0.002"
                    value={engVadThreshold}
                    onChange={(e) => setEngVadThreshold(Number(e.target.value))}
                  />
                </div>
              </div>

              <strong style={{ fontSize: 12, marginTop: 4 }}>
                {zh ? "2. TTS 语音合成引擎（本地离线 / OpenAI 兼容）" : "2. TTS Synthesis Engine"}
              </strong>
              <div className="form-grid">
                <select
                  className="md-select"
                  value={engTtsProvider}
                  onChange={(e) => setEngTtsProvider(e.target.value as VoiceTtsProvider)}
                >
                  <option value="openai-compatible">{zh ? "OpenAI 兼容 TTS (Kokoro / Fish-Speech / 云端)" : "OpenAI-Compatible TTS"}</option>
                  <option value="piper-cli">{zh ? "本地离线 Piper TTS (piper + ONNX)" : "Local Offline Piper TTS"}</option>
                  <option value="browser">{zh ? "浏览器原生 speechSynthesis (兜底)" : "Browser speechSynthesis (Fallback)"}</option>
                </select>
                <input
                  className="md-input mono"
                  value={engTtsVoice}
                  onChange={(e) => setEngTtsVoice(e.target.value)}
                  placeholder="Voice ID (alloy / af_bella / zh_CN...)"
                />
              </div>

              {engTtsProvider === "openai-compatible" && (
                <div className="form-grid">
                  <input
                    className="md-input mono"
                    value={engTtsBaseUrl}
                    onChange={(e) => setEngTtsBaseUrl(e.target.value)}
                    placeholder="http://127.0.0.1:8880/v1 (Kokoro / Edge-TTS Proxy)"
                  />
                  <input
                    className="md-input mono"
                    value={engTtsModel}
                    onChange={(e) => setEngTtsModel(e.target.value)}
                    placeholder="tts-1 / kokoro"
                  />
                  <input
                    className="md-input"
                    type="password"
                    value={engTtsApiKey}
                    onChange={(e) => setEngTtsApiKey(e.target.value)}
                    placeholder={
                      backendVoiceCfg?.ttsApiKeyConfigured
                        ? zh ? "TTS API Key (已加密保存，留空保持不变)" : "TTS API Key (saved)"
                        : zh ? "TTS API Key（本地服务可留空）" : "TTS API Key (optional)"
                    }
                  />
                </div>
              )}

              {engTtsProvider === "piper-cli" && (
                <div style={{ display: "grid", gap: 6 }}>
                  <input
                    className="md-input mono"
                    value={engPiperBin}
                    onChange={(e) => setEngPiperBin(e.target.value)}
                    placeholder={zh ? "piper.exe 绝对路径（留空自动探测 PATH）" : "piper binary path"}
                  />
                  <input
                    className="md-input mono"
                    value={engPiperModel}
                    onChange={(e) => setEngPiperModel(e.target.value)}
                    placeholder={zh ? "ONNX 语音模型路径，如 E:\\models\\zh_CN-huayan-medium.onnx" : "Piper .onnx model path"}
                  />
                </div>
              )}

              <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                <button
                  type="submit"
                  className="md-btn sm primary"
                  disabled={savingVoiceEngine || !client}
                >
                  {savingVoiceEngine ? "…" : zh ? "保存并探测语音引擎" : "Save & Probe Engines"}
                </button>
                <button
                  type="button"
                  className="md-btn sm"
                  disabled={!client}
                  onClick={() =>
                    void speakReplyUnified(
                      zh ? "你好，这里是 MapleOS 离线语音引擎测试。" : "Hello from MapleOS voice engine.",
                      selectedPetId,
                      () => setVoiceState("idle")
                    )
                  }
                >
                  {zh ? "🔊 试听 TTS 朗读" : "🔊 Test TTS"}
                </button>
              </div>
            </form>
          )}

          {sideTab === "wardrobe" && (
            <div style={{ display: "grid", gap: 12 }}>
              <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                {(["cyber", "ink", "spirit", "pixel"] as const).map((sk) => (
                  <button
                    key={sk}
                    type="button"
                    className={`md-btn sm ${effectiveSkin === sk ? "primary" : ""}`}
                    onClick={() => updatePetSkin(sk, selectedPetId === "pip")}
                  >
                    {sk.toUpperCase()}
                  </button>
                ))}
              </div>

              <div style={{ display: "grid", placeItems: "center", padding: 12 }}>
                {activePack ? (
                  <PetPackPlayer
                    client={client}
                    pack={activePack}
                    mood={activeStagePet?.mood ?? "idle"}
                    playing={!petsState?.focusShield}
                    sizeOverride={124}
                  />
                ) : (
                  <PetSvg
                    skin={effectiveSkin}
                    mood={activeStagePet?.mood ?? "idle"}
                    size={124}
                    accentHex={activeStagePet?.accentHex}
                    companionTag={selectedPetId}
                    client={activeStagePet?.client ?? bindRuntime}
                    emote={activeStagePet?.emote}
                    accessories={activeAccessories}
                  />
                )}
              </div>

              <div>
                <div className="muted" style={{ fontSize: 11.5, marginBottom: 6 }}>
                  {zh ? "混搭配饰（点击穿脱并持久化）" : "Mix-and-Match Accessories"}
                </div>
                <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                  {WARDROBE_ACCESSORY_OPTIONS.map((opt) => {
                    const on = activeAccessories.includes(opt.id);
                    return (
                      <button
                        key={opt.id}
                        type="button"
                        className={`md-btn sm ${on ? "primary" : ""}`}
                        onClick={() => toggleAccessory(opt.id)}
                      >
                        {zh ? opt.zh : opt.en}
                      </button>
                    );
                  })}
                </div>
              </div>

              <div style={{ borderTop: "1px solid var(--line)", paddingTop: 10, display: "grid", gap: 8 }}>
                <strong style={{ fontSize: 12 }}>PetPack v1 ({petPacks.length})</strong>
                <div className="reply-row">
                  <input
                    className="md-input"
                    placeholder={zh ? "本地 PetPack v1 目录路径…" : "Local PetPack v1 folder path…"}
                    value={packDirInput}
                    onChange={(e) => setPackDirInput(e.target.value)}
                  />
                  <button
                    type="button"
                    className="md-btn sm primary"
                    onClick={async () => {
                      if (!client || !packDirInput.trim()) return;
                      try {
                        await client.importPetPack(packDirInput.trim());
                        setPackDirInput("");
                        await onRefresh();
                      } catch (err) {
                        onNotice(err instanceof Error ? err.message : String(err));
                      }
                    }}
                  >
                    {zh ? "导入包" : "Import Pack"}
                  </button>
                </div>
                <div className="quota-grid">
                  {petPacks.map((pk) => {
                    const skinVal = `pack:${pk.manifest.id}`;
                    const active = effectiveSkin === skinVal;
                    return (
                      <div key={pk.manifest.id} className="switch-row">
                        <div>
                          <div style={{ fontWeight: 600 }}>
                            {lang === "zh" ? pk.manifest.name.zh : pk.manifest.name.en}
                          </div>
                          <div className="muted mono" style={{ fontSize: 10.5 }}>
                            {pk.manifest.id} · {pk.manifest.renderer}
                          </div>
                        </div>
                        <div style={{ display: "flex", gap: 6 }}>
                          <button
                            type="button"
                            className={`md-btn sm ${active ? "primary" : ""}`}
                            onClick={() => updatePetSkin(skinVal, selectedPetId === "pip")}
                          >
                            {active ? "Active" : "Use"}
                          </button>
                          <button
                            type="button"
                            className="md-btn sm danger"
                            onClick={async () => {
                              if (!client) return;
                              try {
                                await client.deletePetPack(pk.manifest.id);
                                await onRefresh();
                              } catch (err) {
                                onNotice(err instanceof Error ? err.message : String(err));
                              }
                            }}
                          >
                            Del
                          </button>
                        </div>
                      </div>
                    );
                  })}
                </div>
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
