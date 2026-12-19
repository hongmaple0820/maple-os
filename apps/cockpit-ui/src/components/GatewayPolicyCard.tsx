import React, { useCallback, useEffect, useState } from "react";
import type {
  CreateGatewayClientPayload,
  GatewayClientRecord,
  GatewayPermissionLevel,
  GatewaySkillsListPayload,
  GatewayStatusPayload,
  GatewayToolInvocationRecord,
  GatewayToolProfile,
  MapleGatewaySkillDocument,
} from "../lib/apiTypes";
import type { DeckClient } from "../lib/client";
import { fmtRelativeTime } from "../lib/format";
import type { Lang } from "../lib/i18n";
import {
  GATEWAY_LEVELS,
  GATEWAY_LEVEL_RANK,
  GATEWAY_PROFILES,
  GatewayAuditDrawer,
  GatewaySkillsDrawer,
  IssueClientDrawer,
  parseCommaList,
  parseLines,
} from "./gateway/GatewayDrawers";

interface GatewayPolicyCardProps {
  client: DeckClient | null;
  lang: Lang;
  gatewayStatus: GatewayStatusPayload | null;
  onRefresh: () => Promise<void>;
  onNotice: (msg: string) => void;
}

type ActiveGatewayDrawer = null | "issue-client" | "skills" | "audit";

