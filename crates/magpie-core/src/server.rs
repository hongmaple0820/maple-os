use std::collections::HashMap;
use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, Request, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use magpie_contracts::approvals::{
    ApprovalAsk, AskKind, AskStatus, DecisionAction, DecisionChannel, DecisionError,
    DecisionRequest,
};
use magpie_contracts::bridge::{DaemonLock, BRIDGE_PROTOCOL_VERSION};
use magpie_contracts::honesty::SessionPhase;
use magpie_contracts::plugin::{PetSayRequest, PluginPermission};
use magpie_delivery::channel::{answer_ask, channel_root, pending_asks};
use magpie_delivery::DeliveryRouter;
use magpie_im::{
    im_plugin, BotCenter, DanmakuPetEvent, ImBindingEntry, ImChannel, ImChannelConfig, ImDelegate,
    ImHub,
};
use magpie_intel::IntelEngine;
use magpie_mesh::{
    mesh_plugin, MeshDelegate, MeshNode, MeshWireMessage, NodeSnapshotPayload, PromptRpcOutcome,
    PtySpawnRpcOutcome,
};
use magpie_orchestrator::OrchestratorStore;
use magpie_pets::PetDirector;
use magpie_plugin_host::{builtin_manifest, flag_backed_builtin, McpRegistry, PluginRegistry};
use magpie_scanners::{detect_all_agents, DetectedAgent, FlagshipScanner, ScanConfig, ScannedSession};
use magpie_usage::ledger::parse_ledger_incremental;
use magpie_usage::quotas::read_provider_quotas;
use magpie_wearable::wearable_plugin;
use magpie_workbench::supervisor::AgentSupervisor;
use magpie_workbench::{LazyWorkbenchPlugin, WorkbenchState};
use rand::RngCore;
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tokio::sync::{oneshot, RwLock};

use crate::event_bus::EventBus;
use crate::migration::migrate_legacy_magpie_agents;
use crate::risk::classify_command_risk;
use crate::routes::{protected_router, public_im_router};
use crate::secrets::unprotect_im_config;
use crate::storage::{ImBindingRow, Storage, StoredMessage};

pub const DEFAULT_DAEMON_PORT: u16 = 3478;
const SCAN_CACHE_TTL_MS: u64 = 1500;

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone)]
pub struct DaemonConfig {
    pub deck_home: PathBuf,
    pub agents_home: PathBuf,
    pub http_port: u16,
    pub environment_id: String,
    pub host_name: String,
}

impl DaemonConfig {
    pub fn from_env(port_override: Option<u16>, home_override: Option<PathBuf>) -> Self {
        let deck_home = home_override
            .or_else(|| std::env::var_os("MAPLE_OS_HOME").map(PathBuf::from))
            .or_else(|| std::env::var_os("MAGPIE_DECK_HOME").map(PathBuf::from))
            .unwrap_or_else(|| {
                let base = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
                let maple_home = base.join(".maple-os");
                let legacy_home = base.join(".magpie-deck");
                if maple_home.exists() || !legacy_home.exists() {
                    maple_home
                } else {
                    legacy_home
                }
            });

        let agents_home = std::env::var_os("MAPLE_AGENTS_HOME")
            .or_else(|| std::env::var_os("MAGPIE_AGENTS_HOME"))
            .map(PathBuf::from)
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("."));

        let environment_id = ensure_environment_id(&deck_home);
        let host_name = std::env::var("COMPUTERNAME")
            .or_else(|_| std::env::var("HOSTNAME"))
            .unwrap_or_else(|_| "maple-os-host".to_string());

        Self {
            deck_home,
            agents_home,
            http_port: port_override.unwrap_or(DEFAULT_DAEMON_PORT),
            environment_id,
            host_name,
        }
    }
}

fn ensure_environment_id(deck_home: &Path) -> String {
    let path = deck_home.join("environment.id");
    if let Ok(existing) = fs::read_to_string(&path) {
        let trimmed = existing.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    let mut raw = [0u8; 8];
    rand::thread_rng().fill_bytes(&mut raw);
    let id = format!("env_{}", hex::encode(raw));
    let _ = fs::create_dir_all(deck_home);
    let _ = fs::write(&path, format!("{id}\n"));
    id
}

fn ensure_daemon_token(deck_home: &Path) -> Result<String, String> {
    let token_path = deck_home.join("daemon.token");
    if let Ok(existing) = fs::read_to_string(&token_path) {
        let trimmed = existing.trim();
        if trimmed.len() >= 32 {
            return Ok(trimmed.to_string());
        }
    }
    fs::create_dir_all(deck_home).map_err(|e| format!("create deck_home failed: {e}"))?;
    let mut raw = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut raw);
    let token = hex::encode(raw);
    fs::write(&token_path, format!("{token}\n"))
        .map_err(|e| format!("write daemon.token failed: {e}"))?;
    Ok(token)
}

#[derive(Debug, Clone, Default)]
pub struct CachedScanSnapshot {
    pub scanned_at_ms: u64,
    pub sessions: Vec<ScannedSession>,
    pub agents: Vec<DetectedAgent>,
}

struct CoreMeshDelegate {
    environment_id: String,
    host_name: String,
    storage: Arc<Storage>,
    scanner: Arc<Mutex<FlagshipScanner>>,
    delivery: DeliveryRouter,
    workbench: Arc<Mutex<WorkbenchState>>,
    scan_config: ScanConfig,
    event_bus: EventBus,
    app_state: Arc<Mutex<Option<AppState>>>,
}

pub fn snapshot_quotas_value(agents_home: &Path, now: u64) -> Value {
    let q = read_provider_quotas(agents_home, now as i64);
    json!({
        "providers": q.providers,
        "limitNotices": q.limit_notices,
        "at": q.at
    })
}

