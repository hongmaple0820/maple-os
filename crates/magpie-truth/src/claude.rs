use std::collections::{HashMap, HashSet};
use std::path::Path;

use chrono::DateTime;
use magpie_contracts::honesty::{SessionPhase, SourceKind};
use serde_json::Value;

use crate::zstd_frames::read_transcript_text;
use crate::{TokenCounts, TruthWaiting};

const TAIL_BYTES: usize = 512 * 1024;
const ACTIVE_RUNNING_WINDOW_MS: i64 = 120_000;
const STALE_WAITING_MS: i64 = 20 * 60_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaudeTruthSummary {
    pub session_id: Option<String>,
    pub cwd: String,
    pub model: Option<String>,
    pub phase: SessionPhase,
    pub rule: String,
    pub source_kind: SourceKind,
    pub verified: bool,
    pub unknown_reason: Option<String>,
    pub waiting: Option<TruthWaiting>,
    pub tokens: TokenCounts,
    pub last_event_at: Option<i64>,
}

fn parse_ts_ms(v: Option<&Value>) -> Option<i64> {
    let val = v?;
    if let Some(n) = val.as_i64() {
        return Some(if n < 100_000_000_000 { n * 1000 } else { n });
    }
    if let Some(s) = val.as_str() {
        if let Ok(dt) = DateTime::parse_from_rfc3339(s.trim()) {
            return Some(dt.timestamp_millis());
        }
    }
    None
}

fn is_claude_ask_tool(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "askuserquestion" | "ask_user_question" | "exitplanmode" | "exit_plan_mode"
    )
}

