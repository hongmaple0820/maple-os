use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use magpie_core::server::{start_daemon, DaemonConfig};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

fn tmp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let p = std::env::temp_dir().join(format!("magpie-v2-int-{label}-{nanos}"));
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

#[tokio::test]
async fn workstation_v2_routes_fts5_flags_supervisor_and_sse_replay() {
    let root = tmp_dir("routes");
    let deck_home = root.join("deck-home");
    let agents_home = root.join("agents-home");
    let repo_dir = root.join("sample-repo");
    fs::create_dir_all(&deck_home).unwrap();
    fs::create_dir_all(&repo_dir).unwrap();

    // Seed a real Claude session for FTS5 search
    let cc_proj = agents_home.join(".claude").join("projects").join("demo");
    fs::create_dir_all(&cc_proj).unwrap();
    fs::write(
        cc_proj.join("cc_search_1.jsonl"),
        r#"{"type":"user","cwd":"/repo/sample","message":{"role":"user","content":"Implement MapleOS workstation kernel"}}"#,
    )
    .unwrap();

    let cfg = DaemonConfig {
        deck_home: deck_home.clone(),
        agents_home: agents_home.clone(),
        http_port: 0,
        environment_id: "env_v2_01".to_string(),
        host_name: "V2-HOST".to_string(),
    };
    let daemon = start_daemon(cfg).await.expect("start_daemon");
    let port = daemon.port;
    let tok = daemon.token.clone();

    // 1. GET /api/health
    let (h_st, h_json) = http_call(port, "GET", "/api/health", Some(&tok), None).await;
    assert_eq!(h_st, 200);
    assert_eq!(h_json["ok"], true);
    assert_eq!(h_json["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(h_json["environmentId"], "env_v2_01");
    assert_eq!(h_json["hostLabel"], "V2-HOST");

    // 2. Projects CRUD
    let (cp_st, cp_json) = http_call(
        port,
        "POST",
        "/api/projects",
        Some(&tok),
        Some(json!({
            "name": "Sample Repo",
            "rootPath": repo_dir,
            "repoKind": "git",
            "defaultBranch": "main",
            "rulesPath": "AGENTS.md",
            "budgetUsd": 15.0
        })),
    )
    .await;
    assert_eq!(cp_st, 200);
    assert_eq!(cp_json["ok"], true);
    let proj_id = cp_json["project"]["id"].as_str().unwrap().to_string();
    assert_eq!(cp_json["project"]["repoKind"], "git");
    assert_eq!(cp_json["project"]["budgetUsd"], 15.0);

    let (lp_st, lp_json) = http_call(port, "GET", "/api/projects", Some(&tok), None).await;
    assert_eq!(lp_st, 200);
    assert_eq!(lp_json["projects"].as_array().unwrap().len(), 1);

    let (gp_st, gp_json) = http_call(port, "GET", &format!("/api/projects/{proj_id}"), Some(&tok), None).await;
    assert_eq!(gp_st, 200);
    assert_eq!(gp_json["project"]["id"], proj_id);

    // 3. Agent definitions (4 starter templates + upsert + delete)
    let (ld_st, ld_json) = http_call(port, "GET", "/api/agents/definitions", Some(&tok), None).await;
    assert_eq!(ld_st, 200);
    assert_eq!(ld_json["definitions"].as_array().unwrap().len(), 4);

    let (cd_st, cd_json) = http_call(
        port,
        "POST",
        "/api/agents/definitions",
        Some(&tok),
        Some(json!({
            "projectId": proj_id,
            "name": "QA Bot",
            "role": "tester",
            "runtimeId": "codex",
            "systemNotes": "Run tests",
            "isTemplate": false
        })),
    )
    .await;
    assert_eq!(cd_st, 200);
    let def_id = cd_json["definition"]["id"].as_str().unwrap().to_string();

    let (dd_st, dd_json) = http_call(
        port,
        "DELETE",
        &format!("/api/agents/definitions/{def_id}"),
        Some(&tok),
        None,
    )
    .await;
    assert_eq!(dd_st, 200);
    assert_eq!(dd_json["deleted"], true);

    // 4. Sessions FTS5 search
    let _ = http_call(port, "GET", "/api/state?refresh=true", Some(&tok), None).await;
    let (ss_st, ss_json) = http_call(
        port,
        "GET",
        "/api/sessions/search?q=MapleOS&activeOnly=false&limit=50&offset=0",
        Some(&tok),
        None,
    )
    .await;
    assert_eq!(ss_st, 200);
    assert_eq!(ss_json["total"], 1);
    assert_eq!(ss_json["sessions"][0]["id"], "cc_search_1");

    // 5. Real plugin flags: usage_active & pets_active
    let (ut_st, _) = http_call(
        port,
        "POST",
        "/api/plugins/builtin.usage-ledger/toggle",
        Some(&tok),
        Some(json!({ "enabled": false })),
    )
    .await;
    assert_eq!(ut_st, 200);
    let (tok_st, tok_json) = http_call(port, "GET", "/api/tokens", Some(&tok), None).await;
    assert_eq!(tok_st, 200);
    assert_eq!(tok_json["source"], "disabled");

    let (pt_st, _) = http_call(
        port,
        "POST",
        "/api/plugins/builtin.hud-pet-stage/toggle",
        Some(&tok),
        Some(json!({ "enabled": false })),
    )
    .await;
    assert_eq!(pt_st, 200);
    let (snap_st, snap_json) = http_call(port, "GET", "/api/hud-snapshot", Some(&tok), None).await;
    assert_eq!(snap_st, 200);
    assert_eq!(snap_json["tokens"]["source"], "disabled");
    assert_eq!(snap_json["pets"], Value::Null);

    // 6. Agent instances routes (list + 404 logs/stop on missing)
    let (li_st, li_json) = http_call(port, "GET", "/api/agents/instances", Some(&tok), None).await;
    assert_eq!(li_st, 200);
    assert!(li_json["instances"].is_array());

    let (log_404, _) = http_call(
        port,
        "GET",
        "/api/agents/instances/inst_missing/logs?offset=0",
        Some(&tok),
        None,
    )
    .await;
    assert_eq!(log_404, 404);

    // 7. EventBus v2 SSE replay (?since_seq=0 replays persisted events after hello)
    let mut sse = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let sse_req = format!(
        "GET /api/events?since_seq=0 HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {tok}\r\nAccept: text/event-stream\r\n\r\n"
    );
    sse.write_all(sse_req.as_bytes()).await.unwrap();
    let mut buf = [0u8; 4096];
    let n = sse.read(&mut buf).await.unwrap();
    let chunk = String::from_utf8_lossy(&buf[..n]);
    assert!(chunk.contains("event: hello"), "expected hello in: {chunk}");
    assert!(
        chunk.contains("event: projects") || chunk.contains("event: plugins"),
        "expected replayed persisted events in: {chunk}"
    );
    drop(sse);

    // Delete project
    let (dp_st, dp_json) = http_call(port, "DELETE", &format!("/api/projects/{proj_id}"), Some(&tok), None).await;
    assert_eq!(dp_st, 200);
    assert_eq!(dp_json["deleted"], true);

    daemon.shutdown().await;
    let _ = fs::remove_dir_all(&root);
}
