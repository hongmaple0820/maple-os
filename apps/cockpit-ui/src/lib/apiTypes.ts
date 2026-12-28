import type {
  AgentDefinitionRecord,
  AgentInstanceRecord,
  AgentPlatformKind,
  ApprovalAsk,
  AutomationRule,
  AutomationRunLog,
  BotAgentBinding,
  BotChatMessageRecord,
  BotGroupRecord,
  BotProfile,
  BotThreadWorktreeRecord,
  ChatToolCall,
  ChatTurnRecord,
  CollabAssignment,
  CollabMessage,
  CollabMode,
  CollabTask,
  ConvergenceStats,
  DecisionGate,
  GroupMemberSpec,
  GroupRoutingMode,
  GroupThreadRecord,
  HudSettings,
  LlmProviderKind,
  LlmProviderRecord,
  McpScope,
  McpServerEntry,
  McpTransport,
  MemoryRevision,
  MessageAttachment,
  ModeTemplate,
  NewTaskInput,
  OutboxEntry,
  PetPackManifest,
  PluginAuditEntry,
  PluginManifest,
  ProjectRecord,
  RunSnapshot,
  SessionTranscriptPayload,
  SkillEntry,
  TurnDispatchRecord,
  UnifiedSession,
  WorkflowRun,
  WorkspaceIsolationPolicy,
} from "../contracts/types";

export interface PluginHealth {
  id: string;
  state: "registered" | "active" | "disabled" | { failed: string };
  memoryBytesEstimate: number;
  lastError?: string;
  manifest: PluginManifest;
}

export interface ScannedSessionItem extends UnifiedSession {
  file?: string;
  reachable: boolean;
  reason: string;
  rule?: string;
  waiting?: {
    kind: string;
    detail?: string;
  };
  mtimeMs: number;
}

export interface StoredMessageItem {
  id: string;
  sessionId: string;
  client: string;
  text: string;
  state: string;
  reason?: string;
  createdAt: number;
}

export interface DaemonStatePayload {
  at: number;
  environmentId: string;
  hostLabel: string;
  total: number;
  running: number;
  byClient: Record<string, number>;
  sessions: ScannedSessionItem[];
  startFolders: Record<string, { folders: string[]; withoutFolder: boolean; app: string }>;
  messages: StoredMessageItem[];
}

export interface NormalizedQuotaWindow {
  name: string;
  percent: number | null;
  amount: number | null;
  limit: number | null;
  left: number | null;
  unit?: string;
  display?: string;
  aside: boolean;
  resetsAt?: string;
  runsOut?: string;
  runsOutAt?: string;
}

export interface LimitNoticeItem {
  key: string;
  provider: string;
  account?: string;
  why: string;
  status?: number;
  error: string;
  at?: string;
  ageMs?: number;
}

export interface ProviderQuotaEntry {
  id: string;
  provider: string;
  name: string;
  plan?: string;
  user?: string;
  readAt?: string;
  drift?: string;
  windows: NormalizedQuotaWindow[];
  limitNotice?: LimitNoticeItem;
}

export interface QuotaRecommendation {
  kind: string;
  provider: string;
  severity: string;
  message: string;
}

export interface UsageSummaryPayload {
  period: string;
  source: string;
  totals: {
    requests: number;
    input: number;
    output: number;
    cacheRead: number;
    cacheWrite: number;
    total: number;
  };
  cost: {
    usd: number | null;
    cacheSavedUsd: number;
    priced: number;
    unpriced: number;
    unpricedModels: [string, number][];
  };
  health: {
    avgLatencyMs: number | null;
    avgTtftMs: number | null;
    errorCount: number;
    errorRate: number | null;
  };
  byProvider: Record<
    string,
    {
      requests: number;
      input: number;
      output: number;
      cacheRead: number;
      cacheWrite: number;
      total: number;
    }
  >;
  byModel: {
    model: string;
    requests: number;
    totalTokens: number;
    costUsd: number | null;
  }[];
}

export interface UsageSeriesBucket {
  tsMs: number;
  label: string;
  requests: number;
  inputTokens: number;
  outputTokens: number;
  totalTokens: number;
  costUsd: number | null;
}

export interface UsageSeriesPayload {
  at?: number;
  period: string;
  buckets: UsageSeriesBucket[];
}

export interface DetectedAgentItem {
  id: string;
  name: string;
  installed: boolean;
  active?: boolean;
  running?: boolean;
  dataDir?: string;
  wslDistro?: string | null;
  scanner?: boolean;
  hostSynced?: boolean;
  executable?: string;
}

export interface InstalledPetPack {
  manifest: PetPackManifest;
  packDir: string;
  assets: string[];
  primaryWebm?: string;
  primaryMov?: string;
}

export interface IntelResetProviderItem {
  provider: string;
  label: string;
  short: string;
  pending: { id: string; title: string; windowText?: string }[];
  latest?: { title: string; confirmTime?: string } | null;
  comparison?: {
    consensus: string;
    note?: string;
    sourcesChecked?: string[];
  };
}

export interface IntelResetsPayload {
  at: number;
  enabled: boolean;
  offline: boolean;
  pendingCount: number;
  agreedCount: number;
  providers: IntelResetProviderItem[];
}

export interface IntelBriefingPayload {
  at: number;
  enabled: boolean;
  offline: boolean;
  fallbackActive: boolean;
  hotTopics: { title: string }[];
  hn: { id: string; title: string; points?: number; url?: string }[];
  hf: { id: string; title: string; upvotes?: number; url?: string }[];
}

