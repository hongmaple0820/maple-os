use std::fs;
use std::path::Path;

use axum::body::Body;
use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use magpie_contracts::plugin::{PetEmoteRequest, PetSayRequest};
use magpie_pets::petpack::{
    delete_pack, import_pack_from_dir, list_packs, resolve_pack_asset,
};
use magpie_pets::PetDirector;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::server::{now_ms, AppState};

pub async fn handle_list_plugins(State(state): State<AppState>) -> impl IntoResponse {
    let list = state
        .registry
        .lock()
        .map(|r| r.list())
        .unwrap_or_default();
    Json(json!({ "at": now_ms(), "plugins": list }))
}

#[derive(Deserialize)]
pub struct ToggleBody {
    pub enabled: bool,
}

pub async fn handle_toggle_plugin(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<ToggleBody>,
) -> impl IntoResponse {
    let res = state
        .registry
        .lock()
        .map_err(|_| "registry lock poisoned".to_string())
        .and_then(|mut r| r.toggle(&id, body.enabled));
    match res {
        Ok(health) => {
            let _ = state.storage.set_plugin_enabled(&id, body.enabled);
            state
                .event_bus
                .publish("plugins", json!({ "id": id, "enabled": body.enabled }));
            Json(json!({ "ok": true, "plugin": health })).into_response()
        }
        Err(err) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceDirBody {
    pub source_dir: String,
}

pub async fn handle_install_plugin(
    State(state): State<AppState>,
    Json(body): Json<SourceDirBody>,
) -> impl IntoResponse {
    let res = state
        .registry
        .lock()
        .map_err(|_| "registry lock poisoned".to_string())
        .and_then(|mut r| {
            r.install_external_plugin(&state.config.deck_home, Path::new(&body.source_dir))
        });
    match res {
        Ok(health) => {
            state
                .event_bus
                .publish("plugins", json!({ "action": "installed", "id": health.id }));
            Json(json!({ "ok": true, "plugin": health })).into_response()
        }
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
pub struct PluginRpcBody {
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

pub async fn handle_plugin_rpc(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<PluginRpcBody>,
) -> impl IntoResponse {
    let res = state
        .registry
        .lock()
        .map_err(|_| "registry lock poisoned".to_string())
        .and_then(|mut r| r.call_plugin_rpc(&id, &body.method, body.params));
    match res {
        Ok(result) => Json(json!({ "ok": true, "result": result })).into_response(),
        Err(err) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_plugin_ui_slot(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> impl IntoResponse {
    use axum::http::header::{CONTENT_SECURITY_POLICY, CONTENT_TYPE};
    use axum::http::HeaderValue;

    let res = state
        .registry
        .lock()
        .map_err(|_| "registry lock poisoned".to_string())
        .and_then(|r| r.read_ui_slot_html(&id));
    match res {
        Ok(html) => {
            let mut resp = Response::new(Body::from(html));
            resp.headers_mut().insert(
                CONTENT_TYPE,
                HeaderValue::from_static("text/html; charset=utf-8"),
            );
            resp.headers_mut().insert(
                CONTENT_SECURITY_POLICY,
                HeaderValue::from_static(
                    "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:; connect-src 'none'",
                ),
            );
            resp
        }
        Err(err) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_pets_state(State(state): State<AppState>) -> impl IntoResponse {
    let stage = state
        .pets
        .lock()
        .map(|p| p.stage_state())
        .unwrap_or_else(|_| PetDirector::new(960.0).stage_state());
    Json(stage)
}

pub async fn handle_pets_say(
    State(state): State<AppState>,
    Json(req): Json<PetSayRequest>,
) -> impl IntoResponse {
    let res = state
        .pets
        .lock()
        .map_err(|_| "pets lock poisoned".to_string())
        .and_then(|mut p| p.say(&req, now_ms()));
    match res {
        Ok(()) => {
            let stage = state.pets.lock().map(|p| p.stage_state()).ok();
            state
                .event_bus
                .publish("pets", json!({ "action": "say", "stage": stage }));
            Json(json!({ "ok": true, "stage": stage })).into_response()
        }
        Err(err) => {
            let status = if err.starts_with("NOT_FOUND:") {
                StatusCode::NOT_FOUND
            } else if err.starts_with("RATE_LIMIT:") {
                StatusCode::TOO_MANY_REQUESTS
            } else {
                StatusCode::BAD_REQUEST
            };
            (status, Json(json!({ "ok": false, "error": err }))).into_response()
        }
    }
}

pub async fn handle_pets_emote(
    State(state): State<AppState>,
    Json(req): Json<PetEmoteRequest>,
) -> impl IntoResponse {
    let res = state
        .pets
        .lock()
        .map_err(|_| "pets lock poisoned".to_string())
        .and_then(|mut p| p.emote(&req, now_ms()));
    match res {
        Ok(()) => {
            let stage = state.pets.lock().map(|p| p.stage_state()).ok();
            state
                .event_bus
                .publish("pets", json!({ "action": "emote", "stage": stage }));
            Json(json!({ "ok": true, "stage": stage })).into_response()
        }
        Err(err) => {
            let status = if err.starts_with("NOT_FOUND:") {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::BAD_REQUEST
            };
            (status, Json(json!({ "ok": false, "error": err }))).into_response()
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PetInteractBody {
    #[serde(default)]
    pub pet_id: Option<String>,
    pub action: String,
    #[serde(default)]
    pub target_pet_id: Option<String>,
    #[serde(default)]
    pub client: Option<String>,
    #[serde(default)]
    pub lang: Option<String>,
}

pub async fn handle_pets_interact(
    State(state): State<AppState>,
    Json(body): Json<PetInteractBody>,
) -> impl IntoResponse {
    let lang = body.lang.unwrap_or_else(|| {
        state
            .storage
            .load_settings()
            .ok()
            .flatten()
            .map(|s| s.language)
            .unwrap_or_else(|| "zh".to_string())
    });
    let res = state
        .pets
        .lock()
        .map_err(|_| "pets lock poisoned".to_string())
        .and_then(|mut p| {
            p.interact(
                body.pet_id.as_deref(),
                &body.action,
                body.target_pet_id.as_deref(),
                body.client.as_deref(),
                &lang,
                now_ms(),
            )
        });
    match res {
        Ok(message) => {
            let stage = state.pets.lock().map(|p| p.stage_state()).ok();
            state.event_bus.publish(
                "pets",
                json!({ "action": "interact", "kind": body.action, "message": message, "stage": stage }),
            );
            Json(json!({ "ok": true, "message": message, "stage": stage })).into_response()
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
pub struct PetMoveBody {
    pub pet_id: String,
    pub x: f64,
    pub y: f64,
    #[serde(default)]
    pub vx: Option<f64>,
    #[serde(default)]
    pub vy: Option<f64>,
}

pub async fn handle_pets_move(
    State(state): State<AppState>,
    Json(body): Json<PetMoveBody>,
) -> impl IntoResponse {
    let res = state
        .pets
        .lock()
        .map_err(|_| "pets lock poisoned".to_string())
        .and_then(|mut p| p.move_pet(&body.pet_id, body.x, body.y, body.vx, body.vy, now_ms()));
    match res {
        Ok(()) => {
            let stage = state.pets.lock().map(|p| p.stage_state()).ok();
            state
                .event_bus
                .publish("pets", json!({ "action": "move", "stage": stage }));
            Json(json!({ "ok": true, "stage": stage })).into_response()
        }
        Err(err) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
pub struct FocusShieldBody {
    pub active: bool,
}

pub async fn handle_pets_focus_shield(
    State(state): State<AppState>,
    Json(body): Json<FocusShieldBody>,
) -> impl IntoResponse {
    if let Ok(mut pets) = state.pets.lock() {
        pets.set_focus_shield(body.active);
    }
    let stage = state.pets.lock().map(|p| p.stage_state()).ok();
    state.event_bus.publish(
        "pets",
        json!({ "action": "focus-shield", "active": body.active, "stage": stage }),
    );
    Json(json!({ "ok": true, "focusShield": body.active, "stage": stage }))
}

pub async fn handle_list_petpacks(State(state): State<AppState>) -> impl IntoResponse {
    let packs = list_packs(&state.config.deck_home);
    Json(json!({ "at": now_ms(), "packs": packs }))
}

pub async fn handle_import_petpack(
    State(state): State<AppState>,
    Json(body): Json<SourceDirBody>,
) -> impl IntoResponse {
    match import_pack_from_dir(&state.config.deck_home, Path::new(&body.source_dir)) {
        Ok(pack) => {
            state.event_bus.publish(
                "pets",
                json!({ "action": "pack-imported", "id": pack.manifest.id }),
            );
            Json(json!({ "ok": true, "pack": pack })).into_response()
        }
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_delete_petpack(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> impl IntoResponse {
    match delete_pack(&state.config.deck_home, &id) {
        Ok(()) => {
            state
                .event_bus
                .publish("pets", json!({ "action": "pack-deleted", "id": id }));
            Json(json!({ "ok": true })).into_response()
        }
        Err(err) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_petpack_asset(
    State(state): State<AppState>,
    AxumPath((id, path)): AxumPath<(String, String)>,
) -> impl IntoResponse {
    use axum::http::header::CONTENT_TYPE;
    use axum::http::HeaderValue;

    let Ok((resolved, mime)) = resolve_pack_asset(&state.config.deck_home, &id, &path) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(bytes) = fs::read(resolved) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let mut resp = Response::new(Body::from(bytes));
    resp.headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static(mime));
    resp
}
