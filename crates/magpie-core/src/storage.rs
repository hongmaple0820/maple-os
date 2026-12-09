use std::fs;
use std::path::Path;
use std::sync::Mutex;

use magpie_contracts::approvals::{
    validate_approval_decision, ApprovalAsk, AskKind, AskStatus, DecisionError, DecisionRequest,
    RiskLevel,
};
use magpie_contracts::honesty::{enforce_honesty, UnifiedSession};
use magpie_contracts::mesh::{MeshPeer, MeshRoute};
use magpie_contracts::settings::HudSettings;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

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
               channel        TEXT NOT NULL CHECK (channel IN ('wecom', 'wechat-kf', 'qq-official', 'qq-onebot', 'bilibili-dm')),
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
             );",
        )
        .map_err(|e| format!("init schema failed: {e}"))?;

        Ok(Self {
            conn: Mutex::new(conn),
        })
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

        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.execute(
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
}
