use std::path::PathBuf;

use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use magpie_plugin_host::{McpScope, McpTransport, SkillsManager};
use serde::Deserialize;
use serde_json::json;

use crate::server::{now_ms, AppState};

pub async fn handle_list_skills(State(state): State<AppState>) -> impl IntoResponse {
    let mgr = SkillsManager::default();
    let skills = mgr.scan(&state.config.agents_home);
    let target_dirs: Vec<String> = SkillsManager::default_roots(&state.config.agents_home)
        .into_iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect();
    Json(json!({
        "at": now_ms(),
        "skills": skills,
        "targetDirs": target_dirs,
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncSkillBody {
    pub skill_id: String,
    #[serde(default)]
    pub target_dirs: Vec<String>,
}

pub async fn handle_sync_skill(
    State(state): State<AppState>,
    Json(body): Json<SyncSkillBody>,
) -> Response {
    let mgr = SkillsManager::default();
    let targets: Vec<PathBuf> = if body.target_dirs.is_empty() {
        SkillsManager::default_roots(&state.config.agents_home)
    } else {
        body.target_dirs
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .collect()
    };

    match mgr.sync_discovery_stub(&state.config.agents_home, body.skill_id.trim(), &targets) {
        Ok(written) => {
            let synced: Vec<String> = written
                .into_iter()
                .map(|p| p.to_string_lossy().to_string())
                .collect();
            state.event_bus.publish_with_meta(
                "capabilities",
                Some(body.skill_id.trim()),
                json!({ "action": "skill-synced", "skillId": body.skill_id, "synced": synced }),
                None,
            );
            Json(json!({
                "ok": true,
                "synced": synced,
            }))
            .into_response()
        }
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_list_mcp_servers(State(state): State<AppState>) -> impl IntoResponse {
    let servers = state
        .mcp_registry
        .lock()
        .map(|r| r.list())
        .unwrap_or_default();
    Json(json!({
        "at": now_ms(),
        "servers": servers,
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddMcpServerBody {
    pub name: String,
    pub transport: McpTransport,
    pub command_or_url: String,
    #[serde(default)]
    pub secret: Option<String>,
    #[serde(default)]
    pub scope: Option<McpScope>,
    #[serde(default)]
    pub synced_clients: Option<Vec<String>>,
}

pub async fn handle_add_mcp_server(
    State(state): State<AppState>,
    Json(body): Json<AddMcpServerBody>,
) -> Response {
    let res = state
        .mcp_registry
        .lock()
        .map_err(|_| "mcp registry lock poisoned".to_string())
        .and_then(|reg| {
            let entry = reg.add_server(
                body.name,
                body.transport,
                body.command_or_url,
                body.scope.unwrap_or(McpScope::Global),
                body.synced_clients.unwrap_or_default(),
                body.secret,
            )?;
            let bridge_cmd = reg
                .zero_secret_bridge_snippet(&entry.id)
                .ok()
                .map(|args| args.join(" "));
            Ok((entry, bridge_cmd))
        });

    match res {
        Ok((server, zero_secret_bridge_cmd)) => {
            state.event_bus.publish_with_meta(
                "capabilities",
                Some(&server.id),
                json!({ "action": "mcp-added", "server": server }),
                None,
            );
            Json(json!({
                "ok": true,
                "server": server,
                "zeroSecretBridgeCmd": zero_secret_bridge_cmd,
            }))
            .into_response()
        }
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_delete_mcp_server(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let res = state
        .mcp_registry
        .lock()
        .map_err(|_| "mcp registry lock poisoned".to_string())
        .and_then(|reg| reg.delete_server(&id));
    match res {
        Ok(deleted) => {
            state.event_bus.publish_with_meta(
                "capabilities",
                Some(&id),
                json!({ "action": "mcp-deleted", "id": id, "deleted": deleted }),
                None,
            );
            Json(json!({ "ok": true, "deleted": deleted })).into_response()
        }
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_plugin_audit_log(State(state): State<AppState>) -> impl IntoResponse {
    let entries = state
        .registry
        .lock()
        .map(|r| r.audit_log())
        .unwrap_or_default();
    Json(json!({
        "at": now_ms(),
        "entries": entries,
    }))
}
