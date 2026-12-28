//! Native built-in Streamable HTTP MCP Gateway and Controlled Local Tool Executor for MapleOS.
//!
//! Self-contained inside `magpie-core` with zero external runtime dependencies (no external port 3333 process).
//! Design adopts a 4-tier permission ceiling (`readonly < workspace_write < execute < full`),
//! strict workspace path containment, monotonic `fenceToken` approval gating, and full SQLite auditability.

use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;
use std::time::Duration;

use axum::http::StatusCode;
use magpie_contracts::approvals::{ApprovalAsk, AskKind, AskStatus, DecisionAction, RiskLevel};
use magpie_contracts::domain::{ChatToolCall, ChatTurnRecord};
use magpie_contracts::honesty::SessionPhase;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::process::Command;
use uuid::Uuid;

use crate::risk::classify_command_risk;
use crate::scale_workflow::{sync_workflow_run_gate_counters, verify_workflow_run_gates};
use crate::server::{
    broadcast_local_snapshot_from, get_cached_or_fresh_agents, get_cached_or_fresh_sessions,
    get_cached_or_fresh_sessions_with_remote, now_ms, perform_send_message, AppState,
};
use crate::storage::{
    GatewayClientRecord, GatewayToolInvocationRecord, Storage, WorkflowEvidenceRecord,
};

pub const MCP_PROTOCOL_VERSION: &str = "2025-03-26";
const GATEWAY_POLICY_KV_KEY: &str = "mcp_gateway_policy_v1";
const MAX_READ_FILE_BYTES: usize = 512 * 1024;
const MAX_CMD_OUTPUT_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionLevel {
    Readonly,
    WorkspaceWrite,
    Execute,
    Full,
}

impl PermissionLevel {
    pub const fn rank(self) -> u8 {
        match self {
            Self::Readonly => 0,
            Self::WorkspaceWrite => 1,
            Self::Execute => 2,
            Self::Full => 3,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Readonly => "readonly",
            Self::WorkspaceWrite => "workspace_write",
            Self::Execute => "execute",
            Self::Full => "full",
        }
    }

    pub fn parse_str(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "readonly" | "read_only" => Some(Self::Readonly),
            "workspace_write" | "write" => Some(Self::WorkspaceWrite),
            "execute" | "exec" => Some(Self::Execute),
            "full" => Some(Self::Full),
            _ => None,
        }
    }

    pub fn clamp(self, max_level: Self) -> Self {
        if self.rank() <= max_level.rank() {
            self
        } else {
            max_level
        }
    }
}

/// Curated MCP tool exposure profile for external Agent clients (MVP-3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ToolProfile {
    #[default]
    All,
    Core,
    Coding,
    Ops,
    Workflows,
}

impl ToolProfile {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Core => "core",
            Self::Coding => "coding",
            Self::Ops => "ops",
            Self::Workflows => "workflows",
        }
    }

    pub fn parse_str(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "all" => Some(Self::All),
            "core" => Some(Self::Core),
            "coding" => Some(Self::Coding),
            "ops" => Some(Self::Ops),
            "workflows" | "workflow" => Some(Self::Workflows),
            _ => None,
        }
    }

    pub fn allows_tool(self, tool_name: &str) -> bool {
        let is_core = matches!(
            tool_name,
            "maple_status"
                | "maple_list_devices"
                | "maple_list_sessions"
                | "maple_list_agents"
                | "maple_permission"
                | "maple_get_invocation"
                | "maple_list_skills"
                | "maple_list_workflows"
                | "maple_workflow_list"
                | "maple_workflow_verify_gates"
        );
        match self {
            Self::All => true,
            Self::Core => is_core,
            Self::Coding => {
                is_core
                    || matches!(
                        tool_name,
                        "maple_read_file"
                            | "maple_list_dir"
                            | "maple_write_file"
                            | "maple_run_command"
                            | "maple_send_session_prompt"
                            | "maple_workflow_record_evidence"
                    )
            }
            Self::Ops => {
                is_core
                    || matches!(
                        tool_name,
                        "maple_read_file"
                            | "maple_list_dir"
                            | "maple_run_command"
                            | "maple_send_session_prompt"
                            | "maple_dispatch_device_task"
                            | "maple_launch_workflow"
                            | "maple_workflow_record_evidence"
                    )
            }
            Self::Workflows => matches!(
                tool_name,
                "maple_status"
                    | "maple_permission"
                    | "maple_get_invocation"
                    | "maple_list_skills"
                    | "maple_list_workflows"
                    | "maple_launch_workflow"
                    | "maple_workflow_list"
                    | "maple_workflow_verify_gates"
                    | "maple_workflow_record_evidence"
            ),
        }
    }
}

/// Authenticated principal injected into Axum request extensions by `require_bearer_auth`.
#[derive(Debug, Clone)]
pub enum ResolvedMcpPrincipal {
    HostAdmin,
    ScopedClient(Box<GatewayClientRecord>),
}

impl ResolvedMcpPrincipal {
    pub fn client_id_label(&self) -> Option<String> {
        match self {
            Self::HostAdmin => None,
            Self::ScopedClient(c) => Some(format!("gwclient:{}:{}", c.client_id, c.name)),
        }
    }

    pub fn is_scoped(&self) -> bool {
        matches!(self, Self::ScopedClient(_))
    }

    pub fn scoped_workspaces(&self) -> Vec<String> {
        match self {
            Self::HostAdmin => Vec::new(),
            Self::ScopedClient(c) => normalize_workspace_roots(c.allowed_workspaces.clone()),
        }
    }

    /// Computes effective permission ceiling: `min(host_policy, client_policy)`, and disables
    /// in-chat host permission mutation for external scoped clients.
    pub fn effective_policy(&self, host_policy: &GatewayPolicy) -> GatewayPolicy {
        match self {
            Self::HostAdmin => host_policy.clone(),
            Self::ScopedClient(c) => {
                let c_max =
                    PermissionLevel::parse_str(&c.max_level).unwrap_or(PermissionLevel::Readonly);
                let c_active = PermissionLevel::parse_str(&c.active_level)
                    .unwrap_or(PermissionLevel::Readonly)
                    .clamp(c_max);
                let eff_max = host_policy.max_level.clamp(c_max);
                let eff_active = host_policy.active_level.clamp(c_active).clamp(eff_max);
                GatewayPolicy {
                    enabled: host_policy.enabled && !c.revoked,
                    active_level: eff_active,
                    max_level: eff_max,
                    allow_in_chat_switch: false,
                    auto_approve_low_risk: host_policy.auto_approve_low_risk,
                    workspace_roots: host_policy.workspace_roots.clone(),
                    updated_at: host_policy.updated_at.max(c.updated_at),
                }
            }
        }
    }

    pub fn allows_tool(&self, tool_name: &str) -> Result<(), GatewayCallError> {
        let Self::ScopedClient(c) = self else {
            return Ok(());
        };
        if c.disabled_tools
            .iter()
            .any(|d| d.trim().eq_ignore_ascii_case(tool_name))
        {
            return Err(GatewayCallError::new(
                StatusCode::FORBIDDEN,
                "TOOL_DISABLED_FOR_CLIENT",
                format!("Tool `{tool_name}` is explicitly disabled for client `{}`", c.name),
            ));
        }
        let profile = ToolProfile::parse_str(&c.tool_profile).unwrap_or(ToolProfile::Core);
        if !profile.allows_tool(tool_name) {
            return Err(GatewayCallError::new(
                StatusCode::FORBIDDEN,
                "TOOL_OUTSIDE_PROFILE",
                format!(
                    "Tool `{tool_name}` is outside client `{}` toolProfile `{}`",
                    c.name,
                    profile.as_str()
                ),
            ));
        }
        Ok(())
    }
}

pub fn hash_gateway_token(raw_token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(raw_token.as_bytes());
    hex::encode(hasher.finalize())
}

/// Generates a high-entropy scoped bearer token (`maple_gw_<48-hex>`), its SHA-256 hash,
/// and a safe display prefix. Plaintext is returned to the caller once and never stored.
pub fn generate_scoped_gateway_token() -> (String, String, String) {
    let mut bytes = [0u8; 24];
    rand::thread_rng().fill_bytes(&mut bytes);
    let raw = format!("maple_gw_{}", hex::encode(bytes));
    let hash = hash_gateway_token(&raw);
    let prefix = raw.chars().take(16).collect();
    (raw, hash, prefix)
}

