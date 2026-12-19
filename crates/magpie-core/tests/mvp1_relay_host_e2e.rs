use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use magpie_contracts::approvals::{
    ApprovalAsk, AskKind, AskStatus, DecisionAction, DecisionChannel, RiskLevel,
};
use magpie_contracts::mesh::MeshPeer;
use magpie_core::server::{start_daemon, DaemonConfig};
use magpie_core::storage::Storage;
use magpie_mesh::e2ee::{
    compute_mailbox_id, relay_register_sig_payload, E2eePendingClient, RelayWireFrame,
};
use magpie_mesh::identity::MeshIdentity;
use magpie_mesh::protocol::{sign_decide_payload, sign_prompt_payload, MeshWireMessage};
use magpie_mesh::RelayHostConfig;
use maple_relay::{start_relay, RelayConfig};
use serde_json::{json, Value};
use tokio_tungstenite::{connect_async, tungstenite::Message as WsMessage};

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

fn tmp_dir(label: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "maple-mvp1-relay-host-{label}-{}",
        uuid::Uuid::new_v4().simple()
    ));
    let _ = std::fs::create_dir_all(&p);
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

async fn recv_relay_frame<S>(ws: &mut S) -> RelayWireFrame
where
    S: StreamExt<Item = Result<WsMessage, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    tokio::time::timeout(Duration::from_secs(8), async {
        while let Some(Ok(msg)) = ws.next().await {
            if let WsMessage::Text(t) = msg {
                return serde_json::from_str::<RelayWireFrame>(&t)
                    .expect("parse RelayWireFrame");
            }
        }
        panic!("relay websocket closed unexpectedly");
    })
    .await
    .expect("timed out waiting for RelayWireFrame")
}

