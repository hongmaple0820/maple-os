import React, { useMemo, useState } from "react";
import type {
  ApprovalAsk,
  BotGroupRecord,
  BotProfile,
  DecisionAction,
  ProjectRecord,
  RunSnapshot,
} from "../contracts/types";
import type { KernelAttentionEntry, ScannedSessionItem } from "../lib/apiTypes";
import { fmtClientLabel } from "../lib/format";
import type { Lang } from "../lib/i18n";
import type { WorkspaceTarget } from "../state/workspaceStore";
import { NeedsYouStrip } from "./NeedsYouStrip";

interface WorkspaceRailProps {
  lang: Lang;
  widthPx: number;
  projects: ProjectRecord[];
  sessions: ScannedSessionItem[];
  bots: BotProfile[];
  botGroups: BotGroupRecord[];
  collabRuns: RunSnapshot[];
  asks: ApprovalAsk[];
  attentionEntries: KernelAttentionEntry[];
  target: WorkspaceTarget;
  onSelectTarget: (
    target: WorkspaceTarget,
    opts?: { askId?: string | null; openInspector?: boolean }
  ) => void;
  onSelectRun: (runId: string) => void;
  onCreateSession: (projectPath?: string) => void;
  onCreateGroup: (projectId?: string) => void;
  onCreateBot: () => void;
  onAddProject: () => void;
  onDecideAsk: (
    askId: string,
    fenceToken: number,
    action: DecisionAction,
    answerText?: string
  ) => Promise<void>;
  onAckAttention: (id: string, expectedRevision?: number) => Promise<void>;
  onResolveAttention: (
    id: string,
    resolution?: unknown,
    expectedRevision?: number
  ) => Promise<void>;
  onDismissAttention: (id: string, expectedRevision?: number) => Promise<void>;
}

function normPath(raw?: string | null): string {
  return (raw ?? "").trim().replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
}

function clientTag(client: string): string {
  const c = client.trim().toLowerCase();
  if (c === "claude" || c === "claude_code") return "CL";
  if (c === "codex") return "CX";
  if (c === "opencode") return "OC";
  if (c === "gemini") return "GM";
  if (c === "llm" || c === "native" || c === "maple") return "AI";
  return fmtClientLabel(client).slice(0, 2).toUpperCase();
}

