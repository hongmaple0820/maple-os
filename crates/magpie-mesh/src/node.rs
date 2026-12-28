use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use magpie_contracts::approvals::{ApprovalAsk, AskStatus, DecisionAction, DecisionChannel, DecisionError};
use magpie_contracts::honesty::UnifiedSession;
use magpie_contracts::mesh::{MeshPeer, MeshRoute, MeshRouteType, PairingPayload, RelayHint};
use magpie_contracts::plugin::PluginPermission;
use magpie_plugin_host::{builtin_manifest, BuiltinModulePlugin};
use rand::rngs::OsRng;
use rand::RngCore;
use rustls::pki_types::ServerName;
use serde::{Deserialize, Serialize};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio_rustls::{TlsAcceptor, TlsConnector};
use tokio_tungstenite::tungstenite::handshake::server::{Request as WsRequest, Response as WsResponse};
use tokio_tungstenite::tungstenite::Message as WsMessage;
use uuid::Uuid;

use crate::discovery::{discover_mesh_routes, DiscoveryReport};
use crate::identity::{sha256_hex, MeshIdentity};
use crate::outbox::SyncOutbox;
use crate::protocol::{
    encode_pairing_uri, parse_pairing_uri, render_pairing_qr_svg, sign_decide_payload,
    sign_device_task_payload, sign_prompt_payload, sign_pty_spawn_payload,
    validate_pairing_against_local, MeshWireMessage, NodeSnapshotPayload,
};
use crate::relay_host::{
    run_relay_host_loop, validate_relay_host_url, RelayHostConfig, RelayHostStatus,
};
use crate::tls::{build_pinned_client_config, build_server_config};

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptRpcOutcome {
    pub ok: bool,
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PtySpawnRpcOutcome {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pty_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceTaskRpcOutcome {
    pub request_id: String,
    pub ok: bool,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

pub trait MeshDelegate: Send + Sync {
    fn local_snapshot(&self) -> NodeSnapshotPayload;
    fn handle_remote_decide(
        &self,
        ask_id: String,
        fence_token: u64,
        action: DecisionAction,
        channel: DecisionChannel,
        answer_text: Option<String>,
        biometric_verified: bool,
    ) -> Result<ApprovalAsk, DecisionError>;
    fn handle_remote_prompt(&self, session_id: String, text: String) -> PromptRpcOutcome;
    fn on_peer_update(&self, env_id: &str);

    fn handle_remote_pty_spawn(
        &self,
        _peer_env_id: String,
        _cwd: String,
        _cols: u16,
        _rows: u16,
        _output_sink: mpsc::UnboundedSender<MeshWireMessage>,
    ) -> PtySpawnRpcOutcome {
        PtySpawnRpcOutcome {
            ok: false,
            pty_id: None,
            error: Some("PTY_UNSUPPORTED".to_string()),
        }
    }

    fn handle_remote_pty_input(&self, _pty_id: String, _data: Vec<u8>) -> Result<(), String> {
        Err("PTY_UNSUPPORTED".to_string())
    }

    fn handle_remote_pty_resize(
        &self,
        _pty_id: String,
        _cols: u16,
        _rows: u16,
    ) -> Result<(), String> {
        Err("PTY_UNSUPPORTED".to_string())
    }

    fn handle_remote_pty_kill(&self, _pty_id: String) -> Result<(), String> {
        Err("PTY_UNSUPPORTED".to_string())
    }

    fn handle_remote_device_task(
        &self,
        _peer_env_id: String,
        request_id: String,
        _action: String,
        _params: serde_json::Value,
        _summary: String,
    ) -> DeviceTaskRpcOutcome {
        DeviceTaskRpcOutcome {
            request_id,
            ok: false,
            status: "unsupported".to_string(),
            code: Some("DEVICE_TASK_UNSUPPORTED".to_string()),
            result: None,
            error: Some("Target peer does not expose Companion Device Task runtime".to_string()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingBundle {
    pub uri: String,
    pub qr_svg: String,
    pub payload: PairingPayload,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemotePeerStatus {
    pub peer: MeshPeer,
    pub connected: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latency_ms: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<NodeSnapshotPayload>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DecideRpcOutcome {
    pub ok: bool,
    pub status: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ask: Option<ApprovalAsk>,
}

struct ActiveSecret {
    expires_at: u64,
}

pub struct MeshNode {
    pub identity: MeshIdentity,
    pub host_label: String,
    pub mesh_port: u16,
    delegate: Arc<dyn MeshDelegate>,
    trusted_peers: RwLock<HashMap<String, MeshPeer>>,
    peer_statuses: RwLock<HashMap<String, RemotePeerStatus>>,
    connected_txs: Mutex<HashMap<String, mpsc::UnboundedSender<MeshWireMessage>>>,
    pending_decides: Mutex<HashMap<String, oneshot::Sender<DecideRpcOutcome>>>,
    pending_prompts: Mutex<HashMap<String, oneshot::Sender<PromptRpcOutcome>>>,
    pending_pty_spawns: Mutex<HashMap<String, oneshot::Sender<PtySpawnRpcOutcome>>>,
    pending_device_tasks: Mutex<HashMap<String, oneshot::Sender<DeviceTaskRpcOutcome>>>,
    pty_output_tx: broadcast::Sender<(String, String, Vec<u8>)>,
    active_secrets: Mutex<HashMap<String, ActiveSecret>>,
    outbox: Arc<SyncOutbox>,
    epoch: AtomicU64,
    seq: AtomicU64,
    shutdown_tx: watch::Sender<bool>,
    relay_status: RwLock<RelayHostStatus>,
    relay_broadcast_tx: Mutex<Option<mpsc::UnboundedSender<MeshWireMessage>>>,
}

impl MeshNode {
    pub async fn start(
        deck_home: &Path,
        environment_id: String,
        host_label: String,
        requested_port: u16,
        initial_peers: Vec<MeshPeer>,
        delegate: Arc<dyn MeshDelegate>,
    ) -> Result<Arc<Self>, String> {
        let prelim_discovery = discover_mesh_routes(requested_port, false);
        let mut extra_sans = Vec::new();
        extra_sans.extend(prelim_discovery.tailscale_self_ips);
        extra_sans.extend(prelim_discovery.local_lan_ips);
        if let Some(dns) = prelim_discovery.tailscale_dns_name {
            extra_sans.push(dns);
        }

        let identity = MeshIdentity::load_or_create(deck_home, &environment_id, &extra_sans)?;
        let outbox = Arc::new(SyncOutbox::open(deck_home)?);
        let initial_epoch = (now_ms() / 1000).max(1);
        let server_cfg = build_server_config(&identity.cert_pem, &identity.key_pem)?;
        let tls_acceptor = TlsAcceptor::from(server_cfg);

        let bind_addr: SocketAddr = format!("0.0.0.0:{requested_port}")
            .parse()
            .map_err(|e| format!("invalid mesh bind address: {e}"))?;
        let listener = TcpListener::bind(bind_addr)
            .await
            .map_err(|e| format!("bind mesh TLS listener on {bind_addr} failed: {e}"))?;
        let actual_port = listener
            .local_addr()
            .map_err(|e| format!("read mesh local_addr failed: {e}"))?
            .port();

        let (shutdown_tx, mut shutdown_rx) = watch::channel(false);

        let mut peer_map = HashMap::new();
        let mut status_map = HashMap::new();
        for peer in initial_peers {
            status_map.insert(
                peer.environment_id.clone(),
                RemotePeerStatus {
                    peer: peer.clone(),
                    connected: false,
                    latency_ms: None,
                    snapshot: None,
                    last_error: None,
                },
            );
            peer_map.insert(peer.environment_id.clone(), peer);
        }

        let (pty_output_tx, _) = broadcast::channel::<(String, String, Vec<u8>)>(256);
        let node = Arc::new(Self {
            identity,
            host_label,
            mesh_port: actual_port,
            delegate,
            trusted_peers: RwLock::new(peer_map.clone()),
            peer_statuses: RwLock::new(status_map),
            connected_txs: Mutex::new(HashMap::new()),
            pending_decides: Mutex::new(HashMap::new()),
            pending_prompts: Mutex::new(HashMap::new()),
            pending_pty_spawns: Mutex::new(HashMap::new()),
            pending_device_tasks: Mutex::new(HashMap::new()),
            pty_output_tx,
            active_secrets: Mutex::new(HashMap::new()),
            outbox,
            epoch: AtomicU64::new(initial_epoch),
            seq: AtomicU64::new(0),
            shutdown_tx,
            relay_status: RwLock::new(RelayHostStatus::default()),
            relay_broadcast_tx: Mutex::new(None),
        });

        // Accept inbound encrypted WSS peers
        let accept_node = node.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = shutdown_rx.changed() => {
                        if *shutdown_rx.borrow() {
                            break;
                        }
                    }
                    accepted = listener.accept() => {
                        let Ok((stream, _)) = accepted else {
                            break;
                        };
                        let acceptor = tls_acceptor.clone();
                        let handler_node = accept_node.clone();
                        tokio::spawn(async move {
                            let _ = handler_node.handle_inbound_tcp(stream, acceptor).await;
                        });
                    }
                }
            }
        });

        // Reconnect persisted peers automatically
        for peer in peer_map.into_values() {
            let n = node.clone();
            tokio::spawn(async move {
                n.maintain_outbound_peer(peer, None).await;
            });
        }

        Ok(node)
    }

    pub fn shutdown(&self) {
        let _ = self.shutdown_tx.send(true);
    }

    pub(crate) fn subscribe_shutdown(&self) -> watch::Receiver<bool> {
        self.shutdown_tx.subscribe()
    }

    pub fn register_trusted_peer(&self, peer: MeshPeer) {
        if let Ok(mut guard) = self.trusted_peers.write() {
            guard.insert(peer.environment_id.clone(), peer.clone());
        }
        if let Ok(mut statuses) = self.peer_statuses.write() {
            statuses
                .entry(peer.environment_id.clone())
                .and_modify(|s| s.peer = peer.clone())
                .or_insert_with(|| RemotePeerStatus {
                    peer,
                    connected: false,
                    latency_ms: None,
                    snapshot: None,
                    last_error: None,
                });
        }
    }

    pub(crate) fn trusted_peer_public_key(&self, env_id: &str) -> Option<String> {
        self.trusted_peers
            .read()
            .ok()
            .and_then(|g| g.get(env_id).map(|p| p.public_key_hex.clone()))
    }

    pub(crate) fn set_relay_status(&self, status: RelayHostStatus) {
        if let Ok(mut guard) = self.relay_status.write() {
            *guard = status;
        }
    }

    pub fn relay_host_status(&self) -> RelayHostStatus {
        self.relay_status
            .read()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub(crate) fn set_relay_broadcast_tx(
        &self,
        tx: Option<mpsc::UnboundedSender<MeshWireMessage>>,
    ) {
        if let Ok(mut guard) = self.relay_broadcast_tx.lock() {
            *guard = tx;
        }
    }

    /// Starts the persistent Zero-Trust E2EE Relay Host client task in the background.
    pub fn start_relay_host(self: &Arc<Self>, cfg: RelayHostConfig) -> Result<(), String> {
        validate_relay_host_url(&cfg.url)?;
        let node = Arc::clone(self);
        tokio::spawn(async move {
            run_relay_host_loop(node, cfg).await;
        });
        Ok(())
    }

    pub fn outbox(&self) -> &Arc<SyncOutbox> {
        &self.outbox
    }

    pub fn advance_seq(&self) -> (u64, u64) {
        let epoch = self.epoch.load(Ordering::Acquire);
        let seq = self.seq.fetch_add(1, Ordering::AcqRel) + 1;
        (epoch, seq)
    }

    fn stamped_snapshot(&self, mut snapshot: NodeSnapshotPayload) -> NodeSnapshotPayload {
        if snapshot.epoch == 0 && snapshot.seq == 0 {
            let (epoch, seq) = self.advance_seq();
            snapshot.epoch = epoch;
            snapshot.seq = seq;
        }
        if snapshot.authority_role.trim().is_empty() {
            snapshot.authority_role = "execution-host".to_string();
        }
        snapshot
    }

    pub fn discovery_report(&self, include_loopback: bool) -> DiscoveryReport {
        discover_mesh_routes(self.mesh_port, include_loopback)
    }

    pub fn generate_pairing_bundle(
        &self,
        ttl_secs: u64,
        include_loopback: bool,
    ) -> Result<PairingBundle, String> {
        let report = self.discovery_report(include_loopback);
        let mut secret_bytes = [0u8; 24];
        OsRng.fill_bytes(&mut secret_bytes);
        let secret = URL_SAFE_NO_PAD.encode(secret_bytes);
        let expires_at = now_ms().saturating_add(ttl_secs.max(30) * 1000);

        if let Ok(mut guard) = self.active_secrets.lock() {
            let now = now_ms();
            guard.retain(|_, v| v.expires_at > now);
            guard.insert(secret.clone(), ActiveSecret { expires_at });
        }

        let mut routes = report.routes;
        let relay_url_candidate = self
            .relay_host_status()
            .url
            .filter(|u| u.starts_with("wss://"))
            .or_else(|| {
                std::env::var("MAPLE_RELAY_URL")
                    .ok()
                    .map(|u| u.trim().to_string())
                    .filter(|u| u.starts_with("wss://"))
            });
        let relay = relay_url_candidate.map(|url| {
                let mailbox_id = crate::e2ee::compute_mailbox_id(&self.identity.public_key_hex);
                let relay_token = std::env::var("MAPLE_RELAY_TOKEN")
                    .ok()
                    .map(|t| t.trim().to_string())
                    .filter(|t| !t.is_empty())
                    .unwrap_or_else(|| secret.clone());
                if !routes.iter().any(|r| r.url == url) {
                    routes.push(MeshRoute {
                        route_type: MeshRouteType::Relay,
                        url: url.clone(),
                        latency_ms: None,
                    });
                }
                RelayHint {
                    url,
                    mailbox_id,
                    host_x25519_pub_hex: String::new(),
                    relay_token,
                    lease_expires_at: expires_at,
                }
            });

        let payload = PairingPayload {
            environment_id: self.identity.environment_id.clone(),
            host_label: self.host_label.clone(),
            public_key_hex: self.identity.public_key_hex.clone(),
            tls_pin_sha256: self.identity.tls_pin_sha256.clone(),
            routes,
            one_time_secret: secret,
            expires_at,
            relay,
        };
        let uri = encode_pairing_uri(&payload)?;
        let qr_svg = render_pairing_qr_svg(&uri)?;
        Ok(PairingBundle { uri, qr_svg, payload })
    }

    /// Pairs with a remote peer via its `#pair=` URI, verifies pinned TLS + Ed25519 challenge,
    /// performs initial state sync, and spawns persistent bidirectional reconnect maintenance.
    pub async fn pair_with_uri(
        self: &Arc<Self>,
        raw_uri: &str,
    ) -> Result<RemotePeerStatus, String> {
        let payload = parse_pairing_uri(raw_uri)?;
        validate_pairing_against_local(
            &payload,
            &self.identity.environment_id,
            &self.identity.public_key_hex,
            now_ms(),
        )?;

        let trust_hash = sha256_hex(
            format!("{}:{}", payload.public_key_hex, payload.tls_pin_sha256).as_bytes(),
        );
        let peer = MeshPeer {
            environment_id: payload.environment_id.clone(),
            host_label: payload.host_label.clone(),
            public_key_hex: payload.public_key_hex.clone(),
            tls_pin_sha256: payload.tls_pin_sha256.clone(),
            routes: payload.routes.clone(),
            trust_hash,
            last_seen_at: now_ms(),
            created_at: now_ms(),
        };

        let status = self
            .connect_once_and_spawn(peer, Some(payload.one_time_secret))
            .await?;
        Ok(status)
    }

    pub fn remove_peer(&self, env_id: &str) {
        if let Ok(mut guard) = self.trusted_peers.write() {
            guard.remove(env_id);
        }
        if let Ok(mut guard) = self.peer_statuses.write() {
            guard.remove(env_id);
        }
        if let Ok(mut guard) = self.connected_txs.lock() {
            guard.remove(env_id);
        }
    }

    pub fn list_peer_statuses(&self) -> Vec<RemotePeerStatus> {
        let mut items: Vec<RemotePeerStatus> = self
            .peer_statuses
            .read()
            .map(|g| g.values().cloned().collect())
            .unwrap_or_default();
        items.sort_by(|a, b| a.peer.environment_id.cmp(&b.peer.environment_id));
        items
    }

    pub fn aggregated_remote_sessions(&self) -> Vec<UnifiedSession> {
        self.peer_statuses
            .read()
            .map(|g| {
                g.values()
                    .filter_map(|s| s.snapshot.as_ref())
                    .flat_map(|snap| snap.sessions.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn aggregated_remote_asks(&self) -> Vec<ApprovalAsk> {
        self.peer_statuses
            .read()
            .map(|g| {
                g.values()
                    .filter_map(|s| s.snapshot.as_ref())
                    .flat_map(|snap| snap.asks.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn broadcast_snapshot(&self, snapshot: NodeSnapshotPayload) {
        let stamped = self.stamped_snapshot(snapshot);
        let msg = MeshWireMessage::SnapshotSync { snapshot: stamped };
        if let Ok(txs) = self.connected_txs.lock() {
            for tx in txs.values() {
                let _ = tx.send(msg.clone());
            }
        }
        if let Ok(guard) = self.relay_broadcast_tx.lock() {
            if let Some(tx) = guard.as_ref() {
                let _ = tx.send(msg);
            }
        }
    }

    pub fn broadcast_ask_resolved(
        &self,
        ask_id: String,
        status: AskStatus,
        fence_token: u64,
    ) {
        let msg = MeshWireMessage::AskResolved {
            ask_id,
            status,
            fence_token,
            environment_id: self.identity.environment_id.clone(),
        };
        if let Ok(txs) = self.connected_txs.lock() {
            for tx in txs.values() {
                let _ = tx.send(msg.clone());
            }
        }
        if let Ok(guard) = self.relay_broadcast_tx.lock() {
            if let Some(tx) = guard.as_ref() {
                let _ = tx.send(msg);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn decide_remote_ask(
        &self,
        target_env_id: &str,
        ask_id: String,
        fence_token: u64,
        action: DecisionAction,
        channel: DecisionChannel,
        answer_text: Option<String>,
        biometric_verified: bool,
    ) -> Result<DecideRpcOutcome, String> {
        let tx = {
            let guard = self
                .connected_txs
                .lock()
                .map_err(|_| "connected_txs poisoned".to_string())?;
            guard
                .get(target_env_id)
                .cloned()
                .ok_or_else(|| format!("remote peer `{target_env_id}` is not connected"))?
        };

        let request_id = Uuid::new_v4().to_string();
        let sign_bytes = sign_decide_payload(&request_id, &ask_id, fence_token, action);
        let signature_b64 = STANDARD.encode(self.identity.sign(&sign_bytes));

        let (res_tx, res_rx) = oneshot::channel();
        {
            let mut pending = self
                .pending_decides
                .lock()
                .map_err(|_| "pending_decides poisoned".to_string())?;
            pending.insert(request_id.clone(), res_tx);
        }

        let send_res = tx.send(MeshWireMessage::DecideAsk {
            request_id: request_id.clone(),
            ask_id,
            fence_token,
            action,
            channel,
            answer_text,
            biometric_verified,
            signer_env_id: self.identity.environment_id.clone(),
            signature_b64,
        });
        if send_res.is_err() {
            if let Ok(mut pending) = self.pending_decides.lock() {
                pending.remove(&request_id);
            }
            return Err(format!("failed sending DecideAsk to `{target_env_id}`"));
        }

        match tokio::time::timeout(Duration::from_secs(5), res_rx).await {
            Ok(Ok(outcome)) => Ok(outcome),
            Ok(Err(_)) => Err("remote DecideAsk channel closed".to_string()),
            Err(_) => {
                if let Ok(mut pending) = self.pending_decides.lock() {
                    pending.remove(&request_id);
                }
                Err("remote DecideAsk timed out after 5s".to_string())
            }
        }
    }

    pub async fn send_remote_prompt(
        &self,
        target_env_id: &str,
        session_id: String,
        text: String,
    ) -> Result<PromptRpcOutcome, String> {
        let tx = {
            let guard = self
                .connected_txs
                .lock()
                .map_err(|_| "connected_txs poisoned".to_string())?;
            guard
                .get(target_env_id)
                .cloned()
                .ok_or_else(|| format!("remote peer `{target_env_id}` is not connected"))?
        };
        let request_id = Uuid::new_v4().to_string();
        let sign_bytes = sign_prompt_payload(&request_id, &session_id, &text);
        let signature_b64 = STANDARD.encode(self.identity.sign(&sign_bytes));

        let (res_tx, res_rx) = oneshot::channel();
        if let Ok(mut pending) = self.pending_prompts.lock() {
            pending.insert(request_id.clone(), res_tx);
        }
        if tx
            .send(MeshWireMessage::SendPrompt {
                request_id: request_id.clone(),
                session_id,
                text,
                signer_env_id: self.identity.environment_id.clone(),
                signature_b64,
            })
            .is_err()
        {
            if let Ok(mut pending) = self.pending_prompts.lock() {
                pending.remove(&request_id);
            }
            return Err(format!("failed sending SendPrompt to `{target_env_id}`"));
        }

        match tokio::time::timeout(Duration::from_secs(5), res_rx).await {
            Ok(Ok(outcome)) => Ok(outcome),
            Ok(Err(_)) => Err("remote SendPrompt channel closed".to_string()),
            Err(_) => {
                if let Ok(mut pending) = self.pending_prompts.lock() {
                    pending.remove(&request_id);
                }
                Err("remote SendPrompt timed out after 5s".to_string())
            }
        }
    }

    pub fn subscribe_remote_pty_output(&self) -> broadcast::Receiver<(String, String, Vec<u8>)> {
        self.pty_output_tx.subscribe()
    }

    pub async fn spawn_remote_pty(
        &self,
        target_env_id: &str,
        cwd: String,
        cols: u16,
        rows: u16,
    ) -> Result<PtySpawnRpcOutcome, String> {
        let tx = {
            let guard = self
                .connected_txs
                .lock()
                .map_err(|_| "connected_txs poisoned".to_string())?;
            guard
                .get(target_env_id)
                .cloned()
                .ok_or_else(|| format!("remote peer `{target_env_id}` is not connected"))?
        };
        let request_id = Uuid::new_v4().to_string();
        let sign_bytes = sign_pty_spawn_payload(&request_id, &cwd, cols, rows);
        let signature_b64 = STANDARD.encode(self.identity.sign(&sign_bytes));

        let (res_tx, res_rx) = oneshot::channel();
        if let Ok(mut pending) = self.pending_pty_spawns.lock() {
            pending.insert(request_id.clone(), res_tx);
        }
        if tx
            .send(MeshWireMessage::PtySpawn {
                request_id: request_id.clone(),
                cwd,
                cols,
                rows,
                signer_env_id: self.identity.environment_id.clone(),
                signature_b64,
            })
            .is_err()
        {
            if let Ok(mut pending) = self.pending_pty_spawns.lock() {
                pending.remove(&request_id);
            }
            return Err(format!("failed sending PtySpawn to `{target_env_id}`"));
        }

        match tokio::time::timeout(Duration::from_secs(5), res_rx).await {
            Ok(Ok(outcome)) => Ok(outcome),
            Ok(Err(_)) => Err("remote PtySpawn channel closed".to_string()),
            Err(_) => {
                if let Ok(mut pending) = self.pending_pty_spawns.lock() {
                    pending.remove(&request_id);
                }
                Err("remote PtySpawn timed out after 5s".to_string())
            }
        }
    }

    pub fn send_remote_pty_input(
        &self,
        target_env_id: &str,
        pty_id: String,
        data: &[u8],
    ) -> Result<(), String> {
        let tx = {
            let guard = self
                .connected_txs
                .lock()
                .map_err(|_| "connected_txs poisoned".to_string())?;
            guard
                .get(target_env_id)
                .cloned()
                .ok_or_else(|| format!("remote peer `{target_env_id}` is not connected"))?
        };
        tx.send(MeshWireMessage::PtyInput {
            pty_id,
            data_b64: STANDARD.encode(data),
        })
        .map_err(|_| format!("failed sending PtyInput to `{target_env_id}`"))
    }

    pub fn resize_remote_pty(
        &self,
        target_env_id: &str,
        pty_id: String,
        cols: u16,
        rows: u16,
    ) -> Result<(), String> {
        let tx = {
            let guard = self
                .connected_txs
                .lock()
                .map_err(|_| "connected_txs poisoned".to_string())?;
            guard
                .get(target_env_id)
                .cloned()
                .ok_or_else(|| format!("remote peer `{target_env_id}` is not connected"))?
        };
        tx.send(MeshWireMessage::PtyResize { pty_id, cols, rows })
            .map_err(|_| format!("failed sending PtyResize to `{target_env_id}`"))
    }

    pub fn kill_remote_pty(&self, target_env_id: &str, pty_id: String) -> Result<(), String> {
        let tx = {
            let guard = self
                .connected_txs
                .lock()
                .map_err(|_| "connected_txs poisoned".to_string())?;
            guard
                .get(target_env_id)
                .cloned()
                .ok_or_else(|| format!("remote peer `{target_env_id}` is not connected"))?
        };
        tx.send(MeshWireMessage::PtyKill { pty_id })
            .map_err(|_| format!("failed sending PtyKill to `{target_env_id}`"))
    }

    /// Dispatches a signed controlled device task over Pinned-TLS WSS to a paired peer
    /// (e.g., an Android Companion phone) and awaits its SafetyGate-governed result.
    pub async fn dispatch_device_task(
        &self,
        target_env_id: &str,
        action: String,
        params: serde_json::Value,
        summary: String,
        timeout_ms: u64,
    ) -> Result<DeviceTaskRpcOutcome, String> {
        let tx = {
            let guard = self
                .connected_txs
                .lock()
                .map_err(|_| "connected_txs poisoned".to_string())?;
            guard
                .get(target_env_id)
                .cloned()
                .ok_or_else(|| format!("remote peer `{target_env_id}` is not connected"))?
        };

        let clamped_timeout = timeout_ms.clamp(1_000, 120_000);
        let request_id = format!("dt_{}", Uuid::new_v4().simple());
        let params_obj = if params.is_object() {
            params
        } else {
            serde_json::json!({})
        };
        let params_json = serde_json::to_string(&params_obj).unwrap_or_else(|_| "{}".to_string());
        let sign_bytes = sign_device_task_payload(&request_id, &action, &params_json, &summary);
        let signature_b64 = STANDARD.encode(self.identity.sign(&sign_bytes));

        let (res_tx, res_rx) = oneshot::channel();
        if let Ok(mut pending) = self.pending_device_tasks.lock() {
            pending.insert(request_id.clone(), res_tx);
        }

        if tx
            .send(MeshWireMessage::DeviceTaskDispatch {
                request_id: request_id.clone(),
                action,
                params_json,
                summary,
                timeout_ms: clamped_timeout,
                signer_env_id: self.identity.environment_id.clone(),
                signature_b64,
            })
            .is_err()
        {
            if let Ok(mut pending) = self.pending_device_tasks.lock() {
                pending.remove(&request_id);
            }
            return Err(format!("failed sending DeviceTaskDispatch to `{target_env_id}`"));
        }

        match tokio::time::timeout(Duration::from_millis(clamped_timeout), res_rx).await {
            Ok(Ok(outcome)) => Ok(outcome),
            Ok(Err(_)) => Err("remote DeviceTaskDispatch channel closed".to_string()),
            Err(_) => {
                if let Ok(mut pending) = self.pending_device_tasks.lock() {
                    pending.remove(&request_id);
                }
                Err(format!(
                    "remote DeviceTaskDispatch timed out after {}ms (awaiting device consent/execution)",
                    clamped_timeout
                ))
            }
        }
    }

    fn verify_and_consume_secret(&self, secret: &str) -> bool {
        let Ok(mut guard) = self.active_secrets.lock() else {
            return false;
        };
        let now = now_ms();
        guard.retain(|_, v| v.expires_at > now);
        if let Some(entry) = guard.remove(secret) {
            entry.expires_at >= now
        } else {
            false
        }
    }

    async fn handle_inbound_tcp(
        self: &Arc<Self>,
        stream: TcpStream,
        acceptor: TlsAcceptor,
    ) -> Result<(), String> {
        let tls_stream = acceptor
            .accept(stream)
            .await
            .map_err(|e| format!("TLS accept failed: {e}"))?;

        let mut ws = tokio_tungstenite::accept_hdr_async(
            tls_stream,
            |req: &WsRequest, resp: WsResponse| {
                let path = req.uri().path();
                if path != "/mesh/v1" && path != "/" {
                    let rej = tokio_tungstenite::tungstenite::http::Response::builder()
                        .status(404)
                        .body(Some("mesh endpoint not found".to_string()))
                        .unwrap();
                    return Err(rej);
                }
                Ok(resp)
            },
        )
        .await
        .map_err(|e| format!("WS handshake failed: {e}"))?;

        let mut nonce = [0u8; 32];
        OsRng.fill_bytes(&mut nonce);
        let challenge = MeshWireMessage::Challenge {
            nonce_b64: STANDARD.encode(nonce),
            server_env_id: self.identity.environment_id.clone(),
            server_pub_hex: self.identity.public_key_hex.clone(),
            host_label: self.host_label.clone(),
        };
        let challenge_json = serde_json::to_string(&challenge).map_err(|e| e.to_string())?;
        ws.send(WsMessage::Text(challenge_json.into()))
            .await
            .map_err(|e| e.to_string())?;

        let first = tokio::time::timeout(Duration::from_secs(5), ws.next())
            .await
            .map_err(|_| "inbound auth timeout".to_string())?
            .ok_or_else(|| "inbound WS closed before auth".to_string())?
            .map_err(|e| e.to_string())?;

        let WsMessage::Text(auth_txt) = first else {
            return Err("expected text Auth frame".to_string());
        };
        let auth_msg: MeshWireMessage =
            serde_json::from_str(&auth_txt).map_err(|e| format!("bad Auth JSON: {e}"))?;

        let MeshWireMessage::Auth {
            client_env_id,
            client_pub_hex,
            host_label,
            signature_b64,
            one_time_secret,
            snapshot,
        } = auth_msg
        else {
            return Err("expected Auth message".to_string());
        };

        if client_env_id == self.identity.environment_id
            || client_pub_hex == self.identity.public_key_hex
        {
            let err_msg = serde_json::to_string(&MeshWireMessage::AuthError {
                code: "LOOPBACK_FORBIDDEN".to_string(),
                message: "Cannot connect a node to itself".to_string(),
            })
            .unwrap();
            let _ = ws.send(WsMessage::Text(err_msg.into())).await;
            return Err("loopback peer rejected".to_string());
        }

        let sig_bytes = STANDARD
            .decode(signature_b64.as_bytes())
            .map_err(|e| format!("bad signature base64: {e}"))?;
        if let Err(err) = MeshIdentity::verify_peer_signature(&client_pub_hex, &nonce, &sig_bytes)
        {
            let err_msg = serde_json::to_string(&MeshWireMessage::AuthError {
                code: "AUTH_SIGNATURE_INVALID".to_string(),
                message: err.clone(),
            })
            .unwrap();
            let _ = ws.send(WsMessage::Text(err_msg.into())).await;
            return Err(err);
        }

        let trusted_existing = self
            .trusted_peers
            .read()
            .ok()
            .and_then(|g| g.get(&client_env_id).cloned());
        let authorized = if let Some(existing) = trusted_existing {
            existing.public_key_hex == client_pub_hex
        } else if let Some(secret) = one_time_secret.as_deref() {
            self.verify_and_consume_secret(secret)
        } else {
            false
        };

        if !authorized {
            let err_msg = serde_json::to_string(&MeshWireMessage::AuthError {
                code: "UNAUTHORIZED_PEER".to_string(),
                message: "Peer is neither previously trusted nor holding valid pairing secret"
                    .to_string(),
            })
            .unwrap();
            let _ = ws.send(WsMessage::Text(err_msg.into())).await;
            return Err("unauthorized inbound peer".to_string());
        }

        // Record inbound peer identity if newly paired
        let peer_record = self
            .trusted_peers
            .read()
            .ok()
            .and_then(|g| g.get(&client_env_id).cloned())
            .unwrap_or_else(|| MeshPeer {
                environment_id: client_env_id.clone(),
                host_label: host_label.clone(),
                public_key_hex: client_pub_hex.clone(),
                tls_pin_sha256: String::new(),
                routes: Vec::new(),
                trust_hash: sha256_hex(client_pub_hex.as_bytes()),
                last_seen_at: now_ms(),
                created_at: now_ms(),
            });
        if let Ok(mut g) = self.trusted_peers.write() {
            g.entry(client_env_id.clone()).or_insert_with(|| peer_record.clone());
        }
        self.update_peer_snapshot(&client_env_id, Some(peer_record), true, None, Some(snapshot));

        let trusted_list: Vec<MeshPeer> = self
            .trusted_peers
            .read()
            .map(|g| g.values().cloned().collect())
            .unwrap_or_default();
        let ok_msg = serde_json::to_string(&MeshWireMessage::AuthOk {
            server_env_id: self.identity.environment_id.clone(),
            host_label: self.host_label.clone(),
            trusted_peers: trusted_list,
            snapshot: self.delegate.local_snapshot(),
        })
        .map_err(|e| e.to_string())?;
        ws.send(WsMessage::Text(ok_msg.into()))
            .await
            .map_err(|e| e.to_string())?;

        self.run_ws_loop(&client_env_id, ws, false).await
    }

    async fn connect_once_and_spawn(
        self: &Arc<Self>,
        peer: MeshPeer,
        one_time_secret: Option<String>,
    ) -> Result<RemotePeerStatus, String> {
        let mut last_err = String::new();
        for route in &peer.routes {
            match self
                .dial_route(&peer, &route.url, one_time_secret.clone())
                .await
            {
                Ok((ws, status)) => {
                    if let Ok(mut g) = self.trusted_peers.write() {
                        g.insert(peer.environment_id.clone(), peer.clone());
                    }
                    let (tx, rx) = self.register_connected_channel(&peer.environment_id);
                    let node_bg = self.clone();
                    let peer_bg = peer.clone();
                    tokio::spawn(async move {
                        let _ = node_bg
                            .run_ws_loop_with_channel(&peer_bg.environment_id, ws, true, tx, rx)
                            .await;
                        node_bg.maintain_outbound_peer(peer_bg, None).await;
                    });
                    return Ok(status);
                }
                Err(e) => {
                    last_err = e;
                }
            }
        }
        Err(if last_err.is_empty() {
            "no reachable wss:// route for peer".to_string()
        } else {
            last_err
        })
    }

    async fn maintain_outbound_peer(
        self: Arc<Self>,
        peer: MeshPeer,
        mut one_time_secret: Option<String>,
    ) {
        let mut shutdown_rx = self.shutdown_tx.subscribe();
        let mut backoff_ms = 800u64;
        loop {
            if *shutdown_rx.borrow() {
                break;
            }
            let still_trusted = self
                .trusted_peers
                .read()
                .map(|g| g.contains_key(&peer.environment_id))
                .unwrap_or(false);
            if !still_trusted {
                break;
            }

            let mut connected_ws = None;
            for route in &peer.routes {
                if let Ok((ws, _)) = self
                    .dial_route(&peer, &route.url, one_time_secret.take())
                    .await
                {
                    connected_ws = Some(ws);
                    break;
                }
            }

            if let Some(ws) = connected_ws {
                backoff_ms = 800;
                let _ = self.run_ws_loop(&peer.environment_id, ws, true).await;
            } else {
                self.mark_peer_disconnected(&peer.environment_id, None);
                tokio::select! {
                    _ = shutdown_rx.changed() => break,
                    _ = tokio::time::sleep(Duration::from_millis(backoff_ms)) => {}
                }
                backoff_ms = (backoff_ms * 2).min(15_000);
            }
        }
    }

    async fn dial_route(
        &self,
        peer: &MeshPeer,
        route_url: &str,
        one_time_secret: Option<String>,
    ) -> Result<(tokio_tungstenite::WebSocketStream<tokio_rustls::client::TlsStream<TcpStream>>, RemotePeerStatus), String> {
        let started = Instant::now();
        let trimmed = route_url.trim();
        let rest = trimmed
            .strip_prefix("wss://")
            .ok_or_else(|| format!("non-wss route rejected: {trimmed}"))?;
        let (host_port, _path) = match rest.split_once('/') {
            Some((hp, p)) => (hp, format!("/{p}")),
            None => (rest, "/mesh/v1".to_string()),
        };

        let (host, port_str) = if host_port.starts_with('[') {
            let end = host_port
                .find(']')
                .ok_or_else(|| "invalid IPv6 host in wss URL".to_string())?;
            let h = &host_port[1..end];
            let p = host_port[end + 1..].trim_start_matches(':');
            (h.to_string(), if p.is_empty() { "443" } else { p })
        } else if let Some((h, p)) = host_port.rsplit_once(':') {
            (h.to_string(), p)
        } else {
            (host_port.to_string(), "443")
        };
        let port: u16 = port_str
            .parse()
            .map_err(|_| format!("invalid port in route `{route_url}`"))?;

        let tcp = tokio::time::timeout(Duration::from_secs(4), TcpStream::connect((host.as_str(), port)))
            .await
            .map_err(|_| format!("TCP connect timeout to {host}:{port}"))?
            .map_err(|e| format!("TCP connect to {host}:{port} failed: {e}"))?;

        let tls_cfg = build_pinned_client_config(&peer.tls_pin_sha256)?;
        let connector = TlsConnector::from(tls_cfg);
        let server_name = ServerName::try_from(host.clone())
            .map_err(|e| format!("invalid TLS server name `{host}`: {e}"))?;
        let tls = tokio::time::timeout(Duration::from_secs(4), connector.connect(server_name, tcp))
            .await
            .map_err(|_| "TLS handshake timeout".to_string())?
            .map_err(|e| format!("Pinned TLS handshake failed: {e}"))?;

        let (mut ws, _) = tokio_tungstenite::client_async(trimmed, tls)
            .await
            .map_err(|e| format!("WS upgrade failed: {e}"))?;

        let first = tokio::time::timeout(Duration::from_secs(4), ws.next())
            .await
            .map_err(|_| "Challenge read timeout".to_string())?
            .ok_or_else(|| "peer closed before Challenge".to_string())?
            .map_err(|e| e.to_string())?;
        let WsMessage::Text(ch_txt) = first else {
            return Err("expected text Challenge".to_string());
        };
        let MeshWireMessage::Challenge {
            nonce_b64,
            server_env_id,
            server_pub_hex,
            ..
        } = serde_json::from_str::<MeshWireMessage>(&ch_txt)
            .map_err(|e| format!("bad Challenge JSON: {e}"))?
        else {
            return Err("expected Challenge frame".to_string());
        };

        if server_env_id != peer.environment_id || server_pub_hex != peer.public_key_hex {
            return Err("anti-spoofing mismatch: remote identity != paired payload".to_string());
        }
        if server_env_id == self.identity.environment_id {
            return Err("loopback self-connection rejected".to_string());
        }

        let nonce = STANDARD
            .decode(nonce_b64.as_bytes())
            .map_err(|e| format!("bad nonce base64: {e}"))?;
        let sig_b64 = STANDARD.encode(self.identity.sign(&nonce));
        let auth = MeshWireMessage::Auth {
            client_env_id: self.identity.environment_id.clone(),
            client_pub_hex: self.identity.public_key_hex.clone(),
            host_label: self.host_label.clone(),
            signature_b64: sig_b64,
            one_time_secret,
            snapshot: self.delegate.local_snapshot(),
        };
        let auth_json = serde_json::to_string(&auth).map_err(|e| e.to_string())?;
        ws.send(WsMessage::Text(auth_json.into()))
            .await
            .map_err(|e| e.to_string())?;

        let ok_raw = tokio::time::timeout(Duration::from_secs(4), ws.next())
            .await
            .map_err(|_| "AuthOk timeout".to_string())?
            .ok_or_else(|| "peer closed before AuthOk".to_string())?
            .map_err(|e| e.to_string())?;
        let WsMessage::Text(ok_txt) = ok_raw else {
            return Err("expected text AuthOk".to_string());
        };
        match serde_json::from_str::<MeshWireMessage>(&ok_txt)
            .map_err(|e| format!("bad AuthOk JSON: {e}"))?
        {
            MeshWireMessage::AuthOk { snapshot, .. } => {
                let rtt = started.elapsed().as_millis() as u32;
                let mut updated_peer = peer.clone();
                updated_peer.last_seen_at = now_ms();
                self.update_peer_snapshot(
                    &peer.environment_id,
                    Some(updated_peer.clone()),
                    true,
                    Some(rtt),
                    Some(snapshot.clone()),
                );
                let status = RemotePeerStatus {
                    peer: updated_peer,
                    connected: true,
                    latency_ms: Some(rtt),
                    snapshot: Some(snapshot),
                    last_error: None,
                };
                Ok((ws, status))
            }
            MeshWireMessage::AuthError { code, message } => {
                Err(format!("mesh auth rejected ({code}): {message}"))
            }
            _ => Err("unexpected frame during auth".to_string()),
        }
    }

    fn register_connected_channel(
        &self,
        peer_env_id: &str,
    ) -> (
        mpsc::UnboundedSender<MeshWireMessage>,
        mpsc::UnboundedReceiver<MeshWireMessage>,
    ) {
        let (tx, rx) = mpsc::unbounded_channel::<MeshWireMessage>();
        if let Ok(mut g) = self.connected_txs.lock() {
            g.insert(peer_env_id.to_string(), tx.clone());
        }
        (tx, rx)
    }

    async fn run_ws_loop<S>(
        &self,
        peer_env_id: &str,
        ws: tokio_tungstenite::WebSocketStream<S>,
        send_pings: bool,
    ) -> Result<(), String>
    where
        S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send,
    {
        let (tx, rx) = self.register_connected_channel(peer_env_id);
        self.run_ws_loop_with_channel(peer_env_id, ws, send_pings, tx, rx)
            .await
    }

    async fn run_ws_loop_with_channel<S>(
        &self,
        peer_env_id: &str,
        ws: tokio_tungstenite::WebSocketStream<S>,
        send_pings: bool,
        tx: mpsc::UnboundedSender<MeshWireMessage>,
        mut rx: mpsc::UnboundedReceiver<MeshWireMessage>,
    ) -> Result<(), String>
    where
        S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send,
    {
        let (mut sink, mut stream) = ws.split();

        let mut shutdown_rx = self.shutdown_tx.subscribe();
        let mut ping_interval = tokio::time::interval(Duration::from_secs(12));
        ping_interval.tick().await;

        let loop_res: Result<(), String> = loop {
            tokio::select! {
                _ = shutdown_rx.changed() => {
                    if *shutdown_rx.borrow() {
                        let _ = sink.close().await;
                        break Ok(());
                    }
                }
                _ = ping_interval.tick(), if send_pings => {
                    let ping_txt = serde_json::to_string(&MeshWireMessage::Ping { ts: now_ms() }).unwrap();
                    if sink.send(WsMessage::Text(ping_txt.into())).await.is_err() {
                        break Err("ping send failed".to_string());
                    }
                }
                outbound = rx.recv() => {
                    let Some(msg) = outbound else {
                        break Ok(());
                    };
                    let txt = serde_json::to_string(&msg).map_err(|e| e.to_string())?;
                    if sink.send(WsMessage::Text(txt.into())).await.is_err() {
                        break Err("ws outbound write failed".to_string());
                    }
                }
                inbound = stream.next() => {
                    let Some(Ok(frame)) = inbound else {
                        break Ok(());
                    };
                    match frame {
                        WsMessage::Text(txt) => {
                            if let Ok(msg) = serde_json::from_str::<MeshWireMessage>(&txt) {
                                self.handle_wire_message(peer_env_id, msg, &tx);
                            }
                        }
                        WsMessage::Close(_) => break Ok(()),
                        _ => {}
                    }
                }
            }
        };

        if let Ok(mut g) = self.connected_txs.lock() {
            g.remove(peer_env_id);
        }
        self.mark_peer_disconnected(peer_env_id, loop_res.as_ref().err().cloned());
        loop_res
    }

    pub(crate) fn handle_wire_message(
        &self,
        peer_env_id: &str,
        msg: MeshWireMessage,
        reply_tx: &mpsc::UnboundedSender<MeshWireMessage>,
    ) {
        match msg {
            MeshWireMessage::SnapshotSync { snapshot } => {
                self.update_peer_snapshot(peer_env_id, None, true, None, Some(snapshot));
            }
            MeshWireMessage::RequestSync {
                last_epoch,
                last_seq,
            } => {
                let epoch = self.epoch.load(Ordering::Acquire);
                let latest_seq = self.seq.load(Ordering::Acquire);
                let events = if last_epoch != epoch || last_seq < latest_seq {
                    let mut snap = self.delegate.local_snapshot();
                    snap.epoch = epoch;
                    snap.seq = latest_seq;
                    vec![serde_json::to_value(snap).unwrap_or(serde_json::Value::Null)]
                } else {
                    Vec::new()
                };
                let _ = reply_tx.send(MeshWireMessage::SyncDelta {
                    epoch,
                    latest_seq,
                    events,
                });
            }
            MeshWireMessage::Ping { ts } => {
                let _ = reply_tx.send(MeshWireMessage::Pong { ts });
            }
            MeshWireMessage::Pong { ts } => {
                let rtt = now_ms().saturating_sub(ts).min(60_000) as u32;
                self.update_peer_snapshot(peer_env_id, None, true, Some(rtt), None);
            }
            MeshWireMessage::DecideAsk {
                request_id,
                ask_id,
                fence_token,
                action,
                channel,
                answer_text,
                biometric_verified,
                signer_env_id,
                signature_b64,
            } => {
                let sig_ok = (|| -> Result<(), String> {
                    if signer_env_id != peer_env_id {
                        return Err("signer env mismatch".to_string());
                    }
                    let pub_hex = self
                        .trusted_peers
                        .read()
                        .ok()
                        .and_then(|g| g.get(peer_env_id).map(|p| p.public_key_hex.clone()))
                        .ok_or_else(|| "unknown signer peer".to_string())?;
                    let sig = STANDARD
                        .decode(signature_b64.as_bytes())
                        .map_err(|e| e.to_string())?;
                    let msg_bytes = sign_decide_payload(&request_id, &ask_id, fence_token, action);
                    MeshIdentity::verify_peer_signature(&pub_hex, &msg_bytes, &sig)
                })();

                if let Err(err) = sig_ok {
                    let _ = reply_tx.send(MeshWireMessage::DecideAskResult {
                        request_id,
                        ok: false,
                        status: 403,
                        code: Some("INVALID_PEER_SIGNATURE".to_string()),
                        error: Some(err),
                        ask: None,
                    });
                    return;
                }

                match self.delegate.handle_remote_decide(
                    ask_id,
                    fence_token,
                    action,
                    channel,
                    answer_text,
                    biometric_verified,
                ) {
                    Ok(ask) => {
                        self.broadcast_ask_resolved(
                            ask.ask_id.clone(),
                            ask.status,
                            ask.fence_token,
                        );
                        let _ = reply_tx.send(MeshWireMessage::DecideAskResult {
                            request_id,
                            ok: true,
                            status: 200,
                            code: None,
                            error: None,
                            ask: Some(ask),
                        });
                    }
                    Err(err) => {
                        let _ = reply_tx.send(MeshWireMessage::DecideAskResult {
                            request_id,
                            ok: false,
                            status: err.http_status(),
                            code: Some(err.error_code().to_string()),
                            error: Some(err.to_string()),
                            ask: None,
                        });
                    }
                }
            }
            MeshWireMessage::DecideAskResult {
                request_id,
                ok,
                status,
                code,
                error,
                ask,
            } => {
                if let Ok(mut pending) = self.pending_decides.lock() {
                    if let Some(tx) = pending.remove(&request_id) {
                        let _ = tx.send(DecideRpcOutcome {
                            ok,
                            status,
                            code,
                            error,
                            ask,
                        });
                    }
                }
            }
            MeshWireMessage::SendPrompt {
                request_id,
                session_id,
                text,
                signer_env_id,
                signature_b64,
            } => {
                let sig_ok = (|| -> Result<(), String> {
                    if signer_env_id != peer_env_id {
                        return Err("signer env mismatch".to_string());
                    }
                    let pub_hex = self
                        .trusted_peers
                        .read()
                        .ok()
                        .and_then(|g| g.get(peer_env_id).map(|p| p.public_key_hex.clone()))
                        .ok_or_else(|| "unknown signer peer".to_string())?;
                    let sig = STANDARD
                        .decode(signature_b64.as_bytes())
                        .map_err(|e| e.to_string())?;
                    let msg_bytes = sign_prompt_payload(&request_id, &session_id, &text);
                    MeshIdentity::verify_peer_signature(&pub_hex, &msg_bytes, &sig)
                })();
                if let Err(err) = sig_ok {
                    let _ = reply_tx.send(MeshWireMessage::SendPromptResult {
                        request_id,
                        ok: false,
                        state: "refused".to_string(),
                        message_id: None,
                        reason: Some(err),
                    });
                    return;
                }
                let out = self.delegate.handle_remote_prompt(session_id, text);
                let _ = reply_tx.send(MeshWireMessage::SendPromptResult {
                    request_id,
                    ok: out.ok,
                    state: out.state,
                    message_id: out.message_id,
                    reason: out.reason,
                });
            }
            MeshWireMessage::SendPromptResult {
                request_id,
                ok,
                state,
                message_id,
                reason,
            } => {
                if let Ok(mut pending) = self.pending_prompts.lock() {
                    if let Some(tx) = pending.remove(&request_id) {
                        let _ = tx.send(PromptRpcOutcome {
                            ok,
                            state,
                            message_id,
                            reason,
                        });
                    }
                }
            }
            MeshWireMessage::AskResolved { ask_id, .. } => {
                if let Ok(mut statuses) = self.peer_statuses.write() {
                    if let Some(st) = statuses.get_mut(peer_env_id) {
                        if let Some(ref mut snap) = st.snapshot {
                            snap.asks.retain(|a| a.ask_id != ask_id);
                        }
                    }
                }
                self.delegate.on_peer_update(peer_env_id);
            }
            MeshWireMessage::PtySpawn {
                request_id,
                cwd,
                cols,
                rows,
                signer_env_id,
                signature_b64,
            } => {
                let sig_ok = (|| -> Result<(), String> {
                    if signer_env_id != peer_env_id {
                        return Err("signer env mismatch".to_string());
                    }
                    let pub_hex = self
                        .trusted_peers
                        .read()
                        .ok()
                        .and_then(|g| g.get(peer_env_id).map(|p| p.public_key_hex.clone()))
                        .ok_or_else(|| "unknown signer peer".to_string())?;
                    let sig = STANDARD
                        .decode(signature_b64.as_bytes())
                        .map_err(|e| e.to_string())?;
                    let msg_bytes = sign_pty_spawn_payload(&request_id, &cwd, cols, rows);
                    MeshIdentity::verify_peer_signature(&pub_hex, &msg_bytes, &sig)
                })();
                if let Err(err) = sig_ok {
                    let _ = reply_tx.send(MeshWireMessage::PtySpawnResult {
                        request_id,
                        ok: false,
                        pty_id: None,
                        error: Some(format!("INVALID_PEER_SIGNATURE: {err}")),
                    });
                    return;
                }
                let out = self.delegate.handle_remote_pty_spawn(
                    peer_env_id.to_string(),
                    cwd,
                    cols,
                    rows,
                    reply_tx.clone(),
                );
                let _ = reply_tx.send(MeshWireMessage::PtySpawnResult {
                    request_id,
                    ok: out.ok,
                    pty_id: out.pty_id,
                    error: out.error,
                });
            }
            MeshWireMessage::PtySpawnResult {
                request_id,
                ok,
                pty_id,
                error,
            } => {
                if let Ok(mut pending) = self.pending_pty_spawns.lock() {
                    if let Some(tx) = pending.remove(&request_id) {
                        let _ = tx.send(PtySpawnRpcOutcome { ok, pty_id, error });
                    }
                }
            }
            MeshWireMessage::PtyInput { pty_id, data_b64 } => {
                if let Ok(bytes) = STANDARD.decode(data_b64.as_bytes()) {
                    let _ = self.delegate.handle_remote_pty_input(pty_id, bytes);
                }
            }
            MeshWireMessage::PtyResize { pty_id, cols, rows } => {
                let _ = self.delegate.handle_remote_pty_resize(pty_id, cols, rows);
            }
            MeshWireMessage::PtyKill { pty_id } => {
                let _ = self.delegate.handle_remote_pty_kill(pty_id);
            }
            MeshWireMessage::PtyOutput { pty_id, data_b64 } => {
                if let Ok(bytes) = STANDARD.decode(data_b64.as_bytes()) {
                    let _ = self
                        .pty_output_tx
                        .send((peer_env_id.to_string(), pty_id, bytes));
                }
            }
            MeshWireMessage::DeviceTaskDispatch {
                request_id,
                action,
                params_json,
                summary,
                signer_env_id,
                signature_b64,
                ..
            } => {
                let sig_ok = (|| -> Result<(), String> {
                    if signer_env_id != peer_env_id {
                        return Err("signer env mismatch".to_string());
                    }
                    let pub_hex = self
                        .trusted_peers
                        .read()
                        .ok()
                        .and_then(|g| g.get(peer_env_id).map(|p| p.public_key_hex.clone()))
                        .ok_or_else(|| "unknown signer peer".to_string())?;
                    let sig = STANDARD
                        .decode(signature_b64.as_bytes())
                        .map_err(|e| e.to_string())?;
                    let msg_bytes =
                        sign_device_task_payload(&request_id, &action, &params_json, &summary);
                    MeshIdentity::verify_peer_signature(&pub_hex, &msg_bytes, &sig)
                })();
                if let Err(err) = sig_ok {
                    let _ = reply_tx.send(MeshWireMessage::DeviceTaskResult {
                        request_id,
                        ok: false,
                        status: "denied".to_string(),
                        code: Some("INVALID_PEER_SIGNATURE".to_string()),
                        result: None,
                        error: Some(err),
                    });
                    return;
                }
                let params: serde_json::Value =
                    serde_json::from_str(&params_json).unwrap_or_else(|_| serde_json::json!({}));
                let out = self.delegate.handle_remote_device_task(
                    peer_env_id.to_string(),
                    request_id.clone(),
                    action,
                    params,
                    summary,
                );
                let _ = reply_tx.send(MeshWireMessage::DeviceTaskResult {
                    request_id: out.request_id,
                    ok: out.ok,
                    status: out.status,
                    code: out.code,
                    result: out.result,
                    error: out.error,
                });
            }
            MeshWireMessage::DeviceTaskResult {
                request_id,
                ok,
                status,
                code,
                result,
                error,
            } => {
                if let Ok(mut pending) = self.pending_device_tasks.lock() {
                    if let Some(tx) = pending.remove(&request_id) {
                        let _ = tx.send(DeviceTaskRpcOutcome {
                            request_id,
                            ok,
                            status,
                            code,
                            result,
                            error,
                        });
                    }
                }
            }
            _ => {}
        }
    }

    fn update_peer_snapshot(
        &self,
        env_id: &str,
        peer_override: Option<MeshPeer>,
        connected: bool,
        latency_ms: Option<u32>,
        snapshot: Option<NodeSnapshotPayload>,
    ) {
        if let Ok(mut statuses) = self.peer_statuses.write() {
            let entry = statuses.entry(env_id.to_string()).or_insert_with(|| {
                let p = peer_override.clone().unwrap_or_else(|| MeshPeer {
                    environment_id: env_id.to_string(),
                    host_label: env_id.to_string(),
                    public_key_hex: String::new(),
                    tls_pin_sha256: String::new(),
                    routes: Vec::new(),
                    trust_hash: String::new(),
                    last_seen_at: now_ms(),
                    created_at: now_ms(),
                });
                RemotePeerStatus {
                    peer: p,
                    connected,
                    latency_ms,
                    snapshot: None,
                    last_error: None,
                }
            });
            if let Some(p) = peer_override {
                entry.peer = p;
            }
            entry.connected = connected;
            entry.peer.last_seen_at = now_ms();
            if latency_ms.is_some() {
                entry.latency_ms = latency_ms;
            }
            if let Some(snap) = snapshot {
                entry.snapshot = Some(snap);
            }
            entry.last_error = None;
        }
        self.delegate.on_peer_update(env_id);
    }

    fn mark_peer_disconnected(&self, env_id: &str, err: Option<String>) {
        if let Ok(mut statuses) = self.peer_statuses.write() {
            if let Some(entry) = statuses.get_mut(env_id) {
                entry.connected = false;
                if err.is_some() {
                    entry.last_error = err;
                }
            }
        }
        self.delegate.on_peer_update(env_id);
    }
}

pub fn mesh_plugin() -> BuiltinModulePlugin {
    BuiltinModulePlugin::new(
        builtin_manifest(
            "builtin.mesh",
            "P2P Encrypted Mesh (Tailscale/LAN)",
            "跨端加密 P2P 网格 (Tailscale/LAN)",
            vec![
                PluginPermission::SessionsRead,
                PluginPermission::ApprovalsRead,
                PluginPermission::NetworkOutbound,
            ],
            true,
        ),
        || Ok(()),
        || Ok(()),
        || 2_200 * 1024,
    )
}
