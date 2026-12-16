//! SQLite WAL-backed Multi-Agent Collaboration Orchestrator for Magpie Deck (鹊枢).
//!
//! Manages collaboration runs, cycle-checked task DAGs, concurrency-capped
//! dispatch, durable actor mailboxes, fenced decision gates, and convergence.

pub mod dag;
pub mod models;
pub mod store;
pub mod templates;

pub use dag::{detect_cycle, validate_dag_and_depths, MAX_ALLOWED_DEPTH};
pub use models::{
    CollabAssignment, CollabMessage, CollabMode, CollabTask, ConvergenceStats, DecisionGate,
    ModeTemplate, NewTaskInput, PaperPlaneDescriptor, RunSnapshot, StarterTaskTemplate,
    WorkflowRun,
};
pub use store::OrchestratorStore;
pub use templates::list_mode_templates;

pub const ORCHESTRATOR_VERSION: &str = "2.2.0";
