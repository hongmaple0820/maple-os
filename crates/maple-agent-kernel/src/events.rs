//! Event-Sourced Session Log (`SessionEvent`) and Pure Model History Projection (`derive_model_messages`).
//!
//! Invariant ("Model-Visible == Recorded"):
//! - Every committed `SystemMessage`, `UserMessage`, `AssistantMessage`, `ToolCall`, and `ToolResult`
//!   is durably appended in monotonic `seq` order.
//! - Failed, cancelled, or retried model calls are recorded strictly as `AssistantAttempt` events
//!   and NEVER leak into `derive_model_messages()`.
//! - Forking, replay, context compaction, and cross-device delta sync all project from this single log.

use std::path::Path;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KernelToolCall {
    pub call_id: String,
    pub name: String,
    pub arguments: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SessionEventPayload {
    TurnStart {
        turn_id: String,
    },
    StepStart {
        turn_id: String,
        step_index: u32,
        model: String,
    },
    SystemMessage {
        content: String,
        generation: u32,
    },
    UserMessage {
        message_id: String,
        content: String,
        /// `"user" | "steer" | "additional_context"`
        source: String,
    },
    AssistantMessage {
        message_id: String,
        content: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reasoning: Option<String>,
        #[serde(default)]
        tool_calls: Vec<KernelToolCall>,
        model: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tokens_in: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tokens_out: Option<u64>,
    },
    /// Failed / retried / cancelled provider attempt. Recorded for auditability, excluded from history.
    AssistantAttempt {
        attempt_id: String,
        reason: String,
        #[serde(default)]
        partial_content: String,
        error: String,
    },
    ToolCall {
        call_id: String,
        name: String,
        arguments: Value,
    },
    ToolResult {
        call_id: String,
        name: String,
        content: String,
        is_error: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        spilled_path: Option<String>,
        duration_ms: u64,
        #[serde(default)]
        mutated_paths: Vec<String>,
    },
    CompactionSummary {
        generation: u32,
        summary: String,
        covered_through_seq: u64,
    },
    StepEnd {
        turn_id: String,
        step_index: u32,
    },
    TurnEnd {
        turn_id: String,
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionEvent {
    pub seq: u64,
    pub session_id: String,
    pub created_at: u64,
    pub payload: SessionEventPayload,
}

/// Model-facing projected message derived deterministically from committed `SessionEvent`s.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KernelMessage {
    pub role: String, // "system" | "user" | "assistant" | "tool"
    pub content: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_calls: Vec<KernelToolCall>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
}

/// Pure projection from durable `SessionEvent` log to model-facing `Vec<KernelMessage>`.
///
/// Rules:
/// 1. Only the latest `SystemMessage` (or all after the latest `CompactionSummary`) forms the head.
/// 2. If a `CompactionSummary` exists, events with `seq <= covered_through_seq` are replaced by the
///    summary message while preserving the latest system prompt.
/// 3. `AssistantAttempt` is NEVER projected into model history.
/// 4. Empty assistant messages with no `tool_calls` are omitted from history.
pub fn derive_model_messages(events: &[SessionEvent]) -> Vec<KernelMessage> {
    let mut latest_system: Option<String> = None;
    let mut compaction: Option<(u64, String)> = None;

    for ev in events {
        match &ev.payload {
            SessionEventPayload::SystemMessage { content, .. } => {
                if !content.trim().is_empty() {
                    latest_system = Some(content.clone());
                }
            }
            SessionEventPayload::CompactionSummary {
                summary,
                covered_through_seq,
                ..
            } => {
                compaction = Some((*covered_through_seq, summary.clone()));
            }
            _ => {}
        }
    }

    let mut out = Vec::new();
    if let Some(sys) = latest_system {
        out.push(KernelMessage {
            role: "system".to_string(),
            content: sys,
            tool_calls: Vec::new(),
            tool_call_id: None,
            tool_name: None,
        });
    }

    let min_seq = if let Some((covered_seq, summary)) = compaction {
        out.push(KernelMessage {
            role: "user".to_string(),
            content: format!("[Compacted Context Summary through seq #{covered_seq}]\n{summary}"),
            tool_calls: Vec::new(),
            tool_call_id: None,
            tool_name: None,
        });
        covered_seq
    } else {
        0
    };

    for ev in events {
        if ev.seq <= min_seq {
            continue;
        }
        match &ev.payload {
            SessionEventPayload::UserMessage { content, .. } => {
                if !content.trim().is_empty() {
                    out.push(KernelMessage {
                        role: "user".to_string(),
                        content: content.clone(),
                        tool_calls: Vec::new(),
                        tool_call_id: None,
                        tool_name: None,
                    });
                }
            }
            SessionEventPayload::AssistantMessage {
                content,
                tool_calls,
                ..
            } => {
                if !content.trim().is_empty() || !tool_calls.is_empty() {
                    out.push(KernelMessage {
                        role: "assistant".to_string(),
                        content: content.clone(),
                        tool_calls: tool_calls.clone(),
                        tool_call_id: None,
                        tool_name: None,
                    });
                }
            }
            SessionEventPayload::ToolResult {
                call_id,
                name,
                content,
                ..
            } => {
                out.push(KernelMessage {
                    role: "tool".to_string(),
                    content: content.clone(),
                    tool_calls: Vec::new(),
                    tool_call_id: Some(call_id.clone()),
                    tool_name: Some(name.clone()),
                });
            }
            SessionEventPayload::AssistantAttempt { .. }
            | SessionEventPayload::SystemMessage { .. }
            | SessionEventPayload::CompactionSummary { .. }
            | SessionEventPayload::ToolCall { .. }
            | SessionEventPayload::TurnStart { .. }
            | SessionEventPayload::TurnEnd { .. }
            | SessionEventPayload::StepStart { .. }
            | SessionEventPayload::StepEnd { .. } => {}
        }
    }

    out
}

pub trait EventStore: Send + Sync {
    fn append(&self, session_id: &str, payload: SessionEventPayload) -> Result<SessionEvent, String>;
    fn list_events(&self, session_id: &str, after_seq: u64) -> Result<Vec<SessionEvent>, String>;
    fn fork_session(
        &self,
        source_session_id: &str,
        new_session_id: &str,
        through_seq: Option<u64>,
    ) -> Result<usize, String>;
}

/// Thread-safe in-memory `EventStore` ideal for unit tests & ephemeral subagents.
#[derive(Default)]
pub struct MemoryEventStore {
    inner: Mutex<std::collections::HashMap<String, Vec<SessionEvent>>>,
}

impl MemoryEventStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl EventStore for MemoryEventStore {
    fn append(&self, session_id: &str, payload: SessionEventPayload) -> Result<SessionEvent, String> {
        let mut guard = self.inner.lock().map_err(|_| "memory store lock poisoned".to_string())?;
        let list = guard.entry(session_id.to_string()).or_default();
        let next_seq = list.last().map(|e| e.seq + 1).unwrap_or(1);
        let ev = SessionEvent {
            seq: next_seq,
            session_id: session_id.to_string(),
            created_at: now_ms(),
            payload,
        };
        list.push(ev.clone());
        Ok(ev)
    }

    fn list_events(&self, session_id: &str, after_seq: u64) -> Result<Vec<SessionEvent>, String> {
        let guard = self.inner.lock().map_err(|_| "memory store lock poisoned".to_string())?;
        Ok(guard
            .get(session_id)
            .map(|list| list.iter().filter(|e| e.seq > after_seq).cloned().collect())
            .unwrap_or_default())
    }

    fn fork_session(
        &self,
        source_session_id: &str,
        new_session_id: &str,
        through_seq: Option<u64>,
    ) -> Result<usize, String> {
        let mut guard = self.inner.lock().map_err(|_| "memory store lock poisoned".to_string())?;
        let src = guard
            .get(source_session_id)
            .cloned()
            .unwrap_or_default();
        let cap = through_seq.unwrap_or(u64::MAX);
        let mut copied = Vec::new();
        for ev in src {
            if ev.seq <= cap {
                copied.push(SessionEvent {
                    seq: (copied.len() as u64) + 1,
                    session_id: new_session_id.to_string(),
                    created_at: ev.created_at,
                    payload: ev.payload,
                });
            }
        }
        let n = copied.len();
        guard.insert(new_session_id.to_string(), copied);
        Ok(n)
    }
}

/// Durable SQLite WAL `EventStore` persisted in `kernel_session_events`.
pub struct SqliteEventStore {
    conn: Mutex<Connection>,
}

impl SqliteEventStore {
    pub fn open(db_path: &Path) -> Result<Self, String> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("create db dir failed: {e}"))?;
        }
        let conn = Connection::open(db_path).map_err(|e| format!("open kernel sqlite failed: {e}"))?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA busy_timeout = 5000;
             CREATE TABLE IF NOT EXISTS kernel_session_events (
               session_id   TEXT NOT NULL,
               seq          INTEGER NOT NULL,
               created_at   INTEGER NOT NULL,
               payload_json TEXT NOT NULL,
               PRIMARY KEY (session_id, seq)
             );
             CREATE INDEX IF NOT EXISTS idx_kernel_events_session_seq
               ON kernel_session_events (session_id, seq ASC);",
        )
        .map_err(|e| format!("init kernel_session_events failed: {e}"))?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }
}

