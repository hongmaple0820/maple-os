use std::collections::HashMap;
use std::path::Path;

use magpie_contracts::honesty::{SessionPhase, SourceKind};
use serde_json::Value;

use crate::zstd_frames::{decompress_zstd_stream, read_transcript_text};
use crate::{EventCounts, TokenCounts, TruthWaiting};

const STALE_WORKING_MS: i64 = 10 * 60_000;

const TAIL_ACTIVITY: &[&str] = &[
    "tool/call",
    "tool/result",
    "step/start",
    "step/end",
    "assistant/message",
    "assistant/attempt",
    "compaction/start",
    "compaction/summary",
];

#[derive(Debug, Clone)]
struct TurnEntry;

#[derive(Debug, Clone)]
struct ApprovalEntry {
    seq: i64,
    at: Option<i64>,
    tool_name: String,
    call_id: String,
    turn: Option<String>,
}

#[derive(Debug, Clone)]
struct AskEntry {
    seq: i64,
    at: Option<i64>,
    name: String,
    result_seen: bool,
    result_error: bool,
    answered: bool,
}

#[derive(Debug, Clone)]
struct JobEntry {
    #[allow(dead_code)]
    seq: i64,
}

#[derive(Debug, Clone)]
pub struct DshFoldState {
    pub session_id: Option<String>,
    pub created_at: Option<i64>,
    pub cwd: String,
    pub title: Option<String>,
    pub last_seq: i64,
    pub last_event_seq: Option<i64>,
    pub last_type: Option<String>,
    pub last_event_at: Option<i64>,
    pub current_turn: Option<String>,
    turns: HashMap<String, TurnEntry>,
    steps: HashMap<String, TurnEntry>,
    jobs: HashMap<String, JobEntry>,
    approvals: HashMap<String, ApprovalEntry>,
    asks: HashMap<String, AskEntry>,
    pub tokens: TokenCounts,
    pub counts: EventCounts,
    pub saw_activity: bool,
    pub unknown_reason: Option<String>,
    pub phase_since_seq: Option<i64>,
    pub raw_phase: &'static str,
    pub phase_rule: &'static str,
}

impl Default for DshFoldState {
    fn default() -> Self {
        Self::new()
    }
}

/// Summarized truth outcome for a DSH transcript.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DshTruthSummary {
    pub session_id: Option<String>,
    pub cwd: String,
    pub title: Option<String>,
    pub phase: SessionPhase,
    pub raw_phase: &'static str,
    pub rule: String,
    pub source_kind: SourceKind,
    pub verified: bool,
    pub unknown_reason: Option<String>,
    pub waiting: Option<TruthWaiting>,
    pub tokens: TokenCounts,
    pub counts: EventCounts,
    pub last_event_at: Option<i64>,
    pub last_seq: Option<i64>,
}

fn is_ask_tool(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    for pat in ["ask_user", "exit_plan_mode"] {
        let mut idx = 0;
        while let Some(pos) = lower[idx..].find(pat) {
            let abs = idx + pos;
            let boundary_ok = abs == 0
                || !lower.as_bytes()[abs - 1].is_ascii_lowercase();
            if boundary_ok {
                return true;
            }
            idx = abs + pat.len();
        }
    }
    false
}