export const GatewayPolicyCard: React.FC<GatewayPolicyCardProps> = ({
  client,
  lang,
  gatewayStatus,
  onRefresh,
  onNotice,
}) => {
  const zh = lang === "zh";
  const [saving, setSaving] = useState(false);
  const [drawer, setDrawer] = useState<ActiveGatewayDrawer>(null);
  const [rootsDraft, setRootsDraft] = useState("");
  const [rootsDirty, setRootsDirty] = useState(false);

  // Scoped Clients
  const [scopedClients, setScopedClients] = useState<GatewayClientRecord[]>([]);
  const [loadingClients, setLoadingClients] = useState(false);
  const [issuedToken, setIssuedToken] = useState<{
    clientName: string;
    clientId: string;
    bearerToken: string;
    action: "created" | "rotated";
  } | null>(null);
  const [editingClientId, setEditingClientId] = useState<string | null>(null);
  const [editWorkspaces, setEditWorkspaces] = useState("");
  const [editDisabledTools, setEditDisabledTools] = useState("");

  // Skills & Audit (loaded on demand when drawer opens)
  const [skillsPayload, setSkillsPayload] = useState<GatewaySkillsListPayload | null>(null);
  const [loadingSkills, setLoadingSkills] = useState(false);
  const [installingSkills, setInstallingSkills] = useState(false);
  const [targetDirsDraft, setTargetDirsDraft] = useState("");
  const [previewSkill, setPreviewSkill] = useState<MapleGatewaySkillDocument | null>(null);
  const [invocations, setInvocations] = useState<GatewayToolInvocationRecord[]>([]);
  const [loadingAudit, setLoadingAudit] = useState(false);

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
    if (client) void loadClients();
  }, [client, loadClients, gatewayStatus?.at]);

  const loadSkills = useCallback(async () => {
    if (!client) return;
    setLoadingSkills(true);
    try {
      const res = await client.listGatewaySkills();
      setSkillsPayload(res);
      setTargetDirsDraft((prev) => (prev.trim() ? prev : res.defaultTargetDirs.join("\n")));
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setLoadingSkills(false);
    }
  }, [client, onNotice]);

  const loadAudit = useCallback(async () => {
    if (!client) return;
    setLoadingAudit(true);
    try {
      const res = await client.listGatewayInvocations(undefined, 20);
      setInvocations(res.invocations);
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setLoadingAudit(false);
    }
  }, [client, onNotice]);

  useEffect(() => {
    if (drawer === "skills") void loadSkills();
    if (drawer === "audit") void loadAudit();
  }, [drawer, loadSkills, loadAudit]);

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

  const handleIssueClient = async (payload: CreateGatewayClientPayload) => {
    if (!client) return;
    setSaving(true);
    try {
      const res = await client.createGatewayClient(payload);
      if (res.client) {
        setIssuedToken({
          clientName: res.client.name,
          clientId: res.client.clientId,
          bearerToken: res.bearerToken,
          action: "created",
        });
      }
      setDrawer(null);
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
        zh ? `已轮转 ${c.name} 的作用域令牌（旧令牌立即失效）` : `Rotated token for ${c.name}`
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

  const nowMs = Date.now();
  const activeScopedCount = scopedClients.filter(
    (c) => !c.revoked && (c.expiresAt == null || nowMs <= c.expiresAt)
  ).length;

  return (
    <div style={{ display: "grid", gap: 14 }}>
      {/* Clean Top Policy Bar */}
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
            {gatewayStatus && <span className="md-pill mono">POST {gatewayStatus.mcpEndpoint}</span>}
          </div>
          <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
            <button
              type="button"
              className="md-btn sm"
              onClick={() => setDrawer("skills")}
            >
              {zh
                ? `配套 Skills (${skillsPayload?.count ?? 6})`
                : `Companion Skills (${skillsPayload?.count ?? 6})`}
            </button>
            <button
              type="button"
              className="md-btn sm"
              onClick={() => setDrawer("audit")}
            >
              {zh ? "调用审计" : "Audit Log"}
            </button>
            {policy && (
              <button
                type="button"
                className={`md-btn sm ${policy.enabled ? "danger" : "primary"}`}
                disabled={saving}
                onClick={() => void applyPolicyPatch({ enabled: !policy.enabled })}
              >
                {policy.enabled ? (zh ? "停用网关" : "Disable") : zh ? "启用网关" : "Enable"}
              </button>
            )}
          </div>
        </div>

        {!gatewayStatus || !policy ? (
          <div className="empty-box">
            {zh ? "等待本地内核返回原生 MCP Gateway 状态…" : "Waiting for native MCP Gateway…"}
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
                  {GATEWAY_LEVELS.map((lv) => (
                    <option
                      key={lv.value}
                      value={lv.value}
                      disabled={GATEWAY_LEVEL_RANK[lv.value] > GATEWAY_LEVEL_RANK[policy.maxLevel]}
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
                  {GATEWAY_LEVELS.map((lv) => (
                    <option key={lv.value} value={lv.value}>
                      {zh ? lv.zh : lv.en}
                    </option>
                  ))}
                </select>
              </div>

              <div className="switch-row">
                <span>{zh ? "低危只读工具自动放行" : "Auto-approve Low-Risk Reads"}</span>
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
                <span>{zh ? "对话中切换权限 (受 Max 钳制)" : "In-Chat Level Switch"}</span>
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

            <div className="reply-row">
              <input
                className="md-input mono"
                style={{ flex: 1, fontSize: 11.5 }}
                value={rootsDraft.replace(/\r?\n/g, ", ")}
                onChange={(e) => {
                  setRootsDraft(
                    e.target.value
                      .split(",")
                      .map((s) => s.trim())
                      .join("\n")
                  );
                  setRootsDirty(true);
                }}
                placeholder={
                  zh
                    ? "宿主授权工作区根目录（逗号分隔，daemon.token 永久物理隔离）"
                    : "Host authorized workspace roots (comma-separated)"
                }
              />
              <button
                type="button"
                className="md-btn sm primary"
                disabled={saving || !rootsDirty}
                onClick={async () => {
                  const roots = parseLines(rootsDraft);
                  await applyPolicyPatch({ workspaceRoots: roots });
                  setRootsDirty(false);
                  onNotice(
                    zh
                      ? `工作区边界已保存（${roots.length} 个目录）`
                      : `Saved ${roots.length} workspace root(s)`
                  );
                }}
              >
                {zh ? "保存边界" : "Save Roots"}
              </button>
            </div>
          </div>
        )}
      </div>

      {/* Scoped External MCP Clients Panel */}
      <div className="card" data-testid="gw-clients-panel">
        <div className="card-head">
          <div>
            <h3 className="card-title">
              {zh ? "外部 Agent 受控 MCP 客户端" : "Scoped External MCP Clients"}
            </h3>
            <div className="muted" style={{ fontSize: 11 }}>
              {zh
                ? "严格限定仅访问 /mcp（访问 /api/* 返回 403），权限取 min(宿主策略, 客户端天花板)。"
                : "MCP-only bearer tokens clamped to min(host, client) with per-client workspace containment."}
            </div>
          </div>
          <div style={{ display: "flex", gap: 6 }}>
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
              onClick={() => setDrawer("issue-client")}
            >
              {zh ? "+ 签发外部客户端 Token" : "+ Issue Scoped Token"}
            </button>
          </div>
        </div>

        {issuedToken && (
          <div className="gw-token-banner" data-testid="gw-issued-token-banner">
            <div className="session-top">
              <strong style={{ fontSize: 12 }}>
                {issuedToken.action === "rotated"
                  ? zh
                    ? `已为「${issuedToken.clientName}」轮转新令牌（仅展示一次）`
                    : `Rotated token for "${issuedToken.clientName}" (shown once)`
                  : zh
                    ? `已签发「${issuedToken.clientName}」作用域令牌（仅展示一次）`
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
                <button type="button" className="md-btn sm" onClick={() => setIssuedToken(null)}>
                  {zh ? "关闭" : "Dismiss"}
                </button>
              </div>
            </div>
            <div className="gw-token-code" data-testid="gw-issued-token-value">
              {issuedToken.bearerToken}
            </div>
          </div>
        )}

        {scopedClients.length === 0 ? (
          <div className="empty-box" style={{ fontSize: 12 }}>
            {zh
              ? "暂无外部受控 MCP 客户端。点击右上角“+ 签发外部客户端 Token”为 Cursor / Claude / Codex 分配最小权限凭证。"
              : "No scoped external MCP clients issued yet."}
          </div>
        ) : (
          <div className="session-list" data-testid="gw-clients-list">
            {scopedClients.map((c) => {
              const expired = c.expiresAt != null && nowMs > c.expiresAt;
              const isEditing = editingClientId === c.clientId;
              const maxRank =
                GATEWAY_LEVEL_RANK[(c.maxLevel as GatewayPermissionLevel) || "readonly"] ?? 0;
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
                      <span className={`md-pill ${c.revoked ? "bad" : expired ? "warn" : "ok"}`}>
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
                      {GATEWAY_PROFILES.map((pr) => (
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
                      {GATEWAY_LEVELS.map((lv) => (
                        <option
                          key={lv.value}
                          value={lv.value}
                          disabled={GATEWAY_LEVEL_RANK[lv.value] > maxRank}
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
                    <div
                      style={{
                        display: "grid",
                        gap: 6,
                        paddingTop: 6,
                        borderTop: "1px dashed var(--line)",
                      }}
                    >
                      <textarea
                        className="md-input mono"
                        rows={2}
                        value={editWorkspaces}
                        onChange={(e) => setEditWorkspaces(e.target.value)}
                        placeholder={zh ? "允许工作区路径（每行一个）" : "Allowed workspaces"}
                      />
                      <div className="reply-row">
                        <input
                          className="md-input mono"
                          value={editDisabledTools}
                          onChange={(e) => setEditDisabledTools(e.target.value)}
                          placeholder={zh ? "禁用工具（逗号分隔）" : "Disabled tools"}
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

      {/* Right Slide-Over Drawers for Issuance, Skills, and Audit */}
      <IssueClientDrawer
        open={drawer === "issue-client"}
        onClose={() => setDrawer(null)}
        lang={lang}
        saving={saving}
        onIssue={handleIssueClient}
      />

      <GatewaySkillsDrawer
        open={drawer === "skills"}
        onClose={() => setDrawer(null)}
        lang={lang}
        skillsPayload={skillsPayload}
        loading={loadingSkills}
        installing={installingSkills}
        targetDirsDraft={targetDirsDraft}
        onChangeTargetDirs={setTargetDirsDraft}
        previewSkill={previewSkill}
        onRefresh={() => void loadSkills()}
        onPreview={(id) => void handlePreviewSkill(id)}
        onClosePreview={() => setPreviewSkill(null)}
        onInstall={(ids) => void handleInstallSkills(ids)}
        onNotice={onNotice}
      />

      <GatewayAuditDrawer
        open={drawer === "audit"}
        onClose={() => setDrawer(null)}
        lang={lang}
        invocations={invocations}
        loading={loadingAudit}
        onRefresh={() => void loadAudit()}
      />
    </div>
  );
};
