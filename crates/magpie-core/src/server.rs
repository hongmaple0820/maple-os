use std::collections::HashMap;
use std::convert::Infallible;
use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::body::{Body, Bytes};
use axum::extract::ws::{Message as WsMessage, WebSocket, WebSocketUpgrade};
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{HeaderMap, Request, StatusCode};
use axum::middleware::{self, Next};
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use futures_util::stream::Stream;
use futures_util::SinkExt;
use magpie_contracts::approvals::{
    ApprovalAsk, AskKind, AskStatus, DecisionAction, DecisionChannel, DecisionError,
    DecisionRequest,
};
use magpie_contracts::bridge::{
    BridgeHandshakeRequest, BridgeHandshakeResponse, DaemonLock, ALL_10_MCP_TOOLS,
    BRIDGE_PROTOCOL_VERSION,
};
use magpie_contracts::honesty::SessionPhase;
use magpie_contracts::plugin::{PetEmoteRequest, PetSayRequest, PluginPermission};
use magpie_contracts::settings::HudSettings;
use magpie_delivery::channel::{
    answer_ask, beat, channel_root, channel_status, pending_asks, prompt_session,
};
use magpie_delivery::DeliveryRouter;
use magpie_im::{
    decrypt_wecom_message, extract_xml_tag, im_plugin, parse_wecom_plaintext,
    verify_wecom_signature, DanmakuPetEvent, ImBindingEntry, ImChannel, ImChannelConfig,
    ImDelegate, ImHub,
};
use magpie_intel::IntelEngine;
use magpie_mesh::{
    mesh_plugin, MeshDelegate, MeshNode, MeshWireMessage, NodeSnapshotPayload, PromptRpcOutcome,
    PtySpawnRpcOutcome,
};
use magpie_pets::petpack::{
    delete_pack, import_pack_from_dir, list_packs, resolve_pack_asset,
};
use magpie_pets::PetDirector;
use magpie_plugin_host::{builtin_manifest, flag_backed_builtin, PluginRegistry};
use magpie_scanners::{detect_all_agents, FlagshipScanner, ScanConfig, ScannedSession};
use magpie_usage::ledger::summarize_tokens;
use magpie_usage::quotas::{read_provider_quotas, recommend_quotas};
use magpie_wearable::{
    build_compact_frame, build_tier1_notification, parse_wearable_quick_reply,
    tier_capabilities_summary, wearable_plugin,
};
use magpie_workbench::git_ops::{
    compute_line_diff, create_hidden_checkpoint, create_worktree, list_checkpoints,
    list_file_tree, list_worktrees, remove_worktree, restore_checkpoint,
};
use magpie_workbench::launcher::{build_launch_spec, interrupt_pid, spawn_cli_session};
use magpie_workbench::{LazyWorkbenchPlugin, WorkbenchState};
use rand::RngCore;
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::StreamExt;

use crate::event_bus::EventBus;
use crate::migration::migrate_legacy_magpie_agents;
use crate::risk::classify_command_risk;
use crate::storage::{ImBindingRow, Storage, StoredMessage};

pub const DEFAULT_DAEMON_PORT: u16 = 3478;

fn now_ms() -> u64 {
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
            .or_else(|| std::env::var_os("MAGPIE_DECK_HOME").map(PathBuf::from))
            .unwrap_or_else(|| {
                dirs::home_dir()
                    .unwrap_or_else(|| PathBuf::from("."))
                    .join(".magpie-deck")
            });

        let agents_home = std::env::var_os("MAGPIE_AGENTS_HOME")
            .map(PathBuf::from)
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("."));

        let environment_id = ensure_environment_id(&deck_home);
        let host_name = std::env::var("COMPUTERNAME")
            .or_else(|_| std::env::var("HOSTNAME"))
            .unwrap_or_else(|_| "magpie-deck-host".to_string());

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

struct CoreMeshDelegate {
    environment_id: String,
    host_name: String,
    storage: Arc<Storage>,
    scanner: Arc<Mutex<FlagshipScanner>>,
    delivery: DeliveryRouter,
    workbench: Arc<Mutex<WorkbenchState>>,
    scan_config: ScanConfig,
    event_bus: EventBus,
}

