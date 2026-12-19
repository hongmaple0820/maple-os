//! Zero-trust stateless WebSocket relay (`maple-relay`).
//!
//! Security properties:
//! 1. **Zero decryption**: Relay never holds X25519/AES keys; it blindly routes `HandshakeInit`,
//!    `HandshakeAccept`, and `Envelope` frames between registered `host` and `client` sockets.
//! 2. **Anti-hijacking mailbox binding**: A `host` registering `mailboxId` MUST prove Ed25519
//!    ownership of the public key satisfying `compute_mailbox_id(pubKeyHex) == mailboxId`.
//! 3. **Timestamp skew & optional shared token guard**: Prevents trivial replay of `Register` frames.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use magpie_mesh::e2ee::{compute_mailbox_id, relay_register_sig_payload, RelayWireFrame};
use magpie_mesh::identity::MeshIdentity;
use serde_json::json;
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot};

const MAX_REGISTER_SKEW_MS: u64 = 5 * 60 * 1000;
const MAX_FRAME_BYTES: usize = 3 * 1024 * 1024;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Default)]
pub struct RelayConfig {
    pub bind_addr: String,
    pub required_token: Option<String>,
}

struct PeerHandle {
    env_id: String,
    tx: mpsc::UnboundedSender<String>,
}

#[derive(Default)]
struct MailboxBucket {
    host: Option<PeerHandle>,
    clients: HashMap<String, PeerHandle>,
}

#[derive(Clone)]
pub struct RelayState {
    mailboxes: Arc<RwLock<HashMap<String, MailboxBucket>>>,
    required_token: Option<String>,
}

impl RelayState {
    pub fn new(required_token: Option<String>) -> Self {
        Self {
            mailboxes: Arc::new(RwLock::new(HashMap::new())),
            required_token,
        }
    }

    pub fn stats(&self) -> (usize, usize, usize) {
        let guard = self.mailboxes.read().unwrap();
        let mailboxes = guard.len();
        let hosts = guard.values().filter(|b| b.host.is_some()).count();
        let clients: usize = guard.values().map(|b| b.clients.len()).sum();
        (mailboxes, hosts, clients)
    }
}

pub struct RunningRelay {
    pub addr: SocketAddr,
    pub state: RelayState,
    shutdown_tx: Option<oneshot::Sender<()>>,
}

impl RunningRelay {
    pub async fn shutdown(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
    }
}

pub fn build_relay_router(state: RelayState) -> Router {
    Router::new()
        .route("/health", get(handle_health))
        .route("/v1/ws", get(handle_ws_upgrade))
        .with_state(state)
}

pub async fn start_relay(cfg: RelayConfig) -> Result<RunningRelay, String> {
    let bind = if cfg.bind_addr.trim().is_empty() {
        "127.0.0.1:0".to_string()
    } else {
        cfg.bind_addr
    };
    let listener = TcpListener::bind(&bind)
        .await
        .map_err(|e| format!("bind relay on `{bind}` failed: {e}"))?;
    let addr = listener
        .local_addr()
        .map_err(|e| format!("local_addr failed: {e}"))?;
    let state = RelayState::new(cfg.required_token);
    let app = build_relay_router(state.clone());

    let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app)
            .with_graceful_shutdown(async {
                let _ = shutdown_rx.await;
            })
            .await;
    });

    Ok(RunningRelay {
        addr,
        state,
        shutdown_tx: Some(shutdown_tx),
    })
}

async fn handle_health(State(state): State<RelayState>) -> impl IntoResponse {
    let (mailboxes, hosts, clients) = state.stats();
    Json(json!({
        "ok": true,
        "service": "maple-relay",
        "version": env!("CARGO_PKG_VERSION"),
        "zeroTrustE2ee": true,
        "mailboxes": mailboxes,
        "onlineHosts": hosts,
        "onlineClients": clients,
        "at": now_ms(),
    }))
}

async fn handle_ws_upgrade(
    ws: WebSocketUpgrade,
    State(state): State<RelayState>,
) -> impl IntoResponse {
    ws.max_message_size(MAX_FRAME_BYTES)
        .on_upgrade(move |socket| handle_socket(socket, state))
}

fn send_frame(tx: &mpsc::UnboundedSender<String>, frame: &RelayWireFrame) {
    if let Ok(text) = serde_json::to_string(frame) {
        let _ = tx.send(text);
    }
}

