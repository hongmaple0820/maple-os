/**
 * Frozen v2.1 TypeScript Wire Contract Mirror for Magpie Deck (Cockpit UI & Compact Stage).
 * Matches `crates/magpie-contracts/src/*.rs` field-for-field.
 */

export const CONTRACTS_SCHEMA_VERSION = "2.1.0" as const;
export const BRIDGE_PROTOCOL_VERSION = 1 as const;
export const MAX_WEARABLE_FRAME_BYTES = 512 as const;

export const ALL_10_MCP_TOOLS = [
  "list_sessions",
  "send_message",
  "start_session",
  "get_message",
  "list_quotas",
  "get_usage_summary",
  "update_hud_settings",
  "get_reset_radar",
  "get_ai_briefing",
  "get_free_token_deals",
] as const;

export type SessionPhase = "running" | "waiting" | "idle" | "ended" | "unknown";
export type SourceKind = "events" | "tap" | "registry" | "transcript" | "mtime" | "none";
export type OriginMode = "attached-external" | "managed-deck";

export type UnknownReason =
  | "no-truth-source"
  | "no-evidence"
  | "unread"
  | "tap-mismatch"
  | `decode:${string}`
  | `seq-gap:${string}`;

export interface SessionSource {
  kind: SourceKind;
  verified: boolean;
  observedAt: number;
}

export interface UnknownDetail {
  reason: UnknownReason | string;
}

export interface UnifiedSession {
  id: string;
  environmentId: string;
  hostLabel: string;
  client: string;
  originMode: OriginMode;
  title: string;
  projectPath: string;
  worktreePath?: string;
  phase: SessionPhase;
  source: SessionSource;
  unknown?: UnknownDetail;
  lastSeq: number;
  updatedAt: number;
}

export type AskKind = "approval" | "question" | "plan-review";
export type RiskLevel = "low" | "medium" | "high" | "critical";
export type AskStatus = "pending" | "resolved" | "expired";
export type DecisionAction = "allow-once" | "allow-always" | "deny" | "answer";
export type DecisionChannel = "desktop" | "mobile" | "wearable" | "im" | "mcp";

export interface ApprovalAsk {
  askId: string;
  sessionId: string;
  environmentId: string;
  kind: AskKind;
  fenceToken: number;
  toolName: string;
  summary: string;
  rawArgs: string;
  riskLevel: RiskLevel;
  status: AskStatus;
  createdAt: number;
  expiresAt: number;
  resolvedAt?: number;
}

export interface DecisionRequest {
  askId: string;
  fenceToken: number;
  action: DecisionAction;
  channel: DecisionChannel;
  answerText?: string;
  biometricVerified?: boolean;
}

export type CostQuality = "exact" | "backfilled" | "approximate" | "unknown";

export interface UsageEntry {
  entryId: string;
  sessionId: string;
  provider: string;
  model: string;
  tokensIn: number;
  tokensOut: number;
  cacheRead: number;
  cacheWrite: number;
  costUsd: number | null;
  costQuality: CostQuality;
  priceSnapAt?: string;
  observedAt: number;
}

export interface QuotaWindow {
  provider: string;
  windowLabel: string;
  remainingPct: number | null;
  quality: CostQuality;
  resetAt?: number;
  observedAt: number;
}

export type WindowRole = "hud" | "pet-strip";

export interface HitRect {
  id: string;
  x: number;
  y: number;
  w: number;
  h: number;
  interactive: boolean;
}

export type StageToTauriMsg =
  | { cmd: "stage_ready"; monitorId: string; windowRole: WindowRole }
  | { cmd: "update_hit_rects"; monitorId: string; windowRole: WindowRole; rects: HitRect[] }
  | { cmd: "resize_pet_strip"; monitorId: string; heightPx: number; expandedForDrag: boolean }
  | {
      cmd: "resize_hud";
      monitorId: string;
      widthPx: number;
      heightPx: number;
      anchor?: string;
      x?: number;
      y?: number;
    }
  | {
      cmd: "move_hud";
      monitorId: string;
      deltaX: number;
      deltaY: number;
      snapEdge?: boolean;
      autoOrient?: boolean;
    }
  | { cmd: "set_always_on_top"; enabled: boolean }
  | { cmd: "request_focus_for_input"; reason: "reply-box" | "search" }
  | { cmd: "restore_previous_foreground" }
  | { cmd: "jump_to_session"; sessionId: string; client: string; projectPath: string; pid?: number }
  | { cmd: "set_click_through_lock"; locked: boolean }
  | { cmd: "set_hide_from_capture"; hidden: boolean }
  | {
      cmd: "focus_cockpit_target";
      domain: string;
      targetKind?: string | null;
      targetId?: string | null;
      askId?: string | null;
    }
  | {
      cmd: "notify_active_context";
      activeRoomTitle?: string | null;
      activeSessionId?: string | null;
      activePetId?: string | null;
    };