impl MeshDelegate for CoreMeshDelegate {
    fn local_snapshot(&self) -> NodeSnapshotPayload {
        let now = now_ms();
        let sessions = self
            .scanner
            .lock()
            .map(|mut s| {
                s.scan_all(&self.scan_config, now)
                    .into_iter()
                    .map(|x| x.session)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let asks = self.storage.list_pending_asks().unwrap_or_default();
        NodeSnapshotPayload {
            environment_id: self.environment_id.clone(),
            host_label: self.host_name.clone(),
            at: now,
            sessions,
            asks,
            quotas: json!({}),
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
        let sessions = self
            .scanner
            .lock()
            .map(|mut s| s.scan_all(&self.scan_config, now))
            .unwrap_or_default();
        let target = sessions.into_iter().find(|s| s.session.id == session_id);
        let Some(s) = target else {
            return PromptRpcOutcome {
                ok: false,
                state: "refused".to_string(),
                message_id: None,
                reason: Some(format!("session `{session_id}` not found on {}", self.host_name)),
            };
        };
        let project_path = (!s.session.project_path.is_empty()).then(|| PathBuf::from(&s.session.project_path));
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
        PromptRpcOutcome {
            ok,
            state: outcome.state,
            message_id: Some(outcome.id),
            reason: outcome.reason,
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
    event_bus: EventBus,
    mesh: Arc<MeshNode>,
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
        Ok(resolved)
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
            if let Ok(mut pets) = self.pets.lock() {
                let plane = pets.trigger_paper_plane("pip", &target.session.client, &text, now);
                self.event_bus
                    .publish("pets", json!({ "action": "paper-plane", "plane": plane }));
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
    pub pets: Arc<Mutex<PetDirector>>,
    pub registry: Arc<Mutex<PluginRegistry>>,
    pub delivery: DeliveryRouter,
    pub intel: Arc<IntelEngine>,
    pub mesh: Arc<MeshNode>,
    pub im: Arc<ImHub>,
    pub workbench: Arc<Mutex<WorkbenchState>>,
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
    shutdown_tx: Option<oneshot::Sender<()>>,
    join_handle: Option<tokio::task::JoinHandle<()>>,
}

impl RunningDaemon {
    pub fn mesh_node(&self) -> Option<Arc<MeshNode>> {
        self.mesh.clone()
    }

    pub async fn shutdown(mut self) {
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

    let event_bus = EventBus::new();
    let scanner = Arc::new(Mutex::new(FlagshipScanner::new()));
    let delivery = DeliveryRouter::new(config.agents_home.clone(), channel_dir);
    let mesh_requested_port = std::env::var("MAGPIE_DECK_MESH_PORT")
        .ok()
        .and_then(|v| v.parse::<u16>().ok())
        .unwrap_or_else(|| if config.http_port == 0 { 0 } else { 3479 });
    let initial_peers = storage.list_mesh_peers().unwrap_or_default();
    let mesh_delegate = Arc::new(CoreMeshDelegate {
        environment_id: config.environment_id.clone(),
        host_name: config.host_name.clone(),
        storage: Arc::clone(&storage),
        scanner: Arc::clone(&scanner),
        delivery: delivery.clone(),
        workbench: Arc::clone(&workbench),
        scan_config: scan_config.clone(),
        event_bus: event_bus.clone(),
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
        Err(_) => MeshNode::start(
            &config.deck_home,
            config.environment_id.clone(),
            config.host_name.clone(),
            0,
            initial_peers,
            mesh_delegate,
        )
        .await?,
    };
    let mesh_port = mesh.mesh_port;
    let pets = Arc::new(Mutex::new(PetDirector::new(960.0)));
    let im_delegate = Arc::new(CoreImDelegate {
        storage: Arc::clone(&storage),
        scanner: Arc::clone(&scanner),
        delivery: delivery.clone(),
        scan_config: scan_config.clone(),
        pets: Arc::clone(&pets),
        event_bus: event_bus.clone(),
        mesh: Arc::clone(&mesh),
    });
    let im = ImHub::new(im_delegate);
    if let Ok(Some(saved_im)) = storage.load_kv_json("im_config") {
        if let Ok(parsed_cfg) = serde_json::from_str::<ImChannelConfig>(&saved_im) {
            im.update_config(parsed_cfg);
        }
    }

    let state = AppState {
        config: config.clone(),
        token: token.clone(),
        storage,
        event_bus,
        scanner,
        pets,
        registry: Arc::new(Mutex::new(registry)),
        delivery,
        intel: Arc::new(IntelEngine::new()),
        mesh: Arc::clone(&mesh),
        im: Arc::clone(&im),
        workbench: Arc::clone(&workbench),
        scan_config,
        scanners_active,
        usage_active,
        pets_active,
        intel_active,
    };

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
            "im-bus-v1".to_string(),
        ],
        started_at: now_ms(),
    };
    let lock_json = serde_json::to_string_pretty(&lock).map_err(|e| e.to_string())?;
    fs::write(config.deck_home.join("daemon.lock"), lock_json)
        .map_err(|e| format!("write daemon.lock failed: {e}"))?;

    let protected = Router::new()
        .route("/api/bridge/handshake", post(handle_handshake))
        .route("/api/mcp/{tool}", post(handle_mcp_tool))
        .route("/api/state", get(handle_state))
        .route("/api/hud-snapshot", get(handle_hud_snapshot))
        .route("/api/quotas", get(handle_quotas))
        .route("/api/tokens", get(handle_tokens))
        .route("/api/recommendations", get(handle_recommendations))
        .route("/api/agents", get(handle_agents))
        .route("/api/settings", get(handle_get_settings).post(handle_post_settings))
        .route("/api/channel", get(handle_channel))
        .route("/api/asks/answer", post(handle_legacy_ask_answer))
        .route("/api/prompt", post(handle_prompt))
        .route("/api/send", post(handle_send))
        .route("/api/message", get(handle_get_message))
        .route("/api/asks", get(handle_list_asks))
        .route("/api/asks/decide", post(handle_decide_ask))
        .route("/api/plugins", get(handle_list_plugins))
        .route("/api/plugins/install", post(handle_install_plugin))
        .route("/api/plugins/{id}/toggle", post(handle_toggle_plugin))
        .route("/api/plugins/{id}/rpc", post(handle_plugin_rpc))
        .route("/api/plugins/{id}/ui-slot", get(handle_plugin_ui_slot))
        .route("/api/intel/resets", get(handle_intel_resets))
        .route("/api/intel/briefing", get(handle_intel_briefing))
        .route("/api/intel/deals", get(handle_intel_deals))
        .route("/api/intel/health", get(handle_intel_health))
        .route("/api/intel/refresh", post(handle_intel_refresh))
        .route("/api/pets/state", get(handle_pets_state))
        .route("/api/pets/say", post(handle_pets_say))
        .route("/api/pets/emote", post(handle_pets_emote))
        .route("/api/pets/focus-shield", post(handle_pets_focus_shield))
        .route("/api/pets/packs", get(handle_list_petpacks))
        .route("/api/pets/packs/import", post(handle_import_petpack))
        .route("/api/pets/packs/{id}", delete(handle_delete_petpack))
        .route("/api/pets/packs/{id}/asset/{*path}", get(handle_petpack_asset))
        .route("/api/mesh/status", get(handle_mesh_status))
        .route("/api/mesh/pair-qr", post(handle_mesh_pair_qr))
        .route("/api/mesh/pair", post(handle_mesh_pair))
        .route("/api/mesh/peers/{env_id}", delete(handle_mesh_delete_peer))
        .route("/api/wearable/frame", get(handle_wearable_frame))
        .route("/api/wearable/decide", post(handle_wearable_decide))
        .route("/api/im/status", get(handle_im_status))
        .route("/api/im/config", post(handle_im_save_config))
        .route("/api/im/bind-code", post(handle_im_bind_code))
        .route("/api/im/bindings", get(handle_im_list_bindings))
        .route("/api/im/bindings/{id}", delete(handle_im_delete_binding))
        .route("/api/im/workers/onebot/start", post(handle_im_start_onebot))
        .route("/api/im/workers/onebot/stop", post(handle_im_stop_onebot))
        .route("/api/im/workers/bilibili-live/start", post(handle_im_start_bilibili_live))
        .route("/api/im/workers/bilibili-live/stop", post(handle_im_stop_bilibili_live))
        .route("/api/workbench/status", get(handle_workbench_status))
        .route("/api/workbench/activate", post(handle_workbench_activate))
        .route("/api/workbench/tree", get(handle_workbench_tree))
        .route("/api/workbench/diff", get(handle_workbench_diff))
        .route(
            "/api/workbench/worktrees",
            get(handle_workbench_worktrees)
                .post(handle_workbench_create_worktree)
                .delete(handle_workbench_delete_worktree),
        )
        .route(
            "/api/workbench/checkpoints",
            get(handle_workbench_checkpoints).post(handle_workbench_create_checkpoint),
        )
        .route("/api/workbench/checkpoints/restore", post(handle_workbench_restore_checkpoint))
        .route("/api/workbench/launch", post(handle_workbench_launch))
        .route("/api/workbench/interrupt", post(handle_workbench_interrupt))
        .route("/api/workbench/pty", post(handle_workbench_spawn_pty))
        .route("/api/workbench/pty/{id}/input", post(handle_workbench_pty_input))
        .route("/api/workbench/pty/{id}/resize", post(handle_workbench_pty_resize))
        .route("/api/workbench/pty/{id}", delete(handle_workbench_pty_kill))
        .route("/api/workbench/pty/{id}/ws", get(handle_workbench_pty_ws))
        .route("/api/events", get(handle_sse))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            require_bearer_auth,
        ))
        .with_state(state.clone());

    let wecom_public = Router::new()
        .route("/webhook/wecom", get(handle_wecom_verify).post(handle_wecom_inbound))
        .with_state(state.clone());

    let app = Router::new().merge(protected).merge(wecom_public);

    let (tx, mut rx) = oneshot::channel::<()>();
    let bg_state = state;
    let join_handle = tokio::spawn(async move {
        let server_fut = axum::serve(listener, app);
        let sync_loop = async {
            let mut ticker = tokio::time::interval(Duration::from_secs(2));
            ticker.tick().await;
            loop {
                ticker.tick().await;
                let changed = sync_channel_asks(&bg_state);
                if changed || !bg_state.mesh.list_peer_statuses().is_empty() {
                    broadcast_local_snapshot(&bg_state);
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
    use axum::http::header::{
        HeaderValue, ACCESS_CONTROL_ALLOW_ORIGIN, VARY,
    };
    if let Ok(val) = HeaderValue::from_str(origin) {
        headers.insert(ACCESS_CONTROL_ALLOW_ORIGIN, val);
    }
    headers.insert(VARY, HeaderValue::from_static("Origin"));
}

async fn require_bearer_auth(
    State(state): State<AppState>,
    headers: HeaderMap,
    req: Request<Body>,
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
                    HeaderValue::from_static("GET, POST, DELETE, OPTIONS"),
                );
                h.insert(
                    ACCESS_CONTROL_ALLOW_HEADERS,
                    HeaderValue::from_static("Authorization, Content-Type, Accept"),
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

    let expected = format!("Bearer {}", state.token);
    let header_ok = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v == expected);
    // Browser WebSocket upgrades cannot pass custom Authorization headers; allow exact ?token= strictly on PTY WS route with CSWSH Origin check.
    let ws_query_ok = !header_ok
        && (origin.is_none() || allowed_origin.is_some())
        && req.uri().path().starts_with("/api/workbench/pty/")
        && req.uri().path().ends_with("/ws")
        && req.uri().query().is_some_and(|q| {
            q.split('&')
                .filter_map(|kv| kv.strip_prefix("token="))
                .any(|t| t == state.token)
        });
    let ok = header_ok || ws_query_ok;
    let mut res = if !ok {
        (
            StatusCode::UNAUTHORIZED,
            Json(json!({
                "ok": false,
                "code": "UNAUTHORIZED",
                "error": "Invalid or missing bearer token"
            })),
        )
            .into_response()
    } else {
        next.run(req).await
    };

    if let Some(valid) = allowed_origin {
        attach_cors_headers(res.headers_mut(), valid);
    }
    res
}

fn scan_and_sync(state: &AppState) -> Vec<ScannedSession> {
    let now = now_ms();
    let scanners_on = state
        .scanners_active
        .lock()
        .map(|g| *g)
        .unwrap_or(true);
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

    sync_channel_asks(state);

    let pending = state.storage.list_pending_asks().unwrap_or_default();
    let settings = state.storage.load_settings().ok().flatten().unwrap_or_default();
    let unified: Vec<_> = sessions.iter().map(|s| s.session.clone()).collect();
    if let Ok(mut pets) = state.pets.lock() {
        pets.sync_from_state(&unified, &pending, &settings.language, now);
    }

    sessions
}

fn broadcast_local_snapshot(state: &AppState) {
    let now = now_ms();
    let sessions = state
        .scanner
        .lock()
        .map(|mut s| {
            s.scan_all(&state.scan_config, now)
                .into_iter()
                .map(|x| x.session)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let asks = state.storage.list_pending_asks().unwrap_or_default();
    state.mesh.broadcast_snapshot(NodeSnapshotPayload {
        environment_id: state.config.environment_id.clone(),
        host_label: state.config.host_name.clone(),
        at: now,
        sessions,
        asks,
        quotas: json!({}),
    });
}

fn sync_channel_asks(state: &AppState) -> bool {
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
        state.event_bus.publish("asks", json!({ "action": "synced", "at": now }));
        broadcast_local_snapshot(state);
    }
    inserted_any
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

fn scan_local_and_remote(state: &AppState) -> Vec<ScannedSession> {
    let mut all = scan_and_sync(state);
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

fn build_state_payload(state: &AppState, sessions: &[ScannedSession]) -> Value {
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

async fn perform_send_message(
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
    let sessions = scan_and_sync(state);
    let target = sessions.iter().find(|s| s.session.id == to);
    let (mut client, project_path) = match target {
        Some(s) => (
            s.session.client.clone(),
            (!s.session.project_path.is_empty()).then(|| PathBuf::from(&s.session.project_path)),
        ),
        None => ("unknown".to_string(), None),
    };

    let outcome = if target.is_some() {
        state
            .delivery
            .send_to_session(&client, to, text, project_path.as_ref())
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
            },
            Err(err) => magpie_delivery::DeliveryOutcome {
                id: format!("msg_{}", uuid::Uuid::new_v4().simple()),
                state: "refused".to_string(),
                session_id: Some(to.to_string()),
                reason: Some(err),
            },
        }
    } else {
        magpie_delivery::DeliveryOutcome {
            id: format!("msg_{}", uuid::Uuid::new_v4().simple()),
            state: "refused".to_string(),
            session_id: Some(to.to_string()),
            reason: Some(format!("session `{to}` not found on this host")),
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

    if matches!(stored.state.as_str(), "queued" | "started") {
        if let Ok(mut pets) = state.pets.lock() {
            let plane = pets.trigger_paper_plane("pip", &client, text, now_ms());
            state
                .event_bus
                .publish("pets", json!({ "action": "paper-plane", "plane": plane }));
        }
    }

    Ok(stored)
}

async fn handle_handshake(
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
            "im-bus-v1".to_string(),
        ],
        mcp_tools: ALL_10_MCP_TOOLS.iter().map(|s| (*s).to_string()).collect(),
    })
    .into_response()
}

async fn handle_mcp_tool(
    State(state): State<AppState>,
    AxumPath(tool): AxumPath<String>,
    Json(args): Json<Value>,
) -> impl IntoResponse {
    match tool.as_str() {
        "list_sessions" => {
            let sessions = scan_local_and_remote(&state);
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
            let usage = summarize_tokens(&state.config.agents_home, period, now_ms() as i64);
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
            let settings = state.storage.load_settings().ok().flatten().unwrap_or_default();
            if !state.intel_active.lock().map(|g| *g).unwrap_or(true) {
                return Json(json!({ "at": now_ms(), "enabled": false, "providers": [], "pendingCount": 0, "agreedCount": 0 })).into_response();
            }
            let force = args.get("force").and_then(|v| v.as_bool()).unwrap_or(false);
            Json(state.intel.get_resets(&settings.intel, force).await).into_response()
        }
        "get_ai_briefing" => {
            let settings = state.storage.load_settings().ok().flatten().unwrap_or_default();
            if !state.intel_active.lock().map(|g| *g).unwrap_or(true) {
                return Json(json!({ "at": now_ms(), "enabled": false, "hotTopics": [], "hn": [], "hf": [] })).into_response();
            }
            let force = args.get("force").and_then(|v| v.as_bool()).unwrap_or(false);
            Json(state.intel.get_briefing(&settings.intel, force).await).into_response()
        }
        "get_free_token_deals" => {
            let settings = state.storage.load_settings().ok().flatten().unwrap_or_default();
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

fn merge_settings(current: HudSettings, patch: &Value) -> HudSettings {
    let Ok(mut base) = serde_json::to_value(current) else {
        return HudSettings::default();
    };
    if let (Some(base_obj), Some(patch_obj)) = (base.as_object_mut(), patch.as_object()) {
        for (k, v) in patch_obj {
            if let (Some(existing_sub), Some(patch_sub)) = (
                base_obj.get_mut(k).and_then(|x| x.as_object_mut()),
                v.as_object(),
            ) {
                for (sk, sv) in patch_sub {
                    existing_sub.insert(sk.clone(), sv.clone());
                }
            } else {
                base_obj.insert(k.clone(), v.clone());
            }
        }
    }
    serde_json::from_value(base).unwrap_or_default()
}

async fn handle_state(State(state): State<AppState>) -> impl IntoResponse {
    let sessions = scan_local_and_remote(&state);
    Json(build_state_payload(&state, &sessions))
}

#[derive(Deserialize)]
struct PeriodQuery {
    #[serde(default)]
    period: Option<String>,
}

async fn handle_hud_snapshot(
    State(state): State<AppState>,
    Query(q): Query<PeriodQuery>,
) -> impl IntoResponse {
    let now = now_ms();
    beat(&state.scan_config.channel_dir);
    let sessions = scan_local_and_remote(&state);
    let state_payload = build_state_payload(&state, &sessions);
    let quotas = read_provider_quotas(&state.config.agents_home, now as i64);
    let recs = recommend_quotas(&quotas);
    let period = q.period.as_deref().unwrap_or("24h");
    let tokens = summarize_tokens(&state.config.agents_home, period, now as i64);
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
    let agents = detect_all_agents(&state.scan_config, now);
    let pets_state = state.pets.lock().map(|p| p.stage_state()).ok();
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

async fn handle_quotas(State(state): State<AppState>) -> impl IntoResponse {
    let q = read_provider_quotas(&state.config.agents_home, now_ms() as i64);
    Json(json!({
        "at": q.at,
        "clients": [],
        "providers": q.providers,
        "limitNotices": q.limit_notices,
        "path": q.path
    }))
}

async fn handle_tokens(
    State(state): State<AppState>,
    Query(q): Query<PeriodQuery>,
) -> impl IntoResponse {
    let period = q.period.as_deref().unwrap_or("24h");
    Json(summarize_tokens(
        &state.config.agents_home,
        period,
        now_ms() as i64,
    ))
}

async fn handle_recommendations(State(state): State<AppState>) -> impl IntoResponse {
    let q = read_provider_quotas(&state.config.agents_home, now_ms() as i64);
    Json(json!({
        "at": now_ms(),
        "recommendations": recommend_quotas(&q)
    }))
}

async fn handle_agents(State(state): State<AppState>) -> impl IntoResponse {
    let now = now_ms();
    Json(json!({
        "at": now,
        "agents": detect_all_agents(&state.scan_config, now)
    }))
}

async fn handle_get_settings(State(state): State<AppState>) -> impl IntoResponse {
    let settings = state
        .storage
        .load_settings()
        .ok()
        .flatten()
        .unwrap_or_default();
    Json(settings)
}

async fn handle_post_settings(
    State(state): State<AppState>,
    Json(patch): Json<Value>,
) -> impl IntoResponse {
    let current = state
        .storage
        .load_settings()
        .ok()
        .flatten()
        .unwrap_or_default();
    let saved = merge_settings(current, &patch);
    let _ = state.storage.save_settings(&saved);
    state
        .event_bus
        .publish("settings", json!({ "settings": saved }));
    Json(saved)
}

async fn handle_channel(State(state): State<AppState>) -> impl IntoResponse {
    beat(&state.scan_config.channel_dir);
    sync_channel_asks(&state);
    Json(json!({
        "at": now_ms(),
        "channel": channel_status(&state.scan_config.channel_dir),
        "asks": pending_asks(&state.scan_config.channel_dir),
    }))
}

#[derive(Deserialize)]
struct LegacyAnswerBody {
    id: String,
    value: Value,
}

async fn handle_legacy_ask_answer(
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
struct PromptBody {
    session: String,
    text: String,
}

async fn handle_prompt(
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
struct SendBody {
    #[serde(default)]
    to: String,
    #[serde(default)]
    text: String,
}

async fn handle_send(
    State(state): State<AppState>,
    Json(body): Json<SendBody>,
) -> impl IntoResponse {
    match perform_send_message(&state, &body.to, &body.text).await {
        Ok(msg) => Json(json!(msg)).into_response(),
        Err((code, err)) => (code, Json(err)).into_response(),
    }
}

#[derive(Deserialize)]
struct IdQuery {
    id: String,
}

async fn handle_get_message(
    State(state): State<AppState>,
    Query(q): Query<IdQuery>,
) -> impl IntoResponse {
    match state.storage.get_message(&q.id) {
        Ok(Some(msg)) => Json(json!(msg)).into_response(),
        _ => Json(json!({ "id": q.id, "state": "unknown" })).into_response(),
    }
}

async fn handle_list_asks(State(state): State<AppState>) -> impl IntoResponse {
    sync_channel_asks(&state);
    let mut asks = state.storage.list_pending_asks().unwrap_or_default();
    for r_ask in state.mesh.aggregated_remote_asks() {
        if !asks.iter().any(|a| a.ask_id == r_ask.ask_id) {
            asks.push(r_ask);
        }
    }
    Json(json!({ "at": now_ms(), "asks": asks }))
}

async fn execute_decision(state: &AppState, req: &DecisionRequest) -> Response {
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

async fn handle_decide_ask(
    State(state): State<AppState>,
    Json(req): Json<DecisionRequest>,
) -> impl IntoResponse {
    execute_decision(&state, &req).await
}

async fn handle_list_plugins(State(state): State<AppState>) -> impl IntoResponse {
    let list = state
        .registry
        .lock()
        .map(|r| r.list())
        .unwrap_or_default();
    Json(json!({ "at": now_ms(), "plugins": list }))
}

#[derive(Deserialize)]
struct ToggleBody {
    enabled: bool,
}

async fn handle_toggle_plugin(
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

async fn handle_pets_state(State(state): State<AppState>) -> impl IntoResponse {
    let stage = state
        .pets
        .lock()
        .map(|p| p.stage_state())
        .unwrap_or_else(|_| PetDirector::new(960.0).stage_state());
    Json(stage)
}

async fn handle_pets_say(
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
            Json(json!({ "ok": true })).into_response()
        }
        Err(err) => (
            StatusCode::TOO_MANY_REQUESTS,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

async fn handle_pets_emote(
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
struct FocusShieldBody {
    active: bool,
}

async fn handle_pets_focus_shield(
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

async fn handle_sse(
    State(state): State<AppState>,
) -> Sse<impl Stream<Item = Result<SseEvent, Infallible>>> {
    let hello = tokio_stream::once(Ok(SseEvent::default()
        .event("hello")
        .data(json!({ "ok": true, "at": now_ms() }).to_string())));

    let live = BroadcastStream::new(state.event_bus.subscribe()).filter_map(|msg| match msg {
        Ok(ev) => Some(Ok(SseEvent::default()
            .event(ev.event)
            .data(ev.data.to_string()))),
        Err(_) => None,
    });

    Sse::new(hello.chain(live)).keep_alive(KeepAlive::new().interval(Duration::from_secs(15)))
}

fn local_free_channels(agents_home: &Path) -> Vec<Value> {
    let snap = read_provider_quotas(agents_home, now_ms() as i64);
    let mut rows = Vec::new();
    for p in snap.providers {
        if p.drift.is_some() {
            continue;
        }
        let best = p.windows.iter().find(|w| !w.aside).or_else(|| p.windows.first());
        let Some(w) = best else {
            continue;
        };
        if w.percent.is_none_or(|pct| pct < 95.0) || w.left.is_some() {
            rows.push(json!({
                "provider": p.provider,
                "name": p.name,
                "window": w.name,
                "usedPct": w.percent,
                "left": w.left,
                "resetsAt": w.resets_at,
                "display": w.display,
            }));
        }
    }
    rows.truncate(12);
    rows
}

#[derive(Deserialize)]
struct ForceQuery {
    #[serde(default)]
    force: bool,
}

async fn handle_intel_resets(
    State(state): State<AppState>,
    Query(q): Query<ForceQuery>,
) -> impl IntoResponse {
    let settings = state.storage.load_settings().ok().flatten().unwrap_or_default();
    Json(state.intel.get_resets(&settings.intel, q.force).await)
}

async fn handle_intel_briefing(
    State(state): State<AppState>,
    Query(q): Query<ForceQuery>,
) -> impl IntoResponse {
    let settings = state.storage.load_settings().ok().flatten().unwrap_or_default();
    Json(state.intel.get_briefing(&settings.intel, q.force).await)
}

async fn handle_intel_deals(
    State(state): State<AppState>,
    Query(q): Query<ForceQuery>,
) -> impl IntoResponse {
    let settings = state.storage.load_settings().ok().flatten().unwrap_or_default();
    let local = local_free_channels(&state.config.agents_home);
    Json(state.intel.get_deals(&settings.intel, local, q.force).await)
}

async fn handle_intel_health(State(state): State<AppState>) -> impl IntoResponse {
    let settings = state.storage.load_settings().ok().flatten().unwrap_or_default();
    Json(json!({
        "at": now_ms(),
        "providers": state.intel.health_snapshot(&settings.intel),
    }))
}

async fn handle_intel_refresh(State(state): State<AppState>) -> impl IntoResponse {
    let settings = state.storage.load_settings().ok().flatten().unwrap_or_default();
    let local = local_free_channels(&state.config.agents_home);
    let (resets, briefing, deals) = tokio::join!(
        state.intel.get_resets(&settings.intel, true),
        state.intel.get_briefing(&settings.intel, true),
        state.intel.get_deals(&settings.intel, local, true),
    );
    state.event_bus.publish("intel", json!({ "action": "refreshed" }));
    Json(json!({
        "ok": true,
        "resets": resets,
        "briefing": briefing,
        "deals": deals,
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SourceDirBody {
    source_dir: String,
}

async fn handle_install_plugin(
    State(state): State<AppState>,
    Json(body): Json<SourceDirBody>,
) -> impl IntoResponse {
    let res = state
        .registry
        .lock()
        .map_err(|_| "registry lock poisoned".to_string())
        .and_then(|mut r| r.install_external_plugin(&state.config.deck_home, Path::new(&body.source_dir)));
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
struct PluginRpcBody {
    method: String,
    #[serde(default)]
    params: Value,
}

async fn handle_plugin_rpc(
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

async fn handle_plugin_ui_slot(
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

async fn handle_list_petpacks(State(state): State<AppState>) -> impl IntoResponse {
    let packs = list_packs(&state.config.deck_home);
    Json(json!({ "at": now_ms(), "packs": packs }))
}

async fn handle_import_petpack(
    State(state): State<AppState>,
    Json(body): Json<SourceDirBody>,
) -> impl IntoResponse {
    match import_pack_from_dir(&state.config.deck_home, Path::new(&body.source_dir)) {
        Ok(pack) => {
            state
                .event_bus
                .publish("pets", json!({ "action": "pack-imported", "id": pack.manifest.id }));
            Json(json!({ "ok": true, "pack": pack })).into_response()
        }
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

async fn handle_delete_petpack(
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

async fn handle_petpack_asset(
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

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct PairQrBody {
    #[serde(default)]
    ttl_secs: Option<u64>,
    #[serde(default)]
    include_loopback: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PairUriBody {
    uri: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WearableDecideBody {
    ask_id: String,
    fence_token: u64,
    reply_text: String,
}

async fn handle_mesh_status(State(state): State<AppState>) -> impl IntoResponse {
    let discovery = state.mesh.discovery_report(false);
    let peers = state.mesh.list_peer_statuses();
    Json(json!({
        "at": now_ms(),
        "environmentId": state.mesh.identity.environment_id,
        "hostLabel": state.mesh.host_label,
        "publicKeyHex": state.mesh.identity.public_key_hex,
        "tlsPinSha256": state.mesh.identity.tls_pin_sha256,
        "meshPort": state.mesh.mesh_port,
        "discovery": discovery,
        "peers": peers,
    }))
}

async fn handle_mesh_pair_qr(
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

async fn handle_mesh_pair(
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

async fn handle_mesh_delete_peer(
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

async fn handle_wearable_frame(State(state): State<AppState>) -> impl IntoResponse {
    sync_channel_asks(&state);
    let now = now_ms();
    let sessions = scan_local_and_remote(&state);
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

async fn handle_wearable_decide(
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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RepoQuery {
    repo: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WorktreeDeleteQuery {
    repo: String,
    slug: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ActivateWorkbenchBody {
    enabled: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateWorktreeBody {
    repo: String,
    slug: String,
    #[serde(default)]
    branch: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateCheckpointBody {
    repo: String,
    session_id: String,
    seq: u64,
    #[serde(default)]
    summary: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RestoreCheckpointBody {
    repo: String,
    git_ref: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LaunchCliBody {
    client: String,
    repo: String,
    prompt: String,
    #[serde(default)]
    resume_session_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InterruptPidBody {
    pid: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SpawnPtyBody {
    cwd: String,
    #[serde(default)]
    cols: Option<u16>,
    #[serde(default)]
    rows: Option<u16>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PtyInputBody {
    text: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PtyResizeBody {
    cols: u16,
    rows: u16,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PtyWsQuery {
    #[serde(default)]
    offset: Option<u64>,
}

async fn handle_workbench_status(State(state): State<AppState>) -> impl IntoResponse {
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

async fn handle_workbench_activate(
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

async fn handle_workbench_tree(
    State(state): State<AppState>,
    Query(q): Query<RepoQuery>,
) -> impl IntoResponse {
    if let Err((code, body)) = ensure_workbench_active(&state) {
        return (code, Json(body)).into_response();
    }
    match list_file_tree(Path::new(&q.repo), 250) {
        Ok(entries) => Json(json!({ "ok": true, "entries": entries })).into_response(),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "ok": false, "error": err }))).into_response(),
    }
}

async fn handle_workbench_diff(
    State(state): State<AppState>,
    Query(q): Query<RepoQuery>,
) -> impl IntoResponse {
    if let Err((code, body)) = ensure_workbench_active(&state) {
        return (code, Json(body)).into_response();
    }
    match compute_line_diff(Path::new(&q.repo)) {
        Ok(files) => Json(json!({ "ok": true, "files": files })).into_response(),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "ok": false, "error": err }))).into_response(),
    }
}

async fn handle_workbench_worktrees(
    State(state): State<AppState>,
    Query(q): Query<RepoQuery>,
) -> impl IntoResponse {
    if let Err((code, body)) = ensure_workbench_active(&state) {
        return (code, Json(body)).into_response();
    }
    match list_worktrees(Path::new(&q.repo)) {
        Ok(worktrees) => Json(json!({ "ok": true, "worktrees": worktrees })).into_response(),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "ok": false, "error": err }))).into_response(),
    }
}

async fn handle_workbench_create_worktree(
    State(state): State<AppState>,
    Json(body): Json<CreateWorktreeBody>,
) -> impl IntoResponse {
    if let Err((code, err)) = ensure_workbench_active(&state) {
        return (code, Json(err)).into_response();
    }
    match create_worktree(Path::new(&body.repo), &body.slug, body.branch.as_deref()) {
        Ok(wt) => Json(json!({ "ok": true, "worktree": wt })).into_response(),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "ok": false, "error": err }))).into_response(),
    }
}

async fn handle_workbench_delete_worktree(
    State(state): State<AppState>,
    Query(q): Query<WorktreeDeleteQuery>,
) -> impl IntoResponse {
    if let Err((code, err)) = ensure_workbench_active(&state) {
        return (code, Json(err)).into_response();
    }
    match remove_worktree(Path::new(&q.repo), &q.slug) {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "ok": false, "error": err }))).into_response(),
    }
}

async fn handle_workbench_checkpoints(
    State(state): State<AppState>,
    Query(q): Query<RepoQuery>,
) -> impl IntoResponse {
    if let Err((code, err)) = ensure_workbench_active(&state) {
        return (code, Json(err)).into_response();
    }
    match list_checkpoints(Path::new(&q.repo)) {
        Ok(checkpoints) => Json(json!({ "ok": true, "checkpoints": checkpoints })).into_response(),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "ok": false, "error": err }))).into_response(),
    }
}

async fn handle_workbench_create_checkpoint(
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
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "ok": false, "error": err }))).into_response(),
    }
}

async fn handle_workbench_restore_checkpoint(
    State(state): State<AppState>,
    Json(body): Json<RestoreCheckpointBody>,
) -> impl IntoResponse {
    if let Err((code, err)) = ensure_workbench_active(&state) {
        return (code, Json(err)).into_response();
    }
    match restore_checkpoint(Path::new(&body.repo), &body.git_ref) {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "ok": false, "error": err }))).into_response(),
    }
}

async fn handle_workbench_launch(
    State(state): State<AppState>,
    Json(body): Json<LaunchCliBody>,
) -> impl IntoResponse {
    if let Err((code, err)) = ensure_workbench_active(&state) {
        return (code, Json(err)).into_response();
    }
    let spec = match build_launch_spec(
        &body.client,
        Path::new(&body.repo),
        &body.prompt,
        body.resume_session_id.as_deref(),
    ) {
        Ok(s) => s,
        Err(err) => {
            return (StatusCode::BAD_REQUEST, Json(json!({ "ok": false, "error": err }))).into_response();
        }
    };
    match spawn_cli_session(&spec) {
        Ok(proc_info) => Json(json!({ "ok": true, "process": proc_info })).into_response(),
        Err(err) => (StatusCode::BAD_GATEWAY, Json(json!({ "ok": false, "error": err }))).into_response(),
    }
}

async fn handle_workbench_interrupt(
    State(state): State<AppState>,
    Json(body): Json<InterruptPidBody>,
) -> impl IntoResponse {
    if let Err((code, err)) = ensure_workbench_active(&state) {
        return (code, Json(err)).into_response();
    }
    match interrupt_pid(body.pid) {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "ok": false, "error": err }))).into_response(),
    }
}

async fn handle_workbench_spawn_pty(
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
            w.runtime_mut()?
                .spawn_pty(Path::new(&body.cwd), body.cols.unwrap_or(96), body.rows.unwrap_or(26), None)
        });
    match res {
        Ok(info) => Json(json!({ "ok": true, "pty": info })).into_response(),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "ok": false, "error": err }))).into_response(),
    }
}

async fn handle_workbench_pty_input(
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
        Err(err) => (StatusCode::NOT_FOUND, Json(json!({ "ok": false, "error": err }))).into_response(),
    }
}

async fn handle_workbench_pty_resize(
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
        Err(err) => (StatusCode::NOT_FOUND, Json(json!({ "ok": false, "error": err }))).into_response(),
    }
}

async fn handle_workbench_pty_kill(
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
        Err(err) => (StatusCode::NOT_FOUND, Json(json!({ "ok": false, "error": err }))).into_response(),
    }
}

async fn handle_workbench_pty_ws(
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
        Ok((backlog, rx)) => ws.on_upgrade(move |socket| serve_pty_ws(socket, state, id, backlog, rx)),
        Err(err) => (StatusCode::NOT_FOUND, Json(json!({ "ok": false, "error": err }))).into_response(),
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

fn im_config_public_view(cfg: &ImChannelConfig) -> Value {
    json!({
        "wecomCorpId": cfg.wecom_corp_id,
        "wecomAgentId": cfg.wecom_agent_id,
        "wecomTokenConfigured": !cfg.wecom_token.trim().is_empty(),
        "wecomEncodingAesKeyConfigured": !cfg.wecom_encoding_aes_key.trim().is_empty(),
        "wecomCorpSecretConfigured": !cfg.wecom_corp_secret.trim().is_empty(),
        "onebotWsUrl": cfg.onebot_ws_url,
        "onebotTokenConfigured": !cfg.onebot_access_token.trim().is_empty(),
        "qqOfficialTokenConfigured": !cfg.qq_official_token.trim().is_empty(),
        "bilibiliRoomId": cfg.bilibili_room_id,
        "bilibiliDmEnabled": cfg.bilibili_dm_enabled,
        "wecomWebhookPath": "/webhook/wecom",
    })
}

async fn handle_im_status(State(state): State<AppState>) -> impl IntoResponse {
    let status = state.im.status();
    let cfg = state.im.config();
    let bindings = state.storage.list_im_bindings().unwrap_or_default();
    Json(json!({
        "at": now_ms(),
        "status": status,
        "config": im_config_public_view(&cfg),
        "bindings": bindings,
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ImConfigUpdateBody {
    wecom_token: Option<String>,
    wecom_encoding_aes_key: Option<String>,
    wecom_corp_id: Option<String>,
    wecom_corp_secret: Option<String>,
    wecom_agent_id: Option<i64>,
    onebot_ws_url: Option<String>,
    onebot_access_token: Option<String>,
    qq_official_token: Option<String>,
    bilibili_room_id: Option<u64>,
    bilibili_dm_enabled: Option<bool>,
}

async fn handle_im_save_config(
    State(state): State<AppState>,
    Json(body): Json<ImConfigUpdateBody>,
) -> impl IntoResponse {
    let mut cfg = state.im.config();
    if let Some(v) = body.wecom_token.filter(|s| !s.trim().is_empty()) {
        cfg.wecom_token = v.trim().to_string();
    }
    if let Some(v) = body.wecom_encoding_aes_key.filter(|s| !s.trim().is_empty()) {
        cfg.wecom_encoding_aes_key = v.trim().to_string();
    }
    if let Some(v) = body.wecom_corp_id {
        cfg.wecom_corp_id = v.trim().to_string();
    }
    if let Some(v) = body.wecom_corp_secret.filter(|s| !s.trim().is_empty()) {
        cfg.wecom_corp_secret = v.trim().to_string();
    }
    if let Some(v) = body.wecom_agent_id {
        cfg.wecom_agent_id = v;
    }
    if let Some(v) = body.onebot_ws_url {
        cfg.onebot_ws_url = v.trim().to_string();
    }
    if let Some(v) = body.onebot_access_token.filter(|s| !s.trim().is_empty()) {
        cfg.onebot_access_token = v.trim().to_string();
    }
    if let Some(v) = body.qq_official_token.filter(|s| !s.trim().is_empty()) {
        cfg.qq_official_token = v.trim().to_string();
    }
    if let Some(v) = body.bilibili_room_id {
        cfg.bilibili_room_id = v;
    }
    if let Some(v) = body.bilibili_dm_enabled {
        cfg.bilibili_dm_enabled = v;
    }

    if let Ok(serialized) = serde_json::to_string(&cfg) {
        let _ = state.storage.save_kv_json("im_config", &serialized);
    }
    state.im.update_config(cfg.clone());
    state
        .event_bus
        .publish("im", json!({ "kind": "config-updated", "at": now_ms() }));
    Json(json!({
        "ok": true,
        "status": state.im.status(),
        "config": im_config_public_view(&cfg),
    }))
}

#[derive(Deserialize)]
struct BindCodeBody {
    #[serde(default)]
    channel: Option<String>,
}

async fn handle_im_bind_code(
    State(state): State<AppState>,
    Json(body): Json<BindCodeBody>,
) -> impl IntoResponse {
    let ch = body.channel.as_deref().and_then(ImChannel::parse_str);
    let challenge = state.im.issue_bind_code(ch);
    Json(json!({ "ok": true, "challenge": challenge }))
}

async fn handle_im_list_bindings(State(state): State<AppState>) -> impl IntoResponse {
    let bindings = state.storage.list_im_bindings().unwrap_or_default();
    Json(json!({ "at": now_ms(), "bindings": bindings }))
}

async fn handle_im_delete_binding(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> impl IntoResponse {
    let deleted = state.storage.delete_im_binding(&id).unwrap_or(false);
    state
        .event_bus
        .publish("im", json!({ "kind": "binding-removed", "id": id, "at": now_ms() }));
    Json(json!({ "ok": true, "deleted": deleted }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StartOneBotBody {
    ws_url: Option<String>,
    access_token: Option<String>,
}

async fn handle_im_start_onebot(
    State(state): State<AppState>,
    Json(body): Json<StartOneBotBody>,
) -> impl IntoResponse {
    let mut cfg = state.im.config();
    let url = body
        .ws_url
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| cfg.onebot_ws_url.clone());
    if url.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "onebotWsUrl is required" })),
        )
            .into_response();
    }
    let tok = body
        .access_token
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| (!cfg.onebot_access_token.trim().is_empty()).then(|| cfg.onebot_access_token.clone()));
    cfg.onebot_ws_url = url.clone();
    if let Some(ref t) = tok {
        cfg.onebot_access_token = t.clone();
    }
    if let Ok(s) = serde_json::to_string(&cfg) {
        let _ = state.storage.save_kv_json("im_config", &s);
    }
    state.im.update_config(cfg);
    state.im.start_onebot_worker(url, tok);
    Json(json!({ "ok": true, "status": state.im.status() })).into_response()
}

async fn handle_im_stop_onebot(State(state): State<AppState>) -> impl IntoResponse {
    state.im.stop_worker("qq-onebot");
    Json(json!({ "ok": true, "status": state.im.status() }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StartBiliLiveBody {
    ws_url: Option<String>,
    room_id: Option<u64>,
}

async fn handle_im_start_bilibili_live(
    State(state): State<AppState>,
    Json(body): Json<StartBiliLiveBody>,
) -> impl IntoResponse {
    let mut cfg = state.im.config();
    let room_id = body.room_id.unwrap_or(cfg.bilibili_room_id);
    if room_id == 0 {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "bilibiliRoomId must be > 0" })),
        )
            .into_response();
    }
    let ws_url = body
        .ws_url
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "wss://broadcastlv.chat.bilibili.com:443/sub".to_string());
    cfg.bilibili_room_id = room_id;
    if let Ok(s) = serde_json::to_string(&cfg) {
        let _ = state.storage.save_kv_json("im_config", &s);
    }
    state.im.update_config(cfg);
    state.im.start_bilibili_live_worker(ws_url, room_id);
    Json(json!({ "ok": true, "status": state.im.status() })).into_response()
}

async fn handle_im_stop_bilibili_live(State(state): State<AppState>) -> impl IntoResponse {
    state.im.stop_worker("bilibili-live");
    Json(json!({ "ok": true, "status": state.im.status() }))
}

#[derive(Deserialize)]
struct WecomVerifyQuery {
    msg_signature: String,
    timestamp: String,
    nonce: String,
    echostr: String,
}

async fn handle_wecom_verify(
    State(state): State<AppState>,
    Query(q): Query<WecomVerifyQuery>,
) -> Response {
    let cfg = state.im.config();
    if cfg.wecom_token.trim().is_empty() || cfg.wecom_encoding_aes_key.trim().is_empty() {
        return (StatusCode::SERVICE_UNAVAILABLE, "WeCom channel not configured").into_response();
    }
    if !verify_wecom_signature(
        &cfg.wecom_token,
        &q.timestamp,
        &q.nonce,
        &q.echostr,
        &q.msg_signature,
    ) {
        return (StatusCode::FORBIDDEN, "INVALID_SIGNATURE").into_response();
    }
    let recv_id = (!cfg.wecom_corp_id.trim().is_empty()).then_some(cfg.wecom_corp_id.as_str());
    match decrypt_wecom_message(&cfg.wecom_encoding_aes_key, &q.echostr, recv_id) {
        Ok(plain) => (StatusCode::OK, plain).into_response(),
        Err(err) => (StatusCode::BAD_REQUEST, err).into_response(),
    }
}

#[derive(Deserialize)]
struct WecomPostQuery {
    msg_signature: String,
    timestamp: String,
    nonce: String,
}

async fn handle_wecom_inbound(
    State(state): State<AppState>,
    Query(q): Query<WecomPostQuery>,
    body: String,
) -> Response {
    let cfg = state.im.config();
    if cfg.wecom_token.trim().is_empty() || cfg.wecom_encoding_aes_key.trim().is_empty() {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "ok": false, "error": "WeCom channel not configured" })),
        )
            .into_response();
    }
    let encrypt = extract_xml_tag(&body, "Encrypt").or_else(|| {
        serde_json::from_str::<Value>(&body)
            .ok()
            .and_then(|v| {
                v.get("encrypt")
                    .or_else(|| v.get("Encrypt"))
                    .and_then(|s| s.as_str())
                    .map(str::to_string)
            })
    });
    let Some(cipher) = encrypt else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "Missing Encrypt payload" })),
        )
            .into_response();
    };
    if !verify_wecom_signature(
        &cfg.wecom_token,
        &q.timestamp,
        &q.nonce,
        &cipher,
        &q.msg_signature,
    ) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "ok": false, "code": "INVALID_SIGNATURE" })),
        )
            .into_response();
    }
    let recv_id = (!cfg.wecom_corp_id.trim().is_empty()).then_some(cfg.wecom_corp_id.as_str());
    let plain = match decrypt_wecom_message(&cfg.wecom_encoding_aes_key, &cipher, recv_id) {
        Ok(p) => p,
        Err(err) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": err })),
            )
                .into_response();
        }
    };
    let ev = match parse_wecom_plaintext(&plain) {
        Ok(e) => e,
        Err(err) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": err })),
            )
                .into_response();
        }
    };
    let cmd_text = if !ev.content.trim().is_empty() {
        ev.content.clone()
    } else {
        ev.event_key.clone()
    };
    let reply = state.im.process_inbound(
        ImChannel::Wecom,
        &ev.from_user,
        &ev.from_user,
        ev.is_group,
        &cmd_text,
    );
    Json(json!({
        "ok": true,
        "fromUser": ev.from_user,
        "reply": reply,
    }))
    .into_response()
}
