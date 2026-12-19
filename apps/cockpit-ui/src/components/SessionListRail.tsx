import React from "react";
import type { ApprovalAsk, LlmProviderRecord } from "../contracts/types";
import type { InstalledRuntimeInfo, ScannedSessionItem } from "../lib/apiTypes";
import { fmtClientLabel, fmtRelativeTime, phaseBadgeClass } from "../lib/format";
import { t, type Lang } from "../lib/i18n";
import { SlideDrawer } from "./SlideDrawer";

export interface NewSessionDraft {
  runtime: string;
  providerId: string;
  model: string;
  effort: string;
  title: string;
  projectPath: string;
  prompt: string;
}

interface SessionListRailProps {
  lang: Lang;
  railCollapsed: boolean;
  onToggleCollapse: () => void;
  searchQuery: string;
  onSearchQueryChange: (q: string) => void;
  clientFilter: string;
  onClientFilterChange: (client: string) => void;
  activeOnly: boolean;
  onActiveOnlyChange: (checked: boolean) => void;
  showNewForm: boolean;
  onToggleNewForm: () => void;
  newDraft: NewSessionDraft;
  onNewDraftChange: (patch: Partial<NewSessionDraft>) => void;
  creatingSession: boolean;
  onCreateSession: (e: React.FormEvent) => void;
  llmProviders: LlmProviderRecord[];
  installedRuntimes: InstalledRuntimeInfo[];
  grouped: {
    active: ScannedSessionItem[];
    recent: ScannedSessionItem[];
    archive: ScannedSessionItem[];
  };
  openGroups: { active: boolean; recent: boolean; archive: boolean };
  onToggleGroup: (key: "active" | "recent" | "archive") => void;
  filteredCount: number;
  totalCount: number;
  activeSessionId: string | null;
  asksBySession: Map<string, ApprovalAsk[]>;
  onSelectSession: (id: string) => void;
  onLoadMore: () => void;
}

