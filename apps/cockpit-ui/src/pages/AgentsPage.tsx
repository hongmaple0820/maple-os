import React, { useCallback, useEffect, useState } from "react";
import type {
  AgentDefinitionRecord,
  AgentInstanceRecord,
  LlmProviderRecord,
  ProjectRecord,
  RunSnapshot,
} from "../contracts/types";
import type {
  HudSnapshotPayload,
  InstalledRuntimeInfo,
  ModelCatalogGroup,
} from "../lib/apiTypes";
import { DeckClient } from "../lib/client";
import { fmtClientLabel, fmtRelativeTime } from "../lib/format";
import { t, type Lang } from "../lib/i18n";
import { WorkflowsCenter } from "../components/WorkflowsCenter";
import { CollabPage } from "./CollabPage";

interface AgentsPageProps {
  client: DeckClient | null;
  lang: Lang;
  snapshot: HudSnapshotPayload | null;
  projects: ProjectRecord[];
  instances: AgentInstanceRecord[];
  definitions: AgentDefinitionRecord[];
  collabRuns?: RunSnapshot[];
  installedRuntimes?: InstalledRuntimeInfo[];
  modelCatalog?: ModelCatalogGroup[];
  llmProviders?: LlmProviderRecord[];
  initialTab?: AgentTab;
  initialRunId?: string | null;
  onRefreshAgents: () => Promise<void>;
  onNotice: (msg: string) => void;
}

export type AgentTab = "workflows" | "collab" | "instances" | "definitions";