export interface IntelDealsPayload {
  at: number;
  enabled: boolean;
  offline: boolean;
  freeCount: number;
  freeModels: { id: string; name: string; contextLength?: number; url?: string }[];
}

export interface PaperPlaneFlight {
  id: string;
  fromPet: string;
  toPet: string;
  summary: string;
  startedAt: number;
  durationMs: number;
  delivered?: boolean;
}

export interface PetActor {
  petId: string;
  client: string;
  displayName: string;
  accentHex: string;
  mood: string;
  emote?: string | null;
  emoteUntil?: number;
  x: number;
  y: number;
  vx: number;
  vy?: number;
  facing?: number;
  sleepManual?: boolean;
  energy?: number;
  happiness?: number;
  affection?: number;
  activeSessionId?: string | null;
  activeProjectPath?: string | null;
  socialPartner?: string | null;
  bubble?: string | null;
  bubbleX: number;
  bubbleUntil: number;
  lastSayAt: number;
  quotaTier?: number | null;
  quotaLabel?: string | null;
  activeToolHint?: string | null;
  ttsHoldUntil?: number;
}

export interface PetInteractPayload {
  petId?: string;
  action: "pet" | "feed" | "sleep" | "wake" | "play" | "summon" | "dismiss";
  targetPetId?: string;
  client?: string;
  lang?: string;
}

export interface PetMovePayload {
  petId: string;
  x: number;
  y: number;
  vx?: number;
  vy?: number;
}

export interface PetStageState {
  focusShield: boolean;
  pets: PetActor[];
  activePlanes: PaperPlaneFlight[];
}

export interface MeshRouteItem {
  type: "tailscale" | "mdns" | "relay" | "custom";
  url: string;
  latencyMs?: number;
}

export interface MeshPeerRecord {
  environmentId: string;
  hostLabel: string;
  publicKeyHex: string;
  tlsPinSha256: string;
  routes: MeshRouteItem[];
  trustHash: string;
  lastSeenAt: number;
  createdAt: number;
}

export interface PeerNodeSnapshotSummary {
  environmentId: string;
  hostLabel: string;
  at: number;
  quotas?: unknown;
  epoch?: number;
  seq?: number;
  authorityRole?: string;
}

export interface RemotePeerStatusItem {
  peer: MeshPeerRecord;
  connected: boolean;
  latencyMs?: number;
  snapshot?: PeerNodeSnapshotSummary;
  lastError?: string;
}

export interface RelayHostStatusItem {
  configured: boolean;
  connected: boolean;
  url?: string;
  mailboxId?: string;
  activeE2eeSessions: number;
  reconnectAttempts: number;
  lastConnectedAt?: number;
  lastError?: string;
}

export interface MeshStatusPayload {
  at: number;
  environmentId: string;
  hostLabel: string;
  publicKeyHex: string;
  tlsPinSha256: string;
  meshPort: number;
  discovery: {
    tailscaleInstalled: boolean;
    tailscaleOnline: boolean;
    tailscaleSelfIps: string[];
    tailscaleDnsName?: string;
    localLanIps: string[];
    mdnsDiscoveredPeers?: string[];
    routes: MeshRouteItem[];
  };
  peers: RemotePeerStatusItem[];
  relayHost?: RelayHostStatusItem;
}

export interface MeshPairQrPayload {
  ok: boolean;
  uri: string;
  qrSvg: string;
}

export interface WearableFramePayload {
  at: number;
  qMinKnown: number | null;
  bytes: number;
  frameJson: string;
  frame: {
    v: number;
    ts: number;
    busy: number;
    qMin: number;
    ask?: { id: string; ft: number; nd: string; ag: string; rk: number; sm: string };
  };
  tier1Notifications: {
    askId: string;
    fenceToken: number;
    channelTier: string;
    title: string;
    body: string;
    highRiskBlocked: boolean;
    allowPresetReplies: string[];
    denyPresetReplies: string[];
  }[];
}

export interface HudSnapshotPayload {
  at: number;
  state: DaemonStatePayload;
  quotas: {
    clients: unknown[];
    providers: ProviderQuotaEntry[];
    limitNotices: LimitNoticeItem[];
    at?: number;
  };
  tokens: UsageSummaryPayload;
  channel: {
    channel: unknown;
    asks: unknown[];
  };
  settings: HudSettings;
  recommendations: {
    recommendations: QuotaRecommendation[];
  };
  agents: {
    at: number;
    agents: DetectedAgentItem[];
  };
  asks: ApprovalAsk[];
  pets: PetStageState | null;
  meshPeers?: RemotePeerStatusItem[];
}

export interface TreeEntryItem {
  path: string;
  isDir: boolean;
  size: number;
}

export interface DiffLineItem {
  kind: "hunk" | "add" | "del" | "ctx";
  text: string;
}

export interface DiffFileItem {
  path: string;
  status: string;
  additions: number;
  deletions: number;
  lines: DiffLineItem[];
}

export interface WorktreeItem {
  slug: string;
  path: string;
  branch: string;
  head: string;
}

export interface CheckpointItem {
  gitRef: string;
  commit: string;
  sessionId: string;
  seq: number;
  message: string;
  createdAt: string;
}

