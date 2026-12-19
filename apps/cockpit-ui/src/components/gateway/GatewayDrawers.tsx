import React, { useState } from "react";
import type {
  CreateGatewayClientPayload,
  GatewayPermissionLevel,
  GatewaySkillsListPayload,
  GatewayToolInvocationRecord,
  GatewayToolProfile,
  MapleGatewaySkillDocument,
} from "../../lib/apiTypes";
import { fmtRelativeTime, riskBadgeClass } from "../../lib/format";
import type { Lang } from "../../lib/i18n";
import { SlideDrawer } from "../SlideDrawer";

export const GATEWAY_LEVELS: { value: GatewayPermissionLevel; zh: string; en: string }[] = [
  { value: "readonly", zh: "只读 (readonly)", en: "Readonly" },
  { value: "workspace_write", zh: "工作区写入 (workspace_write)", en: "Workspace Write" },
  { value: "execute", zh: "命令执行 (execute)", en: "Execute" },
  { value: "full", zh: "完全权限 (full)", en: "Full" },
];

export const GATEWAY_PROFILES: { value: GatewayToolProfile; zh: string; en: string }[] = [
  { value: "core", zh: "core（核心只读 + 工作流查询）", en: "core (Readonly + Workflows)" },
  { value: "coding", zh: "coding（代码读写 + 命令 + 证据）", en: "coding (Files + Cmd + Evidence)" },
  { value: "workflows", zh: "workflows（SCALE 治理与门禁）", en: "workflows (SCALE Governance)" },
  { value: "ops", zh: "ops（设备任务 + 运维 + 工作流）", en: "ops (Device Tasks + Ops)" },
  { value: "all", zh: "all（全部内置工具）", en: "all (All Built-in Tools)" },
];

