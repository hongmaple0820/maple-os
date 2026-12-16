use std::io::Read;

use flate2::read::ZlibDecoder;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::watch;
use tokio_tungstenite::tungstenite::Message as WsMessage;

pub const BILIBILI_EXPERIMENTAL_NOTICE: &str =
    "[实验性 / 非官方协议] 依赖主号 SESSDATA Cookie 轮询，内置凭证过期预警、退避限频与风控免责提示，不作为企业级 SLA 主通道。";

pub const OP_HEARTBEAT: u32 = 2;
pub const OP_MESSAGE: u32 = 5;
pub const OP_AUTH: u32 = 7;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DanmakuPetEvent {
    pub room_id: u64,
    pub sender: String,
    pub text: String,
    pub is_gift: bool,
}

/// Encodes a 16-byte big-endian Bilibili Live Danmaku binary WebSocket packet.
pub fn encode_bilibili_packet(proto_ver: u16, op: u32, body: &[u8]) -> Vec<u8> {
    let total_len = (16 + body.len()) as u32;
    let mut out = Vec::with_capacity(16 + body.len());
    out.extend_from_slice(&total_len.to_be_bytes());
    out.extend_from_slice(&16u16.to_be_bytes());
    out.extend_from_slice(&proto_ver.to_be_bytes());
    out.extend_from_slice(&op.to_be_bytes());
    out.extend_from_slice(&1u32.to_be_bytes());
    out.extend_from_slice(body);
    out
}

/// Decodes one or more Bilibili Live binary packets (supporting `proto_ver == 2` zlib inflation).
pub fn decode_bilibili_packets(raw: &[u8]) -> Vec<(u32, Vec<u8>)> {
    let mut out = Vec::new();
    let mut offset = 0usize;
    while offset + 16 <= raw.len() {
        let total_len = u32::from_be_bytes([
            raw[offset],
            raw[offset + 1],
            raw[offset + 2],
            raw[offset + 3],
        ]) as usize;
        let header_len = u16::from_be_bytes([raw[offset + 4], raw[offset + 5]]) as usize;
        let proto_ver = u16::from_be_bytes([raw[offset + 6], raw[offset + 7]]);
        let op = u32::from_be_bytes([
            raw[offset + 8],
            raw[offset + 9],
            raw[offset + 10],
            raw[offset + 11],
        ]);
        if total_len < header_len || header_len < 16 || offset + total_len > raw.len() {
            break;
        }
        let body = &raw[offset + header_len..offset + total_len];
        if op == OP_MESSAGE && proto_ver == 2 {
            let mut decoder = ZlibDecoder::new(body);
            let mut inflated = Vec::new();
            if decoder.read_to_end(&mut inflated).is_ok() {
                out.extend(decode_bilibili_packets(&inflated));
            }
        } else {
            out.push((op, body.to_vec()));
        }
        offset += total_len;
    }
    out
}

/// Extracts only safe, displayable danmaku/gift pet events; NEVER routes commands or approvals.
pub fn parse_danmaku_pet_event(room_id: u64, json_bytes: &[u8]) -> Option<DanmakuPetEvent> {
    let v: Value = serde_json::from_slice(json_bytes).ok()?;
    let cmd = v.get("cmd").and_then(|x| x.as_str()).unwrap_or("");
    if cmd == "DANMU_MSG" || cmd.starts_with("DANMU_MSG:") {
        let info = v.get("info")?.as_array()?;
        let text = info.get(1)?.as_str()?.trim().to_string();
        let sender = info
            .get(2)
            .and_then(|u| u.as_array())
            .and_then(|u| u.get(1))
            .and_then(|n| n.as_str())
            .unwrap_or("观众")
            .to_string();
        let safe_text: String = text
            .chars()
            .filter(|c| !c.is_control())
            .take(48)
            .collect();
        if safe_text.is_empty() {
            return None;
        }
        return Some(DanmakuPetEvent {
            room_id,
            sender,
            text: safe_text,
            is_gift: false,
        });
    }
    if cmd == "SEND_GIFT" {
        let data = v.get("data")?;
        let uname = data
            .get("uname")
            .and_then(|x| x.as_str())
            .unwrap_or("水友");
        let gift_name = data
            .get("giftName")
            .and_then(|x| x.as_str())
            .unwrap_or("投喂");
        let num = data.get("num").and_then(|x| x.as_u64()).unwrap_or(1);
        return Some(DanmakuPetEvent {
            room_id,
            sender: uname.to_string(),
            text: format!("感谢 {uname} 投喂 {gift_name} x{num}"),
            is_gift: true,
        });
    }
    None
}

