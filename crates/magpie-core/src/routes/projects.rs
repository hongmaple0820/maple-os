use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde::Deserialize;
use serde_json::json;

use crate::server::{now_ms, AppState};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateProjectBody {
    pub name: String,
    pub root_path: String,
    #[serde(default)]
    pub repo_kind: Option<String>,
    #[serde(default)]
    pub default_branch: Option<String>,
    #[serde(default)]
    pub rules_path: Option<String>,
    #[serde(default)]
    pub budget_usd: Option<f64>,
}

pub async fn handle_list_projects(State(state): State<AppState>) -> impl IntoResponse {
    match state.storage.list_projects() {
        Ok(projects) => Json(json!({ "at": now_ms(), "projects": projects })).into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_create_project(
    State(state): State<AppState>,
    Json(body): Json<CreateProjectBody>,
) -> impl IntoResponse {
    let name = body.name.trim().to_string();
    let root_path = body.root_path.trim().to_string();
    if name.is_empty() || root_path.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "name and rootPath are required" })),
        )
            .into_response();
    }
    let repo_kind = body
        .repo_kind
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("folder")
        .to_string();
    if !matches!(repo_kind.as_str(), "git" | "folder" | "group") {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "repoKind must be git, folder, or group" })),
        )
            .into_response();
    }
    let default_branch = body
        .default_branch
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let rules_path = body
        .rules_path
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let budget_usd = body.budget_usd.filter(|b| b.is_finite() && *b >= 0.0);

    match state.storage.create_project(
        name,
        root_path,
        repo_kind,
        default_branch,
        rules_path,
        budget_usd,
    ) {
        Ok(project) => {
            state
                .event_bus
                .publish("projects", json!({ "action": "created", "project": project }));
            Json(json!({ "ok": true, "project": project })).into_response()
        }
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_get_project(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> impl IntoResponse {
    match state.storage.get_project(&id) {
        Ok(Some(project)) => Json(json!({ "ok": true, "project": project })).into_response(),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "ok": false, "error": format!("project `{id}` not found") })),
        )
            .into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_delete_project(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> impl IntoResponse {
    match state.storage.delete_project(&id) {
        Ok(deleted) => {
            if deleted {
                state
                    .event_bus
                    .publish("projects", json!({ "action": "deleted", "id": id }));
            }
            Json(json!({ "ok": true, "deleted": deleted })).into_response()
        }
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}