export interface PtySessionItem {
  id: string;
  cwd: string;
  shell: string;
  cols: number;
  rows: number;
  bufferedBytes: number;
  totalWritten: number;
  alive: boolean;
}

export interface WorkbenchStatusPayload {
  at: number;
  active: boolean;
  memoryBytes: number;
  ptys: PtySessionItem[];
}

export interface LaunchedCliProcessItem {
  pid: number;
  client: string;
  binary: string;
  cwd: string;
}

export interface ImStatusSnapshotItem {
  wecomConfigured: boolean;
  wecomAgentId: number;
  onebotWsUrl: string;
  onebotTokenConfigured: boolean;
  onebotConnected: boolean;
  qqOfficialConnected: boolean;
  feishuConfigured?: boolean;
  dingtalkConfigured?: boolean;
  bilibiliRoomId: number;
  bilibiliLiveConnected: boolean;
  bilibiliDmExperimentalNotice: string;
  blockedGroupCommands: number;
  blockedHighRiskApprovals: number;
  danmakuPetEvents: number;
  bindingsCount: number;
}

export interface ImPublicConfigView {
  wecomCorpId: string;
  wecomAgentId: number;
  wecomTokenConfigured: boolean;
  wecomEncodingAesKeyConfigured: boolean;
  wecomCorpSecretConfigured: boolean;
  wecomApiBase?: string;
  onebotWsUrl: string;
  onebotTokenConfigured: boolean;
  qqOfficialTokenConfigured: boolean;
  qqOfficialApiBase?: string;
  feishuWebhookUrl?: string;
  feishuSecretConfigured?: boolean;
  feishuVerificationTokenConfigured?: boolean;
  feishuWebhookPath?: string;
  dingtalkWebhookUrl?: string;
  dingtalkSecretConfigured?: boolean;
  dingtalkWebhookPath?: string;
  bilibiliRoomId: number;
  bilibiliDmEnabled: boolean;
  wecomWebhookPath: string;
}

export interface ImBindingItem {
  bindingId: string;
  channel: string;
  externalUid: string;
  displayName: string;
  canDecide: boolean;
  boundAt: number;
}

export interface ImStatusPayload {
  at: number;
  status: ImStatusSnapshotItem;
  config: ImPublicConfigView;
  bindings: ImBindingItem[];
}

export interface ImBindCodePayload {
  ok: boolean;
  challenge: {
    code: string;
    channel?: string;
    createdAt: number;
    expiresAt: number;
  };
}

export interface ImConfigUpdate {
  wecomCorpId?: string;
  wecomAgentId?: number;
  wecomToken?: string;
  wecomEncodingAesKey?: string;
  wecomCorpSecret?: string;
  wecomApiBase?: string;
  onebotWsUrl?: string;
  onebotAccessToken?: string;
  qqOfficialToken?: string;
  qqOfficialApiBase?: string;
  feishuWebhookUrl?: string;
  feishuWebhookSecret?: string;
  feishuVerificationToken?: string;
  dingtalkWebhookUrl?: string;
  dingtalkWebhookSecret?: string;
  bilibiliRoomId?: number;
  bilibiliDmEnabled?: boolean;
}

export interface HealthPayload {
  ok: boolean;
  version: string;
  environmentId: string;
  hostLabel: string;
  at: number;
}

export interface ProjectCreatePayload {
  name: string;
  rootPath: string;
  repoKind?: string;
  defaultBranch?: string;
  rulesPath?: string;
  budgetUsd?: number | null;
}

export interface AgentDefinitionCreatePayload {
  id?: string;
  projectId?: string;
  name: string;
  role: string;
  runtimeId: string;
  model?: string | null;
  reasoningEffort?: string | null;
  systemNotes?: string;
  petSkin?: string;
  toolPolicyJson?: string;
  isTemplate?: boolean;
}

export interface AgentInstanceSpawnPayload {
  definitionId?: string;
  projectId?: string;
  client: string;
  cwd: string;
  prompt: string;
  resumeSessionId?: string;
  model?: string | null;
  reasoningEffort?: string | null;
}

export interface RuntimeCapabilities {
  canSpawnManaged: boolean;
  canResumeSession: boolean;
  supportsStructuredChat: boolean;
  supportsBidirectionalAsk: boolean;
  supportsModelPassthrough: boolean;
  supportsReasoningEffort: boolean;
  truthSource: string;
  limitations?: string[];
}

export interface InstalledRuntimeInfo {
  id: string;
  label: string;
  kind: "cli" | "llm" | "mcp";
  installed: boolean;
  binaryPath?: string | null;
  defaultModel?: string | null;
  models: string[];
  capabilities?: RuntimeCapabilities;
}

export interface LlmProviderUpsertPayload {
  id?: string;
  name: string;
  kind: LlmProviderKind | string;
  baseUrl: string;
  apiKey?: string;
  defaultModel: string;
  models?: string[];
  enabled?: boolean;
}

export interface ModelCatalogGroup {
  runtime: string;
  label: string;
  kind: "cli" | "llm";
  providerId?: string | null;
  installed: boolean;
  models: string[];
}

export interface CreateSessionPayload {
  title?: string;
  projectPath?: string;
  worktreePath?: string;
  runtime: string;
  providerId?: string;
  model?: string;
  reasoningEffort?: string;
  initialPrompt?: string;
}

export interface SessionChatPayload {
  text: string;
  model?: string;
  reasoningEffort?: string;
  providerId?: string;
  attachments?: string[];
}

