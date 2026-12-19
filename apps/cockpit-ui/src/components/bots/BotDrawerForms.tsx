import React, { useEffect, useState } from "react";
import type {
  AgentPlatformKind,
  BotGroupRecord,
  BotProfile,
  LlmProviderRecord,
  MemoryRevision,
  ProjectRecord,
  WorkspaceIsolationPolicy,
} from "../../contracts/types";
import type { UpsertBotGroupPayload, UpsertBotPayload } from "../../lib/apiTypes";
import { fmtRelativeTime } from "../../lib/format";
import type { Lang } from "../../lib/i18n";
import { SlideDrawer } from "../SlideDrawer";
import {
  AGENT_PLATFORM_OPTIONS,
  GROUP_ROUTING_OPTIONS,
  ISOLATION_OPTIONS,
  PERMISSION_CEILING_OPTIONS,
} from "./botOptions";

export type ActiveBotDrawer =
  | null
  | "new-bot"
  | "bot-studio"
  | "new-group"
  | "group-settings";

interface BotDrawerFormsProps {
  drawer: ActiveBotDrawer;
  onClose: () => void;
  lang: Lang;
  busy: boolean;
  bots: BotProfile[];
  selectedBot: BotProfile | null;
  selectedGroup: BotGroupRecord | null;
  groupMemberBots: BotProfile[];
  projects: ProjectRecord[];
  enabledProviders: LlmProviderRecord[];
  history: MemoryRevision[];
  onCreateBot: (payload: UpsertBotPayload) => Promise<void>;
  onSaveBot: (payload: UpsertBotPayload) => Promise<void>;
  onCreateGroup: (payload: UpsertBotGroupPayload) => Promise<void>;
  onSaveGroup: (payload: UpsertBotGroupPayload) => Promise<void>;
  onJumpToMemberStudio: (botId: string) => void;
}

