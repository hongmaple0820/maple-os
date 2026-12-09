use std::fs;
use std::path::Path;
use std::time::UNIX_EPOCH;

use serde_json::{json, Value};

use crate::channel::{atomic_write_json, now_ms, valid_name};

pub const CHECK_IN_LIFETIME_MS: u64 = 20_000;
const PROMPT_LIFETIME_MS: u64 = 3_600_000;

/// Returns the last check-in timestamp (ms) if the Claude Code plugin is active and not ended.
pub fn last_check_in(session_id: &str, channel_root: &Path) -> Option<u64> {
    if !valid_name(session_id) {
        return None;
    }
    let path = channel_root
        .join("sessions")
        .join(format!("{session_id}.json"));
    let raw = fs::read_to_string(&path).ok()?;
    let val: Value = serde_json::from_str(&raw).ok()?;
    if val.get("ended").is_some_and(|v| !v.is_null()) {
        return None;
    }
    fs::metadata(&path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
}

pub fn is_online(session_id: &str, channel_root: &Path, now: u64) -> bool {
    last_check_in(session_id, channel_root)
        .map(|at| now.saturating_sub(at) < CHECK_IN_LIFETIME_MS)
        .unwrap_or(false)
}

/// Leaves a prompt file in `<channel>/prompts/<sessionId>/<msgId>.json` for Claude Code's plugin queue.
pub fn leave_claude_prompt(
    session_id: &str,
    msg_id: &str,
    text: &str,
    as_user: bool,
    channel_root: &Path,
) -> Result<(), String> {
    if !valid_name(session_id) || !valid_name(msg_id) {
        return Err("invalid session or message identity".to_string());
    }
    let path = channel_root
        .join("prompts")
        .join(session_id)
        .join(format!("{msg_id}.json"));
    if path.exists() {
        return Err("message id already exists in Claude prompt queue".to_string());
    }
    let now = now_ms();
    atomic_write_json(
        &path,
        &json!({
            "id": msg_id,
            "text": text,
            "at": now,
            "expiresAt": now + PROMPT_LIFETIME_MS,
            "asUser": as_user
        }),
    )
}
