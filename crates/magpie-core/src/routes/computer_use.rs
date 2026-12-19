//! HTTP endpoints for Stage 4 Safe Computer-Use Engine (`/api/computer-use/*`).

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;

use crate::computer_use::{ComputerAction, ComputerUseMode};
use crate::server::{now_ms, AppState};

pub async fn handle_computer_use_status(State(state): State<AppState>) -> impl IntoResponse {
    Json(json!({
        "at": now_ms(),
        "computerUse": state.computer_use.status(),
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetModeBody {
    pub mode: String,
}

pub async fn handle_computer_use_set_mode(
    State(state): State<AppState>,
    Json(body): Json<SetModeBody>,
) -> Response {
    let Some(mode) = ComputerUseMode::parse_str(&body.mode) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({
                "ok": false,
                "error": format!("Invalid mode `{}`; expected dry-run | background | drive | guide", body.mode)
            })),
        )
            .into_response();
    };
    state.computer_use.set_mode(mode);
    let status = state.computer_use.status();
    state.event_bus.publish(
        "computer-use",
        json!({ "action": "mode-changed", "status": status }),
    );
    Json(json!({ "ok": true, "computerUse": status })).into_response()
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ListWindowsQuery {
    #[serde(default)]
    pub query: Option<String>,
    #[serde(default)]
    pub include_minimized: bool,
    #[serde(default)]
    pub limit: Option<usize>,
}

pub async fn handle_computer_use_windows(
    State(state): State<AppState>,
    Query(q): Query<ListWindowsQuery>,
) -> impl IntoResponse {
    let windows = state.computer_use.list_windows(
        q.query.as_deref(),
        q.include_minimized,
        q.limit.unwrap_or(50),
    );
    Json(json!({
        "at": now_ms(),
        "count": windows.len(),
        "windows": windows,
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComputerUseCommandBody {
    #[serde(default)]
    pub command: Option<String>,
    #[serde(default)]
    pub action: Option<ComputerAction>,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub target_hwnd: Option<isize>,
    #[serde(default)]
    pub target_pid: Option<u32>,
    #[serde(default)]
    pub actor_id: Option<String>,
}

pub async fn handle_computer_use_command(
    State(state): State<AppState>,
    Json(body): Json<ComputerUseCommandBody>,
) -> Response {
    let mode_override = match body.mode.as_deref() {
        Some(raw) if !raw.trim().is_empty() => match ComputerUseMode::parse_str(raw) {
            Some(m) => Some(m),
            None => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "ok": false, "error": format!("Invalid mode `{raw}`") })),
                )
                    .into_response();
            }
        },
        _ => None,
    };
    let actor = body
        .actor_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("cockpit-operator");

    match state
        .computer_use
        .execute(
            actor,
            mode_override,
            body.command.as_deref(),
            body.action,
            body.target_hwnd,
            body.target_pid,
        )
        .await
    {
        Ok(entry) => {
            let status = state.computer_use.status();
            state.event_bus.publish(
                "computer-use",
                json!({ "action": "command-executed", "entry": entry, "status": status }),
            );
            // Live Pet semantic bubble linkage!
            if state.pets_active.lock().map(|g| *g).unwrap_or(true) {
                if let Ok(mut pets) = state.pets.lock() {
                    let lang = state
                        .storage
                        .load_settings()
                        .ok()
                        .flatten()
                        .map(|s| s.language)
                        .unwrap_or_else(|| "zh".to_string());
                    let detail = entry
                        .raw_command
                        .as_deref()
                        .unwrap_or(entry.code.as_str());
                    pets.announce_tool_activity(
                        Some("pip"),
                        "computer_use",
                        detail,
                        &lang,
                        Some(3_500),
                        now_ms(),
                    );
                    let stage = pets.stage_state();
                    state
                        .event_bus
                        .publish("pets", json!({ "action": "tool-activity", "stage": stage }));
                }
            }
            Json(json!({
                "ok": entry.ok,
                "entry": entry,
                "computerUse": status,
            }))
            .into_response()
        }
        Err((code, message)) => {
            let http_status = if code == "EMERGENCY_STOP_ACTIVE" {
                StatusCode::LOCKED
            } else if code == "GUI_LEASE_BUSY" {
                StatusCode::CONFLICT
            } else {
                StatusCode::BAD_REQUEST
            };
            (
                http_status,
                Json(json!({
                    "ok": false,
                    "code": code,
                    "error": message,
                    "computerUse": state.computer_use.status(),
                })),
            )
                .into_response()
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct EmergencyStopBody {
    #[serde(default)]
    pub reason: Option<String>,
}

pub async fn handle_computer_use_emergency_stop(
    State(state): State<AppState>,
    body: Option<Json<EmergencyStopBody>>,
) -> impl IntoResponse {
    let reason = body
        .and_then(|Json(b)| b.reason)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "User triggered Double-Esc / Emergency Stop".to_string());
    let status = state.computer_use.trigger_emergency_stop(&reason);
    state.event_bus.publish(
        "computer-use",
        json!({ "action": "emergency-stop", "status": status }),
    );
    Json(json!({ "ok": true, "computerUse": status }))
}

pub async fn handle_computer_use_reset(State(state): State<AppState>) -> impl IntoResponse {
    let status = state.computer_use.reset_emergency_stop();
    state.event_bus.publish(
        "computer-use",
        json!({ "action": "emergency-reset", "status": status }),
    );
    Json(json!({ "ok": true, "computerUse": status }))
}
