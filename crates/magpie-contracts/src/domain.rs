use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Registered local or group project workspace managed by MapleOS.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectRecord {
    pub id: String,
    pub name: String,
    pub root_path: String,
    pub repo_kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rules_path: Option<String>,
    #[serde(default)]
    pub budget_usd: Option<f64>,
    pub created_at: u64,
    pub updated_at: u64,
}

/// Reusable or project-scoped Agent persona/template definition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentDefinitionRecord {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    pub name: String,
    pub role: String,
    pub runtime_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<String>,
    pub system_notes: String,
    pub pet_skin: String,
    pub tool_policy_json: String,
    pub is_template: bool,
    pub created_at: u64,
    pub updated_at: u64,
}

/// Supervised live or exited Agent process instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentInstanceRecord {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub definition_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    pub device_id: String,
    pub client: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    pub worktree_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pty_id: Option<String>,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    pub started_at: u64,
    pub updated_at: u64,
    pub last_heartbeat_at: u64,
}

/// OpenAI / Anthropic compatible LLM provider profile (never exposes plaintext API keys).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmProviderRecord {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub base_url: String,
    pub default_model: String,
    #[serde(default)]
    pub models: Vec<String>,
    pub has_api_key: bool,
    pub enabled: bool,
    pub created_at: u64,
    pub updated_at: u64,
}

/// Structured tool invocation inside a session chat turn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatToolCall {
    pub id: String,
    pub name: String,
    pub input: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    pub status: String,
}

/// Unified chat turn across native LLM sessions and external CLI transcripts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatTurnRecord {
    pub id: String,
    pub session_id: String,
    pub role: String,
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<String>,
    #[serde(default)]
    pub tool_calls: Vec<ChatToolCall>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens_in: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens_out: Option<u64>,
    pub created_at: u64,
}

/// Complete structured transcript & runtime metadata for a unified session workspace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionTranscriptPayload {
    pub session_id: String,
    pub client: String,
    pub title: String,
    pub origin_mode: String,
    pub project_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_path: Option<String>,
    pub phase: String,
    pub source_kind: String,
    pub verified: bool,
    pub reachable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pty_id: Option<String>,
    #[serde(default)]
    pub turns: Vec<ChatTurnRecord>,
}

/// Persisted versioned event envelope for EventBus v2 replay and SSE fanout.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EventEnvelope {
    pub seq: u64,
    pub event_id: String,
    pub host_id: String,
    pub topic: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_id: Option<String>,
    pub payload: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idempotency_key: Option<String>,
    pub created_at: u64,
}

/// Single Agent execution platform bound 1:1 to a Bot (MVP-2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AgentPlatformKind {
    ClaudeCode,
    Codex,
    OpenCode,
    Hermes,
    Antigravity,
    OllamaTool,
    #[default]
    OpenAiCompat,
    McpExternal,
}

