use std::path::PathBuf;

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine as _;
use magpie_contracts::domain::ChatTurnRecord;
use magpie_core::server::{start_daemon, DaemonConfig};
use magpie_core::storage::Storage;
use serde_json::{json, Value};

fn temp_home(name: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "maple-os-mvp0-{name}-{}",
        uuid::Uuid::new_v4().simple()
    ));
    let _ = std::fs::create_dir_all(&p);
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
async fn mvp0_session_full_lifecycle_create_update_attach_fork_and_delete() {
    let home = temp_home("session-lifecycle");
    let cfg = DaemonConfig::from_env(Some(0), Some(home.clone()));
    let daemon = start_daemon(cfg).await.expect("start daemon");
    let base = format!("http://127.0.0.1:{}", daemon.port);
    let auth = format!("Bearer {}", daemon.token);
    let http = reqwest::Client::new();

    // 1. Create a managed session
    let (st, create_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/sessions/create"),
        &auth,
        Some(json!({
            "runtime": "llm",
            "title": "MVP0 Alpha Session",
            "projectPath": home.to_string_lossy(),
            "model": "gpt-5.2"
        })),
    )
    .await;
    assert_eq!(st, 200);
    assert_eq!(create_res["ok"], true);
    let sid = create_res["session"]["id"]
        .as_str()
        .expect("session id")
        .to_string();

    // Seed two real chat turns in SQLite to verify fork copies exact turn slice
    let storage = Storage::open(&daemon.deck_home.join("deck.sqlite")).expect("open sqlite");
    let t1_id = "turn_seed_1".to_string();
    let t2_id = "turn_seed_2".to_string();
    storage
        .append_chat_message(&ChatTurnRecord {
            id: t1_id.clone(),
            session_id: sid.clone(),
            role: "user".to_string(),
            content: "Analyze architecture".to_string(),
            reasoning: None,
            tool_calls: vec![],
            model: Some("gpt-5.2".to_string()),
            provider_id: None,
            tokens_in: Some(12),
            tokens_out: None,
            created_at: 1000,
        })
        .expect("append t1");
    storage
        .append_chat_message(&ChatTurnRecord {
            id: t2_id.clone(),
            session_id: sid.clone(),
            role: "assistant".to_string(),
            content: "Architecture verified.".to_string(),
            reasoning: None,
            tool_calls: vec![],
            model: Some("gpt-5.2".to_string()),
            provider_id: None,
            tokens_in: None,
            tokens_out: Some(18),
            created_at: 2000,
        })
        .expect("append t2");

    // 2. PATCH session rename + worktree bind
    let (st, patch_res) = http_json(
        &http,
        reqwest::Method::PATCH,
        format!("{base}/api/sessions/{sid}"),
        &auth,
        Some(json!({
            "title": "MVP0 Renamed Session",
            "worktreePath": home.join("wt-alpha").to_string_lossy()
        })),
    )
    .await;
    assert_eq!(st, 200);
    assert_eq!(patch_res["ok"], true);

    // 3. Attachments: block `.env` secret, allow valid base64 upload
    let (blocked_st, blocked_body) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/sessions/{sid}/attachments"),
        &auth,
        Some(json!({
            "name": ".env",
            "path": ".env"
        })),
    )
    .await;
    assert_eq!(blocked_st, 403);
    assert_eq!(blocked_body["code"], "SECRET_OR_TRAVERSAL_BLOCKED");

    let (att_st, att_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/sessions/{sid}/attachments"),
        &auth,
        Some(json!({
            "name": "spec-notes.md",
            "mimeType": "text/markdown",
            "contentBase64": BASE64_STANDARD.encode(b"# MapleOS MVP-0 Spec\n")
        })),
    )
    .await;
    assert_eq!(att_st, 200);
    assert_eq!(att_res["ok"], true);
    assert_eq!(att_res["attachment"]["name"], "spec-notes.md");

    // 4. Fork session from turn 1 only
    let (fork_st, fork_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/sessions/{sid}/fork"),
        &auth,
        Some(json!({
            "title": "MVP0 Fork Branch",
            "fromTurnId": t1_id
        })),
    )
    .await;
    assert_eq!(fork_st, 200);
    assert_eq!(fork_res["ok"], true);
    assert_eq!(fork_res["parentSessionId"], sid);
    assert_eq!(fork_res["copiedTurns"], 1);
    assert_eq!(fork_res["copiedAttachments"], 1);
    let fork_id = fork_res["session"]["id"]
        .as_str()
        .expect("fork id")
        .to_string();

    // 5. Verify forked transcript carries lineage, attachment, and 1 copied turn
    let (tr_st, fork_tr) = http_json(
        &http,
        reqwest::Method::GET,
        format!("{base}/api/sessions/{fork_id}/transcript"),
        &auth,
        None,
    )
    .await;
    assert_eq!(tr_st, 200);
    assert_eq!(fork_tr["ok"], true);
    assert_eq!(fork_tr["transcript"]["title"], "MVP0 Fork Branch");
    assert_eq!(fork_tr["transcript"]["turns"].as_array().unwrap().len(), 1);
    assert_eq!(fork_tr["lineage"]["parentSessionId"], sid);
    assert_eq!(fork_tr["attachments"].as_array().unwrap().len(), 1);

    // 6. Archive source session then delete forked session
    let (arch_st, arch_res) = http_json(
        &http,
        reqwest::Method::PATCH,
        format!("{base}/api/sessions/{sid}"),
        &auth,
        Some(json!({ "archived": true })),
    )
    .await;
    assert_eq!(arch_st, 200);
    assert_eq!(arch_res["ok"], true);
    assert_eq!(arch_res["lineage"]["archived"], true);

    let (del_st, del_res) = http_json(
        &http,
        reqwest::Method::DELETE,
        format!("{base}/api/sessions/{fork_id}"),
        &auth,
        None,
    )
    .await;
    assert_eq!(del_st, 200);
    assert_eq!(del_res["ok"], true);
    assert_eq!(del_res["deleted"], true);

    let (after_st, _) = http_json(
        &http,
        reqwest::Method::GET,
        format!("{base}/api/sessions/{fork_id}/transcript"),
        &auth,
        None,
    )
    .await;
    assert_eq!(after_st, 404);

    drop(storage);
    daemon.shutdown().await;
    let _ = std::fs::remove_dir_all(&home);
}
