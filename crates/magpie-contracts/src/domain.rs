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
    pub created_at: u64,
    pub updated_at: u64,
}

fn default_bot_group_rounds() -> u32 {
    4
}

fn default_bot_group_routing() -> String {
    "mention-or-auto".to_string()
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
            created_at: 100,
            updated_at: 200,
        };
        let grp_val = serde_json::to_value(&grp).unwrap();
        assert_eq!(grp_val["memberBotIds"][0], "magpie-steward");
        assert_eq!(grp_val["maxRounds"], 4);
        assert_eq!(serde_json::from_value::<BotGroupRecord>(grp_val).unwrap(), grp);
    }
}