/// Authenticates an external scoped bearer token against SQLite `gateway_clients`.
pub fn authenticate_scoped_gateway_token(
    storage: &Storage,
    raw_token: &str,
) -> Result<Option<GatewayClientRecord>, (&'static str, String)> {
    let trimmed = raw_token.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let hash = hash_gateway_token(trimmed);
    let found = storage
        .find_gateway_client_by_token_hash(&hash)
        .map_err(|e| ("STORAGE_ERROR", e))?;
    let Some(client) = found else {
        return Ok(None);
    };
    if client.revoked {
        return Err((
            "TOKEN_REVOKED",
            format!("Scoped gateway client `{}` has been revoked", client.name),
        ));
    }
    if let Some(exp) = client.expires_at {
        if now_ms() > exp {
            return Err((
                "TOKEN_EXPIRED",
                format!("Scoped gateway client `{}` token has expired", client.name),
            ));
        }
    }
    let _ = storage.touch_gateway_client_usage(&client.client_id);
    Ok(Some(client))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GatewayPolicy {
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub active_level: PermissionLevel,
    pub max_level: PermissionLevel,
    #[serde(default = "default_true")]
    pub allow_in_chat_switch: bool,
    #[serde(default = "default_true")]
    pub auto_approve_low_risk: bool,
    #[serde(default)]
    pub workspace_roots: Vec<String>,
    #[serde(default)]
    pub updated_at: u64,
}

impl Default for GatewayPolicy {
    fn default() -> Self {
        Self {
            enabled: true,
            active_level: PermissionLevel::WorkspaceWrite,
            max_level: PermissionLevel::Execute,
            allow_in_chat_switch: true,
            auto_approve_low_risk: true,
            workspace_roots: Vec::new(),
            updated_at: 0,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GatewayPolicyUpdate {
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub active_level: Option<PermissionLevel>,
    #[serde(default)]
    pub max_level: Option<PermissionLevel>,
    #[serde(default)]
    pub allow_in_chat_switch: Option<bool>,
    #[serde(default)]
    pub auto_approve_low_risk: Option<bool>,
    #[serde(default)]
    pub workspace_roots: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpSessionInfo {
    pub session_id: String,
    pub client_name: String,
    pub protocol_version: String,
    pub created_at: u64,
    pub last_seen_at: u64,
}

#[derive(Default)]
pub struct McpGatewayRuntime {
    sessions: Mutex<HashMap<String, McpSessionInfo>>,
}

impl McpGatewayRuntime {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn create_session(&self, client_name: String, protocol_version: String) -> McpSessionInfo {
        let now = now_ms();
        let info = McpSessionInfo {
            session_id: format!("mcp_{}", Uuid::new_v4().simple()),
            client_name,
            protocol_version,
            created_at: now,
            last_seen_at: now,
        };
        if let Ok(mut map) = self.sessions.lock() {
            if map.len() >= 256 {
                if let Some(oldest_key) = map
                    .iter()
                    .min_by_key(|(_, v)| v.last_seen_at)
                    .map(|(k, _)| k.clone())
                {
                    map.remove(&oldest_key);
                }
            }
            map.insert(info.session_id.clone(), info.clone());
        }
        info
    }

    pub fn touch_session(&self, session_id: &str) -> Option<McpSessionInfo> {
        let mut map = self.sessions.lock().ok()?;
        let entry = map.get_mut(session_id)?;
        entry.last_seen_at = now_ms();
        Some(entry.clone())
    }

    pub fn remove_session(&self, session_id: &str) -> bool {
        self.sessions
            .lock()
            .ok()
            .and_then(|mut m| m.remove(session_id))
            .is_some()
    }

    pub fn active_session_count(&self) -> usize {
        self.sessions.lock().map(|m| m.len()).unwrap_or(0)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GatewayToolSpec {
    pub name: String,
    pub description: String,
    pub required_level: PermissionLevel,
    pub default_risk: RiskLevel,
    pub input_schema: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GatewayToolDescriptor {
    pub name: String,
    pub description: String,
    pub required_level: PermissionLevel,
    pub risk_level: RiskLevel,
    pub allowed_now: bool,
    pub requires_approval: bool,
    pub input_schema: Value,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GatewayToolCallRequest {
    pub tool_name: String,
    #[serde(default = "default_empty_object")]
    pub arguments: Value,
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub client_id: Option<String>,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub force_approval: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GatewayToolCallOutcome {
    pub ok: bool,
    pub status: String,
    pub requires_approval: bool,
    pub invocation: GatewayToolInvocationRecord,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ask: Option<ApprovalAsk>,
}

#[derive(Debug, Clone)]
pub struct GatewayCallError {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
}

impl GatewayCallError {
    pub fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_empty_object() -> Value {
    json!({})
}

fn normalize_workspace_roots(roots: Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    for raw in roots {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let p = PathBuf::from(trimmed);
        let resolved = fs::canonicalize(&p).unwrap_or(p);
        let s = resolved.to_string_lossy().to_string();
        if !out.iter().any(|existing: &String| {
            #[cfg(windows)]
            {
                existing.eq_ignore_ascii_case(&s)
            }
            #[cfg(not(windows))]
            {
                existing == &s
            }
        }) {
            out.push(s);
        }
    }
    out
}

pub fn load_gateway_policy(storage: &Storage) -> GatewayPolicy {
    if let Ok(Some(raw)) = storage.load_kv_json(GATEWAY_POLICY_KV_KEY) {
        if let Ok(mut policy) = serde_json::from_str::<GatewayPolicy>(&raw) {
            policy.active_level = policy.active_level.clamp(policy.max_level);
            return policy;
        }
    }
    GatewayPolicy::default()
}

pub fn save_gateway_policy(
    storage: &Storage,
    patch: GatewayPolicyUpdate,
) -> Result<GatewayPolicy, String> {
    let mut policy = load_gateway_policy(storage);
    if let Some(enabled) = patch.enabled {
        policy.enabled = enabled;
    }
    if let Some(max_level) = patch.max_level {
        policy.max_level = max_level;
    }
    if let Some(active_level) = patch.active_level {
        policy.active_level = active_level;
    }
    policy.active_level = policy.active_level.clamp(policy.max_level);
    if let Some(allow_switch) = patch.allow_in_chat_switch {
        policy.allow_in_chat_switch = allow_switch;
    }
    if let Some(auto_low) = patch.auto_approve_low_risk {
        policy.auto_approve_low_risk = auto_low;
    }
    if let Some(roots) = patch.workspace_roots {
        policy.workspace_roots = normalize_workspace_roots(roots);
    }
    policy.updated_at = now_ms();

    let encoded = serde_json::to_string(&policy).map_err(|e| e.to_string())?;
    storage.save_kv_json(GATEWAY_POLICY_KV_KEY, &encoded)?;
    Ok(policy)
}

pub fn builtin_tool_specs() -> Vec<GatewayToolSpec> {
    vec![
        GatewayToolSpec {
            name: "maple_status".to_string(),
            description: "Return MapleOS core runtime health, host identity, active sessions, pending approvals, paired mesh peers, and active permission policy.".to_string(),
            required_level: PermissionLevel::Readonly,
            default_risk: RiskLevel::Low,
            input_schema: json!({
                "type": "object",
                "properties": {}
            }),
        },
        GatewayToolSpec {
            name: "maple_list_devices".to_string(),
            description: "List the local MapleOS execution host and all paired cross-device Mesh peers (PC / Mobile / Wearable).".to_string(),
            required_level: PermissionLevel::Readonly,
            default_risk: RiskLevel::Low,
            input_schema: json!({
                "type": "object",
                "properties": {}
            }),
        },
        GatewayToolSpec {
            name: "maple_list_sessions".to_string(),
            description: "List active and indexed multi-agent sessions across local and paired Mesh hosts.".to_string(),
            required_level: PermissionLevel::Readonly,
            default_risk: RiskLevel::Low,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "activeOnly": { "type": "boolean" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 200 }
                }
            }),
        },
        GatewayToolSpec {
            name: "maple_list_agents".to_string(),
            description: "List detected Agent runtimes and supervised live Agent instances on this workstation.".to_string(),
            required_level: PermissionLevel::Readonly,
            default_risk: RiskLevel::Low,
            input_schema: json!({
                "type": "object",
                "properties": {}
            }),
        },
        GatewayToolSpec {
            name: "maple_permission".to_string(),
            description: "Inspect (action='get') or switch (action='set') the active 4-tier permission level within the configured maxLevel ceiling.".to_string(),
            required_level: PermissionLevel::Readonly,
            default_risk: RiskLevel::Low,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["get", "set"] },
                    "level": { "type": "string", "enum": ["readonly", "workspace_write", "execute", "full"] },
                    "reason": { "type": "string" }
                }
            }),
        },
        GatewayToolSpec {
            name: "maple_get_invocation".to_string(),
            description: "Poll the status and output of a controlled MapleOS gateway tool invocation by invocationId.".to_string(),
            required_level: PermissionLevel::Readonly,
            default_risk: RiskLevel::Low,
            input_schema: json!({
                "type": "object",
                "required": ["invocationId"],
                "properties": {
                    "invocationId": { "type": "string" }
                }
            }),
        },
        GatewayToolSpec {
            name: "maple_read_file".to_string(),
            description: "Read a UTF-8 text file inside an authorized MapleOS workspace boundary.".to_string(),
            required_level: PermissionLevel::Readonly,
            default_risk: RiskLevel::Low,
            input_schema: json!({
                "type": "object",
                "required": ["path"],
                "properties": {
                    "path": { "type": "string" },
                    "startLine": { "type": "integer", "minimum": 1 },
                    "endLine": { "type": "integer", "minimum": 1 }
                }
            }),
        },
        GatewayToolSpec {
            name: "maple_list_dir".to_string(),
            description: "List files and subdirectories inside an authorized MapleOS workspace directory.".to_string(),
            required_level: PermissionLevel::Readonly,
            default_risk: RiskLevel::Low,
            input_schema: json!({
                "type": "object",
                "required": ["path"],
                "properties": {
                    "path": { "type": "string" },
                    "maxEntries": { "type": "integer", "minimum": 1, "maximum": 500 }
                }
            }),
        },
        GatewayToolSpec {
            name: "maple_write_file".to_string(),
            description: "Write or append text to a file inside an authorized MapleOS workspace (approval-gated).".to_string(),
            required_level: PermissionLevel::WorkspaceWrite,
            default_risk: RiskLevel::Medium,
            input_schema: json!({
                "type": "object",
                "required": ["path", "content"],
                "properties": {
                    "path": { "type": "string" },
                    "content": { "type": "string" },
                    "append": { "type": "boolean" }
                }
            }),
        },
        GatewayToolSpec {
            name: "maple_run_command".to_string(),
            description: "Execute a controlled shell command inside an authorized workspace with timeout and approval gating.".to_string(),
            required_level: PermissionLevel::Execute,
            default_risk: RiskLevel::Medium,
            input_schema: json!({
                "type": "object",
                "required": ["command"],
                "properties": {
                    "command": { "type": "string" },
                    "cwd": { "type": "string" },
                    "timeoutMs": { "type": "integer", "minimum": 1000, "maximum": 120000 }
                }
            }),
        },
        GatewayToolSpec {
            name: "maple_send_session_prompt".to_string(),
            description: "Deliver a prompt/task message to a target Agent session (approval-gated).".to_string(),
            required_level: PermissionLevel::Execute,
            default_risk: RiskLevel::Medium,
            input_schema: json!({
                "type": "object",
                "required": ["to", "text"],
                "properties": {
                    "to": { "type": "string" },
                    "text": { "type": "string" }
                }
            }),
        },
        GatewayToolSpec {
            name: "maple_list_workflows".to_string(),
            description: "List the 5 built-in MapleOS governed workflows and SCALE Engine adapter status.".to_string(),
            required_level: PermissionLevel::Readonly,
            default_risk: RiskLevel::Low,
            input_schema: json!({
                "type": "object",
                "properties": {}
            }),
        },
        GatewayToolSpec {
            name: "maple_launch_workflow".to_string(),
            description: "Launch one of the 5 built-in MapleOS workflows into an orchestrated DAG run with SCALE governance gates (approval-gated).".to_string(),
            required_level: PermissionLevel::Execute,
            default_risk: RiskLevel::Medium,
            input_schema: json!({
                "type": "object",
                "required": ["workflowId", "objective"],
                "properties": {
                    "workflowId": {
                        "type": "string",
                        "enum": ["software-delivery", "research-analysis", "personal-task", "multi-device-collab", "agent-governance"]
                    },
                    "objective": { "type": "string" },
                    "projectId": { "type": "string" },
                    "defaultRuntime": { "type": "string" },
                    "autoStart": { "type": "boolean" }
                }
            }),
        },
        GatewayToolSpec {
            name: "maple_list_skills".to_string(),
            description: "List the 6 built-in MapleOS companion Skills (operational guides for external agents using POST /mcp).".to_string(),
            required_level: PermissionLevel::Readonly,
            default_risk: RiskLevel::Low,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "skillId": { "type": "string", "description": "Optional exact skill ID to include full SKILL.md markdown." }
                }
            }),
        },
        GatewayToolSpec {
            name: "maple_dispatch_device_task".to_string(),
            description: "Dispatch a signed controlled task to a paired remote device (e.g., Android Companion phone) over Pinned-TLS WSS. Requires PC approval fence AND target phone SafetyGate explicit consent.".to_string(),
            required_level: PermissionLevel::Execute,
            default_risk: RiskLevel::Medium,
            input_schema: json!({
                "type": "object",
                "required": ["targetEnvId", "action"],
                "properties": {
                    "targetEnvId": { "type": "string", "description": "Paired peer environmentId from maple_list_devices" },
                    "action": {
                        "type": "string",
                        "enum": ["capture_ui_tree", "list_apps", "get_notifications", "launch_app", "open_deeplink", "execute_action", "read_clipboard", "write_clipboard"]
                    },
                    "params": { "type": "object" },
                    "summary": { "type": "string" },
                    "timeoutMs": { "type": "integer", "minimum": 1000, "maximum": 120000 }
                }
            }),
        },
        GatewayToolSpec {
            name: "maple_workflow_list".to_string(),
            description: "List persisted multi-stage SCALE workflow runs with gate pass counters and current status.".to_string(),
            required_level: PermissionLevel::Readonly,
            default_risk: RiskLevel::Low,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "minimum": 1, "maximum": 200 }
                }
            }),
        },
        GatewayToolSpec {
            name: "maple_workflow_verify_gates".to_string(),
            description: "Evaluate all required SCALE governance evidence gates (G0-G23) for a persisted workflow runId.".to_string(),
            required_level: PermissionLevel::Readonly,
            default_risk: RiskLevel::Low,
            input_schema: json!({
                "type": "object",
                "required": ["runId"],
                "properties": {
                    "runId": { "type": "string" }
                }
            }),
        },
        GatewayToolSpec {
            name: "maple_workflow_record_evidence".to_string(),
            description: "Record structured SCALE gate evidence for a workflow runId and recompute gate pass counters.".to_string(),
            required_level: PermissionLevel::WorkspaceWrite,
            default_risk: RiskLevel::Low,
            input_schema: json!({
                "type": "object",
                "required": ["runId", "gate", "passed", "summary"],
                "properties": {
                    "runId": { "type": "string" },
                    "workflowId": { "type": "string" },
                    "gate": { "type": "string" },
                    "passed": { "type": "boolean" },
                    "status": { "type": "string" },
                    "summary": { "type": "string" },
                    "details": { "type": "object" }
                }
            }),
        },
    ]
}

