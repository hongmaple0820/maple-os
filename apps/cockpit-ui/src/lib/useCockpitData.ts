import { useCallback, useEffect, useRef, useState } from "react";
import type {
  AgentDefinitionRecord,
  AgentInstanceRecord,
  BotChatMessageRecord,
  BotGroupRecord,
  BotProfile,
  ChatTurnRecord,
  DecisionAction,
  HudSettings,
  LlmProviderRecord,
  ProjectRecord,
  RunSnapshot,
} from "../contracts/types";
import type {
  GatewayStatusPayload,
  HudSnapshotPayload,
  InstalledPetPack,
  InstalledRuntimeInfo,
  IntelBriefingPayload,
  IntelDealsPayload,
  IntelResetsPayload,
  KernelAttentionEntry,
  MeshStatusPayload,
  ModelCatalogGroup,
  PluginHealth,
  VoiceWakeEvent,
  WearableFramePayload,
} from "./apiTypes";
import { DeckClient } from "./client";
import { getAutostart, resolveDaemonConnection } from "./tauriBridge";

export interface SessionStreamEvent {
  sessionId: string;
  turnId: string;
  event: "delta" | "done" | "error" | string;
  delta?: string;
  reasoningDelta?: string;
  turn?: ChatTurnRecord;
  error?: string;
}

export interface BotStreamEvent {
  roomKind: "dm" | "group" | string;
  roomId: string;
  threadId?: string | null;
  dispatchId?: string | null;
  messageId?: string;
  botId?: string;
  botName?: string;
  roundNo?: number;
  event: "delta" | "done" | "error" | "discussion-complete" | "circuit-breaker" | string;
  reason?: string;
  delta?: string;
  reasoningDelta?: string;
  turn?: BotChatMessageRecord;
  error?: string;
}

