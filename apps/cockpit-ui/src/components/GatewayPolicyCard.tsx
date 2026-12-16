import React, { useCallback, useEffect, useState } from "react";
import type {
  GatewayPermissionLevel,
  GatewaySkillsListPayload,
  GatewayStatusPayload,
  GatewayToolInvocationRecord,
  MapleGatewaySkillDocument,
} from "../lib/apiTypes";
import type { DeckClient } from "../lib/client";
import { fmtRelativeTime, riskBadgeClass } from "../lib/format";
import type { Lang } from "../lib/i18n";

interface GatewayPolicyCardProps {
  client: DeckClient | null;
  lang: Lang;
  gatewayStatus: GatewayStatusPayload | null;
  onRefresh: () => Promise<void>;
  onNotice: (msg: string) => void;
}

const LEVELS: { value: GatewayPermissionLevel; zh: string; en: string }[] = [
  { value: "readonly", zh: "只读 (readonly)", en: "Readonly" },
  { value: "workspace_write", zh: "工作区写入 (workspace_write)", en: "Workspace Write" },
  { value: "execute", zh: "命令执行 (execute)", en: "Execute" },
  { value: "full", zh: "完全权限 (full)", en: "Full" },
];

const LEVEL_RANK: Record<GatewayPermissionLevel, number> = {
  readonly: 0,
  workspace_write: 1,
  execute: 2,
  full: 3,
};