fn find_tool_spec(name: &str) -> Option<GatewayToolSpec> {
    builtin_tool_specs().into_iter().find(|t| t.name == name)
}

fn is_sensitive_path(path_str: &str) -> bool {
    let lower = path_str.replace('\\', "/").to_ascii_lowercase();
    let patterns = [
        "/.env",
        ".env.",
        "secrets/",
        "daemon.token",
        "id_rsa",
        ".pem",
        ".key",
    ];
    lower.ends_with(".env") || patterns.iter().any(|p| lower.contains(p))
}

/// Classifies the dynamic risk level of a native gateway tool invocation.
pub fn classify_gateway_tool_risk(
    spec: &GatewayToolSpec,
    args: &Value,
    policy: &GatewayPolicy,
) -> RiskLevel {
    let args_str = serde_json::to_string(args).unwrap_or_else(|_| "{}".to_string());
    let static_risk = classify_command_risk(&spec.name, &args_str);
    let mut risk = spec.default_risk.max(static_risk);

    if let Some(p) = args.get("path").and_then(|v| v.as_str()) {
        if is_sensitive_path(p) {
            risk = risk.max(RiskLevel::High);
        }
    }
    if let Some(cmd) = args.get("command").and_then(|v| v.as_str()) {
        risk = risk.max(classify_command_risk("run_command", cmd));
    }
    if spec.name == "maple_dispatch_device_task" {
        let dev_action = args
            .get("action")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if matches!(
            dev_action.as_str(),
            "launch_app" | "open_deeplink" | "execute_action" | "write_clipboard"
        ) {
            risk = risk.max(RiskLevel::High);
        }
    }
    if spec.name == "maple_permission" {
        let action = args
            .get("action")
            .and_then(|v| v.as_str())
            .unwrap_or("get")
            .to_ascii_lowercase();
        if action == "set" {
            if let Some(target) = args
                .get("level")
                .and_then(|v| v.as_str())
                .and_then(PermissionLevel::parse_str)
            {
                if target.rank() > policy.active_level.rank() {
                    risk = risk.max(RiskLevel::High);
                }
            }
        }
    }
    risk
}

fn canonicalize_candidate_path(raw: &str, workspace_roots: &[String]) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("path must not be empty".to_string());
    }
    let candidate = PathBuf::from(trimmed);
    let base_abs = if candidate.is_absolute() {
        candidate
    } else if let Some(first_root) = workspace_roots.first() {
        PathBuf::from(first_root).join(&candidate)
    } else {
        std::env::current_dir()
            .map_err(|e| format!("resolve cwd failed: {e}"))?
            .join(&candidate)
    };

    // Normalize path components without allowing traversal outside canonical ancestors
    let mut stack: Vec<Component<'_>> = Vec::new();
    for comp in base_abs.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(stack.last(), Some(Component::Normal(_))) {
                    stack.pop();
                } else {
                    return Err("WORKSPACE_BOUNDARY_DENIED: path traversal rejected".to_string());
                }
            }
            other => stack.push(other),
        }
    }
    let normalized: PathBuf = stack.into_iter().collect();

    if normalized.exists() {
        return fs::canonicalize(&normalized).map_err(|e| format!("canonicalize failed: {e}"));
    }

    // For non-existent target files, canonicalize deepest existing ancestor and re-append tail
    let mut tail_parts = Vec::new();
    let mut cursor = normalized.as_path();
    while !cursor.exists() {
        let Some(name) = cursor.file_name() else {
            return Ok(normalized);
        };
        tail_parts.push(name.to_os_string());
        let Some(parent) = cursor.parent() else {
            return Ok(normalized);
        };
        cursor = parent;
    }
    let mut resolved = fs::canonicalize(cursor).unwrap_or_else(|_| cursor.to_path_buf());
    for part in tail_parts.into_iter().rev() {
        resolved.push(part);
    }
    Ok(resolved)
}

fn path_is_inside(child: &Path, parent: &Path) -> bool {
    let c = child.to_string_lossy();
    let p = parent.to_string_lossy();
    #[cfg(windows)]
    {
        let cl = c.to_ascii_lowercase();
        let pl = p.to_ascii_lowercase();
        let pl_trim = pl.trim_end_matches(['\\', '/']);
        if cl == pl_trim {
            return true;
        }
        cl.starts_with(&format!("{pl_trim}\\")) || cl.starts_with(&format!("{pl_trim}/"))
    }
    #[cfg(not(windows))]
    {
        let p_trim = p.trim_end_matches('/');
        if c == p_trim {
            return true;
        }
        c.starts_with(&format!("{p_trim}/"))
    }
}

fn resolve_and_enforce_path(
    state: &AppState,
    policy: &GatewayPolicy,
    raw_path: &str,
) -> Result<PathBuf, GatewayCallError> {
    let resolved = canonicalize_candidate_path(raw_path, &policy.workspace_roots)
        .map_err(|e| GatewayCallError::new(StatusCode::FORBIDDEN, "WORKSPACE_BOUNDARY_DENIED", e))?;

    // Unconditionally protect MapleOS daemon.token and deck.sqlite from gateway file tools
    let token_path = state.config.deck_home.join("daemon.token");
    let token_canon = fs::canonicalize(&token_path).unwrap_or(token_path);
    if path_is_inside(&resolved, &token_canon) {
        return Err(GatewayCallError::new(
            StatusCode::FORBIDDEN,
            "SECRET_STORE_PROTECTED",
            "Access to MapleOS daemon.token is forbidden",
        ));
    }

    if !policy.workspace_roots.is_empty() && policy.active_level != PermissionLevel::Full {
        let allowed = policy.workspace_roots.iter().any(|root_str| {
            let root = PathBuf::from(root_str);
            let root_canon = fs::canonicalize(&root).unwrap_or(root);
            path_is_inside(&resolved, &root_canon)
        });
        if !allowed {
            return Err(GatewayCallError::new(
                StatusCode::FORBIDDEN,
                "WORKSPACE_BOUNDARY_DENIED",
                format!(
                    "Path `{}` is outside authorized workspaceRoots",
                    resolved.display()
                ),
            ));
        }
    }

    Ok(resolved)
}

