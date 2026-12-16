use std::collections::HashMap;
use std::fs;
use std::path::Path;

use chrono::DateTime;
use magpie_contracts::domain::{ChatToolCall, ChatTurnRecord};
use magpie_truth::zstd_frames::read_transcript_text;
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;

const MAX_READ_BYTES: usize = 2 * 1024 * 1024;
const MAX_TOOL_OUTPUT_CHARS: usize = 16 * 1024;

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut iter = s.chars();
    let taken: String = iter.by_ref().take(max_chars).collect();
    if iter.next().is_some() {
        format!("{taken}\n…(truncated)")
    } else {
        taken
    }
}

fn parse_ts_ms(v: Option<&Value>) -> u64 {
    let Some(val) = v else {
        return 0;
    };
    if let Some(n) = val.as_i64() {
        if n <= 0 {
            return 0;
        }
        return (if n < 100_000_000_000 { n * 1000 } else { n }) as u64;
    }
    if let Some(s) = val.as_str() {
        if let Ok(n) = s.trim().parse::<i64>() {
            if n > 0 {
                return (if n < 100_000_000_000 { n * 1000 } else { n }) as u64;
            }
        }
        if let Ok(dt) = DateTime::parse_from_rfc3339(s.trim()) {
            return dt.timestamp_millis().max(0) as u64;
        }
    }
    0
}

fn flatten_value_text(v: Option<&Value>) -> String {
    let Some(val) = v else {
        return String::new();
    };
    if let Some(s) = val.as_str() {
        return s.to_string();
    }
    if let Some(arr) = val.as_array() {
        let mut parts = Vec::new();
        for item in arr {
            if let Some(s) = item.as_str() {
                parts.push(s.to_string());
            } else if let Some(t) = item.get("text").and_then(|x| x.as_str()) {
                parts.push(t.to_string());
            }
        }
        return parts.join("\n");
    }
    serde_json::to_string_pretty(val).unwrap_or_default()
}

/// Reads structured `ChatTurnRecord[]` from real local session transcripts across supported clients.
pub fn read_session_transcript(
    client: &str,
    file_path: Option<&Path>,
    session_id: &str,
    max_turns: usize,
) -> Vec<ChatTurnRecord> {
    let Some(path) = file_path else {
        return Vec::new();
    };
    if !path.exists() {
        return Vec::new();
    }

    let mut turns = match client.trim().to_ascii_lowercase().as_str() {
        "claude" => read_claude_transcript(path, session_id),
        "codex" => read_codex_transcript(path, session_id),
        "dsh" => read_dsh_transcript(path, session_id),
        "opencode" => read_opencode_transcript(path, session_id),
        "gemini" => read_gemini_transcript(path, session_id),
        "qwen" | "mimocode" => read_generic_jsonl_transcript(path, session_id),
        _ => Vec::new(),
    };

    if turns.len() > max_turns && max_turns > 0 {
        let skip = turns.len() - max_turns;
        turns.drain(0..skip);
    }
    turns
}