export function useCockpitData(period: "24h" | "7d" | "30d") {
  const [client, setClient] = useState<DeckClient | null>(null);
  const [connected, setConnected] = useState(false);
  const [snapshot, setSnapshot] = useState<HudSnapshotPayload | null>(null);
  const [projects, setProjects] = useState<ProjectRecord[]>([]);
  const [agentDefinitions, setAgentDefinitions] = useState<AgentDefinitionRecord[]>([]);
  const [agentInstances, setAgentInstances] = useState<AgentInstanceRecord[]>([]);
  const [collabRuns, setCollabRuns] = useState<RunSnapshot[]>([]);
  const [bots, setBots] = useState<BotProfile[]>([]);
  const [botGroups, setBotGroups] = useState<BotGroupRecord[]>([]);
  const [plugins, setPlugins] = useState<PluginHealth[]>([]);
  const [petPacks, setPetPacks] = useState<InstalledPetPack[]>([]);
  const [intelResets, setIntelResets] = useState<IntelResetsPayload | null>(null);
  const [intelBriefing, setIntelBriefing] = useState<IntelBriefingPayload | null>(null);
  const [intelDeals, setIntelDeals] = useState<IntelDealsPayload | null>(null);
  const [meshStatus, setMeshStatus] = useState<MeshStatusPayload | null>(null);
  const [wearableFrame, setWearableFrame] = useState<WearableFramePayload | null>(null);
  const [gatewayStatus, setGatewayStatus] = useState<GatewayStatusPayload | null>(null);
  const [llmProviders, setLlmProviders] = useState<LlmProviderRecord[]>([]);
  const [modelCatalog, setModelCatalog] = useState<ModelCatalogGroup[]>([]);
  const [installedRuntimes, setInstalledRuntimes] = useState<InstalledRuntimeInfo[]>([]);
  const [attentionEntries, setAttentionEntries] = useState<KernelAttentionEntry[]>([]);
  const [attentionPendingCount, setAttentionPendingCount] = useState<number>(0);
  const [autostartOn, setAutostartOn] = useState(false);
  const [statusBanner, setStatusBanner] = useState<string | null>(null);
  const [settingsOverride, setSettingsOverride] = useState<Partial<HudSettings> | null>(null);

  const streamListenersRef = useRef(new Set<(ev: SessionStreamEvent) => void>());
  const botStreamListenersRef = useRef(new Set<(ev: BotStreamEvent) => void>());
  const voiceWakeListenersRef = useRef(new Set<(ev: VoiceWakeEvent) => void>());
  const wasDisconnectedRef = useRef(false);
  const hasBootedRef = useRef(false);
  const periodRef = useRef(period);
  periodRef.current = period;
  const settingsSeqRef = useRef(0);
  const settingsOverrideRef = useRef<Partial<HudSettings> | null>(null);

  const applySnapshot = useCallback((snap: HudSnapshotPayload, reqSeq: number) => {
    if (settingsSeqRef.current === reqSeq) {
      settingsOverrideRef.current = null;
      setSettingsOverride(null);
      setSnapshot(snap);
    } else {
      const ov = settingsOverrideRef.current;
      setSnapshot(ov ? { ...snap, settings: { ...snap.settings, ...ov } } : snap);
    }
  }, []);

  const subscribeSessionStream = useCallback((listener: (ev: SessionStreamEvent) => void) => {
    streamListenersRef.current.add(listener);
    return () => {
      streamListenersRef.current.delete(listener);
    };
  }, []);

  const subscribeBotStream = useCallback((listener: (ev: BotStreamEvent) => void) => {
    botStreamListenersRef.current.add(listener);
    return () => {
      botStreamListenersRef.current.delete(listener);
    };
  }, []);

  const subscribeVoiceWake = useCallback((listener: (ev: VoiceWakeEvent) => void) => {
    voiceWakeListenersRef.current.add(listener);
    return () => {
      voiceWakeListenersRef.current.delete(listener);
    };
  }, []);

  const refreshLlmAndModels = useCallback(async (activeClient: DeckClient) => {
    const [provRes, catRes, rtRes] = await Promise.all([
      activeClient.listLlmProviders().catch(() => ({ at: 0, providers: [] })),
      activeClient.getModelsCatalog().catch(() => ({ at: 0, groups: [] })),
      activeClient.listAgentRuntimes().catch(() => ({ at: 0, runtimes: [] })),
    ]);
    setLlmProviders(provRes.providers);
    setModelCatalog(catRes.groups);
    setInstalledRuntimes(rtRes.runtimes);
  }, []);

  const refreshRuntimes = useCallback(async (activeClient: DeckClient) => {
    const rtRes = await activeClient.listAgentRuntimes().catch(() => ({ at: 0, runtimes: [] }));
    setInstalledRuntimes(rtRes.runtimes);
  }, []);

  const refreshAttention = useCallback(async (activeClient: DeckClient) => {
    const res = await activeClient.listKernelAttention().catch(() => null);
    if (res) {
      setAttentionEntries(res.entries);
      setAttentionPendingCount(res.pendingCount);
    }
  }, []);

  const refreshAll = useCallback(
    async (activeClient: DeckClient, curPeriod = period) => {
      try {
        void Promise.allSettled([
          activeClient.getIntelResets(false),
          activeClient.getIntelBriefing(false),
          activeClient.getIntelDeals(false),
        ]).then(([resetsOut, briefOut, dealsOut]) => {
          if (resetsOut.status === "fulfilled") setIntelResets(resetsOut.value);
          if (briefOut.status === "fulfilled") setIntelBriefing(briefOut.value);
          if (dealsOut.status === "fulfilled") setIntelDeals(dealsOut.value);
        });

        const reqSeq = settingsSeqRef.current;
        const snapPromise = activeClient.getSnapshot(curPeriod).then((snap) => {
          applySnapshot(snap, reqSeq);
          setConnected(true);
          return snap;
        });

        const [
          ,
          plugRes,
          packRes,
          meshRes,
          wearRes,
          projRes,
          defRes,
          instRes,
          collabRes,
          botsRes,
          botGroupsRes,
          provRes,
          catRes,
          rtRes,
          gwRes,
          attRes,
        ] = await Promise.all([
          snapPromise,
          activeClient.listPlugins(),
          activeClient.listPetPacks(),
          activeClient.getMeshStatus(),
          activeClient.getWearableFrame(),
          activeClient.listProjects().catch(() => ({ at: 0, projects: [] })),
          activeClient.listAgentDefinitions().catch(() => ({ at: 0, definitions: [] })),
          activeClient.listAgentInstances().catch(() => ({ at: 0, instances: [] })),
          activeClient.listCollabRuns().catch(() => ({ at: 0, runs: [] })),
          activeClient.listBots().catch(() => ({ at: 0, bots: [] })),
          activeClient.listBotGroups().catch(() => ({ at: 0, groups: [] })),
          activeClient.listLlmProviders().catch(() => ({ at: 0, providers: [] })),
          activeClient.getModelsCatalog().catch(() => ({ at: 0, groups: [] })),
          activeClient.listAgentRuntimes().catch(() => ({ at: 0, runtimes: [] })),
          activeClient.getGatewayStatus().catch(() => null),
          activeClient.listKernelAttention().catch(() => null),
        ]);
        setPlugins(plugRes.plugins);
        setPetPacks(packRes.packs);
        setMeshStatus(meshRes);
        setWearableFrame(wearRes);
        setProjects(projRes.projects);
        setAgentDefinitions(defRes.definitions);
        setAgentInstances(instRes.instances);
        setCollabRuns(collabRes.runs);
        setBots(botsRes.bots);
        setBotGroups(botGroupsRes.groups);
        setLlmProviders(provRes.providers);
        setModelCatalog(catRes.groups);
        setInstalledRuntimes(rtRes.runtimes);
        if (gwRes) setGatewayStatus(gwRes);
        if (attRes) {
          setAttentionEntries(attRes.entries);
          setAttentionPendingCount(attRes.pendingCount);
        }
        setConnected(true);
      } catch (err) {
        setConnected(false);
        setStatusBanner(err instanceof Error ? err.message : String(err));
      }
    },
    [period, applySnapshot]
  );

  useEffect(() => {
    const onMsg = (ev: MessageEvent) => {
      if (typeof ev.data === "object" && ev.data && ev.data.source) {
        const serialized = JSON.stringify(ev.data);
        if (serialized.length <= 65536) {
          setStatusBanner(`Plugin Slot [${ev.data.source}]: ${ev.data.action ?? "event"}`);
        }
      }
    };
    window.addEventListener("message", onMsg);
    return () => window.removeEventListener("message", onMsg);
  }, []);

  useEffect(() => {
    let stopSse: (() => void) | null = null;
    let alive = true;
    const timers = new Map<string, ReturnType<typeof setTimeout>>();

    const scheduleDomain = (key: string, delayMs: number, task: () => Promise<void>) => {
      const existing = timers.get(key);
      if (existing) clearTimeout(existing);
      timers.set(
        key,
        setTimeout(() => {
          timers.delete(key);
          if (alive) {
            void task();
          }
        }, delayMs)
      );
    };

    const boot = async () => {
      const conn = await resolveDaemonConnection();
      if (!alive || !conn) return;
      const dc = new DeckClient(conn.baseUrl, conn.token);
      setClient(dc);
      await refreshAll(dc, period);
      hasBootedRef.current = true;
      const auto = await getAutostart();
      if (alive) setAutostartOn(auto);

      stopSse = dc.connectEvents({
        onStatusChange: (ok) => {
          if (!alive) return;
          setConnected(ok);
          if (!ok) {
            wasDisconnectedRef.current = true;
          } else if (wasDisconnectedRef.current && hasBootedRef.current) {
            wasDisconnectedRef.current = false;
            void refreshAll(dc, periodRef.current);
          }
        },
        onEvent: (evt, data) => {
          if (!alive) return;
          if (evt === "session-stream" && data && typeof data === "object") {
            const payload = data as SessionStreamEvent;
            for (const fn of streamListenersRef.current) {
              try {
                fn(payload);
              } catch {
                // listener error should not break SSE loop
              }
            }
            return;
          }
          if (evt === "bot-stream" && data && typeof data === "object") {
            const payload = data as BotStreamEvent;
            for (const fn of botStreamListenersRef.current) {
              try {
                fn(payload);
              } catch {
                // listener error should not break SSE loop
              }
            }
            return;
          }
          if (evt === "voice-wake" && data && typeof data === "object") {
            const payload = data as VoiceWakeEvent;
            for (const fn of voiceWakeListenersRef.current) {
              try {
                fn(payload);
              } catch {
                // listener error should not break SSE loop
              }
            }
            return;
          }

          if (evt === "attention") {
            scheduleDomain("attention", 160, async () => {
              const res = await dc.listKernelAttention().catch(() => null);
              if (alive && res) {
                setAttentionEntries(res.entries);
                setAttentionPendingCount(res.pendingCount);
              }
            });
          } else if (["settings", "asks", "channel", "sessions", "usage", "pets"].includes(evt)) {
            scheduleDomain("core", 240, async () => {
              const reqSeq = settingsSeqRef.current;
              const [snap, attRes] = await Promise.all([
                dc.getSnapshot(periodRef.current),
                evt === "asks" ? dc.listKernelAttention().catch(() => null) : Promise.resolve(null),
              ]);
              if (!alive) return;
              applySnapshot(snap, reqSeq);
              if (attRes) {
                setAttentionEntries(attRes.entries);
                setAttentionPendingCount(attRes.pendingCount);
              }
            });
          } else if (evt === "agents") {
            scheduleDomain("agents", 240, async () => {
              const [defRes, instRes] = await Promise.all([
                dc.listAgentDefinitions().catch(() => ({ at: 0, definitions: [] })),
                dc.listAgentInstances().catch(() => ({ at: 0, instances: [] })),
              ]);
              if (alive) {
                setAgentDefinitions(defRes.definitions);
                setAgentInstances(instRes.instances);
              }
            });
          } else if (evt === "collab") {
            scheduleDomain("collab", 240, async () => {
              const collabRes = await dc.listCollabRuns().catch(() => ({ at: 0, runs: [] }));
              if (alive) setCollabRuns(collabRes.runs);
            });
          } else if (evt === "llm") {
            scheduleDomain("llm", 240, async () => {
              await refreshLlmAndModels(dc);
            });
          } else if (evt === "projects") {
            scheduleDomain("projects", 240, async () => {
              const projRes = await dc.listProjects().catch(() => ({ at: 0, projects: [] }));
              if (alive) setProjects(projRes.projects);
            });
          } else if (evt === "bots" || evt === "automations" || evt === "bot-room") {
            scheduleDomain("bots", 240, async () => {
              const [botsRes, groupsRes] = await Promise.all([
                dc.listBots().catch(() => ({ at: 0, bots: [] })),
                dc.listBotGroups().catch(() => ({ at: 0, groups: [] })),
              ]);
              if (alive) {
                setBots(botsRes.bots);
                setBotGroups(groupsRes.groups);
              }
            });
          } else if (["plugins", "skills", "mcp", "capabilities"].includes(evt)) {
            scheduleDomain("caps", 240, async () => {
              const [plugRes, packRes] = await Promise.all([
                dc.listPlugins().catch(() => ({ at: 0, plugins: [] })),
                dc.listPetPacks().catch(() => ({ at: 0, packs: [] })),
              ]);
              if (alive) {
                setPlugins(plugRes.plugins);
                setPetPacks(packRes.packs);
              }
            });
          } else if (evt === "gateway") {
            scheduleDomain("gateway", 200, async () => {
              const reqSeq = settingsSeqRef.current;
              const [gwRes, snap] = await Promise.all([
                dc.getGatewayStatus().catch(() => null),
                dc.getSnapshot(periodRef.current).catch(() => null),
              ]);
              if (!alive) return;
              if (gwRes) setGatewayStatus(gwRes);
              if (snap) applySnapshot(snap, reqSeq);
            });
          } else if (evt === "mesh" || evt === "im") {
            scheduleDomain("mesh", 240, async () => {
              const [meshRes, wearRes] = await Promise.all([
                dc.getMeshStatus(),
                dc.getWearableFrame(),
              ]);
              if (alive) {
                setMeshStatus(meshRes);
                setWearableFrame(wearRes);
              }
            });
          } else if (evt === "intel") {
            scheduleDomain("intel", 400, async () => {
              const [resetsOut, briefOut, dealsOut] = await Promise.allSettled([
                dc.getIntelResets(false),
                dc.getIntelBriefing(false),
                dc.getIntelDeals(false),
              ]);
              if (!alive) return;
              if (resetsOut.status === "fulfilled") setIntelResets(resetsOut.value);
              if (briefOut.status === "fulfilled") setIntelBriefing(briefOut.value);
              if (dealsOut.status === "fulfilled") setIntelDeals(dealsOut.value);
            });
          }
        },
      });
    };
    void boot();
    return () => {
      alive = false;
      for (const timer of timers.values()) clearTimeout(timer);
      timers.clear();
      stopSse?.();
    };
  }, [period, refreshAll, refreshLlmAndModels, applySnapshot]);

  const updateSettings = async (patch: Partial<HudSettings>) => {
    const mySeq = ++settingsSeqRef.current;
    const mergedOverride = { ...(settingsOverrideRef.current ?? {}), ...patch };
    settingsOverrideRef.current = mergedOverride;
    setSettingsOverride(mergedOverride);
    setSnapshot((prev) =>
      prev ? { ...prev, settings: { ...prev.settings, ...patch } } : prev
    );
    if (!client) return;
    try {
      const saved = await client.updateSettings(patch);
      if (settingsSeqRef.current === mySeq) {
        settingsOverrideRef.current = saved;
        setSettingsOverride(saved);
        setSnapshot((prev) => (prev ? { ...prev, settings: saved } : prev));
      }
    } catch (err) {
      setStatusBanner(err instanceof Error ? err.message : String(err));
    }
  };

  const handleDecideAsk = async (
    askId: string,
    fenceToken: number,
    action: DecisionAction,
    answerText?: string
  ) => {
    if (!client) return;
    try {
      await client.decideAsk({ askId, fenceToken, action, channel: "desktop", answerText });
      await refreshAll(client);
    } catch (err) {
      setStatusBanner(err instanceof Error ? err.message : String(err));
    }
  };

  const handleAckAttention = async (id: string, expectedRevision?: number) => {
    if (!client) return;
    try {
      await client.ackKernelAttention(id, expectedRevision);
      await refreshAttention(client);
    } catch (err) {
      setStatusBanner(err instanceof Error ? err.message : String(err));
    }
  };

  const handleResolveAttention = async (
    id: string,
    resolution?: unknown,
    expectedRevision?: number
  ) => {
    if (!client) return;
    try {
      await client.resolveKernelAttention(id, { resolution, expectedRevision });
      await Promise.all([
        refreshAttention(client),
        client.getSnapshot(periodRef.current).then((snap) => {
          applySnapshot(snap, settingsSeqRef.current);
        }).catch(() => {}),
      ]);
    } catch (err) {
      setStatusBanner(err instanceof Error ? err.message : String(err));
    }
  };

  const handleDismissAttention = async (id: string, expectedRevision?: number) => {
    if (!client) return;
    try {
      await client.dismissKernelAttention(id, expectedRevision);
      await refreshAttention(client);
    } catch (err) {
      setStatusBanner(err instanceof Error ? err.message : String(err));
    }
  };

  return {
    client,
    connected,
    snapshot,
    settingsOverride,
    projects,
    agentDefinitions,
    agentInstances,
    collabRuns,
    bots,
    botGroups,
    plugins,
    petPacks,
    intelResets,
    intelBriefing,
    intelDeals,
    meshStatus,
    wearableFrame,
    gatewayStatus,
    llmProviders,
    modelCatalog,
    installedRuntimes,
    attentionEntries,
    attentionPendingCount,
    autostartOn,
    setAutostartOn,
    statusBanner,
    setStatusBanner,
    refreshAll,
    refreshAttention,
    refreshLlmAndModels,
    refreshRuntimes,
    subscribeSessionStream,
    subscribeBotStream,
    subscribeVoiceWake,
    updateSettings,
    handleDecideAsk,
    handleAckAttention,
    handleResolveAttention,
    handleDismissAttention,
  };
}