export const AgentsPage: React.FC<AgentsPageProps> = ({
  client,
  lang,
  snapshot,
  projects,
  instances,
  definitions,
  collabRuns,
  installedRuntimes = [],
  modelCatalog = [],
  llmProviders = [],
  initialTab = "workflows",
  initialRunId,
  onRefreshAgents,
  onNotice,
}) => {
  const zh = lang === "zh";
  const [tab, setTab] = useState<AgentTab>(initialRunId ? "collab" : initialTab);
  const [focusedRunId, setFocusedRunId] = useState<string | null>(initialRunId ?? null);

  useEffect(() => {
    if (initialRunId) {
      setFocusedRunId(initialRunId);
      setTab("collab");
    }
  }, [initialRunId]);

  // Spawn instance form state
  const [spawnDefId, setSpawnDefId] = useState("");
  const [spawnProjectId, setSpawnProjectId] = useState("");
  const [spawnClient, setSpawnClient] = useState("claude");
  const [spawnModel, setSpawnModel] = useState("");
  const [spawnEffort, setSpawnEffort] = useState("");
  const [spawnCwd, setSpawnCwd] = useState("");
  const [spawnPrompt, setSpawnPrompt] = useState("");
  const [spawnResumeId, setSpawnResumeId] = useState("");
  const [spawning, setSpawning] = useState(false);
  const [followupDrafts, setFollowupDrafts] = useState<Record<string, string>>({});

  // Log viewer state
  const [logInstanceId, setLogInstanceId] = useState<string | null>(null);
  const [logContent, setLogContent] = useState("");
  const [logOffset, setLogOffset] = useState(0);
  const [logStatus, setLogStatus] = useState("");
  const [logTruncated, setLogTruncated] = useState(false);

  // Create definition form state
  const [defName, setDefName] = useState("");
  const [defRole, setDefRole] = useState("engineer");
  const [defRuntime, setDefRuntime] = useState("claude");
  const [defModel, setDefModel] = useState("");
  const [defEffort, setDefEffort] = useState("");
  const [defProjectId, setDefProjectId] = useState("");
  const [defPetSkin, setDefPetSkin] = useState("cyber");
  const [defNotes, setDefNotes] = useState("");
  const [defIsTemplate, setDefIsTemplate] = useState(true);

  const pollLogs = useCallback(
    async (id: string, offset: number, reset = false) => {
      if (!client) return;
      try {
        const res = await client.getAgentInstanceLogs(id, offset);
        setLogStatus(res.status);
        setLogTruncated(res.truncated);
        setLogOffset(res.nextOffset);
        setLogContent((prev) => (reset ? res.chunk : prev + res.chunk));
      } catch (err) {
        onNotice(err instanceof Error ? err.message : String(err));
      }
    },
    [client, onNotice]
  );

  useEffect(() => {
    if (!logInstanceId) return;
    const timer = setInterval(() => {
      if (logStatus === "running" || logStatus === "starting" || !logStatus) {
        void pollLogs(logInstanceId, logOffset, false);
      }
    }, 2000);
    return () => clearInterval(timer);
  }, [logInstanceId, logOffset, logStatus, pollLogs]);

  const openLogs = (id: string) => {
    setLogInstanceId(id);
    setLogContent("");
    setLogOffset(0);
    setLogStatus("");
    setLogTruncated(false);
    void pollLogs(id, 0, true);
  };

  const handleSpawn = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!client || !spawnCwd.trim() || !spawnPrompt.trim()) return;
    setSpawning(true);
    try {
      const res = await client.spawnAgentInstance({
        definitionId: spawnDefId || undefined,
        projectId: spawnProjectId || undefined,
        client: spawnClient.trim(),
        cwd: spawnCwd.trim(),
        prompt: spawnPrompt.trim(),
        resumeSessionId: spawnResumeId.trim() || undefined,
        model: spawnModel.trim() || undefined,
        reasoningEffort: spawnEffort.trim() || undefined,
      });
      setSpawnPrompt("");
      await onRefreshAgents();
      openLogs(res.instance.id);
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setSpawning(false);
    }
  };

  const handleCreateDefinition = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!client || !defName.trim()) return;
    try {
      await client.createAgentDefinition({
        name: defName.trim(),
        role: defRole.trim() || "engineer",
        runtimeId: defRuntime.trim() || "claude",
        model: defModel.trim() || undefined,
        reasoningEffort: defEffort.trim() || undefined,
        projectId: defProjectId || undefined,
        petSkin: defPetSkin,
        systemNotes: defNotes.trim(),
        isTemplate: defIsTemplate,
      });
      setDefName("");
      setDefModel("");
      setDefEffort("");
      setDefNotes("");
      await onRefreshAgents();
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    }
  };

  const detectedAgents = snapshot?.agents.agents ?? [];

  return (
    <>
      <div className="tab-strip">
        <button
          type="button"
          className={`md-btn sm ${tab === "workflows" ? "primary" : ""}`}
          onClick={() => setTab("workflows")}
        >
          {zh ? "内置工作流与治理 (5)" : "Built-In Workflows (5)"}
        </button>
        <button
          type="button"
          className={`md-btn sm ${tab === "collab" ? "primary" : ""}`}
          onClick={() => setTab("collab")}
        >
          {t(lang, "agentsTabCollab")} ({collabRuns?.length ?? 0})
        </button>
        <button
          type="button"
          className={`md-btn sm ${tab === "instances" ? "primary" : ""}`}
          onClick={() => setTab("instances")}
        >
          {t(lang, "agentsTabInstances")} ({instances.length})
        </button>
        <button
          type="button"
          className={`md-btn sm ${tab === "definitions" ? "primary" : ""}`}
          onClick={() => setTab("definitions")}
        >
          {t(lang, "agentsTabDefinitions")} ({definitions.length})
        </button>
      </div>

      {tab === "workflows" && (
        <WorkflowsCenter
          client={client}
          lang={lang}
          projects={projects}
          installedRuntimes={installedRuntimes}
          llmProviders={llmProviders}
          onWorkflowLaunched={(runId) => {
            setFocusedRunId(runId);
            setTab("collab");
          }}
          onRefresh={onRefreshAgents}
          onNotice={onNotice}
        />
      )}

      {tab === "collab" && (
        <CollabPage
          client={client}
          lang={lang}
          projects={projects}
          instances={instances}
          runs={collabRuns}
          installedRuntimes={installedRuntimes}
          modelCatalog={modelCatalog}
          llmProviders={llmProviders}
          initialRunId={focusedRunId}
          onRefresh={onRefreshAgents}
          onNotice={onNotice}
        />
      )}

      {tab === "instances" && (
        <>
          {installedRuntimes.length > 0 && (
            <div className="card" style={{ marginBottom: 12 }}>
              <div className="card-head">
                <h2 className="card-title">
                  {zh ? "Agent 平台适配与能力声明矩阵" : "Agent Runtime Adapter & Capability Matrix"}
                </h2>
                <span className="md-pill tabular-nums">
                  {installedRuntimes.filter((r) => r.installed).length}/{installedRuntimes.length}{" "}
                  {zh ? "可用" : "ready"}
                </span>
              </div>
              <div className="rt-matrix">
                {installedRuntimes.map((rt) => {
                  const caps = rt.capabilities;
                  return (
                    <div key={rt.id} className="rt-matrix-row">
                      <div className="rt-matrix-main">
                        <div style={{ display: "flex", alignItems: "center", gap: 6, flexWrap: "wrap" }}>
                          <strong style={{ fontSize: 12.5 }}>{rt.label}</strong>
                          <span className="md-pill mono">{rt.kind}</span>
                          <span className={`md-pill ${rt.installed ? "ok" : ""}`}>
                            {rt.installed ? (zh ? "就绪" : "Ready") : zh ? "未检测到" : "Missing"}
                          </span>
                          {caps?.truthSource && (
                            <span className="md-pill mono">truth:{caps.truthSource}</span>
                          )}
                        </div>
                        {caps && (
                          <div className="rt-cap-tags">
                            <span className={`md-pill ${caps.canSpawnManaged ? "ok" : ""}`}>
                              {caps.canSpawnManaged ? "✓" : "✕"} {zh ? "托管启动" : "Spawn"}
                            </span>
                            <span className={`md-pill ${caps.canResumeSession ? "ok" : ""}`}>
                              {caps.canResumeSession ? "✓" : "✕"} {zh ? "断点恢复" : "Resume"}
                            </span>
                            <span className={`md-pill ${caps.supportsStructuredChat ? "ok" : ""}`}>
                              {caps.supportsStructuredChat ? "✓" : "✕"} {zh ? "结构化对话" : "Chat"}
                            </span>
                            <span className={`md-pill ${caps.supportsBidirectionalAsk ? "ok" : ""}`}>
                              {caps.supportsBidirectionalAsk ? "✓" : "✕"} {zh ? "审批回写" : "Approvals"}
                            </span>
                            <span className={`md-pill ${caps.supportsModelPassthrough ? "ok" : ""}`}>
                              {caps.supportsModelPassthrough ? "✓" : "✕"} {zh ? "模型透传" : "Model"}
                            </span>
                            <span className={`md-pill ${caps.supportsReasoningEffort ? "ok" : ""}`}>
                              {caps.supportsReasoningEffort ? "✓" : "✕"} {zh ? "思考强度" : "Effort"}
                            </span>
                          </div>
                        )}
                        {caps?.limitations && caps.limitations.length > 0 && (
                          <div className="muted" style={{ fontSize: 11 }}>
                            {caps.limitations[0]}
                          </div>
                        )}
                      </div>
                    </div>
                  );
                })}
              </div>
            </div>
          )}
          <form className="card" onSubmit={handleSpawn}>
            <div className="card-head">
              <h2 className="card-title">
                {zh ? "启动受管 Agent 实例 (AgentSupervisor)" : "Spawn Managed Agent Instance"}
              </h2>
              <button
                type="submit"
                className="md-btn sm primary"
                disabled={spawning || !spawnCwd.trim() || !spawnPrompt.trim()}
              >
                {spawning ? "…" : zh ? "启动实例" : "Spawn Instance"}
              </button>
            </div>
            <div className="form-grid">
              <select
                className="md-select"
                value={spawnDefId}
                onChange={(e) => {
                  const id = e.target.value;
                  setSpawnDefId(id);
                  const found = definitions.find((d) => d.id === id);
                  if (found) {
                    setSpawnClient(found.runtimeId);
                    if (found.projectId) setSpawnProjectId(found.projectId);
                    if (found.model) setSpawnModel(found.model);
                    if (found.reasoningEffort) setSpawnEffort(found.reasoningEffort);
                  }
                }}
              >
                <option value="">{zh ? "无定义模板 (可选)" : "No Definition (optional)"}</option>
                {definitions.map((d) => (
                  <option key={d.id} value={d.id}>
                    {d.name} ({d.runtimeId})
                  </option>
                ))}
              </select>

              <select
                className="md-select"
                value={spawnProjectId}
                onChange={(e) => {
                  const id = e.target.value;
                  setSpawnProjectId(id);
                  const proj = projects.find((p) => p.id === id);
                  if (proj && !spawnCwd) setSpawnCwd(proj.rootPath);
                }}
              >
                <option value="">{zh ? "关联项目 (可选)" : "Link Project (optional)"}</option>
                {projects.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.name}
                  </option>
                ))}
              </select>

              <select
                className="md-select"
                value={spawnClient}
                onChange={(e) => setSpawnClient(e.target.value)}
              >
                <option value="claude">Claude Code</option>
                <option value="codex">Codex</option>
                <option value="opencode">OpenCode</option>
                <option value="gemini">Gemini CLI</option>
                <option value="qwen">Qwen CLI</option>
                <option value="dsh">DeepSeek Harness (dsh)</option>
                <option value="hermes">Hermes Agent</option>
                <option value="agy">Antigravity CLI (agy)</option>
              </select>

              <input
                className="md-input"
                placeholder={zh ? "模型（可选）" : "Model (optional)"}
                value={spawnModel}
                onChange={(e) => setSpawnModel(e.target.value)}
              />

              <select
                className="md-select"
                value={spawnEffort}
                onChange={(e) => setSpawnEffort(e.target.value)}
              >
                <option value="">{zh ? "思考强度：默认" : "Reasoning: default"}</option>
                <option value="low">low</option>
                <option value="medium">medium</option>
                <option value="high">high</option>
              </select>

              <input
                className="md-input"
                placeholder={zh ? "工作目录 cwd 绝对路径" : "Working directory (cwd)"}
                value={spawnCwd}
                onChange={(e) => setSpawnCwd(e.target.value)}
              />

              <input
                className="md-input"
                placeholder={zh ? "恢复会话 ID (可选)" : "Resume session ID (optional)"}
                value={spawnResumeId}
                onChange={(e) => setSpawnResumeId(e.target.value)}
              />
            </div>
            <input
              className="md-input"
              placeholder={zh ? "初始任务指令 Prompt…" : "Initial task prompt…"}
              value={spawnPrompt}
              onChange={(e) => setSpawnPrompt(e.target.value)}
            />
          </form>

          <div className="card">
            <div className="card-head">
              <h2 className="card-title">{t(lang, "liveInstances")}</h2>
              <span className="md-pill tabular-nums">{instances.length}</span>
            </div>
            {instances.length === 0 ? (
              <div className="empty-box">
                {zh ? "暂无受管实例记录" : "No supervised agent instances yet."}
              </div>
            ) : (
              <div className="session-list">
                {instances.map((inst) => (
                  <div key={inst.id} className="session-card">
                    <div className="session-top">
                      <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                        <strong>{fmtClientLabel(inst.client)}</strong>
                        <span className="mono muted" style={{ fontSize: 11 }}>
                          {inst.id}
                        </span>
                      </div>
                      <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                        <span
                          className={`md-pill ${
                            inst.status === "running"
                              ? "live"
                              : inst.status === "failed" || inst.status === "errored"
                              ? "bad"
                              : ""
                          }`}
                        >
                          {inst.status}
                        </span>
                        {inst.model && <span className="md-pill mono">{inst.model}</span>}
                        {inst.pid != null && (
                          <span className="md-pill mono tabular-nums">PID {inst.pid}</span>
                        )}
                        {inst.exitCode != null && (
                          <span className="md-pill mono tabular-nums">exit {inst.exitCode}</span>
                        )}
                      </div>
                    </div>
                    <div className="session-meta">
                      <span className="mono">{inst.worktreePath}</span>
                      <span className="tabular-nums">
                        {fmtRelativeTime(inst.lastHeartbeatAt || inst.updatedAt, lang)}
                      </span>
                    </div>
                    <div style={{ display: "flex", gap: 6, flexWrap: "wrap", alignItems: "center" }}>
                      <button
                        type="button"
                        className="md-btn sm"
                        onClick={() => openLogs(inst.id)}
                      >
                        {zh ? "实时日志" : "Live Logs"}
                      </button>
                      <button
                        type="button"
                        className="md-btn sm"
                        onClick={async () => {
                          if (!client) return;
                          try {
                            const res = await client.restartAgentInstance(inst.id, {
                              model: spawnModel.trim() || undefined,
                            });
                            await onRefreshAgents();
                            openLogs(res.instance.id);
                          } catch (err) {
                            onNotice(err instanceof Error ? err.message : String(err));
                          }
                        }}
                      >
                        {zh ? "重启" : "Restart"}
                      </button>
                      {(inst.status === "running" || inst.status === "starting") && (
                        <button
                          type="button"
                          className="md-btn sm danger"
                          onClick={async () => {
                            if (!client) return;
                            try {
                              await client.stopAgentInstance(inst.id);
                              await onRefreshAgents();
                            } catch (err) {
                              onNotice(err instanceof Error ? err.message : String(err));
                            }
                          }}
                        >
                          Stop
                        </button>
                      )}
                    </div>
                    <div className="reply-row" style={{ marginTop: 6 }}>
                      <input
                        className="md-input"
                        placeholder={zh ? "追加指令并接续运行…" : "Follow-up prompt…"}
                        value={followupDrafts[inst.id] ?? ""}
                        onChange={(e) =>
                          setFollowupDrafts((d) => ({ ...d, [inst.id]: e.target.value }))
                        }
                      />
                      <button
                        type="button"
                        className="md-btn sm primary"
                        disabled={!(followupDrafts[inst.id] ?? "").trim()}
                        onClick={async () => {
                          const p = (followupDrafts[inst.id] ?? "").trim();
                          if (!client || !p) return;
                          try {
                            const res = await client.sendAgentInstanceFollowup(inst.id, {
                              prompt: p,
                              model: spawnModel.trim() || undefined,
                            });
                            setFollowupDrafts((d) => ({ ...d, [inst.id]: "" }));
                            await onRefreshAgents();
                            openLogs(res.instance.id);
                          } catch (err) {
                            onNotice(err instanceof Error ? err.message : String(err));
                          }
                        }}
                      >
                        {zh ? "追加指令" : "Send Follow-up"}
                      </button>
                    </div>
                  </div>
                ))}
              </div>
            )}
          </div>

          {logInstanceId && (
            <div className="card">
              <div className="card-head">
                <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                  <h3 className="card-title">
                    {zh ? "实例日志" : "Instance Logs"} · {logInstanceId}
                  </h3>
                  {logStatus && <span className="md-pill">{logStatus}</span>}
                  {logTruncated && <span className="md-pill warn">Truncated</span>}
                </div>
                <div style={{ display: "flex", gap: 6 }}>
                  <button
                    type="button"
                    className="md-btn sm"
                    onClick={() => void pollLogs(logInstanceId, logOffset, false)}
                  >
                    {t(lang, "refresh")}
                  </button>
                  <button
                    type="button"
                    className="md-btn sm"
                    onClick={() => setLogInstanceId(null)}
                  >
                    {zh ? "关闭" : "Close"}
                  </button>
                </div>
              </div>
              <pre className="log-viewer">
                {logContent || (zh ? "(等待输出…)" : "(waiting for output…)")}
              </pre>
            </div>
          )}
        </>
      )}

      {tab === "definitions" && (
        <>
          <form className="card" onSubmit={handleCreateDefinition}>
            <div className="card-head">
              <h2 className="card-title">
                {zh ? "创建 Agent 定义 / 角色模板" : "Create Agent Definition / Template"}
              </h2>
              <button type="submit" className="md-btn sm primary" disabled={!defName.trim()}>
                {zh ? "保存定义" : "Save Definition"}
              </button>
            </div>
            <div className="form-grid">
              <input
                className="md-input"
                placeholder={zh ? "名称（如 Rust Core Reviewer）" : "Definition name"}
                value={defName}
                onChange={(e) => setDefName(e.target.value)}
              />
              <input
                className="md-input"
                placeholder={zh ? "角色（engineer / reviewer）" : "Role"}
                value={defRole}
                onChange={(e) => setDefRole(e.target.value)}
              />
              <select
                className="md-select"
                value={defRuntime}
                onChange={(e) => setDefRuntime(e.target.value)}
              >
                <option value="claude">Claude Code</option>
                <option value="codex">Codex</option>
                <option value="opencode">OpenCode</option>
                <option value="gemini">Gemini CLI</option>
                <option value="qwen">Qwen CLI</option>
                <option value="dsh">DeepSeek Harness (dsh)</option>
              </select>
              <input
                className="md-input"
                placeholder={zh ? "默认模型（可选）" : "Default model (optional)"}
                value={defModel}
                onChange={(e) => setDefModel(e.target.value)}
              />
              <select
                className="md-select"
                value={defEffort}
                onChange={(e) => setDefEffort(e.target.value)}
              >
                <option value="">{zh ? "思考强度：默认" : "Reasoning: default"}</option>
                <option value="low">low</option>
                <option value="medium">medium</option>
                <option value="high">high</option>
              </select>
              <select
                className="md-select"
                value={defProjectId}
                onChange={(e) => setDefProjectId(e.target.value)}
              >
                <option value="">{zh ? "全局模板" : "Global Template"}</option>
                {projects.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.name}
                  </option>
                ))}
              </select>
              <select
                className="md-select"
                value={defPetSkin}
                onChange={(e) => setDefPetSkin(e.target.value)}
              >
                <option value="cyber">Pet: Cyber</option>
                <option value="ink">Pet: Ink</option>
                <option value="spirit">Pet: Spirit</option>
                <option value="pixel">Pet: Pixel</option>
              </select>
              <label className="switch-row" style={{ cursor: "pointer" }}>
                <span>{zh ? "设为模板" : "Template"}</span>
                <input
                  type="checkbox"
                  checked={defIsTemplate}
                  onChange={(e) => setDefIsTemplate(e.target.checked)}
                />
              </label>
            </div>
            <input
              className="md-input"
              placeholder={zh ? "系统职责备注 (System Notes)…" : "System notes…"}
              value={defNotes}
              onChange={(e) => setDefNotes(e.target.value)}
            />
          </form>

          <div className="two-col">
            <div className="card">
              <div className="card-head">
                <h2 className="card-title">{t(lang, "agentsTabDefinitions")}</h2>
                <span className="md-pill tabular-nums">{definitions.length}</span>
              </div>
              {definitions.length === 0 ? (
                <div className="empty-box">
                  {zh ? "暂无已保存的 Agent 定义" : "No saved agent definitions."}
                </div>
              ) : (
                <div className="quota-grid">
                  {definitions.map((d) => (
                    <div key={d.id} className="session-card">
                      <div className="session-top">
                        <strong>{d.name}</strong>
                        <div style={{ display: "flex", gap: 6 }}>
                          <span className="md-pill">{d.role}</span>
                          <span className="md-pill live">{d.runtimeId}</span>
                          {d.isTemplate && <span className="md-pill purple">Template</span>}
                        </div>
                      </div>
                      {d.systemNotes && (
                        <div className="muted" style={{ fontSize: 11.5 }}>
                          {d.systemNotes}
                        </div>
                      )}
                      <div style={{ display: "flex", gap: 6 }}>
                        <button
                          type="button"
                          className="md-btn sm primary"
                          onClick={() => {
                            setSpawnDefId(d.id);
                            setSpawnClient(d.runtimeId);
                            if (d.projectId) {
                              setSpawnProjectId(d.projectId);
                              const proj = projects.find((p) => p.id === d.projectId);
                              if (proj) setSpawnCwd(proj.rootPath);
                            }
                            setTab("instances");
                          }}
                        >
                          {zh ? "快速启动" : "Quick-Spawn"}
                        </button>
                        <button
                          type="button"
                          className="md-btn sm danger"
                          onClick={async () => {
                            if (!client) return;
                            try {
                              await client.deleteAgentDefinition(d.id);
                              await onRefreshAgents();
                            } catch (err) {
                              onNotice(err instanceof Error ? err.message : String(err));
                            }
                          }}
                        >
                          {zh ? "删除" : "Delete"}
                        </button>
                      </div>
                    </div>
                  ))}
                </div>
              )}
            </div>

            <div className="card">
              <div className="card-head">
                <h2 className="card-title">{t(lang, "flagshipAgents")}</h2>
                <span className="md-pill ok tabular-nums">
                  {detectedAgents.filter((a) => a.installed).length}/{detectedAgents.length}
                </span>
              </div>
              <div className="quota-grid" style={{ maxHeight: 360, overflowY: "auto" }}>
                {detectedAgents.map((ag) => (
                  <div key={ag.id} className="switch-row">
                    <div>
                      <div style={{ fontWeight: 600 }}>{ag.name}</div>
                      <div className="muted mono" style={{ fontSize: 10.5 }}>
                        {ag.wslDistro ? `WSL: ${ag.wslDistro}` : ag.dataDir || ag.executable || ag.id}
                      </div>
                    </div>
                    <span className={ag.installed ? "md-pill ok" : "md-pill"}>
                      {ag.installed ? "Installed" : "Not Found"}
                    </span>
                  </div>
                ))}
              </div>
            </div>
          </div>
        </>
      )}
    </>
  );
};
