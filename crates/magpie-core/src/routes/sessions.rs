use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use axum::extract::{Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine as _;
use magpie_contracts::approvals::DecisionRequest;
use magpie_contracts::bridge::{
    BridgeHandshakeRequest, BridgeHandshakeResponse, ALL_10_MCP_TOOLS, BRIDGE_PROTOCOL_VERSION,
};
use magpie_contracts::domain::{ChatTurnRecord, SessionTranscriptPayload};
use magpie_contracts::honesty::{OriginMode, SessionPhase};
use magpie_delivery::channel::{answer_ask, beat, channel_status, pending_asks, prompt_session};
use magpie_scanners::transcript::read_session_transcript;
use magpie_scanners::ScannedSession;
use magpie_usage::quotas::{read_provider_quotas, recommend_quotas};
use magpie_workbench::launcher::{
    is_supported_cli_client, normalize_cli_client, resolve_cli_binary,
};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::collab_runner::record_llm_usage;
use crate::llm::{stream_chat_completion, LlmMessage, ResolvedLlmProvider};
use crate::routes::system::merge_settings;
use crate::routes::usage::{get_usage_summary_for_period, local_free_channels};
use crate::server::{
    build_state_payload, execute_decision, get_cached_or_fresh_agents,
    get_cached_or_fresh_sessions_with_remote, now_ms, perform_send_message, sync_channel_asks,
    AppState,
};
use crate::storage::{SessionAttachmentRecord, StoredMessage};

#[derive(Deserialize, Default)]
pub struct RefreshQuery {
    #[serde(default)]
    pub refresh: bool,
}

#[derive(Deserialize, Default)]
pub struct SnapshotQuery {
    #[serde(default)]
    pub period: Option<String>,
    #[serde(default)]
    pub refresh: bool,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SearchSessionsQuery {
    #[serde(default)]
    pub q: Option<String>,
    #[serde(default)]
    pub project_path: Option<String>,
    #[serde(default)]
    pub active_only: bool,
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub offset: Option<usize>,
}

pub async fn handle_search_sessions(
    State(state): State<AppState>,
    Query(q): Query<SearchSessionsQuery>,
) -> impl IntoResponse {
    let sessions = get_cached_or_fresh_sessions_with_remote(&state, false).await;
    let query_text = q.q.as_deref().map(str::trim).unwrap_or("");
    let project_filter = q.project_path.as_deref().map(str::trim).unwrap_or("");

    let fts_hits: HashSet<String> = if !query_text.is_empty() {
        state
            .storage
            .search_sessions_fts(query_text, 500)
            .unwrap_or_default()
            .into_iter()
            .collect()
    } else {
        HashSet::new()
    };
    let q_lower = query_text.to_ascii_lowercase();

    let mut matched: Vec<ScannedSession> = sessions
        .into_iter()
        .filter(|s| {
            if !project_filter.is_empty() && !s.session.project_path.starts_with(project_filter) {
                return false;
            }
            if q_lower.is_empty() {
                return true;
            }
            fts_hits.contains(&s.session.id)
                || s.session.title.to_ascii_lowercase().contains(&q_lower)
                || s.session.client.to_ascii_lowercase().contains(&q_lower)
                || s.session.project_path.to_ascii_lowercase().contains(&q_lower)
                || s.session.id.to_ascii_lowercase().contains(&q_lower)
        })
        .collect();

    matched.sort_by(|a, b| b.mtime_ms.cmp(&a.mtime_ms));

    let active_count = matched
        .iter()
        .filter(|s| matches!(s.session.phase, SessionPhase::Running | SessionPhase::Waiting))
        .count();

    if q.active_only {
        matched.retain(|s| matches!(s.session.phase, SessionPhase::Running | SessionPhase::Waiting));
    }

    let total = matched.len();
    let offset = q.offset.unwrap_or(0);
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    let page: Vec<ScannedSession> = matched.into_iter().skip(offset).take(limit).collect();
    let lineages = state.storage.list_all_session_lineages().unwrap_or_default();

    Json(json!({
        "at": now_ms(),
        "total": total,
        "activeCount": active_count,
        "sessions": page,
        "lineages": lineages,
    }))
}

pub async fn handle_handshake(
    State(state): State<AppState>,
    Json(req): Json<BridgeHandshakeRequest>,
) -> impl IntoResponse {
    if req.protocol_version != BRIDGE_PROTOCOL_VERSION {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({
                "ok": false,
                "code": "PROTOCOL_MISMATCH",
                "error": format!("Unsupported bridge protocolVersion {}", req.protocol_version)
            })),
        )
            .into_response();
    }
    Json(BridgeHandshakeResponse {
        ok: true,
        protocol_version: BRIDGE_PROTOCOL_VERSION,
        daemon_version: env!("CARGO_PKG_VERSION").to_string(),
        environment_id: state.config.environment_id,
        host_name: state.config.host_name,
        capabilities: vec![
            "truth-v2".to_string(),
            "mcp-proxy-10".to_string(),
            "scanners-27".to_string(),
            "intel-radar".to_string(),
            "petpack-v1".to_string(),
            "external-rpc-v2".to_string(),
            "mesh-wss-v1".to_string(),
            "wearable-tier1".to_string(),
            "workbench-t3".to_string(),
            "im-bus-v1".to_string(),
        ],
        mcp_tools: ALL_10_MCP_TOOLS.iter().map(|s| (*s).to_string()).collect(),
    })
    .into_response()
}