fn result_text(data: &Value) -> String {
    let c = data
        .pointer("/message/content")
        .or_else(|| data.get("content"));
    match c {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(|p| {
                p.as_str()
                    .map(ToString::to_string)
                    .or_else(|| p.get("text").and_then(|t| t.as_str()).map(ToString::to_string))
            })
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn contains_answers_json_key(text: &str) -> bool {
    // Matches /"answers"\s*:/
    let mut rest = text;
    while let Some(pos) = rest.find("\"answers\"") {
        let after = rest[pos + "\"answers\"".len()..].trim_start();
        if after.starts_with(':') {
            return true;
        }
        rest = &rest[pos + "\"answers\"".len()..];
    }
    false
}

fn value_as_turn_key(v: &Value) -> Option<String> {
    if let Some(s) = v.as_str() {
        Some(s.to_string())
    } else if let Some(n) = v.as_i64() {
        Some(n.to_string())
    } else {
        v.as_u64().map(|n| n.to_string())
    }
}

impl DshFoldState {
    pub fn new() -> Self {
        Self {
            session_id: None,
            created_at: None,
            cwd: String::new(),
            title: None,
            last_seq: -1,
            last_event_seq: None,
            last_type: None,
            last_event_at: None,
            current_turn: None,
            turns: HashMap::new(),
            steps: HashMap::new(),
            jobs: HashMap::new(),
            approvals: HashMap::new(),
            asks: HashMap::new(),
            tokens: TokenCounts::default(),
            counts: EventCounts::default(),
            saw_activity: false,
            unknown_reason: Some("no-evidence".to_string()),
            phase_since_seq: None,
            raw_phase: "unknown",
            phase_rule: "no-evidence",
        }
    }

    pub fn reduce(&mut self, ev: &Value) {
        let Some(ev_type) = ev.get("type").and_then(|v| v.as_str()) else {
            return;
        };
        let seq = ev.get("seq").and_then(|v| v.as_i64());
        if let Some(s) = seq {
            if s <= self.last_seq {
                return; // Idempotent replay
            }
            self.last_seq = s;
            self.last_event_seq = Some(s);
        }
        if let Some(t) = ev.get("time").and_then(|v| v.as_i64()) {
            self.last_event_at = Some(t);
        }
        self.last_type = Some(ev_type.to_string());
        if TAIL_ACTIVITY.contains(&ev_type) || ev_type == "turn/start" || ev_type == "turn/end" {
            self.saw_activity = true;
        }

        if let Some(op) = ev.get("surfaceOp") {
            let is_append = op.as_str() == Some("append");
            let is_replace = op.get("op").and_then(|v| v.as_str()) == Some("replace");
            if !is_append && !is_replace {
                self.unknown_reason = Some("decode:surface-op".to_string());
                self.update_derived(seq);
                return;
            }
        }

        let d = ev.get("data").unwrap_or(&Value::Null);
        match ev_type {
            "session" => {
                if let Some(id) = ev
                    .get("id")
                    .or_else(|| d.get("id"))
                    .and_then(|v| v.as_str())
                {
                    if !id.is_empty() {
                        self.session_id = Some(id.to_string());
                    }
                }
                if let Some(cwd) = ev
                    .get("cwd")
                    .or_else(|| d.get("cwd"))
                    .and_then(|v| v.as_str())
                {
                    self.cwd = cwd.to_string();
                }
                if let Some(created) = ev
                    .get("createdAt")
                    .or_else(|| d.get("createdAt"))
                    .and_then(|v| v.as_i64())
                {
                    self.created_at = Some(created);
                }
            }
            "session/title" => {
                if let Some(title) = d.get("title").and_then(|v| v.as_str()) {
                    if !title.is_empty() {
                        self.title = Some(title.to_string());
                    }
                }
            }
            "turn/start" => {
                let turn_key = d
                    .get("turn")
                    .and_then(value_as_turn_key)
                    .unwrap_or_else(|| seq.unwrap_or(0).to_string());
                self.turns.insert(
                    turn_key.clone(),
                    TurnEntry,
                );
                self.current_turn = Some(turn_key);
                self.counts.turns += 1;
            }
            "turn/end" => {
                let turn_key = d
                    .get("turn")
                    .and_then(value_as_turn_key)
                    .unwrap_or_default();
                self.turns.remove(&turn_key);
                if d.pointer("/reason/kind").and_then(|v| v.as_str()) == Some("interrupted")
                    && !self.approvals.is_empty()
                {
                    self.approvals
                        .retain(|_, a| a.turn.as_deref() != Some(turn_key.as_str()));
                }
                self.current_turn = None;
            }
            "step/start" => {
                let turn = d.get("turn").and_then(value_as_turn_key).unwrap_or_default();
                let step = d.get("step").and_then(value_as_turn_key).unwrap_or_default();
                self.steps.insert(
                    format!("{turn}:{step}"),
                    TurnEntry,
                );
            }
            "step/end" => {
                let turn = d.get("turn").and_then(value_as_turn_key).unwrap_or_default();
                let step = d.get("step").and_then(value_as_turn_key).unwrap_or_default();
                self.steps.remove(&format!("{turn}:{step}"));
            }
            "tool/call" => {
                let call_id = d
                    .get("callId")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default();
                let name = d
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default();
                if !call_id.is_empty() && is_ask_tool(name) {
                    self.asks.insert(
                        call_id.to_string(),
                        AskEntry {
                            seq: seq.unwrap_or(0),
                            at: self.last_event_at,
                            name: name.to_string(),
                            result_seen: false,
                            result_error: false,
                            answered: false,
                        },
                    );
                    self.counts.questions += 1;
                }
                self.counts.tool_calls += 1;
            }
            "tool/result" => {
                let call_id = d
                    .pointer("/message/source/callId")
                    .or_else(|| d.get("toolCallId"))
                    .and_then(|v| v.as_str())
                    .unwrap_or_default();
                if !call_id.is_empty() {
                    if let Some(ask) = self.asks.get_mut(call_id) {
                        let text = result_text(d);
                        ask.result_seen = true;
                        ask.result_error =
                            d.pointer("/message/isError").and_then(|v| v.as_bool()) == Some(true);
                        ask.answered = contains_answers_json_key(&text);
                    }
                    self.approvals.retain(|_, a| a.call_id != call_id);
                }
            }
            "approval/asked" => {
                let id = d.get("id").and_then(|v| v.as_str()).unwrap_or_default();
                if !id.is_empty() {
                    self.approvals.insert(
                        id.to_string(),
                        ApprovalEntry {
                            seq: seq.unwrap_or(0),
                            at: self.last_event_at,
                            tool_name: d
                                .get("toolName")
                                .and_then(|v| v.as_str())
                                .unwrap_or_default()
                                .to_string(),
                            call_id: d
                                .get("callId")
                                .and_then(|v| v.as_str())
                                .unwrap_or_default()
                                .to_string(),
                            turn: self.current_turn.clone(),
                        },
                    );
                    self.counts.approvals += 1;
                }
            }
            "approval/decided" => {
                let id = d.get("id").and_then(|v| v.as_str()).unwrap_or_default();
                self.approvals.remove(id);
            }
            "user/message" => {
                if d.pointer("/source/kind").and_then(|v| v.as_str()) == Some("user") {
                    self.asks.retain(|_, a| !a.result_seen);
                }
            }
            "agent/inbox/spliced" => {
                let has_user = d
                    .get("inserted")
                    .and_then(|v| v.as_array())
                    .is_some_and(|arr| {
                        arr.iter()
                            .any(|it| it.pointer("/source/kind").and_then(|k| k.as_str()) == Some("user"))
                    });
                if has_user {
                    self.asks.retain(|_, a| !a.result_seen);
                }
            }
            "job/registered" => {
                let job_id = d.get("jobId").and_then(|v| v.as_str()).unwrap_or_default();
                if !job_id.is_empty() {
                    self.jobs.insert(
                        job_id.to_string(),
                        JobEntry {
                            seq: seq.unwrap_or(0),
                        },
                    );
                }
            }
            "job/settled" => {
                let job_id = d.get("jobId").and_then(|v| v.as_str()).unwrap_or_default();
                self.jobs.remove(job_id);
            }
            "assistant/message" => {
                let usage = d.pointer("/data/usage").or_else(|| d.get("usage"));
                if let Some(u) = usage {
                    self.tokens.input += u.get("inputTokens").and_then(|v| v.as_u64()).unwrap_or(0);
                    self.tokens.output +=
                        u.get("outputTokens").and_then(|v| v.as_u64()).unwrap_or(0);
                    self.tokens.cache_read += u
                        .get("cacheReadTokens")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0);
                }
            }
            _ => {}
        }

        if self.unknown_reason.as_deref() == Some("no-evidence") {
            self.unknown_reason = None;
        }
        self.update_derived(seq);
    }

    fn derive_raw(&self) -> (&'static str, &'static str, Option<TruthWaiting>) {
        if let Some(reason) = &self.unknown_reason {
            let _ = reason;
            return ("unknown", "unknown", None);
        }
        if !self.approvals.is_empty() {
            let mut entries: Vec<_> = self.approvals.iter().collect();
            entries.sort_by_key(|(_, a)| a.seq);
            let (id, a) = entries[0];
            return (
                "waiting",
                "approval-asked",
                Some(TruthWaiting {
                    kind: "approval".to_string(),
                    ask_id: id.clone(),
                    tool_name: if a.tool_name.is_empty() {
                        None
                    } else {
                        Some(a.tool_name.clone())
                    },
                    since: a.at,
                    seq: Some(a.seq),
                }),
            );
        }
        let mut active_asks: Vec<_> = self
            .asks
            .iter()
            .filter(|(_, a)| a.result_seen && !a.result_error && !a.answered)
            .collect();
        if !active_asks.is_empty() {
            active_asks.sort_by_key(|(_, a)| a.seq);
            let (id, a) = active_asks[0];
            return (
                "waiting",
                "question-card",
                Some(TruthWaiting {
                    kind: "question".to_string(),
                    ask_id: id.clone(),
                    tool_name: if a.name.is_empty() {
                        None
                    } else {
                        Some(a.name.clone())
                    },
                    since: a.at,
                    seq: Some(a.seq),
                }),
            );
        }
        if !self.turns.is_empty() {
            return ("working", "turn-open", None);
        }
        if !self.steps.is_empty() {
            return ("working", "step-open", None);
        }
        if !self.jobs.is_empty() {
            return ("working", "job-open", None);
        }
        if matches!(
            self.last_type.as_deref(),
            Some("user/message") | Some("agent/inbox/spliced")
        ) {
            return ("working", "user-input-pending-turn", None);
        }
        if self.last_type.as_deref() == Some("session/end-seed") {
            return ("paused", "session-ended", None);
        }
        if self.last_type.as_deref() == Some("turn/end") {
            return ("paused", "turn-closed-tail", None);
        }
        if self
            .last_type
            .as_deref()
            .is_some_and(|t| TAIL_ACTIVITY.contains(&t))
        {
            return ("working", "activity-tail", None);
        }
        if self.saw_activity {
            return ("paused", "tail-closed", None);
        }
        if self.counts.turns > 0 {
            return ("paused", "turn-closed", None);
        }
        if self.session_id.is_some() {
            return ("starting", "session-only", None);
        }
        if self.last_type.is_some() {
            return ("starting", "metadata-only", None);
        }
        ("unknown", "no-evidence", None)
    }

    fn update_derived(&mut self, seq: Option<i64>) {
        let (raw_phase, rule, _) = self.derive_raw();
        if self.raw_phase != raw_phase {
            self.raw_phase = raw_phase;
            self.phase_since_seq = seq;
            self.phase_rule = rule;
        }
    }

    /// Folds an ordered slice of events enforcing strict `+1` sequence continuity.
    pub fn fold_events(events: &[Value]) -> Self {
        let mut state = Self::new();
        let mut expected: Option<i64> = None;
        for ev in events {
            let seq = ev.get("seq").and_then(|v| v.as_i64());
            if let Some(s) = seq {
                if s <= state.last_seq {
                    continue;
                }
                if expected.is_none() {
                    expected = Some(s);
                }
                if let Some(exp) = expected {
                    if s != exp {
                        state.unknown_reason = Some(format!("seq-gap:expected:{exp}:got:{s}"));
                        state.update_derived(Some(state.last_seq));
                        return state;
                    }
                }
                expected = Some(s + 1);
            }
            state.reduce(ev);
        }
        state
    }

    /// Produces the final `DshTruthSummary`, optionally decaying stale working turns against `now_ms`.
    pub fn summary(&self, now_ms: Option<i64>) -> DshTruthSummary {
        let (raw_phase, rule_str, waiting) = self.derive_raw();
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

        let verified = phase != SessionPhase::Unknown;
        DshTruthSummary {
            session_id: self.session_id.clone(),
            cwd: self.cwd.clone(),
            title: self.title.clone(),
            phase,
            raw_phase,
            rule,
            source_kind: if self.last_type.is_some() || self.unknown_reason.as_deref() != Some("no-evidence") {
                SourceKind::Events
            } else {
                SourceKind::None
            },
            verified,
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
            tokens: self.tokens.clone(),
            counts: self.counts.clone(),
            last_event_at: self.last_event_at,
            last_seq: self.last_event_seq,
        }
    }
}

/// Parses JSONL text into DSH event values. Returns `(events, bad_lines)`.
pub fn parse_jsonl_events(text: &str) -> (Vec<Value>, usize) {
    let mut events = Vec::new();
    let mut bad = 0;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        match serde_json::from_str::<Value>(trimmed) {
            Ok(val) => events.push(val),
            Err(_) => bad += 1,
        }
    }
    (events, bad)
}

