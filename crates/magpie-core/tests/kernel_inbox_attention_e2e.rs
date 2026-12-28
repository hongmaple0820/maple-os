use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use axum::routing::post;
use axum::Router;
use magpie_core::server::{start_daemon, DaemonConfig};
use serde_json::{json, Value};
use tokio::net::TcpListener;

fn tmp_dir(label: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "maple-inbox-attn-e2e-{label}-{}",
        uuid::Uuid::new_v4().simple()
    ));
    let _ = fs::create_dir_all(&p);
    p
}

async fn http_json(
    client: &reqwest::Client,
    method: reqwest::Method,
    url: String,
    auth: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let mut req = client.request(method, url).header("Authorization", auth);
    if let Some(payload) = body {
        req = req
            .header("Content-Type", "application/json")
            .body(payload.to_string());
    }
    let resp = req.send().await.expect("http send");
    let status = resp.status().as_u16();
    let text = resp.text().await.expect("http body");
    let parsed = serde_json::from_str::<Value>(&text).unwrap_or(Value::Null);
    (status, parsed)
}

#[tokio::test]
async fn durable_inbox_and_attention_ledger_survive_daemon_restart_with_dedupe_and_fencing() {
    let root = tmp_dir("restart");
    let home = root.join("deck-home");
    fs::create_dir_all(&home).unwrap();
    let http = reqwest::Client::new();

    let first_inbox_id;
    let approval_att_id;
    let question_att_id;

    // --- Daemon Run 1: populate durable inbox & attention ledger ---
    {
        let mut cfg = DaemonConfig::from_env(Some(0), Some(home.clone()));
        cfg.agents_home = home.clone();
        let daemon = start_daemon(cfg).await.expect("start daemon 1");
        let base = format!("http://127.0.0.1:{}", daemon.port);
        let auth = format!("Bearer {}", daemon.token);

        // 1. Inbox enqueue + sourceId dedupe (including whitespace trim)
        let (st1, r1) = http_json(
            &http,
            reqwest::Method::POST,
            format!("{base}/api/kernel/sessions/sess_alpha/inbox"),
            &auth,
            Some(json!({
                "content": "Follow up after restart",
                "priority": "followup",
                "sourceId": "  evt-inbox-1  "
            })),
        )
        .await;
        assert_eq!(st1, 200, "inbox enqueue failed: {r1}");
        assert_eq!(r1["ok"], true);
        assert_eq!(r1["deduplicated"], false);
        assert_eq!(r1["delivered"], false);
        first_inbox_id = r1["message"]["id"].as_str().unwrap().to_string();

        let (st1_dup, r1_dup) = http_json(
            &http,
            reqwest::Method::POST,
            format!("{base}/api/kernel/sessions/sess_alpha/inbox"),
            &auth,
            Some(json!({
                "content": "Duplicate delivery with different body",
                "priority": "followup",
                "sourceId": "evt-inbox-1"
            })),
        )
        .await;
        assert_eq!(st1_dup, 200);
        assert_eq!(r1_dup["deduplicated"], true);
        assert_eq!(r1_dup["message"]["id"], first_inbox_id);

        // Steer endpoint also persists and deduplicates via sourceId
        let (st_str, r_str) = http_json(
            &http,
            reqwest::Method::POST,
            format!("{base}/api/kernel/sessions/sess_alpha/steer"),
            &auth,
            Some(json!({
                "text": "Urgent redirect",
                "sourceId": "evt-steer-1"
            })),
        )
        .await;
        assert_eq!(st_str, 200, "steer failed: {r_str}");
        assert_eq!(r_str["deduplicated"], false);

        let (st_str_dup, r_str_dup) = http_json(
            &http,
            reqwest::Method::POST,
            format!("{base}/api/kernel/sessions/sess_alpha/steer"),
            &auth,
            Some(json!({
                "text": "Urgent redirect retry",
                "sourceId": "evt-steer-1"
            })),
        )
        .await;
        assert_eq!(st_str_dup, 200);
        assert_eq!(r_str_dup["deduplicated"], true);
        assert_eq!(r_str_dup["message"]["id"], r_str["message"]["id"]);

        // 2. Attention ledger record + (sessionId, sourceId) dedupe + revision fence
        let (st_a1, a1) = http_json(
            &http,
            reqwest::Method::POST,
            format!("{base}/api/kernel/attention"),
            &auth,
            Some(json!({
                "sessionId": "sess_alpha",
                "sourceId": "ask_900",
                "kind": "approval",
                "title": "Approve release deploy",
                "summary": "Deploy v1.2 to staging",
                "payloadJson": { "env": "staging" }
            })),
        )
        .await;
        assert_eq!(st_a1, 200, "record attention failed: {a1}");
        assert_eq!(a1["deduplicated"], false);
        assert_eq!(a1["entry"]["revision"], 1);
        approval_att_id = a1["entry"]["id"].as_str().unwrap().to_string();

        let (st_a1_dup, a1_dup) = http_json(
            &http,
            reqwest::Method::POST,
            format!("{base}/api/kernel/attention"),
            &auth,
            Some(json!({
                "sessionId": "sess_alpha",
                "sourceId": " ask_900 ",
                "kind": "approval",
                "title": "Duplicate",
                "summary": "Duplicate"
            })),
        )
        .await;
        assert_eq!(st_a1_dup, 200);
        assert_eq!(a1_dup["deduplicated"], true);
        assert_eq!(a1_dup["entry"]["id"], approval_att_id);

        let (st_q1, q1) = http_json(
            &http,
            reqwest::Method::POST,
            format!("{base}/api/kernel/attention"),
            &auth,
            Some(json!({
                "sessionId": "sess_alpha",
                "sourceId": "q_901",
                "kind": "question",
                "title": "Select target branch",
                "summary": "dev or master?"
            })),
        )
        .await;
        assert_eq!(st_q1, 200);
        question_att_id = q1["entry"]["id"].as_str().unwrap().to_string();

        // Wrong expectedRevision -> 409 CONFLICT
        let (st_conflict, conflict_res) = http_json(
            &http,
            reqwest::Method::POST,
            format!("{base}/api/kernel/attention/{approval_att_id}/ack"),
            &auth,
            Some(json!({ "expectedRevision": 99 })),
        )
        .await;
        assert_eq!(st_conflict, 409, "expected 409 conflict: {conflict_res}");
        assert!(conflict_res["error"]
            .as_str()
            .unwrap()
            .contains("REVISION_CONFLICT"));

        // Correct expectedRevision -> 200 OK, revision becomes 2
        let (st_ack, ack_res) = http_json(
            &http,
            reqwest::Method::POST,
            format!("{base}/api/kernel/attention/{approval_att_id}/ack"),
            &auth,
            Some(json!({ "expectedRevision": 1 })),
        )
        .await;
        assert_eq!(st_ack, 200, "ack failed: {ack_res}");
        assert_eq!(ack_res["entry"]["status"], "acked");
        assert_eq!(ack_res["entry"]["revision"], 2);

        daemon.shutdown().await;
    }

    // --- Daemon Run 2: verify inbox & attention state persisted across restart ---
    {
        let mut cfg = DaemonConfig::from_env(Some(0), Some(home.clone()));
        cfg.agents_home = home.clone();
        let daemon = start_daemon(cfg).await.expect("start daemon 2");
        let base = format!("http://127.0.0.1:{}", daemon.port);
        let auth = format!("Bearer {}", daemon.token);

        // Pending inbox survived restart with steer ordered before followup
        let (st_list, list_res) = http_json(
            &http,
            reqwest::Method::GET,
            format!("{base}/api/kernel/sessions/sess_alpha/inbox"),
            &auth,
            None,
        )
        .await;
        assert_eq!(st_list, 200);
        assert_eq!(list_res["count"], 2);
        assert_eq!(list_res["messages"][0]["priority"], "steer");
        assert_eq!(list_res["messages"][1]["id"], first_inbox_id);

        // Replaying old sourceId after restart is STILL deduplicated
        let (st_replay, replay_res) = http_json(
            &http,
            reqwest::Method::POST,
            format!("{base}/api/kernel/sessions/sess_alpha/inbox"),
            &auth,
            Some(json!({
                "content": "Replayed after restart",
                "priority": "followup",
                "sourceId": "evt-inbox-1"
            })),
        )
        .await;
        assert_eq!(st_replay, 200);
        assert_eq!(replay_res["deduplicated"], true);
        assert_eq!(replay_res["message"]["id"], first_inbox_id);

        // Active attention ledger survived restart (1 pending question, 1 acked approval)
        let (st_al, al_res) = http_json(
            &http,
            reqwest::Method::GET,
            format!("{base}/api/kernel/attention?sessionId=sess_alpha"),
            &auth,
            None,
        )
        .await;
        assert_eq!(st_al, 200);
        assert_eq!(al_res["pendingCount"], 1);
        assert_eq!(al_res["count"], 2);
        assert_eq!(al_res["entries"][0]["id"], question_att_id);
        assert_eq!(al_res["entries"][1]["id"], approval_att_id);

        // Get single entry & 404 on unknown id
        let (st_get, get_res) = http_json(
            &http,
            reqwest::Method::GET,
            format!("{base}/api/kernel/attention/{approval_att_id}"),
            &auth,
            None,
        )
        .await;
        assert_eq!(st_get, 200);
        assert_eq!(get_res["entry"]["revision"], 2);

        let (st_404, _) = http_json(
            &http,
            reqwest::Method::GET,
            format!("{base}/api/kernel/attention/att_missing"),
            &auth,
            None,
        )
        .await;
        assert_eq!(st_404, 404);

        // Resolve approval & block double-resolve with 409 ALREADY_SETTLED
        let (st_res, res_body) = http_json(
            &http,
            reqwest::Method::POST,
            format!("{base}/api/kernel/attention/{approval_att_id}/resolve"),
            &auth,
            Some(json!({
                "resolution": { "action": "allow-once", "approvedBy": "operator" },
                "expectedRevision": 2
            })),
        )
        .await;
        assert_eq!(st_res, 200, "resolve failed: {res_body}");
        assert_eq!(res_body["entry"]["status"], "resolved");
        assert_eq!(res_body["entry"]["revision"], 3);

        let (st_double, double_body) = http_json(
            &http,
            reqwest::Method::POST,
            format!("{base}/api/kernel/attention/{approval_att_id}/resolve"),
            &auth,
            Some(json!({ "resolution": { "action": "deny" } })),
        )
        .await;
        assert_eq!(st_double, 409);
        assert!(double_body["error"]
            .as_str()
            .unwrap()
            .contains("ALREADY_SETTLED"));

        // Dismiss question cleanly and confirm includeSettled + afterUpdatedAt replay
        let (st_dis, dis_body) = http_json(
            &http,
            reqwest::Method::POST,
            format!("{base}/api/kernel/attention/{question_att_id}/dismiss"),
            &auth,
            Some(json!({ "expectedRevision": 1 })),
        )
        .await;
        assert_eq!(st_dis, 200);
        assert_eq!(dis_body["entry"]["status"], "dismissed");

        let (st_active_after, active_after) = http_json(
            &http,
            reqwest::Method::GET,
            format!("{base}/api/kernel/attention?sessionId=sess_alpha"),
            &auth,
            None,
        )
        .await;
        assert_eq!(st_active_after, 200);
        assert_eq!(active_after["count"], 0);
        assert_eq!(active_after["pendingCount"], 0);

        let (st_all, all_body) = http_json(
            &http,
            reqwest::Method::GET,
            format!("{base}/api/kernel/attention?sessionId=sess_alpha&includeSettled=true"),
            &auth,
            None,
        )
        .await;
        assert_eq!(st_all, 200);
        assert_eq!(all_body["count"], 2);

        let (st_replay_att, replay_att) = http_json(
            &http,
            reqwest::Method::GET,
            format!("{base}/api/kernel/attention?sessionId=sess_alpha&afterUpdatedAt=0"),
            &auth,
            None,
        )
        .await;
        assert_eq!(st_replay_att, 200);
        assert_eq!(replay_att["count"], 2);

        daemon.shutdown().await;
    }

    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn resolving_kernel_approval_via_attention_endpoint_wakes_turn_and_turn_source_id_deduplicates()
{
    let root = tmp_dir("live-approval-bridge");
    let home = root.join("deck-home");
    let ws = root.join("project-ws");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&ws).unwrap();

    let step_counter = Arc::new(AtomicUsize::new(0));
    let sc = step_counter.clone();
    let mock_app = Router::new().route(
        "/v1/chat/completions",
        post(move || {
            let step = sc.fetch_add(1, Ordering::SeqCst);
            async move {
                let sse = if step == 0 {
                    concat!(
                        "data: {\"choices\":[{\"delta\":{\"content\":\"Creating file...\",\"tool_calls\":[{\"index\":0,\"id\":\"call_att_1\",\"type\":\"function\",\"function\":{\"name\":\"write_file\",\"arguments\":\"{\\\"path\\\":\\\"via_attention.txt\\\",\\\"content\\\":\\\"ATTENTION_BRIDGE_OK\\\\n\\\"}\"}}]}}],\"usage\":{\"prompt_tokens\":30,\"completion_tokens\":20}}\n\n",
                        "data: [DONE]\n\n"
                    )
                } else {
                    concat!(
                        "data: {\"choices\":[{\"delta\":{\"content\":\"File via_attention.txt written.\"}}],\"usage\":{\"prompt_tokens\":60,\"completion_tokens\":10}}\n\n",
                        "data: [DONE]\n\n"
                    )
                };
                ([(axum::http::header::CONTENT_TYPE, "text/event-stream")], sse)
            }
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mock_addr = listener.local_addr().unwrap();
    let mock_srv = tokio::spawn(async move {
        let _ = axum::serve(listener, mock_app).await;
    });

    let mut cfg = DaemonConfig::from_env(Some(0), Some(home.clone()));
    cfg.agents_home = home.clone();
    let daemon = start_daemon(cfg).await.expect("start daemon");
    let base = format!("http://127.0.0.1:{}", daemon.port);
    let auth = format!("Bearer {}", daemon.token);
    let http = reqwest::Client::new();

    let (st_prov, prov_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/llm/providers"),
        &auth,
        Some(json!({
            "name": "Mock Attention OpenAI",
            "kind": "openai",
            "baseUrl": format!("http://{mock_addr}"),
            "defaultModel": "gpt-4.1-mock",
            "apiKey": "sk-mock",
            "enabled": true
        })),
    )
    .await;
    assert_eq!(st_prov, 200);
    let prov_id = prov_res["provider"]["id"].as_str().unwrap().to_string();

    let http_turn = http.clone();
    let base_turn = base.clone();
    let auth_turn = auth.clone();
    let ws_str = ws.to_string_lossy().to_string();
    let prov_id_for_retry = prov_id.clone();
    let ws_str_for_retry = ws_str.clone();
    let turn_handle = tokio::spawn(async move {
        http_json(
            &http_turn,
            reqwest::Method::POST,
            format!("{base_turn}/api/kernel/sessions/sess_bridge/turn"),
            &auth_turn,
            Some(json!({
                "prompt": "Create via_attention.txt",
                "workspaceDir": ws_str,
                "providerId": prov_id,
                "model": "gpt-4.1-mock",
                "autoApproveTools": false,
                "sourceId": "turn-src-001"
            })),
        )
        .await
    });

    // Wait for AttentionLedger approval entry raised by CoreApprovalBridge
    let mut attention_id: Option<String> = None;
    for _ in 0..80 {
        let (st, res) = http_json(
            &http,
            reqwest::Method::GET,
            format!("{base}/api/kernel/attention?sessionId=sess_bridge"),
            &auth,
            None,
        )
        .await;
        assert_eq!(st, 200);
        if let Some(arr) = res["entries"].as_array() {
            if let Some(item) = arr.iter().find(|e| e["kind"] == "approval") {
                attention_id = item["id"].as_str().map(ToOwned::to_owned);
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let att_id = attention_id.expect("AttentionLedger approval entry must be recorded for kern_* ask");
    assert!(!ws.join("via_attention.txt").exists());

    // Resolve directly through `/api/kernel/attention/{id}/resolve` -> must wake waiting kernel turn!
    let (st_resolve, resolve_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/kernel/attention/{att_id}/resolve"),
        &auth,
        Some(json!({
            "resolution": { "action": "allow-once" },
            "expectedRevision": 1
        })),
    )
    .await;
    assert_eq!(st_resolve, 200, "resolve attention failed: {resolve_res}");
    assert_eq!(resolve_res["entry"]["status"], "resolved");

    let (st_turn, turn_res) = turn_handle.await.expect("join turn");
    assert_eq!(st_turn, 200, "turn failed: {turn_res}");
    assert_eq!(turn_res["ok"], true);
    assert_eq!(
        fs::read_to_string(ws.join("via_attention.txt")).unwrap(),
        "ATTENTION_BRIDGE_OK\n"
    );

    // Retrying the same turn with identical sourceId deduplicates without invoking the model again
    let calls_before_retry = step_counter.load(Ordering::SeqCst);
    let (st_dup, dup_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/kernel/sessions/sess_bridge/turn"),
        &auth,
        Some(json!({
            "prompt": "Create via_attention.txt",
            "workspaceDir": ws_str_for_retry,
            "providerId": prov_id_for_retry,
            "model": "gpt-4.1-mock",
            "sourceId": "turn-src-001"
        })),
    )
    .await;
    assert_eq!(st_dup, 200);
    assert_eq!(dup_res["deduplicated"], true);
    assert_eq!(step_counter.load(Ordering::SeqCst), calls_before_retry);

    daemon.shutdown().await;
    mock_srv.abort();
    let _ = fs::remove_dir_all(&root);
}
