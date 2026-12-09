use serde::Serialize;
use serde_json::Value;
use tokio::sync::broadcast;

#[derive(Debug, Clone, Serialize)]
pub struct DeckEvent {
    pub event: String,
    pub data: Value,
}

/// Bounded broadcast bus preventing unbounded memory growth over 72h runs.
#[derive(Clone)]
pub struct EventBus {
    tx: broadcast::Sender<DeckEvent>,
}

impl Default for EventBus {
    fn default() -> Self {
        Self::new()
    }
}

impl EventBus {
    pub fn new() -> Self {
        let (tx, _) = broadcast::channel(256);
        Self { tx }
    }

    pub fn publish(&self, event: impl Into<String>, data: Value) {
        let _ = self.tx.send(DeckEvent {
            event: event.into(),
            data,
        });
    }

    pub fn subscribe(&self) -> broadcast::Receiver<DeckEvent> {
        self.tx.subscribe()
    }
}
