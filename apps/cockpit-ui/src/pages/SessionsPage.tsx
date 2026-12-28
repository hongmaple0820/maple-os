import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import type {
  ChatTurnRecord,
  DecisionAction,
  LlmProviderRecord,
  ProjectRecord,
  SessionTranscriptPayload,
} from "../contracts/types";
import type {
  HudSnapshotPayload,
  InstalledRuntimeInfo,
  KernelAttentionEntry,
  ModelCatalogGroup,
  ScannedSessionItem,
  SessionAttachmentRecord,
  SessionLineageInfo,
} from "../lib/apiTypes";
import { DeckClient } from "../lib/client";
import {
  fmtClientLabel,
  fmtRelativeTime,
  phaseBadgeClass,
} from "../lib/format";
import { t, type Lang } from "../lib/i18n";
import { jumpToSessionWindow } from "../lib/tauriBridge";
import type { SessionStreamEvent } from "../lib/useCockpitData";
import { CollapsibleToolPill } from "../components/CollapsibleToolPill";
import { FilePreviewer } from "../components/FilePreviewer";
import { HudApprovalCard } from "../components/HudApprovalCard";
import { SessionGatewayToolsDrawer } from "../components/SessionGatewayToolsDrawer";
import { SessionInspectorDrawer } from "../components/SessionInspectorDrawer";
import { SessionListRail } from "../components/SessionListRail";
import { SlideDrawer } from "../components/SlideDrawer";
import { WorkbenchPanel } from "../components/WorkbenchPanel";

interface SessionsPageProps {
  client: DeckClient | null;
  lang: Lang;
  snapshot: HudSnapshotPayload | null;
  projects: ProjectRecord[];
  modelCatalog: ModelCatalogGroup[];
  installedRuntimes: InstalledRuntimeInfo[];
  llmProviders: LlmProviderRecord[];
  subscribeSessionStream: (listener: (ev: SessionStreamEvent) => void) => () => void;
  onDecideAsk: (
    askId: string,
    fenceToken: number,
    action: DecisionAction,
    answerText?: string
  ) => Promise<void>;
  attentionEntries?: KernelAttentionEntry[];
  onAckAttention?: (id: string, expectedRevision?: number) => Promise<void>;
  onResolveAttention?: (
    id: string,
    resolution?: unknown,
    expectedRevision?: number
  ) => Promise<void>;
  onDismissAttention?: (id: string, expectedRevision?: number) => Promise<void>;
  initialSessionId?: string | null;
  embedded?: boolean;
  externalMode?: WorkspaceMode;
  onModeChange?: (mode: WorkspaceMode) => void;
  externalInspectorOpen?: boolean;
  onInspectorOpenChange?: (open: boolean) => void;
  highlightedAskId?: string | null;
  openNewSessionRequest?: { nonce: number; projectPath?: string } | null;
  onSessionCreated?: (sessionId: string) => void;
  onRefresh: () => Promise<void>;
  onNotice: (msg: string) => void;
}

type WorkspaceMode = "chat" | "pty" | "files" | "workbench" | "tools";

const PAGE_LIMIT = 50;
const DAY_MS = 86_400_000;