pub async fn handle_mcp_tool(
    State(state): State<AppState>,
    AxumPath(tool): AxumPath<String>,
    Json(args): Json<Value>,
) -> impl IntoResponse {
    match tool.as_str() {
        "list_sessions" => {
            let sessions = get_cached_or_fresh_sessions_with_remote(&state, true).await;
            Json(build_state_payload(&state, &sessions)).into_response()
        }
        "send_message" => {
            let text = args.get("text").and_then(|v| v.as_str()).unwrap_or_default();
            let to = args.get("to").and_then(|v| v.as_str()).unwrap_or_default();
            match perform_send_message(&state, to, text).await {
                Ok(msg) => Json(json!(msg)).into_response(),
                Err((code, body)) => (code, Json(body)).into_response(),
            }
        }
        "start_session" => {
            let client = args
                .get("client")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            if client.is_empty() {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({
                        "ok": false,
                        "code": "INVALID_MCP_ARGS",
                        "error": "Missing required field: client"
                    })),
                )
                    .into_response();
            }
            let text = args.get("text").and_then(|v| v.as_str()).unwrap_or_default();
            let folder = args
                .get("folder")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(PathBuf::from);
            let out = state.delivery.start_session(client, folder.as_ref(), text);
            let msg = StoredMessage {
                id: out.id.clone(),
                session_id: out.session_id.clone().unwrap_or_default(),
                client: client.to_string(),
                text: text.to_string(),
                state: out.state.clone(),
                reason: out.reason.clone(),
                created_at: now_ms(),
            };
            let _ = state.storage.save_message(&msg);
            state.event_bus.publish_with_meta(
                "channel",
                Some(&msg.id),
                json!({ "action": "start_session", "id": msg.id, "client": client, "state": msg.state }),
                None,
            );
            Json(json!(out)).into_response()
        }
        "get_message" => {
            let id = args.get("id").and_then(|v| v.as_str()).unwrap_or_default();
            if id.is_empty() {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "ok": false, "code": "INVALID_MCP_ARGS", "error": "Missing required field: id" })),
                )
                    .into_response();
            }
            match state.storage.get_message(id) {
                Ok(Some(msg)) => Json(json!(msg)).into_response(),
                _ => Json(json!({ "id": id, "state": "unknown" })).into_response(),
            }
        }
        "list_quotas" => {
            let q = read_provider_quotas(&state.config.agents_home, now_ms() as i64);
            Json(json!({
                "clients": [],
                "providers": q.providers,
                "limitNotices": q.limit_notices,
                "path": q.path,
                "at": q.at
            }))
            .into_response()
        }
        "get_usage_summary" => {
            let period = args.get("period").and_then(|v| v.as_str()).unwrap_or("24h");
            let usage = get_usage_summary_for_period(&state, period).await;
            let q = read_provider_quotas(&state.config.agents_home, now_ms() as i64);
            let recs = recommend_quotas(&q);
            let top_models: Vec<_> = usage.by_model.iter().take(6).cloned().collect();
            Json(json!({
                "period": usage.period,
                "source": usage.source,
                "totals": usage.totals,
                "cost": usage.cost,
                "health": usage.health,
                "byProvider": usage.by_provider,
                "topModels": top_models,
                "recommendations": recs
            }))
            .into_response()
        }
        "update_hud_settings" => {
            let current = state
                .storage
                .load_settings()
                .ok()
                .flatten()
                .unwrap_or_default();
            let merged = merge_settings(current, &args);
            let has_patch = args.as_object().is_some_and(|m| !m.is_empty());
            if has_patch {
                let _ = state.storage.save_settings(&merged);
                state
                    .event_bus
                    .publish("settings", json!({ "settings": merged }));
            }
            Json(json!({ "updated": has_patch, "settings": merged })).into_response()
        }
        "get_reset_radar" => {
            let settings = state
                .storage
                .load_settings()
                .ok()
                .flatten()
                .unwrap_or_default();
            if !state.intel_active.lock().map(|g| *g).unwrap_or(true) {
                return Json(json!({ "at": now_ms(), "enabled": false, "providers": [], "pendingCount": 0, "agreedCount": 0 })).into_response();
            }
            let force = args.get("force").and_then(|v| v.as_bool()).unwrap_or(false);
            Json(state.intel.get_resets(&settings.intel, force).await).into_response()
        }
        "get_ai_briefing" => {
            let settings = state
                .storage
                .load_settings()
                .ok()
                .flatten()
                .unwrap_or_default();
            if !state.intel_active.lock().map(|g| *g).unwrap_or(true) {
                return Json(json!({ "at": now_ms(), "enabled": false, "hotTopics": [], "hn": [], "hf": [] })).into_response();
            }
            let force = args.get("force").and_then(|v| v.as_bool()).unwrap_or(false);
            Json(state.intel.get_briefing(&settings.intel, force).await).into_response()
        }
        "get_free_token_deals" => {
            let settings = state
                .storage
                .load_settings()
                .ok()
                .flatten()
                .unwrap_or_default();
            if !state.intel_active.lock().map(|g| *g).unwrap_or(true) {
                return Json(json!({ "at": now_ms(), "enabled": false, "freeCount": 0, "freeModels": [], "localChannels": [] })).into_response();
            }
            let force = args.get("force").and_then(|v| v.as_bool()).unwrap_or(false);
            let local = local_free_channels(&state.config.agents_home);
            Json(state.intel.get_deals(&settings.intel, local, force).await).into_response()
        }
        _ => (
            StatusCode::NOT_FOUND,
            Json(json!({
                "ok": false,
                "code": "UNKNOWN_MCP_TOOL",
                "error": format!("Unknown MCP tool: {tool}")
            })),
        )
            .into_response(),
    }
}

pub async fn handle_state(
    State(state): State<AppState>,
    Query(q): Query<RefreshQuery>,
) -> impl IntoResponse {
    let sessions = get_cached_or_fresh_sessions_with_remote(&state, q.refresh).await;
    Json(build_state_payload(&state, &sessions))
}

pub async fn handle_hud_snapshot(
    State(state): State<AppState>,
    Query(q): Query<SnapshotQuery>,
) -> impl IntoResponse {
    let now = now_ms();
    beat(&state.scan_config.channel_dir);
    let sessions = get_cached_or_fresh_sessions_with_remote(&state, q.refresh).await;
    let state_payload = build_state_payload(&state, &sessions);
    let quotas = read_provider_quotas(&state.config.agents_home, now as i64);
    let recs = recommend_quotas(&quotas);
    let period = q.period.as_deref().unwrap_or("24h");
    let tokens = get_usage_summary_for_period(&state, period).await;
    let settings = state
        .storage
        .load_settings()
        .ok()
        .flatten()
        .unwrap_or_default();
    let mut asks = state.storage.list_pending_asks().unwrap_or_default();
    for r_ask in state.mesh.aggregated_remote_asks() {
        if !asks.iter().any(|a| a.ask_id == r_ask.ask_id) {
            asks.push(r_ask);
        }
    }
    let ch_status = channel_status(&state.scan_config.channel_dir);
    let agents = get_cached_or_fresh_agents(&state, q.refresh).await;
    let pets_on = state.pets_active.lock().map(|g| *g).unwrap_or(true);
    let pets_state = if pets_on {
        state
            .pets
            .lock()
            .ok()
            .and_then(|p| serde_json::to_value(p.stage_state()).ok())
    } else {
        None
    };
    let peers = state.mesh.list_peer_statuses();

    Json(json!({
        "at": now,
        "state": state_payload,
        "quotas": { "clients": [], "providers": quotas.providers, "limitNotices": quotas.limit_notices, "at": quotas.at },
        "tokens": tokens,
        "channel": { "channel": ch_status, "asks": pending_asks(&state.scan_config.channel_dir) },
        "settings": settings,
        "recommendations": { "recommendations": recs },
        "agents": { "at": now, "agents": agents },
        "asks": asks,
        "pets": pets_state,
        "meshPeers": peers,
    }))
}

