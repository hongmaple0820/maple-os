//! Host-Side Durable Attention Ledger (`AttentionLedger`).
//!
//! Ensures pending human approvals, questions, turn failures, and completion notices survive
//! renderer refreshes and host restarts. Supports:
//! - Idempotent creation keyed by `(session_id, source_id)` so event replays never spawn duplicate items.
//! - Monotonic optimistic `revision` fencing on `ack` / `resolve` / `dismiss`.
//! - Double-answer prevention: once `Resolved` or `Dismissed`, further mutations fail loudly with `ALREADY_SETTLED`.
//! - Optional `outbox_id` linkage for at-least-once notification delivery tracking.

use std::path::Path;
use std::sync::Mutex;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::events::now_ms;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttentionKind {
    Approval,
    Question,
    Failed,
    Completed,
}

impl AttentionKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Approval => "approval",
            Self::Question => "question",
            Self::Failed => "failed",
            Self::Completed => "completed",
        }
    }

    fn parse(raw: &str) -> Result<Self, String> {
        match raw {
            "approval" => Ok(Self::Approval),
            "question" => Ok(Self::Question),
            "failed" => Ok(Self::Failed),
            "completed" => Ok(Self::Completed),
            other => Err(format!("INVALID_ATTENTION_KIND: unknown kind `{other}`")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttentionStatus {
    Pending,
    Acked,
    Resolved,
    Dismissed,
}

impl AttentionStatus {
    fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Acked => "acked",
            Self::Resolved => "resolved",
            Self::Dismissed => "dismissed",
        }
    }

    fn parse(raw: &str) -> Result<Self, String> {
        match raw {
            "pending" => Ok(Self::Pending),
            "acked" => Ok(Self::Acked),
            "resolved" => Ok(Self::Resolved),
            "dismissed" => Ok(Self::Dismissed),
            other => Err(format!("INVALID_ATTENTION_STATUS: unknown status `{other}`")),
        }
    }

    pub fn is_settled(self) -> bool {
        matches!(self, Self::Resolved | Self::Dismissed)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttentionEntry {
    pub id: String,
    pub session_id: String,
    pub source_id: String,
    pub kind: AttentionKind,
    pub status: AttentionStatus,
    pub title: String,
    pub summary: String,
    pub payload_json: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution_json: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outbox_id: Option<String>,
    pub revision: u64,
    pub created_at: u64,
    pub updated_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acked_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_at: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttentionRecordInput {
    pub session_id: String,
    pub source_id: String,
    pub kind: AttentionKind,
    pub title: String,
    pub summary: String,
    #[serde(default)]
    pub payload_json: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outbox_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttentionRecordResult {
    pub entry: AttentionEntry,
    pub deduplicated: bool,
}

/// Durable SQLite WAL Attention Ledger owned by the Host process.
pub struct AttentionLedger {
    conn: Mutex<Connection>,
}

impl AttentionLedger {
    pub fn open(db_path: &Path) -> Result<Self, String> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("create attention db dir failed: {e}"))?;
        }
        let conn = Connection::open(db_path)
            .map_err(|e| format!("open attention sqlite failed: {e}"))?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA busy_timeout = 5000;
             CREATE TABLE IF NOT EXISTS kernel_attention_ledger (
               id              TEXT PRIMARY KEY,
               session_id      TEXT NOT NULL,
               source_id       TEXT NOT NULL,
               kind            TEXT NOT NULL,
               status          TEXT NOT NULL,
               title           TEXT NOT NULL,
               summary         TEXT NOT NULL,
               payload_json    TEXT NOT NULL,
               resolution_json TEXT,
               outbox_id       TEXT,
               revision        INTEGER NOT NULL,
               created_at      INTEGER NOT NULL,
               updated_at      INTEGER NOT NULL,
               acked_at        INTEGER,
               resolved_at     INTEGER,
               UNIQUE (session_id, source_id)
             );
             CREATE INDEX IF NOT EXISTS idx_kernel_attention_active
               ON kernel_attention_ledger (status, session_id, created_at ASC);
             CREATE INDEX IF NOT EXISTS idx_kernel_attention_replay
               ON kernel_attention_ledger (updated_at ASC, id ASC);",
        )
        .map_err(|e| format!("init kernel_attention_ledger failed: {e}"))?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub fn record(&self, input: AttentionRecordInput) -> Result<AttentionRecordResult, String> {
        let session_id = input.session_id.trim();
        let source_id = input.source_id.trim();
        if session_id.is_empty() {
            return Err("INVALID_ARGUMENT: session_id must not be empty".to_string());
        }
        if source_id.is_empty() {
            return Err("INVALID_ARGUMENT: source_id must not be empty".to_string());
        }

        let mut conn = self
            .conn
            .lock()
            .map_err(|_| "attention ledger lock poisoned".to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;

        if let Some(existing) = load_by_source(&tx, session_id, source_id)? {
            tx.commit().map_err(|e| e.to_string())?;
            return Ok(AttentionRecordResult {
                entry: existing,
                deduplicated: true,
            });
        }

        let now = now_ms();
        let id = format!("att_{}", &Uuid::new_v4().simple().to_string()[..12]);
        let payload_str = serde_json::to_string(&input.payload_json).map_err(|e| e.to_string())?;
        let outbox_id = input
            .outbox_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);

        tx.execute(
            "INSERT INTO kernel_attention_ledger (
               id, session_id, source_id, kind, status, title, summary,
               payload_json, resolution_json, outbox_id, revision,
               created_at, updated_at, acked_at, resolved_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL, ?9, 1, ?10, ?10, NULL, NULL)",
            params![
                id,
                session_id,
                source_id,
                input.kind.as_str(),
                AttentionStatus::Pending.as_str(),
                input.title,
                input.summary,
                payload_str,
                outbox_id,
                now as i64,
            ],
        )
        .map_err(|e| e.to_string())?;

        let entry = AttentionEntry {
            id,
            session_id: session_id.to_string(),
            source_id: source_id.to_string(),
            kind: input.kind,
            status: AttentionStatus::Pending,
            title: input.title,
            summary: input.summary,
            payload_json: input.payload_json,
            resolution_json: None,
            outbox_id,
            revision: 1,
            created_at: now,
            updated_at: now,
            acked_at: None,
            resolved_at: None,
        };
        tx.commit().map_err(|e| e.to_string())?;
        Ok(AttentionRecordResult {
            entry,
            deduplicated: false,
        })
    }

    pub fn ack(&self, id: &str, expected_revision: Option<u64>) -> Result<AttentionEntry, String> {
        let mut conn = self
            .conn
            .lock()
            .map_err(|_| "attention ledger lock poisoned".to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let mut entry = require_entry_for_update(&tx, id, expected_revision)?;
        if entry.status.is_settled() {
            return Err(format!(
                "ALREADY_SETTLED: attention `{id}` is already `{}`",
                entry.status.as_str()
            ));
        }
        if entry.status == AttentionStatus::Acked {
            tx.commit().map_err(|e| e.to_string())?;
            return Ok(entry);
        }

        let now = now_ms().max(entry.updated_at);
        entry.status = AttentionStatus::Acked;
        entry.revision = entry.revision.saturating_add(1);
        entry.acked_at = Some(now);
        entry.updated_at = now;

        tx.execute(
            "UPDATE kernel_attention_ledger
             SET status = ?1, revision = ?2, acked_at = ?3, updated_at = ?4
             WHERE id = ?5",
            params![
                entry.status.as_str(),
                entry.revision as i64,
                now as i64,
                now as i64,
                entry.id,
            ],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(entry)
    }

    pub fn resolve(
        &self,
        id: &str,
        resolution_json: Value,
        expected_revision: Option<u64>,
    ) -> Result<AttentionEntry, String> {
        self.settle(id, AttentionStatus::Resolved, Some(resolution_json), expected_revision)
    }

    pub fn dismiss(&self, id: &str, expected_revision: Option<u64>) -> Result<AttentionEntry, String> {
        self.settle(id, AttentionStatus::Dismissed, None, expected_revision)
    }

    fn settle(
        &self,
        id: &str,
        next_status: AttentionStatus,
        resolution_json: Option<Value>,
        expected_revision: Option<u64>,
    ) -> Result<AttentionEntry, String> {
        let mut conn = self
            .conn
            .lock()
            .map_err(|_| "attention ledger lock poisoned".to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let mut entry = require_entry_for_update(&tx, id, expected_revision)?;
        if entry.status.is_settled() {
            return Err(format!(
                "ALREADY_SETTLED: attention `{id}` is already `{}`",
                entry.status.as_str()
            ));
        }

        let now = now_ms().max(entry.updated_at);
        let res_str = resolution_json
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| e.to_string())?;
        entry.status = next_status;
        entry.revision = entry.revision.saturating_add(1);
        entry.resolution_json = resolution_json;
        entry.acked_at = entry.acked_at.or(Some(now));
        entry.resolved_at = Some(now);
        entry.updated_at = now;

        tx.execute(
            "UPDATE kernel_attention_ledger
             SET status = ?1, resolution_json = ?2, revision = ?3,
                 acked_at = ?4, resolved_at = ?5, updated_at = ?6
             WHERE id = ?7",
            params![
                entry.status.as_str(),
                res_str,
                entry.revision as i64,
                entry.acked_at.map(|v| v as i64),
                now as i64,
                now as i64,
                entry.id,
            ],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(entry)
    }

    pub fn attach_outbox_id(&self, id: &str, outbox_id: &str) -> Result<AttentionEntry, String> {
        let clean = outbox_id.trim();
        if clean.is_empty() {
            return Err("INVALID_ARGUMENT: outbox_id must not be empty".to_string());
        }
        let mut conn = self
            .conn
            .lock()
            .map_err(|_| "attention ledger lock poisoned".to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let mut entry = require_entry_for_update(&tx, id, None)?;
        let now = now_ms().max(entry.updated_at);
        entry.outbox_id = Some(clean.to_string());
        entry.revision = entry.revision.saturating_add(1);
        entry.updated_at = now;

        tx.execute(
            "UPDATE kernel_attention_ledger
             SET outbox_id = ?1, revision = ?2, updated_at = ?3
             WHERE id = ?4",
            params![clean, entry.revision as i64, now as i64, entry.id],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(entry)
    }

    pub fn get(&self, id: &str) -> Result<Option<AttentionEntry>, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "attention ledger lock poisoned".to_string())?;
        load_by_id(&conn, id)
    }

    pub fn list_active(&self, session_id: Option<&str>) -> Result<Vec<AttentionEntry>, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "attention ledger lock poisoned".to_string())?;
        let (sql, bind_session) = match session_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(s) => (
                "SELECT id, session_id, source_id, kind, status, title, summary,
                        payload_json, resolution_json, outbox_id, revision,
                        created_at, updated_at, acked_at, resolved_at
                 FROM kernel_attention_ledger
                 WHERE status IN ('pending', 'acked') AND session_id = ?1
                 ORDER BY CASE status WHEN 'pending' THEN 0 ELSE 1 END, created_at ASC, id ASC",
                Some(s.to_string()),
            ),
            None => (
                "SELECT id, session_id, source_id, kind, status, title, summary,
                        payload_json, resolution_json, outbox_id, revision,
                        created_at, updated_at, acked_at, resolved_at
                 FROM kernel_attention_ledger
                 WHERE status IN ('pending', 'acked')
                 ORDER BY CASE status WHEN 'pending' THEN 0 ELSE 1 END, created_at ASC, id ASC",
                None,
            ),
        };
        let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
        let rows = match bind_session {
            Some(s) => stmt.query_map([s], map_attention_row).map_err(|e| e.to_string())?,
            None => stmt.query_map([], map_attention_row).map_err(|e| e.to_string())?,
        };
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    pub fn list_for_session(
        &self,
        session_id: &str,
        include_settled: bool,
    ) -> Result<Vec<AttentionEntry>, String> {
        if !include_settled {
            return self.list_active(Some(session_id));
        }
        let conn = self
            .conn
            .lock()
            .map_err(|_| "attention ledger lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, session_id, source_id, kind, status, title, summary,
                        payload_json, resolution_json, outbox_id, revision,
                        created_at, updated_at, acked_at, resolved_at
                 FROM kernel_attention_ledger
                 WHERE session_id = ?1
                 ORDER BY created_at ASC, id ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([session_id.trim()], map_attention_row)
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    pub fn pending_count(&self, session_id: Option<&str>) -> Result<usize, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "attention ledger lock poisoned".to_string())?;
        let count: i64 = match session_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(s) => conn
                .query_row(
                    "SELECT COUNT(*) FROM kernel_attention_ledger
                     WHERE status = 'pending' AND session_id = ?1",
                    [s],
                    |r| r.get(0),
                )
                .map_err(|e| e.to_string())?,
            None => conn
                .query_row(
                    "SELECT COUNT(*) FROM kernel_attention_ledger WHERE status = 'pending'",
                    [],
                    |r| r.get(0),
                )
                .map_err(|e| e.to_string())?,
        };
        Ok(count.max(0) as usize)
    }

    pub fn replay_after(
        &self,
        after_updated_at_ms: u64,
        session_id: Option<&str>,
    ) -> Result<Vec<AttentionEntry>, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "attention ledger lock poisoned".to_string())?;
        let (sql, bind_session) = match session_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(s) => (
                "SELECT id, session_id, source_id, kind, status, title, summary,
                        payload_json, resolution_json, outbox_id, revision,
                        created_at, updated_at, acked_at, resolved_at
                 FROM kernel_attention_ledger
                 WHERE updated_at > ?1 AND session_id = ?2
                 ORDER BY updated_at ASC, id ASC",
                Some(s.to_string()),
            ),
            None => (
                "SELECT id, session_id, source_id, kind, status, title, summary,
                        payload_json, resolution_json, outbox_id, revision,
                        created_at, updated_at, acked_at, resolved_at
                 FROM kernel_attention_ledger
                 WHERE updated_at > ?1
                 ORDER BY updated_at ASC, id ASC",
                None,
            ),
        };
        let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
        let rows = match bind_session {
            Some(s) => stmt
                .query_map(params![after_updated_at_ms as i64, s], map_attention_row)
                .map_err(|e| e.to_string())?,
            None => stmt
                .query_map(params![after_updated_at_ms as i64], map_attention_row)
                .map_err(|e| e.to_string())?,
        };
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }
}

