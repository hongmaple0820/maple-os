import React, { useCallback, useEffect, useMemo, useState } from "react";
import type { ApprovalAsk, DecisionAction } from "../contracts/types";
import type {
  GatewayPermissionLevel,
  GatewayToolDescriptor,
  GatewayToolInvocationRecord,
} from "../lib/apiTypes";
import type { DeckClient } from "../lib/client";
import { fmtRelativeTime, riskBadgeClass } from "../lib/format";
import { t, type Lang } from "../lib/i18n";

interface SessionGatewayToolsDrawerProps {
  client: DeckClient | null;
  lang: Lang;
  sessionId: string;
  projectPath: string;
  sessionAsks: ApprovalAsk[];
  onDecideAsk: (
    askId: string,
    fenceToken: number,
    action: DecisionAction,
    answerText?: string
  ) => Promise<void>;
  onInvocationFinished: () => Promise<void>;
  onNotice: (msg: string) => void;
}

function defaultArgsForTool(toolName: string, projectPath: string): Record<string, unknown> {
  const base = projectPath.trim();
  switch (toolName) {
    case "maple_read_file":
      return { path: base ? `${base}\\README.md` : "README.md", startLine: 1, endLine: 80 };
    case "maple_list_dir":
      return { path: base || ".", maxEntries: 50 };
    case "maple_write_file":
      return { path: base ? `${base}\\notes.tmp.txt` : "notes.tmp.txt", content: "", append: false };
    case "maple_run_command":
      return { command: "git status --short", cwd: base || undefined, timeoutMs: 15000 };
    case "maple_list_sessions":
      return { activeOnly: false, limit: 20 };
    case "maple_permission":
      return { action: "get" };
    case "maple_send_session_prompt":
      return { to: "", text: "" };
    default:
      return {};
  }
}

function statusPillClass(status: string): string {
  switch (status) {
    case "completed":
      return "md-pill ok";
    case "awaiting_approval":
      return "md-pill warn";
    case "running":
      return "md-pill live";
    case "denied":
    case "failed":
      return "md-pill bad";
    default:
      return "md-pill";
  }
}