export type TauriToStageMsg =
  | { evt: "hotkey_decision"; slot: number; action: DecisionAction }
  | { evt: "focus_shield_state"; active: boolean; reason: "fullscreen" | "typing-burst" | "none" }
  | { evt: "cursor_hover_state"; hoveredRectId: string | null; modifierUnlockHeld: boolean }
  | { evt: "foreground_screen_luma"; avgLuma: number }
  | { evt: "hud_snapped"; position: string; suggestedMode?: string | null; x: number; y: number }
  | { evt: "voice_wake_triggered"; petId?: string | null; chord: string }
  | {
      evt: "cockpit_focus_requested";
      domain: string;
      targetKind?: string | null;
      targetId?: string | null;
      askId?: string | null;
    }
  | {
      evt: "active_context_changed";
      activeRoomTitle?: string | null;
      activeSessionId?: string | null;
      activePetId?: string | null;
    };

export type PluginTier = "builtin-crate" | "asset-pack" | "external-rpc";
export type PluginPermission =
  | "sessions:read"
  | "approvals:read"
  | "pet:stage-control"
  | "network:outbound"
  | "ui:panel-slot";

export interface LocalizedText {
  en: string;
  zh: string;
}

export interface PluginManifest {
  schema: "magpie-deck.plugin.v2";
  id: string;
  name: LocalizedText;
  version: string;
  tier: PluginTier;
  runtime?: {
    command: string;
    args: string[];
    transport: "stdio-jsonrpc";
  };
  activationEvents: string[];
  permissions: PluginPermission[];
  allowedHosts?: string[];
  uiSlot?: {
    id: string;
    title: LocalizedText;
    entry: string;
    sandbox: "allow-scripts";
  };
}

export interface PetPackManifest {
  schema: "magpie-deck.petpack.v1";
  id: string;
  name: LocalizedText;
  author: string;
  license: string;
  renderer: string;
  videoAssets?: {
    webmAlpha?: string;
    movHevc?: string;
  };
  metrics: {
    baseWidth: number;
    baseHeight: number;
    groundOffsetY: number;
    bubbleAnchorY: number;
    hitboxPolygon: [number, number][];
  };
  vocab: Partial<Record<"idle" | "working" | "waiting" | "collaborate" | "happy" | "sleep", string[]>>;
}

export type MeshRouteType = "tailscale" | "mdns" | "custom";

export interface MeshRoute {
  type: MeshRouteType;
  url: string;
  latencyMs?: number;
}

export interface MeshPeer {
  environmentId: string;
  hostLabel: string;
  publicKeyHex: string;
  tlsPinSha256: string;
  routes: MeshRoute[];
  trustHash: string;
  lastSeenAt: number;
  createdAt: number;
}

export interface WearableCompactFrame {
  v: number;
  ts: number;
  busy: number;
  qMin: number;
  ask?: {
    id: string;
    ft: number;
    nd: string;
    ag: string;
    rk: number;
    sm: string;
  };
}

export type HudMode = "bar" | "notch" | "orb" | "dock" | "simple";
export type HudPosition =
  | "top-center"
  | "top-left"
  | "top-right"
  | "bottom-center"
  | "bottom-left"
  | "bottom-right"
  | "left"
  | "right"
  | "custom";

