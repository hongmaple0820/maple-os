use axum::extract::ws::{Message as WsMessage, WebSocket, WebSocketUpgrade};
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use futures_util::SinkExt;
use magpie_im::{
    build_onebot_private_reply, decrypt_wecom_message, extract_xml_tag, parse_dingtalk_event,
    parse_feishu_event, parse_onebot_event, parse_wecom_plaintext, verify_dingtalk_signature,
    verify_wecom_signature, FeishuInboundEvent, ImChannel, ImChannelConfig,
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::secrets::protect_im_config;
use crate::server::{now_ms, AppState};

fn persist_im_config(state: &AppState, cfg: &ImChannelConfig) {
    let protected = protect_im_config(cfg);
    if let Ok(serialized) = serde_json::to_string(&protected) {
        let _ = state.storage.save_kv_json("im_config", &serialized);
    }
}

fn im_config_public_view(cfg: &ImChannelConfig) -> Value {
    json!({
        "wecomCorpId": cfg.wecom_corp_id,
        "wecomAgentId": cfg.wecom_agent_id,
        "wecomTokenConfigured": !cfg.wecom_token.trim().is_empty(),
        "wecomEncodingAesKeyConfigured": !cfg.wecom_encoding_aes_key.trim().is_empty(),
        "wecomCorpSecretConfigured": !cfg.wecom_corp_secret.trim().is_empty(),
        "wecomApiBase": cfg.wecom_api_base,
        "onebotWsUrl": cfg.onebot_ws_url,
        "onebotTokenConfigured": !cfg.onebot_access_token.trim().is_empty(),
        "qqOfficialTokenConfigured": !cfg.qq_official_token.trim().is_empty(),
        "qqOfficialApiBase": cfg.qq_official_api_base,
        "feishuWebhookUrl": cfg.feishu_webhook_url,
        "feishuSecretConfigured": !cfg.feishu_webhook_secret.trim().is_empty(),
        "feishuVerificationTokenConfigured": !cfg.feishu_verification_token.trim().is_empty(),
        "feishuWebhookPath": "/webhook/feishu",
        "dingtalkWebhookUrl": cfg.dingtalk_webhook_url,
        "dingtalkSecretConfigured": !cfg.dingtalk_webhook_secret.trim().is_empty(),
        "dingtalkWebhookPath": "/webhook/dingtalk",
        "bilibiliRoomId": cfg.bilibili_room_id,
        "bilibiliDmEnabled": cfg.bilibili_dm_enabled,
        "wecomWebhookPath": "/webhook/wecom",
    })
}

pub async fn handle_im_status(State(state): State<AppState>) -> impl IntoResponse {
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
pub struct ImConfigUpdateBody {
    pub wecom_token: Option<String>,
    pub wecom_encoding_aes_key: Option<String>,
    pub wecom_corp_id: Option<String>,
    pub wecom_corp_secret: Option<String>,
    pub wecom_agent_id: Option<i64>,
    pub wecom_api_base: Option<String>,
    pub onebot_ws_url: Option<String>,
    pub onebot_access_token: Option<String>,
    pub qq_official_token: Option<String>,
    pub qq_official_api_base: Option<String>,
    pub feishu_webhook_url: Option<String>,
    pub feishu_webhook_secret: Option<String>,
    pub feishu_verification_token: Option<String>,
    pub dingtalk_webhook_url: Option<String>,
    pub dingtalk_webhook_secret: Option<String>,
    pub bilibili_room_id: Option<u64>,
    pub bilibili_dm_enabled: Option<bool>,
}

pub async fn handle_im_save_config(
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
    if let Some(v) = body.wecom_api_base {
        cfg.wecom_api_base = v.trim().to_string();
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
    if let Some(v) = body.qq_official_api_base {
        cfg.qq_official_api_base = v.trim().to_string();
    }
    if let Some(v) = body.feishu_webhook_url {
        cfg.feishu_webhook_url = v.trim().to_string();
    }
    if let Some(v) = body.feishu_webhook_secret.filter(|s| !s.trim().is_empty()) {
        cfg.feishu_webhook_secret = v.trim().to_string();
    }
    if let Some(v) = body
        .feishu_verification_token
        .filter(|s| !s.trim().is_empty())
    {
        cfg.feishu_verification_token = v.trim().to_string();
    }
    if let Some(v) = body.dingtalk_webhook_url {
        cfg.dingtalk_webhook_url = v.trim().to_string();
    }
    if let Some(v) = body.dingtalk_webhook_secret.filter(|s| !s.trim().is_empty()) {
        cfg.dingtalk_webhook_secret = v.trim().to_string();
    }
    if let Some(v) = body.bilibili_room_id {
        cfg.bilibili_room_id = v;
    }
    if let Some(v) = body.bilibili_dm_enabled {
        cfg.bilibili_dm_enabled = v;
    }

    persist_im_config(&state, &cfg);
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
pub struct BindCodeBody {
    #[serde(default)]
    pub channel: Option<String>,
}

pub async fn handle_im_bind_code(
    State(state): State<AppState>,
    Json(body): Json<BindCodeBody>,
) -> impl IntoResponse {
    let ch = body.channel.as_deref().and_then(ImChannel::parse_str);
    let challenge = state.im.issue_bind_code(ch);
    Json(json!({ "ok": true, "challenge": challenge }))
}

pub async fn handle_im_list_bindings(State(state): State<AppState>) -> impl IntoResponse {
    let bindings = state.storage.list_im_bindings().unwrap_or_default();
    Json(json!({ "at": now_ms(), "bindings": bindings }))
}

pub async fn handle_im_delete_binding(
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
pub struct StartOneBotBody {
    pub ws_url: Option<String>,
    pub access_token: Option<String>,
}

pub async fn handle_im_start_onebot(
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
        .or_else(|| {
            (!cfg.onebot_access_token.trim().is_empty()).then(|| cfg.onebot_access_token.clone())
        });
    cfg.onebot_ws_url = url.clone();
    if let Some(ref t) = tok {
        cfg.onebot_access_token = t.clone();
    }
    persist_im_config(&state, &cfg);
    state.im.update_config(cfg);
    state.im.start_onebot_worker(url, tok);
    Json(json!({ "ok": true, "status": state.im.status() })).into_response()
}

pub async fn handle_im_stop_onebot(State(state): State<AppState>) -> impl IntoResponse {
    state.im.stop_worker("qq-onebot");
    Json(json!({ "ok": true, "status": state.im.status() }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartBiliLiveBody {
    pub ws_url: Option<String>,
    pub room_id: Option<u64>,
}

pub async fn handle_im_start_bilibili_live(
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
    persist_im_config(&state, &cfg);
    state.im.update_config(cfg);
    state.im.start_bilibili_live_worker(ws_url, room_id);
    Json(json!({ "ok": true, "status": state.im.status() })).into_response()
}

pub async fn handle_im_stop_bilibili_live(State(state): State<AppState>) -> impl IntoResponse {
    state.im.stop_worker("bilibili-live");
    Json(json!({ "ok": true, "status": state.im.status() }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartQqOfficialBody {
    pub gateway_url: String,
    #[serde(default)]
    pub bot_token: Option<String>,
}

pub async fn handle_im_start_qq_official(
    State(state): State<AppState>,
    Json(body): Json<StartQqOfficialBody>,
) -> Response {
    let mut cfg = state.im.config();
    let gateway_url = body.gateway_url.trim().to_string();
    let bot_token = body
        .bot_token
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| cfg.qq_official_token.trim().to_string());
    if gateway_url.is_empty() || bot_token.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "gatewayUrl and botToken are required" })),
        )
            .into_response();
    }
    cfg.qq_official_token = bot_token.clone();
    persist_im_config(&state, &cfg);
    state.im.update_config(cfg);
    state.im.start_qq_official_worker(gateway_url, bot_token);
    Json(json!({ "ok": true, "status": state.im.status() })).into_response()
}

pub async fn handle_im_stop_qq_official(State(state): State<AppState>) -> impl IntoResponse {
    state.im.stop_worker("qq-official");
    Json(json!({ "ok": true, "status": state.im.status() }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WecomPushAskBody {
    pub to_user: String,
    pub ask_id: String,
}

pub async fn handle_im_wecom_push_ask(
    State(state): State<AppState>,
    Json(body): Json<WecomPushAskBody>,
) -> Response {
    let ask_opt = state
        .storage
        .get_ask(body.ask_id.trim())
        .ok()
        .flatten()
        .or_else(|| {
            state
                .mesh
                .aggregated_remote_asks()
                .into_iter()
                .find(|a| a.ask_id == body.ask_id.trim())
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
    match state.im.push_ask_to_wecom(body.to_user.trim(), &ask).await {
        Ok(resp) => Json(json!({ "ok": true, "response": resp })).into_response(),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
pub struct WecomVerifyQuery {
    pub msg_signature: String,
    pub timestamp: String,
    pub nonce: String,
    pub echostr: String,
}

pub async fn handle_wecom_verify(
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
pub struct WecomPostQuery {
    pub msg_signature: String,
    pub timestamp: String,
    pub nonce: String,
}

async fn process_wecom_family_inbound(
    state: AppState,
    q: WecomPostQuery,
    body: String,
    channel: ImChannel,
) -> Response {
    let cfg = state.im.config();
    if cfg.wecom_token.trim().is_empty() || cfg.wecom_encoding_aes_key.trim().is_empty() {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "ok": false, "error": "WeCom/WeChat KF channel not configured" })),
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
    let im_hub = state.im.clone();
    let from_u = ev.from_user.clone();
    let is_grp = ev.is_group;
    let cmd_owned = cmd_text.clone();
    let reply = tokio::task::spawn_blocking(move || {
        im_hub.process_inbound(channel, &from_u, &from_u, is_grp, &cmd_owned)
    })
    .await
    .ok()
    .flatten();
    let mut pushed = false;
    if let Some(ref reply_text) = reply {
        if !cfg.wecom_corp_id.trim().is_empty() && !cfg.wecom_corp_secret.trim().is_empty() {
            pushed = state
                .im
                .push_text_to_wecom(&ev.from_user, reply_text)
                .await
                .is_ok();
        }
    }
    Json(json!({
        "ok": true,
        "fromUser": ev.from_user,
        "reply": reply,
        "pushed": pushed,
    }))
    .into_response()
}

pub async fn handle_wecom_inbound(
    State(state): State<AppState>,
    Query(q): Query<WecomPostQuery>,
    body: String,
) -> Response {
    process_wecom_family_inbound(state, q, body, ImChannel::Wecom).await
}

pub async fn handle_wechat_kf_inbound(
    State(state): State<AppState>,
    Query(q): Query<WecomPostQuery>,
    body: String,
) -> Response {
    process_wecom_family_inbound(state, q, body, ImChannel::WechatKf).await
}

#[derive(Deserialize)]
pub struct OneBotReverseQuery {
    #[serde(default)]
    pub access_token: Option<String>,
}

pub async fn handle_im_onebot_reverse_ws(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<OneBotReverseQuery>,
    ws: WebSocketUpgrade,
) -> Response {
    let expected = state.im.config().onebot_access_token.trim().to_string();
    if expected.is_empty() {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({
                "ok": false,
                "code": "ONEBOT_TOKEN_REQUIRED",
                "error": "Configure a non-empty onebotAccessToken before enabling /api/im/onebot/ws"
            })),
        )
            .into_response();
    }
    let bearer_match = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .is_some_and(|t| t.trim() == expected);
    let query_match = q.access_token.as_deref().is_some_and(|t| t.trim() == expected);
    if !bearer_match && !query_match {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "ok": false, "code": "ONEBOT_UNAUTHORIZED" })),
        )
            .into_response();
    }
    ws.on_upgrade(move |socket| serve_onebot_reverse_ws(socket, state))
}

async fn serve_onebot_reverse_ws(socket: WebSocket, state: AppState) {
    let (out_tx, mut out_rx) = tokio::sync::mpsc::unbounded_channel::<(String, String)>();
    state.im.register_external_outbound("qq-onebot", out_tx);
    state.im.set_channel_connected("qq-onebot", true);
    let (mut sink, mut stream) = futures_util::StreamExt::split(socket);
    loop {
        tokio::select! {
            out = out_rx.recv() => {
                let Some((uid, txt)) = out else { break };
                let payload = build_onebot_private_reply(&uid, &txt).to_string();
                if sink.send(WsMessage::Text(payload.into())).await.is_err() {
                    break;
                }
            }
            inbound = futures_util::StreamExt::next(&mut stream) => {
                let Some(Ok(frame)) = inbound else { break };
                match frame {
                    WsMessage::Text(txt) => {
                        if let Some(ev) = parse_onebot_event(&txt) {
                            let im_hub = state.im.clone();
                            let uid = ev.user_id.clone();
                            let dname = ev.display_name.clone();
                            let is_grp = ev.is_group;
                            let text_owned = ev.text.clone();
                            let reply = tokio::task::spawn_blocking(move || {
                                im_hub.process_inbound(
                                    ImChannel::QqOnebot,
                                    &uid,
                                    &dname,
                                    is_grp,
                                    &text_owned,
                                )
                            })
                            .await
                            .ok()
                            .flatten();
                            if let Some(reply) = reply {
                                let out = build_onebot_private_reply(&ev.user_id, &reply).to_string();
                                if sink.send(WsMessage::Text(out.into())).await.is_err() {
                                    break;
                                }
                            }
                        }
                    }
                    WsMessage::Close(_) => break,
                    _ => {}
                }
            }
        }
    }
    state.im.unregister_external_outbound("qq-onebot");
    state.im.set_channel_connected("qq-onebot", false);
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImPushTextBody {
    pub channel: String,
    pub to_user: String,
    pub text: String,
}

pub async fn handle_im_push_text(
    State(state): State<AppState>,
    Json(body): Json<ImPushTextBody>,
) -> Response {
    let channel = body.channel.trim().to_ascii_lowercase();
    let to_user = body.to_user.trim();
    let text = body.text.trim();
    let webhook_channel = matches!(channel.as_str(), "feishu" | "lark" | "dingtalk" | "dingding");
    if (!webhook_channel && to_user.is_empty()) || text.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "toUser and text are required" })),
        )
            .into_response();
    }
    match channel.as_str() {
        "wecom" | "wechat-kf" => match state.im.push_text_to_wecom(to_user, text).await {
            Ok(resp) => Json(json!({ "ok": true, "channel": channel, "response": resp })).into_response(),
            Err(err) => (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": err })),
            )
                .into_response(),
        },
        "qq-onebot" => {
            if state.im.send_onebot_outbound(to_user, text) {
                Json(json!({ "ok": true, "channel": channel, "queued": true })).into_response()
            } else {
                (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "ok": false, "error": "qq-onebot worker is not connected" })),
                )
                    .into_response()
            }
        }
        "qq-official" => {
            if state.im.send_qq_official_outbound(to_user, text) {
                Json(json!({ "ok": true, "channel": channel, "queued": true })).into_response()
            } else {
                match state.im.push_text_to_qq_official(to_user, text, None).await {
                    Ok(resp) => Json(json!({ "ok": true, "channel": channel, "response": resp }))
                        .into_response(),
                    Err(err) => (
                        StatusCode::BAD_REQUEST,
                        Json(json!({ "ok": false, "error": err })),
                    )
                        .into_response(),
                }
            }
        }
        "feishu" | "lark" => match state.im.push_text_to_feishu(text).await {
            Ok(resp) => Json(json!({ "ok": true, "channel": "feishu", "response": resp })).into_response(),
            Err(err) => (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": err })),
            )
                .into_response(),
        },
        "dingtalk" | "dingding" => match state.im.push_text_to_dingtalk(text).await {
            Ok(resp) => Json(json!({ "ok": true, "channel": "dingtalk", "response": resp })).into_response(),
            Err(err) => (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": err })),
            )
                .into_response(),
        },
        other => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": format!("unsupported channel `{other}`") })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImPushAskBody {
    pub channel: String,
    pub to_user: String,
    pub ask_id: String,
}

