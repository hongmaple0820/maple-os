use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// Collaboration preset topology supported by the Magpie multi-agent engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CollabMode {
    ManagerWorker,
    PlannerExec,
    ResearchReview,
    ParallelAgents,
    Pipeline,
    HumanInTheLoop,
}

impl CollabMode {
    /// Returns the canonical snake_case wire and SQLite representation.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ManagerWorker => "manager_worker",
            Self::PlannerExec => "planner_exec",
            Self::ResearchReview => "research_review",
            Self::ParallelAgents => "parallel_agents",
            Self::Pipeline => "pipeline",
            Self::HumanInTheLoop => "human_in_the_loop",
        }
    }
}

impl fmt::Display for CollabMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for CollabMode {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "manager_worker" => Ok(Self::ManagerWorker),
            "planner_exec" => Ok(Self::PlannerExec),
            "research_review" => Ok(Self::ResearchReview),
            "parallel_agents" => Ok(Self::ParallelAgents),
            "pipeline" => Ok(Self::Pipeline),
            "human_in_the_loop" => Ok(Self::HumanInTheLoop),
            _ => Err(format!("INVALID_COLLAB_MODE: {s}")),
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_runtime() -> String {
    "llm".to_string()
}

fn default_max_rounds() -> u32 {
    12
}

/// Top-level multi-agent collaboration run backed by SQLite WAL.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRun {
    pub id: String,
    pub project_id: String,
    pub objective: String,
    pub mode: CollabMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coordinator_instance_id: Option<String>,
    pub max_concurrency: u32,
    pub max_depth: u32,
    #[serde(default = "default_true")]
    pub use_worktree: bool,
    #[serde(default = "default_runtime")]
    pub default_runtime: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_provider_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_model: Option<String>,
    #[serde(default = "default_max_rounds")]
    pub max_rounds: u32,
    #[serde(default)]
    pub rounds_used: u32,
    pub status: String,
    pub created_at: u64,
    pub updated_at: u64,
}

/// Directed-acyclic task node inside a collaboration run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollabTask {
    pub id: String,
    pub run_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_task_id: Option<String>,
    pub title: String,
    pub spec_md: String,
    pub role: String,
    pub deps: Vec<String>,
    pub status: String,
    pub depth: u32,
    pub attempt_no: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assigned_instance_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_slug: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_summary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_of: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default)]
    pub requires_gate: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_log: Option<String>,
    pub created_at: u64,
    pub updated_at: u64,
}

/// Worker instance execution attempt assigned to a `CollabTask`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollabAssignment {
    pub id: String,
    pub task_id: String,
    pub run_id: String,
    pub instance_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_path: Option<String>,
    pub state: String,
    pub attempt_no: u32,
    pub started_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<u64>,
}

/// Durable actor-to-actor mailbox message scoped to a collaboration run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollabMessage {
    pub id: String,
    pub run_id: String,
    pub from_actor: String,
    pub to_target: String,
    pub kind: String,
    pub body: String,
    pub created_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acked_at: Option<u64>,
}

/// Fenced human-in-the-loop decision gate blocking a `CollabTask`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DecisionGate {
    pub id: String,
    pub run_id: String,
    pub task_id: String,
    pub title: String,
    pub summary: String,
    pub risk_level: String,
    pub fence_token: u64,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision_note: Option<String>,
    pub created_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_at: Option<u64>,
}

/// Aggregate convergence counters for a collaboration run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConvergenceStats {
    pub total: u32,
    pub pending: u32,
    pub ready: u32,
    pub dispatched: u32,
    pub blocked: u32,
    pub completed: u32,
    pub failed: u32,
    pub converged: bool,
}

/// Complete point-in-time snapshot of a collaboration run and its entities.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunSnapshot {
    pub run: WorkflowRun,
    pub tasks: Vec<CollabTask>,
    pub assignments: Vec<CollabAssignment>,
    pub messages: Vec<CollabMessage>,
    pub gates: Vec<DecisionGate>,
    pub convergence: ConvergenceStats,
}

/// Starter task specification within a `ModeTemplate` preset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StarterTaskTemplate {
    pub key: String,
    pub title: String,
    pub role: String,
    pub spec_md: String,
    pub deps: Vec<String>,
}

/// Reusable collaboration mode preset with a starter task DAG.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModeTemplate {
    pub mode: CollabMode,
    pub name: String,
    pub description: String,
    pub starter_tasks: Vec<StarterTaskTemplate>,
}

/// Input specification for seeding initial tasks when creating a `WorkflowRun`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewTaskInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_task_id: Option<String>,
    pub title: String,
    pub spec_md: String,
    pub role: String,
    #[serde(default)]
    pub deps: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default)]
    pub requires_gate: bool,
}

impl From<StarterTaskTemplate> for NewTaskInput {
    fn from(tpl: StarterTaskTemplate) -> Self {
        Self {
            key: Some(tpl.key),
            parent_task_id: None,
            title: tpl.title,
            spec_md: tpl.spec_md,
            role: tpl.role,
            deps: tpl.deps,
            runtime_id: None,
            provider_id: None,
            model: None,
            requires_gate: false,
        }
    }
}

impl From<&StarterTaskTemplate> for NewTaskInput {
    fn from(tpl: &StarterTaskTemplate) -> Self {
        Self {
            key: Some(tpl.key.clone()),
            parent_task_id: None,
            title: tpl.title.clone(),
            spec_md: tpl.spec_md.clone(),
            role: tpl.role.clone(),
            deps: tpl.deps.clone(),
            runtime_id: None,
            provider_id: None,
            model: None,
            requires_gate: false,
        }
    }
}

/// Lightweight descriptor emitted for UI paper-plane handoff animations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaperPlaneDescriptor {
    pub from_actor: String,
    pub to_role: String,
    pub summary: String,
}

/// Validates allowed `CollabMessage.kind` wire values.
pub(crate) fn validate_message_kind(kind: &str) -> Result<(), String> {
    match kind {
        "dispatch" | "worker_done" | "question" | "handoff" | "broadcast" => Ok(()),
        _ => Err(format!("INVALID_MESSAGE_KIND: {kind}")),
    }
}

/// Validates allowed `WorkflowRun.status` wire values.
pub(crate) fn validate_run_status(status: &str) -> Result<(), String> {
    match status {
        "active" | "paused" | "completed" | "failed" => Ok(()),
        _ => Err(format!("INVALID_RUN_STATUS: {status}")),
    }
}

/// Validates allowed `DecisionGate.risk_level` wire values.
pub(crate) fn validate_risk_level(risk_level: &str) -> Result<(), String> {
    match risk_level {
        "low" | "medium" | "high" | "critical" => Ok(()),
        _ => Err(format!("INVALID_RISK_LEVEL: {risk_level}")),
    }
}