export interface HudSettings {
  enabled: boolean;
  hudMode: HudMode;
  position: HudPosition;
  screen: string;
  x: number;
  y: number;
  autoShape: boolean;
  theme: "auto" | "dark" | "light";
  language: "en" | "zh" | string;
  quotaPolarity: "remaining" | "used";
  currency: "USD" | "CNY";
  cnyRate: number;
  usageScope: "all" | "gateway" | string;
  receiptTheme: "thermal" | "cyber" | string;
  privacyMode: boolean;
  orbProviders: string[];
  planBudgets: Record<string, number>;
  width: number;
  height: number;
  opacity: number;
  notch: boolean;
  notchWidth: number;
  edgeAutoHide: boolean;
  edgeSnap: boolean;
  edgeSnapThreshold: number;
  edgeAutoOrient: boolean;
  edgeSnapEdges: { left: boolean; right: boolean; top: boolean; bottom: boolean };
  alwaysOnTop: boolean;
  hideFromCapture?: boolean;
  clickThroughLocked?: boolean;
  sections: { quotas: boolean; tokens: boolean; sessions: boolean; journal: boolean };
  agents: string[];
  hudAgents: string[];
  hudPinnedAgents: string[];
  hudShowOnlyActive: boolean;
  hudMaxEngines: number;
  onlyActive: boolean;
  showAllProviders: boolean;
  autoConnectChannels: boolean;
  hotkeys: {
    enabled: boolean;
    chord: string;
    leader: string;
    voiceWake?: string;
    onlyWhenPending: boolean;
  };
  notifications: {
    enabled: boolean;
    onApproval: boolean;
    onQuestion: boolean;
    onComplete: boolean;
    onQuota: boolean;
    onResetForecast: boolean;
    dndStart: string;
    dndEnd: string;
  };
  intel: {
    enabled: boolean;
    notifyResets: boolean;
    injectHudCarousel: boolean;
    providers: Record<string, boolean>;
  };
  sound: { enabled: boolean; preset: string; volume: number };
  pet: {
    enabled: boolean;
    skin: string;
    size: string;
    x: number;
    y: number;
    autoBubble: boolean;
    showRing: boolean;
    interactive: boolean;
    accessories?: Record<string, string[]>;
    perPetSkin?: Record<string, string>;
  };
  updates: {
    autoCheck: boolean;
    mode: "notify" | "auto" | string;
    checkIntervalHours: number;
    useMirror: "auto" | "cn" | "official" | string;
    ignoredVersion: string;
  };
}

export interface ProjectRecord {
  id: string;
  name: string;
  rootPath: string;
  repoKind: string;
  defaultBranch?: string | null;
  rulesPath?: string | null;
  budgetUsd: number | null;
  createdAt: number;
  updatedAt: number;
}

export interface AgentDefinitionRecord {
  id: string;
  projectId?: string | null;
  name: string;
  role: string;
  runtimeId: string;
  model?: string | null;
  reasoningEffort?: string | null;
  systemNotes: string;
  petSkin: string;
  toolPolicyJson: string;
  isTemplate: boolean;
  createdAt: number;
  updatedAt: number;
}

export interface AgentInstanceRecord {
  id: string;
  definitionId?: string | null;
  projectId?: string | null;
  deviceId: string;
  client: string;
  model?: string | null;
  reasoningEffort?: string | null;
  sessionId?: string | null;
  worktreePath: string;
  pid?: number | null;
  ptyId?: string | null;
  status: string;
  exitCode?: number | null;
  startedAt: number;
  updatedAt: number;
  lastHeartbeatAt: number;
}

export type LlmProviderKind = "openai" | "anthropic";

export interface LlmProviderRecord {
  id: string;
  name: string;
  kind: LlmProviderKind | string;
  baseUrl: string;
  defaultModel: string;
  models: string[];
  hasApiKey: boolean;
  enabled: boolean;
  createdAt: number;
  updatedAt: number;
}

export interface ChatToolCall {
  id: string;
  name: string;
  input: string;
  output?: string | null;
  status: string;
}

export interface ChatTurnRecord {
  id: string;
  sessionId: string;
  role: "user" | "assistant" | "system" | "tool" | string;
  content: string;
  reasoning?: string | null;
  toolCalls: ChatToolCall[];
  model?: string | null;
  providerId?: string | null;
  tokensIn?: number | null;
  tokensOut?: number | null;
  createdAt: number;
}

export interface SessionTranscriptPayload {
  sessionId: string;
  client: string;
  title: string;
  originMode: string;
  projectPath: string;
  worktreePath?: string | null;
  phase: string;
  sourceKind: string;
  verified: boolean;
  reachable: boolean;
  model?: string | null;
  reasoningEffort?: string | null;
  providerId?: string | null;
  instanceId?: string | null;
  ptyId?: string | null;
  turns: ChatTurnRecord[];
}

// --- Phase 2: Multi-Agent Collaboration & DAG Engine ---

export type CollabMode =
  | "manager_worker"
  | "planner_exec"
  | "research_review"
  | "parallel_agents"
  | "pipeline"
  | "human_in_the_loop";

export type CollabTaskStatus =
  | "pending"
  | "ready"
  | "dispatched"
  | "blocked"
  | "completed"
  | "failed";

export type CollabMessageKind =
  | "dispatch"
  | "worker_done"
  | "question"
  | "handoff"
  | "broadcast";

