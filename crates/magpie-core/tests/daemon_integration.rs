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
    let p = std::env::temp_dir().join(format!("magpie-core-int-{label}-{nanos}"));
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
async fn daemon_end_to_end_migration_scanners_fences_writeback_plugins_and_sse() {
    let root = tmp_dir("e2e");
    let deck_home = root.join("deck-home");
    let agents_home = root.join("agents-home");
    fs::create_dir_all(&deck_home).unwrap();

    // 1. Seed legacy ~/.magpie-agents/hud-settings.json (non-destructive migration)
    let legacy_dir = agents_home.join(".magpie-agents");
    fs::create_dir_all(&legacy_dir).unwrap();
    fs::write(
        legacy_dir.join("hud-settings.json"),
        r#"{"enabled":true,"hudMode":"orb","opacity":0.87}"#,
    )
    .unwrap();

    // 2. Seed real Claude session + live check-in + DSH session + pending high-risk ask
    let cc_proj = agents_home.join(".claude").join("projects").join("demo");
    fs::create_dir_all(&cc_proj).unwrap();
    fs::write(
        cc_proj.join("cc_live_1.jsonl"),
        r#"{"type":"user","message":{"role":"user","content":"Verify daemon bridge"}}"#,
    )
    .unwrap();

    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let ch_dir = legacy_dir.join("channel");
    fs::create_dir_all(ch_dir.join("sessions")).unwrap();
    fs::create_dir_all(ch_dir.join("asks")).unwrap();
    fs::write(
        ch_dir.join("sessions").join("cc_live_1.json"),
        format!(r#"{{"at":{now_ms}}}"#),
    )
    .unwrap();
    fs::write(
        ch_dir.join("asks").join("ask_int1.json"),
        format!(
            r#"{{"id":"ask_int1","kind":"approval","sessionId":"dsh_1","at":{now_ms},"toolName":"Bash","arguments":"git push --force origin main"}}"#
        ),
    )
    .unwrap();

    // 3. Boot real daemon on ephemeral port 0
    let cfg = DaemonConfig {
        deck_home: deck_home.clone(),
        agents_home: agents_home.clone(),
        http_port: 0,
        environment_id: "env_int_01".to_string(),
        host_name: "INT-PC".to_string(),
    };
    let daemon = start_daemon(cfg).await.expect("start_daemon");
    let port = daemon.port;
    let token = daemon.token.clone();

    assert!(deck_home.join("daemon.lock").exists());
    assert!(deck_home.join("migrated.marker").exists());
    assert!(legacy_dir.join("hud-settings.json").exists(), "legacy settings untouched");

    // 4. Rejects missing bearer token with 401
    let (unauth_status, _) = http_call(port, "GET", "/api/state", None, None).await;
    assert_eq!(unauth_status, 401);

    // 5. Verifies migrated settings preserved ("orb")
    let (st, settings_json) = http_call(port, "GET", "/api/settings", Some(&token), None).await;
    assert_eq!(st, 200);
    assert_eq!(settings_json["hudMode"], "orb");

    // 6. Bridge handshake exposes all 10 MCP tools
    let (hs_st, hs_json) = http_call(
        port,
        "POST",
        "/api/bridge/handshake",
        Some(&token),
        Some(json!({ "protocolVersion": 1, "clientPlugin": "magpie-hud" })),
    )
    .await;
    assert_eq!(hs_st, 200);
    assert_eq!(hs_json["ok"], true);
    assert_eq!(hs_json["mcpTools"].as_array().unwrap().len(), 10);

    // 7. MCP list_sessions discovers our real Claude session, send_message queues prompt & emits paper-plane
    let (ls_st, ls_json) = http_call(port, "POST", "/api/mcp/list_sessions", Some(&token), Some(json!({}))).await;
    assert_eq!(ls_st, 200);
    assert_eq!(ls_json["total"], 1);
    assert_eq!(ls_json["sessions"][0]["id"], "cc_live_1");

    let (sm_st, sm_json) = http_call(
        port,
        "POST",
        "/api/mcp/send_message",
        Some(&token),
        Some(json!({ "to": "cc_live_1", "text": "Run integration tests" })),
    )
    .await;
    assert_eq!(sm_st, 200);
    assert_eq!(sm_json["state"], "queued");
    let msg_id = sm_json["id"].as_str().unwrap();
    assert!(ch_dir.join("prompts").join("cc_live_1").join(format!("{msg_id}.json")).exists());

    let (_, pets_json) = http_call(port, "GET", "/api/pets/state", Some(&token), None).await;
    assert!(!pets_json["activePlanes"].as_array().unwrap().is_empty());

    // 8. Monotonic fence conflict (409) & high-risk wearable circuit breaker (403), then Desktop allow writes real .answer
    let (asks_st, asks_json) = http_call(port, "GET", "/api/asks", Some(&token), None).await;
    assert_eq!(asks_st, 200);
    let ask = &asks_json["asks"][0];
    assert_eq!(ask["askId"], "ask_int1");
    assert_eq!(ask["riskLevel"], "critical");
    let fence = ask["fenceToken"].as_u64().unwrap();

    let (fc_st, fc_json) = http_call(
        port,
        "POST",
        "/api/asks/decide",
        Some(&token),
        Some(json!({
            "askId": "ask_int1",
            "fenceToken": fence + 99,
            "action": "allow-once",
            "channel": "desktop"
        })),
    )
    .await;
    assert_eq!(fc_st, 409);
    assert_eq!(fc_json["code"], "FENCE_CONFLICT");

    let (cb_st, cb_json) = http_call(
        port,
        "POST",
        "/api/asks/decide",
        Some(&token),
        Some(json!({
            "askId": "ask_int1",
            "fenceToken": fence,
            "action": "allow-once",
            "channel": "wearable"
        })),
    )
    .await;
    assert_eq!(cb_st, 403);
    assert_eq!(cb_json["code"], "HIGH_RISK_CIRCUIT_BREAKER");

    let (ok_st, _) = http_call(
        port,
        "POST",
        "/api/asks/decide",
        Some(&token),
        Some(json!({
            "askId": "ask_int1",
            "fenceToken": fence,
            "action": "allow-once",
            "channel": "desktop"
        })),
    )
    .await;
    assert_eq!(ok_st, 200);
    assert!(ch_dir.join("asks").join("ask_int1.answer").exists());

    // 9. Plugin toggle
    let (pt_st, pt_json) = http_call(
        port,
        "POST",
        "/api/plugins/builtin.scanners/toggle",
        Some(&token),
        Some(json!({ "enabled": false })),
    )
    .await;
    assert_eq!(pt_st, 200);
    assert_eq!(pt_json["plugin"]["state"], "disabled");

    // 10. SSE stream emits hello + live settings update
    let mut sse_stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let sse_req = format!(
        "GET /api/events HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\nAccept: text/event-stream\r\n\r\n"
    );
    sse_stream.write_all(sse_req.as_bytes()).await.unwrap();
    let mut buf = [0u8; 2048];
    let n = sse_stream.read(&mut buf).await.unwrap();
    let first_chunk = String::from_utf8_lossy(&buf[..n]);
    assert!(first_chunk.contains("event: hello"));

    let _ = http_call(
        port,
        "POST",
        "/api/settings",
        Some(&token),
        Some(json!({ "hudMode": "dock" })),
    )
    .await;
    let n2 = sse_stream.read(&mut buf).await.unwrap();
    let second_chunk = String::from_utf8_lossy(&buf[..n2]);
    assert!(second_chunk.contains("event: settings"));
    assert!(second_chunk.contains("dock"));
    drop(sse_stream);

    // 11. Graceful shutdown removes daemon.lock
    daemon.shutdown().await;
    assert!(!deck_home.join("daemon.lock").exists());

    let _ = fs::remove_dir_all(&root);
}

async fn http_raw_with_origin(
    port: u16,
    method: &str,
    path: &str,
    origin: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let payload = body.map(|b| b.to_string()).unwrap_or_default();
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: {origin}\r\nConnection: close\r\n"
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
    let (head, _) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let status: u16 = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    (status, head.to_ascii_lowercase())
}

#[tokio::test]
async fn cors_loopback_strict_and_focus_shield_route() {
    let root = tmp_dir("cors");
    let deck_home = root.join("deck-home");
    let agents_home = root.join("agents-home");
    fs::create_dir_all(&deck_home).unwrap();
    fs::create_dir_all(&agents_home).unwrap();

    let cfg = DaemonConfig {
        deck_home: deck_home.clone(),
        agents_home,
        http_port: 0,
        environment_id: "env_cors_01".to_string(),
        host_name: "CORS-PC".to_string(),
    };
    let daemon = start_daemon(cfg).await.expect("start_daemon");
    let port = daemon.port;
    let token = daemon.token.clone();

    let (opt_ok_st, opt_ok_head) =
        http_raw_with_origin(port, "OPTIONS", "/api/state", "http://tauri.localhost", None, None).await;
    assert_eq!(opt_ok_st, 204);
    assert!(opt_ok_head.contains("access-control-allow-origin: http://tauri.localhost"));

    let (opt_bad_st, _) =
        http_raw_with_origin(port, "OPTIONS", "/api/state", "https://evil.example", None, None).await;
    assert_eq!(opt_bad_st, 403);

    let (get_ok_st, get_ok_head) = http_raw_with_origin(
        port,
        "GET",
        "/api/state",
        "http://tauri.localhost",
        Some(&token),
        None,
    )
    .await;
    assert_eq!(get_ok_st, 200);
    assert!(get_ok_head.contains("access-control-allow-origin: http://tauri.localhost"));

    let (fs_st, fs_json) = http_call(
        port,
        "POST",
        "/api/pets/focus-shield",
        Some(&token),
        Some(json!({ "active": true })),
    )
    .await;
    assert_eq!(fs_st, 200);
    assert_eq!(fs_json["focusShield"], true);

    daemon.shutdown().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn phase_1b_external_rpc_crash_isolation_petpack_v1_intel_and_108_agents() {
    std::env::set_var("MAGPIE_DECK_INTEL_OFFLINE", "1");
    let root = tmp_dir("phase1b");
    let deck_home = root.join("deck-home");
    let agents_home = root.join("agents-home");
    fs::create_dir_all(&deck_home).unwrap();
    fs::create_dir_all(agents_home.join(".config").join("magpie")).unwrap();
    fs::write(
        agents_home.join(".config").join("magpie").join("wsl.json"),
        r#"{"Ubuntu-24.04":{"name":"Ubuntu-24.04","has":{"bin:codex":true}}}"#,
    )
    .unwrap();

    // Create temporary PetPack v1 with .webm bytes
    let src_pack = root.join("src-pack");
    fs::create_dir_all(src_pack.join("assets").join("webm")).unwrap();
    fs::write(
        src_pack.join("petpack.json"),
        r#"{
          "schema": "magpie-deck.petpack.v1",
          "id": "int-webm-pack",
          "name": { "en": "Integration WebM", "zh": "集成 WebM" },
          "author": "鸿枫 (hongmaple)",
          "license": "SEE LICENSE IN LICENSE",
          "renderer": "webm-alpha",
          "metrics": { "baseWidth": 96, "baseHeight": 96, "groundOffsetY": 6, "bubbleAnchorY": -12 }
        }"#,
    )
    .unwrap();
    fs::write(src_pack.join("assets").join("webm").join("idle.webm"), b"\x1A\x45\xDF\xA3test").unwrap();

    let cfg = DaemonConfig {
        deck_home: deck_home.clone(),
        agents_home,
        http_port: 0,
        environment_id: "env_1b_01".to_string(),
        host_name: "P1B-PC".to_string(),
    };
    let daemon = start_daemon(cfg).await.expect("start_daemon");
    let port = daemon.port;
    let token = daemon.token.clone();

    // 1. 108+ agents + WSL sync + Intel MCP tools
    let (ag_st, ag_json) = http_call(port, "GET", "/api/agents", Some(&token), None).await;
    assert_eq!(ag_st, 200);
    let ag_arr = ag_json["agents"].as_array().unwrap();
    assert!(ag_arr.len() >= 109, "expected >= 109 agents incl. WSL, got {}", ag_arr.len());

    let (rr_st, rr_json) = http_call(port, "POST", "/api/mcp/get_reset_radar", Some(&token), Some(json!({}))).await;
    assert_eq!(rr_st, 200);
    assert_eq!(rr_json["offline"], true);
    assert!(rr_json["providers"].as_array().unwrap().len() >= 4);

    // 2. PetPack v1 import, asset streaming, and delete
    let (ip_st, _) = http_call(
        port,
        "POST",
        "/api/pets/packs/import",
        Some(&token),
        Some(json!({ "sourceDir": src_pack })),
    )
    .await;
    assert_eq!(ip_st, 200);
    let (asset_st, asset_head) = http_raw_with_origin(
        port,
        "GET",
        "/api/pets/packs/int-webm-pack/asset/assets/webm/idle.webm",
        "http://tauri.localhost",
        Some(&token),
        None,
    )
    .await;
    assert_eq!(asset_st, 200);
    assert!(asset_head.contains("content-type: video/webm"));

    // 3. External JSON-RPC sample plugin install -> RPC -> crash isolation -> daemon still healthy
    let sample_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("examples")
        .join("external-echo-plugin");
    let (pl_st, _) = http_call(
        port,
        "POST",
        "/api/plugins/install",
        Some(&token),
        Some(json!({ "sourceDir": sample_dir })),
    )
    .await;
    assert_eq!(pl_st, 200);

    let (rpc_st, rpc_json) = http_call(
        port,
        "POST",
        "/api/plugins/community.sample-echo/rpc",
        Some(&token),
        Some(json!({ "method": "echo", "params": { "ping": 123 } })),
    )
    .await;
    assert_eq!(rpc_st, 200);
    assert_eq!(rpc_json["result"]["echoed"]["ping"], 123);

    let (slot_st, slot_head) = http_raw_with_origin(
        port,
        "GET",
        "/api/plugins/community.sample-echo/ui-slot",
        "http://tauri.localhost",
        Some(&token),
        None,
    )
    .await;
    assert_eq!(slot_st, 200);
    assert!(slot_head.contains("connect-src 'none'"));

    let (crash_st, _) = http_call(
        port,
        "POST",
        "/api/plugins/community.sample-echo/rpc",
        Some(&token),
        Some(json!({ "method": "crash", "params": {} })),
    )
    .await;
    assert_eq!(crash_st, 502);

    // Preflight OPTIONS exposes DELETE and real DELETE removes imported PetPack cleanly
    let (pre_st, pre_head) = http_raw_with_origin(
        port,
        "OPTIONS",
        "/api/pets/packs/int-webm-pack",
        "http://tauri.localhost",
        None,
        None,
    )
    .await;
    assert_eq!(pre_st, 204);
    assert!(
        pre_head.to_ascii_lowercase().contains("delete"),
        "OPTIONS preflight missing DELETE: {pre_head}"
    );
    let (del_st, _) = http_call(port, "DELETE", "/api/pets/packs/int-webm-pack", Some(&token), None).await;
    assert_eq!(del_st, 200);

    // Host stays alive after child plugin crash!
    let (alive_st, _) = http_call(port, "GET", "/api/state", Some(&token), None).await;
    assert_eq!(alive_st, 200);

    daemon.shutdown().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn phase_2_multi_daemon_mesh_qr_pair_remote_decide_and_wearable_circuit_breaker() {
    std::env::set_var("MAGPIE_DECK_INTEL_OFFLINE", "1");
    let root = tmp_dir("phase2-mesh");
    let home_a = root.join("home-a");
    let agents_a = root.join("agents-a");
    let home_b = root.join("home-b");
    let agents_b = root.join("agents-b");
    fs::create_dir_all(agents_b.join(".magpie-agents").join("channel").join("asks")).unwrap();
    fs::create_dir_all(agents_b.join(".magpie-agents").join("channel").join("sessions")).unwrap();

    // Seed 1 low-risk ask and 1 critical ask on Node B using fresh timestamps
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    fs::write(
        agents_b
            .join(".magpie-agents")
            .join("channel")
            .join("asks")
            .join("ask_mesh_low.json"),
        serde_json::to_string(&json!({
            "id": "ask_mesh_low",
            "kind": "approval",
            "sessionId": "sess_b1",
            "at": now_ms,
            "toolName": "Bash",
            "arguments": "cargo test --lib",
            "reason": "Run safe unit tests"
        }))
        .unwrap(),
    )
    .unwrap();
    fs::write(
        agents_b
            .join(".magpie-agents")
            .join("channel")
            .join("asks")
            .join("ask_mesh_high.json"),
        serde_json::to_string(&json!({
            "id": "ask_mesh_high",
            "kind": "approval",
            "sessionId": "sess_b1",
            "at": now_ms,
            "toolName": "Bash",
            "arguments": "git push --force origin main",
            "reason": "Dangerous force push"
        }))
        .unwrap(),
    )
    .unwrap();

    let daemon_a = start_daemon(DaemonConfig {
        deck_home: home_a,
        agents_home: agents_a,
        http_port: 0,
        environment_id: "env_mesh_a".to_string(),
        host_name: "Node-A".to_string(),
    })
    .await
    .expect("start daemon A");

    let daemon_b = start_daemon(DaemonConfig {
        deck_home: home_b,
        agents_home: agents_b,
        http_port: 0,
        environment_id: "env_mesh_b".to_string(),
        host_name: "Node-B".to_string(),
    })
    .await
    .expect("start daemon B");

    // 1. Sync asks on B and generate QR bundle
    let (asks_st, asks_b) =
        http_call(daemon_b.port, "GET", "/api/asks", Some(&daemon_b.token), None).await;
    assert_eq!(asks_st, 200);
    let b_asks = asks_b["asks"].as_array().unwrap();
    assert_eq!(b_asks.len(), 2);
    let low_ask = b_asks.iter().find(|a| a["askId"] == "ask_mesh_low").unwrap();
    let high_ask = b_asks.iter().find(|a| a["askId"] == "ask_mesh_high").unwrap();
    let low_ft = low_ask["fenceToken"].as_u64().unwrap();
    let high_ft = high_ask["fenceToken"].as_u64().unwrap();

    // 2. Wearable compact frame <= 512B + rk>=2 circuit breaker on B
    let (wf_st, wf_json) =
        http_call(daemon_b.port, "GET", "/api/wearable/frame", Some(&daemon_b.token), None).await;
    assert_eq!(wf_st, 200);
    assert!(wf_json["bytes"].as_u64().unwrap() <= 512);
    assert_eq!(wf_json["frame"]["qMin"], 255);

    let (wb_st, wb_json) = http_call(
        daemon_b.port,
        "POST",
        "/api/wearable/decide",
        Some(&daemon_b.token),
        Some(json!({ "askId": "ask_mesh_high", "fenceToken": high_ft, "replyText": "批准" })),
    )
    .await;
    assert_eq!(wb_st, 403);
    assert_eq!(wb_json["code"], "HIGH_RISK_CIRCUIT_BREAKER");

    // 3. Pair A -> B via QR payload (using deterministic loopback route)
    let (qr_st, qr_json) = http_call(
        daemon_b.port,
        "POST",
        "/api/mesh/pair-qr",
        Some(&daemon_b.token),
        Some(json!({ "ttlSecs": 120, "includeLoopback": true })),
    )
    .await;
    assert_eq!(qr_st, 200);
    assert!(qr_json["qrSvg"].as_str().unwrap().contains("<svg"));
    let mut payload_val = qr_json["payload"].clone();
    payload_val["routes"] = json!([{
        "type": "custom",
        "url": format!("wss://127.0.0.1:{}/mesh/v1", daemon_b.mesh_port)
    }]);
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use base64::Engine;
    let encoded_pair = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&payload_val).unwrap());
    let pair_uri = format!("magpie-deck://pair#pair={encoded_pair}");

    let (pair_st, pair_json) = http_call(
        daemon_a.port,
        "POST",
        "/api/mesh/pair",
        Some(&daemon_a.token),
        Some(json!({ "uri": pair_uri })),
    )
    .await;
    assert_eq!(pair_st, 200);
    assert_eq!(pair_json["peer"]["connected"], true);

    // 4. Daemon A aggregates remote asks from B and forwards decision via Pinned TLS WSS
    let (snap_st, snap_json) =
        http_call(daemon_a.port, "GET", "/api/hud-snapshot", Some(&daemon_a.token), None).await;
    assert_eq!(snap_st, 200);
    assert!(snap_json["asks"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a["askId"] == "ask_mesh_low"));

    let (dec_st, dec_json) = http_call(
        daemon_a.port,
        "POST",
        "/api/asks/decide",
        Some(&daemon_a.token),
        Some(json!({
            "askId": "ask_mesh_low",
            "fenceToken": low_ft,
            "action": "allow-once",
            "channel": "desktop"
        })),
    )
    .await;
    assert_eq!(dec_st, 200);
    assert_eq!(dec_json["ok"], true);

    tokio::time::sleep(std::time::Duration::from_millis(60)).await;
    let (_, asks_after) =
        http_call(daemon_a.port, "GET", "/api/asks", Some(&daemon_a.token), None).await;
    assert!(!asks_after["asks"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a["askId"] == "ask_mesh_low"));

    // 5. Unpair cleanly
    let (unpair_st, _) = http_call(
        daemon_a.port,
        "DELETE",
        "/api/mesh/peers/env_mesh_b",
        Some(&daemon_a.token),
        None,
    )
    .await;
    assert_eq!(unpair_st, 200);

    daemon_a.shutdown().await;
    daemon_b.shutdown().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn phase_3_lazy_workbench_git_checkpoints_worktree_and_pty_routes() {
    std::env::set_var("MAGPIE_DECK_INTEL_OFFLINE", "1");
    let root = tmp_dir("phase3-wb");
    let deck_home = root.join("deck");
    let agents_home = root.join("agents");
    let repo = root.join("repo");
    fs::create_dir_all(&repo).unwrap();

    for args in [
        &["init"][..],
        &["config", "core.autocrlf", "false"][..],
        &["config", "user.name", "WB Tester"][..],
        &["config", "user.email", "wb@test.local"][..],
    ] {
        assert!(std::process::Command::new("git").arg("-C").arg(&repo).args(args).status().unwrap().success());
    }
    fs::write(repo.join("main.rs"), "fn main() {}\n").unwrap();
    assert!(std::process::Command::new("git").arg("-C").arg(&repo).args(["add", "main.rs"]).status().unwrap().success());
    assert!(std::process::Command::new("git").arg("-C").arg(&repo).args(["commit", "-m", "init"]).status().unwrap().success());

    let daemon = start_daemon(DaemonConfig {
        deck_home,
        agents_home,
        http_port: 0,
        environment_id: "env_wb_01".to_string(),
        host_name: "WB-PC".to_string(),
    })
    .await
    .expect("start daemon");

    // 1. Strict lazy invariant: inactive + 0 bytes on boot, gated behind 428 WORKBENCH_INACTIVE
    let (st0, wb0) = http_call(daemon.port, "GET", "/api/workbench/status", Some(&daemon.token), None).await;
    assert_eq!(st0, 200);
    assert_eq!(wb0["active"], false);
    assert_eq!(wb0["memoryBytes"], 0);

    let (tree_st, tree_err) = http_call(
        daemon.port,
        "GET",
        &format!("/api/workbench/tree?repo={}", repo.display()),
        Some(&daemon.token),
        None,
    )
    .await;
    assert_eq!(tree_st, 428);
    assert_eq!(tree_err["code"], "WORKBENCH_INACTIVE");

    // 2. Activate on demand -> non-zero memory + Git Worktree + Diff + Hidden Ref Checkpoint + Restore
    let (act_st, _) = http_call(
        daemon.port,
        "POST",
        "/api/workbench/activate",
        Some(&daemon.token),
        Some(json!({ "enabled": true })),
    )
    .await;
    assert_eq!(act_st, 200);

    let (wt_st, _) = http_call(
        daemon.port,
        "POST",
        "/api/workbench/worktrees",
        Some(&daemon.token),
        Some(json!({ "repo": repo, "slug": "wt1" })),
    )
    .await;
    assert_eq!(wt_st, 200);

    fs::write(repo.join("main.rs"), "fn main() { println!(\"v2\"); }\n").unwrap();
    let (diff_st, diff_json) = http_call(
        daemon.port,
        "GET",
        &format!("/api/workbench/diff?repo={}", repo.display()),
        Some(&daemon.token),
        None,
    )
    .await;
    assert_eq!(diff_st, 200);
    assert!(diff_json["files"].as_array().unwrap().iter().any(|f| f["path"] == "main.rs"));

    let (cp_st, cp_json) = http_call(
        daemon.port,
        "POST",
        "/api/workbench/checkpoints",
        Some(&daemon.token),
        Some(json!({ "repo": repo, "sessionId": "s1", "seq": 1, "summary": "v2 snap" })),
    )
    .await;
    assert_eq!(cp_st, 200);
    let git_ref = cp_json["checkpoint"]["gitRef"].as_str().unwrap().to_string();

    fs::write(repo.join("main.rs"), "broken\n").unwrap();
    let (rst_st, _) = http_call(
        daemon.port,
        "POST",
        "/api/workbench/checkpoints/restore",
        Some(&daemon.token),
        Some(json!({ "repo": repo, "gitRef": git_ref })),
    )
    .await;
    assert_eq!(rst_st, 200);
    assert_eq!(fs::read_to_string(repo.join("main.rs")).unwrap(), "fn main() { println!(\"v2\"); }\n");

    // 3. Real PTY spawn -> write -> kill -> deactivate resets memoryBytes to 0
    let (pty_st, pty_json) = http_call(
        daemon.port,
        "POST",
        "/api/workbench/pty",
        Some(&daemon.token),
        Some(json!({ "cwd": repo, "cols": 80, "rows": 24 })),
    )
    .await;
    assert_eq!(pty_st, 200);
    let pty_id = pty_json["pty"]["id"].as_str().unwrap().to_string();

    let (in_st, _) = http_call(
        daemon.port,
        "POST",
        &format!("/api/workbench/pty/{pty_id}/input"),
        Some(&daemon.token),
        Some(json!({ "text": "echo WORKBENCH_OK\r\n" })),
    )
    .await;
    assert_eq!(in_st, 200);

    let (kill_st, _) = http_call(
        daemon.port,
        "DELETE",
        &format!("/api/workbench/pty/{pty_id}"),
        Some(&daemon.token),
        None,
    )
    .await;
    assert_eq!(kill_st, 200);

    let (deact_st, _) = http_call(
        daemon.port,
        "POST",
        "/api/workbench/activate",
        Some(&daemon.token),
        Some(json!({ "enabled": false })),
    )
    .await;
    assert_eq!(deact_st, 200);
    let (_, wb_after) = http_call(daemon.port, "GET", "/api/workbench/status", Some(&daemon.token), None).await;
    assert_eq!(wb_after["active"], false);
    assert_eq!(wb_after["memoryBytes"], 0);

    daemon.shutdown().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn phase_3_local_pty_ws_upgrade_cswsh_guard_and_remote_mesh_pty_relay() {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    use tokio_tungstenite::tungstenite::Message as WsMsg;

    let root = tmp_dir("phase3_ws_mesh_pty");
    let home_a = root.join("node-a");
    let home_b = root.join("node-b");
    let agents_a = root.join("agents-a");
    let agents_b = root.join("agents-b");
    let repo_a = root.join("repo-a");
    fs::create_dir_all(&home_a).unwrap();
    fs::create_dir_all(&home_b).unwrap();
    fs::create_dir_all(&agents_a).unwrap();
    fs::create_dir_all(&agents_b).unwrap();
    fs::create_dir_all(&repo_a).unwrap();

    let daemon_a = start_daemon(DaemonConfig {
        deck_home: home_a.clone(),
        agents_home: agents_a,
        http_port: 0,
        environment_id: "env_p3_a".to_string(),
        host_name: "Node-A".to_string(),
    })
    .await
    .unwrap();

    let daemon_b = start_daemon(DaemonConfig {
        deck_home: home_b.clone(),
        agents_home: agents_b,
        http_port: 0,
        environment_id: "env_p3_b".to_string(),
        host_name: "Node-B".to_string(),
    })
    .await
    .unwrap();

    // 1. Activate A's workbench & spawn a local PTY
    let (act_st, _) = http_call(
        daemon_a.port,
        "POST",
        "/api/workbench/activate",
        Some(&daemon_a.token),
        Some(json!({ "enabled": true })),
    )
    .await;
    assert_eq!(act_st, 200);

    let (pty_st, pty_json) = http_call(
        daemon_a.port,
        "POST",
        "/api/workbench/pty",
        Some(&daemon_a.token),
        Some(json!({ "cwd": repo_a, "cols": 96, "rows": 24 })),
    )
    .await;
    assert_eq!(pty_st, 200);
    let local_pty_id = pty_json["pty"]["id"].as_str().unwrap().to_string();

    // 2. CSWSH untrusted Origin rejection on local PTY WebSocket
    let ws_url = format!(
        "ws://127.0.0.1:{}/api/workbench/pty/{}/ws?token={}",
        daemon_a.port, local_pty_id, daemon_a.token
    );
    let mut bad_req = ws_url.clone().into_client_request().unwrap();
    bad_req
        .headers_mut()
        .insert("Origin", "https://evil.example".parse().unwrap());
    let bad_res = tokio_tungstenite::connect_async(bad_req).await;
    assert!(bad_res.is_err(), "untrusted Origin must be rejected on WS upgrade");

    // 3. Valid Origin WS upgrade -> echo -> resize -> live output
    let mut good_req = ws_url.into_client_request().unwrap();
    good_req
        .headers_mut()
        .insert("Origin", "http://tauri.localhost".parse().unwrap());
    let (mut ws_stream, resp) = tokio_tungstenite::connect_async(good_req)
        .await
        .expect("local PTY WS upgrade should succeed");
    assert_eq!(resp.status(), 101);

    ws_stream
        .send(WsMsg::Text(
            r#"{"type":"resize","cols":100,"rows":30}"#.to_string().into(),
        ))
        .await
        .unwrap();
    ws_stream
        .send(WsMsg::Text("echo MAGPIE_LOCAL_WS_OK\r\n".to_string().into()))
        .await
        .unwrap();

    let mut local_buf = String::new();
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(6);
    while tokio::time::Instant::now() < deadline {
        match tokio::time::timeout(std::time::Duration::from_millis(500), ws_stream.next()).await {
            Ok(Some(Ok(WsMsg::Binary(b)))) => {
                local_buf.push_str(&String::from_utf8_lossy(&b));
                if local_buf.contains("MAGPIE_LOCAL_WS_OK") {
                    break;
                }
            }
            Ok(Some(Ok(WsMsg::Text(t)))) => {
                local_buf.push_str(&t);
                if local_buf.contains("MAGPIE_LOCAL_WS_OK") {
                    break;
                }
            }
            _ => {}
        }
    }
    assert!(
        local_buf.contains("MAGPIE_LOCAL_WS_OK"),
        "expected local PTY WS output to contain MAGPIE_LOCAL_WS_OK, got: {local_buf}"
    );
    let _ = ws_stream.close(None).await;

    // 4. Pair B -> A over Pinned-TLS WSS & deactivate A to check WORKBENCH_INACTIVE
    let (deact_st, _) = http_call(
        daemon_a.port,
        "POST",
        "/api/workbench/activate",
        Some(&daemon_a.token),
        Some(json!({ "enabled": false })),
    )
    .await;
    assert_eq!(deact_st, 200);

    let (qr_st, qr_json) = http_call(
        daemon_a.port,
        "POST",
        "/api/mesh/pair-qr",
        Some(&daemon_a.token),
        Some(json!({ "loopbackOnly": true, "ttlSeconds": 60 })),
    )
    .await;
    assert_eq!(qr_st, 200);
    let uri = qr_json["uri"].as_str().unwrap().to_string();

    let (pair_st, _) = http_call(
        daemon_b.port,
        "POST",
        "/api/mesh/pair",
        Some(&daemon_b.token),
        Some(json!({ "uri": uri })),
    )
    .await;
    assert_eq!(pair_st, 200);

    let mesh_b = daemon_b.mesh_node().unwrap();
    let inactive_out = mesh_b
        .spawn_remote_pty("env_p3_a", repo_a.to_string_lossy().into_owned(), 96, 24)
        .await
        .expect("rpc returned");
    assert!(!inactive_out.ok);
    assert!(inactive_out
        .error
        .as_deref()
        .unwrap_or("")
        .contains("WORKBENCH_INACTIVE"));

    // 5. Activate A, then spawn & relay real PTY I/O from B -> A over Mesh WSS
    let (re_act, _) = http_call(
        daemon_a.port,
        "POST",
        "/api/workbench/activate",
        Some(&daemon_a.token),
        Some(json!({ "enabled": true })),
    )
    .await;
    assert_eq!(re_act, 200);

    let mut remote_rx = mesh_b.subscribe_remote_pty_output();
    let spawn_out = mesh_b
        .spawn_remote_pty("env_p3_a", repo_a.to_string_lossy().into_owned(), 96, 24)
        .await
        .expect("spawn remote PTY");
    assert!(spawn_out.ok, "remote spawn failed: {:?}", spawn_out.error);
    let remote_pty_id = spawn_out.pty_id.unwrap();

    mesh_b
        .send_remote_pty_input("env_p3_a", remote_pty_id.clone(), b"echo MAGPIE_MESH_PTY_OK\r\n")
        .unwrap();

    let mut mesh_buf = String::new();
    let deadline2 = tokio::time::Instant::now() + std::time::Duration::from_secs(6);
    while tokio::time::Instant::now() < deadline2 {
        match tokio::time::timeout(std::time::Duration::from_millis(500), remote_rx.recv()).await {
            Ok(Ok((env_id, p_id, bytes))) if env_id == "env_p3_a" && p_id == remote_pty_id => {
                mesh_buf.push_str(&String::from_utf8_lossy(&bytes));
                if mesh_buf.contains("MAGPIE_MESH_PTY_OK") {
                    break;
                }
            }
            _ => {}
        }
    }
    assert!(
        mesh_buf.contains("MAGPIE_MESH_PTY_OK"),
        "expected remote mesh PTY output to contain MAGPIE_MESH_PTY_OK, got: {mesh_buf}"
    );

    mesh_b.kill_remote_pty("env_p3_a", remote_pty_id).unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(80)).await;

    let (final_deact, _) = http_call(
        daemon_a.port,
        "POST",
        "/api/workbench/activate",
        Some(&daemon_a.token),
        Some(json!({ "enabled": false })),
    )
    .await;
    assert_eq!(final_deact, 200);
    let (_, wb_final) =
        http_call(daemon_a.port, "GET", "/api/workbench/status", Some(&daemon_a.token), None).await;
    assert_eq!(wb_final["memoryBytes"], 0);

    daemon_b.shutdown().await;
    daemon_a.shutdown().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn im_bus_routes_bind_code_wecom_webhook_and_high_risk_breaker() {
    let root = tmp_dir("im-bus");
    let deck_home = root.join("deck-home");
    let agents_home = root.join("agents-home");
    fs::create_dir_all(&deck_home).unwrap();
    let ch_dir = agents_home.join(".magpie-agents").join("channel");
    fs::create_dir_all(ch_dir.join("asks")).unwrap();
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    fs::write(
        ch_dir.join("asks").join("ask_im_low.json"),
        format!(r#"{{"id":"ask_im_low","kind":"approval","sessionId":"s1","at":{now_ms},"toolName":"Bash","arguments":"cargo check"}}"#),
    )
    .unwrap();
    fs::write(
        ch_dir.join("asks").join("ask_im_high.json"),
        format!(r#"{{"id":"ask_im_high","kind":"approval","sessionId":"s1","at":{now_ms},"toolName":"Bash","arguments":"rm -rf /"}}"#),
    )
    .unwrap();

    let daemon = start_daemon(DaemonConfig {
        deck_home: deck_home.clone(),
        agents_home: agents_home.clone(),
        http_port: 0,
        environment_id: "env_im_01".to_string(),
        host_name: "IM-PC".to_string(),
    })
    .await
    .expect("start_daemon");
    let port = daemon.port;
    let tok = daemon.token.clone();

    let aes_key = "abcdefghijklmnopqrstuvwxyz0123456789ABCDEFG";
    let wc_token = "wecom_test_token";
    let (cfg_st, cfg_json) = http_call(
        port,
        "POST",
        "/api/im/config",
        Some(&tok),
        Some(json!({
            "wecomToken": wc_token,
            "wecomEncodingAesKey": aes_key,
            "wecomCorpId": "ww_test_corp",
            "wecomAgentId": 100001
        })),
    )
    .await;
    assert_eq!(cfg_st, 200);
    assert_eq!(cfg_json["config"]["wecomTokenConfigured"], true);

    // Sync pending asks from channel into SQLite via GET /api/asks
    let (asks_st, asks_json) = http_call(port, "GET", "/api/asks", Some(&tok), None).await;
    assert_eq!(asks_st, 200);
    let asks = asks_json["asks"].as_array().unwrap();
    let low_ft = asks.iter().find(|a| a["askId"] == "ask_im_low").unwrap()["fenceToken"]
        .as_u64()
        .unwrap();
    let high_ft = asks.iter().find(|a| a["askId"] == "ask_im_high").unwrap()["fenceToken"]
        .as_u64()
        .unwrap();

    // 1. Verify GET /webhook/wecom signature check + decryption (bad 403 + valid 200 echostr)
    let echo_cipher = magpie_im::encrypt_wecom_message(aes_key, "hello_wecom", "ww_test_corp").unwrap();
    let echo_sig = magpie_im::compute_wecom_signature(wc_token, "1700000", "n1", &echo_cipher);
    let encoded_echo = echo_cipher.replace('+', "%2B").replace('/', "%2F").replace('=', "%3D");
    let bad_verify_path = format!(
        "/webhook/wecom?msg_signature=bad&timestamp=1700000&nonce=n1&echostr={encoded_echo}"
    );
    let (bad_st, _) = http_call(port, "GET", &bad_verify_path, None, None).await;
    assert_eq!(bad_st, 403);
    let valid_verify_path = format!(
        "/api/im/webhook/wecom?msg_signature={echo_sig}&timestamp=1700000&nonce=n1&echostr={encoded_echo}"
    );
    let (good_st, _) = http_call(port, "GET", &valid_verify_path, None, None).await;
    assert_eq!(good_st, 200);

    // 2. Issue bind code & execute WeCom private /bind + low-risk approve + high-risk breaker
    let (bc_st, bc_json) = http_call(
        port,
        "POST",
        "/api/im/bind-code",
        Some(&tok),
        Some(json!({ "channel": "wecom" })),
    )
    .await;
    assert_eq!(bc_st, 200);
    let bind_code = bc_json["challenge"]["code"].as_str().unwrap().to_string();

    let post_wecom = |xml: String| async move {
        let cipher = magpie_im::encrypt_wecom_message(aes_key, &xml, "ww_test_corp").unwrap();
        let sig = magpie_im::compute_wecom_signature(wc_token, "1700001", "n2", &cipher);
        let path = format!("/webhook/wecom?msg_signature={sig}&timestamp=1700001&nonce=n2");
        http_call(port, "POST", &path, None, Some(json!({ "encrypt": cipher }))).await
    };

    let bind_xml = format!(
        "<xml><FromUserName><![CDATA[uid_hongmaple]]></FromUserName><MsgType><![CDATA[text]]></MsgType><Content><![CDATA[/bind {bind_code}]]></Content></xml>"
    );
    let (w1_st, w1_json) = post_wecom(bind_xml).await;
    assert_eq!(w1_st, 200);
    assert!(w1_json["reply"].as_str().unwrap_or("").contains("绑定成功"));

    let approve_xml = format!(
        "<xml><FromUserName><![CDATA[uid_hongmaple]]></FromUserName><MsgType><![CDATA[text]]></MsgType><Content><![CDATA[#{low_ft} 批准]]></Content></xml>"
    );
    let (w2_st, w2_json) = post_wecom(approve_xml).await;
    assert_eq!(w2_st, 200);
    assert!(w2_json["reply"].as_str().unwrap_or("").contains("已处置"));

    let high_xml = format!(
        "<xml><FromUserName><![CDATA[uid_hongmaple]]></FromUserName><MsgType><![CDATA[text]]></MsgType><Content><![CDATA[#{high_ft} allow]]></Content></xml>"
    );
    let (w3_st, w3_json) = post_wecom(high_xml).await;
    assert_eq!(w3_st, 200);
    assert!(w3_json["reply"].as_str().unwrap_or("").contains("HIGH_RISK_CIRCUIT_BREAKER"));

    // 3. Delete binding cleans up SQLite
    let (_, b_json) = http_call(port, "GET", "/api/im/bindings", Some(&tok), None).await;
    assert_eq!(b_json["bindings"].as_array().unwrap().len(), 1);
    let bid = b_json["bindings"][0]["bindingId"].as_str().unwrap();
    let (del_st, del_json) =
        http_call(port, "DELETE", &format!("/api/im/bindings/{bid}"), Some(&tok), None).await;
    assert_eq!(del_st, 200);
    assert_eq!(del_json["deleted"], true);

    // 4. Reverse OneBot WS auth guard (401/403 when unconfigured/wrong token) & valid connect + group block
    let unauth_ws = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{port}/api/im/onebot/ws")).await;
    assert!(unauth_ws.is_err(), "unconfigured /api/im/onebot/ws must reject");

    let (ob_cfg_st, _) = http_call(
        port,
        "POST",
        "/api/im/config",
        Some(&tok),
        Some(json!({ "onebotAccessToken": "secret_ob_tok" })),
    )
    .await;
    assert_eq!(ob_cfg_st, 200);

    let bad_tok_ws = tokio_tungstenite::connect_async(format!(
        "ws://127.0.0.1:{port}/api/im/onebot/ws?access_token=wrong"
    ))
    .await;
    assert!(bad_tok_ws.is_err(), "wrong OneBot token must be rejected");

    let (ob_bc_st, ob_bc_json) = http_call(
        port,
        "POST",
        "/api/im/bind-code",
        Some(&tok),
        Some(json!({ "channel": "qq-onebot" })),
    )
    .await;
    assert_eq!(ob_bc_st, 200);
    let ob_code = ob_bc_json["challenge"]["code"].as_str().unwrap().to_string();

    let (mut ob_ws, ob_resp) = tokio_tungstenite::connect_async(format!(
        "ws://127.0.0.1:{port}/api/im/onebot/ws?access_token=secret_ob_tok"
    ))
    .await
    .expect("authenticated reverse OneBot WS");
    assert_eq!(ob_resp.status(), 101);

    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message as WsMsg;
    ob_ws
        .send(WsMsg::Text(
            json!({
                "post_type": "message",
                "message_type": "group",
                "group_id": 628043364,
                "user_id": 2496155694_i64,
                "raw_message": format!("#{high_ft} allow")
            })
            .to_string()
            .into(),
        ))
        .await
        .unwrap();
    ob_ws
        .send(WsMsg::Text(
            json!({
                "post_type": "message",
                "message_type": "private",
                "user_id": 2496155694_i64,
                "sender": { "nickname": "鸿枫" },
                "raw_message": format!("/bind {ob_code}")
            })
            .to_string()
            .into(),
        ))
        .await
        .unwrap();
    let ob_reply = ob_ws.next().await.unwrap().unwrap().into_text().unwrap();
    assert!(ob_reply.contains("绑定成功"));
    let _ = ob_ws.close(None).await;

    let (_, im_st_json) = http_call(port, "GET", "/api/im/status", Some(&tok), None).await;
    assert_eq!(im_st_json["status"]["blockedGroupCommands"], 1);

    daemon.shutdown().await;
    let _ = fs::remove_dir_all(&root);
}
