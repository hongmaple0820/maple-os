import React, { useCallback, useEffect, useMemo, useState } from "react";
import type {
  AgentInstanceRecord,
  CollabMode,
  CollabTask,
  LlmProviderRecord,
  ModeTemplate,
  ProjectRecord,
  RunSnapshot,
} from "../contracts/types";
import type { InstalledRuntimeInfo, ModelCatalogGroup } from "../lib/apiTypes";
import type { DeckClient } from "../lib/client";
import { fmtRelativeTime, riskBadgeClass } from "../lib/format";
import type { Lang } from "../lib/i18n";

interface CollabPageProps {
  client: DeckClient | null;
  lang: Lang;
  projects: ProjectRecord[];
  instances: AgentInstanceRecord[];
  runs?: RunSnapshot[];
  installedRuntimes?: InstalledRuntimeInfo[];
  modelCatalog?: ModelCatalogGroup[];
  llmProviders?: LlmProviderRecord[];
  initialRunId?: string | null;
  onRefresh: () => Promise<void>;
  onNotice: (msg: string) => void;
}

const ALL_MODES: { mode: CollabMode; zh: string; en: string; descZh: string; descEn: string }[] = [
  {
    mode: "manager_worker",
    zh: "主控调度 (Manager-Worker)",
    en: "Manager-Worker",
    descZh: "Coordinator 拆解并分发并行子任务，汇总验收收敛。",
    descEn: "Coordinator decomposes, dispatches parallel workers, and merges.",
  },
  {
    mode: "planner_exec",
    zh: "规划执行 (Planner-Exec)",
    en: "Planner-Exec",
    descZh: "先产出架构计划，审批后再推进实现与验证。",
    descEn: "Draft architectural plan first, then execute and verify.",
  },
  {
    mode: "research_review",
    zh: "调研审查 (Research-Review)",
    en: "Research-Review",
    descZh: "并行调研事实证据，由独立审查者交叉校验。",
    descEn: "Parallel evidence gathering with independent peer review.",
  },
  {
    mode: "parallel_agents",
    zh: "并行分片 (Parallel Agents)",
    en: "Parallel Agents",
    descZh: "无依赖多路并行推进独立模块，最终汇总门禁。",
    descEn: "Concurrent independent module tracks converging at merge.",
  },
  {
    mode: "pipeline",
    zh: "流水线 (Pipeline)",
    en: "Pipeline",
    descZh: "严格按阶段顺序串联交接：设计 → 编码 → 测试。",
    descEn: "Sequential stage handoffs: Design -> Build -> Verify.",
  },
  {
    mode: "human_in_the_loop",
    zh: "人机审批闭环 (Human-in-the-Loop)",
    en: "Human-in-the-Loop",
    descZh: "关键变更前自动挂起等待人工栅栏决策。",
    descEn: "Pauses at critical checkpoints for fenced human approval.",
  },
];

function taskStatusPillClass(status: string): string {
  switch (status) {
    case "completed":
      return "md-pill ok";
    case "dispatched":
      return "md-pill live";
    case "ready":
      return "md-pill purple";
    case "blocked":
      return "md-pill warn";
    case "failed":
      return "md-pill bad";
    default:
      return "md-pill";
  }
}

function taskNodeStroke(status: string): string {
  switch (status) {
    case "completed":
      return "var(--ok)";
    case "dispatched":
      return "var(--primary)";
    case "ready":
      return "var(--purple)";
    case "blocked":
      return "var(--warn)";
    case "failed":
      return "var(--bad)";
    default:
      return "var(--line-strong)";
  }
}

