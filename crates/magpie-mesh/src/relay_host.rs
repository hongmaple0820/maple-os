//! Persistent Zero-Trust E2EE Relay Host Client for `MeshNode`.
//!
//! When a PC Workstation configures `MAPLE_RELAY_URL` (plus optional `MAPLE_RELAY_TOKEN`),
//! this background loop maintains a persistent WebSocket registration to `maple-relay`,
//! authenticates incoming mobile / WeChat MiniProgram clients against `MeshNode`'s trusted
//! Ed25519 peer table via forward-secret X25519 handshakes, decrypts inner `MeshWireMessage`
//! payloads (e.g. `DecideAsk`, `SendPrompt`, `Ping`, `RequestSync`), dispatches them through
//! the exact same `MeshNode::handle_wire_message` pipeline, and seals encrypted responses.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use tokio_tungstenite::{connect_async, tungstenite::Message as WsMessage};

use crate::e2ee::{
    compute_mailbox_id, relay_register_sig_payload, E2eeSession, RelayWireFrame,
};
use crate::node::MeshNode;
use crate::protocol::MeshWireMessage;

const REGISTER_TIMEOUT_SECS: u64 = 10;
const KEEPALIVE_INTERVAL_SECS: u64 = 25;
const MAX_BACKOFF_SECS: u64 = 15;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelayHostConfig {
    pub url: String,
    pub token: Option<String>,
}

impl RelayHostConfig {
    /// Reads `MAPLE_RELAY_URL` and optional `MAPLE_RELAY_TOKEN` from process environment.
    pub fn from_env() -> Option<Self> {
        let url = std::env::var("MAPLE_RELAY_URL")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())?;
        let token = std::env::var("MAPLE_RELAY_TOKEN")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        Some(Self { url, token })
    }
}

/// Live status snapshot of the persistent Relay Host uplink exposed via `/api/mesh/status`.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RelayHostStatus {
    pub configured: bool,
    pub connected: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mailbox_id: Option<String>,
    pub active_e2ee_sessions: usize,
    pub reconnect_attempts: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_connected_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

/// Validates relay URL: allows `wss://` for all hosts, and `ws://127.0.0.1` / `ws://localhost`
/// strictly for local loopback development and automated tests.
pub fn validate_relay_host_url(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("wss://")
        || lower.starts_with("ws://127.0.0.1")
        || lower.starts_with("ws://localhost")
        || lower.starts_with("ws://[::1]")
    {
        Ok(())
    } else {
        Err(format!(
            "relay URL `{trimmed}` must use wss:// (plaintext ws:// is only allowed on loopback)"
        ))
    }
}

async fn send_relay_frame<S>(ws_tx: &mut S, frame: &RelayWireFrame) -> Result<(), String>
where
    S: SinkExt<WsMessage, Error = tokio_tungstenite::tungstenite::Error> + Unpin,
{
    let text = serde_json::to_string(frame).map_err(|e| format!("serialize relay frame: {e}"))?;
    ws_tx
        .send(WsMessage::Text(text.into()))
        .await
        .map_err(|e| format!("send relay frame failed: {e}"))
}

/// Runs the persistent Relay Host loop with exponential backoff reconnect until `MeshNode::shutdown`.
pub async fn run_relay_host_loop(node: Arc<MeshNode>, cfg: RelayHostConfig) {
    let mailbox_id = compute_mailbox_id(&node.identity.public_key_hex);
    let mut shutdown_rx = node.subscribe_shutdown();
    let mut attempt: u32 = 0;

    node.set_relay_status(RelayHostStatus {
        configured: true,
        connected: false,
        url: Some(cfg.url.clone()),
        mailbox_id: Some(mailbox_id.clone()),
        active_e2ee_sessions: 0,
        reconnect_attempts: 0,
        last_connected_at: None,
        last_error: None,
    });

    loop {
        if *shutdown_rx.borrow() {
            break;
        }

        let res = run_relay_connection_once(&node, &cfg, &mailbox_id, &mut shutdown_rx).await;
        node.set_relay_broadcast_tx(None);

        if *shutdown_rx.borrow() {
            break;
        }

        let err_msg = match res {
            Ok(()) => Some("relay connection closed".to_string()),
            Err(e) => Some(e),
        };
        attempt = attempt.saturating_add(1);
        let prev_last_connected = node.relay_host_status().last_connected_at;
        node.set_relay_status(RelayHostStatus {
            configured: true,
            connected: false,
            url: Some(cfg.url.clone()),
            mailbox_id: Some(mailbox_id.clone()),
            active_e2ee_sessions: 0,
            reconnect_attempts: attempt,
            last_connected_at: prev_last_connected,
            last_error: err_msg,
        });

        let delay_secs = (1_u64 << attempt.saturating_sub(1).min(4)).min(MAX_BACKOFF_SECS);
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(delay_secs)) => {}
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() {
                    break;
                }
            }
        }
    }

    node.set_relay_broadcast_tx(None);
    let mut final_st = node.relay_host_status();
    final_st.connected = false;
    final_st.active_e2ee_sessions = 0;
    node.set_relay_status(final_st);
}