function invocationStatusPill(status: string): string {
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

export const GatewayPolicyCard: React.FC<GatewayPolicyCardProps> = ({
  client,
  lang,
  gatewayStatus,
  onRefresh,
  onNotice,
}) => {
  const zh = lang === "zh";
  const [saving, setSaving] = useState(false);
  const [showAudit, setShowAudit] = useState(false);
  const [invocations, setInvocations] = useState<GatewayToolInvocationRecord[]>([]);
  const [loadingAudit, setLoadingAudit] = useState(false);
  const [rootsDraft, setRootsDraft] = useState("");
  const [rootsDirty, setRootsDirty] = useState(false);
  const [showSkills, setShowSkills] = useState(true);
  const [skillsPayload, setSkillsPayload] = useState<GatewaySkillsListPayload | null>(null);
  const [loadingSkills, setLoadingSkills] = useState(false);
  const [installingSkills, setInstallingSkills] = useState(false);
  const [targetDirsDraft, setTargetDirsDraft] = useState("");
  const [previewSkill, setPreviewSkill] = useState<MapleGatewaySkillDocument | null>(null);

  const policy = gatewayStatus?.policy;

  useEffect(() => {
    if (policy && !rootsDirty) {
      setRootsDraft(policy.workspaceRoots.join("\n"));
    }
  }, [policy, rootsDirty]);

  const loadSkills = useCallback(async () => {
    if (!client) return;
    setLoadingSkills(true);
    try {
      const res = await client.listGatewaySkills();
      setSkillsPayload(res);
      setTargetDirsDraft((prev) =>
        prev.trim() ? prev : res.defaultTargetDirs.join("\n")
      );
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setLoadingSkills(false);
    }
  }, [client, onNotice]);

  useEffect(() => {
    if (showSkills && client) {
      void loadSkills();
    }
  }, [showSkills, client, loadSkills]);

  const handlePreviewSkill = async (skillId: string) => {
    if (!client) return;
    if (previewSkill?.id === skillId) {
      setPreviewSkill(null);
      return;
    }
    try {
      const res = await client.getGatewaySkill(skillId);
      setPreviewSkill(res.skill);
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    }
  };

  const handleInstallSkills = async (skillIds?: string[]) => {
    if (!client) return;
    setInstallingSkills(true);
    try {
      const dirs = targetDirsDraft
        .split(/\r?\n/)
        .map((line) => line.trim())
        .filter(Boolean);
      const res = await client.installGatewaySkills({
        targetDirs: dirs.length > 0 ? dirs : undefined,
        skillIds,
      });
      onNotice(
        zh
          ? `已原子安装 ${res.count} 份 MapleOS Skill 到目标客户端目录`
          : `Atomically installed ${res.count} MapleOS SKILL.md file(s)`
      );
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setInstallingSkills(false);
    }
  };

  const loadAudit = useCallback(async () => {
    if (!client) return;
    setLoadingAudit(true);
    try {
      const res = await client.listGatewayInvocations(undefined, 12);
      setInvocations(res.invocations);
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setLoadingAudit(false);
    }
  }, [client, onNotice]);

  useEffect(() => {
    if (showAudit) {
      void loadAudit();
    }
  }, [showAudit, loadAudit, gatewayStatus?.at]);

  const applyPolicyPatch = async (patch: Parameters<DeckClient["saveGatewayPolicy"]>[0]) => {
    if (!client) return;
    setSaving(true);
    try {
      await client.saveGatewayPolicy(patch);
      await onRefresh();
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };

  const handleSaveRoots = async () => {
    const roots = rootsDraft
      .split(/\r?\n/)
      .map((line) => line.trim())
      .filter(Boolean);
    await applyPolicyPatch({ workspaceRoots: roots });
    setRootsDirty(false);
    onNotice(
      zh
        ? `工作区边界已保存（${roots.length} 个目录）`
        : `Workspace boundaries saved (${roots.length} root(s))`
    );
  };

  return (
    <div className="card">
      <div className="card-head">
        <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
          <h2 className="card-title">
            {zh ? "原生 MCP Gateway 与权限治理" : "Native MCP Gateway & Permissions"}
          </h2>
          <span className={`md-pill ${gatewayStatus?.enabled ? "ok" : "warn"}`}>
            {gatewayStatus
              ? gatewayStatus.enabled
                ? zh
                  ? "内置就绪"
                  : "Built-in Ready"
                : zh
                  ? "已停用"
                  : "Disabled"
              : "—"}
          </span>
          {gatewayStatus && (
            <span className="md-pill mono">POST {gatewayStatus.mcpEndpoint}</span>
          )}
        </div>
        <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
          <button
            type="button"
            className={`md-btn sm ${showSkills ? "primary" : ""}`}
            onClick={() => setShowSkills((v) => !v)}
          >
            {zh
              ? `配套 Skills (${skillsPayload?.count ?? 6})`
              : `Companion Skills (${skillsPayload?.count ?? 6})`}
          </button>
          <button
            type="button"
            className="md-btn sm"
            onClick={() => setShowAudit((v) => !v)}
          >
            {showAudit
              ? zh
                ? "收起审计"
                : "Hide Audit"
              : zh
                ? "调用审计"
                : "Audit Log"}
          </button>
          {policy && (
            <button
              type="button"
              className={`md-btn sm ${policy.enabled ? "danger" : "primary"}`}
              disabled={saving}
              onClick={() => void applyPolicyPatch({ enabled: !policy.enabled })}
            >
              {policy.enabled
                ? zh
                  ? "停用网关"
                  : "Disable"
                : zh
                  ? "启用网关"
                  : "Enable"}
            </button>
          )}
        </div>
      </div>

      {!gatewayStatus || !policy ? (
        <div className="empty-box">
          {zh
            ? "等待本地内核返回原生 MCP Gateway 状态…"
            : "Waiting for local daemon native MCP Gateway status…"}
        </div>
      ) : (
        <div style={{ display: "grid", gap: 12 }}>
          <div className="session-meta tabular-nums" style={{ flexWrap: "wrap" }}>
            <span className="md-pill mono">MCP {gatewayStatus.protocolVersion}</span>
            <span className="md-pill">
              {zh
                ? `可见工具 ${gatewayStatus.exposedToolCount}/${gatewayStatus.totalBuiltinTools}`
                : `Tools ${gatewayStatus.exposedToolCount}/${gatewayStatus.totalBuiltinTools}`}
            </span>
            <span className="md-pill">
              {zh
                ? `外部 MCP 会话 ${gatewayStatus.activeMcpSessions}`
                : `MCP Sessions ${gatewayStatus.activeMcpSessions}`}
            </span>
            <span className="md-pill">
              {zh
                ? `互联设备 ${gatewayStatus.pairedPeersCount}`
                : `Mesh Peers ${gatewayStatus.pairedPeersCount}`}
            </span>
            <span className={`md-pill ${gatewayStatus.pendingApprovalsCount > 0 ? "warn" : "ok"}`}>
              {zh
                ? `待审批 ${gatewayStatus.pendingApprovalsCount}`
                : `Pending Asks ${gatewayStatus.pendingApprovalsCount}`}
            </span>
          </div>

          <div className="settings-grid">
            <div className="field-row">
              <span>{zh ? "当前生效权限 (Active)" : "Active Level"}</span>
              <select
                className="md-select"
                disabled={saving}
                value={policy.activeLevel}
                onChange={(e) =>
                  void applyPolicyPatch({
                    activeLevel: e.target.value as GatewayPermissionLevel,
                  })
                }
              >
                {LEVELS.map((lv) => (
                  <option
                    key={lv.value}
                    value={lv.value}
                    disabled={LEVEL_RANK[lv.value] > LEVEL_RANK[policy.maxLevel]}
                  >
                    {zh ? lv.zh : lv.en}
                  </option>
                ))}
              </select>
            </div>

            <div className="field-row">
              <span>{zh ? "权限上限天花板 (Max)" : "Max Ceiling"}</span>
              <select
                className="md-select"
                disabled={saving}
                value={policy.maxLevel}
                onChange={(e) =>
                  void applyPolicyPatch({
                    maxLevel: e.target.value as GatewayPermissionLevel,
                  })
                }
              >
                {LEVELS.map((lv) => (
                  <option key={lv.value} value={lv.value}>
                    {zh ? lv.zh : lv.en}
                  </option>
                ))}
              </select>
            </div>

            <div className="switch-row">
              <div>
                <div style={{ fontWeight: 600, fontSize: 12.5 }}>
                  {zh ? "低危只读工具自动放行" : "Auto-approve Low-Risk Read Tools"}
                </div>
                <div className="muted" style={{ fontSize: 11 }}>
                  {zh
                    ? "写入、执行命令及敏感路径始终强制触发审批栅栏"
                    : "Writes, shell execution & sensitive paths always require approval"}
                </div>
              </div>
              <button
                type="button"
                className={`md-btn sm ${policy.autoApproveLowRisk ? "primary" : ""}`}
                disabled={saving}
                onClick={() =>
                  void applyPolicyPatch({ autoApproveLowRisk: !policy.autoApproveLowRisk })
                }
              >
                {policy.autoApproveLowRisk ? (zh ? "已开启" : "On") : zh ? "全审批" : "Ask All"}
              </button>
            </div>

            <div className="switch-row">
              <div>
                <div style={{ fontWeight: 600, fontSize: 12.5 }}>
                  {zh ? "允许对话中降级/切换权限" : "Allow In-Chat Permission Switch"}
                </div>
                <div className="muted" style={{ fontSize: 11 }}>
                  {zh
                    ? "严格受 Max 天花板钳制，提权操作需高危审批"
                    : "Strictly clamped to Max Ceiling; escalation requires high-risk approval"}
                </div>
              </div>
              <button
                type="button"
                className={`md-btn sm ${policy.allowInChatSwitch ? "primary" : ""}`}
                disabled={saving}
                onClick={() =>
                  void applyPolicyPatch({ allowInChatSwitch: !policy.allowInChatSwitch })
                }
              >
                {policy.allowInChatSwitch ? (zh ? "允许" : "Allowed") : zh ? "锁定" : "Locked"}
              </button>
            </div>
          </div>

          <div style={{ display: "grid", gap: 6 }}>
            <div className="session-top">
              <span className="muted" style={{ fontSize: 11.5 }}>
                {zh
                  ? "授权工作区边界目录（每行一个绝对路径；留空时仅放行默认工作目录，daemon.token 永久物理隔离）"
                  : "Authorized workspace roots (one path per line; daemon.token is always physically protected)"}
              </span>
              <button
                type="button"
                className="md-btn sm primary"
                disabled={saving || !rootsDirty}
                onClick={() => void handleSaveRoots()}
              >
                {zh ? "保存边界" : "Save Roots"}
              </button>
            </div>
            <textarea
              className="md-input mono"
              rows={2}
              style={{ fontSize: 11.5, resize: "vertical" }}
              value={rootsDraft}
              onChange={(e) => {
                setRootsDraft(e.target.value);
                setRootsDirty(true);
              }}
              placeholder="E:\project\maple\maple-os"
            />
          </div>

          {showSkills && (
            <div style={{ display: "grid", gap: 10, borderTop: "1px solid var(--line)", paddingTop: 12 }}>
              <div className="session-top">
                <div>
                  <strong style={{ fontSize: 12.5 }}>
                    {zh
                      ? "外部 Agent 配套 6 份标准 Skills（MCP 能力 × Skills 工作法解耦）"
                      : "6 Built-In Companion Skills for External Agents (MCP + Skills)"}
                  </strong>
                  <div className="muted" style={{ fontSize: 11 }}>
                    {zh
                      ? "MCP 暴露受控工具接口，Skills 教会 Claude Code / Codex / Gemini / OpenClaw 如何按审批与安全协议正确使用 MapleOS。"
                      : "MCP exposes governed tools; Skills teach external agents how to invoke, await approvals, and audit safely."}
                  </div>
                </div>
                <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                  <button
                    type="button"
                    className="md-btn sm"
                    disabled={loadingSkills || !client}
                    onClick={() => void loadSkills()}
                  >
                    {loadingSkills ? "…" : zh ? "刷新" : "Refresh"}
                  </button>
                  <button
                    type="button"
                    className="md-btn sm primary"
                    disabled={installingSkills || !client}
                    onClick={() => void handleInstallSkills()}
                  >
                    {installingSkills
                      ? "…"
                      : zh
                        ? "一键安装全部 6 份 Skills"
                        : "Install All 6 Skills"}
                  </button>
                </div>
              </div>

              <div style={{ display: "grid", gap: 4 }}>
                <span className="muted" style={{ fontSize: 11 }}>
                  {zh
                    ? "安装目标目录（每行一个，默认写入 ~/.agents/skills 与 ~/.claude/skills，采用临时文件原子替换）："
                    : "Target skill roots (one path per line; atomic install):"}
                </span>
                <textarea
                  className="md-input mono"
                  rows={2}
                  style={{ fontSize: 11, resize: "vertical" }}
                  value={targetDirsDraft}
                  onChange={(e) => setTargetDirsDraft(e.target.value)}
                />
              </div>

              <div className="quota-grid">
                {(skillsPayload?.skills ?? []).map((sk) => {
                  const viewing = previewSkill?.id === sk.id;
                  return (
                    <div key={sk.id} className="session-card">
                      <div className="session-top">
                        <div style={{ display: "flex", alignItems: "center", gap: 6, flexWrap: "wrap" }}>
                          <strong style={{ fontSize: 12 }}>
                            {zh ? sk.nameZh : sk.name}
                          </strong>
                          <span className="md-pill mono">{sk.minPermissionLevel}</span>
                        </div>
                        <div style={{ display: "flex", gap: 4 }}>
                          <button
                            type="button"
                            className={`md-btn sm ${viewing ? "primary" : ""}`}
                            onClick={() => void handlePreviewSkill(sk.id)}
                          >
                            {viewing
                              ? zh
                                ? "收起"
                                : "Hide"
                              : zh
                                ? "查看 SKILL.md"
                                : "View"}
                          </button>
                          <button
                            type="button"
                            className="md-btn sm"
                            disabled={installingSkills || !client}
                            onClick={() => void handleInstallSkills([sk.id])}
                          >
                            {zh ? "安装" : "Install"}
                          </button>
                        </div>
                      </div>
                      <div className="muted" style={{ fontSize: 11 }}>
                        {zh ? sk.summaryZh : sk.summary}
                      </div>
                      <div style={{ display: "flex", gap: 4, flexWrap: "wrap", marginTop: 4 }}>
                        {sk.mcpTools.map((toolName) => (
                          <span key={toolName} className="md-pill mono" style={{ fontSize: 10 }}>
                            {toolName}
                          </span>
                        ))}
                      </div>
                    </div>
                  );
                })}
              </div>

              {previewSkill && (
                <div className="session-card" style={{ display: "grid", gap: 6 }}>
                  <div className="session-top">
                    <strong className="mono" style={{ fontSize: 11.5 }}>
                      {previewSkill.id}/SKILL.md (v{previewSkill.version})
                    </strong>
                    <div style={{ display: "flex", gap: 6 }}>
                      <button
                        type="button"
                        className="md-btn sm"
                        onClick={() => {
                          void navigator.clipboard?.writeText(previewSkill.markdown);
                          onNotice(
                            zh
                              ? `已复制 ${previewSkill.id}/SKILL.md`
                              : `Copied ${previewSkill.id}/SKILL.md`
                          );
                        }}
                      >
                        {zh ? "复制 Markdown" : "Copy"}
                      </button>
                      <button
                        type="button"
                        className="md-btn sm"
                        onClick={() => setPreviewSkill(null)}
                      >
                        {zh ? "关闭" : "Close"}
                      </button>
                    </div>
                  </div>
                  <pre className="ask-pre" style={{ maxHeight: 240, overflow: "auto", whiteSpace: "pre-wrap" }}>
                    {previewSkill.markdown}
                  </pre>
                </div>
              )}
            </div>
          )}

          {showAudit && (
            <div style={{ display: "grid", gap: 8, borderTop: "1px solid var(--line)", paddingTop: 10 }}>
              <div className="session-top">
                <strong style={{ fontSize: 12 }}>
                  {zh ? "最近 Gateway 调用审计" : "Recent Gateway Invocations"}
                </strong>
                <button
                  type="button"
                  className="md-btn sm"
                  disabled={loadingAudit}
                  onClick={() => void loadAudit()}
                >
                  {loadingAudit ? "…" : zh ? "刷新" : "Refresh"}
                </button>
              </div>
              {invocations.length === 0 ? (
                <div className="muted" style={{ fontSize: 11.5 }}>
                  {zh ? "暂无工具调用记录" : "No gateway tool invocations recorded yet"}
                </div>
              ) : (
                <div className="session-list">
                  {invocations.map((inv) => (
                    <div key={inv.id} className="session-card">
                      <div className="session-top">
                        <span className="mono" style={{ fontSize: 12, fontWeight: 600 }}>
                          {inv.toolName}
                        </span>
                        <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                          <span className={riskBadgeClass(inv.riskLevel)}>{inv.riskLevel}</span>
                          <span className={invocationStatusPill(inv.status)}>{inv.status}</span>
                          {inv.fenceToken != null && (
                            <span className="md-pill mono tabular-nums">#{inv.fenceToken}</span>
                          )}
                        </div>
                      </div>
                      <div className="session-meta">
                        <span className="mono">{inv.clientId || "cockpit"}</span>
                        {inv.sessionId && <span className="mono">sess:{inv.sessionId}</span>}
                        <span>{fmtRelativeTime(inv.updatedAt, lang)}</span>
                      </div>
                      {(inv.resultText || inv.errorText) && (
                        <pre className="ask-pre" style={{ maxHeight: 110, overflow: "auto" }}>
                          {(inv.resultText || inv.errorText || "").slice(0, 600)}
                        </pre>
                      )}
                    </div>
                  ))}
                </div>
              )}
            </div>
          )}
        </div>
      )}
    </div>
  );
};
