//! HTTP endpoints for the Native MapleOS Agent Kernel (`maple-agent-kernel`):
//! - `POST /api/kernel/sessions/{id}/turn`
//! - `POST /api/kernel/sessions/{id}/steer`
//! - `POST /api/kernel/sessions/{id}/cancel`
//! - `GET  /api/kernel/sessions/{id}/events`
//! - `GET  /api/kernel/sessions/{id}/inbox`
//! - `POST /api/kernel/sessions/{id}/inbox`
//! - `GET  /api/kernel/leases`
//! - `GET  /api/kernel/attention`
//! - `POST /api/kernel/attention`
//! - `GET  /api/kernel/attention/{id}`
//! - `POST /api/kernel/attention/{id}/ack`
//! - `POST /api/kernel/attention/{id}/resolve`
//! - `POST /api/kernel/attention/{id}/dismiss`

use std::path::PathBuf;

use axum::extract::{Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use magpie_contracts::domain::AgentPlatformKind;
use maple_agent_kernel::{
    derive_model_messages, AttentionKind, AttentionRecordInput, InboxPriority, InboxQueue,
};
use serde::Deserialize;
use serde_json::{json, Value};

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
    #[serde(default)]
    pub source_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KernelSteerBody {
    pub text: String,
    #[serde(default)]
    pub source_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KernelInboxEnqueueBody {
    pub content: String,
    #[serde(default)]
    pub priority: Option<InboxPriority>,
    #[serde(default)]
    pub source_id: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct KernelAttentionQuery {
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub include_settled: bool,
    #[serde(default)]
    pub after_updated_at: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KernelAttentionCreateBody {
    pub session_id: String,
    pub source_id: String,
    pub kind: AttentionKind,
    pub title: String,
    pub summary: String,
    #[serde(default)]
    pub payload_json: Value,
    #[serde(default)]
    pub outbox_id: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct KernelAttentionRevisionBody {
    #[serde(default)]
    pub expected_revision: Option<u64>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct KernelAttentionResolveBody {
    #[serde(default)]
    pub resolution: Value,
    #[serde(default)]
    pub expected_revision: Option<u64>,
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

    if let Some(raw_source) = body.source_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        match state.agent_runtime.inbox_store.enqueue(
            &session_id,
            InboxPriority::Followup,
            &prompt,
            Some(raw_source),
        ) {
            Ok(res) if res.deduplicated => {
                return Json(json!({
                    "ok": true,
                    "sessionId": session_id,
                    "deduplicated": true,
                    "message": res.message,
                }))
                .into_response();
            }
            Ok(_) => {
                let _ = state.agent_runtime.inbox_store.claim_step_batch(&session_id);
            }
            Err(err) => {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "ok": false, "error": err })),
                )
                    .into_response();
            }
        }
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
    match state.agent_runtime.enqueue_inbox(
        &session_id,
        InboxPriority::Steer,
        text,
        body.source_id.as_deref(),
    ) {
        Ok((res, delivered)) => Json(json!({
            "ok": true,
            "sessionId": session_id,
            "delivered": delivered,
            "deduplicated": res.deduplicated,
            "message": res.message,
        }))
        .into_response(),
        Err(err) => kernel_error_response(err),
    }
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

fn kernel_error_response(err: String) -> Response {
    let status = if err.starts_with("INVALID_ARGUMENT") {
        StatusCode::BAD_REQUEST
    } else if err.starts_with("NOT_FOUND") {
        StatusCode::NOT_FOUND
    } else if err.starts_with("REVISION_CONFLICT") || err.starts_with("ALREADY_SETTLED") {
        StatusCode::CONFLICT
    } else {
        StatusCode::INTERNAL_SERVER_ERROR
    };
    (status, Json(json!({ "ok": false, "error": err }))).into_response()
}

pub async fn handle_kernel_inbox_list(
    State(state): State<AppState>,
    AxumPath(session_id): AxumPath<String>,
) -> Response {
    match state.agent_runtime.list_pending_inbox(&session_id) {
        Ok(messages) => Json(json!({
            "ok": true,
            "at": now_ms(),
            "sessionId": session_id,
            "count": messages.len(),
            "messages": messages,
        }))
        .into_response(),
        Err(err) => kernel_error_response(err),
    }
}

pub async fn handle_kernel_inbox_enqueue(
    State(state): State<AppState>,
    AxumPath(session_id): AxumPath<String>,
    Json(body): Json<KernelInboxEnqueueBody>,
) -> Response {
    let content = body.content.trim();
    if content.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "INVALID_ARGUMENT: inbox content must not be empty" })),
        )
            .into_response();
    }
    let priority = body.priority.unwrap_or(InboxPriority::Followup);
    match state
        .agent_runtime
        .enqueue_inbox(&session_id, priority, content, body.source_id.as_deref())
    {
        Ok((res, delivered)) => Json(json!({
            "ok": true,
            "sessionId": session_id,
            "delivered": delivered,
            "deduplicated": res.deduplicated,
            "message": res.message,
        }))
        .into_response(),
        Err(err) => kernel_error_response(err),
    }
}

