use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use magpie_contracts::approvals::{
    validate_approval_decision, ApprovalAsk, AskKind, AskStatus, DecisionError, DecisionRequest,
    RiskLevel,
};
use magpie_contracts::domain::{
    AgentDefinitionRecord, AgentInstanceRecord, AgentPlatformKind, BotChatMessageRecord,
    BotGroupRecord, BotThreadWorktreeRecord, ChatToolCall, ChatTurnRecord, EventEnvelope,
    GroupMemberSpec, GroupThreadRecord, LlmProviderRecord, MessageAttachment, ProjectRecord,
    TurnDispatchRecord,
};
use magpie_contracts::honesty::{enforce_honesty, OriginMode, SessionPhase, SessionSource, SourceKind, UnifiedSession};
use magpie_contracts::mesh::{MeshPeer, MeshRoute};
use magpie_contracts::settings::HudSettings;
use magpie_usage::ledger::{
    period_ms, CostSummary, GatewayHealth, ModelUsageItem, TokenTotals, UsageLedgerEntry,
    UsageSummary,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

pub type SessionOverrideRow = (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImBindingRow {
    pub binding_id: String,
    pub channel: String,
    pub external_uid: String,
    pub display_name: String,
    pub can_decide: bool,
    pub bound_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredMessage {
    pub id: String,
    pub session_id: String,
    pub client: String,
    pub text: String,
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub created_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SessionAttachmentRecord {
    pub id: String,
    pub session_id: String,
    pub name: String,
    pub path: String,
    pub kind: String,
    pub mime_type: String,
    pub byte_size: u64,
    pub created_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SessionLineageInfo {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fork_from_turn_id: Option<String>,
    #[serde(default)]
    pub archived: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GatewayToolInvocationRecord {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    pub tool_name: String,
    pub args_json: String,
    pub required_level: String,
    pub risk_level: RiskLevel,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ask_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fence_token: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_text: Option<String>,
    pub created_at: u64,
    pub updated_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowEvidenceRecord {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow_id: Option<String>,
    pub source: String,
    pub gate: String,
    pub status: String,
    pub passed: bool,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details_json: Option<String>,
    pub created_at: u64,
}

/// Persistent multi-stage SCALE workflow run ledger (MVP-3).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRunRecord {
    pub run_id: String,
    pub workflow_id: String,
    pub workflow_name: String,
    pub project_id: String,
    pub objective: String,
    #[serde(default)]
    pub required_gates: Vec<String>,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_stage_key: Option<String>,
    #[serde(default)]
    pub evidence_passed_count: usize,
    #[serde(default)]
    pub evidence_total_count: usize,
    pub created_at: u64,
    pub updated_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<u64>,
}

/// External Agent MCP Gateway scoped client record (MVP-3).
/// Plaintext bearer tokens are NEVER stored in SQLite; only SHA-256 `token_hash` is persisted.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GatewayClientRecord {
    pub client_id: String,
    pub name: String,
    pub token_prefix: String,
    pub max_level: String,
    pub active_level: String,
    pub tool_profile: String,
    #[serde(default)]
    pub allowed_workspaces: Vec<String>,
    #[serde(default)]
    pub disabled_tools: Vec<String>,
    #[serde(default)]
    pub revoked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_used_at: Option<u64>,
    #[serde(default)]
    pub request_count: u64,
    pub created_at: u64,
    pub updated_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PetAgentBindingRecord {
    pub pet_id: String,
    pub display_name: String,
    pub persona_prompt: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_definition_id: Option<String>,
    pub runtime_client: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    pub voice_lang: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice_name: Option<String>,
    pub voice_rate: f64,
    pub auto_speak: bool,
    pub continuous_voice: bool,
    pub updated_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PetConversationTurnRecord {
    pub id: String,
    pub pet_id: String,
    pub role: String,
    pub content: String,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dispatched_session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub created_at: u64,
}

/// Thread-safe SQLite WAL storage backing sessions, monotonic approval fences, settings, and messages.
pub struct Storage {
    conn: Mutex<Connection>,
}

impl Storage {
    pub fn open(db_path: &Path) -> Result<Self, String> {
        if let Some(parent) = db_path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create db dir failed: {e}"))?;
        }
        let conn = Connection::open(db_path).map_err(|e| format!("open sqlite failed: {e}"))?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 5000;

             CREATE TABLE IF NOT EXISTS mesh_peers (
               environment_id TEXT PRIMARY KEY,
               host_label     TEXT NOT NULL,
               public_key_hex TEXT NOT NULL,
               tls_pin_sha256 TEXT NOT NULL,
               routes_json    TEXT NOT NULL,
               trust_hash     TEXT NOT NULL,
               last_seen_at   INTEGER NOT NULL,
               created_at     INTEGER NOT NULL
             );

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

             CREATE TABLE IF NOT EXISTS approval_asks (
               ask_id         TEXT PRIMARY KEY,
               session_id     TEXT NOT NULL,
               environment_id TEXT NOT NULL,
               kind           TEXT NOT NULL CHECK (kind IN ('approval', 'question', 'plan-review')),
               fence_token    INTEGER NOT NULL,
               tool_name      TEXT NOT NULL,
               summary        TEXT NOT NULL,
               raw_args       TEXT NOT NULL,
               risk_level     TEXT NOT NULL CHECK (risk_level IN ('low', 'medium', 'high', 'critical')),
               status         TEXT NOT NULL CHECK (status IN ('pending', 'resolved', 'expired')),
               decision_json  TEXT,
               created_at     INTEGER NOT NULL,
               expires_at     INTEGER NOT NULL,
               resolved_at    INTEGER
             );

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

             CREATE TABLE IF NOT EXISTS im_bindings (
               binding_id     TEXT PRIMARY KEY,
               channel        TEXT NOT NULL CHECK (channel IN ('wecom', 'wechat-kf', 'qq-official', 'qq-onebot', 'feishu', 'dingtalk', 'bilibili-dm')),
               external_uid   TEXT NOT NULL,
               display_name   TEXT NOT NULL,
               can_decide     INTEGER NOT NULL DEFAULT 1,
               bound_at       INTEGER NOT NULL,
               UNIQUE(channel, external_uid)
             );

             CREATE TABLE IF NOT EXISTS messages (
               id             TEXT PRIMARY KEY,
               session_id     TEXT NOT NULL,
               client         TEXT NOT NULL,
               text           TEXT NOT NULL,
               state          TEXT NOT NULL,
               reason         TEXT,
               created_at     INTEGER NOT NULL
             );

             CREATE TABLE IF NOT EXISTS settings_kv (
               key            TEXT PRIMARY KEY,
               value_json     TEXT NOT NULL
             );

             CREATE TABLE IF NOT EXISTS plugin_states (
               plugin_id      TEXT PRIMARY KEY,
               enabled        INTEGER NOT NULL CHECK (enabled IN (0, 1))
             );

             CREATE TABLE IF NOT EXISTS meta_counters (
               name           TEXT PRIMARY KEY,
               val            INTEGER NOT NULL
             );

             CREATE TABLE IF NOT EXISTS projects (
               id             TEXT PRIMARY KEY,
               name           TEXT NOT NULL,
               root_path      TEXT NOT NULL,
               repo_kind      TEXT NOT NULL DEFAULT 'folder',
               default_branch TEXT,
               rules_path     TEXT,
               budget_usd     REAL,
               created_at     INTEGER NOT NULL,
               updated_at     INTEGER NOT NULL
             );

             CREATE TABLE IF NOT EXISTS agent_definitions (
               id               TEXT PRIMARY KEY,
               project_id       TEXT,
               name             TEXT NOT NULL,
               role             TEXT NOT NULL,
               runtime_id       TEXT NOT NULL,
               system_notes     TEXT NOT NULL DEFAULT '',
               pet_skin         TEXT NOT NULL DEFAULT 'pip',
               tool_policy_json TEXT NOT NULL DEFAULT '{}',
               is_template      INTEGER NOT NULL DEFAULT 0,
               created_at       INTEGER NOT NULL,
               updated_at       INTEGER NOT NULL
             );

             CREATE TABLE IF NOT EXISTS agent_instances (
               id                TEXT PRIMARY KEY,
               definition_id     TEXT,
               project_id        TEXT,
               device_id         TEXT NOT NULL,
               client            TEXT NOT NULL,
               worktree_path     TEXT NOT NULL,
               pid               INTEGER,
               pty_id            TEXT,
               status            TEXT NOT NULL,
               exit_code         INTEGER,
               started_at        INTEGER NOT NULL,
               updated_at        INTEGER NOT NULL,
               last_heartbeat_at INTEGER NOT NULL
             );

             CREATE TABLE IF NOT EXISTS events (
               seq             INTEGER PRIMARY KEY AUTOINCREMENT,
               event_id        TEXT NOT NULL UNIQUE,
               host_id         TEXT NOT NULL,
               topic           TEXT NOT NULL,
               entity_id       TEXT,
               payload_json    TEXT NOT NULL,
               idempotency_key TEXT,
               created_at      INTEGER NOT NULL
             );

             CREATE UNIQUE INDEX IF NOT EXISTS idx_events_idemp
               ON events (host_id, idempotency_key)
               WHERE idempotency_key IS NOT NULL;

             CREATE TABLE IF NOT EXISTS llm_providers (
               id            TEXT PRIMARY KEY,
               name          TEXT NOT NULL,
               kind          TEXT NOT NULL CHECK (kind IN ('openai', 'anthropic')),
               base_url      TEXT NOT NULL,
               api_key_enc   TEXT NOT NULL DEFAULT '',
               default_model TEXT NOT NULL,
               models_json   TEXT NOT NULL DEFAULT '[]',
               enabled       INTEGER NOT NULL DEFAULT 1,
               created_at    INTEGER NOT NULL,
               updated_at    INTEGER NOT NULL
             );

             CREATE TABLE IF NOT EXISTS chat_messages (
               id              TEXT PRIMARY KEY,
               session_id      TEXT NOT NULL,
               role            TEXT NOT NULL CHECK (role IN ('user', 'assistant', 'system', 'tool')),
               content         TEXT NOT NULL,
               reasoning       TEXT,
               tool_calls_json TEXT NOT NULL DEFAULT '[]',
               model           TEXT,
               provider_id     TEXT,
               tokens_in       INTEGER,
               tokens_out      INTEGER,
               created_at      INTEGER NOT NULL
             );

             CREATE INDEX IF NOT EXISTS idx_chat_messages_session
               ON chat_messages (session_id, created_at);

             CREATE TABLE IF NOT EXISTS session_overrides (
               session_id       TEXT PRIMARY KEY,
               model            TEXT,
               reasoning_effort TEXT,
               provider_id      TEXT,
               instance_id      TEXT,
               pty_id           TEXT,
               updated_at       INTEGER NOT NULL
             );

             CREATE TABLE IF NOT EXISTS bot_groups (
               id                 TEXT PRIMARY KEY,
               name               TEXT NOT NULL,
               topic              TEXT NOT NULL,
               member_bot_ids_json TEXT NOT NULL,
               default_project_id TEXT,
               max_rounds         INTEGER NOT NULL DEFAULT 4,
               routing_mode       TEXT NOT NULL DEFAULT 'mention-or-auto',
               created_at         INTEGER NOT NULL,
               updated_at         INTEGER NOT NULL
             );

             CREATE TABLE IF NOT EXISTS bot_chat_messages (
               id             TEXT PRIMARY KEY,
               room_kind      TEXT NOT NULL,
               room_id        TEXT NOT NULL,
               sender_kind    TEXT NOT NULL,
               sender_id      TEXT NOT NULL,
               sender_name    TEXT NOT NULL,
               content        TEXT NOT NULL,
               reasoning      TEXT,
               mentions_json  TEXT NOT NULL DEFAULT '[]',
               round_no       INTEGER NOT NULL DEFAULT 0,
               model          TEXT,
               provider_id    TEXT,
               tokens_in      INTEGER,
               tokens_out     INTEGER,
               dispatched_ref TEXT,
               created_at     INTEGER NOT NULL
             );

             CREATE INDEX IF NOT EXISTS idx_bot_chat_room
               ON bot_chat_messages (room_kind, room_id, created_at);

             CREATE TABLE IF NOT EXISTS gateway_tool_invocations (
               id             TEXT PRIMARY KEY,
               session_id     TEXT,
               client_id      TEXT,
               tool_name      TEXT NOT NULL,
               args_json      TEXT NOT NULL,
               required_level TEXT NOT NULL,
               risk_level     TEXT NOT NULL CHECK (risk_level IN ('low', 'medium', 'high', 'critical')),
               status         TEXT NOT NULL CHECK (status IN ('awaiting_approval', 'running', 'completed', 'failed', 'denied')),
               ask_id         TEXT,
               fence_token    INTEGER,
               turn_id        TEXT,
               result_text    TEXT,
               error_text     TEXT,
               created_at     INTEGER NOT NULL,
               updated_at     INTEGER NOT NULL
             );

             CREATE INDEX IF NOT EXISTS idx_gateway_tool_invocations_ask
               ON gateway_tool_invocations (ask_id);

             CREATE INDEX IF NOT EXISTS idx_gateway_tool_invocations_session
               ON gateway_tool_invocations (session_id, created_at);

             CREATE TABLE IF NOT EXISTS workflow_evidence (
               id           TEXT PRIMARY KEY,
               run_id       TEXT,
               workflow_id  TEXT,
               source       TEXT NOT NULL,
               gate         TEXT NOT NULL,
               status       TEXT NOT NULL,
               passed       INTEGER NOT NULL CHECK (passed IN (0, 1)),
               summary      TEXT NOT NULL,
               details_json TEXT,
               created_at   INTEGER NOT NULL
             );

             CREATE INDEX IF NOT EXISTS idx_workflow_evidence_run
               ON workflow_evidence (run_id, created_at);

             CREATE TABLE IF NOT EXISTS workflow_runs (
               run_id                 TEXT PRIMARY KEY,
               workflow_id            TEXT NOT NULL,
               workflow_name          TEXT NOT NULL,
               project_id             TEXT NOT NULL,
               objective              TEXT NOT NULL,
               required_gates_json    TEXT NOT NULL DEFAULT '[]',
               status                 TEXT NOT NULL DEFAULT 'running',
               current_stage_key      TEXT,
               evidence_passed_count  INTEGER NOT NULL DEFAULT 0,
               evidence_total_count   INTEGER NOT NULL DEFAULT 0,
               created_at             INTEGER NOT NULL,
               updated_at             INTEGER NOT NULL,
               completed_at           INTEGER
             );

             CREATE INDEX IF NOT EXISTS idx_workflow_runs_status
               ON workflow_runs (status, updated_at DESC);

             CREATE TABLE IF NOT EXISTS gateway_clients (
               client_id               TEXT PRIMARY KEY,
               name                    TEXT NOT NULL,
               token_hash              TEXT NOT NULL UNIQUE,
               token_prefix            TEXT NOT NULL,
               max_level               TEXT NOT NULL DEFAULT 'workspace_write',
               active_level            TEXT NOT NULL DEFAULT 'readonly',
               tool_profile            TEXT NOT NULL DEFAULT 'core',
               allowed_workspaces_json TEXT NOT NULL DEFAULT '[]',
               disabled_tools_json     TEXT NOT NULL DEFAULT '[]',
               revoked                 INTEGER NOT NULL DEFAULT 0,
               expires_at              INTEGER,
               last_used_at            INTEGER,
               request_count           INTEGER NOT NULL DEFAULT 0,
               created_at              INTEGER NOT NULL,
               updated_at              INTEGER NOT NULL
             );

             CREATE UNIQUE INDEX IF NOT EXISTS idx_gateway_clients_token_hash
               ON gateway_clients (token_hash);

             CREATE TABLE IF NOT EXISTS pet_agent_bindings (
               pet_id              TEXT PRIMARY KEY,
               display_name        TEXT NOT NULL,
               persona_prompt      TEXT NOT NULL DEFAULT '',
               agent_definition_id TEXT,
               runtime_client      TEXT NOT NULL DEFAULT 'pip',
               provider_id         TEXT,
               model               TEXT,
               session_id          TEXT,
               project_id          TEXT,
               voice_lang          TEXT NOT NULL DEFAULT 'zh-CN',
               voice_name          TEXT,
               voice_rate          REAL NOT NULL DEFAULT 1.0,
               auto_speak          INTEGER NOT NULL DEFAULT 1,
               continuous_voice    INTEGER NOT NULL DEFAULT 0,
               updated_at          INTEGER NOT NULL
             );

             CREATE TABLE IF NOT EXISTS pet_conversations (
               id                    TEXT PRIMARY KEY,
               pet_id                TEXT NOT NULL,
               role                  TEXT NOT NULL CHECK (role IN ('user', 'assistant', 'system')),
               content               TEXT NOT NULL,
               source                TEXT NOT NULL DEFAULT 'text',
               dispatched_session_id TEXT,
               model                 TEXT,
               created_at            INTEGER NOT NULL
             );

             CREATE INDEX IF NOT EXISTS idx_pet_conversations_pet
               ON pet_conversations (pet_id, created_at);

             CREATE TABLE IF NOT EXISTS session_attachments (
               id           TEXT PRIMARY KEY,
               session_id   TEXT NOT NULL,
               name         TEXT NOT NULL,
               path         TEXT NOT NULL,
               kind         TEXT NOT NULL DEFAULT 'file',
               mime_type    TEXT NOT NULL DEFAULT 'application/octet-stream',
               byte_size    INTEGER NOT NULL DEFAULT 0,
               created_at   INTEGER NOT NULL
             );

              CREATE INDEX IF NOT EXISTS idx_session_attachments_session
                ON session_attachments (session_id, created_at);

              CREATE TABLE IF NOT EXISTS bot_threads (
                id                   TEXT PRIMARY KEY,
                room_kind            TEXT NOT NULL,
                room_id              TEXT NOT NULL,
                title                TEXT NOT NULL,
                parent_thread_id     TEXT,
                fork_from_message_id TEXT,
                status               TEXT NOT NULL DEFAULT 'active',
                active_dispatch_id   TEXT,
                created_at           INTEGER NOT NULL,
                updated_at           INTEGER NOT NULL
              );

              CREATE INDEX IF NOT EXISTS idx_bot_threads_room
                ON bot_threads (room_kind, room_id, updated_at DESC);

              CREATE TABLE IF NOT EXISTS bot_thread_worktrees (
                thread_id           TEXT NOT NULL,
                bot_id              TEXT NOT NULL,
                host_env_id         TEXT NOT NULL DEFAULT 'local',
                agent_session_id    TEXT,
                worktree_path       TEXT NOT NULL,
                git_branch          TEXT,
                last_checkpoint_ref TEXT,
                updated_at          INTEGER NOT NULL,
                PRIMARY KEY (thread_id, bot_id)
              );

              CREATE TABLE IF NOT EXISTS bot_turn_dispatches (
                operation_id            TEXT PRIMARY KEY,
                dispatch_id             TEXT NOT NULL,
                thread_id               TEXT NOT NULL,
                round_no                INTEGER NOT NULL DEFAULT 1,
                bot_id                  TEXT NOT NULL,
                host_env_id             TEXT NOT NULL DEFAULT 'local',
                platform                TEXT NOT NULL DEFAULT 'open_ai_compat',
                agent_session_id        TEXT,
                worktree_path           TEXT,
                model_used              TEXT,
                triggered_by_message_id TEXT NOT NULL,
                triggered_by_actor      TEXT NOT NULL,
                status                  TEXT NOT NULL,
                pending_ask_id          TEXT,
                fence_token             INTEGER,
                handed_off_bot_ids_json TEXT NOT NULL DEFAULT '[]',
                tokens_in               INTEGER,
                tokens_out              INTEGER,
                duration_ms             INTEGER,
                error_code              TEXT,
                error_message           TEXT,
                created_at              INTEGER NOT NULL,
                finished_at             INTEGER
              );

              CREATE INDEX IF NOT EXISTS idx_bot_turn_dispatches_dispatch
                ON bot_turn_dispatches (dispatch_id, round_no);

              CREATE INDEX IF NOT EXISTS idx_bot_turn_dispatches_bot
                ON bot_turn_dispatches (bot_id, status);

              CREATE INDEX IF NOT EXISTS idx_bot_turn_dispatches_ask
                ON bot_turn_dispatches (pending_ask_id);

              CREATE VIRTUAL TABLE IF NOT EXISTS sessions_fts USING fts5(
               session_id UNINDEXED,
               title,
               client,
               project_path
             );",
        )
        .map_err(|e| format!("init schema failed: {e}"))?;

        Self::ensure_usage_ledger_columns(&conn)?;
        Self::ensure_campaign1_columns(&conn)?;
        Self::ensure_mvp2_bot_workspace_columns(&conn)?;
        Self::ensure_im_bindings_channels(&conn)?;
        Self::seed_starter_agent_templates(&conn)?;

        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn ensure_im_bindings_channels(conn: &Connection) -> Result<(), String> {
        let ddl: Option<String> = conn
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = 'im_bindings'",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| format!("inspect im_bindings schema failed: {e}"))?;
        let Some(sql) = ddl else {
            return Ok(());
        };
        if sql.contains("'feishu'") && sql.contains("'dingtalk'") {
            return Ok(());
        }
        conn.execute_batch(
            "BEGIN IMMEDIATE;
             CREATE TABLE im_bindings_v2 (
               binding_id     TEXT PRIMARY KEY,
               channel        TEXT NOT NULL CHECK (channel IN ('wecom', 'wechat-kf', 'qq-official', 'qq-onebot', 'feishu', 'dingtalk', 'bilibili-dm')),
               external_uid   TEXT NOT NULL,
               display_name   TEXT NOT NULL,
               can_decide     INTEGER NOT NULL DEFAULT 1,
               bound_at       INTEGER NOT NULL,
               UNIQUE(channel, external_uid)
             );
             INSERT INTO im_bindings_v2 (binding_id, channel, external_uid, display_name, can_decide, bound_at)
               SELECT binding_id, channel, external_uid, display_name, can_decide, bound_at FROM im_bindings;
             DROP TABLE im_bindings;
             ALTER TABLE im_bindings_v2 RENAME TO im_bindings;
             COMMIT;",
        )
        .map_err(|e| format!("migrate im_bindings channels failed: {e}"))?;
        Ok(())
    }

    /// Monotonically increments and returns the next global `fenceToken`.
    pub fn next_fence_token(&self) -> Result<u64, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.execute(
            "INSERT INTO meta_counters (name, val) VALUES ('fence_token', 1)
             ON CONFLICT(name) DO UPDATE SET val = val + 1",
            [],
        )
        .map_err(|e| e.to_string())?;
        let val: i64 = conn
            .query_row(
                "SELECT val FROM meta_counters WHERE name = 'fence_token'",
                [],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        Ok(val.max(1) as u64)
    }

    pub fn upsert_session(&self, session: &UnifiedSession) -> Result<(), String> {
        let honest = enforce_honesty(session.clone());
        let phase_str = serde_json::to_value(honest.phase)
            .map_err(|e| e.to_string())?
            .as_str()
            .unwrap_or("unknown")
            .to_string();
        let source_str = serde_json::to_value(honest.source.kind)
            .map_err(|e| e.to_string())?
            .as_str()
            .unwrap_or("none")
            .to_string();
        let origin_str = serde_json::to_value(honest.origin_mode)
            .map_err(|e| e.to_string())?
            .as_str()
            .unwrap_or("attached-external")
            .to_string();
        let unknown_reason = honest.unknown.as_ref().map(|u| u.reason.as_str());

        let mut conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let tx = conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT INTO sessions (
                session_id, environment_id, client, origin_mode, title, project_path, worktree_path,
                phase, source_kind, verified, unknown_reason, last_seq, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
             ON CONFLICT(session_id) DO UPDATE SET
                environment_id = excluded.environment_id,
                client = excluded.client,
                origin_mode = excluded.origin_mode,
                title = excluded.title,
                project_path = excluded.project_path,
                worktree_path = excluded.worktree_path,
                phase = excluded.phase,
                source_kind = excluded.source_kind,
                verified = excluded.verified,
                unknown_reason = excluded.unknown_reason,
                last_seq = excluded.last_seq,
                updated_at = excluded.updated_at",
            params![
                honest.id,
                honest.environment_id,
                honest.client,
                origin_str,
                honest.title,
                honest.project_path,
                honest.worktree_path,
                phase_str,
                source_str,
                if honest.source.verified { 1 } else { 0 },
                unknown_reason,
                honest.last_seq as i64,
                honest.updated_at as i64
            ],
        )
        .map_err(|e| e.to_string())?;
        tx.execute(
            "DELETE FROM sessions_fts WHERE session_id = ?1",
            [&honest.id],
        )
        .map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT INTO sessions_fts (session_id, title, client, project_path) VALUES (?1, ?2, ?3, ?4)",
            params![honest.id, honest.title, honest.client, honest.project_path],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn create_ask(&self, ask: &ApprovalAsk) -> Result<(), String> {
        let kind_str = match ask.kind {
            AskKind::Approval => "approval",
            AskKind::Question => "question",
            AskKind::PlanReview => "plan-review",
        };
        let risk_str = match ask.risk_level {
            RiskLevel::Low => "low",
            RiskLevel::Medium => "medium",
            RiskLevel::High => "high",
            RiskLevel::Critical => "critical",
        };
        let status_str = match ask.status {
            AskStatus::Pending => "pending",
            AskStatus::Resolved => "resolved",
            AskStatus::Expired => "expired",
        };
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.execute(
            "INSERT OR IGNORE INTO approval_asks (
                ask_id, session_id, environment_id, kind, fence_token, tool_name, summary, raw_args,
                risk_level, status, decision_json, created_at, expires_at, resolved_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, NULL, ?11, ?12, ?13)",
            params![
                ask.ask_id,
                ask.session_id,
                ask.environment_id,
                kind_str,
                ask.fence_token as i64,
                ask.tool_name,
                ask.summary,
                ask.raw_args,
                risk_str,
                status_str,
                ask.created_at as i64,
                ask.expires_at as i64,
                ask.resolved_at.map(|v| v as i64)
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn get_ask(&self, ask_id: &str) -> Result<Option<ApprovalAsk>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        Self::get_ask_with_conn(&conn, ask_id)
    }

    fn get_ask_with_conn(conn: &Connection, ask_id: &str) -> Result<Option<ApprovalAsk>, String> {
        conn.query_row(
            "SELECT ask_id, session_id, environment_id, kind, fence_token, tool_name, summary,
                    raw_args, risk_level, status, created_at, expires_at, resolved_at
             FROM approval_asks WHERE ask_id = ?1",
            [ask_id],
            Self::row_to_ask,
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    fn row_to_ask(r: &rusqlite::Row<'_>) -> rusqlite::Result<ApprovalAsk> {
        let kind_s: String = r.get(3)?;
        let risk_s: String = r.get(8)?;
        let status_s: String = r.get(9)?;
        let kind = match kind_s.as_str() {
            "question" => AskKind::Question,
            "plan-review" => AskKind::PlanReview,
            _ => AskKind::Approval,
        };
        let risk_level = match risk_s.as_str() {
            "medium" => RiskLevel::Medium,
            "high" => RiskLevel::High,
            "critical" => RiskLevel::Critical,
            _ => RiskLevel::Low,
        };
        let status = match status_s.as_str() {
            "resolved" => AskStatus::Resolved,
            "expired" => AskStatus::Expired,
            _ => AskStatus::Pending,
        };
        Ok(ApprovalAsk {
            ask_id: r.get(0)?,
            session_id: r.get(1)?,
            environment_id: r.get(2)?,
            kind,
            fence_token: r.get::<_, i64>(4)?.max(0) as u64,
            tool_name: r.get(5)?,
            summary: r.get(6)?,
            raw_args: r.get(7)?,
            risk_level,
            status,
            created_at: r.get::<_, i64>(10)?.max(0) as u64,
            expires_at: r.get::<_, i64>(11)?.max(0) as u64,
            resolved_at: r.get::<_, Option<i64>>(12)?.map(|v| v.max(0) as u64),
        })
    }

    pub fn list_pending_asks(&self) -> Result<Vec<ApprovalAsk>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT ask_id, session_id, environment_id, kind, fence_token, tool_name, summary,
                        raw_args, risk_level, status, created_at, expires_at, resolved_at
                 FROM approval_asks WHERE status = 'pending' ORDER BY created_at ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], Self::row_to_ask)
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn expire_stale_asks(&self, now_ms: u64) -> Result<usize, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.execute(
            "UPDATE approval_asks SET status = 'expired' WHERE status = 'pending' AND expires_at <= ?1",
            [now_ms as i64],
        )
        .map_err(|e| e.to_string())
    }

    /// Atomically validates `fenceToken` + high-risk circuit breakers and resolves a pending ask.
    pub fn resolve_ask_atomic(
        &self,
        req: &DecisionRequest,
        now_ms: u64,
    ) -> Result<ApprovalAsk, DecisionError> {
        let mut conn = self.conn.lock().map_err(|_| DecisionError::InvalidAnswer {
            reason: "db lock poisoned".to_string(),
        })?;
        let tx = conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|e| DecisionError::InvalidAnswer {
                reason: e.to_string(),
            })?;

        let Some(mut ask) = Self::get_ask_with_conn(&tx, &req.ask_id).map_err(|e| {
            DecisionError::InvalidAnswer { reason: e }
        })? else {
            return Err(DecisionError::AskNotFound {
                ask_id: req.ask_id.clone(),
            });
        };

        validate_approval_decision(&ask, req)?;

        let decision_json = serde_json::to_string(req).map_err(|e| DecisionError::InvalidAnswer {
            reason: e.to_string(),
        })?;
        let updated = tx
            .execute(
                "UPDATE approval_asks SET status = 'resolved', decision_json = ?1, resolved_at = ?2
                 WHERE ask_id = ?3 AND status = 'pending' AND fence_token = ?4",
                params![decision_json, now_ms as i64, req.ask_id, req.fence_token as i64],
            )
            .map_err(|e| DecisionError::InvalidAnswer {
                reason: e.to_string(),
            })?;
        if updated == 0 {
            return Err(DecisionError::FenceConflict {
                expected: ask.fence_token,
                got: req.fence_token,
            });
        }
        tx.commit().map_err(|e| DecisionError::InvalidAnswer {
            reason: e.to_string(),
        })?;

        ask.status = AskStatus::Resolved;
        ask.resolved_at = Some(now_ms);
        Ok(ask)
    }

    pub fn save_settings(&self, settings: &HudSettings) -> Result<(), String> {
        let json = serde_json::to_string(settings).map_err(|e| e.to_string())?;
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.execute(
            "INSERT INTO settings_kv (key, value_json) VALUES ('hud_settings', ?1)
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json",
            [json],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn load_settings(&self) -> Result<Option<HudSettings>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let raw: Option<String> = conn
            .query_row(
                "SELECT value_json FROM settings_kv WHERE key = 'hud_settings'",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        match raw {
            Some(s) => serde_json::from_str::<HudSettings>(&s)
                .map(Some)
                .map_err(|e| e.to_string()),
            None => Ok(None),
        }
    }

    pub fn save_message(&self, msg: &StoredMessage) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.execute(
            "INSERT INTO messages (id, session_id, client, text, state, reason, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET state = excluded.state, reason = excluded.reason",
            params![
                msg.id,
                msg.session_id,
                msg.client,
                msg.text,
                msg.state,
                msg.reason,
                msg.created_at as i64
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn get_message(&self, id: &str) -> Result<Option<StoredMessage>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.query_row(
            "SELECT id, session_id, client, text, state, reason, created_at FROM messages WHERE id = ?1",
            [id],
            |r| {
                Ok(StoredMessage {
                    id: r.get(0)?,
                    session_id: r.get(1)?,
                    client: r.get(2)?,
                    text: r.get(3)?,
                    state: r.get(4)?,
                    reason: r.get(5)?,
                    created_at: r.get::<_, i64>(6)?.max(0) as u64,
                })
            },
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn list_messages(&self, limit: usize) -> Result<Vec<StoredMessage>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, session_id, client, text, state, reason, created_at
                 FROM messages ORDER BY created_at DESC LIMIT ?1",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([limit as i64], |r| {
                Ok(StoredMessage {
                    id: r.get(0)?,
                    session_id: r.get(1)?,
                    client: r.get(2)?,
                    text: r.get(3)?,
                    state: r.get(4)?,
                    reason: r.get(5)?,
                    created_at: r.get::<_, i64>(6)?.max(0) as u64,
                })
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn set_plugin_enabled(&self, plugin_id: &str, enabled: bool) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.execute(
            "INSERT INTO plugin_states (plugin_id, enabled) VALUES (?1, ?2)
             ON CONFLICT(plugin_id) DO UPDATE SET enabled = excluded.enabled",
            params![plugin_id, if enabled { 1 } else { 0 }],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_disabled_plugins(&self) -> Result<Vec<String>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare("SELECT plugin_id FROM plugin_states WHERE enabled = 0")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn upsert_mesh_peer(&self, peer: &MeshPeer) -> Result<(), String> {
        let routes_json = serde_json::to_string(&peer.routes).map_err(|e| e.to_string())?;
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.execute(
            "INSERT INTO mesh_peers (environment_id, host_label, public_key_hex, tls_pin_sha256, routes_json, trust_hash, last_seen_at, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(environment_id) DO UPDATE SET
               host_label = excluded.host_label,
               public_key_hex = excluded.public_key_hex,
               tls_pin_sha256 = excluded.tls_pin_sha256,
               routes_json = excluded.routes_json,
               trust_hash = excluded.trust_hash,
               last_seen_at = excluded.last_seen_at",
            params![
                peer.environment_id,
                peer.host_label,
                peer.public_key_hex,
                peer.tls_pin_sha256,
                routes_json,
                peer.trust_hash,
                peer.last_seen_at as i64,
                peer.created_at as i64,
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_mesh_peers(&self) -> Result<Vec<MeshPeer>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT environment_id, host_label, public_key_hex, tls_pin_sha256, routes_json, trust_hash, last_seen_at, created_at
                 FROM mesh_peers ORDER BY created_at ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                let routes_raw: String = r.get(4)?;
                let routes: Vec<MeshRoute> = serde_json::from_str(&routes_raw).unwrap_or_default();
                Ok(MeshPeer {
                    environment_id: r.get(0)?,
                    host_label: r.get(1)?,
                    public_key_hex: r.get(2)?,
                    tls_pin_sha256: r.get(3)?,
                    routes,
                    trust_hash: r.get(5)?,
                    last_seen_at: r.get::<_, i64>(6)?.max(0) as u64,
                    created_at: r.get::<_, i64>(7)?.max(0) as u64,
                })
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn delete_mesh_peer(&self, env_id: &str) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let deleted = conn
            .execute("DELETE FROM mesh_peers WHERE environment_id = ?1", [env_id])
            .map_err(|e| e.to_string())?;
        Ok(deleted > 0)
    }

    pub fn save_kv_json(&self, key: &str, value_json: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.execute(
            "INSERT INTO settings_kv (key, value_json) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json",
            params![key, value_json],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn load_kv_json(&self, key: &str) -> Result<Option<String>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.query_row(
            "SELECT value_json FROM settings_kv WHERE key = ?1",
            [key],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn upsert_im_binding(&self, row: &ImBindingRow) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.execute(
            "INSERT INTO im_bindings (binding_id, channel, external_uid, display_name, can_decide, bound_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(channel, external_uid) DO UPDATE SET
               display_name = excluded.display_name,
               can_decide = excluded.can_decide,
               bound_at = excluded.bound_at",
            params![
                row.binding_id,
                row.channel,
                row.external_uid,
                row.display_name,
                if row.can_decide { 1 } else { 0 },
                row.bound_at as i64
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_im_bindings(&self) -> Result<Vec<ImBindingRow>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT binding_id, channel, external_uid, display_name, can_decide, bound_at
                 FROM im_bindings ORDER BY bound_at DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok(ImBindingRow {
                    binding_id: r.get(0)?,
                    channel: r.get(1)?,
                    external_uid: r.get(2)?,
                    display_name: r.get(3)?,
                    can_decide: r.get::<_, i64>(4)? != 0,
                    bound_at: r.get::<_, i64>(5)?.max(0) as u64,
                })
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn delete_im_binding(&self, binding_id: &str) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let deleted = conn
            .execute("DELETE FROM im_bindings WHERE binding_id = ?1", [binding_id])
            .map_err(|e| e.to_string())?;
        Ok(deleted > 0)
    }

    fn now_ms() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }

    fn ensure_column(conn: &Connection, table: &str, column: &str, ddl: &str) -> Result<(), String> {
        let mut stmt = conn
            .prepare(&format!("PRAGMA table_info({table})"))
            .map_err(|e| e.to_string())?;
        let existing: Vec<String> = stmt
            .query_map([], |r| r.get::<_, String>(1))
            .map_err(|e| e.to_string())?
            .flatten()
            .collect();
        drop(stmt);

        if !existing.iter().any(|c| c == column) {
            conn.execute(&format!("ALTER TABLE {table} ADD COLUMN {column} {ddl}"), [])
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    fn ensure_usage_ledger_columns(conn: &Connection) -> Result<(), String> {
        for (col, ddl) in [
            ("cache_saved_usd", "REAL NOT NULL DEFAULT 0.0"),
            ("latency_ms", "REAL"),
            ("ttft_ms", "REAL"),
            ("is_error", "INTEGER NOT NULL DEFAULT 0"),
        ] {
            Self::ensure_column(conn, "usage_ledger", col, ddl)?;
        }
        Ok(())
    }

    fn ensure_campaign1_columns(conn: &Connection) -> Result<(), String> {
        Self::ensure_column(conn, "agent_definitions", "model", "TEXT")?;
        Self::ensure_column(conn, "agent_definitions", "reasoning_effort", "TEXT")?;
        Self::ensure_column(conn, "agent_instances", "model", "TEXT")?;
        Self::ensure_column(conn, "agent_instances", "reasoning_effort", "TEXT")?;
        Self::ensure_column(conn, "agent_instances", "session_id", "TEXT")?;
        Self::ensure_column(conn, "sessions", "model", "TEXT")?;
        Self::ensure_column(conn, "sessions", "reasoning_effort", "TEXT")?;
        Self::ensure_column(conn, "sessions", "provider_id", "TEXT")?;
        Self::ensure_column(conn, "sessions", "instance_id", "TEXT")?;
        Self::ensure_column(conn, "sessions", "parent_session_id", "TEXT")?;
        Self::ensure_column(conn, "sessions", "fork_from_turn_id", "TEXT")?;
        Self::ensure_column(conn, "sessions", "archived", "INTEGER NOT NULL DEFAULT 0")?;
        Ok(())
    }

    fn ensure_mvp2_bot_workspace_columns(conn: &Connection) -> Result<(), String> {
        Self::ensure_column(conn, "bot_groups", "workspace_root", "TEXT")?;
        Self::ensure_column(conn, "bot_groups", "coordinator_bot_id", "TEXT")?;
        Self::ensure_column(conn, "bot_groups", "members_json", "TEXT NOT NULL DEFAULT '[]'")?;
        Self::ensure_column(conn, "bot_groups", "max_parallel_bots", "INTEGER NOT NULL DEFAULT 3")?;
        Self::ensure_column(conn, "bot_groups", "default_scale_workflow_id", "TEXT")?;

        Self::ensure_column(conn, "bot_chat_messages", "thread_id", "TEXT")?;
        Self::ensure_column(conn, "bot_chat_messages", "dispatch_id", "TEXT")?;
        Self::ensure_column(conn, "bot_chat_messages", "operation_id", "TEXT")?;
        Self::ensure_column(conn, "bot_chat_messages", "attachments_json", "TEXT NOT NULL DEFAULT '[]'")?;
        Self::ensure_column(conn, "bot_chat_messages", "input_source", "TEXT")?;

        Self::ensure_column(conn, "pet_agent_bindings", "bot_id", "TEXT")?;
        Self::ensure_column(conn, "pet_agent_bindings", "default_group_id", "TEXT")?;
        Self::ensure_column(conn, "pet_agent_bindings", "default_thread_id", "TEXT")?;
        Self::ensure_column(conn, "pet_agent_bindings", "mirror_bot_states", "INTEGER NOT NULL DEFAULT 1")?;
        Self::ensure_column(conn, "pet_agent_bindings", "tts_summary_mode", "TEXT NOT NULL DEFAULT 'headline_only'")?;
        Self::ensure_column(conn, "pet_agent_bindings", "mobile_overlay_enabled", "INTEGER NOT NULL DEFAULT 1")?;

        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_bot_chat_thread ON bot_chat_messages (thread_id, created_at)",
            [],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn seed_starter_agent_templates(conn: &Connection) -> Result<(), String> {
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM agent_definitions", [], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        if count > 0 {
            return Ok(());
        }
        let now = Self::now_ms() as i64;
        let starters = [
            (
                "tpl_claude_architect",
                "Claude Architect",
                "architect",
                "claude",
                "Focus on architecture, invariants, and risk analysis before implementation.",
                "pip",
            ),
            (
                "tpl_codex_coder",
                "Codex Coder",
                "coder",
                "codex",
                "Write clean, well-tested code changes and run full verification.",
                "pip",
            ),
            (
                "tpl_dsh_reviewer",
                "DSH Reviewer",
                "reviewer",
                "dsh",
                "Review diffs for correctness, security boundaries, and honesty invariants.",
                "pip",
            ),
            (
                "tpl_opencode_researcher",
                "OpenCode Researcher",
                "researcher",
                "opencode",
                "Explore codebases, trace call sites, and synthesize technical findings.",
                "pip",
            ),
        ];
        for (id, name, role, runtime_id, notes, skin) in starters {
            conn.execute(
                "INSERT INTO agent_definitions (
                    id, project_id, name, role, runtime_id, system_notes, pet_skin,
                    tool_policy_json, is_template, created_at, updated_at
                 ) VALUES (?1, NULL, ?2, ?3, ?4, ?5, ?6, '{}', 1, ?7, ?7)",
                params![id, name, role, runtime_id, notes, skin, now],
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn create_project(
        &self,
        name: String,
        root_path: String,
        repo_kind: String,
        default_branch: Option<String>,
        rules_path: Option<String>,
        budget_usd: Option<f64>,
    ) -> Result<ProjectRecord, String> {
        let now = Self::now_ms();
        let id = format!("proj_{}", &Uuid::new_v4().simple().to_string()[..12]);
        let rec = ProjectRecord {
            id,
            name,
            root_path,
            repo_kind,
            default_branch,
            rules_path,
            budget_usd,
            created_at: now,
            updated_at: now,
        };
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.execute(
            "INSERT INTO projects (
                id, name, root_path, repo_kind, default_branch, rules_path, budget_usd, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                rec.id,
                rec.name,
                rec.root_path,
                rec.repo_kind,
                rec.default_branch,
                rec.rules_path,
                rec.budget_usd,
                rec.created_at as i64,
                rec.updated_at as i64,
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(rec)
    }

    fn row_to_project(r: &rusqlite::Row<'_>) -> rusqlite::Result<ProjectRecord> {
        Ok(ProjectRecord {
            id: r.get(0)?,
            name: r.get(1)?,
            root_path: r.get(2)?,
            repo_kind: r.get(3)?,
            default_branch: r.get(4)?,
            rules_path: r.get(5)?,
            budget_usd: r.get(6)?,
            created_at: r.get::<_, i64>(7)?.max(0) as u64,
            updated_at: r.get::<_, i64>(8)?.max(0) as u64,
        })
    }

    pub fn list_projects(&self) -> Result<Vec<ProjectRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, name, root_path, repo_kind, default_branch, rules_path, budget_usd, created_at, updated_at
                 FROM projects ORDER BY updated_at DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], Self::row_to_project)
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn get_project(&self, id: &str) -> Result<Option<ProjectRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.query_row(
            "SELECT id, name, root_path, repo_kind, default_branch, rules_path, budget_usd, created_at, updated_at
             FROM projects WHERE id = ?1",
            [id],
            Self::row_to_project,
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn delete_project(&self, id: &str) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let deleted = conn
            .execute("DELETE FROM projects WHERE id = ?1", [id])
            .map_err(|e| e.to_string())?;
        Ok(deleted > 0)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_agent_definition(
        &self,
        id: Option<String>,
        project_id: Option<String>,
        name: String,
        role: String,
        runtime_id: String,
        model: Option<String>,
        reasoning_effort: Option<String>,
        system_notes: String,
        pet_skin: String,
        tool_policy_json: String,
        is_template: bool,
    ) -> Result<AgentDefinitionRecord, String> {
        let now = Self::now_ms();
        let def_id = id
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| format!("def_{}", &Uuid::new_v4().simple().to_string()[..12]));
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let existing_created: Option<i64> = conn
            .query_row(
                "SELECT created_at FROM agent_definitions WHERE id = ?1",
                [&def_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let created_at = existing_created.map(|v| v.max(0) as u64).unwrap_or(now);

        let rec = AgentDefinitionRecord {
            id: def_id,
            project_id,
            name,
            role,
            runtime_id,
            model,
            reasoning_effort,
            system_notes,
            pet_skin,
            tool_policy_json,
            is_template,
            created_at,
            updated_at: now,
        };
        conn.execute(
            "INSERT INTO agent_definitions (
                id, project_id, name, role, runtime_id, model, reasoning_effort, system_notes,
                pet_skin, tool_policy_json, is_template, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
             ON CONFLICT(id) DO UPDATE SET
                project_id = excluded.project_id,
                name = excluded.name,
                role = excluded.role,
                runtime_id = excluded.runtime_id,
                model = excluded.model,
                reasoning_effort = excluded.reasoning_effort,
                system_notes = excluded.system_notes,
                pet_skin = excluded.pet_skin,
                tool_policy_json = excluded.tool_policy_json,
                is_template = excluded.is_template,
                updated_at = excluded.updated_at",
            params![
                rec.id,
                rec.project_id,
                rec.name,
                rec.role,
                rec.runtime_id,
                rec.model,
                rec.reasoning_effort,
                rec.system_notes,
                rec.pet_skin,
                rec.tool_policy_json,
                if rec.is_template { 1 } else { 0 },
                rec.created_at as i64,
                rec.updated_at as i64,
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(rec)
    }

    fn row_to_agent_definition(r: &rusqlite::Row<'_>) -> rusqlite::Result<AgentDefinitionRecord> {
        Ok(AgentDefinitionRecord {
            id: r.get(0)?,
            project_id: r.get(1)?,
            name: r.get(2)?,
            role: r.get(3)?,
            runtime_id: r.get(4)?,
            model: r.get(5)?,
            reasoning_effort: r.get(6)?,
            system_notes: r.get(7)?,
            pet_skin: r.get(8)?,
            tool_policy_json: r.get(9)?,
            is_template: r.get::<_, i64>(10)? != 0,
            created_at: r.get::<_, i64>(11)?.max(0) as u64,
            updated_at: r.get::<_, i64>(12)?.max(0) as u64,
        })
    }

    pub fn list_agent_definitions(&self) -> Result<Vec<AgentDefinitionRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, project_id, name, role, runtime_id, model, reasoning_effort, system_notes,
                        pet_skin, tool_policy_json, is_template, created_at, updated_at
                 FROM agent_definitions ORDER BY is_template DESC, updated_at DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], Self::row_to_agent_definition)
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn get_agent_definition(&self, id: &str) -> Result<Option<AgentDefinitionRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.query_row(
            "SELECT id, project_id, name, role, runtime_id, model, reasoning_effort, system_notes,
                    pet_skin, tool_policy_json, is_template, created_at, updated_at
             FROM agent_definitions WHERE id = ?1",
            [id],
            Self::row_to_agent_definition,
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn delete_agent_definition(&self, id: &str) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let deleted = conn
            .execute("DELETE FROM agent_definitions WHERE id = ?1", [id])
            .map_err(|e| e.to_string())?;
        Ok(deleted > 0)
    }

    pub fn upsert_agent_instance(&self, inst: &AgentInstanceRecord) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.execute(
            "INSERT INTO agent_instances (
                id, definition_id, project_id, device_id, client, model, reasoning_effort, session_id,
                worktree_path, pid, pty_id, status, exit_code, started_at, updated_at, last_heartbeat_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
             ON CONFLICT(id) DO UPDATE SET
                definition_id = excluded.definition_id,
                project_id = excluded.project_id,
                device_id = excluded.device_id,
                client = excluded.client,
                model = excluded.model,
                reasoning_effort = excluded.reasoning_effort,
                session_id = excluded.session_id,
                worktree_path = excluded.worktree_path,
                pid = excluded.pid,
                pty_id = excluded.pty_id,
                status = excluded.status,
                exit_code = excluded.exit_code,
                updated_at = excluded.updated_at,
                last_heartbeat_at = excluded.last_heartbeat_at",
            params![
                inst.id,
                inst.definition_id,
                inst.project_id,
                inst.device_id,
                inst.client,
                inst.model,
                inst.reasoning_effort,
                inst.session_id,
                inst.worktree_path,
                inst.pid.map(|p| p as i64),
                inst.pty_id,
                inst.status,
                inst.exit_code,
                inst.started_at as i64,
                inst.updated_at as i64,
                inst.last_heartbeat_at as i64,
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn row_to_agent_instance(r: &rusqlite::Row<'_>) -> rusqlite::Result<AgentInstanceRecord> {
        Ok(AgentInstanceRecord {
            id: r.get(0)?,
            definition_id: r.get(1)?,
            project_id: r.get(2)?,
            device_id: r.get(3)?,
            client: r.get(4)?,
            model: r.get(5)?,
            reasoning_effort: r.get(6)?,
            session_id: r.get(7)?,
            worktree_path: r.get(8)?,
            pid: r.get::<_, Option<i64>>(9)?.map(|p| p.max(0) as u32),
            pty_id: r.get(10)?,
            status: r.get(11)?,
            exit_code: r.get(12)?,
            started_at: r.get::<_, i64>(13)?.max(0) as u64,
            updated_at: r.get::<_, i64>(14)?.max(0) as u64,
            last_heartbeat_at: r.get::<_, i64>(15)?.max(0) as u64,
        })
    }

    pub fn list_agent_instances(&self) -> Result<Vec<AgentInstanceRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, definition_id, project_id, device_id, client, model, reasoning_effort, session_id,
                        worktree_path, pid, pty_id, status, exit_code, started_at, updated_at, last_heartbeat_at
                 FROM agent_instances ORDER BY started_at DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], Self::row_to_agent_instance)
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn get_agent_instance(&self, id: &str) -> Result<Option<AgentInstanceRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.query_row(
            "SELECT id, definition_id, project_id, device_id, client, model, reasoning_effort, session_id,
                    worktree_path, pid, pty_id, status, exit_code, started_at, updated_at, last_heartbeat_at
             FROM agent_instances WHERE id = ?1",
            [id],
            Self::row_to_agent_instance,
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    fn row_to_event(r: &rusqlite::Row<'_>) -> rusqlite::Result<EventEnvelope> {
        let payload_raw: String = r.get(5)?;
        let payload = serde_json::from_str(&payload_raw).unwrap_or(Value::Null);
        Ok(EventEnvelope {
            seq: r.get::<_, i64>(0)?.max(0) as u64,
            event_id: r.get(1)?,
            host_id: r.get(2)?,
            topic: r.get(3)?,
            entity_id: r.get(4)?,
            payload,
            idempotency_key: r.get(6)?,
            created_at: r.get::<_, i64>(7)?.max(0) as u64,
        })
    }

    pub fn append_event(
        &self,
        host_id: &str,
        topic: &str,
        entity_id: Option<&str>,
        payload: &Value,
        idempotency_key: Option<&str>,
        created_at: u64,
    ) -> Result<EventEnvelope, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        if let Some(key) = idempotency_key {
            if let Some(existing) = conn
                .query_row(
                    "SELECT seq, event_id, host_id, topic, entity_id, payload_json, idempotency_key, created_at
                     FROM events WHERE host_id = ?1 AND idempotency_key = ?2",
                    params![host_id, key],
                    Self::row_to_event,
                )
                .optional()
                .map_err(|e| e.to_string())?
            {
                return Ok(existing);
            }
        }
        let event_id = format!("ev_{}", Uuid::new_v4().simple());
        let payload_json = serde_json::to_string(payload).map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO events (event_id, host_id, topic, entity_id, payload_json, idempotency_key, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                event_id,
                host_id,
                topic,
                entity_id,
                payload_json,
                idempotency_key,
                created_at as i64
            ],
        )
        .map_err(|e| e.to_string())?;
        let seq = conn.last_insert_rowid().max(1) as u64;
        Ok(EventEnvelope {
            seq,
            event_id,
            host_id: host_id.to_string(),
            topic: topic.to_string(),
            entity_id: entity_id.map(str::to_string),
            payload: payload.clone(),
            idempotency_key: idempotency_key.map(str::to_string),
            created_at,
        })
    }

    pub fn list_events_since(&self, since_seq: u64, limit: usize) -> Result<Vec<EventEnvelope>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT seq, event_id, host_id, topic, entity_id, payload_json, idempotency_key, created_at
                 FROM events WHERE seq > ?1 ORDER BY seq ASC LIMIT ?2",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![since_seq as i64, limit as i64], Self::row_to_event)
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn prune_events_keep_latest(&self, keep: usize) -> Result<usize, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.execute(
            "DELETE FROM events WHERE seq NOT IN (
                SELECT seq FROM events ORDER BY seq DESC LIMIT ?1
             )",
            [keep as i64],
        )
        .map_err(|e| e.to_string())
    }

    pub fn search_sessions_fts(&self, query: &str, limit: usize) -> Result<Vec<String>, String> {
        let tokens: Vec<String> = query
            .split_whitespace()
            .map(|tok| tok.replace('"', "").trim().to_string())
            .filter(|tok| !tok.is_empty())
            .map(|tok| format!("\"{tok}\"*"))
            .collect();
        if tokens.is_empty() {
            return Ok(Vec::new());
        }
        let match_expr = tokens.join(" AND ");
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT session_id FROM sessions_fts WHERE sessions_fts MATCH ?1 ORDER BY rank LIMIT ?2",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![match_expr, limit as i64], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn insert_usage_entries(&self, entries: &[UsageLedgerEntry]) -> Result<usize, String> {
        if entries.is_empty() {
            return Ok(0);
        }
        let mut conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let tx = conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
        let mut inserted = 0usize;
        for entry in entries {
            let quality = match entry.cost_quality.as_str() {
                "exact" | "backfilled" | "approximate" | "unknown" => entry.cost_quality.as_str(),
                _ => "unknown",
            };
            let n = tx
                .execute(
                    "INSERT OR IGNORE INTO usage_ledger (
                        entry_id, session_id, provider, model, tokens_in, tokens_out,
                        cache_read, cache_write, cost_usd, cost_quality, price_snap_at,
                        observed_at, cache_saved_usd, latency_ms, ttft_ms, is_error
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
                    params![
                        entry.entry_id,
                        entry.session_id,
                        entry.provider,
                        entry.model,
                        entry.tokens_in as i64,
                        entry.tokens_out as i64,
                        entry.cache_read as i64,
                        entry.cache_write as i64,
                        entry.cost_usd,
                        quality,
                        entry.price_snap_at,
                        entry.observed_at,
                        entry.cache_saved_usd,
                        entry.latency_ms,
                        entry.ttft_ms,
                        if entry.is_error { 1 } else { 0 },
                    ],
                )
                .map_err(|e| e.to_string())?;
            inserted += n;
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(inserted)
    }

    pub fn summarize_usage_ledger(&self, period: &str, now_ms: i64) -> Result<UsageSummary, String> {
        let (norm_period, span_ms) = period_ms(period);
        let from_ms = now_ms - span_ms;
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;

        let any_rows: i64 = conn
            .query_row("SELECT COUNT(*) FROM usage_ledger", [], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        if any_rows == 0 {
            return Ok(magpie_usage::ledger::empty_usage_summary(norm_period, "none"));
        }

        let mut stmt = conn
            .prepare(
                "SELECT provider, model, tokens_in, tokens_out, cache_read, cache_write,
                        cost_usd, cache_saved_usd, latency_ms, ttft_ms, is_error
                 FROM usage_ledger WHERE observed_at >= ?1",
            )
            .map_err(|e| e.to_string())?;

        let mut totals = TokenTotals {
            requests: 0,
            input: 0,
            output: 0,
            cache_read: 0,
            cache_write: 0,
            total: 0,
        };
        let mut priced_usd_sum = 0.0_f64;
        let mut cache_saved_sum = 0.0_f64;
        let mut priced = 0_u64;
        let mut unpriced = 0_u64;
        let mut unpriced_counts: HashMap<String, u64> = HashMap::new();
        let mut ms_sum = 0.0_f64;
        let mut ms_cnt = 0_u64;
        let mut ttft_sum = 0.0_f64;
        let mut ttft_cnt = 0_u64;
        let mut err_cnt = 0_u64;
        let mut by_provider: HashMap<String, TokenTotals> = HashMap::new();
        let mut model_agg: HashMap<String, (u64, u64, Option<f64>)> = HashMap::new();

        let mut rows = stmt.query([from_ms]).map_err(|e| e.to_string())?;
        while let Some(r) = rows.next().map_err(|e| e.to_string())? {
            let provider: String = r.get(0).map_err(|e| e.to_string())?;
            let model: String = r.get(1).map_err(|e| e.to_string())?;
            let in_tok = r.get::<_, i64>(2).unwrap_or(0).max(0) as u64;
            let out_tok = r.get::<_, i64>(3).unwrap_or(0).max(0) as u64;
            let cr_tok = r.get::<_, i64>(4).unwrap_or(0).max(0) as u64;
            let cw_tok = r.get::<_, i64>(5).unwrap_or(0).max(0) as u64;
            let cost_usd: Option<f64> = r.get(6).map_err(|e| e.to_string())?;
            let saved: f64 = r.get(7).unwrap_or(0.0);
            let latency_ms: Option<f64> = r.get(8).map_err(|e| e.to_string())?;
            let ttft_ms: Option<f64> = r.get(9).map_err(|e| e.to_string())?;
            let is_error = r.get::<_, i64>(10).unwrap_or(0) != 0;

            let req_total = in_tok + out_tok + cr_tok + cw_tok;
            cache_saved_sum += saved;

            match cost_usd {
                Some(usd) => {
                    priced += 1;
                    priced_usd_sum += usd;
                }
                None => {
                    unpriced += 1;
                    *unpriced_counts.entry(model.clone()).or_insert(0) += 1;
                }
            }

            totals.requests += 1;
            totals.input += in_tok;
            totals.output += out_tok;
            totals.cache_read += cr_tok;
            totals.cache_write += cw_tok;
            totals.total += req_total;

            let prov = by_provider.entry(provider).or_insert(TokenTotals {
                requests: 0,
                input: 0,
                output: 0,
                cache_read: 0,
                cache_write: 0,
                total: 0,
            });
            prov.requests += 1;
            prov.input += in_tok;
            prov.output += out_tok;
            prov.cache_read += cr_tok;
            prov.cache_write += cw_tok;
            prov.total += req_total;

            let m_entry = model_agg.entry(model).or_insert((0, 0, None));
            m_entry.0 += 1;
            m_entry.1 += req_total;
            if let Some(u) = cost_usd {
                m_entry.2 = Some(m_entry.2.unwrap_or(0.0) + u);
            }

            if let Some(ms) = latency_ms.filter(|v| v.is_finite() && *v >= 0.0) {
                ms_sum += ms;
                ms_cnt += 1;
            }
            if let Some(ttft) = ttft_ms.filter(|v| v.is_finite() && *v >= 0.0) {
                ttft_sum += ttft;
                ttft_cnt += 1;
            }
            if is_error {
                err_cnt += 1;
            }
        }

        let mut unpriced_models: Vec<(String, u64)> = unpriced_counts.into_iter().collect();
        unpriced_models.sort_by(|a, b| b.1.cmp(&a.1));
        unpriced_models.truncate(6);

        let mut by_model: Vec<ModelUsageItem> = model_agg
            .into_iter()
            .map(|(model, (requests, total_tokens, cost_usd))| ModelUsageItem {
                model,
                requests,
                total_tokens,
                cost_usd,
            })
            .collect();
        by_model.sort_by(|a, b| b.total_tokens.cmp(&a.total_tokens));

        Ok(UsageSummary {
            period: norm_period.to_string(),
            source: "sqlite-ledger".to_string(),
            totals: totals.clone(),
            cost: CostSummary {
                usd: if priced > 0 { Some(priced_usd_sum) } else { None },
                cache_saved_usd: cache_saved_sum,
                priced,
                unpriced,
                unpriced_models,
            },
            health: GatewayHealth {
                avg_latency_ms: (ms_cnt > 0).then(|| ms_sum / ms_cnt as f64),
                avg_ttft_ms: (ttft_cnt > 0).then(|| ttft_sum / ttft_cnt as f64),
                error_count: err_cnt,
                error_rate: (totals.requests > 0).then(|| err_cnt as f64 / totals.requests as f64),
            },
            by_provider,
            by_model,
        })
    }

    pub fn summarize_usage_series(
        &self,
        period: &str,
        now_ms: i64,
    ) -> Result<Vec<serde_json::Value>, String> {
        let (norm_period, _) = period_ms(period);
        let (bucket_count, bucket_ms): (usize, i64) = match norm_period {
            "7d" => (7, 24 * 3_600_000),
            "30d" => (30, 24 * 3_600_000),
            _ => (24, 3_600_000),
        };
        let end_aligned = (now_ms / bucket_ms + 1) * bucket_ms;
        let start_ms = end_aligned - (bucket_count as i64) * bucket_ms;

        let mut reqs = vec![0_u64; bucket_count];
        let mut ins = vec![0_u64; bucket_count];
        let mut outs = vec![0_u64; bucket_count];
        let mut tots = vec![0_u64; bucket_count];
        let mut costs: Vec<Option<f64>> = vec![None; bucket_count];

        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT observed_at, tokens_in, tokens_out, cache_read, cache_write, cost_usd
                 FROM usage_ledger WHERE observed_at >= ?1 AND observed_at < ?2",
            )
            .map_err(|e| e.to_string())?;
        let mut rows = stmt.query([start_ms, end_aligned]).map_err(|e| e.to_string())?;
        while let Some(r) = rows.next().map_err(|e| e.to_string())? {
            let obs: i64 = r.get(0).unwrap_or(0);
            if obs < start_ms || obs >= end_aligned {
                continue;
            }
            let idx = ((obs - start_ms) / bucket_ms) as usize;
            if idx >= bucket_count {
                continue;
            }
            let ti = r.get::<_, i64>(1).unwrap_or(0).max(0) as u64;
            let to = r.get::<_, i64>(2).unwrap_or(0).max(0) as u64;
            let cr = r.get::<_, i64>(3).unwrap_or(0).max(0) as u64;
            let cw = r.get::<_, i64>(4).unwrap_or(0).max(0) as u64;
            let cu: Option<f64> = r.get(5).unwrap_or(None);

            reqs[idx] += 1;
            ins[idx] += ti;
            outs[idx] += to;
            tots[idx] += ti + to + cr + cw;
            if let Some(u) = cu {
                costs[idx] = Some(costs[idx].unwrap_or(0.0) + u);
            }
        }

        let mut out = Vec::with_capacity(bucket_count);
        for i in 0..bucket_count {
            let ts = start_ms + (i as i64) * bucket_ms;
            let label = chrono::DateTime::from_timestamp_millis(ts)
                .map(|dt| {
                    if norm_period == "24h" {
                        dt.format("%H:00").to_string()
                    } else {
                        dt.format("%m-%d").to_string()
                    }
                })
                .unwrap_or_else(|| format!("#{i}"));
            out.push(serde_json::json!({
                "tsMs": ts,
                "label": label,
                "requests": reqs[i],
                "inputTokens": ins[i],
                "outputTokens": outs[i],
                "totalTokens": tots[i],
                "costUsd": costs[i],
            }));
        }
        Ok(out)
    }

    pub fn get_meta_counter(&self, name: &str) -> Result<Option<u64>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let val: Option<i64> = conn
            .query_row(
                "SELECT val FROM meta_counters WHERE name = ?1",
                [name],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        Ok(val.map(|v| v.max(0) as u64))
    }

    pub fn set_meta_counter(&self, name: &str, val: u64) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.execute(
            "INSERT INTO meta_counters (name, val) VALUES (?1, ?2)
             ON CONFLICT(name) DO UPDATE SET val = excluded.val",
            params![name, val as i64],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    // --- Campaign 1: LLM Providers, Chat Messages, Managed Sessions & Overrides ---

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_llm_provider(
        &self,
        id: Option<String>,
        name: String,
        kind: String,
        base_url: String,
        api_key: Option<String>,
        default_model: String,
        models: Vec<String>,
        enabled: bool,
    ) -> Result<LlmProviderRecord, String> {
        let clean_kind = match kind.trim().to_ascii_lowercase().as_str() {
            "anthropic" => "anthropic".to_string(),
            "openai" | "" => "openai".to_string(),
            other => return Err(format!("unsupported provider kind `{other}`")),
        };
        let now = Self::now_ms();
        let pid = id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("prov_{}", &Uuid::new_v4().simple().to_string()[..12]));

        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let existing: Option<(String, i64)> = conn
            .query_row(
                "SELECT api_key_enc, created_at FROM llm_providers WHERE id = ?1",
                [&pid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;

        let (api_key_enc, created_at) = match (api_key, existing) {
            (Some(plain), prev) => {
                let enc = if plain.trim().is_empty() {
                    String::new()
                } else {
                    crate::secrets::protect_secret(plain.trim())
                };
                (enc, prev.map(|(_, c)| c.max(0) as u64).unwrap_or(now))
            }
            (None, Some((prev_enc, prev_created))) => (prev_enc, prev_created.max(0) as u64),
            (None, None) => (String::new(), now),
        };

        let models_json = serde_json::to_string(&models).map_err(|e| e.to_string())?;
        let has_api_key = !api_key_enc.is_empty();
        conn.execute(
            "INSERT INTO llm_providers (
                id, name, kind, base_url, api_key_enc, default_model, models_json, enabled, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                kind = excluded.kind,
                base_url = excluded.base_url,
                api_key_enc = excluded.api_key_enc,
                default_model = excluded.default_model,
                models_json = excluded.models_json,
                enabled = excluded.enabled,
                updated_at = excluded.updated_at",
            params![
                pid,
                name.trim(),
                clean_kind,
                base_url.trim().trim_end_matches('/'),
                api_key_enc,
                default_model.trim(),
                models_json,
                if enabled { 1 } else { 0 },
                created_at as i64,
                now as i64,
            ],
        )
        .map_err(|e| e.to_string())?;

        Ok(LlmProviderRecord {
            id: pid,
            name: name.trim().to_string(),
            kind: clean_kind,
            base_url: base_url.trim().trim_end_matches('/').to_string(),
            default_model: default_model.trim().to_string(),
            models,
            has_api_key,
            enabled,
            created_at,
            updated_at: now,
        })
    }

    fn row_to_llm_provider(r: &rusqlite::Row<'_>) -> rusqlite::Result<LlmProviderRecord> {
        let models_raw: String = r.get(6)?;
        let models: Vec<String> = serde_json::from_str(&models_raw).unwrap_or_default();
        let enc: String = r.get(4)?;
        Ok(LlmProviderRecord {
            id: r.get(0)?,
            name: r.get(1)?,
            kind: r.get(2)?,
            base_url: r.get(3)?,
            has_api_key: !enc.is_empty(),
            default_model: r.get(5)?,
            models,
            enabled: r.get::<_, i64>(7)? != 0,
            created_at: r.get::<_, i64>(8)?.max(0) as u64,
            updated_at: r.get::<_, i64>(9)?.max(0) as u64,
        })
    }

    pub fn list_llm_providers(&self) -> Result<Vec<LlmProviderRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, name, kind, base_url, api_key_enc, default_model, models_json, enabled, created_at, updated_at
                 FROM llm_providers ORDER BY updated_at DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], Self::row_to_llm_provider)
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn get_llm_provider_with_secret(
        &self,
        id: &str,
    ) -> Result<Option<(LlmProviderRecord, String)>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let row: Option<(LlmProviderRecord, String)> = conn
            .query_row(
                "SELECT id, name, kind, base_url, api_key_enc, default_model, models_json, enabled, created_at, updated_at
                 FROM llm_providers WHERE id = ?1",
                [id],
                |r| {
                    let rec = Self::row_to_llm_provider(r)?;
                    let enc: String = r.get(4)?;
                    Ok((rec, enc))
                },
            )
            .optional()
            .map_err(|e| e.to_string())?;
        match row {
            Some((rec, enc)) => {
                let plain = crate::secrets::unprotect_secret(&enc)?;
                Ok(Some((rec, plain)))
            }
            None => Ok(None),
        }
    }

    pub fn delete_llm_provider(&self, id: &str) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let deleted = conn
            .execute("DELETE FROM llm_providers WHERE id = ?1", [id])
            .map_err(|e| e.to_string())?;
        Ok(deleted > 0)
    }

    pub fn append_chat_message(&self, msg: &ChatTurnRecord) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let tool_calls_json = serde_json::to_string(&msg.tool_calls).map_err(|e| e.to_string())?;
        let role = match msg.role.as_str() {
            "user" | "assistant" | "system" | "tool" => msg.role.as_str(),
            _ => "assistant",
        };
        conn.execute(
            "INSERT OR REPLACE INTO chat_messages (
                id, session_id, role, content, reasoning, tool_calls_json, model, provider_id, tokens_in, tokens_out, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                msg.id,
                msg.session_id,
                role,
                msg.content,
                msg.reasoning,
                tool_calls_json,
                msg.model,
                msg.provider_id,
                msg.tokens_in.map(|v| v as i64),
                msg.tokens_out.map(|v| v as i64),
                msg.created_at as i64,
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_chat_messages(&self, session_id: &str, limit: usize) -> Result<Vec<ChatTurnRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, session_id, role, content, reasoning, tool_calls_json, model, provider_id, tokens_in, tokens_out, created_at
                 FROM chat_messages WHERE session_id = ?1 ORDER BY created_at ASC LIMIT ?2",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![session_id, limit as i64], |r| {
                let tc_raw: String = r.get(5)?;
                let tool_calls: Vec<ChatToolCall> = serde_json::from_str(&tc_raw).unwrap_or_default();
                Ok(ChatTurnRecord {
                    id: r.get(0)?,
                    session_id: r.get(1)?,
                    role: r.get(2)?,
                    content: r.get(3)?,
                    reasoning: r.get(4)?,
                    tool_calls,
                    model: r.get(6)?,
                    provider_id: r.get(7)?,
                    tokens_in: r.get::<_, Option<i64>>(8)?.map(|v| v.max(0) as u64),
                    tokens_out: r.get::<_, Option<i64>>(9)?.map(|v| v.max(0) as u64),
                    created_at: r.get::<_, i64>(10)?.max(0) as u64,
                })
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_managed_session(
        &self,
        session_id: &str,
        environment_id: &str,
        host_label: &str,
        client: &str,
        title: &str,
        project_path: &str,
        worktree_path: Option<&str>,
        phase: SessionPhase,
        model: Option<&str>,
        reasoning_effort: Option<&str>,
        provider_id: Option<&str>,
        instance_id: Option<&str>,
    ) -> Result<UnifiedSession, String> {
        let now = Self::now_ms();
        let sess = UnifiedSession {
            id: session_id.to_string(),
            environment_id: environment_id.to_string(),
            host_label: host_label.to_string(),
            client: client.to_string(),
            origin_mode: OriginMode::ManagedDeck,
            title: title.to_string(),
            project_path: project_path.to_string(),
            worktree_path: worktree_path.map(str::to_string),
            phase,
            source: SessionSource {
                kind: SourceKind::Events,
                verified: true,
                observed_at: now,
            },
            unknown: None,
            last_seq: now,
            updated_at: now,
        };
        self.upsert_session(&sess)?;
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.execute(
            "UPDATE sessions SET model = ?1, reasoning_effort = ?2, provider_id = ?3, instance_id = ?4 WHERE session_id = ?5",
            params![model, reasoning_effort, provider_id, instance_id, session_id],
        )
        .map_err(|e| e.to_string())?;
        drop(conn);
        self.upsert_session_override(
            session_id,
            model,
            reasoning_effort,
            provider_id,
            instance_id,
            None,
        )?;
        Ok(sess)
    }

    pub fn update_managed_session_phase(&self, session_id: &str, phase: SessionPhase) -> Result<(), String> {
        let phase_str = serde_json::to_value(phase)
            .map_err(|e| e.to_string())?
            .as_str()
            .unwrap_or("idle")
            .to_string();
        let now = Self::now_ms() as i64;
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.execute(
            "UPDATE sessions SET phase = ?1, updated_at = ?2 WHERE session_id = ?3",
            params![phase_str, now, session_id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_managed_sessions(&self, host_label: &str) -> Result<Vec<UnifiedSession>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT session_id, environment_id, client, title, project_path, worktree_path, phase, last_seq, updated_at
                 FROM sessions WHERE origin_mode = 'managed-deck' ORDER BY updated_at DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                let phase_s: String = r.get(6)?;
                let phase = match phase_s.as_str() {
                    "running" => SessionPhase::Running,
                    "waiting" => SessionPhase::Waiting,
                    "ended" => SessionPhase::Ended,
                    _ => SessionPhase::Idle,
                };
                let updated_at = r.get::<_, i64>(8)?.max(0) as u64;
                Ok(UnifiedSession {
                    id: r.get(0)?,
                    environment_id: r.get(1)?,
                    host_label: host_label.to_string(),
                    client: r.get(2)?,
                    origin_mode: OriginMode::ManagedDeck,
                    title: r.get(3)?,
                    project_path: r.get(4)?,
                    worktree_path: r.get(5)?,
                    phase,
                    source: SessionSource {
                        kind: SourceKind::Events,
                        verified: true,
                        observed_at: updated_at,
                    },
                    unknown: None,
                    last_seq: r.get::<_, i64>(7)?.max(0) as u64,
                    updated_at,
                })
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn upsert_session_override(
        &self,
        session_id: &str,
        model: Option<&str>,
        reasoning_effort: Option<&str>,
        provider_id: Option<&str>,
        instance_id: Option<&str>,
        pty_id: Option<&str>,
    ) -> Result<(), String> {
        let now = Self::now_ms() as i64;
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let existing: Option<SessionOverrideRow> = conn
            .query_row(
                "SELECT model, reasoning_effort, provider_id, instance_id, pty_id FROM session_overrides WHERE session_id = ?1",
                [session_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let (prev_m, prev_r, prev_p, prev_i, prev_pty) = existing.unwrap_or((None, None, None, None, None));
        let next_m = model.map(str::to_string).or(prev_m);
        let next_r = reasoning_effort.map(str::to_string).or(prev_r);
        let next_p = provider_id.map(str::to_string).or(prev_p);
        let next_i = instance_id.map(str::to_string).or(prev_i);
        let next_pty = pty_id.map(str::to_string).or(prev_pty);
        conn.execute(
            "INSERT INTO session_overrides (session_id, model, reasoning_effort, provider_id, instance_id, pty_id, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(session_id) DO UPDATE SET
                model = excluded.model,
                reasoning_effort = excluded.reasoning_effort,
                provider_id = excluded.provider_id,
                instance_id = excluded.instance_id,
                pty_id = excluded.pty_id,
                updated_at = excluded.updated_at",
            params![session_id, next_m, next_r, next_p, next_i, next_pty, now],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn get_session_override(
        &self,
        session_id: &str,
    ) -> Result<Option<SessionOverrideRow>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.query_row(
            "SELECT model, reasoning_effort, provider_id, instance_id, pty_id FROM session_overrides WHERE session_id = ?1",
            [session_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn get_session_lineage(&self, session_id: &str) -> Result<SessionLineageInfo, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let row: Option<(Option<String>, Option<String>, i64)> = conn
            .query_row(
                "SELECT parent_session_id, fork_from_turn_id, COALESCE(archived, 0) FROM sessions WHERE session_id = ?1",
                [session_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        Ok(match row {
            Some((parent_session_id, fork_from_turn_id, archived)) => SessionLineageInfo {
                parent_session_id,
                fork_from_turn_id,
                archived: archived != 0,
            },
            None => SessionLineageInfo {
                parent_session_id: None,
                fork_from_turn_id: None,
                archived: false,
            },
        })
    }

    pub fn set_session_lineage(
        &self,
        session_id: &str,
        parent_session_id: Option<&str>,
        fork_from_turn_id: Option<&str>,
    ) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.execute(
            "UPDATE sessions SET parent_session_id = ?1, fork_from_turn_id = ?2 WHERE session_id = ?3",
            params![parent_session_id, fork_from_turn_id, session_id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_all_session_lineages(&self) -> Result<HashMap<String, SessionLineageInfo>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT session_id, parent_session_id, fork_from_turn_id, COALESCE(archived, 0)
                 FROM sessions
                 WHERE parent_session_id IS NOT NULL OR COALESCE(archived, 0) != 0",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    SessionLineageInfo {
                        parent_session_id: r.get(1)?,
                        fork_from_turn_id: r.get(2)?,
                        archived: r.get::<_, i64>(3)? != 0,
                    },
                ))
            })
            .map_err(|e| e.to_string())?;
        let mut map = HashMap::new();
        for item in rows.flatten() {
            map.insert(item.0, item.1);
        }
        Ok(map)
    }

    pub fn update_session_metadata(
        &self,
        session_id: &str,
        title: Option<&str>,
        project_path: Option<&str>,
        worktree_path: Option<Option<&str>>,
        archived: Option<bool>,
    ) -> Result<bool, String> {
        let mut conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let existing: Option<(String, String, Option<String>, String, i64, String)> = conn
            .query_row(
                "SELECT title, project_path, worktree_path, phase, COALESCE(archived, 0), client FROM sessions WHERE session_id = ?1",
                [session_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let Some((cur_title, cur_proj, cur_wt, cur_phase, cur_arch, client)) = existing else {
            return Ok(false);
        };
        let next_title = title
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&cur_title)
            .to_string();
        let next_proj = project_path
            .map(str::trim)
            .unwrap_or(&cur_proj)
            .to_string();
        let next_wt = match worktree_path {
            Some(Some(s)) if !s.trim().is_empty() => Some(s.trim().to_string()),
            Some(_) => None,
            None => cur_wt,
        };
        let next_arch = archived.map(|b| if b { 1 } else { 0 }).unwrap_or(cur_arch);
        let next_phase = match archived {
            Some(true) => "ended".to_string(),
            Some(false) if cur_phase == "ended" => "idle".to_string(),
            _ => cur_phase,
        };
        let now = Self::now_ms() as i64;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        tx.execute(
            "UPDATE sessions
             SET title = ?1, project_path = ?2, worktree_path = ?3, phase = ?4, archived = ?5, updated_at = ?6
             WHERE session_id = ?7",
            params![next_title, next_proj, next_wt, next_phase, next_arch, now, session_id],
        )
        .map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM sessions_fts WHERE session_id = ?1", [session_id])
            .map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT INTO sessions_fts (session_id, title, client, project_path) VALUES (?1, ?2, ?3, ?4)",
            params![session_id, next_title, client, next_proj],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(true)
    }

    pub fn delete_session_cascade(&self, session_id: &str) -> Result<bool, String> {
        let mut conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let affected = tx
            .execute("DELETE FROM sessions WHERE session_id = ?1", [session_id])
            .map_err(|e| e.to_string())?;
        if affected == 0 {
            return Ok(false);
        }
        tx.execute("DELETE FROM sessions_fts WHERE session_id = ?1", [session_id])
            .map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM chat_messages WHERE session_id = ?1", [session_id])
            .map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM session_overrides WHERE session_id = ?1", [session_id])
            .map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM session_attachments WHERE session_id = ?1", [session_id])
            .map_err(|e| e.to_string())?;
        tx.execute(
            "UPDATE sessions SET parent_session_id = NULL WHERE parent_session_id = ?1",
            [session_id],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(true)
    }

    pub fn add_session_attachment(&self, att: &SessionAttachmentRecord) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.execute(
            "INSERT OR REPLACE INTO session_attachments (id, session_id, name, path, kind, mime_type, byte_size, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                att.id,
                att.session_id,
                att.name,
                att.path,
                att.kind,
                att.mime_type,
                att.byte_size as i64,
                att.created_at as i64,
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_session_attachments(&self, session_id: &str) -> Result<Vec<SessionAttachmentRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, session_id, name, path, kind, mime_type, byte_size, created_at
                 FROM session_attachments
                 WHERE session_id = ?1
                 ORDER BY created_at ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([session_id], |r| {
                Ok(SessionAttachmentRecord {
                    id: r.get(0)?,
                    session_id: r.get(1)?,
                    name: r.get(2)?,
                    path: r.get(3)?,
                    kind: r.get(4)?,
                    mime_type: r.get(5)?,
                    byte_size: r.get::<_, i64>(6)?.max(0) as u64,
                    created_at: r.get::<_, i64>(7)?.max(0) as u64,
                })
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn delete_session_attachment(&self, session_id: &str, att_id: &str) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let n = conn
            .execute(
                "DELETE FROM session_attachments WHERE session_id = ?1 AND id = ?2",
                params![session_id, att_id],
            )
            .map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    pub fn insert_usage_ledger_entry(&self, entry: &UsageLedgerEntry) -> Result<usize, String> {
        self.insert_usage_entries(std::slice::from_ref(entry))
    }

    // --- Campaign 2 & MVP-2: Bot Groups, Threads, Worktrees, Turn Dispatches & Multi-Bot Chat ---

    fn row_to_bot_group(r: &rusqlite::Row<'_>) -> rusqlite::Result<BotGroupRecord> {
        let members_ids_json: String = r.get(3)?;
        let member_bot_ids: Vec<String> = serde_json::from_str(&members_ids_json).unwrap_or_default();
        let members_spec_json: String = r.get(11)?;
        let members: Vec<GroupMemberSpec> = serde_json::from_str(&members_spec_json).unwrap_or_default();
        Ok(BotGroupRecord {
            id: r.get(0)?,
            name: r.get(1)?,
            topic: r.get(2)?,
            member_bot_ids,
            default_project_id: r.get(4)?,
            max_rounds: r.get::<_, i64>(5)?.max(1) as u32,
            routing_mode: r.get(6)?,
            created_at: r.get::<_, i64>(7)? as u64,
            updated_at: r.get::<_, i64>(8)? as u64,
            workspace_root: r.get(9)?,
            coordinator_bot_id: r.get(10)?,
            members,
            max_parallel_bots: r.get::<_, i64>(12)?.clamp(1, 16) as u32,
            default_scale_workflow_id: r.get(13)?,
        })
    }

    pub fn upsert_bot_group(&self, mut grp: BotGroupRecord) -> Result<BotGroupRecord, String> {
        let now = Self::now_ms();
        if grp.id.trim().is_empty() {
            grp.id = format!("bgrp_{}", Uuid::new_v4().simple());
        }
        if grp.created_at == 0 {
            grp.created_at = self
                .get_bot_group(&grp.id)?
                .map(|g| g.created_at)
                .unwrap_or(now);
        }
        grp.updated_at = now;
        if grp.max_rounds == 0 {
            grp.max_rounds = 4;
        }
        if grp.max_parallel_bots == 0 {
            grp.max_parallel_bots = 3;
        }
        if grp.routing_mode.trim().is_empty() {
            grp.routing_mode = "mention-or-auto".to_string();
        }
        if grp.member_bot_ids.is_empty() && !grp.members.is_empty() {
            grp.member_bot_ids = grp.members.iter().map(|m| m.bot_id.clone()).collect();
        } else if !grp.members.is_empty() {
            for m in &grp.members {
                if !grp.member_bot_ids.iter().any(|id| id == &m.bot_id) {
                    grp.member_bot_ids.push(m.bot_id.clone());
                }
            }
        }
        let members_ids_json =
            serde_json::to_string(&grp.member_bot_ids).map_err(|e| e.to_string())?;
        let members_spec_json = serde_json::to_string(&grp.members).map_err(|e| e.to_string())?;
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.execute(
            "INSERT INTO bot_groups
              (id, name, topic, member_bot_ids_json, default_project_id, max_rounds, routing_mode,
               created_at, updated_at, workspace_root, coordinator_bot_id, members_json,
               max_parallel_bots, default_scale_workflow_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name,
               topic = excluded.topic,
               member_bot_ids_json = excluded.member_bot_ids_json,
               default_project_id = excluded.default_project_id,
               max_rounds = excluded.max_rounds,
               routing_mode = excluded.routing_mode,
               updated_at = excluded.updated_at,
               workspace_root = excluded.workspace_root,
               coordinator_bot_id = excluded.coordinator_bot_id,
               members_json = excluded.members_json,
               max_parallel_bots = excluded.max_parallel_bots,
               default_scale_workflow_id = excluded.default_scale_workflow_id",
            params![
                grp.id,
                grp.name,
                grp.topic,
                members_ids_json,
                grp.default_project_id,
                grp.max_rounds as i64,
                grp.routing_mode,
                grp.created_at as i64,
                grp.updated_at as i64,
                grp.workspace_root,
                grp.coordinator_bot_id,
                members_spec_json,
                grp.max_parallel_bots as i64,
                grp.default_scale_workflow_id
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(grp)
    }

    pub fn list_bot_groups(&self) -> Result<Vec<BotGroupRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, name, topic, member_bot_ids_json, default_project_id, max_rounds, routing_mode,
                        created_at, updated_at, workspace_root, coordinator_bot_id,
                        COALESCE(members_json, '[]'), COALESCE(max_parallel_bots, 3), default_scale_workflow_id
                 FROM bot_groups ORDER BY updated_at DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], Self::row_to_bot_group)
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    pub fn get_bot_group(&self, id: &str) -> Result<Option<BotGroupRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.query_row(
            "SELECT id, name, topic, member_bot_ids_json, default_project_id, max_rounds, routing_mode,
                    created_at, updated_at, workspace_root, coordinator_bot_id,
                    COALESCE(members_json, '[]'), COALESCE(max_parallel_bots, 3), default_scale_workflow_id
             FROM bot_groups WHERE id = ?1",
            [id],
            Self::row_to_bot_group,
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn delete_bot_group(&self, id: &str) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let _ = conn.execute(
            "DELETE FROM bot_thread_worktrees WHERE thread_id IN (SELECT id FROM bot_threads WHERE room_kind = 'group' AND room_id = ?1)",
            [id],
        );
        let _ = conn.execute(
            "DELETE FROM bot_turn_dispatches WHERE thread_id = ?1 OR thread_id IN (SELECT id FROM bot_threads WHERE room_kind = 'group' AND room_id = ?1)",
            [id],
        );
        let _ = conn.execute(
            "DELETE FROM bot_threads WHERE room_kind = 'group' AND room_id = ?1",
            [id],
        );
        let _ = conn.execute(
            "DELETE FROM bot_chat_messages WHERE room_kind = 'group' AND room_id = ?1",
            [id],
        );
        let changed = conn
            .execute("DELETE FROM bot_groups WHERE id = ?1", [id])
            .map_err(|e| e.to_string())?;
        Ok(changed > 0)
    }

    fn row_to_bot_chat_msg(r: &rusqlite::Row<'_>) -> rusqlite::Result<BotChatMessageRecord> {
        let mentions_json: String = r.get(8)?;
        let mentions: Vec<String> = serde_json::from_str(&mentions_json).unwrap_or_default();
        let attachments_json: String = r.get(19)?;
        let attachments: Vec<MessageAttachment> =
            serde_json::from_str(&attachments_json).unwrap_or_default();
        Ok(BotChatMessageRecord {
            id: r.get(0)?,
            room_kind: r.get(1)?,
            room_id: r.get(2)?,
            sender_kind: r.get(3)?,
            sender_id: r.get(4)?,
            sender_name: r.get(5)?,
            content: r.get(6)?,
            reasoning: r.get(7)?,
            mentions,
            round_no: r.get::<_, i64>(9)?.max(0) as u32,
            model: r.get(10)?,
            provider_id: r.get(11)?,
            tokens_in: r.get::<_, Option<i64>>(12)?.map(|v| v.max(0) as u64),
            tokens_out: r.get::<_, Option<i64>>(13)?.map(|v| v.max(0) as u64),
            dispatched_ref: r.get(14)?,
            created_at: r.get::<_, i64>(15)? as u64,
            thread_id: r.get(16)?,
            dispatch_id: r.get(17)?,
            operation_id: r.get(18)?,
            attachments,
            input_source: r.get(20)?,
        })
    }

    pub fn append_bot_chat_message(&self, msg: &BotChatMessageRecord) -> Result<(), String> {
        let mentions_json = serde_json::to_string(&msg.mentions).map_err(|e| e.to_string())?;
        let attachments_json =
            serde_json::to_string(&msg.attachments).map_err(|e| e.to_string())?;
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.execute(
            "INSERT OR REPLACE INTO bot_chat_messages
              (id, room_kind, room_id, sender_kind, sender_id, sender_name, content, reasoning,
               mentions_json, round_no, model, provider_id, tokens_in, tokens_out, dispatched_ref,
               created_at, thread_id, dispatch_id, operation_id, attachments_json, input_source)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21)",
            params![
                msg.id,
                msg.room_kind,
                msg.room_id,
                msg.sender_kind,
                msg.sender_id,
                msg.sender_name,
                msg.content,
                msg.reasoning,
                mentions_json,
                msg.round_no as i64,
                msg.model,
                msg.provider_id,
                msg.tokens_in.map(|v| v as i64),
                msg.tokens_out.map(|v| v as i64),
                msg.dispatched_ref,
                msg.created_at as i64,
                msg.thread_id,
                msg.dispatch_id,
                msg.operation_id,
                attachments_json,
                msg.input_source
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_bot_chat_messages(
        &self,
        room_kind: &str,
        room_id: &str,
        limit: usize,
    ) -> Result<Vec<BotChatMessageRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let cap = limit.clamp(1, 500) as i64;
        let mut stmt = conn
            .prepare(
                "SELECT id, room_kind, room_id, sender_kind, sender_id, sender_name, content, reasoning,
                        mentions_json, round_no, model, provider_id, tokens_in, tokens_out, dispatched_ref,
                        created_at, thread_id, dispatch_id, operation_id, COALESCE(attachments_json, '[]'), input_source
                 FROM (
                   SELECT id, room_kind, room_id, sender_kind, sender_id, sender_name, content, reasoning,
                          mentions_json, round_no, model, provider_id, tokens_in, tokens_out, dispatched_ref,
                          created_at, thread_id, dispatch_id, operation_id, attachments_json, input_source, rowid
                   FROM bot_chat_messages
                   WHERE room_kind = ?1 AND room_id = ?2
                   ORDER BY created_at DESC, rowid DESC
                   LIMIT ?3
                 )
                 ORDER BY created_at ASC, rowid ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![room_kind, room_id, cap], Self::row_to_bot_chat_msg)
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    pub fn list_bot_chat_messages_for_thread(
        &self,
        room_kind: &str,
        room_id: &str,
        thread_id: &str,
        limit: usize,
    ) -> Result<Vec<BotChatMessageRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let cap = limit.clamp(1, 500) as i64;
        let mut stmt = conn
            .prepare(
                "SELECT id, room_kind, room_id, sender_kind, sender_id, sender_name, content, reasoning,
                        mentions_json, round_no, model, provider_id, tokens_in, tokens_out, dispatched_ref,
                        created_at, thread_id, dispatch_id, operation_id, COALESCE(attachments_json, '[]'), input_source
                 FROM (
                   SELECT id, room_kind, room_id, sender_kind, sender_id, sender_name, content, reasoning,
                          mentions_json, round_no, model, provider_id, tokens_in, tokens_out, dispatched_ref,
                          created_at, thread_id, dispatch_id, operation_id, attachments_json, input_source, rowid
                   FROM bot_chat_messages
                   WHERE room_kind = ?1 AND room_id = ?2 AND thread_id = ?3
                   ORDER BY created_at DESC, rowid DESC
                   LIMIT ?4
                 )
                 ORDER BY created_at ASC, rowid ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(
                params![room_kind, room_id, thread_id, cap],
                Self::row_to_bot_chat_msg,
            )
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    pub fn get_bot_chat_message(&self, id: &str) -> Result<Option<BotChatMessageRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.query_row(
            "SELECT id, room_kind, room_id, sender_kind, sender_id, sender_name, content, reasoning,
                    mentions_json, round_no, model, provider_id, tokens_in, tokens_out, dispatched_ref,
                    created_at, thread_id, dispatch_id, operation_id, COALESCE(attachments_json, '[]'), input_source
             FROM bot_chat_messages WHERE id = ?1",
            [id],
            Self::row_to_bot_chat_msg,
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    // --- MVP-2: Group Threads, Per-Bot Worktrees & Turn Dispatch Ledger ---

    fn row_to_bot_thread(r: &rusqlite::Row<'_>) -> rusqlite::Result<GroupThreadRecord> {
        Ok(GroupThreadRecord {
            id: r.get(0)?,
            room_kind: r.get(1)?,
            room_id: r.get(2)?,
            title: r.get(3)?,
            parent_thread_id: r.get(4)?,
            fork_from_message_id: r.get(5)?,
            status: r.get(6)?,
            active_dispatch_id: r.get(7)?,
            created_at: r.get::<_, i64>(8)? as u64,
            updated_at: r.get::<_, i64>(9)? as u64,
        })
    }

    pub fn create_bot_thread(
        &self,
        mut thread: GroupThreadRecord,
    ) -> Result<GroupThreadRecord, String> {
        let now = Self::now_ms();
        if thread.id.trim().is_empty() {
            thread.id = format!("thr_{}", &Uuid::new_v4().simple().to_string()[..12]);
        }
        if thread.status.trim().is_empty() {
            thread.status = "active".to_string();
        }
        if thread.created_at == 0 {
            thread.created_at = now;
        }
        thread.updated_at = now;
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.execute(
            "INSERT OR REPLACE INTO bot_threads
              (id, room_kind, room_id, title, parent_thread_id, fork_from_message_id, status, active_dispatch_id, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                thread.id,
                thread.room_kind,
                thread.room_id,
                thread.title,
                thread.parent_thread_id,
                thread.fork_from_message_id,
                thread.status,
                thread.active_dispatch_id,
                thread.created_at as i64,
                thread.updated_at as i64
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(thread)
    }

    pub fn get_bot_thread(&self, thread_id: &str) -> Result<Option<GroupThreadRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.query_row(
            "SELECT id, room_kind, room_id, title, parent_thread_id, fork_from_message_id, status, active_dispatch_id, created_at, updated_at
             FROM bot_threads WHERE id = ?1",
            [thread_id],
            Self::row_to_bot_thread,
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn list_bot_threads(
        &self,
        room_kind: &str,
        room_id: &str,
    ) -> Result<Vec<GroupThreadRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, room_kind, room_id, title, parent_thread_id, fork_from_message_id, status, active_dispatch_id, created_at, updated_at
                 FROM bot_threads WHERE room_kind = ?1 AND room_id = ?2 ORDER BY updated_at DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![room_kind, room_id], Self::row_to_bot_thread)
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    pub fn update_bot_thread_status(
        &self,
        thread_id: &str,
        status: &str,
        active_dispatch_id: Option<&str>,
    ) -> Result<bool, String> {
        let now = Self::now_ms() as i64;
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let changed = conn
            .execute(
                "UPDATE bot_threads SET status = ?1, active_dispatch_id = ?2, updated_at = ?3 WHERE id = ?4",
                params![status, active_dispatch_id, now, thread_id],
            )
            .map_err(|e| e.to_string())?;
        Ok(changed > 0)
    }

    pub fn fork_bot_thread(
        &self,
        source_thread_id: &str,
        new_title: Option<&str>,
        from_message_id: Option<&str>,
    ) -> Result<(GroupThreadRecord, usize), String> {
        let source = self
            .get_bot_thread(source_thread_id)?
            .ok_or_else(|| format!("thread `{source_thread_id}` not found"))?;
        let title = new_title
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("{} (Fork)", source.title));
        let now = Self::now_ms();
        let forked = self.create_bot_thread(GroupThreadRecord {
            id: format!("thr_{}", &Uuid::new_v4().simple().to_string()[..12]),
            room_kind: source.room_kind.clone(),
            room_id: source.room_id.clone(),
            title,
            parent_thread_id: Some(source.id.clone()),
            fork_from_message_id: from_message_id
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            status: "active".to_string(),
            active_dispatch_id: None,
            created_at: now,
            updated_at: now,
        })?;

        let source_msgs = self.list_bot_chat_messages_for_thread(
            &source.room_kind,
            &source.room_id,
            &source.id,
            500,
        )?;
        let slice: Vec<BotChatMessageRecord> = if let Some(stop_id) =
            from_message_id.map(str::trim).filter(|s| !s.is_empty())
        {
            if let Some(pos) = source_msgs.iter().position(|m| m.id == stop_id) {
                source_msgs.into_iter().take(pos + 1).collect()
            } else {
                source_msgs
            }
        } else {
            source_msgs
        };

        let mut copied = 0usize;
        for mut m in slice {
            m.id = format!("bmsg_{}", Uuid::new_v4().simple());
            m.thread_id = Some(forked.id.clone());
            self.append_bot_chat_message(&m)?;
            copied += 1;
        }
        Ok((forked, copied))
    }

    pub fn delete_bot_thread(&self, thread_id: &str) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let _ = conn.execute("DELETE FROM bot_thread_worktrees WHERE thread_id = ?1", [thread_id]);
        let _ = conn.execute("DELETE FROM bot_turn_dispatches WHERE thread_id = ?1", [thread_id]);
        let _ = conn.execute("DELETE FROM bot_chat_messages WHERE thread_id = ?1", [thread_id]);
        let changed = conn
            .execute("DELETE FROM bot_threads WHERE id = ?1", [thread_id])
            .map_err(|e| e.to_string())?;
        Ok(changed > 0)
    }

    pub fn upsert_bot_thread_worktree(
        &self,
        mut wt: BotThreadWorktreeRecord,
    ) -> Result<BotThreadWorktreeRecord, String> {
        wt.updated_at = Self::now_ms();
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.execute(
            "INSERT INTO bot_thread_worktrees
              (thread_id, bot_id, host_env_id, agent_session_id, worktree_path, git_branch, last_checkpoint_ref, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(thread_id, bot_id) DO UPDATE SET
               host_env_id = excluded.host_env_id,
               agent_session_id = excluded.agent_session_id,
               worktree_path = excluded.worktree_path,
               git_branch = excluded.git_branch,
               last_checkpoint_ref = excluded.last_checkpoint_ref,
               updated_at = excluded.updated_at",
            params![
                wt.thread_id,
                wt.bot_id,
                wt.host_env_id,
                wt.agent_session_id,
                wt.worktree_path,
                wt.git_branch,
                wt.last_checkpoint_ref,
                wt.updated_at as i64
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(wt)
    }

    pub fn list_bot_thread_worktrees(
        &self,
        thread_id: &str,
    ) -> Result<Vec<BotThreadWorktreeRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT thread_id, bot_id, host_env_id, agent_session_id, worktree_path, git_branch, last_checkpoint_ref, updated_at
                 FROM bot_thread_worktrees WHERE thread_id = ?1 ORDER BY bot_id ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([thread_id], |r| {
                Ok(BotThreadWorktreeRecord {
                    thread_id: r.get(0)?,
                    bot_id: r.get(1)?,
                    host_env_id: r.get(2)?,
                    agent_session_id: r.get(3)?,
                    worktree_path: r.get(4)?,
                    git_branch: r.get(5)?,
                    last_checkpoint_ref: r.get(6)?,
                    updated_at: r.get::<_, i64>(7)? as u64,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    fn row_to_turn_dispatch(r: &rusqlite::Row<'_>) -> rusqlite::Result<TurnDispatchRecord> {
        let plat_s: String = r.get(6)?;
        let platform = AgentPlatformKind::parse_loose(&plat_s).unwrap_or_default();
        let handed_json: String = r.get(15)?;
        let handed_off_bot_ids: Vec<String> = serde_json::from_str(&handed_json).unwrap_or_default();
        Ok(TurnDispatchRecord {
            operation_id: r.get(0)?,
            dispatch_id: r.get(1)?,
            thread_id: r.get(2)?,
            round_no: r.get::<_, i64>(3)?.max(0) as u32,
            bot_id: r.get(4)?,
            host_env_id: r.get(5)?,
            platform,
            agent_session_id: r.get(7)?,
            worktree_path: r.get(8)?,
            model_used: r.get(9)?,
            triggered_by_message_id: r.get(10)?,
            triggered_by_actor: r.get(11)?,
            status: r.get(12)?,
            pending_ask_id: r.get(13)?,
            fence_token: r.get::<_, Option<i64>>(14)?.map(|v| v.max(0) as u64),
            handed_off_bot_ids,
            tokens_in: r.get::<_, Option<i64>>(16)?.map(|v| v.max(0) as u64),
            tokens_out: r.get::<_, Option<i64>>(17)?.map(|v| v.max(0) as u64),
            duration_ms: r.get::<_, Option<i64>>(18)?.map(|v| v.max(0) as u64),
            error_code: r.get(19)?,
            error_message: r.get(20)?,
            created_at: r.get::<_, i64>(21)? as u64,
            finished_at: r.get::<_, Option<i64>>(22)?.map(|v| v.max(0) as u64),
        })
    }

    pub fn upsert_turn_dispatch(&self, rec: &TurnDispatchRecord) -> Result<(), String> {
        let handed_json =
            serde_json::to_string(&rec.handed_off_bot_ids).map_err(|e| e.to_string())?;
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.execute(
            "INSERT INTO bot_turn_dispatches
              (operation_id, dispatch_id, thread_id, round_no, bot_id, host_env_id, platform,
               agent_session_id, worktree_path, model_used, triggered_by_message_id,
               triggered_by_actor, status, pending_ask_id, fence_token, handed_off_bot_ids_json,
               tokens_in, tokens_out, duration_ms, error_code, error_message, created_at, finished_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23)
             ON CONFLICT(operation_id) DO UPDATE SET
               status = excluded.status,
               agent_session_id = excluded.agent_session_id,
               worktree_path = excluded.worktree_path,
               model_used = excluded.model_used,
               pending_ask_id = excluded.pending_ask_id,
               fence_token = excluded.fence_token,
               handed_off_bot_ids_json = excluded.handed_off_bot_ids_json,
               tokens_in = excluded.tokens_in,
               tokens_out = excluded.tokens_out,
               duration_ms = excluded.duration_ms,
               error_code = excluded.error_code,
               error_message = excluded.error_message,
               finished_at = excluded.finished_at",
            params![
                rec.operation_id,
                rec.dispatch_id,
                rec.thread_id,
                rec.round_no as i64,
                rec.bot_id,
                rec.host_env_id,
                rec.platform.as_str(),
                rec.agent_session_id,
                rec.worktree_path,
                rec.model_used,
                rec.triggered_by_message_id,
                rec.triggered_by_actor,
                rec.status,
                rec.pending_ask_id,
                rec.fence_token.map(|v| v as i64),
                handed_json,
                rec.tokens_in.map(|v| v as i64),
                rec.tokens_out.map(|v| v as i64),
                rec.duration_ms.map(|v| v as i64),
                rec.error_code,
                rec.error_message,
                rec.created_at as i64,
                rec.finished_at.map(|v| v as i64)
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_turn_dispatches_by_group(
        &self,
        group_id: &str,
        limit: usize,
    ) -> Result<Vec<TurnDispatchRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let cap = limit.clamp(1, 500) as i64;
        let mut stmt = conn
            .prepare(
                "SELECT operation_id, dispatch_id, thread_id, round_no, bot_id, host_env_id, platform,
                        agent_session_id, worktree_path, model_used, triggered_by_message_id,
                        triggered_by_actor, status, pending_ask_id, fence_token, handed_off_bot_ids_json,
                        tokens_in, tokens_out, duration_ms, error_code, error_message, created_at, finished_at
                 FROM bot_turn_dispatches
                 WHERE thread_id = ?1 OR thread_id IN (SELECT id FROM bot_threads WHERE room_kind = 'group' AND room_id = ?1)
                 ORDER BY created_at DESC LIMIT ?2",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![group_id, cap], Self::row_to_turn_dispatch)
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    pub fn clear_bot_chat_messages(&self, room_kind: &str, room_id: &str) -> Result<usize, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let n = conn
            .execute(
                "DELETE FROM bot_chat_messages WHERE room_kind = ?1 AND room_id = ?2",
                params![room_kind, room_id],
            )
            .map_err(|e| e.to_string())?;
        Ok(n)
    }

    pub fn update_bot_chat_dispatched_ref(
        &self,
        id: &str,
        dispatched_ref: &str,
    ) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let n = conn
            .execute(
                "UPDATE bot_chat_messages SET dispatched_ref = ?1 WHERE id = ?2",
                params![dispatched_ref, id],
            )
            .map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    pub fn upsert_gateway_tool_invocation(
        &self,
        rec: &GatewayToolInvocationRecord,
    ) -> Result<(), String> {
        let risk_str = match rec.risk_level {
            RiskLevel::Low => "low",
            RiskLevel::Medium => "medium",
            RiskLevel::High => "high",
            RiskLevel::Critical => "critical",
        };
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.execute(
            "INSERT OR REPLACE INTO gateway_tool_invocations (
                id, session_id, client_id, tool_name, args_json, required_level,
                risk_level, status, ask_id, fence_token, turn_id, result_text,
                error_text, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                rec.id,
                rec.session_id,
                rec.client_id,
                rec.tool_name,
                rec.args_json,
                rec.required_level,
                risk_str,
                rec.status,
                rec.ask_id,
                rec.fence_token.map(|v| v as i64),
                rec.turn_id,
                rec.result_text,
                rec.error_text,
                rec.created_at as i64,
                rec.updated_at as i64,
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn row_to_gateway_tool_invocation(
        r: &rusqlite::Row<'_>,
    ) -> rusqlite::Result<GatewayToolInvocationRecord> {
        let risk_s: String = r.get(6)?;
        let risk_level = match risk_s.as_str() {
            "low" => RiskLevel::Low,
            "high" => RiskLevel::High,
            "critical" => RiskLevel::Critical,
            _ => RiskLevel::Medium,
        };
        Ok(GatewayToolInvocationRecord {
            id: r.get(0)?,
            session_id: r.get(1)?,
            client_id: r.get(2)?,
            tool_name: r.get(3)?,
            args_json: r.get(4)?,
            required_level: r.get(5)?,
            risk_level,
            status: r.get(7)?,
            ask_id: r.get(8)?,
            fence_token: r.get::<_, Option<i64>>(9)?.map(|v| v.max(0) as u64),
            turn_id: r.get(10)?,
            result_text: r.get(11)?,
            error_text: r.get(12)?,
            created_at: r.get::<_, i64>(13)?.max(0) as u64,
            updated_at: r.get::<_, i64>(14)?.max(0) as u64,
        })
    }

    pub fn get_gateway_tool_invocation(
        &self,
        id: &str,
    ) -> Result<Option<GatewayToolInvocationRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.query_row(
            "SELECT id, session_id, client_id, tool_name, args_json, required_level,
                    risk_level, status, ask_id, fence_token, turn_id, result_text,
                    error_text, created_at, updated_at
             FROM gateway_tool_invocations WHERE id = ?1",
            [id],
            Self::row_to_gateway_tool_invocation,
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn get_gateway_tool_invocation_by_ask(
        &self,
        ask_id: &str,
    ) -> Result<Option<GatewayToolInvocationRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.query_row(
            "SELECT id, session_id, client_id, tool_name, args_json, required_level,
                    risk_level, status, ask_id, fence_token, turn_id, result_text,
                    error_text, created_at, updated_at
             FROM gateway_tool_invocations WHERE ask_id = ?1",
            [ask_id],
            Self::row_to_gateway_tool_invocation,
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn list_gateway_tool_invocations(
        &self,
        session_id: Option<&str>,
        limit: usize,
    ) -> Result<Vec<GatewayToolInvocationRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let lim = limit.clamp(1, 200) as i64;
        if let Some(sid) = session_id.map(str::trim).filter(|s| !s.is_empty()) {
            let mut stmt = conn
                .prepare(
                    "SELECT id, session_id, client_id, tool_name, args_json, required_level,
                            risk_level, status, ask_id, fence_token, turn_id, result_text,
                            error_text, created_at, updated_at
                     FROM gateway_tool_invocations WHERE session_id = ?1
                     ORDER BY created_at DESC LIMIT ?2",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![sid, lim], Self::row_to_gateway_tool_invocation)
                .map_err(|e| e.to_string())?;
            return Ok(rows.flatten().collect());
        }
        let mut stmt = conn
            .prepare(
                "SELECT id, session_id, client_id, tool_name, args_json, required_level,
                        risk_level, status, ask_id, fence_token, turn_id, result_text,
                        error_text, created_at, updated_at
                 FROM gateway_tool_invocations
                 ORDER BY created_at DESC LIMIT ?1",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([lim], Self::row_to_gateway_tool_invocation)
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn insert_workflow_evidence(&self, rec: &WorkflowEvidenceRecord) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.execute(
            "INSERT OR REPLACE INTO workflow_evidence (
                id, run_id, workflow_id, source, gate, status, passed, summary, details_json, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                rec.id,
                rec.run_id,
                rec.workflow_id,
                rec.source,
                rec.gate,
                rec.status,
                if rec.passed { 1i64 } else { 0i64 },
                rec.summary,
                rec.details_json,
                rec.created_at as i64,
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn row_to_workflow_evidence(r: &rusqlite::Row<'_>) -> rusqlite::Result<WorkflowEvidenceRecord> {
        Ok(WorkflowEvidenceRecord {
            id: r.get(0)?,
            run_id: r.get(1)?,
            workflow_id: r.get(2)?,
            source: r.get(3)?,
            gate: r.get(4)?,
            status: r.get(5)?,
            passed: r.get::<_, i64>(6)? != 0,
            summary: r.get(7)?,
            details_json: r.get(8)?,
            created_at: r.get::<_, i64>(9)?.max(0) as u64,
        })
    }

    pub fn list_workflow_evidence(
        &self,
        run_id: Option<&str>,
        limit: usize,
    ) -> Result<Vec<WorkflowEvidenceRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let lim = limit.clamp(1, 200) as i64;
        if let Some(rid) = run_id.map(str::trim).filter(|s| !s.is_empty()) {
            let mut stmt = conn
                .prepare(
                    "SELECT id, run_id, workflow_id, source, gate, status, passed, summary, details_json, created_at
                     FROM workflow_evidence WHERE run_id = ?1
                     ORDER BY created_at DESC, rowid DESC LIMIT ?2",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![rid, lim], Self::row_to_workflow_evidence)
                .map_err(|e| e.to_string())?;
            return Ok(rows.flatten().collect());
        }
        let mut stmt = conn
            .prepare(
                "SELECT id, run_id, workflow_id, source, gate, status, passed, summary, details_json, created_at
                 FROM workflow_evidence ORDER BY created_at DESC, rowid DESC LIMIT ?1",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([lim], Self::row_to_workflow_evidence)
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    // --- MVP-3: Persistent Workflow Runs & Scoped External MCP Gateway Clients ---

    fn row_to_workflow_run(r: &rusqlite::Row<'_>) -> rusqlite::Result<WorkflowRunRecord> {
        let gates_json: String = r.get(5)?;
        let required_gates: Vec<String> = serde_json::from_str(&gates_json).unwrap_or_default();
        Ok(WorkflowRunRecord {
            run_id: r.get(0)?,
            workflow_id: r.get(1)?,
            workflow_name: r.get(2)?,
            project_id: r.get(3)?,
            objective: r.get(4)?,
            required_gates,
            status: r.get(6)?,
            current_stage_key: r.get(7)?,
            evidence_passed_count: r.get::<_, i64>(8)?.max(0) as usize,
            evidence_total_count: r.get::<_, i64>(9)?.max(0) as usize,
            created_at: r.get::<_, i64>(10)?.max(0) as u64,
            updated_at: r.get::<_, i64>(11)?.max(0) as u64,
            completed_at: r.get::<_, Option<i64>>(12)?.map(|v| v.max(0) as u64),
        })
    }

    pub fn upsert_workflow_run(&self, rec: &WorkflowRunRecord) -> Result<(), String> {
        let gates_json =
            serde_json::to_string(&rec.required_gates).map_err(|e| e.to_string())?;
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.execute(
            "INSERT INTO workflow_runs (
                run_id, workflow_id, workflow_name, project_id, objective, required_gates_json,
                status, current_stage_key, evidence_passed_count, evidence_total_count,
                created_at, updated_at, completed_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
             ON CONFLICT(run_id) DO UPDATE SET
                status = excluded.status,
                current_stage_key = excluded.current_stage_key,
                evidence_passed_count = excluded.evidence_passed_count,
                evidence_total_count = excluded.evidence_total_count,
                updated_at = excluded.updated_at,
                completed_at = excluded.completed_at",
            params![
                rec.run_id,
                rec.workflow_id,
                rec.workflow_name,
                rec.project_id,
                rec.objective,
                gates_json,
                rec.status,
                rec.current_stage_key,
                rec.evidence_passed_count as i64,
                rec.evidence_total_count as i64,
                rec.created_at as i64,
                rec.updated_at as i64,
                rec.completed_at.map(|v| v as i64),
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn get_workflow_run(&self, run_id: &str) -> Result<Option<WorkflowRunRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.query_row(
            "SELECT run_id, workflow_id, workflow_name, project_id, objective, required_gates_json,
                    status, current_stage_key, evidence_passed_count, evidence_total_count,
                    created_at, updated_at, completed_at
             FROM workflow_runs WHERE run_id = ?1",
            [run_id],
            Self::row_to_workflow_run,
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn list_workflow_runs(&self, limit: usize) -> Result<Vec<WorkflowRunRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let lim = limit.clamp(1, 200) as i64;
        let mut stmt = conn
            .prepare(
                "SELECT run_id, workflow_id, workflow_name, project_id, objective, required_gates_json,
                        status, current_stage_key, evidence_passed_count, evidence_total_count,
                        created_at, updated_at, completed_at
                 FROM workflow_runs ORDER BY updated_at DESC LIMIT ?1",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([lim], Self::row_to_workflow_run)
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn update_workflow_run_progress(
        &self,
        run_id: &str,
        status: &str,
        current_stage_key: Option<&str>,
        evidence_passed_count: usize,
        evidence_total_count: usize,
        completed_at: Option<u64>,
    ) -> Result<bool, String> {
        let now = Self::now_ms() as i64;
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let changed = conn
            .execute(
                "UPDATE workflow_runs
                 SET status = ?1,
                     current_stage_key = COALESCE(?2, current_stage_key),
                     evidence_passed_count = ?3,
                     evidence_total_count = ?4,
                     updated_at = ?5,
                     completed_at = COALESCE(?6, completed_at)
                 WHERE run_id = ?7",
                params![
                    status,
                    current_stage_key,
                    evidence_passed_count as i64,
                    evidence_total_count as i64,
                    now,
                    completed_at.map(|v| v as i64),
                    run_id
                ],
            )
            .map_err(|e| e.to_string())?;
        Ok(changed > 0)
    }

    fn row_to_gateway_client(r: &rusqlite::Row<'_>) -> rusqlite::Result<GatewayClientRecord> {
        let ws_json: String = r.get(6)?;
        let disabled_json: String = r.get(7)?;
        Ok(GatewayClientRecord {
            client_id: r.get(0)?,
            name: r.get(1)?,
            token_prefix: r.get(2)?,
            max_level: r.get(3)?,
            active_level: r.get(4)?,
            tool_profile: r.get(5)?,
            allowed_workspaces: serde_json::from_str(&ws_json).unwrap_or_default(),
            disabled_tools: serde_json::from_str(&disabled_json).unwrap_or_default(),
            revoked: r.get::<_, i64>(8)? != 0,
            expires_at: r.get::<_, Option<i64>>(9)?.map(|v| v.max(0) as u64),
            last_used_at: r.get::<_, Option<i64>>(10)?.map(|v| v.max(0) as u64),
            request_count: r.get::<_, i64>(11)?.max(0) as u64,
            created_at: r.get::<_, i64>(12)?.max(0) as u64,
            updated_at: r.get::<_, i64>(13)?.max(0) as u64,
        })
    }

    pub fn create_gateway_client(
        &self,
        rec: &GatewayClientRecord,
        token_hash: &str,
    ) -> Result<(), String> {
        let ws_json =
            serde_json::to_string(&rec.allowed_workspaces).map_err(|e| e.to_string())?;
        let disabled_json =
            serde_json::to_string(&rec.disabled_tools).map_err(|e| e.to_string())?;
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.execute(
            "INSERT INTO gateway_clients (
                client_id, name, token_hash, token_prefix, max_level, active_level, tool_profile,
                allowed_workspaces_json, disabled_tools_json, revoked, expires_at, last_used_at,
                request_count, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                rec.client_id,
                rec.name,
                token_hash,
                rec.token_prefix,
                rec.max_level,
                rec.active_level,
                rec.tool_profile,
                ws_json,
                disabled_json,
                if rec.revoked { 1i64 } else { 0i64 },
                rec.expires_at.map(|v| v as i64),
                rec.last_used_at.map(|v| v as i64),
                rec.request_count as i64,
                rec.created_at as i64,
                rec.updated_at as i64,
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_gateway_clients(&self) -> Result<Vec<GatewayClientRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT client_id, name, token_prefix, max_level, active_level, tool_profile,
                        allowed_workspaces_json, disabled_tools_json, revoked, expires_at,
                        last_used_at, request_count, created_at, updated_at
                 FROM gateway_clients ORDER BY created_at DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], Self::row_to_gateway_client)
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn get_gateway_client(
        &self,
        client_id: &str,
    ) -> Result<Option<GatewayClientRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.query_row(
            "SELECT client_id, name, token_prefix, max_level, active_level, tool_profile,
                    allowed_workspaces_json, disabled_tools_json, revoked, expires_at,
                    last_used_at, request_count, created_at, updated_at
             FROM gateway_clients WHERE client_id = ?1",
            [client_id],
            Self::row_to_gateway_client,
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn find_gateway_client_by_token_hash(
        &self,
        token_hash: &str,
    ) -> Result<Option<GatewayClientRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.query_row(
            "SELECT client_id, name, token_prefix, max_level, active_level, tool_profile,
                    allowed_workspaces_json, disabled_tools_json, revoked, expires_at,
                    last_used_at, request_count, created_at, updated_at
             FROM gateway_clients WHERE token_hash = ?1",
            [token_hash],
            Self::row_to_gateway_client,
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn update_gateway_client(&self, rec: &GatewayClientRecord) -> Result<bool, String> {
        let ws_json =
            serde_json::to_string(&rec.allowed_workspaces).map_err(|e| e.to_string())?;
        let disabled_json =
            serde_json::to_string(&rec.disabled_tools).map_err(|e| e.to_string())?;
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let changed = conn
            .execute(
                "UPDATE gateway_clients
                 SET name = ?1,
                     max_level = ?2,
                     active_level = ?3,
                     tool_profile = ?4,
                     allowed_workspaces_json = ?5,
                     disabled_tools_json = ?6,
                     revoked = ?7,
                     expires_at = ?8,
                     updated_at = ?9
                 WHERE client_id = ?10",
                params![
                    rec.name,
                    rec.max_level,
                    rec.active_level,
                    rec.tool_profile,
                    ws_json,
                    disabled_json,
                    if rec.revoked { 1i64 } else { 0i64 },
                    rec.expires_at.map(|v| v as i64),
                    rec.updated_at as i64,
                    rec.client_id
                ],
            )
            .map_err(|e| e.to_string())?;
        Ok(changed > 0)
    }

    pub fn rotate_gateway_client_token(
        &self,
        client_id: &str,
        new_token_hash: &str,
        new_token_prefix: &str,
    ) -> Result<bool, String> {
        let now = Self::now_ms() as i64;
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let changed = conn
            .execute(
                "UPDATE gateway_clients
                 SET token_hash = ?1, token_prefix = ?2, revoked = 0, updated_at = ?3
                 WHERE client_id = ?4",
                params![new_token_hash, new_token_prefix, now, client_id],
            )
            .map_err(|e| e.to_string())?;
        Ok(changed > 0)
    }

    pub fn touch_gateway_client_usage(&self, client_id: &str) -> Result<(), String> {
        let now = Self::now_ms() as i64;
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.execute(
            "UPDATE gateway_clients SET last_used_at = ?1, request_count = request_count + 1 WHERE client_id = ?2",
            params![now, client_id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn delete_gateway_client(&self, client_id: &str) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let changed = conn
            .execute("DELETE FROM gateway_clients WHERE client_id = ?1", [client_id])
            .map_err(|e| e.to_string())?;
        Ok(changed > 0)
    }

    fn row_to_pet_binding(r: &rusqlite::Row<'_>) -> rusqlite::Result<PetAgentBindingRecord> {
        Ok(PetAgentBindingRecord {
            pet_id: r.get(0)?,
            display_name: r.get(1)?,
            persona_prompt: r.get(2)?,
            agent_definition_id: r.get(3)?,
            runtime_client: r.get(4)?,
            provider_id: r.get(5)?,
            model: r.get(6)?,
            session_id: r.get(7)?,
            project_id: r.get(8)?,
            voice_lang: r.get(9)?,
            voice_name: r.get(10)?,
            voice_rate: r.get(11)?,
            auto_speak: r.get::<_, i64>(12)? != 0,
            continuous_voice: r.get::<_, i64>(13)? != 0,
            updated_at: r.get::<_, i64>(14)?.max(0) as u64,
        })
    }

    pub fn list_pet_bindings(&self) -> Result<Vec<PetAgentBindingRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT pet_id, display_name, persona_prompt, agent_definition_id, runtime_client,
                        provider_id, model, session_id, project_id, voice_lang, voice_name,
                        voice_rate, auto_speak, continuous_voice, updated_at
                 FROM pet_agent_bindings
                 ORDER BY CASE WHEN pet_id = 'pip' THEN 0 ELSE 1 END, updated_at DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], Self::row_to_pet_binding)
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn get_pet_binding(&self, pet_id: &str) -> Result<Option<PetAgentBindingRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.query_row(
            "SELECT pet_id, display_name, persona_prompt, agent_definition_id, runtime_client,
                    provider_id, model, session_id, project_id, voice_lang, voice_name,
                    voice_rate, auto_speak, continuous_voice, updated_at
             FROM pet_agent_bindings WHERE pet_id = ?1",
            [pet_id],
            Self::row_to_pet_binding,
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn upsert_pet_binding(&self, rec: &PetAgentBindingRecord) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.execute(
            "INSERT OR REPLACE INTO pet_agent_bindings (
                pet_id, display_name, persona_prompt, agent_definition_id, runtime_client,
                provider_id, model, session_id, project_id, voice_lang, voice_name,
                voice_rate, auto_speak, continuous_voice, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                rec.pet_id,
                rec.display_name,
                rec.persona_prompt,
                rec.agent_definition_id,
                rec.runtime_client,
                rec.provider_id,
                rec.model,
                rec.session_id,
                rec.project_id,
                rec.voice_lang,
                rec.voice_name,
                rec.voice_rate.clamp(0.6, 1.8),
                if rec.auto_speak { 1i64 } else { 0i64 },
                if rec.continuous_voice { 1i64 } else { 0i64 },
                rec.updated_at as i64,
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn delete_pet_binding(&self, pet_id: &str) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let deleted = conn
            .execute("DELETE FROM pet_agent_bindings WHERE pet_id = ?1", [pet_id])
            .map_err(|e| e.to_string())?;
        Ok(deleted > 0)
    }

    pub fn append_pet_conversation_turn(
        &self,
        turn: &PetConversationTurnRecord,
    ) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let role = match turn.role.as_str() {
            "user" | "assistant" | "system" => turn.role.as_str(),
            _ => "assistant",
        };
        conn.execute(
            "INSERT OR REPLACE INTO pet_conversations (
                id, pet_id, role, content, source, dispatched_session_id, model, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                turn.id,
                turn.pet_id,
                role,
                turn.content,
                turn.source,
                turn.dispatched_session_id,
                turn.model,
                turn.created_at as i64,
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_pet_conversation_turns(
        &self,
        pet_id: &str,
        limit: usize,
    ) -> Result<Vec<PetConversationTurnRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let lim = limit.clamp(1, 200) as i64;
        let mut stmt = conn
            .prepare(
                "SELECT id, pet_id, role, content, source, dispatched_session_id, model, created_at
                 FROM (
                   SELECT id, pet_id, role, content, source, dispatched_session_id, model, created_at
                   FROM pet_conversations
                   WHERE pet_id = ?1
                   ORDER BY created_at DESC
                   LIMIT ?2
                 )
                 ORDER BY created_at ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![pet_id, lim], |r| {
                Ok(PetConversationTurnRecord {
                    id: r.get(0)?,
                    pet_id: r.get(1)?,
                    role: r.get(2)?,
                    content: r.get(3)?,
                    source: r.get(4)?,
                    dispatched_session_id: r.get(5)?,
                    model: r.get(6)?,
                    created_at: r.get::<_, i64>(7)?.max(0) as u64,
                })
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn clear_pet_conversation_turns(&self, pet_id: &str) -> Result<usize, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let n = conn
            .execute("DELETE FROM pet_conversations WHERE pet_id = ?1", [pet_id])
            .map_err(|e| e.to_string())?;
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use magpie_contracts::honesty::{OriginMode, SessionPhase, SessionSource, SourceKind};
    use serde_json::json;

    fn tmp_db(label: &str) -> (std::path::PathBuf, Storage) {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("magpie-storage-{label}-{nanos}"));
        let db_path = dir.join("deck.sqlite");
        let st = Storage::open(&db_path).expect("open storage");
        (dir, st)
    }

    #[test]
    fn projects_agents_fts5_events_and_usage_ledger_crud() {
        let (dir, st) = tmp_db("crud");

        // 1. Starter templates seeded automatically
        let defs = st.list_agent_definitions().unwrap();
        assert_eq!(defs.len(), 4);
        assert!(defs.iter().all(|d| d.is_template));
        assert!(defs.iter().any(|d| d.name == "Claude Architect"));
        assert!(defs.iter().any(|d| d.name == "Codex Coder"));
        assert!(defs.iter().any(|d| d.name == "DSH Reviewer"));
        assert!(defs.iter().any(|d| d.name == "OpenCode Researcher"));

        // 2. Project CRUD
        let proj = st
            .create_project(
                "Magpie Deck".to_string(),
                "/repo/magpie-deck".to_string(),
                "git".to_string(),
                Some("main".to_string()),
                Some("AGENTS.md".to_string()),
                Some(25.0),
            )
            .unwrap();
        assert_eq!(st.list_projects().unwrap().len(), 1);
        assert_eq!(st.get_project(&proj.id).unwrap().unwrap().name, "Magpie Deck");

        // 3. Custom AgentDefinition & AgentInstance
        let custom_def = st
            .upsert_agent_definition(
                None,
                Some(proj.id.clone()),
                "Custom Tester".to_string(),
                "qa".to_string(),
                "codex".to_string(),
                Some("gpt-5.3-codex".to_string()),
                Some("high".to_string()),
                "Run tests".to_string(),
                "pip".to_string(),
                "{}".to_string(),
                false,
            )
            .unwrap();
        assert!(st.get_agent_definition(&custom_def.id).unwrap().is_some());
        assert!(st.delete_agent_definition(&custom_def.id).unwrap());

        let inst = AgentInstanceRecord {
            id: "inst_1".to_string(),
            definition_id: Some("tpl_codex_coder".to_string()),
            project_id: Some(proj.id.clone()),
            device_id: "env_1".to_string(),
            client: "codex".to_string(),
            model: Some("gpt-5.3-codex".to_string()),
            reasoning_effort: Some("high".to_string()),
            session_id: Some("sess_fts_1".to_string()),
            worktree_path: "/repo/magpie-deck".to_string(),
            pid: Some(999),
            pty_id: None,
            status: "running".to_string(),
            exit_code: None,
            started_at: 1000,
            updated_at: 1000,
            last_heartbeat_at: 1000,
        };
        st.upsert_agent_instance(&inst).unwrap();
        assert_eq!(st.list_agent_instances().unwrap().len(), 1);

        // 4. FTS5 session indexing & search (including hyphenated query)
        let sess = UnifiedSession {
            id: "sess_fts_1".to_string(),
            environment_id: "env_1".to_string(),
            host_label: "HOST".to_string(),
            client: "claude".to_string(),
            origin_mode: OriginMode::AttachedExternal,
            title: "Refactor magpie-deck supervisor".to_string(),
            project_path: "/repo/magpie-deck".to_string(),
            worktree_path: None,
            phase: SessionPhase::Running,
            source: SessionSource {
                kind: SourceKind::Transcript,
                verified: true,
                observed_at: 1000,
            },
            unknown: None,
            last_seq: 1,
            updated_at: 1000,
        };
        st.upsert_session(&sess).unwrap();
        let hits = st.search_sessions_fts("magpie-deck supervisor", 10).unwrap();
        assert_eq!(hits, vec!["sess_fts_1"]);

        // 5. Events persistence + idempotency + replay + prune
        let ev1 = st
            .append_event("env_1", "settings", None, &json!({"hudMode": "dock"}), Some("idem-1"), 1000)
            .unwrap();
        let ev1_dup = st
            .append_event("env_1", "settings", None, &json!({"hudMode": "bar"}), Some("idem-1"), 1001)
            .unwrap();
        assert_eq!(ev1.seq, ev1_dup.seq);
        let ev2 = st
            .append_event("env_1", "asks", Some("ask_1"), &json!({"ok": true}), None, 1002)
            .unwrap();
        assert!(ev2.seq > ev1.seq);
        assert_eq!(st.list_events_since(ev1.seq, 10).unwrap().len(), 1);
        assert_eq!(st.prune_events_keep_latest(1).unwrap(), 1);
        assert_eq!(st.list_events_since(0, 10).unwrap().len(), 1);

        // 6. Usage ledger honesty: unpriced stays None (never $0.00)
        let now = 2_000_000_000_000_i64;
        let entries = vec![UsageLedgerEntry {
            entry_id: "ul_0".to_string(),
            session_id: "s1".to_string(),
            provider: "custom".to_string(),
            model: "mystery-model".to_string(),
            tokens_in: 500,
            tokens_out: 100,
            cache_read: 0,
            cache_write: 0,
            cost_usd: None,
            cost_quality: "unknown".to_string(),
            price_snap_at: None,
            observed_at: now - 1000,
            cache_saved_usd: 0.0,
            latency_ms: Some(42.0),
            ttft_ms: None,
            is_error: false,
        }];
        assert_eq!(st.insert_usage_entries(&entries).unwrap(), 1);
        let sum = st.summarize_usage_ledger("24h", now).unwrap();
        assert_eq!(sum.cost.usd, None);
        assert_eq!(sum.cost.priced, 0);
        assert_eq!(sum.cost.unpriced, 1);
        assert_eq!(sum.cost.unpriced_models[0].0, "mystery-model");

        st.set_meta_counter("usage_jsonl_offset", 1234).unwrap();
        assert_eq!(st.get_meta_counter("usage_jsonl_offset").unwrap(), Some(1234));

        assert!(st.delete_project(&proj.id).unwrap());
        drop(st);
        let _ = fs::remove_dir_all(&dir);
    }
}
