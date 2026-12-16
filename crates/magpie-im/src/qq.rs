use std::sync::Arc;

use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message as WsMessage;

use crate::security::ImChannel;
use crate::ImHub;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct OneBotInboundEvent {
    pub user_id: String,
    pub display_name: String,
    pub message_type: String,
    pub is_group: bool,
    pub text: String,
}

pub fn parse_onebot_event(raw: &str) -> Option<OneBotInboundEvent> {
    let v: Value = serde_json::from_str(raw).ok()?;
    if v.get("post_type").and_then(|x| x.as_str()) != Some("message") {
        return None;
    }
    let msg_type = v
        .get("message_type")
        .and_then(|x| x.as_str())
        .unwrap_or("private")
        .to_string();
    let is_group = msg_type != "private" || v.get("group_id").is_some();
    let user_id = v
        .get("user_id")
        .and_then(|x| {
            x.as_i64()
                .map(|n| n.to_string())
                .or_else(|| x.as_str().map(str::to_string))
        })
        .unwrap_or_default();
    let display_name = v
        .pointer("/sender/nickname")
        .and_then(|x| x.as_str())
        .unwrap_or("QQ User")
        .to_string();
    let text = v
        .get("raw_message")
        .or_else(|| v.get("message"))
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();

    if user_id.is_empty() || text.trim().is_empty() {
        return None;
    }
    Some(OneBotInboundEvent {
        user_id,
        display_name,
        message_type: msg_type,
        is_group,
        text,
    })
}

pub fn build_onebot_private_reply(user_id: &str, text: &str) -> Value {
    let uid_val = user_id
        .parse::<i64>()
        .map(Value::from)
        .unwrap_or_else(|_| Value::String(user_id.to_string()));
    json!({
        "action": "send_private_msg",
        "params": {
            "user_id": uid_val,
            "message": text
        }
    })
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct QqOfficialEvent {
    pub is_group: bool,
    pub user_id: String,
    pub msg_id: Option<String>,
    pub content: String,
}

/// Parses QQ Official Bot OpenAPI WebSocket dispatch (`op = 0`) with optional `msg_id` for replies.
pub fn parse_qq_official_event(raw: &str) -> Option<QqOfficialEvent> {
    let v: Value = serde_json::from_str(raw).ok()?;
    if v.get("op").and_then(|x| x.as_u64()) != Some(0) {
        return None;
    }
    let evt_type = v.get("t").and_then(|x| x.as_str()).unwrap_or("");
    let is_group = evt_type.contains("GROUP") || evt_type.contains("AT_MESSAGE");
    let user_id = v
        .pointer("/d/author/user_openid")
        .or_else(|| v.pointer("/d/author/id"))
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let msg_id = v
        .pointer("/d/id")
        .and_then(|x| x.as_str())
        .map(str::to_string);
    let content = v
        .pointer("/d/content")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    Some(QqOfficialEvent {
        is_group,
        user_id,
        msg_id,
        content,
    })
}

/// Parses QQ Official Bot OpenAPI WebSocket dispatch (`op = 0`) for C2C vs Group isolation.
pub fn parse_qq_official_dispatch(raw: &str) -> Option<(bool, String, String)> {
    let ev = parse_qq_official_event(raw)?;
    Some((ev.is_group, ev.user_id, ev.content))
}

pub async fn send_qq_official_c2c_reply(
    http: &reqwest::Client,
    api_base: &str,
    bot_token: &str,
    openid: &str,
    text: &str,
    msg_id: Option<&str>,
) -> Result<Value, String> {
    let base = api_base.trim().trim_end_matches('/');
    let base = if base.is_empty() {
        "https://api.sgroup.qq.com"
    } else {
        base
    };
    let url = format!("{base}/v2/users/{openid}/messages");
    let mut payload = json!({
        "content": text,
        "msg_type": 0,
        "msg_seq": 1,
    });
    if let Some(mid) = msg_id.filter(|s| !s.trim().is_empty()) {
        payload["msg_id"] = Value::String(mid.to_string());
    }
    let resp = http
        .post(&url)
        .header("Authorization", format!("QQBot {}", bot_token.trim()))
        .header("Content-Type", "application/json")
        .body(payload.to_string())
        .send()
        .await
        .map_err(|e| format!("QQ Official C2C reply failed: {e}"))?;
    let status = resp.status();
    let txt = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!("QQ Official HTTP {status}: {txt}"));
    }
    Ok(serde_json::from_str(&txt).unwrap_or_else(|_| json!({ "raw": txt })))
}

