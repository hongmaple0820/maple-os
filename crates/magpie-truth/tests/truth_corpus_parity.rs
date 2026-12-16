use std::path::PathBuf;

use magpie_contracts::honesty::{SessionPhase, SourceKind};
use magpie_truth::codex::CodexFoldState;
use magpie_truth::dsh::{fold_dsh_zstd_bytes, DshFoldState};
use magpie_truth::extra::{fold_gemini_session, fold_qwen_transcript};
use magpie_truth::opencode::fold_opencode_db_truth;
use rusqlite::Connection;
use serde_json::{json, Value};

#[test]
fn dsh_fold_handles_approval_question_interrupted_and_seq_gap() {
    let events = vec![
        json!({"seq": 1, "type": "session", "id": "s1", "cwd": "/repo"}),
        json!({"seq": 2, "type": "turn/start", "time": 1000, "data": {"turn": 1}}),
        json!({"seq": 3, "type": "approval/asked", "time": 2000, "data": {"id": "ask_1", "toolName": "Bash", "callId": "c1"}}),
    ];
    let waiting = DshFoldState::fold_events(&events).summary(None);
    assert_eq!(waiting.phase, SessionPhase::Waiting);
    assert_eq!(waiting.waiting.as_ref().unwrap().kind, "approval");

    let mut answered = events.clone();
    answered.push(json!({"seq": 4, "type": "approval/decided", "time": 2500, "data": {"id": "ask_1"}}));
    answered.push(json!({"seq": 5, "type": "turn/end", "time": 3000, "data": {"turn": 1}}));
    let idle = DshFoldState::fold_events(&answered).summary(None);
    assert_eq!(idle.phase, SessionPhase::Idle);

    // Duplicate seq is idempotent
    let mut dup = answered.clone();
    dup.push(json!({"seq": 5, "type": "turn/start", "time": 3100, "data": {"turn": 2}}));
    assert_eq!(DshFoldState::fold_events(&dup).summary(None).phase, SessionPhase::Idle);

    // Interrupted turn closes pending approval
    let interrupted = vec![
        json!({"seq": 1, "type": "turn/start", "time": 1000, "data": {"turn": 1}}),
        json!({"seq": 2, "type": "approval/asked", "time": 2000, "data": {"id": "ask_2", "toolName": "Write", "callId": "c2"}}),
        json!({"seq": 3, "type": "turn/end", "time": 3000, "data": {"turn": 1, "reason": {"kind": "interrupted"}}}),
    ];
    assert_eq!(DshFoldState::fold_events(&interrupted).summary(None).phase, SessionPhase::Idle);

    // Seq gap forces Unknown with closed-set seq-gap code
    let gapped = vec![
        json!({"seq": 1, "type": "turn/start", "time": 1000, "data": {"turn": 1}}),
        json!({"seq": 3, "type": "turn/end", "time": 2000, "data": {"turn": 1}}),
    ];
    let gap_summary = DshFoldState::fold_events(&gapped).summary(None);
    assert_eq!(gap_summary.phase, SessionPhase::Unknown);
    assert_eq!(gap_summary.unknown_reason.as_deref(), Some("seq-gap:expected:2:got:3"));
}

