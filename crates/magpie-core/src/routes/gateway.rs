use std::path::PathBuf;

use axum::extract::{Extension, Path as AxumPath, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::gateway_skills::{
    builtin_maple_skills, default_external_skill_roots, find_maple_skill,
    install_maple_skills_to_roots,
};
use crate::mcp_gateway::{
    build_gateway_status, generate_scoped_gateway_token, invoke_gateway_tool,
    invoke_gateway_tool_for_principal, list_gateway_tools, list_gateway_tools_for_principal,
    load_gateway_policy, save_gateway_policy, GatewayPolicyUpdate, GatewayToolCallRequest,
    PermissionLevel, ResolvedMcpPrincipal, ToolProfile, MCP_PROTOCOL_VERSION,
};
use crate::server::{now_ms, AppState};
use crate::storage::GatewayClientRecord;

const MCP_SESSION_HEADER: &str = "mcp-session-id";

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct GatewayToolsQuery {
    #[serde(default)]
    pub include_blocked: bool,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct GatewayInvocationsQuery {
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub limit: Option<usize>,
}

pub async fn handle_gateway_status(State(state): State<AppState>) -> impl IntoResponse {
    Json(build_gateway_status(&state).await)
}

pub async fn handle_get_gateway_policy(State(state): State<AppState>) -> impl IntoResponse {
    let policy = load_gateway_policy(&state.storage);
    Json(json!({
        "at": now_ms(),
        "policy": policy,
    }))
}

pub async fn handle_save_gateway_policy(
    State(state): State<AppState>,
    Json(body): Json<GatewayPolicyUpdate>,
) -> Response {
    match save_gateway_policy(&state.storage, body) {
        Ok(policy) => {
            state.event_bus.publish(
                "gateway",
                json!({ "action": "policy-updated", "policy": policy }),
            );
            Json(json!({ "ok": true, "policy": policy })).into_response()
        }
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_gateway_tools(
    State(state): State<AppState>,
    Query(q): Query<GatewayToolsQuery>,
) -> impl IntoResponse {
    let policy = load_gateway_policy(&state.storage);
    let tools = list_gateway_tools(&policy, q.include_blocked);
    Json(json!({
        "at": now_ms(),
        "activeLevel": policy.active_level,
        "maxLevel": policy.max_level,
        "count": tools.len(),
        "tools": tools,
    }))
}

pub async fn handle_gateway_call(
    State(state): State<AppState>,
    Json(body): Json<GatewayToolCallRequest>,
) -> Response {
    match invoke_gateway_tool(&state, body).await {
        Ok(outcome) => Json(outcome).into_response(),
        Err(err) => (
            err.status,
            Json(json!({
                "ok": false,
                "code": err.code,
                "error": err.message,
            })),
        )
            .into_response(),
    }
}

pub async fn handle_list_gateway_invocations(
    State(state): State<AppState>,
    Query(q): Query<GatewayInvocationsQuery>,
) -> Response {
    match state
        .storage
        .list_gateway_tool_invocations(q.session_id.as_deref(), q.limit.unwrap_or(50))
    {
        Ok(invocations) => Json(json!({
            "at": now_ms(),
            "invocations": invocations,
        }))
        .into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_get_gateway_invocation(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    match state.storage.get_gateway_tool_invocation(&id) {
        Ok(Some(invocation)) => Json(json!({
            "ok": true,
            "invocation": invocation,
        }))
        .into_response(),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "ok": false, "error": format!("gateway invocation `{id}` not found") })),
        )
            .into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_list_gateway_skills(State(state): State<AppState>) -> impl IntoResponse {
    let skills: Vec<_> = builtin_maple_skills(&state.config.host_name, state.config.http_port)
        .into_iter()
        .map(|d| d.meta)
        .collect();
    let default_targets: Vec<String> = default_external_skill_roots(&state.config.agents_home)
        .into_iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect();
    Json(json!({
        "at": now_ms(),
        "count": skills.len(),
        "mcpEndpoint": format!("http://127.0.0.1:{}/mcp", state.config.http_port),
        "defaultTargetDirs": default_targets,
        "skills": skills,
    }))
}

pub async fn handle_get_gateway_skill(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    match find_maple_skill(&id, &state.config.host_name, state.config.http_port) {
        Some(doc) => Json(json!({
            "ok": true,
            "skill": doc,
        }))
        .into_response(),
        None => (
            StatusCode::NOT_FOUND,
            Json(json!({ "ok": false, "error": format!("MapleOS skill `{id}` not found") })),
        )
            .into_response(),
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct InstallGatewaySkillsBody {
    #[serde(default)]
    pub target_dirs: Vec<String>,
    #[serde(default)]
    pub skill_ids: Vec<String>,
}

pub async fn handle_install_gateway_skills(
    State(state): State<AppState>,
    Json(body): Json<InstallGatewaySkillsBody>,
) -> Response {
    let targets: Vec<PathBuf> = if body.target_dirs.is_empty() {
        default_external_skill_roots(&state.config.agents_home)
    } else {
        body.target_dirs
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .collect()
    };
    let skill_filter = (!body.skill_ids.is_empty()).then_some(body.skill_ids.as_slice());

    match install_maple_skills_to_roots(
        &state.config.host_name,
        state.config.http_port,
        &targets,
        skill_filter,
    ) {
        Ok(installed) => {
            state.event_bus.publish(
                "gateway",
                json!({ "action": "skills-installed", "count": installed.len() }),
            );
            Json(json!({
                "ok": true,
                "count": installed.len(),
                "installed": installed,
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

fn jsonrpc_ok(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result,
    })
}

fn jsonrpc_err(id: Value, code: i64, message: impl Into<String>) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message.into(),
        },
    })
}

/// Native Streamable HTTP MCP endpoint (`POST /mcp`, JSON-RPC 2.0).
pub async fn handle_mcp_post(
    State(state): State<AppState>,
    principal_ext: Option<Extension<ResolvedMcpPrincipal>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let principal = principal_ext
        .map(|Extension(p)| p)
        .unwrap_or(ResolvedMcpPrincipal::HostAdmin);
    let host_policy = load_gateway_policy(&state.storage);
    let policy = principal.effective_policy(&host_policy);
    if !policy.enabled {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(jsonrpc_err(
                body.get("id").cloned().unwrap_or(Value::Null),
                -32000,
                "MapleOS MCP Gateway is disabled",
            )),
        )
            .into_response();
    }

    let method = body
        .get("method")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    let id = body.get("id").cloned().unwrap_or(Value::Null);
    let params = body.get("params").cloned().unwrap_or_else(|| json!({}));

    let incoming_sid = headers
        .get(MCP_SESSION_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    if method == "initialize" {
        let client_name = params
            .get("clientInfo")
            .and_then(|v| v.get("name"))
            .and_then(|v| v.as_str())
            .unwrap_or("external-mcp-client")
            .to_string();
        let requested_proto = params
            .get("protocolVersion")
            .and_then(|v| v.as_str())
            .unwrap_or(MCP_PROTOCOL_VERSION)
            .to_string();
        let sess = state
            .mcp_gateway
            .create_session(client_name, requested_proto);
        let instructions = format!(
            "MapleOS Native MCP Gateway (host: {}, activeLevel: {}, maxLevel: {}). Write/execute tools require monotonic human approval via Desktop HUD or paired Mobile client; poll maple_get_invocation when status is awaiting_approval.",
            state.config.host_name,
            policy.active_level.as_str(),
            policy.max_level.as_str(),
        );
        let mut res = Json(jsonrpc_ok(
            id,
            json!({
                "protocolVersion": MCP_PROTOCOL_VERSION,
                "capabilities": {
                    "tools": { "listChanged": true },
                    "resources": { "listChanged": true }
                },
                "serverInfo": {
                    "name": "maple-os-gateway",
                    "version": env!("CARGO_PKG_VERSION"),
                },
                "instructions": instructions,
            }),
        ))
        .into_response();
        if let Ok(hv) = HeaderValue::from_str(&sess.session_id) {
            res.headers_mut().insert(MCP_SESSION_HEADER, hv);
        }
        return res;
    }

    if method == "notifications/initialized" || method.starts_with("notifications/") {
        if let Some(sid) = incoming_sid.as_deref() {
            let _ = state.mcp_gateway.touch_session(sid);
        }
        return StatusCode::ACCEPTED.into_response();
    }

    let session_client = incoming_sid
        .as_deref()
        .and_then(|sid| state.mcp_gateway.touch_session(sid))
        .map(|s| s.client_name);

    match method {
        "ping" => Json(jsonrpc_ok(id, json!({}))).into_response(),
        "tools/list" => {
            let mut tools: Vec<Value> = list_gateway_tools_for_principal(&host_policy, &principal, false)
                .into_iter()
                .map(|t| {
                    json!({
                        "name": t.name,
                        "description": t.description,
                        "inputSchema": t.input_schema,
                        "annotations": {
                            "readOnlyHint": t.required_level == crate::mcp_gateway::PermissionLevel::Readonly,
                            "destructiveHint": t.risk_level.is_high_risk(),
                            "requiredLevel": t.required_level,
                            "requiresApproval": t.requires_approval,
                        }
                    })
                })
                .collect();

            // Merge dynamically mounted federated stdio MCP tools (`fed_<server>_<tool>`)
            let allow_federated = match &principal {
                ResolvedMcpPrincipal::HostAdmin => true,
                ResolvedMcpPrincipal::ScopedClient(rec) => matches!(
                    ToolProfile::parse_str(&rec.tool_profile).unwrap_or(ToolProfile::Core),
                    ToolProfile::All | ToolProfile::Coding | ToolProfile::Ops
                ),
            };
            if allow_federated {
                let disabled_set: Vec<String> = match &principal {
                    ResolvedMcpPrincipal::HostAdmin => Vec::new(),
                    ResolvedMcpPrincipal::ScopedClient(rec) => rec.disabled_tools.clone(),
                };
                for ft in state.ecosystem.federation.list_federated_tools() {
                    if disabled_set.iter().any(|d| d == &ft.full_name) {
                        continue;
                    }
                    tools.push(json!({
                        "name": ft.full_name,
                        "description": ft.description,
                        "inputSchema": ft.input_schema,
                        "annotations": {
                            "federatedServer": ft.server_id,
                            "readOnlyHint": false,
                        }
                    }));
                }
            }

            let mut res = Json(jsonrpc_ok(id, json!({ "tools": tools }))).into_response();
            if let Some(sid) = incoming_sid.as_deref() {
                if let Ok(hv) = HeaderValue::from_str(sid) {
                    res.headers_mut().insert(MCP_SESSION_HEADER, hv);
                }
            }
            res
        }
        "resources/list" => {
            let resources: Vec<Value> = state
                .ecosystem
                .federation
                .list_ui_resources()
                .into_iter()
                .map(|r| {
                    json!({
                        "uri": r.uri,
                        "name": r.name,
                        "description": r.description,
                        "mimeType": r.mime_type,
                        "_meta": { "serverId": r.server_id }
                    })
                })
                .collect();
            Json(jsonrpc_ok(id, json!({ "resources": resources }))).into_response()
        }
        "resources/read" => {
            let uri = params
                .get("uri")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            let payload = match state.ecosystem.federation.read_ui_resource(uri).await {
                Ok((mime, html)) => jsonrpc_ok(
                    id,
                    json!({
                        "contents": [{
                            "uri": uri,
                            "mimeType": mime,
                            "text": html
                        }]
                    }),
                ),
                Err(err) => jsonrpc_err(id, -32004, err),
            };
            Json(payload).into_response()
        }
        "tools/call" => {
            let tool_name = params
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let arguments = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));

            // Route federated `fed_*` tools directly to mounted stdio MCP backends
            if state.ecosystem.federation.has_tool(&tool_name) {
                let blocked_by_client = match &principal {
                    ResolvedMcpPrincipal::HostAdmin => false,
                    ResolvedMcpPrincipal::ScopedClient(rec) => {
                        rec.disabled_tools.iter().any(|d| d == &tool_name)
                            || !matches!(
                                ToolProfile::parse_str(&rec.tool_profile).unwrap_or(ToolProfile::Core),
                                ToolProfile::All | ToolProfile::Coding | ToolProfile::Ops
                            )
                    }
                };
                let payload = if blocked_by_client {
                    jsonrpc_ok(
                        id,
                        json!({
                            "content": [{ "type": "text", "text": format!("TOOL_PROFILE_DENIED: `{tool_name}` is blocked for this scoped client") }],
                            "isError": true
                        }),
                    )
                } else {
                    match state.ecosystem.federation.call_tool(&tool_name, arguments).await {
                        Ok(res_val) => jsonrpc_ok(id, res_val),
                        Err(err) => jsonrpc_ok(
                            id,
                            json!({
                                "content": [{ "type": "text", "text": format!("FEDERATION_CALL_FAILED: {err}") }],
                                "isError": true
                            }),
                        ),
                    }
                };
                return Json(payload).into_response();
            }
            let session_id = arguments
                .get("_sessionId")
                .and_then(|v| v.as_str())
                .map(str::to_string);
            let call_req = GatewayToolCallRequest {
                tool_name,
                arguments,
                session_id,
                client_id: principal
                    .client_id_label()
                    .or(session_client)
                    .or_else(|| Some("mcp-client".to_string())),
                summary: None,
                force_approval: false,
            };

            let payload = match invoke_gateway_tool_for_principal(&state, call_req, &principal).await {
                Ok(outcome) => {
                    let text = if outcome.requires_approval {
                        serde_json::to_string_pretty(&json!({
                            "status": "awaiting_approval",
                            "invocationId": outcome.invocation.id,
                            "askId": outcome.ask.as_ref().map(|a| &a.ask_id),
                            "fenceToken": outcome.ask.as_ref().map(|a| a.fence_token),
                            "riskLevel": outcome.invocation.risk_level,
                            "message": "Action requires human approval via MapleOS HUD or paired Mobile client. Poll maple_get_invocation with invocationId.",
                        }))
                        .unwrap_or_default()
                    } else {
                        outcome
                            .invocation
                            .result_text
                            .clone()
                            .or_else(|| outcome.invocation.error_text.clone())
                            .unwrap_or_default()
                    };
                    jsonrpc_ok(
                        id,
                        json!({
                            "content": [{ "type": "text", "text": text }],
                            "isError": !outcome.ok,
                            "structuredContent": outcome,
                        }),
                    )
                }
                Err(err) => jsonrpc_ok(
                    id,
                    json!({
                        "content": [{
                            "type": "text",
                            "text": format!("{}: {}", err.code, err.message),
                        }],
                        "isError": true,
                        "structuredContent": {
                            "ok": false,
                            "code": err.code,
                            "error": err.message,
                        }
                    }),
                ),
            };

            let mut res = Json(payload).into_response();
            if let Some(sid) = incoming_sid.as_deref() {
                if let Ok(hv) = HeaderValue::from_str(sid) {
                    res.headers_mut().insert(MCP_SESSION_HEADER, hv);
                }
            }
            res
        }
        other => (
            StatusCode::OK,
            Json(jsonrpc_err(id, -32601, format!("Method not found: {other}"))),
        )
            .into_response(),
    }
}

pub async fn handle_mcp_delete(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if let Some(sid) = headers
        .get(MCP_SESSION_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let removed = state.mcp_gateway.remove_session(sid);
        return Json(json!({ "ok": true, "removed": removed })).into_response();
    }
    (
        StatusCode::BAD_REQUEST,
        Json(json!({ "ok": false, "error": "Missing Mcp-Session-Id header" })),
    )
        .into_response()
}

// --- MVP-3: External Agent Scoped MCP Gateway Client Management ---

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateGatewayClientBody {
    pub name: String,
    #[serde(default)]
    pub max_level: Option<String>,
    #[serde(default)]
    pub active_level: Option<String>,
    #[serde(default)]
    pub tool_profile: Option<String>,
    #[serde(default)]
    pub allowed_workspaces: Vec<String>,
    #[serde(default)]
    pub disabled_tools: Vec<String>,
    #[serde(default)]
    pub ttl_secs: Option<u64>,
    #[serde(default)]
    pub expires_at: Option<u64>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct UpdateGatewayClientBody {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub max_level: Option<String>,
    #[serde(default)]
    pub active_level: Option<String>,
    #[serde(default)]
    pub tool_profile: Option<String>,
    #[serde(default)]
    pub allowed_workspaces: Option<Vec<String>>,
    #[serde(default)]
    pub disabled_tools: Option<Vec<String>>,
    #[serde(default)]
    pub revoked: Option<bool>,
    #[serde(default)]
    pub expires_at: Option<u64>,
}

pub async fn handle_list_gateway_clients(State(state): State<AppState>) -> Response {
    match state.storage.list_gateway_clients() {
        Ok(clients) => Json(json!({
            "at": now_ms(),
            "count": clients.len(),
            "clients": clients,
        }))
        .into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_create_gateway_client(
    State(state): State<AppState>,
    Json(body): Json<CreateGatewayClientBody>,
) -> Response {
    let name = body.name.trim().to_string();
    if name.is_empty() || name.len() > 80 {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "client name must be 1..=80 chars" })),
        )
            .into_response();
    }
    let max_level = match body.max_level.as_deref() {
        Some(raw) => match PermissionLevel::parse_str(raw) {
            Some(l) => l,
            None => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "ok": false, "error": format!("invalid maxLevel `{raw}`") })),
                )
                    .into_response()
            }
        },
        None => PermissionLevel::WorkspaceWrite,
    };
    let active_level = match body.active_level.as_deref() {
        Some(raw) => match PermissionLevel::parse_str(raw) {
            Some(l) => l.clamp(max_level),
            None => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "ok": false, "error": format!("invalid activeLevel `{raw}`") })),
                )
                    .into_response()
            }
        },
        None => PermissionLevel::Readonly.clamp(max_level),
    };
    let tool_profile = match body.tool_profile.as_deref() {
        Some(raw) => match ToolProfile::parse_str(raw) {
            Some(p) => p,
            None => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "ok": false, "error": format!("invalid toolProfile `{raw}`") })),
                )
                    .into_response()
            }
        },
        None => ToolProfile::Core,
    };

    let now = now_ms();
    let expires_at = body.expires_at.or_else(|| {
        body.ttl_secs
            .filter(|s| *s > 0)
            .map(|s| now.saturating_add(s.saturating_mul(1000)))
    });
    let (raw_token, token_hash, token_prefix) = generate_scoped_gateway_token();
    let rec = GatewayClientRecord {
        client_id: format!("gwc_{}", &Uuid::new_v4().simple().to_string()[..12]),
        name,
        token_prefix,
        max_level: max_level.as_str().to_string(),
        active_level: active_level.as_str().to_string(),
        tool_profile: tool_profile.as_str().to_string(),
        allowed_workspaces: body
            .allowed_workspaces
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect(),
        disabled_tools: body
            .disabled_tools
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect(),
        revoked: false,
        expires_at,
        last_used_at: None,
        request_count: 0,
        created_at: now,
        updated_at: now,
    };

    match state.storage.create_gateway_client(&rec, &token_hash) {
        Ok(()) => {
            state.event_bus.publish_with_meta(
                "gateway",
                Some(&rec.client_id),
                json!({ "action": "client-created", "client": rec }),
                None,
            );
            Json(json!({
                "ok": true,
                "client": rec,
                "bearerToken": raw_token,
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

pub async fn handle_update_gateway_client(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<UpdateGatewayClientBody>,
) -> Response {
    let mut rec = match state.storage.get_gateway_client(&id) {
        Ok(Some(c)) => c,
        Ok(None) => {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "ok": false, "error": format!("gateway client `{id}` not found") })),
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

    if let Some(n) = body.name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        rec.name = n.to_string();
    }
    let mut max_lvl =
        PermissionLevel::parse_str(&rec.max_level).unwrap_or(PermissionLevel::WorkspaceWrite);
    let mut act_lvl =
        PermissionLevel::parse_str(&rec.active_level).unwrap_or(PermissionLevel::Readonly);
    if let Some(ref raw) = body.max_level {
        let Some(parsed) = PermissionLevel::parse_str(raw) else {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": format!("invalid maxLevel `{raw}`") })),
            )
                .into_response();
        };
        max_lvl = parsed;
    }
    if let Some(ref raw) = body.active_level {
        let Some(parsed) = PermissionLevel::parse_str(raw) else {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": format!("invalid activeLevel `{raw}`") })),
            )
                .into_response();
        };
        act_lvl = parsed;
    }
    act_lvl = act_lvl.clamp(max_lvl);
    rec.max_level = max_lvl.as_str().to_string();
    rec.active_level = act_lvl.as_str().to_string();

    if let Some(ref raw_prof) = body.tool_profile {
        let Some(parsed) = ToolProfile::parse_str(raw_prof) else {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": format!("invalid toolProfile `{raw_prof}`") })),
            )
                .into_response();
        };
        rec.tool_profile = parsed.as_str().to_string();
    }
    if let Some(ws) = body.allowed_workspaces {
        rec.allowed_workspaces = ws
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
    }
    if let Some(dt) = body.disabled_tools {
        rec.disabled_tools = dt
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
    }
    if let Some(rev) = body.revoked {
        rec.revoked = rev;
    }
    if let Some(exp) = body.expires_at {
        rec.expires_at = Some(exp);
    }
    rec.updated_at = now_ms();

    match state.storage.update_gateway_client(&rec) {
        Ok(true) => {
            state.event_bus.publish_with_meta(
                "gateway",
                Some(&rec.client_id),
                json!({ "action": "client-updated", "client": rec }),
                None,
            );
            Json(json!({ "ok": true, "client": rec })).into_response()
        }
        Ok(false) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "ok": false, "error": format!("gateway client `{id}` not found") })),
        )
            .into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_rotate_gateway_client_token(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let (raw_token, token_hash, token_prefix) = generate_scoped_gateway_token();
    match state
        .storage
        .rotate_gateway_client_token(&id, &token_hash, &token_prefix)
    {
        Ok(true) => {
            let client = state.storage.get_gateway_client(&id).ok().flatten();
            state.event_bus.publish_with_meta(
                "gateway",
                Some(&id),
                json!({ "action": "client-rotated", "clientId": id, "client": client }),
                None,
            );
            Json(json!({
                "ok": true,
                "client": client,
                "bearerToken": raw_token,
            }))
            .into_response()
        }
        Ok(false) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "ok": false, "error": format!("gateway client `{id}` not found") })),
        )
            .into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_delete_gateway_client(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    match state.storage.delete_gateway_client(&id) {
        Ok(deleted) => {
            state.event_bus.publish_with_meta(
                "gateway",
                Some(&id),
                json!({ "action": "client-deleted", "clientId": id, "deleted": deleted }),
                None,
            );
            Json(json!({ "ok": true, "deleted": deleted, "clientId": id })).into_response()
        }
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}