export interface SessionModelPayload {
  model?: string | null;
  reasoningEffort?: string | null;
  providerId?: string | null;
}

export interface SupervisedLogResponse {
  ok: boolean;
  instanceId: string;
  status: string;
  exitCode?: number | null;
  offset: number;
  nextOffset: number;
  truncated: boolean;
  chunk: string;
}

export interface SessionSearchResponse {
  at: number;
  total: number;
  activeCount: number;
  sessions: ScannedSessionItem[];
}

export interface SessionSearchParams {
  q?: string;
  projectPath?: string;
  activeOnly?: boolean;
  limit?: number;
  offset?: number;
}

export interface CreateCollabRunPayload {
  projectId: string;
  objective: string;
  mode: CollabMode;
  maxConcurrency?: number;
  maxDepth?: number;
  useWorktree?: boolean;
  defaultRuntime?: string;
  defaultProviderId?: string;
  defaultModel?: string;
  maxRounds?: number;
  tasks?: NewTaskInput[];
}

export interface CreateCollabTaskPayload {
  title: string;
  specMd: string;
  role: string;
  deps?: string[];
  parentTaskId?: string;
  runtimeId?: string;
  providerId?: string;
  model?: string;
  requiresGate?: boolean;
}

export interface DispatchCollabPayload {
  instanceId?: string;
  worktreePath?: string;
}

export interface PostCollabMessagePayload {
  fromActor: string;
  toTarget: string;
  kind?: string;
  body: string;
}

export interface OpenCollabGatePayload {
  taskId: string;
  title: string;
  summary: string;
  riskLevel?: string;
}

export interface DecideCollabGatePayload {
  fenceToken: number;
  approved: boolean;
  note?: string;
}

export interface UpsertBotPayload {
  id?: string;
  name: string;
  aliases?: string[];
  role: string;
  agent?: Partial<BotAgentBinding>;
  agentPlatform?: string;
  petId?: string | null;
  defaultProjectId?: string | null;
  defaultAgentDefId?: string | null;
  providerId?: string | null;
  model?: string | null;
  reasoningEffort?: string | null;
  avatarSkin?: string | null;
  autoMemory?: boolean;
  channels?: string[];
  enabled?: boolean;
  soulMd?: string;
  memoryMd?: string;
}

export interface UpsertBotGroupPayload {
  id?: string;
  name: string;
  topic?: string;
  memberBotIds: string[];
  defaultProjectId?: string | null;
  workspaceRoot?: string | null;
  coordinatorBotId?: string | null;
  members?: GroupMemberSpec[];
  maxRounds?: number;
  maxParallelBots?: number;
  routingMode?: string;
  defaultScaleWorkflowId?: string | null;
}

export interface BotChatSendPayload {
  text: string;
  providerId?: string;
  model?: string;
  threadId?: string;
  attachments?: MessageAttachment[];
  inputSource?: string;
}

export interface ForkBotThreadPayload {
  title?: string;
  fromMessageId?: string;
}

export interface UpsertThreadWorktreePayload {
  botId: string;
  hostEnvId?: string;
  agentSessionId?: string | null;
  worktreePath: string;
  gitBranch?: string | null;
  lastCheckpointRef?: string | null;
}

export interface BotDispatchPayload {
  targetKind: "session" | "collab";
  title?: string;
  prompt: string;
  projectId?: string;
  runtime?: string;
  providerId?: string;
  model?: string;
  mode?: string;
  autoStart?: boolean;
  messageId?: string;
}

export interface ImPushTextPayload {
  channel: "wecom" | "qq-onebot" | "qq-official" | "feishu" | "dingtalk" | string;
  toUser: string;
  text: string;
}

export interface ImPushAskPayload {
  channel: "wecom" | "qq-onebot" | "qq-official" | "feishu" | "dingtalk" | string;
  toUser: string;
  askId: string;
}

export interface CreateAutomationPayload {
  id?: string;
  botId: string;
  name: string;
  schedule: string;
  precheckCmd?: string | null;
  actionKind: string;
  targetProjectId?: string | null;
  enabled?: boolean;
}

export interface CreateMcpServerPayload {
  name: string;
  transport: McpTransport;
  commandOrUrl: string;
  secret?: string;
  scope?: McpScope;
  syncedClients?: string[];
}

export type GatewayPermissionLevel = "readonly" | "workspace_write" | "execute" | "full";

export interface GatewayPolicy {
  enabled: boolean;
  activeLevel: GatewayPermissionLevel;
  maxLevel: GatewayPermissionLevel;
  allowInChatSwitch: boolean;
  autoApproveLowRisk: boolean;
  workspaceRoots: string[];
  updatedAt: number;
}

export interface GatewayPolicyUpdatePayload {
  enabled?: boolean;
  activeLevel?: GatewayPermissionLevel;
  maxLevel?: GatewayPermissionLevel;
  allowInChatSwitch?: boolean;
  autoApproveLowRisk?: boolean;
  workspaceRoots?: string[];
}

export interface GatewayStatusPayload {
  at: number;
  enabled: boolean;
  mode: string;
  protocolVersion: string;
  mcpEndpoint: string;
  environmentId: string;
  hostName: string;
  policy: GatewayPolicy;
  activeMcpSessions: number;
  scopedClientsCount?: number;
  activeScopedClientsCount?: number;
  exposedToolCount: number;
  totalBuiltinTools: number;
  activeSessionsCount: number;
  pendingApprovalsCount: number;
  pairedPeersCount: number;
}

