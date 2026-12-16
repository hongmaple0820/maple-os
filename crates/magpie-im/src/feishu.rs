use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use magpie_contracts::approvals::ApprovalAsk;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

/// Standard RFC 2104 HMAC-SHA256 implemented over `sha2::Sha256`.
pub fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    const BLOCK_SIZE: usize = 64;
    let mut key_block = [0u8; BLOCK_SIZE];
    if key.len() > BLOCK_SIZE {
        let hashed = Sha256::digest(key);
        key_block[..32].copy_from_slice(&hashed);
    } else {
        key_block[..key.len()].copy_from_slice(key);
    }

    let mut ipad = [0x36u8; BLOCK_SIZE];
    let mut opad = [0x5cu8; BLOCK_SIZE];
    for i in 0..BLOCK_SIZE {
        ipad[i] ^= key_block[i];
        opad[i] ^= key_block[i];
    }

    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(data);
    let inner_hash = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_hash);
    let out = outer.finalize();
    let mut result = [0u8; 32];
    result.copy_from_slice(&out);
    result
}

/// Official Feishu/Lark Custom Bot webhook signature:
/// `base64(HMAC_SHA256(key = "{timestamp_sec}\n{secret}", data = b""))`.
pub fn sign_feishu_webhook(timestamp_sec: i64, secret: &str) -> String {
    let string_to_sign = format!("{timestamp_sec}\n{secret}");
    let mac = hmac_sha256(string_to_sign.as_bytes(), b"");
    STANDARD.encode(mac)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeishuInboundEvent {
    Challenge(String),
    Message {
        sender_open_id: String,
        display_name: String,
        chat_id: String,
        is_group: bool,
        text: String,
    },
    Ignored,
}

/// Parses Feishu Event Subscription v2 JSON payload (supports `url_verification` and `im.message.receive_v1`).
pub fn parse_feishu_event(
    payload: &Value,
    expected_verification_token: Option<&str>,
) -> Result<FeishuInboundEvent, String> {
    if let Some(expected) = expected_verification_token
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let incoming = payload
            .get("token")
            .and_then(|v| v.as_str())
            .or_else(|| {
                payload
                    .get("header")
                    .and_then(|h| h.get("token"))
                    .and_then(|v| v.as_str())
            })
            .unwrap_or("");
        if incoming != expected {
            return Err("INVALID_FEISHU_VERIFICATION_TOKEN".to_string());
        }
    }

    if payload.get("type").and_then(|v| v.as_str()) == Some("url_verification") {
        let challenge = payload
            .get("challenge")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        return Ok(FeishuInboundEvent::Challenge(challenge));
    }

    let event_type = payload
        .get("header")
        .and_then(|h| h.get("event_type"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if event_type != "im.message.receive_v1" {
        return Ok(FeishuInboundEvent::Ignored);
    }

    let Some(event) = payload.get("event") else {
        return Ok(FeishuInboundEvent::Ignored);
    };
    let sender_open_id = event
        .pointer("/sender/sender_id/open_id")
        .or_else(|| event.pointer("/sender/sender_id/user_id"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if sender_open_id.is_empty() {
        return Ok(FeishuInboundEvent::Ignored);
    }
    let chat_type = event
        .pointer("/message/chat_type")
        .and_then(|v| v.as_str())
        .unwrap_or("group");
    let is_group = !chat_type.eq_ignore_ascii_case("p2p");
    let chat_id = event
        .pointer("/message/chat_id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let raw_content = event
        .pointer("/message/content")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let text = serde_json::from_str::<Value>(raw_content)
        .ok()
        .and_then(|v| v.get("text").and_then(|t| t.as_str()).map(str::to_string))
        .unwrap_or_else(|| raw_content.to_string())
        .trim()
        .to_string();
    if text.is_empty() {
        return Ok(FeishuInboundEvent::Ignored);
    }

    Ok(FeishuInboundEvent::Message {
        display_name: sender_open_id.clone(),
        sender_open_id,
        chat_id,
        is_group,
        text,
    })
}

pub fn build_feishu_text_payload(text: &str) -> Value {
    json!({
        "msg_type": "text",
        "content": { "text": text }
    })
}

pub fn build_feishu_ask_card(ask: &ApprovalAsk) -> Value {
    let high_risk = ask.risk_level.is_high_risk();
    let header_title = if high_risk {
        format!("MapleOS 高危审批拦截 (rk>=2) #{}", ask.fence_token)
    } else {
        format!("MapleOS 待批审批 #{}", ask.fence_token)
    };
    let template = if high_risk { "red" } else { "orange" };
    let action_hint = if high_risk {
        format!(
            "**高危熔断已激活**：IM 渠道禁止一键放行，请回到 PC/移动端确认，或私聊回复 `#{} deny` 拒绝。",
            ask.fence_token
        )
    } else {
        format!(
            "请私聊机器人回复 `#{} allow` 批准本次，或 `#{} deny` 拒绝。",
            ask.fence_token, ask.fence_token
        )
    };

    json!({
        "msg_type": "interactive",
        "card": {
            "header": {
                "title": { "tag": "plain_text", "content": header_title },
                "template": template
            },
            "elements": [
                {
                    "tag": "markdown",
                    "content": format!(
                        "**工具**: `{}`\n**风险等级**: `{:?}`\n**摘要**: {}\n\n{}",
                        ask.tool_name, ask.risk_level, ask.summary, action_hint
                    )
                }
            ]
        }
    })
}

pub async fn push_feishu_webhook(
    http: &reqwest::Client,
    webhook_url: &str,
    secret: Option<&str>,
    mut payload: Value,
) -> Result<Value, String> {
    let url = webhook_url.trim();
    if url.is_empty() {
        return Err("Feishu webhookUrl is not configured".to_string());
    }
    if let Some(sec) = secret.map(str::trim).filter(|s| !s.is_empty()) {
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let sign = sign_feishu_webhook(ts, sec);
        if let Some(obj) = payload.as_object_mut() {
            obj.insert("timestamp".to_string(), json!(ts.to_string()));
            obj.insert("sign".to_string(), json!(sign));
        }
    }

    let resp = http
        .post(url)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(payload.to_string())
        .send()
        .await
        .map_err(|e| format!("Feishu webhook request failed: {e}"))?;
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!("Feishu webhook HTTP {}: {}", status.as_u16(), body));
    }
    Ok(serde_json::from_str(&body).unwrap_or_else(|_| json!({ "raw": body })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use magpie_contracts::approvals::{AskKind, AskStatus, RiskLevel};

    #[test]
    fn feishu_signature_and_event_parsing_work_and_enforces_token() {
        let sig = sign_feishu_webhook(1_700_000_000, "test_secret");
        assert!(!sig.is_empty());
        assert_eq!(sig, sign_feishu_webhook(1_700_000_000, "test_secret"));

        let challenge_payload = json!({
            "type": "url_verification",
            "token": "verify_tok",
            "challenge": "ch_12345"
        });
        assert_eq!(
            parse_feishu_event(&challenge_payload, Some("verify_tok")).unwrap(),
            FeishuInboundEvent::Challenge("ch_12345".to_string())
        );
        assert!(parse_feishu_event(&challenge_payload, Some("wrong_tok")).is_err());

        let dm_payload = json!({
            "schema": "2.0",
            "header": { "event_type": "im.message.receive_v1", "token": "verify_tok" },
            "event": {
                "sender": { "sender_id": { "open_id": "ou_alice" } },
                "message": {
                    "chat_id": "oc_1",
                    "chat_type": "p2p",
                    "content": "{\"text\":\"/bind 123456\"}"
                }
            }
        });
        assert_eq!(
            parse_feishu_event(&dm_payload, Some("verify_tok")).unwrap(),
            FeishuInboundEvent::Message {
                sender_open_id: "ou_alice".to_string(),
                display_name: "ou_alice".to_string(),
                chat_id: "oc_1".to_string(),
                is_group: false,
                text: "/bind 123456".to_string(),
            }
        );

        let ask = ApprovalAsk {
            ask_id: "ask_1".to_string(),
            session_id: "s1".to_string(),
            environment_id: "env_1".to_string(),
            kind: AskKind::Approval,
            fence_token: 9,
            tool_name: "Bash".to_string(),
            summary: "rm -rf".to_string(),
            raw_args: "rm -rf".to_string(),
            risk_level: RiskLevel::Critical,
            status: AskStatus::Pending,
            created_at: 1,
            expires_at: 2,
            resolved_at: None,
        };
        let card = build_feishu_ask_card(&ask);
        assert_eq!(card["card"]["header"]["template"], "red");
        assert!(card["card"]["elements"][0]["content"]
            .as_str()
            .unwrap()
            .contains("#9 deny"));
    }
}
