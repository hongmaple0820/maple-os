use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use chrono::DateTime;
use magpie_contracts::honesty::{SessionPhase, SourceKind};
use serde_json::Value;

use crate::TruthWaiting;

const TAIL_BYTES: u64 = 32 * 1024;
const STALE_WORKING_MS: i64 = 20 * 60_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtraTruth {
    pub phase: SessionPhase,
    pub source_kind: SourceKind,
    pub verified: bool,
    pub rule: Option<String>,
    pub unknown_reason: Option<String>,
    pub last_ms: i64,
    pub waiting: Option<TruthWaiting>,
}

fn to_ms(v: Option<&Value>) -> i64 {
    let Some(val) = v else {
        return 0;
    };
    if let Some(n) = val.as_i64() {
        if n <= 0 {
            return 0;
        }
        return if n < 100_000_000_000 { n * 1000 } else { n };
    }
    if let Some(f) = val.as_f64() {
        if !f.is_finite() || f <= 0.0 {
            return 0;
        }
        let n = f.round() as i64;
        return if n < 100_000_000_000 { n * 1000 } else { n };
    }
    if let Some(s) = val.as_str() {
        if let Ok(n) = s.trim().parse::<i64>() {
            if n > 0 {
                return if n < 100_000_000_000 { n * 1000 } else { n };
            }
        }
        if let Ok(dt) = DateTime::parse_from_rfc3339(s.trim()) {
            return dt.timestamp_millis();
        }
    }
    0
}

fn make_truth_row(
    phase: SessionPhase,
    rule: Option<&str>,
    last_ms: i64,
    now_ms: i64,
    unknown_reason: Option<&str>,
    waiting: Option<TruthWaiting>,
) -> ExtraTruth {
    let mut final_phase = phase;
    let mut final_rule = rule.map(ToString::to_string);
    if phase == SessionPhase::Running && last_ms > 0 && now_ms - last_ms > STALE_WORKING_MS {
        final_phase = SessionPhase::Idle;
        let prefix = rule
            .and_then(|r| r.split(':').next())
            .unwrap_or("transcript");
        final_rule = Some(format!("{prefix}:stale-turn"));
    }
    let verified = final_phase != SessionPhase::Unknown;
    ExtraTruth {
        phase: final_phase,
        source_kind: SourceKind::Transcript,
        verified,
        rule: final_rule,
        unknown_reason: if verified {
            None
        } else {
            Some(unknown_reason.unwrap_or("no-evidence").to_string())
        },
        last_ms,
        waiting: if final_phase == SessionPhase::Waiting {
            waiting
        } else {
            None
        },
    }
}

/// Folds Gemini CLI structured session JSON (`~/.gemini/tmp/<proj>/chats/session-*.json`).
pub fn fold_gemini_session(j: &Value, mtime_ms: i64, now_ms: i64) -> ExtraTruth {
    let Some(msgs) = j.get("messages").and_then(|m| m.as_array()) else {
        if !j.is_object() {
            return make_truth_row(
                SessionPhase::Unknown,
                None,
                mtime_ms,
                now_ms,
                Some("unread"),
                None,
            );
        }
        let fallback_last = to_ms(j.get("lastUpdated").or_else(|| j.get("startTime")));
        return make_truth_row(
            SessionPhase::Unknown,
            None,
            if fallback_last > 0 { fallback_last } else { mtime_ms },
            now_ms,
            Some("no-evidence"),
            None,
        );
    };

    let mut last: Option<&Value> = None;
    for m in msgs.iter().rev() {
        let typ = m.get("type").and_then(|v| v.as_str()).unwrap_or_default();
        let role = m.get("role").and_then(|v| v.as_str()).unwrap_or_default();
        if matches!(typ, "user" | "gemini" | "assistant")
            || matches!(role, "user" | "model" | "assistant")
        {
            last = Some(m);
            break;
        }
    }

    let fallback = to_ms(j.get("lastUpdated").or_else(|| j.get("startTime")));
    let last_ms = last
        .map(|m| to_ms(m.get("timestamp")))
        .filter(|t| *t > 0)
        .unwrap_or(if fallback > 0 { fallback } else { mtime_ms });

    let Some(last_msg) = last else {
        return make_truth_row(
            SessionPhase::Unknown,
            None,
            last_ms,
            now_ms,
            Some("no-evidence"),
            None,
        );
    };

    let typ = last_msg.get("type").and_then(|v| v.as_str()).unwrap_or_default();
    let role = last_msg.get("role").and_then(|v| v.as_str()).unwrap_or_default();
    if typ == "user" || role == "user" {
        return make_truth_row(
            SessionPhase::Running,
            Some("gemini:user-open"),
            last_ms,
            now_ms,
            None,
            None,
        );
    }

    if let Some(tool_calls) = last_msg.get("toolCalls").and_then(|v| v.as_array()) {
        if let Some(awaiting) = tool_calls.iter().find(|tc| {
            tc.get("status")
                .and_then(|s| s.as_str())
                .is_some_and(|s| s.eq_ignore_ascii_case("awaiting_approval"))
        }) {
            let tool = awaiting
                .get("name")
                .or_else(|| awaiting.get("displayName"))
                .and_then(|v| v.as_str())
                .unwrap_or("tool")
                .to_string();
            let ask_id = awaiting
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("gemini-approval")
                .to_string();
            return make_truth_row(
                SessionPhase::Waiting,
                Some("gemini:awaiting-approval"),
                last_ms,
                now_ms,
                None,
                Some(TruthWaiting {
                    kind: "approval".to_string(),
                    ask_id,
                    tool_name: Some(tool),
                    since: Some(last_ms),
                    seq: None,
                }),
            );
        }

        let running = tool_calls.iter().any(|tc| {
            tc.get("status")
                .and_then(|s| s.as_str())
                .is_some_and(|s| {
                    matches!(
                        s.to_ascii_lowercase().as_str(),
                        "scheduled" | "executing" | "validating" | "running" | "pending"
                    )
                })
        });
        if running {
            return make_truth_row(
                SessionPhase::Running,
                Some("gemini:tool-running"),
                last_ms,
                now_ms,
                None,
                None,
            );
        }
    }

    make_truth_row(
        SessionPhase::Idle,
        Some("gemini:turn-complete"),
        last_ms,
        now_ms,
        None,
        None,
    )
}