pub async fn handle_channel(State(state): State<AppState>) -> impl IntoResponse {
    beat(&state.scan_config.channel_dir);
    sync_channel_asks(&state);
    Json(json!({
        "at": now_ms(),
        "channel": channel_status(&state.scan_config.channel_dir),
        "asks": pending_asks(&state.scan_config.channel_dir),
    }))
}

#[derive(Deserialize)]
pub struct LegacyAnswerBody {
    pub id: String,
    pub value: Value,
}

pub async fn handle_legacy_ask_answer(
    State(state): State<AppState>,
    Json(body): Json<LegacyAnswerBody>,
) -> impl IntoResponse {
    match answer_ask(&body.id, &body.value, &state.scan_config.channel_dir) {
        Ok(()) => {
            state
                .event_bus
                .publish("channel", json!({ "action": "answered", "id": body.id }));
            Json(json!({ "ok": true })).into_response()
        }
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
pub struct PromptBody {
    pub session: String,
    pub text: String,
}

pub async fn handle_prompt(
    State(state): State<AppState>,
    Json(body): Json<PromptBody>,
) -> impl IntoResponse {
    match prompt_session(&body.session, &body.text, &state.scan_config.channel_dir) {
        Ok(id) => {
            state
                .event_bus
                .publish("channel", json!({ "action": "prompt", "id": id }));
            Json(json!({ "ok": true, "id": id })).into_response()
        }
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
pub struct SendBody {
    #[serde(default)]
    pub to: String,
    #[serde(default)]
    pub text: String,
}

pub async fn handle_send(
    State(state): State<AppState>,
    Json(body): Json<SendBody>,
) -> impl IntoResponse {
    match perform_send_message(&state, &body.to, &body.text).await {
        Ok(msg) => Json(json!(msg)).into_response(),
        Err((code, err)) => (code, Json(err)).into_response(),
    }
}

#[derive(Deserialize)]
pub struct IdQuery {
    pub id: String,
}

pub async fn handle_get_message(
    State(state): State<AppState>,
    Query(q): Query<IdQuery>,
) -> impl IntoResponse {
    match state.storage.get_message(&q.id) {
        Ok(Some(msg)) => Json(json!(msg)).into_response(),
        _ => Json(json!({ "id": q.id, "state": "unknown" })).into_response(),
    }
}

pub async fn handle_list_asks(State(state): State<AppState>) -> impl IntoResponse {
    sync_channel_asks(&state);
    let mut asks = state.storage.list_pending_asks().unwrap_or_default();
    for r_ask in state.mesh.aggregated_remote_asks() {
        if !asks.iter().any(|a| a.ask_id == r_ask.ask_id) {
            asks.push(r_ask);
        }
    }
    Json(json!({ "at": now_ms(), "asks": asks }))
}

pub async fn handle_decide_ask(
    State(state): State<AppState>,
    Json(req): Json<DecisionRequest>,
) -> impl IntoResponse {
    execute_decision(&state, &req).await
}

// --- Campaign 1: Unified Session Transcript, Creation, Streaming Chat, Model Switch & PTY ---

fn phase_str(phase: SessionPhase) -> &'static str {
    match phase {
        SessionPhase::Running => "running",
        SessionPhase::Waiting => "waiting",
        SessionPhase::Idle => "idle",
        SessionPhase::Ended => "ended",
        SessionPhase::Unknown => "unknown",
    }
}

fn source_kind_str(kind: magpie_contracts::honesty::SourceKind) -> &'static str {
    match kind {
        magpie_contracts::honesty::SourceKind::Events => "events",
        magpie_contracts::honesty::SourceKind::Tap => "tap",
        magpie_contracts::honesty::SourceKind::Registry => "registry",
        magpie_contracts::honesty::SourceKind::Transcript => "transcript",
        magpie_contracts::honesty::SourceKind::Mtime => "mtime",
        magpie_contracts::honesty::SourceKind::None => "none",
    }
}

fn origin_mode_str(mode: OriginMode) -> &'static str {
    match mode {
        OriginMode::AttachedExternal => "attached-external",
        OriginMode::ManagedDeck => "managed-deck",
    }
}

async fn find_session_by_id(state: &AppState, session_id: &str) -> Option<ScannedSession> {
    let sessions = get_cached_or_fresh_sessions_with_remote(state, false).await;
    if let Some(found) = sessions.into_iter().find(|s| s.session.id == session_id) {
        return Some(found);
    }
    let fresh = get_cached_or_fresh_sessions_with_remote(state, true).await;
    fresh.into_iter().find(|s| s.session.id == session_id)
}

async fn build_merged_turns(
    state: &AppState,
    session_id: &str,
    client: &str,
    file_path: Option<&str>,
) -> Vec<ChatTurnRecord> {
    let ext_turns = if let Some(fp) = file_path.map(str::trim).filter(|s| !s.is_empty()) {
        let c = client.to_string();
        let pb = PathBuf::from(fp);
        let sid = session_id.to_string();
        tokio::task::spawn_blocking(move || read_session_transcript(&c, Some(&pb), &sid, 120))
            .await
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    let db_turns = state
        .storage
        .list_chat_messages(session_id, 200)
        .unwrap_or_default();

    let mut seen: HashSet<String> = HashSet::new();
    let mut merged = Vec::with_capacity(ext_turns.len() + db_turns.len());
    for t in ext_turns {
        if seen.insert(t.id.clone()) {
            merged.push(t);
        }
    }
    for t in db_turns {
        if seen.insert(t.id.clone()) {
            merged.push(t);
        }
    }
    merged.sort_by_key(|t| t.created_at);
    merged
}

pub async fn handle_session_transcript(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let Some(scanned) = find_session_by_id(&state, &id).await else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "ok": false, "error": format!("session `{id}` not found") })),
        )
            .into_response();
    };

    let overrides = state
        .storage
        .get_session_override(&id)
        .ok()
        .flatten()
        .unwrap_or((None, None, None, None, None));

    let turns = build_merged_turns(
        &state,
        &id,
        &scanned.session.client,
        scanned.file.as_deref(),
    )
    .await;

    let inferred_model = overrides.0.or_else(|| {
        turns
            .iter()
            .rev()
            .find_map(|t| t.model.clone())
    });

    let payload = SessionTranscriptPayload {
        session_id: scanned.session.id.clone(),
        client: scanned.session.client.clone(),
        title: scanned.session.title.clone(),
        origin_mode: origin_mode_str(scanned.session.origin_mode).to_string(),
        project_path: scanned.session.project_path.clone(),
        worktree_path: scanned.session.worktree_path.clone(),
        phase: phase_str(scanned.session.phase).to_string(),
        source_kind: source_kind_str(scanned.session.source.kind).to_string(),
        verified: scanned.session.source.verified,
        reachable: scanned.reachable
            || scanned.session.origin_mode == OriginMode::ManagedDeck
            || is_supported_cli_client(&scanned.session.client),
        model: inferred_model,
        reasoning_effort: overrides.1,
        provider_id: overrides.2,
        instance_id: overrides.3,
        pty_id: overrides.4,
        turns,
    };

    let lineage = state.storage.get_session_lineage(&id).ok();
    let attachments = state.storage.list_session_attachments(&id).unwrap_or_default();

    Json(json!({
        "ok": true,
        "transcript": payload,
        "lineage": lineage,
        "attachments": attachments,
    }))
    .into_response()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateSessionBody {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub project_path: Option<String>,
    #[serde(default)]
    pub worktree_path: Option<String>,
    #[serde(default = "default_session_runtime")]
    pub runtime: String,
    #[serde(default)]
    pub provider_id: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    #[serde(default)]
    pub initial_prompt: Option<String>,
}

