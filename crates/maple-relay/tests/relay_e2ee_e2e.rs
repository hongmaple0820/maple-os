use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use magpie_contracts::approvals::{DecisionAction, DecisionChannel};
use magpie_mesh::e2ee::{
    compute_mailbox_id, relay_register_sig_payload, E2eePendingClient, E2eeSession, RelayWireFrame,
};
use magpie_mesh::identity::MeshIdentity;
use magpie_mesh::protocol::MeshWireMessage;
use maple_relay::{start_relay, RelayConfig};
use tokio_tungstenite::{connect_async, tungstenite::Message};

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

fn tmp_id(label: &str, env_id: &str) -> (MeshIdentity, PathBuf) {
    let dir = std::env::temp_dir().join(format!(
        "maple-relay-e2e-{label}-{}",
        uuid::Uuid::new_v4().simple()
    ));
    let id = MeshIdentity::load_or_create(&dir, env_id, &[]).expect("create identity");
    (id, dir)
}

async fn recv_frame<S>(rx: &mut S) -> RelayWireFrame
where
    S: StreamExt<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    while let Some(Ok(msg)) = rx.next().await {
        if let Message::Text(t) = msg {
            return serde_json::from_str(&t).expect("parse RelayWireFrame");
        }
    }
    panic!("websocket closed unexpectedly");
}