/// Decodes and folds a DSH `.jsonl` or `.jsonl.zstd` transcript file.
pub fn read_dsh_truth(path: &Path, now_ms: Option<i64>) -> DshTruthSummary {
    match read_transcript_text(path, 8 * 1024 * 1024) {
        Ok(text) => {
            let (events, bad) = parse_jsonl_events(&text);
            if events.is_empty() && bad > 0 {
                return DshTruthSummary {
                    session_id: None,
                    cwd: String::new(),
                    title: None,
                    phase: SessionPhase::Unknown,
                    raw_phase: "unknown",
                    rule: "unknown:decode:bad-lines".to_string(),
                    source_kind: SourceKind::Events,
                    verified: false,
                    unknown_reason: Some("decode:bad-lines".to_string()),
                    waiting: None,
                    tokens: TokenCounts::default(),
                    counts: EventCounts::default(),
                    last_event_at: None,
                    last_seq: None,
                };
            }
            let state = DshFoldState::fold_events(&events);
            state.summary(now_ms)
        }
        Err(reason) => DshTruthSummary {
            session_id: None,
            cwd: String::new(),
            title: None,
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
            tokens: TokenCounts::default(),
            counts: EventCounts::default(),
            last_event_at: None,
            last_seq: None,
        },
    }
}

/// Decodes raw DSH bytes (plain or multi-frame `.zstd`) and folds events up to `max_seq` if provided.
pub fn fold_dsh_zstd_bytes(bytes: &[u8], max_seq: Option<i64>, now_ms: Option<i64>) -> Result<DshTruthSummary, String> {
    let (decoded, err) = decompress_zstd_stream(bytes);
    if decoded.is_empty() {
        return Err(err.unwrap_or_else(|| "decode:empty".to_string()));
    }
    let text = String::from_utf8_lossy(&decoded);
    let (mut events, _) = parse_jsonl_events(&text);
    if let Some(limit) = max_seq {
        events.retain(|ev| ev.get("seq").and_then(|v| v.as_i64()).is_none_or(|s| s <= limit));
    }
    let state = DshFoldState::fold_events(&events);
    Ok(state.summary(now_ms))
}