fn default_session_runtime() -> String {
    "llm".to_string()
}

pub async fn handle_create_session(
    State(state): State<AppState>,
    Json(body): Json<CreateSessionBody>,
) -> Response {
    let raw_rt = body.runtime.trim();
    let (client, explicit_provider) = if let Some(pid) = raw_rt.strip_prefix("llm:") {
        ("llm".to_string(), Some(pid.to_string()))
    } else if raw_rt.eq_ignore_ascii_case("llm") || raw_rt.is_empty() {
        ("llm".to_string(), body.provider_id.clone())
    } else {
        let norm = normalize_cli_client(raw_rt);
        if !is_supported_cli_client(&norm) {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": format!("unsupported runtime `{raw_rt}`") })),
            )
                .into_response();
        }
        (norm, None)
    };

    let session_id = format!("sess_{}", &Uuid::new_v4().simple().to_string()[..12]);
    let initial_prompt = body
        .initial_prompt
        .as_deref()
        .map(str::trim)
        .unwrap_or("")
        .to_string();

    let title = body
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            if !initial_prompt.is_empty() {
                initial_prompt.chars().take(48).collect()
            } else if client == "llm" {
                "Native Chat".to_string()
            } else {
                format!("Managed {}", client.to_uppercase())
            }
        });

    let project_path = body
        .project_path
        .as_deref()
        .map(str::trim)
        .unwrap_or("")
        .to_string();
    let worktree_path = body
        .worktree_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let model = body
        .model
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let reasoning = body
        .reasoning_effort
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let provider_id = explicit_provider
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let initial_phase = if initial_prompt.is_empty() {
        SessionPhase::Idle
    } else {
        SessionPhase::Running
    };

    let session = match state.storage.upsert_managed_session(
        &session_id,
        &state.config.environment_id,
        &state.config.host_name,
        &client,
        &title,
        &project_path,
        worktree_path,
        initial_phase,
        model,
        reasoning,
        provider_id,
        None,
    ) {
        Ok(s) => s,
        Err(err) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "ok": false, "error": err })),
            )
                .into_response()
        }
    };

    state.event_bus.publish_with_meta(
        "sessions",
        Some(&session.id),
        json!({ "action": "created", "session": session }),
        None,
    );

    let turn_id = if !initial_prompt.is_empty() {
        match execute_session_chat_turn(
            &state,
            &session.id,
            &initial_prompt,
            model.map(str::to_string),
            reasoning.map(str::to_string),
            provider_id.map(str::to_string),
            Vec::new(),
        )
        .await
        {
            Ok(tid) => Some(tid),
            Err((code, body)) => return (code, Json(body)).into_response(),
        }
    } else {
        None
    };

    Json(json!({
        "ok": true,
        "session": session,
        "turnId": turn_id,
    }))
    .into_response()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionChatBody {
    pub text: String,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    #[serde(default)]
    pub provider_id: Option<String>,
    #[serde(default)]
    pub attachments: Option<Vec<String>>,
}

pub async fn handle_session_chat(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<SessionChatBody>,
) -> Response {
    match execute_session_chat_turn(
        &state,
        &id,
        &body.text,
        body.model,
        body.reasoning_effort,
        body.provider_id,
        body.attachments.unwrap_or_default(),
    )
    .await
    {
        Ok(turn_id) => Json(json!({
            "ok": true,
            "sessionId": id,
            "turnId": turn_id,
        }))
        .into_response(),
        Err((code, err)) => (code, Json(err)).into_response(),
    }
}

fn read_safe_attachment_context(project_path: &str, attachments: &[String]) -> String {
    if attachments.is_empty() {
        return String::new();
    }
    let root_canon = if !project_path.trim().is_empty() {
        Path::new(project_path).canonicalize().ok()
    } else {
        None
    };
    let mut blocks = Vec::new();
    for raw in attachments.iter().take(4) {
        let p = Path::new(raw.trim());
        let resolved = if p.is_absolute() {
            p.to_path_buf()
        } else if let Some(ref root) = root_canon {
            root.join(p)
        } else {
            continue;
        };
        let Ok(canon) = resolved.canonicalize() else {
            continue;
        };
        if let Some(ref root) = root_canon {
            if !canon.starts_with(root) {
                continue;
            }
        }
        if let Ok(content) = fs::read_to_string(&canon) {
            let excerpt: String = content.chars().take(12_000).collect();
            blocks.push(format!("### File: {}\n```\n{}\n```", canon.display(), excerpt));
        }
    }
    if blocks.is_empty() {
        String::new()
    } else {
        format!("\n\n## Attached Context\n{}", blocks.join("\n\n"))
    }
}

fn resolve_llm_provider(state: &AppState, provider_id: Option<&str>) -> Option<ResolvedLlmProvider> {
    if let Some(pid) = provider_id.map(str::trim).filter(|s| !s.is_empty()) {
        if let Ok(Some((record, api_key))) = state.storage.get_llm_provider_with_secret(pid) {
            if record.enabled {
                return Some(ResolvedLlmProvider { record, api_key });
            }
        }
    }
    let list = state.storage.list_llm_providers().ok()?;
    for p in list {
        if p.enabled {
            if let Ok(Some((record, api_key))) = state.storage.get_llm_provider_with_secret(&p.id) {
                return Some(ResolvedLlmProvider { record, api_key });
            }
        }
    }
    None
}