pub fn list_gateway_tools(policy: &GatewayPolicy, include_blocked: bool) -> Vec<GatewayToolDescriptor> {
    list_gateway_tools_for_principal(policy, &ResolvedMcpPrincipal::HostAdmin, include_blocked)
}

pub fn list_gateway_tools_for_principal(
    host_policy: &GatewayPolicy,
    principal: &ResolvedMcpPrincipal,
    include_blocked: bool,
) -> Vec<GatewayToolDescriptor> {
    let eff = principal.effective_policy(host_policy);
    builtin_tool_specs()
        .into_iter()
        .filter_map(|spec| {
            let level_ok = eff.active_level.rank() >= spec.required_level.rank();
            let principal_ok = principal.allows_tool(&spec.name).is_ok();
            let allowed_now = eff.enabled && level_ok && principal_ok;
            if !include_blocked && !allowed_now {
                return None;
            }
            let requires_approval =
                spec.default_risk != RiskLevel::Low || !eff.auto_approve_low_risk;
            Some(GatewayToolDescriptor {
                name: spec.name,
                description: spec.description,
                required_level: spec.required_level,
                risk_level: spec.default_risk,
                allowed_now,
                requires_approval,
                input_schema: spec.input_schema,
            })
        })
        .collect()
}

pub async fn build_gateway_status(state: &AppState) -> Value {
    let policy = load_gateway_policy(&state.storage);
    let visible_tools = list_gateway_tools(&policy, false);
    let pending_asks = state.storage.list_pending_asks().unwrap_or_default().len();
    let sessions = get_cached_or_fresh_sessions_with_remote(state, false).await;
    let clients = state.storage.list_gateway_clients().unwrap_or_default();
    let now = now_ms();
    let active_clients = clients
        .iter()
        .filter(|c| !c.revoked && c.expires_at.is_none_or(|e| now <= e))
        .count();
    json!({
        "at": now,
        "enabled": policy.enabled,
        "mode": "native-builtin",
        "protocolVersion": MCP_PROTOCOL_VERSION,
        "mcpEndpoint": "/mcp",
        "environmentId": state.config.environment_id,
        "hostName": state.config.host_name,
        "policy": policy,
        "activeMcpSessions": state.mcp_gateway.active_session_count(),
        "scopedClientsCount": clients.len(),
        "activeScopedClientsCount": active_clients,
        "exposedToolCount": visible_tools.len(),
        "totalBuiltinTools": builtin_tool_specs().len(),
        "activeSessionsCount": sessions.len(),
        "pendingApprovalsCount": pending_asks,
        "pairedPeersCount": state.mesh.list_peer_statuses().len(),
    })
}

