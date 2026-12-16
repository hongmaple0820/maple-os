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
  ModelCatalogGroup,
  ScannedSessionItem,
} from "../lib/apiTypes";
import { DeckClient } from "../lib/client";
import {
  fmtClientLabel,
  fmtRelativeTime,
  phaseBadgeClass,
  riskBadgeClass,
} from "../lib/format";
import { t, type Lang } from "../lib/i18n";
import { jumpToSessionWindow } from "../lib/tauriBridge";
import type { SessionStreamEvent } from "../lib/useCockpitData";
import { FilePreviewer } from "../components/FilePreviewer";
import { SessionGatewayToolsDrawer } from "../components/SessionGatewayToolsDrawer";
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
  initialSessionId?: string | null;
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
  initialSessionId,
  onRefresh,
  onNotice,
}) => {
  const zh = lang === "zh";
  const [railCollapsed, setRailCollapsed] = useState(false);
  const [searchQuery, setSearchQuery] = useState("");
  const [clientFilter, setClientFilter] = useState("all");
  const [activeOnly, setActiveOnly] = useState(false);
  const [limit, setLimit] = useState(PAGE_LIMIT);
  const [searchResults, setSearchResults] = useState<ScannedSessionItem[]>([]);
  const [totalCount, setTotalCount] = useState(0);
  const [selectedId, setSelectedId] = useState<string>(initialSessionId ?? "");
  const [mode, setMode] = useState<WorkspaceMode>("chat");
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

  const renderSessionCard = (s: ScannedSessionItem) => {
    const pendingCount = (asksBySession.get(s.id) ?? []).length;
    const active = activeSession?.id === s.id;
    return (
      <button
        key={s.id}
        type="button"
        className={`session-rail-item${active ? " active" : ""}`}
        onClick={() => setSelectedId(s.id)}
      >
        <div className="session-rail-item-top">
          <span className="session-title-small">{s.title}</span>
          <span className={phaseBadgeClass(s.phase)}>{s.phase}</span>
        </div>
        <div className="session-rail-meta">
          <span className="mono">{fmtClientLabel(s.client)}</span>
          {s.source.kind === "mtime" && <span className="md-pill warn">mtime</span>}
          {pendingCount > 0 && (
            <span className="md-pill warn">{pendingCount} ask</span>
          )}
          <span>{fmtRelativeTime(s.updatedAt, lang)}</span>
        </div>
      </button>
    );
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
        </div>

        {turn.reasoning && (
          <details className="md-chat-details">
            <summary>{zh ? "思考过程 (Reasoning)" : "Reasoning"}</summary>
            <pre className="md-chat-pre">{turn.reasoning}</pre>
          </details>
        )}

        {turn.toolCalls && turn.toolCalls.length > 0 && (
          <details className="md-chat-details" open={turn.toolCalls.some((c) => c.status !== "ok")}>
            <summary>
              {zh
                ? `工具调用 (${turn.toolCalls.length})`
                : `Tool Calls (${turn.toolCalls.length})`}
            </summary>
            <div className="md-tool-list">
              {turn.toolCalls.map((tc) => (
                <div key={tc.id} className="md-tool-card">
                  <div className="row-between">
                    <strong className="mono">{tc.name}</strong>
                    <span className={tc.status === "error" ? "md-pill bad" : "md-pill ok"}>
                      {tc.status}
                    </span>
                  </div>
                  {tc.input && <pre className="md-chat-pre">{tc.input}</pre>}
                  {tc.output && <pre className="md-chat-pre muted">{tc.output}</pre>}
                </div>
              ))}
            </div>
          </details>
        )}

        {turn.content && <div className="md-chat-body">{turn.content}</div>}
      </div>
    );
  };

  const activeAsks = activeSession ? asksBySession.get(activeSession.id) ?? [] : [];
  const currentModelSelectVal = `${transcript?.providerId ?? ""}::${transcript?.model ?? ""}`;
  const isMtime = activeSession?.source.kind === "mtime";
  const canJumpWindow = Boolean(
    activeSession &&
      activeSession.originMode !== "managed-deck" &&
      activeSession.environmentId === snapshot?.state.environmentId
  );

  return (
    <section className={`session-workspace${railCollapsed ? " rail-collapsed" : ""}`}>
      <aside className="card session-rail">
        <div className="session-rail-head">
          <input
            className="input-search"
            value={searchQuery}
            onChange={(e) => {
              setLimit(PAGE_LIMIT);
              setSearchQuery(e.target.value);
            }}
            placeholder={t(lang, "searchSessionsPlaceholder")}
          />
          <button
            type="button"
            className="btn"
            onClick={() => setRailCollapsed((v) => !v)}
            title={zh ? "折叠/展开侧栏" : "Toggle rail"}
          >
            {railCollapsed ? "»" : "«"}
          </button>
        </div>

        {!railCollapsed && (
          <div style={{ display: "grid", gap: 6, marginBottom: 8 }}>
            <button
              type="button"
              className="btn btn-primary"
              onClick={() => setShowNewForm((v) => !v)}
            >
              {t(lang, "newSessionBtn")}
            </button>

            <div className="row-between" style={{ gap: 6 }}>
              <select
                className="select"
                value={clientFilter}
                onChange={(e) => setClientFilter(e.target.value)}
                style={{ flex: 1 }}
              >
                <option value="all">{zh ? "全部运行时" : "All Runtimes"}</option>
                <option value="llm">Native LLM</option>
                <option value="claude">Claude Code</option>
                <option value="codex">Codex</option>
                <option value="opencode">OpenCode</option>
                <option value="gemini">Gemini CLI</option>
                <option value="qwen">Qwen CLI</option>
                <option value="dsh">DSH</option>
              </select>
              <label className="chip-toggle">
                <input
                  type="checkbox"
                  checked={activeOnly}
                  onChange={(e) => {
                    setLimit(PAGE_LIMIT);
                    setActiveOnly(e.target.checked);
                  }}
                />
                <span>{zh ? "活跃" : "Active"}</span>
              </label>
            </div>
            <span className="muted" style={{ fontSize: 11 }}>
              {filteredResults.length} / {totalCount}
            </span>
          </div>
        )}

        {!railCollapsed && showNewForm && (
          <form className="md-new-session-form" onSubmit={(e) => void handleCreateSession(e)}>
            <label className="md-field">
              <span>{zh ? "运行时 / 供应商" : "Runtime / Provider"}</span>
              <select
                className="select"
                value={newRuntime}
                onChange={(e) => setNewRuntime(e.target.value)}
              >
                <option value="llm">
                  {zh ? "原生 LLM 对话 (自带 API)" : "Native LLM Chat"}
                </option>
                {llmProviders
                  .filter((p) => p.enabled)
                  .map((p) => (
                    <option key={p.id} value={`llm:${p.id}`}>
                      LLM · {p.name} ({p.defaultModel})
                    </option>
                  ))}
                {installedRuntimes
                  .filter((r) => r.kind === "cli")
                  .map((r) => (
                    <option key={r.id} value={r.id}>
                      CLI · {r.label} {r.installed ? "✓" : "(not detected)"}
                    </option>
                  ))}
              </select>
            </label>

            {newRuntime === "llm" && llmProviders.length > 0 && (
              <label className="md-field">
                <span>{zh ? "LLM 供应商" : "Provider"}</span>
                <select
                  className="select"
                  value={newProviderId}
                  onChange={(e) => setNewProviderId(e.target.value)}
                >
                  {llmProviders
                    .filter((p) => p.enabled)
                    .map((p) => (
                      <option key={p.id} value={p.id}>
                        {p.name} ({p.kind})
                      </option>
                    ))}
                </select>
              </label>
            )}

            <label className="md-field">
              <span>{zh ? "模型（可选覆盖）" : "Model Override (optional)"}</span>
              <input
                className="input"
                value={newModel}
                onChange={(e) => setNewModel(e.target.value)}
                placeholder={zh ? "如 gpt-4.1 / claude-sonnet-4-5" : "e.g. gpt-4.1"}
              />
            </label>

            <label className="md-field">
              <span>{zh ? "思考强度" : "Reasoning Effort"}</span>
              <select
                className="select"
                value={newEffort}
                onChange={(e) => setNewEffort(e.target.value)}
              >
                <option value="">{zh ? "默认" : "Default"}</option>
                <option value="low">low</option>
                <option value="medium">medium</option>
                <option value="high">high</option>
              </select>
            </label>

            <label className="md-field">
              <span>{zh ? "工作目录" : "Project Path"}</span>
              <input
                className="input"
                value={newProjectPath}
                onChange={(e) => setNewProjectPath(e.target.value)}
                placeholder="E:\path\to\workspace"
              />
            </label>

            <label className="md-field">
              <span>{zh ? "会话标题（可选）" : "Title (optional)"}</span>
              <input
                className="input"
                value={newTitle}
                onChange={(e) => setNewTitle(e.target.value)}
                placeholder={zh ? "新任务对话" : "New session title"}
              />
            </label>

            <label className="md-field">
              <span>{zh ? "首条指令（可选）" : "Initial Prompt (optional)"}</span>
              <textarea
                className="input"
                rows={2}
                value={newPrompt}
                onChange={(e) => setNewPrompt(e.target.value)}
                placeholder={zh ? "创建后立即发送…" : "Send immediately after creating…"}
              />
            </label>

            <div style={{ display: "flex", gap: 6 }}>
              <button type="submit" className="btn btn-primary" disabled={creatingSession}>
                {creatingSession ? "…" : zh ? "创建并打开" : "Create & Open"}
              </button>
              <button
                type="button"
                className="btn"
                onClick={() => setShowNewForm(false)}
              >
                {zh ? "取消" : "Cancel"}
              </button>
            </div>
          </form>
        )}

        {!railCollapsed && (
          <div className="session-rail-scroll">
            <button
              type="button"
              className="group-header"
              onClick={() => toggleGroup("active")}
            >
              <span>
                {openGroups.active ? "▾" : "▸"} {t(lang, "groupActiveWaiting")}
              </span>
              <span className="md-pill">{grouped.active.length}</span>
            </button>
            {openGroups.active && grouped.active.map(renderSessionCard)}

            <button
              type="button"
              className="group-header"
              onClick={() => toggleGroup("recent")}
            >
              <span>
                {openGroups.recent ? "▾" : "▸"} {t(lang, "groupRecent24h")}
              </span>
              <span className="md-pill">{grouped.recent.length}</span>
            </button>
            {openGroups.recent && grouped.recent.map(renderSessionCard)}

            <button
              type="button"
              className="group-header"
              onClick={() => toggleGroup("archive")}
            >
              <span>
                {openGroups.archive ? "▾" : "▸"} {t(lang, "groupArchive")}
              </span>
              <span className="md-pill">{grouped.archive.length}</span>
            </button>
            {openGroups.archive && grouped.archive.map(renderSessionCard)}

            {filteredResults.length < totalCount && (
              <button
                type="button"
                className="btn"
                style={{ width: "100%", marginTop: 8 }}
                onClick={() => setLimit((n) => n + PAGE_LIMIT)}
              >
                {t(lang, "loadMore")} ({filteredResults.length}/{totalCount})
              </button>
            )}

            {filteredResults.length === 0 && (
              <div className="empty-box" style={{ padding: 20 }}>
                <p>{t(lang, "noSessions")}</p>
              </div>
            )}
          </div>
        )}
      </aside>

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
                        ? "鹊枢托管"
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
                      {activeAsks.map((ask) => (
                        <div key={ask.askId} className="md-ask-card">
                          <div className="row-between">
                            <div style={{ display: "flex", gap: 6, alignItems: "center" }}>
                              <span className={riskBadgeClass(ask.riskLevel)}>{ask.riskLevel}</span>
                              <strong>{ask.toolName}</strong>
                            </div>
                            <span className="mono muted">
                              {t(lang, "fenceLabel")}: #{ask.fenceToken}
                            </span>
                          </div>
                          <div className="md-chat-body" style={{ marginTop: 6 }}>
                            {ask.summary}
                          </div>
                          {ask.kind === "question" ? (
                            <div className="reply-row" style={{ marginTop: 8 }}>
                              <input
                                className="input"
                                value={askDrafts[ask.askId] ?? ""}
                                onChange={(e) =>
                                  setAskDrafts((d) => ({ ...d, [ask.askId]: e.target.value }))
                                }
                                placeholder={zh ? "输入回答内容…" : "Type answer…"}
                              />
                              <button
                                type="button"
                                className="btn btn-primary"
                                onClick={() =>
                                  void onDecideAsk(
                                    ask.askId,
                                    ask.fenceToken,
                                    "answer",
                                    askDrafts[ask.askId] ?? ""
                                  )
                                }
                              >
                                {t(lang, "answer")}
                              </button>
                            </div>
                          ) : (
                            <div style={{ display: "flex", gap: 8, marginTop: 8, flexWrap: "wrap" }}>
                              <button
                                type="button"
                                className="btn btn-ok"
                                onClick={() =>
                                  void onDecideAsk(ask.askId, ask.fenceToken, "allow-once")
                                }
                              >
                                {t(lang, "allowOnce")}
                              </button>
                              <button
                                type="button"
                                className="btn"
                                onClick={() =>
                                  void onDecideAsk(ask.askId, ask.fenceToken, "allow-always")
                                }
                              >
                                {t(lang, "allowAlways")}
                              </button>
                              <button
                                type="button"
                                className="btn btn-bad"
                                onClick={() =>
                                  void onDecideAsk(ask.askId, ask.fenceToken, "deny")
                                }
                              >
                                {t(lang, "deny")}
                              </button>
                            </div>
                          )}
                        </div>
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
                    <span>
                      {fmtClientLabel(activeSession.client)} ·{" "}
                      {transcript?.model ?? (zh ? "默认模型" : "default model")}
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
    </section>
  );
};
