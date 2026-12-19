import React, { useCallback, useEffect, useState } from "react";
import { WorkflowDagCanvas } from "./WorkflowDagCanvas";
import type { LlmProviderRecord, ProjectRecord } from "../contracts/types";
import type {
  AdvanceWorkflowRunOutcome,
  CoreWorkflowDefinition,
  InstalledRuntimeInfo,
  ScaleAdapterStatus,
  WorkflowEvidenceRecord,
  WorkflowGateVerification,
  WorkflowRunRecord,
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

function runStatusPill(status: string): string {
  switch (status) {
    case "completed":
      return "md-pill ok";
    case "awaiting_gates":
      return "md-pill warn";
    case "failed":
    case "cancelled":
      return "md-pill bad";
    default:
      return "md-pill live";
  }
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
  const [runs, setRuns] = useState<WorkflowRunRecord[]>([]);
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

  // MVP-3: Persisted Run Inspector, Gate Verification & Acceptance Advancement
  const [selectedRunId, setSelectedRunId] = useState<string>("");
  const [selectedVerification, setSelectedVerification] =
    useState<WorkflowGateVerification | null>(null);
  const [selectedRunEvidence, setSelectedRunEvidence] = useState<WorkflowEvidenceRecord[]>([]);
  const [loadingRunDetail, setLoadingRunDetail] = useState(false);
  const [verifyingGates, setVerifyingGates] = useState(false);
  const [advancingRun, setAdvancingRun] = useState(false);
  const [blockedOutcome, setBlockedOutcome] = useState<AdvanceWorkflowRunOutcome | null>(null);

  // Manual gate evidence recorder
  const [evGate, setEvGate] = useState<string>("");
  const [evPassed, setEvPassed] = useState<boolean>(true);
  const [evSummary, setEvSummary] = useState<string>("");
  const [recordingEvidence, setRecordingEvidence] = useState(false);

  const selectedProject = projects.find((p) => p.id === projectId) ?? projects[0] ?? null;

  useEffect(() => {
    if (!projectId && projects.length > 0) {
      setProjectId(projects[0].id);
    }
  }, [projects, projectId]);

  const loadRunDetail = useCallback(
    async (runId: string) => {
      if (!client || !runId) {
        setSelectedVerification(null);
        setSelectedRunEvidence([]);
        return;
      }
      setLoadingRunDetail(true);
      try {
        const res = await client.getWorkflowRun(runId);
        setSelectedVerification(res.verification);
        setSelectedRunEvidence(res.evidence);
        setRuns((prev) => prev.map((r) => (r.runId === res.run.runId ? res.run : r)));
        const nextPendingGate =
          res.verification.failedGates[0] ??
          res.verification.missingGates[0] ??
          res.run.requiredGates[0] ??
          "";
        setEvGate((prev) =>
          prev && res.run.requiredGates.includes(prev) ? prev : nextPendingGate
        );
      } catch (err) {
        onNotice(err instanceof Error ? err.message : String(err));
      } finally {
        setLoadingRunDetail(false);
      }
    },
    [client, onNotice]
  );

  const loadAll = useCallback(async () => {
    if (!client) return;
    setLoading(true);
    try {
      const [tplRes, evRes, runsRes] = await Promise.all([
        client.listWorkflowTemplates(false),
        client.listWorkflowEvidence({
          dir: selectedProject?.rootPath,
          limit: 30,
        }),
        client.listWorkflowRuns(50).catch(() => ({ at: 0, count: 0, runs: [] })),
      ]);
      setWorkflows(tplRes.workflows);
      setScaleAdapter(tplRes.scaleAdapter);
      setEvidence(evRes.evidence);
      setRuns(runsRes.runs);
      setSelectedRunId((prev) => {
        if (prev && runsRes.runs.some((r) => r.runId === prev)) return prev;
        return runsRes.runs[0]?.runId ?? "";
      });
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
    }
  }, [client, selectedProject?.rootPath, onNotice]);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  useEffect(() => {
    setBlockedOutcome(null);
    if (selectedRunId) {
      void loadRunDetail(selectedRunId);
    } else {
      setSelectedVerification(null);
      setSelectedRunEvidence([]);
    }
  }, [selectedRunId, loadRunDetail]);

  const activeWorkflow = workflows.find((w) => w.id === selectedWfId) ?? workflows[0] ?? null;
  const selectedRun = runs.find((r) => r.runId === selectedRunId) ?? null;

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
      const newRunId = res.snapshot.run.id;
      setObjective("");
      setBlockedOutcome(null);
      await onRefresh();
      await loadAll();
      setSelectedRunId(newRunId);
      await loadRunDetail(newRunId);
      onNotice(
        zh
          ? `已启动「${activeWorkflow.nameZh}」(${res.snapshot.tasks.length} 个 DAG 节点，已落盘门禁追踪)`
          : `Launched "${activeWorkflow.name}" (${res.snapshot.tasks.length} DAG tasks, persisted)`
      );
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
        runId: selectedRun?.runId,
        workflowId: selectedRun?.workflowId ?? activeWorkflow?.id,
      });
      await loadAll();
      if (selectedRun?.runId) await loadRunDetail(selectedRun.runId);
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

  const handleVerifyGates = async () => {
    if (!client || !selectedRun) return;
    setVerifyingGates(true);
    try {
      const res = await client.verifyWorkflowRunGates(selectedRun.runId);
      setSelectedVerification(res.verification);
      setRuns((prev) => prev.map((r) => (r.runId === res.run.runId ? res.run : r)));
      if (res.verification.allPassed) {
        setBlockedOutcome(null);
      }
      onNotice(
        res.verification.allPassed
          ? zh
            ? `门禁校验全部通过 (${res.verification.passedGates.length}/${res.run.requiredGates.length})`
            : `All ${res.verification.passedGates.length} required gates passed`
          : zh
            ? `尚有门禁未满足：缺失 ${res.verification.missingGates.length}，失败 ${res.verification.failedGates.length}`
            : `Gates incomplete: ${res.verification.missingGates.length} missing, ${res.verification.failedGates.length} failed`
      );
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setVerifyingGates(false);
    }
  };

  const handleRecordGateEvidence = async (gate: string, passed: boolean, summary: string) => {
    if (!client || !selectedRun || !gate.trim() || !summary.trim()) return;
    setRecordingEvidence(true);
    try {
      await client.recordWorkflowEvidence({
        runId: selectedRun.runId,
        workflowId: selectedRun.workflowId,
        gate: gate.trim(),
        status: passed ? "passed" : "failed",
        passed,
        summary: summary.trim(),
      });
      setBlockedOutcome(null);
      await loadRunDetail(selectedRun.runId);
      await loadAll();
      onNotice(
        zh
          ? `已记录门禁 ${gate.trim()} 证据：${passed ? "通过" : "失败"}`
          : `Recorded ${gate.trim()} evidence: ${passed ? "passed" : "failed"}`
      );
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setRecordingEvidence(false);
    }
  };

  const handleSubmitEvidenceForm = async (e: React.FormEvent) => {
    e.preventDefault();
    await handleRecordGateEvidence(evGate, evPassed, evSummary);
    setEvSummary("");
  };

  const handleAdvanceRun = async (targetStatus: "completed" | "cancelled") => {
    if (!client || !selectedRun) return;
    setAdvancingRun(true);
    try {
      const outcome = await client.advanceWorkflowRun(selectedRun.runId, {
        targetStatus,
        note:
          targetStatus === "completed"
            ? zh
              ? "Cockpit 门禁校验全部通过，确认验收完成"
              : "All SCALE gates verified and accepted via Cockpit"
            : undefined,
      });
      if (outcome.verification) {
        setSelectedVerification(outcome.verification);
      }
      if (outcome.blocked) {
        setBlockedOutcome(outcome);
        onNotice(
          zh
            ? `验收被门禁阻断 (${outcome.code ?? "EVIDENCE_GATE_BLOCKED"})`
            : `Completion blocked by gate (${outcome.code ?? "EVIDENCE_GATE_BLOCKED"})`
        );
        return;
      }
      setBlockedOutcome(null);
      await loadRunDetail(selectedRun.runId);
      await loadAll();
      await onRefresh();
      onNotice(
        targetStatus === "completed"
          ? zh
            ? `工作流「${selectedRun.workflowName}」已通过全部门禁并验收完成`
            : `Workflow "${selectedRun.workflowName}" accepted and completed`
          : zh
            ? `已中止工作流运行 ${selectedRun.runId}`
            : `Cancelled workflow run ${selectedRun.runId}`
      );
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setAdvancingRun(false);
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
                  ? "未检测到 SCALE CLI（原生 DAG + 证据门禁可用）"
                  : "SCALE CLI unavailable (Native DAG + Gate Engine active)"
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
            <WorkflowDagCanvas
              workflow={activeWorkflow}
              verification={
                selectedRun && selectedRun.workflowId === activeWorkflow.id
                  ? selectedVerification
                  : null
              }
              runStatus={
                selectedRun && selectedRun.workflowId === activeWorkflow.id
                  ? selectedRun.status
                  : null
              }
              lang={lang}
              canRecordGate={Boolean(
                selectedRun &&
                  selectedRun.workflowId === activeWorkflow.id &&
                  selectedRun.status !== "completed"
              )}
              recording={recordingEvidence}
              onRecordGate={(gate, passed, summary) =>
                void handleRecordGateEvidence(gate, passed, summary)
              }
            />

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

      {/* MVP-3: Persisted SCALE Workflow Runs, Gate Verification & Acceptance Engine */}
      <div className="card" data-testid="wf-runs-panel">
        <div className="card-head">
          <div>
            <h3 className="card-title">
              {zh
                ? "持久化工作流运行与 SCALE 门禁验收引擎"
                : "Persisted Workflow Runs & SCALE Gate Verification"}
            </h3>
            <div className="muted" style={{ fontSize: 11 }}>
              {zh
                ? "所有必选 SCALE 门禁通过且无未决人工审批门后，方可推进至验收完成（否则 412 EVIDENCE_GATE_BLOCKED 拦截）。"
                : "Completion requires all required SCALE gates to pass with zero pending decision gates (enforced via HTTP 412)."}
            </div>
          </div>
          <span className="md-pill tabular-nums">{runs.length}</span>
        </div>

        {runs.length === 0 ? (
          <div className="empty-box">
            {zh
              ? "暂无持久化工作流运行记录。在上方选择一个模板并点击“启动工作流”即可开始门禁追踪。"
              : "No persisted workflow runs yet. Launch a workflow above to track SCALE gates."}
          </div>
        ) : (
          <div className="wf-runs-layout">
            <div style={{ display: "grid", gap: 8 }} data-testid="wf-runs-list">
              {runs.map((r) => {
                const active = r.runId === selectedRunId;
                const pct =
                  r.evidenceTotalCount > 0
                    ? Math.round((r.evidencePassedCount / r.evidenceTotalCount) * 100)
                    : 100;
                return (
                  <button
                    key={r.runId}
                    type="button"
                    className={`wf-run-item${active ? " active" : ""}`}
                    onClick={() => setSelectedRunId(r.runId)}
                  >
                    <div className="session-top">
                      <strong style={{ fontSize: 12.5 }}>{r.workflowName}</strong>
                      <span className={runStatusPill(r.status)}>{r.status}</span>
                    </div>
                    <div style={{ fontSize: 12 }}>{r.objective}</div>
                    <div className="session-meta mono tabular-nums">
                      <span>{r.workflowId}</span>
                      <span>
                        · {zh ? "门禁" : "gates"} {r.evidencePassedCount}/{r.evidenceTotalCount} ({pct}%)
                      </span>
                    </div>
                    <div className="md-meter">
                      <i
                        className={
                          r.status === "completed"
                            ? "ok"
                            : r.status === "failed" || r.status === "cancelled"
                              ? "bad"
                              : "warn"
                        }
                        style={{ width: `${pct}%` }}
                      />
                    </div>
                  </button>
                );
              })}
            </div>

            {selectedRun && (
              <div
                className="session-card"
                data-testid="wf-run-inspector"
                style={{ display: "grid", gap: 12 }}
              >
                <div className="session-top">
                  <div>
                    <div style={{ display: "flex", alignItems: "center", gap: 6, flexWrap: "wrap" }}>
                      <strong style={{ fontSize: 13.5 }}>{selectedRun.workflowName}</strong>
                      <span className={runStatusPill(selectedRun.status)}>{selectedRun.status}</span>
                      <span className="md-pill mono">{selectedRun.runId}</span>
                    </div>
                    <div className="muted" style={{ fontSize: 12, marginTop: 2 }}>
                      {selectedRun.objective}
                    </div>
                  </div>
                  <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                    <button
                      type="button"
                      className="md-btn sm"
                      disabled={verifyingGates || loadingRunDetail}
                      onClick={() => void handleVerifyGates()}
                    >
                      {verifyingGates ? "…" : zh ? "校验门禁" : "Verify Gates"}
                    </button>
                    <button
                      type="button"
                      className="md-btn sm primary"
                      disabled={advancingRun || selectedRun.status === "completed"}
                      onClick={() => void handleAdvanceRun("completed")}
                    >
                      {advancingRun ? "…" : zh ? "推进验收完成" : "Advance & Accept"}
                    </button>
                    {selectedRun.status !== "completed" && selectedRun.status !== "cancelled" && (
                      <button
                        type="button"
                        className="md-btn sm danger"
                        disabled={advancingRun}
                        onClick={() => void handleAdvanceRun("cancelled")}
                      >
                        {zh ? "中止" : "Cancel"}
                      </button>
                    )}
                    <button
                      type="button"
                      className="md-btn sm"
                      onClick={() => onWorkflowLaunched(selectedRun.runId)}
                    >
                      {zh ? "查看协作 DAG ↗" : "Open DAG ↗"}
                    </button>
                  </div>
                </div>

                {blockedOutcome && (
                  <div className="wf-blocked-banner" data-testid="wf-gate-blocked-banner">
                    <div className="session-top">
                      <strong className="mono">
                        412 {blockedOutcome.code || "EVIDENCE_GATE_BLOCKED"}
                      </strong>
                      <button
                        type="button"
                        className="md-btn sm"
                        onClick={() => setBlockedOutcome(null)}
                      >
                        ×
                      </button>
                    </div>
                    <div>{blockedOutcome.error}</div>
                    {blockedOutcome.verification && (
                      <div className="mono" style={{ fontSize: 11 }}>
                        {zh ? "缺失门禁" : "Missing"}:{" "}
                        {blockedOutcome.verification.missingGates.join(", ") || "—"} ·{" "}
                        {zh ? "失败门禁" : "Failed"}:{" "}
                        {blockedOutcome.verification.failedGates.join(", ") || "—"} ·{" "}
                        {zh ? "待批决策门" : "Pending Decision Gates"}:{" "}
                        {blockedOutcome.verification.pendingDecisionGates}
                      </div>
                    )}
                  </div>
                )}

                {selectedVerification && (
                  <div style={{ display: "grid", gap: 8 }}>
                    <div className="session-top">
                      <strong style={{ fontSize: 12 }}>
                        {zh ? "SCALE 必选门禁矩阵" : "Required SCALE Gate Matrix"}
                      </strong>
                      <span
                        className={`md-pill tabular-nums ${
                          selectedVerification.allPassed ? "ok" : "warn"
                        }`}
                      >
                        {selectedVerification.passedGates.length}/{selectedVerification.items.length}{" "}
                        {selectedVerification.allPassed
                          ? zh
                            ? "全部就绪"
                            : "READY"
                          : zh
                            ? "待补齐"
                            : "PENDING"}
                      </span>
                    </div>

                    <div className="wf-gate-grid" data-testid="wf-gate-matrix">
                      {selectedVerification.items.map((item) => (
                        <div
                          key={item.gate}
                          className={`wf-gate-card status-${item.status}`}
                          data-testid={`wf-gate-${item.gate}`}
                        >
                          <div className="session-top">
                            <strong className="mono" style={{ fontSize: 12 }}>
                              {item.gate}
                            </strong>
                            <span
                              className={`md-pill ${
                                item.status === "passed"
                                  ? "ok"
                                  : item.status === "failed"
                                    ? "bad"
                                    : "warn"
                              }`}
                            >
                              {item.status}
                            </span>
                          </div>
                          <div className="muted" style={{ fontSize: 11 }}>
                            {item.summary || (zh ? "尚未提交验证证据" : "No evidence recorded yet")}
                          </div>
                          {selectedRun.status !== "completed" && (
                            <div style={{ display: "flex", gap: 4, flexWrap: "wrap" }}>
                              <button
                                type="button"
                                className="md-btn sm ok"
                                disabled={recordingEvidence}
                                onClick={() =>
                                  void handleRecordGateEvidence(
                                    item.gate,
                                    true,
                                    zh
                                      ? `门禁 ${item.gate} 已在 Cockpit 核验通过`
                                      : `Gate ${item.gate} verified in Cockpit`
                                  )
                                }
                              >
                                {zh ? "记录通过 ✓" : "Pass ✓"}
                              </button>
                              <button
                                type="button"
                                className="md-btn sm danger"
                                disabled={recordingEvidence}
                                onClick={() =>
                                  void handleRecordGateEvidence(
                                    item.gate,
                                    false,
                                    zh
                                      ? `门禁 ${item.gate} 核验未通过，待修复`
                                      : `Gate ${item.gate} check failed`
                                  )
                                }
                              >
                                {zh ? "标记失败 ✗" : "Fail ✗"}
                              </button>
                            </div>
                          )}
                        </div>
                      ))}
                    </div>
                  </div>
                )}

                {selectedRun.status !== "completed" && (
                  <form
                    onSubmit={handleSubmitEvidenceForm}
                    style={{
                      display: "grid",
                      gap: 8,
                      paddingTop: 8,
                      borderTop: "1px dashed var(--line)",
                    }}
                  >
                    <strong style={{ fontSize: 12 }}>
                      {zh ? "录入自定义门禁证据" : "Record Custom Gate Evidence"}
                    </strong>
                    <div className="form-grid">
                      <select
                        className="md-select"
                        aria-label={zh ? "选择门禁" : "Select Gate"}
                        value={evGate}
                        onChange={(e) => setEvGate(e.target.value)}
                      >
                        {selectedRun.requiredGates.map((g) => (
                          <option key={g} value={g}>
                            {g}
                          </option>
                        ))}
                      </select>
                      <select
                        className="md-select"
                        aria-label={zh ? "门禁结论" : "Gate Verdict"}
                        value={evPassed ? "passed" : "failed"}
                        onChange={(e) => setEvPassed(e.target.value === "passed")}
                      >
                        <option value="passed">{zh ? "通过 (passed)" : "Passed"}</option>
                        <option value="failed">{zh ? "失败 (failed)" : "Failed"}</option>
                      </select>
                    </div>
                    <div className="reply-row">
                      <input
                        className="md-input"
                        value={evSummary}
                        onChange={(e) => setEvSummary(e.target.value)}
                        placeholder={
                          zh
                            ? "填写命令输出、测试通过数或审查结论…"
                            : "Enter command output, test summary, or review evidence…"
                        }
                      />
                      <button
                        type="submit"
                        className="md-btn sm primary"
                        disabled={recordingEvidence || !evGate.trim() || !evSummary.trim()}
                      >
                        {recordingEvidence ? "…" : zh ? "记录证据" : "Record"}
                      </button>
                    </div>
                  </form>
                )}

                {selectedRunEvidence.length > 0 && (
                  <div style={{ display: "grid", gap: 6, paddingTop: 6, borderTop: "1px solid var(--line)" }}>
                    <span className="muted" style={{ fontSize: 11, fontWeight: 600 }}>
                      {zh
                        ? `当前运行证据流 (${selectedRunEvidence.length})`
                        : `Run Evidence History (${selectedRunEvidence.length})`}
                    </span>
                    {selectedRunEvidence.slice(0, 6).map((ev) => (
                      <div key={ev.id} className="switch-row" style={{ fontSize: 11.5 }}>
                        <div style={{ display: "flex", gap: 6, alignItems: "center", minWidth: 0 }}>
                          <span className={`md-pill ${ev.passed ? "ok" : "bad"}`}>{ev.gate}</span>
                          <span style={{ overflow: "hidden", textOverflow: "ellipsis" }}>
                            {ev.summary}
                          </span>
                        </div>
                        <span className="muted mono" style={{ fontSize: 10.5 }}>
                          {ev.source} · {fmtRelativeTime(ev.createdAt, lang)}
                        </span>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            )}
          </div>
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
