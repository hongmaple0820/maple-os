import React from "react";
import type { ApprovalAsk, BotGroupRecord, ProjectRecord } from "../contracts/types";
import type { ScannedSessionItem } from "../lib/apiTypes";
import { fmtClientLabel } from "../lib/format";
import type { Lang } from "../lib/i18n";
import type { WorkspaceTarget } from "../state/workspaceStore";

interface EmptyWorkbenchHeroProps {
  lang: Lang;
  projects: ProjectRecord[];
  sessions: ScannedSessionItem[];
  botGroups: BotGroupRecord[];
  asks: ApprovalAsk[];
  onlinePeersCount: number;
  onSelectTarget: (target: WorkspaceTarget) => void;
  onCreateSession: () => void;
  onCreateGroup: () => void;
  onAddProject: () => void;
  onOpenWorkflows: () => void;
}

export const EmptyWorkbenchHero: React.FC<EmptyWorkbenchHeroProps> = ({
  lang,
  projects,
  sessions,
  botGroups,
  asks,
  onlinePeersCount,
  onSelectTarget,
  onCreateSession,
  onCreateGroup,
  onAddProject,
  onOpenWorkflows,
}) => {
  const zh = lang === "zh";
  const runningCount = sessions.filter(
    (s) => s.phase === "running" || s.phase === "waiting"
  ).length;

  return (
    <div className="ws-hero-empty" data-testid="ws-empty-hero">
      <div className="ws-hero-inner">
        <div className="ws-hero-eyebrow">MapleOS · AI Native Workstation</div>
        <h2 className="ws-hero-title">
          {zh
            ? "一个工作空间，统一指挥全部 Agent 与设备"
            : "One unified workspace for all your agents & devices"}
        </h2>
        <p className="ws-hero-sub">
          {zh
            ? "从左侧工作区树直接切入任意单 Agent 会话、多 Bot 协作群组或项目代码空间，或立即发起新任务。"
            : "Pick any session, multi-bot group, or project from the left tree—or launch a new room right away."}
        </p>

        <div className="ws-hero-stats">
          <div className="ws-hero-stat">
            <span className="ws-hero-stat-val tabular-nums">{runningCount}</span>
            <span className="ws-hero-stat-lbl">{zh ? "活跃 Agent" : "Live Agents"}</span>
          </div>
          <div className="ws-hero-stat">
            <span className={`ws-hero-stat-val tabular-nums${asks.length > 0 ? " is-warn" : ""}`}>
              {asks.length}
            </span>
            <span className="ws-hero-stat-lbl">{zh ? "待你审批" : "Needs You"}</span>
          </div>
          <div className="ws-hero-stat">
            <span className="ws-hero-stat-val tabular-nums">{projects.length}</span>
            <span className="ws-hero-stat-lbl">{zh ? "项目工作区" : "Projects"}</span>
          </div>
          <div className="ws-hero-stat">
            <span className="ws-hero-stat-val tabular-nums">{onlinePeersCount + 1}</span>
            <span className="ws-hero-stat-lbl">{zh ? "在线设备" : "Devices"}</span>
          </div>
        </div>

        <div className="ws-hero-actions">
          <button type="button" className="md-btn primary" onClick={onCreateSession}>
            {zh ? "+ 新建 Agent 会话" : "+ New Agent Session"}
          </button>
          <button type="button" className="md-btn" onClick={onCreateGroup}>
            {zh ? "@ 新建多 Bot 群组" : "@ New Multi-Bot Group"}
          </button>
          <button type="button" className="md-btn" onClick={onAddProject}>
            {zh ? "绑定本地项目" : "Add Project"}
          </button>
          <button type="button" className="md-btn" onClick={onOpenWorkflows}>
            {zh ? "运行 SCALE 工作流" : "Run SCALE Workflow"}
          </button>
        </div>

        {(sessions.length > 0 || botGroups.length > 0) && (
          <div className="ws-hero-recent">
            <div className="ws-hero-recent-title">
              {zh ? "快速继续最近房间" : "Resume Recent Rooms"}
            </div>
            <div className="ws-hero-recent-grid">
              {botGroups.slice(0, 2).map((g) => (
                <button
                  key={g.id}
                  type="button"
                  className="ws-hero-recent-card"
                  onClick={() => onSelectTarget({ kind: "group", groupId: g.id })}
                >
                  <span className="ws-rail-tag is-group">@</span>
                  <div style={{ minWidth: 0, textAlign: "left" }}>
                    <div className="ws-hero-recent-name">{g.name}</div>
                    <div className="muted mono" style={{ fontSize: 10.5 }}>
                      {g.memberBotIds.length} Bots · {g.routingMode}
                    </div>
                  </div>
                </button>
              ))}
              {sessions.slice(0, 4).map((s) => (
                <button
                  key={s.id}
                  type="button"
                  className="ws-hero-recent-card"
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
                  <div style={{ minWidth: 0, textAlign: "left" }}>
                    <div className="ws-hero-recent-name">{s.title || s.id}</div>
                    <div className="muted mono" style={{ fontSize: 10.5 }}>
                      {fmtClientLabel(s.client)} · {s.phase}
                    </div>
                  </div>
                </button>
              ))}
            </div>
          </div>
        )}
      </div>
    </div>
  );
};
