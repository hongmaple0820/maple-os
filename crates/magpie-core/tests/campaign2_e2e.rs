use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::extract::{Path as AxumPath, State};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::{SinkExt, StreamExt};
use magpie_core::server::{start_daemon, DaemonConfig};
use magpie_im::{compute_wecom_signature, encrypt_wecom_message};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::tungstenite::Message as WsMessage;

fn tmp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let p = std::env::temp_dir().join(format!("magpie-c2-e2e-{label}-{nanos}"));
    fs::create_dir_all(&p).unwrap();
    p
}

async fn http_call(
    port: u16,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (u16, Value, String) {
    let payload = body.map(|b| b.to_string()).unwrap_or_default();
    http_call_raw(port, method, path, token, "application/json", payload).await
}

async fn http_call_raw(
    port: u16,
    method: &str,
    path: &str,
    token: Option<&str>,
    content_type: &str,
    payload: String,
) -> (u16, Value, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n"
    );
    if let Some(tok) = token {
        req.push_str(&format!("Authorization: Bearer {tok}\r\n"));
    }
    if !payload.is_empty() {
        req.push_str(&format!("Content-Type: {content_type}\r\n"));
        req.push_str(&format!("Content-Length: {}\r\n", payload.len()));
    }
    req.push_str("\r\n");
    req.push_str(&payload);

    stream.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.unwrap();
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, body_part) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let status: u16 = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let trimmed = body_part.trim().to_string();
    let json_val: Value = serde_json::from_str(&trimmed).unwrap_or(Value::Null);
    (status, json_val, trimmed)
}

#[derive(Clone)]
struct MockLlmState {
    captured_requests: Arc<Mutex<Vec<Value>>>,
}