fn read_tail_text(path: &Path, max_bytes: u64) -> Option<(String, i64)> {
    let meta = std::fs::metadata(path).ok()?;
    let size = meta.len();
    let len = size.min(max_bytes);
    let start = size.saturating_sub(len);
    let mut f = File::open(path).ok()?;
    f.seek(SeekFrom::Start(start)).ok()?;
    let mut buf = vec![0u8; len as usize];
    let n = f.read(&mut buf).ok()?;
    buf.truncate(n);
    let mtime_ms = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    Some((String::from_utf8_lossy(&buf).into_owned(), mtime_ms))
}

/// Folds Qwen Code JSONL tail transcript (`~/.qwen/projects/<proj>/chats/<id>.jsonl`).
pub fn fold_qwen_transcript(path: &Path, now_ms: i64, fallback_ms: i64) -> ExtraTruth {
    let Some((tail, mtime_ms)) = read_tail_text(path, TAIL_BYTES) else {
        return make_truth_row(
            SessionPhase::Unknown,
            None,
            fallback_ms,
            now_ms,
            Some("unread"),
            None,
        );
    };

    let base_ms = if mtime_ms > 0 { mtime_ms } else { fallback_ms };
    let mut last_turn: Option<(&'static str, Value)> = None;
    for line in tail.lines().rev() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(j) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        let typ = j.get("type").and_then(|v| v.as_str()).unwrap_or_default();
        let role = j
            .pointer("/message/role")
            .or_else(|| j.get("role"))
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        if typ == "user" || role == "user" {
            last_turn = Some(("user", j));
            break;
        }
        if typ == "assistant" || matches!(role, "assistant" | "model") {
            last_turn = Some(("assistant", j));
            break;
        }
    }

    let Some((role, j)) = last_turn else {
        return make_truth_row(
            SessionPhase::Unknown,
            None,
            base_ms,
            now_ms,
            Some("no-evidence"),
            None,
        );
    };

    let ts = to_ms(j.get("timestamp"));
    let last_ms = if ts > 0 { ts } else { base_ms };

    if role == "user" {
        return make_truth_row(
            SessionPhase::Running,
            Some("qwen:user-open"),
            last_ms,
            now_ms,
            None,
            None,
        );
    }

    let parts = j
        .pointer("/message/parts")
        .or_else(|| j.pointer("/message/content"))
        .and_then(|v| v.as_array());
    let has_tool = parts.is_some_and(|arr| {
        arr.iter().any(|p| {
            p.get("functionCall").is_some_and(|x| !x.is_null())
                || matches!(
                    p.get("type").and_then(|v| v.as_str()),
                    Some("tool_use" | "tool-call")
                )
        })
    });
    if has_tool {
        return make_truth_row(
            SessionPhase::Running,
            Some("qwen:tool-open"),
            last_ms,
            now_ms,
            None,
            None,
        );
    }

    make_truth_row(
        SessionPhase::Idle,
        Some("qwen:turn-complete"),
        last_ms,
        now_ms,
        None,
        None,
    )
}