export const SessionsPage: React.FC<SessionsPageProps> = ({
  client,
  lang,
  snapshot,
  projects,
  modelCatalog,
  installedRuntimes,
  llmProviders,
  subscribeSessionStream,
  onDecideAsk,
  attentionEntries = [],
  onAckAttention,
  onResolveAttention,
  onDismissAttention,
  initialSessionId,
  embedded = false,
  externalMode,
  onModeChange,
  externalInspectorOpen,
  onInspectorOpenChange,
  highlightedAskId = null,
  openNewSessionRequest = null,
  onSessionCreated,
  onRefresh,
  onNotice,
}) => {
  const zh = lang === "zh";
  const [railCollapsed, setRailCollapsed] = useState(false);
  const [localInspectorOpen, setLocalInspectorOpen] = useState(!embedded);
  const inspectorOpen =
    externalInspectorOpen !== undefined ? externalInspectorOpen : localInspectorOpen;
  const setInspectorOpen = (next: boolean | ((prev: boolean) => boolean)) => {
    const resolved = typeof next === "function" ? next(inspectorOpen) : next;
    setLocalInspectorOpen(resolved);
    onInspectorOpenChange?.(resolved);
  };
  const [busyLifecycle, setBusyLifecycle] = useState(false);
  const [lineage, setLineage] = useState<SessionLineageInfo | null>(null);
  const [sessionAttachments, setSessionAttachments] = useState<SessionAttachmentRecord[]>([]);
  const [searchQuery, setSearchQuery] = useState("");
  const [clientFilter, setClientFilter] = useState("all");
  const [activeOnly, setActiveOnly] = useState(false);
  const [limit, setLimit] = useState(PAGE_LIMIT);
  const [searchResults, setSearchResults] = useState<ScannedSessionItem[]>([]);
  const [totalCount, setTotalCount] = useState(0);
  const [selectedId, setSelectedId] = useState<string>(initialSessionId ?? "");
  const [localMode, setLocalMode] = useState<WorkspaceMode>("chat");
  const mode = externalMode ?? localMode;
  const setMode = (next: WorkspaceMode) => {
    setLocalMode(next);
    onModeChange?.(next);
  };
  const [openGroups, setOpenGroups] = useState({
    active: true,
    recent: true,
    archive: false,
  });

  // New Session / CLI launcher state
  const [showNewForm, setShowNewForm] = useState(false);
  const [newRuntime, setNewRuntime] = useState("llm");
  const [newProviderId, setNewProviderId] = useState("");
  const [newModel, setNewModel] = useState("");
  const [newEffort, setNewEffort] = useState("");
  const [newTitle, setNewTitle] = useState("");
  const [newProjectPath, setNewProjectPath] = useState("");
  const [newPrompt, setNewPrompt] = useState("");
  const [creatingSession, setCreatingSession] = useState(false);

  // Transcript & Streaming Chat state
  const [transcript, setTranscript] = useState<SessionTranscriptPayload | null>(null);
  const [loadingTranscript, setLoadingTranscript] = useState(false);
  const [streamingState, setStreamingState] = useState<{
    sessionId: string;
    turnId: string;
    content: string;
    reasoning: string;
    error?: string;
  } | null>(null);
  const [chatDraft, setChatDraft] = useState("");
  const [attachmentInput, setAttachmentInput] = useState("");
  const [attachments, setAttachments] = useState<string[]>([]);
  const [sendingChat, setSendingChat] = useState(false);
  const [askDrafts, setAskDrafts] = useState<Record<string, string>>({});

  // Native PTY state
  const [sessionPtyId, setSessionPtyId] = useState<string | null>(null);
  const [ptyCwd, setPtyCwd] = useState<string>("");
  const [openingPty, setOpeningPty] = useState(false);
  const termContainerRef = useRef<HTMLDivElement | null>(null);
  const wsRef = useRef<WebSocket | null>(null);
  const termRef = useRef<Terminal | null>(null);
  const byteOffsetRef = useRef<number>(0);
  const chatEndRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (initialSessionId) setSelectedId(initialSessionId);
  }, [initialSessionId]);

  useEffect(() => {
    if (!openNewSessionRequest) return;
    if (openNewSessionRequest.projectPath) {
      setNewProjectPath(openNewSessionRequest.projectPath);
    }
    setShowNewForm(true);
  }, [openNewSessionRequest]);

  useEffect(() => {
    if (!newProviderId && llmProviders.length > 0) {
      const enabled = llmProviders.find((p) => p.enabled) ?? llmProviders[0];
      if (enabled) setNewProviderId(enabled.id);
    }
  }, [llmProviders, newProviderId]);

  useEffect(() => {
    if (!newProjectPath && projects.length > 0) {
      setNewProjectPath(projects[0].rootPath);
    }
  }, [projects, newProjectPath]);

  const fetchSessions = useCallback(async () => {
    if (!client) return;
    try {
      const res = await client.searchSessions({
        q: searchQuery,
        activeOnly,
        limit,
        offset: 0,
      });
      setSearchResults(res.sessions);
      setTotalCount(res.total);
    } catch {
      const fallback = snapshot?.state.sessions ?? [];
      const needle = searchQuery.trim().toLowerCase();
      const filtered = fallback.filter((s) => {
        if (activeOnly && s.phase !== "running" && s.phase !== "waiting") return false;
        if (!needle) return true;
        return (
          s.title.toLowerCase().includes(needle) ||
          s.projectPath.toLowerCase().includes(needle) ||
          s.client.toLowerCase().includes(needle)
        );
      });
      setSearchResults(
        filtered.slice(0, limit).map((u) => ({
          id: u.id,
          environmentId: u.environmentId,
          hostLabel: u.hostLabel,
          client: u.client,
          originMode: u.originMode,
          projectPath: u.projectPath,
          worktreePath: u.worktreePath,
          title: u.title,
          phase: u.phase,
          source: u.source,
          unknown: u.unknown,
          lastSeq: u.lastSeq,
          updatedAt: u.updatedAt,
          reason: "snapshot-fallback",
          mtimeMs: u.updatedAt,
          reachable: true,
        }))
      );
      setTotalCount(filtered.length);
    }
  }, [client, searchQuery, activeOnly, limit, snapshot]);

  useEffect(() => {
    const timer = setTimeout(() => {
      void fetchSessions();
    }, 150);
    return () => clearTimeout(timer);
  }, [fetchSessions]);

  const filteredResults = useMemo(() => {
    if (clientFilter === "all") return searchResults;
    return searchResults.filter((s) => s.client.toLowerCase() === clientFilter);
  }, [searchResults, clientFilter]);

  const activeSession = useMemo(() => {
    if (filteredResults.length === 0) return null;
    return filteredResults.find((s) => s.id === selectedId) ?? filteredResults[0];
  }, [filteredResults, selectedId]);

  useEffect(() => {
    if (!selectedId && activeSession) {
      setSelectedId(activeSession.id);
    }
  }, [activeSession, selectedId]);

  const loadTranscript = useCallback(
    async (sid: string) => {
      if (!client || !sid) return;
      setLoadingTranscript(true);
      try {
        const res = await client.getSessionTranscript(sid);
        setTranscript(res.transcript);
        setLineage(res.lineage ?? null);
        setSessionAttachments(res.attachments ?? []);
        if (res.transcript.ptyId) {
          setSessionPtyId(res.transcript.ptyId);
        }
      } catch (err) {
        onNotice(err instanceof Error ? err.message : String(err));
      } finally {
        setLoadingTranscript(false);
      }
    },
    [client, onNotice]
  );

  useEffect(() => {
    if (!activeSession) {
      setTranscript(null);
      setLineage(null);
      setSessionAttachments([]);
      return;
    }
    setSessionPtyId(null);
    setStreamingState(null);
    void loadTranscript(activeSession.id);
  }, [activeSession?.id, loadTranscript]);

  // Real-time token streaming subscription
  useEffect(() => {
    return subscribeSessionStream((ev) => {
      if (!activeSession || ev.sessionId !== activeSession.id) return;
      if (ev.event === "delta") {
        setStreamingState((prev) => ({
          sessionId: ev.sessionId,
          turnId: ev.turnId,
          content:
            (prev && prev.turnId === ev.turnId ? prev.content : "") + (ev.delta ?? ""),
          reasoning:
            (prev && prev.turnId === ev.turnId ? prev.reasoning : "") +
            (ev.reasoningDelta ?? ""),
        }));
      } else if (ev.event === "done") {
        setStreamingState(null);
        void loadTranscript(ev.sessionId);
        void fetchSessions();
      } else if (ev.event === "error") {
        setStreamingState({
          sessionId: ev.sessionId,
          turnId: ev.turnId,
          content: "",
          reasoning: "",
          error: ev.error ?? "Streaming error",
        });
        void loadTranscript(ev.sessionId);
      }
    });
  }, [activeSession?.id, subscribeSessionStream, loadTranscript, fetchSessions]);

  useEffect(() => {
    chatEndRef.current?.scrollIntoView({ behavior: "smooth" });
  }, [transcript?.turns.length, streamingState?.content]);

  // Open or ensure Native PTY for active session when switching to PTY tab
  const ensureSessionPty = useCallback(
    async (sid: string) => {
      if (!client) return;
      setOpeningPty(true);
      try {
        const res = await client.openSessionPty(sid);
        byteOffsetRef.current = 0;
        setSessionPtyId(res.ptyId);
        setPtyCwd(res.cwd);
      } catch (err) {
        onNotice(err instanceof Error ? err.message : String(err));
      } finally {
        setOpeningPty(false);
      }
    },
    [client, onNotice]
  );

  useEffect(() => {
    if (mode === "pty" && activeSession && !sessionPtyId && !openingPty) {
      void ensureSessionPty(activeSession.id);
    }
  }, [mode, activeSession?.id, sessionPtyId, openingPty, ensureSessionPty]);

  // Mount xterm.js + ResizeObserver on Native PTY tab
  useEffect(() => {
    if (mode !== "pty" || !client || !sessionPtyId || !termContainerRef.current) return;
    const container = termContainerRef.current;
    const term = new Terminal({
      cursorBlink: true,
      fontSize: 12.5,
      fontFamily: "var(--mono)",
      theme: {
        background: "#0d1016",
        foreground: "#edf1f7",
        cursor: "#38bdf8",
      },
    });
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.open(container);
    fit.fit();
    termRef.current = term;

    const ws = new WebSocket(client.ptyWsUrl(sessionPtyId, byteOffsetRef.current));
    ws.binaryType = "arraybuffer";
    wsRef.current = ws;

    ws.onmessage = (ev) => {
      if (ev.data instanceof ArrayBuffer) {
        byteOffsetRef.current += ev.data.byteLength;
        term.write(new Uint8Array(ev.data));
      } else if (typeof ev.data === "string") {
        byteOffsetRef.current += ev.data.length;
        term.write(ev.data);
      }
    };

    const dispData = term.onData((data) => {
      if (ws.readyState === WebSocket.OPEN) {
        ws.send(data);
      }
    });

    const dispResize = term.onResize(({ cols, rows }) => {
      if (ws.readyState === WebSocket.OPEN) {
        ws.send(JSON.stringify({ type: "resize", cols, rows }));
      }
      void client.resizePty(sessionPtyId, cols, rows).catch(() => {});
    });

    const observer = new ResizeObserver(() => {
      try {
        fit.fit();
      } catch {
        // ignore layout jitter during teardown
      }
    });
    observer.observe(container);

    return () => {
      observer.disconnect();
      dispData.dispose();
      dispResize.dispose();
      ws.close();
      term.dispose();
      wsRef.current = null;
      termRef.current = null;
    };
  }, [mode, client, sessionPtyId]);

  const sendQuickPtyKey = (seq: string) => {
    const ws = wsRef.current;
    if (ws && ws.readyState === WebSocket.OPEN) {
      ws.send(seq);
      termRef.current?.focus();
    }
  };

  const handleRespawnPty = async () => {
    if (!client || !activeSession) return;
    if (sessionPtyId) {
      await client.killPty(sessionPtyId).catch(() => {});
      setSessionPtyId(null);
    }
    await ensureSessionPty(activeSession.id);
  };

  const grouped = useMemo(() => {
    const now = Date.now();
    const active: ScannedSessionItem[] = [];
    const recent: ScannedSessionItem[] = [];
    const archive: ScannedSessionItem[] = [];
    for (const s of filteredResults) {
      if (s.phase === "running" || s.phase === "waiting") {
        active.push(s);
      } else if (now - s.updatedAt <= DAY_MS) {
        recent.push(s);
      } else {
        archive.push(s);
      }
    }
    return { active, recent, archive };
  }, [filteredResults]);

  const asksBySession = useMemo(() => {
    const map = new Map<string, NonNullable<HudSnapshotPayload["asks"]>>();
    for (const a of snapshot?.asks ?? []) {
      const list = map.get(a.sessionId) ?? [];
      list.push(a);
      map.set(a.sessionId, list);
    }
    return map;
  }, [snapshot?.asks]);

  const handleCreateSession = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!client) return;
    setCreatingSession(true);
    try {
      const runtimeVal = newRuntime.startsWith("llm:") ? "llm" : newRuntime;
      const provId = newRuntime.startsWith("llm:")
        ? newRuntime.slice(4)
        : newRuntime === "llm"
          ? newProviderId || undefined
          : undefined;
      const res = await client.createSession({
        title: newTitle.trim() || undefined,
        projectPath: newProjectPath.trim() || undefined,
        runtime: runtimeVal,
        providerId: provId,
        model: newModel.trim() || undefined,
        reasoningEffort: newEffort.trim() || undefined,
        initialPrompt: newPrompt.trim() || undefined,
      });
      setShowNewForm(false);
      setNewTitle("");
      setNewPrompt("");
      await fetchSessions();
      await onRefresh();
      setSelectedId(res.session.id);
      setMode("chat");
      onSessionCreated?.(res.session.id);
      onNotice(zh ? `已创建会话：${res.session.title}` : `Session created: ${res.session.title}`);
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setCreatingSession(false);
    }
  };

  const handleSendChat = async () => {
    if (!client || !activeSession) return;
    const text = chatDraft.trim();
    if (!text) return;
    setSendingChat(true);
    try {
      const res = await client.sendSessionChat(activeSession.id, {
        text,
        attachments: attachments.length > 0 ? attachments : undefined,
      });
      setChatDraft("");
      setAttachments([]);
      setStreamingState({
        sessionId: activeSession.id,
        turnId: res.turnId,
        content: "",
        reasoning: "",
      });
      await loadTranscript(activeSession.id);
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setSendingChat(false);
    }
  };

  const handleSwitchModel = async (combinedValue: string) => {
    if (!client || !activeSession) return;
    // format: "<providerId>::<model>" or "::<model>"
    const sep = combinedValue.indexOf("::");
    const providerId = sep >= 0 ? combinedValue.slice(0, sep) || null : null;
    const model = sep >= 0 ? combinedValue.slice(sep + 2) || null : combinedValue || null;
    try {
      await client.setSessionModel(activeSession.id, {
        model,
        providerId,
        reasoningEffort: transcript?.reasoningEffort ?? null,
      });
      await loadTranscript(activeSession.id);
      onNotice(
        zh
          ? `模型已切换为 ${model ?? "默认"}`
          : `Model switched to ${model ?? "default"}`
      );
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    }
  };

  const handleSwitchReasoning = async (effort: string) => {
    if (!client || !activeSession) return;
    try {
      await client.setSessionModel(activeSession.id, {
        model: transcript?.model ?? null,
        providerId: transcript?.providerId ?? null,
        reasoningEffort: effort || null,
      });
      await loadTranscript(activeSession.id);
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    }
  };

  const toggleGroup = (key: "active" | "recent" | "archive") =>
    setOpenGroups((prev) => ({ ...prev, [key]: !prev[key] }));

  const handleRenameSession = async (newTitle: string, worktreePath: string) => {
    if (!client || !activeSession) return;
    setBusyLifecycle(true);
    try {
      await client.updateSession(activeSession.id, {
        title: newTitle,
        worktreePath,
      });
      await fetchSessions();
      await loadTranscript(activeSession.id);
      await onRefresh();
      onNotice(zh ? `会话元数据已更新：${newTitle}` : `Session updated: ${newTitle}`);
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setBusyLifecycle(false);
    }
  };

  const handleToggleArchive = async (archived: boolean) => {
    if (!client || !activeSession) return;
    setBusyLifecycle(true);
    try {
      const res = await client.updateSession(activeSession.id, { archived });
      setLineage(res.lineage ?? { archived });
      await fetchSessions();
      onNotice(
        archived
          ? zh ? "会话已归档" : "Session archived"
          : zh ? "已取消归档" : "Session unarchived"
      );
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setBusyLifecycle(false);
    }
  };

  const handleForkSession = async (title?: string, fromTurnId?: string) => {
    if (!client || !activeSession) return;
    setBusyLifecycle(true);
    try {
      const res = await client.forkSession(activeSession.id, {
        title,
        fromTurnId,
      });
      await fetchSessions();
      await onRefresh();
      setSelectedId(res.session.id);
      setMode("chat");
      onNotice(
        zh
          ? `已分叉新会话（继承 ${res.copiedTurns} 轮 / ${res.copiedAttachments} 附件）`
          : `Forked session (${res.copiedTurns} turns / ${res.copiedAttachments} attachments)`
      );
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setBusyLifecycle(false);
    }
  };

  const handleDeleteSession = async () => {
    if (!client || !activeSession) return;
    setBusyLifecycle(true);
    try {
      const targetTitle = activeSession.title;
      await client.deleteSession(activeSession.id);
      setSelectedId("");
      setTranscript(null);
      setLineage(null);
      setSessionAttachments([]);
      await fetchSessions();
      await onRefresh();
      onNotice(zh ? `已删除会话：${targetTitle}` : `Deleted session: ${targetTitle}`);
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setBusyLifecycle(false);
    }
  };

  const handleUploadAttachmentFile = async (file: File) => {
    if (!client || !activeSession) return;
    if (file.size > 4 * 1024 * 1024) {
      onNotice(zh ? "附件不能超过 4 MB" : "Attachment exceeds 4 MB limit");
      return;
    }
    try {
      const dataUrl = await new Promise<string>((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => resolve(String(reader.result ?? ""));
        reader.onerror = () => reject(new Error("Failed to read file"));
        reader.readAsDataURL(file);
      });
      const commaIdx = dataUrl.indexOf(",");
      const b64 = commaIdx >= 0 ? dataUrl.slice(commaIdx + 1) : dataUrl;
      await client.addSessionAttachment(activeSession.id, {
        name: file.name,
        mimeType: file.type || "application/octet-stream",
        contentBase64: b64,
      });
      await loadTranscript(activeSession.id);
      onNotice(zh ? `已上传附件：${file.name}` : `Uploaded attachment: ${file.name}`);
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    }
  };

  const handleDeleteAttachment = async (attId: string) => {
    if (!client || !activeSession) return;
    try {
      await client.deleteSessionAttachment(activeSession.id, attId);
      await loadTranscript(activeSession.id);
      onNotice(zh ? "已移除会话附件" : "Attachment removed");
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    }
  };

  const renderTurn = (turn: ChatTurnRecord) => {
    const isUser = turn.role === "user";
    const isSystem = turn.role === "system";
    return (
      <div
        key={turn.id}
        className={`md-chat-turn ${isUser ? "is-user" : isSystem ? "is-system" : "is-assistant"}`}
      >
        <div className="md-chat-turn-head">
          <span className="md-pill">{turn.role}</span>
          {turn.model && <span className="mono muted">{turn.model}</span>}
          {(turn.tokensIn != null || turn.tokensOut != null) && (
            <span className="mono muted">
              {turn.tokensIn ?? 0}↓ / {turn.tokensOut ?? 0}↑
            </span>
          )}
          <span className="muted" style={{ marginLeft: "auto" }}>
            {fmtRelativeTime(turn.createdAt, lang)}
          </span>
          <button
            type="button"
            className="hud-approval-toggle"
            disabled={busyLifecycle}
            title={zh ? "从本回合派生分叉会话" : "Fork session from this turn"}
            onClick={() => void handleForkSession(`${activeSession?.title ?? "Session"} (Fork)`, turn.id)}
          >
            {zh ? "⑂ 分叉" : "⑂ Fork"}
          </button>
        </div>

        {turn.reasoning && (
          <details className="md-chat-details">
            <summary>{zh ? "思考过程 (Reasoning)" : "Reasoning"}</summary>
            <pre className="md-chat-pre">{turn.reasoning}</pre>
          </details>
        )}

        {turn.toolCalls && turn.toolCalls.length > 0 && (
          <CollapsibleToolPill toolCalls={turn.toolCalls} lang={lang} />
        )}

        {turn.content && <div className="md-chat-body">{turn.content}</div>}
      </div>
    );
  };

  const activeAsks = activeSession ? asksBySession.get(activeSession.id) ?? [] : [];
  const activeAttentionEntries = activeSession
    ? attentionEntries.filter((e) => e.sessionId === activeSession.id)
    : [];
  const currentModelSelectVal = `${transcript?.providerId ?? ""}::${transcript?.model ?? ""}`;
  const isMtime = activeSession?.source.kind === "mtime";
  const canJumpWindow = Boolean(
    activeSession &&
      activeSession.originMode !== "managed-deck" &&
      activeSession.environmentId === snapshot?.state.environmentId
  );

  return (
    <section
      className={`session-workspace${embedded ? " is-embedded" : ""}${railCollapsed ? " rail-collapsed" : ""}${
        !inspectorOpen || !activeSession ? " inspector-collapsed" : ""
      }`}
    >
      {!embedded && (
      <SessionListRail
        lang={lang}
        railCollapsed={railCollapsed}
        onToggleCollapse={() => setRailCollapsed((v) => !v)}
        searchQuery={searchQuery}
        onSearchQueryChange={(q) => {
          setLimit(PAGE_LIMIT);
          setSearchQuery(q);
        }}
        clientFilter={clientFilter}
        onClientFilterChange={setClientFilter}
        activeOnly={activeOnly}
        onActiveOnlyChange={(checked) => {
          setLimit(PAGE_LIMIT);
          setActiveOnly(checked);
        }}
        showNewForm={showNewForm}
        onToggleNewForm={() => setShowNewForm((v) => !v)}
        newDraft={{
          runtime: newRuntime,
          providerId: newProviderId,
          model: newModel,
          effort: newEffort,
          title: newTitle,
          projectPath: newProjectPath,
          prompt: newPrompt,
        }}
        onNewDraftChange={(patch) => {
          if (patch.runtime !== undefined) setNewRuntime(patch.runtime);
          if (patch.providerId !== undefined) setNewProviderId(patch.providerId);
          if (patch.model !== undefined) setNewModel(patch.model);
          if (patch.effort !== undefined) setNewEffort(patch.effort);
          if (patch.title !== undefined) setNewTitle(patch.title);
          if (patch.projectPath !== undefined) setNewProjectPath(patch.projectPath);
          if (patch.prompt !== undefined) setNewPrompt(patch.prompt);
        }}
        creatingSession={creatingSession}
        onCreateSession={(e) => void handleCreateSession(e)}
        llmProviders={llmProviders}
        installedRuntimes={installedRuntimes}
        grouped={grouped}
        openGroups={openGroups}
        onToggleGroup={toggleGroup}
        filteredCount={filteredResults.length}
        totalCount={totalCount}
        activeSessionId={activeSession?.id ?? null}
        asksBySession={asksBySession}
        onSelectSession={setSelectedId}
        onLoadMore={() => setLimit((n) => n + PAGE_LIMIT)}
      />
      )}

      {embedded && (
        <SlideDrawer
          open={showNewForm}
          title={zh ? "新建 Agent 会话 / 启动 CLI" : "New Agent Session / Launch CLI"}
          subtitle={zh ? "支持自研原生内核、OpenAI/Anthropic Provider 或本地编码 CLI" : "Native kernel, LLM provider, or local coding CLI"}
          width={440}
          testId="embedded-new-session-drawer"
          onClose={() => setShowNewForm(false)}
        >
          <form onSubmit={(e) => void handleCreateSession(e)} style={{ display: "grid", gap: 10 }}>
            <label className="form-field">
              <span>{zh ? "执行引擎 / Agent 平台" : "Runtime / Agent Platform"}</span>
              <select
                className="select"
                value={newRuntime}
                onChange={(e) => setNewRuntime(e.target.value)}
              >
                <option value="llm">{zh ? "MapleOS 原生对话 / 自研内核" : "MapleOS Native Kernel / LLM"}</option>
                {llmProviders.filter((p) => p.enabled).map((p) => (
                  <option key={p.id} value={`llm:${p.id}`}>
                    Provider: {p.name} ({p.defaultModel})
                  </option>
                ))}
                {installedRuntimes.map((rt) => (
                  <option key={rt.id} value={rt.id} disabled={!rt.installed}>
                    CLI: {rt.label} {rt.installed ? "" : zh ? "(未安装)" : "(missing)"}
                  </option>
                ))}
              </select>
            </label>
            <label className="form-field">
              <span>{zh ? "会话标题（可选）" : "Session Title (optional)"}</span>
              <input
                className="input"
                value={newTitle}
                onChange={(e) => setNewTitle(e.target.value)}
                placeholder={zh ? "例如：重构导航壳层" : "e.g. Refactor navigation shell"}
              />
            </label>
            <label className="form-field">
              <span>{zh ? "工作区目录" : "Project Workspace Path"}</span>
              <input
                className="input mono"
                value={newProjectPath}
                onChange={(e) => setNewProjectPath(e.target.value)}
                placeholder="E:\project\..."
              />
            </label>
            <label className="form-field">
              <span>{zh ? "模型覆写（可选）" : "Model Override (optional)"}</span>
              <input
                className="input mono"
                value={newModel}
                onChange={(e) => setNewModel(e.target.value)}
                placeholder={zh ? "留空则使用默认模型" : "Leave blank for default"}
              />
            </label>
            <label className="form-field">
              <span>{zh ? "首轮任务指令（可选）" : "Initial Prompt (optional)"}</span>
              <textarea
                className="input"
                rows={3}
                value={newPrompt}
                onChange={(e) => setNewPrompt(e.target.value)}
                placeholder={zh ? "描述你想让 Agent 立刻开始做的事…" : "Describe what the agent should start working on…"}
              />
            </label>
            <div style={{ display: "flex", justifyContent: "flex-end", gap: 8, marginTop: 6 }}>
              <button type="button" className="md-btn" onClick={() => setShowNewForm(false)}>
                {zh ? "取消" : "Cancel"}
              </button>
              <button type="submit" className="md-btn primary" disabled={creatingSession}>
                {creatingSession ? (zh ? "创建中…" : "Creating…") : zh ? "立即创建" : "Create Session"}
              </button>
            </div>
          </form>
        </SlideDrawer>
      )}

      <div className="card session-main">
        {!activeSession ? (
          <div className="empty-box">
            <strong>{t(lang, "noSessions")}</strong>
            <p className="muted" style={{ marginTop: 6 }}>
              {zh
                ? "点击左侧“+ 新建对话 / 启动 CLI”创建一个原生 LLM 对话或本地 CLI 会话。"
                : "Click '+ New Chat / Launch CLI' on the left to start a native LLM or local CLI session."}
            </p>
          </div>
        ) : (
          <div className="md-session-shell">
            <header className="md-session-header">
              <div style={{ minWidth: 0, flex: 1 }}>
                <div style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap" }}>
                  <h2 className="card-title" style={{ margin: 0 }}>
                    {activeSession.title}
                  </h2>
                  <span className="md-pill">{fmtClientLabel(activeSession.client)}</span>
                  <span className={phaseBadgeClass(activeSession.phase)}>
                    {activeSession.phase}
                  </span>
                  <span className="md-pill">
                    {activeSession.originMode === "managed-deck"
                      ? zh
                        ? "MapleOS 托管"
                        : "Managed"
                      : zh
                        ? "外部挂载"
                        : "External"}
                  </span>
                  <span className="mono muted" style={{ fontSize: 11 }}>
                    src:{activeSession.source.kind}
                  </span>
                </div>
                <div className="mono muted" style={{ fontSize: 11.5, marginTop: 3 }}>
                  {activeSession.projectPath || "—"}
                  {activeSession.worktreePath ? ` · wt:${activeSession.worktreePath}` : ""}
                </div>
              </div>

              <div className="md-header-controls">
                <select
                  className="select"
                  title={t(lang, "modelSwitcherLabel")}
                  value={currentModelSelectVal}
                  onChange={(e) => void handleSwitchModel(e.target.value)}
                  style={{ maxWidth: 220 }}
                >
                  <option value="::">
                    {transcript?.model
                      ? `${transcript.model}${transcript.providerId ? ` (${transcript.providerId})` : ""}`
                      : zh
                        ? "选择/切换模型…"
                        : "Switch Model…"}
                  </option>
                  {modelCatalog.map((group) => (
                    <optgroup key={`${group.runtime}-${group.providerId ?? "cli"}`} label={group.label}>
                      {group.models.map((m) => (
                        <option
                          key={`${group.providerId ?? group.runtime}-${m}`}
                          value={`${group.providerId ?? ""}::${m}`}
                        >
                          {m}
                        </option>
                      ))}
                    </optgroup>
                  ))}
                </select>

                <select
                  className="select"
                  title={zh ? "推理深度" : "Reasoning Effort"}
                  value={transcript?.reasoningEffort ?? ""}
                  onChange={(e) => void handleSwitchReasoning(e.target.value)}
                >
                  <option value="">{zh ? "推理:默认" : "Effort: auto"}</option>
                  <option value="low">low</option>
                  <option value="medium">medium</option>
                  <option value="high">high</option>
                </select>

                {canJumpWindow && (
                  <button
                    type="button"
                    className="btn"
                    onClick={() =>
                      void jumpToSessionWindow(
                        activeSession.id,
                        activeSession.client,
                        activeSession.projectPath
                      )
                    }
                  >
                    {t(lang, "jumpWindow")}
                  </button>
                )}

                <button
                  type="button"
                  className="md-btn sm"
                  disabled={busyLifecycle}
                  onClick={() => void handleForkSession(`${activeSession.title} (Fork)`)}
                  title={zh ? "复制当前会话与附件创建分叉" : "Fork session and attachments"}
                >
                  {zh ? "⑂ 分叉" : "⑂ Fork"}
                </button>

                <button
                  type="button"
                  className={`md-btn sm${inspectorOpen ? " primary" : ""}`}
                  onClick={() => setInspectorOpen((v) => !v)}
                  title={zh ? "显隐右侧工作区检查器" : "Toggle Inspector Drawer"}
                >
                  {zh ? "检查器" : "Inspector"}
                  {activeAsks.length > 0 && (
                    <span className="md-pill warn tabular-nums" style={{ marginLeft: 4 }}>
                      {activeAsks.length}
                    </span>
                  )}
                </button>
              </div>
            </header>

            <div className="md-mode-tabs">
              <button
                type="button"
                className={`md-mode-tab${mode === "chat" ? " active" : ""}`}
                onClick={() => setMode("chat")}
              >
                {t(lang, "sessionModeChat")}
              </button>
              <button
                type="button"
                className={`md-mode-tab${mode === "pty" ? " active" : ""}`}
                onClick={() => setMode("pty")}
              >
                {t(lang, "sessionModePty")}
              </button>
              <button
                type="button"
                className={`md-mode-tab${mode === "files" ? " active" : ""}`}
                onClick={() => setMode("files")}
              >
                {zh ? "文件预览" : "Files"}
              </button>
              <button
                type="button"
                className={`md-mode-tab${mode === "workbench" ? " active" : ""}`}
                onClick={() => setMode("workbench")}
              >
                {t(lang, "sessionModeWorkbench")}
              </button>
              <button
                type="button"
                className={`md-mode-tab${mode === "tools" ? " active" : ""}`}
                onClick={() => setMode("tools")}
              >
                {zh ? "受控工具" : "Gateway Tools"}
              </button>
            </div>

            {isMtime && (
              <div className="notice-line warn" style={{ marginBottom: 8 }}>
                {t(lang, "unverifiedMtime")}
                {activeSession.unknown?.reason ? ` (${activeSession.unknown.reason})` : ""}
              </div>
            )}

            {mode === "chat" && (
              <div className="md-chat-container">
                <div className="md-chat-scroll">
                  {loadingTranscript && !transcript && (
                    <div className="muted" style={{ padding: 12 }}>
                      {zh ? "加载结构化对话记录…" : "Loading structured transcript…"}
                    </div>
                  )}

                  {(transcript?.turns ?? []).map(renderTurn)}

                  {streamingState && streamingState.sessionId === activeSession.id && (
                    <div className="md-chat-turn is-assistant is-streaming">
                      <div className="md-chat-turn-head">
                        <span className="md-pill live">{zh ? "实时输出中…" : "Streaming…"}</span>
                        {transcript?.model && (
                          <span className="mono muted">{transcript.model}</span>
                        )}
                      </div>
                      {streamingState.reasoning && (
                        <details className="md-chat-details" open>
                          <summary>{zh ? "思考过程 (实时)" : "Thinking (Live)"}</summary>
                          <pre className="md-chat-pre">{streamingState.reasoning}</pre>
                        </details>
                      )}
                      {streamingState.error ? (
                        <div className="notice-line warn">{streamingState.error}</div>
                      ) : (
                        <div className="md-chat-body">
                          {streamingState.content || "▍"}
                        </div>
                      )}
                    </div>
                  )}

                  {activeAsks.length > 0 && (
                    <div className="md-inline-asks">
                      {activeAsks.map((ask, idx) => (
                        <HudApprovalCard
                          key={ask.askId}
                          ask={ask}
                          index={idx}
                          lang={lang}
                          highlighted={highlightedAskId === ask.askId}
                          draftValue={askDrafts[ask.askId] ?? ""}
                          onDraftChange={(val) =>
                            setAskDrafts((d) => ({ ...d, [ask.askId]: val }))
                          }
                          onDecide={onDecideAsk}
                        />
                      ))}
                    </div>
                  )}

                  {transcript && transcript.turns.length === 0 && !streamingState && (
                    <div className="empty-box" style={{ padding: 24 }}>
                      <p className="muted">
                        {zh
                          ? "暂无结构化消息记录。在下方输入指令开始真实对话，或切换到“原生 PTY 终端”直连交互。"
                          : "No structured messages yet. Send a prompt below or switch to Native PTY."}
                      </p>
                    </div>
                  )}

                  <div ref={chatEndRef} />
                </div>

                <div className="md-composer">
                  {attachments.length > 0 && (
                    <div className="md-attachment-chips">
                      {attachments.map((att) => (
                        <span key={att} className="md-pill">
                          <span className="mono">{att}</span>
                          <button
                            type="button"
                            className="md-chip-x"
                            onClick={() =>
                              setAttachments((prev) => prev.filter((x) => x !== att))
                            }
                          >
                            ×
                          </button>
                        </span>
                      ))}
                    </div>
                  )}

                  <div className="md-composer-attach-row">
                    <input
                      className="input"
                      style={{ flex: 1, fontSize: 11.5 }}
                      value={attachmentInput}
                      onChange={(e) => setAttachmentInput(e.target.value)}
                      placeholder={
                        zh
                          ? "附加工作区文件路径（如 src/main.rs），回车添加…"
                          : "Attach workspace relative path (e.g. src/main.rs)…"
                      }
                      onKeyDown={(e) => {
                        if (e.key === "Enter" && attachmentInput.trim()) {
                          e.preventDefault();
                          const val = attachmentInput.trim();
                          setAttachments((prev) => (prev.includes(val) ? prev : [...prev, val]));
                          setAttachmentInput("");
                        }
                      }}
                    />
                    <button
                      type="button"
                      className="btn"
                      onClick={() => {
                        const val = attachmentInput.trim();
                        if (!val) return;
                        setAttachments((prev) => (prev.includes(val) ? prev : [...prev, val]));
                        setAttachmentInput("");
                      }}
                    >
                      + {zh ? "附带文件" : "Attach"}
                    </button>
                  </div>

                  <div className="md-composer-input-row">
                    <textarea
                      className="input md-composer-textarea"
                      rows={3}
                      value={chatDraft}
                      onChange={(e) => setChatDraft(e.target.value)}
                      placeholder={t(lang, "replyPlaceholder")}
                      onKeyDown={(e) => {
                        if (e.key === "Enter" && !e.shiftKey) {
                          e.preventDefault();
                          void handleSendChat();
                        }
                      }}
                    />
                    <button
                      type="button"
                      className="btn btn-primary"
                      disabled={sendingChat || !chatDraft.trim()}
                      onClick={() => void handleSendChat()}
                    >
                      {sendingChat ? "…" : t(lang, "sendReply")}
                    </button>
                  </div>

                  <div className="md-composer-footer">
                    <span style={{ display: "inline-flex", alignItems: "center", gap: 8 }}>
                      <span>
                        {fmtClientLabel(activeSession.client)} ·{" "}
                        {transcript?.model ?? (zh ? "默认模型" : "default model")}
                      </span>
                      {client && (
                        <>
                          <button
                            type="button"
                            className="md-btn sm"
                            data-testid="session-steer-btn"
                            disabled={!chatDraft.trim()}
                            title={zh ? "将当前输入框内容作为中途插话 (Steer) 注入内核" : "Inject draft as mid-turn Steer"}
                            onClick={async () => {
                              const txt = chatDraft.trim();
                              if (!txt) return;
                              try {
                                const res = await client.steerKernelSession(activeSession.id, txt);
                                setChatDraft("");
                                onNotice(
                                  res.delivered
                                    ? zh
                                      ? "⚡ 已向活跃内核会话注入中途插话"
                                      : "⚡ Steer delivered to active kernel session"
                                    : zh
                                      ? "当前会话无运行中内核回合"
                                      : "No active kernel turn to steer"
                                );
                              } catch (err) {
                                onNotice(err instanceof Error ? err.message : String(err));
                              }
                            }}
                          >
                            {zh ? "⚡ 插话" : "⚡ Steer"}
                          </button>
                          <button
                            type="button"
                            className="md-btn sm danger"
                            data-testid="session-cancel-btn"
                            title={zh ? "中止当前会话执行" : "Cancel active turn"}
                            onClick={async () => {
                              try {
                                const res = await client.cancelKernelSession(activeSession.id);
                                onNotice(
                                  res.cancelled
                                    ? zh
                                      ? "■ 已中止当前会话执行"
                                      : "■ Active turn cancelled"
                                    : zh
                                      ? "当前无运行中内核回合"
                                      : "No active kernel turn to cancel"
                                );
                              } catch (err) {
                                onNotice(err instanceof Error ? err.message : String(err));
                              }
                            }}
                          >
                            {zh ? "■ 停止" : "■ Stop"}
                          </button>
                        </>
                      )}
                    </span>
                    <span>
                      {transcript?.turns.length ?? 0} {zh ? "轮记录" : "turns"} · src:
                      {activeSession.source.kind}
                    </span>
                  </div>
                </div>
              </div>
            )}

            {mode === "pty" && (
              <div className="md-pty-pane">
                <div className="md-pty-bar">
                  <span className="mono muted" style={{ fontSize: 11.5 }}>
                    {sessionPtyId
                      ? `PTY ${sessionPtyId} · ${ptyCwd || activeSession.projectPath}`
                      : openingPty
                        ? zh
                          ? "正在分配 ConPTY 终端…"
                          : "Allocating ConPTY…"
                        : "PTY idle"}
                  </span>
                  <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                    <button type="button" className="btn" onClick={() => sendQuickPtyKey("\x03")}>
                      Ctrl+C
                    </button>
                    <button type="button" className="btn" onClick={() => sendQuickPtyKey("\x04")}>
                      Ctrl+D
                    </button>
                    <button type="button" className="btn" onClick={() => sendQuickPtyKey("\x1b")}>
                      Esc
                    </button>
                    <button type="button" className="btn" onClick={() => sendQuickPtyKey("\x0c")}>
                      Clear
                    </button>
                    <button
                      type="button"
                      className="btn btn-primary"
                      onClick={() => void handleRespawnPty()}
                    >
                      {zh ? "重启 PTY" : "Respawn PTY"}
                    </button>
                  </div>
                </div>
                <div ref={termContainerRef} className="md-pty-term" />
              </div>
            )}

            {mode === "files" && (
              <div style={{ flex: 1, minHeight: 0, display: "flex" }}>
                <FilePreviewer
                  client={client}
                  lang={lang}
                  rootPath={activeSession.worktreePath || activeSession.projectPath || ""}
                  onAttachFile={(relPath) => {
                    setAttachments((prev) => (prev.includes(relPath) ? prev : [...prev, relPath]));
                    setMode("chat");
                    onNotice(
                      zh ? `已引用文件到对话：${relPath}` : `Attached file to chat: ${relPath}`
                    );
                  }}
                  onNotice={onNotice}
                />
              </div>
            )}

            {mode === "workbench" && (
              <div style={{ flex: 1, overflowY: "auto" }}>
                <WorkbenchPanel
                  client={client}
                  lang={lang}
                  defaultRepo={activeSession.projectPath || "."}
                  onNotice={onNotice}
                />
              </div>
            )}

            {mode === "tools" && (
              <SessionGatewayToolsDrawer
                client={client}
                lang={lang}
                sessionId={activeSession.id}
                projectPath={activeSession.projectPath || ""}
                sessionAsks={activeAsks}
                onDecideAsk={onDecideAsk}
                onInvocationFinished={async () => {
                  await loadTranscript(activeSession.id);
                  await onRefresh();
                }}
                onNotice={onNotice}
              />
            )}
          </div>
        )}
      </div>

      {activeSession && inspectorOpen && (
        <SessionInspectorDrawer
          lang={lang}
          session={activeSession}
          transcript={transcript}
          lineage={lineage}
          attachments={sessionAttachments}
          sessionAsks={activeAsks}
          sessionAttention={activeAttentionEntries}
          busyAction={busyLifecycle}
          onSelectSession={(sid) => setSelectedId(sid)}
          onRenameSession={handleRenameSession}
          onToggleArchive={handleToggleArchive}
          onForkSession={handleForkSession}
          onDeleteSession={handleDeleteSession}
          onUploadAttachmentFile={handleUploadAttachmentFile}
          onDeleteAttachment={handleDeleteAttachment}
          onInjectAttachmentToDraft={(attPath) => {
            setAttachments((prev) => (prev.includes(attPath) ? prev : [...prev, attPath]));
            setMode("chat");
            onNotice(zh ? "已将附件路径加入对话输入" : "Attachment added to composer");
          }}
          onDecideAsk={onDecideAsk}
          onAckAttention={onAckAttention}
          onResolveAttention={onResolveAttention}
          onDismissAttention={onDismissAttention}
          onClose={() => setInspectorOpen(false)}
        />
      )}
    </section>
  );
};