export type GatewayToolProfile = "all" | "core" | "coding" | "ops" | "workflows";

export interface GatewayClientRecord {
  clientId: string;
  name: string;
  tokenPrefix: string;
  maxLevel: GatewayPermissionLevel | string;
  activeLevel: GatewayPermissionLevel | string;
  toolProfile: GatewayToolProfile | string;
  allowedWorkspaces: string[];
  disabledTools: string[];
  revoked: boolean;
  expiresAt?: number | null;
  lastUsedAt?: number | null;
  requestCount: number;
  createdAt: number;
  updatedAt: number;
}

export interface CreateGatewayClientPayload {
  name: string;
  maxLevel?: GatewayPermissionLevel;
  activeLevel?: GatewayPermissionLevel;
  toolProfile?: GatewayToolProfile;
  allowedWorkspaces?: string[];
  disabledTools?: string[];
  ttlSecs?: number;
  expiresAt?: number;
}

export interface UpdateGatewayClientPayload {
  name?: string;
  maxLevel?: GatewayPermissionLevel;
  activeLevel?: GatewayPermissionLevel;
  toolProfile?: GatewayToolProfile;
  allowedWorkspaces?: string[];
  disabledTools?: string[];
  revoked?: boolean;
  expiresAt?: number;
}

export interface GatewayClientTokenResponse {
  ok: boolean;
  client: GatewayClientRecord | null;
  bearerToken: string;
}

export interface GatewayToolDescriptor {
  name: string;
  description: string;
  requiredLevel: GatewayPermissionLevel;
  riskLevel: "low" | "medium" | "high" | "critical";
  allowedNow: boolean;
  requiresApproval: boolean;
  inputSchema?: Record<string, unknown>;
}

export interface GatewayToolInvocationRecord {
  id: string;
  sessionId?: string | null;
  clientId?: string | null;
  toolName: string;
  argsJson: string;
  requiredLevel: string;
  riskLevel: "low" | "medium" | "high" | "critical";
  status: "awaiting_approval" | "running" | "completed" | "failed" | "denied" | string;
  askId?: string | null;
  fenceToken?: number | null;
  turnId?: string | null;
  resultText?: string | null;
  errorText?: string | null;
  createdAt: number;
  updatedAt: number;
}

export interface GatewayToolCallPayload {
  toolName: string;
  arguments?: Record<string, unknown>;
  sessionId?: string;
  clientId?: string;
  summary?: string;
  forceApproval?: boolean;
}

export interface GatewayToolCallOutcome {
  ok: boolean;
  status: string;
  requiresApproval: boolean;
  invocation: GatewayToolInvocationRecord;
  ask?: ApprovalAsk | null;
}

export interface FileTreeEntry {
  path: string;
  name: string;
  isDir: boolean;
  size: number;
  ext?: string | null;
}

export interface FilePreviewPayload {
  path: string;
  name: string;
  kind: "markdown" | "json" | "code" | "text" | "image" | "pdf" | "audio" | "video" | "binary" | string;
  mimeType: string;
  language?: string | null;
  sizeBytes: number;
  truncated: boolean;
  lineCount?: number | null;
  content?: string | null;
  dataUrl?: string | null;
  note?: string | null;
}

export interface CoreWorkflowStep {
  key: string;
  title: string;
  titleZh: string;
  role: string;
  specMd: string;
  deps: string[];
  requiresGate: boolean;
  gateStages: string[];
}

export interface CoreWorkflowDefinition {
  id: string;
  name: string;
  nameZh: string;
  category: string;
  description: string;
  descriptionZh: string;
  collabMode: CollabMode;
  scalePresetRef: string;
  governanceGates: string[];
  defaultUseWorktree: boolean;
  defaultMaxConcurrency: number;
  steps: CoreWorkflowStep[];
}

export interface ScaleAdapterStatus {
  at: number;
  available: boolean;
  invocationKind: string;
  cliPath?: string | null;
  version?: string | null;
  commit?: string | null;
  presetCount?: number | null;
  error?: string | null;
}

export interface WorkflowEvidenceRecord {
  id: string;
  runId?: string | null;
  workflowId?: string | null;
  source: string;
  gate: string;
  status: string;
  passed: boolean;
  summary: string;
  detailsJson?: string | null;
  createdAt: number;
}

export interface WorkflowRunRecord {
  runId: string;
  workflowId: string;
  workflowName: string;
  projectId: string;
  objective: string;
  requiredGates: string[];
  status: "running" | "awaiting_gates" | "completed" | "failed" | "cancelled" | string;
  currentStageKey?: string | null;
  evidencePassedCount: number;
  evidenceTotalCount: number;
  createdAt: number;
  updatedAt: number;
  completedAt?: number | null;
}

export interface GateCheckItem {
  gate: string;
  status: "passed" | "failed" | "missing" | string;
  latestEvidenceId?: string | null;
  summary?: string | null;
  updatedAt?: number | null;
}

export interface WorkflowGateVerification {
  runId: string;
  workflowId: string;
  allPassed: boolean;
  passedGates: string[];
  failedGates: string[];
  missingGates: string[];
  pendingDecisionGates: number;
  items: GateCheckItem[];
}

