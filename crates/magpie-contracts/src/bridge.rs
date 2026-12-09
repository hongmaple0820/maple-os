use serde::{Deserialize, Serialize};

/// Protocol version spoken over `~/.magpie-deck/daemon.lock` + `/api/bridge/handshake`.
pub const BRIDGE_PROTOCOL_VERSION: u32 = 1;

/// Exact 10 MCP tools exposed by `magpie-hud` and proxied by `magpie-deckd`.
pub const ALL_10_MCP_TOOLS: [&str; 10] = [
    "list_sessions",
    "send_message",
    "start_session",
    "get_message",
    "list_quotas",
    "get_usage_summary",
    "update_hud_settings",
    "get_reset_radar",
    "get_ai_briefing",
    "get_free_token_deals",
];

/// Lock file schema written to `~/.magpie-deck/daemon.lock`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaemonLock {
    pub version: u32,
    pub pid: u32,
    pub environment_id: String,
    pub host_name: String,
    pub http_port: u16,
    #[serde(default)]
    pub ws_port: u16,
    #[serde(default)]
    pub capabilities: Vec<String>,
    pub started_at: u64,
}

/// Request sent by `magpie-hud` to `POST /api/bridge/handshake`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeHandshakeRequest {
    pub protocol_version: u32,
    pub client_plugin: String,
}

/// Response returned by `magpie-deckd` on `POST /api/bridge/handshake`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeHandshakeResponse {
    pub ok: bool,
    pub protocol_version: u32,
    pub daemon_version: String,
    pub environment_id: String,
    pub host_name: String,
    pub capabilities: Vec<String>,
    pub mcp_tools: Vec<String>,
}

/// Standard structured error envelope returned by `POST /api/mcp/:tool`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpErrorResponse {
    pub ok: bool,
    pub code: String,
    pub error: String,
}

/// Bridge connection status surfaced by `/api/lifecycle`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeStatus {
    pub connected: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub http_port: Option<u16>,
}