#[test]
fn codex_and_opencode_truth_folding_invariants() {
    let codex_events = vec![
        json!({"ordinal": 1, "type": "session_meta", "timestamp": "2026-12-08T10:00:00Z", "payload": {"id": "cx-1", "cwd": "/proj"}}),
        json!({"ordinal": 2, "type": "event_msg", "timestamp": "2026-12-08T10:00:01Z", "payload": {"type": "task_started", "turn_id": "t1"}}),
        json!({"ordinal": 3, "type": "response_item", "timestamp": "2026-12-08T10:00:02Z", "payload": {"type": "custom_tool_call", "call_id": "call-1", "name": "request_user_input_async"}}),
    ];
    let cx_wait = CodexFoldState::fold_events(&codex_events).summary(None);
    assert_eq!(cx_wait.phase, SessionPhase::Waiting);

    let mut cx_done_events = codex_events;
    cx_done_events.push(json!({"ordinal": 4, "type": "response_item", "timestamp": "2026-12-08T10:00:03Z", "payload": {"type": "custom_tool_call_output", "call_id": "call-1"}}));
    cx_done_events.push(json!({"ordinal": 5, "type": "event_msg", "timestamp": "2026-12-08T10:00:04Z", "payload": {"type": "task_complete", "turn_id": "t1"}}));
    let cx_idle = CodexFoldState::fold_events(&cx_done_events).summary(None);
    assert_eq!(cx_idle.phase, SessionPhase::Idle);

    // OpenCode in-memory SQLite truth test
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(
        "CREATE TABLE message (id TEXT PRIMARY KEY, session_id TEXT, time_created INTEGER, time_updated INTEGER, data TEXT);
         CREATE TABLE part (id TEXT PRIMARY KEY, message_id TEXT, time_updated INTEGER, data TEXT);",
    )
    .unwrap();
    let now_ms = 1_765_200_000_000_i64;
    conn.execute(
        "INSERT INTO message VALUES ('m1', 'oc-1', ?1, ?1, ?2)",
        (now_ms - 5000, r#"{"role":"assistant"}"#),
    )
    .unwrap();
    conn.execute(
        "INSERT INTO part VALUES ('p1', 'm1', ?1, ?2)",
        (now_ms - 4000, r#"{"type":"tool","state":{"status":"running"}}"#),
    )
    .unwrap();
    let oc_run = fold_opencode_db_truth(&conn, "oc-1", now_ms, 0);
    assert_eq!(oc_run.phase, SessionPhase::Running);
    assert!(oc_run.verified);
}

#[test]
fn real_magpie_hud_corpus_scenarios_parity() {
    let corpus_dir = std::env::var_os("MAGPIE_HUD_CORPUS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../../magpie-plugin-pack/plugins/magpie-hud/corpus/scenarios")
        });
    let labels_path = corpus_dir.join("labels.jsonl");
    if !labels_path.exists() {
        return;
    }

    let labels_text = std::fs::read_to_string(&labels_path).expect("read labels.jsonl");
    let mut checked = 0usize;
    for line in labels_text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let label: Value = serde_json::from_str(trimmed).expect("parse label json");
        let session_id = label.get("sessionId").and_then(|v| v.as_str()).unwrap_or_default();

        let zstd_file = corpus_dir.join(format!("{session_id}.jsonl.zstd"));
        let bytes = std::fs::read(&zstd_file).expect("read scenario zstd");

        let expected_kind = label.get("kind").and_then(|v| v.as_str()).unwrap();
        let wait_seq = label
            .get("resultSeq")
            .or_else(|| label.get("askedSeq"))
            .and_then(|v| v.as_i64())
            .expect("askedSeq/resultSeq");
        let closed_seq = label
            .get("closedSeq")
            .and_then(|v| v.as_i64())
            .expect("closedSeq");

        let at_wait = fold_dsh_zstd_bytes(&bytes, Some(wait_seq), None)
            .unwrap_or_else(|e| panic!("{session_id} wait_seq={wait_seq} failed: {e}"));
        assert_eq!(
            at_wait.phase,
            SessionPhase::Waiting,
            "{session_id} at seq {wait_seq} should be Waiting (got {:?}, rule={})",
            at_wait.phase,
            at_wait.rule
        );
        assert_eq!(
            at_wait.waiting.as_ref().map(|w| w.kind.as_str()),
            Some(expected_kind),
            "{session_id} waiting kind mismatch"
        );

        let at_closed = fold_dsh_zstd_bytes(&bytes, Some(closed_seq), None)
            .unwrap_or_else(|e| panic!("{session_id} closed_seq={closed_seq} failed: {e}"));
        assert_ne!(
            at_closed.phase,
            SessionPhase::Waiting,
            "{session_id} at closed_seq {closed_seq} must no longer be Waiting"
        );
        checked += 1;
    }
    assert_eq!(checked, 120, "expected all 120 labels across 82 scenarios, checked {checked}");
}

#[test]
fn gemini_and_qwen_extra_truth_folding() {
    let now_ms = 1_765_200_000_000_i64;
    let gem_wait = fold_gemini_session(
        &json!({
            "messages": [
                { "type": "user", "content": "Run deploy" },
                { "type": "gemini", "timestamp": now_ms - 1000, "toolCalls": [{ "id": "t1", "name": "bash", "status": "awaiting_approval" }] }
            ]
        }),
        now_ms,
        now_ms,
    );
    assert_eq!(gem_wait.phase, SessionPhase::Waiting);
    assert_eq!(gem_wait.source_kind, SourceKind::Transcript);
    assert!(gem_wait.verified);
    assert_eq!(gem_wait.waiting.unwrap().tool_name.as_deref(), Some("bash"));

    let gem_idle = fold_gemini_session(
        &json!({
            "messages": [{ "type": "gemini", "timestamp": now_ms - 1000 }]
        }),
        now_ms,
        now_ms,
    );
    assert_eq!(gem_idle.phase, SessionPhase::Idle);

    let gem_empty = fold_gemini_session(&json!({ "messages": [] }), now_ms, now_ms);
    assert_eq!(gem_empty.phase, SessionPhase::Unknown);
    assert_eq!(gem_empty.unknown_reason.as_deref(), Some("no-evidence"));

    let tmp = std::env::temp_dir().join("magpie-qwen-truth-test.jsonl");
    std::fs::write(
        &tmp,
        format!(r#"{{"type":"assistant","timestamp":{},"message":{{"role":"assistant","parts":[{{"functionCall":{{"name":"read_file"}}}}]}}}}"#, now_ms - 500),
    )
    .unwrap();
    let qw_run = fold_qwen_transcript(&tmp, now_ms, now_ms);
    assert_eq!(qw_run.phase, SessionPhase::Running);
    assert_eq!(qw_run.rule.as_deref(), Some("qwen:tool-open"));

    std::fs::write(
        &tmp,
        format!(r#"{{"type":"assistant","timestamp":{},"message":{{"role":"assistant","parts":[{{"text":"Done"}}]}}}}"#, now_ms - 500),
    )
    .unwrap();
    let qw_idle = fold_qwen_transcript(&tmp, now_ms, now_ms);
    assert_eq!(qw_idle.phase, SessionPhase::Idle);
    let _ = std::fs::remove_file(&tmp);
}
