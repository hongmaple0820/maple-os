use std::str::FromStr;

use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use magpie_contracts::approvals::{
    ApprovalAsk, AskKind, AskStatus, DecisionAction, DecisionChannel, DecisionRequest, RiskLevel,
};
use magpie_orchestrator::{CollabMode, NewTaskInput, OrchestratorStore, MAX_ALLOWED_DEPTH};
use serde::Deserialize;
use serde_json::json;

use crate::collab_runner::trigger_run_execution;
use crate::server::{now_ms, AppState};

fn orch_err_response(err: String) -> Response {
    if err.starts_with("409 FENCE_CONFLICT") {
        return (
            StatusCode::CONFLICT,
            Json(json!({
                "ok": false,
                "code": "FENCE_CONFLICT",
                "error": err,
            })),
        )
            .into_response();
    }
    if err.contains("NOT_FOUND") {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({
                "ok": false,
                "code": "NOT_FOUND",
                "error": err,
            })),
        )
            .into_response();
    }
    let code = if err.starts_with("DAG_CYCLE_DETECTED") {
        "DAG_CYCLE_DETECTED"
    } else if err.starts_with("MISSING_DEPENDENCY") {
        "MISSING_DEPENDENCY"
    } else if err.starts_with("MAX_DEPTH_EXCEEDED") {
        "MAX_DEPTH_EXCEEDED"
    } else if err.starts_with("INVALID_COLLAB_MODE") {
        "INVALID_COLLAB_MODE"
    } else if err.starts_with("TASK_BLOCKED_BY_GATE") {
        "TASK_BLOCKED_BY_GATE"
    } else {
        "COLLAB_ERROR"
    };
    (
        StatusCode::BAD_REQUEST,
        Json(json!({
            "ok": false,
            "code": code,
            "error": err,
        })),
    )
        .into_response()
}

fn emit_paper_plane(state: &AppState, from_actor: &str, to_target: &str, summary: &str) {
    if !state.pets_active.lock().map(|g| *g).unwrap_or(true) {
        return;
    }
    if let Ok(mut pets) = state.pets.lock() {
        let flight = pets.trigger_paper_plane(from_actor, to_target, summary, now_ms());
        state.event_bus.publish_with_meta(
            "pets",
            Some(&flight.id),
            json!({ "action": "paper-plane", "plane": flight }),
            None,
        );
    }
}

pub async fn handle_collab_templates() -> impl IntoResponse {
    let templates = OrchestratorStore::list_mode_templates();
    Json(json!({
        "at": now_ms(),
        "templates": templates,
    }))
}