#[tokio::test]
async fn relay_blind_forwards_e2ee_handshake_and_encrypted_approvals_while_blocking_hijack() {
    let relay = start_relay(RelayConfig {
        bind_addr: "127.0.0.1:0".to_string(),
        required_token: Some("rt_secret_test".to_string()),
    })
    .await
    .expect("start relay");

    let ws_url = format!("ws://{}/v1/ws", relay.addr);
    let (host_id, host_dir) = tmp_id("host", "env_pc_home");
    let (client_id, client_dir) = tmp_id("client", "mob_uniapp_01");
    let (attacker_id, attacker_dir) = tmp_id("attacker", "env_evil");
    let mailbox_id = compute_mailbox_id(&host_id.public_key_hex);

    // 1. Attacker attempting to hijack host's mailboxId must be rejected
    let (mut atk_ws, _) = connect_async(&ws_url).await.expect("connect attacker");
    let ts = now_ms();
    let atk_sig = STANDARD.encode(attacker_id.sign(&relay_register_sig_payload(
        &mailbox_id,
        &attacker_id.environment_id,
        ts,
        "host",
    )));
    let atk_reg = RelayWireFrame::Register {
        role: "host".to_string(),
        mailbox_id: mailbox_id.clone(),
        env_id: attacker_id.environment_id.clone(),
        pub_key_hex: attacker_id.public_key_hex.clone(),
        ts,
        relay_token: Some("rt_secret_test".to_string()),
        sig_b64: atk_sig,
    };
    atk_ws
        .send(Message::Text(serde_json::to_string(&atk_reg).unwrap().into()))
        .await
        .unwrap();
    match recv_frame(&mut atk_ws).await {
        RelayWireFrame::Error { code, .. } => assert_eq!(code, "MAILBOX_OWNERSHIP_FAILED"),
        other => panic!("expected MAILBOX_OWNERSHIP_FAILED, got {other:?}"),
    }
    let _ = atk_ws.close(None).await;

    // 2. Legitimate PC Host registers its mailbox
    let (mut host_ws, _) = connect_async(&ws_url).await.expect("connect host");
    let ts_h = now_ms();
    let host_sig = STANDARD.encode(host_id.sign(&relay_register_sig_payload(
        &mailbox_id,
        &host_id.environment_id,
        ts_h,
        "host",
    )));
    host_ws
        .send(Message::Text(
            serde_json::to_string(&RelayWireFrame::Register {
                role: "host".to_string(),
                mailbox_id: mailbox_id.clone(),
                env_id: host_id.environment_id.clone(),
                pub_key_hex: host_id.public_key_hex.clone(),
                ts: ts_h,
                relay_token: Some("rt_secret_test".to_string()),
                sig_b64: host_sig,
            })
            .unwrap()
            .into(),
        ))
        .await
        .unwrap();
    match recv_frame(&mut host_ws).await {
        RelayWireFrame::Registered { host_online, .. } => assert!(host_online),
        other => panic!("expected Registered for host, got {other:?}"),
    }

    // 3. Mobile / WeChat Client registers to the same mailbox
    let (mut client_ws, _) = connect_async(&ws_url).await.expect("connect client");
    let ts_c = now_ms();
    let client_sig = STANDARD.encode(client_id.sign(&relay_register_sig_payload(
        &mailbox_id,
        &client_id.environment_id,
        ts_c,
        "client",
    )));
    client_ws
        .send(Message::Text(
            serde_json::to_string(&RelayWireFrame::Register {
                role: "client".to_string(),
                mailbox_id: mailbox_id.clone(),
                env_id: client_id.environment_id.clone(),
                pub_key_hex: client_id.public_key_hex.clone(),
                ts: ts_c,
                relay_token: Some("rt_secret_test".to_string()),
                sig_b64: client_sig,
            })
            .unwrap()
            .into(),
        ))
        .await
        .unwrap();
    match recv_frame(&mut client_ws).await {
        RelayWireFrame::Registered { host_online, .. } => assert!(host_online),
        other => panic!("expected Registered for client, got {other:?}"),
    }

    // 4. Forward-secret E2EE X25519 + Ed25519 handshake through the blind relay
    let (pending, init) = E2eePendingClient::start(
        &client_id,
        &host_id.environment_id,
        &host_id.public_key_hex,
        "rs_relay_e2e_1".to_string(),
    )
    .expect("start client e2ee");

    client_ws
        .send(Message::Text(
            serde_json::to_string(&RelayWireFrame::HandshakeInit { payload: init })
                .unwrap()
                .into(),
        ))
        .await
        .unwrap();

    let host_recv_init = match recv_frame(&mut host_ws).await {
        RelayWireFrame::HandshakeInit { payload } => payload,
        other => panic!("expected HandshakeInit on host, got {other:?}"),
    };
    let (mut host_sess, accept) =
        E2eeSession::accept_handshake(&host_id, &client_id.public_key_hex, &host_recv_init)
            .expect("host accept handshake");

    host_ws
        .send(Message::Text(
            serde_json::to_string(&RelayWireFrame::HandshakeAccept { payload: accept })
                .unwrap()
                .into(),
        ))
        .await
        .unwrap();

    let client_recv_accept = match recv_frame(&mut client_ws).await {
        RelayWireFrame::HandshakeAccept { payload } => payload,
        other => panic!("expected HandshakeAccept on client, got {other:?}"),
    };
    let mut client_sess = pending
        .finish(&client_recv_accept)
        .expect("client finish handshake");

    // 5. Client sends encrypted DecideAsk; verify wire text contains ZERO plaintext secrets
    let secret_answer = "APPROVE_TOP_SECRET_MARKER_991";
    let decide_msg = MeshWireMessage::DecideAsk {
        request_id: "req_1".to_string(),
        ask_id: "ask_high_7".to_string(),
        fence_token: 42,
        action: DecisionAction::AllowOnce,
        channel: DecisionChannel::Mobile,
        answer_text: Some(secret_answer.to_string()),
        biometric_verified: true,
        signer_env_id: client_id.environment_id.clone(),
        signature_b64: "sig_inner".to_string(),
    };
    let env = client_sess.seal_message(&decide_msg).expect("seal decide");
    let wire_json = serde_json::to_string(&RelayWireFrame::Envelope { envelope: env }).unwrap();
    assert!(
        !wire_json.contains(secret_answer),
        "relay wire frame must never contain plaintext answer"
    );
    assert!(
        !wire_json.contains("ask_high_7"),
        "relay wire frame must never leak askId in plaintext"
    );

    client_ws
        .send(Message::Text(wire_json.into()))
        .await
        .unwrap();

    let host_env = match recv_frame(&mut host_ws).await {
        RelayWireFrame::Envelope { envelope } => envelope,
        other => panic!("expected Envelope on host, got {other:?}"),
    };
    let decrypted = host_sess.open_message(&host_env).expect("host decrypt");
    match decrypted {
        MeshWireMessage::DecideAsk {
            ask_id,
            fence_token,
            answer_text,
            biometric_verified,
            ..
        } => {
            assert_eq!(ask_id, "ask_high_7");
            assert_eq!(fence_token, 42);
            assert_eq!(answer_text.as_deref(), Some(secret_answer));
            assert!(biometric_verified);
        }
        other => panic!("unexpected decrypted message: {other:?}"),
    }

    let _ = client_ws.close(None).await;
    let _ = host_ws.close(None).await;
    relay.shutdown().await;
    let _ = std::fs::remove_dir_all(host_dir);
    let _ = std::fs::remove_dir_all(client_dir);
    let _ = std::fs::remove_dir_all(attacker_dir);
}
