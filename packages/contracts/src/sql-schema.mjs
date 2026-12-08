/**
 * @fileoverview SQLite WAL DDL for Magpie Deck (Blueprint §9.1).
 * 5 core tables + 3 indexes.
 */

export const SQLITE_TABLES = Object.freeze([
  "mesh_peers",
  "sessions",
  "approval_asks",
  "usage_ledger",
  "im_bindings",
]);

export const SQLITE_INDEXES = Object.freeze([
  "idx_sessions_phase",
  "idx_asks_pending",
  "idx_usage_time",
]);

export const SQLITE_PRAGMAS_SQL = `PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA foreign_keys = ON;`;

export const SQLITE_SCHEMA_DDL = `PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA foreign_keys = ON;

-- 1. 本机与已配对对等设备节点表
CREATE TABLE IF NOT EXISTS mesh_peers (
  environment_id TEXT PRIMARY KEY,
  host_label     TEXT NOT NULL,
  public_key_hex TEXT NOT NULL,
  routes_json    TEXT NOT NULL, -- JSON: [{ type: "tailscale"|"mdns"|"custom", url: "wss://...", latencyMs: 12 }]
  trust_hash     TEXT NOT NULL, -- 路由集合变更时强制重算并吊销旧会话信任
  last_seen_at   INTEGER NOT NULL,
  created_at     INTEGER NOT NULL
);

-- 2. 会话投影表（仅由 EventSink 单事务写入）
CREATE TABLE IF NOT EXISTS sessions (
  session_id     TEXT PRIMARY KEY,
  environment_id TEXT NOT NULL,
  client         TEXT NOT NULL,
  origin_mode    TEXT NOT NULL CHECK (origin_mode IN ('attached-external', 'managed-deck')),
  title          TEXT NOT NULL,
  project_path   TEXT NOT NULL,
  worktree_path  TEXT,
  phase          TEXT NOT NULL CHECK (phase IN ('running', 'waiting', 'idle', 'ended', 'unknown')),
  source_kind    TEXT NOT NULL CHECK (source_kind IN ('events', 'tap', 'registry', 'transcript', 'mtime', 'none')),
  verified       INTEGER NOT NULL CHECK (verified IN (0, 1)),
  unknown_reason TEXT,
  last_seq       INTEGER NOT NULL DEFAULT 0,
  updated_at     INTEGER NOT NULL
);

-- 3. 跨端幂等审批与问题队列
CREATE TABLE IF NOT EXISTS approval_asks (
  ask_id         TEXT PRIMARY KEY,
  session_id     TEXT NOT NULL REFERENCES sessions(session_id) ON DELETE CASCADE,
  environment_id TEXT NOT NULL,
  kind           TEXT NOT NULL CHECK (kind IN ('approval', 'question', 'plan-review')),
  fence_token    INTEGER NOT NULL,
  tool_name      TEXT NOT NULL,
  summary        TEXT NOT NULL,
  raw_args       TEXT NOT NULL,
  risk_level     TEXT NOT NULL CHECK (risk_level IN ('low', 'medium', 'high', 'critical')),
  status         TEXT NOT NULL CHECK (status IN ('pending', 'resolved', 'expired')),
  decision_json  TEXT,          -- { action: "allow-once"|"allow-always"|"deny", bySurface: "vela"|"rn"|"wecom", actorId: "..." }
  created_at     INTEGER NOT NULL,
  expires_at     INTEGER NOT NULL,
  resolved_at    INTEGER
);

-- 4. 不可变 Token 与价格快照台账（按事件发生时刻锁定价格）
CREATE TABLE IF NOT EXISTS usage_ledger (
  entry_id       TEXT PRIMARY KEY,
  session_id     TEXT NOT NULL,
  provider       TEXT NOT NULL,
  model          TEXT NOT NULL,
  tokens_in      INTEGER NOT NULL DEFAULT 0,
  tokens_out     INTEGER NOT NULL DEFAULT 0,
  cache_read     INTEGER NOT NULL DEFAULT 0,
  cache_write    INTEGER NOT NULL DEFAULT 0,
  cost_usd       REAL,
  cost_quality   TEXT NOT NULL CHECK (cost_quality IN ('exact', 'backfilled', 'approximate', 'unknown')),
  price_snap_at  TEXT,
  observed_at    INTEGER NOT NULL
);

-- 5. IM 渠道强绑定白名单（防群聊/弹幕指令注入）
CREATE TABLE IF NOT EXISTS im_bindings (
  binding_id     TEXT PRIMARY KEY,
  channel        TEXT NOT NULL CHECK (channel IN ('wecom', 'wechat-kf', 'qq-official', 'qq-onebot', 'bilibili-dm')),
  external_uid   TEXT NOT NULL,
  display_name   TEXT NOT NULL,
  can_decide     INTEGER NOT NULL DEFAULT 1,
  bound_at       INTEGER NOT NULL,
  UNIQUE(channel, external_uid)
);

CREATE INDEX IF NOT EXISTS idx_sessions_phase ON sessions(phase, updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_asks_pending ON approval_asks(status, expires_at);
CREATE INDEX IF NOT EXISTS idx_usage_time ON usage_ledger(observed_at DESC, provider);`;
