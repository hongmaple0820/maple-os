use std::path::PathBuf;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::scale_workflow::{
    builtin_core_workflows, fetch_scale_presets, inspect_scale_gates, launch_builtin_workflow,
    probe_scale_status, read_project_scale_evidence, run_scale_preflight, LaunchWorkflowRequest,
    ScalePreflightRequest,
};
use crate::server::{now_ms, AppState};
use crate::storage::WorkflowEvidenceRecord;

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TemplatesQuery {
    #[serde(default)]
    pub include_scale_presets: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScaleGatesQuery {
    pub dir: String,
    #[serde(default)]
    pub profile: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct EvidenceListQuery {
    #[serde(default)]
    pub run_id: Option<String>,
    #[serde(default)]
    pub dir: Option<String>,
    #[serde(default)]
    pub limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordEvidenceBody {
    #[serde(default)]
    pub run_id: Option<String>,
    #[serde(default)]
    pub workflow_id: Option<String>,
    pub gate: String,
    pub status: String,
    pub passed: bool,
    pub summary: String,
    #[serde(default)]
    pub details: Option<serde_json::Value>,
}

pub async fn handle_list_workflow_templates(
    Query(q): Query<TemplatesQuery>,
) -> impl IntoResponse {
    let workflows = builtin_core_workflows();
    let scale_status = probe_scale_status().await;
    let scale_presets = if q.include_scale_presets && scale_status.available {
        fetch_scale_presets().await.ok()
    } else {
        None
    };
    Json(json!({
        "at": now_ms(),
        "count": workflows.len(),
        "workflows": workflows,
        "scaleAdapter": scale_status,
        "scalePresets": scale_presets,
    }))
}

pub async fn handle_launch_workflow(
    State(state): State<AppState>,
    Json(body): Json<LaunchWorkflowRequest>,
) -> Response {
    match launch_builtin_workflow(&state, body).await {
        Ok(outcome) => Json(outcome).into_response(),
        Err(err) => {
            let status = if err.starts_with("UNKNOWN_WORKFLOW") {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::BAD_REQUEST
            };
            (status, Json(json!({ "ok": false, "error": err }))).into_response()
        }
    }
}

pub async fn handle_scale_status() -> impl IntoResponse {
    Json(probe_scale_status().await)
}

pub async fn handle_scale_gates(Query(q): Query<ScaleGatesQuery>) -> Response {
    let dir = PathBuf::from(q.dir.trim());
    match inspect_scale_gates(&dir, q.profile.as_deref()).await {
        Ok(report) => Json(json!({
            "ok": true,
            "at": now_ms(),
            "report": report,
        }))
        .into_response(),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_scale_preflight(
    State(state): State<AppState>,
    Json(body): Json<ScalePreflightRequest>,
) -> Response {
    match run_scale_preflight(&state, body).await {
        Ok((passed, result, evidence)) => Json(json!({
            "ok": true,
            "passed": passed,
            "result": result,
            "evidence": evidence,
        }))
        .into_response(),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_list_workflow_evidence(
    State(state): State<AppState>,
    Query(q): Query<EvidenceListQuery>,
) -> Response {
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    let mut records = match state
        .storage
        .list_workflow_evidence(q.run_id.as_deref(), limit)
    {
        Ok(list) => list,
        Err(err) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "ok": false, "error": err })),
            )
                .into_response()
        }
    };

    if let Some(dir_str) = q.dir.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let dir = PathBuf::from(dir_str);
        if dir.is_dir() {
            let disk = read_project_scale_evidence(&dir, limit);
            for item in disk {
                if !records.iter().any(|existing| existing.id == item.id) {
                    records.push(item);
                }
            }
            records.sort_by(|a, b| b.created_at.cmp(&a.created_at));
            records.truncate(limit);
        }
    }

    Json(json!({
        "at": now_ms(),
        "count": records.len(),
        "evidence": records,
    }))
    .into_response()
}

pub async fn handle_record_workflow_evidence(
    State(state): State<AppState>,
    Json(body): Json<RecordEvidenceBody>,
) -> Response {
    let gate = body.gate.trim();
    let summary = body.summary.trim();
    if gate.is_empty() || summary.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "gate and summary are required" })),
        )
            .into_response();
    }
    let rec = WorkflowEvidenceRecord {
        id: format!("ev_manual_{}", Uuid::new_v4().simple()),
        run_id: body.run_id.filter(|s| !s.trim().is_empty()),
        workflow_id: body.workflow_id.filter(|s| !s.trim().is_empty()),
        source: "maple-runtime".to_string(),
        gate: gate.to_string(),
        status: body.status.trim().to_string(),
        passed: body.passed,
        summary: summary.to_string(),
        details_json: body.details.and_then(|v| serde_json::to_string(&v).ok()),
        created_at: now_ms(),
    };
    match state.storage.insert_workflow_evidence(&rec) {
        Ok(()) => {
            state.event_bus.publish_with_meta(
                "workflows",
                Some(&rec.id),
                json!({ "action": "evidence-recorded", "evidence": rec }),
                None,
            );
            Json(json!({ "ok": true, "evidence": rec })).into_response()
        }
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}