/// Connects to Bilibili Live Danmaku binary WebSocket (`OP_AUTH` + `proto_ver=2` zlib inflation).
/// Physically accepts ONLY `on_pet_event` callback so stream viewers can NEVER execute approvals.
pub async fn run_bilibili_live_ws<F>(
    ws_url: String,
    room_id: u64,
    on_pet_event: F,
    mut shutdown_rx: watch::Receiver<bool>,
) -> Result<(), String>
where
    F: Fn(DanmakuPetEvent) + Send + Sync,
{
    let (ws, _) = tokio_tungstenite::connect_async(ws_url.as_str())
        .await
        .map_err(|e| format!("Bilibili Live WS connect failed: {e}"))?;
    let (mut sink, mut stream) = ws.split();

    let auth_body = json!({
        "uid": 0,
        "roomid": room_id,
        "protover": 2,
        "platform": "web",
        "type": 2
    })
    .to_string();
    sink.send(WsMessage::Binary(
        encode_bilibili_packet(1, OP_AUTH, auth_body.as_bytes()).into(),
    ))
    .await
    .map_err(|e| format!("Bilibili auth packet failed: {e}"))?;

    let mut hb_interval = tokio::time::interval(std::time::Duration::from_secs(30));
    hb_interval.tick().await;

    loop {
        tokio::select! {
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() {
                    let _ = sink.close().await;
                    break;
                }
            }
            _ = hb_interval.tick() => {
                let hb = encode_bilibili_packet(1, OP_HEARTBEAT, b"[object Object]");
                if sink.send(WsMessage::Binary(hb.into())).await.is_err() {
                    break;
                }
            }
            inbound = stream.next() => {
                let Some(Ok(frame)) = inbound else { break };
                let bytes = match frame {
                    WsMessage::Binary(b) => b.to_vec(),
                    WsMessage::Close(_) => break,
                    _ => continue,
                };
                for (op, body) in decode_bilibili_packets(&bytes) {
                    if op == OP_MESSAGE {
                        if let Some(ev) = parse_danmaku_pet_event(room_id, &body) {
                            on_pet_event(ev);
                        }
                    }
                }
            }
        }
    }

    Ok(())
}

/// Experimental Bilibili private DM poller (`[实验性 / 非官方协议]`) with strict backoff & SESSDATA expiry warning.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BilibiliDmPollerState {
    pub experimental_notice: String,
    pub backoff_seconds: u64,
    pub credential_expiring: bool,
}

impl BilibiliDmPollerState {
    pub fn new(sessdata_expires_at_ms: Option<u64>, now_ms: u64) -> Self {
        let expiring = sessdata_expires_at_ms
            .is_some_and(|exp| exp.saturating_sub(now_ms) <= 24 * 3_600_000);
        Self {
            experimental_notice: BILIBILI_EXPERIMENTAL_NOTICE.to_string(),
            backoff_seconds: 8,
            credential_expiring: expiring,
        }
    }

    pub fn record_rate_limit(&mut self) {
        self.backoff_seconds = (self.backoff_seconds * 2).clamp(8, 120);
    }

    pub fn record_ok(&mut self) {
        self.backoff_seconds = 8;
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BilibiliDmSessionItem {
    pub talker_id: u64,
    pub last_msg: String,
    pub timestamp: u64,
}

/// Polls Bilibili experimental DM sessions with explicit `SESSDATA` expiry and `-412`/429 backoff.
pub async fn poll_bilibili_dm_sessions(
    http: &reqwest::Client,
    api_url: &str,
    sessdata: &str,
    state: &mut BilibiliDmPollerState,
) -> Result<Vec<BilibiliDmSessionItem>, String> {
    if sessdata.trim().is_empty() {
        return Err("missing SESSDATA cookie".to_string());
    }
    let resp = http
        .get(api_url)
        .header("Cookie", format!("SESSDATA={}", sessdata.trim()))
        .send()
        .await
        .map_err(|e| format!("Bilibili DM request failed: {e}"))?;
    let status_code = resp.status().as_u16();
    if status_code == 401 {
        state.credential_expiring = true;
        return Err("Bilibili DM 401 Unauthorized — SESSDATA expired".to_string());
    }
    if status_code == 412 || status_code == 429 {
        state.record_rate_limit();
        return Err(format!("Bilibili DM rate limited ({status_code}), backoff {}s", state.backoff_seconds));
    }
    let body = resp
        .text()
        .await
        .map_err(|e| format!("Bilibili DM read failed: {e}"))?;
    let v: Value = serde_json::from_str(&body)
        .map_err(|e| format!("Bilibili DM JSON parse failed: {e}"))?;
    let code = v.get("code").and_then(|x| x.as_i64()).unwrap_or(-1);
    if code == -101 {
        state.credential_expiring = true;
        return Err("Bilibili DM code -101 — SESSDATA expired".to_string());
    }
    if code == -412 {
        state.record_rate_limit();
        return Err(format!("Bilibili DM code -412 risk control, backoff {}s", state.backoff_seconds));
    }
    if code != 0 {
        return Err(format!("Bilibili DM API error code {code}"));
    }
    state.record_ok();
    let mut items = Vec::new();
    if let Some(list) = v.pointer("/data/session_list").and_then(|x| x.as_array()) {
        for row in list {
            let talker_id = row.get("talker_id").and_then(|x| x.as_u64()).unwrap_or(0);
            let last_msg = row
                .pointer("/last_msg/content")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let timestamp = row
                .pointer("/last_msg/timestamp")
                .and_then(|x| x.as_u64())
                .unwrap_or(0);
            if talker_id > 0 && !last_msg.trim().is_empty() {
                items.push(BilibiliDmSessionItem {
                    talker_id,
                    last_msg,
                    timestamp,
                });
            }
        }
    }
    Ok(items)
}
