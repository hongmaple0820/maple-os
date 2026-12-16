use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use magpie_core::server::{start_daemon, DaemonConfig};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

fn tmp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let p = std::env::temp_dir().join(format!("magpie-mvp2-{label}-{nanos}"));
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

#[tokio::test]
async fn mvp2_scale_adapter_five_builtin_workflows_evidence_and_mcp_launch() {
    let root = tmp_dir("workflows");
    let deck_home = root.join("deck-home");
    let agents_home = root.join("agents-home");
    let project_ws = root.join("demo-repo");
    fs::create_dir_all(&agents_home).unwrap();
    fs::create_dir_all(&project_ws).unwrap();

    let daemon = start_daemon(DaemonConfig {
        deck_home: deck_home.clone(),
        agents_home,
        http_port: 0,
        environment_id: "env_mvp2_01".to_string(),
        host_name: "MVP2-HOST".to_string(),
    })
    .await
    .expect("start daemon");

    // 1. Register a local project
    let (p_st, p_json) = http_call(
        daemon.port,
        "POST",
        "/api/projects",
        Some(&daemon.token),
        Some(json!({
            "name": "demo-repo",
            "rootPath": project_ws.to_string_lossy(),
            "repoKind": "folder"
        })),
    )
    .await;
    assert_eq!(p_st, 200);
    let project_id = p_json["project"]["id"].as_str().unwrap().to_string();

    // 2. Fetch the 5 built-in core workflows & SCALE adapter status
    let (t_st, t_json) = http_call(
        daemon.port,
        "GET",
        "/api/workflows/templates?includeScalePresets=true",
        Some(&daemon.token),
        None,
    )
    .await;
    assert_eq!(t_st, 200);
    assert_eq!(t_json["count"], 5);
    let workflows = t_json["workflows"].as_array().unwrap();
    for expected in [
        "software-delivery",
        "research-analysis",
        "personal-task",
        "multi-device-collab",
        "agent-governance",
    ] {
        assert!(
            workflows.iter().any(|w| w["id"] == expected),
            "missing core workflow `{expected}`"
        );
    }

    // If local E:\project\scale-engine exists on this workstation, verify real CLI adapter probe & gates!
    let scale_repo = Path::new(r"E:\project\scale-engine");
    if scale_repo.join("dist").join("api").join("cli.js").is_file() {
        assert_eq!(t_json["scaleAdapter"]["available"], true);
        assert!(t_json["scaleAdapter"]["version"].as_str().is_some());
        assert!(
            t_json["scaleAdapter"]["presetCount"]
                .as_u64()
                .unwrap_or(0)
                >= 8
        );

        let (g_st, g_json) = http_call(
            daemon.port,
            "GET",
            "/api/workflows/scale/gates?dir=E%3A%5Cproject%5Cscale-engine",
            Some(&daemon.token),
            None,
        )
        .await;
        assert_eq!(g_st, 200, "scale gates status failed: {g_json}");
        assert_eq!(g_json["ok"], true);
        assert!(
            g_json["report"]["summary"]["catalogEntries"]
                .as_u64()
                .unwrap_or(0)
                >= 15
        );
    }

    // 3. Launch all 5 built-in workflows into real orchestrator DAG runs & verify evidence ledger
    let mut created_run_ids = Vec::new();
    for wf_id in [
        "software-delivery",
        "research-analysis",
        "personal-task",
        "multi-device-collab",
        "agent-governance",
    ] {
        let (l_st, l_json) = http_call(
            daemon.port,
            "POST",
            "/api/workflows/launch",
            Some(&daemon.token),
            Some(json!({
                "workflowId": wf_id,
                "objective": format!("Verify {wf_id} end-to-end"),
                "projectId": project_id,
                "useWorktree": false,
                "autoStart": false,
                "runScaleGateCheck": false
            })),
        )
        .await;
        assert_eq!(l_st, 200, "launch `{wf_id}` failed: {l_json}");
        assert_eq!(l_json["ok"], true);
        let run_id = l_json["snapshot"]["run"]["id"].as_str().unwrap().to_string();
        assert!(
            l_json["snapshot"]["tasks"].as_array().unwrap().len() >= 4,
            "workflow `{wf_id}` should seed >= 4 DAG tasks"
        );
        assert_eq!(l_json["evidence"]["passed"], true);
        created_run_ids.push(run_id);
    }

    // 4. Record custom governance evidence & verify /api/workflows/evidence returns persisted entries
    let first_run = &created_run_ids[0];
    let (rec_st, rec_json) = http_call(
        daemon.port,
        "POST",
        "/api/workflows/evidence",
        Some(&daemon.token),
        Some(json!({
            "runId": first_run,
            "workflowId": "software-delivery",
            "gate": "G5:tests",
            "status": "passed",
            "passed": true,
            "summary": "cargo test passed with 0 failures",
            "details": { "exitCode": 0 }
        })),
    )
    .await;
    assert_eq!(rec_st, 200);
    assert_eq!(rec_json["ok"], true);

    let (ev_st, ev_json) = http_call(
        daemon.port,
        "GET",
        &format!("/api/workflows/evidence?runId={first_run}"),
        Some(&daemon.token),
        None,
    )
    .await;
    assert_eq!(ev_st, 200);
    assert_eq!(ev_json["count"], 2);

    // 5. External Agent via POST /mcp lists workflows (low-risk) and launches a workflow (approval-gated!)
    let (pol_st, _) = http_call(
        daemon.port,
        "POST",
        "/api/gateway/policy",
        Some(&daemon.token),
        Some(json!({
            "enabled": true,
            "activeLevel": "execute",
            "maxLevel": "execute",
            "autoApproveLowRisk": true
        })),
    )
    .await;
    assert_eq!(pol_st, 200);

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
            "params": { "clientInfo": { "name": "external-workflow-agent", "version": "1.0" } }
        })),
    )
    .await;
    assert_eq!(init_st, 200);
    let mcp_sid = init_hdrs.get("mcp-session-id").cloned().unwrap();

    // Low-risk maple_list_workflows runs immediately
    let (lw_st, _, lw_json) = http_call_with_headers(
        daemon.port,
        "POST",
        "/mcp",
        Some(&daemon.token),
        &[("Mcp-Session-Id", &mcp_sid)],
        Some(json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": { "name": "maple_list_workflows", "arguments": {} }
        })),
    )
    .await;
    assert_eq!(lw_st, 200);
    assert_eq!(lw_json["result"]["isError"], false);
    assert!(lw_json["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("agent-governance"));

    // Medium-risk maple_launch_workflow requires human approval first
    let (ml_st, _, ml_json) = http_call_with_headers(
        daemon.port,
        "POST",
        "/mcp",
        Some(&daemon.token),
        &[("Mcp-Session-Id", &mcp_sid)],
        Some(json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "maple_launch_workflow",
                "arguments": {
                    "workflowId": "agent-governance",
                    "objective": "MCP-triggered governance audit",
                    "projectId": project_id,
                    "autoStart": false
                }
            }
        })),
    )
    .await;
    assert_eq!(ml_st, 200);
    let sc = &ml_json["result"]["structuredContent"];
    assert_eq!(sc["status"], "awaiting_approval");
    let inv_id = sc["invocation"]["id"].as_str().unwrap().to_string();
    let ask_id = sc["ask"]["askId"].as_str().unwrap().to_string();
    let fence = sc["ask"]["fenceToken"].as_u64().unwrap();

    // Approve via /api/asks/decide -> real workflow run is created
    let (dec_st, _) = http_call(
        daemon.port,
        "POST",
        "/api/asks/decide",
        Some(&daemon.token),
        Some(json!({
            "askId": ask_id,
            "fenceToken": fence,
            "action": "allow-once",
            "channel": "desktop"
        })),
    )
    .await;
    assert_eq!(dec_st, 200);

    let deadline = Instant::now() + Duration::from_secs(6);
    let mut final_status = String::new();
    let mut final_result = String::new();
    while Instant::now() < deadline {
        let (_, val) = http_call(
            daemon.port,
            "GET",
            &format!("/api/gateway/invocations/{inv_id}"),
            Some(&daemon.token),
            None,
        )
        .await;
        final_status = val["invocation"]["status"].as_str().unwrap_or("").to_string();
        if final_status == "completed" {
            final_result = val["invocation"]["resultText"]
                .as_str()
                .unwrap_or("")
                .to_string();
            break;
        }
        tokio::time::sleep(Duration::from_millis(80)).await;
    }
    assert_eq!(final_status, "completed");
    assert!(final_result.contains("MCP-triggered governance audit"));

    daemon.shutdown().await;
    let _ = fs::remove_dir_all(&root);
}