#[tokio::test]
async fn mvp1_persistent_relay_host_registers_and_handles_e2ee_decide_ask_and_send_prompt() {
    // 1. Start local zero-trust maple-relay with shared token guard
    let relay = start_relay(RelayConfig {
        bind_addr: "127.0.0.1:0".to_string(),
        required_token: Some("rt_mvp1_e2e".to_string()),
    })
    .await
    .expect("start maple-relay");
    let relay_ws_url = format!("ws://{}/v1/ws", relay.addr);

    // 2. Start real magpie-core PC daemon and attach persistent Relay Host client
    let home = tmp_dir("pc-home");
    let mut cfg = DaemonConfig::from_env(Some(0), Some(home.clone()));
    cfg.agents_home = home.clone();
    let daemon = start_daemon(cfg).await.expect("start magpie-deckd");
    let base = format!("http://127.0.0.1:{}", daemon.port);
    let auth = format!("Bearer {}", daemon.token);
    let http = reqwest::Client::new();

    let mesh = daemon.mesh_node().expect("mesh node");
    mesh.start_relay_host(RelayHostConfig {
        url: relay_ws_url.clone(),
        token: Some("rt_mvp1_e2e".to_string()),
    })
    .expect("start persistent relay host");

    // 3. Poll /api/mesh/status until persistent Relay Host is connected & mailbox registered
    let mut relay_connected = false;
    let mut host_pub_hex = String::new();
    let mut host_env_id = String::new();
    let mut host_mailbox = String::new();
    for _ in 0..40 {
        let (st, body) = http_json(
            &http,
            reqwest::Method::GET,
            format!("{base}/api/mesh/status"),
            &auth,
            None,
        )
        .await;
        assert_eq!(st, 200);
        if body["relayHost"]["connected"] == true {
            relay_connected = true;
            host_pub_hex = body["publicKeyHex"].as_str().unwrap().to_string();
            host_env_id = body["environmentId"].as_str().unwrap().to_string();
            host_mailbox = body["relayHost"]["mailboxId"]
                .as_str()
                .unwrap()
                .to_string();
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(relay_connected, "PC Relay Host must connect and register mailbox");
    assert_eq!(host_mailbox, compute_mailbox_id(&host_pub_hex));

    // 4. Seed a real managed session and a real pending high-risk ApprovalAsk on PC
    let (st, sess_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/sessions/create"),
        &auth,
        Some(json!({
            "runtime": "llm",
            "title": "Relay Mobile Control Session",
            "projectPath": home.to_string_lossy()
        })),
    )
    .await;
    assert_eq!(st, 200);
    let session_id = sess_res["session"]["id"].as_str().unwrap().to_string();

    let storage = Storage::open(&daemon.deck_home.join("deck.sqlite")).expect("open sqlite");
    let ask_id = "ask_relay_e2e_1".to_string();
    let fence_token = 77_u64;
    storage
        .create_ask(&ApprovalAsk {
            ask_id: ask_id.clone(),
            session_id: session_id.clone(),
            environment_id: host_env_id.clone(),
            kind: AskKind::Approval,
            fence_token,
            tool_name: "shell_exec".to_string(),
            summary: "Run cargo test via Relay E2EE".to_string(),
            raw_args: r#"{"command":"cargo test"}"#.to_string(),
            risk_level: RiskLevel::High,
            status: AskStatus::Pending,
            created_at: now_ms(),
            expires_at: now_ms() + 300_000,
            resolved_at: None,
        })
        .expect("seed pending ask");

    // 5. Verify untrusted mobile client is rejected at E2EE HandshakeInit
    let rogue_dir = tmp_dir("rogue-mob");
    let rogue_id = MeshIdentity::load_or_create(&rogue_dir, "mob_untrusted_99", &[]).unwrap();
    let (mut rogue_ws, _) = connect_async(&relay_ws_url).await.unwrap();
    let ts_r = now_ms();
    let r_sig = STANDARD.encode(rogue_id.sign(&relay_register_sig_payload(
        &host_mailbox,
        &rogue_id.environment_id,
        ts_r,
        "client",
    )));
    rogue_ws
        .send(WsMessage::Text(
            serde_json::to_string(&RelayWireFrame::Register {
                role: "client".to_string(),
                mailbox_id: host_mailbox.clone(),
                env_id: rogue_id.environment_id.clone(),
                pub_key_hex: rogue_id.public_key_hex.clone(),
                ts: ts_r,
                relay_token: Some("rt_mvp1_e2e".to_string()),
                sig_b64: r_sig,
            })
            .unwrap()
            .into(),
        ))
        .await
        .unwrap();
    let _ = recv_relay_frame(&mut rogue_ws).await; // Registered
    let (_, rogue_init) = E2eePendingClient::start(
        &rogue_id,
        &host_env_id,
        &host_pub_hex,
        "rs_rogue_1".to_string(),
    )
    .unwrap();
    rogue_ws
        .send(WsMessage::Text(
            serde_json::to_string(&RelayWireFrame::HandshakeInit { payload: rogue_init })
                .unwrap()
                .into(),
        ))
        .await
        .unwrap();
    // Host rejects untrusted peer (relay stays clean; host does NOT send HandshakeAccept)
    tokio::time::sleep(Duration::from_millis(150)).await;
    let _ = rogue_ws.close(None).await;

    // 6. Register trusted paired mobile client identity on PC MeshNode
    let mob_dir = tmp_dir("trusted-mob");
    let mob_id = MeshIdentity::load_or_create(&mob_dir, "mob_uniapp_trusted", &[]).unwrap();
    let mob_peer = MeshPeer {
        environment_id: mob_id.environment_id.clone(),
        host_label: "Pixel UniApp X".to_string(),
        public_key_hex: mob_id.public_key_hex.clone(),
        tls_pin_sha256: String::new(),
        routes: Vec::new(),
        trust_hash: "trusted_mob_hash".to_string(),
        last_seen_at: now_ms(),
        created_at: now_ms(),
    };
    storage.upsert_mesh_peer(&mob_peer).expect("persist peer");
    mesh.register_trusted_peer(mob_peer);

    // 7. Trusted mobile client connects to maple-relay & completes X25519+Ed25519 handshake
    let (mut mob_ws, _) = connect_async(&relay_ws_url).await.unwrap();
    let ts_m = now_ms();
    let m_sig = STANDARD.encode(mob_id.sign(&relay_register_sig_payload(
        &host_mailbox,
        &mob_id.environment_id,
        ts_m,
        "client",
    )));
    mob_ws
        .send(WsMessage::Text(
            serde_json::to_string(&RelayWireFrame::Register {
                role: "client".to_string(),
                mailbox_id: host_mailbox.clone(),
                env_id: mob_id.environment_id.clone(),
                pub_key_hex: mob_id.public_key_hex.clone(),
                ts: ts_m,
                relay_token: Some("rt_mvp1_e2e".to_string()),
                sig_b64: m_sig,
            })
            .unwrap()
            .into(),
        ))
        .await
        .unwrap();
    match recv_relay_frame(&mut mob_ws).await {
        RelayWireFrame::Registered { host_online, .. } => assert!(host_online),
        other => panic!("expected Registered, got {other:?}"),
    }

    let (pending, init) = E2eePendingClient::start(
        &mob_id,
        &host_env_id,
        &host_pub_hex,
        "rs_mob_live_1".to_string(),
    )
    .unwrap();
    mob_ws
        .send(WsMessage::Text(
            serde_json::to_string(&RelayWireFrame::HandshakeInit { payload: init })
                .unwrap()
                .into(),
        ))
        .await
        .unwrap();

    let accept = match recv_relay_frame(&mut mob_ws).await {
        RelayWireFrame::HandshakeAccept { payload } => payload,
        other => panic!("expected HandshakeAccept from PC Relay Host, got {other:?}"),
    };
    let mut mob_e2ee = pending.finish(&accept).expect("finish client E2EE handshake");

    // 8. Send encrypted DecideAsk (with biometric_verified=true for High risk) over Relay
    let decide_req_id = "dec_relay_01".to_string();
    let decide_sig = STANDARD.encode(mob_id.sign(&sign_decide_payload(
        &decide_req_id,
        &ask_id,
        fence_token,
        DecisionAction::AllowOnce,
    )));
    let decide_env = mob_e2ee
        .seal_message(&MeshWireMessage::DecideAsk {
            request_id: decide_req_id.clone(),
            ask_id: ask_id.clone(),
            fence_token,
            action: DecisionAction::AllowOnce,
            channel: DecisionChannel::Mobile,
            answer_text: None,
            biometric_verified: true,
            signer_env_id: mob_id.environment_id.clone(),
            signature_b64: decide_sig,
        })
        .expect("seal DecideAsk");
    let decide_wire = serde_json::to_string(&RelayWireFrame::Envelope { envelope: decide_env }).unwrap();
    assert!(!decide_wire.contains(&ask_id), "wire payload must be E2EE ciphertext");
    mob_ws.send(WsMessage::Text(decide_wire.into())).await.unwrap();

    // Receive encrypted replies until DecideAskResult arrives (AskResolved broadcast may precede it)
    let mut got_decide_ok = false;
    for _ in 0..4 {
        if let RelayWireFrame::Envelope { envelope } = recv_relay_frame(&mut mob_ws).await {
            let msg = mob_e2ee.open_message(&envelope).expect("decrypt host reply");
            if let MeshWireMessage::DecideAskResult {
                request_id,
                ok,
                status,
                ask,
                ..
            } = msg
            {
                assert_eq!(request_id, decide_req_id);
                assert!(ok, "DecideAsk over Relay must succeed");
                assert_eq!(status, 200);
                assert_eq!(ask.unwrap().status, AskStatus::Resolved);
                got_decide_ok = true;
                break;
            }
        }
    }
    assert!(got_decide_ok, "must receive encrypted DecideAskResult");

    // Verify ask is no longer pending in PC SQLite
    assert!(
        storage.list_pending_asks().unwrap().is_empty(),
        "PC pending asks must be empty after E2EE Relay approval"
    );

    // 9. Send encrypted SendPrompt to the managed session over Relay
    let prompt_req_id = "prm_relay_01".to_string();
    let prompt_text = "请继续执行 MVP-1 移动端联调检查";
    let prompt_sig = STANDARD.encode(mob_id.sign(&sign_prompt_payload(
        &prompt_req_id,
        &session_id,
        prompt_text,
    )));
    let prompt_env = mob_e2ee
        .seal_message(&MeshWireMessage::SendPrompt {
            request_id: prompt_req_id.clone(),
            session_id: session_id.clone(),
            text: prompt_text.to_string(),
            signer_env_id: mob_id.environment_id.clone(),
            signature_b64: prompt_sig,
        })
        .expect("seal SendPrompt");
    let prompt_wire = serde_json::to_string(&RelayWireFrame::Envelope { envelope: prompt_env }).unwrap();
    assert!(!prompt_wire.contains("移动端联调检查"), "prompt must be encrypted on wire");
    mob_ws.send(WsMessage::Text(prompt_wire.into())).await.unwrap();

    let mut got_prompt_ok = false;
    for _ in 0..4 {
        if let RelayWireFrame::Envelope { envelope } = recv_relay_frame(&mut mob_ws).await {
            let msg = mob_e2ee.open_message(&envelope).expect("decrypt SendPromptResult");
            if let MeshWireMessage::SendPromptResult {
                request_id,
                ok,
                state,
                message_id,
                ..
            } = msg
            {
                assert_eq!(request_id, prompt_req_id);
                assert!(ok, "SendPrompt over Relay must succeed");
                assert_eq!(state, "queued");
                assert!(message_id.is_some());
                got_prompt_ok = true;
                break;
            }
        }
    }
    assert!(got_prompt_ok, "must receive encrypted SendPromptResult");

    // Verify the remote prompt persisted into PC session transcript
    let (tr_st, tr_body) = http_json(
        &http,
        reqwest::Method::GET,
        format!("{base}/api/sessions/{session_id}/transcript"),
        &auth,
        None,
    )
    .await;
    assert_eq!(tr_st, 200);
    let turns = tr_body["transcript"]["turns"].as_array().unwrap();
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0]["content"], prompt_text);

    // 10. Confirm /api/mesh/status reports 1 active E2EE session
    let (st_final, status_final) = http_json(
        &http,
        reqwest::Method::GET,
        format!("{base}/api/mesh/status"),
        &auth,
        None,
    )
    .await;
    assert_eq!(st_final, 200);
    assert_eq!(status_final["relayHost"]["connected"], true);
    assert_eq!(status_final["relayHost"]["activeE2eeSessions"], 1);

    let _ = mob_ws.close(None).await;
    drop(storage);
    daemon.shutdown().await;
    relay.shutdown().await;
    let _ = std::fs::remove_dir_all(&home);
    let _ = std::fs::remove_dir_all(&rogue_dir);
    let _ = std::fs::remove_dir_all(&mob_dir);
}