fn read_claude_transcript(path: &Path, session_id: &str) -> Vec<ChatTurnRecord> {
    let Ok(text) = read_transcript_text(path, MAX_READ_BYTES) else {
        return Vec::new();
    };
    let mut turns: Vec<ChatTurnRecord> = Vec::new();
    let mut tool_index: HashMap<String, (usize, usize)> = HashMap::new();

    for (idx, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(ev) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        let ev_type = ev.get("type").and_then(|v| v.as_str()).unwrap_or_default();
        if ev_type != "user" && ev_type != "assistant" {
            continue;
        }
        let Some(msg) = ev.get("message") else {
            continue;
        };
        let created_at = parse_ts_ms(ev.get("timestamp"));
        let model = msg
            .get("model")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let tokens_in = msg.pointer("/usage/input_tokens").and_then(|v| v.as_u64());
        let tokens_out = msg.pointer("/usage/output_tokens").and_then(|v| v.as_u64());

        let mut text_parts = Vec::new();
        let mut reasoning_parts = Vec::new();
        let mut tool_calls = Vec::new();

        if let Some(s) = msg.get("content").and_then(|c| c.as_str()) {
            if !s.trim().is_empty() {
                text_parts.push(s.to_string());
            }
        } else if let Some(blocks) = msg.get("content").and_then(|c| c.as_array()) {
            for b in blocks {
                let b_type = b.get("type").and_then(|v| v.as_str()).unwrap_or_default();
                match b_type {
                    "text" => {
                        if let Some(t) = b.get("text").and_then(|v| v.as_str()) {
                            if !t.is_empty() {
                                text_parts.push(t.to_string());
                            }
                        }
                    }
                    "thinking" => {
                        if let Some(t) = b.get("thinking").and_then(|v| v.as_str()) {
                            if !t.is_empty() {
                                reasoning_parts.push(t.to_string());
                            }
                        }
                    }
                    "tool_use" => {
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
                        let input = b
                            .get("input")
                            .map(|v| serde_json::to_string_pretty(v).unwrap_or_default())
                            .unwrap_or_default();
                        tool_calls.push(ChatToolCall {
                            id,
                            name,
                            input: truncate_chars(&input, MAX_TOOL_OUTPUT_CHARS),
                            output: None,
                            status: "running".to_string(),
                        });
                    }
                    "tool_result" => {
                        let tool_use_id = b
                            .get("tool_use_id")
                            .and_then(|v| v.as_str())
                            .unwrap_or_default();
                        let out_text = truncate_chars(
                            &flatten_value_text(b.get("content")),
                            MAX_TOOL_OUTPUT_CHARS,
                        );
                        let is_err = b.get("is_error").and_then(|v| v.as_bool()).unwrap_or(false);
                        if let Some(&(t_idx, c_idx)) = tool_index.get(tool_use_id) {
                            if let Some(tc) = turns
                                .get_mut(t_idx)
                                .and_then(|t| t.tool_calls.get_mut(c_idx))
                            {
                                tc.output = Some(out_text);
                                tc.status = if is_err { "error" } else { "done" }.to_string();
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        if text_parts.is_empty() && reasoning_parts.is_empty() && tool_calls.is_empty() {
            continue;
        }

        let turn_idx = turns.len();
        for (c_idx, tc) in tool_calls.iter().enumerate() {
            if !tc.id.is_empty() {
                tool_index.insert(tc.id.clone(), (turn_idx, c_idx));
            }
        }
        turns.push(ChatTurnRecord {
            id: ev
                .get("uuid")
                .and_then(|v| v.as_str())
                .map(str::to_string)
                .unwrap_or_else(|| format!("cc_{idx}")),
            session_id: session_id.to_string(),
            role: ev_type.to_string(),
            content: text_parts.join("\n"),
            reasoning: (!reasoning_parts.is_empty()).then(|| reasoning_parts.join("\n")),
            tool_calls,
            model,
            provider_id: None,
            tokens_in,
            tokens_out,
            created_at,
        });
    }
    turns
}

fn read_codex_transcript(path: &Path, session_id: &str) -> Vec<ChatTurnRecord> {
    let Ok(text) = read_transcript_text(path, MAX_READ_BYTES) else {
        return Vec::new();
    };
    let mut turns: Vec<ChatTurnRecord> = Vec::new();
    let mut call_index: HashMap<String, (usize, usize)> = HashMap::new();

    for (idx, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(ev) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        let ev_type = ev.get("type").and_then(|v| v.as_str()).unwrap_or_default();
        let created_at = parse_ts_ms(ev.get("timestamp"));
        let payload = ev.get("payload").unwrap_or(&Value::Null);
        let p_type = payload.get("type").and_then(|v| v.as_str()).unwrap_or_default();

        if ev_type == "event_msg" {
            match p_type {
                "user_message" => {
                    let msg = payload
                        .get("message")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string();
                    if !msg.is_empty() {
                        turns.push(ChatTurnRecord {
                            id: format!("cx_{idx}"),
                            session_id: session_id.to_string(),
                            role: "user".to_string(),
                            content: msg,
                            reasoning: None,
                            tool_calls: Vec::new(),
                            model: None,
                            provider_id: None,
                            tokens_in: None,
                            tokens_out: None,
                            created_at,
                        });
                    }
                }
                "agent_message" => {
                    let msg = payload
                        .get("message")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string();
                    if !msg.is_empty() {
                        turns.push(ChatTurnRecord {
                            id: format!("cx_{idx}"),
                            session_id: session_id.to_string(),
                            role: "assistant".to_string(),
                            content: msg,
                            reasoning: None,
                            tool_calls: Vec::new(),
                            model: None,
                            provider_id: None,
                            tokens_in: None,
                            tokens_out: None,
                            created_at,
                        });
                    }
                }
                "agent_reasoning" => {
                    let txt = payload
                        .get("text")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string();
                    if !txt.is_empty() {
                        turns.push(ChatTurnRecord {
                            id: format!("cx_{idx}"),
                            session_id: session_id.to_string(),
                            role: "assistant".to_string(),
                            content: String::new(),
                            reasoning: Some(txt),
                            tool_calls: Vec::new(),
                            model: None,
                            provider_id: None,
                            tokens_in: None,
                            tokens_out: None,
                            created_at,
                        });
                    }
                }
                _ => {}
            }
        } else if ev_type == "response_item" {
            match p_type {
                "function_call" | "custom_tool_call" => {
                    let call_id = payload
                        .get("call_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string();
                    let name = payload
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("tool")
                        .to_string();
                    let input = payload
                        .get("arguments")
                        .or_else(|| payload.get("input"))
                        .map(|v| {
                            if let Some(s) = v.as_str() {
                                s.to_string()
                            } else {
                                serde_json::to_string_pretty(v).unwrap_or_default()
                            }
                        })
                        .unwrap_or_default();
                    let t_idx = turns.len();
                    call_index.insert(call_id.clone(), (t_idx, 0));
                    turns.push(ChatTurnRecord {
                        id: format!("cx_{idx}"),
                        session_id: session_id.to_string(),
                        role: "assistant".to_string(),
                        content: String::new(),
                        reasoning: None,
                        tool_calls: vec![ChatToolCall {
                            id: call_id,
                            name,
                            input: truncate_chars(&input, MAX_TOOL_OUTPUT_CHARS),
                            output: None,
                            status: "running".to_string(),
                        }],
                        model: None,
                        provider_id: None,
                        tokens_in: None,
                        tokens_out: None,
                        created_at,
                    });
                }
                "function_call_output" | "custom_tool_call_output" => {
                    let call_id = payload
                        .get("call_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default();
                    let out = truncate_chars(
                        &flatten_value_text(payload.get("output")),
                        MAX_TOOL_OUTPUT_CHARS,
                    );
                    if let Some(&(t_idx, c_idx)) = call_index.get(call_id) {
                        if let Some(tc) = turns
                            .get_mut(t_idx)
                            .and_then(|t| t.tool_calls.get_mut(c_idx))
                        {
                            tc.output = Some(out);
                            tc.status = "done".to_string();
                        }
                    }
                }
                _ => {}
            }
        }
    }
    turns
}

fn read_dsh_transcript(path: &Path, session_id: &str) -> Vec<ChatTurnRecord> {
    let Ok(text) = read_transcript_text(path, MAX_READ_BYTES) else {
        return Vec::new();
    };
    let mut turns: Vec<ChatTurnRecord> = Vec::new();
    let mut call_index: HashMap<String, (usize, usize)> = HashMap::new();

    for (idx, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(ev) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        let ev_type = ev.get("type").and_then(|v| v.as_str()).unwrap_or_default();
        let created_at = parse_ts_ms(ev.get("time"));
        let data = ev.get("data").unwrap_or(&Value::Null);

        match ev_type {
            "user/message" | "prompt" => {
                let text = flatten_value_text(data.get("content").or_else(|| data.get("text")));
                if !text.is_empty() {
                    turns.push(ChatTurnRecord {
                        id: format!("dsh_{idx}"),
                        session_id: session_id.to_string(),
                        role: "user".to_string(),
                        content: text,
                        reasoning: None,
                        tool_calls: Vec::new(),
                        model: None,
                        provider_id: None,
                        tokens_in: None,
                        tokens_out: None,
                        created_at,
                    });
                }
            }
            "assistant/message" => {
                let text = flatten_value_text(
                    data.pointer("/message/content")
                        .or_else(|| data.get("content"))
                        .or_else(|| data.get("text")),
                );
                let reasoning = data
                    .pointer("/message/reasoning")
                    .or_else(|| data.get("reasoning"))
                    .and_then(|v| v.as_str())
                    .map(str::to_string);
                if !text.is_empty() || reasoning.is_some() {
                    turns.push(ChatTurnRecord {
                        id: format!("dsh_{idx}"),
                        session_id: session_id.to_string(),
                        role: "assistant".to_string(),
                        content: text,
                        reasoning,
                        tool_calls: Vec::new(),
                        model: data
                            .pointer("/message/model")
                            .and_then(|v| v.as_str())
                            .map(str::to_string),
                        provider_id: None,
                        tokens_in: None,
                        tokens_out: None,
                        created_at,
                    });
                }
            }
            "tool/call" => {
                let call_id = data
                    .get("callId")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string();
                let name = data
                    .get("name")
                    .or_else(|| data.get("toolName"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("tool")
                    .to_string();
                let input = flatten_value_text(data.get("arguments").or_else(|| data.get("input")));
                let t_idx = turns.len();
                call_index.insert(call_id.clone(), (t_idx, 0));
                turns.push(ChatTurnRecord {
                    id: format!("dsh_{idx}"),
                    session_id: session_id.to_string(),
                    role: "assistant".to_string(),
                    content: String::new(),
                    reasoning: None,
                    tool_calls: vec![ChatToolCall {
                        id: call_id,
                        name,
                        input: truncate_chars(&input, MAX_TOOL_OUTPUT_CHARS),
                        output: None,
                        status: "running".to_string(),
                    }],
                    model: None,
                    provider_id: None,
                    tokens_in: None,
                    tokens_out: None,
                    created_at,
                });
            }
            "tool/result" => {
                let call_id = data
                    .get("callId")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default();
                let out = truncate_chars(
                    &flatten_value_text(data.get("result").or_else(|| data.get("output"))),
                    MAX_TOOL_OUTPUT_CHARS,
                );
                if let Some(&(t_idx, c_idx)) = call_index.get(call_id) {
                    if let Some(tc) = turns
                        .get_mut(t_idx)
                        .and_then(|t| t.tool_calls.get_mut(c_idx))
                    {
                        tc.output = Some(out);
                        tc.status = "done".to_string();
                    }
                }
            }
            _ => {}
        }
    }
    turns
}

fn read_opencode_transcript(path: &Path, session_id: &str) -> Vec<ChatTurnRecord> {
    let Ok(conn) = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) else {
        return Vec::new();
    };
    let mut stmt = match conn.prepare(
        "SELECT id, time_created, data FROM message WHERE session_id = ?1 ORDER BY time_created ASC",
    ) {
        Ok(s) => s,
        Err(_) => return Vec::new(),
    };
    let msg_rows: Vec<(String, i64, String)> = match stmt.query_map([session_id], |r| {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?))
    }) {
        Ok(rows) => rows.flatten().collect(),
        Err(_) => return Vec::new(),
    };

    let mut turns = Vec::new();
    for (msg_id, time_created, data_raw) in msg_rows {
        let data: Value = serde_json::from_str(&data_raw).unwrap_or(Value::Null);
        let role = data
            .get("role")
            .and_then(|v| v.as_str())
            .unwrap_or("assistant")
            .to_string();
        let model = data.get("modelID").and_then(|v| v.as_str()).map(str::to_string);

        let mut text_parts = Vec::new();
        let mut tool_calls = Vec::new();
        if let Ok(mut p_stmt) =
            conn.prepare("SELECT id, data FROM part WHERE message_id = ?1 ORDER BY time_updated ASC")
        {
            if let Ok(parts) = p_stmt.query_map([&msg_id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            }) {
                for (pid, p_raw) in parts.flatten() {
                    let pv: Value = serde_json::from_str(&p_raw).unwrap_or(Value::Null);
                    let pt = pv.get("type").and_then(|v| v.as_str()).unwrap_or_default();
                    if pt == "text" {
                        if let Some(t) = pv.get("text").and_then(|v| v.as_str()) {
                            text_parts.push(t.to_string());
                        }
                    } else if pt == "tool" {
                        let name = pv
                            .get("tool")
                            .and_then(|v| v.as_str())
                            .unwrap_or("tool")
                            .to_string();
                        let status = pv
                            .pointer("/state/status")
                            .and_then(|v| v.as_str())
                            .unwrap_or("done")
                            .to_string();
                        let input = flatten_value_text(pv.pointer("/state/input"));
                        let output = pv
                            .pointer("/state/output")
                            .map(|v| truncate_chars(&flatten_value_text(Some(v)), MAX_TOOL_OUTPUT_CHARS));
                        tool_calls.push(ChatToolCall {
                            id: pid,
                            name,
                            input: truncate_chars(&input, MAX_TOOL_OUTPUT_CHARS),
                            output,
                            status,
                        });
                    }
                }
            }
        }
        if text_parts.is_empty() && tool_calls.is_empty() {
            continue;
        }
        turns.push(ChatTurnRecord {
            id: msg_id,
            session_id: session_id.to_string(),
            role,
            content: text_parts.join("\n"),
            reasoning: None,
            tool_calls,
            model,
            provider_id: None,
            tokens_in: None,
            tokens_out: None,
            created_at: time_created.max(0) as u64,
        });
    }
    turns
}

fn read_gemini_transcript(path: &Path, session_id: &str) -> Vec<ChatTurnRecord> {
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
        return Vec::new();
    };
    let Some(msgs) = val.get("messages").and_then(|m| m.as_array()) else {
        return Vec::new();
    };
    let mut turns = Vec::new();
    for (idx, m) in msgs.iter().enumerate() {
        let typ = m.get("type").or_else(|| m.get("role")).and_then(|v| v.as_str()).unwrap_or("assistant");
        let role = if typ == "user" { "user" } else { "assistant" };
        let content = flatten_value_text(m.get("content").or_else(|| m.get("parts")));
        if content.trim().is_empty() {
            continue;
        }
        turns.push(ChatTurnRecord {
            id: format!("gem_{idx}"),
            session_id: session_id.to_string(),
            role: role.to_string(),
            content,
            reasoning: None,
            tool_calls: Vec::new(),
            model: None,
            provider_id: None,
            tokens_in: None,
            tokens_out: None,
            created_at: parse_ts_ms(m.get("timestamp")),
        });
    }
    turns
}

fn read_generic_jsonl_transcript(path: &Path, session_id: &str) -> Vec<ChatTurnRecord> {
    let Ok(text) = read_transcript_text(path, MAX_READ_BYTES) else {
        return Vec::new();
    };
    let mut turns = Vec::new();
    for (idx, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        let role = v
            .get("role")
            .or_else(|| v.get("type"))
            .and_then(|x| x.as_str())
            .unwrap_or("assistant");
        let norm_role = if role.contains("user") {
            "user"
        } else if role.contains("assistant") || role.contains("model") {
            "assistant"
        } else {
            continue;
        };
        let content = flatten_value_text(
            v.get("content")
                .or_else(|| v.get("text"))
                .or_else(|| v.pointer("/message/content")),
        );
        if content.trim().is_empty() {
            continue;
        }
        turns.push(ChatTurnRecord {
            id: format!("gen_{idx}"),
            session_id: session_id.to_string(),
            role: norm_role.to_string(),
            content,
            reasoning: None,
            tool_calls: Vec::new(),
            model: None,
            provider_id: None,
            tokens_in: None,
            tokens_out: None,
            created_at: parse_ts_ms(v.get("timestamp").or_else(|| v.get("ts"))),
        });
    }
    turns
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_claude_transcript_with_thinking_and_tool_pairs() {
        let dir = std::env::temp_dir().join(format!("magpie-tr-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let file = dir.join("cc-1.jsonl");
        let lines = [
            json!({
                "type": "user",
                "uuid": "u1",
                "timestamp": "2026-12-10T10:00:00Z",
                "message": { "role": "user", "content": "Check cargo" }
            }),
            json!({
                "type": "assistant",
                "uuid": "a1",
                "timestamp": "2026-12-10T10:00:02Z",
                "message": {
                    "role": "assistant",
                    "model": "claude-sonnet-4-5",
                    "usage": { "input_tokens": 100, "output_tokens": 25 },
                    "content": [
                        { "type": "thinking", "thinking": "Run cargo check" },
                        { "type": "tool_use", "id": "tu_1", "name": "Bash", "input": { "command": "cargo check" } }
                    ]
                }
            }),
            json!({
                "type": "user",
                "uuid": "u2",
                "timestamp": "2026-12-10T10:00:04Z",
                "message": {
                    "role": "user",
                    "content": [
                        { "type": "tool_result", "tool_use_id": "tu_1", "content": "Finished OK" }
                    ]
                }
            }),
        ];
        fs::write(
            &file,
            lines
                .iter()
                .map(|v| serde_json::to_string(v).unwrap())
                .collect::<Vec<_>>()
                .join("\n"),
        )
        .unwrap();

        let turns = read_session_transcript("claude", Some(&file), "cc-1", 50);
        assert_eq!(turns.len(), 2);
        assert_eq!(turns[0].role, "user");
        assert_eq!(turns[0].content, "Check cargo");
        assert_eq!(turns[1].role, "assistant");
        assert_eq!(turns[1].reasoning.as_deref(), Some("Run cargo check"));
        assert_eq!(turns[1].tool_calls.len(), 1);
        assert_eq!(turns[1].tool_calls[0].status, "done");
        assert_eq!(turns[1].tool_calls[0].output.as_deref(), Some("Finished OK"));

        let _ = fs::remove_dir_all(&dir);
    }
}