async fn execute_native_tool(
    state: &AppState,
    policy: &GatewayPolicy,
    tool_name: &str,
    args: &Value,
) -> Result<String, GatewayCallError> {
    match tool_name {
        "maple_status" => {
            let status = build_gateway_status(state).await;
            Ok(serde_json::to_string_pretty(&status).unwrap_or_else(|_| status.to_string()))
        }
        "maple_list_devices" => {
            let peers = state.mesh.list_peer_statuses();
            let discovery = state.mesh.discovery_report(false);
            let out = json!({
                "localHost": {
                    "environmentId": state.config.environment_id,
                    "hostName": state.config.host_name,
                    "role": "execution_host",
                    "meshPort": state.mesh.mesh_port,
                    "online": true,
                },
                "peers": peers,
                "discovery": discovery,
            });
            Ok(serde_json::to_string_pretty(&out).unwrap_or_else(|_| out.to_string()))
        }
        "maple_list_sessions" => {
            let active_only = args
                .get("activeOnly")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let limit = args
                .get("limit")
                .and_then(|v| v.as_u64())
                .unwrap_or(50)
                .clamp(1, 200) as usize;
            let mut sessions = get_cached_or_fresh_sessions_with_remote(state, false).await;
            if active_only {
                sessions.retain(|s| {
                    matches!(s.session.phase, SessionPhase::Running | SessionPhase::Waiting)
                });
            }
            let total = sessions.len();
            let items: Vec<Value> = sessions
                .into_iter()
                .take(limit)
                .map(|s| {
                    json!({
                        "id": s.session.id,
                        "environmentId": s.session.environment_id,
                        "hostLabel": s.session.host_label,
                        "client": s.session.client,
                        "title": s.session.title,
                        "projectPath": s.session.project_path,
                        "phase": s.session.phase,
                        "source": s.session.source,
                        "unknown": s.session.unknown,
                        "updatedAt": s.session.updated_at,
                    })
                })
                .collect();
            let out = json!({ "total": total, "sessions": items });
            Ok(serde_json::to_string_pretty(&out).unwrap_or_else(|_| out.to_string()))
        }
        "maple_list_agents" => {
            let detected = get_cached_or_fresh_agents(state, false).await;
            let instances = state
                .supervisor
                .lock()
                .map(|s| s.list())
                .unwrap_or_default();
            let definitions = state.storage.list_agent_definitions().unwrap_or_default();
            let out = json!({
                "detectedCount": detected.len(),
                "detected": detected,
                "definitions": definitions,
                "liveInstances": instances,
            });
            Ok(serde_json::to_string_pretty(&out).unwrap_or_else(|_| out.to_string()))
        }
        "maple_permission" => {
            let action = args
                .get("action")
                .and_then(|v| v.as_str())
                .unwrap_or("get")
                .to_ascii_lowercase();
            if action == "get" {
                let out = json!({
                    "activeLevel": policy.active_level,
                    "maxLevel": policy.max_level,
                    "allowInChatSwitch": policy.allow_in_chat_switch,
                    "autoApproveLowRisk": policy.auto_approve_low_risk,
                    "workspaceRoots": policy.workspace_roots,
                });
                return Ok(serde_json::to_string_pretty(&out).unwrap_or_else(|_| out.to_string()));
            }
            if action != "set" {
                return Err(GatewayCallError::new(
                    StatusCode::BAD_REQUEST,
                    "INVALID_ARGUMENTS",
                    "maple_permission action must be 'get' or 'set'",
                ));
            }
            if !policy.allow_in_chat_switch {
                return Err(GatewayCallError::new(
                    StatusCode::FORBIDDEN,
                    "PERMISSION_SWITCH_DISABLED",
                    "In-chat permission switching is disabled by host policy",
                ));
            }
            let target_raw = args.get("level").and_then(|v| v.as_str()).ok_or_else(|| {
                GatewayCallError::new(
                    StatusCode::BAD_REQUEST,
                    "INVALID_ARGUMENTS",
                    "level is required when action='set'",
                )
            })?;
            let target = PermissionLevel::parse_str(target_raw).ok_or_else(|| {
                GatewayCallError::new(
                    StatusCode::BAD_REQUEST,
                    "INVALID_ARGUMENTS",
                    format!("Unknown permission level `{target_raw}`"),
                )
            })?;
            if target.rank() > policy.max_level.rank() {
                return Err(GatewayCallError::new(
                    StatusCode::FORBIDDEN,
                    "PERMISSION_CEILING_EXCEEDED",
                    format!(
                        "Requested level `{}` exceeds host maxLevel ceiling `{}`",
                        target.as_str(),
                        policy.max_level.as_str()
                    ),
                ));
            }
            let updated = save_gateway_policy(
                &state.storage,
                GatewayPolicyUpdate {
                    enabled: None,
                    active_level: Some(target),
                    max_level: None,
                    allow_in_chat_switch: None,
                    auto_approve_low_risk: None,
                    workspace_roots: None,
                },
            )
            .map_err(|e| GatewayCallError::new(StatusCode::INTERNAL_SERVER_ERROR, "STORAGE_ERROR", e))?;
            let reason = args
                .get("reason")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            state.event_bus.publish(
                "gateway",
                json!({
                    "action": "permission-switched",
                    "from": policy.active_level,
                    "to": updated.active_level,
                    "reason": reason,
                }),
            );
            let out = json!({
                "ok": true,
                "activeLevel": updated.active_level,
                "maxLevel": updated.max_level,
                "reason": reason,
            });
            Ok(serde_json::to_string_pretty(&out).unwrap_or_else(|_| out.to_string()))
        }
        "maple_get_invocation" => {
            let inv_id = args
                .get("invocationId")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    GatewayCallError::new(
                        StatusCode::BAD_REQUEST,
                        "INVALID_ARGUMENTS",
                        "invocationId is required",
                    )
                })?;
            let rec = state
                .storage
                .get_gateway_tool_invocation(inv_id)
                .map_err(|e| GatewayCallError::new(StatusCode::INTERNAL_SERVER_ERROR, "STORAGE_ERROR", e))?
                .ok_or_else(|| {
                    GatewayCallError::new(
                        StatusCode::NOT_FOUND,
                        "INVOCATION_NOT_FOUND",
                        format!("Invocation `{inv_id}` not found"),
                    )
                })?;
            Ok(serde_json::to_string_pretty(&rec).unwrap_or_else(|_| "{}".to_string()))
        }
        "maple_read_file" => {
            let raw_path = args.get("path").and_then(|v| v.as_str()).ok_or_else(|| {
                GatewayCallError::new(StatusCode::BAD_REQUEST, "INVALID_ARGUMENTS", "path is required")
            })?;
            let resolved = resolve_and_enforce_path(state, policy, raw_path)?;
            let meta = fs::metadata(&resolved).map_err(|e| {
                GatewayCallError::new(
                    StatusCode::NOT_FOUND,
                    "FILE_READ_FAILED",
                    format!("cannot read `{}`: {e}", resolved.display()),
                )
            })?;
            if meta.len() as usize > MAX_READ_FILE_BYTES {
                return Err(GatewayCallError::new(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    "FILE_TOO_LARGE",
                    format!(
                        "File exceeds {} byte limit ({} bytes)",
                        MAX_READ_FILE_BYTES,
                        meta.len()
                    ),
                ));
            }
            let text = fs::read_to_string(&resolved).map_err(|e| {
                GatewayCallError::new(
                    StatusCode::BAD_REQUEST,
                    "FILE_READ_FAILED",
                    format!("UTF-8 read failed for `{}`: {e}", resolved.display()),
                )
            })?;
            let start_line = args
                .get("startLine")
                .and_then(|v| v.as_u64())
                .map(|v| v.max(1) as usize);
            let end_line = args
                .get("endLine")
                .and_then(|v| v.as_u64())
                .map(|v| v.max(1) as usize);
            if start_line.is_some() || end_line.is_some() {
                let s = start_line.unwrap_or(1);
                let e = end_line.unwrap_or(usize::MAX);
                let sliced: Vec<&str> = text
                    .lines()
                    .enumerate()
                    .filter_map(|(idx, line)| {
                        let ln = idx + 1;
                        (ln >= s && ln <= e).then_some(line)
                    })
                    .collect();
                Ok(sliced.join("\n"))
            } else {
                Ok(text)
            }
        }
        "maple_list_dir" => {
            let raw_path = args.get("path").and_then(|v| v.as_str()).ok_or_else(|| {
                GatewayCallError::new(StatusCode::BAD_REQUEST, "INVALID_ARGUMENTS", "path is required")
            })?;
            let max_entries = args
                .get("maxEntries")
                .and_then(|v| v.as_u64())
                .unwrap_or(200)
                .clamp(1, 500) as usize;
            let resolved = resolve_and_enforce_path(state, policy, raw_path)?;
            let rd = fs::read_dir(&resolved).map_err(|e| {
                GatewayCallError::new(
                    StatusCode::BAD_REQUEST,
                    "DIR_READ_FAILED",
                    format!("list dir `{}` failed: {e}", resolved.display()),
                )
            })?;
            let mut entries = Vec::new();
            for item in rd.flatten().take(max_entries) {
                let is_dir = item.file_type().map(|ft| ft.is_dir()).unwrap_or(false);
                entries.push(json!({
                    "name": item.file_name().to_string_lossy(),
                    "kind": if is_dir { "dir" } else { "file" },
                }));
            }
            let out = json!({
                "path": resolved.to_string_lossy(),
                "count": entries.len(),
                "entries": entries,
            });
            Ok(serde_json::to_string_pretty(&out).unwrap_or_else(|_| out.to_string()))
        }
        "maple_write_file" => {
            let raw_path = args.get("path").and_then(|v| v.as_str()).ok_or_else(|| {
                GatewayCallError::new(StatusCode::BAD_REQUEST, "INVALID_ARGUMENTS", "path is required")
            })?;
            let content = args.get("content").and_then(|v| v.as_str()).ok_or_else(|| {
                GatewayCallError::new(
                    StatusCode::BAD_REQUEST,
                    "INVALID_ARGUMENTS",
                    "content string is required",
                )
            })?;
            let append = args.get("append").and_then(|v| v.as_bool()).unwrap_or(false);
            let resolved = resolve_and_enforce_path(state, policy, raw_path)?;
            if let Some(parent) = resolved.parent() {
                fs::create_dir_all(parent).map_err(|e| {
                    GatewayCallError::new(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "FILE_WRITE_FAILED",
                        format!("create parent dir failed: {e}"),
                    )
                })?;
            }
            if append {
                let mut f = OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&resolved)
                    .map_err(|e| {
                        GatewayCallError::new(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "FILE_WRITE_FAILED",
                            format!("open for append failed: {e}"),
                        )
                    })?;
                f.write_all(content.as_bytes()).map_err(|e| {
                    GatewayCallError::new(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "FILE_WRITE_FAILED",
                        format!("append write failed: {e}"),
                    )
                })?;
            } else {
                let tmp = resolved.with_extension(format!("maple_tmp_{}", Uuid::new_v4().simple()));
                fs::write(&tmp, content.as_bytes()).map_err(|e| {
                    GatewayCallError::new(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "FILE_WRITE_FAILED",
                        format!("write temp file failed: {e}"),
                    )
                })?;
                if let Err(e) = fs::rename(&tmp, &resolved) {
                    let _ = fs::remove_file(&tmp);
                    return Err(GatewayCallError::new(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "FILE_WRITE_FAILED",
                        format!("atomic rename failed: {e}"),
                    ));
                }
            }
            let out = json!({
                "ok": true,
                "path": resolved.to_string_lossy(),
                "bytesWritten": content.len(),
                "append": append,
            });
            Ok(serde_json::to_string_pretty(&out).unwrap_or_else(|_| out.to_string()))
        }
        "maple_run_command" => {
            let cmd_str = args
                .get("command")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    GatewayCallError::new(
                        StatusCode::BAD_REQUEST,
                        "INVALID_ARGUMENTS",
                        "command is required",
                    )
                })?;
            let cwd_path = match args.get("cwd").and_then(|v| v.as_str()) {
                Some(raw) if !raw.trim().is_empty() => resolve_and_enforce_path(state, policy, raw)?,
                _ => {
                    if let Some(first_root) = policy.workspace_roots.first() {
                        PathBuf::from(first_root)
                    } else {
                        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
                    }
                }
            };
            let timeout_ms = args
                .get("timeoutMs")
                .and_then(|v| v.as_u64())
                .unwrap_or(30_000)
                .clamp(1_000, 120_000);

            #[cfg(windows)]
            let mut command = {
                let mut c = Command::new("cmd");
                c.args(["/C", cmd_str]);
                c
            };
            #[cfg(not(windows))]
            let mut command = {
                let mut c = Command::new("sh");
                c.args(["-c", cmd_str]);
                c
            };
            command
                .current_dir(&cwd_path)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());

            let output = tokio::time::timeout(Duration::from_millis(timeout_ms), command.output())
                .await
                .map_err(|_| {
                    GatewayCallError::new(
                        StatusCode::GATEWAY_TIMEOUT,
                        "COMMAND_TIMEOUT",
                        format!("Command timed out after {timeout_ms}ms"),
                    )
                })?
                .map_err(|e| {
                    GatewayCallError::new(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "COMMAND_EXEC_FAILED",
                        format!("Command spawn failed: {e}"),
                    )
                })?;

            let mut stdout = String::from_utf8_lossy(&output.stdout).to_string();
            let mut stderr = String::from_utf8_lossy(&output.stderr).to_string();
            if stdout.len() > MAX_CMD_OUTPUT_BYTES {
                stdout.truncate(MAX_CMD_OUTPUT_BYTES);
            }
            if stderr.len() > MAX_CMD_OUTPUT_BYTES {
                stderr.truncate(MAX_CMD_OUTPUT_BYTES);
            }
            let out = json!({
                "ok": output.status.success(),
                "exitCode": output.status.code(),
                "cwd": cwd_path.to_string_lossy(),
                "stdout": stdout,
                "stderr": stderr,
            });
            Ok(serde_json::to_string_pretty(&out).unwrap_or_else(|_| out.to_string()))
        }
        "maple_send_session_prompt" => {
            let to = args
                .get("to")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    GatewayCallError::new(
                        StatusCode::BAD_REQUEST,
                        "INVALID_ARGUMENTS",
                        "to (target sessionId) is required",
                    )
                })?;
            let text = args
                .get("text")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    GatewayCallError::new(
                        StatusCode::BAD_REQUEST,
                        "INVALID_ARGUMENTS",
                        "text is required",
                    )
                })?;
            let stored = perform_send_message(state, to, text)
                .await
                .map_err(|(st, val)| {
                    let msg = val
                        .get("error")
                        .and_then(|v| v.as_str())
                        .map(str::to_string)
                        .unwrap_or_else(|| val.to_string());
                    GatewayCallError::new(st, "SEND_FAILED", msg)
                })?;
            Ok(serde_json::to_string_pretty(&stored).unwrap_or_else(|_| "{}".to_string()))
        }
        "maple_list_workflows" => {
            let workflows = crate::scale_workflow::builtin_core_workflows();
            let scale_status = crate::scale_workflow::probe_scale_status().await;
            let out = json!({
                "count": workflows.len(),
                "workflows": workflows,
                "scaleAdapter": scale_status,
            });
            Ok(serde_json::to_string_pretty(&out).unwrap_or_else(|_| out.to_string()))
        }
        "maple_launch_workflow" => {
            let workflow_id = args
                .get("workflowId")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    GatewayCallError::new(
                        StatusCode::BAD_REQUEST,
                        "INVALID_ARGUMENTS",
                        "workflowId is required",
                    )
                })?
                .to_string();
            let objective = args
                .get("objective")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    GatewayCallError::new(
                        StatusCode::BAD_REQUEST,
                        "INVALID_ARGUMENTS",
                        "objective is required",
                    )
                })?
                .to_string();
            let launch_req = crate::scale_workflow::LaunchWorkflowRequest {
                workflow_id,
                objective,
                project_id: args
                    .get("projectId")
                    .and_then(|v| v.as_str())
                    .map(str::to_string),
                default_runtime: args
                    .get("defaultRuntime")
                    .and_then(|v| v.as_str())
                    .map(str::to_string),
                default_provider_id: None,
                default_model: None,
                use_worktree: args.get("useWorktree").and_then(|v| v.as_bool()),
                auto_start: args.get("autoStart").and_then(|v| v.as_bool()),
                run_scale_gate_check: Some(false),
            };
            let outcome = crate::scale_workflow::launch_builtin_workflow(state, launch_req)
                .await
                .map_err(|e| GatewayCallError::new(StatusCode::BAD_REQUEST, "WORKFLOW_LAUNCH_FAILED", e))?;
            Ok(serde_json::to_string_pretty(&outcome).unwrap_or_else(|_| "{}".to_string()))
        }
        "maple_list_skills" => {
            if let Some(sid) = args
                .get("skillId")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let doc = crate::gateway_skills::find_maple_skill(
                    sid,
                    &state.config.host_name,
                    state.config.http_port,
                )
                .ok_or_else(|| {
                    GatewayCallError::new(
                        StatusCode::NOT_FOUND,
                        "SKILL_NOT_FOUND",
                        format!("Unknown MapleOS skill `{sid}`"),
                    )
                })?;
                return Ok(serde_json::to_string_pretty(&doc).unwrap_or(doc.markdown));
            }
            let skills: Vec<_> = crate::gateway_skills::builtin_maple_skills(
                &state.config.host_name,
                state.config.http_port,
            )
            .into_iter()
            .map(|d| d.meta)
            .collect();
            let out = json!({
                "count": skills.len(),
                "skills": skills,
            });
            Ok(serde_json::to_string_pretty(&out).unwrap_or_else(|_| out.to_string()))
        }
        "maple_dispatch_device_task" => {
            let target_env_id = args
                .get("targetEnvId")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    GatewayCallError::new(
                        StatusCode::BAD_REQUEST,
                        "INVALID_ARGUMENTS",
                        "targetEnvId is required",
                    )
                })?;
            let action = args
                .get("action")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    GatewayCallError::new(
                        StatusCode::BAD_REQUEST,
                        "INVALID_ARGUMENTS",
                        "action is required",
                    )
                })?
                .to_ascii_lowercase();
            if !crate::routes::mesh::is_allowed_device_task_action(&action) {
                return Err(GatewayCallError::new(
                    StatusCode::BAD_REQUEST,
                    "INVALID_DEVICE_ACTION",
                    format!("Unsupported device task action `{action}`"),
                ));
            }
            let params = args
                .get("params")
                .cloned()
                .filter(|v| v.is_object())
                .unwrap_or_else(|| json!({}));
            let summary = args
                .get("summary")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| format!("MCP device task `{action}` on `{target_env_id}`"));
            let timeout_ms = args
                .get("timeoutMs")
                .and_then(|v| v.as_u64())
                .unwrap_or(30_000)
                .clamp(1_000, 120_000);

            let outcome = state
                .mesh
                .dispatch_device_task(target_env_id, action.clone(), params, summary, timeout_ms)
                .await
                .map_err(|e| {
                    GatewayCallError::new(StatusCode::BAD_GATEWAY, "DEVICE_TASK_TRANSPORT_ERROR", e)
                })?;

            state.event_bus.publish_with_meta(
                "mesh",
                Some(target_env_id),
                json!({
                    "action": "device-task-completed",
                    "environmentId": target_env_id,
                    "taskAction": action,
                    "outcome": outcome,
                }),
                None,
            );

            if !outcome.ok {
                let code = outcome
                    .code
                    .as_deref()
                    .unwrap_or("DEVICE_TASK_DENIED");
                let err_msg = outcome
                    .error
                    .clone()
                    .unwrap_or_else(|| format!("Device task ended with status `{}`", outcome.status));
                return Err(GatewayCallError::new(
                    StatusCode::FORBIDDEN,
                    if code == "SENSITIVE_PACKAGE_BLOCKED" {
                        "SENSITIVE_PACKAGE_BLOCKED"
                    } else if code == "USER_DENIED" {
                        "USER_DENIED"
                    } else {
                        "DEVICE_TASK_REJECTED"
                    },
                    err_msg,
                ));
            }
            Ok(serde_json::to_string_pretty(&outcome).unwrap_or_else(|_| "{}".to_string()))
        }
        "maple_workflow_list" => {
            let limit = args
                .get("limit")
                .and_then(|v| v.as_u64())
                .unwrap_or(30)
                .clamp(1, 200) as usize;
            let runs = state
                .storage
                .list_workflow_runs(limit)
                .map_err(|e| GatewayCallError::new(StatusCode::INTERNAL_SERVER_ERROR, "STORAGE_ERROR", e))?;
            let out = json!({
                "ok": true,
                "count": runs.len(),
                "runs": runs,
            });
            Ok(serde_json::to_string_pretty(&out).unwrap_or_else(|_| out.to_string()))
        }
        "maple_workflow_verify_gates" => {
            let run_id = args
                .get("runId")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    GatewayCallError::new(
                        StatusCode::BAD_REQUEST,
                        "INVALID_ARGUMENTS",
                        "runId is required",
                    )
                })?;
            let (run, verification) = verify_workflow_run_gates(state, run_id).map_err(|e| {
                if e.starts_with("WORKFLOW_RUN_NOT_FOUND") {
                    GatewayCallError::new(StatusCode::NOT_FOUND, "WORKFLOW_RUN_NOT_FOUND", e)
                } else {
                    GatewayCallError::new(StatusCode::INTERNAL_SERVER_ERROR, "STORAGE_ERROR", e)
                }
            })?;
            let out = json!({
                "ok": true,
                "run": run,
                "verification": verification,
            });
            Ok(serde_json::to_string_pretty(&out).unwrap_or_else(|_| out.to_string()))
        }
        "maple_workflow_record_evidence" => {
            let run_id = args
                .get("runId")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    GatewayCallError::new(
                        StatusCode::BAD_REQUEST,
                        "INVALID_ARGUMENTS",
                        "runId is required",
                    )
                })?;
            let gate = args
                .get("gate")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    GatewayCallError::new(
                        StatusCode::BAD_REQUEST,
                        "INVALID_ARGUMENTS",
                        "gate is required",
                    )
                })?;
            let passed = args
                .get("passed")
                .and_then(|v| v.as_bool())
                .ok_or_else(|| {
                    GatewayCallError::new(
                        StatusCode::BAD_REQUEST,
                        "INVALID_ARGUMENTS",
                        "passed (boolean) is required",
                    )
                })?;
            let summary = args
                .get("summary")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    GatewayCallError::new(
                        StatusCode::BAD_REQUEST,
                        "INVALID_ARGUMENTS",
                        "summary is required",
                    )
                })?;
            let status = args
                .get("status")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(if passed { "passed" } else { "failed" })
                .to_string();
            let workflow_id = args
                .get("workflowId")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .or_else(|| {
                    state
                        .storage
                        .get_workflow_run(run_id)
                        .ok()
                        .flatten()
                        .map(|r| r.workflow_id)
                });
            let details_json = args
                .get("details")
                .and_then(|v| serde_json::to_string(v).ok());

            let rec = WorkflowEvidenceRecord {
                id: format!("ev_mcp_{}", Uuid::new_v4().simple()),
                run_id: Some(run_id.to_string()),
                workflow_id,
                source: "mcp-gateway".to_string(),
                gate: gate.to_string(),
                status,
                passed,
                summary: summary.to_string(),
                details_json,
                created_at: now_ms(),
            };
            state
                .storage
                .insert_workflow_evidence(&rec)
                .map_err(|e| GatewayCallError::new(StatusCode::INTERNAL_SERVER_ERROR, "STORAGE_ERROR", e))?;
            let _ = sync_workflow_run_gate_counters(state, run_id);
            let verification = verify_workflow_run_gates(state, run_id).ok().map(|(_, v)| v);
            state.event_bus.publish_with_meta(
                "workflows",
                Some(&rec.id),
                json!({ "action": "evidence-recorded", "evidence": rec }),
                None,
            );
            let out = json!({
                "ok": true,
                "evidence": rec,
                "verification": verification,
            });
            Ok(serde_json::to_string_pretty(&out).unwrap_or_else(|_| out.to_string()))
        }
        other => Err(GatewayCallError::new(
            StatusCode::NOT_FOUND,
            "UNKNOWN_TOOL",
            format!("Unknown MapleOS gateway tool `{other}`"),
        )),
    }
}

