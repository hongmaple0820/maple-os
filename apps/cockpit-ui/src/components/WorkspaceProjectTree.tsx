import React, { useMemo, useState } from "react";
import type { BotGroupRecord, ProjectRecord, RunSnapshot } from "../contracts/types";
import type { ScannedSessionItem } from "../lib/apiTypes";
import type { Lang } from "../lib/i18n";

interface WorkspaceProjectTreeProps {
  lang: Lang;
  projects: ProjectRecord[];
  sessions: ScannedSessionItem[];
  botGroups: BotGroupRecord[];
  collabRuns: RunSnapshot[];
  activeProjectId: string | null;
  onSelectProject: (projectId: string) => void;
  onSelectSession: (sessionId: string) => void;
  onSelectGroup: (groupId: string) => void;
  onSelectRun: (runId: string) => void;
}

function normPath(raw?: string | null): string {
  return (raw ?? "").trim().replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
}

export const WorkspaceProjectTree: React.FC<WorkspaceProjectTreeProps> = ({
  lang,
  projects,
  sessions,
  botGroups,
  collabRuns,
  activeProjectId,
  onSelectProject,
  onSelectSession,
  onSelectGroup,
  onSelectRun,
}) => {
  const zh = lang === "zh";
  const [expandedIds, setExpandedIds] = useState<Record<string, boolean>>({});

  const tree = useMemo(() => {
    return projects.slice(0, 8).map((proj) => {
      const pNorm = normPath(proj.rootPath);
      const projSessions = sessions
        .filter((s) => {
          const sNorm = normPath(s.projectPath);
          return pNorm && sNorm && (sNorm === pNorm || sNorm.startsWith(`${pNorm}/`));
        })
        .slice(0, 4);
      const projGroups = botGroups
        .filter(
          (g) =>
            g.defaultProjectId === proj.id ||
            (pNorm && normPath(g.workspaceRoot) === pNorm)
        )
        .slice(0, 3);
      const projRuns = collabRuns
        .filter((r) => r.run.projectId === proj.id)
        .slice(0, 3);

      return { proj, projSessions, projGroups, projRuns };
    });
  }, [projects, sessions, botGroups, collabRuns]);

  if (tree.length === 0) return null;

  return (
    <div className="ws-project-tree" data-testid="workspace-project-tree">
      <div className="nav-divider" style={{ marginTop: 4 }}>
        {zh ? `项目工作区 (${projects.length})` : `Workspaces (${projects.length})`}
      </div>
      <div className="ws-tree-list">
        {tree.map(({ proj, projSessions, projGroups, projRuns }) => {
          const totalChildren = projSessions.length + projGroups.length + projRuns.length;
          const isOpen = expandedIds[proj.id] ?? (proj.id === activeProjectId || tree.length <= 2);
          return (
            <div key={proj.id} className="ws-tree-node">
              <div className="ws-tree-proj-row">
                <button
                  type="button"
                  className="ws-tree-chevron"
                  aria-label={isOpen ? "Collapse project" : "Expand project"}
                  onClick={() =>
                    setExpandedIds((prev) => ({ ...prev, [proj.id]: !isOpen }))
                  }
                >
                  {totalChildren > 0 ? (isOpen ? "▾" : "▸") : "·"}
                </button>
                <button
                  type="button"
                  className={`ws-tree-proj-btn${activeProjectId === proj.id ? " active" : ""}`}
                  title={proj.rootPath}
                  onClick={() => onSelectProject(proj.id)}
                >
                  <span className="ws-tree-proj-name">{proj.name}</span>
                  {totalChildren > 0 && (
                    <span className="ws-tree-count tabular-nums">{totalChildren}</span>
                  )}
                </button>
              </div>

              {isOpen && totalChildren > 0 && (
                <div className="ws-tree-children">
                  {projSessions.map((s) => (
                    <button
                      key={s.id}
                      type="button"
                      className="ws-tree-leaf"
                      title={s.title}
                      onClick={() => onSelectSession(s.id)}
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
                      <span className="ws-tree-leaf-label">{s.title}</span>
                    </button>
                  ))}
                  {projGroups.map((g) => (
                    <button
                      key={g.id}
                      type="button"
                      className="ws-tree-leaf"
                      title={g.name}
                      onClick={() => onSelectGroup(g.id)}
                    >
                      <span className="ws-leaf-tag">@</span>
                      <span className="ws-tree-leaf-label">{g.name}</span>
                    </button>
                  ))}
                  {projRuns.map((r) => (
                    <button
                      key={r.run.id}
                      type="button"
                      className="ws-tree-leaf"
                      title={r.run.objective}
                      onClick={() => onSelectRun(r.run.id)}
                    >
                      <span className="ws-leaf-tag">⬡</span>
                      <span className="ws-tree-leaf-label">{r.run.objective}</span>
                    </button>
                  ))}
                </div>
              )}
            </div>
          );
        })}
      </div>
    </div>
  );
};
