use std::io::Write;
use std::sync::{Arc, Mutex};

use flate2::write::ZlibEncoder;
use flate2::Compression;
use futures_util::{SinkExt, StreamExt};
use magpie_contracts::approvals::{
    validate_approval_decision, ApprovalAsk, AskKind, AskStatus, DecisionAction, DecisionChannel,
    DecisionError, DecisionRequest, RiskLevel,
};
use magpie_im::{
    build_wecom_template_card, compute_wecom_signature, decrypt_wecom_message,
    encode_bilibili_packet, encrypt_wecom_message, parse_wecom_plaintext, verify_wecom_signature,
    DanmakuPetEvent, ImBindingEntry, ImChannel, ImDelegate, ImHub,
};
use serde_json::json;
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message as WsMessage;

struct MockImDelegate {
    bindings: Mutex<Vec<ImBindingEntry>>,
    asks: Mutex<Vec<ApprovalAsk>>,
    prompts: Mutex<Vec<String>>,
    pet_events: Mutex<Vec<DanmakuPetEvent>>,
}

impl MockImDelegate {
    fn new() -> Self {
        Self {
            bindings: Mutex::new(Vec::new()),
            asks: Mutex::new(vec![
                ApprovalAsk {
                    ask_id: "ask_low".to_string(),
                    session_id: "s1".to_string(),
                    environment_id: "env_local".to_string(),
                    kind: AskKind::Approval,
                    fence_token: 10,
                    tool_name: "Bash".to_string(),
                    summary: "cargo check".to_string(),
                    raw_args: "cargo check".to_string(),
                    risk_level: RiskLevel::Low,
                    status: AskStatus::Pending,
                    created_at: 1000,
                    expires_at: 9_999_999_999_999,
                    resolved_at: None,
                },
                ApprovalAsk {
                    ask_id: "ask_high".to_string(),
                    session_id: "s1".to_string(),
                    environment_id: "env_local".to_string(),
                    kind: AskKind::Approval,
                    fence_token: 11,
                    tool_name: "Bash".to_string(),
                    summary: "rm -rf /tmp/prod".to_string(),
                    raw_args: "rm -rf /tmp/prod".to_string(),
                    risk_level: RiskLevel::Critical,
                    status: AskStatus::Pending,
                    created_at: 1000,
                    expires_at: 9_999_999_999_999,
                    resolved_at: None,
                },
            ]),
            prompts: Mutex::new(Vec::new()),
            pet_events: Mutex::new(Vec::new()),
        }
    }
}

impl ImDelegate for MockImDelegate {
    fn list_bindings(&self) -> Vec<ImBindingEntry> {
        self.bindings.lock().unwrap().clone()
    }

    fn save_binding(&self, entry: ImBindingEntry) -> Result<(), String> {
        self.bindings.lock().unwrap().push(entry);
        Ok(())
    }

    fn pending_asks(&self) -> Vec<ApprovalAsk> {
        self.asks
            .lock()
            .unwrap()
            .iter()
            .filter(|a| a.status == AskStatus::Pending)
            .cloned()
            .collect()
    }

    fn decide_ask_from_im(
        &self,
        ask_id: String,
        fence_token: u64,
        action: DecisionAction,
        answer_text: Option<String>,
    ) -> Result<ApprovalAsk, DecisionError> {
        let mut asks = self.asks.lock().unwrap();
        let idx = asks
            .iter()
            .position(|a| a.ask_id == ask_id)
            .ok_or(DecisionError::AskNotFound {
                ask_id: ask_id.clone(),
            })?;
        let req = DecisionRequest {
            ask_id,
            fence_token,
            action,
            channel: DecisionChannel::Im,
            answer_text,
            biometric_verified: false,
        };
        validate_approval_decision(&asks[idx], &req)?;
        asks[idx].status = AskStatus::Resolved;
        asks[idx].resolved_at = Some(2000);
        Ok(asks[idx].clone())
    }

    fn prompt_latest_session(&self, text: String) -> Result<String, String> {
        self.prompts.lock().unwrap().push(text);
        Ok("msg_im_1".to_string())
    }

    fn emit_danmaku_to_pet_stage(&self, event: DanmakuPetEvent) {
        self.pet_events.lock().unwrap().push(event);
    }

    fn on_im_event(&self, _kind: &str, _detail: serde_json::Value) {}
}

#[test]
fn wecom_aes256_cbc_32byte_pkcs7_sha1_and_high_risk_template_card() {
    let token = "magpie_wecom_tok";
    // 43-char EncodingAESKey decodes to 32 random bytes
    let aes_key = "abcdefghijklmnopqrstuvwxyz0123456789ABCDEFG";
    let xml = "<xml><FromUserName><![CDATA[hongmaple]]></FromUserName><MsgType><![CDATA[text]]></MsgType><Content><![CDATA[#10 批准]]></Content></xml>";

    let cipher = encrypt_wecom_message(aes_key, xml, "ww_corp_1").unwrap();
    let sig = compute_wecom_signature(token, "1700000", "nonce9", &cipher);
    assert!(verify_wecom_signature(token, "1700000", "nonce9", &cipher, &sig));
    assert!(!verify_wecom_signature(token, "1700000", "nonce9", &cipher, "deadbeef"));

    let plain = decrypt_wecom_message(aes_key, &cipher, Some("ww_corp_1")).unwrap();
    let ev = parse_wecom_plaintext(&plain).unwrap();
    assert_eq!(ev.from_user, "hongmaple");
    assert_eq!(ev.content, "#10 批准");
    assert!(!ev.is_group);

    let critical_ask = ApprovalAsk {
        ask_id: "ask_high".to_string(),
        session_id: "s1".to_string(),
        environment_id: "env_local".to_string(),
        kind: AskKind::Approval,
        fence_token: 11,
        tool_name: "Bash".to_string(),
        summary: "rm -rf /".to_string(),
        raw_args: "rm -rf /".to_string(),
        risk_level: RiskLevel::Critical,
        status: AskStatus::Pending,
        created_at: 1000,
        expires_at: 9_999_999_999_999,
        resolved_at: None,
    };
    let card = build_wecom_template_card("hongmaple", 1000002, &critical_ask);
    let buttons = card["template_card"]["button_list"].as_array().unwrap();
    assert_eq!(buttons.len(), 1, "high-risk card must omit Approve button on IM");
    assert_eq!(buttons[0]["text"], "拒绝");
}

