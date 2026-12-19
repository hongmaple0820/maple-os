use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use magpie_contracts::approvals::{DecisionChannel, DecisionRequest};
use magpie_contracts::honesty::SessionPhase;
use magpie_usage::quotas::read_provider_quotas;
use magpie_wearable::{
    build_compact_frame, build_tier1_notification, parse_wearable_quick_reply,
    tier_capabilities_summary,
};
use serde::Deserialize;
use serde_json::json;

use crate::server::{
    execute_decision, get_cached_or_fresh_sessions_with_remote, now_ms, sync_channel_asks,
    AppState,
};

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PairQrBody {
    #[serde(default)]
    pub ttl_secs: Option<u64>,
    #[serde(default)]
    pub include_loopback: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairUriBody {
    pub uri: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WearableDecideBody {
    pub ask_id: String,
    pub fence_token: u64,
    pub reply_text: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceTaskDispatchBody {
    pub action: String,
    #[serde(default)]
    pub params: serde_json::Value,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
}

pub const ALLOWED_DEVICE_TASK_ACTIONS: &[&str] = &[
    "capture_ui_tree",
    "list_apps",
    "get_notifications",
    "launch_app",
    "open_deeplink",
    "execute_action",
    "read_clipboard",
    "write_clipboard",
];

pub fn is_allowed_device_task_action(action: &str) -> bool {
    ALLOWED_DEVICE_TASK_ACTIONS
        .iter()
        .any(|allowed| allowed.eq_ignore_ascii_case(action.trim()))
}

pub async fn handle_mesh_status(State(state): State<AppState>) -> impl IntoResponse {
    let discovery = state.mesh.discovery_report(false);
    let peers = state.mesh.list_peer_statuses();
    let relay_host = state.mesh.relay_host_status();
    Json(json!({
        "at": now_ms(),
        "environmentId": state.mesh.identity.environment_id,
        "hostLabel": state.mesh.host_label,
        "publicKeyHex": state.mesh.identity.public_key_hex,
        "tlsPinSha256": state.mesh.identity.tls_pin_sha256,
        "meshPort": state.mesh.mesh_port,
        "discovery": discovery,
        "peers": peers,
        "relayHost": relay_host,
    }))
}

pub async fn handle_mesh_pair_qr(
    State(state): State<AppState>,
    body: Option<Json<PairQrBody>>,
) -> impl IntoResponse {
    let opts = body.map(|b| b.0).unwrap_or_default();
    let ttl = opts.ttl_secs.unwrap_or(300);
    let include_loopback = opts.include_loopback.unwrap_or(false);
    match state.mesh.generate_pairing_bundle(ttl, include_loopback) {
        Ok(bundle) => Json(json!({
            "ok": true,
            "uri": bundle.uri,
            "qrSvg": bundle.qr_svg,
            "payload": bundle.payload,
        }))
        .into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_mesh_pair(
    State(state): State<AppState>,
    Json(body): Json<PairUriBody>,
) -> impl IntoResponse {
    match state.mesh.pair_with_uri(&body.uri).await {
        Ok(status) => {
            let _ = state.storage.upsert_mesh_peer(&status.peer);
            state.event_bus.publish(
                "mesh",
                json!({ "action": "paired", "environmentId": status.peer.environment_id }),
            );
            Json(json!({ "ok": true, "peer": status })).into_response()
        }
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_mesh_delete_peer(
    State(state): State<AppState>,
    AxumPath(env_id): AxumPath<String>,
) -> impl IntoResponse {
    state.mesh.remove_peer(&env_id);
    let _ = state.storage.delete_mesh_peer(&env_id);
    state
        .event_bus
        .publish("mesh", json!({ "action": "unpaired", "environmentId": env_id }));
    Json(json!({ "ok": true }))
}

pub async fn handle_mesh_dispatch_device_task(
    State(state): State<AppState>,
    AxumPath(env_id): AxumPath<String>,
    Json(body): Json<DeviceTaskDispatchBody>,
) -> impl IntoResponse {
    let action = body.action.trim().to_ascii_lowercase();
    if !is_allowed_device_task_action(&action) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({
                "ok": false,
                "code": "INVALID_DEVICE_ACTION",
                "error": format!(
                    "Unsupported device task action `{}`. Allowed: {}",
                    body.action,
                    ALLOWED_DEVICE_TASK_ACTIONS.join(", ")
                ),
            })),
        )
            .into_response();
    }

    let summary = body
        .summary
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("Controlled device task `{action}` from {}", state.config.host_name));
    let timeout_ms = body.timeout_ms.unwrap_or(30_000).clamp(1_000, 120_000);
    let params = if body.params.is_object() {
        body.params
    } else {
        json!({})
    };

    match state
        .mesh
        .dispatch_device_task(&env_id, action.clone(), params, summary, timeout_ms)
        .await
    {
        Ok(outcome) => {
            state.event_bus.publish_with_meta(
                "mesh",
                Some(&env_id),
                json!({
                    "action": "device-task-completed",
                    "environmentId": env_id,
                    "taskAction": action,
                    "outcome": outcome,
                }),
                None,
            );
            Json(json!({
                "ok": outcome.ok,
                "outcome": outcome,
            }))
            .into_response()
        }
        Err(err) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({
                "ok": false,
                "code": "DEVICE_TASK_TRANSPORT_ERROR",
                "error": err,
            })),
        )
            .into_response(),
    }
}

pub async fn handle_mesh_list_outbox(State(state): State<AppState>) -> impl IntoResponse {
    let items = state.mesh.outbox().list();
    Json(json!({
        "at": now_ms(),
        "items": items,
    }))
}

pub async fn handle_mesh_delete_outbox(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> impl IntoResponse {
    match state.mesh.outbox().remove(&id) {
        Ok(removed) => {
            state.event_bus.publish_with_meta(
                "mesh",
                Some(&id),
                json!({ "action": "outbox-removed", "id": id, "removed": removed }),
                None,
            );
            Json(json!({ "ok": true, "removed": removed })).into_response()
        }
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_wearable_frame(State(state): State<AppState>) -> impl IntoResponse {
    sync_channel_asks(&state);
    let now = now_ms();
    let sessions = get_cached_or_fresh_sessions_with_remote(&state, false).await;
    let busy = sessions
        .iter()
        .filter(|s| matches!(s.session.phase, SessionPhase::Running | SessionPhase::Waiting))
        .count()
        .min(u16::MAX as usize) as u16;

    let quotas = read_provider_quotas(&state.config.agents_home, now as i64);
    let q_min_known: Option<u8> = quotas
        .providers
        .iter()
        .flat_map(|p| p.windows.iter())
        .filter_map(|w| {
            let used = w.percent?;
            if used.is_finite() {
                Some((100.0 - used).clamp(0.0, 100.0).round() as u8)
            } else {
                None
            }
        })
        .min();
    // 255 marks honest unknown quota percentage in compact binary/512B frame without fabricating 0%
    let q_min_wire = q_min_known.unwrap_or(255);

    let mut asks = state.storage.list_pending_asks().unwrap_or_default();
    for r_ask in state.mesh.aggregated_remote_asks() {
        if !asks.iter().any(|a| a.ask_id == r_ask.ask_id) {
            asks.push(r_ask);
        }
    }
    let top = asks.first();
    let top_tuple = top.map(|a| (a, state.config.host_name.as_str(), a.tool_name.as_str()));
    let frame_res = build_compact_frame(now / 1000, busy, q_min_wire, top_tuple);
    let tier1_notifications: Vec<_> = asks
        .iter()
        .take(5)
        .map(|a| build_tier1_notification(a, &state.config.host_name, &a.tool_name))
        .collect();

    match frame_res {
        Ok((frame, frame_json)) => Json(json!({
            "at": now,
            "qMinKnown": q_min_known,
            "bytes": frame_json.len(),
            "frameJson": frame_json,
            "frame": frame,
            "tier1Notifications": tier1_notifications,
            "capabilities": tier_capabilities_summary(),
        }))
        .into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_wearable_decide(
    State(state): State<AppState>,
    Json(body): Json<WearableDecideBody>,
) -> impl IntoResponse {
    sync_channel_asks(&state);
    let ask_opt = state
        .storage
        .get_ask(&body.ask_id)
        .ok()
        .flatten()
        .or_else(|| {
            state
                .mesh
                .aggregated_remote_asks()
                .into_iter()
                .find(|a| a.ask_id == body.ask_id)
        });
    let Some(ask) = ask_opt else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({
                "ok": false,
                "code": "ASK_NOT_FOUND",
                "error": format!("approval ask `{}` not found", body.ask_id),
            })),
        )
            .into_response();
    };

    match parse_wearable_quick_reply(&body.reply_text, &ask) {
        Ok(action) => {
            let req = DecisionRequest {
                ask_id: body.ask_id,
                fence_token: body.fence_token,
                action,
                channel: DecisionChannel::Wearable,
                answer_text: None,
                biometric_verified: false,
            };
            execute_decision(&state, &req).await
        }
        Err(err) => {
            let status = StatusCode::from_u16(err.http_status())
                .unwrap_or(StatusCode::BAD_REQUEST);
            (
                status,
                Json(json!({
                    "ok": false,
                    "code": err.error_code(),
                    "error": err.to_string(),
                })),
            )
                .into_response()
        }
    }
}