pub async fn handle_im_push_ask(
    State(state): State<AppState>,
    Json(body): Json<ImPushAskBody>,
) -> Response {
    let ask_opt = state
        .storage
        .get_ask(body.ask_id.trim())
        .ok()
        .flatten()
        .or_else(|| {
            state
                .mesh
                .aggregated_remote_asks()
                .into_iter()
                .find(|a| a.ask_id == body.ask_id.trim())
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
    let ch = body.channel.trim().to_ascii_lowercase();
    let to_user = body.to_user.trim();
    if ch == "wecom" || ch == "wechat-kf" {
        return match state.im.push_ask_to_wecom(to_user, &ask).await {
            Ok(resp) => Json(json!({ "ok": true, "channel": ch, "response": resp })).into_response(),
            Err(err) => (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": err })),
            )
                .into_response(),
        };
    }

    let summary_msg = if ask.risk_level.is_high_risk() {
        format!(
            "[Magpie Deck 高危审批拦截 rk>=2] #{} [{}]\n{}\n请在 PC/移动端确认；IM 仅允许拒绝: `#{ft} deny`",
            ask.fence_token,
            ask.tool_name,
            ask.summary,
            ft = ask.fence_token
        )
    } else {
        format!(
            "[Magpie Deck 待批审批] #{} [{}]\n{}\n回复 `#{ft} allow` 放行，或 `#{ft} deny` 拒绝",
            ask.fence_token,
            ask.tool_name,
            ask.summary,
            ft = ask.fence_token
        )
    };
    match ch.as_str() {
        "qq-onebot" => {
            if state.im.send_onebot_outbound(to_user, &summary_msg) {
                Json(json!({ "ok": true, "channel": ch, "queued": true })).into_response()
            } else {
                (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "ok": false, "error": "qq-onebot worker is not connected" })),
                )
                    .into_response()
            }
        }
        "qq-official" => match state.im.push_text_to_qq_official(to_user, &summary_msg, None).await {
            Ok(resp) => Json(json!({ "ok": true, "channel": ch, "response": resp })).into_response(),
            Err(err) => (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": err })),
            )
                .into_response(),
        },
        "feishu" | "lark" => match state.im.push_ask_to_feishu(&ask).await {
            Ok(resp) => Json(json!({ "ok": true, "channel": "feishu", "response": resp })).into_response(),
            Err(err) => (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": err })),
            )
                .into_response(),
        },
        "dingtalk" | "dingding" => match state.im.push_ask_to_dingtalk(&ask).await {
            Ok(resp) => Json(json!({ "ok": true, "channel": "dingtalk", "response": resp })).into_response(),
            Err(err) => (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": err })),
            )
                .into_response(),
        },
        other => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": format!("unsupported channel `{other}`") })),
        )
            .into_response(),
    }
}

