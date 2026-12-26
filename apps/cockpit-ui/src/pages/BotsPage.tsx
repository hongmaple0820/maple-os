import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ImBotPanel } from "../components/ImBotPanel";
import { BotAutomationsPanel } from "../components/bots/BotAutomationsPanel";
import { BotComposer } from "../components/bots/BotComposer";
import { BotDispatchLedgerView } from "../components/bots/BotDispatchLedgerView";
import { BotDrawerForms, type ActiveBotDrawer } from "../components/bots/BotDrawerForms";
import { platformLabel } from "../components/bots/botOptions";
import type {
  ApprovalAsk,
  AutomationRule,
  AutomationRunLog,
  BotChatMessageRecord,
  BotGroupRecord,
  BotProfile,
  BotThreadWorktreeRecord,
  GroupThreadRecord,
  LlmProviderRecord,
  MemoryRevision,
  ProjectRecord,
  TurnDispatchRecord,
} from "../contracts/types";
import type {
  ModelCatalogGroup,
  UpsertBotGroupPayload,
  UpsertBotPayload,
} from "../lib/apiTypes";
import type { DeckClient } from "../lib/client";
import { fmtRelativeTime } from "../lib/format";
import type { Lang } from "../lib/i18n";
import type { BotStreamEvent } from "../lib/useCockpitData";
import type { NavTabId } from "./ControlRoomPage";

interface BotsPageProps {
  client: DeckClient | null;
  lang: Lang;
  projects?: ProjectRecord[];
  bots?: BotProfile[];
  botGroups?: BotGroupRecord[];
  llmProviders?: LlmProviderRecord[];
  modelCatalog?: ModelCatalogGroup[];
  asks?: ApprovalAsk[];
  subscribeBotStream?: (listener: (ev: BotStreamEvent) => void) => () => void;
  initialBotId?: string | null;
  initialGroupId?: string | null;
  embedded?: boolean;
  forcedRoomMode?: RoomMode;
  openDrawerRequest?: { nonce: number; drawer: ActiveBotDrawer } | null;
  onNavigateTab?: (tab: NavTabId, targetId?: string) => void;
  onRefresh?: () => Promise<void>;
  onNotice: (msg: string) => void;
}

interface StreamingBubble {
  messageId: string;
  botId: string;
  botName: string;
  roundNo: number;
  content: string;
  reasoning: string;
}

type RoomMode = "dm" | "group";
type WorkspaceTab = "chat" | "dispatches" | "automations" | "im";

