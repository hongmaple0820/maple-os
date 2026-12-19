import React, { useCallback, useEffect, useState } from "react";
import type {
  GatewayClientRecord,
  GatewayPermissionLevel,
  GatewaySkillsListPayload,
  GatewayStatusPayload,
  GatewayToolInvocationRecord,
  GatewayToolProfile,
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

const PROFILES: { value: GatewayToolProfile; zh: string; en: string }[] = [
  { value: "core", zh: "core（核心只读 + 工作流查询）", en: "core (Readonly + Workflows)" },
  { value: "coding", zh: "coding（代码读写 + 命令 + 证据）", en: "coding (Files + Cmd + Evidence)" },
  { value: "workflows", zh: "workflows（SCALE 治理与门禁）", en: "workflows (SCALE Governance)" },
  { value: "ops", zh: "ops（设备任务 + 运维 + 工作流）", en: "ops (Device Tasks + Ops)" },
  { value: "all", zh: "all（全部内置工具）", en: "all (All Built-in Tools)" },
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

function parseLines(raw: string): string[] {
  return raw
    .split(/\r?\n/)
    .map((s) => s.trim())
    .filter(Boolean);
}

function parseCommaList(raw: string): string[] {
  return raw
    .split(",")
    .map((s) => s.trim())
    .filter(Boolean);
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
  const [showClients, setShowClients] = useState(true);
  const [showAudit, setShowAudit] = useState(false);
  const [invocations, setInvocations] = useState<GatewayToolInvocationRecord[]>([]);
  const [loadingAudit, setLoadingAudit] = useState(false);
  const [rootsDraft, setRootsDraft] = useState("");
  const [rootsDirty, setRootsDirty] = useState(false);
  const [showSkills, setShowSkills] = useState(false);
  const [skillsPayload, setSkillsPayload] = useState<GatewaySkillsListPayload | null>(null);
  const [loadingSkills, setLoadingSkills] = useState(false);
  const [installingSkills, setInstallingSkills] = useState(false);
  const [targetDirsDraft, setTargetDirsDraft] = useState("");
  const [previewSkill, setPreviewSkill] = useState<MapleGatewaySkillDocument | null>(null);

  // MVP-3: External Scoped MCP Clients state
  const [scopedClients, setScopedClients] = useState<GatewayClientRecord[]>([]);
  const [loadingClients, setLoadingClients] = useState(false);
  const [showNewClient, setShowNewClient] = useState(false);
  const [newClientName, setNewClientName] = useState("");
  const [newClientProfile, setNewClientProfile] = useState<GatewayToolProfile>("coding");
  const [newClientMaxLevel, setNewClientMaxLevel] =
    useState<GatewayPermissionLevel>("workspace_write");
  const [newClientActiveLevel, setNewClientActiveLevel] =
    useState<GatewayPermissionLevel>("workspace_write");
  const [newClientWorkspaces, setNewClientWorkspaces] = useState("");
  const [newClientDisabledTools, setNewClientDisabledTools] = useState("");
  const [newClientTtlSecs, setNewClientTtlSecs] = useState<string>("");
  const [issuedToken, setIssuedToken] = useState<{
    clientName: string;
    clientId: string;
    bearerToken: string;
    action: "created" | "rotated";
  } | null>(null);
  const [editingClientId, setEditingClientId] = useState<string | null>(null);
  const [editWorkspaces, setEditWorkspaces] = useState("");
  const [editDisabledTools, setEditDisabledTools] = useState("");

  const policy = gatewayStatus?.policy;

  useEffect(() => {
    if (policy && !rootsDirty) {
      setRootsDraft(policy.workspaceRoots.join("\n"));
    }
  }, [policy, rootsDirty]);

  const loadClients = useCallback(async () => {
    if (!client) return;
    setLoadingClients(true);
    try {
      const res = await client.listGatewayClients();
      setScopedClients(res.clients);
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setLoadingClients(false);
    }
  }, [client, onNotice]);

  useEffect(() => {
    if (client) {
      void loadClients();
    }
  }, [client, loadClients, gatewayStatus?.at]);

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
      const dirs = parseLines(targetDirsDraft);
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
    const roots = parseLines(rootsDraft);
    await applyPolicyPatch({ workspaceRoots: roots });
    setRootsDirty(false);
    onNotice(
      zh
        ? `工作区边界已保存（${roots.length} 个目录）`
        : `Workspace boundaries saved (${roots.length} root(s))`
    );
  };

  const handleCreateClient = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!client || !newClientName.trim()) return;
    setSaving(true);
    try {
      const ttlNum = Number(newClientTtlSecs);
      const res = await client.createGatewayClient({
        name: newClientName.trim(),
        toolProfile: newClientProfile,
        maxLevel: newClientMaxLevel,
        activeLevel: newClientActiveLevel,
        allowedWorkspaces: parseLines(newClientWorkspaces),
        disabledTools: parseCommaList(newClientDisabledTools),
        ttlSecs: Number.isFinite(ttlNum) && ttlNum > 0 ? ttlNum : undefined,
      });
      if (res.client) {
        setIssuedToken({
          clientName: res.client.name,
          clientId: res.client.clientId,
          bearerToken: res.bearerToken,
          action: "created",
        });
      }
      setNewClientName("");
      setNewClientWorkspaces("");
      setNewClientDisabledTools("");
      setNewClientTtlSecs("");
      setShowNewClient(false);
      await loadClients();
      await onRefresh();
      onNotice(
        zh
          ? `已签发外部受控 MCP 客户端令牌：${res.client?.name ?? ""}`
          : `Issued scoped MCP client token: ${res.client?.name ?? ""}`
      );
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };

  const handlePatchClient = async (
    id: string,
    patch: Parameters<DeckClient["updateGatewayClient"]>[1],
    toastMsg?: string
  ) => {
    if (!client) return;
    setSaving(true);
    try {
      await client.updateGatewayClient(id, patch);
      await loadClients();
      await onRefresh();
      if (toastMsg) onNotice(toastMsg);
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };

  const handleRotateClient = async (c: GatewayClientRecord) => {
    if (!client) return;
    setSaving(true);
    try {
      const res = await client.rotateGatewayClientToken(c.clientId);
      setIssuedToken({
        clientName: res.client?.name ?? c.name,
        clientId: c.clientId,
        bearerToken: res.bearerToken,
        action: "rotated",
      });
      await loadClients();
      await onRefresh();
      onNotice(
        zh
          ? `已轮转 ${c.name} 的作用域令牌（旧令牌立即失效）`
          : `Rotated token for ${c.name} (previous token revoked)`
      );
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };

  const handleDeleteClient = async (c: GatewayClientRecord) => {
    if (!client) return;
    setSaving(true);
    try {
      await client.deleteGatewayClient(c.clientId);
      if (editingClientId === c.clientId) setEditingClientId(null);
      if (issuedToken?.clientId === c.clientId) setIssuedToken(null);
      await loadClients();
      await onRefresh();
      onNotice(zh ? `已删除客户端 ${c.name}` : `Deleted client ${c.name}`);
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };

  const nowMs = Date.now();
  const activeScopedCount = scopedClients.filter(
    (c) => !c.revoked && (c.expiresAt == null || nowMs <= c.expiresAt)
  ).length;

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
            className={`md-btn sm ${showClients ? "primary" : ""}`}
            onClick={() => setShowClients((v) => !v)}
          >
            {zh
              ? `外部客户端 (${activeScopedCount}/${scopedClients.length})`
              : `Scoped Clients (${activeScopedCount}/${scopedClients.length})`}
          </button>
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
            className={`md-btn sm ${showAudit ? "primary" : ""}`}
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
                ? `受控客户端 ${activeScopedCount}/${scopedClients.length}`
                : `Scoped Clients ${activeScopedCount}/${scopedClients.length}`}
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
                    ? "严格受 Max 天花板钳制，外部作用域客户端始终锁定不可篡改宿主权限"
                    : "Strictly clamped to Max Ceiling; external scoped clients are always locked"}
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
                  ? "宿主授权工作区边界目录（每行一个绝对路径；daemon.token 永久物理隔离）"
                  : "Host authorized workspace roots (one path per line; daemon.token is always physically protected)"}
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

          {/* MVP-3: External Scoped MCP Clients Governance Section */}
          {showClients && (
            <div
              data-testid="gw-clients-panel"
              style={{ display: "grid", gap: 10, borderTop: "1px solid var(--line)", paddingTop: 12 }}
            >
              <div className="session-top">
                <div>
                  <strong style={{ fontSize: 12.5 }}>
                    {zh
                      ? "外部 Agent 受控 MCP 客户端治理（Scoped Bearer Tokens）"
                      : "External Agent Scoped MCP Clients (Scoped Bearer Tokens)"}
                  </strong>
                  <div className="muted" style={{ fontSize: 11 }}>
                    {zh
                      ? "每个外部客户端仅允许访问 /mcp（禁止访问 /api/*），权限取 min(宿主策略, 客户端天花板)，SQLite 仅保存 SHA-256 哈希。"
                      : "Scoped tokens are restricted strictly to /mcp (403 on /api/*), clamped to min(host, client), and stored as SHA-256 hashes only."}
                  </div>
                </div>
                <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                  <button
                    type="button"
                    className="md-btn sm"
                    disabled={loadingClients || !client}
                    onClick={() => void loadClients()}
                  >
                    {loadingClients ? "…" : zh ? "刷新" : "Refresh"}
                  </button>
                  <button
                    type="button"
                    className="md-btn sm primary"
                    disabled={!client}
                    onClick={() => setShowNewClient((v) => !v)}
                  >
                    {showNewClient
                      ? zh
                        ? "取消签发"
                        : "Cancel"
                      : zh
                        ? "+ 签发外部客户端 Token"
                        : "+ Issue Scoped Token"}
                  </button>
                </div>
              </div>

              {issuedToken && (
                <div className="gw-token-banner" data-testid="gw-issued-token-banner">
                  <div className="session-top">
                    <strong style={{ fontSize: 12 }}>
                      {issuedToken.action === "rotated"
                        ? zh
                          ? `已为「${issuedToken.clientName}」轮转新令牌（仅展示一次，请立即复制）`
                          : `Rotated token for "${issuedToken.clientName}" (shown once)`
                        : zh
                          ? `已签发「${issuedToken.clientName}」作用域令牌（仅展示一次，请立即复制）`
                          : `Issued token for "${issuedToken.clientName}" (shown once)`}
                    </strong>
                    <div style={{ display: "flex", gap: 6 }}>
                      <button
                        type="button"
                        className="md-btn sm primary"
                        onClick={() => {
                          void navigator.clipboard?.writeText(issuedToken.bearerToken);
                          onNotice(zh ? "已复制 Bearer Token" : "Copied Bearer Token");
                        }}
                      >
                        {zh ? "复制 Token" : "Copy Token"}
                      </button>
                      <button
                        type="button"
                        className="md-btn sm"
                        onClick={() => setIssuedToken(null)}
                      >
                        {zh ? "已妥善保存，关闭" : "Dismiss"}
                      </button>
                    </div>
                  </div>
                  <div className="gw-token-code" data-testid="gw-issued-token-value">
                    {issuedToken.bearerToken}
                  </div>
                </div>
              )}

              {showNewClient && (
                <form
                  className="session-card"
                  data-testid="gw-new-client-form"
                  style={{ display: "grid", gap: 8 }}
                  onSubmit={handleCreateClient}
                >
                  <div className="form-grid">
                    <input
                      className="md-input"
                      aria-label={zh ? "外部客户端名称" : "Client Name"}
                      placeholder={zh ? "客户端名称（如 Cursor / Claude Desktop）" : "Client name (e.g. Cursor Agent)"}
                      value={newClientName}
                      onChange={(e) => setNewClientName(e.target.value)}
                    />
                    <select
                      className="md-select"
                      aria-label={zh ? "工具暴露画像" : "Tool Profile"}
                      value={newClientProfile}
                      onChange={(e) => setNewClientProfile(e.target.value as GatewayToolProfile)}
                    >
                      {PROFILES.map((pr) => (
                        <option key={pr.value} value={pr.value}>
                          {zh ? pr.zh : pr.en}
                        </option>
                      ))}
                    </select>
                    <select
                      className="md-select"
                      aria-label={zh ? "客户端权限上限" : "Client Max Level"}
                      value={newClientMaxLevel}
                      onChange={(e) => {
                        const nextMax = e.target.value as GatewayPermissionLevel;
                        setNewClientMaxLevel(nextMax);
                        if (LEVEL_RANK[newClientActiveLevel] > LEVEL_RANK[nextMax]) {
                          setNewClientActiveLevel(nextMax);
                        }
                      }}
                    >
                      {LEVELS.map((lv) => (
                        <option key={lv.value} value={lv.value}>
                          {zh ? `上限：${lv.zh}` : `Max: ${lv.en}`}
                        </option>
                      ))}
                    </select>
                    <select
                      className="md-select"
                      aria-label={zh ? "客户端初始权限" : "Client Active Level"}
                      value={newClientActiveLevel}
                      onChange={(e) =>
                        setNewClientActiveLevel(e.target.value as GatewayPermissionLevel)
                      }
                    >
                      {LEVELS.map((lv) => (
                        <option
                          key={lv.value}
                          value={lv.value}
                          disabled={LEVEL_RANK[lv.value] > LEVEL_RANK[newClientMaxLevel]}
                        >
                          {zh ? `生效：${lv.zh}` : `Active: ${lv.en}`}
                        </option>
                      ))}
                    </select>
                  </div>

                  <div className="form-grid">
                    <input
                      className="md-input mono"
                      aria-label={zh ? "禁用工具列表" : "Disabled Tools"}
                      placeholder={zh ? "额外禁用工具（逗号分隔，如 maple_write_file）" : "Disabled tools (comma-separated)"}
                      value={newClientDisabledTools}
                      onChange={(e) => setNewClientDisabledTools(e.target.value)}
                    />
                    <select
                      className="md-select"
                      aria-label={zh ? "令牌有效期" : "Token TTL"}
                      value={newClientTtlSecs}
                      onChange={(e) => setNewClientTtlSecs(e.target.value)}
                    >
                      <option value="">{zh ? "有效期：长期（手动吊销）" : "TTL: No expiry (manual revoke)"}</option>
                      <option value="86400">{zh ? "有效期：24 小时" : "TTL: 24 hours"}</option>
                      <option value="604800">{zh ? "有效期：7 天" : "TTL: 7 days"}</option>
                      <option value="2592000">{zh ? "有效期：30 天" : "TTL: 30 days"}</option>
                    </select>
                  </div>

                  <textarea
                    className="md-input mono"
                    rows={2}
                    aria-label={zh ? "客户端专属工作区边界" : "Allowed Workspaces"}
                    placeholder={
                      zh
                        ? "客户端专属工作区目录（每行一个绝对路径，留空继承宿主边界）"
                        : "Allowed workspaces (one absolute path per line; empty inherits host roots)"
                    }
                    value={newClientWorkspaces}
                    onChange={(e) => setNewClientWorkspaces(e.target.value)}
                  />

                  <div style={{ display: "flex", gap: 8, justifyContent: "flex-end" }}>
                    <button
                      type="submit"
                      className="md-btn sm primary"
                      disabled={saving || !newClientName.trim()}
                    >
                      {saving ? "…" : zh ? "确认签发令牌" : "Issue Token"}
                    </button>
                  </div>
                </form>
              )}

              {scopedClients.length === 0 ? (
                <div className="empty-box" style={{ fontSize: 12 }}>
                  {zh
                    ? "暂无外部受控 MCP 客户端。点击“+ 签发外部客户端 Token”即可为 Cursor / Claude / Codex 分配最小权限凭证。"
                    : "No external scoped MCP clients issued yet."}
                </div>
              ) : (
                <div className="session-list" data-testid="gw-clients-list">
                  {scopedClients.map((c) => {
                    const expired = c.expiresAt != null && nowMs > c.expiresAt;
                    const isEditing = editingClientId === c.clientId;
                    const maxRank =
                      LEVEL_RANK[(c.maxLevel as GatewayPermissionLevel) || "readonly"] ?? 0;
                    return (
                      <div
                        key={c.clientId}
                        className={`gw-client-card${c.revoked ? " is-revoked" : ""}`}
                        data-testid={`gw-client-${c.clientId}`}
                      >
                        <div className="session-top">
                          <div style={{ display: "flex", alignItems: "center", gap: 6, flexWrap: "wrap" }}>
                            <strong style={{ fontSize: 12.5 }}>{c.name}</strong>
                            <span className="md-pill mono">{c.tokenPrefix}…</span>
                            <span
                              className={`md-pill ${
                                c.revoked ? "bad" : expired ? "warn" : "ok"
                              }`}
                            >
                              {c.revoked
                                ? zh
                                  ? "已吊销"
                                  : "REVOKED"
                                : expired
                                  ? zh
                                    ? "已过期"
                                    : "EXPIRED"
                                  : zh
                                    ? "生效中"
                                    : "ACTIVE"}
                            </span>
                            <span className="md-pill mono">profile:{c.toolProfile}</span>
                            <span className="md-pill mono">
                              {c.activeLevel}/{c.maxLevel}
                            </span>
                          </div>
                          <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                            <button
                              type="button"
                              className="md-btn sm"
                              disabled={saving}
                              onClick={() => {
                                if (isEditing) {
                                  setEditingClientId(null);
                                } else {
                                  setEditingClientId(c.clientId);
                                  setEditWorkspaces(c.allowedWorkspaces.join("\n"));
                                  setEditDisabledTools(c.disabledTools.join(", "));
                                }
                              }}
                            >
                              {isEditing ? (zh ? "收起边界" : "Close") : zh ? "编辑边界" : "Boundaries"}
                            </button>
                            <button
                              type="button"
                              className="md-btn sm"
                              disabled={saving}
                              onClick={() => void handleRotateClient(c)}
                            >
                              {zh ? "轮转 Token" : "Rotate"}
                            </button>
                            <button
                              type="button"
                              className={`md-btn sm ${c.revoked ? "ok" : "danger"}`}
                              disabled={saving}
                              onClick={() =>
                                void handlePatchClient(
                                  c.clientId,
                                  { revoked: !c.revoked },
                                  c.revoked
                                    ? zh
                                      ? `已恢复客户端 ${c.name}`
                                      : `Restored ${c.name}`
                                    : zh
                                      ? `已吊销客户端 ${c.name}`
                                      : `Revoked ${c.name}`
                                )
                              }
                            >
                              {c.revoked ? (zh ? "恢复" : "Restore") : zh ? "吊销" : "Revoke"}
                            </button>
                            <button
                              type="button"
                              className="md-btn sm danger"
                              disabled={saving}
                              onClick={() => void handleDeleteClient(c)}
                            >
                              {zh ? "删除" : "Delete"}
                            </button>
                          </div>
                        </div>

                        <div className="form-grid">
                          <select
                            className="md-select"
                            disabled={saving}
                            value={c.toolProfile}
                            onChange={(e) =>
                              void handlePatchClient(c.clientId, {
                                toolProfile: e.target.value as GatewayToolProfile,
                              })
                            }
                          >
                            {PROFILES.map((pr) => (
                              <option key={pr.value} value={pr.value}>
                                {zh ? pr.zh : pr.en}
                              </option>
                            ))}
                          </select>
                          <select
                            className="md-select"
                            disabled={saving}
                            value={c.activeLevel}
                            onChange={(e) =>
                              void handlePatchClient(c.clientId, {
                                activeLevel: e.target.value as GatewayPermissionLevel,
                              })
                            }
                          >
                            {LEVELS.map((lv) => (
                              <option
                                key={lv.value}
                                value={lv.value}
                                disabled={LEVEL_RANK[lv.value] > maxRank}
                              >
                                {zh ? `生效：${lv.zh}` : `Active: ${lv.en}`}
                              </option>
                            ))}
                          </select>
                        </div>

                        <div className="session-meta mono" style={{ flexWrap: "wrap" }}>
                          <span>id:{c.clientId}</span>
                          <span>· reqs:{c.requestCount}</span>
                          {c.lastUsedAt != null && (
                            <span>· last:{fmtRelativeTime(c.lastUsedAt, lang)}</span>
                          )}
                          {c.allowedWorkspaces.length > 0 && (
                            <span>· ws:{c.allowedWorkspaces.join(" | ")}</span>
                          )}
                          {c.disabledTools.length > 0 && (
                            <span>· disabled:{c.disabledTools.join(",")}</span>
                          )}
                        </div>

                        {isEditing && (
                          <div style={{ display: "grid", gap: 6, paddingTop: 6, borderTop: "1px dashed var(--line)" }}>
                            <textarea
                              className="md-input mono"
                              rows={2}
                              value={editWorkspaces}
                              onChange={(e) => setEditWorkspaces(e.target.value)}
                              placeholder={zh ? "允许工作区路径（每行一个）" : "Allowed workspaces (one per line)"}
                            />
                            <div className="reply-row">
                              <input
                                className="md-input mono"
                                value={editDisabledTools}
                                onChange={(e) => setEditDisabledTools(e.target.value)}
                                placeholder={zh ? "禁用工具（逗号分隔）" : "Disabled tools (comma-separated)"}
                              />
                              <button
                                type="button"
                                className="md-btn sm primary"
                                disabled={saving}
                                onClick={async () => {
                                  await handlePatchClient(
                                    c.clientId,
                                    {
                                      allowedWorkspaces: parseLines(editWorkspaces),
                                      disabledTools: parseCommaList(editDisabledTools),
                                    },
                                    zh ? `已更新 ${c.name} 的边界配置` : `Updated boundaries for ${c.name}`
                                  );
                                  setEditingClientId(null);
                                }}
                              >
                                {zh ? "保存边界" : "Save"}
                              </button>
                            </div>
                          </div>
                        )}
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
          )}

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
