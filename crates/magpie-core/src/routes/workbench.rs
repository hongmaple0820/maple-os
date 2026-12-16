use std::path::Path;

use axum::body::Bytes;
use axum::extract::ws::{Message as WsMessage, WebSocket, WebSocketUpgrade};
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use futures_util::SinkExt;
use magpie_workbench::git_ops::{
    compute_line_diff, create_hidden_checkpoint, create_worktree, list_checkpoints,
    list_file_tree, list_worktrees, remove_worktree, restore_checkpoint,
};
use magpie_workbench::launcher::interrupt_pid;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::server::{now_ms, AppState};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoQuery {
    pub repo: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeDeleteQuery {
    pub repo: String,
    pub slug: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivateWorkbenchBody {
    pub enabled: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateWorktreeBody {
    pub repo: String,
    pub slug: String,
    #[serde(default)]
    pub branch: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateCheckpointBody {
    pub repo: String,
    pub session_id: String,
    pub seq: u64,
    #[serde(default)]
    pub summary: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreCheckpointBody {
    pub repo: String,
    pub git_ref: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchCliBody {
    pub client: String,
    pub repo: String,
    pub prompt: String,
    #[serde(default)]
    pub resume_session_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InterruptPidBody {
    pub pid: u32,
    #[serde(default)]
    pub instance_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpawnPtyBody {
    pub cwd: String,
    #[serde(default)]
    pub cols: Option<u16>,
    #[serde(default)]
    pub rows: Option<u16>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PtyInputBody {
    pub text: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PtyResizeBody {
    pub cols: u16,
    pub rows: u16,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PtyWsQuery {
    #[serde(default)]
    pub offset: Option<u64>,
}

pub async fn handle_workbench_status(State(state): State<AppState>) -> impl IntoResponse {
    let wb = state.workbench.lock().ok();
    let active = wb.as_ref().is_some_and(|w| w.is_active());
    let mem = wb.as_ref().map(|w| w.memory_bytes()).unwrap_or(0);
    let ptys = wb
        .as_ref()
        .and_then(|w| w.runtime().ok().map(|r| r.list()))
        .unwrap_or_default();
    Json(json!({
        "at": now_ms(),
        "active": active,
        "memoryBytes": mem,
        "ptys": ptys,
    }))
}

pub async fn handle_workbench_activate(
    State(state): State<AppState>,
    Json(body): Json<ActivateWorkbenchBody>,
) -> impl IntoResponse {
    let res = state
        .registry
        .lock()
        .map_err(|_| "registry lock poisoned".to_string())
        .and_then(|mut r| r.toggle("builtin.workbench", body.enabled));
    match res {
        Ok(health) => {
            state
                .event_bus
                .publish("plugins", json!({ "id": "builtin.workbench", "enabled": body.enabled }));
            state
                .event_bus
                .publish("workbench", json!({ "active": body.enabled }));
            Json(json!({ "ok": true, "plugin": health })).into_response()
        }
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

fn ensure_workbench_active(state: &AppState) -> Result<(), (StatusCode, Value)> {
    let active = state
        .workbench
        .lock()
        .map(|w| w.is_active())
        .unwrap_or(false);
    if !active {
        return Err((
            StatusCode::PRECONDITION_REQUIRED,
            json!({
                "ok": false,
                "code": "WORKBENCH_INACTIVE",
                "error": "T3 Workbench is lazy/inactive — activate it first"
            }),
        ));
    }
    Ok(())
}

pub async fn handle_workbench_tree(
    State(state): State<AppState>,
    Query(q): Query<RepoQuery>,
) -> impl IntoResponse {
    if let Err((code, body)) = ensure_workbench_active(&state) {
        return (code, Json(body)).into_response();
    }
    match list_file_tree(Path::new(&q.repo), 250) {
        Ok(entries) => Json(json!({ "ok": true, "entries": entries })).into_response(),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_workbench_diff(
    State(state): State<AppState>,
    Query(q): Query<RepoQuery>,
) -> impl IntoResponse {
    if let Err((code, body)) = ensure_workbench_active(&state) {
        return (code, Json(body)).into_response();
    }
    match compute_line_diff(Path::new(&q.repo)) {
        Ok(files) => Json(json!({ "ok": true, "files": files })).into_response(),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_workbench_worktrees(
    State(state): State<AppState>,
    Query(q): Query<RepoQuery>,
) -> impl IntoResponse {
    if let Err((code, body)) = ensure_workbench_active(&state) {
        return (code, Json(body)).into_response();
    }
    match list_worktrees(Path::new(&q.repo)) {
        Ok(worktrees) => Json(json!({ "ok": true, "worktrees": worktrees })).into_response(),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_workbench_create_worktree(
    State(state): State<AppState>,
    Json(body): Json<CreateWorktreeBody>,
) -> impl IntoResponse {
    if let Err((code, err)) = ensure_workbench_active(&state) {
        return (code, Json(err)).into_response();
    }
    match create_worktree(Path::new(&body.repo), &body.slug, body.branch.as_deref()) {
        Ok(wt) => Json(json!({ "ok": true, "worktree": wt })).into_response(),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_workbench_delete_worktree(
    State(state): State<AppState>,
    Query(q): Query<WorktreeDeleteQuery>,
) -> impl IntoResponse {
    if let Err((code, err)) = ensure_workbench_active(&state) {
        return (code, Json(err)).into_response();
    }
    match remove_worktree(Path::new(&q.repo), &q.slug) {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_workbench_checkpoints(
    State(state): State<AppState>,
    Query(q): Query<RepoQuery>,
) -> impl IntoResponse {
    if let Err((code, err)) = ensure_workbench_active(&state) {
        return (code, Json(err)).into_response();
    }
    match list_checkpoints(Path::new(&q.repo)) {
        Ok(checkpoints) => Json(json!({ "ok": true, "checkpoints": checkpoints })).into_response(),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_workbench_create_checkpoint(
    State(state): State<AppState>,
    Json(body): Json<CreateCheckpointBody>,
) -> impl IntoResponse {
    if let Err((code, err)) = ensure_workbench_active(&state) {
        return (code, Json(err)).into_response();
    }
    match create_hidden_checkpoint(
        Path::new(&body.repo),
        &body.session_id,
        body.seq,
        &body.summary,
    ) {
        Ok(cp) => Json(json!({ "ok": true, "checkpoint": cp })).into_response(),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_workbench_restore_checkpoint(
    State(state): State<AppState>,
    Json(body): Json<RestoreCheckpointBody>,
) -> impl IntoResponse {
    if let Err((code, err)) = ensure_workbench_active(&state) {
        return (code, Json(err)).into_response();
    }
    match restore_checkpoint(Path::new(&body.repo), &body.git_ref) {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_workbench_launch(
    State(state): State<AppState>,
    Json(body): Json<LaunchCliBody>,
) -> impl IntoResponse {
    if let Err((code, err)) = ensure_workbench_active(&state) {
        return (code, Json(err)).into_response();
    }
    let res = state
        .supervisor
        .lock()
        .map_err(|_| "supervisor lock poisoned".to_string())
        .and_then(|mut sup| {
            sup.spawn_cli(
                &state.config.environment_id,
                None,
                None,
                &body.client,
                Path::new(&body.repo),
                &body.prompt,
                body.resume_session_id.as_deref(),
            )
        });
    match res {
        Ok(inst) => {
            let _ = state.storage.upsert_agent_instance(&inst);
            state.event_bus.publish(
                "agents",
                json!({ "action": "instance-spawned", "instance": inst }),
            );
            Json(json!({
                "ok": true,
                "process": {
                    "pid": inst.pid.unwrap_or(0),
                    "client": inst.client,
                    "binary": inst.client,
                    "cwd": inst.worktree_path,
                },
                "instance": inst,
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

pub async fn handle_workbench_interrupt(
    State(state): State<AppState>,
    Json(body): Json<InterruptPidBody>,
) -> impl IntoResponse {
    if let Err((code, err)) = ensure_workbench_active(&state) {
        return (code, Json(err)).into_response();
    }
    let matched_id = body.instance_id.clone().or_else(|| {
        state.supervisor.lock().ok().and_then(|sup| {
            sup.list()
                .into_iter()
                .find(|i| i.pid == Some(body.pid) && i.status == "running")
                .map(|i| i.id)
        })
    });

    if let Some(id) = matched_id {
        let stop_res = state
            .supervisor
            .lock()
            .map_err(|_| "supervisor lock poisoned".to_string())
            .and_then(|mut sup| sup.stop(&id));
        match stop_res {
            Ok(inst) => {
                let _ = state.storage.upsert_agent_instance(&inst);
                state.event_bus.publish(
                    "agents",
                    json!({ "action": "instance-stopped", "instance": inst }),
                );
                return Json(json!({ "ok": true, "instance": inst })).into_response();
            }
            Err(err) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "ok": false, "error": err })),
                )
                    .into_response();
            }
        }
    }

    match interrupt_pid(body.pid) {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_workbench_spawn_pty(
    State(state): State<AppState>,
    Json(body): Json<SpawnPtyBody>,
) -> impl IntoResponse {
    if let Err((code, err)) = ensure_workbench_active(&state) {
        return (code, Json(err)).into_response();
    }
    let res = state
        .workbench
        .lock()
        .map_err(|_| "workbench lock poisoned".to_string())
        .and_then(|mut w| {
            w.runtime_mut()?.spawn_pty(
                Path::new(&body.cwd),
                body.cols.unwrap_or(96),
                body.rows.unwrap_or(26),
                None,
            )
        });
    match res {
        Ok(info) => Json(json!({ "ok": true, "pty": info })).into_response(),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_workbench_pty_input(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<PtyInputBody>,
) -> impl IntoResponse {
    if let Err((code, err)) = ensure_workbench_active(&state) {
        return (code, Json(err)).into_response();
    }
    let res = state
        .workbench
        .lock()
        .map_err(|_| "workbench lock poisoned".to_string())
        .and_then(|mut w| w.runtime_mut()?.write_input(&id, body.text.as_bytes()));
    match res {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(err) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_workbench_pty_resize(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<PtyResizeBody>,
) -> impl IntoResponse {
    if let Err((code, err)) = ensure_workbench_active(&state) {
        return (code, Json(err)).into_response();
    }
    let res = state
        .workbench
        .lock()
        .map_err(|_| "workbench lock poisoned".to_string())
        .and_then(|mut w| w.runtime_mut()?.resize(&id, body.cols, body.rows));
    match res {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(err) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_workbench_pty_kill(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> impl IntoResponse {
    if let Err((code, err)) = ensure_workbench_active(&state) {
        return (code, Json(err)).into_response();
    }
    let res = state
        .workbench
        .lock()
        .map_err(|_| "workbench lock poisoned".to_string())
        .and_then(|mut w| w.runtime_mut()?.kill(&id));
    match res {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(err) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_workbench_pty_ws(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Query(q): Query<PtyWsQuery>,
    ws: WebSocketUpgrade,
) -> impl IntoResponse {
    if let Err((code, err)) = ensure_workbench_active(&state) {
        return (code, Json(err)).into_response();
    }
    let init = state
        .workbench
        .lock()
        .map_err(|_| "workbench lock poisoned".to_string())
        .and_then(|w| {
            let rt = w.runtime()?;
            let (backlog, _, _) = rt.read_buffer(&id, q.offset.unwrap_or(0))?;
            let rx = rt.subscribe(&id)?;
            Ok((backlog, rx))
        });

    match init {
        Ok((backlog, rx)) => {
            ws.on_upgrade(move |socket| serve_pty_ws(socket, state, id, backlog, rx))
        }
        Err(err) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

async fn serve_pty_ws(
    socket: WebSocket,
    state: AppState,
    id: String,
    backlog: Vec<u8>,
    mut rx: tokio::sync::broadcast::Receiver<Vec<u8>>,
) {
    let (mut sink, mut stream) = futures_util::StreamExt::split(socket);
    if !backlog.is_empty()
        && sink
            .send(WsMessage::Binary(Bytes::from(backlog)))
            .await
            .is_err()
    {
        return;
    }
    loop {
        tokio::select! {
            chunk = rx.recv() => {
                match chunk {
                    Ok(bytes) => {
                        if sink.send(WsMessage::Binary(Bytes::from(bytes))).await.is_err() {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
            inbound = futures_util::StreamExt::next(&mut stream) => {
                match inbound {
                    Some(Ok(WsMessage::Text(txt))) => {
                        if let Ok(val) = serde_json::from_str::<Value>(&txt) {
                            if val.get("type").and_then(|v| v.as_str()) == Some("resize") {
                                let cols = val.get("cols").and_then(|v| v.as_u64()).unwrap_or(96) as u16;
                                let rows = val.get("rows").and_then(|v| v.as_u64()).unwrap_or(26) as u16;
                                if let Ok(mut w) = state.workbench.lock() {
                                    if let Ok(rt) = w.runtime_mut() {
                                        let _ = rt.resize(&id, cols, rows);
                                    }
                                }
                                continue;
                            }
                        }
                        if let Ok(mut w) = state.workbench.lock() {
                            if let Ok(rt) = w.runtime_mut() {
                                let _ = rt.write_input(&id, txt.as_bytes());
                            }
                        }
                    }
                    Some(Ok(WsMessage::Binary(bytes))) => {
                        if let Ok(mut w) = state.workbench.lock() {
                            if let Ok(rt) = w.runtime_mut() {
                                let _ = rt.write_input(&id, &bytes);
                            }
                        }
                    }
                    Some(Ok(WsMessage::Close(_))) | None => break,
                    _ => {}
                }
            }
        }
    }
}