impl AgentPlatformKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude_code",
            Self::Codex => "codex",
            Self::OpenCode => "opencode",
            Self::Hermes => "hermes",
            Self::Antigravity => "antigravity",
            Self::OllamaTool => "ollama_tool",
            Self::OpenAiCompat => "open_ai_compat",
            Self::McpExternal => "mcp_external",
        }
    }

    /// Parses canonical or friendly runtime aliases (e.g. `claude` -> `ClaudeCode`, `llm` -> `OpenAiCompat`).
    pub fn parse_loose(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "claude" | "claude-code" | "claude_code" => Some(Self::ClaudeCode),
            "codex" | "codex-cli" | "codex_cli" => Some(Self::Codex),
            "opencode" | "open-code" | "open_code" => Some(Self::OpenCode),
            "hermes" | "hermes-agent" | "hermes_agent" => Some(Self::Hermes),
            "antigravity" | "agy" => Some(Self::Antigravity),
            "ollama" | "ollama-tool" | "ollama_tool" => Some(Self::OllamaTool),
            "openai" | "openai-compat" | "openai_compat" | "open_ai_compat" | "llm" => {
                Some(Self::OpenAiCompat)
            }
            "mcp" | "mcp-external" | "mcp_external" | "mcp-agent" => Some(Self::McpExternal),
            _ => None,
        }
    }

    /// Honest platform capability matrix (never fabricates unsupported capabilities).
    pub const fn capabilities(self) -> PlatformCapabilities {
        match self {
            Self::ClaudeCode => PlatformCapabilities {
                supports_streaming: true,
                supports_native_fork: true,
                supports_pty_attach: true,
                supports_file_attachments: true,
                supports_image_input: true,
                supports_tool_approval_fence: true,
                supports_mid_turn_steer: true,
            },
            Self::Codex => PlatformCapabilities {
                supports_streaming: true,
                supports_native_fork: false,
                supports_pty_attach: true,
                supports_file_attachments: true,
                supports_image_input: true,
                supports_tool_approval_fence: true,
                supports_mid_turn_steer: false,
            },
            Self::OpenCode | Self::Hermes | Self::Antigravity => PlatformCapabilities {
                supports_streaming: true,
                supports_native_fork: false,
                supports_pty_attach: true,
                supports_file_attachments: true,
                supports_image_input: false,
                supports_tool_approval_fence: true,
                supports_mid_turn_steer: false,
            },
            Self::OllamaTool | Self::OpenAiCompat => PlatformCapabilities {
                supports_streaming: true,
                supports_native_fork: true,
                supports_pty_attach: false,
                supports_file_attachments: true,
                supports_image_input: true,
                supports_tool_approval_fence: true,
                supports_mid_turn_steer: false,
            },
            Self::McpExternal => PlatformCapabilities {
                supports_streaming: false,
                supports_native_fork: false,
                supports_pty_attach: false,
                supports_file_attachments: false,
                supports_image_input: false,
                supports_tool_approval_fence: true,
                supports_mid_turn_steer: false,
            },
        }
    }
}

/// Workspace filesystem isolation policy for a Bot inside a group project workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceIsolationPolicy {
    #[default]
    SharedProjectRoot,
    DedicatedWorktree,
    BotHomeSandbox,
}

/// Declared execution capabilities of an `AgentPlatformKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformCapabilities {
    pub supports_streaming: bool,
    pub supports_native_fork: bool,
    pub supports_pty_attach: bool,
    pub supports_file_attachments: bool,
    pub supports_image_input: bool,
    pub supports_tool_approval_fence: bool,
    pub supports_mid_turn_steer: bool,
}

fn default_execution_host_id() -> String {
    "local".to_string()
}

fn default_permission_ceiling() -> String {
    "workspace_write".to_string()
}

/// Strict 1:1 Bot <-> Agent Platform binding configuration (MVP-2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotAgentBinding {
    #[serde(default)]
    pub platform: AgentPlatformKind,
    #[serde(default = "default_execution_host_id")]
    pub execution_host_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<String>,
    #[serde(default = "default_permission_ceiling")]
    pub permission_ceiling: String,
    #[serde(default)]
    pub isolation: WorkspaceIsolationPolicy,
    #[serde(default)]
    pub enabled_skill_ids: Vec<String>,
    #[serde(default)]
    pub enabled_mcp_server_ids: Vec<String>,
}

impl Default for BotAgentBinding {
    fn default() -> Self {
        Self {
            platform: AgentPlatformKind::OpenAiCompat,
            execution_host_id: default_execution_host_id(),
            provider_id: None,
            default_model: None,
            reasoning_effort: None,
            permission_ceiling: default_permission_ceiling(),
            isolation: WorkspaceIsolationPolicy::SharedProjectRoot,
            enabled_skill_ids: Vec::new(),
            enabled_mcp_server_ids: Vec::new(),
        }
    }
}

impl BotAgentBinding {
    pub fn validate(&self) -> Result<(), String> {
        let host = self.execution_host_id.trim();
        if host.is_empty() || host.len() > 80 {
            return Err("agent.executionHostId must be 1..80 characters".to_string());
        }
        match self.permission_ceiling.trim().to_ascii_lowercase().as_str() {
            "readonly" | "workspace_write" | "execute" | "full" => {}
            other => {
                return Err(format!(
                    "invalid agent.permissionCeiling `{other}` (expected readonly|workspace_write|execute|full)"
                ));
            }
        }
        if let Some(ref eff) = self.reasoning_effort {
            let e = eff.trim().to_ascii_lowercase();
            if !e.is_empty() && !matches!(e.as_str(), "low" | "medium" | "high" | "auto") {
                return Err(format!(
                    "invalid agent.reasoningEffort `{eff}` (expected low|medium|high|auto)"
                ));
            }
        }
        Ok(())
    }
}

