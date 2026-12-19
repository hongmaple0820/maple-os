//! HTTP endpoints for Stage 3 Ecosystem:
//! - Public OAuth 2.1 + PKCE (`S256`) + RFC 8707 + RFC 7591 endpoints
//! - Protected MCP Federation (`discover`, `mount`, `unmount`, `mounted`, `ui-apps`)
//! - Protected Memloom L0–L3 Bridge (`status`, `recall`, `remember`)
//! - Protected Multi-Platform Compatibility (`esm/inspect`, `dsh-agent-pack`, `manifests`)

use std::collections::HashMap;
use std::path::PathBuf;

use axum::extract::{Query, State};
use axum::http::header::{CONTENT_SECURITY_POLICY, CONTENT_TYPE};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::mcp_gateway::{PermissionLevel, ToolProfile};
use crate::server::{now_ms, AppState};

// ============================================================================
// 1. Public OAuth 2.1 + PKCE + RFC 8707 + RFC 7591 Endpoints
// ============================================================================

fn resolve_origin(headers: &HeaderMap, state: &AppState) -> String {
    let host = headers
        .get("host")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    match host {
        Some(h) => format!("http://{h}"),
        None => format!("http://127.0.0.1:{}", state.config.http_port),
    }
}

pub async fn handle_oauth_protected_resource(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let origin = resolve_origin(&headers, &state);
    Json(json!({
        "resource": format!("{origin}/mcp"),
        "authorization_servers": [origin],
        "bearer_methods_supported": ["header"],
        "scopes_supported": ["mcp:tools", "mcp:read", "mcp:write", "mcp:workflows"],
    }))
}

pub async fn handle_oauth_authorization_server(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let origin = resolve_origin(&headers, &state);
    Json(json!({
        "issuer": origin,
        "authorization_endpoint": format!("{origin}/oauth/authorize"),
        "token_endpoint": format!("{origin}/oauth/token"),
        "registration_endpoint": format!("{origin}/oauth/register"),
        "response_types_supported": ["code"],
        "grant_types_supported": ["authorization_code"],
        "code_challenge_methods_supported": ["S256"],
        "token_endpoint_auth_methods_supported": ["none"],
        "scopes_supported": ["mcp:tools", "mcp:read", "mcp:write", "mcp:workflows"],
    }))
}

#[derive(Deserialize)]
pub struct OAuthRegisterBody {
    pub client_name: String,
    pub redirect_uris: Vec<String>,
}