pub(crate) async fn execute_session_chat_turn(
    state: &AppState,
    session_id: &str,
    raw_text: &str,
    model_opt: Option<String>,
    effort_opt: Option<String>,
    provider_opt: Option<String>,
    attachments: Vec<String>,
) -> Result<String, (StatusCode, Value)> {
    let text = raw_text.trim();
    if text.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "chat message text must not be empty" }),
        ));
    }

    let Some(scanned) = find_session_by_id(state, session_id).await else {
        return Err((
            StatusCode::NOT_FOUND,
            json!({ "ok": false, "error": format!("session `{session_id}` not found") }),
        ));
    };

    let clean_model = model_opt.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let clean_effort = effort_opt.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let clean_provider = provider_opt.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());

    if clean_model.is_some() || clean_effort.is_some() || clean_provider.is_some() {
        let _ = state.storage.upsert_session_override(
            session_id,
            clean_model.as_deref(),
            clean_effort.as_deref(),
            clean_provider.as_deref(),
            None,
            None,
        );
    }

    let overrides = state
        .storage
        .get_session_override(session_id)
        .ok()
        .flatten()
        .unwrap_or((None, None, None, None, None));
    let effective_model = clean_model.or(overrides.0);
    let effective_effort = clean_effort.or(overrides.1);
    let effective_provider = clean_provider.or(overrides.2);

    let user_turn_id = format!("turn_{}", Uuid::new_v4().simple());
    let assistant_turn_id = format!("turn_{}", Uuid::new_v4().simple());
    let now = now_ms();

    let user_turn = ChatTurnRecord {
        id: user_turn_id,
        session_id: session_id.to_string(),
        role: "user".to_string(),
        content: text.to_string(),
        reasoning: None,
        tool_calls: Vec::new(),
        model: effective_model.clone(),
        provider_id: effective_provider.clone(),
        tokens_in: None,
        tokens_out: None,
        created_at: now,
    };
    let _ = state.storage.append_chat_message(&user_turn);

    if scanned.session.origin_mode == OriginMode::ManagedDeck {
        let _ = state
            .storage
            .update_managed_session_phase(session_id, SessionPhase::Running);
    }
    state.event_bus.publish_with_meta(
        "sessions",
        Some(session_id),
        json!({ "action": "chat-started", "sessionId": session_id, "turnId": assistant_turn_id }),
        None,
    );
    state.event_bus.publish_with_meta(
        "session-stream",
        Some(session_id),
        json!({
            "sessionId": session_id,
            "turnId": assistant_turn_id,
            "event": "start",
            "model": effective_model,
        }),
        None,
    );

    let is_llm_track = scanned.session.client == "llm" || effective_provider.is_some();

    if is_llm_track {
        let Some(provider) = resolve_llm_provider(state, effective_provider.as_deref()) else {
            let err_msg = "No enabled LLM provider configured. Configure an OpenAI/Anthropic compatible provider in Settings -> Model Providers.".to_string();
            let _ = state.storage.append_chat_message(&ChatTurnRecord {
                id: assistant_turn_id.clone(),
                session_id: session_id.to_string(),
                role: "system".to_string(),
                content: err_msg.clone(),
                reasoning: None,
                tool_calls: Vec::new(),
                model: effective_model,
                provider_id: effective_provider,
                tokens_in: None,
                tokens_out: None,
                created_at: now_ms(),
            });
            if scanned.session.origin_mode == OriginMode::ManagedDeck {
                let _ = state
                    .storage
                    .update_managed_session_phase(session_id, SessionPhase::Idle);
            }
            state.event_bus.publish_with_meta(
                "session-stream",
                Some(session_id),
                json!({ "sessionId": session_id, "turnId": assistant_turn_id, "event": "error", "error": err_msg }),
                None,
            );
            return Err((StatusCode::BAD_REQUEST, json!({ "ok": false, "error": err_msg })));
        };

        let history = build_merged_turns(
            state,
            session_id,
            &scanned.session.client,
            scanned.file.as_deref(),
        )
        .await;

        let attachment_suffix = read_safe_attachment_context(&scanned.session.project_path, &attachments);
        let mut llm_msgs: Vec<LlmMessage> = Vec::new();
        if !scanned.session.project_path.is_empty() {
            llm_msgs.push(LlmMessage {
                role: "system".to_string(),
                content: format!(
                    "You are assisting inside Magpie Deck workspace `{}`.",
                    scanned.session.project_path
                ),
            });
        }
        let history_len = history.len();
        for (idx, t) in history.into_iter().enumerate() {
            if t.content.trim().is_empty() {
                continue;
            }
            let role = if t.role == "assistant" {
                "assistant"
            } else if t.role == "system" {
                "system"
            } else {
                "user"
            };
            let mut msg_content = t.content;
            if idx + 1 == history_len && role == "user" && !attachment_suffix.is_empty() {
                msg_content.push_str(&attachment_suffix);
            }
            llm_msgs.push(LlmMessage {
                role: role.to_string(),
                content: msg_content,
            });
        }

        let st = state.clone();
        let sid = session_id.to_string();
        let tid = assistant_turn_id.clone();
        let model_override = effective_model.clone();
        let effort_override = effective_effort.clone();
        let is_managed = scanned.session.origin_mode == OriginMode::ManagedDeck;
        tokio::spawn(async move {
            let bus = st.event_bus.clone();
            let sid_stream = sid.clone();
            let tid_stream = tid.clone();
            let stream_res = stream_chat_completion(
                &provider,
                model_override.as_deref(),
                &llm_msgs,
                effort_override.as_deref(),
                |delta| {
                    bus.publish_with_meta(
                        "session-stream",
                        Some(&sid_stream),
                        json!({
                            "sessionId": sid_stream,
                            "turnId": tid_stream,
                            "event": "delta",
                            "delta": delta.content,
                            "reasoningDelta": delta.reasoning,
                        }),
                        None,
                    );
                },
            )
            .await;

            match stream_res {
                Ok(res) => {
                    record_llm_usage(
                        &st,
                        &sid,
                        &provider.record.name,
                        &res.model,
                        res.tokens_in,
                        res.tokens_out,
                        res.latency_ms,
                        res.ttft_ms,
                        false,
                    );
                    let turn = ChatTurnRecord {
                        id: tid.clone(),
                        session_id: sid.clone(),
                        role: "assistant".to_string(),
                        content: res.content,
                        reasoning: res.reasoning,
                        tool_calls: Vec::new(),
                        model: Some(res.model),
                        provider_id: Some(provider.record.id.clone()),
                        tokens_in: res.tokens_in,
                        tokens_out: res.tokens_out,
                        created_at: now_ms(),
                    };
                    let _ = st.storage.append_chat_message(&turn);
                    if is_managed {
                        let _ = st.storage.update_managed_session_phase(&sid, SessionPhase::Idle);
                    }
                    st.event_bus.publish_with_meta(
                        "session-stream",
                        Some(&sid),
                        json!({ "sessionId": sid, "turnId": tid, "event": "done", "turn": turn }),
                        None,
                    );
                    st.event_bus.publish_with_meta(
                        "sessions",
                        Some(&sid),
                        json!({ "action": "chat-done", "sessionId": sid }),
                        None,
                    );
                }
                Err(err) => {
                    record_llm_usage(
                        &st,
                        &sid,
                        &provider.record.name,
                        model_override
                            .as_deref()
                            .unwrap_or(&provider.record.default_model),
                        None,
                        None,
                        0.0,
                        None,
                        true,
                    );
                    let turn = ChatTurnRecord {
                        id: tid.clone(),
                        session_id: sid.clone(),
                        role: "system".to_string(),
                        content: format!("Error: {err}"),
                        reasoning: None,
                        tool_calls: Vec::new(),
                        model: model_override,
                        provider_id: Some(provider.record.id.clone()),
                        tokens_in: None,
                        tokens_out: None,
                        created_at: now_ms(),
                    };
                    let _ = st.storage.append_chat_message(&turn);
                    if is_managed {
                        let _ = st.storage.update_managed_session_phase(&sid, SessionPhase::Idle);
                    }
                    st.event_bus.publish_with_meta(
                        "session-stream",
                        Some(&sid),
                        json!({ "sessionId": sid, "turnId": tid, "event": "error", "error": err }),
                        None,
                    );
                    st.event_bus.publish_with_meta(
                        "sessions",
                        Some(&sid),
                        json!({ "action": "chat-error", "sessionId": sid }),
                        None,
                    );
                }
            }
        });
        return Ok(assistant_turn_id);
    }

    // Track B: Managed CLI or supported local CLI with real stdout streaming
    let norm_client = normalize_cli_client(&scanned.session.client);
    let can_spawn_cli = is_supported_cli_client(&norm_client)
        && (scanned.session.origin_mode == OriginMode::ManagedDeck
            || resolve_cli_binary(&norm_client).is_some());

    if can_spawn_cli {
        let cwd_path = scanned
            .session
            .worktree_path
            .as_deref()
            .filter(|s| !s.trim().is_empty() && Path::new(s).is_dir())
            .or_else(|| {
                (!scanned.session.project_path.trim().is_empty()
                    && Path::new(&scanned.session.project_path).is_dir())
                .then_some(scanned.session.project_path.as_str())
            })
            .map(PathBuf::from)
            .unwrap_or_else(|| state.config.agents_home.clone());

        let resume_id = if scanned.session.origin_mode == OriginMode::AttachedExternal {
            Some(session_id)
        } else {
            None
        };
        let prompt_with_att = format!(
            "{text}{}",
            read_safe_attachment_context(&scanned.session.project_path, &attachments)
        );
        let inst = state
            .supervisor
            .lock()
            .map_err(|_| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "ok": false, "error": "supervisor lock poisoned" }),
                )
            })
            .and_then(|mut sup| {
                sup.spawn_cli_with_options(
                    &state.config.environment_id,
                    None,
                    None,
                    &norm_client,
                    &cwd_path,
                    &prompt_with_att,
                    resume_id,
                    effective_model.clone(),
                    effective_effort.clone(),
                    None,
                )
                .map_err(|e| (StatusCode::BAD_REQUEST, json!({ "ok": false, "error": e })))
            })?;

        let _ = state.storage.upsert_agent_instance(&inst);
        let _ = state.storage.upsert_session_override(
            session_id,
            None,
            None,
            None,
            Some(&inst.id),
            None,
        );
        state.event_bus.publish_with_meta(
            "agents",
            Some(&inst.id),
            json!({ "action": "instance-spawned", "instance": inst }),
            None,
        );

        let st = state.clone();
        let sid = session_id.to_string();
        let tid = assistant_turn_id.clone();
        let iid = inst.id.clone();
        let model_used = effective_model.clone();
        let is_managed = scanned.session.origin_mode == OriginMode::ManagedDeck;
        tokio::spawn(async move {
            let mut offset = 0u64;
            let mut full_out = String::new();
            loop {
                tokio::time::sleep(Duration::from_millis(120)).await;
                let chunk_opt = st
                    .supervisor
                    .lock()
                    .ok()
                    .and_then(|s| s.read_logs(&iid, offset).ok());
                if let Some(ch) = chunk_opt {
                    if !ch.chunk.is_empty() {
                        offset = ch.next_offset;
                        full_out.push_str(&ch.chunk);
                        st.event_bus.publish_with_meta(
                            "session-stream",
                            Some(&sid),
                            json!({
                                "sessionId": sid,
                                "turnId": tid,
                                "event": "delta",
                                "delta": ch.chunk,
                                "reasoningDelta": "",
                            }),
                            None,
                        );
                    }
                    if ch.status != "running" {
                        if let Some(rec) = st.supervisor.lock().ok().and_then(|s| s.get(&iid)) {
                            let _ = st.storage.upsert_agent_instance(&rec);
                        }
                        let final_text = if full_out.trim().is_empty() {
                            format!("[CLI `{}` exited with {:?}]", ch.status, ch.exit_code)
                        } else {
                            full_out.trim().to_string()
                        };
                        let role = if ch.status == "errored" {
                            "system"
                        } else {
                            "assistant"
                        };
                        let turn = ChatTurnRecord {
                            id: tid.clone(),
                            session_id: sid.clone(),
                            role: role.to_string(),
                            content: final_text,
                            reasoning: None,
                            tool_calls: Vec::new(),
                            model: model_used,
                            provider_id: None,
                            tokens_in: None,
                            tokens_out: None,
                            created_at: now_ms(),
                        };
                        let _ = st.storage.append_chat_message(&turn);
                        if is_managed {
                            let _ = st.storage.update_managed_session_phase(&sid, SessionPhase::Idle);
                        }
                        st.event_bus.publish_with_meta(
                            "session-stream",
                            Some(&sid),
                            json!({ "sessionId": sid, "turnId": tid, "event": "done", "turn": turn }),
                            None,
                        );
                        st.event_bus.publish_with_meta(
                            "sessions",
                            Some(&sid),
                            json!({ "action": "chat-done", "sessionId": sid }),
                            None,
                        );
                        st.event_bus.publish_with_meta(
                            "agents",
                            Some(&iid),
                            json!({ "action": "instance-finished", "instanceId": iid }),
                            None,
                        );
                        break;
                    }
                } else {
                    break;
                }
            }
        });
        return Ok(assistant_turn_id);
    }

    // Fallback to channel delivery queue (Claude plugin check-in / Codex queue / DSH queue / remote mesh)
    let stored = perform_send_message(state, session_id, text).await?;
    let reply_text = if stored.state == "refused" {
        format!(
            "Delivery refused: {}",
            stored.reason.unwrap_or_else(|| "channel unavailable".to_string())
        )
    } else {
        format!("Delivered to `{}` queue (id: {})", stored.client, stored.id)
    };
    let turn = ChatTurnRecord {
        id: assistant_turn_id.clone(),
        session_id: session_id.to_string(),
        role: "system".to_string(),
        content: reply_text,
        reasoning: None,
        tool_calls: Vec::new(),
        model: effective_model,
        provider_id: None,
        tokens_in: None,
        tokens_out: None,
        created_at: now_ms(),
    };
    let _ = state.storage.append_chat_message(&turn);
    if scanned.session.origin_mode == OriginMode::ManagedDeck {
        let _ = state
            .storage
            .update_managed_session_phase(session_id, SessionPhase::Idle);
    }
    state.event_bus.publish_with_meta(
        "session-stream",
        Some(session_id),
        json!({ "sessionId": session_id, "turnId": assistant_turn_id, "event": "done", "turn": turn }),
        None,
    );
    Ok(assistant_turn_id)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetSessionModelBody {
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    #[serde(default)]
    pub provider_id: Option<String>,
}