pub async fn handle_kernel_attention_list(
    State(state): State<AppState>,
    Query(q): Query<KernelAttentionQuery>,
) -> Response {
    let session_filter = q.session_id.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let entries_res = if let Some(after_ts) = q.after_updated_at {
        state.agent_runtime.replay_attention(after_ts, session_filter)
    } else if q.include_settled {
        if let Some(sid) = session_filter {
            state.agent_runtime.list_session_attention(sid, true)
        } else {
            state.agent_runtime.replay_attention(0, None)
        }
    } else {
        state.agent_runtime.list_active_attention(session_filter)
    };

    let entries = match entries_res {
        Ok(v) => v,
        Err(err) => return kernel_error_response(err),
    };
    let pending_count = match state.agent_runtime.pending_attention_count(session_filter) {
        Ok(c) => c,
        Err(err) => return kernel_error_response(err),
    };

    Json(json!({
        "ok": true,
        "at": now_ms(),
        "pendingCount": pending_count,
        "count": entries.len(),
        "entries": entries,
    }))
    .into_response()
}

pub async fn handle_kernel_attention_record(
    State(state): State<AppState>,
    Json(body): Json<KernelAttentionCreateBody>,
) -> Response {
    match state.agent_runtime.record_attention(AttentionRecordInput {
        session_id: body.session_id,
        source_id: body.source_id,
        kind: body.kind,
        title: body.title,
        summary: body.summary,
        payload_json: body.payload_json,
        outbox_id: body.outbox_id,
    }) {
        Ok(res) => {
            if !res.deduplicated {
                state.event_bus.publish_with_meta(
                    "attention",
                    Some(&res.entry.id),
                    json!({ "action": "recorded", "entry": res.entry }),
                    None,
                );
            }
            Json(json!({
                "ok": true,
                "deduplicated": res.deduplicated,
                "entry": res.entry,
            }))
            .into_response()
        }
        Err(err) => kernel_error_response(err),
    }
}

pub async fn handle_kernel_attention_get(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    match state.agent_runtime.get_attention(&id) {
        Ok(Some(entry)) => Json(json!({ "ok": true, "entry": entry })).into_response(),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "ok": false, "error": format!("NOT_FOUND: attention `{id}` does not exist") })),
        )
            .into_response(),
        Err(err) => kernel_error_response(err),
    }
}

pub async fn handle_kernel_attention_ack(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    body: Option<Json<KernelAttentionRevisionBody>>,
) -> Response {
    let expected_revision = body.and_then(|Json(b)| b.expected_revision);
    match state.agent_runtime.ack_attention(&id, expected_revision) {
        Ok(entry) => {
            state.event_bus.publish_with_meta(
                "attention",
                Some(&entry.id),
                json!({ "action": "acked", "entry": entry }),
                None,
            );
            Json(json!({ "ok": true, "entry": entry })).into_response()
        }
        Err(err) => kernel_error_response(err),
    }
}

pub async fn handle_kernel_attention_resolve(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    body: Option<Json<KernelAttentionResolveBody>>,
) -> Response {
    let (resolution, expected_revision) = match body {
        Some(Json(b)) => (b.resolution, b.expected_revision),
        None => (Value::Null, None),
    };
    match state
        .agent_runtime
        .resolve_attention(&id, resolution, expected_revision)
    {
        Ok(entry) => {
            state.event_bus.publish_with_meta(
                "attention",
                Some(&entry.id),
                json!({ "action": "resolved", "entry": entry }),
                None,
            );
            Json(json!({ "ok": true, "entry": entry })).into_response()
        }
        Err(err) => kernel_error_response(err),
    }
}

pub async fn handle_kernel_attention_dismiss(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    body: Option<Json<KernelAttentionRevisionBody>>,
) -> Response {
    let expected_revision = body.and_then(|Json(b)| b.expected_revision);
    match state.agent_runtime.dismiss_attention(&id, expected_revision) {
        Ok(entry) => {
            state.event_bus.publish_with_meta(
                "attention",
                Some(&entry.id),
                json!({ "action": "dismissed", "entry": entry }),
                None,
            );
            Json(json!({ "ok": true, "entry": entry })).into_response()
        }
        Err(err) => kernel_error_response(err),
    }
}