/// Folds structured Claude Code JSONL events (`~/.claude/projects/<proj>/<id>.jsonl`).
/// Returns `None` when the file contains zero valid structured Claude transcript events.
pub fn fold_claude_events(events: &[Value], now_ms: Option<i64>) -> Option<ClaudeTruthSummary> {
    if events.is_empty() {
        return None;
    }

    let mut session_id: Option<String> = None;
    let mut cwd = String::new();
    let mut model: Option<String> = None;
    let mut tokens = TokenCounts::default();
    let mut last_event_at: Option<i64> = None;

    let mut pending_tools: HashMap<String, (String, Option<i64>)> = HashMap::new();
    let mut completed_tools: HashSet<String> = HashSet::new();
    let mut last_structured_kind = String::new();
    let mut last_stop_reason: Option<String> = None;
    let mut saw_structured = false;

    for ev in events {
        let Some(ev_type) = ev.get("type").and_then(|v| v.as_str()) else {
            continue;
        };
        if !matches!(
            ev_type,
            "user" | "assistant" | "system" | "progress" | "summary"
        ) {
            continue;
        }
        saw_structured = true;
        last_structured_kind = ev_type.to_string();

        if let Some(sid) = ev.get("sessionId").and_then(|v| v.as_str()) {
            if !sid.trim().is_empty() {
                session_id = Some(sid.trim().to_string());
            }
        }
        if let Some(c) = ev.get("cwd").and_then(|v| v.as_str()) {
            if !c.trim().is_empty() {
                cwd = c.trim().to_string();
            }
        }
        let ts = parse_ts_ms(ev.get("timestamp"));
        if let Some(t) = ts {
            last_event_at = Some(t);
        }

        let Some(msg) = ev.get("message") else {
            continue;
        };
        if let Some(m) = msg.get("model").and_then(|v| v.as_str()) {
            if !m.trim().is_empty() {
                model = Some(m.trim().to_string());
            }
        }
        if let Some(usage) = msg.get("usage") {
            tokens.input += usage
                .get("input_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            tokens.output += usage
                .get("output_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            tokens.cache_read += usage
                .get("cache_read_input_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
        }

        if ev_type == "assistant" {
            last_stop_reason = msg
                .get("stop_reason")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string());
        } else if ev_type == "user" {
            last_stop_reason = None;
        }

        if let Some(blocks) = msg.get("content").and_then(|c| c.as_array()) {
            for b in blocks {
                let b_type = b.get("type").and_then(|v| v.as_str()).unwrap_or_default();
                if b_type == "tool_use" {
                    let id = b
                        .get("id")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string();
                    let name = b
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("tool")
                        .to_string();
                    if !id.is_empty() && !completed_tools.contains(&id) {
                        pending_tools.insert(id, (name, ts));
                    }
                } else if b_type == "tool_result" {
                    if let Some(id) = b.get("tool_use_id").and_then(|v| v.as_str()) {
                        pending_tools.remove(id);
                        completed_tools.insert(id.to_string());
                    }
                }
            }
        }
    }

    if !saw_structured {
        return None;
    }
    // Without timestamps, pending tools, or assistant stop signals, we lack truth evidence of live state.
    if last_event_at.is_none()
        && pending_tools.is_empty()
        && last_stop_reason.is_none()
        && last_structured_kind != "assistant"
    {
        return None;
    }

    let now = now_ms.unwrap_or(0);
    let age_ms = match (now > 0, last_event_at) {
        (true, Some(t)) => now.saturating_sub(t),
        _ => 0,
    };

    // Determine phase strictly from structured events
    let mut waiting: Option<TruthWaiting> = None;
    let (phase, rule) = if let Some((ask_id, (tool_name, since))) = pending_tools
        .iter()
        .find(|(_, (name, _))| is_claude_ask_tool(name))
    {
        if now > 0 && age_ms > STALE_WAITING_MS {
            (SessionPhase::Idle, "claude:stale-ask".to_string())
        } else {
            let kind = if tool_name.to_ascii_lowercase().contains("plan") {
                "plan-review"
            } else {
                "question"
            };
            waiting = Some(TruthWaiting {
                kind: kind.to_string(),
                ask_id: ask_id.clone(),
                tool_name: Some(tool_name.clone()),
                since: *since,
                seq: None,
            });
            (SessionPhase::Waiting, format!("claude:{kind}"))
        }
    } else if !pending_tools.is_empty() || last_stop_reason.as_deref() == Some("tool_use") {
        if now == 0 || age_ms <= ACTIVE_RUNNING_WINDOW_MS {
            (SessionPhase::Running, "claude:tool-active".to_string())
        } else {
            (SessionPhase::Idle, "claude:stale-tool".to_string())
        }
    } else if last_structured_kind == "user" || last_structured_kind == "progress" {
        if now == 0 || age_ms <= ACTIVE_RUNNING_WINDOW_MS {
            (SessionPhase::Running, "claude:turn-in-progress".to_string())
        } else {
            (SessionPhase::Idle, "claude:stale-turn".to_string())
        }
    } else {
        (SessionPhase::Idle, "claude:end-turn".to_string())
    };

    Some(ClaudeTruthSummary {
        session_id,
        cwd,
        model,
        phase,
        rule,
        source_kind: SourceKind::Transcript,
        verified: phase != SessionPhase::Unknown,
        unknown_reason: None,
        waiting,
        tokens,
        last_event_at,
    })
}

pub fn read_claude_truth(path: &Path, now_ms: Option<i64>) -> Option<ClaudeTruthSummary> {
    let text = read_transcript_text(path, TAIL_BYTES).ok()?;
    let mut events = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
            events.push(val);
        }
    }
    fold_claude_events(&events, now_ms)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn folds_claude_running_waiting_idle_and_empty_fallback() {
        let now = 1_765_200_000_000_i64;
        // 1. Empty or unstructured -> None (scanner falls back to mtime/unknown)
        assert!(fold_claude_events(&[], Some(now)).is_none());
        assert!(fold_claude_events(&[json!({"foo": "bar"})], Some(now)).is_none());

        // 2. Unanswered AskUserQuestion -> Waiting
        let ask_events = vec![
            json!({
                "type": "user",
                "sessionId": "cc-1",
                "cwd": "/workspace/app",
                "timestamp": now - 5000,
                "message": { "role": "user", "content": "Help me refactor" }
            }),
            json!({
                "type": "assistant",
                "sessionId": "cc-1",
                "timestamp": now - 2000,
                "message": {
                    "role": "assistant",
                    "model": "claude-sonnet-4-5",
                    "stop_reason": "tool_use",
                    "usage": { "input_tokens": 120, "output_tokens": 45, "cache_read_input_tokens": 30 },
                    "content": [{ "type": "tool_use", "id": "tu_1", "name": "AskUserQuestion", "input": { "q": "Proceed?" } }]
                }
            }),
        ];
        let waiting = fold_claude_events(&ask_events, Some(now)).unwrap();
        assert_eq!(waiting.phase, SessionPhase::Waiting);
        assert!(waiting.verified);
        assert_eq!(waiting.source_kind, SourceKind::Transcript);
        assert_eq!(waiting.cwd, "/workspace/app");
        assert_eq!(waiting.model.as_deref(), Some("claude-sonnet-4-5"));
        assert_eq!(waiting.waiting.as_ref().unwrap().ask_id, "tu_1");
        assert_eq!(waiting.tokens.input, 120);

        // 3. Answered + end_turn -> Idle
        let mut done_events = ask_events;
        done_events.push(json!({
            "type": "user",
            "timestamp": now - 1500,
            "message": { "role": "user", "content": [{ "type": "tool_result", "tool_use_id": "tu_1", "content": "yes" }] }
        }));
        done_events.push(json!({
            "type": "assistant",
            "timestamp": now - 1000,
            "message": { "role": "assistant", "stop_reason": "end_turn", "content": [{ "type": "text", "text": "Done!" }] }
        }));
        let idle = fold_claude_events(&done_events, Some(now)).unwrap();
        assert_eq!(idle.phase, SessionPhase::Idle);
        assert!(idle.waiting.is_none());

        // 4. Active tool_use -> Running
        let running_events = vec![json!({
            "type": "assistant",
            "timestamp": now - 3000,
            "message": {
                "role": "assistant",
                "stop_reason": "tool_use",
                "content": [{ "type": "tool_use", "id": "tu_2", "name": "Bash", "input": { "command": "cargo test" } }]
            }
        })];
        let running = fold_claude_events(&running_events, Some(now)).unwrap();
        assert_eq!(running.phase, SessionPhase::Running);
    }
}