export interface WorkflowRunDetailResponse {
  ok: boolean;
  at: number;
  run: WorkflowRunRecord;
  verification: WorkflowGateVerification;
  snapshot?: RunSnapshot | null;
  evidence: WorkflowEvidenceRecord[];
}

export interface RecordWorkflowEvidencePayload {
  runId?: string;
  workflowId?: string;
  gate: string;
  status: string;
  passed: boolean;
  summary: string;
  details?: Record<string, unknown>;
}

export interface AdvanceWorkflowRunPayload {
  targetStatus?: "completed" | "running" | "awaiting_gates" | "cancelled" | "failed" | string;
  stageKey?: string;
  note?: string;
}

export interface AdvanceWorkflowRunOutcome {
  ok: boolean;
  blocked: boolean;
  code?: string;
  error?: string;
  run?: WorkflowRunRecord;
  verification?: WorkflowGateVerification;
  acceptanceEvidence?: WorkflowEvidenceRecord | null;
}

export interface LaunchWorkflowPayload {
  workflowId: string;
  objective: string;
  projectId?: string;
  defaultRuntime?: string;
  defaultProviderId?: string;
  defaultModel?: string;
  useWorktree?: boolean;
  autoStart?: boolean;
  runScaleGateCheck?: boolean;
}

export type DeviceTaskAction =
  | "capture_ui_tree"
  | "list_apps"
  | "get_notifications"
  | "launch_app"
  | "open_deeplink"
  | "execute_action"
  | "read_clipboard"
  | "write_clipboard";

export interface DeviceTaskDispatchPayload {
  action: DeviceTaskAction;
  params?: Record<string, unknown>;
  summary?: string;
  timeoutMs?: number;
}

export interface DeviceTaskRpcOutcome {
  requestId: string;
  ok: boolean;
  status: "completed" | "denied" | "failed" | "unsupported" | string;
  code?: string | null;
  result?: Record<string, unknown> | null;
  error?: string | null;
}

export interface DeviceTaskDispatchResponse {
  ok: boolean;
  outcome: DeviceTaskRpcOutcome;
}

export interface PetAgentBindingRecord {
  petId: string;
  displayName: string;
  personaPrompt: string;
  agentDefinitionId?: string | null;
  runtimeClient: string;
  providerId?: string | null;
  model?: string | null;
  sessionId?: string | null;
  projectId?: string | null;
  voiceLang: string;
  voiceName?: string | null;
  voiceRate: number;
  autoSpeak: boolean;
  continuousVoice: boolean;
  updatedAt: number;
}

export interface UpsertPetBindingPayload {
  petId: string;
  displayName?: string;
  personaPrompt?: string;
  agentDefinitionId?: string | null;
  runtimeClient?: string;
  providerId?: string | null;
  model?: string | null;
  sessionId?: string | null;
  projectId?: string | null;
  voiceLang?: string;
  voiceName?: string | null;
  voiceRate?: number;
  autoSpeak?: boolean;
  continuousVoice?: boolean;
  summonToStage?: boolean;
}

export interface PetConversationTurnRecord {
  id: string;
  petId: string;
  role: "user" | "assistant" | "system" | string;
  content: string;
  source: "text" | "voice" | string;
  dispatchedSessionId?: string | null;
  model?: string | null;
  createdAt: number;
}

export interface PetConversePayload {
  text: string;
  source?: "text" | "voice";
  dispatchToSession?: boolean;
  sessionIdOverride?: string;
}

export interface PetConverseResponse {
  ok: boolean;
  mode: "llm" | "dispatched-session" | "live-telemetry" | "no-llm-configured" | "unmapped-session" | string;
  userTurn: PetConversationTurnRecord;
  replyTurn: PetConversationTurnRecord;
  speakText: string;
  stage?: PetStageState | null;
  dispatchedMessage?: { id: string; state: string; client: string };
}

export interface VoiceWakeEvent {
  at: number;
  petId: string;
  chord: string;
  source: string;
}

export interface MapleGatewaySkillMeta {
  id: string;
  name: string;
  nameZh: string;
  summary: string;
  summaryZh: string;
  mcpTools: string[];
  minPermissionLevel: GatewayPermissionLevel | string;
  version: string;
}

export interface MapleGatewaySkillDocument extends MapleGatewaySkillMeta {
  markdown: string;
}

export interface GatewaySkillsListPayload {
  at: number;
  count: number;
  mcpEndpoint: string;
  defaultTargetDirs: string[];
  skills: MapleGatewaySkillMeta[];
}

export interface GatewaySkillsInstallPayload {
  targetDirs?: string[];
  skillIds?: string[];
}

export interface GatewaySkillsInstallResponse {
  ok: boolean;
  count: number;
  installed: string[];
}

export type VoiceSttProvider = "whisper-cli" | "openai-compatible" | "browser";
export type VoiceTtsProvider = "openai-compatible" | "piper-cli" | "browser";

export interface VoiceBackendConfig {
  sttProvider: VoiceSttProvider | string;
  whisperBinPath: string;
  whisperModelPath: string;
  whisperLanguage: string;
  whisperUseGpu: boolean;
  sttBaseUrl: string;
  sttModel: string;
  sttApiKeyConfigured: boolean;

  ttsProvider: VoiceTtsProvider | string;
  ttsBaseUrl: string;
  ttsModel: string;
  ttsVoice: string;
  ttsSpeed: number;
  ttsApiKeyConfigured: boolean;
  piperBinPath: string;
  piperModelPath: string;