export const CollabPage: React.FC<CollabPageProps> = ({
  client,
  lang,
  projects,
  instances,
  runs: initialRuns,
  installedRuntimes = [],
  llmProviders = [],
  initialRunId,
  onRefresh,
  onNotice,
}) => {
  const zh = lang === "zh";
  const [templates, setTemplates] = useState<ModeTemplate[]>([]);
  const [runs, setRuns] = useState<RunSnapshot[]>(initialRuns ?? []);
  const [selectedRunId, setSelectedRunId] = useState<string>(initialRunId ?? "");
  const [selectedTaskId, setSelectedTaskId] = useState<string>("");
  const [busy, setBusy] = useState(false);

  // Launcher form
  const [mode, setMode] = useState<CollabMode>("manager_worker");
  const [projectId, setProjectId] = useState<string>("");
  const [objective, setObjective] = useState("");
  const [maxConcurrency, setMaxConcurrency] = useState(3);
  const [maxDepth, setMaxDepth] = useState(3);
  const [useWorktree, setUseWorktree] = useState(true);
  const [defaultRuntime, setDefaultRuntime] = useState("llm");
  const [defaultProviderId, setDefaultProviderId] = useState("");
  const [defaultModel, setDefaultModel] = useState("");
  const [maxRounds, setMaxRounds] = useState(12);

  // Dispatch form
  const [dispatchInstanceId, setDispatchInstanceId] = useState("");
  const [dispatchWorktree, setDispatchWorktree] = useState("");

  // Add Task modal/inline form
  const [showAddTask, setShowAddTask] = useState(false);
  const [newTaskTitle, setNewTaskTitle] = useState("");
  const [newTaskRole, setNewTaskRole] = useState("worker");
  const [newTaskSpec, setNewTaskSpec] = useState("");
  const [newTaskDeps, setNewTaskDeps] = useState<string[]>([]);
  const [newTaskRuntime, setNewTaskRuntime] = useState("");
  const [newTaskProviderId, setNewTaskProviderId] = useState("");
  const [newTaskModel, setNewTaskModel] = useState("");
  const [newTaskRequiresGate, setNewTaskRequiresGate] = useState(false);

  // Task completion/fail/retry notes
  const [taskNote, setTaskNote] = useState("");
  const [retryModelOverride, setRetryModelOverride] = useState("");

  // Mailbox composer
  const [msgFrom, setMsgFrom] = useState("coordinator");
  const [msgTo, setMsgTo] = useState("@all");
  const [msgKind, setMsgKind] = useState("dispatch");
  const [msgBody, setMsgBody] = useState("");

  // Gate composer & decision note
  const [showGateForm, setShowGateForm] = useState(false);
  const [gateTaskId, setGateTaskId] = useState("");
  const [gateTitle, setGateTitle] = useState("");
  const [gateSummary, setGateSummary] = useState("");
  const [gateRisk, setGateRisk] = useState("medium");
  const [gateNotes, setGateNotes] = useState<Record<string, string>>({});

  useEffect(() => {
    if (initialRuns) {
      setRuns(initialRuns);
    }
  }, [initialRuns]);

  useEffect(() => {
    if (initialRunId) {
      setSelectedRunId(initialRunId);
    }
  }, [initialRunId]);

  const loadCollab = useCallback(async () => {
    if (!client) return;
    try {
      const [tplRes, runsRes] = await Promise.all([
        client.listCollabTemplates().catch(() => ({ at: 0, templates: [] })),
        client.listCollabRuns().catch(() => ({ at: 0, runs: [] })),
      ]);
      setTemplates(tplRes.templates);
      setRuns(runsRes.runs);
      setSelectedRunId((prev) => {
        if (prev && runsRes.runs.some((r) => r.run.id === prev)) return prev;
        return runsRes.runs[0]?.run.id ?? "";
      });
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    }
  }, [client, onNotice]);

  useEffect(() => {
    void loadCollab();
  }, [loadCollab]);

  const activeTemplate = useMemo(
    () => templates.find((tpl) => tpl.mode === mode),
    [templates, mode]
  );

  const activeRun = useMemo(
    () => runs.find((r) => r.run.id === selectedRunId) ?? runs[0] ?? null,
    [runs, selectedRunId]
  );

  const applySnapshot = useCallback((snapshot: RunSnapshot) => {
    setRuns((prev) => {
      const idx = prev.findIndex((r) => r.run.id === snapshot.run.id);
      if (idx === -1) return [snapshot, ...prev];
      const next = [...prev];
      next[idx] = snapshot;
      return next;
    });
    setSelectedRunId(snapshot.run.id);
  }, []);

  const selectedTask: CollabTask | null = useMemo(() => {
    if (!activeRun) return null;
    return (
      activeRun.tasks.find((t) => t.id === selectedTaskId) ??
      activeRun.tasks[0] ??
      null
    );
  }, [activeRun, selectedTaskId]);

  // Compute DAG coordinates grouped by topological depth
  const dagLayout = useMemo(() => {
    if (!activeRun) {
      return { width: 640, height: 220, nodes: [] as { task: CollabTask; x: number; y: number }[], edges: [] as { id: string; x1: number; y1: number; x2: number; y2: number; status: string }[] };
    }
    const tasks = activeRun.tasks;
    const byId = new Map(tasks.map((t) => [t.id, t]));
    const depthCache = new Map<string, number>();

    const resolveDepth = (t: CollabTask, visiting = new Set<string>()): number => {
      if (Number.isFinite(t.depth) && t.depth > 0) return t.depth;
      if (depthCache.has(t.id)) return depthCache.get(t.id)!;
      if (visiting.has(t.id) || t.deps.length === 0) return 0;
      visiting.add(t.id);
      let maxDep = 0;
      for (const depId of t.deps) {
        const dep = byId.get(depId);
        if (dep) {
          maxDep = Math.max(maxDep, resolveDepth(dep, visiting) + 1);
        }
      }
      visiting.delete(t.id);
      depthCache.set(t.id, maxDep);
      return maxDep;
    };

    const columns = new Map<number, CollabTask[]>();
    for (const t of tasks) {
      const d = Math.max(0, t.deps.length === 0 ? 0 : Math.max(t.depth, resolveDepth(t)));
      const bucket = columns.get(d) ?? [];
      bucket.push(t);
      columns.set(d, bucket);
    }

    const colKeys = Array.from(columns.keys()).sort((a, b) => a - b);
    const nodeW = 212;
    const nodeH = 92;
    const colGap = 62;
    const rowGap = 24;
    const padX = 24;
    const padY = 22;

    const nodes: { task: CollabTask; x: number; y: number }[] = [];
    const posMap = new Map<string, { x: number; y: number }>();
    let maxRows = 1;

    colKeys.forEach((colDepth, colIdx) => {
      const list = columns.get(colDepth) ?? [];
      maxRows = Math.max(maxRows, list.length);
      list.forEach((task, rowIdx) => {
        const x = padX + colIdx * (nodeW + colGap);
        const y = padY + rowIdx * (nodeH + rowGap);
        nodes.push({ task, x, y });
        posMap.set(task.id, { x, y });
      });
    });

    const edges: { id: string; x1: number; y1: number; x2: number; y2: number; status: string }[] = [];
    for (const t of tasks) {
      const toPos = posMap.get(t.id);
      if (!toPos) continue;
      for (const depId of t.deps) {
        const fromPos = posMap.get(depId);
        if (!fromPos) continue;
        edges.push({
          id: `${depId}->${t.id}`,
          x1: fromPos.x + nodeW,
          y1: fromPos.y + nodeH / 2,
          x2: toPos.x,
          y2: toPos.y + nodeH / 2,
          status: t.status,
        });
      }
    }

    const width = Math.max(660, padX * 2 + Math.max(1, colKeys.length) * nodeW + Math.max(0, colKeys.length - 1) * colGap);
    const height = Math.max(190, padY * 2 + maxRows * nodeH + Math.max(0, maxRows - 1) * rowGap);
    return { width, height, nodes, edges };
  }, [activeRun]);

  const handleLaunchRun = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!client || !objective.trim()) return;
    setBusy(true);
    try {
      const starterTasks = activeTemplate?.starterTasks?.map((st) => ({
        key: st.key,
        title: st.title,
        role: st.role,
        specMd: st.specMd,
        deps: st.deps,
      }));
      const res = await client.createCollabRun({
        projectId: projectId || projects[0]?.id || "default",
        objective: objective.trim(),
        mode,
        maxConcurrency,
        maxDepth,
        useWorktree,
        defaultRuntime: defaultRuntime.startsWith("llm:") ? "llm" : defaultRuntime,
        defaultProviderId: defaultRuntime.startsWith("llm:")
          ? defaultRuntime.slice(4)
          : defaultProviderId || undefined,
        defaultModel: defaultModel.trim() || undefined,
        maxRounds,
        tasks: starterTasks,
      });
      setObjective("");
      applySnapshot(res.snapshot);
      await onRefresh();
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleDispatch = async () => {
    if (!client || !activeRun) return;
    setBusy(true);
    try {
      const res = await client.dispatchCollabRun(activeRun.run.id, {
        instanceId: dispatchInstanceId || undefined,
        worktreePath: dispatchWorktree.trim() || undefined,
      });
      applySnapshot(res.snapshot);
      await onRefresh();
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleAddTask = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!client || !activeRun || !newTaskTitle.trim()) return;
    setBusy(true);
    try {
      const res = await client.addCollabTask(activeRun.run.id, {
        title: newTaskTitle.trim(),
        role: newTaskRole.trim() || "worker",
        specMd: newTaskSpec.trim() || newTaskTitle.trim(),
        deps: newTaskDeps,
        runtimeId: newTaskRuntime.trim() || undefined,
        providerId: newTaskProviderId.trim() || undefined,
        model: newTaskModel.trim() || undefined,
        requiresGate: newTaskRequiresGate,
      });
      setNewTaskTitle("");
      setNewTaskSpec("");
      setNewTaskDeps([]);
      setNewTaskModel("");
      setNewTaskRequiresGate(false);
      setShowAddTask(false);
      setSelectedTaskId(res.task.id);
      applySnapshot(res.snapshot);
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleSendMessage = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!client || !activeRun || !msgBody.trim()) return;
    setBusy(true);
    try {
      const res = await client.postCollabMessage(activeRun.run.id, {
        fromActor: msgFrom.trim() || "coordinator",
        toTarget: msgTo.trim() || "@all",
        kind: msgKind,
        body: msgBody.trim(),
      });
      setMsgBody("");
      applySnapshot(res.snapshot);
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleOpenGate = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!client || !activeRun || !gateTitle.trim()) return;
    const targetTaskId = gateTaskId || selectedTask?.id || activeRun.tasks[0]?.id;
    if (!targetTaskId) return;
    setBusy(true);
    try {
      const res = await client.openCollabGate(activeRun.run.id, {
        taskId: targetTaskId,
        title: gateTitle.trim(),
        summary: gateSummary.trim() || gateTitle.trim(),
        riskLevel: gateRisk,
      });
      setGateTitle("");
      setGateSummary("");
      setShowGateForm(false);
      applySnapshot(res.snapshot);
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleDecideGate = async (gateId: string, fenceToken: number, approved: boolean) => {
    if (!client) return;
    setBusy(true);
    try {
      const res = await client.decideCollabGate(gateId, {
        fenceToken,
        approved,
        note: gateNotes[gateId]?.trim() || undefined,
      });
      applySnapshot(res.snapshot);
      await onRefresh();
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const pendingGates = useMemo(
    () => (activeRun?.gates ?? []).filter((g) => g.status === "pending"),
    [activeRun]
  );

  return (
    <div style={{ display: "grid", gap: 14 }}>
      {/* Preset Launcher */}
      <form className="card" onSubmit={handleLaunchRun}>
        <div className="card-head">
          <div>
            <h2 className="card-title">
              {zh
                ? "多智能体协作编排启动器 (6 种预设拓扑)"
                : "Multi-Agent Collaboration Launcher (6 Preset Topologies)"}
            </h2>
            <div className="muted" style={{ fontSize: 11.5 }}>
              {zh
                ? "SQLite WAL 持久化 DAG · 最大深度 ≤ 3 · 栅栏审批门禁"
                : "SQLite WAL DAG · Max Depth <= 3 · Fenced Decision Gates"}
            </div>
          </div>
          <button
            type="submit"
            className="md-btn sm primary"
            disabled={busy || !client || !objective.trim()}
          >
            {busy ? "…" : zh ? "发起协作编排" : "Launch Collab Run"}
          </button>
        </div>

        <div className="collab-mode-grid">
          {ALL_MODES.map((m) => {
            const active = mode === m.mode;
            const tpl = templates.find((tp) => tp.mode === m.mode);
            return (
              <button
                key={m.mode}
                type="button"
                className={`collab-mode-card ${active ? "active" : ""}`}
                onClick={() => setMode(m.mode)}
              >
                <div className="session-top">
                  <strong style={{ fontSize: 12 }}>{zh ? m.zh : m.en}</strong>
                  {tpl && (
                    <span className="md-pill tabular-nums">
                      {tpl.starterTasks.length} {zh ? "节点" : "tasks"}
                    </span>
                  )}
                </div>
                <div className="muted" style={{ fontSize: 11, textAlign: "left" }}>
                  {tpl?.description || (zh ? m.descZh : m.descEn)}
                </div>
              </button>
            );
          })}
        </div>

        <div className="form-grid">
          <select
            className="md-select"
            value={projectId}
            onChange={(e) => setProjectId(e.target.value)}
          >
            <option value="">
              {projects[0]
                ? `${zh ? "默认项目" : "Default"}: ${projects[0].name}`
                : zh
                ? "默认工作区 (default)"
                : "Default Workspace (default)"}
            </option>
            {projects.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name}
              </option>
            ))}
          </select>

          <input
            className="md-input"
            placeholder={
              zh
                ? "输入协作目标 Objective（如：重构鉴权模块并补齐单测）…"
                : "Enter collaboration objective…"
            }
            value={objective}
            onChange={(e) => setObjective(e.target.value)}
          />

          <label className="switch-row">
            <span>{zh ? "最大并发" : "Max Concurrency"}</span>
            <input
              type="number"
              min={1}
              max={8}
              className="md-input"
              style={{ width: 70 }}
              value={maxConcurrency}
              onChange={(e) => setMaxConcurrency(Math.max(1, Math.min(8, Number(e.target.value) || 1)))}
            />
          </label>

          <label className="switch-row">
            <span>{zh ? "最大 DAG 深度" : "Max DAG Depth"}</span>
            <input
              type="number"
              min={1}
              max={3}
              className="md-input"
              style={{ width: 70 }}
              value={maxDepth}
              onChange={(e) => setMaxDepth(Math.max(1, Math.min(3, Number(e.target.value) || 3)))}
            />
          </label>
          <label className="switch-row">
            <span>{zh ? "最大轮次" : "Max Rounds"}</span>
            <input
              type="number"
              min={1}
              max={64}
              className="md-input"
              style={{ width: 70 }}
              value={maxRounds}
              onChange={(e) => setMaxRounds(Math.max(1, Math.min(64, Number(e.target.value) || 12)))}
            />
          </label>

          <select
            className="md-select"
            value={defaultRuntime}
            onChange={(e) => setDefaultRuntime(e.target.value)}
          >
            <option value="llm">{zh ? "默认执行: LLM 节点" : "Executor: LLM"}</option>
            {llmProviders
              .filter((p) => p.enabled)
              .map((p) => (
                <option key={p.id} value={`llm:${p.id}`}>
                  LLM · {p.name}
                </option>
              ))}
            {installedRuntimes
              .filter((r) => r.kind === "cli")
              .map((r) => (
                <option key={r.id} value={r.id}>
                  CLI · {r.label} {r.installed ? "✓" : ""}
                </option>
              ))}
          </select>

          {defaultRuntime === "llm" && llmProviders.length > 0 && (
            <select
              className="md-select"
              value={defaultProviderId}
              onChange={(e) => setDefaultProviderId(e.target.value)}
            >
              <option value="">{zh ? "默认 LLM 供应商" : "Default Provider"}</option>
              {llmProviders
                .filter((p) => p.enabled)
                .map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.name}
                  </option>
                ))}
            </select>
          )}

          <input
            className="md-input"
            placeholder={zh ? "默认模型 (可选)" : "Default model (optional)"}
            value={defaultModel}
            onChange={(e) => setDefaultModel(e.target.value)}
          />

          <label className="chip-toggle">
            <input
              type="checkbox"
              checked={useWorktree}
              onChange={(e) => setUseWorktree(e.target.checked)}
            />
            <span>{zh ? "Git Worktree 隔离" : "Git Worktree Isolation"}</span>
          </label>
        </div>

        {activeTemplate && activeTemplate.starterTasks.length > 0 && (
          <div style={{ display: "flex", gap: 6, flexWrap: "wrap", alignItems: "center" }}>
            <span className="muted" style={{ fontSize: 11 }}>
              {zh ? "初始任务模板:" : "Starter DAG:"}
            </span>
            {activeTemplate.starterTasks.map((st) => (
              <span key={st.key} className="md-pill">
                {st.title} · {st.role}
              </span>
            ))}
          </div>
        )}
      </form>

      {/* Active Runs Selector */}
      <div className="card">
        <div className="card-head">
          <h2 className="card-title">
            {zh ? "协作运行列表" : "Collaboration Runs"} ({runs.length})
          </h2>
          <button type="button" className="md-btn sm" onClick={() => void loadCollab()}>
            {zh ? "刷新" : "Refresh"}
          </button>
        </div>

        {runs.length === 0 ? (
          <div className="empty-box">
            {zh
              ? "暂无协作编排记录。请在上方选择协作模式并输入目标发起首个多智能体编排。"
              : "No collaboration runs yet. Select a topology above and enter an objective to launch."}
          </div>
        ) : (
          <div className="tab-strip">
            {runs.map((r) => {
              const selected = activeRun?.run.id === r.run.id;
              return (
                <button
                  key={r.run.id}
                  type="button"
                  className={`md-btn sm ${selected ? "primary" : ""}`}
                  onClick={() => {
                    setSelectedRunId(r.run.id);
                    setSelectedTaskId(r.tasks[0]?.id ?? "");
                  }}
                >
                  <span>{r.run.objective.slice(0, 28)}</span>
                  <span className="md-pill tabular-nums">
                    {r.convergence.completed}/{r.convergence.total}
                  </span>
                </button>
              );
            })}
          </div>
        )}
      </div>

      {activeRun && (
        <>
          {/* Pending Decision Gates inside .security-surface */}
          {pendingGates.length > 0 && (
            <div className="security-surface">
              <div className="card-head">
                <h2 className="card-title">
                  {zh ? "待决协作审批门禁 (Decision Gates)" : "Pending Decision Gates"}
                </h2>
                <span className="md-pill warn tabular-nums">{pendingGates.length}</span>
              </div>
              <div className="ask-list">
                {pendingGates.map((gate) => (
                  <div key={gate.id} className={`ask-card risk-${gate.riskLevel}`}>
                    <div className="session-top">
                      <strong>{gate.title}</strong>
                      <div style={{ display: "flex", gap: 6 }}>
                        <span className={riskBadgeClass(gate.riskLevel)}>{gate.riskLevel}</span>
                        <span className="md-pill mono tabular-nums">
                          fenceToken #{gate.fenceToken}
                        </span>
                      </div>
                    </div>
                    <div style={{ fontSize: 12.5 }}>{gate.summary}</div>
                    <div className="reply-row">
                      <input
                        className="md-input"
                        placeholder={zh ? "审批备注 (可选)…" : "Decision note (optional)…"}
                        value={gateNotes[gate.id] ?? ""}
                        onChange={(e) =>
                          setGateNotes((prev) => ({ ...prev, [gate.id]: e.target.value }))
                        }
                      />
                      <button
                        type="button"
                        className="md-btn sm ok"
                        disabled={busy}
                        onClick={() => void handleDecideGate(gate.id, gate.fenceToken, true)}
                      >
                        {zh ? "批准放行" : "Approve"}
                      </button>
                      <button
                        type="button"
                        className="md-btn sm danger"
                        disabled={busy}
                        onClick={() => void handleDecideGate(gate.id, gate.fenceToken, false)}
                      >
                        {zh ? "拒绝阻断" : "Reject"}
                      </button>
                    </div>
                  </div>
                ))}
              </div>
            </div>
          )}

          {/* Interactive SVG Task DAG */}
          <div className="card">
            <div className="card-head">
              <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
                <h2 className="card-title">
                  {zh ? "交互式任务 DAG 图谱" : "Interactive Task DAG"}
                </h2>
                <span className="md-pill live">{activeRun.run.mode}</span>
                <span className="md-pill mono">
                  {activeRun.run.defaultRuntime ?? "llm"}
                  {activeRun.run.defaultModel ? ` · ${activeRun.run.defaultModel}` : ""}
                </span>
                <span className="md-pill mono">
                  rounds {activeRun.run.roundsUsed ?? 0}/{activeRun.run.maxRounds ?? 12}
                </span>
                <span className={`md-pill ${activeRun.convergence.converged ? "ok" : ""}`}>
                  {activeRun.convergence.converged
                    ? zh
                      ? "已收敛 Converged"
                      : "Converged"
                    : `${activeRun.convergence.completed}/${activeRun.convergence.total}`}
                </span>
              </div>
              <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                <button
                  type="button"
                  className="md-btn sm ok"
                  disabled={busy}
                  onClick={async () => {
                    if (!client) return;
                    setBusy(true);
                    try {
                      const res = await client.startCollabRun(activeRun.run.id);
                      applySnapshot(res.snapshot);
                      await onRefresh();
                    } catch (err) {
                      onNotice(err instanceof Error ? err.message : String(err));
                    } finally {
                      setBusy(false);
                    }
                  }}
                >
                  {zh ? "自动执行 Run" : "Start Auto-Run"}
                </button>
                <button
                  type="button"
                  className="md-btn sm"
                  disabled={busy}
                  onClick={async () => {
                    if (!client) return;
                    setBusy(true);
                    try {
                      const res = await client.pauseCollabRun(activeRun.run.id);
                      applySnapshot(res.snapshot);
                    } catch (err) {
                      onNotice(err instanceof Error ? err.message : String(err));
                    } finally {
                      setBusy(false);
                    }
                  }}
                >
                  {zh ? "暂停" : "Pause"}
                </button>
                <button
                  type="button"
                  className="md-btn sm danger"
                  disabled={busy}
                  onClick={async () => {
                    if (!client) return;
                    setBusy(true);
                    try {
                      const res = await client.cancelCollabRun(activeRun.run.id);
                      applySnapshot(res.snapshot);
                    } catch (err) {
                      onNotice(err instanceof Error ? err.message : String(err));
                    } finally {
                      setBusy(false);
                    }
                  }}
                >
                  {zh ? "中止" : "Cancel"}
                </button>
                <button
                  type="button"
                  className="md-btn sm"
                  onClick={() => setShowAddTask((v) => !v)}
                >
                  {zh ? "+ 添加任务" : "+ Add Task"}
                </button>
                <button
                  type="button"
                  className="md-btn sm"
                  onClick={() => setShowGateForm((v) => !v)}
                >
                  {zh ? "+ 发起审批门禁" : "+ Open Gate"}
                </button>
                <button
                  type="button"
                  className="md-btn sm primary"
                  disabled={busy}
                  onClick={() => void handleDispatch()}
                >
                  {zh ? "分发就绪任务 (Dispatch Ready)" : "Dispatch Ready"}
                </button>
              </div>
            </div>

            {/* Dispatch targeting bar */}
            <div className="reply-row" style={{ flexWrap: "wrap" }}>
              <select
                className="md-select"
                style={{ maxWidth: 260 }}
                value={dispatchInstanceId}
                onChange={(e) => setDispatchInstanceId(e.target.value)}
              >
                <option value="">
                  {zh ? "自动/默认分配实例 ID" : "Auto / default instance ID"}
                </option>
                {instances.map((inst) => (
                  <option key={inst.id} value={inst.id}>
                    {inst.client} · {inst.id.slice(0, 12)} ({inst.status})
                  </option>
                ))}
              </select>
              <input
                className="md-input"
                style={{ maxWidth: 280 }}
                placeholder={zh ? "可选 worktree 路径…" : "Optional worktreePath…"}
                value={dispatchWorktree}
                onChange={(e) => setDispatchWorktree(e.target.value)}
              />
              <div className="session-meta">
                <span className="md-pill purple">ready: {activeRun.convergence.ready}</span>
                <span className="md-pill live">dispatched: {activeRun.convergence.dispatched}</span>
                <span className="md-pill warn">blocked: {activeRun.convergence.blocked}</span>
                <span className="md-pill bad">failed: {activeRun.convergence.failed}</span>
              </div>
            </div>

            {showAddTask && (
              <form className="session-card" onSubmit={handleAddTask}>
                <div className="form-grid">
                  <input
                    className="md-input"
                    placeholder={zh ? "任务标题…" : "Task title…"}
                    value={newTaskTitle}
                    onChange={(e) => setNewTaskTitle(e.target.value)}
                  />
                  <input
                    className="md-input"
                    placeholder={zh ? "角色 (worker/reviewer/planner)…" : "Role…"}
                    value={newTaskRole}
                    onChange={(e) => setNewTaskRole(e.target.value)}
                  />
                  <input
                    className="md-input"
                    placeholder={zh ? "任务规格说明 (specMd)…" : "Task spec…"}
                    value={newTaskSpec}
                    onChange={(e) => setNewTaskSpec(e.target.value)}
                  />
                  <select
                    className="md-select"
                    value={newTaskRuntime}
                    onChange={(e) => setNewTaskRuntime(e.target.value)}
                  >
                    <option value="">{zh ? "继承 Run 运行时" : "Inherit Run Runtime"}</option>
                    <option value="llm">LLM</option>
                    <option value="claude">claude</option>
                    <option value="codex">codex</option>
                    <option value="opencode">opencode</option>
                    <option value="gemini">gemini</option>
                    <option value="qwen">qwen</option>
                    <option value="dsh">dsh</option>
                  </select>
                  {llmProviders.length > 0 && (
                    <select
                      className="md-select"
                      value={newTaskProviderId}
                      onChange={(e) => setNewTaskProviderId(e.target.value)}
                    >
                      <option value="">{zh ? "继承供应商" : "Inherit Provider"}</option>
                      {llmProviders.map((p) => (
                        <option key={p.id} value={p.id}>
                          {p.name}
                        </option>
                      ))}
                    </select>
                  )}
                  <input
                    className="md-input"
                    placeholder={zh ? "模型覆盖 (可选)" : "Model override (optional)"}
                    value={newTaskModel}
                    onChange={(e) => setNewTaskModel(e.target.value)}
                  />
                  <label className="chip-toggle">
                    <input
                      type="checkbox"
                      checked={newTaskRequiresGate}
                      onChange={(e) => setNewTaskRequiresGate(e.target.checked)}
                    />
                    <span>{zh ? "执行前人工门禁" : "Require Gate"}</span>
                  </label>
                </div>
                {activeRun.tasks.length > 0 && (
                  <div style={{ display: "flex", gap: 8, flexWrap: "wrap", alignItems: "center" }}>
                    <span className="muted" style={{ fontSize: 11 }}>
                      {zh ? "前置依赖:" : "Dependencies:"}
                    </span>
                    {activeRun.tasks.map((t) => {
                      const checked = newTaskDeps.includes(t.id);
                      return (
                        <label
                          key={t.id}
                          style={{ display: "inline-flex", alignItems: "center", gap: 4, fontSize: 11.5 }}
                        >
                          <input
                            type="checkbox"
                            checked={checked}
                            onChange={(e) =>
                              setNewTaskDeps((prev) =>
                                e.target.checked
                                  ? [...prev, t.id]
                                  : prev.filter((x) => x !== t.id)
                              )
                            }
                          />
                          <span>{t.title}</span>
                        </label>
                      );
                    })}
                  </div>
                )}
                <div style={{ display: "flex", gap: 8 }}>
                  <button type="submit" className="md-btn sm primary" disabled={busy || !newTaskTitle.trim()}>
                    {zh ? "确认添加" : "Add Task"}
                  </button>
                  <button type="button" className="md-btn sm" onClick={() => setShowAddTask(false)}>
                    {zh ? "取消" : "Cancel"}
                  </button>
                </div>
              </form>
            )}

            {showGateForm && (
              <form className="session-card" onSubmit={handleOpenGate}>
                <div className="form-grid">
                  <select
                    className="md-select"
                    value={gateTaskId || selectedTask?.id || ""}
                    onChange={(e) => setGateTaskId(e.target.value)}
                  >
                    {activeRun.tasks.map((t) => (
                      <option key={t.id} value={t.id}>
                        {t.title} ({t.status})
                      </option>
                    ))}
                  </select>
                  <input
                    className="md-input"
                    placeholder={zh ? "门禁标题…" : "Gate title…"}
                    value={gateTitle}
                    onChange={(e) => setGateTitle(e.target.value)}
                  />
                  <select
                    className="md-select"
                    value={gateRisk}
                    onChange={(e) => setGateRisk(e.target.value)}
                  >
                    <option value="low">low</option>
                    <option value="medium">medium</option>
                    <option value="high">high</option>
                    <option value="critical">critical</option>
                  </select>
                </div>
                <input
                  className="md-input"
                  placeholder={zh ? "审批上下文摘要…" : "Gate summary…"}
                  value={gateSummary}
                  onChange={(e) => setGateSummary(e.target.value)}
                />
                <div style={{ display: "flex", gap: 8 }}>
                  <button type="submit" className="md-btn sm primary" disabled={busy || !gateTitle.trim()}>
                    {zh ? "创建门禁" : "Open Gate"}
                  </button>
                  <button type="button" className="md-btn sm" onClick={() => setShowGateForm(false)}>
                    {zh ? "取消" : "Cancel"}
                  </button>
                </div>
              </form>
            )}

            <div className="dag-canvas-wrap">
              <svg
                className="dag-svg"
                width={dagLayout.width}
                height={dagLayout.height}
                viewBox={`0 0 ${dagLayout.width} ${dagLayout.height}`}
              >
                <defs>
                  <marker
                    id="dag-arrow"
                    markerWidth="8"
                    markerHeight="8"
                    refX="7"
                    refY="3.5"
                    orient="auto"
                  >
                    <path d="M0,0 L8,3.5 L0,7 z" fill="var(--muted)" />
                  </marker>
                </defs>

                {dagLayout.edges.map((edge) => {
                  const dx = Math.max(28, (edge.x2 - edge.x1) * 0.48);
                  const d = `M ${edge.x1} ${edge.y1} C ${edge.x1 + dx} ${edge.y1}, ${edge.x2 - dx} ${edge.y2}, ${edge.x2} ${edge.y2}`;
                  return (
                    <path
                      key={edge.id}
                      d={d}
                      fill="none"
                      stroke={taskNodeStroke(edge.status)}
                      strokeWidth={1.8}
                      strokeOpacity={0.65}
                      markerEnd="url(#dag-arrow)"
                    />
                  );
                })}

                {dagLayout.nodes.map(({ task, x, y }) => {
                  const isSel = selectedTask?.id === task.id;
                  return (
                    <g
                      key={task.id}
                      transform={`translate(${x}, ${y})`}
                      style={{ cursor: "pointer" }}
                      onClick={() => setSelectedTaskId(task.id)}
                    >
                      <rect
                        width={212}
                        height={92}
                        rx={10}
                        fill="var(--card-2)"
                        stroke={isSel ? "var(--primary)" : taskNodeStroke(task.status)}
                        strokeWidth={isSel ? 2.2 : 1.4}
                      />
                      <foreignObject x={8} y={6} width={196} height={80}>
                        <div className="dag-node-inner">
                          <div className="dag-node-top">
                            <span className="dag-node-title" title={task.title}>
                              {task.title}
                            </span>
                            <span className={taskStatusPillClass(task.status)}>{task.status}</span>
                          </div>
                          <div className="dag-node-meta">
                            <span className="md-pill">{task.role}</span>
                            <span className="mono muted">d{task.depth} · #{task.attemptNo}</span>
                          </div>
                          <div className="dag-node-inst mono muted">
                            {task.assignedInstanceId
                              ? `inst: ${task.assignedInstanceId.slice(0, 14)}`
                              : zh
                              ? "未分配实例"
                              : "unassigned"}
                          </div>
                        </div>
                      </foreignObject>
                    </g>
                  );
                })}
              </svg>
            </div>

            {selectedTask && (
              <div className="session-card">
                <div className="session-top">
                  <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
                    <strong>{selectedTask.title}</strong>
                    <span className={taskStatusPillClass(selectedTask.status)}>
                      {selectedTask.status}
                    </span>
                    <span className="md-pill">{selectedTask.role}</span>
                    {selectedTask.assignedInstanceId && (
                      <span className="md-pill mono">
                        inst: {selectedTask.assignedInstanceId}
                      </span>
                    )}
                  </div>
                  <span className="muted mono" style={{ fontSize: 11 }}>
                    {selectedTask.id}
                  </span>
                </div>
                <div style={{ fontSize: 12, color: "var(--fg-2)" }}>{selectedTask.specMd}</div>
                {selectedTask.deps.length > 0 && (
                  <div className="ask-pre">
                    <strong>{zh ? "上游产物预览: " : "Upstream Artifacts: "}</strong>
                    {activeRun.tasks
                      .filter((t) => selectedTask.deps.includes(t.id) && t.artifactSummary)
                      .map((t) => `[${t.title}]: ${t.artifactSummary}`)
                      .join(" | ") || (zh ? "（暂无已完成上游产物）" : "(none yet)")}
                  </div>
                )}
                {selectedTask.artifactSummary && (
                  <div className="ask-pre">{selectedTask.artifactSummary}</div>
                )}
                {selectedTask.outputLog && (
                  <details className="md-chat-details">
                    <summary>{zh ? "执行输出日志 (outputLog)" : "Task Output Log"}</summary>
                    <pre className="md-chat-pre">{selectedTask.outputLog}</pre>
                  </details>
                )}
                <div className="reply-row" style={{ flexWrap: "wrap" }}>
                  <input
                    className="md-input"
                    style={{ flex: 1, minWidth: 200 }}
                    placeholder={
                      zh ? "交付摘要 / 失败原因 (可选)…" : "Artifact summary / failure reason…"
                    }
                    value={taskNote}
                    onChange={(e) => setTaskNote(e.target.value)}
                  />
                  <button
                    type="button"
                    className="md-btn sm ok"
                    disabled={busy}
                    onClick={async () => {
                      if (!client) return;
                      setBusy(true);
                      try {
                        const res = await client.completeCollabTask(
                          selectedTask.id,
                          taskNote.trim() || undefined
                        );
                        setTaskNote("");
                        applySnapshot(res.snapshot);
                      } catch (err) {
                        onNotice(err instanceof Error ? err.message : String(err));
                      } finally {
                        setBusy(false);
                      }
                    }}
                  >
                    {zh ? "标记完成 (Complete)" : "Complete"}
                  </button>
                  <button
                    type="button"
                    className="md-btn sm danger"
                    disabled={busy}
                    onClick={async () => {
                      if (!client) return;
                      setBusy(true);
                      try {
                        const res = await client.failCollabTask(
                          selectedTask.id,
                          taskNote.trim() || undefined
                        );
                        setTaskNote("");
                        applySnapshot(res.snapshot);
                      } catch (err) {
                        onNotice(err instanceof Error ? err.message : String(err));
                      } finally {
                        setBusy(false);
                      }
                    }}
                  >
                    {zh ? "标记失败 (Fail)" : "Fail"}
                  </button>
                  <input
                    className="md-input"
                    style={{ maxWidth: 180 }}
                    placeholder={zh ? "重试模型覆盖 (可选)" : "Retry model (optional)"}
                    value={retryModelOverride}
                    onChange={(e) => setRetryModelOverride(e.target.value)}
                  />
                  <button
                    type="button"
                    className="md-btn sm"
                    disabled={busy}
                    onClick={async () => {
                      if (!client) return;
                      setBusy(true);
                      try {
                        const res = await client.retryCollabTask(selectedTask.id, {
                          model: retryModelOverride.trim() || undefined,
                          autoRun: true,
                        });
                        applySnapshot(res.snapshot);
                      } catch (err) {
                        onNotice(err instanceof Error ? err.message : String(err));
                      } finally {
                        setBusy(false);
                      }
                    }}
                  >
                    {zh ? "重试并自动执行 (Retry)" : "Retry & Auto-Run"}
                  </button>
                </div>
              </div>
            )}
          </div>

          {/* Coordinator Mailbox & Gates History */}
          <div className="two-col">
            <div className="card">
              <div className="card-head">
                <h2 className="card-title">
                  {zh ? "主控邮箱 (Coordinator Mailbox)" : "Coordinator Mailbox"}
                </h2>
                <span className="md-pill tabular-nums">{activeRun.messages.length}</span>
              </div>
              <form style={{ display: "grid", gap: 8 }} onSubmit={handleSendMessage}>
                <div className="form-grid">
                  <input
                    className="md-input"
                    placeholder="fromActor (coordinator)"
                    value={msgFrom}
                    onChange={(e) => setMsgFrom(e.target.value)}
                  />
                  <input
                    className="md-input"
                    placeholder="toTarget (@all / @reviewer)"
                    value={msgTo}
                    onChange={(e) => setMsgTo(e.target.value)}
                  />
                  <select
                    className="md-select"
                    value={msgKind}
                    onChange={(e) => setMsgKind(e.target.value)}
                  >
                    <option value="dispatch">dispatch</option>
                    <option value="handoff">handoff</option>
                    <option value="question">question</option>
                    <option value="broadcast">broadcast</option>
                    <option value="worker_done">worker_done</option>
                  </select>
                </div>
                <div className="reply-row">
                  <input
                    className="md-input"
                    placeholder={zh ? "发送 @all / @role 协同消息…" : "Send @all / @role message…"}
                    value={msgBody}
                    onChange={(e) => setMsgBody(e.target.value)}
                  />
                  <button
                    type="submit"
                    className="md-btn sm primary"
                    disabled={busy || !msgBody.trim()}
                  >
                    {zh ? "发送" : "Send"}
                  </button>
                </div>
              </form>

              <div className="quota-grid" style={{ maxHeight: 260, overflowY: "auto" }}>
                {activeRun.messages.length === 0 ? (
                  <div className="empty-box">{zh ? "暂无邮箱消息" : "No mailbox messages yet."}</div>
                ) : (
                  activeRun.messages.map((m) => (
                    <div key={m.id} className="session-card">
                      <div className="session-top">
                        <span className="mono" style={{ fontSize: 11.5, fontWeight: 600 }}>
                          {m.fromActor} → {m.toTarget}
                        </span>
                        <div style={{ display: "flex", gap: 6 }}>
                          <span className="md-pill">{m.kind}</span>
                          <span className="muted tabular-nums" style={{ fontSize: 11 }}>
                            {fmtRelativeTime(m.createdAt, lang)}
                          </span>
                        </div>
                      </div>
                      <div style={{ fontSize: 12 }}>{m.body}</div>
                    </div>
                  ))
                )}
              </div>
            </div>

            <div className="card">
              <div className="card-head">
                <h2 className="card-title">
                  {zh ? "门禁与指派记录" : "Gates & Assignments"}
                </h2>
                <span className="md-pill tabular-nums">
                  {activeRun.gates.length} / {activeRun.assignments.length}
                </span>
              </div>
              <div className="quota-grid" style={{ maxHeight: 320, overflowY: "auto" }}>
                {activeRun.gates.map((g) => (
                  <div key={g.id} className="switch-row">
                    <div>
                      <div style={{ fontWeight: 600 }}>{g.title}</div>
                      <div className="muted mono" style={{ fontSize: 10.5 }}>
                        fence #{g.fenceToken} · {g.status}
                        {g.decisionNote ? ` · ${g.decisionNote}` : ""}
                      </div>
                    </div>
                    <span
                      className={`md-pill ${
                        g.status === "approved"
                          ? "ok"
                          : g.status === "rejected"
                          ? "bad"
                          : "warn"
                      }`}
                    >
                      {g.status}
                    </span>
                  </div>
                ))}
                {activeRun.assignments.map((a) => (
                  <div key={a.id} className="switch-row">
                    <div>
                      <div className="mono" style={{ fontSize: 11.5, fontWeight: 600 }}>
                        {a.instanceId}
                      </div>
                      <div className="muted mono" style={{ fontSize: 10.5 }}>
                        task {a.taskId.slice(0, 12)} · #{a.attemptNo}
                        {a.worktreePath ? ` · ${a.worktreePath}` : ""}
                      </div>
                    </div>
                    <span className="md-pill">{a.state}</span>
                  </div>
                ))}
                {activeRun.gates.length === 0 && activeRun.assignments.length === 0 && (
                  <div className="empty-box">
                    {zh ? "暂无门禁或指派记录" : "No gates or assignments yet."}
                  </div>
                )}
              </div>
            </div>
          </div>
        </>
      )}
    </div>
  );
};
