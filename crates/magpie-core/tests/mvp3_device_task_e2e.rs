use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use magpie_contracts::approvals::{
    ApprovalAsk, DecisionAction, DecisionChannel, DecisionError,
};
use magpie_core::server::{start_daemon, DaemonConfig};
use magpie_mesh::{
    DeviceTaskRpcOutcome, MeshDelegate, MeshNode, NodeSnapshotPayload, PromptRpcOutcome,
};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

fn tmp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let p = std::env::temp_dir().join(format!("magpie-mvp3-dt-{label}-{nanos}"));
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

/// Simulates a paired Android Companion node implementing SafetyGate + Accessibility + NotificationListener.
struct SimulatedAndroidCompanionDelegate {
    env_id: String,
    host_label: String,
    user_approves_mutating: Mutex<bool>,
    recorded_actions: Mutex<Vec<(String, Value)>>,
}

impl SimulatedAndroidCompanionDelegate {
    fn new(env_id: &str, host_label: &str) -> Self {
        Self {
            env_id: env_id.to_string(),
            host_label: host_label.to_string(),
            user_approves_mutating: Mutex::new(true),
            recorded_actions: Mutex::new(Vec::new()),
        }
    }

    fn is_sensitive_pkg(pkg: &str) -> bool {
        let lower = pkg.to_ascii_lowercase();
        ["alipay", "bank", "wallet", "1password", "settings"]
            .iter()
            .any(|p| lower.contains(p))
    }
}

impl MeshDelegate for SimulatedAndroidCompanionDelegate {
    fn local_snapshot(&self) -> NodeSnapshotPayload {
        NodeSnapshotPayload {
            environment_id: self.env_id.clone(),
            host_label: self.host_label.clone(),
            at: 1000,
            authority_role: "android-companion".to_string(),
            ..Default::default()
        }
    }

    fn handle_remote_decide(
        &self,
        ask_id: String,
        _fence_token: u64,
        _action: DecisionAction,
        _channel: DecisionChannel,
        _answer_text: Option<String>,
        _biometric_verified: bool,
    ) -> Result<ApprovalAsk, DecisionError> {
        Err(DecisionError::AskNotFound { ask_id })
    }

    fn handle_remote_prompt(&self, _session_id: String, _text: String) -> PromptRpcOutcome {
        PromptRpcOutcome {
            ok: false,
            state: "refused".to_string(),
            message_id: None,
            reason: Some("android companion has no local CLI session".to_string()),
        }
    }

    fn on_peer_update(&self, _env_id: &str) {}

    fn handle_remote_device_task(
        &self,
        _peer_env_id: String,
        request_id: String,
        action: String,
        params: Value,
        _summary: String,
    ) -> DeviceTaskRpcOutcome {
        self.recorded_actions
            .lock()
            .unwrap()
            .push((action.clone(), params.clone()));

        match action.as_str() {
            "capture_ui_tree" => DeviceTaskRpcOutcome {
                request_id,
                ok: true,
                status: "completed".to_string(),
                code: Some("OK".to_string()),
                result: Some(json!({
                    "ok": true,
                    "packageName": "com.example.notes",
                    "count": 2,
                    "redactedPasswordFields": 1,
                    "nodes": [
                        { "index": 0, "text": "Meeting Notes", "clickable": true },
                        { "index": 1, "text": "[REDACTED_PASSWORD]", "isPassword": true }
                    ]
                })),
                error: None,
            },
            "get_notifications" => DeviceTaskRpcOutcome {
                request_id,
                ok: true,
                status: "completed".to_string(),
                code: Some("OK".to_string()),
                result: Some(json!({
                    "notifications": [
                        {
                            "id": "n1",
                            "packageName": "com.example.chat",
                            "title": "Security Alert",
                            "text": "Your verification code is ••••••"
                        }
                    ]
                })),
                error: None,
            },
            "launch_app" => {
                let pkg = params
                    .get("packageName")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if Self::is_sensitive_pkg(pkg) {
                    return DeviceTaskRpcOutcome {
                        request_id,
                        ok: false,
                        status: "denied".to_string(),
                        code: Some("SENSITIVE_PACKAGE_BLOCKED".to_string()),
                        result: None,
                        error: Some(format!(
                            "Target package `{pkg}` is protected by Android SafetyGate denylist"
                        )),
                    };
                }
                if !*self.user_approves_mutating.lock().unwrap() {
                    return DeviceTaskRpcOutcome {
                        request_id,
                        ok: false,
                        status: "denied".to_string(),
                        code: Some("USER_DENIED".to_string()),
                        result: None,
                        error: Some("User tapped Deny on Android Companion SafetyGate".to_string()),
                    };
                }
                DeviceTaskRpcOutcome {
                    request_id,
                    ok: true,
                    status: "completed".to_string(),
                    code: Some("OK".to_string()),
                    result: Some(json!({ "ok": true, "packageName": pkg, "launched": true })),
                    error: None,
                }
            }
            other => DeviceTaskRpcOutcome {
                request_id,
                ok: false,
                status: "unsupported".to_string(),
                code: Some("UNSUPPORTED_ACTION".to_string()),
                result: None,
                error: Some(format!("Unknown action `{other}`")),
            },
        }
    }
}

