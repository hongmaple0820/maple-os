use std::fs;
use std::path::PathBuf;

use magpie_core::server::{start_daemon, DaemonConfig};
use serde_json::{json, Value};

fn tmp_dir(label: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "maple-mvp3-gw-{label}-{}",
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

#[tokio::test]
async fn mvp3_scale_workflow_evidence_gates_and_scoped_mcp_gateway_governance_e2e() {
    let root = tmp_dir("e2e");
    let home = root.join("deck-home");
    let allowed_ws = root.join("allowed-ws");
    let forbidden_ws = root.join("forbidden-ws");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&allowed_ws).unwrap();
    fs::create_dir_all(&forbidden_ws).unwrap();
    fs::write(allowed_ws.join("notes.txt"), "MapleOS MVP-3 allowed workspace content\n").unwrap();
    fs::write(forbidden_ws.join("secret.txt"), "TOP SECRET OUTSIDE BOUNDARY\n").unwrap();

    let mut cfg = DaemonConfig::from_env(Some(0), Some(home.clone()));
    cfg.agents_home = home.clone();
    let daemon = start_daemon(cfg).await.expect("start daemon");
    let base = format!("http://127.0.0.1:{}", daemon.port);
    let admin_auth = format!("Bearer {}", daemon.token);
    let http = reqwest::Client::new();

    // Ensure host gateway policy allows up to Execute so scoped client clamping is genuinely tested
    let (st_pol, _) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/gateway/policy"),
        &admin_auth,
        Some(json!({
            "enabled": true,
            "maxLevel": "execute",
            "activeLevel": "execute",
            "autoApproveLowRisk": true,
            "allowInChatSwitch": true
        })),
    )
    .await;
    assert_eq!(st_pol, 200);

    // =========================================================================
    // PART A: SCALE Multi-Stage Workflow Persistence & Evidence Gate Enforcement
    // =========================================================================

    // 1. Launch built-in `personal-task` workflow (has compact required gates list)
    let (st_launch, launch_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/workflows/launch"),
        &admin_auth,
        Some(json!({
            "workflowId": "personal-task",
            "objective": "Verify MVP-3 persisted workflow run and SCALE gate enforcement",
            "autoStart": false,
            "runScaleGateCheck": false
        })),
    )
    .await;
    assert_eq!(st_launch, 200, "launch failed: {launch_res}");
    let run_id = launch_res["snapshot"]["run"]["id"]
        .as_str()
        .expect("run id")
        .to_string();
    let required_gates: Vec<String> = launch_res["workflow"]["governanceGates"]
        .as_array()
        .expect("governanceGates")
        .iter()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect();
    assert!(!required_gates.is_empty());

    // 2. Verify run appears in GET /api/workflows/runs and GET /api/workflows/runs/{run_id}
    let (st_runs, runs_res) = http_json(
        &http,
        reqwest::Method::GET,
        format!("{base}/api/workflows/runs"),
        &admin_auth,
        None,
    )
    .await;
    assert_eq!(st_runs, 200);
    assert!(runs_res["runs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["runId"] == run_id));

    let (st_get, get_res) = http_json(
        &http,
        reqwest::Method::GET,
        format!("{base}/api/workflows/runs/{run_id}"),
        &admin_auth,
        None,
    )
    .await;
    assert_eq!(st_get, 200);
    assert_eq!(get_res["verification"]["allPassed"], false);
    assert_eq!(
        get_res["verification"]["missingGates"].as_array().unwrap().len(),
        required_gates.len()
    );

    // 3. Attempting to complete before required gates pass MUST fail with 412 EVIDENCE_GATE_BLOCKED
    let (st_adv_blocked, adv_blocked) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/workflows/runs/{run_id}/advance"),
        &admin_auth,
        Some(json!({ "targetStatus": "completed" })),
    )
    .await;
    assert_eq!(st_adv_blocked, 412);
    assert_eq!(adv_blocked["code"], "EVIDENCE_GATE_BLOCKED");

    // 4. Create a scoped external Agent MCP client restricted to `coding` profile + `workspace_write` + `allowed_ws`
    let (st_cli, cli_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/gateway/clients"),
        &admin_auth,
        Some(json!({
            "name": "External Coding Agent",
            "maxLevel": "workspace_write",
            "activeLevel": "execute",
            "toolProfile": "coding",
            "allowedWorkspaces": [allowed_ws.to_string_lossy()],
            "disabledTools": ["maple_write_file"]
        })),
    )
    .await;
    assert_eq!(st_cli, 200, "create client failed: {cli_res}");
    assert_eq!(cli_res["client"]["activeLevel"], "workspace_write", "activeLevel must clamp to maxLevel");
    let client_id = cli_res["client"]["clientId"].as_str().unwrap().to_string();
    let scoped_tok = cli_res["bearerToken"].as_str().unwrap().to_string();
    assert!(scoped_tok.starts_with("maple_gw_"));
    let scoped_auth = format!("Bearer {scoped_tok}");

    // Ensure plaintext bearerToken is NOT exposed in GET /api/gateway/clients
    let (st_list_cli, list_cli) = http_json(
        &http,
        reqwest::Method::GET,
        format!("{base}/api/gateway/clients"),
        &admin_auth,
        None,
    )
    .await;
    assert_eq!(st_list_cli, 200);
    assert!(!list_cli.to_string().contains(&scoped_tok));

    // =========================================================================
    // PART B: External Scoped Token Enforcement on /api/* vs /mcp
    // =========================================================================

    // 5. Scoped token MUST be forbidden on /api/* admin endpoints
    let (st_api_deny, api_deny) = http_json(
        &http,
        reqwest::Method::GET,
        format!("{base}/api/workflows/runs"),
        &scoped_auth,
        None,
    )
    .await;
    assert_eq!(st_api_deny, 403);
    assert_eq!(api_deny["code"], "SCOPED_TOKEN_MCP_ONLY");

    // 6. Scoped token on POST /mcp `tools/list` sees only coding+workspace_write tools minus disabled maple_write_file
    let (st_tools, tools_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/mcp"),
        &scoped_auth,
        Some(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {} })),
    )
    .await;
    assert_eq!(st_tools, 200);
    let tool_names: Vec<String> = tools_res["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["name"].as_str().map(str::to_string))
        .collect();
    assert!(tool_names.contains(&"maple_read_file".to_string()));
    assert!(tool_names.contains(&"maple_workflow_list".to_string()));
    assert!(tool_names.contains(&"maple_workflow_verify_gates".to_string()));
    assert!(tool_names.contains(&"maple_workflow_record_evidence".to_string()));
    assert!(!tool_names.contains(&"maple_write_file".to_string()), "disabled tool must be hidden");
    assert!(!tool_names.contains(&"maple_run_command".to_string()), "execute tool must be hidden");
    assert!(!tool_names.contains(&"maple_dispatch_device_task".to_string()), "out-of-profile tool must be hidden");

    // 7. Workspace boundary check: allowed_ws succeeds, forbidden_ws blocked
    let (st_read_ok, read_ok) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/mcp"),
        &scoped_auth,
        Some(json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "maple_read_file",
                "arguments": { "path": allowed_ws.join("notes.txt").to_string_lossy() }
            }
        })),
    )
    .await;
    assert_eq!(st_read_ok, 200);
    assert_eq!(read_ok["result"]["isError"], false);
    assert!(read_ok["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("MapleOS MVP-3 allowed workspace content"));

    let (st_read_bad, read_bad) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/mcp"),
        &scoped_auth,
        Some(json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "maple_read_file",
                "arguments": { "path": forbidden_ws.join("secret.txt").to_string_lossy() }
            }
        })),
    )
    .await;
    assert_eq!(st_read_bad, 200);
    assert_eq!(read_bad["result"]["isError"], true);
    assert_eq!(read_bad["result"]["structuredContent"]["code"], "WORKSPACE_BOUNDARY_DENIED");

    // 8. Disabled tool & host permission mutation blocked for scoped client
    let (_, write_deny) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/mcp"),
        &scoped_auth,
        Some(json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "maple_write_file",
                "arguments": { "path": allowed_ws.join("x.txt").to_string_lossy(), "content": "nope" }
            }
        })),
    )
    .await;
    assert_eq!(write_deny["result"]["isError"], true);
    assert_eq!(write_deny["result"]["structuredContent"]["code"], "TOOL_DISABLED_FOR_CLIENT");

    let (_, perm_deny) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/mcp"),
        &scoped_auth,
        Some(json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": {
                "name": "maple_permission",
                "arguments": { "action": "set", "level": "full" }
            }
        })),
    )
    .await;
    assert_eq!(perm_deny["result"]["isError"], true);
    assert_eq!(perm_deny["result"]["structuredContent"]["code"], "PERMISSION_SWITCH_DISABLED");

    // 9. Use MCP workflow governance tools via scoped client to fail then recover required gates
    let first_gate = required_gates[0].clone();
    let (_, rec_fail) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/mcp"),
        &scoped_auth,
        Some(json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "tools/call",
            "params": {
                "name": "maple_workflow_record_evidence",
                "arguments": {
                    "runId": run_id,
                    "gate": first_gate,
                    "passed": false,
                    "summary": "Initial check failed"
                }
            }
        })),
    )
    .await;
    assert_eq!(rec_fail["result"]["isError"], false);

    // Record passing evidence for EVERY required gate (recovering `first_gate`)
    for (idx, gate) in required_gates.iter().enumerate() {
        let (_, rec_ok) = http_json(
            &http,
            reqwest::Method::POST,
            format!("{base}/mcp"),
            &scoped_auth,
            Some(json!({
                "jsonrpc": "2.0",
                "id": 10 + idx,
                "method": "tools/call",
                "params": {
                    "name": "maple_workflow_record_evidence",
                    "arguments": {
                        "runId": run_id,
                        "gate": gate,
                        "passed": true,
                        "summary": format!("Verified {gate} via MVP-3 MCP")
                    }
                }
            })),
        )
        .await;
        assert_eq!(rec_ok["result"]["isError"], false);
    }

    // Verify gates via MCP tool `maple_workflow_verify_gates`
    let (_, ver_mcp) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/mcp"),
        &scoped_auth,
        Some(json!({
            "jsonrpc": "2.0",
            "id": 99,
            "method": "tools/call",
            "params": {
                "name": "maple_workflow_verify_gates",
                "arguments": { "runId": run_id }
            }
        })),
    )
    .await;
    assert_eq!(ver_mcp["result"]["isError"], false);
    let ver_text = ver_mcp["result"]["content"][0]["text"].as_str().unwrap();
    let ver_parsed: Value = serde_json::from_str(ver_text).unwrap();
    assert_eq!(ver_parsed["verification"]["allPassed"], true);

    // 10. Now advancing the workflow run to `completed` MUST succeed and persist acceptance evidence
    let (st_adv_ok, adv_ok) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/workflows/runs/{run_id}/advance"),
        &admin_auth,
        Some(json!({ "targetStatus": "completed", "note": "MVP-3 gate acceptance" })),
    )
    .await;
    assert_eq!(st_adv_ok, 200, "advance should pass: {adv_ok}");
    assert_eq!(adv_ok["run"]["status"], "completed");
    assert_eq!(adv_ok["acceptanceEvidence"]["gate"], "workflow:acceptance-verified");

    // 11. Revoke client -> old token rejected (401 TOKEN_REVOKED); Rotate -> old fails, new works
    let (st_rev, _) = http_json(
        &http,
        reqwest::Method::PATCH,
        format!("{base}/api/gateway/clients/{client_id}"),
        &admin_auth,
        Some(json!({ "revoked": true })),
    )
    .await;
    assert_eq!(st_rev, 200);

    let (st_rev_call, rev_call) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/mcp"),
        &scoped_auth,
        Some(json!({ "jsonrpc": "2.0", "id": 100, "method": "ping", "params": {} })),
    )
    .await;
    assert_eq!(st_rev_call, 401);
    assert_eq!(rev_call["code"], "TOKEN_REVOKED");

    let (st_rot, rot_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/gateway/clients/{client_id}/rotate"),
        &admin_auth,
        None,
    )
    .await;
    assert_eq!(st_rot, 200);
    let new_tok = rot_res["bearerToken"].as_str().unwrap().to_string();
    assert_ne!(new_tok, scoped_tok);
    let new_auth = format!("Bearer {new_tok}");

    let (st_old_after_rot, _) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/mcp"),
        &scoped_auth,
        Some(json!({ "jsonrpc": "2.0", "id": 101, "method": "ping", "params": {} })),
    )
    .await;
    assert_eq!(st_old_after_rot, 401);

    let (st_new_ping, _) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/mcp"),
        &new_auth,
        Some(json!({ "jsonrpc": "2.0", "id": 102, "method": "ping", "params": {} })),
    )
    .await;
    assert_eq!(st_new_ping, 200);

    daemon.shutdown().await;
    let _ = fs::remove_dir_all(&root);
}