/// Group-level routing mode governing Round-1 responder selection when no explicit `@Bot` is given.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GroupRoutingMode {
    MentionOnly,
    #[default]
    MentionOrSmart,
    CoordinatorFirst,
    BroadcastAll,
    RoundRobin,
}

impl GroupRoutingMode {
    pub fn parse_loose(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "mention-only" | "mention_only" => Self::MentionOnly,
            "coordinator-first" | "coordinator_first" => Self::CoordinatorFirst,
            "broadcast-all" | "broadcast_all" | "all-members" | "all_members" => Self::BroadcastAll,
            "round-robin" | "round_robin" => Self::RoundRobin,
            _ => Self::MentionOrSmart,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MentionOnly => "mention_only",
            Self::MentionOrSmart => "mention_or_smart",
            Self::CoordinatorFirst => "coordinator_first",
            Self::BroadcastAll => "broadcast_all",
            Self::RoundRobin => "round_robin",
        }
    }
}

fn default_member_role_in_group() -> String {
    "worker".to_string()
}

/// Per-member configuration inside a `BotGroupRecord` (supports local and remote-host Bots).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupMemberSpec {
    pub bot_id: String,
    #[serde(default = "default_execution_host_id")]
    pub host_env_id: String,
    #[serde(default = "default_member_role_in_group")]
    pub role_in_group: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_override: Option<String>,
    #[serde(default)]
    pub muted: bool,
}

fn default_max_parallel_bots() -> u32 {
    3
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotGroupRecord {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub topic: String,
    #[serde(default)]
    pub member_bot_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_project_id: Option<String>,
    #[serde(default = "default_bot_group_rounds")]
    pub max_rounds: u32,
    #[serde(default = "default_bot_group_routing")]
    pub routing_mode: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_root: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coordinator_bot_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<GroupMemberSpec>,
    #[serde(default = "default_max_parallel_bots")]
    pub max_parallel_bots: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_scale_workflow_id: Option<String>,
    pub created_at: u64,
    pub updated_at: u64,
}

fn default_bot_group_rounds() -> u32 {
    4
}

fn default_bot_group_routing() -> String {
    "mention-or-auto".to_string()
}

/// Independent working thread inside a multi-bot group workspace (or 1:1 DM room).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupThreadRecord {
    pub id: String,
    pub room_kind: String, // "group" | "dm"
    pub room_id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_thread_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fork_from_message_id: Option<String>,
    pub status: String, // active | running | awaiting_approval | archived
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_dispatch_id: Option<String>,
    pub created_at: u64,
    pub updated_at: u64,
}

/// Per-thread isolated Git worktree & agent session binding for a member Bot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotThreadWorktreeRecord {
    pub thread_id: String,
    pub bot_id: String,
    #[serde(default = "default_execution_host_id")]
    pub host_env_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_session_id: Option<String>,
    pub worktree_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_checkpoint_ref: Option<String>,
    pub updated_at: u64,
}

/// Structured attachment or code snippet reference attached to a chat message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageAttachment {
    pub id: String,
    pub kind: String, // file | image | audio | code_ref | git_diff
    pub name: String,
    #[serde(default)]
    pub mime_type: String,
    #[serde(default)]
    pub byte_size: u64,
    pub storage_path: String,
    #[serde(default)]
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_range: Option<(u32, u32)>,
}

