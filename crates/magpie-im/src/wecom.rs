use aes::Aes256;
use base64::alphabet;
use base64::engine::general_purpose::STANDARD;
use base64::engine::{GeneralPurpose, GeneralPurposeConfig};
use base64::Engine;
use cipher::block_padding::NoPadding;
use cipher::{BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use magpie_contracts::approvals::ApprovalAsk;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha1::{Digest, Sha1};

type Aes256CbcDec = cbc::Decryptor<Aes256>;
type Aes256CbcEnc = cbc::Encryptor<Aes256>;

const WECOM_PKCS7_BLOCK: usize = 32;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct WecomIncomingEvent {
    pub from_user: String,
    pub msg_type: String,
    pub content: String,
    pub event_key: String,
    pub chat_id: Option<String>,
    pub is_group: bool,
}

/// Computes WeCom / WeChat KF SHA-1 signature over lexicographically sorted `[token, timestamp, nonce, encrypt]`.
pub fn compute_wecom_signature(
    token: &str,
    timestamp: &str,
    nonce: &str,
    encrypt: &str,
) -> String {
    let mut parts = [token, timestamp, nonce, encrypt];
    parts.sort();
    let joined = parts.concat();
    let mut hasher = Sha1::new();
    hasher.update(joined.as_bytes());
    hex::encode(hasher.finalize())
}

pub fn verify_wecom_signature(
    token: &str,
    timestamp: &str,
    nonce: &str,
    encrypt: &str,
    expected_sig: &str,
) -> bool {
    if token.trim().is_empty() || expected_sig.trim().is_empty() {
        return false;
    }
    let actual = compute_wecom_signature(token, timestamp, nonce, encrypt);
    actual.eq_ignore_ascii_case(expected_sig.trim())
}

fn decode_encoding_aes_key(encoding_aes_key: &str) -> Result<[u8; 32], String> {
    let clean = encoding_aes_key.trim().trim_end_matches('=');
    let padded = format!("{clean}=");
    let engine = GeneralPurpose::new(
        &alphabet::STANDARD,
        GeneralPurposeConfig::new().with_decode_allow_trailing_bits(true),
    );
    let raw = engine
        .decode(padded.as_bytes())
        .map_err(|e| format!("invalid encodingAesKey base64: {e}"))?;
    if raw.len() != 32 {
        return Err(format!("encodingAesKey must decode to 32 bytes, got {}", raw.len()));
    }
    let mut out = [0u8; 32];
    out.copy_from_slice(&raw);
    Ok(out)
}

fn pkcs7_pad_32(data: &[u8]) -> Vec<u8> {
    let rem = data.len() % WECOM_PKCS7_BLOCK;
    let pad_len = if rem == 0 {
        WECOM_PKCS7_BLOCK
    } else {
        WECOM_PKCS7_BLOCK - rem
    };
    let mut out = Vec::with_capacity(data.len() + pad_len);
    out.extend_from_slice(data);
    out.resize(data.len() + pad_len, pad_len as u8);
    out
}

fn pkcs7_unpad_32(data: &[u8]) -> Result<&[u8], String> {
    let Some(&last) = data.last() else {
        return Err("empty decrypted buffer".to_string());
    };
    let pad = last as usize;
    if pad == 0 || pad > WECOM_PKCS7_BLOCK || pad > data.len() {
        return Err("invalid 32-byte PKCS#7 padding".to_string());
    }
    for &b in &data[data.len() - pad..] {
        if b as usize != pad {
            return Err("corrupted PKCS#7 padding byte".to_string());
        }
    }
    Ok(&data[..data.len() - pad])
}

/// Encrypts WeCom callback plaintext using AES-256-CBC + 32-byte PKCS#7 padding.
pub fn encrypt_wecom_message(
    encoding_aes_key: &str,
    plaintext: &str,
    receive_id: &str,
) -> Result<String, String> {
    let key = decode_encoding_aes_key(encoding_aes_key)?;
    let mut iv = [0u8; 16];
    iv.copy_from_slice(&key[..16]);

    let mut random16 = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut random16);
    let msg_bytes = plaintext.as_bytes();
    let msg_len_be = (msg_bytes.len() as u32).to_be_bytes();

    let mut raw = Vec::with_capacity(20 + msg_bytes.len() + receive_id.len() + WECOM_PKCS7_BLOCK);
    raw.extend_from_slice(&random16);
    raw.extend_from_slice(&msg_len_be);
    raw.extend_from_slice(msg_bytes);
    raw.extend_from_slice(receive_id.as_bytes());
    let mut buf = pkcs7_pad_32(&raw);
    let len = buf.len();

    let ct = Aes256CbcEnc::new_from_slices(&key, &iv)
        .map_err(|e| e.to_string())?
        .encrypt_padded_mut::<NoPadding>(&mut buf, len)
        .map_err(|e| format!("wecom AES encrypt failed: {e}"))?;
    Ok(STANDARD.encode(ct))
}

