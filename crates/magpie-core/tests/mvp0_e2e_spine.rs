use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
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
    let p = std::env::temp_dir().join(format!("magpie-mvp0-{label}-{nanos}"));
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
async fn mvp0_native_streamable_mcp_gateway_permissions_hud_and_mobile_mesh_approval_spine() {
    let root = tmp_dir("native-gateway");
    let pc_home = root.join("pc-deck");
    let pc_agents = root.join("pc-agents");
    let mobile_home = root.join("mobile-deck");
    let mobile_agents = root.join("mobile-agents");
    let workspace = root.join("workspace");
    let outside_file = root.join("outside-secret.txt");

    fs::create_dir_all(&pc_agents).unwrap();
    fs::create_dir_all(&mobile_agents).unwrap();
    fs::create_dir_all(&workspace).unwrap();
    fs::write(workspace.join("hello.txt"), "MapleOS native gateway ok\nline2").unwrap();
    fs::write(&outside_file, "outside boundary content").unwrap();

    // Boot PC Execution Host + Paired Remote/Mobile Control Client (100% self-contained, zero port 3333!)
    let pc = start_daemon(DaemonConfig {
        deck_home: pc_home.clone(),
        agents_home: pc_agents,
        http_port: 0,
        environment_id: "env_pc_host_01".to_string(),
        host_name: "DESKTOP-PC".to_string(),
    })
    .await
    .expect("start pc daemon");

    let mobile = start_daemon(DaemonConfig {
        deck_home: mobile_home.clone(),
        agents_home: mobile_agents,
        http_port: 0,
        environment_id: "env_mobile_ctrl_01".to_string(),
        host_name: "MOBILE-CLIENT".to_string(),
    })
    .await
    .expect("start mobile daemon");

    // 1. Pair mobile node with PC host via real Pinned-TLS + Ed25519 Mesh
    let (qr_st, qr_json) = http_call(
        pc.port,
        "POST",
        "/api/mesh/pair-qr",
        Some(&pc.token),
        Some(json!({ "includeLoopback": true })),
    )
    .await;
    assert_eq!(qr_st, 200);
    let pair_uri = qr_json["uri"].as_str().expect("pair uri");

    let (pair_st, pair_json) = http_call(
        mobile.port,
        "POST",
        "/api/mesh/pair",
        Some(&mobile.token),
        Some(json!({ "uri": pair_uri })),
    )
    .await;
    assert_eq!(pair_st, 200, "mesh pairing failed: {pair_json}");
    assert_eq!(pair_json["ok"], true);

    // 2. Configure 4-tier permission policy on PC: start at `readonly` with ceiling `execute`
    let (pol_st, pol_json) = http_call(
        pc.port,
        "POST",
        "/api/gateway/policy",
        Some(&pc.token),
        Some(json!({
            "enabled": true,
            "activeLevel": "readonly",
            "maxLevel": "execute",
            "allowInChatSwitch": true,
            "autoApproveLowRisk": true,
            "workspaceRoots": [workspace.to_string_lossy()]
        })),
    )
    .await;
    assert_eq!(pol_st, 200);
    assert_eq!(pol_json["policy"]["activeLevel"], "readonly");
    assert_eq!(pol_json["policy"]["maxLevel"], "execute");

    // 3. External Agent connects via native Streamable HTTP `POST /mcp`
    let (unauth_mcp_st, _) = http_call(
        pc.port,
        "POST",
        "/mcp",
        None,
        Some(json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} })),
    )
    .await;
    assert_eq!(unauth_mcp_st, 401, "unauthenticated /mcp must be rejected");

    let (init_st, init_hdrs, init_json) = http_call_with_headers(
        pc.port,
        "POST",
        "/mcp",
        Some(&pc.token),
        &[],
        Some(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-03-26",
                "clientInfo": { "name": "external-claude-agent", "version": "1.0.0" }
            }
        })),
    )
    .await;
    assert_eq!(init_st, 200);
    let mcp_sid = init_hdrs
        .get("mcp-session-id")
        .cloned()
        .expect("Mcp-Session-Id header returned");
    assert_eq!(init_json["result"]["serverInfo"]["name"], "maple-os-gateway");

    // 4. Verify 4-tier permission filtering at `readonly`: write & exec tools hidden and blocked
    let (tl_st, _, tl_json) = http_call_with_headers(
        pc.port,
        "POST",
        "/mcp",
        Some(&pc.token),
        &[("Mcp-Session-Id", &mcp_sid)],
        Some(json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {} })),
    )
    .await;
    assert_eq!(tl_st, 200);
    let ro_tools = tl_json["result"]["tools"].as_array().unwrap();
    assert!(ro_tools.iter().any(|t| t["name"] == "maple_read_file"));
    assert!(!ro_tools.iter().any(|t| t["name"] == "maple_write_file"));
    assert!(!ro_tools.iter().any(|t| t["name"] == "maple_run_command"));

    let (_, _, denied_write_json) = http_call_with_headers(
        pc.port,
        "POST",
        "/mcp",
        Some(&pc.token),
        &[("Mcp-Session-Id", &mcp_sid)],
        Some(json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "maple_write_file",
                "arguments": { "path": "blocked.txt", "content": "nope" }
            }
        })),
    )
    .await;
    assert_eq!(denied_write_json["result"]["isError"], true);
    assert_eq!(
        denied_write_json["result"]["structuredContent"]["code"],
        "PERMISSION_DENIED"
    );
    assert!(!workspace.join("blocked.txt").exists());

    // Attempting to escalate beyond `maxLevel: execute` to `full` is rejected
    let (_, _, ceil_json) = http_call_with_headers(
        pc.port,
        "POST",
        "/mcp",
        Some(&pc.token),
        &[("Mcp-Session-Id", &mcp_sid)],
        Some(json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "maple_permission",
                "arguments": { "action": "set", "level": "full", "reason": "try exceed" }
            }
        })),
    )
    .await;
    assert_eq!(ceil_json["result"]["isError"], true);
    assert_eq!(
        ceil_json["result"]["structuredContent"]["code"],
        "PERMISSION_CEILING_EXCEEDED"
    );

    // 5. Workspace boundary guard blocks escaping outside workspaceRoots & daemon.token
    let (_, _, escape_json) = http_call_with_headers(
        pc.port,
        "POST",
        "/mcp",
        Some(&pc.token),
        &[("Mcp-Session-Id", &mcp_sid)],
        Some(json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": {
                "name": "maple_read_file",
                "arguments": { "path": outside_file.to_string_lossy() }
            }
        })),
    )
    .await;
    assert_eq!(escape_json["result"]["isError"], true);
    assert_eq!(
        escape_json["result"]["structuredContent"]["code"],
        "WORKSPACE_BOUNDARY_DENIED"
    );

    // 6. Raise host activeLevel to `execute` (within ceiling) and create managed PC session
    let (up_st, up_json) = http_call(
        pc.port,
        "POST",
        "/api/gateway/policy",
        Some(&pc.token),
        Some(json!({ "activeLevel": "execute" })),
    )
    .await;
    assert_eq!(up_st, 200);
    assert_eq!(up_json["policy"]["activeLevel"], "execute");

    let (cs_st, cs_json) = http_call(
        pc.port,
        "POST",
        "/api/sessions/create",
        Some(&pc.token),
        Some(json!({
            "title": "MVP-0 Native Gateway Spine",
            "runtime": "llm",
            "projectPath": workspace.to_string_lossy()
        })),
    )
    .await;
    assert_eq!(cs_st, 200);
    let session_id = cs_json["session"]["id"].as_str().unwrap().to_string();

    // 7. Low-risk native `maple_read_file` via `/mcp` runs immediately & logs to session transcript
    let (rd_st, _, rd_json) = http_call_with_headers(
        pc.port,
        "POST",
        "/mcp",
        Some(&pc.token),
        &[("Mcp-Session-Id", &mcp_sid)],
        Some(json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "tools/call",
            "params": {
                "name": "maple_read_file",
                "arguments": { "path": "hello.txt", "_sessionId": session_id }
            }
        })),
    )
    .await;
    assert_eq!(rd_st, 200);
    assert_eq!(rd_json["result"]["isError"], false);
    assert!(
        rd_json["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("MapleOS native gateway ok")
    );

    // 8. Medium-risk `maple_write_file` via `/mcp` -> gated by ApprovalAsk, file NOT written yet
    let target_file = workspace.join("approved-output.txt");
    assert!(!target_file.exists());
    let (wr_st, _, wr_json) = http_call_with_headers(
        pc.port,
        "POST",
        "/mcp",
        Some(&pc.token),
        &[("Mcp-Session-Id", &mcp_sid)],
        Some(json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "tools/call",
            "params": {
                "name": "maple_write_file",
                "arguments": {
                    "path": "approved-output.txt",
                    "content": "written-after-mobile-approval",
                    "_sessionId": session_id
                }
            }
        })),
    )
    .await;
    assert_eq!(wr_st, 200);
    assert_eq!(wr_json["result"]["isError"], false);
    let wr_sc = &wr_json["result"]["structuredContent"];
    assert_eq!(wr_sc["status"], "awaiting_approval");
    assert_eq!(wr_sc["requiresApproval"], true);
    let wr_inv_id = wr_sc["invocation"]["id"].as_str().unwrap().to_string();
    let wr_ask_id = wr_sc["ask"]["askId"].as_str().unwrap().to_string();
    let wr_fence = wr_sc["ask"]["fenceToken"].as_u64().unwrap();
    assert!(wr_ask_id.starts_with("gwtool_"));
    assert!(!target_file.exists(), "file must NOT be written before approval");

    // Verify PC HUD shows pending ask & waiting session
    let (_, hud_json) =
        http_call(pc.port, "GET", "/api/hud-snapshot?period=24h", Some(&pc.token), None).await;
    assert!(hud_json["asks"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a["askId"] == wr_ask_id));
    let pc_sess = hud_json["state"]["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == session_id)
        .expect("managed session visible in PC HUD");
    assert_eq!(pc_sess["phase"], "waiting");

    // Verify paired Mobile node receives both managed session and pending ask over Pinned-TLS WSS
    let deadline = Instant::now() + Duration::from_secs(6);
    let mut mobile_synced = false;
    while Instant::now() < deadline {
        let (_, m_hud) = http_call(
            mobile.port,
            "GET",
            "/api/hud-snapshot?period=24h",
            Some(&mobile.token),
            None,
        )
        .await;
        let has_ask = m_hud["asks"]
            .as_array()
            .is_some_and(|arr| arr.iter().any(|a| a["askId"] == wr_ask_id));
        let has_sess = m_hud["state"]["sessions"]
            .as_array()
            .is_some_and(|arr| arr.iter().any(|s| s["id"] == session_id));
        if has_ask && has_sess {
            mobile_synced = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(mobile_synced, "Mobile Mesh peer failed to sync PC session + gwtool ask");

    // Mobile approves over WSS -> PC executes real file write -> external MCP agent polls result
    let (dec_st, dec_json) = http_call(
        mobile.port,
        "POST",
        "/api/asks/decide",
        Some(&mobile.token),
        Some(json!({
            "askId": wr_ask_id,
            "fenceToken": wr_fence,
            "action": "allow-once",
            "channel": "mobile"
        })),
    )
    .await;
    assert_eq!(dec_st, 200, "mobile decide failed: {dec_json}");

    let exec_deadline = Instant::now() + Duration::from_secs(6);
    let mut completed_via_mcp = false;
    while Instant::now() < exec_deadline {
        let (_, _, poll_json) = http_call_with_headers(
            pc.port,
            "POST",
            "/mcp",
            Some(&pc.token),
            &[("Mcp-Session-Id", &mcp_sid)],
            Some(json!({
                "jsonrpc": "2.0",
                "id": 8,
                "method": "tools/call",
                "params": {
                    "name": "maple_get_invocation",
                    "arguments": { "invocationId": wr_inv_id }
                }
            })),
        )
        .await;
        if let Some(txt) = poll_json["result"]["content"][0]["text"].as_str() {
            if let Ok(parsed) = serde_json::from_str::<Value>(txt) {
                if parsed["status"] == "completed" {
                    completed_via_mcp = true;
                    break;
                }
            }
        }
        tokio::time::sleep(Duration::from_millis(80)).await;
    }
    assert!(completed_via_mcp, "MCP polling did not observe completed file write");
    assert_eq!(
        fs::read_to_string(&target_file).expect("file written on disk"),
        "written-after-mobile-approval"
    );

    // 9. High-risk `maple_run_command` (contains `.env` -> High risk) -> Wearable 403 -> Mobile biometric approve -> real command executes
    let (cmd_st, cmd_json) = http_call(
        pc.port,
        "POST",
        "/api/gateway/call",
        Some(&pc.token),
        Some(json!({
            "toolName": "maple_run_command",
            "arguments": { "command": "echo maple_env_check_.env_ok" },
            "sessionId": session_id
        })),
    )
    .await;
    assert_eq!(cmd_st, 200);
    assert_eq!(cmd_json["status"], "awaiting_approval");
    assert_eq!(cmd_json["ask"]["riskLevel"], "high");
    let cmd_inv_id = cmd_json["invocation"]["id"].as_str().unwrap().to_string();
    let cmd_ask_id = cmd_json["ask"]["askId"].as_str().unwrap().to_string();
    let cmd_fence = cmd_json["ask"]["fenceToken"].as_u64().unwrap();
    assert!(cmd_fence > wr_fence);

    // Wearable cannot approve rk >= 2
    let (wear_st, wear_json) = http_call(
        pc.port,
        "POST",
        "/api/wearable/decide",
        Some(&pc.token),
        Some(json!({
            "askId": cmd_ask_id,
            "fenceToken": cmd_fence,
            "replyText": "allow"
        })),
    )
    .await;
    assert_eq!(wear_st, 403);
    assert_eq!(wear_json["code"], "HIGH_RISK_CIRCUIT_BREAKER");

    // Wait for mobile to see the high-risk ask then approve with biometricVerified: true
    let hi_deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < hi_deadline {
        let (_, m_hud) = http_call(
            mobile.port,
            "GET",
            "/api/hud-snapshot?period=24h",
            Some(&mobile.token),
            None,
        )
        .await;
        if m_hud["asks"]
            .as_array()
            .is_some_and(|arr| arr.iter().any(|a| a["askId"] == cmd_ask_id))
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(80)).await;
    }

    let (m_hi_st, m_hi_json) = http_call(
        mobile.port,
        "POST",
        "/api/asks/decide",
        Some(&mobile.token),
        Some(json!({
            "askId": cmd_ask_id,
            "fenceToken": cmd_fence,
            "action": "allow-once",
            "channel": "mobile",
            "biometricVerified": true
        })),
    )
    .await;
    assert_eq!(m_hi_st, 200, "mobile biometric approval failed: {m_hi_json}");

    let cmd_done_deadline = Instant::now() + Duration::from_secs(6);
    let mut cmd_final = Value::Null;
    while Instant::now() < cmd_done_deadline {
        let (st, val) = http_call(
            pc.port,
            "GET",
            &format!("/api/gateway/invocations/{cmd_inv_id}"),
            Some(&pc.token),
            None,
        )
        .await;
        if st == 200 && val["invocation"]["status"] == "completed" {
            cmd_final = val["invocation"].clone();
            break;
        }
        tokio::time::sleep(Duration::from_millis(80)).await;
    }
    assert_eq!(cmd_final["status"], "completed", "command did not complete: {cmd_final}");
    assert!(
        cmd_final["resultText"]
            .as_str()
            .unwrap_or("")
            .contains("maple_env_check_.env_ok")
    );

    // Stale fenceToken replay must return 409
    let (replay_st, _) = http_call(
        pc.port,
        "POST",
        "/api/asks/decide",
        Some(&pc.token),
        Some(json!({
            "askId": cmd_ask_id,
            "fenceToken": cmd_fence,
            "action": "allow-once",
            "channel": "desktop"
        })),
    )
    .await;
    assert_eq!(replay_st, 409);

    // 10. Deny path: denied write NEVER creates file on disk
    let denied_file = workspace.join("never-created.txt");
    let (dn_req_st, dn_req_json) = http_call(
        pc.port,
        "POST",
        "/api/gateway/call",
        Some(&pc.token),
        Some(json!({
            "toolName": "maple_write_file",
            "arguments": { "path": "never-created.txt", "content": "must not exist" },
            "sessionId": session_id
        })),
    )
    .await;
    assert_eq!(dn_req_st, 200);
    let dn_inv_id = dn_req_json["invocation"]["id"].as_str().unwrap().to_string();
    let dn_ask_id = dn_req_json["ask"]["askId"].as_str().unwrap().to_string();
    let dn_fence = dn_req_json["ask"]["fenceToken"].as_u64().unwrap();

    let (dn_dec_st, _) = http_call(
        pc.port,
        "POST",
        "/api/asks/decide",
        Some(&pc.token),
        Some(json!({
            "askId": dn_ask_id,
            "fenceToken": dn_fence,
            "action": "deny",
            "channel": "desktop",
            "answerText": "Rejected"
        })),
    )
    .await;
    assert_eq!(dn_dec_st, 200);

    let dn_deadline = Instant::now() + Duration::from_secs(4);
    let mut dn_status = String::new();
    while Instant::now() < dn_deadline {
        let (_, val) = http_call(
            pc.port,
            "GET",
            &format!("/api/gateway/invocations/{dn_inv_id}"),
            Some(&pc.token),
            None,
        )
        .await;
        dn_status = val["invocation"]["status"].as_str().unwrap_or("").to_string();
        if dn_status == "denied" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(60)).await;
    }
    assert_eq!(dn_status, "denied");
    assert!(!denied_file.exists(), "denied write must never touch disk");

    // 11. Close MCP session cleanly via DELETE /mcp
    let (del_st, _, del_json) = http_call_with_headers(
        pc.port,
        "DELETE",
        "/mcp",
        Some(&pc.token),
        &[("Mcp-Session-Id", &mcp_sid)],
        None,
    )
    .await;
    assert_eq!(del_st, 200);
    assert_eq!(del_json["removed"], true);

    mobile.shutdown().await;
    pc.shutdown().await;
    let _ = fs::remove_dir_all(&root);
}