async fn run_relay_connection_once(
    node: &Arc<MeshNode>,
    cfg: &RelayHostConfig,
    mailbox_id: &str,
    shutdown_rx: &mut tokio::sync::watch::Receiver<bool>,
) -> Result<(), String> {
    let (ws, _) = tokio::time::timeout(Duration::from_secs(10), connect_async(&cfg.url))
        .await
        .map_err(|_| format!("connect to relay `{}` timed out", cfg.url))?
        .map_err(|e| format!("connect to relay `{}` failed: {e}", cfg.url))?;

    let (mut ws_tx, mut ws_rx) = ws.split();

    // 1. Send Ed25519-signed host mailbox registration
    let ts = now_ms();
    let sig_payload = relay_register_sig_payload(
        mailbox_id,
        &node.identity.environment_id,
        ts,
        "host",
    );
    let sig_b64 = STANDARD.encode(node.identity.sign(&sig_payload));
    let reg = RelayWireFrame::Register {
        role: "host".to_string(),
        mailbox_id: mailbox_id.to_string(),
        env_id: node.identity.environment_id.clone(),
        pub_key_hex: node.identity.public_key_hex.clone(),
        ts,
        relay_token: cfg.token.clone(),
        sig_b64,
    };
    send_relay_frame(&mut ws_tx, &reg).await?;

    // 2. Wait for Registered ack
    let reg_ack = tokio::time::timeout(Duration::from_secs(REGISTER_TIMEOUT_SECS), async {
        while let Some(item) = ws_rx.next().await {
            match item {
                Ok(WsMessage::Text(text)) => {
                    let frame: RelayWireFrame = serde_json::from_str(&text)
                        .map_err(|e| format!("invalid relay register ack: {e}"))?;
                    return Ok(frame);
                }
                Ok(WsMessage::Ping(_)) | Ok(WsMessage::Pong(_)) => continue,
                Ok(WsMessage::Close(_)) => return Err("relay closed during register".to_string()),
                Ok(WsMessage::Binary(_)) | Ok(WsMessage::Frame(_)) => continue,
                Err(e) => return Err(format!("relay ws read error: {e}")),
            }
        }
        Err("relay stream ended during register".to_string())
    })
    .await
    .map_err(|_| "relay register ack timed out".to_string())??;

    match reg_ack {
        RelayWireFrame::Registered { .. } => {}
        RelayWireFrame::Error { code, message } => {
            return Err(format!("relay rejected host register ({code}): {message}"));
        }
        other => {
            return Err(format!("unexpected relay frame during register: {other:?}"));
        }
    }

    let connected_at = now_ms();
    node.set_relay_status(RelayHostStatus {
        configured: true,
        connected: true,
        url: Some(cfg.url.clone()),
        mailbox_id: Some(mailbox_id.to_string()),
        active_e2ee_sessions: 0,
        reconnect_attempts: 0,
        last_connected_at: Some(connected_at),
        last_error: None,
    });

    let (broadcast_tx, mut broadcast_rx) = mpsc::unbounded_channel::<MeshWireMessage>();
    node.set_relay_broadcast_tx(Some(broadcast_tx));

    let mut sessions: HashMap<String, E2eeSession> = HashMap::new();
    let mut keepalive = tokio::time::interval(Duration::from_secs(KEEPALIVE_INTERVAL_SECS));
    keepalive.tick().await; // consume immediate first tick

    loop {
        tokio::select! {
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() {
                    let _ = ws_tx.send(WsMessage::Close(None)).await;
                    return Ok(());
                }
            }
            _ = keepalive.tick() => {
                send_relay_frame(&mut ws_tx, &RelayWireFrame::Ping { ts: now_ms() }).await?;
            }
            maybe_bcast = broadcast_rx.recv() => {
                let Some(bcast_msg) = maybe_bcast else { break };
                for session in sessions.values_mut() {
                    if let Ok(env) = session.seal_message(&bcast_msg) {
                        let _ = send_relay_frame(&mut ws_tx, &RelayWireFrame::Envelope { envelope: env }).await;
                    }
                }
            }
            inbound = ws_rx.next() => {
                let Some(item) = inbound else {
                    return Err("relay websocket EOF".to_string());
                };
                match item {
                    Ok(WsMessage::Text(text)) => {
                        let Ok(frame) = serde_json::from_str::<RelayWireFrame>(&text) else {
                            continue;
                        };
                        match frame {
                            RelayWireFrame::Ping { ts } => {
                                send_relay_frame(&mut ws_tx, &RelayWireFrame::Pong { ts }).await?;
                            }
                            RelayWireFrame::Pong { .. } | RelayWireFrame::PeerStatus { .. } | RelayWireFrame::Registered { .. } => {}
                            RelayWireFrame::Error { code, message } => {
                                let mut st = node.relay_host_status();
                                st.last_error = Some(format!("{code}: {message}"));
                                node.set_relay_status(st);
                            }
                            RelayWireFrame::HandshakeInit { payload } => {
                                let Some(expected_pub) = node.trusted_peer_public_key(&payload.from_env_id) else {
                                    let _ = send_relay_frame(
                                        &mut ws_tx,
                                        &RelayWireFrame::Error {
                                            code: "UNTRUSTED_PEER".to_string(),
                                            message: format!(
                                                "peer `{}` is not in host trusted peers table",
                                                payload.from_env_id
                                            ),
                                        },
                                    )
                                    .await;
                                    continue;
                                };
                                match E2eeSession::accept_handshake(&node.identity, &expected_pub, &payload) {
                                    Ok((session, accept)) => {
                                        sessions.insert(payload.session_id.clone(), session);
                                        let mut st = node.relay_host_status();
                                        st.active_e2ee_sessions = sessions.len();
                                        node.set_relay_status(st);
                                        send_relay_frame(
                                            &mut ws_tx,
                                            &RelayWireFrame::HandshakeAccept { payload: accept },
                                        )
                                        .await?;
                                    }
                                    Err(err) => {
                                        let _ = send_relay_frame(
                                            &mut ws_tx,
                                            &RelayWireFrame::Error {
                                                code: "E2EE_HANDSHAKE_REJECTED".to_string(),
                                                message: err,
                                            },
                                        )
                                        .await;
                                    }
                                }
                            }
                            RelayWireFrame::Envelope { envelope } => {
                                let Some(session) = sessions.get_mut(&envelope.session_id) else {
                                    let _ = send_relay_frame(
                                        &mut ws_tx,
                                        &RelayWireFrame::Error {
                                            code: "UNKNOWN_E2EE_SESSION".to_string(),
                                            message: format!("unknown sessionId `{}`", envelope.session_id),
                                        },
                                    )
                                    .await;
                                    continue;
                                };
                                let msg = match session.open_message(&envelope) {
                                    Ok(m) => m,
                                    Err(err) => {
                                        let _ = send_relay_frame(
                                            &mut ws_tx,
                                            &RelayWireFrame::Error {
                                                code: "E2EE_OPEN_FAILED".to_string(),
                                                message: err,
                                            },
                                        )
                                        .await;
                                        continue;
                                    }
                                };

                                let (reply_tx, mut reply_rx) = mpsc::unbounded_channel::<MeshWireMessage>();
                                node.handle_wire_message(&envelope.from_env_id, msg, &reply_tx);
                                drop(reply_tx);

                                while let Some(reply_msg) = reply_rx.recv().await {
                                    match session.seal_message(&reply_msg) {
                                        Ok(sealed) => {
                                            send_relay_frame(
                                                &mut ws_tx,
                                                &RelayWireFrame::Envelope { envelope: sealed },
                                            )
                                            .await?;
                                        }
                                        Err(err) => {
                                            let _ = send_relay_frame(
                                                &mut ws_tx,
                                                &RelayWireFrame::Error {
                                                    code: "E2EE_SEAL_FAILED".to_string(),
                                                    message: err,
                                                },
                                            )
                                            .await;
                                        }
                                    }
                                }
                            }
                            RelayWireFrame::Register { .. } | RelayWireFrame::HandshakeAccept { .. } => {}
                        }
                    }
                    Ok(WsMessage::Ping(payload)) => {
                        let _ = ws_tx.send(WsMessage::Pong(payload)).await;
                    }
                    Ok(WsMessage::Pong(_)) | Ok(WsMessage::Binary(_)) | Ok(WsMessage::Frame(_)) => {}
                    Ok(WsMessage::Close(_)) => return Ok(()),
                    Err(e) => return Err(format!("relay ws error: {e}")),
                }
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relay_host_url_validation_allows_wss_and_loopback_ws_only() {
        assert!(validate_relay_host_url("wss://relay.maple-os.top/v1/ws").is_ok());
        assert!(validate_relay_host_url("ws://127.0.0.1:3480/v1/ws").is_ok());
        assert!(validate_relay_host_url("ws://localhost:3480/v1/ws").is_ok());
        assert!(validate_relay_host_url("ws://192.168.1.50:3480/v1/ws").is_err());
        assert!(validate_relay_host_url("http://relay.maple-os.top/v1/ws").is_err());
    }
}