pub async fn handle_set_session_model(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<SetSessionModelBody>,
) -> Response {
    let model = body.model.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let effort = body
        .reasoning_effort
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let provider_id = body
        .provider_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    match state
        .storage
        .upsert_session_override(&id, model, effort, provider_id, None, None)
    {
        Ok(()) => {
            state.event_bus.publish_with_meta(
                "sessions",
                Some(&id),
                json!({
                    "action": "model-updated",
                    "sessionId": id,
                    "model": model,
                    "reasoningEffort": effort,
                    "providerId": provider_id,
                }),
                None,
            );
            Json(json!({
                "ok": true,
                "sessionId": id,
                "model": model,
                "reasoningEffort": effort,
                "providerId": provider_id,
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

pub async fn handle_open_session_pty(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let Some(scanned) = find_session_by_id(&state, &id).await else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "ok": false, "error": format!("session `{id}` not found") })),
        )
            .into_response();
    };

    let existing_pty = state
        .storage
        .get_session_override(&id)
        .ok()
        .flatten()
        .and_then(|o| o.4);

    let cwd_path = scanned
        .session
        .worktree_path
        .as_deref()
        .filter(|s| !s.trim().is_empty() && Path::new(s).is_dir())
        .or_else(|| {
            (!scanned.session.project_path.trim().is_empty()
                && Path::new(&scanned.session.project_path).is_dir())
            .then_some(scanned.session.project_path.as_str())
        })
        .map(PathBuf::from)
        .unwrap_or_else(|| state.config.agents_home.clone());

    let pty_res = state
        .workbench
        .lock()
        .map_err(|_| "workbench lock poisoned".to_string())
        .and_then(|mut wb| {
            wb.activate();
            let rt = wb.runtime_mut()?;
            if let Some(ref pid) = existing_pty {
                if rt.list().iter().any(|p| p.id == *pid && p.alive) {
                    return Ok(pid.clone());
                }
            }
            let info = rt.spawn_pty(&cwd_path, 100, 28, None)?;
            Ok(info.id)
        });

    match pty_res {
        Ok(pty_id) => {
            let _ = state
                .storage
                .upsert_session_override(&id, None, None, None, None, Some(&pty_id));
            Json(json!({
                "ok": true,
                "sessionId": id,
                "ptyId": pty_id,
                "cwd": cwd_path.to_string_lossy(),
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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateSessionBody {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub project_path: Option<String>,
    #[serde(default)]
    pub worktree_path: Option<String>,
    #[serde(default)]
    pub archived: Option<bool>,
}

pub async fn handle_update_session(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<UpdateSessionBody>,
) -> Response {
    let wt_opt = body.worktree_path.as_deref().map(|s| {
        let t = s.trim();
        if t.is_empty() { None } else { Some(t) }
    });
    match state.storage.update_session_metadata(
        &id,
        body.title.as_deref(),
        body.project_path.as_deref(),
        wt_opt,
        body.archived,
    ) {
        Ok(true) => {
            let lineage = state.storage.get_session_lineage(&id).ok();
            state.event_bus.publish_with_meta(
                "sessions",
                Some(&id),
                json!({
                    "action": "updated",
                    "sessionId": id,
                    "title": body.title,
                    "archived": body.archived,
                    "lineage": lineage,
                }),
                None,
            );
            Json(json!({
                "ok": true,
                "sessionId": id,
                "lineage": lineage,
            }))
            .into_response()
        }
        Ok(false) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "ok": false, "error": format!("session `{id}` not found in managed store") })),
        )
            .into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_delete_session(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let safe_sid: String = id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    match state.storage.delete_session_cascade(&id) {
        Ok(true) => {
            if !safe_sid.is_empty() {
                let att_dir = state.config.deck_home.join("attachments").join(&safe_sid);
                let _ = fs::remove_dir_all(att_dir);
            }
            state.event_bus.publish_with_meta(
                "sessions",
                Some(&id),
                json!({ "action": "deleted", "sessionId": id }),
                None,
            );
            Json(json!({
                "ok": true,
                "deleted": true,
                "sessionId": id,
            }))
            .into_response()
        }
        Ok(false) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "ok": false, "error": format!("session `{id}` not found") })),
        )
            .into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ForkSessionBody {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub from_turn_id: Option<String>,
    #[serde(default)]
    pub worktree_path: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub provider_id: Option<String>,
}

pub async fn handle_fork_session(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<ForkSessionBody>,
) -> Response {
    let Some(source) = find_session_by_id(&state, &id).await else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "ok": false, "error": format!("source session `{id}` not found") })),
        )
            .into_response();
    };

    let overrides = state
        .storage
        .get_session_override(&id)
        .ok()
        .flatten()
        .unwrap_or((None, None, None, None, None));

    let source_turns = build_merged_turns(
        &state,
        &id,
        &source.session.client,
        source.file.as_deref(),
    )
    .await;

    let slice_turns: Vec<ChatTurnRecord> = if let Some(ref stop_turn) = body.from_turn_id {
        let stop_trimmed = stop_turn.trim();
        if let Some(pos) = source_turns.iter().position(|t| t.id == stop_trimmed) {
            source_turns.into_iter().take(pos + 1).collect()
        } else {
            source_turns
        }
    } else {
        source_turns
    };

    let new_session_id = format!("sess_{}", &Uuid::new_v4().simple().to_string()[..12]);
    let new_title = body
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("{} (Fork)", source.session.title));
    let new_wt = body
        .worktree_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(source.session.worktree_path.as_deref());
    let model = body
        .model
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(overrides.0.as_deref());
    let provider_id = body
        .provider_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(overrides.2.as_deref());

    let forked = match state.storage.upsert_managed_session(
        &new_session_id,
        &state.config.environment_id,
        &state.config.host_name,
        &source.session.client,
        &new_title,
        &source.session.project_path,
        new_wt,
        SessionPhase::Idle,
        model,
        overrides.1.as_deref(),
        provider_id,
        None,
    ) {
        Ok(s) => s,
        Err(err) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "ok": false, "error": err })),
            )
                .into_response()
        }
    };

    let _ = state.storage.set_session_lineage(
        &new_session_id,
        Some(&id),
        body.from_turn_id.as_deref().map(str::trim).filter(|s| !s.is_empty()),
    );

    let mut copied_turns = 0usize;
    let base_ts = now_ms();
    for (idx, mut turn) in slice_turns.into_iter().enumerate() {
        turn.id = format!("turn_{}", Uuid::new_v4().simple());
        turn.session_id = new_session_id.clone();
        if turn.created_at == 0 {
            turn.created_at = base_ts + idx as u64;
        }
        if state.storage.append_chat_message(&turn).is_ok() {
            copied_turns += 1;
        }
    }

    let source_atts = state.storage.list_session_attachments(&id).unwrap_or_default();
    let mut copied_attachments = 0usize;
    for mut att in source_atts {
        att.id = format!("att_{}", &Uuid::new_v4().simple().to_string()[..12]);
        att.session_id = new_session_id.clone();
        if state.storage.add_session_attachment(&att).is_ok() {
            copied_attachments += 1;
        }
    }

    let lineage = state.storage.get_session_lineage(&new_session_id).ok();
    state.event_bus.publish_with_meta(
        "sessions",
        Some(&new_session_id),
        json!({
            "action": "forked",
            "parentSessionId": id,
            "session": forked,
            "copiedTurns": copied_turns,
            "lineage": lineage,
        }),
        None,
    );

    Json(json!({
        "ok": true,
        "session": forked,
        "parentSessionId": id,
        "copiedTurns": copied_turns,
        "copiedAttachments": copied_attachments,
        "lineage": lineage,
    }))
    .into_response()
}

