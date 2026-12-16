import React, { useMemo, useState } from "react";
import type { AgentInstanceRecord, ApprovalAsk, DecisionAction, RunSnapshot } from "../contracts/types";
import type { GatewayStatusPayload, HudSnapshotPayload, ScannedSessionItem } from "../lib/apiTypes";
import { DeckClient } from "../lib/client";
import {
  fmtClientLabel,
  fmtRelativeTime,
  fmtTokens,
  fmtUsd,
  phaseBadgeClass,
  riskBadgeClass,
} from "../lib/format";
import { t, type Lang } from "../lib/i18n";
import { jumpToSessionWindow } from "../lib/tauriBridge";

export type NavTabId =
  | "overview"
  | "projects"
  | "sessions"
  | "pets"
  | "agents"
  | "bots"
  | "capabilities"
  | "devices"
  | "gateway"
  | "usage"
  | "settings";

interface ControlRoomPageProps {
  client: DeckClient | null;
  lang: Lang;
  snapshot: HudSnapshotPayload | null;
  gatewayStatus?: GatewayStatusPayload | null;
  rawSessionsCount: number;
  sessions: ScannedSessionItem[];
  asks: ApprovalAsk[];
  instances: AgentInstanceRecord[];
  collabRuns?: RunSnapshot[];
  selectedEnv: string;
  onSelectEnv: (envId: string) => void;
  nodeOptions: { id: string; label: string; online: boolean; isLocal?: boolean }[];
  onDecideAsk: (
    askId: string,
    fenceToken: number,
    action: DecisionAction,
    answerText?: string
  ) => Promise<void>;
  onNavigate: (tab: NavTabId, targetId?: string) => void;
  onRefresh: () => Promise<void>;
  onNotice: (msg: string) => void;
}

