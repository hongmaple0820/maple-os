use std::collections::HashMap;
use std::fs;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::extract::State;
use axum::response::IntoResponse;
use axum::routing::post;
use axum::{Json, Router};
use magpie_core::server::{start_daemon, DaemonConfig};
use magpie_im::sign_dingtalk;
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

fn tmp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let p = std::env::temp_dir().join(format!("magpie-mvp5-{label}-{nanos}"));
    fs::create_dir_all(&p).unwrap();
    p
}

async fn http_call_with_headers(
    port: u16,
    method: &str,
    path: &str,
    token: Option<&str>,
    extra_headers: &[(&str, &str)],
    body: Option<Value>,
) -> (u16, HashMap<String, String>, Value) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let payload = body.map(|b| b.to_string()).unwrap_or_default();
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n"
    );
    if let Some(tok) = token {
        req.push_str(&format!("Authorization: Bearer {tok}\r\n"));
    }
    for (k, v) in extra_headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    if !payload.is_empty() {
        req.push_str("Content-Type: application/json\r\n");
        req.push_str(&format!("Content-Length: {}\r\n", payload.len()));
    }
    req.push_str("\r\n");
    req.push_str(&payload);

    stream.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.unwrap();
    let text = String::from_utf8_lossy(&raw);
    let (head, body_part) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let mut lines = head.lines();
    let status: u16 = lines
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let mut resp_headers = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            resp_headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    let json_val: Value = serde_json::from_str(body_part.trim()).unwrap_or(Value::Null);
    (status, resp_headers, json_val)
}

