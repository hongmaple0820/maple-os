pub mod claude;
pub mod codex;
pub mod dsh;
pub mod extra;
pub mod opencode;
pub mod zstd_frames;

use serde::{Deserialize, Serialize};

/// Accumulated token counts observed in transcript truth events.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenCounts {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
}

/// Accumulated structural event counts.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EventCounts {
    pub turns: u64,
    pub tool_calls: u64,
    pub approvals: u64,
    pub questions: u64,
}

/// Active waiting prompt/approval descriptor surfaced by truth folding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TruthWaiting {
    pub kind: String,
    pub ask_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seq: Option<i64>,
}
