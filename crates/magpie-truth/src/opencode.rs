use chrono::DateTime;
use magpie_contracts::honesty::{SessionPhase, SourceKind};
use rusqlite::Connection;
use serde_json::Value;

const STALE_WORKING_MS: i64 = 20 * 60_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenCodeTruth {
    pub phase: SessionPhase,
    pub source_kind: SourceKind,
    pub verified: bool,
    pub rule: Option<String>,
    pub unknown_reason: Option<String>,
    pub last_ms: i64,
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

fn make_row(
    phase: SessionPhase,
    rule: Option<&str>,
    last_ms: i64,
    now_ms: i64,
    unknown_reason: Option<&str>,
) -> OpenCodeTruth {
    let mut final_phase = phase;
    let mut final_rule = rule.map(ToString::to_string);
    if phase == SessionPhase::Running && last_ms > 0 && now_ms - last_ms > STALE_WORKING_MS {
        final_phase = SessionPhase::Idle;
        final_rule = Some("opencode:stale-turn".to_string());
    }
    let verified = final_phase != SessionPhase::Unknown;
    OpenCodeTruth {
        phase: final_phase,
        source_kind: SourceKind::Events,
        verified,
        rule: final_rule,
        unknown_reason: if final_phase == SessionPhase::Unknown {
            Some(unknown_reason.unwrap_or("no-evidence").to_string())
        } else {
            None
        },
        last_ms,
    }
}

/// 1:1 port of `foldOpenCodeDbTruth` from `magpie-hud/lib/truth/extra-truth.mjs`.
pub fn fold_opencode_db_truth(
    conn: &Connection,
    session_id: &str,
    now_ms: i64,
    fallback_ms: i64,
) -> OpenCodeTruth {
    let mut stmt = match conn.prepare(
        "SELECT id, time_created, time_updated, data FROM message WHERE session_id = ?1 ORDER BY time_updated DESC, rowid DESC LIMIT 1",
    ) {
        Ok(s) => s,
        Err(_) => {
            return make_row(
                SessionPhase::Unknown,
                None,
                fallback_ms,
                now_ms,
                Some("unread"),
            )
        }
    };

    let row: Option<(String, Option<i64>, Option<i64>, String)> = stmt
        .query_row([session_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })
        .ok();

    let Some((msg_id, time_created, time_updated, data_raw)) = row else {
        return make_row(
            SessionPhase::Unknown,
            None,
            fallback_ms,
            now_ms,
            Some("no-evidence"),
        );
    };

    let Ok(data) = serde_json::from_str::<Value>(&data_raw) else {
        let ts = time_updated.map(|t| if t < 100_000_000_000 { t * 1000 } else { t }).unwrap_or(fallback_ms);
        return make_row(SessionPhase::Unknown, None, ts, now_ms, Some("unread"));
    };

    let role = data.get("role").and_then(|v| v.as_str()).unwrap_or_default();
    let last_ms = [
        to_ms(data.pointer("/time/completed")),
        to_ms(data.pointer("/time/updated")),
        time_updated.map(|t| if t < 100_000_000_000 { t * 1000 } else { t }).unwrap_or(0),
        time_created.map(|t| if t < 100_000_000_000 { t * 1000 } else { t }).unwrap_or(0),
        fallback_ms,
    ]
    .into_iter()
    .find(|&v| v > 0)
    .unwrap_or(fallback_ms);

    if role == "user" {
        return make_row(
            SessionPhase::Running,
            Some("opencode:user-open"),
            last_ms,
            now_ms,
            None,
        );
    }

    if role == "assistant" {
        let mut parts: Vec<Value> = Vec::new();
        if let Ok(mut part_stmt) = conn.prepare(
            "SELECT data FROM part WHERE message_id = ?1 ORDER BY time_updated DESC, rowid DESC LIMIT 8",
        ) {
            if let Ok(rows) = part_stmt.query_map([&msg_id], |r| r.get::<_, String>(0)) {
                for raw_res in rows.flatten() {
                    if let Ok(v) = serde_json::from_str::<Value>(&raw_res) {
                        parts.push(v);
                    }
                }
            }
        }

        let active_tool = parts.iter().any(|p| {
            p.get("type").and_then(|v| v.as_str()) == Some("tool")
                && matches!(
                    p.pointer("/state/status")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_ascii_lowercase())
                        .as_deref(),
                    Some("pending") | Some("running")
                )
        });
        if active_tool {
            return make_row(
                SessionPhase::Running,
                Some("opencode:tool-running"),
                last_ms,
                now_ms,
                None,
            );
        }

        let step_finish = parts
            .iter()
            .find(|p| p.get("type").and_then(|v| v.as_str()) == Some("step-finish"));
        let finish_reason = step_finish
            .and_then(|p| p.get("reason"))
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        let completed = data.pointer("/time/completed").is_some_and(|v| !v.is_null())
            || data.get("error").is_some_and(|v| !v.is_null())
            || matches!(
                data.get("finish").and_then(|v| v.as_str()),
                Some("stop") | Some("end_turn")
            )
            || matches!(finish_reason, "stop" | "end_turn" | "length");
        if completed {
            return make_row(
                SessionPhase::Idle,
                Some("opencode:turn-complete"),
                last_ms,
                now_ms,
                None,
            );
        }

        if finish_reason == "tool-calls" {
            return make_row(
                SessionPhase::Running,
                Some("opencode:tool-calls"),
                last_ms,
                now_ms,
                None,
            );
        }

        return make_row(
            SessionPhase::Running,
            Some("opencode:assistant-open"),
            last_ms,
            now_ms,
            None,
        );
    }

    make_row(
        SessionPhase::Unknown,
        None,
        last_ms,
        now_ms,
        Some("no-evidence"),
    )
}
