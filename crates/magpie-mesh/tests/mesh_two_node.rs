use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use magpie_contracts::approvals::{
    validate_approval_decision, ApprovalAsk, AskKind, AskStatus, DecisionAction, DecisionChannel,
    DecisionError, DecisionRequest, RiskLevel,
};
use magpie_contracts::honesty::{
    OriginMode, SessionPhase, SessionSource, SourceKind, UnifiedSession,
};
use magpie_mesh::{
    encode_pairing_uri, parse_pairing_uri, validate_pairing_against_local, MeshDelegate, MeshNode,
    NodeSnapshotPayload, PromptRpcOutcome,
};
use serde_json::json;

struct MockNodeDelegate {
    env_id: String,
    host_label: String,
    sessions: Mutex<Vec<UnifiedSession>>,
    asks: Mutex<Vec<ApprovalAsk>>,
    updates: Mutex<usize>,
}

impl MockNodeDelegate {
    fn new(env_id: &str, host_label: &str, with_ask: bool) -> Self {
        let sessions = vec![UnifiedSession {
            id: format!("sess_{env_id}"),
            environment_id: env_id.to_string(),
            host_label: host_label.to_string(),
            client: "claude-code".to_string(),
            origin_mode: OriginMode::AttachedExternal,
            title: format!("{host_label} build task"),
            project_path: "/repo/magpie-deck".to_string(),
            worktree_path: None,
            phase: if with_ask {
                SessionPhase::Waiting
            } else {
                SessionPhase::Running
            },
            source: SessionSource {
                kind: SourceKind::Events,
                verified: true,
                observed_at: 1000,
            },
            unknown: None,
            last_seq: 12,
            updated_at: 1000,
        }];
        let asks = if with_ask {
            vec![ApprovalAsk {
                ask_id: "ask_remote_1".to_string(),
                session_id: format!("sess_{env_id}"),
                environment_id: env_id.to_string(),
                kind: AskKind::Approval,
                fence_token: 7,
                tool_name: "Bash".to_string(),
                summary: "Run cargo test".to_string(),
                raw_args: "cargo test".to_string(),
                risk_level: RiskLevel::Low,
                status: AskStatus::Pending,
                created_at: 1000,
                expires_at: 9_999_999_999_999,
                resolved_at: None,
            }]
        } else {
            Vec::new()
        };
        Self {
            env_id: env_id.to_string(),
            host_label: host_label.to_string(),
            sessions: Mutex::new(sessions),
            asks: Mutex::new(asks),
            updates: Mutex::new(0),
        }
    }
}

impl MeshDelegate for MockNodeDelegate {
    fn local_snapshot(&self) -> NodeSnapshotPayload {
        NodeSnapshotPayload {
            environment_id: self.env_id.clone(),
            host_label: self.host_label.clone(),
            at: 1000,
            sessions: self.sessions.lock().unwrap().clone(),
            asks: self.asks.lock().unwrap().clone(),
            quotas: json!({}),
            ..Default::default()
        }
    }

    fn handle_remote_decide(
        &self,
        ask_id: String,
        fence_token: u64,
        action: DecisionAction,
        channel: DecisionChannel,
        answer_text: Option<String>,
        biometric_verified: bool,
    ) -> Result<ApprovalAsk, DecisionError> {
        let mut asks = self.asks.lock().unwrap();
        let idx = asks
            .iter()
            .position(|a| a.ask_id == ask_id)
            .ok_or_else(|| DecisionError::AskNotFound {
                ask_id: ask_id.clone(),
            })?;
        let req = DecisionRequest {
            ask_id,
            fence_token,
            action,
            channel,
            answer_text,
            biometric_verified,
        };
        validate_approval_decision(&asks[idx], &req)?;
        asks[idx].status = AskStatus::Resolved;
        asks[idx].resolved_at = Some(2000);
        Ok(asks[idx].clone())
    }

    fn on_peer_update(&self, _env_id: &str) {
        *self.updates.lock().unwrap() += 1;
    }

    fn handle_remote_prompt(&self, session_id: String, text: String) -> PromptRpcOutcome {
        let mut sessions = self.sessions.lock().unwrap();
        if let Some(s) = sessions.iter_mut().find(|s| s.id == session_id) {
            s.last_seq += 1;
            return PromptRpcOutcome {
                ok: true,
                state: "queued".to_string(),
                message_id: Some(format!("msg_mock_{}_{}", session_id, text.len())),
                reason: None,
            };
        }
        PromptRpcOutcome {
            ok: false,
            state: "refused".to_string(),
            message_id: None,
            reason: Some("unknown session".to_string()),
        }
    }
}

