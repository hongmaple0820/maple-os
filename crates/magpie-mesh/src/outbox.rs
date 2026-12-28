use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OutboxKind {
    Decide,
    Prompt,
    Dispatch,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutboxEntry {
    pub id: String,
    pub target_env_id: String,
    pub kind: OutboxKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fence_token: Option<u64>,
    pub idempotency_key: String,
    pub payload_json: Value,
    pub created_at: u64,
    pub attempts: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

/// Persistent atomic JSON outbox for offline/retryable mesh actions.
pub struct SyncOutbox {
    path: PathBuf,
    entries: Mutex<Vec<OutboxEntry>>,
}

impl SyncOutbox {
    pub fn open(deck_home: &Path) -> Result<Self, String> {
        fs::create_dir_all(deck_home)
            .map_err(|e| format!("failed creating deck_home for outbox: {e}"))?;
        let path = deck_home.join("mesh-outbox.json");
        let entries = if path.exists() {
            let raw = fs::read_to_string(&path)
                .map_err(|e| format!("failed reading mesh-outbox.json: {e}"))?;
            if raw.trim().is_empty() {
                Vec::new()
            } else {
                serde_json::from_str::<Vec<OutboxEntry>>(&raw)
                    .map_err(|e| format!("failed parsing mesh-outbox.json: {e}"))?
            }
        } else {
            Vec::new()
        };
        Ok(Self {
            path,
            entries: Mutex::new(entries),
        })
    }

    fn persist_locked(&self, entries: &[OutboxEntry]) -> Result<(), String> {
        let json = serde_json::to_string_pretty(entries)
            .map_err(|e| format!("serialize mesh-outbox failed: {e}"))?;
        let parent = self
            .path
            .parent()
            .ok_or_else(|| "mesh-outbox path has no parent".to_string())?;
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed creating mesh-outbox parent dir: {e}"))?;

        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp_path = parent.join(format!("mesh-outbox.json.tmp.{}.{seq}", std::process::id()));
        let write_res = (|| -> Result<(), String> {
            let mut f = File::create(&tmp_path)
                .map_err(|e| format!("create outbox temp file failed: {e}"))?;
            f.write_all(json.as_bytes())
                .map_err(|e| format!("write outbox temp file failed: {e}"))?;
            f.sync_all()
                .map_err(|e| format!("sync outbox temp file failed: {e}"))?;
            drop(f);
            fs::rename(&tmp_path, &self.path)
                .map_err(|e| format!("atomic rename mesh-outbox.json failed: {e}"))?;
            Ok(())
        })();
        if write_res.is_err() {
            let _ = fs::remove_file(&tmp_path);
        }
        write_res
    }

    pub fn enqueue(&self, mut entry: OutboxEntry) -> Result<OutboxEntry, String> {
        let mut guard = self
            .entries
            .lock()
            .map_err(|_| "outbox lock poisoned".to_string())?;
        let trimmed_key = entry.idempotency_key.trim().to_string();
        entry.idempotency_key = trimmed_key.clone();
        if !trimmed_key.is_empty() {
            if let Some(existing) = guard.iter().find(|e| {
                e.target_env_id == entry.target_env_id
                    && e.idempotency_key.trim() == trimmed_key
            }) {
                return Ok(existing.clone());
            }
        }
        if entry.id.trim().is_empty() {
            entry.id = Uuid::new_v4().to_string();
        }
        guard.push(entry.clone());
        self.persist_locked(&guard)?;
        Ok(entry)
    }

    pub fn list(&self) -> Vec<OutboxEntry> {
        self.entries
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn list_for_env(&self, target_env_id: &str) -> Vec<OutboxEntry> {
        self.entries
            .lock()
            .map(|g| {
                g.iter()
                    .filter(|e| e.target_env_id == target_env_id)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn ack(&self, id: &str) -> Result<bool, String> {
        self.remove(id)
    }

    pub fn remove(&self, id: &str) -> Result<bool, String> {
        let mut guard = self
            .entries
            .lock()
            .map_err(|_| "outbox lock poisoned".to_string())?;
        let before = guard.len();
        guard.retain(|e| e.id != id);
        let removed = guard.len() != before;
        if removed {
            self.persist_locked(&guard)?;
        }
        Ok(removed)
    }

    /// Drops stale queued `decide` actions for `(target_env_id, ask_id)` on `409 FENCE_CONFLICT`.
    pub fn drop_on_fence_conflict(
        &self,
        target_env_id: &str,
        ask_id: &str,
        new_fence_token: u64,
    ) -> Result<usize, String> {
        let mut guard = self
            .entries
            .lock()
            .map_err(|_| "outbox lock poisoned".to_string())?;
        let before = guard.len();
        guard.retain(|entry| {
            if entry.target_env_id != target_env_id || entry.kind != OutboxKind::Decide {
                return true;
            }
            let entry_ask_id = entry
                .payload_json
                .get("askId")
                .or_else(|| entry.payload_json.get("ask_id"))
                .and_then(|v| v.as_str());
            if entry_ask_id != Some(ask_id) {
                return true;
            }
            match entry.fence_token {
                Some(ft) => ft > new_fence_token,
                None => false,
            }
        });
        let dropped = before.saturating_sub(guard.len());
        if dropped > 0 {
            self.persist_locked(&guard)?;
        }
        Ok(dropped)
    }

    pub fn record_failure(&self, id: &str, err: &str) -> Result<Option<OutboxEntry>, String> {
        let mut guard = self
            .entries
            .lock()
            .map_err(|_| "outbox lock poisoned".to_string())?;
        let mut updated = None;
        for entry in guard.iter_mut() {
            if entry.id == id {
                entry.attempts = entry.attempts.saturating_add(1);
                entry.last_error = Some(err.to_string());
                updated = Some(entry.clone());
                break;
            }
        }
        if updated.is_some() {
            self.persist_locked(&guard)?;
        }
        Ok(updated)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_home(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("magpie-outbox-{tag}-{nanos}"))
    }

    #[test]
    fn outbox_persists_across_reopen_and_deduplicates_idempotency_key() {
        let dir = temp_home("persist");
        {
            let ob = SyncOutbox::open(&dir).unwrap();
            let e1 = ob
                .enqueue(OutboxEntry {
                    id: String::new(),
                    target_env_id: "env_work".into(),
                    kind: OutboxKind::Prompt,
                    fence_token: None,
                    idempotency_key: "idem-1".into(),
                    payload_json: json!({ "sessionId": "s1", "text": "hello" }),
                    created_at: 1000,
                    attempts: 0,
                    last_error: None,
                })
                .unwrap();
            let dup = ob
                .enqueue(OutboxEntry {
                    id: "other-id".into(),
                    target_env_id: "env_work".into(),
                    kind: OutboxKind::Prompt,
                    fence_token: None,
                    idempotency_key: " idem-1 ".into(),
                    payload_json: json!({ "sessionId": "s1", "text": "hello" }),
                    created_at: 1001,
                    attempts: 0,
                    last_error: None,
                })
                .unwrap();
            assert_eq!(e1.id, dup.id);
            assert_eq!(ob.list().len(), 1);

            let failed = ob
                .record_failure(&e1.id, "peer offline")
                .unwrap()
                .expect("entry present");
            assert_eq!(failed.attempts, 1);
            assert_eq!(failed.last_error.as_deref(), Some("peer offline"));
        }

        let reopened = SyncOutbox::open(&dir).unwrap();
        let items = reopened.list();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].attempts, 1);
        assert_eq!(items[0].last_error.as_deref(), Some("peer offline"));
        assert!(reopened.ack(&items[0].id).unwrap());
        assert!(reopened.list().is_empty());

        let reopened2 = SyncOutbox::open(&dir).unwrap();
        assert!(reopened2.list().is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn outbox_drop_on_fence_conflict_discards_only_stale_matching_decides() {
        let dir = temp_home("fence");
        let ob = SyncOutbox::open(&dir).unwrap();

        ob.enqueue(OutboxEntry {
            id: "stale_decide".into(),
            target_env_id: "env_pc".into(),
            kind: OutboxKind::Decide,
            fence_token: Some(7),
            idempotency_key: "k1".into(),
            payload_json: json!({ "askId": "ask_1", "action": "allow-once" }),
            created_at: 100,
            attempts: 0,
            last_error: None,
        })
        .unwrap();

        ob.enqueue(OutboxEntry {
            id: "newer_decide".into(),
            target_env_id: "env_pc".into(),
            kind: OutboxKind::Decide,
            fence_token: Some(9),
            idempotency_key: "k2".into(),
            payload_json: json!({ "askId": "ask_1", "action": "deny" }),
            created_at: 101,
            attempts: 0,
            last_error: None,
        })
        .unwrap();

        ob.enqueue(OutboxEntry {
            id: "other_ask".into(),
            target_env_id: "env_pc".into(),
            kind: OutboxKind::Decide,
            fence_token: Some(5),
            idempotency_key: "k3".into(),
            payload_json: json!({ "askId": "ask_2", "action": "allow-once" }),
            created_at: 102,
            attempts: 0,
            last_error: None,
        })
        .unwrap();

        ob.enqueue(OutboxEntry {
            id: "other_env".into(),
            target_env_id: "env_other".into(),
            kind: OutboxKind::Decide,
            fence_token: Some(5),
            idempotency_key: "k4".into(),
            payload_json: json!({ "askId": "ask_1", "action": "allow-once" }),
            created_at: 103,
            attempts: 0,
            last_error: None,
        })
        .unwrap();

        let dropped = ob.drop_on_fence_conflict("env_pc", "ask_1", 8).unwrap();
        assert_eq!(dropped, 1);

        let remaining_ids: Vec<String> = ob.list().into_iter().map(|e| e.id).collect();
        assert_eq!(
            remaining_ids,
            vec!["newer_decide", "other_ask", "other_env"]
        );

        let reopened = SyncOutbox::open(&dir).unwrap();
        assert_eq!(reopened.list().len(), 3);
        let _ = fs::remove_dir_all(&dir);
    }
}
