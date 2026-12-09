use std::collections::HashMap;
use std::path::Path;

use chrono::DateTime;
use magpie_contracts::honesty::{SessionPhase, SourceKind};
use serde_json::Value;

use crate::dsh::parse_jsonl_events;
use crate::zstd_frames::read_transcript_text;
use crate::{EventCounts, TruthWaiting};

const TAIL_LINES: usize = 400;
const STALE_WORKING_MS: i64 = 10 * 60_000;

#[derive(Debug, Clone)]
struct CodexCall {
    seq: Option<i64>,
    at: Option<i64>,
    name: String,
    turn: String,
}

#[derive(Debug, Clone)]
pub struct CodexFoldState {
    pub session_id: Option<String>,
    pub cwd: String,
    pub last_ordinal: i64,
    pub last_type: Option<String>,
    pub last_event_at: Option<i64>,
    pub current_turn: Option<String>,
    turns: HashMap<String, Option<i64>>,
    calls: HashMap<String, CodexCall>,
    asks: HashMap<String, CodexCall>,
    pub counts: EventCounts,
    pub saw_activity: bool,
    pub unknown_reason: Option<String>,
}

impl Default for CodexFoldState {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodexTruthSummary {
    pub session_id: Option<String>,
    pub cwd: String,
    pub phase: SessionPhase,
    pub raw_phase: &'static str,
    pub rule: String,
    pub source_kind: SourceKind,
    pub verified: bool,
    pub unknown_reason: Option<String>,
    pub waiting: Option<TruthWaiting>,
    pub counts: EventCounts,
    pub last_event_at: Option<i64>,
    pub last_seq: Option<i64>,
}

fn is_codex_ask_tool(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    for pat in ["request_user_input", "ask_user", "input"] {
        let mut idx = 0;
        while let Some(pos) = lower[idx..].find(pat) {
            let abs = idx + pos;
            let boundary_ok = abs == 0 || !lower.as_bytes()[abs - 1].is_ascii_lowercase();
            if boundary_ok {
                return true;
            }
            idx = abs + pat.len();
        }
    }
    false
}

fn parse_ts_ms(s: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|dt| dt.timestamp_millis())
}

impl CodexFoldState {
    pub fn new() -> Self {
        Self {
            session_id: None,
            cwd: String::new(),
            last_ordinal: -1,
            last_type: None,
            last_event_at: None,
            current_turn: None,
            turns: HashMap::new(),
            calls: HashMap::new(),
            asks: HashMap::new(),
            counts: EventCounts::default(),
            saw_activity: false,
            unknown_reason: Some("no-evidence".to_string()),
        }
    }

