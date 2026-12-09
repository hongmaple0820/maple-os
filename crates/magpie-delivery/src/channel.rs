use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

const APP_LIFETIME_MS: u64 = 10_000;
const ASK_STALE_MS: u64 = 10 * 60 * 1000;
const PROMPT_LIFETIME_MS: u64 = 3_600_000;

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn channel_root(home_dir: &Path) -> PathBuf {
    if let Ok(given) = std::env::var("MAGPIE_HUD_CHANNEL")
        .or_else(|_| std::env::var("MAGPIE_AGENTS_CHANNEL"))
    {
        let p = PathBuf::from(given);
        if p.is_absolute() {
            return p;
        }
    }
    home_dir.join(".magpie-agents").join("channel")
}

pub fn valid_name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

pub fn atomic_write_json(path: &Path, value: &Value) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "invalid target path without parent".to_string())?;
    fs::create_dir_all(parent).map_err(|e| format!("mkdir failed: {e}"))?;
    let tmp_name = format!(".{}.{}.tmp", std::process::id(), Uuid::new_v4().simple());
    let tmp = parent.join(tmp_name);
    let text = serde_json::to_string(value).map_err(|e| e.to_string())?;
    if let Err(err) = fs::write(&tmp, text) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("write failed: {err}"));
    }
    if let Err(err) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("rename failed: {err}"));
    }
    Ok(())
}