/// Decrypts WeCom / WeChat KF encrypted payload and verifies trailing `receive_id` if provided.
pub fn decrypt_wecom_message(
    encoding_aes_key: &str,
    encrypted_b64: &str,
    expected_receive_id: Option<&str>,
) -> Result<String, String> {
    let key = decode_encoding_aes_key(encoding_aes_key)?;
    let mut iv = [0u8; 16];
    iv.copy_from_slice(&key[..16]);

    let mut buf = STANDARD
        .decode(encrypted_b64.trim().as_bytes())
        .map_err(|e| format!("invalid encrypted base64: {e}"))?;
    if buf.is_empty() || buf.len() % 16 != 0 {
        return Err("invalid ciphertext length for AES-256-CBC".to_string());
    }

    let pt = Aes256CbcDec::new_from_slices(&key, &iv)
        .map_err(|e| e.to_string())?
        .decrypt_padded_mut::<NoPadding>(&mut buf)
        .map_err(|e| format!("wecom AES decrypt failed: {e}"))?;
    let unpadded = pkcs7_unpad_32(pt)?;
    if unpadded.len() < 20 {
        return Err("decrypted WeCom envelope shorter than 20 bytes".to_string());
    }
    let msg_len = u32::from_be_bytes([unpadded[16], unpadded[17], unpadded[18], unpadded[19]]) as usize;
    let body_end = 20usize.saturating_add(msg_len);
    if body_end > unpadded.len() {
        return Err("WeCom message length exceeds decrypted payload".to_string());
    }
    let msg_str = std::str::from_utf8(&unpadded[20..body_end])
        .map_err(|e| format!("decrypted WeCom body is not UTF-8: {e}"))?
        .to_string();
    let recv_id = std::str::from_utf8(&unpadded[body_end..]).unwrap_or("");
    if let Some(expected) = expected_receive_id {
        if !expected.is_empty() && recv_id != expected {
            return Err(format!("WeCom ReceiveId mismatch: expected `{expected}`, got `{recv_id}`"));
        }
    }
    Ok(msg_str)
}

pub fn extract_xml_tag(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let rest = &xml[start..];
    let end = rest.find(&close)?;
    let inner = rest[..end].trim();
    if let Some(stripped) = inner.strip_prefix("<![CDATA[").and_then(|s| s.strip_suffix("]]>")) {
        Some(stripped.to_string())
    } else {
        Some(inner.to_string())
    }
}

