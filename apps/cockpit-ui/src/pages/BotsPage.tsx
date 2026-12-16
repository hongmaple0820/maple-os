import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ImBotPanel } from "../components/ImBotPanel";
import type {
  ApprovalAsk,
  AutomationRule,
  AutomationRunLog,
  BotChatMessageRecord,
  BotGroupRecord,
  BotProfile,
  LlmProviderRecord,
  MemoryRevision,
  ProjectRecord,
} from "../contracts/types";
import type { ModelCatalogGroup } from "../lib/apiTypes";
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
type WorkspaceTab = "chat" | "studio" | "automations" | "im";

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
  onNavigateTab,
  onRefresh,
  onNotice,
}) => {
  const zh = lang === "zh";

  const [bots, setBots] = useState<BotProfile[]>(initialBots ?? []);
  const [groups, setGroups] = useState<BotGroupRecord[]>(initialGroups ?? []);
  const [roomMode, setRoomMode] = useState<RoomMode>("dm");
  const [selectedBotId, setSelectedBotId] = useState<string>(initialBotId ?? "");
  const [selectedGroupId, setSelectedGroupId] = useState<string>("");
  const [workspaceTab, setWorkspaceTab] = useState<WorkspaceTab>("chat");

  const [history, setHistory] = useState<MemoryRevision[]>([]);
  const [rules, setRules] = useState<AutomationRule[]>([]);
  const [runs, setRuns] = useState<AutomationRunLog[]>([]);
  const [messages, setMessages] = useState<BotChatMessageRecord[]>([]);
  const [streamingMap, setStreamingMap] = useState<Record<string, StreamingBubble>>({});
  const [composerText, setComposerText] = useState("");
  const [chatProviderOverride, setChatProviderOverride] = useState("");
  const [chatModelOverride, setChatModelOverride] = useState("");
  const [busy, setBusy] = useState(false);

  // Create Bot form
  const [showNewBot, setShowNewBot] = useState(false);
  const [newBotId, setNewBotId] = useState("");
  const [newBotName, setNewBotName] = useState("");
  const [newBotRole, setNewBotRole] = useState("steward");
  const [newBotChannels, setNewBotChannels] = useState("wecom,qq-official");
  const [newBotProviderId, setNewBotProviderId] = useState("");
  const [newBotModel, setNewBotModel] = useState("");
  const [newBotReasoning, setNewBotReasoning] = useState("");
  const [newBotAutoMemory, setNewBotAutoMemory] = useState(true);

  // Create Group form
  const [showNewGroup, setShowNewGroup] = useState(false);
  const [newGroupName, setNewGroupName] = useState("");
  const [newGroupTopic, setNewGroupTopic] = useState("");
  const [newGroupMembers, setNewGroupMembers] = useState<string[]>([]);
  const [newGroupProjectId, setNewGroupProjectId] = useState("");
  const [newGroupMaxRounds, setNewGroupMaxRounds] = useState(4);
  const [newGroupRoutingMode, setNewGroupRoutingMode] = useState("mention-or-auto");

  // Studio editor drafts (DM)
  const [editName, setEditName] = useState("");
  const [editRole, setEditRole] = useState("");
  const [editChannels, setEditChannels] = useState("");
  const [editEnabled, setEditEnabled] = useState(true);
  const [editProviderId, setEditProviderId] = useState("");
  const [editModel, setEditModel] = useState("");
  const [editReasoning, setEditReasoning] = useState("");
  const [editProjectId, setEditProjectId] = useState("");
  const [editAutoMemory, setEditAutoMemory] = useState(true);
  const [soulDraft, setSoulDraft] = useState("");
  const [memoryDraft, setMemoryDraft] = useState("");

  // Studio editor drafts (Group)
  const [editGroupName, setEditGroupName] = useState("");
  const [editGroupTopic, setEditGroupTopic] = useState("");
  const [editGroupMembers, setEditGroupMembers] = useState<string[]>([]);
  const [editGroupProjectId, setEditGroupProjectId] = useState("");
  const [editGroupMaxRounds, setEditGroupMaxRounds] = useState(4);
  const [editGroupRoutingMode, setEditGroupRoutingMode] = useState("mention-or-auto");

  // Automation creator form
  const [ruleName, setRuleName] = useState("");
  const [ruleSchedule, setRuleSchedule] = useState("*/15 * * * *");
  const [rulePrecheck, setRulePrecheck] = useState("");
  const [ruleActionKind, setRuleActionKind] = useState("look_around_readonly");
  const [ruleProjectId, setRuleProjectId] = useState("");

  const chatBottomRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (initialBots && initialBots.length > 0 && bots.length === 0) {
      setBots(initialBots);
    }
  }, [initialBots, bots.length]);

  useEffect(() => {
    if (initialGroups && initialGroups.length > 0 && groups.length === 0) {
      setGroups(initialGroups);
    }
  }, [initialGroups, groups.length]);

  useEffect(() => {
    if (initialBotId) {
      setRoomMode("dm");
      setSelectedBotId(initialBotId);
    }
  }, [initialBotId]);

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
      setSelectedBotId((prev) => {
        if (prev && botsRes.bots.some((b) => b.id === prev)) return prev;
        return botsRes.bots[0]?.id ?? "";
      });
      setSelectedGroupId((prev) => {
        if (prev && groupsRes.groups.some((g) => g.id === prev)) return prev;
        return groupsRes.groups[0]?.id ?? "";
      });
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
    if (!selectedBot) return;
    setEditName(selectedBot.name);
    setEditRole(selectedBot.role);
    setEditChannels(selectedBot.channels.join(", "));
    setEditEnabled(selectedBot.enabled);
    setEditProviderId(selectedBot.providerId ?? "");
    setEditModel(selectedBot.model ?? "");
    setEditReasoning(selectedBot.reasoningEffort ?? "");
    setEditProjectId(selectedBot.defaultProjectId ?? "");
    setEditAutoMemory(Boolean(selectedBot.autoMemory));
    setSoulDraft(selectedBot.soulMd);
    setMemoryDraft(selectedBot.memoryMd);
    setChatProviderOverride("");
    setChatModelOverride("");
  }, [selectedBot]);

  useEffect(() => {
    if (!selectedGroup) return;
    setEditGroupName(selectedGroup.name);
    setEditGroupTopic(selectedGroup.topic);
    setEditGroupMembers(selectedGroup.memberBotIds);
    setEditGroupProjectId(selectedGroup.defaultProjectId ?? "");
    setEditGroupMaxRounds(selectedGroup.maxRounds || 4);
    setEditGroupRoutingMode(selectedGroup.routingMode || "mention-or-auto");
  }, [selectedGroup]);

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
    if (selectedBot?.id) {
      void loadHistory(selectedBot.id);
    }
  }, [selectedBot?.id, loadHistory]);

  const loadMessages = useCallback(async () => {
    if (!client || !activeRoomId) {
      setMessages([]);
      return;
    }
    try {
      const res =
        roomMode === "dm"
          ? await client.listBotMessages(activeRoomId)
          : await client.listBotGroupMessages(activeRoomId);
      setMessages(res.messages);
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    }
  }, [client, activeRoomId, roomMode, onNotice]);

  useEffect(() => {
    setStreamingMap({});
    void loadMessages();
  }, [loadMessages]);

  // Subscribe live SSE "bot-stream"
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
        setMessages((prev) =>
          prev.some((m) => m.id === turn.id) ? prev : [...prev, turn]
        );
        if (ev.event === "done" && client) {
          void client.listBots().then((r) => setBots(r.bots)).catch(() => {});
          if (selectedBot?.id) {
            void loadHistory(selectedBot.id);
          }
        }
      } else if (ev.event === "discussion-complete") {
        setStreamingMap({});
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
        if (ev.error) {
          onNotice(ev.error);
        }
      }
    });
  }, [subscribeBotStream, roomMode, activeRoomId, client, selectedBot?.id, loadHistory, onNotice]);

  useEffect(() => {
    chatBottomRef.current?.scrollIntoView({ behavior: "smooth" });
  }, [messages.length, streamingMap]);

  const handleCreateBot = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!client || !newBotName.trim()) return;
    setBusy(true);
    try {
      const channels = newBotChannels
        .split(",")
        .map((c) => c.trim())
        .filter(Boolean);
      const res = await client.upsertBot({
        id: newBotId.trim() || undefined,
        name: newBotName.trim(),
        role: newBotRole.trim() || "steward",
        providerId: newBotProviderId || undefined,
        model: newBotModel.trim() || undefined,
        reasoningEffort: newBotReasoning || undefined,
        autoMemory: newBotAutoMemory,
        channels,
        enabled: true,
        soulMd: `# ${newBotName.trim()}\n\nRole: ${newBotRole.trim() || "steward"}\n`,
        memoryMd: `# Memory\n\n- Initialized via Bot Center\n`,
      });
      setNewBotId("");
      setNewBotName("");
      setNewBotModel("");
      setShowNewBot(false);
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

  const handleCreateGroup = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!client || !newGroupName.trim()) return;
    const memberIds =
      newGroupMembers.length > 0 ? newGroupMembers : bots.map((b) => b.id).slice(0, 3);
    if (memberIds.length === 0) {
      onNotice(zh ? "请至少选择一个成员 Bot" : "Select at least one member bot.");
      return;
    }
    setBusy(true);
    try {
      const res = await client.upsertBotGroup({
        name: newGroupName.trim(),
        topic: newGroupTopic.trim(),
        memberBotIds: memberIds,
        defaultProjectId: newGroupProjectId || null,
        maxRounds: Math.min(8, Math.max(1, Number(newGroupMaxRounds) || 4)),
        routingMode: newGroupRoutingMode,
      });
      setNewGroupName("");
      setNewGroupTopic("");
      setNewGroupMembers([]);
      setShowNewGroup(false);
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

  const handleSaveStudio = async () => {
    if (!client || !selectedBot) return;
    setBusy(true);
    try {
      const channels = editChannels
        .split(",")
        .map((c) => c.trim())
        .filter(Boolean);
      const res = await client.upsertBot({
        id: selectedBot.id,
        name: editName.trim() || selectedBot.name,
        role: editRole.trim() || selectedBot.role,
        defaultProjectId: editProjectId || null,
        defaultAgentDefId: selectedBot.defaultAgentDefId ?? null,
        providerId: editProviderId || "",
        model: editModel.trim() || "",
        reasoningEffort: editReasoning || "",
        autoMemory: editAutoMemory,
        channels,
        enabled: editEnabled,
        soulMd: soulDraft,
        memoryMd: memoryDraft,
      });
      setBots((prev) => prev.map((b) => (b.id === res.bot.id ? res.bot : b)));
      await loadHistory(res.bot.id);
      onNotice(zh ? `已保存 ${res.bot.name} 的配置、SOUL.md 与 MEMORY.md` : `Saved ${res.bot.name}`);
      if (onRefresh) await onRefresh();
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleSaveGroupConfig = async () => {
    if (!client || !selectedGroup) return;
    setBusy(true);
    try {
      const res = await client.upsertBotGroup({
        id: selectedGroup.id,
        name: editGroupName.trim() || selectedGroup.name,
        topic: editGroupTopic.trim(),
        memberBotIds: editGroupMembers,
        defaultProjectId: editGroupProjectId || null,
        maxRounds: Math.min(8, Math.max(1, Number(editGroupMaxRounds) || 4)),
        routingMode: editGroupRoutingMode,
      });
      setGroups((prev) => prev.map((g) => (g.id === res.group.id ? res.group : g)));
      onNotice(zh ? `已更新群聊 ${res.group.name}` : `Saved group ${res.group.name}`);
      if (onRefresh) await onRefresh();
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleDeleteBot = async (id: string) => {
    if (!client) return;
    setBusy(true);
    try {
      await client.deleteBot(id);
      await loadAll();
      if (onRefresh) await onRefresh();
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleDeleteGroup = async (id: string) => {
    if (!client) return;
    setBusy(true);
    try {
      await client.deleteBotGroup(id);
      await loadAll();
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
        const res = await client.sendBotGroupMessage(activeRoomId, clean);
        setMessages((prev) =>
          prev.some((m) => m.id === res.userTurn.id) ? prev : [...prev, res.userTurn]
        );
      }
      setComposerText("");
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
      if (selectedBot?.id === targetBotId) {
        setMemoryDraft(res.bot.memoryMd);
        await loadHistory(targetBotId);
      }
      onNotice(
        zh
          ? `已存入 ${res.bot.name} 的 MEMORY.md 并提交 Git 版本`
          : `Committed memory note to ${res.bot.name}`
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
      const projectId =
        roomMode === "group"
          ? selectedGroup?.defaultProjectId || undefined
          : selectedBot?.defaultProjectId || undefined;
      const providerId =
        msg.providerId ||
        (roomMode === "dm" ? selectedBot?.providerId ?? undefined : undefined) ||
        enabledProviders[0]?.id;
      const model =
        msg.model || (roomMode === "dm" ? selectedBot?.model ?? undefined : undefined);

      const res = await client.dispatchBotAction({
        targetKind,
        title: `${msg.senderName}: ${msg.content.slice(0, 36)}`,
        prompt: msg.content,
        projectId,
        runtime: "llm",
        providerId,
        model,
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
          ? `已派发结构化会话: ${res.refId}`
          : `Dispatched Session: ${res.refId}`
      );
      if (onRefresh) await onRefresh();
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleCreateRule = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!client || !selectedBot || !ruleName.trim() || !ruleSchedule.trim()) return;
    setBusy(true);
    try {
      await client.createAutomation({
        botId: selectedBot.id,
        name: ruleName.trim(),
        schedule: ruleSchedule.trim(),
        precheckCmd: rulePrecheck.trim() || null,
        actionKind: ruleActionKind,
        targetProjectId: ruleProjectId || null,
        enabled: true,
      });
      setRuleName("");
      setRulePrecheck("");
      await loadAll();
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

  const toggleMemberSelection = (list: string[], setList: (v: string[]) => void, botId: string) => {
    if (list.includes(botId)) {
      setList(list.filter((id) => id !== botId));
    } else {
      setList([...list, botId]);
    }
  };

  return (
    <div style={{ display: "grid", gap: 14 }}>
      {/* Read-Only Group & Danmaku Security Boundary */}
      <div className="security-surface">
        <div className="card-head">
          <h2 className="card-title">
            {zh
              ? "Smart Bot 安全边界：群聊只读 & 弹幕隔离 & 高危熔断"
              : "Bot Security Boundary: Read-Only Group / Danmaku Isolation / High-Risk Breaker"}
          </h2>
          <span className="md-pill ok">rk &gt;= 2 · 403 Enforced</span>
        </div>
        <div className="settings-grid" style={{ fontSize: 12 }}>
          <div className="switch-row">
            <span>{zh ? "群聊 / 弹幕只读边界" : "Group & Danmaku Read-Only"}</span>
            <span className="md-pill warn">
              {zh ? "群聊零审批 · 弹幕仅驱动桌宠" : "No Group Approvals · Pet-Only Danmaku"}
            </span>
          </div>
          <div className="switch-row">
            <span>{zh ? "高危指令熔断 (rk >= 2)" : "High-Risk Breaker (rk >= 2)"}</span>
            <span className="md-pill bad">
              {zh ? "IM 禁止一键放行 (仅允许 Deny)" : "403 HIGH_RISK_CIRCUIT_BREAKER (Deny-Only)"}
            </span>
          </div>
        </div>
      </div>

      {/* 2-Column Bot & Group Workspace */}
      <div className="bot-workspace">
        {/* Left Rail: DM Bots vs Multi-Bot Groups */}
        <div className="card bot-rail-card">
          <div className="tab-strip">
            <button
              type="button"
              className={`md-btn sm ${roomMode === "dm" ? "primary" : ""}`}
              onClick={() => setRoomMode("dm")}
            >
              {zh ? `Bot 私聊 (${bots.length})` : `Bots 1:1 (${bots.length})`}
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
                  onClick={() => setShowNewBot((v) => !v)}
                >
                  {showNewBot ? (zh ? "收起" : "Close") : zh ? "+ 新建 Bot" : "+ New Bot"}
                </button>
              </div>

              {showNewBot && (
                <form className="session-card" onSubmit={handleCreateBot}>
                  <input
                    className="md-input"
                    placeholder={zh ? "ID（可选，如 ops-bot）" : "ID (optional)"}
                    value={newBotId}
                    onChange={(e) => setNewBotId(e.target.value)}
                  />
                  <input
                    className="md-input"
                    placeholder={zh ? "显示名称（如 运维值守）" : "Display name"}
                    value={newBotName}
                    onChange={(e) => setNewBotName(e.target.value)}
                  />
                  <input
                    className="md-input"
                    placeholder={zh ? "角色（steward / architect / qa）" : "Role"}
                    value={newBotRole}
                    onChange={(e) => setNewBotRole(e.target.value)}
                  />
                  <select
                    className="md-select"
                    value={newBotProviderId}
                    onChange={(e) => setNewBotProviderId(e.target.value)}
                  >
                    <option value="">{zh ? "默认启用 Provider" : "First Enabled Provider"}</option>
                    {enabledProviders.map((p) => (
                      <option key={p.id} value={p.id}>
                        {p.name} ({p.defaultModel})
                      </option>
                    ))}
                  </select>
                  <input
                    className="md-input mono"
                    list="bot-model-suggestions"
                    placeholder={zh ? "模型（可选覆盖）" : "Model (optional override)"}
                    value={newBotModel}
                    onChange={(e) => setNewBotModel(e.target.value)}
                  />
                  <select
                    className="md-select"
                    value={newBotReasoning}
                    onChange={(e) => setNewBotReasoning(e.target.value)}
                  >
                    <option value="">{zh ? "推理强度：默认" : "Reasoning: Default"}</option>
                    <option value="low">low</option>
                    <option value="medium">medium</option>
                    <option value="high">high</option>
                  </select>
                  <input
                    className="md-input"
                    placeholder={zh ? "渠道逗号分隔（wecom,qq-official）" : "Channels (comma-separated)"}
                    value={newBotChannels}
                    onChange={(e) => setNewBotChannels(e.target.value)}
                  />
                  <label className="switch-row">
                    <span>{zh ? "自动提取 [MEMORY: ...]" : "Auto-Memory Commits"}</span>
                    <input
                      type="checkbox"
                      checked={newBotAutoMemory}
                      onChange={(e) => setNewBotAutoMemory(e.target.checked)}
                    />
                  </label>
                  <button
                    type="submit"
                    className="md-btn sm primary"
                    disabled={busy || !client || !newBotName.trim()}
                  >
                    {zh ? "创建 Bot" : "Create Bot"}
                  </button>
                </form>
              )}

              <div className="bot-rail-scroll">
                {bots.length === 0 ? (
                  <div className="empty-box">
                    {client ? (zh ? "暂无 Bot 配置" : "No bots found.") : zh ? "尚未连接守护进程" : "Daemon disconnected"}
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
                        </div>
                        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 6 }}>
                          <span className="muted mono" style={{ fontSize: 10 }}>
                            {b.model || (b.channels.join(", ") || "local")}
                          </span>
                          {b.id !== "magpie-steward" && (
                            <button
                              type="button"
                              className="md-btn sm danger"
                              onClick={(e) => {
                                e.stopPropagation();
                                void handleDeleteBot(b.id);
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
                  onClick={() => setShowNewGroup((v) => !v)}
                >
                  {showNewGroup ? (zh ? "收起" : "Close") : zh ? "+ 新建群聊" : "+ New Group"}
                </button>
              </div>

              {showNewGroup && (
                <form className="session-card" onSubmit={handleCreateGroup}>
                  <input
                    className="md-input"
                    placeholder={zh ? "群名称（如 架构评审室）" : "Group name"}
                    value={newGroupName}
                    onChange={(e) => setNewGroupName(e.target.value)}
                  />
                  <input
                    className="md-input"
                    placeholder={zh ? "群议题 / 上下文（可选）" : "Topic (optional)"}
                    value={newGroupTopic}
                    onChange={(e) => setNewGroupTopic(e.target.value)}
                  />
                  <div className="bot-member-checks">
                    {bots.map((b) => (
                      <label key={b.id} className="bot-member-check">
                        <input
                          type="checkbox"
                          checked={newGroupMembers.includes(b.id)}
                          onChange={() =>
                            toggleMemberSelection(newGroupMembers, setNewGroupMembers, b.id)
                          }
                        />
                        <span>{b.name}</span>
                      </label>
                    ))}
                  </div>
                  <div className="form-grid">
                    <select
                      className="md-select"
                      value={newGroupRoutingMode}
                      onChange={(e) => setNewGroupRoutingMode(e.target.value)}
                    >
                      <option value="mention-or-auto">mention-or-auto</option>
                      <option value="round-robin">round-robin</option>
                      <option value="mention-only">mention-only</option>
                    </select>
                    <input
                      className="md-input mono"
                      type="number"
                      min={1}
                      max={8}
                      value={newGroupMaxRounds}
                      onChange={(e) => setNewGroupMaxRounds(Number(e.target.value) || 4)}
                      title={zh ? "最大轮次熔断 (1-8)" : "Max Rounds (1-8)"}
                    />
                  </div>
                  {projects.length > 0 && (
                    <select
                      className="md-select"
                      value={newGroupProjectId}
                      onChange={(e) => setNewGroupProjectId(e.target.value)}
                    >
                      <option value="">{zh ? "绑定项目 (可选)" : "Project (optional)"}</option>
                      {projects.map((p) => (
                        <option key={p.id} value={p.id}>
                          {p.name}
                        </option>
                      ))}
                    </select>
                  )}
                  <button
                    type="submit"
                    className="md-btn sm primary"
                    disabled={busy || !client || !newGroupName.trim()}
                  >
                    {zh ? "创建群聊" : "Create Group"}
                  </button>
                </form>
              )}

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
                        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 6 }}>
                          <span className="muted" style={{ fontSize: 10.5 }}>
                            {g.topic || g.memberBotIds.map((id) => `@${id}`).join(", ")}
                          </span>
                          <button
                            type="button"
                            className="md-btn sm danger"
                            onClick={(e) => {
                              e.stopPropagation();
                              void handleDeleteGroup(g.id);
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
        </div>

        {/* Main Workspace Stage */}
        <div className="card bot-stage-card">
          <div className="card-head">
            <div>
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
                    ? `${selectedBot.role} · ${selectedBot.model || "default model"} · autoMemory=${selectedBot.autoMemory ? "ON" : "OFF"}`
                    : "—"
                  : selectedGroup
                  ? `${selectedGroup.routingMode} · maxRounds=${selectedGroup.maxRounds} · ${selectedGroup.topic || "multi-bot room"}`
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
                className={`md-btn sm ${workspaceTab === "studio" ? "primary" : ""}`}
                onClick={() => setWorkspaceTab("studio")}
              >
                {roomMode === "dm"
                  ? zh
                    ? "SOUL & MEMORY 工坊"
                    : "SOUL & MEMORY"
                  : zh
                  ? "群聊设置"
                  : "Group Settings"}
              </button>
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
                  {/* Room Controls */}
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
                          style={{ maxWidth: 220 }}
                          placeholder={selectedBot?.model || (zh ? "覆盖模型 (可选)" : "Override model")}
                          value={chatModelOverride}
                          onChange={(e) => setChatModelOverride(e.target.value)}
                        />
                      </div>
                    ) : (
                      <div className="bot-mention-bar">
                        <span className="muted" style={{ fontSize: 11 }}>
                          {zh ? "点选 @ 提及成员：" : "Mention:"}
                        </span>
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

                  {enabledProviders.length === 0 && (
                    <div className="empty-box" style={{ borderColor: "var(--warn)" }}>
                      {zh
                        ? "尚未配置启用的 LLM Provider。请先前往“HUD 与设置”添加 OpenAI / Anthropic 兼容节点，方可执行 Bot 对话。"
                        : "No enabled LLM Provider configured yet. Add an OpenAI/Anthropic provider in HUD & Settings first."}
                    </div>
                  )}

                  {/* Transcript Stream */}
                  <div className="bot-chat-scroll">
                    {messages.length === 0 && streamingList.length === 0 ? (
                      <div className="empty-box">
                        {roomMode === "dm"
                          ? zh
                            ? "发送第一条私聊消息给该 Bot；开启 autoMemory 时，Bot 回复中的 [MEMORY: ...] 将自动写入 MEMORY.md 并提交 Git 版本。"
                            : "Send a 1:1 DM to this bot. [MEMORY: ...] notes automatically commit to MEMORY.md."
                          : zh
                          ? "在多 Bot 群聊发送任务或 @成员（支持 @all、关键词智能路由与轮询协作，受 maxRounds 熔断保护）。"
                          : "Send a message or @mention bots in this room to start bounded multi-round collaboration."}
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
                                {m.roundNo > 0 && (
                                  <span className="md-pill">R{m.roundNo}</span>
                                )}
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

                              {m.senderKind === "bot" && (
                                <div className="bot-msg-actions">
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

                  {/* Composer */}
                  <div className="md-composer">
                    <div className="md-composer-input-row">
                      <textarea
                        className="md-textarea md-composer-textarea"
                        placeholder={
                          roomMode === "dm"
                            ? zh
                              ? `向 ${selectedBot?.name ?? "Bot"} 发送私聊指令（Enter 发送，Shift+Enter 换行）…`
                              : `Message ${selectedBot?.name ?? "Bot"} (Enter to send)…`
                            : zh
                            ? "向群聊发送议题，或用 @bot_id / @all 指定响应成员（Enter 发送）…"
                            : "Broadcast or @mention members in group (Enter to send)…"
                        }
                        value={composerText}
                        onChange={(e) => setComposerText(e.target.value)}
                        onKeyDown={(e) => {
                          if (e.key === "Enter" && !e.shiftKey) {
                            e.preventDefault();
                            void handleSendChat();
                          }
                        }}
                      />
                      <button
                        type="button"
                        className="md-btn primary"
                        disabled={busy || !client || !composerText.trim() || enabledProviders.length === 0}
                        onClick={() => void handleSendChat()}
                      >
                        {zh ? "发送" : "Send"}
                      </button>
                    </div>
                  </div>
                </>
              )}
            </div>
          )}

          {workspaceTab === "studio" && (
            roomMode === "dm" ? (
              !selectedBot ? (
                <div className="empty-box">
                  {zh ? "请从左侧选择一个 Bot" : "Select a bot from the roster."}
                </div>
              ) : (
                <>
                  <div className="card-head">
                    <div className="muted mono" style={{ fontSize: 11.5 }}>
                      {selectedBot.id} · {selectedBot.role}
                    </div>
                    <button
                      type="button"
                      className="md-btn sm primary"
                      disabled={busy || !client}
                      onClick={() => void handleSaveStudio()}
                    >
                      {busy ? "…" : zh ? "保存并记录版本" : "Save & Commit"}
                    </button>
                  </div>

                  <div className="form-grid">
                    <input
                      className="md-input"
                      value={editName}
                      onChange={(e) => setEditName(e.target.value)}
                      placeholder={zh ? "Bot 名称" : "Bot Name"}
                    />
                    <input
                      className="md-input"
                      value={editRole}
                      onChange={(e) => setEditRole(e.target.value)}
                      placeholder={zh ? "角色" : "Role"}
                    />
                    <select
                      className="md-select"
                      value={editProviderId}
                      onChange={(e) => setEditProviderId(e.target.value)}
                    >
                      <option value="">{zh ? "默认 Provider" : "Default Provider"}</option>
                      {enabledProviders.map((p) => (
                        <option key={p.id} value={p.id}>
                          {p.name} ({p.defaultModel})
                        </option>
                      ))}
                    </select>
                    <input
                      className="md-input mono"
                      list="bot-model-suggestions"
                      value={editModel}
                      onChange={(e) => setEditModel(e.target.value)}
                      placeholder={zh ? "模型名称 (可选)" : "Model (optional)"}
                    />
                    <select
                      className="md-select"
                      value={editReasoning}
                      onChange={(e) => setEditReasoning(e.target.value)}
                    >
                      <option value="">{zh ? "推理强度：默认" : "Reasoning: Default"}</option>
                      <option value="low">low</option>
                      <option value="medium">medium</option>
                      <option value="high">high</option>
                    </select>
                    <select
                      className="md-select"
                      value={editProjectId}
                      onChange={(e) => setEditProjectId(e.target.value)}
                    >
                      <option value="">{zh ? "默认项目上下文 (可选)" : "Default Project (optional)"}</option>
                      {projects.map((p) => (
                        <option key={p.id} value={p.id}>
                          {p.name}
                        </option>
                      ))}
                    </select>
                    <input
                      className="md-input"
                      value={editChannels}
                      onChange={(e) => setEditChannels(e.target.value)}
                      placeholder={zh ? "绑定 IM 渠道 (逗号分隔)" : "Channels"}
                    />
                    <label className="switch-row">
                      <span>{zh ? "启用 Bot" : "Enabled"}</span>
                      <input
                        type="checkbox"
                        checked={editEnabled}
                        onChange={(e) => setEditEnabled(e.target.checked)}
                      />
                    </label>
                    <label className="switch-row">
                      <span>{zh ? "自动提取 [MEMORY: ...]" : "Auto-Memory"}</span>
                      <input
                        type="checkbox"
                        checked={editAutoMemory}
                        onChange={(e) => setEditAutoMemory(e.target.checked)}
                      />
                    </label>
                  </div>

                  <div className="studio-md-split">
                    <label className="field-row">
                      <span className="mono" style={{ fontWeight: 600 }}>SOUL.md</span>
                      <textarea
                        className="md-textarea"
                        rows={8}
                        value={soulDraft}
                        onChange={(e) => setSoulDraft(e.target.value)}
                      />
                    </label>
                    <label className="field-row">
                      <span className="mono" style={{ fontWeight: 600 }}>MEMORY.md</span>
                      <textarea
                        className="md-textarea"
                        rows={8}
                        value={memoryDraft}
                        onChange={(e) => setMemoryDraft(e.target.value)}
                      />
                    </label>
                  </div>

                  <div className="card-head" style={{ marginTop: 4 }}>
                    <h3 className="card-title">
                      {zh ? "记忆变更时间线 (Git Memory Revisions)" : "Memory Revision History"}
                    </h3>
                    <span className="md-pill tabular-nums">{history.length}</span>
                  </div>
                  <div className="quota-grid" style={{ maxHeight: 220, overflowY: "auto" }}>
                    {history.length === 0 ? (
                      <div className="empty-box">
                        {zh ? "暂无记忆版本变更记录" : "No memory revisions recorded yet."}
                      </div>
                    ) : (
                      history.map((rev) => (
                        <div key={rev.id} className="session-card">
                          <div className="session-top">
                            <span className="mono" style={{ fontSize: 11.5, fontWeight: 600 }}>
                              {rev.file} · {rev.summary}
                            </span>
                            <div style={{ display: "flex", gap: 6 }}>
                              {rev.gitCommitOid && (
                                <span className="md-pill mono">{rev.gitCommitOid.slice(0, 7)}</span>
                              )}
                              <span className="muted tabular-nums" style={{ fontSize: 11 }}>
                                {fmtRelativeTime(rev.timestampMs, lang)}
                              </span>
                            </div>
                          </div>
                          <div className="muted mono" style={{ fontSize: 11 }}>
                            {rev.contentSnippet}
                          </div>
                        </div>
                      ))
                    )}
                  </div>
                </>
              )
            ) : !selectedGroup ? (
              <div className="empty-box">
                {zh ? "请先在左侧选择或创建一个群聊" : "Select or create a group first."}
              </div>
            ) : (
              <>
                <div className="card-head">
                  <div className="muted mono" style={{ fontSize: 11.5 }}>
                    {selectedGroup.id}
                  </div>
                  <button
                    type="button"
                    className="md-btn sm primary"
                    disabled={busy || !client}
                    onClick={() => void handleSaveGroupConfig()}
                  >
                    {busy ? "…" : zh ? "保存群聊配置" : "Save Group"}
                  </button>
                </div>
                <div className="form-grid">
                  <input
                    className="md-input"
                    value={editGroupName}
                    onChange={(e) => setEditGroupName(e.target.value)}
                    placeholder={zh ? "群名称" : "Group Name"}
                  />
                  <input
                    className="md-input"
                    value={editGroupTopic}
                    onChange={(e) => setEditGroupTopic(e.target.value)}
                    placeholder={zh ? "群议题" : "Topic"}
                  />
                  <select
                    className="md-select"
                    value={editGroupRoutingMode}
                    onChange={(e) => setEditGroupRoutingMode(e.target.value)}
                  >
                    <option value="mention-or-auto">mention-or-auto</option>
                    <option value="round-robin">round-robin</option>
                    <option value="mention-only">mention-only</option>
                  </select>
                  <input
                    className="md-input mono"
                    type="number"
                    min={1}
                    max={8}
                    value={editGroupMaxRounds}
                    onChange={(e) => setEditGroupMaxRounds(Number(e.target.value) || 4)}
                  />
                  <select
                    className="md-select"
                    value={editGroupProjectId}
                    onChange={(e) => setEditGroupProjectId(e.target.value)}
                  >
                    <option value="">{zh ? "默认关联项目 (可选)" : "Default Project"}</option>
                    {projects.map((p) => (
                      <option key={p.id} value={p.id}>
                        {p.name}
                      </option>
                    ))}
                  </select>
                </div>
                <div style={{ display: "grid", gap: 6 }}>
                  <strong style={{ fontSize: 12 }}>
                    {zh ? "群成员 Bot" : "Member Bots"} ({editGroupMembers.length})
                  </strong>
                  <div className="bot-member-checks">
                    {bots.map((b) => (
                      <label key={b.id} className="bot-member-check">
                        <input
                          type="checkbox"
                          checked={editGroupMembers.includes(b.id)}
                          onChange={() =>
                            toggleMemberSelection(editGroupMembers, setEditGroupMembers, b.id)
                          }
                        />
                        <span>{b.name} (@{b.id})</span>
                      </label>
                    ))}
                  </div>
                </div>
                {groupMemberBots.length > 0 && (
                  <div className="bot-mention-bar">
                    <span className="muted" style={{ fontSize: 11.5 }}>
                      {zh ? "快速打开成员工坊：" : "Edit member studio:"}
                    </span>
                    {groupMemberBots.map((m) => (
                      <button
                        key={m.id}
                        type="button"
                        className="md-btn sm"
                        onClick={() => {
                          setRoomMode("dm");
                          setSelectedBotId(m.id);
                          setWorkspaceTab("studio");
                        }}
                      >
                        {m.name} ↗
                      </button>
                    ))}
                  </div>
                )}
              </>
            )
          )}

          {workspaceTab === "automations" && (
            <>
              <form className="session-card" onSubmit={handleCreateRule}>
                <div className="card-head">
                  <strong style={{ fontSize: 12 }}>
                    {zh ? "新增 Cron / 周期自动化规则" : "New Cron / Interval Rule"}
                  </strong>
                  <button
                    type="submit"
                    className="md-btn sm primary"
                    disabled={busy || !client || !selectedBot || !ruleName.trim()}
                  >
                    {zh ? "创建规则" : "Add Rule"}
                  </button>
                </div>
                <input
                  className="md-input"
                  placeholder={zh ? "规则名称（如：每15分钟巡检记忆）" : "Rule name"}
                  value={ruleName}
                  onChange={(e) => setRuleName(e.target.value)}
                />
                <div className="form-grid">
                  <input
                    className="md-input mono"
                    placeholder="*/15 * * * * or @every 300s"
                    value={ruleSchedule}
                    onChange={(e) => setRuleSchedule(e.target.value)}
                  />
                  <select
                    className="md-select"
                    value={ruleActionKind}
                    onChange={(e) => setRuleActionKind(e.target.value)}
                  >
                    <option value="look_around_readonly">look_around_readonly</option>
                    <option value="memory_consolidate">memory_consolidate</option>
                    <option value="notify_digest">notify_digest</option>
                  </select>
                </div>
                <input
                  className="md-input mono"
                  placeholder={
                    zh
                      ? "--precheck Shell 命令（非零退出则静默跳过，零 Token 消耗）"
                      : "--precheck shell cmd (non-zero skips without LLM)"
                  }
                  value={rulePrecheck}
                  onChange={(e) => setRulePrecheck(e.target.value)}
                />
                {projects.length > 0 && (
                  <select
                    className="md-select"
                    value={ruleProjectId}
                    onChange={(e) => setRuleProjectId(e.target.value)}
                  >
                    <option value="">{zh ? "目标项目 (可选)" : "Target project (optional)"}</option>
                    {projects.map((p) => (
                      <option key={p.id} value={p.id}>
                        {p.name}
                      </option>
                    ))}
                  </select>
                )}
              </form>

              <div className="quota-grid">
                {botRules.length === 0 ? (
                  <div className="empty-box">
                    {zh ? "暂无自动化规则" : "No automation rules yet."}
                  </div>
                ) : (
                  botRules.map((rule) => (
                    <div key={rule.id} className="session-card">
                      <div className="session-top">
                        <strong style={{ fontSize: 12.5 }}>{rule.name}</strong>
                        <div style={{ display: "flex", gap: 6 }}>
                          <span className="md-pill mono">{rule.schedule}</span>
                          {rule.lastStatus && (
                            <span
                              className={`md-pill ${
                                rule.lastStatus === "ok"
                                  ? "ok"
                                  : rule.lastStatus === "skipped_precheck"
                                  ? "warn"
                                  : "bad"
                              }`}
                            >
                              {rule.lastStatus}
                            </span>
                          )}
                        </div>
                      </div>
                      <div className="session-meta mono">
                        <span>{rule.actionKind}</span>
                        {rule.precheckCmd && <span>· --precheck: {rule.precheckCmd}</span>}
                      </div>
                      {rule.lastOutput && (
                        <div className="muted mono" style={{ fontSize: 11 }}>
                          {rule.lastOutput}
                        </div>
                      )}
                      <div style={{ display: "flex", gap: 6 }}>
                        <button
                          type="button"
                          className="md-btn sm primary"
                          disabled={busy || !client}
                          onClick={async () => {
                            if (!client) return;
                            setBusy(true);
                            try {
                              const res = await client.runAutomationNow(rule.id);
                              onNotice(`Rule ${rule.name}: ${res.run.status}`);
                              await loadAll();
                            } catch (err) {
                              onNotice(err instanceof Error ? err.message : String(err));
                            } finally {
                              setBusy(false);
                            }
                          }}
                        >
                          {zh ? "立即运行 (Run Now)" : "Run Now"}
                        </button>
                        <button
                          type="button"
                          className="md-btn sm danger"
                          disabled={busy || !client}
                          onClick={async () => {
                            if (!client) return;
                            setBusy(true);
                            try {
                              await client.deleteAutomation(rule.id);
                              await loadAll();
                            } catch (err) {
                              onNotice(err instanceof Error ? err.message : String(err));
                            } finally {
                              setBusy(false);
                            }
                          }}
                        >
                          {zh ? "删除" : "Delete"}
                        </button>
                      </div>
                    </div>
                  ))
                )}
              </div>

              <div className="card-head" style={{ marginTop: 4 }}>
                <h3 className="card-title">{zh ? "最近执行日志" : "Run Logs"}</h3>
                <span className="md-pill tabular-nums">{botRuns.length}</span>
              </div>
              <div className="quota-grid" style={{ maxHeight: 190, overflowY: "auto" }}>
                {botRuns.length === 0 ? (
                  <div className="empty-box">{zh ? "暂无执行记录" : "No run logs yet."}</div>
                ) : (
                  botRuns.slice(0, 12).map((rl) => (
                    <div key={rl.id} className="switch-row">
                      <div style={{ minWidth: 0 }}>
                        <div className="mono" style={{ fontSize: 11, fontWeight: 600 }}>
                          {rl.ruleId} · {rl.status}
                        </div>
                        <div className="muted mono" style={{ fontSize: 10.5 }}>
                          {rl.output}
                        </div>
                      </div>
                      <span className="muted tabular-nums" style={{ fontSize: 10.5 }}>
                        {fmtRelativeTime(rl.ranAt, lang)}
                      </span>
                    </div>
                  ))
                )}
              </div>
            </>
          )}

          {workspaceTab === "im" && (
            client ? (
              <ImBotPanel client={client} lang={lang} asks={asks} onStatusMessage={onNotice} />
            ) : (
              <div className="empty-box">
                {zh ? "尚未连接守护进程" : "Daemon disconnected"}
              </div>
            )
          )}
        </div>
      </div>

      <datalist id="bot-model-suggestions">
        {llmModelSuggestions.map((m) => (
          <option key={m} value={m} />
        ))}
      </datalist>
    </div>
  );
};