export const ControlRoomPage: React.FC<ControlRoomPageProps> = ({
  client,
  lang,
  snapshot,
  gatewayStatus = null,
  rawSessionsCount,
  sessions,
  asks,
  instances,
  collabRuns = [],
  selectedEnv,
  onSelectEnv,
  nodeOptions,
  onDecideAsk,
  onNavigate,
  onRefresh,
  onNotice,
}) => {
  const [answerDrafts, setAnswerDrafts] = useState<Record<string, string>>({});

  const activeSessions = useMemo(() => {
    const now = Date.now();
    return sessions.filter(
      (s) =>
        s.phase === "running" ||
        s.phase === "waiting" ||
        (s.phase === "idle" && s.mtimeMs > 0 && now - s.mtimeMs < 180_000)
    );
  }, [sessions]);

  const runningInstances = useMemo(
    () => instances.filter((inst) => inst.status === "running" || inst.status === "starting"),
    [instances]
  );

  const quotas = snapshot?.quotas.providers ?? [];
  const usage = snapshot?.tokens ?? {
    period: "24h",
    source: "none",
    totals: { requests: 0, input: 0, output: 0, cacheRead: 0, cacheWrite: 0, total: 0 },
    cost: { usd: null, cacheSavedUsd: 0, priced: 0, unpriced: 0, unpricedModels: [] },
    health: { avgLatencyMs: null, avgTtftMs: null, errorCount: 0, errorRate: null },
    byProvider: {},
    byModel: [],
  };

  const completelyIdle =
    asks.length === 0 && activeSessions.length === 0 && runningInstances.length === 0;

  return (
    <>
      <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
        <button
          type="button"
          className={`md-btn sm ${selectedEnv === "all" ? "primary" : ""}`}
          onClick={() => onSelectEnv("all")}
        >
          {t(lang, "allNodes")} ({rawSessionsCount})
        </button>
        {nodeOptions.map((n) => (
          <button
            key={n.id}
            type="button"
            className={`md-btn sm ${selectedEnv === n.id ? "primary" : ""}`}
            onClick={() => onSelectEnv(n.id)}
          >
            {n.label} ·{" "}
            {n.isLocal
              ? lang === "zh" ? "本机" : "Local"
              : n.online
              ? "Mesh"
              : lang === "zh" ? "离线" : "Offline"}
          </button>
        ))}
      </div>

      <div className="kpi-grid">
        <div className="card">
          <span className="kpi-sub">{t(lang, "activeSessions")}</span>
          <div className="kpi-val tabular-nums">
            {activeSessions.filter((s) => s.phase === "running" || s.phase === "waiting").length}
          </div>
          <span className="kpi-sub tabular-nums">
            {lang === "zh" ? `归档总计 ${sessions.length}` : `${sessions.length} indexed total`}
          </span>
        </div>

        <div className="card">
          <span className="kpi-sub">{t(lang, "pendingApprovals")}</span>
          <div
            className="kpi-val tabular-nums"
            style={{ color: asks.length ? "var(--warn)" : "var(--ok)" }}
          >
            {asks.length}
          </div>
          <span className="kpi-sub">{t(lang, "fenceLabel")} Monotonic Guard</span>
        </div>

        <div className="card">
          <span className="kpi-sub">{t(lang, "liveInstances")}</span>
          <div className="kpi-val tabular-nums">{runningInstances.length}</div>
          <span className="kpi-sub tabular-nums">
            {lang === "zh" ? `历史实例 ${instances.length}` : `${instances.length} total tracked`}
          </span>
        </div>

        <div className="card">
          <span className="kpi-sub">Tokens ({usage.period})</span>
          <div className="kpi-val tabular-nums">{fmtTokens(usage.totals.total)}</div>
          <span className="kpi-sub tabular-nums">
            Cost: {fmtUsd(usage.cost.usd)}
            {usage.cost.unpriced > 0 ? ` (+${usage.cost.unpriced} unpriced)` : ""}
          </span>
        </div>
      </div>

      {asks.length > 0 && (
        <div className="security-surface">
          <div className="card-head">
            <h2 className="card-title">{t(lang, "pendingApprovals")}</h2>
            <span className="md-pill warn tabular-nums">{asks.length}</span>
          </div>
          <div className="ask-list">
            {asks.map((ask) => (
              <div key={ask.askId} className={`ask-card risk-${ask.riskLevel}`}>
                <div className="session-top">
                  <span className="mono" style={{ fontSize: 12, fontWeight: 600 }}>
                    {ask.toolName || ask.kind}
                  </span>
                  <div style={{ display: "flex", gap: 6 }}>
                    <span className={riskBadgeClass(ask.riskLevel)}>{ask.riskLevel}</span>
                    <span className="md-pill tabular-nums mono">#{ask.fenceToken}</span>
                  </div>
                </div>
                <div style={{ fontSize: 12.5 }}>{ask.summary}</div>
                {ask.rawArgs && <pre className="ask-pre">{ask.rawArgs}</pre>}
                {ask.kind === "question" ? (
                  <div className="reply-row">
                    <input
                      className="md-input"
                      value={answerDrafts[ask.askId] ?? ""}
                      onChange={(e) =>
                        setAnswerDrafts((d) => ({ ...d, [ask.askId]: e.target.value }))
                      }
                      placeholder={t(lang, "answer")}
                    />
                    <button
                      type="button"
                      className="md-btn sm primary"
                      onClick={() =>
                        void onDecideAsk(
                          ask.askId,
                          ask.fenceToken,
                          "answer",
                          answerDrafts[ask.askId] ?? ""
                        )
                      }
                    >
                      {t(lang, "answer")}
                    </button>
                  </div>
                ) : (
                  <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
                    <button
                      type="button"
                      className="md-btn sm ok"
                      onClick={() =>
                        void onDecideAsk(ask.askId, ask.fenceToken, "allow-once")
                      }
                    >
                      {t(lang, "allowOnce")}
                    </button>
                    <button
                      type="button"
                      className="md-btn sm"
                      onClick={() =>
                        void onDecideAsk(ask.askId, ask.fenceToken, "allow-always")
                      }
                    >
                      {t(lang, "allowAlways")}
                    </button>
                    <button
                      type="button"
                      className="md-btn sm danger"
                      onClick={() => void onDecideAsk(ask.askId, ask.fenceToken, "deny")}
                    >
                      {t(lang, "deny")}
                    </button>
                  </div>
                )}
              </div>
            ))}
          </div>
        </div>
      )}

      {completelyIdle ? (
        <div className="empty-cta-card">
          <div style={{ fontSize: 15, fontWeight: 650 }}>{t(lang, "noActiveTasks")}</div>
          <div className="muted" style={{ fontSize: 12.5, maxWidth: 520 }}>
            {t(lang, "noActiveTasksHint")}
          </div>
          <div style={{ display: "flex", gap: 8, flexWrap: "wrap", marginTop: 4 }}>
            <button
              type="button"
              className="md-btn sm primary"
              onClick={() => onNavigate("agents")}
            >
              {t(lang, "agentsTabCollab")}
            </button>
            <button
              type="button"
              className="md-btn sm"
              onClick={() => onNavigate("projects")}
            >
              {t(lang, "navProjects")}
            </button>
            <button
              type="button"
              className="md-btn sm"
              onClick={() => onNavigate("sessions")}
            >
              {t(lang, "navSessions")}
            </button>
          </div>
        </div>
      ) : (
        <div className="two-col">
          <div className="card">
            <div className="card-head">
              <h2 className="card-title">{t(lang, "activeSessions")}</h2>
              <button
                type="button"
                className="md-btn sm"
                onClick={() => onNavigate("sessions")}
              >
                {lang === "zh" ? "查看全部会话" : "All Sessions"}
              </button>
            </div>
            {activeSessions.length === 0 ? (
              <div className="empty-box">{t(lang, "noActiveTasks")}</div>
            ) : (
              <div className="session-list">
                {activeSessions.slice(0, 8).map((s) => (
                  <div key={s.id} className="session-card">
                    <div className="session-top">
                      <div style={{ display: "flex", alignItems: "center", gap: 8, minWidth: 0 }}>
                        {s.phase === "running" && (
                          <span className="eq" style={{ color: "var(--primary)" }}>
                            <i /><i /><i />
                          </span>
                        )}
                        <span className="session-title privacy-blur">{s.title || s.id}</span>
                      </div>
                      <span className={phaseBadgeClass(s.phase)}>{s.phase}</span>
                    </div>
                    <div className="session-meta privacy-blur">
                      <span className="md-pill">{fmtClientLabel(s.client)}</span>
                      <span className="md-pill mono">source: {s.source.kind}</span>
                      {s.phase === "unknown" && s.unknown?.reason && (
                        <span className="md-pill warn mono">{s.unknown.reason}</span>
                      )}
                      <span className="tabular-nums">{fmtRelativeTime(s.mtimeMs, lang)}</span>
                    </div>
                    <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                      <button
                        type="button"
                        className="md-btn sm"
                        onClick={() =>
                          void jumpToSessionWindow(s.id, s.client, s.projectPath).then((res) => {
                            if (res && !res.jumped) {
                              onNotice(
                                res.reason ||
                                  (lang === "zh" ? "未找到匹配的终端/IDE 窗口" : "Target window not found")
                              );
                            }
                          })
                        }
                      >
                        {t(lang, "jumpWindow")}
                      </button>
                      <button
                        type="button"
                        className="md-btn sm primary"
                        onClick={() => onNavigate("sessions", s.id)}
                      >
                        {lang === "zh" ? "进入会话" : "Inspect"}
                      </button>
                    </div>
                  </div>
                ))}
              </div>
            )}
          </div>

          <div className="card">
            <div className="card-head">
              <h2 className="card-title">{t(lang, "liveInstances")}</h2>
              <button
                type="button"
                className="md-btn sm"
                onClick={() => onNavigate("agents")}
              >
                {t(lang, "navAgents")}
              </button>
            </div>
            {runningInstances.length === 0 ? (
              <div className="empty-box">
                {lang === "zh" ? "暂无运行中的受管实例" : "No supervised instances running"}
              </div>
            ) : (
              <div className="quota-grid">
                {runningInstances.map((inst) => (
                  <div key={inst.id} className="session-card">
                    <div className="session-top">
                      <strong>{fmtClientLabel(inst.client)}</strong>
                      <div style={{ display: "flex", gap: 6 }}>
                        <span className="md-pill live">{inst.status}</span>
                        {inst.pid != null && (
                          <span className="md-pill mono tabular-nums">PID {inst.pid}</span>
                        )}
                      </div>
                    </div>
                    <div className="muted mono" style={{ fontSize: 11 }}>
                      {inst.worktreePath}
                    </div>
                    <div style={{ display: "flex", gap: 6 }}>
                      <button
                        type="button"
                        className="md-btn sm danger"
                        onClick={async () => {
                          if (!client) return;
                          try {
                            await client.stopAgentInstance(inst.id);
                            await onRefresh();
                          } catch (err) {
                            onNotice(err instanceof Error ? err.message : String(err));
                          }
                        }}
                      >
                        Stop
                      </button>
                    </div>
                  </div>
                ))}
              </div>
            )}
          </div>
        </div>
      )}

        <div className="gw-strip">
          <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap", minWidth: 0 }}>
            <strong style={{ fontSize: 12.5 }}>
              {lang === "zh" ? "原生 MCP Gateway" : "Native MCP Gateway"}
            </strong>
            <span className={`md-pill ${gatewayStatus?.enabled ? "ok" : "warn"}`}>
              {gatewayStatus
                ? gatewayStatus.enabled
                  ? lang === "zh"
                    ? "内置就绪"
                    : "Ready"
                  : lang === "zh"
                    ? "已停用"
                    : "Disabled"
                : "—"}
            </span>
            {gatewayStatus && (
              <>
                <span className="md-pill mono">POST {gatewayStatus.mcpEndpoint}</span>
                <span className="md-pill mono">
                  active: {gatewayStatus.policy.activeLevel} / max: {gatewayStatus.policy.maxLevel}
                </span>
                <span className="md-pill tabular-nums">
                  {lang === "zh"
                    ? `工具 ${gatewayStatus.exposedToolCount}/${gatewayStatus.totalBuiltinTools}`
                    : `Tools ${gatewayStatus.exposedToolCount}/${gatewayStatus.totalBuiltinTools}`}
                </span>
                <span className="md-pill tabular-nums">
                  {lang === "zh"
                    ? `外部 MCP 会话 ${gatewayStatus.activeMcpSessions}`
                    : `MCP Sessions ${gatewayStatus.activeMcpSessions}`}
                </span>
              </>
            )}
          </div>
          <button
            type="button"
            className="md-btn sm"
            onClick={() => onNavigate("gateway")}
          >
            {lang === "zh" ? "权限策略与审计 →" : "Policy & Audit →"}
          </button>
        </div>

        <div className="card">
          <div className="card-head">
            <h2 className="card-title">{t(lang, "agentsTabCollab")}</h2>
            <button
              type="button"
              className="md-btn sm primary"
              onClick={() => onNavigate("agents")}
            >
              {lang === "zh" ? "打开协作编排台" : "Open Collab Room"}
            </button>
          </div>
          {collabRuns.length === 0 ? (
            <div className="empty-box">
              {lang === "zh"
                ? "暂无进行中的多智能体协作编排，点击上方快速发起 6 种预设模式。"
                : "No multi-agent collaboration runs yet. Open the Collab Room to launch one."}
            </div>
          ) : (
            <div className="settings-grid">
              {collabRuns.slice(0, 4).map((r) => (
                <div
                  key={r.run.id}
                  className="session-card clickable-card"
                  role="button"
                  tabIndex={0}
                  onClick={() => onNavigate("agents", r.run.id)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" || e.key === " ") {
                      e.preventDefault();
                      onNavigate("agents", r.run.id);
                    }
                  }}
                >
                  <div className="session-top">
                    <strong style={{ fontSize: 12.5 }}>{r.run.objective}</strong>
                    <span className={`md-pill ${r.convergence.converged ? "ok" : "live"}`}>
                      {r.convergence.completed}/{r.convergence.total}
                    </span>
                  </div>
                  <div className="session-meta">
                    <span className="md-pill">{r.run.mode}</span>
                    {r.gates.some((g) => g.status === "pending") && (
                      <span className="md-pill warn">
                        {r.gates.filter((g) => g.status === "pending").length} Gate(s)
                      </span>
                    )}
                    <span className="muted" style={{ marginLeft: "auto", fontSize: 10.5 }}>
                      {lang === "zh" ? "查看编排 ↗" : "Inspect ↗"}
                    </span>
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>

        <div className="card">
          <div className="card-head">
            <h2 className="card-title">{t(lang, "quotasTitle")}</h2>
          <div style={{ display: "flex", gap: 6, alignItems: "center" }}>
            {usage.cost.unpriced > 0 && (
              <span className="md-pill warn">{t(lang, "unpricedNote")}</span>
            )}
            <button
              type="button"
              className="md-btn sm"
              onClick={() => onNavigate("usage")}
            >
              {t(lang, "navUsage")}
            </button>
          </div>
        </div>
        {quotas.length === 0 ? (
          <div className="empty-box">{t(lang, "noQuotas")}</div>
        ) : (
          <div className="settings-grid">
            {quotas.map((q) => (
              <div key={q.id} className="session-card">
                <div className="session-top">
                  <strong>{q.name}</strong>
                  <span className="md-pill">{q.provider}</span>
                </div>
                {q.windows.map((w) => {
                  const pct = w.percent;
                  const cls =
                    pct === null
                      ? "off"
                      : pct >= 90
                      ? "bad"
                      : pct >= 70
                      ? "warn"
                      : "ok";
                  return (
                    <div key={w.name} style={{ display: "grid", gap: 4 }}>
                      <div className="host-row tabular-nums" style={{ fontSize: 11.5 }}>
                        <span>{w.name}</span>
                        <span>
                          {pct === null ? t(lang, "missingPct") : `${pct.toFixed(1)}%`}
                        </span>
                      </div>
                      <div className="md-meter">
                        <i className={cls} style={{ width: `${pct ?? 0}%` }} />
                      </div>
                    </div>
                  );
                })}
              </div>
            ))}
          </div>
        )}
      </div>
    </>
  );
};