export const GATEWAY_LEVEL_RANK: Record<GatewayPermissionLevel, number> = {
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

export function parseLines(raw: string): string[] {
  return raw
    .split(/\r?\n/)
    .map((s) => s.trim())
    .filter(Boolean);
}

export function parseCommaList(raw: string): string[] {
  return raw
    .split(",")
    .map((s) => s.trim())
    .filter(Boolean);
}

interface IssueClientDrawerProps {
  open: boolean;
  onClose: () => void;
  lang: Lang;
  saving: boolean;
  onIssue: (payload: CreateGatewayClientPayload) => Promise<void>;
}

export const IssueClientDrawer: React.FC<IssueClientDrawerProps> = ({
  open,
  onClose,
  lang,
  saving,
  onIssue,
}) => {
  const zh = lang === "zh";
  const [name, setName] = useState("");
  const [profile, setProfile] = useState<GatewayToolProfile>("coding");
  const [maxLevel, setMaxLevel] = useState<GatewayPermissionLevel>("workspace_write");
  const [activeLevel, setActiveLevel] = useState<GatewayPermissionLevel>("workspace_write");
  const [workspaces, setWorkspaces] = useState("");
  const [disabledTools, setDisabledTools] = useState("");
  const [ttlSecs, setTtlSecs] = useState("");

  return (
    <SlideDrawer
      open={open}
      onClose={onClose}
      title={zh ? "签发外部受控 MCP 客户端 Token" : "Issue Scoped MCP Client Token"}
      subtitle={zh ? "仅限访问 /mcp，SQLite 仅存 SHA-256 哈希" : "MCP-only · SHA-256 hashed"}
      testId="drawer-issue-client"
    >
      <form
        data-testid="gw-new-client-form"
        style={{ display: "grid", gap: 10 }}
        onSubmit={async (e) => {
          e.preventDefault();
          if (!name.trim()) return;
          const ttlNum = Number(ttlSecs);
          await onIssue({
            name: name.trim(),
            toolProfile: profile,
            maxLevel,
            activeLevel,
            allowedWorkspaces: parseLines(workspaces),
            disabledTools: parseCommaList(disabledTools),
            ttlSecs: Number.isFinite(ttlNum) && ttlNum > 0 ? ttlNum : undefined,
          });
          setName("");
          setWorkspaces("");
          setDisabledTools("");
          setTtlSecs("");
        }}
      >
        <input
          className="md-input"
          aria-label={zh ? "外部客户端名称" : "Client Name"}
          placeholder={zh ? "客户端名称（如 Cursor / Claude Desktop）" : "Client name"}
          value={name}
          onChange={(e) => setName(e.target.value)}
        />
        <select
          className="md-select"
          aria-label={zh ? "工具暴露画像" : "Tool Profile"}
          value={profile}
          onChange={(e) => setProfile(e.target.value as GatewayToolProfile)}
        >
          {GATEWAY_PROFILES.map((pr) => (
            <option key={pr.value} value={pr.value}>
              {zh ? pr.zh : pr.en}
            </option>
          ))}
        </select>
        <div className="form-grid">
          <select
            className="md-select"
            aria-label={zh ? "客户端权限上限" : "Client Max Level"}
            value={maxLevel}
            onChange={(e) => {
              const nextMax = e.target.value as GatewayPermissionLevel;
              setMaxLevel(nextMax);
              if (GATEWAY_LEVEL_RANK[activeLevel] > GATEWAY_LEVEL_RANK[nextMax]) {
                setActiveLevel(nextMax);
              }
            }}
          >
            {GATEWAY_LEVELS.map((lv) => (
              <option key={lv.value} value={lv.value}>
                {zh ? `上限：${lv.zh}` : `Max: ${lv.en}`}
              </option>
            ))}
          </select>
          <select
            className="md-select"
            aria-label={zh ? "客户端初始权限" : "Client Active Level"}
            value={activeLevel}
            onChange={(e) => setActiveLevel(e.target.value as GatewayPermissionLevel)}
          >
            {GATEWAY_LEVELS.map((lv) => (
              <option
                key={lv.value}
                value={lv.value}
                disabled={GATEWAY_LEVEL_RANK[lv.value] > GATEWAY_LEVEL_RANK[maxLevel]}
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
            placeholder={zh ? "额外禁用工具（逗号分隔，如 maple_write_file）" : "Disabled tools"}
            value={disabledTools}
            onChange={(e) => setDisabledTools(e.target.value)}
          />
          <select
            className="md-select"
            aria-label={zh ? "令牌有效期" : "Token TTL"}
            value={ttlSecs}
            onChange={(e) => setTtlSecs(e.target.value)}
          >
            <option value="">{zh ? "有效期：长期（手动吊销）" : "TTL: Manual revoke"}</option>
            <option value="86400">{zh ? "有效期：24 小时" : "TTL: 24 hours"}</option>
            <option value="604800">{zh ? "有效期：7 天" : "TTL: 7 days"}</option>
            <option value="2592000">{zh ? "有效期：30 天" : "TTL: 30 days"}</option>
          </select>
        </div>
        <textarea
          className="md-input mono"
          rows={3}
          aria-label={zh ? "客户端专属工作区边界" : "Allowed Workspaces"}
          placeholder={
            zh
              ? "客户端专属工作区目录（每行一个绝对路径，留空继承宿主边界）"
              : "Allowed workspaces (one absolute path per line)"
          }
          value={workspaces}
          onChange={(e) => setWorkspaces(e.target.value)}
        />
        <button type="submit" className="md-btn primary" disabled={saving || !name.trim()}>
          {saving ? "…" : zh ? "确认签发令牌" : "Issue Token"}
        </button>
      </form>
    </SlideDrawer>
  );
};

interface GatewaySkillsDrawerProps {
  open: boolean;
  onClose: () => void;
  lang: Lang;
  skillsPayload: GatewaySkillsListPayload | null;
  loading: boolean;
  installing: boolean;
  targetDirsDraft: string;
  onChangeTargetDirs: (val: string) => void;
  previewSkill: MapleGatewaySkillDocument | null;
  onRefresh: () => void;
  onPreview: (skillId: string) => void;
  onClosePreview: () => void;
  onInstall: (skillIds?: string[]) => void;
  onNotice: (msg: string) => void;
}

export const GatewaySkillsDrawer: React.FC<GatewaySkillsDrawerProps> = ({
  open,
  onClose,
  lang,
  skillsPayload,
  loading,
  installing,
  targetDirsDraft,
  onChangeTargetDirs,
  previewSkill,
  onRefresh,
  onPreview,
  onClosePreview,
  onInstall,
  onNotice,
}) => {
  const zh = lang === "zh";
  return (
    <SlideDrawer
      open={open}
      onClose={onClose}
      width={620}
      title={zh ? "外部 Agent 配套 6 份标准 Skills" : "6 Companion Skills for External Agents"}
      subtitle={zh ? "MCP 能力接口 × SKILL.md 工作法解耦" : "MCP Tools × Skills Workflow"}
      testId="drawer-gateway-skills"
      headerActions={
        <>
          <button type="button" className="md-btn sm" disabled={loading} onClick={onRefresh}>
            {loading ? "…" : zh ? "刷新" : "Refresh"}
          </button>
          <button
            type="button"
            className="md-btn sm primary"
            disabled={installing}
            onClick={() => onInstall()}
          >
            {installing ? "…" : zh ? "一键安装全部 6 份" : "Install All 6"}
          </button>
        </>
      }
    >
      <div style={{ display: "grid", gap: 10 }}>
        <div style={{ display: "grid", gap: 4 }}>
          <span className="muted" style={{ fontSize: 11 }}>
            {zh
              ? "安装目标目录（每行一个，临时文件原子替换）："
              : "Target skill roots (one path per line):"}
          </span>
          <textarea
            className="md-input mono"
            rows={2}
            style={{ fontSize: 11 }}
            value={targetDirsDraft}
            onChange={(e) => onChangeTargetDirs(e.target.value)}
          />
        </div>

        {(skillsPayload?.skills ?? []).map((sk) => {
          const viewing = previewSkill?.id === sk.id;
          return (
            <div key={sk.id} className="session-card">
              <div className="session-top">
                <div style={{ display: "flex", alignItems: "center", gap: 6, flexWrap: "wrap" }}>
                  <strong style={{ fontSize: 12 }}>{zh ? sk.nameZh : sk.name}</strong>
                  <span className="md-pill mono">{sk.minPermissionLevel}</span>
                </div>
                <div style={{ display: "flex", gap: 4 }}>
                  <button
                    type="button"
                    className={`md-btn sm ${viewing ? "primary" : ""}`}
                    onClick={() => onPreview(sk.id)}
                  >
                    {viewing ? (zh ? "收起" : "Hide") : zh ? "查看 SKILL.md" : "View"}
                  </button>
                  <button
                    type="button"
                    className="md-btn sm"
                    disabled={installing}
                    onClick={() => onInstall([sk.id])}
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
                      zh ? `已复制 ${previewSkill.id}/SKILL.md` : `Copied ${previewSkill.id}/SKILL.md`
                    );
                  }}
                >
                  {zh ? "复制 Markdown" : "Copy"}
                </button>
                <button type="button" className="md-btn sm" onClick={onClosePreview}>
                  {zh ? "关闭" : "Close"}
                </button>
              </div>
            </div>
            <pre className="ask-pre" style={{ maxHeight: 260, overflow: "auto", whiteSpace: "pre-wrap" }}>
              {previewSkill.markdown}
            </pre>
          </div>
        )}
      </div>
    </SlideDrawer>
  );
};

interface GatewayAuditDrawerProps {
  open: boolean;
  onClose: () => void;
  lang: Lang;
  invocations: GatewayToolInvocationRecord[];
  loading: boolean;
  onRefresh: () => void;
}

export const GatewayAuditDrawer: React.FC<GatewayAuditDrawerProps> = ({
  open,
  onClose,
  lang,
  invocations,
  loading,
  onRefresh,
}) => {
  const zh = lang === "zh";
  return (
    <SlideDrawer
      open={open}
      onClose={onClose}
      width={560}
      title={zh ? "Gateway 工具调用审计" : "Gateway Invocation Audit"}
      subtitle={zh ? "记录每次外部/本地 MCP 工具调用、风险与审批结果" : "Full SQLite tool audit"}
      testId="drawer-gateway-audit"
      headerActions={
        <button type="button" className="md-btn sm" disabled={loading} onClick={onRefresh}>
          {loading ? "…" : zh ? "刷新" : "Refresh"}
        </button>
      }
    >
      {invocations.length === 0 ? (
        <div className="empty-box">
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
                <pre className="ask-pre" style={{ maxHeight: 120, overflow: "auto" }}>
                  {(inv.resultText || inv.errorText || "").slice(0, 600)}
                </pre>
              )}
            </div>
          ))}
        </div>
      )}
    </SlideDrawer>
  );
};