export interface WorkflowRun {
  id: string;
  projectId: string;
  objective: string;
  mode: CollabMode;
  coordinatorInstanceId?: string | null;
  maxConcurrency: number;
  maxDepth: number;
  useWorktree?: boolean;
  defaultRuntime?: string;
  defaultProviderId?: string | null;
  defaultModel?: string | null;
  maxRounds?: number;
  roundsUsed?: number;
  status: string;
  createdAt: number;
  updatedAt: number;
}

export interface CollabTask {
  id: string;
  runId: string;
  parentTaskId?: string | null;
  title: string;
  specMd: string;
  role: string;
  deps: string[];
  status: CollabTaskStatus | string;
  depth: number;
  attemptNo: number;
  assignedInstanceId?: string | null;
  worktreeSlug?: string | null;
  artifactSummary?: string | null;
  retryOf?: string | null;
  runtimeId?: string | null;
  providerId?: string | null;
  model?: string | null;
  requiresGate?: boolean;
  outputLog?: string | null;
  createdAt: number;
  updatedAt: number;
}

export interface CollabAssignment {
  id: string;
  taskId: string;
  runId: string;
  instanceId: string;
  worktreePath?: string | null;
  state: string;
  attemptNo: number;
  startedAt: number;
  endedAt?: number | null;
}

export interface CollabMessage {
  id: string;
  runId: string;
  fromActor: string;
  toTarget: string;
  kind: CollabMessageKind | string;
  body: string;
  createdAt: number;
  ackedAt?: number | null;
}

export interface DecisionGate {
  id: string;
  runId: string;
  taskId: string;
  title: string;
  summary: string;
  riskLevel: RiskLevel | string;
  fenceToken: number;
  status: string;
  decisionNote?: string | null;
  createdAt: number;
  resolvedAt?: number | null;
}

export interface ConvergenceStats {
  total: number;
  pending: number;
  ready: number;
  dispatched: number;
  blocked: number;
  completed: number;
  failed: number;
  converged: boolean;
}

export interface RunSnapshot {
  run: WorkflowRun;
  tasks: CollabTask[];
  assignments: CollabAssignment[];
  messages: CollabMessage[];
  gates: DecisionGate[];
  convergence: ConvergenceStats;
}

export interface StarterTaskTemplate {
  key: string;
  title: string;
  role: string;
  specMd: string;
  deps: string[];
}

export interface ModeTemplate {
  mode: CollabMode;
  name: string;
  description: string;
  starterTasks: StarterTaskTemplate[];
}

export interface NewTaskInput {
  key?: string;
  parentTaskId?: string | null;
  title: string;
  specMd: string;
  role: string;
  deps?: string[];
}

// --- Phase 3 & MVP-2: Smart Bot Studio, Single-Platform Binding, Threads & Automations ---

export type AgentPlatformKind =
  | "claude_code"
  | "codex"
  | "open_code"
  | "hermes"
  | "antigravity"
  | "ollama_tool"
  | "open_ai_compat"
  | "mcp_external";

export type WorkspaceIsolationPolicy =
  | "shared_project_root"
  | "dedicated_worktree"
  | "bot_home_sandbox";

export type GroupRoutingMode =
  | "mention_only"
  | "mention_or_smart"
  | "coordinator_first"
  | "broadcast_all"
  | "round_robin";

export interface BotAgentBinding {
  platform: AgentPlatformKind | string;
  executionHostId: string;
  providerId?: string | null;
  defaultModel?: string | null;
  reasoningEffort?: string | null;
  permissionCeiling: "readonly" | "workspace_write" | "execute" | "full" | string;
  isolation: WorkspaceIsolationPolicy | string;
  enabledSkillIds: string[];
  enabledMcpServerIds: string[];
}

export interface GroupMemberSpec {
  botId: string;
  hostEnvId: string;
  roleInGroup: string;
  worktreeBranch?: string | null;
  permissionOverride?: string | null;
  muted: boolean;
}

export interface GroupThreadRecord {
  id: string;
  roomKind: "group" | "dm" | string;
  roomId: string;
  title: string;
  parentThreadId?: string | null;
  forkFromMessageId?: string | null;
  status: string;
  activeDispatchId?: string | null;
  createdAt: number;
  updatedAt: number;
}

export interface BotThreadWorktreeRecord {
  threadId: string;
  botId: string;
  hostEnvId: string;
  agentSessionId?: string | null;
  worktreePath: string;
  gitBranch?: string | null;
  lastCheckpointRef?: string | null;
  updatedAt: number;
}

