import type {
  ApprovalAsk,
  HudSettings,
  PetPackManifest,
  PluginManifest,
  UnifiedSession,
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
}

export interface PetActor {
  petId: string;
  client: string;
  displayName: string;
  accentHex: string;
  mood: string;
  emote?: string;
  x: number;
  y: number;
  vx: number;
  bubble?: string;
  bubbleX: number;
  bubbleUntil: number;
  lastSayAt: number;
}

export interface PetStageState {
  focusShield: boolean;
  pets: PetActor[];
  activePlanes: PaperPlaneFlight[];
}

export interface MeshRouteItem {
  type: "tailscale" | "mdns" | "custom";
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

export interface RemotePeerStatusItem {
  peer: MeshPeerRecord;
  connected: boolean;
  latencyMs?: number;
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
    routes: MeshRouteItem[];
  };
  peers: RemotePeerStatusItem[];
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
  onebotWsUrl: string;
  onebotTokenConfigured: boolean;
  qqOfficialTokenConfigured: boolean;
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
  onebotWsUrl?: string;
  onebotAccessToken?: string;
  qqOfficialToken?: string;
  bilibiliRoomId?: number;
  bilibiliDmEnabled?: boolean;
}

export type { ApprovalAsk, HudSettings };
