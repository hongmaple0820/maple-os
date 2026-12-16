use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use magpie_contracts::approvals::ApprovalAsk;
use serde_json::{json, Value};

use crate::feishu::hmac_sha256;

/// Official DingTalk Robot HMAC-SHA256 signature:
/// `base64(HMAC_SHA256(key = secret, data = "{timestamp_ms}\n{secret}"))`.
pub fn sign_dingtalk(timestamp_ms: i64, secret: &str) -> String {
    let string_to_sign = format!("{timestamp_ms}\n{secret}");
    let mac = hmac_sha256(secret.as_bytes(), string_to_sign.as_bytes());
    STANDARD.encode(mac)
}

pub fn verify_dingtalk_signature(timestamp_ms: i64, secret: &str, provided_sign: &str) -> bool {
    if secret.trim().is_empty() || provided_sign.trim().is_empty() {
        return false;
    }
    let expected = sign_dingtalk(timestamp_ms, secret);
    expected == provided_sign.trim()
}

fn percent_encode_component(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 12);
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DingTalkInboundMessage {
    pub sender_id: String,
    pub display_name: String,
    pub is_group: bool,
    pub text: String,
}

/// Parses DingTalk Outgoing Robot callback JSON payload.
pub fn parse_dingtalk_event(payload: &Value) -> Option<DingTalkInboundMessage> {
    let sender_id = payload
        .get("senderStaffId")
        .or_else(|| payload.get("senderId"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_string();
    let display_name = payload
        .get("senderNick")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&sender_id)
        .to_string();
    let conv_type = payload
        .get("conversationType")
        .and_then(|v| v.as_str())
        .unwrap_or("2");
    let is_group = conv_type != "1";
    let text = payload
        .pointer("/text/content")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_string();

    Some(DingTalkInboundMessage {
        sender_id,
        display_name,
        is_group,
        text,
    })
}

pub fn build_dingtalk_text_payload(text: &str) -> Value {
    json!({
        "msgtype": "text",
        "text": { "content": text }
    })
}

pub fn build_dingtalk_ask_markdown(ask: &ApprovalAsk) -> Value {
    let high_risk = ask.risk_level.is_high_risk();
    let title = if high_risk {
        format!("MapleOS 高危审批拦截 #{}", ask.fence_token)
    } else {
        format!("MapleOS 待批审批 #{}", ask.fence_token)
    };
    let footer = if high_risk {
        format!(
            "> **rk>=2 高危熔断**：钉钉渠道禁止一键放行，请在 PC/移动端确认，或私聊回复 `#{} deny` 拒绝。",
            ask.fence_token
        )
    } else {
        format!(
            "> 私聊机器人回复 `#{} allow` 批准本次，或 `#{} deny` 拒绝。",
            ask.fence_token, ask.fence_token
        )
    };
    let text = format!(
        "### {title}\n- **工具**: `{}`\n- **风险**: `{:?}`\n- **摘要**: {}\n\n{footer}",
        ask.tool_name, ask.risk_level, ask.summary
    );
    json!({
        "msgtype": "markdown",
        "markdown": {
            "title": title,
            "text": text
        }
    })
}

pub async fn push_dingtalk_webhook(
    http: &reqwest::Client,
    webhook_url: &str,
    secret: Option<&str>,
    payload: Value,
) -> Result<Value, String> {
    let base = webhook_url.trim();
    if base.is_empty() {
        return Err("DingTalk webhookUrl is not configured".to_string());
    }
    let final_url = if let Some(sec) = secret.map(str::trim).filter(|s| !s.is_empty()) {
        let ts_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        let sign = percent_encode_component(&sign_dingtalk(ts_ms, sec));
        let sep = if base.contains('?') { '&' } else { '?' };
        format!("{base}{sep}timestamp={ts_ms}&sign={sign}")
    } else {
        base.to_string()
    };

    let resp = http
        .post(&final_url)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(payload.to_string())
        .send()
        .await
        .map_err(|e| format!("DingTalk webhook request failed: {e}"))?;
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!("DingTalk webhook HTTP {}: {}", status.as_u16(), body));
    }
    Ok(serde_json::from_str(&body).unwrap_or_else(|_| json!({ "raw": body })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dingtalk_hmac_and_event_parsing_work() {
        let ts = 1_700_000_000_000_i64;
        let sig = sign_dingtalk(ts, "SEC_test_123");
        assert!(verify_dingtalk_signature(ts, "SEC_test_123", &sig));
        assert!(!verify_dingtalk_signature(ts, "SEC_test_123", "wrong_sig"));

        let dm = json!({
            "senderStaffId": "staff_42",
            "senderNick": "Alice",
            "conversationType": "1",
            "text": { "content": "  #5 allow  " }
        });
        let parsed = parse_dingtalk_event(&dm).unwrap();
        assert_eq!(parsed.sender_id, "staff_42");
        assert!(!parsed.is_group);
        assert_eq!(parsed.text, "#5 allow");

        let grp = json!({
            "senderId": "uid_99",
            "conversationType": "2",
            "text": { "content": "#5 allow" }
        });
        assert!(parse_dingtalk_event(&grp).unwrap().is_group);
    }
}