export const SessionListRail: React.FC<SessionListRailProps> = ({
  lang,
  railCollapsed,
  onToggleCollapse,
  searchQuery,
  onSearchQueryChange,
  clientFilter,
  onClientFilterChange,
  activeOnly,
  onActiveOnlyChange,
  showNewForm,
  onToggleNewForm,
  newDraft,
  onNewDraftChange,
  creatingSession,
  onCreateSession,
  llmProviders,
  installedRuntimes,
  grouped,
  openGroups,
  onToggleGroup,
  filteredCount,
  totalCount,
  activeSessionId,
  asksBySession,
  onSelectSession,
  onLoadMore,
}) => {
  const zh = lang === "zh";

  const renderSessionCard = (s: ScannedSessionItem) => {
    const pendingCount = (asksBySession.get(s.id) ?? []).length;
    const active = activeSessionId === s.id;
    return (
      <button
        key={s.id}
        type="button"
        className={`session-rail-item${active ? " active" : ""}`}
        onClick={() => onSelectSession(s.id)}
      >
        <div className="session-rail-item-top">
          <span className="session-title-small">{s.title}</span>
          <span className={phaseBadgeClass(s.phase)}>{s.phase}</span>
        </div>
        <div className="session-rail-meta">
          <span className="mono">{fmtClientLabel(s.client)}</span>
          {s.source.kind === "mtime" && <span className="md-pill warn">mtime</span>}
          {pendingCount > 0 && <span className="md-pill warn">{pendingCount} ask</span>}
          <span>{fmtRelativeTime(s.updatedAt, lang)}</span>
        </div>
      </button>
    );
  };

  return (
    <aside className="card session-rail">
      <div className="session-rail-head">
        <input
          className="input-search"
          value={searchQuery}
          onChange={(e) => onSearchQueryChange(e.target.value)}
          placeholder={t(lang, "searchSessionsPlaceholder")}
        />
        <button
          type="button"
          className="btn"
          onClick={onToggleCollapse}
          title={zh ? "折叠/展开侧栏" : "Toggle rail"}
        >
          {railCollapsed ? "»" : "«"}
        </button>
      </div>

      {!railCollapsed && (
        <div style={{ display: "grid", gap: 6, marginBottom: 8 }}>
          <button type="button" className="btn btn-primary" onClick={onToggleNewForm}>
            {t(lang, "newSessionBtn")}
          </button>

          <div className="row-between" style={{ gap: 6 }}>
            <select
              className="select"
              value={clientFilter}
              onChange={(e) => onClientFilterChange(e.target.value)}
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
              <option value="hermes">Hermes Agent</option>
              <option value="agy">Antigravity (agy)</option>
            </select>
            <label className="chip-toggle">
              <input
                type="checkbox"
                checked={activeOnly}
                onChange={(e) => onActiveOnlyChange(e.target.checked)}
              />
              <span>{zh ? "活跃" : "Active"}</span>
            </label>
          </div>
          <span className="muted" style={{ fontSize: 11 }}>
            {filteredCount} / {totalCount}
          </span>
        </div>
      )}

      <SlideDrawer
        open={showNewForm}
        onClose={onToggleNewForm}
        title={zh ? "新建原生对话 / 启动 CLI 会话" : "New Chat / Launch CLI Session"}
        subtitle={zh ? "支持本地 LLM 供应商与已安装 Agent CLI" : "Native LLM or local CLI"}
        testId="drawer-new-session"
      >
        <form className="md-new-session-form" style={{ border: "none", padding: 0, background: "transparent" }} onSubmit={onCreateSession}>
          <label className="md-field">
            <span>{zh ? "运行时 / 供应商" : "Runtime / Provider"}</span>
            <select
              className="select"
              value={newDraft.runtime}
              onChange={(e) => onNewDraftChange({ runtime: e.target.value })}
            >
              <option value="llm">{zh ? "原生 LLM 对话 (自带 API)" : "Native LLM Chat"}</option>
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

          {newDraft.runtime === "llm" && llmProviders.length > 0 && (
            <label className="md-field">
              <span>{zh ? "LLM 供应商" : "Provider"}</span>
              <select
                className="select"
                value={newDraft.providerId}
                onChange={(e) => onNewDraftChange({ providerId: e.target.value })}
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
              value={newDraft.model}
              onChange={(e) => onNewDraftChange({ model: e.target.value })}
              placeholder={zh ? "如 gpt-4.1 / claude-sonnet-4-5" : "e.g. gpt-4.1"}
            />
          </label>

          <label className="md-field">
            <span>{zh ? "思考强度" : "Reasoning Effort"}</span>
            <select
              className="select"
              value={newDraft.effort}
              onChange={(e) => onNewDraftChange({ effort: e.target.value })}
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
              value={newDraft.projectPath}
              onChange={(e) => onNewDraftChange({ projectPath: e.target.value })}
              placeholder="E:\path\to\workspace"
            />
          </label>

          <label className="md-field">
            <span>{zh ? "会话标题（可选）" : "Title (optional)"}</span>
            <input
              className="input"
              value={newDraft.title}
              onChange={(e) => onNewDraftChange({ title: e.target.value })}
              placeholder={zh ? "新任务对话" : "New session title"}
            />
          </label>

          <label className="md-field">
            <span>{zh ? "首条指令（可选）" : "Initial Prompt (optional)"}</span>
            <textarea
              className="input"
              rows={2}
              value={newDraft.prompt}
              onChange={(e) => onNewDraftChange({ prompt: e.target.value })}
              placeholder={zh ? "创建后立即发送…" : "Send immediately after creating…"}
            />
          </label>

          <div style={{ display: "flex", gap: 6 }}>
            <button type="submit" className="btn btn-primary" disabled={creatingSession}>
              {creatingSession ? "…" : zh ? "创建并打开" : "Create & Open"}
            </button>
            <button type="button" className="btn" onClick={onToggleNewForm}>
              {zh ? "取消" : "Cancel"}
            </button>
          </div>
        </form>
      </SlideDrawer>

      {!railCollapsed && (
        <div className="session-rail-scroll">
          <button type="button" className="group-header" onClick={() => onToggleGroup("active")}>
            <span>
              {openGroups.active ? "▾" : "▸"} {t(lang, "groupActiveWaiting")}
            </span>
            <span className="md-pill">{grouped.active.length}</span>
          </button>
          {openGroups.active && grouped.active.map(renderSessionCard)}

          <button type="button" className="group-header" onClick={() => onToggleGroup("recent")}>
            <span>
              {openGroups.recent ? "▾" : "▸"} {t(lang, "groupRecent24h")}
            </span>
            <span className="md-pill">{grouped.recent.length}</span>
          </button>
          {openGroups.recent && grouped.recent.map(renderSessionCard)}

          <button type="button" className="group-header" onClick={() => onToggleGroup("archive")}>
            <span>
              {openGroups.archive ? "▾" : "▸"} {t(lang, "groupArchive")}
            </span>
            <span className="md-pill">{grouped.archive.length}</span>
          </button>
          {openGroups.archive && grouped.archive.map(renderSessionCard)}

          {filteredCount < totalCount && (
            <button
              type="button"
              className="btn"
              style={{ width: "100%", marginTop: 8 }}
              onClick={onLoadMore}
            >
              {t(lang, "loadMore")} ({filteredCount}/{totalCount})
            </button>
          )}

          {filteredCount === 0 && (
            <div className="empty-box" style={{ padding: 20 }}>
              <p>{t(lang, "noSessions")}</p>
            </div>
          )}
        </div>
      )}
    </aside>
  );
};
