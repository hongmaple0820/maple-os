use std::collections::HashSet;
use std::path::Path;

use axum::extract::{Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde::Deserialize;
use serde_json::json;

use crate::server::{get_cached_or_fresh_agents, now_ms, AppState};

pub async fn handle_agents(State(state): State<AppState>) -> impl IntoResponse {
    let agents = get_cached_or_fresh_agents(&state, false).await;
    Json(json!({
        "at": now_ms(),
        "agents": agents,
    }))
}

pub async fn handle_list_definitions(State(state): State<AppState>) -> impl IntoResponse {
    match state.storage.list_agent_definitions() {
        Ok(definitions) => {
            Json(json!({ "at": now_ms(), "definitions": definitions })).into_response()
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
pub struct UpsertDefinitionBody {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub project_id: Option<String>,
    pub name: String,
    pub role: String,
    pub runtime_id: String,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    #[serde(default)]
    pub system_notes: Option<String>,
    #[serde(default)]
    pub pet_skin: Option<String>,
    #[serde(default)]
    pub tool_policy_json: Option<String>,
    #[serde(default)]
    pub is_template: Option<bool>,
}

pub async fn handle_upsert_definition(
    State(state): State<AppState>,
    Json(body): Json<UpsertDefinitionBody>,
) -> impl IntoResponse {
    let name = body.name.trim().to_string();
    let role = body.role.trim().to_string();
    let runtime_id = body.runtime_id.trim().to_string();
    if name.is_empty() || role.is_empty() || runtime_id.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "name, role, and runtimeId are required" })),
        )
            .into_response();
    }
    match state.storage.upsert_agent_definition(
        body.id,
        body.project_id.filter(|s| !s.trim().is_empty()),
        name,
        role,
        runtime_id,
        body.model.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        body.reasoning_effort
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        body.system_notes.unwrap_or_default(),
        body.pet_skin
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "pip".to_string()),
        body.tool_policy_json
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "{}".to_string()),
        body.is_template.unwrap_or(false),
    ) {
        Ok(definition) => {
            state.event_bus.publish(
                "agents",
                json!({ "action": "definition-upserted", "definition": definition }),
            );
            Json(json!({ "ok": true, "definition": definition })).into_response()
        }
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_delete_definition(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> impl IntoResponse {
    match state.storage.delete_agent_definition(&id) {
        Ok(deleted) => {
            if deleted {
                state
                    .event_bus
                    .publish("agents", json!({ "action": "definition-deleted", "id": id }));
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

pub async fn handle_list_instances(State(state): State<AppState>) -> impl IntoResponse {
    let live = state
        .supervisor
        .lock()
        .map(|s| s.list())
        .unwrap_or_default();
    let mut seen: HashSet<String> = live.iter().map(|i| i.id.clone()).collect();
    let mut merged = live;
    for persisted in state.storage.list_agent_instances().unwrap_or_default() {
        if seen.insert(persisted.id.clone()) {
            merged.push(persisted);
        }
    }
    merged.sort_by(|a, b| b.started_at.cmp(&a.started_at));
    Json(json!({ "at": now_ms(), "instances": merged }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpawnInstanceBody {
    #[serde(default)]
    pub definition_id: Option<String>,
    #[serde(default)]
    pub project_id: Option<String>,
    pub client: String,
    pub cwd: String,
    pub prompt: String,
    #[serde(default)]
    pub resume_session_id: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
}

pub async fn handle_spawn_instance(
    State(state): State<AppState>,
    Json(body): Json<SpawnInstanceBody>,
) -> impl IntoResponse {
    let def_id = body.definition_id.filter(|s| !s.trim().is_empty());
    let def_rec = def_id
        .as_deref()
        .and_then(|id| state.storage.get_agent_definition(id).ok().flatten());

    let proj_id = body
        .project_id
        .filter(|s| !s.trim().is_empty())
        .or_else(|| def_rec.as_ref().and_then(|d| d.project_id.clone()));
    let client = if body.client.trim().is_empty() {
        def_rec
            .as_ref()
            .map(|d| d.runtime_id.clone())
            .unwrap_or_else(|| "claude".to_string())
    } else {
        body.client.clone()
    };
    let model = body
        .model
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| def_rec.as_ref().and_then(|d| d.model.clone()));
    let reasoning_effort = body
        .reasoning_effort
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| def_rec.as_ref().and_then(|d| d.reasoning_effort.clone()));
    let system_notes = def_rec
        .as_ref()
        .map(|d| d.system_notes.clone())
        .filter(|s| !s.trim().is_empty());

    let cwd = body.cwd.clone();
    let prompt = body.prompt.clone();
    let resume = body.resume_session_id.clone();

    let res = state
        .supervisor
        .lock()
        .map_err(|_| "supervisor lock poisoned".to_string())
        .and_then(|mut sup| {
            sup.spawn_cli_with_options(
                &state.config.environment_id,
                def_id,
                proj_id,
                &client,
                Path::new(&cwd),
                &prompt,
                resume.as_deref(),
                model,
                reasoning_effort,
                system_notes,
            )
        });

    match res {
        Ok(instance) => {
            let _ = state.storage.upsert_agent_instance(&instance);
            state.event_bus.publish(
                "agents",
                json!({ "action": "instance-spawned", "instance": instance }),
            );
            Json(json!({ "ok": true, "instance": instance })).into_response()
        }
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_list_runtimes(State(state): State<AppState>) -> impl IntoResponse {
    let clis = tokio::task::spawn_blocking(magpie_workbench::launcher::detect_installed_clis)
        .await
        .unwrap_or_default();
    let providers = state.storage.list_llm_providers().unwrap_or_default();
    let gw_policy = crate::mcp_gateway::load_gateway_policy(&state.storage);
    let mut runtimes = Vec::new();
    for c in clis {
        let installed = if c.adapter_kind == "mcp" {
            gw_policy.enabled
        } else {
            c.installed
        };
        runtimes.push(json!({
            "id": c.id,
            "label": c.label,
            "kind": c.adapter_kind,
            "installed": installed,
            "binaryPath": c.binary_path,
            "defaultModel": c.default_model,
            "models": c.models,
            "capabilities": c.capabilities,
        }));
    }
    for p in providers {
        if !p.enabled {
            continue;
        }
        runtimes.push(json!({
            "id": format!("llm:{}", p.id),
            "label": format!("{} ({})", p.name, p.kind),
            "kind": "llm",
            "installed": true,
            "binaryPath": serde_json::Value::Null,
            "defaultModel": p.default_model,
            "models": p.models,
            "capabilities": {
                "canSpawnManaged": false,
                "canResumeSession": true,
                "supportsStructuredChat": true,
                "supportsBidirectionalAsk": true,
                "supportsModelPassthrough": true,
                "supportsReasoningEffort": true,
                "truthSource": "events",
                "limitations": [
                    "Direct API chat track; local tool execution runs through MapleOS Gateway approval fence"
                ]
            },
        }));
    }
    Json(json!({ "at": now_ms(), "runtimes": runtimes }))
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RestartInstanceBody {
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub prompt: Option<String>,
}

pub async fn handle_restart_instance(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    body: Option<Json<RestartInstanceBody>>,
) -> impl IntoResponse {
    let opts = body.map(|b| b.0).unwrap_or_default();
    let res = state
        .supervisor
        .lock()
        .map_err(|_| "supervisor lock poisoned".to_string())
        .and_then(|mut sup| sup.restart(&id, opts.model, opts.prompt));
    match res {
        Ok(instance) => {
            let _ = state.storage.upsert_agent_instance(&instance);
            state.event_bus.publish(
                "agents",
                json!({ "action": "instance-restarted", "previousId": id, "instance": instance }),
            );
            Json(json!({ "ok": true, "instance": instance })).into_response()
        }
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendInstanceFollowupBody {
    pub prompt: String,
    #[serde(default)]
    pub model: Option<String>,
}

pub async fn handle_send_instance_followup(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<SendInstanceFollowupBody>,
) -> impl IntoResponse {
    let res = state
        .supervisor
        .lock()
        .map_err(|_| "supervisor lock poisoned".to_string())
        .and_then(|mut sup| sup.send_followup(&id, &body.prompt, body.model));
    match res {
        Ok(instance) => {
            let _ = state.storage.upsert_agent_instance(&instance);
            state.event_bus.publish(
                "agents",
                json!({ "action": "instance-followup", "parentId": id, "instance": instance }),
            );
            Json(json!({ "ok": true, "instance": instance })).into_response()
        }
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_stop_instance(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> impl IntoResponse {
    let res = state
        .supervisor
        .lock()
        .map_err(|_| "supervisor lock poisoned".to_string())
        .and_then(|mut sup| sup.stop(&id));

    match res {
        Ok(instance) => {
            let _ = state.storage.upsert_agent_instance(&instance);
            state.event_bus.publish(
                "agents",
                json!({ "action": "instance-stopped", "instance": instance }),
            );
            Json(json!({ "ok": true, "instance": instance })).into_response()
        }
        Err(err) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
pub struct LogsQuery {
    #[serde(default)]
    pub offset: Option<u64>,
}

pub async fn handle_instance_logs(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Query(q): Query<LogsQuery>,
) -> impl IntoResponse {
    let offset = q.offset.unwrap_or(0);
    let live_res = state
        .supervisor
        .lock()
        .map_err(|_| "supervisor lock poisoned".to_string())
        .and_then(|sup| sup.read_logs(&id, offset));

    match live_res {
        Ok(chunk) => {
            if let Some(inst) = state.supervisor.lock().ok().and_then(|s| s.get(&id)) {
                let _ = state.storage.upsert_agent_instance(&inst);
            }
            Json(json!({
                "ok": true,
                "instanceId": chunk.instance_id,
                "status": chunk.status,
                "exitCode": chunk.exit_code,
                "offset": chunk.offset,
                "nextOffset": chunk.next_offset,
                "truncated": chunk.truncated,
                "chunk": chunk.chunk,
            }))
            .into_response()
        }
        Err(_) => {
            if let Ok(Some(persisted)) = state.storage.get_agent_instance(&id) {
                let disk_chunk = state
                    .supervisor
                    .lock()
                    .ok()
                    .and_then(|sup| {
                        sup.read_persisted_logs(
                            &persisted.id,
                            &persisted.status,
                            persisted.exit_code,
                            offset,
                        )
                    });
                if let Some(chunk) = disk_chunk {
                    Json(json!({
                        "ok": true,
                        "instanceId": chunk.instance_id,
                        "status": chunk.status,
                        "exitCode": chunk.exit_code,
                        "offset": chunk.offset,
                        "nextOffset": chunk.next_offset,
                        "truncated": chunk.truncated,
                        "chunk": chunk.chunk,
                    }))
                    .into_response()
                } else {
                    Json(json!({
                        "ok": true,
                        "instanceId": persisted.id,
                        "status": persisted.status,
                        "exitCode": persisted.exit_code,
                        "offset": offset,
                        "nextOffset": offset,
                        "truncated": false,
                        "chunk": "",
                    }))
                    .into_response()
                }
            } else {
                (
                    StatusCode::NOT_FOUND,
                    Json(json!({ "ok": false, "error": format!("agent instance `{id}` not found") })),
                )
                    .into_response()
            }
        }
    }
}
