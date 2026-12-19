//! HTTP endpoints for the Native MapleOS Agent Kernel (`maple-agent-kernel`):
//! - `POST /api/kernel/sessions/{id}/turn`
//! - `POST /api/kernel/sessions/{id}/steer`
//! - `POST /api/kernel/sessions/{id}/cancel`
//! - `GET  /api/kernel/sessions/{id}/events`
//! - `GET  /api/kernel/leases`

use std::path::PathBuf;

use axum::extract::{Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use magpie_contracts::domain::AgentPlatformKind;
use maple_agent_kernel::{derive_model_messages, InboxQueue};
use serde::Deserialize;
use serde_json::json;

use crate::agent_runtime::{dispatch_agent_turn, AgentDriverRequest};
use crate::llm::ResolvedLlmProvider;
use crate::server::{now_ms, AppState};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KernelTurnBody {
    pub prompt: String,
    #[serde(default)]
    pub system_prompt: Option<String>,
    #[serde(default)]
    pub workspace_dir: Option<String>,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub provider_id: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub platform: Option<AgentPlatformKind>,
    #[serde(default)]
    pub max_steps: Option<u32>,
    #[serde(default)]
    pub require_read_before_edit: Option<bool>,
    #[serde(default)]
    pub auto_approve_tools: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KernelSteerBody {
    pub text: String,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct KernelEventsQuery {
    #[serde(default)]
    pub after_seq: u64,
}

fn resolve_provider_for_kernel(
    state: &AppState,
    provider_id: Option<&str>,
) -> Option<ResolvedLlmProvider> {
    let providers = state.storage.list_llm_providers().ok()?;
    let chosen = provider_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|pid| providers.iter().find(|p| p.id == pid))
        .or_else(|| providers.iter().find(|p| p.enabled))?;
    let (record, api_key) = state
        .storage
        .get_llm_provider_with_secret(&chosen.id)
        .ok()
        .flatten()?;
    Some(ResolvedLlmProvider { record, api_key })
}

pub async fn handle_kernel_turn(
    State(state): State<AppState>,
    AxumPath(session_id): AxumPath<String>,
    Json(body): Json<KernelTurnBody>,
) -> Response {
    let prompt = body.prompt.trim().to_string();
    if prompt.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "prompt must not be empty" })),
        )
            .into_response();
    }

    let workspace_dir = body
        .workspace_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            body.project_id
                .as_deref()
                .and_then(|pid| state.storage.get_project(pid).ok().flatten())
                .map(|p| PathBuf::from(p.root_path))
        })
        .unwrap_or_else(|| state.config.deck_home.clone());

    let platform = body.platform.unwrap_or(AgentPlatformKind::OpenAiCompat);
    let provider = resolve_provider_for_kernel(&state, body.provider_id.as_deref());
    let inbox = InboxQueue::new();
    state
        .agent_runtime
        .register_inbox(&session_id, inbox.clone());

    let bus = state.event_bus.clone();
    let sid_ev = session_id.clone();
    let req = AgentDriverRequest {
        session_id: session_id.clone(),
        actor_id: format!("kernel:{session_id}"),
        platform,
        workspace_dir,
        system_prompt: body
            .system_prompt
            .unwrap_or_else(|| "You are MapleOS Native Agent Kernel.".to_string()),
        user_prompt: prompt,
        model_override: body.model,
        resume_session_id: None,
        provider,
        max_steps: body.max_steps.unwrap_or(10),
        require_read_before_edit: body.require_read_before_edit.unwrap_or(true),
        auto_approve_tools: body.auto_approve_tools.unwrap_or(false),
    };

    let result = dispatch_agent_turn(&state, req, &inbox, move |delta| {
        bus.publish_with_meta(
            "kernel-stream",
            Some(&sid_ev),
            json!({
                "sessionId": sid_ev,
                "event": "delta",
                "delta": delta.content,
                "reasoningDelta": delta.reasoning,
            }),
            None,
        );
    })
    .await;

    state.agent_runtime.unregister_inbox(&session_id);

    match result {
        Ok(outcome) => {
            state.event_bus.publish_with_meta(
                "kernel-stream",
                Some(&session_id),
                json!({
                    "sessionId": session_id,
                    "event": "done",
                    "outcome": outcome,
                }),
                None,
            );
            Json(json!({ "ok": true, "outcome": outcome })).into_response()
        }
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_kernel_steer(
    State(state): State<AppState>,
    AxumPath(session_id): AxumPath<String>,
    Json(body): Json<KernelSteerBody>,
) -> Response {
    let text = body.text.trim();
    if text.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "steer text must not be empty" })),
        )
            .into_response();
    }
    let delivered = state.agent_runtime.steer_active(&session_id, text);
    Json(json!({
        "ok": true,
        "sessionId": session_id,
        "delivered": delivered,
    }))
    .into_response()
}

pub async fn handle_kernel_cancel(
    State(state): State<AppState>,
    AxumPath(session_id): AxumPath<String>,
) -> impl IntoResponse {
    let cancelled = state.agent_runtime.cancel_active(&session_id);
    Json(json!({
        "ok": true,
        "sessionId": session_id,
        "cancelled": cancelled,
    }))
}

pub async fn handle_kernel_events(
    State(state): State<AppState>,
    AxumPath(session_id): AxumPath<String>,
    Query(q): Query<KernelEventsQuery>,
) -> Response {
    match state.agent_runtime.list_events(&session_id, q.after_seq) {
        Ok(events) => {
            let derived_count = derive_model_messages(&events).len();
            Json(json!({
                "ok": true,
                "at": now_ms(),
                "sessionId": session_id,
                "count": events.len(),
                "derivedMessagesCount": derived_count,
                "events": events,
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

pub async fn handle_list_kernel_leases(State(state): State<AppState>) -> impl IntoResponse {
    let leases = state.agent_runtime.leases.list_active();
    Json(json!({
        "at": now_ms(),
        "count": leases.len(),
        "leases": leases,
    }))
}