async fn http_call(
    port: u16,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (u16, Value) {
    let (st, _, val) = http_call_with_headers(port, method, path, token, &[], body).await;
    (st, val)
}

#[derive(Clone, Default)]
struct MockWebhookSink {
    feishu_posts: Arc<Mutex<Vec<Value>>>,
    dingtalk_posts: Arc<Mutex<Vec<Value>>>,
}

async fn mock_feishu_hook(
    State(sink): State<MockWebhookSink>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    sink.feishu_posts.lock().unwrap().push(body);
    Json(json!({ "code": 0, "msg": "success" }))
}

async fn mock_dingtalk_hook(
    State(sink): State<MockWebhookSink>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    sink.dingtalk_posts.lock().unwrap().push(body);
    Json(json!({ "errcode": 0, "errmsg": "ok" }))
}

async fn spawn_mock_im_webhooks() -> (u16, MockWebhookSink, tokio::task::JoinHandle<()>) {
    let sink = MockWebhookSink::default();
    let app = Router::new()
        .route("/feishu", post(mock_feishu_hook))
        .route("/dingtalk", post(mock_dingtalk_hook))
        .with_state(sink.clone());
    let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
        .await
        .unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (port, sink, handle)
}

#[tokio::test]
async fn mvp5_gateway_six_skills_and_feishu_dingtalk_official_channels_e2e() {
    let root = tmp_dir("eco");
    let deck_home = root.join("deck-home");
    let agents_home = root.join("agents-home");
    let skills_out = root.join("installed-skills");
    fs::create_dir_all(&deck_home).unwrap();
    fs::create_dir_all(&agents_home).unwrap();

    // Seed one low-risk ask and one high-risk ask in channel dir
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let ch_dir = agents_home.join(".magpie-agents").join("channel");
    fs::create_dir_all(ch_dir.join("asks")).unwrap();
    fs::write(
        ch_dir.join("asks").join("ask_low_eco.json"),
        format!(
            r#"{{"id":"ask_low_eco","kind":"approval","sessionId":"s1","at":{now_ms},"toolName":"ReadFile","arguments":"README.md"}}"#
        ),
    )
    .unwrap();
    fs::write(
        ch_dir.join("asks").join("ask_hi_eco.json"),
        format!(
            r#"{{"id":"ask_hi_eco","kind":"approval","sessionId":"s1","at":{now_ms},"toolName":"Bash","arguments":"rm -rf /tmp/demo"}}"#
        ),
    )
    .unwrap();

    let (hook_port, sink, hook_handle) = spawn_mock_im_webhooks().await;

    let daemon = start_daemon(DaemonConfig {
        deck_home,
        agents_home,
        http_port: 0,
        environment_id: "env_mvp5_01".to_string(),
        host_name: "MVP5-PC".to_string(),
    })
    .await
    .expect("start daemon");

    // 1. Gateway 6 Built-in Skills discovery, detail, atomic install & POST /mcp `maple_list_skills`
    let (sk_st, sk_json) =
        http_call(daemon.port, "GET", "/api/gateway/skills", Some(&daemon.token), None).await;
    assert_eq!(sk_st, 200);
    assert_eq!(sk_json["count"], 6);

    let (one_st, one_json) = http_call(
        daemon.port,
        "GET",
        "/api/gateway/skills/maple-device-control",
        Some(&daemon.token),
        None,
    )
    .await;
    assert_eq!(one_st, 200);
    assert!(one_json["skill"]["markdown"]
        .as_str()
        .unwrap()
        .contains("maple_dispatch_device_task"));

    let (inst_st, inst_json) = http_call(
        daemon.port,
        "POST",
        "/api/gateway/skills/install",
        Some(&daemon.token),
        Some(json!({
            "targetDirs": [skills_out.to_string_lossy()]
        })),
    )
    .await;
    assert_eq!(inst_st, 200, "skills install failed: {inst_json}");
    assert_eq!(inst_json["count"], 6);
    assert!(skills_out.join("maple-workflow-governance").join("SKILL.md").is_file());

    let (init_st, init_hdrs, _) = http_call_with_headers(
        daemon.port,
        "POST",
        "/mcp",
        Some(&daemon.token),
        &[],
        Some(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "clientInfo": { "name": "ext-agent", "version": "1.0" } }
        })),
    )
    .await;
    assert_eq!(init_st, 200);
    let mcp_sid = init_hdrs.get("mcp-session-id").cloned().unwrap();

    let (mcp_sk_st, _, mcp_sk_json) = http_call_with_headers(
        daemon.port,
        "POST",
        "/mcp",
        Some(&daemon.token),
        &[("Mcp-Session-Id", &mcp_sid)],
        Some(json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": { "name": "maple_list_skills", "arguments": {} }
        })),
    )
    .await;
    assert_eq!(mcp_sk_st, 200);
    assert_eq!(mcp_sk_json["result"]["isError"], false);
    assert!(mcp_sk_json["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("maple-terminal-exec"));

    // 2. Configure Feishu & DingTalk secrets -> verify zero plaintext leak in status
    let feishu_sec = "feishu_super_secret_999";
    let feishu_tok = "feishu_verify_tok_888";
    let ding_sec = "SEC_dingtalk_secret_777";
    let (cfg_st, cfg_json) = http_call(
        daemon.port,
        "POST",
        "/api/im/config",
        Some(&daemon.token),
        Some(json!({
            "feishuWebhookUrl": format!("http://127.0.0.1:{hook_port}/feishu"),
            "feishuWebhookSecret": feishu_sec,
            "feishuVerificationToken": feishu_tok,
            "dingtalkWebhookUrl": format!("http://127.0.0.1:{hook_port}/dingtalk"),
            "dingtalkWebhookSecret": ding_sec
        })),
    )
    .await;
    assert_eq!(cfg_st, 200);
    assert_eq!(cfg_json["status"]["feishuConfigured"], true);
    assert_eq!(cfg_json["status"]["dingtalkConfigured"], true);
    assert_eq!(cfg_json["config"]["feishuSecretConfigured"], true);
    assert_eq!(cfg_json["config"]["dingtalkSecretConfigured"], true);
    let cfg_str = cfg_json.to_string();
    assert!(!cfg_str.contains(feishu_sec));
    assert!(!cfg_str.contains(feishu_tok));
    assert!(!cfg_str.contains(ding_sec));

    // Sync seeded asks
    let (_, asks_json) =
        http_call(daemon.port, "GET", "/api/asks", Some(&daemon.token), None).await;
    let asks = asks_json["asks"].as_array().unwrap();
    let low_fence = asks
        .iter()
        .find(|a| a["askId"] == "ask_low_eco")
        .unwrap()["fenceToken"]
        .as_u64()
        .unwrap();
    let hi_fence = asks
        .iter()
        .find(|a| a["askId"] == "ask_hi_eco")
        .unwrap()["fenceToken"]
        .as_u64()
        .unwrap();

    // 3. Feishu official webhook: url_verification + bad token 403 + DM /bind + group block + high-risk block + low-risk allow + outbound push
    let (bad_f_st, _) = http_call(
        daemon.port,
        "POST",
        "/webhook/feishu",
        None,
        Some(json!({ "type": "url_verification", "token": "wrong", "challenge": "c1" })),
    )
    .await;
    assert_eq!(bad_f_st, 403);

    let (ok_f_st, ok_f_json) = http_call(
        daemon.port,
        "POST",
        "/webhook/feishu",
        None,
        Some(json!({ "type": "url_verification", "token": feishu_tok, "challenge": "feishu_ch_ok" })),
    )
    .await;
    assert_eq!(ok_f_st, 200);
    assert_eq!(ok_f_json["challenge"], "feishu_ch_ok");

    let (_, f_code_json) = http_call(
        daemon.port,
        "POST",
        "/api/im/bind-code",
        Some(&daemon.token),
        Some(json!({ "channel": "feishu" })),
    )
    .await;
    let f_code = f_code_json["challenge"]["code"].as_str().unwrap();

    // Bind via Feishu p2p DM
    let (fb_st, fb_json) = http_call(
        daemon.port,
        "POST",
        "/webhook/feishu",
        None,
        Some(json!({
            "schema": "2.0",
            "header": { "event_type": "im.message.receive_v1", "token": feishu_tok },
            "event": {
                "sender": { "sender_id": { "open_id": "ou_feishu_user1" } },
                "message": {
                    "chat_id": "oc_dm_1",
                    "chat_type": "p2p",
                    "content": format!("{{\"text\":\"/bind {f_code}\"}}")
                }
            }
        })),
    )
    .await;
    assert_eq!(fb_st, 200);
    assert!(fb_json["reply"].as_str().unwrap().contains("绑定成功"));

    // Group chat approve must be blocked
    let (_, fg_json) = http_call(
        daemon.port,
        "POST",
        "/webhook/feishu",
        None,
        Some(json!({
            "schema": "2.0",
            "header": { "event_type": "im.message.receive_v1", "token": feishu_tok },
            "event": {
                "sender": { "sender_id": { "open_id": "ou_feishu_user1" } },
                "message": {
                    "chat_id": "oc_grp_1",
                    "chat_type": "group",
                    "content": format!("{{\"text\":\"#{low_fence} allow\"}}")
                }
            }
        })),
    )
    .await;
    assert!(fg_json["reply"].is_null());

    // High-risk approve over Feishu DM hits 403 circuit breaker
    let (_, fh_json) = http_call(
        daemon.port,
        "POST",
        "/webhook/feishu",
        None,
        Some(json!({
            "schema": "2.0",
            "header": { "event_type": "im.message.receive_v1", "token": feishu_tok },
            "event": {
                "sender": { "sender_id": { "open_id": "ou_feishu_user1" } },
                "message": {
                    "chat_id": "oc_dm_1",
                    "chat_type": "p2p",
                    "content": format!("{{\"text\":\"#{hi_fence} allow\"}}")
                }
            }
        })),
    )
    .await;
    assert!(fh_json["reply"]
        .as_str()
        .unwrap()
        .contains("HIGH_RISK_CIRCUIT_BREAKER"));

    // Low-risk approve over Feishu DM succeeds
    let (_, fl_json) = http_call(
        daemon.port,
        "POST",
        "/webhook/feishu",
        None,
        Some(json!({
            "schema": "2.0",
            "header": { "event_type": "im.message.receive_v1", "token": feishu_tok },
            "event": {
                "sender": { "sender_id": { "open_id": "ou_feishu_user1" } },
                "message": {
                    "chat_id": "oc_dm_1",
                    "chat_type": "p2p",
                    "content": format!("{{\"text\":\"#{low_fence} allow\"}}")
                }
            }
        })),
    )
    .await;
    assert!(fl_json["reply"].as_str().unwrap().contains("已处置"));

    // Outbound Feishu text & ask card push
    let (fp_st, _) = http_call(
        daemon.port,
        "POST",
        "/api/im/push-text",
        Some(&daemon.token),
        Some(json!({ "channel": "feishu", "toUser": "", "text": "Hello Feishu from MapleOS" })),
    )
    .await;
    assert_eq!(fp_st, 200);
    let (fa_st, _) = http_call(
        daemon.port,
        "POST",
        "/api/im/push-ask",
        Some(&daemon.token),
        Some(json!({ "channel": "feishu", "toUser": "", "askId": "ask_hi_eco" })),
    )
    .await;
    assert_eq!(fa_st, 200);
    assert_eq!(sink.feishu_posts.lock().unwrap().len(), 2);
    assert!(sink.feishu_posts.lock().unwrap()[0]["sign"].as_str().is_some());

    // 4. DingTalk HMAC-SHA256 verification + DM /bind + outbound push
    let (bad_d_st, _, _) = http_call_with_headers(
        daemon.port,
        "POST",
        "/webhook/dingtalk",
        None,
        &[("timestamp", "1700000000000"), ("sign", "invalid_hmac")],
        Some(json!({
            "senderStaffId": "dt_user_1",
            "conversationType": "1",
            "text": { "content": "status" }
        })),
    )
    .await;
    assert_eq!(bad_d_st, 403);

    let (_, d_code_json) = http_call(
        daemon.port,
        "POST",
        "/api/im/bind-code",
        Some(&daemon.token),
        Some(json!({ "channel": "dingtalk" })),
    )
    .await;
    let d_code = d_code_json["challenge"]["code"].as_str().unwrap();
    let ts_ms = 1_700_000_123_000_i64;
    let valid_sign = sign_dingtalk(ts_ms, ding_sec);
    let ts_str = ts_ms.to_string();

    let (ok_d_st, _, ok_d_json) = http_call_with_headers(
        daemon.port,
        "POST",
        "/webhook/dingtalk",
        None,
        &[("timestamp", &ts_str), ("sign", &valid_sign)],
        Some(json!({
            "senderStaffId": "dt_user_1",
            "senderNick": "Bob",
            "conversationType": "1",
            "text": { "content": format!("/bind {d_code}") }
        })),
    )
    .await;
    assert_eq!(ok_d_st, 200);
    assert!(ok_d_json["reply"].as_str().unwrap().contains("绑定成功"));

    let (dp_st, _) = http_call(
        daemon.port,
        "POST",
        "/api/im/push-text",
        Some(&daemon.token),
        Some(json!({ "channel": "dingtalk", "toUser": "", "text": "Hello DingTalk from MapleOS" })),
    )
    .await;
    assert_eq!(dp_st, 200);
    let (da_st, _) = http_call(
        daemon.port,
        "POST",
        "/api/im/push-ask",
        Some(&daemon.token),
        Some(json!({ "channel": "dingtalk", "toUser": "", "askId": "ask_hi_eco" })),
    )
    .await;
    assert_eq!(da_st, 200);
    assert_eq!(sink.dingtalk_posts.lock().unwrap().len(), 2);

    daemon.shutdown().await;
    hook_handle.abort();
    let _ = fs::remove_dir_all(&root);
}
