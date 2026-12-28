use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::extract::State;
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use magpie_core::server::{snapshot_quotas_value, start_daemon, DaemonConfig};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

fn tmp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let p = std::env::temp_dir().join(format!("magpie-c1-e2e-{label}-{nanos}"));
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

async fn mock_openai_models() -> impl IntoResponse {
    Json(json!({
        "object": "list",
        "data": [{ "id": "mock-gpt-4o" }, { "id": "mock-gpt-4.1" }]
    }))
}

async fn mock_openai_chat(
    State(st): State<MockLlmState>,
    Json(body): Json<Value>,
) -> Response {
    st.captured_requests.lock().unwrap().push(body.clone());

    let user_prompt = body
        .get("messages")
        .and_then(|m| m.as_array())
        .and_then(|arr| arr.last())
        .and_then(|m| m.get("content"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let (chunk1, chunk2) = if user_prompt.contains("# Task: Spec") {
        ("ART_SPEC_", "ALPHA_99 verified plan")
    } else if user_prompt.contains("# Task: Impl") {
        ("ART_IMPL_", "BETA_77 built from spec")
    } else {
        ("Hello from ", "Campaign 1!")
    };

    let ev1 = json!({"id":"cmpl-1","choices":[{"delta":{"reasoning_content":"Thinking step 1"}}]});
    let ev2 = json!({"id":"cmpl-1","choices":[{"delta":{"content": chunk1}}]});
    let ev3 = json!({"id":"cmpl-1","choices":[{"delta":{"content": chunk2}}],"usage":{"prompt_tokens":14,"completion_tokens":6}});
    let sse_payload = format!("data: {ev1}\n\ndata: {ev2}\n\ndata: {ev3}\n\ndata: [DONE]\n\n");

    let mut res = (StatusCode::OK, sse_payload).into_response();
    res.headers_mut().insert(
        axum::http::header::CONTENT_TYPE,
        HeaderValue::from_static("text/event-stream"),
    );
    res
}

async fn start_mock_openai_server() -> (String, Arc<Mutex<Vec<Value>>>, tokio::task::JoinHandle<()>) {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let state = MockLlmState {
        captured_requests: Arc::clone(&captured),
    };
    let app = Router::new()
        .route("/v1/models", get(mock_openai_models))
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
        // Skip HTTP headers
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
async fn campaign1_encrypted_llm_provider_streaming_chat_and_model_switch() {
    let root = tmp_dir("llm-chat");
    let deck_home = root.join("deck-home");
    let agents_home = root.join("agents-home");
    fs::create_dir_all(&deck_home).unwrap();
    fs::create_dir_all(&agents_home).unwrap();

    let (mock_base, captured, mock_handle) = start_mock_openai_server().await;
    let daemon = start_daemon(DaemonConfig {
        deck_home,
        agents_home,
        http_port: 0,
        environment_id: "env_c1_chat".to_string(),
        host_name: "C1-HOST".to_string(),
    })
    .await
    .expect("start_daemon");

    let port = daemon.port;
    let tok = daemon.token.clone();
    let secret_key = "sk-campaign1-secret-987654";

    let (sse_events, sse_handle) = spawn_sse_collector(port, tok.clone());
    tokio::time::sleep(Duration::from_millis(80)).await;

    // 1. Save encrypted LLM provider and verify key is never exposed
    let (p_st, p_json, p_raw) = http_call(
        port,
        "POST",
        "/api/llm/providers",
        Some(&tok),
        Some(json!({
            "name": "Local Mock OpenAI",
            "kind": "openai",
            "baseUrl": mock_base,
            "apiKey": secret_key,
            "defaultModel": "mock-gpt-4o",
            "models": ["mock-gpt-4o", "mock-gpt-4.1"],
            "enabled": true
        })),
    )
    .await;
    assert_eq!(p_st, 200);
    assert_eq!(p_json["ok"], true);
    assert_eq!(p_json["provider"]["hasApiKey"], true);
    assert!(!p_raw.contains(secret_key), "API response leaked plaintext secret!");
    let provider_id = p_json["provider"]["id"].as_str().unwrap().to_string();

    let (lp_st, _, lp_raw) = http_call(port, "GET", "/api/llm/providers", Some(&tok), None).await;
    assert_eq!(lp_st, 200);
    assert!(!lp_raw.contains(secret_key), "List providers leaked plaintext secret!");

    let (cat_st, cat_json, _) = http_call(port, "GET", "/api/models/catalog", Some(&tok), None).await;
    assert_eq!(cat_st, 200);
    assert!(cat_json["groups"]
        .as_array()
        .unwrap()
        .iter()
        .any(|g| g["providerId"] == provider_id));

    // 2. Create native managed session
    let (cs_st, cs_json, _) = http_call(
        port,
        "POST",
        "/api/sessions/create",
        Some(&tok),
        Some(json!({
            "title": "Campaign 1 Native Chat",
            "runtime": "llm",
            "providerId": provider_id,
            "model": "mock-gpt-4o"
        })),
    )
    .await;
    assert_eq!(cs_st, 200);
    assert_eq!(cs_json["ok"], true);
    let session_id = cs_json["session"]["id"].as_str().unwrap().to_string();

    // 3. Stream chat completion & verify assistant reply + usage + SSE session-stream
    let (ch_st, ch_json, _) = http_call(
        port,
        "POST",
        &format!("/api/sessions/{session_id}/chat"),
        Some(&tok),
        Some(json!({ "text": "Say hello to Campaign 1" })),
    )
    .await;
    assert_eq!(ch_st, 200, "chat failed: {ch_json}");
    assert_eq!(ch_json["ok"], true);
    assert!(ch_json["turnId"].is_string(), "expected turnId in {ch_json}");

    let mut assistant_turn: Option<Value> = None;
    for _ in 0..40 {
        let (_, tr_poll, _) = http_call(
            port,
            "GET",
            &format!("/api/sessions/{session_id}/transcript"),
            Some(&tok),
            None,
        )
        .await;
        if let Some(found) = tr_poll["transcript"]["turns"].as_array().and_then(|arr| {
            arr.iter()
                .find(|t| t["role"] == "assistant" && t["content"] == "Hello from Campaign 1!")
                .cloned()
        }) {
            assistant_turn = Some(found);
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let at = assistant_turn.expect("assistant streaming reply not persisted to transcript");
    assert_eq!(at["reasoning"], "Thinking step 1");

    {
        let evs = sse_events.lock().unwrap();
        assert!(
            evs.iter().any(|(name, v)| name == "session-stream"
                && v.get("sessionId").and_then(|s| s.as_str()) == Some(session_id.as_str())
                && matches!(
                    v.get("event").and_then(|e| e.as_str()),
                    Some("delta" | "done")
                )),
            "expected SSE session-stream delta/done event, got {:?}",
            *evs
        );
        assert!(
            evs.iter().any(|(name, _)| name == "sessions"),
            "expected SSE sessions event on managed session creation"
        );
    }

    // 4. Live model + reasoning switch & merged transcript verification
    let (m_st, m_json, _) = http_call(
        port,
        "POST",
        &format!("/api/sessions/{session_id}/model"),
        Some(&tok),
        Some(json!({
            "model": "mock-gpt-4.1",
            "reasoningEffort": "high"
        })),
    )
    .await;
    assert_eq!(m_st, 200);
    assert_eq!(m_json["model"], "mock-gpt-4.1");
    assert_eq!(m_json["reasoningEffort"], "high");

    let (tr_st, tr_json, _) = http_call(
        port,
        "GET",
        &format!("/api/sessions/{session_id}/transcript"),
        Some(&tok),
        None,
    )
    .await;
    assert_eq!(tr_st, 200);
    assert_eq!(tr_json["transcript"]["model"], "mock-gpt-4.1");
    assert_eq!(tr_json["transcript"]["reasoningEffort"], "high");
    assert!(tr_json["transcript"]["turns"].as_array().unwrap().len() >= 2);
    assert_eq!(captured.lock().unwrap().len(), 1);

    sse_handle.abort();
    mock_handle.abort();
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn campaign1_automated_dag_collab_gate_mirror_and_artifact_injection() {
    let root = tmp_dir("dag-collab");
    let deck_home = root.join("deck-home");
    let agents_home = root.join("agents-home");
    let proj_dir = root.join("proj");
    fs::create_dir_all(&deck_home).unwrap();
    fs::create_dir_all(&agents_home).unwrap();
    fs::create_dir_all(&proj_dir).unwrap();

    let (mock_base, captured, mock_handle) = start_mock_openai_server().await;
    let daemon = start_daemon(DaemonConfig {
        deck_home,
        agents_home,
        http_port: 0,
        environment_id: "env_c1_dag".to_string(),
        host_name: "C1-DAG-HOST".to_string(),
    })
    .await
    .expect("start_daemon");

    let port = daemon.port;
    let tok = daemon.token.clone();

    let (cp_st, cp_json, _) = http_call(
        port,
        "POST",
        "/api/projects",
        Some(&tok),
        Some(json!({ "name": "DAG Repo", "rootPath": proj_dir })),
    )
    .await;
    assert_eq!(cp_st, 200);
    let proj_id = cp_json["project"]["id"].as_str().unwrap().to_string();

    let (p_st, p_json, _) = http_call(
        port,
        "POST",
        "/api/llm/providers",
        Some(&tok),
        Some(json!({
            "name": "DAG Mock LLM",
            "kind": "openai",
            "baseUrl": mock_base,
            "apiKey": "sk-dag-test",
            "defaultModel": "mock-planner",
            "models": ["mock-planner"]
        })),
    )
    .await;
    assert_eq!(p_st, 200);
    let provider_id = p_json["provider"]["id"].as_str().unwrap().to_string();

    let (cr_st, cr_json, _) = http_call(
        port,
        "POST",
        "/api/collab/runs",
        Some(&tok),
        Some(json!({
            "projectId": proj_id,
            "objective": "Verify Campaign 1 automated DAG pipeline",
            "mode": "pipeline",
            "maxConcurrency": 1,
            "useWorktree": false,
            "defaultRuntime": "llm",
            "defaultProviderId": provider_id,
            "defaultModel": "mock-planner",
            "maxRounds": 8,
            "tasks": [{
                "role": "architect",
                "title": "Spec",
                "specMd": "Produce architecture spec",
                "requiresGate": true
            }]
        })),
    )
    .await;
    assert_eq!(cr_st, 200);
    let run_id = cr_json["snapshot"]["run"]["id"].as_str().unwrap().to_string();
    let task_a_id = cr_json["snapshot"]["tasks"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let (t2_st, t2_json, _) = http_call(
        port,
        "POST",
        &format!("/api/collab/runs/{run_id}/tasks"),
        Some(&tok),
        Some(json!({
            "role": "coder",
            "title": "Impl",
            "specMd": "Implement architecture spec",
            "deps": [task_a_id]
        })),
    )
    .await;
    assert_eq!(t2_st, 200);
    let task_b_id = t2_json["task"]["id"].as_str().unwrap().to_string();

    let (st_st, _, _) = http_call(
        port,
        "POST",
        &format!("/api/collab/runs/{run_id}/start"),
        Some(&tok),
        None,
    )
    .await;
    assert_eq!(st_st, 200);

    // Wait for requiresGate task_a to mirror an open gate ask into /api/asks
    let mut mirrored_ask: Option<Value> = None;
    for _ in 0..40 {
        let (_, asks_json, _) = http_call(port, "GET", "/api/asks", Some(&tok), None).await;
        if let Some(arr) = asks_json["asks"].as_array() {
            if let Some(found) = arr.iter().find(|a| {
                a["askId"]
                    .as_str()
                    .is_some_and(|id| id.starts_with("gate_"))
                    && a["sessionId"].as_str() == Some(format!("collab:{run_id}").as_str())
            }) {
                mirrored_ask = Some(found.clone());
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(75)).await;
    }
    let ask = mirrored_ask.expect("expected gate_<id> ask mirrored in /api/asks");
    let ask_id = ask["askId"].as_str().unwrap().to_string();
    let fence_token = ask["fenceToken"].as_u64().unwrap();

    // Approve mirrored ask via /api/asks/decide -> auto-resumes DAG runner!
    let (dec_st, dec_json, _) = http_call(
        port,
        "POST",
        "/api/asks/decide",
        Some(&tok),
        Some(json!({
            "askId": ask_id,
            "fenceToken": fence_token,
            "action": "allow-once",
            "channel": "desktop",
            "answerText": "Approved via /api/asks/decide"
        })),
    )
    .await;
    assert_eq!(dec_st, 200, "decide failed: {dec_json}");

    // Wait for automated pipeline to complete task_a -> inject artifact -> complete task_b
    let mut final_snap: Option<Value> = None;
    for _ in 0..60 {
        let (_, r_json, _) = http_call(
            port,
            "GET",
            &format!("/api/collab/runs/{run_id}"),
            Some(&tok),
            None,
        )
        .await;
        if r_json["snapshot"]["run"]["status"].as_str() == Some("completed") {
            final_snap = Some(r_json["snapshot"].clone());
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    let snap = final_snap.expect("DAG run did not converge to completed");
    assert_eq!(snap["convergence"]["converged"], true);
    let tasks = snap["tasks"].as_array().unwrap();
    let ta = tasks.iter().find(|t| t["id"] == task_a_id).unwrap();
    let tb = tasks.iter().find(|t| t["id"] == task_b_id).unwrap();
    assert_eq!(ta["status"], "completed");
    assert_eq!(tb["status"], "completed");
    assert!(
        ta["artifactSummary"]
            .as_str()
            .unwrap()
            .contains("ART_SPEC_ALPHA_99"),
        "unexpected task_a artifact: {}",
        ta["artifactSummary"]
    );
    assert!(
        tb["artifactSummary"]
            .as_str()
            .unwrap()
            .contains("ART_IMPL_BETA_77"),
        "unexpected task_b artifact: {}",
        tb["artifactSummary"]
    );

    let reqs = captured.lock().unwrap();
    assert_eq!(
        reqs.len(),
        2,
        "expected 2 automated LLM task calls, got {}: {:?}",
        reqs.len(),
        reqs.iter()
            .map(|r| r["messages"][1]["content"].as_str().unwrap_or("").chars().take(60).collect::<String>())
            .collect::<Vec<_>>()
    );
    let second_prompt = reqs[1]["messages"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()["content"]
        .as_str()
        .unwrap();
    assert!(
        second_prompt.contains("ART_SPEC_ALPHA_99"),
        "expected task_a artifact injected into task_b prompt, got: {second_prompt}"
    );

    mock_handle.abort();
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn campaign1_mesh_quota_shape_and_installed_runtimes() {
    let root = tmp_dir("quota-runtimes");
    let deck_home = root.join("deck-home");
    let agents_home = root.join("agents-home");
    let cfg_dir = agents_home.join(".config").join("magpie");
    fs::create_dir_all(&deck_home).unwrap();
    fs::create_dir_all(&cfg_dir).unwrap();

    fs::write(
        cfg_dir.join("quotas.json"),
        json!({
            "providers": [
                { "provider": "anthropic", "label": "Claude", "remainingPct": 88, "ok": true }
            ]
        })
        .to_string(),
    )
    .unwrap();

    // 1. Verify Mesh snapshot quotas payload preserves { providers: [...] } object shape
    let mesh_q = snapshot_quotas_value(&agents_home, 1_765_200_000_000);
    assert!(mesh_q.is_object(), "mesh quotas must be object, got {mesh_q}");
    assert!(
        mesh_q.get("providers").and_then(|v| v.as_array()).is_some(),
        "mesh quotas must carry providers array, got {mesh_q}"
    );

    // 2. Verify /api/quotas and /api/agents/runtimes
    let daemon = start_daemon(DaemonConfig {
        deck_home,
        agents_home,
        http_port: 0,
        environment_id: "env_c1_rt".to_string(),
        host_name: "C1-RT-HOST".to_string(),
    })
    .await
    .expect("start_daemon");

    let (q_st, q_json, _) = http_call(daemon.port, "GET", "/api/quotas", Some(&daemon.token), None).await;
    assert_eq!(q_st, 200);
    assert!(q_json["providers"].as_array().is_some());

    let (rt_st, rt_json, _) =
        http_call(daemon.port, "GET", "/api/agents/runtimes", Some(&daemon.token), None).await;
    assert_eq!(rt_st, 200);
    let rts = rt_json["runtimes"].as_array().unwrap();
    for expected in ["claude", "codex", "opencode", "gemini", "qwen", "dsh"] {
        assert!(
            rts.iter().any(|r| r["id"] == expected),
            "missing runtime {expected} in {rts:?}"
        );
    }

    let _ = fs::remove_dir_all(&root);
}