async fn handle_socket(socket: WebSocket, state: RelayState) {
    let (mut ws_tx, mut ws_rx) = socket.split();
    let (out_tx, mut out_rx) = mpsc::unbounded_channel::<String>();

    let writer = tokio::spawn(async move {
        while let Some(msg) = out_rx.recv().await {
            if ws_tx.send(Message::Text(msg.into())).await.is_err() {
                break;
            }
        }
    });

    let mut reg_info: Option<(String, String, String)> = None; // (mailbox_id, env_id, role)

    while let Some(Ok(msg)) = ws_rx.next().await {
        let text = match msg {
            Message::Text(t) => t.to_string(),
            Message::Close(_) => break,
            Message::Ping(_) | Message::Pong(_) | Message::Binary(_) => continue,
        };

        let frame: RelayWireFrame = match serde_json::from_str(&text) {
            Ok(f) => f,
            Err(err) => {
                send_frame(
                    &out_tx,
                    &RelayWireFrame::Error {
                        code: "INVALID_FRAME".to_string(),
                        message: format!("malformed relay frame: {err}"),
                    },
                );
                continue;
            }
        };

        match frame {
            RelayWireFrame::Ping { ts } => {
                send_frame(&out_tx, &RelayWireFrame::Pong { ts });
            }
            RelayWireFrame::Pong { .. } => {}
            RelayWireFrame::Register {
                role,
                mailbox_id,
                env_id,
                pub_key_hex,
                ts,
                relay_token,
                sig_b64,
            } => {
                if role != "host" && role != "client" {
                    send_frame(
                        &out_tx,
                        &RelayWireFrame::Error {
                            code: "INVALID_ROLE".to_string(),
                            message: "role must be `host` or `client`".to_string(),
                        },
                    );
                    continue;
                }
                if let Some(ref req_tok) = state.required_token {
                    if relay_token.as_deref() != Some(req_tok.as_str()) {
                        send_frame(
                            &out_tx,
                            &RelayWireFrame::Error {
                                code: "UNAUTHORIZED_TOKEN".to_string(),
                                message: "invalid relay token".to_string(),
                            },
                        );
                        continue;
                    }
                }
                let now = now_ms();
                if now.abs_diff(ts) > MAX_REGISTER_SKEW_MS {
                    send_frame(
                        &out_tx,
                        &RelayWireFrame::Error {
                            code: "CLOCK_SKEW".to_string(),
                            message: "register timestamp outside 5m window".to_string(),
                        },
                    );
                    continue;
                }
                if role == "host" && compute_mailbox_id(&pub_key_hex) != mailbox_id {
                    send_frame(
                        &out_tx,
                        &RelayWireFrame::Error {
                            code: "MAILBOX_OWNERSHIP_FAILED".to_string(),
                            message: "host pubKeyHex does not derive mailboxId".to_string(),
                        },
                    );
                    continue;
                }
                let Ok(sig_bytes) = STANDARD.decode(sig_b64.as_bytes()) else {
                    send_frame(
                        &out_tx,
                        &RelayWireFrame::Error {
                            code: "INVALID_SIGNATURE".to_string(),
                            message: "invalid base64 sigB64".to_string(),
                        },
                    );
                    continue;
                };
                let sig_payload = relay_register_sig_payload(&mailbox_id, &env_id, ts, &role);
                if let Err(err) =
                    MeshIdentity::verify_peer_signature(&pub_key_hex, &sig_payload, &sig_bytes)
                {
                    send_frame(
                        &out_tx,
                        &RelayWireFrame::Error {
                            code: "REGISTER_SIG_INVALID".to_string(),
                            message: err,
                        },
                    );
                    continue;
                }

                let (host_online, notify_clients) = {
                    let mut map = state.mailboxes.write().unwrap();
                    let bucket = map.entry(mailbox_id.clone()).or_default();
                    let handle = PeerHandle {
                        env_id: env_id.clone(),
                        tx: out_tx.clone(),
                    };
                    if role == "host" {
                        bucket.host = Some(handle);
                        let client_txs: Vec<mpsc::UnboundedSender<String>> =
                            bucket.clients.values().map(|c| c.tx.clone()).collect();
                        (true, client_txs)
                    } else {
                        bucket.clients.insert(env_id.clone(), handle);
                        (bucket.host.is_some(), Vec::new())
                    }
                };

                reg_info = Some((mailbox_id.clone(), env_id.clone(), role.clone()));
                send_frame(
                    &out_tx,
                    &RelayWireFrame::Registered {
                        mailbox_id: mailbox_id.clone(),
                        env_id,
                        role,
                        host_online,
                    },
                );
                for ctx in notify_clients {
                    send_frame(
                        &ctx,
                        &RelayWireFrame::PeerStatus {
                            mailbox_id: mailbox_id.clone(),
                            host_online: true,
                        },
                    );
                }
            }
            RelayWireFrame::HandshakeInit { ref payload } => {
                let Some((ref reg_mb, ref reg_env, ref reg_role)) = reg_info else {
                    send_frame(
                        &out_tx,
                        &RelayWireFrame::Error {
                            code: "NOT_REGISTERED".to_string(),
                            message: "must register before sending handshake".to_string(),
                        },
                    );
                    continue;
                };
                if reg_role != "client" || reg_mb != &payload.mailbox_id || reg_env != &payload.from_env_id {
                    send_frame(
                        &out_tx,
                        &RelayWireFrame::Error {
                            code: "ROUTING_FORBIDDEN".to_string(),
                            message: "handshake-init sender or mailbox mismatch".to_string(),
                        },
                    );
                    continue;
                }
                let target_tx = {
                    let map = state.mailboxes.read().unwrap();
                    map.get(reg_mb).and_then(|b| b.host.as_ref().map(|h| h.tx.clone()))
                };
                if let Some(htx) = target_tx {
                    let _ = htx.send(text);
                } else {
                    send_frame(
                        &out_tx,
                        &RelayWireFrame::Error {
                            code: "HOST_OFFLINE".to_string(),
                            message: "target host mailbox is offline".to_string(),
                        },
                    );
                }
            }
            RelayWireFrame::HandshakeAccept { ref payload } => {
                let Some((ref reg_mb, ref reg_env, ref reg_role)) = reg_info else {
                    send_frame(
                        &out_tx,
                        &RelayWireFrame::Error {
                            code: "NOT_REGISTERED".to_string(),
                            message: "must register before sending handshake-accept".to_string(),
                        },
                    );
                    continue;
                };
                if reg_role != "host" || reg_mb != &payload.mailbox_id || reg_env != &payload.from_env_id {
                    send_frame(
                        &out_tx,
                        &RelayWireFrame::Error {
                            code: "ROUTING_FORBIDDEN".to_string(),
                            message: "handshake-accept sender or mailbox mismatch".to_string(),
                        },
                    );
                    continue;
                }
                let target_tx = {
                    let map = state.mailboxes.read().unwrap();
                    map.get(reg_mb)
                        .and_then(|b| b.clients.get(&payload.to_env_id))
                        .map(|c| c.tx.clone())
                };
                if let Some(ctx) = target_tx {
                    let _ = ctx.send(text);
                } else {
                    send_frame(
                        &out_tx,
                        &RelayWireFrame::Error {
                            code: "CLIENT_OFFLINE".to_string(),
                            message: "target client is offline".to_string(),
                        },
                    );
                }
            }
            RelayWireFrame::Envelope { ref envelope } => {
                let Some((ref reg_mb, ref reg_env, ref reg_role)) = reg_info else {
                    send_frame(
                        &out_tx,
                        &RelayWireFrame::Error {
                            code: "NOT_REGISTERED".to_string(),
                            message: "must register before sending envelope".to_string(),
                        },
                    );
                    continue;
                };
                if reg_mb != &envelope.mailbox_id || reg_env != &envelope.from_env_id {
                    send_frame(
                        &out_tx,
                        &RelayWireFrame::Error {
                            code: "ROUTING_FORBIDDEN".to_string(),
                            message: "envelope sender or mailbox mismatch".to_string(),
                        },
                    );
                    continue;
                }
                let target_tx = {
                    let map = state.mailboxes.read().unwrap();
                    map.get(reg_mb).and_then(|b| {
                        if reg_role == "client" {
                            b.host.as_ref().map(|h| h.tx.clone())
                        } else {
                            b.clients.get(&envelope.to_env_id).map(|c| c.tx.clone())
                        }
                    })
                };
                if let Some(tx) = target_tx {
                    let _ = tx.send(text);
                } else {
                    send_frame(
                        &out_tx,
                        &RelayWireFrame::Error {
                            code: if reg_role == "client" {
                                "HOST_OFFLINE".to_string()
                            } else {
                                "CLIENT_OFFLINE".to_string()
                            },
                            message: "target peer is offline".to_string(),
                        },
                    );
                }
            }
            _ => {}
        }
    }

    // Cleanup on disconnect
    if let Some((mailbox_id, env_id, role)) = reg_info {
        let notify_clients = {
            let mut map = state.mailboxes.write().unwrap();
            let mut clients_to_notify = Vec::new();
            if let Some(bucket) = map.get_mut(&mailbox_id) {
                if role == "host" {
                    if bucket.host.as_ref().is_some_and(|h| h.env_id == env_id) {
                        bucket.host = None;
                        clients_to_notify =
                            bucket.clients.values().map(|c| c.tx.clone()).collect();
                    }
                } else {
                    bucket.clients.remove(&env_id);
                }
                if bucket.host.is_none() && bucket.clients.is_empty() {
                    map.remove(&mailbox_id);
                }
            }
            clients_to_notify
        };
        for ctx in notify_clients {
            send_frame(
                &ctx,
                &RelayWireFrame::PeerStatus {
                    mailbox_id: mailbox_id.clone(),
                    host_online: false,
                },
            );
        }
    }

    drop(out_tx);
    let _ = writer.await;
}
