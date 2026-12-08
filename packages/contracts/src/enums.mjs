/**
 * @fileoverview Canonical frozen enums and constants for Magpie Deck (鹊枢).
 * Zero runtime dependencies; aligned with Blueprint §4.1–§4.4 & §9.1–§9.5.
 */

export const PHASES = Object.freeze(["running", "waiting", "idle", "ended", "unknown"]);

export const SOURCE_KINDS = Object.freeze([
  "events",
  "tap",
  "registry",
  "transcript",
  "mtime",
  "none",
]);

export const UNKNOWN_ROOTS = Object.freeze([
  "no-truth-source",
  "no-evidence",
  "unread",
  "tap-mismatch",
  "decode",
  "seq-gap",
]);

export const RISK_LEVELS = Object.freeze(["low", "medium", "high", "critical"]);

export const RISK_LEVEL_RANK = Object.freeze({
  low: 0,
  medium: 1,
  high: 2,
  critical: 3,
});

export const ASK_KINDS = Object.freeze(["approval", "question", "plan-review"]);

export const DECISION_ACTIONS = Object.freeze(["allow-once", "allow-always", "deny"]);

export const ASK_STATUSES = Object.freeze(["pending", "resolved", "expired"]);

export const ORIGIN_MODES = Object.freeze(["attached-external", "managed-deck"]);

export const PRESENCE_STATES = Object.freeze(["online", "offline"]);

export const COST_QUALITIES = Object.freeze([
  "exact",
  "backfilled",
  "approximate",
  "unknown",
]);

export const USAGE_PERIODS = Object.freeze(["24h", "7d", "30d", "90d"]);

export const QUOTA_SOURCE_KINDS = Object.freeze([
  "local-direct",
  "aggregated-ledger",
  "unknown",
]);

export const PLUGIN_TIERS = Object.freeze(["builtin-worker", "community-sandbox"]);

export const PLUGIN_PERMISSIONS = Object.freeze([
  "sessions:read",
  "sessions:control",
  "approvals:read",
  "approvals:decide",
  "workspace:read",
  "workspace:git-mutate",
  "pty:spawn",
  "network:outbound",
  "pet:stage-control",
  "ui:panel-slot",
]);

export const MCP_TOOL_NAMES = Object.freeze([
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
]);

export const WEARABLE_SURFACES = Object.freeze([
  "vela",
  "harmony",
  "watchos",
  "wear-notify",
]);

export const IM_SURFACES = Object.freeze([
  "wecom",
  "wechat-kf",
  "qq-official",
  "qq-onebot",
  "bilibili-dm",
  "bilibili-danmaku",
]);

export const IM_BINDING_CHANNELS = Object.freeze([
  "wecom",
  "wechat-kf",
  "qq-official",
  "qq-onebot",
  "bilibili-dm",
]);

export const CIRCUIT_BREAKER_SURFACES = Object.freeze([
  ...WEARABLE_SURFACES,
  ...IM_SURFACES,
]);

export const DESKTOP_SURFACES = Object.freeze([
  "desktop-hud",
  "desktop-pet",
  "web-cockpit",
  "mobile-rn",
  "mcp-proxy",
  "cli",
]);

export const ALL_SURFACES = Object.freeze([
  ...WEARABLE_SURFACES,
  ...IM_SURFACES,
  ...DESKTOP_SURFACES,
]);

export const MESH_ROUTE_TYPES = Object.freeze(["tailscale", "mdns", "custom"]);

export const PET_RENDERERS = Object.freeze(["svg-rig", "webm-alpha", "mov-hevc"]);

export const PET_VOCAB_STATES = Object.freeze([
  "idle",
  "working",
  "waiting",
  "collaborate",
  "happy",
  "sleep",
]);

// HUD Settings enums compatible with plugins/magpie-hud/lib/settings.mjs
export const HUD_MODES = Object.freeze(["bar", "notch", "orb", "dock"]);

export const HUD_POSITIONS = Object.freeze([
  "top-center",
  "top-left",
  "top-right",
  "bottom-center",
  "bottom-left",
  "bottom-right",
  "left",
  "right",
  "custom",
]);

export const HUD_THEMES = Object.freeze(["auto", "dark", "light"]);

export const QUOTA_POLARITIES = Object.freeze(["remaining", "used"]);

export const CURRENCIES = Object.freeze(["USD", "CNY"]);

export const WEARABLE_MAX_FRAME_BYTES = 512;

export const UI_SANDBOX_MAX_PAYLOAD_BYTES = 64 * 1024;

export const DEFAULT_ASK_TTL_MS = 600_000;