fn sync_session_tool_turn(
    state: &AppState,
    rec: &GatewayToolInvocationRecord,
    content: String,
    output: Option<String>,
) {
    let Some(session_id) = rec.session_id.as_deref().filter(|s| !s.trim().is_empty()) else {
        return;
    };
    let turn_id = rec
        .turn_id
        .clone()
        .unwrap_or_else(|| format!("turn_{}", &rec.id));
    let turn = ChatTurnRecord {
        id: turn_id.clone(),
        session_id: session_id.to_string(),
        role: "tool".to_string(),
        content,
        reasoning: None,
        tool_calls: vec![ChatToolCall {
            id: rec.id.clone(),
            name: rec.tool_name.clone(),
            input: rec.args_json.clone(),
            output,
            status: rec.status.clone(),
        }],
        model: Some("maple-mcp-gateway".to_string()),
        provider_id: Some("maple-mcp-gateway".to_string()),
        tokens_in: None,
        tokens_out: None,
        created_at: rec.created_at,
    };
    let _ = state.storage.append_chat_message(&turn);
    state.event_bus.publish_with_meta(
        "session-stream",
        Some(session_id),
        json!({
            "sessionId": session_id,
            "turnId": turn_id,
            "event": if rec.status == "failed" || rec.status == "denied" { "error" } else { "done" },
            "turn": turn,
        }),
        None,
    );
}

/// Validates 4-tier permissions, workspace boundaries, and approval fences before executing a built-in tool.
pub async fn invoke_gateway_tool(
    state: &AppState,
    req: GatewayToolCallRequest,
) -> Result<GatewayToolCallOutcome, GatewayCallError> {
    invoke_gateway_tool_for_principal(state, req, &ResolvedMcpPrincipal::HostAdmin).await
}