pub fn parse_wecom_plaintext(raw: &str) -> Result<WecomIncomingEvent, String> {
    let trimmed = raw.trim();
    if trimmed.starts_with('{') {
        let v: Value = serde_json::from_str(trimmed).map_err(|e| format!("bad WeChat KF JSON: {e}"))?;
        let from_user = v
            .get("FromUserName")
            .or_else(|| v.get("external_userid"))
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let msg_type = v
            .get("MsgType")
            .or_else(|| v.get("msgtype"))
            .and_then(|x| x.as_str())
            .unwrap_or("text")
            .to_string();
        let content = v
            .get("Content")
            .or_else(|| v.pointer("/text/content"))
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let event_key = v
            .get("EventKey")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let chat_id = v
            .get("ChatId")
            .and_then(|x| x.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        return Ok(WecomIncomingEvent {
            from_user,
            msg_type,
            content,
            event_key,
            is_group: chat_id.is_some(),
            chat_id,
        });
    }

    let from_user = extract_xml_tag(trimmed, "FromUserName").unwrap_or_default();
    let msg_type = extract_xml_tag(trimmed, "MsgType").unwrap_or_else(|| "text".to_string());
    let content = extract_xml_tag(trimmed, "Content").unwrap_or_default();
    let event_key = extract_xml_tag(trimmed, "EventKey").unwrap_or_default();
    let chat_id = extract_xml_tag(trimmed, "ChatId").filter(|s| !s.is_empty());
    Ok(WecomIncomingEvent {
        from_user,
        msg_type,
        content,
        event_key,
        is_group: chat_id.is_some(),
        chat_id,
    })
}

/// Builds interactive WeCom `template_card` (`button_interaction`), omitting Approve on `rk >= 2`.
pub fn build_wecom_template_card(to_user: &str, agent_id: i64, ask: &ApprovalAsk) -> Value {
    let high_risk = ask.risk_level.is_high_risk();
    let mut buttons = Vec::new();
    if !high_risk {
        buttons.push(json!({
            "text": format!("批准 #{}", ask.fence_token),
            "style": 1,
            "key": format!("allow:{}:{}", ask.ask_id, ask.fence_token)
        }));
    }
    buttons.push(json!({
        "text": "拒绝",
        "style": 3,
        "key": format!("deny:{}:{}", ask.ask_id, ask.fence_token)
    }));

    json!({
        "touser": to_user,
        "msgtype": "template_card",
        "agentid": agent_id,
        "template_card": {
            "card_type": "button_interaction",
            "main_title": {
                "title": if high_risk {
                    format!("[高危拦截 rk>=2] {}", ask.tool_name)
                } else {
                    format!("待批审批 #{} · {}", ask.fence_token, ask.tool_name)
                },
                "desc": ask.environment_id
            },
            "sub_title_text": if high_risk {
                format!("{} (请回手机/PC确认；IM 仅可拒绝)", ask.summary)
            } else {
                ask.summary.clone()
            },
            "button_list": buttons
        }
    })
}

pub fn build_wecom_text_message(to_user: &str, agent_id: i64, text: &str) -> Value {
    json!({
        "touser": to_user,
        "msgtype": "text",
        "agentid": agent_id,
        "text": {
            "content": text
        }
    })
}

pub async fn push_wecom_message(
    http: &reqwest::Client,
    corp_id: &str,
    corp_secret: &str,
    payload: &Value,
) -> Result<Value, String> {
    push_wecom_message_with_base(
        http,
        "https://qyapi.weixin.qq.com",
        corp_id,
        corp_secret,
        payload,
    )
    .await
}

pub async fn push_wecom_message_with_base(
    http: &reqwest::Client,
    api_base: &str,
    corp_id: &str,
    corp_secret: &str,
    payload: &Value,
) -> Result<Value, String> {
    let base = api_base.trim().trim_end_matches('/');
    let base = if base.is_empty() {
        "https://qyapi.weixin.qq.com"
    } else {
        base
    };
    let token_url = format!("{base}/cgi-bin/gettoken?corpid={corp_id}&corpsecret={corp_secret}");
    let token_text = http
        .get(&token_url)
        .send()
        .await
        .map_err(|e| format!("WeCom gettoken failed: {e}"))?
        .text()
        .await
        .map_err(|e| format!("WeCom gettoken read failed: {e}"))?;
    let token_resp: Value = serde_json::from_str(&token_text)
        .map_err(|e| format!("WeCom gettoken parse failed: {e}"))?;
    let access_token = token_resp
        .get("access_token")
        .and_then(|v| v.as_str())
        .ok_or_else(|| format!("WeCom gettoken rejected: {token_resp}"))?;

    let send_url = format!("{base}/cgi-bin/message/send?access_token={access_token}");
    let payload_body = serde_json::to_string(payload)
        .map_err(|e| format!("WeCom payload serialize failed: {e}"))?;
    let send_text = http
        .post(&send_url)
        .header("Content-Type", "application/json")
        .body(payload_body)
        .send()
        .await
        .map_err(|e| format!("WeCom message/send failed: {e}"))?
        .text()
        .await
        .map_err(|e| format!("WeCom message/send read failed: {e}"))?;
    let send_resp: Value = serde_json::from_str(&send_text)
        .map_err(|e| format!("WeCom message/send parse failed: {e}"))?;
    Ok(send_resp)
}