export const SessionGatewayToolsDrawer: React.FC<SessionGatewayToolsDrawerProps> = ({
  client,
  lang,
  sessionId,
  projectPath,
  sessionAsks,
  onDecideAsk,
  onInvocationFinished,
  onNotice,
}) => {
  const zh = lang === "zh";
  const [tools, setTools] = useState<GatewayToolDescriptor[]>([]);
  const [activeLevel, setActiveLevel] = useState<GatewayPermissionLevel>("readonly");
  const [maxLevel, setMaxLevel] = useState<GatewayPermissionLevel>("execute");
  const [selectedName, setSelectedName] = useState<string>("maple_status");
  const [argsText, setArgsText] = useState<string>("{}");
  const [summaryInput, setSummaryInput] = useState<string>("");
  const [invocations, setInvocations] = useState<GatewayToolInvocationRecord[]>([]);
  const [loading, setLoading] = useState(false);
  const [running, setRunning] = useState(false);

  const loadData = useCallback(async () => {
    if (!client) return;
    setLoading(true);
    try {
      const [toolsRes, invRes] = await Promise.all([
        client.listGatewayTools(true),
        client.listGatewayInvocations(sessionId, 30),
      ]);
      setTools(toolsRes.tools);
      setActiveLevel(toolsRes.activeLevel);
      setMaxLevel(toolsRes.maxLevel);
      setInvocations(invRes.invocations);
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
    }
  }, [client, sessionId, onNotice]);

  useEffect(() => {
    void loadData();
  }, [loadData]);

  // Poll briefly while any invocation in this session is running or awaiting approval
  const hasInFlight = useMemo(
    () =>
      invocations.some(
        (i) => i.status === "awaiting_approval" || i.status === "running"
      ),
    [invocations]
  );

  useEffect(() => {
    if (!client || !hasInFlight) return;
    const timer = setInterval(() => {
      void client
        .listGatewayInvocations(sessionId, 30)
        .then((res) => {
          setInvocations(res.invocations);
          if (!res.invocations.some((i) => i.status === "running")) {
            void onInvocationFinished();
          }
        })
        .catch(() => {});
    }, 1500);
    return () => clearInterval(timer);
  }, [client, sessionId, hasInFlight, onInvocationFinished]);

  const selectedTool = useMemo(
    () => tools.find((item) => item.name === selectedName) ?? tools[0] ?? null,
    [tools, selectedName]
  );

  const handleSelectTool = (name: string) => {
    setSelectedName(name);
    const preset = defaultArgsForTool(name, projectPath);
    setArgsText(JSON.stringify(preset, null, 2));
    setSummaryInput("");
  };

  const handleInvoke = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!client || !selectedTool) return;
    if (!selectedTool.allowedNow) {
      onNotice(
        zh
          ? `工具 ${selectedTool.name} 需要 ${selectedTool.requiredLevel} 权限（当前为 ${activeLevel}）`
          : `Tool ${selectedTool.name} requires ${selectedTool.requiredLevel} (active: ${activeLevel})`
      );
      return;
    }

    let parsedArgs: Record<string, unknown> = {};
    try {
      const trimmed = argsText.trim();
      if (trimmed) {
        const val = JSON.parse(trimmed) as unknown;
        if (!val || typeof val !== "object" || Array.isArray(val)) {
          throw new Error(zh ? "参数必须是 JSON 对象" : "Arguments must be a JSON object");
        }
        parsedArgs = val as Record<string, unknown>;
      }
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
      return;
    }

    setRunning(true);
    try {
      const outcome = await client.callGatewayTool({
        toolName: selectedTool.name,
        arguments: parsedArgs,
        sessionId,
        clientId: "cockpit-session",
        summary: summaryInput.trim() || undefined,
      });
      if (outcome.requiresApproval) {
        onNotice(
          zh
            ? `已触发审批栅栏 #${outcome.ask?.fenceToken ?? ""}，可在桌面 HUD、本页或配对手机端批复`
            : `Approval required (#${outcome.ask?.fenceToken ?? ""}); decide here, on HUD, or paired Mobile`
        );
      } else {
        onNotice(
          zh
            ? `工具 ${selectedTool.name} 已执行（${outcome.status}）并写入会话记录`
            : `Tool ${selectedTool.name} finished (${outcome.status}) and logged to session`
        );
      }
      await loadData();
      await onInvocationFinished();
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setRunning(false);
    }
  };

  const pendingGatewayAsks = useMemo(
    () => sessionAsks.filter((a) => a.askId.startsWith("gwtool_")),
    [sessionAsks]
  );

  return (
    <div style={{ display: "grid", gap: 12, flex: 1, overflowY: "auto", padding: "4px 2px" }}>
      <div className="session-card">
        <div className="session-top">
          <div style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap" }}>
            <strong style={{ fontSize: 13 }}>
              {zh ? "MapleOS 原生受控工具执行器" : "MapleOS Native Controlled Tool Executor"}
            </strong>
            <span className="md-pill mono">active: {activeLevel}</span>
            <span className="md-pill mono">max: {maxLevel}</span>
          </div>
          <button
            type="button"
            className="md-btn sm"
            disabled={loading}
            onClick={() => void loadData()}
          >
            {loading ? "…" : zh ? "刷新工具" : "Refresh"}
          </button>
        </div>

        <form onSubmit={handleInvoke} style={{ display: "grid", gap: 10, marginTop: 8 }}>
          <div style={{ display: "flex", gap: 8, flexWrap: "wrap", alignItems: "center" }}>
            <select
              className="select"
              style={{ flex: 1, minWidth: 220 }}
              value={selectedTool?.name ?? selectedName}
              onChange={(e) => handleSelectTool(e.target.value)}
            >
              {tools.map((item) => (
                <option key={item.name} value={item.name}>
                  {item.name} [{item.requiredLevel} · {item.riskLevel}]
                  {!item.allowedNow ? (zh ? " (权限不足)" : " (blocked)") : ""}
                </option>
              ))}
            </select>
            {selectedTool && (
              <>
                <span className={riskBadgeClass(selectedTool.riskLevel)}>
                  {selectedTool.riskLevel}
                </span>
                <span className={`md-pill ${selectedTool.allowedNow ? "ok" : "bad"}`}>
                  {selectedTool.allowedNow
                    ? selectedTool.requiresApproval
                      ? zh
                        ? "需审批执行"
                        : "Approval Gated"
                      : zh
                        ? "低危直通"
                        : "Auto Allowed"
                    : zh
                      ? `需 ${selectedTool.requiredLevel}`
                      : `Requires ${selectedTool.requiredLevel}`}
                </span>
              </>
            )}
          </div>

          {selectedTool && (
            <div className="muted" style={{ fontSize: 11.5 }}>
              {selectedTool.description}
            </div>
          )}

          <textarea
            className="input mono"
            rows={4}
            style={{ fontSize: 11.5 }}
            value={argsText}
            onChange={(e) => setArgsText(e.target.value)}
            placeholder='{"path": "README.md"}'
          />

          <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
            <input
              className="input"
              style={{ flex: 1, fontSize: 11.5 }}
              value={summaryInput}
              onChange={(e) => setSummaryInput(e.target.value)}
              placeholder={
                zh
                  ? "可选审批摘要说明（触发审批时同步展示到 HUD 与手机端）…"
                  : "Optional approval summary shown on HUD and paired Mobile…"
              }
            />
            <button
              type="submit"
              className="btn btn-primary"
              disabled={running || !selectedTool || !selectedTool.allowedNow}
            >
              {running
                ? "…"
                : selectedTool?.requiresApproval
                  ? zh
                    ? "提交审批并执行"
                    : "Request Approval & Run"
                  : zh
                    ? "立即执行"
                    : "Run Tool"}
            </button>
          </div>
        </form>
      </div>

      {pendingGatewayAsks.length > 0 && (
        <div className="security-surface">
          <div className="card-head">
            <strong style={{ fontSize: 12.5 }}>
              {zh ? "本会话待批工具调用（与 HUD / 手机 Mesh 同步）" : "Pending Tool Approvals (Synced to HUD & Mobile)"}
            </strong>
            <span className="md-pill warn tabular-nums">{pendingGatewayAsks.length}</span>
          </div>
          <div className="ask-list">
            {pendingGatewayAsks.map((ask) => (
              <div key={ask.askId} className={`ask-card risk-${ask.riskLevel}`}>
                <div className="session-top">
                  <span className="mono" style={{ fontWeight: 600 }}>{ask.toolName}</span>
                  <div style={{ display: "flex", gap: 6 }}>
                    <span className={riskBadgeClass(ask.riskLevel)}>{ask.riskLevel}</span>
                    <span className="md-pill mono tabular-nums">#{ask.fenceToken}</span>
                  </div>
                </div>
                <div style={{ fontSize: 12 }}>{ask.summary}</div>
                <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
                  <button
                    type="button"
                    className="md-btn sm ok"
                    onClick={async () => {
                      await onDecideAsk(ask.askId, ask.fenceToken, "allow-once");
                      await loadData();
                      await onInvocationFinished();
                    }}
                  >
                    {t(lang, "allowOnce")}
                  </button>
                  <button
                    type="button"
                    className="md-btn sm danger"
                    onClick={async () => {
                      await onDecideAsk(ask.askId, ask.fenceToken, "deny");
                      await loadData();
                      await onInvocationFinished();
                    }}
                  >
                    {t(lang, "deny")}
                  </button>
                </div>
              </div>
            ))}
          </div>
        </div>
      )}

      <div className="session-card">
        <div className="session-top">
          <strong style={{ fontSize: 12.5 }}>
            {zh ? `本会话工具执行记录 (${invocations.length})` : `Session Tool Invocations (${invocations.length})`}
          </strong>
        </div>
        {invocations.length === 0 ? (
          <div className="muted" style={{ fontSize: 11.5, marginTop: 6 }}>
            {zh ? "本会话暂无受控工具调用记录。" : "No gateway tool invocations in this session yet."}
          </div>
        ) : (
          <div className="session-list" style={{ marginTop: 8 }}>
            {invocations.map((inv) => (
              <div key={inv.id} className="session-card">
                <div className="session-top">
                  <span className="mono" style={{ fontWeight: 600, fontSize: 12 }}>
                    {inv.toolName}
                  </span>
                  <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                    <span className={riskBadgeClass(inv.riskLevel)}>{inv.riskLevel}</span>
                    <span className={statusPillClass(inv.status)}>{inv.status}</span>
                    {inv.fenceToken != null && (
                      <span className="md-pill mono tabular-nums">#{inv.fenceToken}</span>
                    )}
                    <span className="muted" style={{ fontSize: 10.5 }}>
                      {fmtRelativeTime(inv.updatedAt, lang)}
                    </span>
                  </div>
                </div>
                <pre className="ask-pre" style={{ maxHeight: 72, overflow: "auto" }}>
                  {inv.argsJson}
                </pre>
                {(inv.resultText || inv.errorText) && (
                  <pre className="ask-pre" style={{ maxHeight: 160, overflow: "auto" }}>
                    {inv.resultText || inv.errorText}
                  </pre>
                )}
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
};
