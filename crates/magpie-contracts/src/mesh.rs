use serde::{Deserialize, Serialize};

/// Hard cap on wearable compressed sync frames (Vela / Wear Engine / Watch).
pub const MAX_WEARABLE_FRAME_BYTES: usize = 512;

/// Discovery route transport type for multi-PC P2P mesh.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MeshRouteType {
    Tailscale,
    Mdns,
    Relay,
    Custom,
}

/// Reachable WSS route for a paired peer host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeshRoute {
    #[serde(rename = "type")]
    pub route_type: MeshRouteType,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latency_ms: Option<u32>,
}

/// Persisted peer identity with pinned TLS certificate fingerprint (TOFU).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeshPeer {
    pub environment_id: String,
    pub host_label: String,
    pub public_key_hex: String,
    pub tls_pin_sha256: String,
    pub routes: Vec<MeshRoute>,
    pub trust_hash: String,
    pub last_seen_at: u64,
    pub created_at: u64,
}

/// Zero-trust E2EE public relay hint embedded in QR pairing payload (optional).
/// The relay server never possesses session keys and only blind-forwards AEAD envelopes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayHint {
    pub url: String,
    pub mailbox_id: String,
    pub host_x25519_pub_hex: String,
    pub relay_token: String,
    pub lease_expires_at: u64,
}

/// QR pairing payload placed exclusively in URL fragment (`#pair=...`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingPayload {
    pub environment_id: String,
    pub host_label: String,
    pub public_key_hex: String,
    pub tls_pin_sha256: String,
    pub routes: Vec<MeshRoute>,
    pub one_time_secret: String,
    pub expires_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relay: Option<RelayHint>,
}

/// Validates that remote mesh URLs never downgrade to plaintext `http://` or `ws://`.
pub fn validate_remote_mesh_url(url: &str) -> Result<(), String> {
    let lower = url.trim().to_ascii_lowercase();
    if lower.starts_with("wss://") || lower.starts_with("https://") {
        Ok(())
    } else {
        Err(format!(
            "remote mesh route `{url}` must use wss:// or https:// (plaintext downgrade forbidden)"
        ))
    }
}

/// Compact ask summary carried inside `< 512` byte wearable frame.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WearableAskSummary {
    pub id: String,
    pub ft: u64,
    pub nd: String,
    pub ag: String,
    pub rk: u8,
    pub sm: String,
}

/// Compact wearable status frame (`<= 512` bytes UTF-8 JSON).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WearableCompactFrame {
    pub v: u8,
    pub ts: u64,
    pub busy: u16,
    #[serde(rename = "qMin")]
    pub q_min: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ask: Option<WearableAskSummary>,
}

/// Serializes a compact wearable frame and enforces the strict `<= 512` byte limit.
pub fn encode_compact_frame(frame: &WearableCompactFrame) -> Result<String, String> {
    let json = serde_json::to_string(frame).map_err(|err| err.to_string())?;
    if json.len() > MAX_WEARABLE_FRAME_BYTES {
        return Err(format!(
            "wearable compact frame exceeded {MAX_WEARABLE_FRAME_BYTES} bytes (got {} bytes)",
            json.len()
        ));
    }
    Ok(json)
}

/// Tactile Morse vibration patterns reserved strictly for phone-side haptics & Tier-2 wrist micro-apps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HapticWaveform {
    TaskCompleted,
    PendingNormalAsk,
    HighRiskOrLowQuota,
    PaperPlaneCollab,
}

impl HapticWaveform {
    pub const fn pattern_ms(self) -> &'static [u16] {
        match self {
            Self::TaskCompleted => &[60],
            Self::PendingNormalAsk => &[80, 90, 80, 90, 220],
            Self::HighRiskOrLowQuota => &[280, 80, 280, 80, 280],
            Self::PaperPlaneCollab => &[45, 70, 45],
        }
    }
}
