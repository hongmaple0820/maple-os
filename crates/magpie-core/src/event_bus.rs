use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde_json::Value;
use tokio::sync::broadcast;

use crate::storage::Storage;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Serialize)]
pub struct DeckEvent {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seq: Option<u64>,
    pub event: String,
    pub data: Value,
}

/// Persistent + bounded broadcast bus (`EventBus v2`) supporting replay by `seq`
/// while keeping zero unbounded memory growth over 72h runs.
#[derive(Clone)]
pub struct EventBus {
    tx: broadcast::Sender<DeckEvent>,
    storage: Option<Arc<Storage>>,
    host_id: String,
}

impl Default for EventBus {
    fn default() -> Self {
        Self::new()
    }
}

impl EventBus {
    pub fn new() -> Self {
        let (tx, _) = broadcast::channel(512);
        Self {
            tx,
            storage: None,
            host_id: "local".to_string(),
        }
    }

    pub fn with_storage(storage: Arc<Storage>, host_id: impl Into<String>) -> Self {
        let (tx, _) = broadcast::channel(512);
        Self {
            tx,
            storage: Some(storage),
            host_id: host_id.into(),
        }
    }

    pub fn publish(&self, event: impl Into<String>, data: Value) {
        self.publish_with_meta(event, None, data, None);
    }

    pub fn publish_with_meta(
        &self,
        event: impl Into<String>,
        entity_id: Option<&str>,
        data: Value,
        idempotency_key: Option<&str>,
    ) -> Option<u64> {
        let topic = event.into();
        let seq = self.storage.as_ref().and_then(|st| {
            st.append_event(
                &self.host_id,
                &topic,
                entity_id,
                &data,
                idempotency_key,
                now_ms(),
            )
            .ok()
            .map(|env| env.seq)
        });
        let _ = self.tx.send(DeckEvent {
            seq,
            event: topic,
            data,
        });
        seq
    }

    pub fn replay_since(&self, since_seq: u64, limit: usize) -> Vec<DeckEvent> {
        let Some(ref st) = self.storage else {
            return Vec::new();
        };
        st.list_events_since(since_seq, limit)
            .unwrap_or_default()
            .into_iter()
            .map(|env| DeckEvent {
                seq: Some(env.seq),
                event: env.topic,
                data: env.payload,
            })
            .collect()
    }

    pub fn subscribe(&self) -> broadcast::Receiver<DeckEvent> {
        self.tx.subscribe()
    }
}