export interface MessageAttachment {
  id: string;
  kind: string;
  name: string;
  mimeType: string;
  byteSize: number;
  storagePath: string;
  sha256: string;
  lineRange?: [number, number] | null;
}

export interface TurnDispatchRecord {
  operationId: string;
  dispatchId: string;
  threadId: string;
  roundNo: number;
  botId: string;
  hostEnvId: string;
  platform: AgentPlatformKind | string;
  agentSessionId?: string | null;
  worktreePath?: string | null;
  modelUsed?: string | null;
  triggeredByMessageId: string;
  triggeredByActor: string;
  status: string;
  pendingAskId?: string | null;
  fenceToken?: number | null;
  handedOffBotIds: string[];
  tokensIn?: number | null;
  tokensOut?: number | null;
  durationMs?: number | null;
  errorCode?: string | null;
  errorMessage?: string | null;
  createdAt: number;
  finishedAt?: number | null;
}

export interface BotProfile {
  id: string;
  name: string;
  aliases?: string[];
  role: string;
  agent?: BotAgentBinding;
  petId?: string | null;
  defaultProjectId?: string | null;
  defaultAgentDefId?: string | null;
  providerId?: string | null;
  model?: string | null;
  reasoningEffort?: string | null;
  avatarSkin?: string | null;
  autoMemory?: boolean;
  channels: string[];
  enabled: boolean;
  soulMd: string;
  memoryMd: string;
  createdAt: number;
  updatedAt: number;
}

export interface BotGroupRecord {
  id: string;
  name: string;
  topic: string;
  memberBotIds: string[];
  defaultProjectId?: string | null;
  maxRounds: number;
  routingMode: string;
  workspaceRoot?: string | null;
  coordinatorBotId?: string | null;
  members?: GroupMemberSpec[];
  maxParallelBots?: number;
  defaultScaleWorkflowId?: string | null;
  createdAt: number;
  updatedAt: number;
}

export interface BotChatMessageRecord {
  id: string;
  roomKind: "dm" | "group" | string;
  roomId: string;
  senderKind: "user" | "bot" | "system" | string;
  senderId: string;
  senderName: string;
  content: string;
  reasoning?: string | null;
  mentions: string[];
  roundNo: number;
  model?: string | null;
  providerId?: string | null;
  tokensIn?: number | null;
  tokensOut?: number | null;
  dispatchedRef?: string | null;
  threadId?: string | null;
  dispatchId?: string | null;
  operationId?: string | null;
  attachments?: MessageAttachment[];
  inputSource?: string | null;
  createdAt: number;
}

export interface MemoryRevision {
  id: string;
  botId: string;
  timestampMs: number;
  file: string;
  summary: string;
  contentSnippet: string;
  gitCommitOid?: string | null;
}

export interface AutomationRule {
  id: string;
  botId: string;
  name: string;
  schedule: string;
  precheckCmd?: string | null;
  actionKind: string;
  targetProjectId?: string | null;
  enabled: boolean;
  lastRunAt?: number | null;
  lastStatus?: string | null;
  lastOutput?: string | null;
}

export interface AutomationRunLog {
  id: string;
  ruleId: string;
  botId: string;
  status: string;
  output: string;
  ranAt: number;
}

// --- Phase 4: Mesh Outbox & Authority Sync ---

export type OutboxKind = "decide" | "prompt" | "dispatch";

export interface OutboxEntry {
  id: string;
  targetEnvId: string;
  kind: OutboxKind;
  fenceToken?: number | null;
  idempotencyKey: string;
  payloadJson: unknown;
  createdAt: number;
  attempts: number;
  lastError?: string | null;
}

// --- Phase 5: Skills, Zero-Secret MCP, & Plugin AuditLog ---

export interface SkillEntry {
  id: string;
  name: string;
  description: string;
  sourcePath: string;
  version: string;
  syncedTargets: string[];
  driftedTargets?: string[];
}

export type McpTransport = "stdio" | "http_bridge";
export type McpScope = "global" | "project";

export interface McpServerEntry {
  id: string;
  name: string;
  transport: McpTransport;
  commandOrUrl: string;
  hasSecret: boolean;
  scope: McpScope;
  syncedClients: string[];
  enabled: boolean;
  createdAt: number;
}

export interface PluginAuditEntry {
  tsMs: number;
  pluginId: string;
  method: string;
  permission: string;
  outcome: string;
  detail: string;
}