fn map_attention_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<AttentionEntry> {
    let kind_raw: String = r.get(3)?;
    let status_raw: String = r.get(4)?;
    let payload_raw: String = r.get(7)?;
    let resolution_raw: Option<String> = r.get(8)?;

    let to_sql_err = |col: usize, msg: String| {
        rusqlite::Error::FromSqlConversionFailure(
            col,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(std::io::ErrorKind::InvalidData, msg)),
        )
    };

    let kind = AttentionKind::parse(&kind_raw).map_err(|e| to_sql_err(3, e))?;
    let status = AttentionStatus::parse(&status_raw).map_err(|e| to_sql_err(4, e))?;
    let payload_json: Value =
        serde_json::from_str(&payload_raw).map_err(|e| to_sql_err(7, e.to_string()))?;
    let resolution_json = match resolution_raw {
        Some(raw) => Some(serde_json::from_str(&raw).map_err(|e| to_sql_err(8, e.to_string()))?),
        None => None,
    };

    Ok(AttentionEntry {
        id: r.get(0)?,
        session_id: r.get(1)?,
        source_id: r.get(2)?,
        kind,
        status,
        title: r.get(5)?,
        summary: r.get(6)?,
        payload_json,
        resolution_json,
        outbox_id: r.get(9)?,
        revision: r.get::<_, i64>(10)?.max(0) as u64,
        created_at: r.get::<_, i64>(11)?.max(0) as u64,
        updated_at: r.get::<_, i64>(12)?.max(0) as u64,
        acked_at: r.get::<_, Option<i64>>(13)?.map(|v| v.max(0) as u64),
        resolved_at: r.get::<_, Option<i64>>(14)?.map(|v| v.max(0) as u64),
    })
}