export const BotsPage: React.FC<BotsPageProps> = ({
  client,
  lang,
  projects = [],
  bots: initialBots,
  botGroups: initialGroups,
  llmProviders = [],
  modelCatalog = [],
  asks = [],
  subscribeBotStream,
  initialBotId,
  initialGroupId,
  embedded = false,
  forcedRoomMode,
  openDrawerRequest = null,
  onNavigateTab,
  onRefresh,
  onNotice,
}) => {
  const zh = lang === "zh";

  const [bots, setBots] = useState<BotProfile[]>(initialBots ?? []);
  const [groups, setGroups] = useState<BotGroupRecord[]>(initialGroups ?? []);
  const [roomMode, setRoomMode] = useState<RoomMode>(
    forcedRoomMode ?? (initialGroupId ? "group" : "dm")
  );
  const [selectedBotId, setSelectedBotId] = useState<string>(initialBotId ?? "");
  const [selectedGroupId, setSelectedGroupId] = useState<string>(initialGroupId ?? "");
  const [workspaceTab, setWorkspaceTab] = useState<WorkspaceTab>("chat");
  const [drawer, setDrawer] = useState<ActiveBotDrawer>(null);

  const [history, setHistory] = useState<MemoryRevision[]>([]);
  const [rules, setRules] = useState<AutomationRule[]>([]);
  const [runs, setRuns] = useState<AutomationRunLog[]>([]);
  const [messages, setMessages] = useState<BotChatMessageRecord[]>([]);
  const [streamingMap, setStreamingMap] = useState<Record<string, StreamingBubble>>({});
  const [composerText, setComposerText] = useState("");
  const [chatProviderOverride, setChatProviderOverride] = useState("");
  const [chatModelOverride, setChatModelOverride] = useState("");
  const [busy, setBusy] = useState(false);

  // MVP-2: Group Threads, Per-Thread Worktrees & Turn Dispatch Ledger
  const [threads, setThreads] = useState<GroupThreadRecord[]>([]);
  const [selectedThreadId, setSelectedThreadId] = useState<string>("");
  const [showNewThread, setShowNewThread] = useState(false);
  const [newThreadTitle, setNewThreadTitle] = useState("");
  const [worktrees, setWorktrees] = useState<BotThreadWorktreeRecord[]>([]);
  const [showAddWorktree, setShowAddWorktree] = useState(false);
  const [wtBotId, setWtBotId] = useState("");
  const [wtPath, setWtPath] = useState("");
  const [wtBranch, setWtBranch] = useState("");
  const [dispatches, setDispatches] = useState<TurnDispatchRecord[]>([]);

  const chatBottomRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (initialBots && initialBots.length > 0 && bots.length === 0) setBots(initialBots);
  }, [initialBots, bots.length]);

  useEffect(() => {
    if (initialGroups && initialGroups.length > 0 && groups.length === 0) setGroups(initialGroups);
  }, [initialGroups, groups.length]);

  useEffect(() => {
    if (initialBotId) {
      setRoomMode("dm");
      setSelectedBotId(initialBotId);
    }
  }, [initialBotId]);

  useEffect(() => {
    if (forcedRoomMode) {
      setRoomMode(forcedRoomMode);
    }
  }, [forcedRoomMode]);

  useEffect(() => {
    if (openDrawerRequest && openDrawerRequest.drawer) {
      setDrawer(openDrawerRequest.drawer);
    }
  }, [openDrawerRequest]);

  useEffect(() => {
    if (initialGroupId) {
      setRoomMode("group");
      setSelectedGroupId(initialGroupId);
      setWorkspaceTab("chat");
    }
  }, [initialGroupId]);

  const enabledProviders = useMemo(
    () => llmProviders.filter((p) => p.enabled),
    [llmProviders]
  );

  const llmModelSuggestions = useMemo(() => {
    const out = new Set<string>();
    for (const p of enabledProviders) {
      if (p.defaultModel) out.add(p.defaultModel);
      for (const m of p.models) out.add(m);
    }
    for (const g of modelCatalog) {
      if (g.kind === "llm") {
        for (const m of g.models) out.add(m);
      }
    }
    return Array.from(out);
  }, [enabledProviders, modelCatalog]);

  const loadAll = useCallback(async () => {
    if (!client) return;
    try {
      const [botsRes, groupsRes, autoRes] = await Promise.all([
        client.listBots().catch(() => ({ at: 0, bots: [] })),
        client.listBotGroups().catch(() => ({ at: 0, groups: [] })),
        client.listAutomations().catch(() => ({ at: 0, rules: [], runs: [] })),
      ]);
      setBots(botsRes.bots);
      setGroups(groupsRes.groups);
      setRules(autoRes.rules);
      setRuns(autoRes.runs);
      setSelectedBotId((prev) =>
        prev && botsRes.bots.some((b) => b.id === prev) ? prev : botsRes.bots[0]?.id ?? ""
      );
      setSelectedGroupId((prev) =>
        prev && groupsRes.groups.some((g) => g.id === prev) ? prev : groupsRes.groups[0]?.id ?? ""
      );
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    }
  }, [client, onNotice]);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  const selectedBot = useMemo(
    () => bots.find((b) => b.id === selectedBotId) ?? bots[0] ?? null,
    [bots, selectedBotId]
  );

  const selectedGroup = useMemo(
    () => groups.find((g) => g.id === selectedGroupId) ?? groups[0] ?? null,
    [groups, selectedGroupId]
  );

  const activeRoomId = roomMode === "dm" ? selectedBot?.id ?? "" : selectedGroup?.id ?? "";

  useEffect(() => {
    setChatProviderOverride("");
    setChatModelOverride("");
  }, [selectedBot?.id]);

  useEffect(() => {
    setSelectedThreadId("");
  }, [selectedGroup?.id]);

  const loadHistory = useCallback(
    async (botId: string) => {
      if (!client || !botId) {
        setHistory([]);
        return;
      }
      try {
        const res = await client.getBotHistory(botId);
        setHistory(res.entries.slice().sort((a, b) => b.timestampMs - a.timestampMs));
      } catch (err) {
        onNotice(err instanceof Error ? err.message : String(err));
      }
    },
    [client, onNotice]
  );

  useEffect(() => {
    if (selectedBot?.id) void loadHistory(selectedBot.id);
  }, [selectedBot?.id, loadHistory]);

  const loadGroupWorkspaceMeta = useCallback(
    async (groupId: string) => {
      if (!client || !groupId) {
        setThreads([]);
        setDispatches([]);
        return;
      }
      try {
        const [thrRes, dspRes] = await Promise.all([
          client.listGroupThreads(groupId).catch(() => ({ at: 0, threads: [] })),
          client.listGroupDispatches(groupId).catch(() => ({ at: 0, dispatches: [] })),
        ]);
        setThreads(thrRes.threads);
        setDispatches(dspRes.dispatches);
      } catch (err) {
        onNotice(err instanceof Error ? err.message : String(err));
      }
    },
    [client, onNotice]
  );

  const loadThreadWorktrees = useCallback(
    async (threadId: string) => {
      if (!client || !threadId) {
        setWorktrees([]);
        return;
      }
      try {
        const res = await client.listThreadWorktrees(threadId);
        setWorktrees(res.worktrees);
      } catch (err) {
        onNotice(err instanceof Error ? err.message : String(err));
      }
    },
    [client, onNotice]
  );

  useEffect(() => {
    if (roomMode === "group" && selectedGroup?.id) {
      void loadGroupWorkspaceMeta(selectedGroup.id);
    } else {
      setThreads([]);
      setWorktrees([]);
      setDispatches([]);
    }
  }, [roomMode, selectedGroup?.id, loadGroupWorkspaceMeta]);

  useEffect(() => {
    if (roomMode === "group" && selectedThreadId) {
      void loadThreadWorktrees(selectedThreadId);
    } else {
      setWorktrees([]);
    }
  }, [roomMode, selectedThreadId, loadThreadWorktrees]);

  const loadMessages = useCallback(async () => {
    if (!client || !activeRoomId) {
      setMessages([]);
      return;
    }
    try {
      const res =
        roomMode === "dm"
          ? await client.listBotMessages(activeRoomId)
          : await client.listBotGroupMessages(activeRoomId, selectedThreadId || undefined);
      setMessages(res.messages);
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    }
  }, [client, activeRoomId, roomMode, selectedThreadId, onNotice]);

  useEffect(() => {
    setStreamingMap({});
    void loadMessages();
  }, [loadMessages]);

  useEffect(() => {
    if (!subscribeBotStream) return;
    return subscribeBotStream((ev) => {
      if (ev.roomKind !== roomMode || ev.roomId !== activeRoomId) return;
      if (ev.event === "delta" && ev.messageId) {
        const msgId = ev.messageId;
        setStreamingMap((prev) => {
          const cur = prev[msgId] ?? {
            messageId: msgId,
            botId: ev.botId ?? "bot",
            botName: ev.botName ?? "Bot",
            roundNo: ev.roundNo ?? 1,
            content: "",
            reasoning: "",
          };
          return {
            ...prev,
            [msgId]: {
              ...cur,
              content: cur.content + (ev.delta ?? ""),
              reasoning: cur.reasoning + (ev.reasoningDelta ?? ""),
            },
          };
        });
      } else if ((ev.event === "done" || ev.event === "circuit-breaker") && ev.turn) {
        const turn = ev.turn;
        const msgId = ev.messageId ?? turn.id;
        setStreamingMap((prev) => {
          if (!prev[msgId]) return prev;
          const next = { ...prev };
          delete next[msgId];
          return next;
        });
        setMessages((prev) => (prev.some((m) => m.id === turn.id) ? prev : [...prev, turn]));
        if (ev.event === "done" && client) {
          void client.listBots().then((r) => setBots(r.bots)).catch(() => {});
          if (selectedBot?.id) void loadHistory(selectedBot.id);
          if (roomMode === "group" && activeRoomId) void loadGroupWorkspaceMeta(activeRoomId);
        }
      } else if (ev.event === "discussion-complete" || ev.event === "cancelled") {
        setStreamingMap({});
        if (roomMode === "group" && activeRoomId) void loadGroupWorkspaceMeta(activeRoomId);
      } else if (ev.event === "error") {
        if (ev.messageId) {
          const msgId = ev.messageId;
          setStreamingMap((prev) => {
            if (!prev[msgId]) return prev;
            const next = { ...prev };
            delete next[msgId];
            return next;
          });
        }
        if (ev.error) onNotice(ev.error);
      }
    });
  }, [
    subscribeBotStream,
    roomMode,
    activeRoomId,
    client,
    selectedBot?.id,
    loadHistory,
    loadGroupWorkspaceMeta,
    onNotice,
  ]);

  useEffect(() => {
    chatBottomRef.current?.scrollIntoView({ behavior: "smooth" });
  }, [messages.length, streamingMap]);

  const handleCreateBot = async (payload: UpsertBotPayload) => {
    if (!client) return;
    setBusy(true);
    try {
      const res = await client.upsertBot(payload);
      setDrawer(null);
      setRoomMode("dm");
      await loadAll();
      setSelectedBotId(res.bot.id);
      if (onRefresh) await onRefresh();
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleSaveBot = async (payload: UpsertBotPayload) => {
    if (!client) return;
    setBusy(true);
    try {
      const res = await client.upsertBot(payload);
      setBots((prev) => prev.map((b) => (b.id === res.bot.id ? res.bot : b)));
      await loadHistory(res.bot.id);
      onNotice(
        zh ? `已保存 ${res.bot.name} 的平台绑定、SOUL.md 与 MEMORY.md` : `Saved ${res.bot.name}`
      );
      if (onRefresh) await onRefresh();
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleCreateGroup = async (payload: UpsertBotGroupPayload) => {
    if (!client) return;
    if (payload.memberBotIds.length === 0) {
      onNotice(zh ? "请至少选择一个成员 Bot" : "Select at least one member bot.");
      return;
    }
    setBusy(true);
    try {
      const res = await client.upsertBotGroup(payload);
      setDrawer(null);
      setRoomMode("group");
      setSelectedGroupId(res.group.id);
      setWorkspaceTab("chat");
      await loadAll();
      if (onRefresh) await onRefresh();
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleSaveGroup = async (payload: UpsertBotGroupPayload) => {
    if (!client) return;
    setBusy(true);
    try {
      const res = await client.upsertBotGroup(payload);
      setGroups((prev) => prev.map((g) => (g.id === res.group.id ? res.group : g)));
      setDrawer(null);
      onNotice(zh ? `已更新群聊 ${res.group.name}` : `Saved group ${res.group.name}`);
      if (onRefresh) await onRefresh();
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleSendChat = async () => {
    const clean = composerText.trim();
    if (!client || !clean || !activeRoomId) return;
    setBusy(true);
    try {
      if (roomMode === "dm") {
        const res = await client.sendBotDm(activeRoomId, {
          text: clean,
          providerId: chatProviderOverride || undefined,
          model: chatModelOverride.trim() || undefined,
        });
        setMessages((prev) =>
          prev.some((m) => m.id === res.userTurn.id) ? prev : [...prev, res.userTurn]
        );
      } else {
        const res = await client.sendBotGroupMessage(activeRoomId, {
          text: clean,
          threadId: selectedThreadId || undefined,
          inputSource: "text",
        });
        setMessages((prev) =>
          prev.some((m) => m.id === res.userTurn.id) ? prev : [...prev, res.userTurn]
        );
        void loadGroupWorkspaceMeta(activeRoomId);
      }
      setComposerText("");
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleSteerGroup = async (text: string) => {
    if (!client || !selectedGroup) return;
    try {
      const res = await client.steerBotGroup(
        selectedGroup.id,
        text,
        selectedThreadId || undefined
      );
      onNotice(
        res.delivered
          ? zh
            ? "⚡ 已向活跃群聊注入中途插话 (Steer)"
            : "⚡ Steer guidance injected into active dispatch"
          : zh
            ? "当前无运行中调度；如需发起新对话请直接发送"
            : "No active dispatch running to steer"
      );
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    }
  };

  const handleCancelGroup = async () => {
    if (!client || !selectedGroup) return;
    try {
      const res = await client.cancelBotGroup(selectedGroup.id);
      setStreamingMap({});
      onNotice(
        res.cancelled
          ? zh
            ? "■ 已中止当前多 Bot 调度"
            : "■ Active group dispatch cancelled"
          : zh
            ? "当前没有正在运行的调度"
            : "No active dispatch to cancel"
      );
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    }
  };

  const handleCreateThread = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!client || !selectedGroup || !newThreadTitle.trim()) return;
    setBusy(true);
    try {
      const res = await client.createGroupThread(selectedGroup.id, newThreadTitle.trim());
      setNewThreadTitle("");
      setShowNewThread(false);
      await loadGroupWorkspaceMeta(selectedGroup.id);
      setSelectedThreadId(res.thread.id);
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleForkThread = async (fromMessageId?: string) => {
    if (!client || !selectedGroup || !selectedThreadId) return;
    const activeThread = threads.find((t) => t.id === selectedThreadId);
    setBusy(true);
    try {
      const res = await client.forkBotThread(selectedThreadId, {
        title: activeThread ? `${activeThread.title} (Fork)` : undefined,
        fromMessageId,
      });
      await loadGroupWorkspaceMeta(selectedGroup.id);
      setSelectedThreadId(res.thread.id);
      onNotice(
        zh
          ? `已分叉线程 ${res.thread.title}（复制 ${res.copiedMessages} 条消息）`
          : `Forked thread ${res.thread.title} (${res.copiedMessages} msgs)`
      );
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleDeleteThread = async (threadId: string) => {
    if (!client || !selectedGroup) return;
    setBusy(true);
    try {
      await client.deleteBotThread(threadId);
      if (selectedThreadId === threadId) setSelectedThreadId("");
      await loadGroupWorkspaceMeta(selectedGroup.id);
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleBindWorktree = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!client || !selectedThreadId || !wtBotId.trim() || !wtPath.trim()) return;
    setBusy(true);
    try {
      await client.upsertThreadWorktree(selectedThreadId, {
        botId: wtBotId.trim(),
        hostEnvId: "local",
        worktreePath: wtPath.trim(),
        gitBranch: wtBranch.trim() || null,
      });
      setWtPath("");
      setWtBranch("");
      setShowAddWorktree(false);
      await loadThreadWorktrees(selectedThreadId);
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleCommitMessageMemory = async (msg: BotChatMessageRecord) => {
    if (!client) return;
    const targetBotId =
      msg.senderKind === "bot"
        ? msg.senderId
        : roomMode === "dm" && selectedBot
          ? selectedBot.id
          : "";
    if (!targetBotId) return;
    const note = msg.content.replace(/\s+/g, " ").trim().slice(0, 240);
    if (!note) return;
    setBusy(true);
    try {
      const res = await client.appendBotMemory(targetBotId, note);
      setBots((prev) => prev.map((b) => (b.id === res.bot.id ? res.bot : b)));
      if (selectedBot?.id === targetBotId) await loadHistory(targetBotId);
      onNotice(
        zh ? `已存入 ${res.bot.name} 的 MEMORY.md` : `Committed memory note to ${res.bot.name}`
      );
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleDispatchFromMessage = async (
    msg: BotChatMessageRecord,
    targetKind: "session" | "collab"
  ) => {
    if (!client) return;
    setBusy(true);
    try {
      const res = await client.dispatchBotAction({
        targetKind,
        title: `${msg.senderName}: ${msg.content.slice(0, 36)}`,
        prompt: msg.content,
        projectId:
          roomMode === "group"
            ? selectedGroup?.defaultProjectId || undefined
            : selectedBot?.defaultProjectId || undefined,
        runtime: "llm",
        providerId:
          msg.providerId ||
          (roomMode === "dm" ? selectedBot?.providerId ?? undefined : undefined) ||
          enabledProviders[0]?.id,
        model: msg.model || (roomMode === "dm" ? selectedBot?.model ?? undefined : undefined),
        mode: targetKind === "collab" ? "planner_exec" : undefined,
        autoStart: true,
        messageId: msg.id,
      });
      const refValue = `${res.targetKind}:${res.refId}`;
      setMessages((prev) =>
        prev.map((m) => (m.id === msg.id ? { ...m, dispatchedRef: refValue } : m))
      );
      onNotice(
        targetKind === "collab"
          ? zh
            ? `已派发协作 DAG Run: ${res.refId}`
            : `Dispatched Collab Run: ${res.refId}`
          : zh
            ? `已派发会话: ${res.refId}`
            : `Dispatched Session: ${res.refId}`
      );
      if (onRefresh) await onRefresh();
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const groupMemberBots = useMemo(() => {
    if (!selectedGroup) return [];
    return selectedGroup.memberBotIds
      .map((id) => bots.find((b) => b.id === id))
      .filter((b): b is BotProfile => Boolean(b));
  }, [selectedGroup, bots]);

  const botRules = useMemo(
    () => (selectedBot ? rules.filter((r) => r.botId === selectedBot.id) : rules),
    [rules, selectedBot]
  );

  const botRuns = useMemo(
    () =>
      (selectedBot ? runs.filter((r) => r.botId === selectedBot.id) : runs)
        .slice()
        .sort((a, b) => b.ranAt - a.ranAt),
    [runs, selectedBot]
  );

  const streamingList = useMemo(() => Object.values(streamingMap), [streamingMap]);

  const appendMention = (token: string) => {
    setComposerText((prev) => {
      const sep = prev.length > 0 && !prev.endsWith(" ") && !prev.endsWith("\n") ? " " : "";
      return `${prev}${sep}@${token} `;
    });
  };

  return (
    <div style={{ display: "grid", gap: 10, height: embedded ? "100%" : undefined }}>
      {/* Clean Immersive Bot & Group Workspace (embedded hides redundant left rail) */}
      <div className={`bot-workspace${embedded ? " is-embedded" : ""}`}>
        {!embedded && (
        <div className="card bot-rail-card">
          <div className="tab-strip">
            <button
              type="button"
              className={`md-btn sm ${roomMode === "dm" ? "primary" : ""}`}
              onClick={() => setRoomMode("dm")}
            >
              {zh ? `Bot 私聊 (${bots.length})` : `Bots (${bots.length})`}
            </button>
            <button
              type="button"
              className={`md-btn sm ${roomMode === "group" ? "primary" : ""}`}
              onClick={() => setRoomMode("group")}
            >
              {zh ? `多 Bot 群聊 (${groups.length})` : `Groups (${groups.length})`}
            </button>
          </div>

          {roomMode === "dm" ? (
            <>
              <div className="card-head">
                <strong style={{ fontSize: 12.5 }}>{zh ? "Bot 花名册" : "Bot Roster"}</strong>
                <button
                  type="button"
                  className="md-btn sm primary"
                  onClick={() => setDrawer("new-bot")}
                >
                  {zh ? "+ 新建 Bot" : "+ New Bot"}
                </button>
              </div>

              <div className="bot-rail-scroll">
                {bots.length === 0 ? (
                  <div className="empty-box">
                    {client
                      ? zh
                        ? "暂无 Bot 配置"
                        : "No bots found."
                      : zh
                        ? "尚未连接守护进程"
                        : "Daemon disconnected"}
                  </div>
                ) : (
                  bots.map((b) => {
                    const active = selectedBot?.id === b.id;
                    return (
                      <div
                        key={b.id}
                        className={`session-rail-item ${active ? "active" : ""}`}
                        onClick={() => setSelectedBotId(b.id)}
                        role="button"
                        tabIndex={0}
                        onKeyDown={(e) => {
                          if (e.key === "Enter" || e.key === " ") setSelectedBotId(b.id);
                        }}
                      >
                        <div className="session-top">
                          <span className="session-rail-title">{b.name}</span>
                          <span className={`md-pill ${b.enabled ? "ok" : ""}`}>
                            {b.enabled ? "ON" : "OFF"}
                          </span>
                        </div>
                        <div className="session-meta">
                          <span className="mono">@{b.id}</span>
                          <span>· {b.role}</span>
                          <span className="md-pill mono" style={{ fontSize: 10 }}>
                            {b.agent?.platform || "open_ai_compat"}
                          </span>
                          {b.petId && (
                            <span className="md-pill" style={{ fontSize: 10 }}>
                              pet:{b.petId}
                            </span>
                          )}
                        </div>
                        <div
                          style={{
                            display: "flex",
                            justifyContent: "space-between",
                            alignItems: "center",
                            gap: 6,
                          }}
                        >
                          <span className="muted mono" style={{ fontSize: 10 }}>
                            {b.model || b.channels.join(", ") || "local"}
                          </span>
                          {b.id !== "magpie-steward" && (
                            <button
                              type="button"
                              className="md-btn sm danger"
                              onClick={async (e) => {
                                e.stopPropagation();
                                if (!client) return;
                                setBusy(true);
                                try {
                                  await client.deleteBot(b.id);
                                  await loadAll();
                                  if (onRefresh) await onRefresh();
                                } finally {
                                  setBusy(false);
                                }
                              }}
                            >
                              {zh ? "删除" : "Del"}
                            </button>
                          )}
                        </div>
                      </div>
                    );
                  })
                )}
              </div>
            </>
          ) : (
            <>
              <div className="card-head">
                <strong style={{ fontSize: 12.5 }}>{zh ? "多 Bot 协作群聊" : "Bot Groups"}</strong>
                <button
                  type="button"
                  className="md-btn sm primary"
                  onClick={() => setDrawer("new-group")}
                >
                  {zh ? "+ 新建群聊" : "+ New Group"}
                </button>
              </div>

              <div className="bot-rail-scroll">
                {groups.length === 0 ? (
                  <div className="empty-box">
                    {zh ? "暂无多 Bot 群聊。点击“+ 新建群聊”创建讨论组。" : "No bot groups yet."}
                  </div>
                ) : (
                  groups.map((g) => {
                    const active = selectedGroup?.id === g.id;
                    return (
                      <div
                        key={g.id}
                        className={`session-rail-item ${active ? "active" : ""}`}
                        onClick={() => setSelectedGroupId(g.id)}
                        role="button"
                        tabIndex={0}
                        onKeyDown={(e) => {
                          if (e.key === "Enter" || e.key === " ") setSelectedGroupId(g.id);
                        }}
                      >
                        <div className="session-top">
                          <span className="session-rail-title">{g.name}</span>
                          <span className="md-pill ok">{g.memberBotIds.length} Bots</span>
                        </div>
                        <div className="session-meta">
                          <span className="mono">{g.routingMode}</span>
                          <span>· R{g.maxRounds}</span>
                        </div>
                        <div
                          style={{
                            display: "flex",
                            justifyContent: "space-between",
                            alignItems: "center",
                            gap: 6,
                          }}
                        >
                          <span className="muted" style={{ fontSize: 10.5 }}>
                            {g.topic || g.memberBotIds.map((id) => `@${id}`).join(", ")}
                          </span>
                          <button
                            type="button"
                            className="md-btn sm danger"
                            onClick={async (e) => {
                              e.stopPropagation();
                              if (!client) return;
                              setBusy(true);
                              try {
                                await client.deleteBotGroup(g.id);
                                await loadAll();
                                if (onRefresh) await onRefresh();
                              } finally {
                                setBusy(false);
                              }
                            }}
                          >
                            {zh ? "删除" : "Del"}
                          </button>
                        </div>
                      </div>
                    );
                  })
                )}
              </div>
            </>
          )}

          {/* Compact Security Boundary Badge at bottom of rail instead of full-width alert card */}
          <div className="bot-rail-security" title="rk >= 2 IM 禁止一键放行 · 群聊只读 · 弹幕仅驱桌宠">
            <span className="md-pill ok" style={{ fontSize: 10 }}>
              rk≥2 403
            </span>
            <span className="muted" style={{ fontSize: 10.5 }}>
              {zh ? "群聊只读 · 高危熔断已护航" : "Read-only IM · High-risk breaker"}
            </span>
          </div>
        </div>
        )}

        {/* Main Immersive Stage */}
        <div className="card bot-stage-card">
          <div className="card-head">
            <div style={{ minWidth: 0 }}>
              <h2 className="card-title">
                {roomMode === "dm"
                  ? selectedBot
                    ? `${selectedBot.name} (@${selectedBot.id})`
                    : zh
                      ? "Bot 工作台"
                      : "Bot Workspace"
                  : selectedGroup
                    ? `${selectedGroup.name} · ${groupMemberBots.length} Bots`
                    : zh
                      ? "多 Bot 群聊讨论室"
                      : "Bot Group Room"}
              </h2>
              <div className="muted mono" style={{ fontSize: 11 }}>
                {roomMode === "dm"
                  ? selectedBot
                    ? `${selectedBot.role} · ${platformLabel(selectedBot.agent?.platform, zh)} · ${selectedBot.agent?.isolation || "shared_project_root"} · ${selectedBot.model || "default model"}`
                    : "—"
                  : selectedGroup
                    ? `${selectedGroup.routingMode} · R${selectedGroup.maxRounds} · P${selectedGroup.maxParallelBots ?? 3}${selectedGroup.coordinatorBotId ? ` · coord=@${selectedGroup.coordinatorBotId}` : ""} · ${selectedGroup.topic || "multi-bot room"}`
                    : zh
                      ? "请在左侧选择或新建群聊"
                      : "Select or create a group"}
              </div>
            </div>

            <div className="tab-strip">
              <button
                type="button"
                className={`md-btn sm ${workspaceTab === "chat" ? "primary" : ""}`}
                onClick={() => setWorkspaceTab("chat")}
              >
                {zh ? "对话讨论室" : "Chat"}
              </button>
              <button
                type="button"
                className="md-btn sm"
                disabled={roomMode === "dm" ? !selectedBot : !selectedGroup}
                onClick={() => setDrawer(roomMode === "dm" ? "bot-studio" : "group-settings")}
              >
                {roomMode === "dm"
                  ? zh
                    ? "SOUL & 平台工坊"
                    : "SOUL & Platform"
                  : zh
                    ? "群聊设置"
                    : "Group Settings"}
              </button>
              {roomMode === "group" && (
                <button
                  type="button"
                  className={`md-btn sm ${workspaceTab === "dispatches" ? "primary" : ""}`}
                  onClick={() => {
                    setWorkspaceTab("dispatches");
                    if (selectedGroup?.id) void loadGroupWorkspaceMeta(selectedGroup.id);
                  }}
                >
                  {zh ? `调度账本 (${dispatches.length})` : `Dispatches (${dispatches.length})`}
                </button>
              )}
              <button
                type="button"
                className={`md-btn sm ${workspaceTab === "automations" ? "primary" : ""}`}
                onClick={() => setWorkspaceTab("automations")}
              >
                {zh ? `定时规则 (${botRules.length})` : `Automations (${botRules.length})`}
              </button>
              <button
                type="button"
                className={`md-btn sm ${workspaceTab === "im" ? "primary" : ""}`}
                onClick={() => setWorkspaceTab("im")}
              >
                {zh ? "IM 网关" : "IM Gateway"}
              </button>
            </div>
          </div>

          {workspaceTab === "chat" && (
            <div className="bot-chat-stage">
              {!activeRoomId ? (
                <div className="empty-box">
                  {roomMode === "dm"
                    ? zh
                      ? "请从左侧选择一个 Bot 开始私聊。"
                      : "Select a bot on the left to start 1:1 chat."
                    : zh
                      ? "请从左侧选择或新建一个多 Bot 群聊讨论组。"
                      : "Select or create a multi-bot group on the left."}
                </div>
              ) : (
                <>
                  {/* Group Threads & Per-Thread Worktree Strip */}
                  {roomMode === "group" && selectedGroup && (
                    <>
                      <div className="bot-thread-bar" data-testid="bot-thread-bar">
                        <span className="muted" style={{ fontSize: 11, fontWeight: 600 }}>
                          {zh ? "工作线程：" : "Threads:"}
                        </span>
                        <button
                          type="button"
                          className={`bot-thread-chip ${selectedThreadId === "" ? "active" : ""}`}
                          onClick={() => setSelectedThreadId("")}
                        >
                          {zh ? "主房间 (全部)" : "Main Room"}
                        </button>
                        {threads.map((thr) => (
                          <button
                            key={thr.id}
                            type="button"
                            className={`bot-thread-chip ${selectedThreadId === thr.id ? "active" : ""}`}
                            onClick={() => setSelectedThreadId(thr.id)}
                            title={`${thr.id} (${thr.status})`}
                          >
                            {thr.parentThreadId ? "↳ " : ""}
                            {thr.title}
                          </button>
                        ))}
                        <button
                          type="button"
                          className="md-btn sm"
                          onClick={() => setShowNewThread((v) => !v)}
                        >
                          {showNewThread ? (zh ? "取消" : "Cancel") : zh ? "+ 新建线程" : "+ Thread"}
                        </button>
                        {selectedThreadId && (
                          <>
                            <button
                              type="button"
                              className="md-btn sm"
                              disabled={busy}
                              onClick={() => void handleForkThread()}
                            >
                              {zh ? "分叉当前线程" : "Fork Thread"}
                            </button>
                            <button
                              type="button"
                              className="md-btn sm danger"
                              disabled={busy}
                              onClick={() => void handleDeleteThread(selectedThreadId)}
                            >
                              {zh ? "删除线程" : "Del Thread"}
                            </button>
                          </>
                        )}
                      </div>

                      {showNewThread && (
                        <form className="bot-mention-bar" onSubmit={handleCreateThread}>
                          <input
                            className="md-input"
                            style={{ flex: 1, minWidth: 180 }}
                            placeholder={zh ? "输入线程标题（如 Auth 重构线程）" : "Thread title"}
                            value={newThreadTitle}
                            onChange={(e) => setNewThreadTitle(e.target.value)}
                          />
                          <button
                            type="submit"
                            className="md-btn sm primary"
                            disabled={busy || !newThreadTitle.trim()}
                          >
                            {zh ? "确认创建" : "Create"}
                          </button>
                        </form>
                      )}

                      {selectedThreadId && (
                        <div className="bot-worktree-strip" data-testid="bot-worktree-strip">
                          <span className="muted" style={{ fontWeight: 600 }}>
                            {zh ? "线程 Worktree：" : "Worktrees:"}
                          </span>
                          {worktrees.length === 0 ? (
                            <span className="muted">
                              {zh ? "暂未绑定隔离目录（共享项目根目录）" : "Shared project root"}
                            </span>
                          ) : (
                            worktrees.map((wt) => (
                              <span
                                key={`${wt.threadId}:${wt.botId}`}
                                className="md-pill mono"
                                title={wt.worktreePath}
                              >
                                @{wt.botId} · {wt.gitBranch || "detached"} · {wt.worktreePath}
                              </span>
                            ))
                          )}
                          <button
                            type="button"
                            className="md-btn sm"
                            style={{ marginLeft: "auto" }}
                            onClick={() => {
                              setWtBotId(
                                (prev) => prev || groupMemberBots[0]?.id || bots[0]?.id || ""
                              );
                              setShowAddWorktree((v) => !v);
                            }}
                          >
                            {showAddWorktree
                              ? zh
                                ? "收起"
                                : "Close"
                              : zh
                                ? "+ 绑定 Worktree"
                                : "+ Bind Worktree"}
                          </button>
                        </div>
                      )}

                      {selectedThreadId && showAddWorktree && (
                        <form className="form-grid" onSubmit={handleBindWorktree}>
                          <select
                            className="md-select"
                            value={wtBotId}
                            onChange={(e) => setWtBotId(e.target.value)}
                          >
                            {(groupMemberBots.length > 0 ? groupMemberBots : bots).map((b) => (
                              <option key={b.id} value={b.id}>
                                @{b.id} ({b.name})
                              </option>
                            ))}
                          </select>
                          <input
                            className="md-input mono"
                            placeholder={zh ? "Worktree 路径（如 E:\\wt\\coder）" : "Worktree path"}
                            value={wtPath}
                            onChange={(e) => setWtPath(e.target.value)}
                          />
                          <input
                            className="md-input mono"
                            placeholder={zh ? "Git 分支（可选）" : "Git branch"}
                            value={wtBranch}
                            onChange={(e) => setWtBranch(e.target.value)}
                          />
                          <button
                            type="submit"
                            className="md-btn sm primary"
                            disabled={busy || !wtBotId.trim() || !wtPath.trim()}
                          >
                            {zh ? "保存绑定" : "Save Worktree"}
                          </button>
                        </form>
                      )}
                    </>
                  )}

                  {/* Compact Room Quick Controls */}
                  <div className="bot-mention-bar" style={{ justifyContent: "space-between" }}>
                    {roomMode === "dm" ? (
                      <div className="bot-mention-bar">
                        <select
                          className="md-select"
                          value={chatProviderOverride}
                          onChange={(e) => setChatProviderOverride(e.target.value)}
                        >
                          <option value="">
                            {zh ? "跟随 Bot 绑定 Provider" : "Use Bot Provider"}
                          </option>
                          {enabledProviders.map((p) => (
                            <option key={p.id} value={p.id}>
                              {p.name} ({p.kind})
                            </option>
                          ))}
                        </select>
                        <input
                          className="md-input mono"
                          list="bot-model-suggestions"
                          style={{ maxWidth: 210 }}
                          placeholder={selectedBot?.model || (zh ? "覆盖模型 (可选)" : "Override model")}
                          value={chatModelOverride}
                          onChange={(e) => setChatModelOverride(e.target.value)}
                        />
                      </div>
                    ) : (
                      <div className="bot-mention-bar">
                        <button
                          type="button"
                          className="md-btn sm"
                          onClick={() => appendMention("all")}
                        >
                          @all
                        </button>
                        {groupMemberBots.map((m) => (
                          <button
                            key={m.id}
                            type="button"
                            className="md-btn sm"
                            onClick={() => appendMention(m.id)}
                          >
                            @{m.id} ({m.name})
                          </button>
                        ))}
                      </div>
                    )}

                    <button
                      type="button"
                      className="md-btn sm"
                      disabled={busy || messages.length === 0}
                      onClick={async () => {
                        if (!client || !activeRoomId) return;
                        setBusy(true);
                        try {
                          if (roomMode === "dm") {
                            await client.clearBotMessages(activeRoomId);
                          } else {
                            await client.clearBotGroupMessages(activeRoomId);
                          }
                          setMessages([]);
                        } catch (err) {
                          onNotice(err instanceof Error ? err.message : String(err));
                        } finally {
                          setBusy(false);
                        }
                      }}
                    >
                      {zh ? "清空对话" : "Clear"}
                    </button>
                  </div>

                  {/* Transcript Stream */}
                  <div className="bot-chat-scroll">
                    {messages.length === 0 && streamingList.length === 0 ? (
                      <div className="empty-box">
                        {roomMode === "dm"
                          ? zh
                            ? "发送第一条私聊消息给该 Bot；回复中的 [MEMORY: ...] 将自动提交至 MEMORY.md。"
                            : "Send a 1:1 DM to this bot."
                          : zh
                            ? "输入 @ 唤醒成员联想，或输入 / 使用模型、推理强度与工作流指令。"
                            : "Type @ to mention bots or / for model & workflow directives."}
                      </div>
                    ) : (
                      <>
                        {messages.map((m) => {
                          const cls =
                            m.senderKind === "user"
                              ? "is-user"
                              : m.senderKind === "system"
                                ? "bot-system-turn"
                                : "is-assistant";
                          const refParts = m.dispatchedRef?.split(":", 2) ?? [];
                          return (
                            <div key={m.id} className={`md-chat-turn ${cls}`}>
                              <div className="md-chat-turn-head">
                                <strong>{m.senderName}</strong>
                                <span className="muted mono">@{m.senderId}</span>
                                {m.roundNo > 0 && <span className="md-pill">R{m.roundNo}</span>}
                                {m.model && <span className="md-pill mono">{m.model}</span>}
                                {m.tokensOut != null && (
                                  <span className="muted mono tabular-nums">
                                    {m.tokensIn ?? "?"}→{m.tokensOut} tok
                                  </span>
                                )}
                                <span className="muted tabular-nums" style={{ marginLeft: "auto" }}>
                                  {fmtRelativeTime(m.createdAt, lang)}
                                </span>
                              </div>

                              {m.reasoning && (
                                <details className="md-chat-details">
                                  <summary>{zh ? "思考过程 (Reasoning)" : "Reasoning"}</summary>
                                  <pre className="md-chat-pre">{m.reasoning}</pre>
                                </details>
                              )}

                              <div className="md-chat-body">{m.content}</div>

                              {m.mentions.length > 0 && (
                                <div className="bot-mention-bar">
                                  {m.mentions.map((mid) => (
                                    <span key={mid} className="md-pill">
                                      → @{mid}
                                    </span>
                                  ))}
                                </div>
                              )}

                              {(m.senderKind === "bot" ||
                                (roomMode === "group" && Boolean(selectedThreadId))) && (
                                <div className="bot-msg-actions">
                                  {roomMode === "group" && selectedThreadId && (
                                    <button
                                      type="button"
                                      className="md-btn sm"
                                      disabled={busy}
                                      onClick={() => void handleForkThread(m.id)}
                                    >
                                      {zh ? "从此消息分叉" : "Fork Here"}
                                    </button>
                                  )}
                                  {m.senderKind === "bot" && (
                                    <>
                                      <button
                                        type="button"
                                        className="md-btn sm"
                                        disabled={busy}
                                        onClick={() => void handleCommitMessageMemory(m)}
                                      >
                                        {zh ? "存入记忆" : "Commit Memory"}
                                      </button>
                                      <button
                                        type="button"
                                        className="md-btn sm"
                                        disabled={busy}
                                        onClick={() => void handleDispatchFromMessage(m, "session")}
                                      >
                                        {zh ? "派发为会话" : "Dispatch Session"}
                                      </button>
                                      <button
                                        type="button"
                                        className="md-btn sm"
                                        disabled={busy}
                                        onClick={() => void handleDispatchFromMessage(m, "collab")}
                                      >
                                        {zh ? "派发为协作 DAG" : "Dispatch Collab DAG"}
                                      </button>
                                      {m.dispatchedRef && (
                                        <button
                                          type="button"
                                          className="md-pill ok"
                                          style={{ cursor: "pointer", border: "none" }}
                                          onClick={() => {
                                            if (!onNavigateTab || refParts.length < 2) return;
                                            if (refParts[0] === "collab") {
                                              onNavigateTab("agents", refParts[1]);
                                            } else {
                                              onNavigateTab("sessions", refParts[1]);
                                            }
                                          }}
                                        >
                                          {m.dispatchedRef} ↗
                                        </button>
                                      )}
                                    </>
                                  )}
                                </div>
                              )}
                            </div>
                          );
                        })}

                        {streamingList.map((sb) => (
                          <div key={sb.messageId} className="md-chat-turn is-assistant is-streaming">
                            <div className="md-chat-turn-head">
                              <strong>{sb.botName}</strong>
                              <span className="muted mono">@{sb.botId}</span>
                              {sb.roundNo > 0 && <span className="md-pill">R{sb.roundNo}</span>}
                              <span className="md-pill live">STREAMING</span>
                            </div>
                            {sb.reasoning && (
                              <details className="md-chat-details" open>
                                <summary>{zh ? "思考过程 (Streaming)" : "Reasoning"}</summary>
                                <pre className="md-chat-pre">{sb.reasoning}</pre>
                              </details>
                            )}
                            <div className="md-chat-body">{sb.content || "…"}</div>
                          </div>
                        ))}
                      </>
                    )}
                    <div ref={chatBottomRef} />
                  </div>

                  {/* Enhanced Composer with @Bot / Slash Autocomplete + Steer / Cancel */}
                  <BotComposer
                    lang={lang}
                    roomMode={roomMode}
                    selectedBot={selectedBot}
                    groupMembers={groupMemberBots}
                    value={composerText}
                    onChange={setComposerText}
                    onSend={() => void handleSendChat()}
                    onSteer={roomMode === "group" ? (txt) => void handleSteerGroup(txt) : undefined}
                    onCancel={roomMode === "group" ? () => void handleCancelGroup() : undefined}
                    busy={busy}
                    isStreaming={streamingList.length > 0}
                    disabledSend={!client || (roomMode === "dm" && enabledProviders.length === 0)}
                  />
                </>
              )}
            </div>
          )}

          {workspaceTab === "dispatches" && roomMode === "group" && (
            <BotDispatchLedgerView
              lang={lang}
              dispatches={dispatches}
              busy={busy}
              onRefresh={() => {
                if (selectedGroup?.id) void loadGroupWorkspaceMeta(selectedGroup.id);
                if (selectedThreadId) void loadThreadWorktrees(selectedThreadId);
              }}
            />
          )}

          {workspaceTab === "automations" && (
            <BotAutomationsPanel
              client={client}
              lang={lang}
              selectedBot={selectedBot}
              projects={projects}
              rules={botRules}
              runs={botRuns}
              busy={busy}
              setBusy={setBusy}
              onReload={loadAll}
              onNotice={onNotice}
            />
          )}

          {workspaceTab === "im" &&
            (client ? (
              <ImBotPanel client={client} lang={lang} asks={asks} onStatusMessage={onNotice} />
            ) : (
              <div className="empty-box">
                {zh ? "尚未连接守护进程" : "Daemon disconnected"}
              </div>
            ))}
        </div>
      </div>

      {/* Right Slide-Over Drawers for All Creation / Studio / Group Config Forms */}
      <BotDrawerForms
        drawer={drawer}
        onClose={() => setDrawer(null)}
        lang={lang}
        busy={busy}
        bots={bots}
        selectedBot={selectedBot}
        selectedGroup={selectedGroup}
        groupMemberBots={groupMemberBots}
        projects={projects}
        enabledProviders={enabledProviders}
        history={history}
        onCreateBot={handleCreateBot}
        onSaveBot={handleSaveBot}
        onCreateGroup={handleCreateGroup}
        onSaveGroup={handleSaveGroup}
        onJumpToMemberStudio={(botId) => {
          setRoomMode("dm");
          setSelectedBotId(botId);
          setDrawer("bot-studio");
        }}
      />

      <datalist id="bot-model-suggestions">
        {llmModelSuggestions.map((m) => (
          <option key={m} value={m} />
        ))}
      </datalist>
    </div>
  );
};