    pub fn reduce(&mut self, ev: &Value) {
        let Some(ev_type) = ev.get("type").and_then(|v| v.as_str()) else {
            return;
        };
        let ordinal = ev.get("ordinal").and_then(|v| v.as_i64());
        if let Some(ord) = ordinal {
            if ord <= self.last_ordinal {
                return;
            }
            self.last_ordinal = ord;
        }
        if let Some(ts) = ev.get("timestamp").and_then(|v| v.as_str()) {
            if let Some(ms) = parse_ts_ms(ts) {
                self.last_event_at = Some(ms);
            }
        }
        self.last_type = Some(ev_type.to_string());
        let payload = ev.get("payload").unwrap_or(&Value::Null);

        match ev_type {
            "session_meta" => {
                if let Some(id) = payload
                    .get("id")
                    .or_else(|| payload.get("session_id"))
                    .and_then(|v| v.as_str())
                {
                    if !id.is_empty() {
                        self.session_id = Some(id.to_string());
                    }
                }
                if let Some(cwd) = payload.get("cwd").and_then(|v| v.as_str()) {
                    self.cwd = cwd.to_string();
                }
            }
            "event_msg" => {
                let et = payload.get("type").and_then(|v| v.as_str());
                match et {
                    Some("task_started") => {
                        if let Some(turn_id) = payload.get("turn_id").and_then(|v| v.as_str()) {
                            if !turn_id.is_empty() {
                                self.turns.insert(turn_id.to_string(), ordinal);
                                self.counts.turns += 1;
                                self.current_turn = Some(turn_id.to_string());
                            }
                        }
                        self.saw_activity = true;
                        self.last_type = Some("task-started".to_string());
                    }
                    Some("task_complete") => {
                        if let Some(turn_id) = payload.get("turn_id").and_then(|v| v.as_str()) {
                            self.turns.remove(turn_id);
                            if self.current_turn.as_deref() == Some(turn_id) {
                                self.current_turn = None;
                            }
                        }
                        self.saw_activity = true;
                        self.last_type = Some("task-complete".to_string());
                    }
                    Some("turn_aborted") => {
                        let turn_id = payload
                            .get("turn_id")
                            .and_then(|v| v.as_str())
                            .unwrap_or_default();
                        self.turns.remove(turn_id);
                        if self.current_turn.as_deref() == Some(turn_id) {
                            self.current_turn = None;
                        }
                        self.asks.retain(|_, a| a.turn != turn_id);
                        self.calls.retain(|_, c| c.turn != turn_id);
                        self.saw_activity = true;
                        self.last_type = Some("turn-aborted".to_string());
                    }
                    Some("item_completed") => {
                        self.saw_activity = true;
                        self.last_type = Some("item-completed".to_string());
                    }
                    _ => {}
                }
            }
            "response_item" => {
                let rt = payload.get("type").and_then(|v| v.as_str());
                match rt {
                    Some("message") => {
                        let role = payload
                            .get("role")
                            .and_then(|v| v.as_str())
                            .unwrap_or_default();
                        if role == "user" {
                            self.last_type = Some("user-message".to_string());
                            self.asks.clear();
                        } else {
                            self.last_type = Some("assistant-message".to_string());
                            self.saw_activity = true;
                        }
                    }
                    Some("custom_tool_call") | Some("function_call") => {
                        let call_id = payload
                            .get("call_id")
                            .or_else(|| payload.get("id"))
                            .and_then(|v| v.as_str())
                            .unwrap_or_default();
                        let name = payload
                            .get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or_default();
                        let turn = payload
                            .get("turn_id")
                            .and_then(|v| v.as_str())
                            .map(ToString::to_string)
                            .or_else(|| self.current_turn.clone())
                            .unwrap_or_default();
                        if !call_id.is_empty() {
                            let call = CodexCall {
                                seq: ordinal,
                                at: self.last_event_at,
                                name: name.to_string(),
                                turn,
                            };
                            if is_codex_ask_tool(name) {
                                self.asks.insert(call_id.to_string(), call.clone());
                                self.counts.questions += 1;
                            }
                            self.calls.insert(call_id.to_string(), call);
                            self.counts.tool_calls += 1;
                        }
                        self.saw_activity = true;
                        self.last_type = Some("tool-call".to_string());
                    }
                    Some("custom_tool_call_output") | Some("function_call_output") => {
                        let call_id = payload
                            .get("call_id")
                            .or_else(|| payload.get("id"))
                            .and_then(|v| v.as_str())
                            .unwrap_or_default();
                        if !call_id.is_empty() {
                            self.calls.remove(call_id);
                            self.asks.remove(call_id);
                        }
                        self.saw_activity = true;
                        self.last_type = Some("tool-result".to_string());
                    }
                    _ => {}
                }
            }
            _ => {}
        }

        if self.unknown_reason.as_deref() == Some("no-evidence") {
            self.unknown_reason = None;
        }
    }

    pub fn fold_events(events: &[Value]) -> Self {
        let mut state = Self::new();
        let mut expected: Option<i64> = None;
        for ev in events {
            let ordinal = ev.get("ordinal").and_then(|v| v.as_i64());
            if let Some(ord) = ordinal {
                if ord <= state.last_ordinal {
                    continue;
                }
                if expected.is_none() {
                    expected = Some(ord);
                }
                if let Some(exp) = expected {
                    if ord != exp {
                        state.unknown_reason = Some(format!("seq-gap:expected:{exp}:got:{ord}"));
                        return state;
                    }
                }
                expected = Some(ord + 1);
            }
            state.reduce(ev);
        }
        state
    }