pub async fn handle_collab_list_runs(State(state): State<AppState>) -> impl IntoResponse {
    match state.orchestrator.list_runs() {
        Ok(runs) => {
            let mut snapshots = Vec::with_capacity(runs.len());
            for run in runs {
                if let Ok(snap) = state.orchestrator.get_snapshot(&run.id) {
                    snapshots.push(snap);
                }
            }
            Json(json!({
                "at": now_ms(),
                "runs": snapshots,
            }))
            .into_response()
        }
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateRunBody {
    #[serde(default)]
    pub project_id: String,
    pub objective: String,
    pub mode: String,
    #[serde(default)]
    pub max_concurrency: Option<u32>,
    #[serde(default)]
    pub max_depth: Option<u32>,
    #[serde(default)]
    pub use_worktree: Option<bool>,
    #[serde(default)]
    pub default_runtime: Option<String>,
    #[serde(default)]
    pub default_provider_id: Option<String>,
    #[serde(default)]
    pub default_model: Option<String>,
    #[serde(default)]
    pub max_rounds: Option<u32>,
    #[serde(default)]
    pub auto_start: Option<bool>,
    #[serde(default)]
    pub tasks: Option<Vec<NewTaskInput>>,
}

pub async fn handle_collab_create_run(
    State(state): State<AppState>,
    Json(body): Json<CreateRunBody>,
) -> Response {
    let mode = match CollabMode::from_str(body.mode.trim()) {
        Ok(m) => m,
        Err(err) => return orch_err_response(err),
    };
    let objective = body.objective.trim();
    if objective.is_empty() {
        return orch_err_response("objective must not be empty".to_string());
    }
    let project_id = if body.project_id.trim().is_empty() {
        "default"
    } else {
        body.project_id.trim()
    };
    let max_concurrency = body.max_concurrency.unwrap_or(3).max(1);
    let max_depth = body.max_depth.unwrap_or(MAX_ALLOWED_DEPTH);
    let use_worktree = body.use_worktree.unwrap_or(true);
    let default_runtime = body
        .default_runtime
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("llm");
    let default_provider_id = body
        .default_provider_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let default_model = body
        .default_model
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let max_rounds = body.max_rounds.unwrap_or(12).max(1);
    let tasks = match body.tasks {
        Some(t) => t,
        None => OrchestratorStore::list_mode_templates()
            .into_iter()
            .find(|tpl| tpl.mode == mode)
            .map(|tpl| tpl.starter_tasks.into_iter().map(NewTaskInput::from).collect())
            .unwrap_or_default(),
    };

    match state.orchestrator.create_run_with_options(
        project_id,
        objective,
        mode,
        max_concurrency,
        max_depth,
        use_worktree,
        default_runtime,
        default_provider_id,
        default_model,
        max_rounds,
        tasks,
    ) {
        Ok(snapshot) => {
            state.event_bus.publish_with_meta(
                "collab",
                Some(&snapshot.run.id),
                json!({ "action": "run-created", "runId": snapshot.run.id, "snapshot": snapshot }),
                None,
            );
            if body.auto_start.unwrap_or(false) {
                trigger_run_execution(state.clone(), snapshot.run.id.clone());
            }
            Json(json!({ "ok": true, "snapshot": snapshot })).into_response()
        }
        Err(err) => orch_err_response(err),
    }
}

pub async fn handle_collab_get_run(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    match state.orchestrator.get_snapshot(&id) {
        Ok(snapshot) => Json(json!({ "ok": true, "snapshot": snapshot })).into_response(),
        Err(err) => orch_err_response(err),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddCollabTaskBody {
    pub title: String,
    #[serde(default)]
    pub spec_md: String,
    #[serde(default = "default_worker_role")]
    pub role: String,
    #[serde(default)]
    pub deps: Vec<String>,
    #[serde(default)]
    pub parent_task_id: Option<String>,
    #[serde(default)]
    pub runtime_id: Option<String>,
    #[serde(default)]
    pub provider_id: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub requires_gate: Option<bool>,
}

fn default_worker_role() -> String {
    "worker".to_string()
}

pub async fn handle_collab_add_task(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<AddCollabTaskBody>,
) -> Response {
    match state.orchestrator.add_task_with_options(
        &id,
        body.parent_task_id.as_deref(),
        body.title.trim(),
        &body.spec_md,
        body.role.trim(),
        body.deps,
        body.runtime_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty()),
        body.provider_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty()),
        body.model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty()),
        body.requires_gate.unwrap_or(false),
    ) {
        Ok((task, snapshot)) => {
            state.event_bus.publish_with_meta(
                "collab",
                Some(&id),
                json!({ "action": "task-added", "runId": id, "task": task }),
                None,
            );
            Json(json!({ "ok": true, "task": task, "snapshot": snapshot })).into_response()
        }
        Err(err) => orch_err_response(err),
    }
}

pub async fn handle_collab_start_run(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    match state.orchestrator.set_run_status(&id, "active") {
        Ok(_) => {
            trigger_run_execution(state.clone(), id.clone());
            match state.orchestrator.get_snapshot(&id) {
                Ok(snapshot) => {
                    state.event_bus.publish_with_meta(
                        "collab",
                        Some(&id),
                        json!({ "action": "run-started", "runId": id, "snapshot": snapshot }),
                        None,
                    );
                    Json(json!({ "ok": true, "snapshot": snapshot })).into_response()
                }
                Err(err) => orch_err_response(err),
            }
        }
        Err(err) => orch_err_response(err),
    }
}

pub async fn handle_collab_pause_run(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    match state.orchestrator.set_run_status(&id, "paused") {
        Ok(_) => match state.orchestrator.get_snapshot(&id) {
            Ok(snapshot) => {
                state.event_bus.publish_with_meta(
                    "collab",
                    Some(&id),
                    json!({ "action": "run-paused", "runId": id, "snapshot": snapshot }),
                    None,
                );
                Json(json!({ "ok": true, "snapshot": snapshot })).into_response()
            }
            Err(err) => orch_err_response(err),
        },
        Err(err) => orch_err_response(err),
    }
}

pub async fn handle_collab_cancel_run(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if let Ok(snap) = state.orchestrator.get_snapshot(&id) {
        if let Ok(mut sup) = state.supervisor.lock() {
            for t in &snap.tasks {
                if t.status == "dispatched" {
                    if let Some(ref inst_id) = t.assigned_instance_id {
                        let _ = sup.stop(inst_id);
                    }
                }
            }
        }
    }
    match state.orchestrator.set_run_status(&id, "failed") {
        Ok(_) => match state.orchestrator.get_snapshot(&id) {
            Ok(snapshot) => {
                state.event_bus.publish_with_meta(
                    "collab",
                    Some(&id),
                    json!({ "action": "run-cancelled", "runId": id, "snapshot": snapshot }),
                    None,
                );
                Json(json!({ "ok": true, "snapshot": snapshot })).into_response()
            }
            Err(err) => orch_err_response(err),
        },
        Err(err) => orch_err_response(err),
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DispatchRunBody {
    #[serde(default)]
    pub instance_id: Option<String>,
    #[serde(default)]
    pub worktree_path: Option<String>,
}

pub async fn handle_collab_dispatch_run(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    body: Option<Json<DispatchRunBody>>,
) -> Response {
    let opts = body.map(|b| b.0).unwrap_or_default();
    let explicit_instance = opts
        .instance_id
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    if let Some(instance_id) = explicit_instance {
        let worktree = opts
            .worktree_path
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        return match state
            .orchestrator
            .dispatch_ready_tasks(&id, &instance_id, worktree.as_deref())
        {
            Ok((dispatched, planes, snapshot)) => {
                for plane in &planes {
                    emit_paper_plane(&state, &plane.from_actor, &plane.to_role, &plane.summary);
                }
                state.event_bus.publish_with_meta(
                    "collab",
                    Some(&id),
                    json!({
                        "action": "dispatched",
                        "runId": id,
                        "dispatchedCount": dispatched.len(),
                        "snapshot": snapshot,
                    }),
                    None,
                );
                Json(json!({
                    "ok": true,
                    "dispatched": dispatched,
                    "snapshot": snapshot,
                }))
                .into_response()
            }
            Err(err) => orch_err_response(err),
        };
    }

    // Automated execution path: never invent fake instance IDs
    let _ = state.orchestrator.set_run_status(&id, "active");
    trigger_run_execution(state.clone(), id.clone());
    match state.orchestrator.get_snapshot(&id) {
        Ok(snapshot) => Json(json!({
            "ok": true,
            "dispatched": [],
            "started": true,
            "snapshot": snapshot,
        }))
        .into_response(),
        Err(err) => orch_err_response(err),
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CompleteTaskBody {
    #[serde(default)]
    pub artifact_summary: Option<String>,
}

pub async fn handle_collab_complete_task(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    body: Option<Json<CompleteTaskBody>>,
) -> Response {
    let summary = body.and_then(|b| b.0.artifact_summary);
    match state.orchestrator.complete_task(&id, summary.as_deref()) {
        Ok(snapshot) => {
            state.event_bus.publish_with_meta(
                "collab",
                Some(&snapshot.run.id),
                json!({ "action": "task-completed", "runId": snapshot.run.id, "taskId": id, "snapshot": snapshot }),
                None,
            );
            Json(json!({ "ok": true, "snapshot": snapshot })).into_response()
        }
        Err(err) => orch_err_response(err),
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FailTaskBody {
    #[serde(default)]
    pub reason: Option<String>,
}

pub async fn handle_collab_fail_task(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    body: Option<Json<FailTaskBody>>,
) -> Response {
    let reason = body
        .and_then(|b| b.0.reason)
        .unwrap_or_else(|| "task failed".to_string());
    match state.orchestrator.fail_task(&id, &reason) {
        Ok(snapshot) => {
            state.event_bus.publish_with_meta(
                "collab",
                Some(&snapshot.run.id),
                json!({ "action": "task-failed", "runId": snapshot.run.id, "taskId": id, "snapshot": snapshot }),
                None,
            );
            Json(json!({ "ok": true, "snapshot": snapshot })).into_response()
        }
        Err(err) => orch_err_response(err),
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RetryTaskBody {
    #[serde(default)]
    pub runtime_id: Option<String>,
    #[serde(default)]
    pub provider_id: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub auto_run: Option<bool>,
}

pub async fn handle_collab_retry_task(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    body: Option<Json<RetryTaskBody>>,
) -> Response {
    let opts = body.map(|b| b.0).unwrap_or_default();
    if opts.runtime_id.is_some() || opts.provider_id.is_some() || opts.model.is_some() {
        let _ = state.orchestrator.update_task_runtime(
            &id,
            opts.runtime_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty()),
            opts.provider_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty()),
            opts.model
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty()),
        );
    }
    match state.orchestrator.retry_task(&id) {
        Ok(snapshot) => {
            state.event_bus.publish_with_meta(
                "collab",
                Some(&snapshot.run.id),
                json!({ "action": "task-retried", "runId": snapshot.run.id, "taskId": id, "snapshot": snapshot }),
                None,
            );
            if opts.auto_run.unwrap_or(false) && snapshot.run.status == "active" {
                trigger_run_execution(state.clone(), snapshot.run.id.clone());
            }
            Json(json!({ "ok": true, "snapshot": snapshot })).into_response()
        }
        Err(err) => orch_err_response(err),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollabMessageBody {
    pub from_actor: String,
    pub to_target: String,
    #[serde(default)]
    pub kind: Option<String>,
    pub body: String,
}

pub async fn handle_collab_post_message(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<CollabMessageBody>,
) -> Response {
    let kind = body
        .kind
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("handoff");
    match state.orchestrator.post_message(
        &id,
        body.from_actor.trim(),
        body.to_target.trim(),
        kind,
        &body.body,
    ) {
        Ok((message, snapshot)) => {
            emit_paper_plane(&state, &message.from_actor, &message.to_target, &message.body);
            state.event_bus.publish_with_meta(
                "collab",
                Some(&id),
                json!({ "action": "message", "runId": id, "message": message }),
                None,
            );
            Json(json!({
                "ok": true,
                "message": message,
                "snapshot": snapshot,
            }))
            .into_response()
        }
        Err(err) => orch_err_response(err),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenGateBody {
    pub task_id: String,
    pub title: String,
    pub summary: String,
    #[serde(default)]
    pub risk_level: Option<String>,
}

pub async fn handle_collab_open_gate(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<OpenGateBody>,
) -> Response {
    let risk_level = body
        .risk_level
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("medium");
    let fence_token = match state.storage.next_fence_token() {
        Ok(ft) => ft,
        Err(err) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "ok": false, "error": err })),
            )
                .into_response()
        }
    };

    match state.orchestrator.open_decision_gate(
        &id,
        body.task_id.trim(),
        body.title.trim(),
        &body.summary,
        risk_level,
        fence_token,
    ) {
        Ok((gate, snapshot)) => {
            let parsed_risk = match risk_level {
                "low" => RiskLevel::Low,
                "high" => RiskLevel::High,
                "critical" => RiskLevel::Critical,
                _ => RiskLevel::Medium,
            };
            let now = now_ms();
            let ask = ApprovalAsk {
                ask_id: format!("gate_{}", gate.id),
                session_id: format!("collab:{id}"),
                environment_id: state.config.environment_id.clone(),
                kind: AskKind::PlanReview,
                fence_token: gate.fence_token,
                tool_name: format!("CollabGate:{}", gate.title),
                summary: gate.summary.clone(),
                raw_args: format!("Run `{id}` · Task `{}`", gate.task_id),
                risk_level: parsed_risk,
                status: AskStatus::Pending,
                created_at: now,
                expires_at: now + 3_600_000,
                resolved_at: None,
            };
            let _ = state.storage.create_ask(&ask);
            state.event_bus.publish_with_meta(
                "asks",
                Some(&ask.ask_id),
                json!({ "action": "created", "ask": ask }),
                None,
            );
            state.event_bus.publish_with_meta(
                "collab",
                Some(&id),
                json!({ "action": "gate-opened", "runId": id, "gate": gate }),
                None,
            );
            Json(json!({
                "ok": true,
                "gate": gate,
                "snapshot": snapshot,
            }))
            .into_response()
        }
        Err(err) => orch_err_response(err),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DecideGateBody {
    pub fence_token: u64,
    pub approved: bool,
    #[serde(default)]
    pub note: Option<String>,
}

pub async fn handle_collab_decide_gate(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<DecideGateBody>,
) -> Response {
    match state.orchestrator.resolve_decision_gate(
        &id,
        body.fence_token,
        body.approved,
        body.note.as_deref(),
    ) {
        Ok((gate, snapshot)) => {
            let ask_id = format!("gate_{}", gate.id);
            if state.storage.get_ask(&ask_id).ok().flatten().is_some() {
                let req = DecisionRequest {
                    ask_id: ask_id.clone(),
                    fence_token: gate.fence_token,
                    action: if body.approved {
                        DecisionAction::AllowOnce
                    } else {
                        DecisionAction::Deny
                    },
                    channel: DecisionChannel::Desktop,
                    answer_text: body.note.clone(),
                    biometric_verified: false,
                };
                if state.storage.resolve_ask_atomic(&req, now_ms()).is_ok() {
                    state.event_bus.publish(
                        "asks",
                        json!({ "action": "resolved", "askId": ask_id, "fenceToken": gate.fence_token }),
                    );
                }
            }
            state.event_bus.publish_with_meta(
                "collab",
                Some(&snapshot.run.id),
                json!({ "action": "gate-resolved", "runId": snapshot.run.id, "gate": gate }),
                None,
            );
            let has_executor = snapshot.run.default_provider_id.is_some()
                || snapshot.run.default_runtime != "llm"
                || snapshot
                    .tasks
                    .iter()
                    .any(|t| t.provider_id.is_some() || t.runtime_id.is_some());
            if body.approved && snapshot.run.status == "active" && has_executor {
                trigger_run_execution(state.clone(), snapshot.run.id.clone());
            }
            Json(json!({
                "ok": true,
                "gate": gate,
                "snapshot": snapshot,
            }))
            .into_response()
        }
        Err(err) => orch_err_response(err),
    }
}