/// Persisted atomic turn execution record for multi-bot group dispatch & auditability.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnDispatchRecord {
    pub operation_id: String,
    pub dispatch_id: String,
    pub thread_id: String,
    pub round_no: u32,
    pub bot_id: String,
    #[serde(default = "default_execution_host_id")]
    pub host_env_id: String,
    pub platform: AgentPlatformKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_used: Option<String>,
    pub triggered_by_message_id: String,
    pub triggered_by_actor: String, // "user" or "@bot_id"
    pub status: String, // queued|preparing_workspace|thinking|tooling|awaiting_approval|streaming|completed|failed|cancelled|unknown_remote
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_ask_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fence_token: Option<u64>,
    #[serde(default)]
    pub handed_off_bot_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens_in: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens_out: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
    pub created_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotChatMessageRecord {
    pub id: String,
    pub room_kind: String,
    pub room_id: String,
    pub sender_kind: String,
    pub sender_id: String,
    pub sender_name: String,
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<String>,
    #[serde(default)]
    pub mentions: Vec<String>,
    #[serde(default)]
    pub round_no: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens_in: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens_out: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dispatched_ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dispatch_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<MessageAttachment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_source: Option<String>,
    pub created_at: u64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn domain_records_roundtrip_camel_case() {
        let project = ProjectRecord {
            id: "proj_1".to_string(),
            name: "Magpie Deck".to_string(),
            root_path: "/repo/magpie-deck".to_string(),
            repo_kind: "git".to_string(),
            default_branch: Some("main".to_string()),
            rules_path: Some("AGENTS.md".to_string()),
            budget_usd: Some(42.5),
            created_at: 1_700_000_000_000,
            updated_at: 1_700_000_001_000,
        };
        let proj_val = serde_json::to_value(&project).unwrap();
        assert_eq!(proj_val["rootPath"], "/repo/magpie-deck");
        assert_eq!(proj_val["repoKind"], "git");
        assert_eq!(proj_val["defaultBranch"], "main");
        assert_eq!(proj_val["rulesPath"], "AGENTS.md");
        assert_eq!(proj_val["budgetUsd"], 42.5);
        assert_eq!(proj_val["createdAt"], 1_700_000_000_000_u64);
        assert_eq!(proj_val["updatedAt"], 1_700_000_001_000_u64);
        assert_eq!(serde_json::from_value::<ProjectRecord>(proj_val).unwrap(), project);

        let project_null_budget = ProjectRecord {
            budget_usd: None,
            default_branch: None,
            rules_path: None,
            ..project.clone()
        };
        let null_val = serde_json::to_value(&project_null_budget).unwrap();
        assert!(null_val.as_object().unwrap().contains_key("budgetUsd"));
        assert_eq!(null_val["budgetUsd"], Value::Null);
        assert!(!null_val.as_object().unwrap().contains_key("defaultBranch"));

        let def = AgentDefinitionRecord {
            id: "def_1".to_string(),
            project_id: Some("proj_1".to_string()),
            name: "Claude Architect".to_string(),
            role: "architect".to_string(),
            runtime_id: "claude".to_string(),
            model: Some("claude-sonnet-4-5".to_string()),
            reasoning_effort: Some("high".to_string()),
            system_notes: "Design first".to_string(),
            pet_skin: "pip".to_string(),
            tool_policy_json: "{}".to_string(),
            is_template: true,
            created_at: 100,
            updated_at: 200,
        };
        let def_val = serde_json::to_value(&def).unwrap();
        assert_eq!(def_val["projectId"], "proj_1");
        assert_eq!(def_val["runtimeId"], "claude");
        assert_eq!(def_val["model"], "claude-sonnet-4-5");
        assert_eq!(def_val["reasoningEffort"], "high");
        assert_eq!(def_val["systemNotes"], "Design first");
        assert_eq!(def_val["petSkin"], "pip");
        assert_eq!(def_val["toolPolicyJson"], "{}");
        assert_eq!(def_val["isTemplate"], true);
        assert_eq!(serde_json::from_value::<AgentDefinitionRecord>(def_val).unwrap(), def);

        let inst = AgentInstanceRecord {
            id: "inst_1".to_string(),
            definition_id: Some("def_1".to_string()),
            project_id: Some("proj_1".to_string()),
            device_id: "env_1".to_string(),
            client: "claude".to_string(),
            model: Some("claude-sonnet-4-5".to_string()),
            reasoning_effort: Some("medium".to_string()),
            session_id: Some("sess_1".to_string()),
            worktree_path: "/repo/wt1".to_string(),
            pid: Some(4321),
            pty_id: None,
            status: "running".to_string(),
            exit_code: Some(0),
            started_at: 1000,
            updated_at: 2000,
            last_heartbeat_at: 2000,
        };
        let inst_val = serde_json::to_value(&inst).unwrap();
        assert_eq!(inst_val["definitionId"], "def_1");
        assert_eq!(inst_val["deviceId"], "env_1");
        assert_eq!(inst_val["worktreePath"], "/repo/wt1");
        assert_eq!(inst_val["exitCode"], 0);
        assert_eq!(inst_val["startedAt"], 1000);
        assert_eq!(inst_val["lastHeartbeatAt"], 2000);
        assert_eq!(serde_json::from_value::<AgentInstanceRecord>(inst_val).unwrap(), inst);

        let env = EventEnvelope {
            seq: 7,
            event_id: "ev_7".to_string(),
            host_id: "env_1".to_string(),
            topic: "settings".to_string(),
            entity_id: Some("hud".to_string()),
            payload: json!({ "hudMode": "dock" }),
            idempotency_key: Some("k1".to_string()),
            created_at: 3000,
        };
        let env_val = serde_json::to_value(&env).unwrap();
        assert_eq!(env_val["eventId"], "ev_7");
        assert_eq!(env_val["hostId"], "env_1");
        assert_eq!(env_val["entityId"], "hud");
        assert_eq!(env_val["idempotencyKey"], "k1");
        assert_eq!(serde_json::from_value::<EventEnvelope>(env_val).unwrap(), env);

        let grp = BotGroupRecord {
            id: "grp_1".to_string(),
            name: "Core Council".to_string(),
            topic: "Review PRs".to_string(),
            member_bot_ids: vec!["magpie-steward".to_string(), "reviewer".to_string()],
            default_project_id: Some("proj_1".to_string()),
            max_rounds: 4,
            routing_mode: "mention-or-auto".to_string(),
            workspace_root: Some("/repo/magpie-deck".to_string()),
            coordinator_bot_id: Some("magpie-steward".to_string()),
            members: vec![GroupMemberSpec {
                bot_id: "magpie-steward".to_string(),
                host_env_id: "local".to_string(),
                role_in_group: "coordinator".to_string(),
                worktree_branch: None,
                permission_override: None,
                muted: false,
            }],
            max_parallel_bots: 3,
            default_scale_workflow_id: Some("software-delivery".to_string()),
            created_at: 100,
            updated_at: 200,
        };
        let grp_val = serde_json::to_value(&grp).unwrap();
        assert_eq!(grp_val["memberBotIds"][0], "magpie-steward");
        assert_eq!(grp_val["maxRounds"], 4);
        assert_eq!(grp_val["coordinatorBotId"], "magpie-steward");
        assert_eq!(grp_val["maxParallelBots"], 3);
        assert_eq!(serde_json::from_value::<BotGroupRecord>(grp_val).unwrap(), grp);
    }

    #[test]
    fn mvp2_agent_platform_binding_and_capabilities_invariants() {
        assert_eq!(AgentPlatformKind::parse_loose("claude"), Some(AgentPlatformKind::ClaudeCode));
        assert_eq!(AgentPlatformKind::parse_loose("codex"), Some(AgentPlatformKind::Codex));
        assert_eq!(AgentPlatformKind::parse_loose("llm"), Some(AgentPlatformKind::OpenAiCompat));
        assert_eq!(AgentPlatformKind::parse_loose("unknown-xyz"), None);

        let cc_caps = AgentPlatformKind::ClaudeCode.capabilities();
        assert!(cc_caps.supports_pty_attach);
        assert!(cc_caps.supports_tool_approval_fence);
        assert!(cc_caps.supports_mid_turn_steer);

        let mcp_caps = AgentPlatformKind::McpExternal.capabilities();
        assert!(!mcp_caps.supports_pty_attach);
        assert!(mcp_caps.supports_tool_approval_fence);

        let mut binding = BotAgentBinding {
            platform: AgentPlatformKind::Codex,
            isolation: WorkspaceIsolationPolicy::DedicatedWorktree,
            ..Default::default()
        };
        assert!(binding.validate().is_ok());

        binding.permission_ceiling = "root_sudo".to_string();
        assert!(binding.validate().is_err());

        binding.permission_ceiling = "execute".to_string();
        binding.reasoning_effort = Some("invalid-level".to_string());
        assert!(binding.validate().is_err());
    }
}
