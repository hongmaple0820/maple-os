import React, { useCallback, useEffect, useState } from "react";
import type { LlmProviderRecord, ProjectRecord } from "../contracts/types";
import type {
  CoreWorkflowDefinition,
  InstalledRuntimeInfo,
  ScaleAdapterStatus,
  WorkflowEvidenceRecord,
} from "../lib/apiTypes";
import type { DeckClient } from "../lib/client";
import { fmtRelativeTime } from "../lib/format";
import type { Lang } from "../lib/i18n";

interface WorkflowsCenterProps {
  client: DeckClient | null;
  lang: Lang;
  projects: ProjectRecord[];
  installedRuntimes: InstalledRuntimeInfo[];
  llmProviders: LlmProviderRecord[];
  onWorkflowLaunched: (runId: string) => void;
  onRefresh: () => Promise<void>;
  onNotice: (msg: string) => void;
}

export const WorkflowsCenter: React.FC<WorkflowsCenterProps> = ({
  client,
  lang,
  projects,
  installedRuntimes,
  llmProviders,
  onWorkflowLaunched,
  onRefresh,
  onNotice,
}) => {
  const zh = lang === "zh";
  const [workflows, setWorkflows] = useState<CoreWorkflowDefinition[]>([]);
  const [scaleAdapter, setScaleAdapter] = useState<ScaleAdapterStatus | null>(null);
  const [evidence, setEvidence] = useState<WorkflowEvidenceRecord[]>([]);
  const [loading, setLoading] = useState(false);

  const [selectedWfId, setSelectedWfId] = useState<string>("software-delivery");
  const [projectId, setProjectId] = useState<string>("");
  const [runtime, setRuntime] = useState<string>("llm");
  const [objective, setObjective] = useState<string>("");
  const [autoStart, setAutoStart] = useState<boolean>(false);
  const [launching, setLaunching] = useState<boolean>(false);

  const [gateReport, setGateReport] = useState<Record<string, unknown> | null>(null);
  const [checkingGates, setCheckingGates] = useState(false);
  const [runningPreflight, setRunningPreflight] = useState(false);

  const selectedProject = projects.find((p) => p.id === projectId) ?? projects[0] ?? null;

  useEffect(() => {
    if (!projectId && projects.length > 0) {
      setProjectId(projects[0].id);
    }
  }, [projects, projectId]);

  const loadAll = useCallback(async () => {
    if (!client) return;
    setLoading(true);
    try {
      const [tplRes, evRes] = await Promise.all([
        client.listWorkflowTemplates(false),
        client.listWorkflowEvidence({
          dir: selectedProject?.rootPath,
          limit: 30,
        }),
      ]);
      setWorkflows(tplRes.workflows);
      setScaleAdapter(tplRes.scaleAdapter);
      setEvidence(evRes.evidence);
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
    }
  }, [client, selectedProject?.rootPath, onNotice]);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  const activeWorkflow = workflows.find((w) => w.id === selectedWfId) ?? workflows[0] ?? null;

  const handleLaunch = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!client || !activeWorkflow || !objective.trim()) return;
    setLaunching(true);
    try {
      const res = await client.launchWorkflow({
        workflowId: activeWorkflow.id,
        objective: objective.trim(),
        projectId: selectedProject?.id,
        defaultRuntime: runtime,
        autoStart,
        runScaleGateCheck: Boolean(scaleAdapter?.available && selectedProject?.rootPath),
      });
      setObjective("");
      await onRefresh();
      await loadAll();
      onNotice(
        zh
          ? `已启动「${activeWorkflow.nameZh}」(${res.snapshot.tasks.length} 个 DAG 节点)`
          : `Launched "${activeWorkflow.name}" (${res.snapshot.tasks.length} DAG tasks)`
      );
      onWorkflowLaunched(res.snapshot.run.id);
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setLaunching(false);
    }
  };

  const handleInspectGates = async () => {
    if (!client || !selectedProject?.rootPath) {
      onNotice(zh ? "请先在项目空间登记并选择一个项目目录" : "Select a registered project first");
      return;
    }
    setCheckingGates(true);
    try {
      const res = await client.inspectScaleGates(selectedProject.rootPath);
      setGateReport(res.report);
      onNotice(zh ? "已拉取 SCALE Engine 门禁目录报告" : "Loaded SCALE Engine gate status report");
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setCheckingGates(false);
    }
  };

  const handleRunPreflight = async () => {
    if (!client || !selectedProject?.rootPath) {
      onNotice(zh ? "请先选择一个本地项目目录" : "Select a local project directory first");
      return;
    }
    setRunningPreflight(true);
    try {
      const res = await client.runScalePreflight({
        projectDir: selectedProject.rootPath,
        preflightProfile: "quick",
        workflowId: activeWorkflow?.id,
      });
      await loadAll();
      onNotice(
        zh
          ? `SCALE Preflight 执行完成：${res.passed ? "通过" : "未通过"}（已写入证据账本）`
          : `SCALE Preflight finished: ${res.passed ? "PASSED" : "FAILED"} (evidence recorded)`
      );
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setRunningPreflight(false);
    }
  };

  return (
    <div style={{ display: "grid", gap: 14 }}>
      {/* SCALE Engine Governance Adapter Status Strip */}
      <div className="gw-strip">
        <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
          <strong style={{ fontSize: 12.5 }}>SCALE Engine Governance Adapter</strong>
          <span className={`md-pill ${scaleAdapter?.available ? "ok" : "warn"}`}>
            {scaleAdapter
              ? scaleAdapter.available
                ? `v${scaleAdapter.version ?? "?"} · ${scaleAdapter.invocationKind}`
                : zh
                  ? "未检测到 SCALE CLI（原生 DAG 可用）"
                  : "SCALE CLI unavailable (Native DAG active)"
              : "—"}
          </span>
          {scaleAdapter?.presetCount != null && (
            <span className="md-pill tabular-nums">
              {zh ? `${scaleAdapter.presetCount} 套 SCALE 预设` : `${scaleAdapter.presetCount} SCALE presets`}
            </span>
          )}
          {scaleAdapter?.commit && (
            <span className="md-pill mono">{scaleAdapter.commit}</span>
          )}
        </div>
        <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
          <button
            type="button"
            className="md-btn sm"
            disabled={checkingGates || !scaleAdapter?.available || !selectedProject}
            onClick={() => void handleInspectGates()}
          >
            {checkingGates ? "…" : zh ? "检查 G0-G23 门禁" : "Inspect G0-G23 Gates"}
          </button>
          <button
            type="button"
            className="md-btn sm primary"
            disabled={runningPreflight || !scaleAdapter?.available || !selectedProject}
            onClick={() => void handleRunPreflight()}
          >
            {runningPreflight ? "…" : zh ? "运行 SCALE Preflight" : "Run SCALE Preflight"}
          </button>
          <button
            type="button"
            className="md-btn sm"
            disabled={loading}
            onClick={() => void loadAll()}
          >
            {loading ? "…" : zh ? "刷新" : "Refresh"}
          </button>
        </div>
      </div>

      {/* 5 Built-in Out-of-the-Box Workflows */}
      <div className="card">
        <div className="card-head">
          <h2 className="card-title">
            {zh ? "内置 5 大开箱核心工作流（SCALE 治理驱动）" : "5 Built-In Governed Core Workflows"}
          </h2>
          <span className="md-pill ok tabular-nums">{workflows.length}</span>
        </div>

        <div className="wf-grid">
          {workflows.map((wf) => {
            const active = activeWorkflow?.id === wf.id;
            return (
              <button
                key={wf.id}
                type="button"
                className={`wf-card${active ? " active" : ""}`}
                onClick={() => setSelectedWfId(wf.id)}
              >
                <div className="session-top">
                  <strong style={{ fontSize: 13 }}>{zh ? wf.nameZh : wf.name}</strong>
                  <span className="md-pill mono">{wf.steps.length} steps</span>
                </div>
                <div className="muted" style={{ fontSize: 11.5, textAlign: "left" }}>
                  {zh ? wf.descriptionZh : wf.description}
                </div>
                <div className="rt-cap-tags">
                  <span className="md-pill mono">scale:{wf.scalePresetRef}</span>
                  {wf.governanceGates.slice(0, 5).map((g) => (
                    <span key={g} className="md-pill mono">
                      {g}
                    </span>
                  ))}
                </div>
              </button>
            );
          })}
        </div>

        {activeWorkflow && (
          <form onSubmit={handleLaunch} className="wf-launch-box">
            <div className="session-top" style={{ marginBottom: 8 }}>
              <strong style={{ fontSize: 12.5 }}>
                {zh ? `执行链路预览：${activeWorkflow.nameZh}` : `Pipeline Preview: ${activeWorkflow.name}`}
              </strong>
              <span className="md-pill mono">{activeWorkflow.collabMode}</span>
            </div>

            <div className="wf-steps-row">
              {activeWorkflow.steps.map((step, idx) => (
                <div key={step.key} className="wf-step-pill">
                  <span className="muted tabular-nums">{idx + 1}.</span>
                  <span>{zh ? step.titleZh : step.title}</span>
                  <span className="md-pill mono">{step.role}</span>
                  {step.requiresGate && (
                    <span className="md-pill warn">{zh ? "人工审批门" : "Gate"}</span>
                  )}
                </div>
              ))}
            </div>

            <div className="form-grid" style={{ marginTop: 10 }}>
              <select
                className="md-select"
                value={projectId}
                onChange={(e) => setProjectId(e.target.value)}
              >
                <option value="">{zh ? "默认工作区" : "Default Workspace"}</option>
                {projects.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.name} ({p.rootPath})
                  </option>
                ))}
              </select>

              <select
                className="md-select"
                value={runtime}
                onChange={(e) => setRuntime(e.target.value)}
              >
                <option value="llm">Native LLM</option>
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
                      CLI · {r.label} {r.installed ? "✓" : "(missing)"}
                    </option>
                  ))}
              </select>

              <label className="switch-row" style={{ cursor: "pointer" }}>
                <span style={{ fontSize: 12 }}>
                  {zh ? "创建后立即启动执行循环" : "Auto-start scheduler immediately"}
                </span>
                <input
                  type="checkbox"
                  checked={autoStart}
                  onChange={(e) => setAutoStart(e.target.checked)}
                />
              </label>
            </div>

            <div className="reply-row" style={{ marginTop: 10 }}>
              <input
                className="md-input"
                value={objective}
                onChange={(e) => setObjective(e.target.value)}
                placeholder={
                  zh
                    ? `输入要交由「${activeWorkflow.nameZh}」完成的具体目标…`
                    : `Describe the objective for ${activeWorkflow.name}…`
                }
              />
              <button
                type="submit"
                className="md-btn sm primary"
                disabled={launching || !objective.trim()}
              >
                {launching ? "…" : zh ? "启动工作流" : "Launch Workflow"}
              </button>
            </div>
          </form>
        )}
      </div>

      {gateReport && (
        <div className="card">
          <div className="card-head">
            <h3 className="card-title">
              {zh ? "SCALE 门禁目录快照" : "SCALE Gate Catalog Snapshot"}
            </h3>
            <button type="button" className="md-btn sm" onClick={() => setGateReport(null)}>
              {zh ? "关闭" : "Close"}
            </button>
          </div>
          <pre className="ask-pre" style={{ maxHeight: 220, overflow: "auto" }}>
            {JSON.stringify(
              {
                verificationProfile: gateReport.verificationProfile,
                summary: gateReport.summary,
                extensions: gateReport.extensions,
                warnings: gateReport.warnings,
              },
              null,
              2
            )}
          </pre>
        </div>
      )}

      {/* Governance Evidence Ledger */}
      <div className="card">
        <div className="card-head">
          <h3 className="card-title">
            {zh ? "工作流治理与验证证据账本" : "Workflow Governance & Verification Evidence"}
          </h3>
          <span className="md-pill tabular-nums">{evidence.length}</span>
        </div>
        {evidence.length === 0 ? (
          <div className="empty-box">
            {zh
              ? "暂无持久化证据记录。启动工作流或运行 SCALE Preflight 后将自动沉淀可审计证据。"
              : "No persisted evidence yet. Launch a workflow or run SCALE Preflight to record verifiable evidence."}
          </div>
        ) : (
          <div className="session-list">
            {evidence.map((ev) => (
              <div key={ev.id} className="session-card">
                <div className="session-top">
                  <span className="mono" style={{ fontSize: 12, fontWeight: 600 }}>
                    {ev.gate}
                  </span>
                  <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                    <span className="md-pill mono">{ev.source}</span>
                    <span className={`md-pill ${ev.passed ? "ok" : "bad"}`}>{ev.status}</span>
                    <span className="muted" style={{ fontSize: 10.5 }}>
                      {fmtRelativeTime(ev.createdAt, lang)}
                    </span>
                  </div>
                </div>
                <div style={{ fontSize: 12 }}>{ev.summary}</div>
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
};