export const WorkspaceRail: React.FC<WorkspaceRailProps> = ({
  lang,
  widthPx,
  projects,
  sessions,
  bots,
  botGroups,
  collabRuns,
  asks,
  attentionEntries,
  target,
  onSelectTarget,
  onSelectRun,
  onCreateSession,
  onCreateGroup,
  onCreateBot,
  onAddProject,
  onDecideAsk,
  onAckAttention,
  onResolveAttention,
  onDismissAttention,
}) => {
  const zh = lang === "zh";
  const [query, setQuery] = useState("");
  const [newMenuOpen, setNewMenuOpen] = useState(false);
  const [expandedProjects, setExpandedProjects] = useState<Record<string, boolean>>({});
  const [inboxOpen, setInboxOpen] = useState(true);
  const [dmsOpen, setDmsOpen] = useState(true);

  const needle = query.trim().toLowerCase();

  const asksBySessionId = useMemo(() => {
    const map = new Map<string, number>();
    for (const a of asks) {
      map.set(a.sessionId, (map.get(a.sessionId) ?? 0) + 1);
    }
    return map;
  }, [asks]);

  const { projectNodes, unassignedSessions, unassignedGroups } = useMemo(() => {
    const matchedSessionIds = new Set<string>();
    const matchedGroupIds = new Set<string>();

    const nodes = projects.map((proj) => {
      const pNorm = normPath(proj.rootPath);
      const projSessions = sessions.filter((s) => {
        const sNorm = normPath(s.projectPath);
        const belongs = Boolean(
          pNorm && sNorm && (sNorm === pNorm || sNorm.startsWith(`${pNorm}/`))
        );
        if (belongs) matchedSessionIds.add(s.id);
        return belongs;
      });

      const projGroups = botGroups.filter((g) => {
        const belongs =
          g.defaultProjectId === proj.id ||
          Boolean(pNorm && normPath(g.workspaceRoot) === pNorm);
        if (belongs) matchedGroupIds.add(g.id);
        return belongs;
      });

      const projRuns = collabRuns.filter((r) => r.run.projectId === proj.id).slice(0, 4);

      if (!needle) {
        return { proj, projSessions, projGroups, projRuns, visible: true };
      }

      const projMatch =
        proj.name.toLowerCase().includes(needle) ||
        proj.rootPath.toLowerCase().includes(needle);
      const filtSessions = projMatch
        ? projSessions
        : projSessions.filter(
            (s) =>
              s.title.toLowerCase().includes(needle) ||
              s.client.toLowerCase().includes(needle)
          );
      const filtGroups = projMatch
        ? projGroups
        : projGroups.filter(
            (g) =>
              g.name.toLowerCase().includes(needle) ||
              (g.topic ?? "").toLowerCase().includes(needle)
          );
      const filtRuns = projMatch
        ? projRuns
        : projRuns.filter((r) => r.run.objective.toLowerCase().includes(needle));

      return {
        proj,
        projSessions: filtSessions,
        projGroups: filtGroups,
        projRuns: filtRuns,
        visible:
          projMatch ||
          filtSessions.length > 0 ||
          filtGroups.length > 0 ||
          filtRuns.length > 0,
      };
    });

    const freeSessions = sessions.filter((s) => {
      if (matchedSessionIds.has(s.id)) return false;
      if (!needle) return true;
      return (
        s.title.toLowerCase().includes(needle) ||
        s.client.toLowerCase().includes(needle) ||
        s.projectPath.toLowerCase().includes(needle)
      );
    });

    const freeGroups = botGroups.filter((g) => {
      if (matchedGroupIds.has(g.id)) return false;
      if (!needle) return true;
      return (
        g.name.toLowerCase().includes(needle) ||
        (g.topic ?? "").toLowerCase().includes(needle)
      );
    });

    return {
      projectNodes: nodes.filter((n) => n.visible),
      unassignedSessions: freeSessions,
      unassignedGroups: freeGroups,
    };
  }, [projects, sessions, botGroups, collabRuns, needle]);

  const filteredBots = useMemo(() => {
    if (!needle) return bots;
    return bots.filter(
      (b) =>
        b.name.toLowerCase().includes(needle) ||
        b.id.toLowerCase().includes(needle) ||
        b.role.toLowerCase().includes(needle)
    );
  }, [bots, needle]);

  const handleFocusAsk = (ask: ApprovalAsk) => {
    onSelectTarget(
      { kind: "session", sessionId: ask.sessionId },
      { askId: ask.askId, openInspector: true }
    );
  };

  return (
    <aside
      className="ws-unified-rail"
      style={{ width: widthPx }}
      aria-label={zh ? "统一工作空间导航树" : "Unified Workspace Tree"}
      data-testid="ws-unified-rail"
    >
      {/* Search + Quick Create */}
      <div className="ws-rail-toolbar">
        <input
          className="md-input ws-rail-search"
          type="search"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder={zh ? "过滤项目、会话、群组…" : "Filter rooms & projects…"}
        />
        <div className="ws-new-menu-wrap">
          <button
            type="button"
            className="md-btn sm primary"
            data-testid="ws-rail-new-btn"
            onClick={() => setNewMenuOpen((v) => !v)}
            title={zh ? "新建会话、群组或项目" : "New session, group, or project"}
          >
            +
          </button>
          {newMenuOpen && (
            <div className="ws-new-menu" data-testid="ws-rail-new-menu">
              <button
                type="button"
                className="ws-new-menu-item"
                onClick={() => {
                  setNewMenuOpen(false);
                  onCreateSession();
                }}
              >
                <span>💬</span>
                <span>{zh ? "新建 Agent 会话 / CLI" : "New Agent Session / CLI"}</span>
              </button>
              <button
                type="button"
                className="ws-new-menu-item"
                onClick={() => {
                  setNewMenuOpen(false);
                  onCreateGroup();
                }}
              >
                <span>@</span>
                <span>{zh ? "新建多 Bot 协作群组" : "New Multi-Bot Group"}</span>
              </button>
              <button
                type="button"
                className="ws-new-menu-item"
                onClick={() => {
                  setNewMenuOpen(false);
                  onCreateBot();
                }}
              >
                <span>🤖</span>
                <span>{zh ? "新建独立 Bot" : "New Bot"}</span>
              </button>
              <button
                type="button"
                className="ws-new-menu-item"
                onClick={() => {
                  setNewMenuOpen(false);
                  onAddProject();
                }}
              >
                <span>📁</span>
                <span>{zh ? "添加本地项目工作区" : "Add Project Workspace"}</span>
              </button>
            </div>
          )}
        </div>
      </div>

      {/* Needs You Sticky Queue */}
      <NeedsYouStrip
        lang={lang}
        asks={asks}
        attentionEntries={attentionEntries}
        onFocusAsk={handleFocusAsk}
        onFocusSession={(sessionId) =>
          onSelectTarget({ kind: "session", sessionId }, { openInspector: true })
        }
        onDecideAsk={onDecideAsk}
        onAckAttention={onAckAttention}
        onResolveAttention={onResolveAttention}
        onDismissAttention={onDismissAttention}
      />

      {/* Unified Scroll Tree */}
      <div className="ws-rail-scroll">
        {/* Section 1: Projects -> Sessions + Multi-Bot Groups + SCALE Runs */}
        <div className="ws-rail-section-head">
          <span>{zh ? `项目工作区 (${projectNodes.length})` : `Projects (${projectNodes.length})`}</span>
          <button
            type="button"
            className="ws-rail-mini-action"
            onClick={onAddProject}
            title={zh ? "添加项目" : "Add project"}
          >
            +
          </button>
        </div>

        {projectNodes.length === 0 ? (
          <div className="ws-rail-empty">
            {zh ? "暂无项目工作区，点击 + 绑定本地目录" : "No projects yet. Click + to add one."}
          </div>
        ) : (
          <div className="ws-rail-tree">
            {projectNodes.map(({ proj, projSessions, projGroups, projRuns }) => {
              const totalCount = projSessions.length + projGroups.length + projRuns.length;
              const isProjActive =
                target.kind === "project" && target.projectId === proj.id;
              const isOpen =
                expandedProjects[proj.id] ??
                (Boolean(needle) ||
                  isProjActive ||
                  (target.kind === "session" &&
                    projSessions.some((s) => s.id === target.sessionId)) ||
                  (target.kind === "group" &&
                    projGroups.some((g) => g.id === target.groupId)) ||
                  projectNodes.length <= 3);

              return (
                <div key={proj.id} className="ws-rail-proj-block">
                  <div className={`ws-rail-proj-row${isProjActive ? " active" : ""}`}>
                    <button
                      type="button"
                      className="ws-tree-chevron"
                      aria-label={isOpen ? "Collapse" : "Expand"}
                      onClick={() =>
                        setExpandedProjects((prev) => ({ ...prev, [proj.id]: !isOpen }))
                      }
                    >
                      {isOpen ? "▾" : "▸"}
                    </button>
                    <button
                      type="button"
                      className="ws-rail-proj-btn"
                      title={proj.rootPath}
                      onClick={() =>
                        onSelectTarget({ kind: "project", projectId: proj.id })
                      }
                    >
                      <span className="ws-rail-proj-name">{proj.name}</span>
                      {proj.defaultBranch && (
                        <span className="ws-rail-branch mono">{proj.defaultBranch}</span>
                      )}
                      {totalCount > 0 && (
                        <span className="ws-tree-count tabular-nums">{totalCount}</span>
                      )}
                    </button>
                    <button
                      type="button"
                      className="ws-rail-mini-action"
                      title={zh ? "在此项目新建会话" : "New session in project"}
                      onClick={(e) => {
                        e.stopPropagation();
                        onCreateSession(proj.rootPath);
                      }}
                    >
                      +
                    </button>
                  </div>

                  {isOpen && (
                    <div className="ws-rail-children">
                      {projGroups.map((g) => {
                        const active =
                          target.kind === "group" && target.groupId === g.id;
                        return (
                          <button
                            key={g.id}
                            type="button"
                            className={`ws-rail-leaf${active ? " active" : ""}`}
                            title={g.topic || g.name}
                            onClick={() =>
                              onSelectTarget({
                                kind: "group",
                                groupId: g.id,
                                projectId: proj.id,
                              })
                            }
                          >
                            <span className="ws-rail-tag is-group">@</span>
                            <span className="ws-rail-leaf-title">{g.name}</span>
                            <span className="ws-rail-meta tabular-nums">
                              {g.memberBotIds.length}
                            </span>
                          </button>
                        );
                      })}

                      {projSessions.slice(0, 12).map((s) => {
                        const active =
                          target.kind === "session" && target.sessionId === s.id;
                        const pendingCnt = asksBySessionId.get(s.id) ?? 0;
                        return (
                          <button
                            key={s.id}
                            type="button"
                            className={`ws-rail-leaf${active ? " active" : ""}`}
                            title={`${fmtClientLabel(s.client)} · ${s.title}`}
                            onClick={() =>
                              onSelectTarget({
                                kind: "session",
                                sessionId: s.id,
                                projectId: proj.id,
                              })
                            }
                          >
                            <span
                              className={`ws-leaf-dot ${
                                s.phase === "running"
                                  ? "is-live"
                                  : s.phase === "waiting"
                                    ? "is-warn"
                                    : ""
                              }`}
                            />
                            <span className="ws-rail-tag mono">{clientTag(s.client)}</span>
                            <span className="ws-rail-leaf-title">{s.title || s.id}</span>
                            {pendingCnt > 0 && (
                              <span className="md-pill warn tabular-nums">{pendingCnt}</span>
                            )}
                          </button>
                        );
                      })}

                      {projRuns.map((r) => (
                        <button
                          key={r.run.id}
                          type="button"
                          className="ws-rail-leaf"
                          title={r.run.objective}
                          onClick={() => onSelectRun(r.run.id)}
                        >
                          <span className="ws-rail-tag is-run">⬡</span>
                          <span className="ws-rail-leaf-title">{r.run.objective}</span>
                          <span className="ws-rail-meta mono tabular-nums">
                            {r.convergence.completed}/{r.convergence.total}
                          </span>
                        </button>
                      ))}

                      {totalCount === 0 && (
                        <div className="ws-rail-empty-leaf">
                          {zh ? "无活跃房间 · 点击 + 发起对话" : "No rooms yet"}
                        </div>
                      )}
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        )}

        {/* Section 2: Unassigned Sessions & Multi-Bot Groups */}
        {(unassignedSessions.length > 0 || unassignedGroups.length > 0) && (
          <>
            <button
              type="button"
              className="ws-rail-section-head is-btn"
              onClick={() => setInboxOpen((v) => !v)}
            >
              <span>
                {inboxOpen ? "▾" : "▸"}{" "}
                {zh
                  ? `全局会话与群组 (${unassignedSessions.length + unassignedGroups.length})`
                  : `General Rooms (${unassignedSessions.length + unassignedGroups.length})`}
              </span>
            </button>
            {inboxOpen && (
              <div className="ws-rail-children is-root">
                {unassignedGroups.map((g) => {
                  const active = target.kind === "group" && target.groupId === g.id;
                  return (
                    <button
                      key={g.id}
                      type="button"
                      className={`ws-rail-leaf${active ? " active" : ""}`}
                      onClick={() => onSelectTarget({ kind: "group", groupId: g.id })}
                    >
                      <span className="ws-rail-tag is-group">@</span>
                      <span className="ws-rail-leaf-title">{g.name}</span>
                      <span className="ws-rail-meta tabular-nums">{g.memberBotIds.length}</span>
                    </button>
                  );
                })}
                {unassignedSessions.slice(0, 20).map((s) => {
                  const active = target.kind === "session" && target.sessionId === s.id;
                  const pendingCnt = asksBySessionId.get(s.id) ?? 0;
                  return (
                    <button
                      key={s.id}
                      type="button"
                      className={`ws-rail-leaf${active ? " active" : ""}`}
                      title={`${fmtClientLabel(s.client)} · ${s.projectPath || s.hostLabel}`}
                      onClick={() => onSelectTarget({ kind: "session", sessionId: s.id })}
                    >
                      <span
                        className={`ws-leaf-dot ${
                          s.phase === "running"
                            ? "is-live"
                            : s.phase === "waiting"
                              ? "is-warn"
                              : ""
                        }`}
                      />
                      <span className="ws-rail-tag mono">{clientTag(s.client)}</span>
                      <span className="ws-rail-leaf-title">{s.title || s.id}</span>
                      {pendingCnt > 0 && (
                        <span className="md-pill warn tabular-nums">{pendingCnt}</span>
                      )}
                    </button>
                  );
                })}
              </div>
            )}
          </>
        )}

        {/* Section 3: 1:1 Bot DMs */}
        <button
          type="button"
          className="ws-rail-section-head is-btn"
          onClick={() => setDmsOpen((v) => !v)}
        >
          <span>
            {dmsOpen ? "▾" : "▸"}{" "}
            {zh ? `Bot 私聊 (${filteredBots.length})` : `Direct Bots (${filteredBots.length})`}
          </span>
        </button>
        {dmsOpen && (
          <div className="ws-rail-children is-root">
            {filteredBots.length === 0 ? (
              <div className="ws-rail-empty-leaf">
                {zh ? "暂无 Bot · 点击顶部 + 新建" : "No bots yet"}
              </div>
            ) : (
              filteredBots.map((b) => {
                const active = target.kind === "dm" && target.botId === b.id;
                return (
                  <button
                    key={b.id}
                    type="button"
                    className={`ws-rail-leaf${active ? " active" : ""}`}
                    title={`@${b.id} · ${b.role}`}
                    onClick={() => onSelectTarget({ kind: "dm", botId: b.id })}
                  >
                    <span className={`ws-leaf-dot ${b.enabled ? "is-live" : ""}`} />
                    <span className="ws-rail-leaf-title">{b.name}</span>
                    <span className="ws-rail-meta mono">
                      {(b.agent?.platform || "llm").slice(0, 6)}
                    </span>
                  </button>
                );
              })
            )}
          </div>
        )}
      </div>
    </aside>
  );
};
