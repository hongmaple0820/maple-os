use std::fs;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::response::IntoResponse;
use axum::routing::post;
use axum::{Json, Router};
use magpie_core::server::{start_daemon, DaemonConfig};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

fn tmp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let p = std::env::temp_dir().join(format!("magpie-mvp4-{label}-{nanos}"));
    fs::create_dir_all(&p).unwrap();
    p
}

async fn http_call(
    port: u16,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (u16, Value) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let payload = body.map(|b| b.to_string()).unwrap_or_default();
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n"
    );
    if let Some(tok) = token {
        req.push_str(&format!("Authorization: Bearer {tok}\r\n"));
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
    let status: u16 = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let json_val: Value = serde_json::from_str(body_part.trim()).unwrap_or(Value::Null);
    (status, json_val)
}

async fn mock_openai_chat(Json(body): Json<Value>) -> impl IntoResponse {
    let model = body
        .get("model")
        .and_then(|v| v.as_str())
        .unwrap_or("gpt-4.1-mini");
    let last_user = body
        .get("messages")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.iter().rev().find(|m| m["role"] == "user"))
        .and_then(|m| m["content"].as_str())
        .unwrap_or("");
    let reply = format!("收到语音指令「{last_user}」，小鹊正在协同 Claude 与 Codex 跟进！");
    let sse = format!(
        "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        json!({
            "model": model,
            "choices": [{ "delta": { "content": reply } }]
        }),
        json!({
            "model": model,
            "choices": [],
            "usage": { "prompt_tokens": 42, "completion_tokens": 18 }
        })
    );
    (
        [(axum::http::header::CONTENT_TYPE, "text/event-stream")],
        sse,
    )
}

async fn spawn_mock_llm_server() -> (u16, tokio::task::JoinHandle<()>) {
    let app = Router::new().route("/v1/chat/completions", post(mock_openai_chat));
    let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
        .await
        .unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (port, handle)
}