export const BotDrawerForms: React.FC<BotDrawerFormsProps> = ({
  drawer,
  onClose,
  lang,
  busy,
  bots,
  selectedBot,
  selectedGroup,
  groupMemberBots,
  projects,
  enabledProviders,
  history,
  onCreateBot,
  onSaveBot,
  onCreateGroup,
  onSaveGroup,
  onJumpToMemberStudio,
}) => {
  const zh = lang === "zh";

  // New Bot draft
  const [newBotId, setNewBotId] = useState("");
  const [newBotName, setNewBotName] = useState("");
  const [newBotRole, setNewBotRole] = useState("steward");
  const [newBotPlatform, setNewBotPlatform] = useState<AgentPlatformKind>("open_ai_compat");
  const [newBotIsolation, setNewBotIsolation] =
    useState<WorkspaceIsolationPolicy>("shared_project_root");
  const [newBotPermCeiling, setNewBotPermCeiling] = useState("workspace_write");
  const [newBotAliases, setNewBotAliases] = useState("");
  const [newBotPetId, setNewBotPetId] = useState("");
  const [newBotChannels, setNewBotChannels] = useState("wecom,qq-official");
  const [newBotProviderId, setNewBotProviderId] = useState("");
  const [newBotModel, setNewBotModel] = useState("");
  const [newBotReasoning, setNewBotReasoning] = useState("");
  const [newBotAutoMemory, setNewBotAutoMemory] = useState(true);

  // Edit Bot Studio draft
  const [editName, setEditName] = useState("");
  const [editRole, setEditRole] = useState("");
  const [editPlatform, setEditPlatform] = useState("open_ai_compat");
  const [editIsolation, setEditIsolation] = useState("shared_project_root");
  const [editPermCeiling, setEditPermCeiling] = useState("workspace_write");
  const [editExecHost, setEditExecHost] = useState("local");
  const [editAliases, setEditAliases] = useState("");
  const [editPetId, setEditPetId] = useState("");
  const [editChannels, setEditChannels] = useState("");
  const [editEnabled, setEditEnabled] = useState(true);
  const [editProviderId, setEditProviderId] = useState("");
  const [editModel, setEditModel] = useState("");
  const [editReasoning, setEditReasoning] = useState("");
  const [editProjectId, setEditProjectId] = useState("");
  const [editAutoMemory, setEditAutoMemory] = useState(true);
  const [soulDraft, setSoulDraft] = useState("");
  const [memoryDraft, setMemoryDraft] = useState("");

  // New Group draft
  const [newGroupName, setNewGroupName] = useState("");
  const [newGroupTopic, setNewGroupTopic] = useState("");
  const [newGroupMembers, setNewGroupMembers] = useState<string[]>([]);
  const [newGroupProjectId, setNewGroupProjectId] = useState("");
  const [newGroupWorkspaceRoot, setNewGroupWorkspaceRoot] = useState("");
  const [newGroupCoordinatorId, setNewGroupCoordinatorId] = useState("");
  const [newGroupMaxRounds, setNewGroupMaxRounds] = useState(4);
  const [newGroupMaxParallel, setNewGroupMaxParallel] = useState(3);
  const [newGroupRoutingMode, setNewGroupRoutingMode] = useState("mention-or-auto");

  // Edit Group draft
  const [editGroupName, setEditGroupName] = useState("");
  const [editGroupTopic, setEditGroupTopic] = useState("");
  const [editGroupMembers, setEditGroupMembers] = useState<string[]>([]);
  const [editGroupProjectId, setEditGroupProjectId] = useState("");
  const [editGroupWorkspaceRoot, setEditGroupWorkspaceRoot] = useState("");
  const [editGroupCoordinatorId, setEditGroupCoordinatorId] = useState("");
  const [editGroupMaxRounds, setEditGroupMaxRounds] = useState(4);
  const [editGroupMaxParallel, setEditGroupMaxParallel] = useState(3);
  const [editGroupRoutingMode, setEditGroupRoutingMode] = useState("mention-or-auto");

  useEffect(() => {
    if (!selectedBot) return;
    setEditName(selectedBot.name);
    setEditRole(selectedBot.role);
    setEditPlatform(selectedBot.agent?.platform ?? "open_ai_compat");
    setEditIsolation(selectedBot.agent?.isolation ?? "shared_project_root");
    setEditPermCeiling(selectedBot.agent?.permissionCeiling ?? "workspace_write");
    setEditExecHost(selectedBot.agent?.executionHostId ?? "local");
    setEditAliases((selectedBot.aliases ?? []).join(", "));
    setEditPetId(selectedBot.petId ?? "");
    setEditChannels(selectedBot.channels.join(", "));
    setEditEnabled(selectedBot.enabled);
    setEditProviderId(selectedBot.providerId ?? selectedBot.agent?.providerId ?? "");
    setEditModel(selectedBot.model ?? selectedBot.agent?.defaultModel ?? "");
    setEditReasoning(selectedBot.reasoningEffort ?? selectedBot.agent?.reasoningEffort ?? "");
    setEditProjectId(selectedBot.defaultProjectId ?? "");
    setEditAutoMemory(Boolean(selectedBot.autoMemory));
    setSoulDraft(selectedBot.soulMd);
    setMemoryDraft(selectedBot.memoryMd);
  }, [selectedBot]);

  useEffect(() => {
    if (!selectedGroup) return;
    setEditGroupName(selectedGroup.name);
    setEditGroupTopic(selectedGroup.topic);
    setEditGroupMembers(selectedGroup.memberBotIds);
    setEditGroupProjectId(selectedGroup.defaultProjectId ?? "");
    setEditGroupWorkspaceRoot(selectedGroup.workspaceRoot ?? "");
    setEditGroupCoordinatorId(selectedGroup.coordinatorBotId ?? "");
    setEditGroupMaxRounds(selectedGroup.maxRounds || 4);
    setEditGroupMaxParallel(selectedGroup.maxParallelBots || 3);
    setEditGroupRoutingMode(selectedGroup.routingMode || "mention-or-auto");
  }, [selectedGroup]);

  const toggleMember = (list: string[], setList: (v: string[]) => void, id: string) => {
    setList(list.includes(id) ? list.filter((x) => x !== id) : [...list, id]);
  };

  return (
    <>
      {/* 1. New Bot Drawer */}
      <SlideDrawer
        open={drawer === "new-bot"}
        onClose={onClose}
        title={zh ? "新建单平台绑定 Bot" : "Create Single-Platform Bot"}
        subtitle={zh ? "每个 Bot 严格绑定单一 Agent 平台与隔离策略" : "1:1 Agent platform binding"}
        testId="drawer-new-bot"
      >
        <form
          style={{ display: "grid", gap: 10 }}
          onSubmit={async (e) => {
            e.preventDefault();
            if (!newBotName.trim()) return;
            await onCreateBot({
              id: newBotId.trim() || undefined,
              name: newBotName.trim(),
              aliases: newBotAliases
                .split(",")
                .map((a) => a.trim().replace(/^@+/, ""))
                .filter(Boolean),
              role: newBotRole.trim() || "steward",
              petId: newBotPetId.trim() || undefined,
              agent: {
                platform: newBotPlatform,
                executionHostId: "local",
                providerId: newBotProviderId || undefined,
                defaultModel: newBotModel.trim() || undefined,
                reasoningEffort: newBotReasoning || undefined,
                permissionCeiling: newBotPermCeiling,
                isolation: newBotIsolation,
              },
              providerId: newBotProviderId || undefined,
              model: newBotModel.trim() || undefined,
              reasoningEffort: newBotReasoning || undefined,
              autoMemory: newBotAutoMemory,
              channels: newBotChannels
                .split(",")
                .map((c) => c.trim())
                .filter(Boolean),
              enabled: true,
              soulMd: `# ${newBotName.trim()}\n\nRole: ${newBotRole.trim() || "steward"}\nPlatform: ${newBotPlatform}\n`,
              memoryMd: `# Memory\n\n- Initialized via Bot Center\n`,
            });
            setNewBotId("");
            setNewBotName("");
            setNewBotAliases("");
            setNewBotPetId("");
            setNewBotModel("");
          }}
        >
          <input
            className="md-input"
            placeholder={zh ? "ID（可选，如 ops-bot）" : "ID (optional)"}
            value={newBotId}
            onChange={(e) => setNewBotId(e.target.value)}
          />
          <input
            className="md-input"
            placeholder={zh ? "显示名称（如 架构师）" : "Display name"}
            value={newBotName}
            onChange={(e) => setNewBotName(e.target.value)}
          />
          <input
            className="md-input"
            placeholder={zh ? "角色（steward / architect / coder / qa）" : "Role"}
            value={newBotRole}
            onChange={(e) => setNewBotRole(e.target.value)}
          />
          <select
            className="md-select"
            aria-label={zh ? "单 Bot 绑定 Agent 平台" : "Agent Platform"}
            value={newBotPlatform}
            onChange={(e) => setNewBotPlatform(e.target.value as AgentPlatformKind)}
          >
            {AGENT_PLATFORM_OPTIONS.map((p) => (
              <option key={p.id} value={p.id}>
                {zh ? `平台：${p.labelZh}` : `Platform: ${p.labelEn}`}
              </option>
            ))}
          </select>
          <div className="form-grid">
            <select
              className="md-select"
              aria-label={zh ? "工作区隔离策略" : "Workspace Isolation"}
              value={newBotIsolation}
              onChange={(e) => setNewBotIsolation(e.target.value as WorkspaceIsolationPolicy)}
            >
              {ISOLATION_OPTIONS.map((iso) => (
                <option key={iso.id} value={iso.id}>
                  {zh ? iso.labelZh : iso.labelEn}
                </option>
              ))}
            </select>
            <select
              className="md-select"
              aria-label={zh ? "权限上限" : "Permission Ceiling"}
              value={newBotPermCeiling}
              onChange={(e) => setNewBotPermCeiling(e.target.value)}
            >
              {PERMISSION_CEILING_OPTIONS.map((lvl) => (
                <option key={lvl} value={lvl}>
                  {lvl}
                </option>
              ))}
            </select>
          </div>
          <div className="form-grid">
            <input
              className="md-input"
              placeholder={zh ? "@别名（逗号分隔，如 总设,arch）" : "Aliases (comma-separated)"}
              value={newBotAliases}
              onChange={(e) => setNewBotAliases(e.target.value)}
            />
            <input
              className="md-input mono"
              placeholder={zh ? "关联桌宠 ID（如 claude / codex）" : "Pet ID (optional)"}
              value={newBotPetId}
              onChange={(e) => setNewBotPetId(e.target.value)}
            />
          </div>
          <select
            className="md-select"
            value={newBotProviderId}
            onChange={(e) => setNewBotProviderId(e.target.value)}
          >
            <option value="">{zh ? "默认启用 Provider" : "First Enabled Provider"}</option>
            {enabledProviders.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name} ({p.defaultModel})
              </option>
            ))}
          </select>
          <div className="form-grid">
            <input
              className="md-input mono"
              list="bot-model-suggestions"
              placeholder={zh ? "模型（可选覆盖）" : "Model (optional override)"}
              value={newBotModel}
              onChange={(e) => setNewBotModel(e.target.value)}
            />
            <select
              className="md-select"
              value={newBotReasoning}
              onChange={(e) => setNewBotReasoning(e.target.value)}
            >
              <option value="">{zh ? "推理强度：默认" : "Reasoning: Default"}</option>
              <option value="low">low</option>
              <option value="medium">medium</option>
              <option value="high">high</option>
            </select>
          </div>
          <input
            className="md-input"
            placeholder={zh ? "渠道逗号分隔（wecom,qq-official）" : "Channels (comma-separated)"}
            value={newBotChannels}
            onChange={(e) => setNewBotChannels(e.target.value)}
          />
          <label className="switch-row">
            <span>{zh ? "自动提取 [MEMORY: ...]" : "Auto-Memory Commits"}</span>
            <input
              type="checkbox"
              checked={newBotAutoMemory}
              onChange={(e) => setNewBotAutoMemory(e.target.checked)}
            />
          </label>
          <button
            type="submit"
            className="md-btn primary"
            disabled={busy || !newBotName.trim()}
          >
            {zh ? "创建 Bot" : "Create Bot"}
          </button>
        </form>
      </SlideDrawer>

      {/* 2. Bot SOUL & Platform Studio Drawer */}
      <SlideDrawer
        open={drawer === "bot-studio" && Boolean(selectedBot)}
        onClose={onClose}
        width={620}
        title={selectedBot ? `${selectedBot.name} · SOUL & 平台工坊` : "SOUL & Platform Studio"}
        subtitle={selectedBot ? `@${selectedBot.id} · ${selectedBot.role}` : undefined}
        testId="drawer-bot-studio"
        headerActions={
          <button
            type="button"
            className="md-btn sm primary"
            disabled={busy || !selectedBot}
            onClick={() => {
              if (!selectedBot) return;
              void onSaveBot({
                id: selectedBot.id,
                name: editName.trim() || selectedBot.name,
                aliases: editAliases
                  .split(",")
                  .map((a) => a.trim().replace(/^@+/, ""))
                  .filter(Boolean),
                role: editRole.trim() || selectedBot.role,
                petId: editPetId.trim() || "",
                agent: {
                  platform: editPlatform,
                  executionHostId: editExecHost.trim() || "local",
                  providerId: editProviderId || null,
                  defaultModel: editModel.trim() || null,
                  reasoningEffort: editReasoning || null,
                  permissionCeiling: editPermCeiling,
                  isolation: editIsolation,
                  enabledSkillIds: selectedBot.agent?.enabledSkillIds ?? [],
                  enabledMcpServerIds: selectedBot.agent?.enabledMcpServerIds ?? [],
                },
                defaultProjectId: editProjectId || null,
                defaultAgentDefId: selectedBot.defaultAgentDefId ?? null,
                providerId: editProviderId || "",
                model: editModel.trim() || "",
                reasoningEffort: editReasoning || "",
                autoMemory: editAutoMemory,
                channels: editChannels
                  .split(",")
                  .map((c) => c.trim())
                  .filter(Boolean),
                enabled: editEnabled,
                soulMd: soulDraft,
                memoryMd: memoryDraft,
              });
            }}
          >
            {busy ? "…" : zh ? "保存并提交版本" : "Save & Commit"}
          </button>
        }
      >
        <div style={{ display: "grid", gap: 12 }}>
          <div className="form-grid">
            <input
              className="md-input"
              value={editName}
              onChange={(e) => setEditName(e.target.value)}
              placeholder={zh ? "Bot 名称" : "Bot Name"}
            />
            <input
              className="md-input"
              value={editRole}
              onChange={(e) => setEditRole(e.target.value)}
              placeholder={zh ? "角色" : "Role"}
            />
            <select
              className="md-select"
              aria-label={zh ? "单 Bot 绑定平台" : "Agent Platform"}
              value={editPlatform}
              onChange={(e) => setEditPlatform(e.target.value)}
            >
              {AGENT_PLATFORM_OPTIONS.map((p) => (
                <option key={p.id} value={p.id}>
                  {zh ? `平台：${p.labelZh}` : `Platform: ${p.labelEn}`}
                </option>
              ))}
            </select>
            <select
              className="md-select"
              aria-label={zh ? "隔离策略" : "Isolation Policy"}
              value={editIsolation}
              onChange={(e) => setEditIsolation(e.target.value)}
            >
              {ISOLATION_OPTIONS.map((iso) => (
                <option key={iso.id} value={iso.id}>
                  {zh ? iso.labelZh : iso.labelEn}
                </option>
              ))}
            </select>
            <select
              className="md-select"
              aria-label={zh ? "权限上限" : "Permission Ceiling"}
              value={editPermCeiling}
              onChange={(e) => setEditPermCeiling(e.target.value)}
            >
              {PERMISSION_CEILING_OPTIONS.map((lvl) => (
                <option key={lvl} value={lvl}>
                  {zh ? `权限上限：${lvl}` : `Ceiling: ${lvl}`}
                </option>
              ))}
            </select>
            <input
              className="md-input mono"
              value={editExecHost}
              onChange={(e) => setEditExecHost(e.target.value)}
              placeholder={zh ? "执行宿主 ID（local 或远端 envId）" : "Execution Host ID"}
            />
            <input
              className="md-input"
              value={editAliases}
              onChange={(e) => setEditAliases(e.target.value)}
              placeholder={zh ? "@别名（逗号分隔）" : "Aliases (comma-separated)"}
            />
            <input
              className="md-input mono"
              value={editPetId}
              onChange={(e) => setEditPetId(e.target.value)}
              placeholder={zh ? "关联桌宠 ID（可选）" : "Linked Pet ID"}
            />
            <select
              className="md-select"
              value={editProviderId}
              onChange={(e) => setEditProviderId(e.target.value)}
            >
              <option value="">{zh ? "默认 Provider" : "Default Provider"}</option>
              {enabledProviders.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.name} ({p.defaultModel})
                </option>
              ))}
            </select>
            <input
              className="md-input mono"
              list="bot-model-suggestions"
              value={editModel}
              onChange={(e) => setEditModel(e.target.value)}
              placeholder={zh ? "模型名称 (可选)" : "Model (optional)"}
            />
            <select
              className="md-select"
              value={editReasoning}
              onChange={(e) => setEditReasoning(e.target.value)}
            >
              <option value="">{zh ? "推理强度：默认" : "Reasoning: Default"}</option>
              <option value="low">low</option>
              <option value="medium">medium</option>
              <option value="high">high</option>
            </select>
            <select
              className="md-select"
              value={editProjectId}
              onChange={(e) => setEditProjectId(e.target.value)}
            >
              <option value="">{zh ? "默认项目上下文 (可选)" : "Default Project"}</option>
              {projects.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.name}
                </option>
              ))}
            </select>
            <input
              className="md-input"
              value={editChannels}
              onChange={(e) => setEditChannels(e.target.value)}
              placeholder={zh ? "绑定 IM 渠道 (逗号分隔)" : "Channels"}
            />
            <label className="switch-row">
              <span>{zh ? "启用 Bot" : "Enabled"}</span>
              <input
                type="checkbox"
                checked={editEnabled}
                onChange={(e) => setEditEnabled(e.target.checked)}
              />
            </label>
            <label className="switch-row">
              <span>{zh ? "自动提取 [MEMORY: ...]" : "Auto-Memory"}</span>
              <input
                type="checkbox"
                checked={editAutoMemory}
                onChange={(e) => setEditAutoMemory(e.target.checked)}
              />
            </label>
          </div>

          <label className="field-row">
            <span className="mono" style={{ fontWeight: 600 }}>SOUL.md</span>
            <textarea
              className="md-textarea"
              rows={6}
              value={soulDraft}
              onChange={(e) => setSoulDraft(e.target.value)}
            />
          </label>
          <label className="field-row">
            <span className="mono" style={{ fontWeight: 600 }}>MEMORY.md</span>
            <textarea
              className="md-textarea"
              rows={6}
              value={memoryDraft}
              onChange={(e) => setMemoryDraft(e.target.value)}
            />
          </label>

          <div className="card-head">
            <strong style={{ fontSize: 12 }}>
              {zh ? "记忆变更时间线 (Git Memory Revisions)" : "Memory Revisions"}
            </strong>
            <span className="md-pill tabular-nums">{history.length}</span>
          </div>
          <div style={{ display: "grid", gap: 6 }}>
            {history.length === 0 ? (
              <div className="empty-box">{zh ? "暂无记忆版本变更" : "No revisions yet."}</div>
            ) : (
              history.slice(0, 8).map((rev) => (
                <div key={rev.id} className="session-card">
                  <div className="session-top">
                    <span className="mono" style={{ fontSize: 11.5, fontWeight: 600 }}>
                      {rev.file} · {rev.summary}
                    </span>
                    <span className="muted tabular-nums" style={{ fontSize: 11 }}>
                      {rev.gitCommitOid ? `${rev.gitCommitOid.slice(0, 7)} · ` : ""}
                      {fmtRelativeTime(rev.timestampMs, lang)}
                    </span>
                  </div>
                  <div className="muted mono" style={{ fontSize: 11 }}>
                    {rev.contentSnippet}
                  </div>
                </div>
              ))
            )}
          </div>
        </div>
      </SlideDrawer>

      {/* 3. New Group Drawer */}
      <SlideDrawer
        open={drawer === "new-group"}
        onClose={onClose}
        title={zh ? "新建多 Bot 协作群组" : "Create Multi-Bot Group"}
        subtitle={zh ? "一个群组对应一个协作工作区，内置 4 重防环护栏" : "Multi-agent collaborative room"}
        testId="drawer-new-group"
      >
        <form
          style={{ display: "grid", gap: 10 }}
          onSubmit={async (e) => {
            e.preventDefault();
            if (!newGroupName.trim()) return;
            const memberIds =
              newGroupMembers.length > 0 ? newGroupMembers : bots.map((b) => b.id).slice(0, 3);
            const coordinatorId =
              newGroupCoordinatorId && memberIds.includes(newGroupCoordinatorId)
                ? newGroupCoordinatorId
                : null;
            await onCreateGroup({
              name: newGroupName.trim(),
              topic: newGroupTopic.trim(),
              memberBotIds: memberIds,
              defaultProjectId: newGroupProjectId || null,
              workspaceRoot: newGroupWorkspaceRoot.trim() || null,
              coordinatorBotId: coordinatorId,
              members: memberIds.map((botId) => ({
                botId,
                hostEnvId: "local",
                roleInGroup: botId === coordinatorId ? "coordinator" : "worker",
                muted: false,
              })),
              maxRounds: Math.min(8, Math.max(1, Number(newGroupMaxRounds) || 4)),
              maxParallelBots: Math.min(8, Math.max(1, Number(newGroupMaxParallel) || 3)),
              routingMode: newGroupRoutingMode,
            });
            setNewGroupName("");
            setNewGroupTopic("");
            setNewGroupWorkspaceRoot("");
            setNewGroupCoordinatorId("");
            setNewGroupMembers([]);
          }}
        >
          <input
            className="md-input"
            placeholder={zh ? "群名称（如 架构评审室）" : "Group name"}
            value={newGroupName}
            onChange={(e) => setNewGroupName(e.target.value)}
          />
          <input
            className="md-input"
            placeholder={zh ? "群议题 / 上下文（可选）" : "Topic (optional)"}
            value={newGroupTopic}
            onChange={(e) => setNewGroupTopic(e.target.value)}
          />
          <div className="bot-member-checks">
            {bots.map((b) => (
              <label key={b.id} className="bot-member-check">
                <input
                  type="checkbox"
                  checked={newGroupMembers.includes(b.id)}
                  onChange={() => toggleMember(newGroupMembers, setNewGroupMembers, b.id)}
                />
                <span>{b.name}</span>
              </label>
            ))}
          </div>
          <div className="form-grid">
            <select
              className="md-select"
              value={newGroupRoutingMode}
              onChange={(e) => setNewGroupRoutingMode(e.target.value)}
            >
              {GROUP_ROUTING_OPTIONS.map((opt) => (
                <option key={opt.id} value={opt.id}>
                  {zh ? opt.labelZh : opt.labelEn}
                </option>
              ))}
            </select>
            <input
              className="md-input mono"
              type="number"
              min={1}
              max={8}
              value={newGroupMaxRounds}
              onChange={(e) => setNewGroupMaxRounds(Number(e.target.value) || 4)}
              title={zh ? "最大轮次熔断 (1-8)" : "Max Rounds (1-8)"}
            />
          </div>
          <div className="form-grid">
            <select
              className="md-select"
              value={newGroupCoordinatorId}
              onChange={(e) => setNewGroupCoordinatorId(e.target.value)}
            >
              <option value="">{zh ? "协调者 Bot (可选)" : "Coordinator Bot"}</option>
              {bots.map((b) => (
                <option key={b.id} value={b.id}>
                  {b.name} (@{b.id})
                </option>
              ))}
            </select>
            <input
              className="md-input mono"
              type="number"
              min={1}
              max={8}
              value={newGroupMaxParallel}
              onChange={(e) => setNewGroupMaxParallel(Number(e.target.value) || 3)}
              title={zh ? "最大并行 Bot 数 (1-8)" : "Max Parallel Bots (1-8)"}
            />
          </div>
          <input
            className="md-input mono"
            placeholder={zh ? "群工作区根目录 (可选)" : "Workspace Root (optional)"}
            value={newGroupWorkspaceRoot}
            onChange={(e) => setNewGroupWorkspaceRoot(e.target.value)}
          />
          {projects.length > 0 && (
            <select
              className="md-select"
              value={newGroupProjectId}
              onChange={(e) => setNewGroupProjectId(e.target.value)}
            >
              <option value="">{zh ? "绑定项目 (可选)" : "Project (optional)"}</option>
              {projects.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.name}
                </option>
              ))}
            </select>
          )}
          <button
            type="submit"
            className="md-btn primary"
            disabled={busy || !newGroupName.trim()}
          >
            {zh ? "创建群聊" : "Create Group"}
          </button>
        </form>
      </SlideDrawer>

      {/* 4. Group Settings Drawer */}
      <SlideDrawer
        open={drawer === "group-settings" && Boolean(selectedGroup)}
        onClose={onClose}
        title={selectedGroup ? `${selectedGroup.name} · 群聊设置` : "Group Settings"}
        subtitle={selectedGroup?.id}
        testId="drawer-group-settings"
        headerActions={
          <button
            type="button"
            className="md-btn sm primary"
            disabled={busy || !selectedGroup}
            onClick={() => {
              if (!selectedGroup) return;
              const coordinatorId =
                editGroupCoordinatorId && editGroupMembers.includes(editGroupCoordinatorId)
                  ? editGroupCoordinatorId
                  : null;
              void onSaveGroup({
                id: selectedGroup.id,
                name: editGroupName.trim() || selectedGroup.name,
                topic: editGroupTopic.trim(),
                memberBotIds: editGroupMembers,
                defaultProjectId: editGroupProjectId || null,
                workspaceRoot: editGroupWorkspaceRoot.trim() || null,
                coordinatorBotId: coordinatorId,
                members: editGroupMembers.map((botId) => {
                  const prev = selectedGroup.members?.find((m) => m.botId === botId);
                  return {
                    botId,
                    hostEnvId: prev?.hostEnvId ?? "local",
                    roleInGroup:
                      botId === coordinatorId ? "coordinator" : prev?.roleInGroup ?? "worker",
                    worktreeBranch: prev?.worktreeBranch ?? null,
                    permissionOverride: prev?.permissionOverride ?? null,
                    muted: prev?.muted ?? false,
                  };
                }),
                maxRounds: Math.min(8, Math.max(1, Number(editGroupMaxRounds) || 4)),
                maxParallelBots: Math.min(8, Math.max(1, Number(editGroupMaxParallel) || 3)),
                routingMode: editGroupRoutingMode,
              });
            }}
          >
            {busy ? "…" : zh ? "保存群聊配置" : "Save Group"}
          </button>
        }
      >
        <div style={{ display: "grid", gap: 12 }}>
          <div className="form-grid">
            <input
              className="md-input"
              value={editGroupName}
              onChange={(e) => setEditGroupName(e.target.value)}
              placeholder={zh ? "群名称" : "Group Name"}
            />
            <input
              className="md-input"
              value={editGroupTopic}
              onChange={(e) => setEditGroupTopic(e.target.value)}
              placeholder={zh ? "群议题" : "Topic"}
            />
            <select
              className="md-select"
              value={editGroupRoutingMode}
              onChange={(e) => setEditGroupRoutingMode(e.target.value)}
            >
              {GROUP_ROUTING_OPTIONS.map((opt) => (
                <option key={opt.id} value={opt.id}>
                  {zh ? opt.labelZh : opt.labelEn}
                </option>
              ))}
            </select>
            <input
              className="md-input mono"
              type="number"
              min={1}
              max={8}
              value={editGroupMaxRounds}
              onChange={(e) => setEditGroupMaxRounds(Number(e.target.value) || 4)}
            />
            <input
              className="md-input mono"
              type="number"
              min={1}
              max={8}
              value={editGroupMaxParallel}
              onChange={(e) => setEditGroupMaxParallel(Number(e.target.value) || 3)}
            />
            <select
              className="md-select"
              value={editGroupCoordinatorId}
              onChange={(e) => setEditGroupCoordinatorId(e.target.value)}
            >
              <option value="">{zh ? "协调者 Bot (可选)" : "Coordinator Bot"}</option>
              {bots.map((b) => (
                <option key={b.id} value={b.id}>
                  {b.name} (@{b.id})
                </option>
              ))}
            </select>
            <input
              className="md-input mono"
              value={editGroupWorkspaceRoot}
              onChange={(e) => setEditGroupWorkspaceRoot(e.target.value)}
              placeholder={zh ? "群工作区根目录 (可选)" : "Workspace Root"}
            />
            <select
              className="md-select"
              value={editGroupProjectId}
              onChange={(e) => setEditGroupProjectId(e.target.value)}
            >
              <option value="">{zh ? "默认关联项目 (可选)" : "Default Project"}</option>
              {projects.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.name}
                </option>
              ))}
            </select>
          </div>

          <div style={{ display: "grid", gap: 6 }}>
            <strong style={{ fontSize: 12 }}>
              {zh ? "群成员 Bot" : "Member Bots"} ({editGroupMembers.length})
            </strong>
            <div className="bot-member-checks">
              {bots.map((b) => (
                <label key={b.id} className="bot-member-check">
                  <input
                    type="checkbox"
                    checked={editGroupMembers.includes(b.id)}
                    onChange={() => toggleMember(editGroupMembers, setEditGroupMembers, b.id)}
                  />
                  <span>
                    {b.name} (@{b.id})
                  </span>
                </label>
              ))}
            </div>
          </div>

          {groupMemberBots.length > 0 && (
            <div className="bot-mention-bar">
              <span className="muted" style={{ fontSize: 11.5 }}>
                {zh ? "快速编辑成员工坊：" : "Edit member studio:"}
              </span>
              {groupMemberBots.map((m) => (
                <button
                  key={m.id}
                  type="button"
                  className="md-btn sm"
                  onClick={() => onJumpToMemberStudio(m.id)}
                >
                  {m.name} ↗
                </button>
              ))}
            </div>
          )}
        </div>
      </SlideDrawer>
    </>
  );
};
