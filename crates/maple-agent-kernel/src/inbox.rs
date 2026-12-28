//! Decoupled Agent Inbox Queue with Followup, Mid-Turn Steer, Cancellation,
//! and `source_id` Idempotent Deduplication (in-memory and durable SQLite WAL).
//!
//! Matches `deepseek-harness` inbox semantics:
//! - `followup` messages queue FIFO; each step claims at most ONE queued followup.
//! - `steer` messages have immediate priority and are all drained together into the next step,
//!   allowing users to interrupt or redirect an Agent mid-turn without losing context.
//! - Non-empty `source_id` keys deduplicate duplicate deliveries across both pending and
//!   already-claimed messages; `SqliteInboxStore` preserves dedupe keys across restarts.

use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;
use uuid::Uuid;

use crate::events::now_ms;

pub const DEFAULT_MAX_SEEN_SOURCES: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InboxPriority {
    Followup,
    Steer,
}

impl InboxPriority {
    fn as_str(self) -> &'static str {
        match self {
            Self::Followup => "followup",
            Self::Steer => "steer",
        }
    }

    fn parse(raw: &str) -> Result<Self, String> {
        match raw {
            "followup" => Ok(Self::Followup),
            "steer" => Ok(Self::Steer),
            other => Err(format!("INVALID_INBOX_PRIORITY: unknown priority `{other}`")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InboxMessage {
    pub id: String,
    pub content: String,
    pub priority: InboxPriority,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<String>,
    pub created_at: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InboxEnqueueResult {
    pub message: InboxMessage,
    pub deduplicated: bool,
}

struct InboxInner {
    steers: VecDeque<InboxMessage>,
    followups: VecDeque<InboxMessage>,
    seen_sources: HashMap<String, InboxMessage>,
    seen_order: VecDeque<String>,
    max_seen_sources: usize,
}

impl Default for InboxInner {
    fn default() -> Self {
        Self {
            steers: VecDeque::new(),
            followups: VecDeque::new(),
            seen_sources: HashMap::new(),
            seen_order: VecDeque::new(),
            max_seen_sources: DEFAULT_MAX_SEEN_SOURCES,
        }
    }
}

fn normalize_source_id(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

fn build_message(
    priority: InboxPriority,
    content: impl Into<String>,
    source_id: Option<String>,
) -> InboxMessage {
    let prefix = match priority {
        InboxPriority::Followup => "inb",
        InboxPriority::Steer => "str",
    };
    InboxMessage {
        id: format!("{prefix}_{}", &Uuid::new_v4().simple().to_string()[..12]),
        content: content.into(),
        priority,
        source_id,
        created_at: now_ms(),
    }
}

#[derive(Clone, Default)]
pub struct InboxQueue {
    inner: Arc<Mutex<InboxInner>>,
    cancelled: Arc<AtomicBool>,
    notify: Arc<Notify>,
}

impl InboxQueue {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_max_seen_sources(max_seen_sources: usize) -> Self {
        let inner = InboxInner {
            max_seen_sources: max_seen_sources.max(1),
            ..InboxInner::default()
        };
        Self {
            inner: Arc::new(Mutex::new(inner)),
            cancelled: Arc::new(AtomicBool::new(false)),
            notify: Arc::new(Notify::new()),
        }
    }

    pub fn push_followup(&self, content: impl Into<String>) -> InboxMessage {
        self.push_with_source(content, InboxPriority::Followup, None)
            .message
    }

    pub fn push_steer(&self, content: impl Into<String>) -> InboxMessage {
        self.push_with_source(content, InboxPriority::Steer, None)
            .message
    }

    pub fn push_followup_with_source(
        &self,
        content: impl Into<String>,
        source_id: impl Into<String>,
    ) -> InboxEnqueueResult {
        self.push_with_source(content, InboxPriority::Followup, Some(source_id.into()))
    }

    pub fn push_steer_with_source(
        &self,
        content: impl Into<String>,
        source_id: impl Into<String>,
    ) -> InboxEnqueueResult {
        self.push_with_source(content, InboxPriority::Steer, Some(source_id.into()))
    }

    pub fn push_with_source(
        &self,
        content: impl Into<String>,
        priority: InboxPriority,
        source_id: Option<String>,
    ) -> InboxEnqueueResult {
        let clean_source = normalize_source_id(source_id.as_deref());
        let mut notify = false;
        let outcome = if let Ok(mut g) = self.inner.lock() {
            if let Some(ref key) = clean_source {
                if let Some(existing) = g.seen_sources.get(key) {
                    return InboxEnqueueResult {
                        message: existing.clone(),
                        deduplicated: true,
                    };
                }
            }

            let msg = build_message(priority, content, clean_source.clone());
            match priority {
                InboxPriority::Followup => g.followups.push_back(msg.clone()),
                InboxPriority::Steer => g.steers.push_back(msg.clone()),
            }
            if let Some(key) = clean_source {
                // Evict oldest seen key first so long-lived queues stay memory-bounded.
                while g.seen_order.len() >= g.max_seen_sources {
                    if let Some(oldest) = g.seen_order.pop_front() {
                        g.seen_sources.remove(&oldest);
                    }
                }
                g.seen_order.push_back(key.clone());
                g.seen_sources.insert(key, msg.clone());
            }
            notify = true;
            InboxEnqueueResult {
                message: msg,
                deduplicated: false,
            }
        } else {
            InboxEnqueueResult {
                message: build_message(priority, content, clean_source),
                deduplicated: false,
            }
        };

        if notify {
            self.notify.notify_one();
        }
        outcome
    }

    pub fn has_source_id(&self, source_id: &str) -> bool {
        let Some(clean) = normalize_source_id(Some(source_id)) else {
            return false;
        };
        self.inner
            .lock()
            .map(|g| g.seen_sources.contains_key(&clean))
            .unwrap_or(false)
    }

    pub fn seen_source_count(&self) -> usize {
        self.inner
            .lock()
            .map(|g| g.seen_sources.len())
            .unwrap_or(0)
    }

    pub fn request_cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    pub fn reset_cancel(&self) {
        self.cancelled.store(false, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    pub fn has_steer(&self) -> bool {
        self.inner
            .lock()
            .map(|g| !g.steers.is_empty())
            .unwrap_or(false)
    }

    pub fn has_pending(&self) -> bool {
        self.inner
            .lock()
            .map(|g| !g.steers.is_empty() || !g.followups.is_empty())
            .unwrap_or(false)
    }

    /// Claims all pending `Steer` messages plus at most ONE queued `Followup` message.
    /// Seen `source_id` keys remain recorded so post-claim duplicate deliveries are rejected.
    pub fn claim_step_batch(&self) -> Vec<InboxMessage> {
        let Ok(mut g) = self.inner.lock() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        while let Some(s) = g.steers.pop_front() {
            out.push(s);
        }
        if let Some(f) = g.followups.pop_front() {
            out.push(f);
        }
        out
    }

    /// Drains ONLY pending `Steer` messages (used between tool steps inside an open turn).
    pub fn claim_steers_only(&self) -> Vec<InboxMessage> {
        let Ok(mut g) = self.inner.lock() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        while let Some(s) = g.steers.pop_front() {
            out.push(s);
        }
        out
    }
}

/// Durable SQLite WAL inbox store preserving queued messages and `source_id` deduplication keys
/// across process restarts.
pub struct SqliteInboxStore {
    conn: Mutex<Connection>,
}

impl SqliteInboxStore {
    pub fn open(db_path: &Path) -> Result<Self, String> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("create inbox db dir failed: {e}"))?;
        }
        let conn = Connection::open(db_path)
            .map_err(|e| format!("open inbox sqlite failed: {e}"))?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA busy_timeout = 5000;
             CREATE TABLE IF NOT EXISTS kernel_inbox_messages (
               id         TEXT PRIMARY KEY,
               session_id TEXT NOT NULL,
               seq        INTEGER NOT NULL,
               priority   TEXT NOT NULL,
               content    TEXT NOT NULL,
               source_id  TEXT,
               created_at INTEGER NOT NULL,
               claimed_at INTEGER
             );
             CREATE INDEX IF NOT EXISTS idx_kernel_inbox_pending
               ON kernel_inbox_messages (session_id, claimed_at, priority, seq ASC);
             CREATE TABLE IF NOT EXISTS kernel_inbox_seen_sources (
               session_id TEXT NOT NULL,
               source_id  TEXT NOT NULL,
               message_id TEXT NOT NULL,
               created_at INTEGER NOT NULL,
               PRIMARY KEY (session_id, source_id)
             );",
        )
        .map_err(|e| format!("init kernel inbox tables failed: {e}"))?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub fn enqueue(
        &self,
        session_id: &str,
        priority: InboxPriority,
        content: impl Into<String>,
        source_id: Option<&str>,
    ) -> Result<InboxEnqueueResult, String> {
        let session = session_id.trim();
        if session.is_empty() {
            return Err("INVALID_ARGUMENT: session_id must not be empty".to_string());
        }
        let clean_source = normalize_source_id(source_id);
        let mut conn = self
            .conn
            .lock()
            .map_err(|_| "sqlite inbox lock poisoned".to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;

        if let Some(ref key) = clean_source {
            let existing_id: Option<String> = tx
                .query_row(
                    "SELECT message_id FROM kernel_inbox_seen_sources
                     WHERE session_id = ?1 AND source_id = ?2",
                    params![session, key],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            if let Some(msg_id) = existing_id {
                let existing = load_message_by_id(&tx, &msg_id)?;
                tx.commit().map_err(|e| e.to_string())?;
                return Ok(InboxEnqueueResult {
                    message: existing,
                    deduplicated: true,
                });
            }
        }

        let max_seq: i64 = tx
            .query_row(
                "SELECT COALESCE(MAX(seq), 0) FROM kernel_inbox_messages WHERE session_id = ?1",
                [session],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        let next_seq = max_seq + 1;
        let msg = build_message(priority, content, clean_source.clone());

        tx.execute(
            "INSERT INTO kernel_inbox_messages
               (id, session_id, seq, priority, content, source_id, created_at, claimed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL)",
            params![
                msg.id,
                session,
                next_seq,
                msg.priority.as_str(),
                msg.content,
                msg.source_id,
                msg.created_at as i64,
            ],
        )
        .map_err(|e| e.to_string())?;

        if let Some(ref key) = clean_source {
            tx.execute(
                "INSERT INTO kernel_inbox_seen_sources (session_id, source_id, message_id, created_at)
                 VALUES (?1, ?2, ?3, ?4)",
                params![session, key, msg.id, msg.created_at as i64],
            )
            .map_err(|e| e.to_string())?;
        }

        tx.commit().map_err(|e| e.to_string())?;
        Ok(InboxEnqueueResult {
            message: msg,
            deduplicated: false,
        })
    }

    /// Atomically drains all pending `Steer` rows plus at most ONE pending `Followup` row.
    /// Dedupe entries in `kernel_inbox_seen_sources` stay intact across claims and restarts.
    pub fn claim_step_batch(&self, session_id: &str) -> Result<Vec<InboxMessage>, String> {
        let mut conn = self
            .conn
            .lock()
            .map_err(|_| "sqlite inbox lock poisoned".to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let mut out = query_pending_by_priority(&tx, session_id, InboxPriority::Steer, None)?;
        let followup =
            query_pending_by_priority(&tx, session_id, InboxPriority::Followup, Some(1))?;
        out.extend(followup);
        mark_claimed(&tx, &out)?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(out)
    }

    pub fn claim_steers_only(&self, session_id: &str) -> Result<Vec<InboxMessage>, String> {
        let mut conn = self
            .conn
            .lock()
            .map_err(|_| "sqlite inbox lock poisoned".to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let out = query_pending_by_priority(&tx, session_id, InboxPriority::Steer, None)?;
        mark_claimed(&tx, &out)?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(out)
    }

    pub fn pending_messages(&self, session_id: &str) -> Result<Vec<InboxMessage>, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "sqlite inbox lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, priority, content, source_id, created_at
                 FROM kernel_inbox_messages
                 WHERE session_id = ?1 AND claimed_at IS NULL
                 ORDER BY CASE priority WHEN 'steer' THEN 0 ELSE 1 END, seq ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([session_id], map_inbox_row)
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    pub fn has_source_id(&self, session_id: &str, source_id: &str) -> Result<bool, String> {
        let Some(clean) = normalize_source_id(Some(source_id)) else {
            return Ok(false);
        };
        let conn = self
            .conn
            .lock()
            .map_err(|_| "sqlite inbox lock poisoned".to_string())?;
        let exists: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM kernel_inbox_seen_sources WHERE session_id = ?1 AND source_id = ?2",
                params![session_id.trim(), clean],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        Ok(exists.is_some())
    }
}

fn map_inbox_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<InboxMessage> {
    let raw_priority: String = r.get(1)?;
    let priority = InboxPriority::parse(&raw_priority).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(std::io::Error::new(std::io::ErrorKind::InvalidData, e)))
    })?;
    Ok(InboxMessage {
        id: r.get(0)?,
        priority,
        content: r.get(2)?,
        source_id: r.get(3)?,
        created_at: r.get::<_, i64>(4)?.max(0) as u64,
    })
}

fn load_message_by_id(conn: &Connection, id: &str) -> Result<InboxMessage, String> {
    conn.query_row(
        "SELECT id, priority, content, source_id, created_at
         FROM kernel_inbox_messages WHERE id = ?1",
        [id],
        map_inbox_row,
    )
    .map_err(|e| format!("INBOX_CORRUPT_SEEN_REF: message `{id}` missing: {e}"))
}

fn query_pending_by_priority(
    conn: &Connection,
    session_id: &str,
    priority: InboxPriority,
    limit: Option<usize>,
) -> Result<Vec<InboxMessage>, String> {
    let sql = match limit {
        Some(_) => {
            "SELECT id, priority, content, source_id, created_at
             FROM kernel_inbox_messages
             WHERE session_id = ?1 AND claimed_at IS NULL AND priority = ?2
             ORDER BY seq ASC
             LIMIT ?3"
        }
        None => {
            "SELECT id, priority, content, source_id, created_at
             FROM kernel_inbox_messages
             WHERE session_id = ?1 AND claimed_at IS NULL AND priority = ?2
             ORDER BY seq ASC"
        }
    };
    let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
    let rows = match limit {
        Some(n) => stmt
            .query_map(params![session_id, priority.as_str(), n as i64], map_inbox_row)
            .map_err(|e| e.to_string())?,
        None => stmt
            .query_map(params![session_id, priority.as_str()], map_inbox_row)
            .map_err(|e| e.to_string())?,
    };
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())
}

fn mark_claimed(conn: &Connection, messages: &[InboxMessage]) -> Result<(), String> {
    if messages.is_empty() {
        return Ok(());
    }
    let ts = now_ms() as i64;
    let mut stmt = conn
        .prepare("UPDATE kernel_inbox_messages SET claimed_at = ?1 WHERE id = ?2")
        .map_err(|e| e.to_string())?;
    for msg in messages {
        stmt.execute(params![ts, msg.id])
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_db(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "maple-inbox-{tag}-{}.sqlite",
            Uuid::new_v4().simple()
        ))
    }

    #[test]
    fn memory_inbox_deduplicates_source_id_before_and_after_claim_and_evicts_fifo() {
        let q = InboxQueue::with_max_seen_sources(2);

        let r1 = q.push_followup_with_source("first task", "  src-1  ");
        assert!(!r1.deduplicated);
        assert_eq!(r1.message.source_id.as_deref(), Some("src-1"));

        // Duplicate while pending returns original message and does not enqueue a second copy.
        let dup_pending = q.push_followup_with_source("different body", "src-1");
        assert!(dup_pending.deduplicated);
        assert_eq!(dup_pending.message.id, r1.message.id);
        assert_eq!(dup_pending.message.content, "first task");

        // Drain via claim_step_batch; dedupe must still hold afterwards.
        let claimed = q.claim_step_batch();
        assert_eq!(claimed.len(), 1);
        assert_eq!(claimed[0].id, r1.message.id);

        let dup_after_claim = q.push_steer_with_source("retry after claim", "src-1");
        assert!(dup_after_claim.deduplicated);
        assert_eq!(dup_after_claim.message.id, r1.message.id);
        assert!(!q.has_pending());

        // Blank source_id does not deduplicate.
        let b1 = q.push_followup_with_source("blank 1", "   ");
        let b2 = q.push_followup_with_source("blank 2", "");
        assert!(!b1.deduplicated && !b2.deduplicated);
        assert_ne!(b1.message.id, b2.message.id);

        // Bounded seen cache evicts oldest key (`src-1`) once capacity 2 is exceeded.
        let _r2 = q.push_followup_with_source("second", "src-2");
        let _r3 = q.push_followup_with_source("third", "src-3");
        assert_eq!(q.seen_source_count(), 2);
        assert!(!q.has_source_id("src-1"));
        assert!(q.has_source_id("src-2"));
        assert!(q.has_source_id("src-3"));
    }

    #[test]
    fn sqlite_inbox_persists_fifo_order_and_source_id_dedupe_across_reopen() {
        let db = temp_db("persist");
        let first_id;
        let steer_id;
        {
            let store = SqliteInboxStore::open(&db).unwrap();
            let f1 = store
                .enqueue("s1", InboxPriority::Followup, "follow 1", Some("evt-f1"))
                .unwrap();
            let f1_dup = store
                .enqueue("s1", InboxPriority::Followup, "follow 1 retry", Some(" evt-f1 "))
                .unwrap();
            assert!(!f1.deduplicated);
            assert!(f1_dup.deduplicated);
            assert_eq!(f1.message.id, f1_dup.message.id);
            first_id = f1.message.id;

            let _f2 = store
                .enqueue("s1", InboxPriority::Followup, "follow 2", Some("evt-f2"))
                .unwrap();
            let s1 = store
                .enqueue("s1", InboxPriority::Steer, "steer urgent", Some("evt-s1"))
                .unwrap();
            steer_id = s1.message.id;

            // Same source_id on a different session is allowed independently.
            let other_sess = store
                .enqueue("s2", InboxPriority::Followup, "other session", Some("evt-f1"))
                .unwrap();
            assert!(!other_sess.deduplicated);

            // Claiming step batch returns ALL steers + at most ONE followup.
            let batch = store.claim_step_batch("s1").unwrap();
            assert_eq!(batch.len(), 2);
            assert_eq!(batch[0].id, steer_id);
            assert_eq!(batch[1].id, first_id);
        }

        // Reopen DB to simulate process restart: f2 stays pending, evt-f1/evt-s1 stay deduped.
        let reopened = SqliteInboxStore::open(&db).unwrap();
        assert!(reopened.has_source_id("s1", "evt-f1").unwrap());
        assert!(reopened.has_source_id("s1", "evt-s1").unwrap());

        let replay = reopened
            .enqueue("s1", InboxPriority::Followup, "replayed after restart", Some("evt-f1"))
            .unwrap();
        assert!(replay.deduplicated);
        assert_eq!(replay.message.id, first_id);

        let pending = reopened.pending_messages("s1").unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].content, "follow 2");

        let batch2 = reopened.claim_step_batch("s1").unwrap();
        assert_eq!(batch2.len(), 1);
        assert_eq!(batch2[0].content, "follow 2");
        assert!(reopened.pending_messages("s1").unwrap().is_empty());

        drop(reopened);
        let _ = std::fs::remove_file(&db);
        let _ = std::fs::remove_file(db.with_extension("sqlite-wal"));
        let _ = std::fs::remove_file(db.with_extension("sqlite-shm"));
    }
}