/// Principal-aware invocation enforcing host ceiling + per-client ceiling, ToolProfile,
/// disabled_tools, per-client workspace containment, and monotonic ApprovalAsk gating.
pub async fn invoke_gateway_tool_for_principal(
    state: &AppState,
    req: GatewayToolCallRequest,
    principal: &ResolvedMcpPrincipal,
) -> Result<GatewayToolCallOutcome, GatewayCallError> {
    let tool_name = req.tool_name.trim().to_string();
    if tool_name.is_empty() {
        return Err(GatewayCallError::new(
            StatusCode::BAD_REQUEST,
            "INVALID_ARGUMENTS",
            "toolName is required",
        ));
    }

    let host_policy = load_gateway_policy(&state.storage);
    if !host_policy.enabled {
        return Err(GatewayCallError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "GATEWAY_DISABLED",
            "MapleOS MCP Gateway is disabled in host policy",
        ));
    }

    let spec = find_tool_spec(&tool_name).ok_or_else(|| {
        GatewayCallError::new(
            StatusCode::NOT_FOUND,
            "UNKNOWN_TOOL",
            format!("Unknown MapleOS gateway tool `{tool_name}`"),
        )
    })?;

    // Enforce client-level ToolProfile & disabled_tools before level checks
    principal.allows_tool(&spec.name)?;

    let policy = principal.effective_policy(&host_policy);
    if policy.active_level.rank() < spec.required_level.rank() {
        return Err(GatewayCallError::new(
            StatusCode::FORBIDDEN,
            "PERMISSION_DENIED",
            format!(
                "Tool `{}` requires `{}` permission, but effective level is `{}` (maxLevel `{}`)",
                spec.name,
                spec.required_level.as_str(),
                policy.active_level.as_str(),
                policy.max_level.as_str()
            ),
        ));
    }

    let args_val = if req.arguments.is_object() {
        req.arguments
    } else {
        json!({})
    };

    let scoped_roots = principal.scoped_workspaces();
    let enforce_scoped_path = |resolved: &Path| -> Result<(), GatewayCallError> {
        if scoped_roots.is_empty() {
            return Ok(());
        }
        let ok = scoped_roots.iter().any(|root_str| {
            let root = PathBuf::from(root_str);
            let root_canon = fs::canonicalize(&root).unwrap_or(root);
            path_is_inside(resolved, &root_canon)
        });
        if !ok {
            return Err(GatewayCallError::new(
                StatusCode::FORBIDDEN,
                "WORKSPACE_BOUNDARY_DENIED",
                format!(
                    "Path `{}` is outside scoped client allowedWorkspaces",
                    resolved.display()
                ),
            ));
        }
        Ok(())
    };

    // Pre-validate workspace containment BEFORE raising any approval ask
    if matches!(
        spec.name.as_str(),
        "maple_read_file" | "maple_list_dir" | "maple_write_file"
    ) {
        if let Some(p) = args_val.get("path").and_then(|v| v.as_str()) {
            let resolved = resolve_and_enforce_path(state, &policy, p)?;
            enforce_scoped_path(&resolved)?;
        }
    } else if spec.name == "maple_run_command" {
        if let Some(cwd) = args_val.get("cwd").and_then(|v| v.as_str()) {
            if !cwd.trim().is_empty() {
                let resolved = resolve_and_enforce_path(state, &policy, cwd)?;
                enforce_scoped_path(&resolved)?;
            } else if !scoped_roots.is_empty() {
                return Err(GatewayCallError::new(
                    StatusCode::FORBIDDEN,
                    "WORKSPACE_BOUNDARY_DENIED",
                    "Scoped client with allowedWorkspaces must specify explicit cwd inside boundary",
                ));
            }
        } else if !scoped_roots.is_empty() {
            return Err(GatewayCallError::new(
                StatusCode::FORBIDDEN,
                "WORKSPACE_BOUNDARY_DENIED",
                "Scoped client with allowedWorkspaces must specify explicit cwd inside boundary",
            ));
        }
    }

    // Pre-validate permission ceiling before approval
    if spec.name == "maple_permission"
        && args_val
            .get("action")
            .and_then(|v| v.as_str())
            .is_some_and(|a| a.eq_ignore_ascii_case("set"))
    {
        if !policy.allow_in_chat_switch {
            return Err(GatewayCallError::new(
                StatusCode::FORBIDDEN,
                "PERMISSION_SWITCH_DISABLED",
                "In-chat permission switching is disabled by host policy",
            ));
        }
        if let Some(target_raw) = args_val.get("level").and_then(|v| v.as_str()) {
            let target = PermissionLevel::parse_str(target_raw).ok_or_else(|| {
                GatewayCallError::new(
                    StatusCode::BAD_REQUEST,
                    "INVALID_ARGUMENTS",
                    format!("Unknown permission level `{target_raw}`"),
                )
            })?;
            if target.rank() > policy.max_level.rank() {
                return Err(GatewayCallError::new(
                    StatusCode::FORBIDDEN,
                    "PERMISSION_CEILING_EXCEEDED",
                    format!(
                        "Requested level `{}` exceeds host maxLevel ceiling `{}`",
                        target.as_str(),
                        policy.max_level.as_str()
                    ),
                ));
            }
        }
    }

    let args_json = serde_json::to_string(&args_val).unwrap_or_else(|_| "{}".to_string());
    let risk_level = classify_gateway_tool_risk(&spec, &args_val, &policy);
    let requires_approval =
        req.force_approval || risk_level != RiskLevel::Low || !policy.auto_approve_low_risk;

    let now = now_ms();
    let inv_id = format!("gwinv_{}", Uuid::new_v4().simple());
    let session_id = req
        .session_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            args_val
                .get("_sessionId")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        });
    let turn_id = session_id
        .as_ref()
        .map(|_| format!("turn_{}", Uuid::new_v4().simple()));

    let effective_client_id = principal.client_id_label().or(req.client_id);

    if !requires_approval {
        let mut rec = GatewayToolInvocationRecord {
            id: inv_id,
            session_id,
            client_id: effective_client_id,
            tool_name: spec.name.clone(),
            args_json,
            required_level: spec.required_level.as_str().to_string(),
            risk_level,
            status: "running".to_string(),
            ask_id: None,
            fence_token: None,
            turn_id,
            result_text: None,
            error_text: None,
            created_at: now,
            updated_at: now,
        };
        state
            .storage
            .upsert_gateway_tool_invocation(&rec)
            .map_err(|e| GatewayCallError::new(StatusCode::INTERNAL_SERVER_ERROR, "STORAGE_ERROR", e))?;

        match execute_native_tool(state, &policy, &spec.name, &args_val).await {
            Ok(text) => {
                rec.status = "completed".to_string();
                rec.result_text = Some(text.clone());
                rec.updated_at = now_ms();
                let _ = state.storage.upsert_gateway_tool_invocation(&rec);
                sync_session_tool_turn(
                    state,
                    &rec,
                    format!("[maple-gateway] `{}` completed", rec.tool_name),
                    Some(text),
                );
                state.event_bus.publish_with_meta(
                    "gateway",
                    Some(&rec.id),
                    json!({ "action": "completed", "invocation": rec }),
                    None,
                );
                return Ok(GatewayToolCallOutcome {
                    ok: true,
                    status: "completed".to_string(),
                    requires_approval: false,
                    invocation: rec,
                    ask: None,
                });
            }
            Err(err) => {
                rec.status = "failed".to_string();
                rec.error_text = Some(err.message.clone());
                rec.updated_at = now_ms();
                let _ = state.storage.upsert_gateway_tool_invocation(&rec);
                sync_session_tool_turn(
                    state,
                    &rec,
                    format!("[maple-gateway] `{}` failed: {}", rec.tool_name, err.message),
                    Some(err.message.clone()),
                );
                state.event_bus.publish_with_meta(
                    "gateway",
                    Some(&rec.id),
                    json!({ "action": "failed", "invocation": rec }),
                    None,
                );
                return Err(err);
            }
        }
    }

    // Approval-gated path: persist monotonic ApprovalAsk before any side effect
    let fence_token = state
        .storage
        .next_fence_token()
        .map_err(|e| GatewayCallError::new(StatusCode::INTERNAL_SERVER_ERROR, "STORAGE_ERROR", e))?;
    let ask_id = format!("gwtool_{}", Uuid::new_v4().simple());
    let summary = req
        .summary
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            let preview: String = args_json.chars().take(100).collect();
            format!("Gateway tool `{}` {}", spec.name, preview)
        });

    let ask = ApprovalAsk {
        ask_id: ask_id.clone(),
        session_id: session_id
            .clone()
            .unwrap_or_else(|| "gateway_direct".to_string()),
        environment_id: state.config.environment_id.clone(),
        kind: AskKind::Approval,
        fence_token,
        tool_name: spec.name.clone(),
        summary,
        raw_args: args_json.clone(),
        risk_level,
        status: AskStatus::Pending,
        created_at: now,
        expires_at: now + 10 * 60 * 1000,
        resolved_at: None,
    };
    state
        .storage
        .create_ask(&ask)
        .map_err(|e| GatewayCallError::new(StatusCode::INTERNAL_SERVER_ERROR, "STORAGE_ERROR", e))?;

    let rec = GatewayToolInvocationRecord {
        id: inv_id,
        session_id: session_id.clone(),
        client_id: effective_client_id,
        tool_name: spec.name,
        args_json,
        required_level: spec.required_level.as_str().to_string(),
        risk_level,
        status: "awaiting_approval".to_string(),
        ask_id: Some(ask_id),
        fence_token: Some(fence_token),
        turn_id,
        result_text: None,
        error_text: None,
        created_at: now,
        updated_at: now,
    };
    state
        .storage
        .upsert_gateway_tool_invocation(&rec)
        .map_err(|e| GatewayCallError::new(StatusCode::INTERNAL_SERVER_ERROR, "STORAGE_ERROR", e))?;

    if let Some(sid) = session_id.as_deref() {
        let _ = state
            .storage
            .update_managed_session_phase(sid, SessionPhase::Waiting);
        sync_session_tool_turn(
            state,
            &rec,
            format!(
                "[maple-gateway] `{}` awaiting approval (#{})",
                rec.tool_name, fence_token
            ),
            None,
        );
        state.event_bus.publish_with_meta(
            "sessions",
            Some(sid),
            json!({ "action": "phase-changed", "sessionId": sid, "phase": "waiting" }),
            None,
        );
    }

    state.event_bus.publish_with_meta(
        "asks",
        Some(&ask.ask_id),
        json!({ "action": "created", "ask": ask }),
        None,
    );
    state.event_bus.publish_with_meta(
        "gateway",
        Some(&rec.id),
        json!({ "action": "awaiting_approval", "invocation": rec, "ask": ask }),
        None,
    );

    let sessions = get_cached_or_fresh_sessions(state, false).await;
    broadcast_local_snapshot_from(state, &sessions);

    Ok(GatewayToolCallOutcome {
        ok: true,
        status: "awaiting_approval".to_string(),
        requires_approval: true,
        invocation: rec,
        ask: Some(ask),
    })
}