#[tokio::test]
async fn mvp4_multi_pet_agent_bindings_voice_wake_session_dispatch_and_llm_conversation() {
    let root = tmp_dir("pets-voice");
    let deck_home = root.join("deck-home");
    let agents_home = root.join("agents-home");
    fs::create_dir_all(&deck_home).unwrap();

    // Seed a real live Claude session so pet voice dispatch writes an actual prompt file
    let cc_proj = agents_home.join(".claude").join("projects").join("demo");
    fs::create_dir_all(&cc_proj).unwrap();
    fs::write(
        cc_proj.join("cc_pet_1.jsonl"),
        r#"{"type":"user","message":{"role":"user","content":"Initial Claude task"}}"#,
    )
    .unwrap();
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let ch_dir = agents_home.join(".magpie-agents").join("channel");
    fs::create_dir_all(ch_dir.join("sessions")).unwrap();
    fs::write(
        ch_dir.join("sessions").join("cc_pet_1.json"),
        format!(r#"{{"at":{now_ms}}}"#),
    )
    .unwrap();

    let daemon = start_daemon(DaemonConfig {
        deck_home,
        agents_home,
        http_port: 0,
        environment_id: "env_mvp4_01".to_string(),
        host_name: "MVP4-PC".to_string(),
    })
    .await
    .expect("start daemon");

    // 1. Default `pip` binding is auto-seeded
    let (lb_st, lb_json) =
        http_call(daemon.port, "GET", "/api/pets/bindings", Some(&daemon.token), None).await;
    assert_eq!(lb_st, 200);
    assert!(lb_json["bindings"]
        .as_array()
        .unwrap()
        .iter()
        .any(|b| b["petId"] == "pip"));

    // 2. Bind a second pet `claude` to the real Claude session & summon to stage
    let (up_st, up_json) = http_call(
        daemon.port,
        "POST",
        "/api/pets/bindings",
        Some(&daemon.token),
        Some(json!({
            "petId": "claude",
            "displayName": "架构鹊 · Claude",
            "personaPrompt": "你是严谨的架构评审桌宠",
            "runtimeClient": "claude",
            "sessionId": "cc_pet_1",
            "voiceLang": "zh-CN",
            "voiceRate": 1.1,
            "autoSpeak": true,
            "continuousVoice": true,
            "summonToStage": true
        })),
    )
    .await;
    assert_eq!(up_st, 200, "upsert pet binding failed: {up_json}");
    assert_eq!(up_json["binding"]["sessionId"], "cc_pet_1");
    assert_eq!(up_json["binding"]["continuousVoice"], true);
    assert!(up_json["stage"]["pets"].as_array().unwrap().len() >= 2);

    // 3. Global voice wake endpoint triggers emote & speech bubble
    let (wk_st, wk_json) = http_call(
        daemon.port,
        "POST",
        "/api/pets/voice/wake",
        Some(&daemon.token),
        Some(json!({
            "petId": "pip",
            "chord": "Ctrl+Alt+V",
            "source": "global-hotkey"
        })),
    )
    .await;
    assert_eq!(wk_st, 200);
    assert_eq!(wk_json["ok"], true);
    assert_eq!(wk_json["chord"], "Ctrl+Alt+V");

    // 4. Without LLM configured, deterministic live status query works honestly (zero fake AI)
    let (st_conv_code, st_conv_json) = http_call(
        daemon.port,
        "POST",
        "/api/pets/pip/converse",
        Some(&daemon.token),
        Some(json!({
            "text": "汇报状态",
            "source": "voice"
        })),
    )
    .await;
    assert_eq!(st_conv_code, 200);
    assert_eq!(st_conv_json["mode"], "live-telemetry");
    assert!(st_conv_json["speakText"]
        .as_str()
        .unwrap()
        .contains("实时状态"));

    // 5. Voice instruction dispatched from bound `claude` pet into real Claude session `cc_pet_1`
    let (dp_st, dp_json) = http_call(
        daemon.port,
        "POST",
        "/api/pets/claude/converse",
        Some(&daemon.token),
        Some(json!({
            "text": "检查并发锁边界条件",
            "source": "voice",
            "dispatchToSession": true
        })),
    )
    .await;
    assert_eq!(dp_st, 200, "dispatch from pet failed: {dp_json}");
    assert_eq!(dp_json["mode"], "dispatched-session");
    let msg_id = dp_json["dispatchedMessage"]["id"].as_str().unwrap();
    assert!(ch_dir
        .join("prompts")
        .join("cc_pet_1")
        .join(format!("{msg_id}.json"))
        .exists());

    // 6. Configure Mock OpenAI LLM provider -> continuous voice conversation gets real LLM persona reply
    let (llm_port, llm_handle) = spawn_mock_llm_server().await;
    let (p_st, p_json) = http_call(
        daemon.port,
        "POST",
        "/api/llm/providers",
        Some(&daemon.token),
        Some(json!({
            "name": "LocalMockOpenAI",
            "kind": "openai",
            "baseUrl": format!("http://127.0.0.1:{llm_port}"),
            "apiKey": "sk-mock-mvp4-test",
            "defaultModel": "gpt-4.1-mini",
            "models": ["gpt-4.1-mini"],
            "enabled": true
        })),
    )
    .await;
    assert_eq!(p_st, 200, "upsert llm provider failed: {p_json}");

    let (llm_st, llm_json) = http_call(
        daemon.port,
        "POST",
        "/api/pets/pip/converse",
        Some(&daemon.token),
        Some(json!({
            "text": "帮我总结今天的研发节奏",
            "source": "voice"
        })),
    )
    .await;
    assert_eq!(llm_st, 200, "pet llm converse failed: {llm_json}");
    assert_eq!(llm_json["mode"], "llm");
    assert!(llm_json["speakText"]
        .as_str()
        .unwrap()
        .contains("帮我总结今天的研发节奏"));

    // Verify persisted history for `pip` has 4 turns (2 user + 2 assistant)
    let (h_st, h_json) =
        http_call(daemon.port, "GET", "/api/pets/pip/history", Some(&daemon.token), None).await;
    assert_eq!(h_st, 200);
    assert_eq!(h_json["turns"].as_array().unwrap().len(), 4);

    // 7. Deleting `pip` is protected (400), deleting custom `claude` succeeds (200)
    let (del_pip_st, _) = http_call(
        daemon.port,
        "DELETE",
        "/api/pets/bindings/pip",
        Some(&daemon.token),
        None,
    )
    .await;
    assert_eq!(del_pip_st, 400);

    let (del_cl_st, del_cl_json) = http_call(
        daemon.port,
        "DELETE",
        "/api/pets/bindings/claude",
        Some(&daemon.token),
        None,
    )
    .await;
    assert_eq!(del_cl_st, 200);
    assert_eq!(del_cl_json["deleted"], true);

    llm_handle.abort();
    daemon.shutdown().await;
    let _ = fs::remove_dir_all(&root);
}