async fn mock_openai_chat(State(st): State<MockLlmState>, Json(body): Json<Value>) -> Response {
    st.captured_requests.lock().unwrap().push(body.clone());

    let msgs = body
        .get("messages")
        .and_then(|m| m.as_array())
        .cloned()
        .unwrap_or_default();
    let sys_prompt = msgs
        .first()
        .and_then(|m| m.get("content"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let user_prompt = msgs
        .last()
        .and_then(|m| m.get("content"))
        .and_then(|v| v.as_str())
        .unwrap_or("");

    let (reasoning, chunk1, chunk2) = if sys_prompt.contains("id: `arch-bot`") {
        (
            "Architecting plan step",
            "Design proposal ready. ",
            "@sec-bot please review auth boundary.",
        )
    } else if sys_prompt.contains("id: `sec-bot`") {
        (
            "Checking security policy",
            "Security audit notes checked. ",
            "@arch-bot double check edge case.",
        )
    } else if user_prompt.contains("ping from wecom") {
        ("", "IM pong from ", "ops-bot!")
    } else {
        (
            "Thinking about bot reply",
            "Verified plan!\n",
            "[MEMORY: Keep zero-interference intact]",
        )
    };

    let ev1 = json!({"id":"cmpl-b1","choices":[{"delta":{"reasoning_content": reasoning}}]});
    let ev2 = json!({"id":"cmpl-b1","choices":[{"delta":{"content": chunk1}}]});
    let ev3 = json!({"id":"cmpl-b1","choices":[{"delta":{"content": chunk2}}],"usage":{"prompt_tokens":18,"completion_tokens":9}});
    let sse_payload = format!(
        "data: {ev1}\n\ndata: {ev2}\n\ndata: {ev3}\n\ndata: [DONE]\n\n"
    );

    let mut res = (StatusCode::OK, sse_payload).into_response();
    res.headers_mut().insert(
        axum::http::header::CONTENT_TYPE,
        HeaderValue::from_static("text/event-stream"),
    );
    res
}

async fn start_mock_llm_server() -> (String, Arc<Mutex<Vec<Value>>>, tokio::task::JoinHandle<()>) {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let state = MockLlmState {
        captured_requests: Arc::clone(&captured),
    };
    let app = Router::new()
        .route("/v1/chat/completions", post(mock_openai_chat))
        .with_state(state);
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://127.0.0.1:{}", addr.port()), captured, handle)
}

type SseEventCollector = (Arc<Mutex<Vec<(String, Value)>>>, tokio::task::JoinHandle<()>);

fn spawn_sse_collector(port: u16, token: String) -> SseEventCollector {
    let events = Arc::new(Mutex::new(Vec::new()));
    let events_ref = Arc::clone(&events);
    let handle = tokio::spawn(async move {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let req = format!(
            "GET /api/events HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\nAccept: text/event-stream\r\n\r\n"
        );
        stream.write_all(req.as_bytes()).await.unwrap();
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        while reader.read_line(&mut line).await.unwrap_or(0) > 0 {
            if line == "\r\n" || line == "\n" {
                line.clear();
                break;
            }
            line.clear();
        }
        let mut cur_event = "message".to_string();
        let mut data_lines: Vec<String> = Vec::new();
        loop {
            line.clear();
            let n = match reader.read_line(&mut line).await {
                Ok(n) => n,
                Err(_) => break,
            };
            if n == 0 {
                break;
            }
            let trimmed = line.trim_end_matches(['\r', '\n']);
            if trimmed.is_empty() {
                if !data_lines.is_empty() {
                    let joined = data_lines.join("\n");
                    let val: Value = serde_json::from_str(&joined).unwrap_or(json!(joined));
                    events_ref.lock().unwrap().push((cur_event.clone(), val));
                }
                cur_event = "message".to_string();
                data_lines.clear();
            } else if let Some(ev) = trimmed.strip_prefix("event:") {
                cur_event = ev.trim().to_string();
            } else if let Some(dat) = trimmed.strip_prefix("data:") {
                data_lines.push(dat.trim_start().to_string());
            }
        }
    });
    (events, handle)
}

#[tokio::test]
async fn campaign2_bot_dm_streaming_auto_memory_git_commit_and_dispatch() {
    let root = tmp_dir("bot-dm");
    let deck_home = root.join("deck-home");
    let agents_home = root.join("agents-home");
    fs::create_dir_all(&deck_home).unwrap();
    fs::create_dir_all(&agents_home).unwrap();

    let (mock_base, _captured, mock_handle) = start_mock_llm_server().await;
    let daemon = start_daemon(DaemonConfig {
        deck_home,
        agents_home,
        http_port: 0,
        environment_id: "env_c2_dm".to_string(),
        host_name: "C2-DM-HOST".to_string(),
    })
    .await
    .expect("start_daemon");

    let port = daemon.port;
    let tok = daemon.token.clone();
    let (sse_events, sse_handle) = spawn_sse_collector(port, tok.clone());
    tokio::time::sleep(Duration::from_millis(80)).await;

    let (p_st, p_json, _) = http_call(
        port,
        "POST",
        "/api/llm/providers",
        Some(&tok),
        Some(json!({
            "name": "Bot Mock OpenAI",
            "kind": "openai",
            "baseUrl": mock_base,
            "apiKey": "sk-bot-dm-test",
            "defaultModel": "mock-bot-4o",
            "models": ["mock-bot-4o"]
        })),
    )
    .await;
    assert_eq!(p_st, 200);
    let provider_id = p_json["provider"]["id"].as_str().unwrap().to_string();

    let (b_st, b_json, _) = http_call(
        port,
        "POST",
        "/api/bots",
        Some(&tok),
        Some(json!({
            "id": "ops-bot",
            "name": "运维值守官",
            "role": "ops",
            "providerId": provider_id,
            "model": "mock-bot-4o",
            "autoMemory": true,
            "channels": ["wecom", "qq-onebot"],
            "soulMd": "# Ops Bot\nMaintain security boundaries."
        })),
    )
    .await;
    assert_eq!(b_st, 200);
    assert_eq!(b_json["bot"]["autoMemory"], true);

    let (dm_st, dm_json, _) = http_call(
        port,
        "POST",
        "/api/bots/ops-bot/chat",
        Some(&tok),
        Some(json!({ "text": "Audit security boundary" })),
    )
    .await;
    assert_eq!(dm_st, 200, "bot dm failed: {dm_json}");
    let reply_id = dm_json["replyMessageId"].as_str().unwrap().to_string();

    let mut bot_reply: Option<Value> = None;
    for _ in 0..40 {
        let (_, m_json, _) =
            http_call(port, "GET", "/api/bots/ops-bot/messages", Some(&tok), None).await;
        if let Some(found) = m_json["messages"]
            .as_array()
            .and_then(|arr| arr.iter().find(|m| m["id"] == reply_id).cloned())
        {
            bot_reply = Some(found);
            break;
        }
        tokio::time::sleep(Duration::from_millis(80)).await;
    }
    let reply_val = bot_reply.expect("bot DM reply did not persist");
    assert!(reply_val["content"]
        .as_str()
        .unwrap()
        .contains("Verified plan!"));
    assert_eq!(reply_val["reasoning"], "Thinking about bot reply");

    // Verify auto-memory committed to MEMORY.md + history revision
    let (h_st, h_json, _) =
        http_call(port, "GET", "/api/bots/ops-bot/history", Some(&tok), None).await;
    assert_eq!(h_st, 200);
    assert!(
        h_json["entries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["file"] == "MEMORY.md"
                && e["contentSnippet"]
                    .as_str()
                    .unwrap()
                    .contains("Keep zero-interference intact")),
        "expected auto_memory revision in {:?}",
        h_json
    );

    // Verify SSE bot-stream & bots events emitted
    {
        let evs = sse_events.lock().unwrap();
        assert!(
            evs.iter().any(|(n, v)| n == "bot-stream"
                && v["roomId"] == "ops-bot"
                && matches!(v["event"].as_str(), Some("delta" | "done"))),
            "expected bot-stream SSE events, got {:?}",
            *evs
        );
    }

    // Dispatch conclusion -> real Managed Session + verify dispatchedRef updated
    let (d_st, d_json, _) = http_call(
        port,
        "POST",
        "/api/bots/dispatch",
        Some(&tok),
        Some(json!({
            "targetKind": "session",
            "title": "Follow up ops audit",
            "prompt": "Verify zero interference checklist",
            "providerId": provider_id,
            "model": "mock-bot-4o",
            "autoStart": false,
            "messageId": reply_id
        })),
    )
    .await;
    assert_eq!(d_st, 200, "dispatch failed: {d_json}");
    let sess_ref = d_json["refId"].as_str().unwrap().to_string();
    assert!(sess_ref.starts_with("sess_"));

    let (_, m2_json, _) =
        http_call(port, "GET", "/api/bots/ops-bot/messages", Some(&tok), None).await;
    let updated_msg = m2_json["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == reply_id)
        .unwrap();
    assert_eq!(
        updated_msg["dispatchedRef"],
        format!("session:{sess_ref}")
    );

    sse_handle.abort();
    mock_handle.abort();
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn campaign2_multi_bot_group_mentions_multi_round_and_circuit_breaker() {
    let root = tmp_dir("bot-group");
    let deck_home = root.join("deck-home");
    let agents_home = root.join("agents-home");
    fs::create_dir_all(&deck_home).unwrap();
    fs::create_dir_all(&agents_home).unwrap();

    let (mock_base, _captured, mock_handle) = start_mock_llm_server().await;
    let daemon = start_daemon(DaemonConfig {
        deck_home,
        agents_home,
        http_port: 0,
        environment_id: "env_c2_grp".to_string(),
        host_name: "C2-GRP-HOST".to_string(),
    })
    .await
    .expect("start_daemon");

    let port = daemon.port;
    let tok = daemon.token.clone();

    let (_, p_json, _) = http_call(
        port,
        "POST",
        "/api/llm/providers",
        Some(&tok),
        Some(json!({
            "name": "Group Mock LLM",
            "kind": "openai",
            "baseUrl": mock_base,
            "apiKey": "sk-group-test",
            "defaultModel": "mock-council"
        })),
    )
    .await;
    let provider_id = p_json["provider"]["id"].as_str().unwrap().to_string();

    http_call(
        port,
        "POST",
        "/api/bots",
        Some(&tok),
        Some(json!({
            "id": "arch-bot",
            "name": "架构师",
            "role": "architect",
            "providerId": provider_id,
            "soulMd": "System design & API boundaries"
        })),
    )
    .await;
    http_call(
        port,
        "POST",
        "/api/bots",
        Some(&tok),
        Some(json!({
            "id": "sec-bot",
            "name": "安全审计",
            "role": "security",
            "providerId": provider_id,
            "soulMd": "Auth & risk gate review"
        })),
    )
    .await;

    let (g_st, g_json, _) = http_call(
        port,
        "POST",
        "/api/bots/groups",
        Some(&tok),
        Some(json!({
            "name": "Architecture Council",
            "topic": "Auth redesign",
            "memberBotIds": ["arch-bot", "sec-bot"],
            "maxRounds": 3,
            "routingMode": "mention-or-auto"
        })),
    )
    .await;
    assert_eq!(g_st, 200);
    let group_id = g_json["group"]["id"].as_str().unwrap().to_string();

    let (c_st, c_json, _) = http_call(
        port,
        "POST",
        &format!("/api/bots/groups/{group_id}/chat"),
        Some(&tok),
        Some(json!({ "text": "@arch-bot start design review" })),
    )
    .await;
    assert_eq!(c_st, 200, "group chat failed: {c_json}");
    assert_eq!(c_json["responders"], json!(["arch-bot"]));

    // Poll until Round 3 completes + circuit-breaker system message lands
    let mut msgs: Vec<Value> = Vec::new();
    for _ in 0..50 {
        let (_, list_json, _) = http_call(
            port,
            "GET",
            &format!("/api/bots/groups/{group_id}/messages"),
            Some(&tok),
            None,
        )
        .await;
        if let Some(arr) = list_json["messages"].as_array() {
            if arr.iter().any(|m| m["senderId"] == "circuit-breaker") {
                msgs = arr.clone();
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(80)).await;
    }

    assert!(!msgs.is_empty(), "group discussion did not converge cleanly");
    let bot_turns: Vec<&Value> = msgs.iter().filter(|m| m["senderKind"] == "bot").collect();
    assert_eq!(bot_turns.len(), 3, "expected R1 arch -> R2 sec -> R3 arch");
    assert_eq!(bot_turns[0]["senderId"], "arch-bot");
    assert_eq!(bot_turns[0]["roundNo"], 1);
    assert_eq!(bot_turns[0]["mentions"], json!(["sec-bot"]));
    assert_eq!(bot_turns[1]["senderId"], "sec-bot");
    assert_eq!(bot_turns[1]["roundNo"], 2);
    assert_eq!(bot_turns[1]["mentions"], json!(["arch-bot"]));
    assert_eq!(bot_turns[2]["senderId"], "arch-bot");
    assert_eq!(bot_turns[2]["roundNo"], 3);

    let breaker = msgs.iter().find(|m| m["senderId"] == "circuit-breaker").unwrap();
    assert!(breaker["content"].as_str().unwrap().contains("maxRounds (3)"));

    mock_handle.abort();
    let _ = fs::remove_dir_all(&root);
}

#[derive(Clone)]
struct MockImApiState {
    wecom_sent: Arc<Mutex<Vec<Value>>>,
    qq_sent: Arc<Mutex<Vec<(String, Value)>>>,
}

async fn mock_wecom_gettoken() -> impl IntoResponse {
    Json(json!({ "errcode": 0, "access_token": "wc_tok_test" }))
}

async fn mock_wecom_send(State(st): State<MockImApiState>, Json(body): Json<Value>) -> impl IntoResponse {
    st.wecom_sent.lock().unwrap().push(body);
    Json(json!({ "errcode": 0, "errmsg": "ok" }))
}

async fn mock_qq_send(
    State(st): State<MockImApiState>,
    AxumPath(openid): AxumPath<String>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    st.qq_sent.lock().unwrap().push((openid, body));
    Json(json!({ "id": "qq_msg_ack_1" }))
}

#[tokio::test]
async fn campaign2_full_duplex_im_wecom_qq_onebot_and_security_boundaries() {
    let root = tmp_dir("im-duplex");
    let deck_home = root.join("deck-home");
    let agents_home = root.join("agents-home");
    let ask_dir = agents_home.join(".magpie-agents").join("channel").join("asks");
    fs::create_dir_all(&deck_home).unwrap();
    fs::create_dir_all(&ask_dir).unwrap();

    // Seed a Critical (rk>=2) pending ask so IM rk>=2 circuit breaker is tested live
    fs::write(
        ask_dir.join("ask_crit_im.json"),
        json!({
            "id": "ask_crit_im",
            "sessionId": "s_crit_1",
            "kind": "approval",
            "toolName": "Bash",
            "reason": "rm -rf /tmp/prod",
            "arguments": "{\"command\":\"rm -rf /tmp/prod\"}",
            "at": 1_765_200_000_000_u64
        })
        .to_string(),
    )
    .unwrap();

    let (mock_llm_base, _, mock_llm_handle) = start_mock_llm_server().await;

    let im_state = MockImApiState {
        wecom_sent: Arc::new(Mutex::new(Vec::new())),
        qq_sent: Arc::new(Mutex::new(Vec::new())),
    };
    let im_app = Router::new()
        .route("/cgi-bin/gettoken", get(mock_wecom_gettoken))
        .route("/cgi-bin/message/send", post(mock_wecom_send))
        .route("/v2/users/{openid}/messages", post(mock_qq_send))
        .with_state(im_state.clone());
    let im_listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let im_api_base = format!("http://127.0.0.1:{}", im_listener.local_addr().unwrap().port());
    let im_srv_handle = tokio::spawn(async move {
        let _ = axum::serve(im_listener, im_app).await;
    });

    // Mock QQ Official WebSocket Gateway
    let qq_ws_listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let qq_ws_url = format!(
        "ws://127.0.0.1:{}/ws",
        qq_ws_listener.local_addr().unwrap().port()
    );
    let (qq_code_tx, qq_code_rx) = tokio::sync::oneshot::channel::<String>();
    let qq_ws_handle = tokio::spawn(async move {
        let (stream, _) = qq_ws_listener.accept().await.unwrap();
        let ws = tokio_tungstenite::accept_async(stream).await.unwrap();
        let (mut sink, mut rx) = ws.split();
        sink.send(WsMessage::Text(
            json!({ "op": 10, "d": { "heartbeat_interval": 30000 } }).to_string().into(),
        ))
        .await
        .unwrap();
        let _identify = rx.next().await.unwrap().unwrap();

        let code = qq_code_rx.await.unwrap();
        // 1. DM bind on QQ Official
        sink.send(WsMessage::Text(
            json!({
                "op": 0,
                "s": 1,
                "t": "C2C_MESSAGE_CREATE",
                "d": {
                    "id": "m_qq_bind",
                    "author": { "user_openid": "qq_openid_1" },
                    "content": format!("/bind {code}")
                }
            })
            .to_string()
            .into(),
        ))
        .await
        .unwrap();
        tokio::time::sleep(Duration::from_millis(80)).await;
        // 2. Group message must be blocked
        sink.send(WsMessage::Text(
            json!({
                "op": 0,
                "s": 2,
                "t": "GROUP_AT_MESSAGE_CREATE",
                "d": {
                    "id": "m_qq_grp",
                    "author": { "user_openid": "qq_grp_u" },
                    "content": "#1 allow"
                }
            })
            .to_string()
            .into(),
        ))
        .await
        .unwrap();
        tokio::time::sleep(Duration::from_millis(400)).await;
    });

    let daemon = start_daemon(DaemonConfig {
        deck_home,
        agents_home,
        http_port: 0,
        environment_id: "env_c2_im".to_string(),
        host_name: "C2-IM-HOST".to_string(),
    })
    .await
    .expect("start_daemon");

    let port = daemon.port;
    let tok = daemon.token.clone();

    // Configure LLM + Bot for IM Bot DM tests
    let (_, p_json, _) = http_call(
        port,
        "POST",
        "/api/llm/providers",
        Some(&tok),
        Some(json!({
            "name": "IM Bot LLM",
            "kind": "openai",
            "baseUrl": mock_llm_base,
            "apiKey": "sk-im-bot",
            "defaultModel": "mock-im-4o"
        })),
    )
    .await;
    let provider_id = p_json["provider"]["id"].as_str().unwrap().to_string();
    http_call(
        port,
        "POST",
        "/api/bots",
        Some(&tok),
        Some(json!({
            "id": "ops-bot",
            "name": "OpsBot",
            "role": "ops",
            "providerId": provider_id,
            "channels": ["wecom", "qq-official", "qq-onebot"]
        })),
    )
    .await;

    let wecom_tok = "wc_cb_tok";
    let wecom_aes = "abcdefghijklmnopqrstuvwxyz0123456789ABCDEFG";
    let wecom_corp = "ww_corp_test";

    let (cfg_st, _, _) = http_call(
        port,
        "POST",
        "/api/im/config",
        Some(&tok),
        Some(json!({
            "wecomToken": wecom_tok,
            "wecomEncodingAesKey": wecom_aes,
            "wecomCorpId": wecom_corp,
            "wecomCorpSecret": "wc_secret_test",
            "wecomAgentId": 100001,
            "wecomApiBase": im_api_base,
            "onebotAccessToken": "ob_tok_c2",
            "qqOfficialApiBase": im_api_base
        })),
    )
    .await;
    assert_eq!(cfg_st, 200);

    // 1. WeCom DM bind + /bot chat + high-risk rk>=2 block
    let (_, bc_wc, _) = http_call(
        port,
        "POST",
        "/api/im/bind-code",
        Some(&tok),
        Some(json!({ "channel": "wecom" })),
    )
    .await;
    let wc_code = bc_wc["challenge"]["code"].as_str().unwrap().to_string();

    let send_wecom_dm = |plain_content: String| {
        let xml = format!(
            "<xml><FromUserName><![CDATA[hongmaple]]></FromUserName><MsgType><![CDATA[text]]></MsgType><Content><![CDATA[{plain_content}]]></Content></xml>"
        );
        let cipher = encrypt_wecom_message(wecom_aes, &xml, wecom_corp).unwrap();
        let sig = compute_wecom_signature(wecom_tok, "1700000", "n1", &cipher);
        let body = format!("<xml><Encrypt><![CDATA[{cipher}]]></Encrypt></xml>");
        let path = format!("/webhook/wecom?msg_signature={sig}&timestamp=1700000&nonce=n1");
        async move { http_call_raw(port, "POST", &path, None, "application/xml", body).await }
    };

    let (wb_st, wb_json, _) = send_wecom_dm(format!("/bind {wc_code}")).await;
    assert_eq!(wb_st, 200);
    assert!(wb_json["reply"].as_str().unwrap().contains("绑定成功"));
    assert_eq!(wb_json["pushed"], true);

    let (wbot_st, wbot_json, _) = send_wecom_dm("/bot @ops-bot ping from wecom".to_string()).await;
    assert_eq!(wbot_st, 200);
    assert!(wbot_json["reply"].as_str().unwrap().contains("IM pong from ops-bot!"));
    assert_eq!(wbot_json["pushed"], true);

    // High-risk ask rk>=2 approve attempt via WeCom must be blocked cleanly
    let (_, asks_json, _) = http_call(port, "GET", "/api/asks", Some(&tok), None).await;
    let crit_ft = asks_json["asks"][0]["fenceToken"].as_u64().unwrap();
    let (_, whr_json, _) = send_wecom_dm(format!("#{crit_ft} allow")).await;
    assert!(
        whr_json["reply"]
            .as_str()
            .unwrap()
            .contains("HIGH_RISK_CIRCUIT_BREAKER"),
        "expected HIGH_RISK_CIRCUIT_BREAKER for ask={:?}, got reply={}",
        asks_json["asks"][0],
        whr_json
    );

    // Verify WeCom outbound API received all 3 outbound messages
    assert!(im_state.wecom_sent.lock().unwrap().len() >= 3);

    // 2. QQ OneBot Reverse WS outbound push test
    let ob_url = format!("ws://127.0.0.1:{port}/api/im/onebot/ws?access_token=ob_tok_c2");
    let (ob_ws, _) = tokio_tungstenite::connect_async(&ob_url).await.unwrap();
    let (_ob_sink, mut ob_rx) = ob_ws.split();
    tokio::time::sleep(Duration::from_millis(60)).await;

    let (pt_st, pt_json, _) = http_call(
        port,
        "POST",
        "/api/im/push-text",
        Some(&tok),
        Some(json!({
            "channel": "qq-onebot",
            "toUser": "123456",
            "text": "Duplex OneBot Hello"
        })),
    )
    .await;
    assert_eq!(pt_st, 200, "push-text failed: {pt_json}");
    let frame = tokio::time::timeout(Duration::from_secs(2), ob_rx.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let frame_val: Value = serde_json::from_str(&frame.into_text().unwrap()).unwrap();
    assert_eq!(frame_val["action"], "send_private_msg");
    assert_eq!(frame_val["params"]["user_id"], 123456);
    assert_eq!(frame_val["params"]["message"], "Duplex OneBot Hello");

    // 3. QQ Official Gateway WS DM reply + Group isolation
    let (_, bc_qq, _) = http_call(
        port,
        "POST",
        "/api/im/bind-code",
        Some(&tok),
        Some(json!({ "channel": "qq-official" })),
    )
    .await;
    let qq_code = bc_qq["challenge"]["code"].as_str().unwrap().to_string();
    let (qs_st, _, _) = http_call(
        port,
        "POST",
        "/api/im/workers/qq-official/start",
        Some(&tok),
        Some(json!({ "gatewayUrl": qq_ws_url, "botToken": "qq_c2_tok" })),
    )
    .await;
    assert_eq!(qs_st, 200);
    let _ = qq_code_tx.send(qq_code);

    qq_ws_handle.await.unwrap();
    tokio::time::sleep(Duration::from_millis(120)).await;

    assert!(
        im_state
            .qq_sent
            .lock()
            .unwrap()
            .iter()
            .any(|(uid, body)| uid == "qq_openid_1"
                && body["content"].as_str().unwrap().contains("绑定成功")),
        "expected QQ Official C2C reply sent to mock HTTP endpoint, got {:?}",
        *im_state.qq_sent.lock().unwrap()
    );

    let (st_st, st_json, _) = http_call(port, "GET", "/api/im/status", Some(&tok), None).await;
    assert_eq!(st_st, 200);
    assert!(st_json["status"]["blockedGroupCommands"].as_u64().unwrap() >= 1);
    assert!(st_json["status"]["blockedHighRiskApprovals"].as_u64().unwrap() >= 1);

    im_srv_handle.abort();
    mock_llm_handle.abort();
    let _ = fs::remove_dir_all(&root);
}