impl EventStore for SqliteEventStore {
    fn append(&self, session_id: &str, payload: SessionEventPayload) -> Result<SessionEvent, String> {
        let conn = self.conn.lock().map_err(|_| "sqlite store lock poisoned".to_string())?;
        let max_seq: i64 = conn
            .query_row(
                "SELECT COALESCE(MAX(seq), 0) FROM kernel_session_events WHERE session_id = ?1",
                [session_id],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        let next_seq = (max_seq + 1) as u64;
        let created_at = now_ms();
        let payload_json = serde_json::to_string(&payload).map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO kernel_session_events (session_id, seq, created_at, payload_json)
             VALUES (?1, ?2, ?3, ?4)",
            params![session_id, next_seq as i64, created_at as i64, payload_json],
        )
        .map_err(|e| e.to_string())?;
        Ok(SessionEvent {
            seq: next_seq,
            session_id: session_id.to_string(),
            created_at,
            payload,
        })
    }

    fn list_events(&self, session_id: &str, after_seq: u64) -> Result<Vec<SessionEvent>, String> {
        let conn = self.conn.lock().map_err(|_| "sqlite store lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT seq, session_id, created_at, payload_json
                 FROM kernel_session_events
                 WHERE session_id = ?1 AND seq > ?2
                 ORDER BY seq ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![session_id, after_seq as i64], |r| {
                let seq = r.get::<_, i64>(0)?.max(0) as u64;
                let sid: String = r.get(1)?;
                let created_at = r.get::<_, i64>(2)?.max(0) as u64;
                let raw: String = r.get(3)?;
                let payload: SessionEventPayload = serde_json::from_str(&raw)
                    .map_err(|e| rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(e)))?;
                Ok(SessionEvent {
                    seq,
                    session_id: sid,
                    created_at,
                    payload,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
    }

    fn fork_session(
        &self,
        source_session_id: &str,
        new_session_id: &str,
        through_seq: Option<u64>,
    ) -> Result<usize, String> {
        let events = self.list_events(source_session_id, 0)?;
        let cap = through_seq.unwrap_or(u64::MAX);
        let mut conn = self.conn.lock().map_err(|_| "sqlite store lock poisoned".to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let mut count = 0usize;
        for ev in events {
            if ev.seq > cap {
                break;
            }
            count += 1;
            let raw = serde_json::to_string(&ev.payload).map_err(|e| e.to_string())?;
            tx.execute(
                "INSERT OR REPLACE INTO kernel_session_events (session_id, seq, created_at, payload_json)
                 VALUES (?1, ?2, ?3, ?4)",
                params![new_session_id, count as i64, ev.created_at as i64, raw],
            )
            .map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(count)
    }
}
