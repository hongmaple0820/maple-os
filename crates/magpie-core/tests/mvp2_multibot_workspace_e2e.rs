use std::path::PathBuf;

use magpie_contracts::domain::{
    AgentPlatformKind, BotChatMessageRecord, TurnDispatchRecord,
};
use magpie_core::server::{start_daemon, DaemonConfig};
use magpie_core::storage::Storage;
use serde_json::{json, Value};

fn tmp_dir(label: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "maple-mvp2-multibot-{label}-{}",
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
async fn mvp2_multibot_single_platform_binding_group_threads_worktrees_and_dispatches_e2e() {
    let home = tmp_dir("e2e");
    let mut cfg = DaemonConfig::from_env(Some(0), Some(home.clone()));
    cfg.agents_home = home.clone();
    let daemon = start_daemon(cfg).await.expect("start daemon");
    let base = format!("http://127.0.0.1:{}", daemon.port);
    let auth = format!("Bearer {}", daemon.token);
    let http = reqwest::Client::new();

    // 1. Create Bot bound strictly 1:1 to `claude_code` with aliases & linked pet
    let (st_bad, _) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/bots"),
        &auth,
        Some(json!({
            "id": "bad-bot",
            "name": "Invalid Ceiling Bot",
            "agent": {
                "platform": "claude_code",
                "permissionCeiling": "root_god"
            }
        })),
    )
    .await;
    assert_eq!(st_bad, 400, "Invalid permissionCeiling must be rejected");

    let (st_b1, b1) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/bots"),
        &auth,
        Some(json!({
            "id": "arch-claude",
            "name": "架构师",
            "aliases": ["@总设", "arch", "arch"],
            "role": "architect",
            "petId": "claude",
            "agent": {
                "platform": "claude_code",
                "executionHostId": "local",
                "defaultModel": "claude-sonnet-4-5",
                "permissionCeiling": "workspace_write",
                "isolation": "dedicated_worktree"
            }
        })),
    )
    .await;
    assert_eq!(st_b1, 200);
    assert_eq!(b1["bot"]["agent"]["platform"], "claude_code");
    assert_eq!(b1["bot"]["petId"], "claude");
    assert_eq!(b1["bot"]["aliases"], json!(["总设", "arch"]));

    let (st_b2, b2) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/bots"),
        &auth,
        Some(json!({
            "id": "coder-codex",
            "name": "代码手",
            "aliases": ["开发"],
            "role": "coder",
            "petId": "codex",
            "agentPlatform": "codex"
        })),
    )
    .await;
    assert_eq!(st_b2, 200);
    assert_eq!(b2["bot"]["agent"]["platform"], "codex");

    // 2. Create Multi-Bot Group Workspace with workspaceRoot, coordinatorBotId, and members
    let (st_grp, grp_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/bots/groups"),
        &auth,
        Some(json!({
            "name": "MapleOS Core Workspace",
            "topic": "MVP-2 Multi-Bot Orchestration",
            "workspaceRoot": home.to_string_lossy(),
            "coordinatorBotId": "arch-claude",
            "routingMode": "mention_only",
            "maxRounds": 4,
            "maxParallelBots": 2,
            "members": [
                { "botId": "arch-claude", "hostEnvId": "local", "roleInGroup": "coordinator" },
                { "botId": "coder-codex", "hostEnvId": "local", "roleInGroup": "worker", "worktreeBranch": "wt/coder-codex" }
            ]
        })),
    )
    .await;
    assert_eq!(st_grp, 200);
    let group_id = grp_res["group"]["id"].as_str().unwrap().to_string();
    assert_eq!(grp_res["group"]["coordinatorBotId"], "arch-claude");
    assert_eq!(grp_res["group"]["memberBotIds"].as_array().unwrap().len(), 2);

    // 3. Create Thread inside Group Workspace
    let (st_thr, thr_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/bots/groups/{group_id}/threads"),
        &auth,
        Some(json!({ "title": "Auth Refactor Thread" })),
    )
    .await;
    assert_eq!(st_thr, 200);
    let thread_id = thr_res["thread"]["id"].as_str().unwrap().to_string();

    // 4. Bind per-Bot Worktree to Thread
    let (st_wt, wt_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/bots/threads/{thread_id}/worktrees"),
        &auth,
        Some(json!({
            "botId": "coder-codex",
            "hostEnvId": "local",
            "worktreePath": home.join("wt-coder").to_string_lossy(),
            "gitBranch": "wt/coder-codex"
        })),
    )
    .await;
    assert_eq!(st_wt, 200);
    assert_eq!(wt_res["worktree"]["botId"], "coder-codex");

    // 5. Post a MentionOnly message with NO @mention -> persists message, wakes 0 responders cleanly
    let (st_chat, chat_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/bots/groups/{group_id}/chat"),
        &auth,
        Some(json!({
            "text": "Record note without waking anyone (email test@coder-codex.io and `@arch-claude`)",
            "threadId": thread_id,
            "inputSource": "text"
        })),
    )
    .await;
    assert_eq!(st_chat, 200);
    assert_eq!(chat_res["responders"].as_array().unwrap().len(), 0);
    let msg1_id = chat_res["userTurn"]["id"].as_str().unwrap().to_string();

    // Append a second message in SQLite + a TurnDispatchRecord to verify exact fork slicing & ledger
    let storage = Storage::open(&daemon.deck_home.join("deck.sqlite")).expect("open sqlite");
    storage
        .append_bot_chat_message(&BotChatMessageRecord {
            id: "bmsg_second_turn".to_string(),
            room_kind: "group".to_string(),
            room_id: group_id.clone(),
            sender_kind: "bot".to_string(),
            sender_id: "arch-claude".to_string(),
            sender_name: "架构师".to_string(),
            content: "Draft plan ready.".to_string(),
            reasoning: None,
            mentions: Vec::new(),
            round_no: 1,
            model: Some("claude-sonnet-4-5".to_string()),
            provider_id: None,
            tokens_in: Some(15),
            tokens_out: Some(25),
            dispatched_ref: None,
            thread_id: Some(thread_id.clone()),
            dispatch_id: Some("dsp_seed_1".to_string()),
            operation_id: Some("op_seed_1".to_string()),
            attachments: Vec::new(),
            input_source: Some("agent".to_string()),
            created_at: 9_999_999_999_999,
        })
        .expect("append second msg");
    storage
        .upsert_turn_dispatch(&TurnDispatchRecord {
            operation_id: "op_seed_1".to_string(),
            dispatch_id: "dsp_seed_1".to_string(),
            thread_id: thread_id.clone(),
            round_no: 1,
            bot_id: "arch-claude".to_string(),
            host_env_id: "local".to_string(),
            platform: AgentPlatformKind::ClaudeCode,
            agent_session_id: None,
            worktree_path: Some(home.to_string_lossy().to_string()),
            model_used: Some("claude-sonnet-4-5".to_string()),
            triggered_by_message_id: msg1_id.clone(),
            triggered_by_actor: "user".to_string(),
            status: "completed".to_string(),
            pending_ask_id: None,
            fence_token: None,
            handed_off_bot_ids: vec!["coder-codex".to_string()],
            tokens_in: Some(15),
            tokens_out: Some(25),
            duration_ms: Some(420),
            error_code: None,
            error_message: None,
            created_at: 1000,
            finished_at: Some(1420),
        })
        .expect("upsert dispatch");

    // 6. Fork Thread from msg1_id -> must copy exactly 1 message
    let (st_fork, fork_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/bots/threads/{thread_id}/fork"),
        &auth,
        Some(json!({
            "title": "Alternative Plan Branch",
            "fromMessageId": msg1_id
        })),
    )
    .await;
    assert_eq!(st_fork, 200);
    assert_eq!(fork_res["copiedMessages"], 1);
    let forked_thr_id = fork_res["thread"]["id"].as_str().unwrap().to_string();
    assert_eq!(fork_res["thread"]["parentThreadId"], thread_id);

    let (st_fmsgs, fmsgs_res) = http_json(
        &http,
        reqwest::Method::GET,
        format!("{base}/api/bots/groups/{group_id}/messages?threadId={forked_thr_id}"),
        &auth,
        None,
    )
    .await;
    assert_eq!(st_fmsgs, 200);
    assert_eq!(fmsgs_res["messages"].as_array().unwrap().len(), 1);

    // 7. Query group dispatches & thread worktrees
    let (st_dsp, dsp_res) = http_json(
        &http,
        reqwest::Method::GET,
        format!("{base}/api/bots/groups/{group_id}/dispatches"),
        &auth,
        None,
    )
    .await;
    assert_eq!(st_dsp, 200);
    assert_eq!(dsp_res["dispatches"].as_array().unwrap().len(), 1);
    assert_eq!(dsp_res["dispatches"][0]["platform"], "claude_code");

    let (st_wts, wts_res) = http_json(
        &http,
        reqwest::Method::GET,
        format!("{base}/api/bots/threads/{thread_id}/worktrees"),
        &auth,
        None,
    )
    .await;
    assert_eq!(st_wts, 200);
    assert_eq!(wts_res["worktrees"].as_array().unwrap().len(), 1);

    // 8. Delete forked thread cleanly
    let (st_del, del_res) = http_json(
        &http,
        reqwest::Method::DELETE,
        format!("{base}/api/bots/threads/{forked_thr_id}"),
        &auth,
        None,
    )
    .await;
    assert_eq!(st_del, 200);
    assert_eq!(del_res["deleted"], true);

    drop(storage);
    daemon.shutdown().await;
    let _ = std::fs::remove_dir_all(&home);
}
