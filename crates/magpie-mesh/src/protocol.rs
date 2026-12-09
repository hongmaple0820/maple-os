use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use magpie_contracts::approvals::{ApprovalAsk, AskStatus, DecisionAction, DecisionChannel};
use magpie_contracts::honesty::UnifiedSession;
use magpie_contracts::mesh::{validate_remote_mesh_url, MeshPeer, PairingPayload};
use qrcode::render::svg;
use qrcode::QrCode;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct NodeSnapshotPayload {
    pub environment_id: String,
    pub host_label: String,
    pub at: u64,
    #[serde(default)]
    pub sessions: Vec<UnifiedSession>,
    #[serde(default)]
    pub asks: Vec<ApprovalAsk>,
    #[serde(default)]
    pub quotas: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum MeshWireMessage {
    Challenge {
        nonce_b64: String,
        server_env_id: String,
        server_pub_hex: String,
        host_label: String,
    },
    Auth {
        client_env_id: String,
        client_pub_hex: String,
        host_label: String,
        signature_b64: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        one_time_secret: Option<String>,
        snapshot: NodeSnapshotPayload,
    },
    AuthOk {
        server_env_id: String,
        host_label: String,
        trusted_peers: Vec<MeshPeer>,
        snapshot: NodeSnapshotPayload,
    },
    AuthError {
        code: String,
        message: String,
    },
    SnapshotSync {
        snapshot: NodeSnapshotPayload,
    },
    DecideAsk {
        request_id: String,
        ask_id: String,
        fence_token: u64,
        action: DecisionAction,
        channel: DecisionChannel,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        answer_text: Option<String>,
        #[serde(default)]
        biometric_verified: bool,
        signer_env_id: String,
        signature_b64: String,
    },
    DecideAskResult {
        request_id: String,
        ok: bool,
        status: u16,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        code: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ask: Option<ApprovalAsk>,
    },
    AskResolved {
        ask_id: String,
        status: AskStatus,
        fence_token: u64,
        environment_id: String,
    },
    SendPrompt {
        request_id: String,
        session_id: String,
        text: String,
        signer_env_id: String,
        signature_b64: String,
    },
    SendPromptResult {
        request_id: String,
        ok: bool,
        state: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    PtySpawn {
        request_id: String,
        cwd: String,
        cols: u16,
        rows: u16,
        signer_env_id: String,
        signature_b64: String,
    },
    PtySpawnResult {
        request_id: String,
        ok: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pty_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    PtyInput {
        pty_id: String,
        data_b64: String,
    },
    PtyOutput {
        pty_id: String,
        data_b64: String,
    },
    PtyResize {
        pty_id: String,
        cols: u16,
        rows: u16,
    },
    PtyKill {
        pty_id: String,
    },
    Ping {
        ts: u64,
    },
    Pong {
        ts: u64,
    },
}

/// Encodes pairing payload exclusively inside the URL fragment (`#pair=...`) so proxies/logs never receive secrets.
pub fn encode_pairing_uri(payload: &PairingPayload) -> Result<String, String> {
    let json = serde_json::to_vec(payload).map_err(|e| e.to_string())?;
    let encoded = URL_SAFE_NO_PAD.encode(json);
    Ok(format!("magpie-deck://pair#pair={encoded}"))
}

/// Parses a `#pair=...` pairing URI (never accepting secret in query string) and rejects non-TLS routes.
pub fn parse_pairing_uri(raw: &str) -> Result<PairingPayload, String> {
    let trimmed = raw.trim();
    if trimmed.contains("?pair=") || trimmed.contains("&pair=") {
        return Err("pairing secret must be placed strictly in URL fragment (#pair=), not query parameters".to_string());
    }
    let payload = if let Some((_, frag)) = trimmed.split_once('#') {
        let token = frag
            .split('&')
            .find_map(|kv| kv.strip_prefix("pair="))
            .ok_or_else(|| "missing `#pair=` token in pairing URI".to_string())?;
        let bytes = URL_SAFE_NO_PAD
            .decode(token.trim())
            .map_err(|e| format!("invalid base64url `#pair=` token: {e}"))?;
        serde_json::from_slice::<PairingPayload>(&bytes)
            .map_err(|e| format!("invalid pairing JSON payload: {e}"))?
    } else if trimmed.starts_with('{') {
        serde_json::from_str::<PairingPayload>(trimmed)
            .map_err(|e| format!("invalid pairing JSON payload: {e}"))?
    } else {
        return Err("expected `magpie-deck://pair#pair=...` URI".to_string());
    };

    if payload.routes.is_empty() {
        return Err("pairing payload must include at least one wss:// route".to_string());
    }
    for r in &payload.routes {
        validate_remote_mesh_url(&r.url)?;
    }
    Ok(payload)
}

/// Anti-downgrade, expiry, and anti-loopback validation against local node identity.
pub fn validate_pairing_against_local(
    payload: &PairingPayload,
    local_env_id: &str,
    local_pub_hex: &str,
    now_ms: u64,
) -> Result<(), String> {
    if payload.environment_id.trim().is_empty() || payload.public_key_hex.trim().is_empty() {
        return Err("pairing payload missing environmentId or publicKeyHex".to_string());
    }
    if payload.environment_id == local_env_id || payload.public_key_hex == local_pub_hex {
        return Err(
            "loopback pairing rejected: target node identity matches local host".to_string(),
        );
    }
    if payload.expires_at > 0 && now_ms > payload.expires_at {
        return Err("pairing QR payload has expired".to_string());
    }
    for r in &payload.routes {
        validate_remote_mesh_url(&r.url)?;
    }
    Ok(())
}

pub fn render_pairing_qr_svg(uri: &str) -> Result<String, String> {
    let code = QrCode::new(uri.as_bytes()).map_err(|e| format!("QR generation failed: {e}"))?;
    Ok(code
        .render::<svg::Color>()
        .min_dimensions(180, 180)
        .dark_color(svg::Color("#111318"))
        .light_color(svg::Color("#ffffff"))
        .build())
}

pub fn sign_decide_payload(
    request_id: &str,
    ask_id: &str,
    fence_token: u64,
    action: DecisionAction,
) -> Vec<u8> {
    format!("{request_id}:{ask_id}:{fence_token}:{action:?}").into_bytes()
}

pub fn sign_prompt_payload(request_id: &str, session_id: &str, text: &str) -> Vec<u8> {
    format!("{request_id}:{session_id}:{text}").into_bytes()
}

pub fn sign_pty_spawn_payload(request_id: &str, cwd: &str, cols: u16, rows: u16) -> Vec<u8> {
    format!("{request_id}:{cwd}:{cols}:{rows}").into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_messages_serialize_with_camel_case_fields_matching_flutter() {
        let ch = serde_json::to_value(MeshWireMessage::Challenge {
            nonce_b64: "abc".into(),
            server_env_id: "env_1".into(),
            server_pub_hex: "deadbeef".into(),
            host_label: "Home".into(),
        })
        .unwrap();
        assert_eq!(ch["type"], "challenge");
        assert_eq!(ch["nonceB64"], "abc");
        assert_eq!(ch["serverEnvId"], "env_1");
        assert_eq!(ch["serverPubHex"], "deadbeef");
        assert_eq!(ch["hostLabel"], "Home");

        let da = serde_json::to_value(MeshWireMessage::DecideAsk {
            request_id: "r1".into(),
            ask_id: "a1".into(),
            fence_token: 3,
            action: DecisionAction::AllowOnce,
            channel: DecisionChannel::Mobile,
            answer_text: Some("yes".into()),
            biometric_verified: true,
            signer_env_id: "mob".into(),
            signature_b64: "sig".into(),
        })
        .unwrap();
        assert_eq!(da["type"], "decide-ask");
        assert_eq!(da["requestId"], "r1");
        assert_eq!(da["askId"], "a1");
        assert_eq!(da["fenceToken"], 3);
        assert_eq!(da["biometricVerified"], true);
        assert_eq!(da["signerEnvId"], "mob");
        assert_eq!(da["signatureB64"], "sig");

        let ps = serde_json::to_value(MeshWireMessage::PtySpawn {
            request_id: "p1".into(),
            cwd: "/repo".into(),
            cols: 96,
            rows: 24,
            signer_env_id: "mob".into(),
            signature_b64: "sig2".into(),
        })
        .unwrap();
        assert_eq!(ps["type"], "pty-spawn");
        assert_eq!(ps["requestId"], "p1");
        assert_eq!(ps["signerEnvId"], "mob");
        assert_eq!(ps["signatureB64"], "sig2");

        let psr = serde_json::to_value(MeshWireMessage::PtySpawnResult {
            request_id: "p1".into(),
            ok: true,
            pty_id: Some("pty_123".into()),
            error: None,
        })
        .unwrap();
        assert_eq!(psr["type"], "pty-spawn-result");
        assert_eq!(psr["requestId"], "p1");
        assert_eq!(psr["ptyId"], "pty_123");

        let pi = serde_json::to_value(MeshWireMessage::PtyInput {
            pty_id: "pty_123".into(),
            data_b64: "aGk=".into(),
        })
        .unwrap();
        assert_eq!(pi["type"], "pty-input");
        assert_eq!(pi["ptyId"], "pty_123");
        assert_eq!(pi["dataB64"], "aGk=");

        let po = serde_json::to_value(MeshWireMessage::PtyOutput {
            pty_id: "pty_123".into(),
            data_b64: "b2s=".into(),
        })
        .unwrap();
        assert_eq!(po["type"], "pty-output");
        assert_eq!(po["ptyId"], "pty_123");
        assert_eq!(po["dataB64"], "b2s=");

        let pr = serde_json::to_value(MeshWireMessage::PtyResize {
            pty_id: "pty_123".into(),
            cols: 120,
            rows: 32,
        })
        .unwrap();
        assert_eq!(pr["type"], "pty-resize");
        assert_eq!(pr["ptyId"], "pty_123");

        let pk = serde_json::to_value(MeshWireMessage::PtyKill {
            pty_id: "pty_123".into(),
        })
        .unwrap();
        assert_eq!(pk["type"], "pty-kill");
        assert_eq!(pk["ptyId"], "pty_123");
    }
}