impl MeshDelegate for CoreMeshDelegate {
    fn local_snapshot(&self) -> NodeSnapshotPayload {
        let now = now_ms();
        let mut sessions = self
            .scanner
            .lock()
            .map(|mut s| {
                s.scan_all(&self.scan_config, now)
                    .into_iter()
                    .map(|x| x.session)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if let Ok(managed) = self.storage.list_managed_sessions(&self.host_name) {
            for u in managed {
                if !sessions.iter().any(|s| s.id == u.id) {
                    sessions.push(u);
                }
            }
        }
        sessions.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        let asks = self.storage.list_pending_asks().unwrap_or_default();
        let quotas = snapshot_quotas_value(&self.scan_config.home_dir, now);
        NodeSnapshotPayload {
            environment_id: self.environment_id.clone(),
            host_label: self.host_name.clone(),
            at: now,
            sessions,
            asks,
            quotas,
            ..Default::default()
        }
    }

    fn handle_remote_decide(
        &self,
        ask_id: String,
        fence_token: u64,
        action: DecisionAction,
        channel: DecisionChannel,
        answer_text: Option<String>,
        biometric_verified: bool,
    ) -> Result<ApprovalAsk, DecisionError> {
        let req = DecisionRequest {
            ask_id,
            fence_token,
            action,
            channel,
            answer_text,
            biometric_verified,
        };
        let resolved = self.storage.resolve_ask_atomic(&req, now_ms())?;
        let ch_val = decision_to_channel_value(&req);
        if let Some(val) = ch_val {
            let _ = answer_ask(&resolved.ask_id, &val, &self.scan_config.channel_dir);
        }
        if let Some(st) = self.app_state.lock().ok().and_then(|g| g.clone()) {
            st.mesh.broadcast_ask_resolved(
                resolved.ask_id.clone(),
                resolved.status,
                resolved.fence_token,
            );
            dispatch_post_ask_resolution(&st, &resolved, &req);
        }
        self.event_bus.publish(
            "asks",
            json!({
                "action": "resolved",
                "askId": resolved.ask_id,
                "fenceToken": resolved.fence_token,
                "viaMesh": true
            }),
        );
        self.event_bus.publish(
            "channel",
            json!({ "action": "answered", "id": resolved.ask_id }),
        );
        Ok(resolved)
    }

    fn handle_remote_prompt(&self, session_id: String, text: String) -> PromptRpcOutcome {
        let now = now_ms();
        // Fast path: check MapleOS managed sessions in SQLite first (<1ms) before filesystem scan.
        if let Ok(managed_list) = self.storage.list_managed_sessions(&self.host_name) {
            if let Some(managed) = managed_list.into_iter().find(|s| s.id == session_id) {
                let msg_id = format!("msg_{}", uuid::Uuid::new_v4().simple());
                let turn = magpie_contracts::domain::ChatTurnRecord {
                    id: msg_id.clone(),
                    session_id: session_id.clone(),
                    role: "user".to_string(),
                    content: text.clone(),
                    reasoning: None,
                    tool_calls: Vec::new(),
                    model: None,
                    provider_id: None,
                    tokens_in: None,
                    tokens_out: None,
                    created_at: now,
                };
                let _ = self.storage.append_chat_message(&turn);
                let stored = StoredMessage {
                    id: msg_id.clone(),
                    session_id: session_id.clone(),
                    client: managed.client.clone(),
                    text,
                    state: "queued".to_string(),
                    reason: None,
                    created_at: now,
                };
                let _ = self.storage.save_message(&stored);
                self.event_bus.publish_with_meta(
                    "sessions",
                    Some(&session_id),
                    json!({ "action": "remote-prompt", "sessionId": session_id, "messageId": msg_id }),
                    None,
                );
                self.event_bus
                    .publish("channel", json!({ "action": "prompt", "id": msg_id }));
                return PromptRpcOutcome {
                    ok: true,
                    state: "queued".to_string(),
                    message_id: Some(msg_id),
                    reason: None,
                };
            }
        }

        let sessions = self
            .scanner
            .lock()
            .map(|mut s| s.scan_all(&self.scan_config, now))
            .unwrap_or_default();
        if let Some(s) = sessions.into_iter().find(|s| s.session.id == session_id) {
            let project_path = (!s.session.project_path.is_empty())
                .then(|| PathBuf::from(&s.session.project_path));
            let outcome = self.delivery.send_to_session(
                &s.session.client,
                &session_id,
                &text,
                project_path.as_ref(),
            );
            let ok = matches!(outcome.state.as_str(), "queued" | "started");
            let stored = StoredMessage {
                id: outcome.id.clone(),
                session_id,
                client: s.session.client,
                text,
                state: outcome.state.clone(),
                reason: outcome.reason.clone(),
                created_at: now,
            };
            let _ = self.storage.save_message(&stored);
            self.event_bus
                .publish("channel", json!({ "action": "prompt", "id": outcome.id }));
            return PromptRpcOutcome {
                ok,
                state: outcome.state,
                message_id: Some(outcome.id),
                reason: outcome.reason,
            };
        }

        PromptRpcOutcome {
            ok: false,
            state: "refused".to_string(),
            message_id: None,
            reason: Some(format!("session `{session_id}` not found on {}", self.host_name)),
        }
    }

    fn on_peer_update(&self, env_id: &str) {
        self.event_bus
            .publish("mesh", json!({ "environmentId": env_id, "at": now_ms() }));
    }

    fn handle_remote_pty_spawn(
        &self,
        _peer_env_id: String,
        cwd: String,
        cols: u16,
        rows: u16,
        output_sink: tokio::sync::mpsc::UnboundedSender<MeshWireMessage>,
    ) -> PtySpawnRpcOutcome {
        let spawn_res = self
            .workbench
            .lock()
            .map_err(|_| "workbench lock poisoned".to_string())
            .and_then(|mut w| {
                if !w.is_active() {
                    return Err(
                        "WORKBENCH_INACTIVE: activate T3 Workbench on host before spawning remote PTY"
                            .to_string(),
                    );
                }
                let rt = w.runtime_mut()?;
                let info = rt.spawn_pty(Path::new(&cwd), cols, rows, None)?;
                let rx = rt.subscribe(&info.id)?;
                let (backlog, _, _) = rt.read_buffer(&info.id, 0)?;
                Ok((info.id, backlog, rx))
            });

        match spawn_res {
            Ok((pty_id, backlog, mut rx)) => {
                let forward_id = pty_id.clone();
                tokio::spawn(async move {
                    if !backlog.is_empty()
                        && output_sink
                            .send(MeshWireMessage::PtyOutput {
                                pty_id: forward_id.clone(),
                                data_b64: STANDARD.encode(&backlog),
                            })
                            .is_err()
                    {
                        return;
                    }
                    loop {
                        match rx.recv().await {
                            Ok(bytes) => {
                                if output_sink
                                    .send(MeshWireMessage::PtyOutput {
                                        pty_id: forward_id.clone(),
                                        data_b64: STANDARD.encode(&bytes),
                                    })
                                    .is_err()
                                {
                                    break;
                                }
                            }
                            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                            Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                        }
                    }
                });
                PtySpawnRpcOutcome {
                    ok: true,
                    pty_id: Some(pty_id),
                    error: None,
                }
            }
            Err(err) => PtySpawnRpcOutcome {
                ok: false,
                pty_id: None,
                error: Some(err),
            },
        }
    }

    fn handle_remote_pty_input(&self, pty_id: String, data: Vec<u8>) -> Result<(), String> {
        self.workbench
            .lock()
            .map_err(|_| "workbench lock poisoned".to_string())
            .and_then(|mut w| w.runtime_mut()?.write_input(&pty_id, &data))
    }

    fn handle_remote_pty_resize(
        &self,
        pty_id: String,
        cols: u16,
        rows: u16,
    ) -> Result<(), String> {
        self.workbench
            .lock()
            .map_err(|_| "workbench lock poisoned".to_string())
            .and_then(|mut w| w.runtime_mut()?.resize(&pty_id, cols, rows))
    }

    fn handle_remote_pty_kill(&self, pty_id: String) -> Result<(), String> {
        self.workbench
            .lock()
            .map_err(|_| "workbench lock poisoned".to_string())
            .and_then(|mut w| w.runtime_mut()?.kill(&pty_id))
    }
}

struct CoreImDelegate {
    storage: Arc<Storage>,
    scanner: Arc<Mutex<FlagshipScanner>>,
    delivery: DeliveryRouter,
    scan_config: ScanConfig,
    pets: Arc<Mutex<PetDirector>>,
    pets_active: Arc<Mutex<bool>>,
    event_bus: EventBus,
    mesh: Arc<MeshNode>,
    app_state: Arc<Mutex<Option<AppState>>>,
}

impl ImDelegate for CoreImDelegate {
    fn list_bindings(&self) -> Vec<ImBindingEntry> {
        self.storage
            .list_im_bindings()
            .unwrap_or_default()
            .into_iter()
            .map(|r| ImBindingEntry {
                binding_id: r.binding_id,
                channel: ImChannel::parse_str(&r.channel).unwrap_or(ImChannel::Wecom),
                external_uid: r.external_uid,
                display_name: r.display_name,
                can_decide: r.can_decide,
                bound_at: r.bound_at,
            })
            .collect()
    }

    fn save_binding(&self, entry: ImBindingEntry) -> Result<(), String> {
        let row = ImBindingRow {
            binding_id: entry.binding_id,
            channel: entry.channel.as_str().to_string(),
            external_uid: entry.external_uid,
            display_name: entry.display_name,
            can_decide: entry.can_decide,
            bound_at: entry.bound_at,
        };
        self.storage.upsert_im_binding(&row)
    }

    fn pending_asks(&self) -> Vec<ApprovalAsk> {
        self.storage.list_pending_asks().unwrap_or_default()
    }

    fn decide_ask_from_im(
        &self,
        ask_id: String,
        fence_token: u64,
        action: DecisionAction,
        answer_text: Option<String>,
    ) -> Result<ApprovalAsk, DecisionError> {
        let req = DecisionRequest {
            ask_id,
            fence_token,
            action,
            channel: DecisionChannel::Im,
            answer_text,
            biometric_verified: false,
        };
        let resolved = self.storage.resolve_ask_atomic(&req, now_ms())?;
        if let Some(val) = decision_to_channel_value(&req) {
            let _ = answer_ask(&resolved.ask_id, &val, &self.scan_config.channel_dir);
        }
        self.mesh.broadcast_ask_resolved(
            resolved.ask_id.clone(),
            resolved.status,
            resolved.fence_token,
        );
        self.event_bus.publish(
            "asks",
            json!({
                "action": "resolved",
                "askId": resolved.ask_id,
                "fenceToken": resolved.fence_token,
                "viaIm": true
            }),
        );
        self.event_bus
            .publish("channel", json!({ "action": "answered", "id": resolved.ask_id }));
        if let Some(st) = self.app_state.lock().ok().and_then(|g| g.clone()) {
            dispatch_post_ask_resolution(&st, &resolved, &req);
        }
        Ok(resolved)
    }

    fn chat_with_bot_from_im(
        &self,
        channel: ImChannel,
        bot_hint: Option<String>,
        text: String,
    ) -> Result<String, String> {
        let Some(st) = self.app_state.lock().ok().and_then(|g| g.clone()) else {
            return Err("daemon state not initialized".to_string());
        };
        crate::bot_chat::reply_bot_im_blocking(Arc::new(st), channel, bot_hint, text)
    }

    fn prompt_latest_session(&self, text: String) -> Result<String, String> {
        let now = now_ms();
        let sessions = self
            .scanner
            .lock()
            .map(|mut s| s.scan_all(&self.scan_config, now))
            .unwrap_or_default();
        let target = sessions
            .iter()
            .find(|s| {
                s.reachable && matches!(s.session.phase, SessionPhase::Running | SessionPhase::Waiting)
            })
            .or_else(|| sessions.iter().find(|s| s.reachable))
            .or_else(|| sessions.first())
            .ok_or_else(|| "no active agent session found on this host".to_string())?;
        let project_path =
            (!target.session.project_path.is_empty()).then(|| PathBuf::from(&target.session.project_path));
        let outcome = self.delivery.send_to_session(
            &target.session.client,
            &target.session.id,
            &text,
            project_path.as_ref(),
        );
        let stored = StoredMessage {
            id: outcome.id.clone(),
            session_id: target.session.id.clone(),
            client: target.session.client.clone(),
            text: text.clone(),
            state: outcome.state.clone(),
            reason: outcome.reason.clone(),
            created_at: now,
        };
        let _ = self.storage.save_message(&stored);
        if matches!(stored.state.as_str(), "queued" | "started") {
            if self.pets_active.lock().map(|g| *g).unwrap_or(true) {
                if let Ok(mut pets) = self.pets.lock() {
                    let plane = pets.trigger_paper_plane("pip", &target.session.client, &text, now);
                    self.event_bus
                        .publish("pets", json!({ "action": "paper-plane", "plane": plane }));
                }
            }
            self.event_bus
                .publish("channel", json!({ "action": "prompt", "id": outcome.id }));
            Ok(outcome.id)
        } else {
            Err(outcome
                .reason
                .unwrap_or_else(|| format!("delivery state `{}`", outcome.state)))
        }
    }

    fn emit_danmaku_to_pet_stage(&self, event: DanmakuPetEvent) {
        if !self.pets_active.lock().map(|g| *g).unwrap_or(true) {
            return;
        }
        if let Ok(mut pets) = self.pets.lock() {
            let _ = pets.say(
                &PetSayRequest {
                    pet_id: Some("pip".to_string()),
                    text: format!("[弹幕 {}] {}", event.sender, event.text),
                    duration_ms: Some(3600),
                    source_plugin: Some("builtin.im".to_string()),
                },
                now_ms(),
            );
            let stage = pets.stage_state();
            self.event_bus
                .publish("pets", json!({ "action": "say", "stage": stage }));
        }
    }

    fn on_im_event(&self, kind: &str, detail: serde_json::Value) {
        self.event_bus
            .publish("im", json!({ "kind": kind, "detail": detail, "at": now_ms() }));
    }
}

#[derive(Clone)]
pub struct AppState {
    pub config: DaemonConfig,
    pub token: String,
    pub storage: Arc<Storage>,
    pub event_bus: EventBus,
    pub scanner: Arc<Mutex<FlagshipScanner>>,
    pub scan_cache: Arc<RwLock<CachedScanSnapshot>>,
    pub pets: Arc<Mutex<PetDirector>>,
    pub registry: Arc<Mutex<PluginRegistry>>,
    pub delivery: DeliveryRouter,
    pub intel: Arc<IntelEngine>,
    pub mesh: Arc<MeshNode>,
    pub im: Arc<ImHub>,
    pub workbench: Arc<Mutex<WorkbenchState>>,
    pub supervisor: Arc<Mutex<AgentSupervisor>>,
    pub orchestrator: Arc<OrchestratorStore>,
    pub bots: Arc<Mutex<BotCenter>>,
    pub mcp_registry: Arc<Mutex<McpRegistry>>,
    pub mcp_gateway: Arc<crate::mcp_gateway::McpGatewayRuntime>,
    pub agent_runtime: Arc<crate::agent_runtime::AgentRuntimeManager>,
    pub ecosystem: Arc<crate::ecosystem::EcosystemManager>,
    pub computer_use: Arc<crate::computer_use::ComputerUseEngine>,
    pub scan_config: ScanConfig,
    pub scanners_active: Arc<Mutex<bool>>,
    pub usage_active: Arc<Mutex<bool>>,
    pub pets_active: Arc<Mutex<bool>>,
    pub intel_active: Arc<Mutex<bool>>,
}

pub struct RunningDaemon {
    pub port: u16,
    pub mesh_port: u16,
    pub token: String,
    pub deck_home: PathBuf,
    mesh: Option<Arc<MeshNode>>,
    im: Option<Arc<ImHub>>,
    workbench: Arc<Mutex<WorkbenchState>>,
    supervisor: Arc<Mutex<AgentSupervisor>>,
    shutdown_tx: Option<oneshot::Sender<()>>,
    join_handle: Option<tokio::task::JoinHandle<()>>,
}

impl RunningDaemon {
    pub fn mesh_node(&self) -> Option<Arc<MeshNode>> {
        self.mesh.clone()
    }

    pub async fn shutdown(mut self) {
        if let Ok(mut sup) = self.supervisor.lock() {
            sup.stop_all();
        }
        if let Ok(mut wb) = self.workbench.lock() {
            wb.deactivate();
        }
        if let Some(im) = self.im.take() {
            im.shutdown();
        }
        if let Some(m) = self.mesh.take() {
            m.shutdown();
        }
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.await;
        }
        let _ = fs::remove_file(self.deck_home.join("daemon.lock"));
    }
}

impl Drop for RunningDaemon {
    fn drop(&mut self) {
        if let Ok(mut sup) = self.supervisor.lock() {
            sup.stop_all();
        }
        if let Ok(mut wb) = self.workbench.lock() {
            wb.deactivate();
        }
        if let Some(im) = self.im.take() {
            im.shutdown();
        }
        if let Some(m) = self.mesh.take() {
            m.shutdown();
        }
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        let _ = fs::remove_file(self.deck_home.join("daemon.lock"));
    }
}

/// Starts the pure-Rust `magpie-deckd` HTTP/SSE/MCP server on `127.0.0.1:<port>`.
pub async fn start_daemon(config: DaemonConfig) -> Result<RunningDaemon, String> {
    fs::create_dir_all(&config.deck_home).map_err(|e| format!("create deck_home failed: {e}"))?;
    let token = ensure_daemon_token(&config.deck_home)?;
    let storage = Arc::new(Storage::open(&config.deck_home.join("deck.sqlite"))?);

    // Non-destructive first-run migration from ~/.magpie-agents
    let _ = migrate_legacy_magpie_agents(&config.deck_home, &config.agents_home, &storage)?;

    let disabled_plugins = storage.list_disabled_plugins().unwrap_or_default();
    let scanners_active = Arc::new(Mutex::new(false));
    let usage_active = Arc::new(Mutex::new(false));
    let pets_active = Arc::new(Mutex::new(false));
    let intel_active = Arc::new(Mutex::new(false));

    let mut registry = PluginRegistry::new();
    registry.register(Box::new(flag_backed_builtin(
        builtin_manifest(
            "builtin.scanners",
            "27-Client Scanners & 108+ Registry",
            "27 类会话扫描与 108+ Agent 发现",
            vec![PluginPermission::SessionsRead],
            true,
        ),
        Arc::clone(&scanners_active),
        2_400_000,
    )))?;
    registry.register(Box::new(flag_backed_builtin(
        builtin_manifest(
            "builtin.usage-ledger",
            "Usage & Pricing Ledger",
            "额度与算力账簿",
            vec![PluginPermission::SessionsRead],
            true,
        ),
        Arc::clone(&usage_active),
        1_200_000,
    )))?;
    registry.register(Box::new(flag_backed_builtin(
        builtin_manifest(
            "builtin.hud-pet-stage",
            "HUD & Multi-Pet Stage",
            "灵动 HUD 与多桌宠舞台",
            vec![PluginPermission::PetStageControl],
            true,
        ),
        Arc::clone(&pets_active),
        1_600_000,
    )))?;
    registry.register(Box::new(flag_backed_builtin(
        builtin_manifest(
            "builtin.intel-radar",
            "Multi-Source Intel Radar",
            "多源情报雷达与重置共识",
            vec![PluginPermission::NetworkOutbound],
            true,
        ),
        Arc::clone(&intel_active),
        1_400_000,
    )))?;
    registry.register(Box::new(mesh_plugin()))?;
    registry.register(Box::new(wearable_plugin()))?;
    registry.register(Box::new(im_plugin()))?;
    let workbench = Arc::new(Mutex::new(WorkbenchState::default()));
    registry.register(Box::new(LazyWorkbenchPlugin::new(Arc::clone(&workbench))))?;
    registry.start_startup_plugins(&disabled_plugins);
    registry.load_installed_external_plugins(&config.deck_home, &disabled_plugins);

    let channel_dir = channel_root(&config.agents_home);
    let scan_config = ScanConfig {
        home_dir: config.agents_home.clone(),
        dsh_sessions_dir: match std::env::var_os("DSH_HOME") {
            Some(given) => {
                let p = PathBuf::from(given);
                let under = p.join("sessions");
                if under.exists() || !p.exists() {
                    under
                } else {
                    p
                }
            }
            None => config.agents_home.join(".dsh").join("sessions"),
        },
        gemini_home: std::env::var_os("GEMINI_CLI_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| config.agents_home.join(".gemini")),
        channel_dir: channel_dir.clone(),
        environment_id: config.environment_id.clone(),
        host_label: config.host_name.clone(),
    };

    let event_bus = EventBus::with_storage(Arc::clone(&storage), config.environment_id.clone());
    let scanner = Arc::new(Mutex::new(FlagshipScanner::new()));
    let scan_cache = Arc::new(RwLock::new(CachedScanSnapshot::default()));
    let delivery = DeliveryRouter::new(config.agents_home.clone(), channel_dir);
    let mesh_requested_port = std::env::var("MAGPIE_DECK_MESH_PORT")
        .ok()
        .and_then(|v| v.parse::<u16>().ok())
        .unwrap_or(if config.http_port == 0 { 0 } else { 3479 });
    let initial_peers = storage.list_mesh_peers().unwrap_or_default();
    let mesh_delegate_cell: Arc<Mutex<Option<AppState>>> = Arc::new(Mutex::new(None));
    let mesh_delegate = Arc::new(CoreMeshDelegate {
        environment_id: config.environment_id.clone(),
        host_name: config.host_name.clone(),
        storage: Arc::clone(&storage),
        scanner: Arc::clone(&scanner),
        delivery: delivery.clone(),
        workbench: Arc::clone(&workbench),
        scan_config: scan_config.clone(),
        event_bus: event_bus.clone(),
        app_state: Arc::clone(&mesh_delegate_cell),
    });
    let mesh = match MeshNode::start(
        &config.deck_home,
        config.environment_id.clone(),
        config.host_name.clone(),
        mesh_requested_port,
        initial_peers.clone(),
        mesh_delegate.clone(),
    )
    .await
    {
        Ok(m) => m,
        Err(_) => {
            MeshNode::start(
                &config.deck_home,
                config.environment_id.clone(),
                config.host_name.clone(),
                0,
                initial_peers,
                mesh_delegate,
            )
            .await?
        }
    };
    let mesh_port = mesh.mesh_port;
    if let Some(relay_cfg) = magpie_mesh::RelayHostConfig::from_env() {
        let _ = mesh.start_relay_host(relay_cfg);
    }
    let pets = Arc::new(Mutex::new(PetDirector::new(960.0)));
    let im_delegate_cell: Arc<Mutex<Option<AppState>>> = Arc::new(Mutex::new(None));
    let im_delegate = Arc::new(CoreImDelegate {
        storage: Arc::clone(&storage),
        scanner: Arc::clone(&scanner),
        delivery: delivery.clone(),
        scan_config: scan_config.clone(),
        pets: Arc::clone(&pets),
        pets_active: Arc::clone(&pets_active),
        event_bus: event_bus.clone(),
        mesh: Arc::clone(&mesh),
        app_state: Arc::clone(&im_delegate_cell),
    });
    let im = ImHub::new(im_delegate);
    if let Ok(Some(saved_im)) = storage.load_kv_json("im_config") {
        if let Ok(mut parsed_cfg) = serde_json::from_str::<ImChannelConfig>(&saved_im) {
            let _ = unprotect_im_config(&mut parsed_cfg);
            im.update_config(parsed_cfg);
        }
    }
    let supervisor = Arc::new(Mutex::new(AgentSupervisor::with_log_dir(
        config.deck_home.join("logs").join("instances"),
    )));
    let orchestrator = Arc::new(OrchestratorStore::open(&config.deck_home.join("orchestrator.sqlite"))?);
    let bots = Arc::new(Mutex::new(BotCenter::open(&config.deck_home)?));
    let mcp_registry = Arc::new(Mutex::new(McpRegistry::open(&config.deck_home)?));
    let mcp_gateway = Arc::new(crate::mcp_gateway::McpGatewayRuntime::new());
    let agent_runtime = Arc::new(crate::agent_runtime::AgentRuntimeManager::open(
        &config.deck_home,
    )?);
    let ecosystem = Arc::new(crate::ecosystem::EcosystemManager::new(&config.deck_home));
    let computer_use = Arc::new(crate::computer_use::ComputerUseEngine::new(
        agent_runtime.leases.clone(),
    ));

    let state = AppState {
        config: config.clone(),
        token: token.clone(),
        storage,
        event_bus,
        scanner,
        scan_cache,
        pets,
        registry: Arc::new(Mutex::new(registry)),
        delivery,
        intel: Arc::new(IntelEngine::new()),
        mesh: Arc::clone(&mesh),
        im: Arc::clone(&im),
        workbench: Arc::clone(&workbench),
        supervisor: Arc::clone(&supervisor),
        orchestrator,
        bots,
        mcp_registry,
        mcp_gateway,
        agent_runtime,
        ecosystem,
        computer_use,
        scan_config,
        scanners_active,
        usage_active,
        pets_active,
        intel_active,
    };
    if let Ok(mut guard) = mesh_delegate_cell.lock() {
        *guard = Some(state.clone());
    }
    if let Ok(mut guard) = im_delegate_cell.lock() {
        *guard = Some(state.clone());
    }

    let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], config.http_port)))
        .await
        .map_err(|e| format!("bind 127.0.0.1:{} failed: {e}", config.http_port))?;
    let bound_port = listener
        .local_addr()
        .map_err(|e| e.to_string())?
        .port();

    let lock = DaemonLock {
        version: BRIDGE_PROTOCOL_VERSION,
        pid: std::process::id(),
        environment_id: config.environment_id.clone(),
        host_name: config.host_name.clone(),
        http_port: bound_port,
        ws_port: mesh_port,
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
            "mcp-gateway-streamable-v1".to_string(),
        ],
        started_at: now_ms(),
    };
    let lock_json = serde_json::to_string_pretty(&lock).map_err(|e| e.to_string())?;
    fs::write(config.deck_home.join("daemon.lock"), lock_json)
        .map_err(|e| format!("write daemon.lock failed: {e}"))?;

    let protected = protected_router()
        .layer(middleware::from_fn_with_state(
            state.clone(),
            require_bearer_auth,
        ))
        .with_state(state.clone());

    let wecom_public = public_im_router().with_state(state.clone());
    let oauth_public = crate::routes::public_oauth_router().with_state(state.clone());
    let app = Router::new()
        .merge(protected)
        .merge(wecom_public)
        .merge(oauth_public);

    let (tx, mut rx) = oneshot::channel::<()>();
    let bg_state = state;
    let join_handle = tokio::spawn(async move {
        let server_fut = axum::serve(listener, app);
        let sync_loop = async {
            let mut ticker = tokio::time::interval(Duration::from_secs(2));
            ticker.tick().await;
            let mut tick_count: u64 = 0;
            let mut last_sessions_digest = String::new();
            let mut last_agents_digest = String::new();
            loop {
                ticker.tick().await;
                tick_count = tick_count.wrapping_add(1);
                let (snap, asks_changed, usage_inserted) =
                    refresh_scan_cache_with_delta(&bg_state).await;

                let sessions_digest = snap
                    .sessions
                    .iter()
                    .map(|s| {
                        format!(
                            "{}:{}:{:?}:{}:{}",
                            s.session.id,
                            s.session.updated_at,
                            s.session.phase,
                            s.session.last_seq,
                            s.session.title
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("|");
                if sessions_digest != last_sessions_digest {
                    let emit = !last_sessions_digest.is_empty();
                    last_sessions_digest = sessions_digest;
                    if emit {
                        bg_state.event_bus.publish(
                            "sessions",
                            json!({ "action": "sync", "count": snap.sessions.len() }),
                        );
                    }
                }

                if usage_inserted > 0 {
                    bg_state.event_bus.publish(
                        "usage",
                        json!({ "action": "ledger-sync", "inserted": usage_inserted }),
                    );
                }

                if let Ok(sup) = bg_state.supervisor.lock() {
                    let instances = sup.list();
                    for inst in &instances {
                        let _ = bg_state.storage.upsert_agent_instance(inst);
                    }
                    let agents_digest = instances
                        .iter()
                        .map(|inst| {
                            format!(
                                "{}:{}:{}:{}",
                                inst.id,
                                inst.status,
                                inst.updated_at,
                                inst.exit_code.map(|c| c.to_string()).unwrap_or_default()
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("|");
                    if agents_digest != last_agents_digest {
                        let emit = !last_agents_digest.is_empty();
                        last_agents_digest = agents_digest;
                        if emit {
                            bg_state.event_bus.publish(
                                "agents",
                                json!({ "action": "sync", "count": instances.len() }),
                            );
                        }
                    }
                }
                if bg_state.pets_active.lock().map(|g| *g).unwrap_or(false) {
                    let lang = bg_state
                        .storage
                        .load_settings()
                        .ok()
                        .flatten()
                        .map(|s| s.language)
                        .unwrap_or_else(|| "zh".to_string());
                    let now = now_ms();
                    if let Ok(mut pets) = bg_state.pets.lock() {
                        let ticked = pets.tick_physics(0.25, now);
                        let social = pets.maybe_social_encounter(&lang, now);
                        if ticked || social {
                            let stage = pets.stage_state();
                            bg_state.event_bus.publish(
                                "pets",
                                json!({ "action": if social { "social" } else { "tick" }, "stage": stage }),
                            );
                        }
                    }
                }
                if tick_count.is_multiple_of(30) {
                    let _ = bg_state.storage.prune_events_keep_latest(10_000);
                    let bots_arc = Arc::clone(&bg_state.bots);
                    let bus = bg_state.event_bus.clone();
                    let now = now_ms();
                    let _ = tokio::task::spawn_blocking(move || {
                        if let Ok(mut center) = bots_arc.lock() {
                            let logs = center.tick_due_automations(now);
                            for log in logs {
                                bus.publish_with_meta(
                                    "bots",
                                    Some(&log.rule_id),
                                    json!({ "action": "automation-run", "run": log }),
                                    None,
                                );
                            }
                        }
                    })
                    .await;
                }
                if asks_changed || !bg_state.mesh.list_peer_statuses().is_empty() {
                    broadcast_local_snapshot_from(&bg_state, &snap.sessions);
                }
            }
        };
        tokio::select! {
            _ = server_fut => {}
            _ = sync_loop => {}
            _ = &mut rx => {}
        }
    });

    Ok(RunningDaemon {
        port: bound_port,
        mesh_port,
        token,
        deck_home: config.deck_home,
        mesh: Some(mesh),
        im: Some(im),
        workbench,
        supervisor,
        shutdown_tx: Some(tx),
        join_handle: Some(join_handle),
    })
}

pub fn is_allowed_local_origin(origin: &str) -> bool {
    let trimmed = origin.trim();
    if matches!(
        trimmed,
        "http://tauri.localhost"
            | "https://tauri.localhost"
            | "tauri://localhost"
            | "http://localhost"
            | "http://127.0.0.1"
    ) {
        return true;
    }
    for prefix in ["http://localhost:", "http://127.0.0.1:"] {
        if let Some(port_part) = trimmed.strip_prefix(prefix) {
            return !port_part.is_empty() && port_part.bytes().all(|b| b.is_ascii_digit());
        }
    }
    false
}

fn attach_cors_headers(headers: &mut HeaderMap, origin: &str) {
    use axum::http::header::{HeaderValue, ACCESS_CONTROL_ALLOW_ORIGIN, VARY};
    if let Ok(val) = HeaderValue::from_str(origin) {
        headers.insert(ACCESS_CONTROL_ALLOW_ORIGIN, val);
    }
    headers.insert(VARY, HeaderValue::from_static("Origin"));
}

async fn require_bearer_auth(
    State(state): State<AppState>,
    headers: HeaderMap,
    mut req: Request<Body>,
    next: Next,
) -> Response {
    use axum::http::header::{
        HeaderValue, ACCESS_CONTROL_ALLOW_HEADERS, ACCESS_CONTROL_ALLOW_METHODS,
        ACCESS_CONTROL_MAX_AGE, ORIGIN,
    };
    use axum::http::Method;

    let origin = headers
        .get(ORIGIN)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let allowed_origin = origin.as_deref().filter(|o| is_allowed_local_origin(o));

    if req.method() == Method::OPTIONS {
        return match allowed_origin {
            Some(valid) => {
                let mut res = StatusCode::NO_CONTENT.into_response();
                let h = res.headers_mut();
                attach_cors_headers(h, valid);
                h.insert(
                    ACCESS_CONTROL_ALLOW_METHODS,
                    HeaderValue::from_static("GET, POST, PATCH, DELETE, OPTIONS"),
                );
                h.insert(
                    ACCESS_CONTROL_ALLOW_HEADERS,
                    HeaderValue::from_static("Authorization, Content-Type, Accept, Mcp-Session-Id"),
                );
                h.insert(ACCESS_CONTROL_MAX_AGE, HeaderValue::from_static("600"));
                res
            }
            None => (
                StatusCode::FORBIDDEN,
                Json(json!({
                    "ok": false,
                    "code": "ORIGIN_FORBIDDEN",
                    "error": "CORS preflight rejected for untrusted origin"
                })),
            )
                .into_response(),
        };
    }

    let bearer_tok = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(str::trim);
    let host_header_ok = bearer_tok.is_some_and(|t| t == state.token);
    // Browser WebSocket upgrades cannot pass custom Authorization headers; allow exact ?token= strictly on PTY WS route with CSWSH Origin check.
    let ws_query_ok = !host_header_ok
        && (origin.is_none() || allowed_origin.is_some())
        && req.uri().path().starts_with("/api/workbench/pty/")
        && req.uri().path().ends_with("/ws")
        && req.uri().query().is_some_and(|q| {
            q.split('&')
                .filter_map(|kv| kv.strip_prefix("token="))
                .any(|t| t == state.token)
        });

    let mut res = if host_header_ok || ws_query_ok {
        req.extensions_mut()
            .insert(crate::mcp_gateway::ResolvedMcpPrincipal::HostAdmin);
        next.run(req).await
    } else if let Some(raw_tok) = bearer_tok {
        match crate::mcp_gateway::authenticate_scoped_gateway_token(&state.storage, raw_tok) {
            Ok(Some(client_rec)) => {
                if req.uri().path() != "/mcp" {
                    (
                        StatusCode::FORBIDDEN,
                        Json(json!({
                            "ok": false,
                            "code": "SCOPED_TOKEN_MCP_ONLY",
                            "error": "External scoped gateway tokens are restricted exclusively to POST/DELETE /mcp"
                        })),
                    )
                        .into_response()
                } else {
                    req.extensions_mut()
                        .insert(crate::mcp_gateway::ResolvedMcpPrincipal::ScopedClient(
                            Box::new(client_rec),
                        ));
                    next.run(req).await
                }
            }
            Err((code, err_msg)) => (
                StatusCode::UNAUTHORIZED,
                Json(json!({
                    "ok": false,
                    "code": code,
                    "error": err_msg
                })),
            )
                .into_response(),
            Ok(None) => (
                StatusCode::UNAUTHORIZED,
                Json(json!({
                    "ok": false,
                    "code": "UNAUTHORIZED",
                    "error": "Invalid or missing bearer token"
                })),
            )
                .into_response(),
        }
    } else {
        (
            StatusCode::UNAUTHORIZED,
            Json(json!({
                "ok": false,
                "code": "UNAUTHORIZED",
                "error": "Invalid or missing bearer token"
            })),
        )
            .into_response()
    };

    if let Some(valid) = allowed_origin {
        attach_cors_headers(res.headers_mut(), valid);
    }
    res
}

pub fn sync_usage_ledger_blocking(state: &AppState) -> usize {
    if !state.usage_active.lock().map(|g| *g).unwrap_or(true) {
        return 0;
    }
    let offset = state
        .storage
        .get_meta_counter("usage_jsonl_offset")
        .ok()
        .flatten()
        .unwrap_or(0);
    let (entries, new_offset) = parse_ledger_incremental(&state.config.agents_home, offset);
    let inserted = if !entries.is_empty() {
        state.storage.insert_usage_entries(&entries).unwrap_or(0)
    } else {
        0
    };
    if new_offset != offset {
        let _ = state.storage.set_meta_counter("usage_jsonl_offset", new_offset);
    }
    inserted
}

fn scan_and_sync_blocking(state: &AppState) -> (CachedScanSnapshot, bool, usize) {
    let now = now_ms();
    let scanners_on = state.scanners_active.lock().map(|g| *g).unwrap_or(true);
    let sessions = if scanners_on {
        state
            .scanner
            .lock()
            .map(|mut s| s.scan_all(&state.scan_config, now))
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    for s in &sessions {
        let _ = state.storage.upsert_session(&s.session);
    }

    let agents = detect_all_agents(&state.scan_config, now);
    let asks_changed = sync_channel_asks_internal(state, false);
    let usage_inserted = sync_usage_ledger_blocking(state);

    if state.pets_active.lock().map(|g| *g).unwrap_or(true) {
        let pending = state.storage.list_pending_asks().unwrap_or_default();
        let settings = state
            .storage
            .load_settings()
            .ok()
            .flatten()
            .unwrap_or_default();
        let unified: Vec<_> = sessions.iter().map(|s| s.session.clone()).collect();
        if let Ok(mut pets) = state.pets.lock() {
            if pets.sync_from_state(&unified, &pending, &settings.language, now) {
                let stage = pets.stage_state();
                state
                    .event_bus
                    .publish("pets", json!({ "action": "sync", "stage": stage }));
            }
        }
    }

    (
        CachedScanSnapshot {
            scanned_at_ms: now,
            sessions,
            agents,
        },
        asks_changed,
        usage_inserted,
    )
}

async fn refresh_scan_cache_with_delta(state: &AppState) -> (CachedScanSnapshot, bool, usize) {
    let st = state.clone();
    let (snap, asks_changed, usage_inserted) =
        tokio::task::spawn_blocking(move || scan_and_sync_blocking(&st))
            .await
            .unwrap_or_else(|_| (CachedScanSnapshot::default(), false, 0));
    {
        let mut guard = state.scan_cache.write().await;
        *guard = snap.clone();
    }
    (snap, asks_changed, usage_inserted)
}

fn merge_managed_sessions(
    state: &AppState,
    mut sessions: Vec<ScannedSession>,
) -> Vec<ScannedSession> {
    if let Ok(managed) = state.storage.list_managed_sessions(&state.config.host_name) {
        for u in managed {
            if sessions.iter().any(|s| s.session.id == u.id) {
                continue;
            }
            sessions.push(ScannedSession {
                file: None,
                reachable: true,
                reason: "managed-deck".to_string(),
                rule: None,
                waiting: None,
                mtime_ms: u.updated_at,
                session: u,
            });
        }
    }
    sessions.sort_by(|a, b| b.session.updated_at.cmp(&a.session.updated_at));
    sessions
}

pub async fn get_cached_or_fresh_sessions(
    state: &AppState,
    force_refresh: bool,
) -> Vec<ScannedSession> {
    if !force_refresh {
        let guard = state.scan_cache.read().await;
        if guard.scanned_at_ms > 0
            && now_ms().saturating_sub(guard.scanned_at_ms) <= SCAN_CACHE_TTL_MS
        {
            return merge_managed_sessions(state, guard.sessions.clone());
        }
    }
    let scanned = refresh_scan_cache_with_delta(state).await.0.sessions;
    merge_managed_sessions(state, scanned)
}

pub async fn get_cached_or_fresh_sessions_with_remote(
    state: &AppState,
    force_refresh: bool,
) -> Vec<ScannedSession> {
    let mut all = get_cached_or_fresh_sessions(state, force_refresh).await;
    let remote = state.mesh.aggregated_remote_sessions();
    for u in remote {
        if u.environment_id == state.config.environment_id {
            continue;
        }
        all.push(ScannedSession {
            file: None,
            reachable: true,
            reason: "remote-mesh-sync".to_string(),
            rule: None,
            waiting: None,
            mtime_ms: u.updated_at,
            session: u,
        });
    }
    all
}

pub async fn get_cached_or_fresh_agents(
    state: &AppState,
    force_refresh: bool,
) -> Vec<DetectedAgent> {
    if !force_refresh {
        let guard = state.scan_cache.read().await;
        if guard.scanned_at_ms > 0
            && now_ms().saturating_sub(guard.scanned_at_ms) <= SCAN_CACHE_TTL_MS
        {
            return guard.agents.clone();
        }
    }
    refresh_scan_cache_with_delta(state).await.0.agents
}

pub fn broadcast_local_snapshot_from(state: &AppState, sessions: &[ScannedSession]) {
    let now = now_ms();
    let unified: Vec<_> = sessions.iter().map(|x| x.session.clone()).collect();
    let asks = state.storage.list_pending_asks().unwrap_or_default();
    let quotas = snapshot_quotas_value(&state.config.agents_home, now);
    state.mesh.broadcast_snapshot(NodeSnapshotPayload {
        environment_id: state.config.environment_id.clone(),
        host_label: state.config.host_name.clone(),
        at: now,
        sessions: unified,
        asks,
        quotas,
        ..Default::default()
    });
}

fn sync_channel_asks_internal(state: &AppState, broadcast_on_change: bool) -> bool {
    let root = &state.scan_config.channel_dir;
    let now = now_ms();
    let _ = state.storage.expire_stale_asks(now);
    let mut inserted_any = false;
    for ch_ask in pending_asks(root) {
        if state
            .storage
            .get_ask(&ch_ask.id)
            .ok()
            .flatten()
            .is_some()
        {
            continue;
        }
        let Ok(fence) = state.storage.next_fence_token() else {
            continue;
        };
        let risk_level = classify_command_risk(&ch_ask.tool_name, &ch_ask.arguments);
        let summary = if !ch_ask.reason.is_empty() {
            ch_ask.reason.clone()
        } else if !ch_ask.tool_name.is_empty() {
            format!("{} {}", ch_ask.tool_name, ch_ask.arguments)
                .chars()
                .take(120)
                .collect()
        } else {
            "Agent approval requested".to_string()
        };
        let ask = ApprovalAsk {
            ask_id: ch_ask.id,
            session_id: ch_ask.session_id,
            environment_id: state.config.environment_id.clone(),
            kind: if ch_ask.kind == "question" {
                AskKind::Question
            } else {
                AskKind::Approval
            },
            fence_token: fence,
            tool_name: ch_ask.tool_name,
            summary,
            raw_args: ch_ask.arguments,
            risk_level,
            status: AskStatus::Pending,
            created_at: ch_ask.at.unwrap_or(now),
            expires_at: ch_ask.at.unwrap_or(now) + 10 * 60 * 1000,
            resolved_at: None,
        };
        if state.storage.create_ask(&ask).is_ok() {
            inserted_any = true;
        }
    }
    if inserted_any {
        state
            .event_bus
            .publish("asks", json!({ "action": "synced", "at": now }));
        if broadcast_on_change {
            let asks = state.storage.list_pending_asks().unwrap_or_default();
            let quotas = snapshot_quotas_value(&state.config.agents_home, now);
            state.mesh.broadcast_snapshot(NodeSnapshotPayload {
                environment_id: state.config.environment_id.clone(),
                host_label: state.config.host_name.clone(),
                at: now,
                sessions: Vec::new(),
                asks,
                quotas,
                ..Default::default()
            });
        }
    }
    inserted_any
}

pub fn sync_channel_asks(state: &AppState) -> bool {
    sync_channel_asks_internal(state, true)
}

fn build_start_folders(sessions: &[ScannedSession]) -> Value {
    let mut map = serde_json::Map::new();
    for client in ["claude", "codex", "opencode"] {
        let mut folders = Vec::new();
        for s in sessions {
            if s.session.client != client || s.session.project_path.is_empty() {
                continue;
            }
            if !folders.contains(&s.session.project_path) && folders.len() < 8 {
                folders.push(s.session.project_path.clone());
            }
        }
        if !folders.is_empty() {
            map.insert(
                client.to_string(),
                json!({ "folders": folders, "withoutFolder": true, "app": "" }),
            );
        }
    }
    Value::Object(map)
}

fn decision_to_channel_value(req: &DecisionRequest) -> Option<Value> {
    match req.action {
        DecisionAction::AllowOnce => Some(json!("allowed-once")),
        DecisionAction::AllowAlways => Some(json!("allowed-always")),
        DecisionAction::Deny => Some(json!("rejected")),
        DecisionAction::Answer => req.answer_text.as_deref().and_then(|raw| {
            serde_json::from_str::<Value>(raw)
                .ok()
                .or_else(|| Some(json!({ "answers": [{ "id": "q1", "selected": [raw] }] })))
        }),
    }
}

pub fn build_state_payload(state: &AppState, sessions: &[ScannedSession]) -> Value {
    let running = sessions
        .iter()
        .filter(|s| matches!(s.session.phase, SessionPhase::Running | SessionPhase::Waiting))
        .count();
    let mut by_client: HashMap<String, usize> = HashMap::new();
    for s in sessions {
        *by_client.entry(s.session.client.clone()).or_insert(0) += 1;
    }
    let messages = state.storage.list_messages(50).unwrap_or_default();
    json!({
        "at": now_ms(),
        "environmentId": state.config.environment_id,
        "hostLabel": state.config.host_name,
        "total": sessions.len(),
        "running": running,
        "byClient": by_client,
        "sessions": sessions,
        "startFolders": build_start_folders(sessions),
        "messages": messages,
    })
}

pub async fn perform_send_message(
    state: &AppState,
    to: &str,
    text: &str,
) -> Result<StoredMessage, (StatusCode, Value)> {
    if text.trim().is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            json!({
                "ok": false,
                "code": "INVALID_MCP_ARGS",
                "error": "Missing required field: text"
            }),
        ));
    }

    let mut sessions = get_cached_or_fresh_sessions(state, false).await;
    if !sessions.iter().any(|s| s.session.id == to) {
        sessions = get_cached_or_fresh_sessions(state, true).await;
    }
    let target = sessions.iter().find(|s| s.session.id == to);
    let (mut client, project_path) = match target {
        Some(s) => (
            s.session.client.clone(),
            (!s.session.project_path.is_empty()).then(|| PathBuf::from(&s.session.project_path)),
        ),
        None => ("unknown".to_string(), None),
    };

    let outcome = if target.is_some() {
        let delivery = state.delivery.clone();
        let client_owned = client.clone();
        let to_owned = to.to_string();
        let text_owned = text.to_string();
        let proj_owned = project_path.clone();
        tokio::task::spawn_blocking(move || {
            delivery.send_to_session(&client_owned, &to_owned, &text_owned, proj_owned.as_ref())
        })
        .await
        .unwrap_or_else(|e| magpie_delivery::DeliveryOutcome {
            id: format!("msg_{}", uuid::Uuid::new_v4().simple()),
            state: "refused".to_string(),
            session_id: Some(to.to_string()),
            reason: Some(format!("delivery task error: {e}")),
            response_text: None,
        })
    } else if let Some(remote_sess) = state
        .mesh
        .aggregated_remote_sessions()
        .into_iter()
        .find(|s| s.id == to)
    {
        client = remote_sess.client.clone();
        match state
            .mesh
            .send_remote_prompt(
                &remote_sess.environment_id,
                to.to_string(),
                text.to_string(),
            )
            .await
        {
            Ok(out) => magpie_delivery::DeliveryOutcome {
                id: out
                    .message_id
                    .unwrap_or_else(|| format!("msg_{}", uuid::Uuid::new_v4().simple())),
                state: out.state,
                session_id: Some(to.to_string()),
                reason: out.reason,
                response_text: None,
            },
            Err(err) => magpie_delivery::DeliveryOutcome {
                id: format!("msg_{}", uuid::Uuid::new_v4().simple()),
                state: "refused".to_string(),
                session_id: Some(to.to_string()),
                reason: Some(err),
                response_text: None,
            },
        }
    } else {
        magpie_delivery::DeliveryOutcome {
            id: format!("msg_{}", uuid::Uuid::new_v4().simple()),
            state: "refused".to_string(),
            session_id: Some(to.to_string()),
            reason: Some(format!("session `{to}` not found on this host")),
            response_text: None,
        }
    };

    let stored = StoredMessage {
        id: outcome.id,
        session_id: to.to_string(),
        client: client.clone(),
        text: text.to_string(),
        state: outcome.state.clone(),
        reason: outcome.reason,
        created_at: now_ms(),
    };
    let _ = state.storage.save_message(&stored);
    state.event_bus.publish_with_meta(
        "channel",
        Some(&stored.id),
        json!({ "action": "send", "id": stored.id, "sessionId": to, "state": stored.state }),
        None,
    );

    if matches!(stored.state.as_str(), "queued" | "started")
        && state.pets_active.lock().map(|g| *g).unwrap_or(true)
    {
        if let Ok(mut pets) = state.pets.lock() {
            let plane = pets.trigger_paper_plane("pip", &client, text, now_ms());
            state
                .event_bus
                .publish("pets", json!({ "action": "paper-plane", "plane": plane }));
        }
    }

    Ok(stored)
}

pub fn dispatch_post_ask_resolution(
    state: &AppState,
    resolved: &ApprovalAsk,
    req: &DecisionRequest,
) {
    if let Some(gate_id) = resolved.ask_id.strip_prefix("gate_") {
        if let Ok(Some(gate)) = state.orchestrator.find_gate_by_id(gate_id) {
            let approved = !matches!(req.action, DecisionAction::Deny);
            if let Ok((resolved_gate, snapshot)) = state.orchestrator.resolve_decision_gate(
                gate_id,
                gate.fence_token,
                approved,
                req.answer_text.as_deref(),
            ) {
                state.event_bus.publish_with_meta(
                    "collab",
                    Some(&snapshot.run.id),
                    json!({
                        "action": "gate-resolved",
                        "runId": snapshot.run.id,
                        "gate": resolved_gate
                    }),
                    None,
                );
                if approved && snapshot.run.status == "active" {
                    crate::collab_runner::trigger_run_execution(
                        state.clone(),
                        snapshot.run.id.clone(),
                    );
                }
            }
        }
    }

    if resolved.ask_id.starts_with("gwtool_") {
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            let st = state.clone();
            let ask_id = resolved.ask_id.clone();
            let action = req.action;
            let answer_text = req.answer_text.clone();
            handle.spawn(async move {
                crate::mcp_gateway::handle_gateway_tool_ask_resolved(
                    st,
                    ask_id,
                    action,
                    answer_text,
                )
                .await;
            });
        }
    }

    if resolved.ask_id.starts_with("kern_") {
        let _ = state.agent_runtime.resolve_approval(
            &resolved.ask_id,
            req.action,
            req.answer_text.clone(),
        );
    }
}

pub async fn execute_decision(state: &AppState, req: &DecisionRequest) -> Response {
    sync_channel_asks(state);
    let now = now_ms();

    let is_local = state.storage.get_ask(&req.ask_id).ok().flatten().is_some();
    if !is_local {
        if let Some(remote_ask) = state
            .mesh
            .aggregated_remote_asks()
            .into_iter()
            .find(|a| a.ask_id == req.ask_id)
        {
            match state
                .mesh
                .decide_remote_ask(
                    &remote_ask.environment_id,
                    req.ask_id.clone(),
                    req.fence_token,
                    req.action,
                    req.channel,
                    req.answer_text.clone(),
                    req.biometric_verified,
                )
                .await
            {
                Ok(outcome) => {
                    if outcome.ok {
                        state.event_bus.publish(
                            "asks",
                            json!({
                                "action": "resolved",
                                "askId": req.ask_id,
                                "fenceToken": req.fence_token,
                                "remote": true
                            }),
                        );
                        return Json(json!({ "ok": true, "ask": outcome.ask })).into_response();
                    }
                    let status = StatusCode::from_u16(outcome.status)
                        .unwrap_or(StatusCode::BAD_GATEWAY);
                    return (
                        status,
                        Json(json!({
                            "ok": false,
                            "code": outcome.code.unwrap_or_else(|| "REMOTE_DECIDE_ERROR".to_string()),
                            "error": outcome.error.unwrap_or_else(|| "Remote decision failed".to_string()),
                        })),
                    )
                        .into_response();
                }
                Err(err) => {
                    return (
                        StatusCode::BAD_GATEWAY,
                        Json(json!({
                            "ok": false,
                            "code": "MESH_TRANSPORT_ERROR",
                            "error": err,
                        })),
                    )
                        .into_response();
                }
            }
        }
    }

    match state.storage.resolve_ask_atomic(req, now) {
        Ok(resolved) => {
            if let Some(val) = decision_to_channel_value(req) {
                let _ = answer_ask(&resolved.ask_id, &val, &state.scan_config.channel_dir);
            }

            dispatch_post_ask_resolution(state, &resolved, req);

            state.mesh.broadcast_ask_resolved(
                resolved.ask_id.clone(),
                resolved.status,
                resolved.fence_token,
            );
            state.event_bus.publish(
                "asks",
                json!({ "action": "resolved", "askId": resolved.ask_id, "fenceToken": resolved.fence_token }),
            );
            state
                .event_bus
                .publish("channel", json!({ "action": "answered", "id": resolved.ask_id }));
            Json(json!({ "ok": true, "ask": resolved })).into_response()
        }
        Err(err) => {
            let status = StatusCode::from_u16(err.http_status())
                .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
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
