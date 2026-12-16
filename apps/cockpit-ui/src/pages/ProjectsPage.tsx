import React, { useCallback, useEffect, useMemo, useState } from "react";
import { FilePreviewer } from "../components/FilePreviewer";
import { WorkbenchPanel } from "../components/WorkbenchPanel";
import type { ProjectRecord } from "../contracts/types";
import type { ScannedSessionItem } from "../lib/apiTypes";
import { DeckClient } from "../lib/client";
import { fmtClientLabel, phaseBadgeClass } from "../lib/format";
import { t, type Lang } from "../lib/i18n";
import { jumpToSessionWindow } from "../lib/tauriBridge";

interface ProjectsPageProps {
  client: DeckClient | null;
  lang: Lang;
  projects: ProjectRecord[];
  sessions: ScannedSessionItem[];
  startFolders: Record<string, { folders: string[]; withoutFolder: boolean; app: string }>;
  initialProjectId?: string | null;
  onRefreshProjects: () => Promise<void>;
  onNotice: (msg: string) => void;
}

type ProjectTab = "files" | "workbench" | "sessions" | "budget";

function folderBasename(p: string): string {
  const parts = p.replace(/[\\/]+$/, "").split(/[\\/]/);
  return parts[parts.length - 1] || p;
}

export const ProjectsPage: React.FC<ProjectsPageProps> = ({
  client,
  lang,
  projects,
  sessions,
  startFolders,
  initialProjectId,
  onRefreshProjects,
  onNotice,
}) => {
  const zh = lang === "zh";
  const [selectedId, setSelectedId] = useState<string>(initialProjectId ?? "");
  const [subTab, setSubTab] = useState<ProjectTab>("files");
  const [name, setName] = useState("");
  const [rootPath, setRootPath] = useState("");
  const [repoKind, setRepoKind] = useState("git");
  const [defaultBranch, setDefaultBranch] = useState("main");
  const [rulesPath, setRulesPath] = useState("");
  const [budgetInput, setBudgetInput] = useState("");
  const [projectSessions, setProjectSessions] = useState<ScannedSessionItem[]>([]);
  const [replyDrafts, setReplyDrafts] = useState<Record<string, string>>({});
  const [creating, setCreating] = useState(false);

  useEffect(() => {
    if (initialProjectId && projects.some((p) => p.id === initialProjectId)) {
      setSelectedId(initialProjectId);
    }
  }, [initialProjectId, projects]);

  useEffect(() => {
    if (projects.length > 0 && !projects.some((p) => p.id === selectedId)) {
      setSelectedId(projects[0].id);
    } else if (projects.length === 0) {
      setSelectedId("");
    }
  }, [projects, selectedId]);

  const selectedProject = useMemo(
    () => projects.find((p) => p.id === selectedId) ?? null,
    [projects, selectedId]
  );

  const detectedFolders = useMemo(() => {
    const existingRoots = new Set(projects.map((p) => p.rootPath.toLowerCase()));
    const candidates = new Set<string>();
    for (const entry of Object.values(startFolders ?? {})) {
      for (const f of entry.folders ?? []) {
        if (f && !existingRoots.has(f.toLowerCase())) candidates.add(f);
      }
    }
    for (const s of sessions) {
      if (s.projectPath && !existingRoots.has(s.projectPath.toLowerCase())) {
        candidates.add(s.projectPath);
      }
    }
    return Array.from(candidates).slice(0, 12);
  }, [projects, startFolders, sessions]);

  const loadProjectSessions = useCallback(async () => {
    if (!client || !selectedProject) {
      setProjectSessions([]);
      return;
    }
    try {
      const res = await client.searchSessions({
        projectPath: selectedProject.rootPath,
        limit: 30,
        offset: 0,
      });
      setProjectSessions(res.sessions);
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    }
  }, [client, selectedProject, onNotice]);

  useEffect(() => {
    if (subTab === "sessions") {
      void loadProjectSessions();
    }
  }, [subTab, loadProjectSessions]);

  const handleCreate = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!client || !name.trim() || !rootPath.trim()) return;
    setCreating(true);
    try {
      const parsedBudget = budgetInput.trim() ? Number(budgetInput.trim()) : null;
      const res = await client.createProject({
        name: name.trim(),
        rootPath: rootPath.trim(),
        repoKind,
        defaultBranch: defaultBranch.trim() || undefined,
        rulesPath: rulesPath.trim() || undefined,
        budgetUsd: parsedBudget !== null && Number.isFinite(parsedBudget) ? parsedBudget : null,
      });
      setName("");
      setRootPath("");
      setRulesPath("");
      setBudgetInput("");
      await onRefreshProjects();
      setSelectedId(res.project.id);
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setCreating(false);
    }
  };

  return (
    <div className="split-pane">
      <aside className="split-rail">
        <div className="card-head">
          <strong style={{ fontSize: 12.5 }}>{t(lang, "navProjects")}</strong>
          <span className="md-pill tabular-nums">{projects.length}</span>
        </div>

        {projects.length === 0 ? (
          <div className="muted" style={{ fontSize: 11.5, padding: "6px 2px" }}>
            {zh ? "尚未登记项目工作区" : "No projects registered yet"}
          </div>
        ) : (
          projects.map((p) => (
            <button
              key={p.id}
              type="button"
              className={`session-rail-item ${selectedId === p.id ? "active" : ""}`}
              onClick={() => setSelectedId(p.id)}
            >
              <div className="session-rail-title">{p.name}</div>
              <div className="muted mono" style={{ fontSize: 10.5, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                {p.rootPath}
              </div>
            </button>
          ))
        )}

        {detectedFolders.length > 0 && (
          <div style={{ display: "grid", gap: 6, marginTop: 6 }}>
            <div className="muted" style={{ fontSize: 11, fontWeight: 600 }}>
              {t(lang, "projectsImportFolders")}
            </div>
            {detectedFolders.map((folder) => (
              <button
                key={folder}
                type="button"
                className="md-btn sm"
                style={{ justifyContent: "flex-start", overflow: "hidden", textOverflow: "ellipsis" }}
                title={folder}
                onClick={async () => {
                  if (!client) return;
                  try {
                    const res = await client.createProject({
                      name: folderBasename(folder),
                      rootPath: folder,
                      repoKind: "git",
                    });
                    await onRefreshProjects();
                    setSelectedId(res.project.id);
                  } catch (err) {
                    onNotice(err instanceof Error ? err.message : String(err));
                  }
                }}
              >
                + {folderBasename(folder)}
              </button>
            ))}
          </div>
        )}
      </aside>

      <div className="split-main">
        <form className="card" onSubmit={handleCreate}>
          <div className="card-head">
            <h2 className="card-title">{t(lang, "projectsCreate")}</h2>
            <button
              type="submit"
              className="md-btn sm primary"
              disabled={creating || !name.trim() || !rootPath.trim()}
            >
              {creating ? "…" : t(lang, "projectsCreate")}
            </button>
          </div>
          <div className="form-grid">
            <input
              className="md-input"
              placeholder={zh ? "项目名称（如 magpie-deck）" : "Project name"}
              value={name}
              onChange={(e) => setName(e.target.value)}
            />
            <input
              className="md-input"
              placeholder={zh ? "仓库根目录绝对路径" : "Root path (absolute)"}
              value={rootPath}
              onChange={(e) => setRootPath(e.target.value)}
            />
            <select
              className="md-select"
              value={repoKind}
              onChange={(e) => setRepoKind(e.target.value)}
            >
              <option value="git">Git Repository</option>
              <option value="dir">Plain Directory</option>
            </select>
            <input
              className="md-input"
              placeholder={zh ? "默认分支 (main)" : "Default branch (main)"}
              value={defaultBranch}
              onChange={(e) => setDefaultBranch(e.target.value)}
            />
            <input
              className="md-input"
              placeholder={zh ? "规则文件路径 (AGENTS.md)" : "Rules path (optional)"}
              value={rulesPath}
              onChange={(e) => setRulesPath(e.target.value)}
            />
            <input
              className="md-input"
              type="number"
              step="0.01"
              min="0"
              placeholder={zh ? "预算上限 USD (可选)" : "Budget USD (optional)"}
              value={budgetInput}
              onChange={(e) => setBudgetInput(e.target.value)}
            />
          </div>
        </form>

        {selectedProject && (
          <div className="card">
            <div className="card-head">
              <div>
                <h2 className="card-title">{selectedProject.name}</h2>
                <div className="muted mono" style={{ fontSize: 11 }}>
                  {selectedProject.rootPath}
                </div>
              </div>
              <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                <div className="tab-strip">
                  <button
                    type="button"
                    className={`md-btn sm ${subTab === "files" ? "primary" : ""}`}
                    onClick={() => setSubTab("files")}
                  >
                    {zh ? "文件预览" : "Files"}
                  </button>
                  <button
                    type="button"
                    className={`md-btn sm ${subTab === "workbench" ? "primary" : ""}`}
                    onClick={() => setSubTab("workbench")}
                  >
                    {zh ? "Worktree / Diff / 检查点" : "Worktrees & Diff & Checkpoints"}
                  </button>
                  <button
                    type="button"
                    className={`md-btn sm ${subTab === "sessions" ? "primary" : ""}`}
                    onClick={() => setSubTab("sessions")}
                  >
                    {zh ? "项目会话" : "Project Sessions"}
                  </button>
                  <button
                    type="button"
                    className={`md-btn sm ${subTab === "budget" ? "primary" : ""}`}
                    onClick={() => setSubTab("budget")}
                  >
                    {zh ? "预算与规则" : "Budget & Rules"}
                  </button>
                </div>
                <button
                  type="button"
                  className="md-btn sm danger"
                  onClick={async () => {
                    if (!client) return;
                    try {
                      await client.deleteProject(selectedProject.id);
                      await onRefreshProjects();
                    } catch (err) {
                      onNotice(err instanceof Error ? err.message : String(err));
                    }
                  }}
                >
                  {zh ? "删除" : "Delete"}
                </button>
              </div>
            </div>

            {subTab === "files" && (
              <div style={{ minHeight: 460, display: "flex" }}>
                <FilePreviewer
                  client={client}
                  lang={lang}
                  rootPath={selectedProject.rootPath}
                  onNotice={onNotice}
                />
              </div>
            )}

            {subTab === "workbench" && (
              <WorkbenchPanel
                client={client}
                lang={lang}
                defaultRepo={selectedProject.rootPath}
                onNotice={onNotice}
              />
            )}

            {subTab === "sessions" && (
              <div className="session-list">
                {projectSessions.length === 0 ? (
                  <div className="empty-box">{t(lang, "noSessions")}</div>
                ) : (
                  projectSessions.map((s) => (
                    <div key={s.id} className="session-card">
                      <div className="session-top">
                        <span className="session-title privacy-blur">{s.title || s.id}</span>
                        <div style={{ display: "flex", gap: 6 }}>
                          <span className={phaseBadgeClass(s.phase)}>{s.phase}</span>
                          <span className="md-pill">{fmtClientLabel(s.client)}</span>
                          <button
                            type="button"
                            className="md-btn sm"
                            onClick={() => void jumpToSessionWindow(s.id, s.client, s.projectPath)}
                          >
                            {t(lang, "jumpWindow")}
                          </button>
                        </div>
                      </div>
                      <div className="reply-row">
                        <input
                          className="md-input"
                          placeholder={t(lang, "replyPlaceholder")}
                          value={replyDrafts[s.id] ?? ""}
                          onChange={(e) =>
                            setReplyDrafts((d) => ({ ...d, [s.id]: e.target.value }))
                          }
                        />
                        <button
                          type="button"
                          className="md-btn sm primary"
                          onClick={async () => {
                            const text = (replyDrafts[s.id] ?? "").trim();
                            if (!client || !text) return;
                            try {
                              const res = await client.sendMessage(s.id, text);
                              setReplyDrafts((d) => ({ ...d, [s.id]: "" }));
                              onNotice(`${res.state}: ${res.id}`);
                            } catch (err) {
                              onNotice(err instanceof Error ? err.message : String(err));
                            }
                          }}
                        >
                          {t(lang, "sendReply")}
                        </button>
                      </div>
                    </div>
                  ))
                )}
              </div>
            )}

            {subTab === "budget" && (
              <div className="quota-grid">
                <div className="switch-row">
                  <span>{zh ? "仓库类型" : "Repository Kind"}</span>
                  <span className="mono">{selectedProject.repoKind}</span>
                </div>
                <div className="switch-row">
                  <span>{zh ? "默认分支" : "Default Branch"}</span>
                  <span className="mono">{selectedProject.defaultBranch || "—"}</span>
                </div>
                <div className="switch-row">
                  <span>{zh ? "规则路径" : "Rules Path"}</span>
                  <span className="mono">{selectedProject.rulesPath || "—"}</span>
                </div>
                <div className="switch-row">
                  <span>{zh ? "项目预算上限 (USD)" : "Project Budget (USD)"}</span>
                  <span className="mono tabular-nums">
                    {selectedProject.budgetUsd !== null
                      ? `$${selectedProject.budgetUsd.toFixed(2)}`
                      : "—"}
                  </span>
                </div>
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
};