const MAX_ATTACHMENT_UPLOAD_BYTES: usize = 4 * 1024 * 1024;

fn is_forbidden_attachment_name(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    lower.contains("..")
        || lower == ".env"
        || lower.starts_with(".env.")
        || lower.ends_with(".pem")
        || lower.ends_with(".key")
        || lower.ends_with(".p12")
        || lower.ends_with(".jks")
        || lower.contains("id_rsa")
        || lower.contains("daemon.token")
}

pub async fn handle_list_session_attachments(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    match state.storage.list_session_attachments(&id) {
        Ok(attachments) => Json(json!({
            "ok": true,
            "sessionId": id,
            "attachments": attachments,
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
pub struct AddSessionAttachmentBody {
    pub name: String,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub content_base64: Option<String>,
    #[serde(default)]
    pub mime_type: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
}

pub async fn handle_add_session_attachment(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<AddSessionAttachmentBody>,
) -> Response {
    let raw_name = body.name.trim();
    if raw_name.is_empty() || raw_name.len() > 180 {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "attachment name must be 1..180 chars" })),
        )
            .into_response();
    }
    if is_forbidden_attachment_name(raw_name)
        || body
            .path
            .as_deref()
            .is_some_and(is_forbidden_attachment_name)
    {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({
                "ok": false,
                "code": "SECRET_OR_TRAVERSAL_BLOCKED",
                "error": "Attaching sensitive key/secret files or path traversal is forbidden"
            })),
        )
            .into_response();
    }

    let att_id = format!("att_{}", &Uuid::new_v4().simple().to_string()[..12]);
    let safe_sid: String = id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    let safe_fname: String = Path::new(raw_name)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("file.bin")
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();

    let (stored_path, byte_size) = if let Some(b64) = body
        .content_base64
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let decoded = match BASE64_STANDARD.decode(b64.as_bytes()) {
            Ok(bytes) => bytes,
            Err(err) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "ok": false, "error": format!("invalid contentBase64: {err}") })),
                )
                    .into_response()
            }
        };
        if decoded.len() > MAX_ATTACHMENT_UPLOAD_BYTES {
            return (
                StatusCode::PAYLOAD_TOO_LARGE,
                Json(json!({ "ok": false, "error": "attachment exceeds 4 MiB limit" })),
            )
                .into_response();
        }
        let dir = state
            .config
            .deck_home
            .join("attachments")
            .join(if safe_sid.is_empty() { "common" } else { &safe_sid });
        if let Err(err) = fs::create_dir_all(&dir) {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "ok": false, "error": format!("create attachment dir failed: {err}") })),
            )
                .into_response();
        }
        let dest = dir.join(format!("{att_id}_{safe_fname}"));
        if let Err(err) = fs::write(&dest, &decoded) {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "ok": false, "error": format!("write attachment failed: {err}") })),
            )
                .into_response();
        }
        (dest.to_string_lossy().to_string(), decoded.len() as u64)
    } else if let Some(rel_path) = body.path.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let size = fs::metadata(rel_path).map(|m| m.len()).unwrap_or(0);
        (rel_path.to_string(), size)
    } else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "either `path` or `contentBase64` is required" })),
        )
            .into_response();
    };

    let mime_type = body
        .mime_type
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("application/octet-stream")
        .to_string();
    let kind = body
        .kind
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            if mime_type.starts_with("image/") {
                "image"
            } else if mime_type.starts_with("audio/") {
                "audio"
            } else {
                "file"
            }
        })
        .to_string();

    let rec = SessionAttachmentRecord {
        id: att_id,
        session_id: id.clone(),
        name: raw_name.to_string(),
        path: stored_path,
        kind,
        mime_type,
        byte_size,
        created_at: now_ms(),
    };
    if let Err(err) = state.storage.add_session_attachment(&rec) {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response();
    }
    state.event_bus.publish_with_meta(
        "sessions",
        Some(&id),
        json!({ "action": "attachment-added", "sessionId": id, "attachment": rec }),
        None,
    );
    Json(json!({
        "ok": true,
        "attachment": rec,
    }))
    .into_response()
}

pub async fn handle_delete_session_attachment(
    State(state): State<AppState>,
    AxumPath((id, att_id)): AxumPath<(String, String)>,
) -> Response {
    match state.storage.delete_session_attachment(&id, &att_id) {
        Ok(true) => Json(json!({
            "ok": true,
            "deleted": true,
            "sessionId": id,
            "attachmentId": att_id,
        }))
        .into_response(),
        Ok(false) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "ok": false, "error": "attachment not found" })),
        )
            .into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}