    pub fn summary(&self, now_ms: Option<i64>) -> CodexTruthSummary {
        let (raw_phase, rule_str, waiting) = if self.unknown_reason.is_some() {
            ("unknown", "unknown", None)
        } else if !self.asks.is_empty() {
            let mut asks: Vec<_> = self.asks.iter().collect();
            asks.sort_by_key(|(_, a)| a.seq);
            let (call_id, a) = asks[0];
            (
                "waiting",
                "ask-user-input",
                Some(TruthWaiting {
                    kind: "question".to_string(),
                    ask_id: if a.name.is_empty() {
                        call_id.clone()
                    } else {
                        a.name.clone()
                    },
                    tool_name: if a.name.is_empty() {
                        None
                    } else {
                        Some(a.name.clone())
                    },
                    since: a.at,
                    seq: a.seq,
                }),
            )
        } else if !self.turns.is_empty() || !self.calls.is_empty() {
            let rule = if !self.calls.is_empty() {
                "tool-open"
            } else {
                "turn-open"
            };
            ("working", rule, None)
        } else if self.last_type.as_deref() == Some("user-message") {
            ("working", "user-input-pending-turn", None)
        } else if matches!(
            self.last_type.as_deref(),
            Some("task-complete") | Some("turn-aborted")
        ) {
            ("paused", "turn-closed-tail", None)
        } else if self.saw_activity {
            ("paused", "tail-closed", None)
        } else if self.counts.turns > 0 {
            ("paused", "turn-closed", None)
        } else if self.session_id.is_some() {
            ("starting", "session-only", None)
        } else if self.last_type.is_some() {
            ("starting", "metadata-only", None)
        } else {
            ("unknown", "no-evidence", None)
        };

        let mut phase = match raw_phase {
            "working" => SessionPhase::Running,
            "waiting" => SessionPhase::Waiting,
            "paused" | "starting" => SessionPhase::Idle,
            _ => SessionPhase::Unknown,
        };
        let mut rule = if raw_phase == "unknown" {
            format!(
                "unknown:{}",
                self.unknown_reason.as_deref().unwrap_or("no-evidence")
            )
        } else {
            rule_str.to_string()
        };

        if phase == SessionPhase::Running {
            if let (Some(now), Some(last_at)) = (now_ms, self.last_event_at) {
                if now - last_at > STALE_WORKING_MS {
                    phase = SessionPhase::Idle;
                    rule = "stale-working".to_string();
                }
            }
        }

        CodexTruthSummary {
            session_id: self.session_id.clone(),
            cwd: self.cwd.clone(),
            phase,
            raw_phase,
            rule,
            source_kind: if self.last_type.is_some()
                || self.unknown_reason.as_deref() != Some("no-evidence")
            {
                SourceKind::Transcript
            } else {
                SourceKind::None
            },
            verified: phase != SessionPhase::Unknown,
            unknown_reason: if phase == SessionPhase::Unknown {
                Some(
                    self.unknown_reason
                        .clone()
                        .unwrap_or_else(|| "no-evidence".to_string()),
                )
            } else {
                None
            },
            waiting: if phase == SessionPhase::Waiting {
                waiting
            } else {
                None
            },
            counts: self.counts.clone(),
            last_event_at: self.last_event_at,
            last_seq: if self.last_ordinal >= 0 {
                Some(self.last_ordinal)
            } else {
                None
            },
        }
    }
}

/// Decodes a Codex `.jsonl` or `.jsonl.zst` transcript and folds its tail window.
pub fn read_codex_truth(path: &Path, now_ms: Option<i64>) -> CodexTruthSummary {
    match read_transcript_text(path, 16 * 1024 * 1024) {
        Ok(text) => {
            let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
            if lines.is_empty() {
                return CodexTruthSummary {
                    session_id: None,
                    cwd: String::new(),
                    phase: SessionPhase::Unknown,
                    raw_phase: "unknown",
                    rule: "unknown:no-evidence".to_string(),
                    source_kind: SourceKind::Transcript,
                    verified: false,
                    unknown_reason: Some("no-evidence".to_string()),
                    waiting: None,
                    counts: EventCounts::default(),
                    last_event_at: None,
                    last_seq: None,
                };
            }
            let start = lines.len().saturating_sub(TAIL_LINES);
            let tail = lines[start..].join("\n");
            let (events, bad) = parse_jsonl_events(&tail);
            if bad > 0 && events.is_empty() {
                return CodexTruthSummary {
                    session_id: None,
                    cwd: String::new(),
                    phase: SessionPhase::Unknown,
                    raw_phase: "unknown",
                    rule: "unknown:decode:bad-lines".to_string(),
                    source_kind: SourceKind::Transcript,
                    verified: false,
                    unknown_reason: Some("decode:bad-lines".to_string()),
                    waiting: None,
                    counts: EventCounts::default(),
                    last_event_at: None,
                    last_seq: None,
                };
            }
            let state = CodexFoldState::fold_events(&events);
            state.summary(now_ms)
        }
        Err(reason) => CodexTruthSummary {
            session_id: None,
            cwd: String::new(),
            phase: SessionPhase::Unknown,
            raw_phase: "unknown",
            rule: format!("unknown:{reason}"),
            source_kind: SourceKind::None,
            verified: false,
            unknown_reason: Some(if reason.starts_with("decode:") {
                "decode:zstd".to_string()
            } else {
                "unread".to_string()
            }),
            waiting: None,
            counts: EventCounts::default(),
            last_event_at: None,
            last_seq: None,
        },
    }
}