pub async fn handle_oauth_register(
    State(state): State<AppState>,
    Json(body): Json<OAuthRegisterBody>,
) -> Response {
    match state
        .ecosystem
        .oauth21
        .register_client(&body.client_name, body.redirect_uris)
    {
        Ok(client) => (StatusCode::CREATED, Json(client)).into_response(),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid_client_metadata", "error_description": err })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
pub struct OAuthAuthorizeQuery {
    pub client_id: String,
    pub redirect_uri: String,
    pub response_type: String,
    pub code_challenge: String,
    pub code_challenge_method: String,
    #[serde(default)]
    pub scope: Option<String>,
    #[serde(default)]
    pub state: Option<String>,
    #[serde(default)]
    pub resource: Option<String>,
}

pub async fn handle_oauth_authorize(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<OAuthAuthorizeQuery>,
) -> Response {
    match state.ecosystem.oauth21.create_consent_request(
        &q.client_id,
        &q.redirect_uri,
        &q.response_type,
        &q.code_challenge,
        &q.code_challenge_method,
        q.scope.as_deref(),
        q.state,
        q.resource,
    ) {
        Ok(consent) => {
            let wants_json = headers
                .get("accept")
                .and_then(|v| v.to_str().ok())
                .is_some_and(|a| a.contains("application/json"));
            if wants_json {
                Json(json!({ "ok": true, "consent": consent })).into_response()
            } else {
                let html = format!(
                    "<!doctype html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\"><title>MapleOS OAuth 2.1 Consent</title>\
                    <style>body{{font-family:system-ui,sans-serif;background:#eef2f8;color:#111827;display:grid;place-items:center;min-height:100vh;margin:0}}\
                    .card{{background:rgba(255,255,255,.86);border:1px solid rgba(15,23,42,.12);border-radius:16px;padding:24px;max-width:460px;box-shadow:0 12px 32px rgba(15,23,42,.1)}}\
                    code{{background:rgba(15,23,42,.06);padding:2px 6px;border-radius:6px;font-size:12px}}</style></head>\
                    <body><div class=\"card\"><h2>MapleOS MCP OAuth 2.1 授权确认</h2>\
                    <p>外部客户端 <strong>{}</strong> 请求通过 PKCE (S256) 访问受控 <code>/mcp</code> 网关。</p>\
                    <p>Consent ID: <code>{}</code><br/>Scope: <code>{}</code></p>\
                    <p>请在 MapleOS 驾驶舱或受信任管理端调用 <code>POST /api/oauth/authorize/approve</code> 批准本次授权。</p></div></body></html>",
                    consent.client_name, consent.consent_id, consent.scope
                );
                let mut res = (StatusCode::OK, html).into_response();
                res.headers_mut().insert(
                    CONTENT_TYPE,
                    HeaderValue::from_static("text/html; charset=utf-8"),
                );
                res.headers_mut().insert(
                    CONTENT_SECURITY_POLICY,
                    HeaderValue::from_static("default-src 'none'; style-src 'unsafe-inline'"),
                );
                res
            }
        }
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid_request", "error_description": err })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OAuthApproveBody {
    pub consent_id: String,
    #[serde(default)]
    pub tool_profile: Option<String>,
    #[serde(default)]
    pub max_level: Option<String>,
    #[serde(default)]
    pub active_level: Option<String>,
    #[serde(default)]
    pub allowed_workspaces: Vec<String>,
    #[serde(default)]
    pub ttl_secs: Option<u64>,
}

/// Protected (Host Admin only): approves a pending OAuth 2.1 consent and mints a single-use code.
pub async fn handle_oauth_approve(
    State(state): State<AppState>,
    Json(body): Json<OAuthApproveBody>,
) -> Response {
    let profile = body
        .tool_profile
        .as_deref()
        .and_then(ToolProfile::parse_str)
        .unwrap_or(ToolProfile::Coding);
    let max_level = body
        .max_level
        .as_deref()
        .and_then(PermissionLevel::parse_str)
        .unwrap_or(PermissionLevel::WorkspaceWrite);
    let active_level = body
        .active_level
        .as_deref()
        .and_then(PermissionLevel::parse_str)
        .unwrap_or(max_level);

    match state.ecosystem.oauth21.approve_consent(
        &body.consent_id,
        profile,
        max_level,
        active_level,
        body.allowed_workspaces,
        body.ttl_secs.unwrap_or(86_400),
    ) {
        Ok((code, redirect_uri, oauth_state)) => {
            let sep = if redirect_uri.contains('?') { '&' } else { '?' };
            let redirect_to = match &oauth_state {
                Some(st) => format!("{redirect_uri}{sep}code={code}&state={st}"),
                None => format!("{redirect_uri}{sep}code={code}"),
            };
            Json(json!({
                "ok": true,
                "code": code,
                "redirectUri": redirect_uri,
                "state": oauth_state,
                "redirectTo": redirect_to,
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
pub struct OAuthTokenRequestBody {
    pub grant_type: String,
    pub code: String,
    pub client_id: String,
    pub redirect_uri: String,
    pub code_verifier: String,
    #[serde(default)]
    pub resource: Option<String>,
}

/// Public OAuth 2.1 token endpoint accepting both `application/json` and
/// `application/x-www-form-urlencoded` bodies.
pub async fn handle_oauth_token(
    State(state): State<AppState>,
    headers: HeaderMap,
    raw_body: String,
) -> Response {
    let ct = headers
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();

    let parsed: Result<OAuthTokenRequestBody, String> = if ct.contains("application/json")
        || raw_body.trim_start().starts_with('{')
    {
        serde_json::from_str::<OAuthTokenRequestBody>(&raw_body).map_err(|e| e.to_string())
    } else {
        let mut map = HashMap::<String, String>::new();
        for pair in raw_body.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                let dec = |s: &str| -> String {
                    let plus_sp = s.replace('+', " ");
                    percent_decode(&plus_sp)
                };
                map.insert(dec(k), dec(v));
            }
        }
        Ok(OAuthTokenRequestBody {
            grant_type: map.remove("grant_type").unwrap_or_default(),
            code: map.remove("code").unwrap_or_default(),
            client_id: map.remove("client_id").unwrap_or_default(),
            redirect_uri: map.remove("redirect_uri").unwrap_or_default(),
            code_verifier: map.remove("code_verifier").unwrap_or_default(),
            resource: map.remove("resource").filter(|s| !s.is_empty()),
        })
    };

    let req = match parsed {
        Ok(r) => r,
        Err(err) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "invalid_request", "error_description": err })),
            )
                .into_response();
        }
    };

    if req.grant_type != "authorization_code" {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({
                "error": "unsupported_grant_type",
                "error_description": "Only grant_type=authorization_code is supported"
            })),
        )
            .into_response();
    }

    match state.ecosystem.oauth21.exchange_code(
        &state.storage,
        &req.code,
        &req.client_id,
        &req.redirect_uri,
        &req.code_verifier,
        req.resource.as_deref(),
    ) {
        Ok((tok_resp, gw_client)) => {
            state.event_bus.publish(
                "gateway",
                json!({ "action": "client-created", "client": gw_client, "via": "oauth2.1" }),
            );
            Json(tok_resp).into_response()
        }
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid_grant", "error_description": err })),
        )
            .into_response(),
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((h << 4) | l);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

// ============================================================================
// 2. Protected MCP Federation & SEP-1865 MCP Apps (`ui://`) Endpoints
// ============================================================================

pub async fn handle_federation_discover(State(state): State<AppState>) -> impl IntoResponse {
    let servers = state.ecosystem.federation.discover();
    let mounted = state.ecosystem.federation.list_mounted();
    let ui_resources = state.ecosystem.federation.list_ui_resources();
    Json(json!({
        "at": now_ms(),
        "discoveredCount": servers.len(),
        "mountedCount": mounted.len(),
        "servers": servers,
        "mounted": mounted,
        "uiResources": ui_resources,
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FederationMountBody {
    pub server_id: String,
    #[serde(default)]
    pub prefix: Option<String>,
}

pub async fn handle_federation_mount(
    State(state): State<AppState>,
    Json(body): Json<FederationMountBody>,
) -> Response {
    match state
        .ecosystem
        .federation
        .mount(&body.server_id, body.prefix.as_deref())
        .await
    {
        Ok(summary) => {
            state.event_bus.publish(
                "ecosystem",
                json!({ "action": "federation-mounted", "server": summary }),
            );
            Json(json!({ "ok": true, "mounted": summary })).into_response()
        }
        Err(err) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FederationUnmountBody {
    pub server_id: String,
}

pub async fn handle_federation_unmount(
    State(state): State<AppState>,
    Json(body): Json<FederationUnmountBody>,
) -> impl IntoResponse {
    let removed = state.ecosystem.federation.unmount(&body.server_id);
    Json(json!({ "ok": true, "removed": removed, "serverId": body.server_id }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FederationCallBody {
    pub tool_name: String,
    #[serde(default)]
    pub arguments: Value,
}

pub async fn handle_federation_call(
    State(state): State<AppState>,
    Json(body): Json<FederationCallBody>,
) -> Response {
    match state
        .ecosystem
        .federation
        .call_tool(&body.tool_name, body.arguments)
        .await
    {
        Ok(result) => Json(json!({ "ok": true, "result": result })).into_response(),
        Err(err) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiAppReadQuery {
    pub uri: String,
}

pub async fn handle_list_ui_apps(State(state): State<AppState>) -> impl IntoResponse {
    let apps = state.ecosystem.federation.list_ui_resources();
    Json(json!({
        "at": now_ms(),
        "count": apps.len(),
        "apps": apps,
    }))
}

pub async fn handle_read_ui_app(
    State(state): State<AppState>,
    Query(q): Query<UiAppReadQuery>,
) -> Response {
    match state.ecosystem.federation.read_ui_resource(&q.uri).await {
        Ok((mime_type, html)) => Json(json!({
            "ok": true,
            "uri": q.uri,
            "mimeType": mime_type,
            "html": html,
        }))
        .into_response(),
        Err(err) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

// ============================================================================
// 3. Protected Memloom L0–L3 Tiered Memory Bridge Endpoints
// ============================================================================

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MemloomStatusQuery {
    #[serde(default)]
    pub workspace: Option<String>,
}

pub async fn handle_memloom_status(
    State(state): State<AppState>,
    Query(q): Query<MemloomStatusQuery>,
) -> impl IntoResponse {
    let ws = q
        .workspace
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let report = state.ecosystem.memloom.status(ws.as_deref());
    Json(json!({ "at": now_ms(), "memloom": report }))
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MemloomRecallQuery {
    #[serde(default)]
    pub q: String,
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub max_bytes: Option<usize>,
}

pub async fn handle_memloom_recall(
    State(state): State<AppState>,
    Query(q): Query<MemloomRecallQuery>,
) -> impl IntoResponse {
    let items = state.ecosystem.memloom.recall(
        &q.q,
        q.limit.unwrap_or(12),
        q.max_bytes.unwrap_or(8192),
    );
    Json(json!({
        "at": now_ms(),
        "count": items.len(),
        "items": items,
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemloomRememberBody {
    pub content: String,
    #[serde(default)]
    pub target: Option<String>,
    #[serde(default)]
    pub importance: Option<String>,
    #[serde(default)]
    pub pinned: bool,
}

pub async fn handle_memloom_remember(
    State(state): State<AppState>,
    Json(body): Json<MemloomRememberBody>,
) -> Response {
    match state.ecosystem.memloom.remember(
        &body.content,
        body.target.as_deref().unwrap_or("memory"),
        body.importance.as_deref().unwrap_or("high"),
        body.pinned,
    ) {
        Ok(entry) => Json(json!({ "ok": true, "entry": entry })).into_response(),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

// ============================================================================
// 4. Protected Compatibility Bridge Endpoints (ESM / dsh-agent-pack / Hooks)
// ============================================================================

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InspectDirBody {
    pub path: String,
}

pub async fn handle_compat_inspect_esm(
    State(state): State<AppState>,
    Json(body): Json<InspectDirBody>,
) -> Response {
    match state
        .ecosystem
        .compat
        .inspect_esm_plugin(&PathBuf::from(body.path.trim()))
        .await
    {
        Ok(inspection) => Json(json!({ "ok": true, "inspection": inspection })).into_response(),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DshProbeQuery {
    #[serde(default)]
    pub repo_path: Option<String>,
}

pub async fn handle_compat_probe_dsh(
    State(state): State<AppState>,
    Query(q): Query<DshProbeQuery>,
) -> impl IntoResponse {
    let hint = q
        .repo_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let status = state
        .ecosystem
        .compat
        .probe_dsh_agent_pack(hint.as_deref())
        .await;
    Json(json!({ "at": now_ms(), "dshAgentPack": status }))
}

pub async fn handle_compat_list_manifests(State(state): State<AppState>) -> impl IntoResponse {
    let manifests = state.ecosystem.compat.list_loaded_manifests();
    Json(json!({
        "at": now_ms(),
        "count": manifests.len(),
        "manifests": manifests,
    }))
}

pub async fn handle_compat_load_manifest(
    State(state): State<AppState>,
    Json(body): Json<InspectDirBody>,
) -> Response {
    match state
        .ecosystem
        .compat
        .load_external_manifest(&PathBuf::from(body.path.trim()))
    {
        Ok(manifest) => Json(json!({ "ok": true, "manifest": manifest })).into_response(),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}
