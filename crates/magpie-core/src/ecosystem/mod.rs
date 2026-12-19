//! Stage 3 Ecosystem Runtime (`ecosystem`):
//! 1. `mcp_federation`: Auto-discovery + secret redaction + live stdio JSON-RPC mounting (`fed_*`) + `ui://` MCP Apps.
//! 2. `oauth21`: OAuth 2.1 + PKCE (`S256`) + RFC 8707 Resource Binding + RFC 7591 Dynamic Client Registration.
//! 3. `memloom_bridge`: Native zero-SQLite L0–L3 tiered memory & Anti-Rot 2.0 bridge (`@hongmaple0820/memloom` / `dsh-mnemon`).
//! 4. `compat_bridge`: OpenCode/Magpie v1 ESM sidecar (`magpie-nest`), `dsh-agent-pack`, and Claude/Codex/ZCode/Antigravity Hook adapter.

pub mod compat_bridge;
pub mod mcp_federation;
pub mod memloom_bridge;
pub mod oauth21;

use std::path::Path;
use std::sync::Arc;

use compat_bridge::CompatBridge;
use mcp_federation::McpFederationManager;
use memloom_bridge::MemloomBridge;
use oauth21::OAuth21Manager;

pub struct EcosystemManager {
    pub federation: Arc<McpFederationManager>,
    pub oauth21: Arc<OAuth21Manager>,
    pub memloom: Arc<MemloomBridge>,
    pub compat: Arc<CompatBridge>,
}

impl EcosystemManager {
    pub fn new(deck_home: &Path) -> Self {
        Self {
            federation: Arc::new(McpFederationManager::new(deck_home.to_path_buf())),
            oauth21: Arc::new(OAuth21Manager::new()),
            memloom: Arc::new(MemloomBridge::auto_detect()),
            compat: Arc::new(CompatBridge::new(deck_home.to_path_buf())),
        }
    }
}