/// Runs or denies a `gwtool_*` local tool invocation once its `ApprovalAsk` is resolved from
/// Desktop HUD, Cockpit, Mobile Mesh WSS, or IM.
pub async fn handle_gateway_tool_ask_resolved(
    state: AppState,
    ask_id: String,
    action: DecisionAction,
    answer_text: Option<String>,
) {
    let Ok(Some(mut rec)) = state.storage.get_gateway_tool_invocation_by_ask(&ask_id) else {
        return;
    };
    if rec.status != "awaiting_approval" {
        return;
    }

    if matches!(action, DecisionAction::Deny) {
        let reason = answer_text
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Denied by user".to_string());
        rec.status = "denied".to_string();
        rec.error_text = Some(reason.clone());
        rec.updated_at = now_ms();
        let _ = state.storage.upsert_gateway_tool_invocation(&rec);
        if let Some(sid) = rec.session_id.as_deref() {
            let _ = state
                .storage
                .update_managed_session_phase(sid, SessionPhase::Idle);
        }
        sync_session_tool_turn(
            &state,
            &rec,
            format!("[maple-gateway] `{}` denied: {}", rec.tool_name, reason),
            Some(reason),
        );
        state.event_bus.publish_with_meta(
            "gateway",
            Some(&rec.id),
            json!({ "action": "denied", "invocation": rec }),
            None,
        );
        let sessions = get_cached_or_fresh_sessions(&state, false).await;
        broadcast_local_snapshot_from(&state, &sessions);
        return;
    }

    rec.status = "running".to_string();
    rec.updated_at = now_ms();
    let _ = state.storage.upsert_gateway_tool_invocation(&rec);
    state.event_bus.publish_with_meta(
        "gateway",
        Some(&rec.id),
        json!({ "action": "running", "invocation": rec }),
        None,
    );

    let policy = load_gateway_policy(&state.storage);
    let args_val: Value = serde_json::from_str(&rec.args_json).unwrap_or_else(|_| json!({}));

    match execute_native_tool(&state, &policy, &rec.tool_name, &args_val).await {
        Ok(text) => {
            rec.status = "completed".to_string();
            rec.result_text = Some(text.clone());
            rec.updated_at = now_ms();
            let _ = state.storage.upsert_gateway_tool_invocation(&rec);
            if let Some(sid) = rec.session_id.as_deref() {
                let _ = state
                    .storage
                    .update_managed_session_phase(sid, SessionPhase::Idle);
            }
            sync_session_tool_turn(
                &state,
                &rec,
                format!("[maple-gateway] `{}` completed", rec.tool_name),
                Some(text),
            );
            state.event_bus.publish_with_meta(
                "gateway",
                Some(&rec.id),
                json!({ "action": "completed", "invocation": rec }),
                None,
            );
        }
        Err(err) => {
            rec.status = "failed".to_string();
            rec.error_text = Some(err.message.clone());
            rec.updated_at = now_ms();
            let _ = state.storage.upsert_gateway_tool_invocation(&rec);
            if let Some(sid) = rec.session_id.as_deref() {
                let _ = state
                    .storage
                    .update_managed_session_phase(sid, SessionPhase::Idle);
            }
            sync_session_tool_turn(
                &state,
                &rec,
                format!("[maple-gateway] `{}` failed: {}", rec.tool_name, err.message),
                Some(err.message),
            );
            state.event_bus.publish_with_meta(
                "gateway",
                Some(&rec.id),
                json!({ "action": "failed", "invocation": rec }),
                None,
            );
        }
    }

    let sessions = get_cached_or_fresh_sessions(&state, false).await;
    broadcast_local_snapshot_from(&state, &sessions);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permission_levels_clamp_and_classify_risks_honestly() {
        assert_eq!(
            PermissionLevel::Full.clamp(PermissionLevel::Execute),
            PermissionLevel::Execute
        );
        assert_eq!(
            PermissionLevel::Readonly.clamp(PermissionLevel::Execute),
            PermissionLevel::Readonly
        );

        let policy = GatewayPolicy {
            active_level: PermissionLevel::Execute,
            max_level: PermissionLevel::Full,
            ..Default::default()
        };
        let read_spec = find_tool_spec("maple_read_file").unwrap();
        assert_eq!(
            classify_gateway_tool_risk(&read_spec, &json!({"path": "README.md"}), &policy),
            RiskLevel::Low
        );
        assert_eq!(
            classify_gateway_tool_risk(&read_spec, &json!({"path": ".env.local"}), &policy),
            RiskLevel::High
        );

        let write_spec = find_tool_spec("maple_write_file").unwrap();
        assert_eq!(
            classify_gateway_tool_risk(&write_spec, &json!({"path": "out.txt", "content": "ok"}), &policy),
            RiskLevel::Medium
        );

        let cmd_spec = find_tool_spec("maple_run_command").unwrap();
        assert_eq!(
            classify_gateway_tool_risk(&cmd_spec, &json!({"command": "echo hi"}), &policy),
            RiskLevel::Medium
        );
        assert_eq!(
            classify_gateway_tool_risk(&cmd_spec, &json!({"command": "rm -rf /tmp/x"}), &policy),
            RiskLevel::Critical
        );

        let perm_spec = find_tool_spec("maple_permission").unwrap();
        assert_eq!(
            classify_gateway_tool_risk(&perm_spec, &json!({"action": "get"}), &policy),
            RiskLevel::Low
        );
        assert_eq!(
            classify_gateway_tool_risk(
                &perm_spec,
                &json!({"action": "set", "level": "full"}),
                &policy
            ),
            RiskLevel::High
        );
        assert_eq!(
            classify_gateway_tool_risk(
                &perm_spec,
                &json!({"action": "set", "level": "readonly"}),
                &policy
            ),
            RiskLevel::Low
        );
    }

    #[test]
    fn tool_profile_and_scoped_principal_ceiling_and_disabled_tools_enforced() {
        assert!(ToolProfile::Workflows.allows_tool("maple_workflow_list"));
        assert!(ToolProfile::Workflows.allows_tool("maple_workflow_verify_gates"));
        assert!(ToolProfile::Workflows.allows_tool("maple_workflow_record_evidence"));
        assert!(!ToolProfile::Workflows.allows_tool("maple_run_command"));

        assert!(ToolProfile::Coding.allows_tool("maple_read_file"));
        assert!(!ToolProfile::Coding.allows_tool("maple_dispatch_device_task"));

        let host_policy = GatewayPolicy {
            enabled: true,
            active_level: PermissionLevel::Execute,
            max_level: PermissionLevel::Full,
            allow_in_chat_switch: true,
            auto_approve_low_risk: true,
            workspace_roots: Vec::new(),
            updated_at: 1,
        };
        let client = GatewayClientRecord {
            client_id: "gwc_1".to_string(),
            name: "Cursor Agent".to_string(),
            token_prefix: "maple_gw_1234567".to_string(),
            max_level: "workspace_write".to_string(),
            active_level: "full".to_string(),
            tool_profile: "coding".to_string(),
            allowed_workspaces: vec!["/repo/a".to_string()],
            disabled_tools: vec!["maple_write_file".to_string()],
            revoked: false,
            expires_at: None,
            last_used_at: None,
            request_count: 0,
            created_at: 1,
            updated_at: 1,
        };
        let principal = ResolvedMcpPrincipal::ScopedClient(Box::new(client));
        let eff = principal.effective_policy(&host_policy);
        assert_eq!(eff.max_level, PermissionLevel::WorkspaceWrite);
        assert_eq!(eff.active_level, PermissionLevel::WorkspaceWrite);
        assert!(!eff.allow_in_chat_switch);

        assert!(principal.allows_tool("maple_read_file").is_ok());
        assert_eq!(
            principal.allows_tool("maple_write_file").unwrap_err().code,
            "TOOL_DISABLED_FOR_CLIENT"
        );
        assert_eq!(
            principal.allows_tool("maple_dispatch_device_task").unwrap_err().code,
            "TOOL_OUTSIDE_PROFILE"
        );

        let visible = list_gateway_tools_for_principal(&host_policy, &principal, false);
        assert!(visible.iter().any(|t| t.name == "maple_read_file"));
        assert!(visible.iter().any(|t| t.name == "maple_workflow_verify_gates"));
        assert!(!visible.iter().any(|t| t.name == "maple_write_file"));
        assert!(!visible.iter().any(|t| t.name == "maple_run_command"));

        let (tok1, hash1, pref1) = generate_scoped_gateway_token();
        let (tok2, hash2, _) = generate_scoped_gateway_token();
        assert!(tok1.starts_with("maple_gw_"));
        assert!(pref1.starts_with("maple_gw_"));
        assert_ne!(tok1, tok2);
        assert_eq!(hash1, hash_gateway_token(&tok1));
        assert_ne!(hash1, hash2);
    }
}