fn read_json(path: &Path) -> Option<Value> {
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelStatus {
    pub dir: String,
    pub installed: bool,
    pub online: bool,
    pub sessions: usize,
    pub asks: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingChannelAsk {
    pub id: String,
    pub kind: String,
    pub session_id: String,
    pub host: String,
    pub at: Option<u64>,
    pub age_ms: Option<u64>,
    pub stale: bool,
    pub tool_name: String,
    pub call_id: String,
    pub reason: String,
    pub arguments: String,
    pub questions: Vec<Value>,
}

pub fn beat(root: &Path) -> bool {
    let payload = json!({
        "at": now_ms(),
        "pid": std::process::id(),
        "channelVersion": 1
    });
    atomic_write_json(&root.join("app.json"), &payload).is_ok()
}

pub fn channel_status(root: &Path) -> ChannelStatus {
    let plugin = read_json(&root.join("plugin.json"));
    let at = plugin
        .as_ref()
        .and_then(|v| v.get("at"))
        .and_then(|v| v.as_u64());
    let now = now_ms();
    let online = at
        .map(|ts| now.saturating_sub(ts) < APP_LIFETIME_MS * 3)
        .unwrap_or(false);
    let sessions = fs::read_dir(root.join("sessions"))
        .map(|it| {
            it.flatten()
                .filter(|e| {
                    e.file_name()
                        .to_str()
                        .is_some_and(|n| n.ends_with(".json") && !n.contains(".tmp"))
                })
                .count()
        })
        .unwrap_or(0);
    let asks = fs::read_dir(root.join("asks"))
        .map(|it| {
            it.flatten()
                .filter(|e| {
                    e.file_name()
                        .to_str()
                        .is_some_and(|n| n.ends_with(".json") && !n.contains(".tmp"))
                })
                .count()
        })
        .unwrap_or(0);

    ChannelStatus {
        dir: root.to_string_lossy().into_owned(),
        installed: plugin.is_some(),
        online,
        sessions,
        asks,
    }
}

pub fn pending_asks(root: &Path) -> Vec<PendingChannelAsk> {
    let asks_dir = root.join("asks");
    let Ok(entries) = fs::read_dir(&asks_dir) else {
        return Vec::new();
    };
    let now = now_ms();
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.ends_with(".json") || name.contains(".tmp") {
            continue;
        }
        let Some(ask) = read_json(&entry.path()) else {
            continue;
        };
        let Some(id) = ask.get("id").and_then(|v| v.as_str()) else {
            continue;
        };
        let at = ask.get("at").and_then(|v| v.as_u64());
        let age_ms = at.map(|ts| now.saturating_sub(ts));
        let kind = if ask.get("kind").and_then(|v| v.as_str()) == Some("question") {
            "question".to_string()
        } else {
            "approval".to_string()
        };
        out.push(PendingChannelAsk {
            id: id.to_string(),
            kind,
            session_id: ask
                .get("sessionId")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
            host: ask
                .get("host")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
            at,
            age_ms,
            stale: age_ms.is_some_and(|a| a > ASK_STALE_MS),
            tool_name: ask
                .get("toolName")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
            call_id: ask
                .get("callId")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
            reason: ask
                .get("reason")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
            arguments: ask
                .get("arguments")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
            questions: ask
                .get("questions")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default(),
        });
    }
    out.sort_by_key(|a| a.at.unwrap_or(0));
    out
}

fn is_valid_ask_id(id: &str) -> bool {
    id.starts_with("ask_")
        && id.len() > 4
        && id.len() <= 44
        && id[4..].chars().all(|c| c.is_ascii_alphanumeric())
}

/// Real writeback of approval/question decision into `<channel>/asks/<id>.answer`.
pub fn answer_ask(id: &str, value: &Value, root: &Path) -> Result<(), String> {
    if !is_valid_ask_id(id) {
        return Err("卡 id 不合法。".to_string());
    }
    let ask_file = root.join("asks").join(format!("{id}.json"));
    let ask = read_json(&ask_file).ok_or_else(|| "这张卡已经不在等回答了。".to_string())?;
    let kind = ask.get("kind").and_then(|v| v.as_str()).unwrap_or("approval");

    let normalized = if kind == "approval" {
        let s = value.as_str().unwrap_or_default();
        if !matches!(s, "allowed-once" | "allowed-always" | "rejected") {
            return Err("审批只有同意或拒绝两种答案。".to_string());
        }
        if s == "allowed-always" {
            json!("allowed-once")
        } else {
            json!(s)
        }
    } else {
        let answers = value
            .get("answers")
            .and_then(|v| v.as_array())
            .ok_or_else(|| "这组问题要每题都有一个答案。".to_string())?;
        let wanted = ask
            .get("questions")
            .and_then(|v| v.as_array())
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        if answers.len() != wanted.len() {
            return Err("这组问题要每题都有一个答案。".to_string());
        }
        for item in answers {
            let qid = item
                .get("id")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "答案缺少题号。".to_string())?;
            if !wanted
                .iter()
                .any(|q| q.get("id").and_then(|v| v.as_str()) == Some(qid))
            {
                return Err("答案里有这道题没有的题号。".to_string());
            }
            let selected = item
                .get("selected")
                .and_then(|v| v.as_array())
                .ok_or_else(|| "选项答案必须是字符串数组。".to_string())?;
            if selected.iter().any(|s| !s.is_string()) {
                return Err("选项答案必须是字符串数组。".to_string());
            }
        }
        value.clone()
    };

    let ans_file = root.join("asks").join(format!("{id}.answer"));
    let payload = json!({
        "value": normalized,
        "rawValue": value,
        "at": now_ms(),
        "by": "magpie-deck"
    });
    atomic_write_json(&ans_file, &payload)?;

    if ask.get("test").and_then(|v| v.as_bool()) == Some(true)
        || id.starts_with("ask_test")
        || id.starts_with("ask_cc")
    {
        let _ = fs::remove_file(&ask_file);
        let _ = fs::remove_file(&ans_file);
    }

    if let Ok(mut f) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(root.join("asks.log.jsonl"))
    {
        let log_line = json!({
            "at": now_ms(),
            "id": id,
            "kind": kind,
            "sessionId": ask.get("sessionId").and_then(|v| v.as_str()).unwrap_or_default(),
            "by": "magpie-deck",
            "value": normalized,
        });
        let _ = writeln!(f, "{log_line}");
    }
    Ok(())
}

/// Writes a queued prompt message to `<channel>/prompts/<session>/<id>.json`.
pub fn prompt_session(session_id: &str, text: &str, root: &Path) -> Result<String, String> {
    if !valid_name(session_id) {
        return Err("sessionId 不合法。".to_string());
    }
    if text.trim().is_empty() {
        return Err("prompt text 不能为空。".to_string());
    }
    let msg_id = format!("prm_{}", Uuid::new_v4().simple());
    let now = now_ms();
    let file = root
        .join("prompts")
        .join(session_id)
        .join(format!("{msg_id}.json"));
    let payload = json!({
        "id": msg_id,
        "text": text,
        "at": now,
        "expiresAt": now + PROMPT_LIFETIME_MS,
        "asUser": true
    });
    atomic_write_json(&file, &payload)?;
    Ok(msg_id)
}