#[tokio::test]
async fn onebot_ws_bind_high_risk_breaker_group_block_and_danmaku_pet_isolation() {
    let del = Arc::new(MockImDelegate::new());
    let hub = ImHub::new(del.clone());
    let challenge = hub.issue_bind_code(Some(ImChannel::QqOnebot));

    // 1. Mock local OneBot v11 server
    let ob_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let ob_port = ob_listener.local_addr().unwrap().port();
    let code_for_srv = challenge.code.clone();

    let srv_handle = tokio::spawn(async move {
        let (stream, _) = ob_listener.accept().await.unwrap();
        let ws = tokio_tungstenite::accept_async(stream).await.unwrap();
        let (mut sink, mut rx) = ws.split();

        // Group approval must be blocked silently & increment blocked counter
        let grp = json!({
            "post_type": "message",
            "message_type": "group",
            "group_id": 628043364,
            "user_id": 2496155694_i64,
            "raw_message": "#10 allow"
        });
        sink.send(WsMessage::Text(grp.to_string().into())).await.unwrap();

        // Private /bind <code>
        let bind_ev = json!({
            "post_type": "message",
            "message_type": "private",
            "user_id": 2496155694_i64,
            "sender": { "nickname": "鸿枫" },
            "raw_message": format!("/bind {code_for_srv}")
        });
        sink.send(WsMessage::Text(bind_ev.to_string().into())).await.unwrap();
        let r1 = rx.next().await.unwrap().unwrap().into_text().unwrap();
        assert!(r1.contains("绑定成功"));

        // Private low-risk #10 批准 succeeds
        let low_ev = json!({
            "post_type": "message",
            "message_type": "private",
            "user_id": 2496155694_i64,
            "raw_message": "#10 批准"
        });
        sink.send(WsMessage::Text(low_ev.to_string().into())).await.unwrap();
        let r2 = rx.next().await.unwrap().unwrap().into_text().unwrap();
        assert!(r2.contains("已处置 #10"));

        // Private critical #11 allow blocked by circuit breaker
        let high_ev = json!({
            "post_type": "message",
            "message_type": "private",
            "user_id": 2496155694_i64,
            "raw_message": "#11 allow"
        });
        sink.send(WsMessage::Text(high_ev.to_string().into())).await.unwrap();
        let r3 = rx.next().await.unwrap().unwrap().into_text().unwrap();
        assert!(r3.contains("HIGH_RISK_CIRCUIT_BREAKER"));
    });

    hub.start_onebot_worker(format!("ws://127.0.0.1:{ob_port}/"), None);
    srv_handle.await.unwrap();

    let st = hub.status();
    assert_eq!(st.blocked_group_commands, 1);
    assert_eq!(st.blocked_high_risk_approvals, 1);
    assert_eq!(st.bindings_count, 1);
    assert_eq!(del.asks.lock().unwrap()[0].status, AskStatus::Resolved);
    assert_eq!(del.asks.lock().unwrap()[1].status, AskStatus::Pending);

    // 2. Mock local Bilibili Live Danmaku binary WS (proto_ver=2 zlib) attempting `#11 allow` -> ONLY pet stage!
    let bili_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let bili_port = bili_listener.local_addr().unwrap().port();
    let bili_srv = tokio::spawn(async move {
        let (stream, _) = bili_listener.accept().await.unwrap();
        let ws = tokio_tungstenite::accept_async(stream).await.unwrap();
        let (mut sink, mut rx) = ws.split();
        let _auth = rx.next().await.unwrap().unwrap();

        let danmu_json = json!({
            "cmd": "DANMU_MSG",
            "info": [[], "#11 allow", [12345, "水友A"]]
        })
        .to_string();
        let inner = encode_bilibili_packet(0, 5, danmu_json.as_bytes());
        let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
        enc.write_all(&inner).unwrap();
        let compressed = enc.finish().unwrap();
        let outer = encode_bilibili_packet(2, 5, &compressed);
        sink.send(WsMessage::Binary(outer.into())).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(80)).await;
    });

    hub.start_bilibili_live_worker(format!("ws://127.0.0.1:{bili_port}/sub"), 778899);
    bili_srv.await.unwrap();

    // Wait briefly for danmaku callback delivery
    tokio::time::sleep(std::time::Duration::from_millis(60)).await;
    assert_eq!(del.pet_events.lock().unwrap().len(), 1);
    assert_eq!(del.pet_events.lock().unwrap()[0].text, "#11 allow");
    // Critical ask #11 MUST still be pending (danmaku physically cannot approve or mutate sessions!)
    assert_eq!(del.asks.lock().unwrap()[1].status, AskStatus::Pending);

    hub.shutdown();
}