  vadSilenceMs: number;
  vadThreshold: number;
}

export interface VoiceBackendConfigUpdate {
  sttProvider?: VoiceSttProvider | string;
  whisperBinPath?: string;
  whisperModelPath?: string;
  whisperLanguage?: string;
  whisperUseGpu?: boolean;
  sttBaseUrl?: string;
  sttModel?: string;
  sttApiKey?: string;
  clearSttApiKey?: boolean;

  ttsProvider?: VoiceTtsProvider | string;
  ttsBaseUrl?: string;
  ttsModel?: string;
  ttsVoice?: string;
  ttsSpeed?: number;
  ttsApiKey?: string;
  clearTtsApiKey?: boolean;
  piperBinPath?: string;
  piperModelPath?: string;

  vadSilenceMs?: number;
  vadThreshold?: number;
}

export interface VoiceBackendCapabilities {
  sttProvider: string;
  ttsProvider: string;
  whisperCliFound: boolean;
  whisperCliPath?: string | null;
  whisperModelExists: boolean;
  whisperReady: boolean;
  openaiSttReady: boolean;
  activeSttReady: boolean;

  piperCliFound: boolean;
  piperCliPath?: string | null;
  piperModelExists: boolean;
  piperReady: boolean;
  openaiTtsReady: boolean;
  activeTtsReady: boolean;

  notes: string[];
}

export interface VoiceBackendConfigResponse {
  ok?: boolean;
  at: number;
  config: VoiceBackendConfig;
  capabilities: VoiceBackendCapabilities;
}

export interface VoiceSttOutcome {
  ok: boolean;
  text: string;
  provider: string;
  durationMs: number;
  model?: string | null;
}

export interface SessionAttachmentRecord {
  id: string;
  sessionId: string;
  name: string;
  path: string;
  kind: string;
  mimeType: string;
  byteSize: number;
  createdAt: number;
}

export interface SessionLineageInfo {
  parentSessionId?: string | null;
  forkFromTurnId?: string | null;
  archived: boolean;
}

export interface SessionTranscriptResponse {
  ok: boolean;
  transcript: SessionTranscriptPayload;
  lineage?: SessionLineageInfo | null;
  attachments?: SessionAttachmentRecord[];
}

export interface UpdateSessionPayload {
  title?: string;
  projectPath?: string;
  worktreePath?: string;
  archived?: boolean;
}

export interface ForkSessionPayload {
  title?: string;
  fromTurnId?: string;
  worktreePath?: string;
  model?: string;
  providerId?: string;
}

export interface ForkSessionResponse {
  ok: boolean;
  session: UnifiedSession;
  parentSessionId: string;
  copiedTurns: number;
  copiedAttachments: number;
  lineage?: SessionLineageInfo | null;
}

export interface AddSessionAttachmentPayload {
  name: string;
  path?: string;
  contentBase64?: string;
  mimeType?: string;
  kind?: string;
}

// --- Stage 3: MCP Federation, SEP-1865 MCP Apps (ui://), Memloom L0-L3, Compat Bridge ---

export interface SanitizedFederatedServer {
  id: string;
  name: string;
  source: string;
  transport: string;
  command: string;
  argsPreview: string[];
  cwd: string;
  envKeyCount: number;
  mounted: boolean;
  prefix: string;
  toolCount: number;
  uiResourceCount: number;
}

export interface FederatedToolDescriptor {
  serverId: string;
  prefix: string;
  rawName: string;
  fullName: string;
  description: string;
  inputSchema: Record<string, unknown>;
}

export interface FederatedUiResource {
  serverId: string;
  uri: string;
  name: string;
  description: string;
  mimeType: string;
}

export interface MountedServerSummary {
  serverId: string;
  name: string;
  prefix: string;
  toolCount: number;
  uiResources: FederatedUiResource[];
  tools: FederatedToolDescriptor[];
}

export interface FederationDiscoverPayload {
  at: number;
  discoveredCount: number;
  mountedCount: number;
  servers: SanitizedFederatedServer[];
  mounted: MountedServerSummary[];
  uiResources: FederatedUiResource[];
}

export interface MemloomAntiRotIssue {
  memorySnippet: string;
  missingAnchor: string;
}

export interface MemloomStatusReport {
  detected: boolean;
  rootDir: string | null;
  mcpScriptPath: string | null;
  l0Count: number;
  l1Count: number;
  l2VaultDocs: number;
  l3ArchivedDocs: number;
  totalRuntimeEntries: number;
  antiRotHealthyAnchors: number;
  antiRotStaleAnchors: number;
  antiRotIssues: MemloomAntiRotIssue[];
}

export interface MemloomItemView {
  tier: string;
  source: string;
  target: string;
  importance: string;
  pinned: boolean;
  content: string;
  updatedAt: string;
  score: number;
}

export interface EsmProviderChannel {
  exportName: string;
  providerId: string;
  name: string;
  apiBase: string | null;
  modelCount: number;
  sampleModels: string[];
  authMethods: string[];
}

export interface EsmPluginInspection {
  pluginDir: string;
  packageName: string;
  version: string;
  exportCount: number;
  channels: EsmProviderChannel[];
  warnings: string[];
}

export interface DshAgentPackStatus {
  daemonOnline: boolean;
  daemonUrl: string;
  stdioBridgePath: string | null;
  detectedPlugins: string[];
}

