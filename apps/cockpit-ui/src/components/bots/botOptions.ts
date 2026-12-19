import type { AgentPlatformKind, WorkspaceIsolationPolicy } from "../../contracts/types";

export const AGENT_PLATFORM_OPTIONS: {
  id: AgentPlatformKind;
  labelZh: string;
  labelEn: string;
}[] = [
  { id: "open_ai_compat", labelZh: "OpenAI 兼容 LLM", labelEn: "OpenAI Compat" },
  { id: "claude_code", labelZh: "Claude Code CLI", labelEn: "Claude Code" },
  { id: "codex", labelZh: "Codex CLI", labelEn: "Codex CLI" },
  { id: "open_code", labelZh: "OpenCode CLI", labelEn: "OpenCode" },
  { id: "hermes", labelZh: "Hermes Agent", labelEn: "Hermes" },
  { id: "antigravity", labelZh: "Antigravity (agy)", labelEn: "Antigravity" },
  { id: "ollama_tool", labelZh: "Ollama 本地工具", labelEn: "Ollama Tool" },
  { id: "mcp_external", labelZh: "外部 MCP Agent", labelEn: "MCP External" },
];

export const ISOLATION_OPTIONS: {
  id: WorkspaceIsolationPolicy;
  labelZh: string;
  labelEn: string;
}[] = [
  { id: "shared_project_root", labelZh: "共享项目根目录", labelEn: "Shared Project Root" },
  { id: "dedicated_worktree", labelZh: "独立 Git Worktree", labelEn: "Dedicated Worktree" },
  { id: "bot_home_sandbox", labelZh: "Bot 独立沙箱目录", labelEn: "Bot Home Sandbox" },
];

export const PERMISSION_CEILING_OPTIONS = [
  "readonly",
  "workspace_write",
  "execute",
  "full",
] as const;

export const GROUP_ROUTING_OPTIONS = [
  {
    id: "mention-or-auto",
    labelZh: "mention-or-auto（@优先/智能路由）",
    labelEn: "mention-or-auto",
  },
  { id: "mention_only", labelZh: "mention_only（仅响应显式 @Bot）", labelEn: "mention_only" },
  {
    id: "coordinator_first",
    labelZh: "coordinator_first（协调者优先）",
    labelEn: "coordinator_first",
  },
  { id: "round-robin", labelZh: "round-robin（轮询成员）", labelEn: "round-robin" },
  { id: "all-members", labelZh: "all-members（全员广播）", labelEn: "all-members" },
] as const;

export function platformLabel(platform: string | undefined, zh: boolean): string {
  const hit = AGENT_PLATFORM_OPTIONS.find((p) => p.id === platform);
  if (!hit) return platform || "open_ai_compat";
  return zh ? hit.labelZh : hit.labelEn;
}
