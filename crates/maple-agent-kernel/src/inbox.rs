//! Decoupled Agent Inbox Queue with Followup, Mid-Turn Steer, and Cancellation.
//!
//! Matches `deepseek-harness` inbox semantics:
//! - `followup` messages queue FIFO; each step claims at most ONE queued followup.
//! - `steer` messages have immediate priority and are all drained together into the next step,
//!   allowing users to interrupt or redirect an Agent mid-turn without losing context.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use tokio::sync::Notify;
use uuid::Uuid;

use crate::events::now_ms;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InboxPriority {
    Followup,
    Steer,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InboxMessage {
    pub id: String,
    pub content: String,
    pub priority: InboxPriority,
    pub created_at: u64,
}

#[derive(Default)]
struct InboxInner {
    steers: VecDeque<InboxMessage>,
    followups: VecDeque<InboxMessage>,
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

    pub fn push_followup(&self, content: impl Into<String>) -> InboxMessage {
        let msg = InboxMessage {
            id: format!("inb_{}", &Uuid::new_v4().simple().to_string()[..12]),
            content: content.into(),
            priority: InboxPriority::Followup,
            created_at: now_ms(),
        };
        if let Ok(mut g) = self.inner.lock() {
            g.followups.push_back(msg.clone());
        }
        self.notify.notify_one();
        msg
    }

    pub fn push_steer(&self, content: impl Into<String>) -> InboxMessage {
        let msg = InboxMessage {
            id: format!("str_{}", &Uuid::new_v4().simple().to_string()[..12]),
            content: content.into(),
            priority: InboxPriority::Steer,
            created_at: now_ms(),
        };
        if let Ok(mut g) = self.inner.lock() {
            g.steers.push_back(msg.clone());
        }
        self.notify.notify_one();
        msg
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
