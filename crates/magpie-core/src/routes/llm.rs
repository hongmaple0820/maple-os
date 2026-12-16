use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;

use crate::llm::{test_provider_connection, ResolvedLlmProvider};
use crate::server::{now_ms, AppState};

pub async fn handle_list_llm_providers(State(state): State<AppState>) -> impl IntoResponse {
    match state.storage.list_llm_providers() {
        Ok(providers) => Json(json!({
            "at": now_ms(),
            "providers": providers,
        }))
        .into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpsertLlmProviderBody {
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    #[serde(default = "default_kind")]
    pub kind: String,
    pub base_url: String,
    #[serde(default)]
    pub api_key: Option<String>,
    pub default_model: String,
    #[serde(default)]
    pub models: Option<Vec<String>>,
    #[serde(default)]
    pub enabled: Option<bool>,
}

fn default_kind() -> String {
    "openai".to_string()
}

pub async fn handle_upsert_llm_provider(
    State(state): State<AppState>,
    Json(body): Json<UpsertLlmProviderBody>,
) -> Response {
    if body.name.trim().is_empty()
        || body.base_url.trim().is_empty()
        || body.default_model.trim().is_empty()
    {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "name, baseUrl, and defaultModel are required" })),
        )
            .into_response();
    }

    let mut models: Vec<String> = body
        .models
        .unwrap_or_default()
        .into_iter()
        .map(|m| m.trim().to_string())
        .filter(|m| !m.is_empty())
        .collect();
    let def_m = body.default_model.trim().to_string();
    if !models.iter().any(|m| m == &def_m) {
        models.insert(0, def_m.clone());
    }

    match state.storage.upsert_llm_provider(
        body.id,
        body.name,
        body.kind,
        body.base_url,
        body.api_key,
        def_m,
        models,
        body.enabled.unwrap_or(true),
    ) {
        Ok(provider) => {
            state.event_bus.publish_with_meta(
                "llm",
                Some(&provider.id),
                json!({ "action": "provider-saved", "provider": provider }),
                None,
            );
            Json(json!({ "ok": true, "provider": provider })).into_response()
        }
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_delete_llm_provider(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    match state.storage.delete_llm_provider(&id) {
        Ok(deleted) => {
            if deleted {
                state.event_bus.publish_with_meta(
                    "llm",
                    Some(&id),
                    json!({ "action": "provider-deleted", "id": id }),
                    None,
                );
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

pub async fn handle_test_llm_provider(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let resolved = match state.storage.get_llm_provider_with_secret(&id) {
        Ok(Some((record, api_key))) => ResolvedLlmProvider { record, api_key },
        Ok(None) => {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "ok": false, "error": format!("provider `{id}` not found") })),
            )
                .into_response()
        }
        Err(err) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "ok": false, "error": err })),
            )
                .into_response()
        }
    };

    match test_provider_connection(&resolved).await {
        Ok(message) => Json(json!({ "ok": true, "message": message })).into_response(),
        Err(err) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_models_catalog(State(state): State<AppState>) -> impl IntoResponse {
    let providers = state.storage.list_llm_providers().unwrap_or_default();
    let cli_runtimes = magpie_workbench::launcher::detect_installed_clis();

    let mut groups = Vec::new();
    for p in providers {
        if !p.enabled {
            continue;
        }
        groups.push(json!({
            "runtime": "llm",
            "label": format!("{} ({})", p.name, p.kind),
            "kind": "llm",
            "providerId": p.id,
            "installed": true,
            "models": p.models,
            "defaultModel": p.default_model,
        }));
    }

    for rt in cli_runtimes {
        if rt.adapter_kind != "cli" || rt.models.is_empty() {
            continue;
        }
        groups.push(json!({
            "runtime": rt.id,
            "label": rt.label,
            "kind": "cli",
            "providerId": serde_json::Value::Null,
            "installed": rt.installed,
            "binaryPath": rt.binary_path,
            "models": rt.models,
            "defaultModel": rt.default_model,
        }));
    }

    Json(json!({
        "at": now_ms(),
        "groups": groups,
    }))
}
