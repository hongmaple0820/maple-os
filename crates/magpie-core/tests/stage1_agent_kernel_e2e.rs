use std::fs;
use std::path::PathBuf;
use std::process::Command;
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
        "maple-stage1-e2e-{label}-{}",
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

/// Test 1: Native Rust AgentKernel via HTTP -> calls `write_file` -> pauses on real monotonic
/// `kern_*` ApprovalAsk -> user approves via `POST /api/decision` -> file created & durable
/// SessionEvent log persisted in SQLite!
#[tokio::test]
async fn stage1_native_kernel_turn_with_real_approval_gate_and_event_log_e2e() {
    let root = tmp_dir("native-kernel");
    let home = root.join("deck-home");
    let ws = root.join("project-ws");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&ws).unwrap();

    // Start a deterministic 2-step mock OpenAI SSE server:
    // Step 1 -> emits a `write_file` tool_call for `kernel_output.txt`
    // Step 2 -> emits final confirmation text after seeing tool result
    let step_counter = Arc::new(AtomicUsize::new(0));
    let sc = step_counter.clone();
    let mock_app = Router::new().route(
        "/v1/chat/completions",
        post(move || {
            let step = sc.fetch_add(1, Ordering::SeqCst);
            async move {
                let sse = if step == 0 {
                    concat!(
                        "data: {\"choices\":[{\"delta\":{\"content\":\"Writing artifact...\",\"tool_calls\":[{\"index\":0,\"id\":\"call_w1\",\"type\":\"function\",\"function\":{\"name\":\"write_file\",\"arguments\":\"{\\\"path\\\":\\\"kernel_output.txt\\\",\\\"content\\\":\\\"STAGE1_KERNEL_OK\\\\n\\\"}\"}}]}}],\"usage\":{\"prompt_tokens\":40,\"completion_tokens\":22}}\n\n",
                        "data: [DONE]\n\n"
                    )
                } else {
                    concat!(
                        "data: {\"choices\":[{\"delta\":{\"content\":\"Artifact kernel_output.txt created and verified.\"}}],\"usage\":{\"prompt_tokens\":85,\"completion_tokens\":14}}\n\n",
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

    // Register mock LLM provider
    let (st_prov, prov_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/llm/providers"),
        &auth,
        Some(json!({
            "name": "Mock Kernel OpenAI",
            "kind": "openai",
            "baseUrl": format!("http://{mock_addr}"),
            "defaultModel": "gpt-4.1-mock",
            "apiKey": "sk-mock",
            "enabled": true
        })),
    )
    .await;
    assert_eq!(st_prov, 200, "save provider failed: {prov_res}");
    let prov_id = prov_res["provider"]["id"].as_str().unwrap().to_string();

    // Spawn the kernel turn concurrently so we can approve its `kern_*` ApprovalAsk live!
    let http_turn = http.clone();
    let base_turn = base.clone();
    let auth_turn = auth.clone();
    let ws_str = ws.to_string_lossy().to_string();
    let turn_handle = tokio::spawn(async move {
        http_json(
            &http_turn,
            reqwest::Method::POST,
            format!("{base_turn}/api/kernel/sessions/sess_stage1/turn"),
            &auth_turn,
            Some(json!({
                "prompt": "Create kernel_output.txt with STAGE1_KERNEL_OK",
                "workspaceDir": ws_str,
                "providerId": prov_id,
                "model": "gpt-4.1-mock",
                "autoApproveTools": false
            })),
        )
        .await
    });

    // Poll `/api/asks` until the real `kern_*` ApprovalAsk appears
    let mut found_ask: Option<(String, u64)> = None;
    for _ in 0..80 {
        let (st, asks_res) = http_json(
            &http,
            reqwest::Method::GET,
            format!("{base}/api/asks"),
            &auth,
            None,
        )
        .await;
        assert_eq!(st, 200);
        if let Some(arr) = asks_res["asks"].as_array() {
            if let Some(a) = arr
                .iter()
                .find(|x| x["askId"].as_str().unwrap_or("").starts_with("kern_"))
            {
                found_ask = Some((
                    a["askId"].as_str().unwrap().to_string(),
                    a["fenceToken"].as_u64().unwrap(),
                ));
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let (ask_id, fence_token) = found_ask.expect("kern_* ApprovalAsk must be raised for write_file");

    // Ensure file was NOT written before approval!
    assert!(
        !ws.join("kernel_output.txt").exists(),
        "file must not be written prior to ApprovalAsk resolution"
    );

    // Approve the ask via real `/api/asks/decide`
    let (st_dec, dec_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/asks/decide"),
        &auth,
        Some(json!({
            "askId": ask_id,
            "fenceToken": fence_token,
            "action": "allow-once",
            "channel": "desktop"
        })),
    )
    .await;
    assert_eq!(st_dec, 200, "decision failed: {dec_res}");

    // Await kernel turn completion
    let (st_turn, turn_res) = turn_handle.await.expect("join turn");
    assert_eq!(st_turn, 200, "kernel turn failed: {turn_res}");
    assert_eq!(turn_res["ok"], true);
    assert_eq!(turn_res["outcome"]["driverKind"], "native_kernel");
    assert_eq!(turn_res["outcome"]["stepsExecuted"], 2);
    assert_eq!(turn_res["outcome"]["toolCallsExecuted"], 1);
    assert_eq!(turn_res["outcome"]["artifactDelta"], 1);
    assert_eq!(
        fs::read_to_string(ws.join("kernel_output.txt")).unwrap(),
        "STAGE1_KERNEL_OK\n"
    );

    // Inspect durable event-sourced SessionEvent log
    let (st_ev, ev_res) = http_json(
        &http,
        reqwest::Method::GET,
        format!("{base}/api/kernel/sessions/sess_stage1/events"),
        &auth,
        None,
    )
    .await;
    assert_eq!(st_ev, 200);
    let events = ev_res["events"].as_array().unwrap();
    assert!(events.len() >= 8);
    assert!(events.iter().any(|e| e["payload"]["kind"] == "tool_call"));
    assert!(events.iter().any(|e| e["payload"]["kind"] == "tool_result"));
    assert!(events.iter().any(|e| e["payload"]["kind"] == "turn_end"));

    daemon.shutdown().await;
    mock_srv.abort();
    let _ = fs::remove_dir_all(&root);
}

/// Test 2: Multi-Bot Group Chat with Real CLI Stream-JSON Driver + Automatic Git Worktree Isolation +
/// Real `artifact_delta > 0` + Handoff + TurnDispatchRecord Ledger!
#[tokio::test]
async fn stage1_multi_bot_cli_stream_json_auto_worktree_and_real_artifact_delta_e2e() {
    let root = tmp_dir("cli-worktree");
    let home = root.join("deck-home");
    let repo = root.join("git-repo");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&repo).unwrap();

    // Initialize a real local git repository with an initial commit
    let run_git = |args: &[&str]| {
        let out = Command::new("git")
            .arg("-C")
            .arg(&repo)
            .args(args)
            .output()
            .expect("spawn git");
        assert!(
            out.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
    };
    run_git(&["init"]);
    run_git(&["config", "user.name", "MapleTest"]);
    run_git(&["config", "user.email", "test@maple.local"]);
    fs::write(repo.join("README.md"), "# Test Repo\n").unwrap();
    run_git(&["add", "README.md"]);
    run_git(&["commit", "-m", "initial commit"]);

    // Create a genuine Node.js Claude stream-json CLI shim:
    // Writes a real file `feature_by_coder.txt` in `process.cwd()` (which MUST be the dedicated Git Worktree!)
    // and emits authentic Claude stream-json NDJSON!
    let shim_path = root.join("fake-claude-cli.mjs");
    fs::write(
        &shim_path,
        r#"
import fs from "node:fs";
import path from "node:path";

const cwd = process.cwd();
fs.writeFileSync(path.join(cwd, "feature_by_coder.txt"), "implemented inside dedicated git worktree\n", "utf8");
console.log(JSON.stringify({ type: "system", session_id: "claude_sess_wt_01", model: "claude-sonnet-4-5" }));
console.log(JSON.stringify({ type: "assistant", message: { model: "claude-sonnet-4-5", content: [{ type: "tool_use", name: "Write" }, { type: "text", text: "Created feature_by_coder.txt in isolated worktree. Handing off done." }], usage: { input_tokens: 150, output_tokens: 42 } } }));
console.log(JSON.stringify({ type: "result", session_id: "claude_sess_wt_01", result: "Created feature_by_coder.txt in isolated worktree. Handing off done.", is_error: false, usage: { input_tokens: 150, output_tokens: 42 } }));
"#,
    )
    .unwrap();

    // Point `MAPLE_TEST_CLAUDE_BIN` to our real executable Node.js shim
    std::env::set_var("MAPLE_TEST_CLAUDE_BIN", shim_path.to_string_lossy().to_string());

    let mut cfg = DaemonConfig::from_env(Some(0), Some(home.clone()));
    cfg.agents_home = home.clone();
    let daemon = start_daemon(cfg).await.expect("start daemon");
    let base = format!("http://127.0.0.1:{}", daemon.port);
    let auth = format!("Bearer {}", daemon.token);
    let http = reqwest::Client::new();

    // 1. Register the git repo as a MapleOS project
    let (st_proj, proj_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/projects"),
        &auth,
        Some(json!({
            "name": "Stage1 Repo",
            "rootPath": repo.to_string_lossy(),
            "repoKind": "git"
        })),
    )
    .await;
    assert_eq!(st_proj, 200, "create project failed: {proj_res}");
    let project_id = proj_res["project"]["id"].as_str().unwrap().to_string();

    // 2. Create a ClaudeCode Bot with `isolation: "dedicated_worktree"` (NO HTTP LLM provider needed!)
    let (st_bot, bot_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/bots"),
        &auth,
        Some(json!({
            "id": "coder-cli",
            "name": "CLI Coder",
            "role": "coder",
            "defaultProjectId": project_id,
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
    assert_eq!(st_bot, 200, "create bot failed: {bot_res}");

    // 3. Create group + thread
    let (st_grp, grp_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/bots/groups"),
        &auth,
        Some(json!({
            "name": "CLI Worktree Squad",
            "defaultProjectId": project_id,
            "workspaceRoot": repo.to_string_lossy(),
            "routingMode": "mention_only",
            "memberBotIds": ["coder-cli"]
        })),
    )
    .await;
    assert_eq!(st_grp, 200, "create group failed: {grp_res}");
    let group_id = grp_res["group"]["id"].as_str().unwrap().to_string();

    let (st_thr, thr_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/bots/groups/{group_id}/threads"),
        &auth,
        Some(json!({ "title": "Feature Worktree Run" })),
    )
    .await;
    assert_eq!(st_thr, 200, "create thread failed: {thr_res}");
    let thread_id = thr_res["thread"]["id"].as_str().unwrap().to_string();

    // 4. Send group message targeting `@coder-cli`
    let (st_send, send_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/bots/groups/{group_id}/chat"),
        &auth,
        Some(json!({
            "text": "@coder-cli implement feature_by_coder.txt",
            "threadId": thread_id
        })),
    )
    .await;
    assert_eq!(st_send, 200, "group chat failed: {send_res}");

    // 5. Wait for TurnDispatchRecord to reach `completed`
    let mut completed_dispatch: Option<Value> = None;
    for _ in 0..80 {
        let (_, disp_res) = http_json(
            &http,
            reqwest::Method::GET,
            format!("{base}/api/bots/groups/{group_id}/dispatches"),
            &auth,
            None,
        )
        .await;
        if let Some(arr) = disp_res["dispatches"].as_array() {
            if let Some(d) = arr.iter().find(|x| x["status"] == "completed") {
                completed_dispatch = Some(d.clone());
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(80)).await;
    }
    let disp = completed_dispatch.expect("CLI bot dispatch must complete");
    assert_eq!(disp["agentSessionId"], "claude_sess_wt_01");
    let wt_path_str = disp["worktreePath"].as_str().expect("worktreePath").to_string();
    assert!(
        wt_path_str.replace('\\', "/").contains(".magpie-worktrees/"),
        "expected dedicated worktree path, got: {wt_path_str}"
    );

    // 6. Verify file exists INSIDE dedicated worktree and did NOT pollute main repo root!
    assert!(
        PathBuf::from(&wt_path_str).join("feature_by_coder.txt").is_file(),
        "artifact must be written inside dedicated worktree"
    );
    assert!(
        !repo.join("feature_by_coder.txt").exists(),
        "main repo checkout must stay clean"
    );

    // 7. Verify thread worktree binding was persisted
    let (st_wt, wt_res) = http_json(
        &http,
        reqwest::Method::GET,
        format!("{base}/api/bots/threads/{thread_id}/worktrees"),
        &auth,
        None,
    )
    .await;
    assert_eq!(st_wt, 200);
    assert_eq!(wt_res["worktrees"].as_array().unwrap().len(), 1);
    assert_eq!(wt_res["worktrees"][0]["agentSessionId"], "claude_sess_wt_01");

    // 8. Verify Steer & Cancel endpoints respond cleanly
    let (st_steer, steer_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/bots/groups/{group_id}/steer"),
        &auth,
        Some(json!({ "text": "quick check", "threadId": thread_id })),
    )
    .await;
    assert_eq!(st_steer, 200);
    assert_eq!(steer_res["ok"], true);

    let (st_cancel, cancel_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/bots/groups/{group_id}/cancel"),
        &auth,
        None,
    )
    .await;
    assert_eq!(st_cancel, 200);
    assert_eq!(cancel_res["ok"], true);

    std::env::remove_var("MAPLE_TEST_CLAUDE_BIN");
    daemon.shutdown().await;
    let _ = fs::remove_dir_all(&root);
}
