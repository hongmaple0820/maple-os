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
  | { cmd: "request_focus_for_input"; reason: "reply-box" | "search" }
  | { cmd: "restore_previous_foreground" }
  | { cmd: "jump_to_session"; sessionId: string; client: string; projectPath: string; pid?: number }
  | { cmd: "set_click_through_lock"; locked: boolean }
  | { cmd: "set_hide_from_capture"; hidden: boolean };

export type TauriToStageMsg =
  | { evt: "hotkey_decision"; slot: number; action: DecisionAction }
  | { evt: "focus_shield_state"; active: boolean; reason: "fullscreen" | "typing-burst" | "none" }
  | { evt: "cursor_hover_state"; hoveredRectId: string | null; modifierUnlockHeld: boolean }
  | { evt: "foreground_screen_luma"; avgLuma: number };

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

export type HudMode = "bar" | "notch" | "orb" | "dock";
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
  };
  updates: {
    autoCheck: boolean;
    mode: "notify" | "auto" | string;
    checkIntervalHours: number;
    useMirror: "auto" | "cn" | "official" | string;
    ignoredVersion: string;
  };
}