/// Connects to an external OneBot v11 Forward WebSocket (NapCatQQ / Lagrange.Core) and handles
/// inbound private messages + outbound replies until `shutdown_rx` signals stop.
pub async fn run_onebot_forward_ws(
    hub: Arc<ImHub>,
    ws_url: String,
    access_token: Option<String>,
    mut outbound_rx: mpsc::UnboundedReceiver<(String, String)>,
    mut shutdown_rx: watch::Receiver<bool>,
) -> Result<(), String> {
    let mut req = ws_url
        .as_str()
        .into_client_request()
        .map_err(|e| format!("invalid OneBot ws URL: {e}"))?;
    if let Some(tok) = access_token.as_deref().filter(|t| !t.trim().is_empty()) {
        let hv = format!("Bearer {}", tok.trim())
            .parse()
            .map_err(|e| format!("invalid OneBot token header: {e}"))?;
        req.headers_mut().insert("Authorization", hv);
    }

    let (ws, _) = tokio_tungstenite::connect_async(req)
        .await
        .map_err(|e| format!("OneBot WS connect failed: {e}"))?;
    let (mut sink, mut stream) = ws.split();
    hub.set_channel_connected("qq-onebot", true);

    loop {
        tokio::select! {
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() {
                    let _ = sink.close().await;
                    break;
                }
            }
            out = outbound_rx.recv() => {
                let Some((uid, reply_txt)) = out else { break };
                let payload = build_onebot_private_reply(&uid, &reply_txt).to_string();
                if sink.send(WsMessage::Text(payload.into())).await.is_err() {
                    break;
                }
            }
            inbound = stream.next() => {
                let Some(Ok(frame)) = inbound else { break };
                if let WsMessage::Text(txt) = frame {
                    if let Some(ev) = parse_onebot_event(&txt) {
                        if let Some(reply) = hub.process_inbound(
                            ImChannel::QqOnebot,
                            &ev.user_id,
                            &ev.display_name,
                            ev.is_group,
                            &ev.text,
                        ) {
                            let payload = build_onebot_private_reply(&ev.user_id, &reply).to_string();
                            if sink.send(WsMessage::Text(payload.into())).await.is_err() {
                                break;
                            }
                        }
                    }
                } else if let WsMessage::Close(_) = frame {
                    break;
                }
            }
        }
    }

    hub.set_channel_connected("qq-onebot", false);
    Ok(())
}

/// Connects to QQ Official Bot OpenAPI WebSocket gateway (`op=10` Hello -> `op=2` Identify + Heartbeat).
pub async fn run_qq_official_ws(
    hub: Arc<ImHub>,
    gateway_url: String,
    bot_token: String,
    api_base: String,
    mut outbound_rx: mpsc::UnboundedReceiver<(String, String)>,
    mut shutdown_rx: watch::Receiver<bool>,
) -> Result<(), String> {
    let (ws, _) = tokio_tungstenite::connect_async(gateway_url.as_str())
        .await
        .map_err(|e| format!("QQ Official WS connect failed: {e}"))?;
    let (mut sink, mut stream) = ws.split();
    hub.set_channel_connected("qq-official", true);

    let mut identified = false;
    let mut seq: Option<u64> = None;
    let mut hb_interval = tokio::time::interval(std::time::Duration::from_secs(30));
    hb_interval.tick().await;
    let http = reqwest::Client::new();

    loop {
        tokio::select! {
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() {
                    let _ = sink.close().await;
                    break;
                }
            }
            out = outbound_rx.recv() => {
                let Some((openid, text)) = out else { break };
                let _ = send_qq_official_c2c_reply(&http, &api_base, &bot_token, &openid, &text, None).await;
            }
            _ = hb_interval.tick(), if identified => {
                let hb = json!({ "op": 1, "d": seq }).to_string();
                if sink.send(WsMessage::Text(hb.into())).await.is_err() {
                    break;
                }
            }
            inbound = stream.next() => {
                let Some(Ok(frame)) = inbound else { break };
                let WsMessage::Text(txt) = frame else { continue };
                let Ok(v) = serde_json::from_str::<Value>(&txt) else { continue };
                if let Some(s) = v.get("s").and_then(|x| x.as_u64()) {
                    seq = Some(s);
                }
                match v.get("op").and_then(|x| x.as_u64()) {
                    Some(10) => {
                        let ms = v.pointer("/d/heartbeat_interval").and_then(|x| x.as_u64()).unwrap_or(30_000).max(5_000);
                        hb_interval = tokio::time::interval(std::time::Duration::from_millis(ms));
                        hb_interval.tick().await;
                        let identify = json!({
                            "op": 2,
                            "d": {
                                "token": format!("QQBot {bot_token}"),
                                "intents": (1 << 25),
                                "shard": [0, 1]
                            }
                        }).to_string();
                        if sink.send(WsMessage::Text(identify.into())).await.is_err() {
                            break;
                        }
                        identified = true;
                    }
                    Some(0) => {
                        if let Some(ev) = parse_qq_official_event(&txt) {
                            let hub_ref = Arc::clone(&hub);
                            let uid = ev.user_id.clone();
                            let is_grp = ev.is_group;
                            let content = ev.content.clone();
                            let reply = tokio::task::spawn_blocking(move || {
                                hub_ref.process_inbound(
                                    ImChannel::QqOfficial,
                                    &uid,
                                    "QQ C2C User",
                                    is_grp,
                                    &content,
                                )
                            })
                            .await
                            .ok()
                            .flatten();
                            if let Some(reply) = reply {
                                let _ = send_qq_official_c2c_reply(
                                    &http,
                                    &api_base,
                                    &bot_token,
                                    &ev.user_id,
                                    &reply,
                                    ev.msg_id.as_deref(),
                                )
                                .await;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    hub.set_channel_connected("qq-official", false);
    Ok(())
}