/// Official Feishu Event Subscription v2 webhook (`POST /webhook/feishu`).
pub async fn handle_feishu_inbound(
    State(state): State<AppState>,
    Json(payload): Json<Value>,
) -> Response {
    let cfg = state.im.config();
    let expected_token = (!cfg.feishu_verification_token.trim().is_empty())
        .then_some(cfg.feishu_verification_token.as_str());

    match parse_feishu_event(&payload, expected_token) {
        Ok(FeishuInboundEvent::Challenge(challenge)) => {
            Json(json!({ "challenge": challenge })).into_response()
        }
        Ok(FeishuInboundEvent::Message {
            sender_open_id,
            display_name,
            is_group,
            text,
            ..
        }) => {
            let reply = state.im.process_inbound(
                ImChannel::Feishu,
                &sender_open_id,
                &display_name,
                is_group,
                &text,
            );
            Json(json!({
                "ok": true,
                "channel": "feishu",
                "reply": reply,
            }))
            .into_response()
        }
        Ok(FeishuInboundEvent::Ignored) => Json(json!({ "ok": true, "ignored": true })).into_response(),
        Err(code) => (
            StatusCode::FORBIDDEN,
            Json(json!({ "ok": false, "code": code })),
        )
            .into_response(),
    }
}

/// Official DingTalk Outgoing Bot webhook (`POST /webhook/dingtalk`) with HMAC-SHA256 verification.
pub async fn handle_dingtalk_inbound(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> Response {
    let cfg = state.im.config();
    if !cfg.dingtalk_webhook_secret.trim().is_empty() {
        let ts_ms = headers
            .get("timestamp")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.trim().parse::<i64>().ok())
            .unwrap_or(0);
        let sign = headers
            .get("sign")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if ts_ms == 0 || !verify_dingtalk_signature(ts_ms, &cfg.dingtalk_webhook_secret, sign) {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({
                    "ok": false,
                    "code": "INVALID_DINGTALK_SIGNATURE",
                    "error": "Missing or invalid DingTalk HMAC-SHA256 signature"
                })),
            )
                .into_response();
        }
    }

    let Some(msg) = parse_dingtalk_event(&payload) else {
        return Json(json!({ "ok": true, "ignored": true })).into_response();
    };
    let reply = state.im.process_inbound(
        ImChannel::Dingtalk,
        &msg.sender_id,
        &msg.display_name,
        msg.is_group,
        &msg.text,
    );
    if let Some(ref reply_text) = reply {
        return Json(json!({
            "ok": true,
            "channel": "dingtalk",
            "reply": reply_text,
            "msgtype": "text",
            "text": { "content": reply_text }
        }))
        .into_response();
    }
    Json(json!({ "ok": true, "channel": "dingtalk", "reply": Value::Null })).into_response()
}