#[tokio::test]
async fn two_node_pinned_tls_ed25519_mesh_roundtrip_and_security_guards() {
    let tmp = std::env::temp_dir().join(format!("magpie-mesh-it-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let home_a = tmp.join("home-pc");
    let work_b = tmp.join("work-pc");

    let del_a = Arc::new(MockNodeDelegate::new("env_home_4090", "Home-4090", false));
    let del_b = Arc::new(MockNodeDelegate::new("env_work_01", "Work-Station", true));

    let node_a = MeshNode::start(
        &home_a,
        "env_home_4090".to_string(),
        "Home-4090".to_string(),
        0,
        Vec::new(),
        del_a.clone(),
    )
    .await
    .expect("start node A");

    let node_b = MeshNode::start(
        &work_b,
        "env_work_01".to_string(),
        "Work-Station".to_string(),
        0,
        Vec::new(),
        del_b.clone(),
    )
    .await
    .expect("start node B");

    // 1. Pairing QR fragment & security checks (no plaintext, no query param, no loopback)
    let mut bundle_b = node_b
        .generate_pairing_bundle(120, true)
        .expect("pairing bundle");
    assert!(bundle_b.uri.starts_with("magpie-deck://pair#pair="));
    assert!(bundle_b.qr_svg.contains("<svg"));

    // Restrict bundle to exact loopback wss route so connection doesn't stall on LAN firewall
    bundle_b.payload.routes = vec![magpie_contracts::mesh::MeshRoute {
        route_type: magpie_contracts::mesh::MeshRouteType::Custom,
        url: format!("wss://127.0.0.1:{}/mesh/v1", node_b.mesh_port),
        latency_ms: None,
    }];
    let loopback_only_uri = encode_pairing_uri(&bundle_b.payload).unwrap();

    // Anti-loopback: node B cannot pair with itself
    let parsed_b = parse_pairing_uri(&loopback_only_uri).unwrap();
    let self_err = validate_pairing_against_local(
        &parsed_b,
        &node_b.identity.environment_id,
        &node_b.identity.public_key_hex,
        1000,
    )
    .unwrap_err();
    assert!(self_err.contains("loopback"));

    // Anti-downgrade: reject http:// or ws:// or ?pair= query placement
    let mut bad_payload = bundle_b.payload.clone();
    bad_payload.routes[0].url = format!("ws://127.0.0.1:{}/mesh/v1", node_b.mesh_port);
    let bad_uri = encode_pairing_uri(&bad_payload).unwrap();
    assert!(parse_pairing_uri(&bad_uri).is_err());
    assert!(parse_pairing_uri("magpie-deck://pair?pair=abc#pair=abc").is_err());

    // Wrong TLS pin fails handshake
    let mut bad_pin_payload = bundle_b.payload.clone();
    bad_pin_payload.tls_pin_sha256 = "0".repeat(64);
    let bad_pin_uri = encode_pairing_uri(&bad_pin_payload).unwrap();
    assert!(node_a.pair_with_uri(&bad_pin_uri).await.is_err());

    // 2. Real Pinned TLS + Ed25519 challenge pairing A -> B
    let peer_status = node_a
        .pair_with_uri(&loopback_only_uri)
        .await
        .expect("pair A -> B");
    assert!(peer_status.connected);
    assert_eq!(peer_status.peer.environment_id, "env_work_01");
    assert_eq!(node_a.aggregated_remote_sessions().len(), 1);
    assert_eq!(node_a.aggregated_remote_asks().len(), 1);

    // 3. Cross-node remote decision < 300ms + AskResolved disappearance
    let t0 = Instant::now();
    let outcome = node_a
        .decide_remote_ask(
            "env_work_01",
            "ask_remote_1".to_string(),
            7,
            DecisionAction::AllowOnce,
            DecisionChannel::Desktop,
            None,
            false,
        )
        .await
        .expect("remote decide");
    assert!(outcome.ok);
    assert_eq!(outcome.status, 200);
    assert!(t0.elapsed() < Duration::from_millis(300));

    // Wait briefly for AskResolved propagation to clear cached remote ask on node A
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(node_a.aggregated_remote_asks().is_empty());

    // Stale fence replay -> 409
    let replay = node_a
        .decide_remote_ask(
            "env_work_01",
            "ask_remote_1".to_string(),
            7,
            DecisionAction::AllowOnce,
            DecisionChannel::Desktop,
            None,
            false,
        )
        .await
        .expect("replay response");
    assert!(!replay.ok);
    assert_eq!(replay.status, 409);

    // 4. Remote SendPrompt + live broadcast_snapshot propagation
    let prompt_res = node_a
        .send_remote_prompt(
            "env_work_01",
            "sess_env_work_01".to_string(),
            "Run clippy check".to_string(),
        )
        .await
        .expect("send remote prompt");
    assert!(prompt_res.ok);
    assert_eq!(prompt_res.state, "queued");

    del_b.asks.lock().unwrap().push(ApprovalAsk {
        ask_id: "ask_pushed_2".to_string(),
        session_id: "sess_env_work_01".to_string(),
        environment_id: "env_work_01".to_string(),
        kind: AskKind::Question,
        fence_token: 8,
        tool_name: "AskUser".to_string(),
        summary: "Confirm target branch?".to_string(),
        raw_args: String::new(),
        risk_level: RiskLevel::Low,
        status: AskStatus::Pending,
        created_at: 2000,
        expires_at: 9_999_999_999_999,
        resolved_at: None,
    });
    node_b.broadcast_snapshot(del_b.local_snapshot());
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert!(node_a
        .aggregated_remote_asks()
        .iter()
        .any(|a| a.ask_id == "ask_pushed_2"));

    // 5. Unhandled remote PTY request propagates clean PTY_UNSUPPORTED without dropping connection
    let pty_res = node_a
        .spawn_remote_pty("env_work_01", "/repo".to_string(), 96, 24)
        .await
        .expect("pty rpc result");
    assert!(!pty_res.ok);
    assert_eq!(pty_res.error.as_deref(), Some("PTY_UNSUPPORTED"));

    // 6. Node epoch+seq advances monotonically and outbox is wired to deck_home
    let (e1, s1) = node_a.advance_seq();
    let (e2, s2) = node_a.advance_seq();
    assert_eq!(e1, e2);
    assert!(e1 > 0);
    assert_eq!(s2, s1 + 1);
    assert!(node_a.outbox().list().is_empty());

    node_a.shutdown();
    node_b.shutdown();
    let _ = std::fs::remove_dir_all(&tmp);
}