fn load_by_id(conn: &Connection, id: &str) -> Result<Option<AttentionEntry>, String> {
    conn.query_row(
        "SELECT id, session_id, source_id, kind, status, title, summary,
                payload_json, resolution_json, outbox_id, revision,
                created_at, updated_at, acked_at, resolved_at
         FROM kernel_attention_ledger WHERE id = ?1",
        [id],
        map_attention_row,
    )
    .optional()
    .map_err(|e| e.to_string())
}

fn load_by_source(
    conn: &Connection,
    session_id: &str,
    source_id: &str,
) -> Result<Option<AttentionEntry>, String> {
    conn.query_row(
        "SELECT id, session_id, source_id, kind, status, title, summary,
                payload_json, resolution_json, outbox_id, revision,
                created_at, updated_at, acked_at, resolved_at
         FROM kernel_attention_ledger WHERE session_id = ?1 AND source_id = ?2",
        params![session_id, source_id],
        map_attention_row,
    )
    .optional()
    .map_err(|e| e.to_string())
}

fn require_entry_for_update(
    conn: &Connection,
    id: &str,
    expected_revision: Option<u64>,
) -> Result<AttentionEntry, String> {
    let entry = load_by_id(conn, id)?
        .ok_or_else(|| format!("NOT_FOUND: attention `{id}` does not exist"))?;
    if let Some(expected) = expected_revision {
        if entry.revision != expected {
            return Err(format!(
                "REVISION_CONFLICT: attention `{id}` expected rev {expected}, found {}",
                entry.revision
            ));
        }
    }
    Ok(entry)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::PathBuf;

    fn temp_db(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "maple-attention-{tag}-{}.sqlite",
            Uuid::new_v4().simple()
        ))
    }

    #[test]
    fn ledger_deduplicates_source_id_persists_across_reopen_and_enforces_revision_fence() {
        let db = temp_db("lifecycle");
        let approval_id;
        let question_id;
        {
            let ledger = AttentionLedger::open(&db).unwrap();
            let a1 = ledger
                .record(AttentionRecordInput {
                    session_id: "sess_1".into(),
                    source_id: "ask_100".into(),
                    kind: AttentionKind::Approval,
                    title: "Approve shell command".into(),
                    summary: "rm -rf target/tmp".into(),
                    payload_json: json!({ "tool": "exec", "risk": "high" }),
                    outbox_id: None,
                })
                .unwrap();
            assert!(!a1.deduplicated);
            assert_eq!(a1.entry.revision, 1);
            approval_id = a1.entry.id.clone();

            // Duplicate event replay returns original record without bumping revision.
            let dup = ledger
                .record(AttentionRecordInput {
                    session_id: "sess_1".into(),
                    source_id: " ask_100 ".into(),
                    kind: AttentionKind::Approval,
                    title: "Replayed".into(),
                    summary: "Replayed".into(),
                    payload_json: json!({}),
                    outbox_id: None,
                })
                .unwrap();
            assert!(dup.deduplicated);
            assert_eq!(dup.entry.id, approval_id);
            assert_eq!(dup.entry.revision, 1);

            let q1 = ledger
                .record(AttentionRecordInput {
                    session_id: "sess_1".into(),
                    source_id: "q_200".into(),
                    kind: AttentionKind::Question,
                    title: "Pick target branch".into(),
                    summary: "dev or master?".into(),
                    payload_json: json!({ "options": ["dev", "master"] }),
                    outbox_id: Some("ob_initial".into()),
                })
                .unwrap();
            question_id = q1.entry.id;

            // Ack approval with wrong revision fails loudly.
            let bad_rev = ledger.ack(&approval_id, Some(99));
            assert!(bad_rev.unwrap_err().contains("REVISION_CONFLICT"));

            let acked = ledger.ack(&approval_id, Some(1)).unwrap();
            assert_eq!(acked.status, AttentionStatus::Acked);
            assert_eq!(acked.revision, 2);
            assert!(acked.acked_at.is_some());

            // Attach outbox receipt id bumps revision.
            let linked = ledger.attach_outbox_id(&approval_id, "ob_42").unwrap();
            assert_eq!(linked.outbox_id.as_deref(), Some("ob_42"));
            assert_eq!(linked.revision, 3);
        }

        // Simulate host restart: reopen ledger from disk and verify state survives.
        let reopened = AttentionLedger::open(&db).unwrap();
        assert_eq!(reopened.pending_count(Some("sess_1")).unwrap(), 1);
        assert_eq!(reopened.list_active(Some("sess_1")).unwrap().len(), 2);

        // Pending question appears before acked approval.
        let active = reopened.list_active(Some("sess_1")).unwrap();
        assert_eq!(active[0].id, question_id);
        assert_eq!(active[1].id, approval_id);

        // Resolve approval and ensure double-answer is blocked.
        let resolved = reopened
            .resolve(&approval_id, json!({ "decision": "allow_once" }), Some(3))
            .unwrap();
        assert_eq!(resolved.status, AttentionStatus::Resolved);
        assert_eq!(resolved.revision, 4);
        assert_eq!(resolved.resolution_json, Some(json!({ "decision": "allow_once" })));

        let second_resolve = reopened.resolve(&approval_id, json!({ "decision": "deny" }), None);
        assert!(second_resolve.unwrap_err().contains("ALREADY_SETTLED"));
        let ack_after_resolve = reopened.ack(&approval_id, None);
        assert!(ack_after_resolve.unwrap_err().contains("ALREADY_SETTLED"));

        // Dismiss question cleanly.
        let dismissed = reopened.dismiss(&question_id, Some(1)).unwrap();
        assert_eq!(dismissed.status, AttentionStatus::Dismissed);
        assert!(reopened.list_active(Some("sess_1")).unwrap().is_empty());
        assert_eq!(reopened.list_for_session("sess_1", true).unwrap().len(), 2);
        assert_eq!(reopened.replay_after(0, Some("sess_1")).unwrap().len(), 2);

        drop(reopened);
        let _ = std::fs::remove_file(&db);
        let _ = std::fs::remove_file(db.with_extension("sqlite-wal"));
        let _ = std::fs::remove_file(db.with_extension("sqlite-shm"));
    }

    #[test]
    fn ledger_rejects_blank_identifiers_and_missing_entries() {
        let db = temp_db("validation");
        let ledger = AttentionLedger::open(&db).unwrap();

        let empty_sess = ledger.record(AttentionRecordInput {
            session_id: "  ".into(),
            source_id: "s1".into(),
            kind: AttentionKind::Failed,
            title: "t".into(),
            summary: "s".into(),
            payload_json: Value::Null,
            outbox_id: None,
        });
        assert!(empty_sess.unwrap_err().contains("INVALID_ARGUMENT"));

        let empty_src = ledger.record(AttentionRecordInput {
            session_id: "sess".into(),
            source_id: "".into(),
            kind: AttentionKind::Completed,
            title: "t".into(),
            summary: "s".into(),
            payload_json: Value::Null,
            outbox_id: None,
        });
        assert!(empty_src.unwrap_err().contains("INVALID_ARGUMENT"));

        let missing = ledger.ack("att_nonexistent", None);
        assert!(missing.unwrap_err().contains("NOT_FOUND"));

        drop(ledger);
        let _ = std::fs::remove_file(&db);
        let _ = std::fs::remove_file(db.with_extension("sqlite-wal"));
        let _ = std::fs::remove_file(db.with_extension("sqlite-shm"));
    }
}