export interface ExternalPluginHookRule {
  pluginId: string;
  format: string;
  event: string;
  matcher: string;
  action: string;
  reason: string;
}

export interface ExternalManifestInfo {
  pluginId: string;
  name: string;
  version: string;
  format: string;
  rootDir: string;
  hookRules: ExternalPluginHookRule[];
  hasMcpConfig: boolean;
}

// --- Stage 4: Freefall + WinNative Safe Computer-Use Engine ---

export type ComputerUseMode = "dry-run" | "background" | "drive" | "guide";

export interface DesktopWindowRect {
  left: number;
  top: number;
  right: number;
  bottom: number;
  width: number;
  height: number;
}

export interface DesktopWindowInfo {
  hwnd: number;
  pid: number;
  title: string;
  className: string;
  rect: DesktopWindowRect;
  foreground: boolean;
  minimized: boolean;
}

export interface SixClockMetrics {
  observeMs: number;
  parseMs: number;
  dispatchMs: number;
  totalMs: number;
}

export interface GuideOverlayAnnotation {
  id: string;
  x: number;
  y: number;
  hint: string;
  mode: ComputerUseMode;
  createdAt: number;
}

export interface ComputerUseAuditEntry {
  id: string;
  at: number;
  actorId: string;
  mode: ComputerUseMode;
  targetHwnd?: number | null;
  targetPid?: number | null;
  rawCommand?: string | null;
  action: Record<string, unknown>;
  executedOsInput: boolean;
  ok: boolean;
  code: string;
  message: string;
  clocks: SixClockMetrics;
}

export interface ComputerUseStatus {
  mode: ComputerUseMode;
  emergencyStopActive: boolean;
  emergencyStopReason?: string | null;
  emergencyStopAt?: number | null;
  leaseHeld: boolean;
  leaseHolder?: string | null;
  platformBackend: string;
  lastGuide?: GuideOverlayAnnotation | null;
  auditCount: number;
  recentAudits: ComputerUseAuditEntry[];
}

export type KernelInboxPriority = "followup" | "steer";

export interface KernelInboxMessage {
  id: string;
  content: string;
  priority: KernelInboxPriority;
  sourceId?: string;
  createdAt: number;
}

export interface KernelInboxListResponse {
  ok: boolean;
  at: number;
  sessionId: string;
  count: number;
  messages: KernelInboxMessage[];
}

export interface KernelInboxEnqueuePayload {
  content: string;
  priority?: KernelInboxPriority;
  sourceId?: string;
}

export interface KernelInboxEnqueueResponse {
  ok: boolean;
  sessionId: string;
  delivered: boolean;
  deduplicated: boolean;
  message: KernelInboxMessage;
}

export type KernelAttentionKind = "approval" | "question" | "failed" | "completed";

export type KernelAttentionStatus = "pending" | "acked" | "resolved" | "dismissed";

export interface KernelAttentionEntry {
  id: string;
  sessionId: string;
  sourceId: string;
  kind: KernelAttentionKind;
  status: KernelAttentionStatus;
  title: string;
  summary: string;
  payloadJson: unknown;
  resolutionJson?: unknown;
  outboxId?: string;
  revision: number;
  createdAt: number;
  updatedAt: number;
  ackedAt?: number;
  resolvedAt?: number;
}

export interface KernelAttentionListQuery {
  sessionId?: string;
  includeSettled?: boolean;
  afterUpdatedAt?: number;
}

export interface KernelAttentionListResponse {
  ok: boolean;
  at: number;
  pendingCount: number;
  count: number;
  entries: KernelAttentionEntry[];
}

export interface KernelAttentionRecordPayload {
  sessionId: string;
  sourceId: string;
  kind: KernelAttentionKind;
  title: string;
  summary: string;
  payloadJson?: unknown;
  outboxId?: string;
}

export interface KernelAttentionRecordResponse {
  ok: boolean;
  deduplicated: boolean;
  entry: KernelAttentionEntry;
}

export interface KernelAttentionEntryResponse {
  ok: boolean;
  entry: KernelAttentionEntry;
}

export interface KernelAttentionResolvePayload {
  resolution?: unknown;
  expectedRevision?: number;
}

export interface KernelAttentionRevisionPayload {
  expectedRevision?: number;
}

export type {
  AgentDefinitionRecord,
  AgentInstanceRecord,
  AgentPlatformKind,
  ApprovalAsk,
  AutomationRule,
  AutomationRunLog,
  BotAgentBinding,
  BotChatMessageRecord,
  BotGroupRecord,
  BotProfile,
  BotThreadWorktreeRecord,
  ChatToolCall,
  ChatTurnRecord,
  CollabAssignment,
  CollabMessage,
  CollabMode,
  CollabTask,
  ConvergenceStats,
  DecisionGate,
  GroupMemberSpec,
  GroupRoutingMode,
  GroupThreadRecord,
  HudSettings,
  LlmProviderKind,
  LlmProviderRecord,
  McpScope,
  McpServerEntry,
  McpTransport,
  MemoryRevision,
  MessageAttachment,
  ModeTemplate,
  NewTaskInput,
  OutboxEntry,
  PluginAuditEntry,
  ProjectRecord,
  TurnDispatchRecord,
  WorkspaceIsolationPolicy,
  RunSnapshot,
  SessionTranscriptPayload,
  SkillEntry,
  WorkflowRun,
};