#[tokio::test]
async fn mvp3_pc_and_mcp_dispatch_controlled_device_tasks_to_paired_android_companion() {
    let root = tmp_dir("e2e");
    let pc_home = root.join("pc-deck");
    let pc_agents = root.join("pc-agents");
    let android_home = root.join("android-companion");
    fs::create_dir_all(&pc_agents).unwrap();
    fs::create_dir_all(&android_home).unwrap();

    // 1. Start PC MapleOS daemon
    let pc = start_daemon(DaemonConfig {
        deck_home: pc_home,
        agents_home: pc_agents,
        http_port: 0,
        environment_id: "env_pc_mvp3".to_string(),
        host_name: "PC-WORKSTATION".to_string(),
    })
    .await
    .expect("start pc daemon");

    // 2. Start paired Android Companion Mesh node (connects inbound to PC, matching real Flutter mobile)
    let android_env = "env_android_pixel9";
    let android_delegate = Arc::new(SimulatedAndroidCompanionDelegate::new(
        android_env,
        "Pixel-9-Companion",
    ));
    let android_mesh = MeshNode::start(
        &android_home,
        android_env.to_string(),
        "Pixel-9-Companion".to_string(),
        0,
        Vec::new(),
        android_delegate.clone(),
    )
    .await
    .expect("start android mesh");

    // Generate PC pairing QR and pair Android -> PC over Pinned-TLS WSS
    let (qr_st, qr_json) = http_call(
        pc.port,
        "POST",
        "/api/mesh/pair-qr",
        Some(&pc.token),
        Some(json!({ "includeLoopback": true })),
    )
    .await;
    assert_eq!(qr_st, 200);
    let pair_uri = qr_json["uri"].as_str().unwrap();

    android_mesh
        .pair_with_uri(pair_uri)
        .await
        .expect("android pair with pc");

    // Wait until PC sees Android peer as connected
    let connect_deadline = Instant::now() + Duration::from_secs(5);
    let mut connected = false;
    while Instant::now() < connect_deadline {
        let (_, st_json) = http_call(pc.port, "GET", "/api/mesh/status", Some(&pc.token), None).await;
        connected = st_json["peers"].as_array().is_some_and(|arr| {
            arr.iter()
                .any(|p| p["peer"]["environmentId"] == android_env && p["connected"] == true)
        });
        if connected {
            break;
        }
        tokio::time::sleep(Duration::from_millis(60)).await;
    }
    assert!(connected, "PC daemon did not register connected Android peer");

    // 3. Direct PC REST API: capture safe UI tree on Android (no ADB!)
    let (ui_st, ui_json) = http_call(
        pc.port,
        "POST",
        &format!("/api/mesh/peers/{android_env}/device-task"),
        Some(&pc.token),
        Some(json!({
            "action": "capture_ui_tree",
            "params": { "maxNodes": 40, "maxDepth": 6 },
            "summary": "Inspect foreground app UI tree"
        })),
    )
    .await;
    assert_eq!(ui_st, 200, "capture_ui_tree failed: {ui_json}");
    assert_eq!(ui_json["ok"], true);
    assert_eq!(ui_json["outcome"]["status"], "completed");
    assert_eq!(ui_json["outcome"]["result"]["packageName"], "com.example.notes");
    assert_eq!(ui_json["outcome"]["result"]["redactedPasswordFields"], 1);

    // 4. Direct PC REST API: read redacted notifications from Android
    let (nt_st, nt_json) = http_call(
        pc.port,
        "POST",
        &format!("/api/mesh/peers/{android_env}/device-task"),
        Some(&pc.token),
        Some(json!({
            "action": "get_notifications",
            "params": { "limit": 10 }
        })),
    )
    .await;
    assert_eq!(nt_st, 200);
    assert_eq!(nt_json["ok"], true);
    assert!(nt_json["outcome"]["result"]["notifications"][0]["text"]
        .as_str()
        .unwrap()
        .contains("••••••"));

    // 5. SafetyGate sensitive package blocklist: Alipay launch is denied on Android
    let (blk_st, blk_json) = http_call(
        pc.port,
        "POST",
        &format!("/api/mesh/peers/{android_env}/device-task"),
        Some(&pc.token),
        Some(json!({
            "action": "launch_app",
            "params": { "packageName": "com.eg.android.AlipayGphone" },
            "summary": "Attempt launch Alipay"
        })),
    )
    .await;
    assert_eq!(blk_st, 200);
    assert_eq!(blk_json["ok"], false);
    assert_eq!(blk_json["outcome"]["status"], "denied");
    assert_eq!(blk_json["outcome"]["code"], "SENSITIVE_PACKAGE_BLOCKED");

    // 6. External Agent via POST /mcp calls `maple_dispatch_device_task` (launch_app -> High risk!)
    let (pol_st, _) = http_call(
        pc.port,
        "POST",
        "/api/gateway/policy",
        Some(&pc.token),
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
        pc.port,
        "POST",
        "/mcp",
        Some(&pc.token),
        &[],
        Some(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "clientInfo": { "name": "external-mobile-orchestrator", "version": "1.0" } }
        })),
    )
    .await;
    assert_eq!(init_st, 200);
    let mcp_sid = init_hdrs.get("mcp-session-id").cloned().unwrap();

    let (call_st, _, call_json) = http_call_with_headers(
        pc.port,
        "POST",
        "/mcp",
        Some(&pc.token),
        &[("Mcp-Session-Id", &mcp_sid)],
        Some(json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "maple_dispatch_device_task",
                "arguments": {
                    "targetEnvId": android_env,
                    "action": "launch_app",
                    "params": { "packageName": "com.example.notes" },
                    "summary": "Open Notes app on Pixel 9"
                }
            }
        })),
    )
    .await;
    assert_eq!(call_st, 200);
    let sc = &call_json["result"]["structuredContent"];
    assert_eq!(sc["status"], "awaiting_approval");
    assert_eq!(sc["ask"]["riskLevel"], "high");
    let inv_id = sc["invocation"]["id"].as_str().unwrap().to_string();
    let ask_id = sc["ask"]["askId"].as_str().unwrap().to_string();
    let fence = sc["ask"]["fenceToken"].as_u64().unwrap();

    // Wearable cannot approve High-risk phone control task (403 circuit breaker)
    let (wear_st, wear_json) = http_call(
        pc.port,
        "POST",
        "/api/wearable/decide",
        Some(&pc.token),
        Some(json!({
            "askId": ask_id,
            "fenceToken": fence,
            "replyText": "allow"
        })),
    )
    .await;
    assert_eq!(wear_st, 403);
    assert_eq!(wear_json["code"], "HIGH_RISK_CIRCUIT_BREAKER");

    // Desktop approves -> PC dispatches signed WSS DeviceTaskDispatch -> Android executes -> MCP polls completed
    let (dec_st, _) = http_call(
        pc.port,
        "POST",
        "/api/asks/decide",
        Some(&pc.token),
        Some(json!({
            "askId": ask_id,
            "fenceToken": fence,
            "action": "allow-once",
            "channel": "desktop"
        })),
    )
    .await;
    assert_eq!(dec_st, 200);

    let poll_deadline = Instant::now() + Duration::from_secs(6);
    let mut final_inv = Value::Null;
    while Instant::now() < poll_deadline {
        let (_, val) = http_call(
            pc.port,
            "GET",
            &format!("/api/gateway/invocations/{inv_id}"),
            Some(&pc.token),
            None,
        )
        .await;
        if val["invocation"]["status"] == "completed" {
            final_inv = val["invocation"].clone();
            break;
        }
        tokio::time::sleep(Duration::from_millis(80)).await;
    }
    assert_eq!(final_inv["status"], "completed", "MCP device task did not complete: {final_inv}");
    assert!(final_inv["resultText"]
        .as_str()
        .unwrap_or("")
        .contains("com.example.notes"));

    // 7. User denies on Android Companion -> PC receives explicit USER_DENIED
    *android_delegate.user_approves_mutating.lock().unwrap() = false;
    let (dn_st, dn_json) = http_call(
        pc.port,
        "POST",
        &format!("/api/mesh/peers/{android_env}/device-task"),
        Some(&pc.token),
        Some(json!({
            "action": "launch_app",
            "params": { "packageName": "com.example.notes" },
            "summary": "User will deny this on phone"
        })),
    )
    .await;
    assert_eq!(dn_st, 200);
    assert_eq!(dn_json["ok"], false);
    assert_eq!(dn_json["outcome"]["status"], "denied");
    assert_eq!(dn_json["outcome"]["code"], "USER_DENIED");

    android_mesh.shutdown();
    pc.shutdown().await;
    let _ = fs::remove_dir_all(&root);
}
