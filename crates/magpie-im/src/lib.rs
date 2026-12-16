pub mod bilibili;
pub mod bot_center;
pub mod dingtalk;
pub mod feishu;
pub mod qq;
pub mod security;
pub mod wecom;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use magpie_contracts::approvals::{ApprovalAsk, DecisionAction, DecisionChannel, DecisionError};
use magpie_contracts::plugin::PluginPermission;
use magpie_plugin_host::{builtin_manifest, BuiltinModulePlugin};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::{mpsc, watch};

pub use bilibili::{
    decode_bilibili_packets, encode_bilibili_packet, parse_danmaku_pet_event,
    poll_bilibili_dm_sessions, run_bilibili_live_ws, BilibiliDmPollerState, BilibiliDmSessionItem,
    DanmakuPetEvent, BILIBILI_EXPERIMENTAL_NOTICE,
};
pub use bot_center::{
    matches_cron, AutomationRule, AutomationRunLog, BotCenter, BotProfile, MemoryRevision,
};
pub use dingtalk::{
    build_dingtalk_ask_markdown, build_dingtalk_text_payload, parse_dingtalk_event,
    push_dingtalk_webhook, sign_dingtalk, verify_dingtalk_signature, DingTalkInboundMessage,
};
pub use feishu::{
    build_feishu_ask_card, build_feishu_text_payload, hmac_sha256, parse_feishu_event,
    push_feishu_webhook, sign_feishu_webhook, FeishuInboundEvent,
};
pub use qq::{
    build_onebot_private_reply, parse_onebot_event, parse_qq_official_dispatch,
    parse_qq_official_event, run_onebot_forward_ws, run_qq_official_ws,
    send_qq_official_c2c_reply, QqOfficialEvent,
};
pub use security::{
    parse_im_command, BindCodeChallenge, BindCodeManager, ImChannel, ImCommand, ImGateError,
    ImSecurityGate,
};
pub use wecom::{
    build_wecom_template_card, build_wecom_text_message, compute_wecom_signature,
    decrypt_wecom_message, encrypt_wecom_message, extract_xml_tag, parse_wecom_plaintext,
    push_wecom_message, push_wecom_message_with_base, verify_wecom_signature, WecomIncomingEvent,
};

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ImBindingEntry {
    pub binding_id: String,
    pub channel: ImChannel,
    pub external_uid: String,
    pub display_name: String,
    pub can_decide: bool,
    pub bound_at: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImChannelConfig {
    #[serde(default)]
    pub wecom_token: String,
    #[serde(default)]
    pub wecom_encoding_aes_key: String,
    #[serde(default)]
    pub wecom_corp_id: String,
    #[serde(default)]
    pub wecom_corp_secret: String,
    #[serde(default)]
    pub wecom_agent_id: i64,
    #[serde(default)]
    pub wecom_api_base: String,
    #[serde(default)]
    pub onebot_ws_url: String,
    #[serde(default)]
    pub onebot_access_token: String,
    #[serde(default)]
    pub qq_official_token: String,
    #[serde(default)]
    pub qq_official_api_base: String,
    #[serde(default)]
    pub feishu_webhook_url: String,
    #[serde(default)]
    pub feishu_webhook_secret: String,
    #[serde(default)]
    pub feishu_verification_token: String,
    #[serde(default)]
    pub dingtalk_webhook_url: String,
    #[serde(default)]
    pub dingtalk_webhook_secret: String,
    #[serde(default)]
    pub bilibili_room_id: u64,
    #[serde(default)]
    pub bilibili_dm_enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImStatusSnapshot {
    pub wecom_configured: bool,
    pub wecom_agent_id: i64,
    pub onebot_ws_url: String,
    pub onebot_token_configured: bool,
    pub onebot_connected: bool,
    pub qq_official_connected: bool,
    pub feishu_configured: bool,
    pub dingtalk_configured: bool,
    pub bilibili_room_id: u64,
    pub bilibili_live_connected: bool,
    pub bilibili_dm_experimental_notice: String,
    pub blocked_group_commands: u64,
    pub blocked_high_risk_approvals: u64,
    pub danmaku_pet_events: u64,
    pub bindings_count: usize,
}

pub trait ImDelegate: Send + Sync {
    fn list_bindings(&self) -> Vec<ImBindingEntry>;
    fn save_binding(&self, entry: ImBindingEntry) -> Result<(), String>;
    fn pending_asks(&self) -> Vec<ApprovalAsk>;
    fn decide_ask_from_im(
        &self,
        ask_id: String,
        fence_token: u64,
        action: DecisionAction,
        answer_text: Option<String>,
    ) -> Result<ApprovalAsk, DecisionError>;
    fn prompt_latest_session(&self, text: String) -> Result<String, String>;
    fn chat_with_bot_from_im(
        &self,
        _channel: ImChannel,
        _bot_hint: Option<String>,
        _text: String,
    ) -> Result<String, String> {
        Err("bot chat delegate not configured".to_string())
    }
    fn emit_danmaku_to_pet_stage(&self, event: DanmakuPetEvent);
    fn on_im_event(&self, kind: &str, detail: serde_json::Value);
}

struct ActiveWorker {
    shutdown_tx: watch::Sender<bool>,
    outbound_tx: Option<mpsc::UnboundedSender<(String, String)>>,
}

pub struct ImHub {
    delegate: Arc<dyn ImDelegate>,
    bind_codes: BindCodeManager,
    config: RwLock<ImChannelConfig>,
    connected_channels: Mutex<HashMap<String, bool>>,
    workers: Mutex<HashMap<String, ActiveWorker>>,
    http: reqwest::Client,
    bilibili_dm_state: Mutex<BilibiliDmPollerState>,
    blocked_group_commands: Mutex<u64>,
    blocked_high_risk_approvals: Mutex<u64>,
    danmaku_pet_events: Mutex<u64>,
}

impl ImHub {
    pub fn new(delegate: Arc<dyn ImDelegate>) -> Arc<Self> {
        let now = now_ms();
        Arc::new(Self {
            delegate,
            bind_codes: BindCodeManager::new(),
            config: RwLock::new(ImChannelConfig::default()),
            connected_channels: Mutex::new(HashMap::new()),
            workers: Mutex::new(HashMap::new()),
            http: reqwest::Client::new(),
            bilibili_dm_state: Mutex::new(BilibiliDmPollerState::new(None, now)),
            blocked_group_commands: Mutex::new(0),
            blocked_high_risk_approvals: Mutex::new(0),
            danmaku_pet_events: Mutex::new(0),
        })
    }

    pub fn update_config(&self, next: ImChannelConfig) {
        if let Ok(mut g) = self.config.write() {
            *g = next;
        }
    }

    pub fn config(&self) -> ImChannelConfig {
        self.config.read().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn issue_bind_code(&self, channel: Option<ImChannel>) -> BindCodeChallenge {
        self.bind_codes.issue(channel, now_ms())
    }

    pub fn set_channel_connected(&self, channel: &str, connected: bool) {
        if let Ok(mut g) = self.connected_channels.lock() {
            g.insert(channel.to_string(), connected);
        }
        self.delegate.on_im_event(
            "connection",
            serde_json::json!({ "channel": channel, "connected": connected }),
        );
    }

    pub fn status(&self) -> ImStatusSnapshot {
        let cfg = self.config();
        let conn = self.connected_channels.lock().ok();
        let is_conn = |k: &str| conn.as_ref().and_then(|m| m.get(k).copied()).unwrap_or(false);
        ImStatusSnapshot {
            wecom_configured: !cfg.wecom_token.trim().is_empty()
                && !cfg.wecom_encoding_aes_key.trim().is_empty(),
            wecom_agent_id: cfg.wecom_agent_id,
            onebot_ws_url: cfg.onebot_ws_url,
            onebot_token_configured: !cfg.onebot_access_token.trim().is_empty(),
            onebot_connected: is_conn("qq-onebot"),
            qq_official_connected: is_conn("qq-official"),
            feishu_configured: !cfg.feishu_webhook_url.trim().is_empty(),
            dingtalk_configured: !cfg.dingtalk_webhook_url.trim().is_empty(),
            bilibili_room_id: cfg.bilibili_room_id,
            bilibili_live_connected: is_conn("bilibili-live"),
            bilibili_dm_experimental_notice: BILIBILI_EXPERIMENTAL_NOTICE.to_string(),
            blocked_group_commands: self.blocked_group_commands.lock().map(|v| *v).unwrap_or(0),
            blocked_high_risk_approvals: self
                .blocked_high_risk_approvals
                .lock()
                .map(|v| *v)
                .unwrap_or(0),
            danmaku_pet_events: self.danmaku_pet_events.lock().map(|v| *v).unwrap_or(0),
            bindings_count: self.delegate.list_bindings().len(),
        }
    }

    /// Processes an inbound text command across any IM DM/group, enforcing bind, group block,
    /// `rk >= 2` circuit breaker, and monotonic `fenceToken`.
    pub fn process_inbound(
        &self,
        channel: ImChannel,
        external_uid: &str,
        display_name: &str,
        is_group: bool,
        text: &str,
    ) -> Option<String> {
        let cmd = parse_im_command(text)?;
        let bound = self
            .delegate
            .list_bindings()
            .into_iter()
            .any(|b| b.channel == channel && b.external_uid == external_uid && b.can_decide);

        if let Err(err) = ImSecurityGate::check_inbound_command(is_group, bound, &cmd) {
            if matches!(err, ImGateError::GroupDecisionForbidden) {
                if let Ok(mut c) = self.blocked_group_commands.lock() {
                    *c += 1;
                }
                self.delegate.on_im_event(
                    "group-blocked",
                    serde_json::json!({ "channel": channel.as_str(), "uid": external_uid }),
                );
                return None;
            }
            return Some(format!("[Magpie Deck] {}", err.message()));
        }

        match cmd {
            ImCommand::Bind { code } => match self.bind_codes.verify_and_consume(&code, channel, now_ms()) {
                Ok(_) => {
                    let entry = ImBindingEntry {
                        binding_id: format!("im_{}_{}", channel.as_str(), external_uid),
                        channel,
                        external_uid: external_uid.to_string(),
                        display_name: display_name.to_string(),
                        can_decide: true,
                        bound_at: now_ms(),
                    };
                    match self.delegate.save_binding(entry) {
                        Ok(()) => {
                            self.delegate.on_im_event(
                                "bound",
                                serde_json::json!({ "channel": channel.as_str(), "uid": external_uid }),
                            );
                            Some(format!(
                                "[Magpie Deck] 绑定成功：{}/{}。高危指令(rk>=2)仅可拒绝。",
                                channel.as_str(),
                                external_uid
                            ))
                        }
                        Err(e) => Some(format!("[Magpie Deck] 绑定保存失败: {e}")),
                    }
                }
                Err(e) => Some(format!("[Magpie Deck] {}", e.message())),
            },
            ImCommand::Status => {
                let asks = self.delegate.pending_asks();
                if asks.is_empty() {
                    Some("[Magpie Deck] 当前无待批审批。".to_string())
                } else {
                    let lines: Vec<String> = asks
                        .iter()
                        .take(5)
                        .map(|a| {
                            format!(
                                "#{} [{} rk={}] {}",
                                a.fence_token, a.tool_name, a.risk_level.rank(), a.summary
                            )
                        })
                        .collect();
                    Some(format!("[Magpie Deck] 待批列表:\n{}", lines.join("\n")))
                }
            }
            ImCommand::Decide {
                fence_token,
                action,
                answer_text,
            } => {
                let asks = self.delegate.pending_asks();
                let target = match fence_token {
                    Some(ft) => asks.into_iter().find(|a| a.fence_token == ft),
                    None => asks.into_iter().next(),
                };
                let Some(ask) = target else {
                    return Some("[Magpie Deck] 未找到对应的待批审批卡片。".to_string());
                };
                if let Err(err) = ImSecurityGate::check_ask_risk(ask.risk_level, action) {
                    if let Ok(mut c) = self.blocked_high_risk_approvals.lock() {
                        *c += 1;
                    }
                    self.delegate.on_im_event(
                        "high-risk-blocked",
                        serde_json::json!({
                            "channel": channel.as_str(),
                            "askId": ask.ask_id,
                            "fenceToken": ask.fence_token
                        }),
                    );
                    return Some(format!("[Magpie Deck] {}", err.message()));
                }
                match self.delegate.decide_ask_from_im(
                    ask.ask_id.clone(),
                    ask.fence_token,
                    action,
                    answer_text,
                ) {
                    Ok(resolved) => Some(format!(
                        "[Magpie Deck] 已处置 #{} -> {:?}",
                        resolved.fence_token, resolved.status
                    )),
                    Err(e) => Some(format!(
                        "[Magpie Deck] {} ({})",
                        e.error_code(),
                        e
                    )),
                }
            }
            ImCommand::Prompt { text } => match self.delegate.prompt_latest_session(text.clone()) {
                Ok(msg_id) => Some(format!("[Magpie Deck] 已投递指令 -> {msg_id}")),
                Err(session_err) => {
                    match self.delegate.chat_with_bot_from_im(channel, None, text) {
                        Ok(reply) => Some(reply),
                        Err(_) => Some(format!("[Magpie Deck] 投递失败: {session_err}")),
                    }
                }
            },
            ImCommand::BotChat { bot_hint, text } => {
                match self.delegate.chat_with_bot_from_im(channel, bot_hint, text) {
                    Ok(reply) => Some(reply),
                    Err(e) => Some(format!("[Magpie Deck] Bot 回复失败: {e}")),
                }
            }
        }
    }

    pub fn record_danmaku_pet_event(&self, ev: DanmakuPetEvent) {
        if let Ok(mut c) = self.danmaku_pet_events.lock() {
            *c += 1;
        }
        self.delegate.emit_danmaku_to_pet_stage(ev);
    }

    pub fn start_onebot_worker(self: &Arc<Self>, ws_url: String, access_token: Option<String>) {
        self.stop_worker("qq-onebot");
        let (tx, rx) = watch::channel(false);
        let (out_tx, out_rx) = mpsc::unbounded_channel();
        if let Ok(mut g) = self.workers.lock() {
            g.insert(
                "qq-onebot".to_string(),
                ActiveWorker {
                    shutdown_tx: tx,
                    outbound_tx: Some(out_tx),
                },
            );
        }
        let hub = Arc::clone(self);
        tokio::spawn(async move {
            let _ = run_onebot_forward_ws(hub, ws_url, access_token, out_rx, rx).await;
        });
    }

    pub fn start_qq_official_worker(self: &Arc<Self>, gateway_url: String, bot_token: String) {
        self.stop_worker("qq-official");
        let api_base = self.config().qq_official_api_base;
        let (tx, rx) = watch::channel(false);
        let (out_tx, out_rx) = mpsc::unbounded_channel();
        if let Ok(mut g) = self.workers.lock() {
            g.insert(
                "qq-official".to_string(),
                ActiveWorker {
                    shutdown_tx: tx,
                    outbound_tx: Some(out_tx),
                },
            );
        }
        let hub = Arc::clone(self);
        tokio::spawn(async move {
            let _ = run_qq_official_ws(hub, gateway_url, bot_token, api_base, out_rx, rx).await;
        });
    }

    pub async fn push_ask_to_wecom(&self, to_user: &str, ask: &ApprovalAsk) -> Result<Value, String> {
        let cfg = self.config();
        if cfg.wecom_corp_id.trim().is_empty() || cfg.wecom_corp_secret.trim().is_empty() {
            return Err("WeCom corpId or corpSecret is not configured".to_string());
        }
        let card = build_wecom_template_card(to_user, cfg.wecom_agent_id, ask);
        push_wecom_message_with_base(
            &self.http,
            &cfg.wecom_api_base,
            &cfg.wecom_corp_id,
            &cfg.wecom_corp_secret,
            &card,
        )
        .await
    }

    pub async fn push_text_to_wecom(&self, to_user: &str, text: &str) -> Result<Value, String> {
        let cfg = self.config();
        if cfg.wecom_corp_id.trim().is_empty() || cfg.wecom_corp_secret.trim().is_empty() {
            return Err("WeCom corpId or corpSecret is not configured".to_string());
        }
        let msg = build_wecom_text_message(to_user, cfg.wecom_agent_id, text);
        push_wecom_message_with_base(
            &self.http,
            &cfg.wecom_api_base,
            &cfg.wecom_corp_id,
            &cfg.wecom_corp_secret,
            &msg,
        )
        .await
    }

    pub async fn push_text_to_qq_official(
        &self,
        openid: &str,
        text: &str,
        msg_id: Option<&str>,
    ) -> Result<Value, String> {
        let cfg = self.config();
        if cfg.qq_official_token.trim().is_empty() {
            return Err("QQ Official botToken is not configured".to_string());
        }
        send_qq_official_c2c_reply(
            &self.http,
            &cfg.qq_official_api_base,
            &cfg.qq_official_token,
            openid,
            text,
            msg_id,
        )
        .await
    }

    pub fn register_external_outbound(
        &self,
        channel: &str,
        outbound_tx: mpsc::UnboundedSender<(String, String)>,
    ) {
        let (tx, _rx) = watch::channel(false);
        if let Ok(mut g) = self.workers.lock() {
            g.insert(
                channel.to_string(),
                ActiveWorker {
                    shutdown_tx: tx,
                    outbound_tx: Some(outbound_tx),
                },
            );
        }
    }

    pub fn unregister_external_outbound(&self, channel: &str) {
        if let Ok(mut g) = self.workers.lock() {
            g.remove(channel);
        }
    }

    pub fn send_qq_official_outbound(&self, openid: &str, text: &str) -> bool {
        self.workers
            .lock()
            .ok()
            .and_then(|g| g.get("qq-official").and_then(|w| w.outbound_tx.clone()))
            .is_some_and(|tx| tx.send((openid.to_string(), text.to_string())).is_ok())
    }

    pub async fn poll_bilibili_dm_once(
        &self,
        api_url: &str,
        sessdata: &str,
    ) -> Result<Vec<BilibiliDmSessionItem>, String> {
        let mut poller_state = self
            .bilibili_dm_state
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|_| BilibiliDmPollerState::new(None, now_ms()));
        let result = poll_bilibili_dm_sessions(&self.http, api_url, sessdata, &mut poller_state).await;
        if let Ok(mut g) = self.bilibili_dm_state.lock() {
            *g = poller_state;
        }
        result
    }

    pub fn bilibili_dm_state(&self) -> BilibiliDmPollerState {
        self.bilibili_dm_state
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|_| BilibiliDmPollerState::new(None, now_ms()))
    }

    pub fn start_bilibili_live_worker(self: &Arc<Self>, ws_url: String, room_id: u64) {
        self.stop_worker("bilibili-live");
        let (tx, rx) = watch::channel(false);
        if let Ok(mut g) = self.workers.lock() {
            g.insert(
                "bilibili-live".to_string(),
                ActiveWorker {
                    shutdown_tx: tx,
                    outbound_tx: None,
                },
            );
        }
        let hub = Arc::clone(self);
        tokio::spawn(async move {
            hub.set_channel_connected("bilibili-live", true);
            let _ = run_bilibili_live_ws(
                ws_url,
                room_id,
                |ev| hub.record_danmaku_pet_event(ev),
                rx,
            )
            .await;
            hub.set_channel_connected("bilibili-live", false);
        });
    }

    pub fn stop_worker(&self, name: &str) {
        if let Ok(mut g) = self.workers.lock() {
            if let Some(w) = g.remove(name) {
                let _ = w.shutdown_tx.send(true);
            }
        }
    }

    pub fn send_onebot_outbound(&self, uid: &str, text: &str) -> bool {
        self.workers
            .lock()
            .ok()
            .and_then(|g| g.get("qq-onebot").and_then(|w| w.outbound_tx.clone()))
            .is_some_and(|tx| tx.send((uid.to_string(), text.to_string())).is_ok())
    }

    pub fn shutdown(&self) {
        if let Ok(mut g) = self.workers.lock() {
            for (_, w) in g.drain() {
                let _ = w.shutdown_tx.send(true);
            }
        }
    }

    pub fn channel_for_decision() -> DecisionChannel {
        DecisionChannel::Im
    }

    pub async fn push_text_to_feishu(&self, text: &str) -> Result<Value, String> {
        let cfg = self.config();
        let secret = (!cfg.feishu_webhook_secret.trim().is_empty())
            .then_some(cfg.feishu_webhook_secret.as_str());
        let payload = build_feishu_text_payload(text);
        push_feishu_webhook(&self.http, &cfg.feishu_webhook_url, secret, payload).await
    }

    pub async fn push_ask_to_feishu(&self, ask: &ApprovalAsk) -> Result<Value, String> {
        let cfg = self.config();
        let secret = (!cfg.feishu_webhook_secret.trim().is_empty())
            .then_some(cfg.feishu_webhook_secret.as_str());
        let payload = build_feishu_ask_card(ask);
        push_feishu_webhook(&self.http, &cfg.feishu_webhook_url, secret, payload).await
    }

    pub async fn push_text_to_dingtalk(&self, text: &str) -> Result<Value, String> {
        let cfg = self.config();
        let secret = (!cfg.dingtalk_webhook_secret.trim().is_empty())
            .then_some(cfg.dingtalk_webhook_secret.as_str());
        let payload = build_dingtalk_text_payload(text);
        push_dingtalk_webhook(&self.http, &cfg.dingtalk_webhook_url, secret, payload).await
    }

    pub async fn push_ask_to_dingtalk(&self, ask: &ApprovalAsk) -> Result<Value, String> {
        let cfg = self.config();
        let secret = (!cfg.dingtalk_webhook_secret.trim().is_empty())
            .then_some(cfg.dingtalk_webhook_secret.as_str());
        let payload = build_dingtalk_ask_markdown(ask);
        push_dingtalk_webhook(&self.http, &cfg.dingtalk_webhook_url, secret, payload).await
    }
}

pub fn im_plugin() -> BuiltinModulePlugin {
    BuiltinModulePlugin::new(
        builtin_manifest(
            "builtin.im",
            "IM Bot Bus (WeCom / Feishu / DingTalk / QQ / Bilibili)",
            "IM 机器人总线 (企微 / 飞书 / 钉钉 / QQ / B站)",
            vec![
                PluginPermission::ApprovalsRead,
                PluginPermission::PetStageControl,
                PluginPermission::NetworkOutbound,
            ],
            false,
        ),
        || Ok(()),
        || Ok(()),
        || 1_800 * 1024,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::{SinkExt, StreamExt};
    use magpie_contracts::approvals::{AskKind, AskStatus, RiskLevel};
    use serde_json::json;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio_tungstenite::tungstenite::Message as WsMessage;

    struct DummyDelegate;

    impl ImDelegate for DummyDelegate {
        fn list_bindings(&self) -> Vec<ImBindingEntry> {
            Vec::new()
        }
        fn save_binding(&self, _entry: ImBindingEntry) -> Result<(), String> {
            Ok(())
        }
        fn pending_asks(&self) -> Vec<ApprovalAsk> {
            Vec::new()
        }
        fn decide_ask_from_im(
            &self,
            ask_id: String,
            _fence_token: u64,
            _action: DecisionAction,
            _answer_text: Option<String>,
        ) -> Result<ApprovalAsk, DecisionError> {
            Err(DecisionError::AskNotFound { ask_id })
        }
        fn prompt_latest_session(&self, _text: String) -> Result<String, String> {
            Ok("msg_1".to_string())
        }
        fn emit_danmaku_to_pet_stage(&self, _event: DanmakuPetEvent) {}
        fn on_im_event(&self, _kind: &str, _detail: Value) {}
    }

    fn make_ask(risk_level: RiskLevel, fence_token: u64) -> ApprovalAsk {
        ApprovalAsk {
            ask_id: format!("ask_{fence_token}"),
            session_id: "sess_1".to_string(),
            environment_id: "env_local".to_string(),
            kind: AskKind::Approval,
            fence_token,
            tool_name: "Bash".to_string(),
            summary: "deploy check".to_string(),
            raw_args: "deploy check".to_string(),
            risk_level,
            status: AskStatus::Pending,
            created_at: 1000,
            expires_at: 9_999_999_999_999,
            resolved_at: None,
        }
    }

    #[tokio::test]
    async fn wecom_high_risk_template_card_and_push_requires_credentials() {
        let low_ask = make_ask(RiskLevel::Low, 7);
        let low_card = build_wecom_template_card("hongmaple", 1001, &low_ask);
        let low_buttons = low_card["template_card"]["button_list"].as_array().unwrap();
        assert_eq!(low_buttons.len(), 2);

        let high_ask = make_ask(RiskLevel::High, 8);
        let high_card = build_wecom_template_card("hongmaple", 1001, &high_ask);
        let high_buttons = high_card["template_card"]["button_list"].as_array().unwrap();
        assert_eq!(high_buttons.len(), 1);
        assert_eq!(high_buttons[0]["text"], "拒绝");

        let hub = ImHub::new(Arc::new(DummyDelegate));
        let err = hub
            .push_ask_to_wecom("hongmaple", &high_ask)
            .await
            .unwrap_err();
        assert!(err.contains("corpId"));
    }

    #[tokio::test]
    async fn qq_official_worker_tracks_connection_and_isolates_groups() {
        let hub = ImHub::new(Arc::new(DummyDelegate));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();

        let srv = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let ws = tokio_tungstenite::accept_async(stream).await.unwrap();
            let (mut sink, mut rx) = ws.split();

            // Send op=10 Hello
            let hello = json!({ "op": 10, "d": { "heartbeat_interval": 30000 } });
            sink.send(WsMessage::Text(hello.to_string().into())).await.unwrap();

            // Expect op=2 Identify with QQBot token
            let identify = rx.next().await.unwrap().unwrap().into_text().unwrap();
            let v: Value = serde_json::from_str(&identify).unwrap();
            assert_eq!(v["op"], 2);
            assert_eq!(v["d"]["token"], "QQBot my_official_token");

            // Send GROUP_AT_MESSAGE_CREATE (must be blocked as group command)
            let grp_dispatch = json!({
                "op": 0,
                "s": 1,
                "t": "GROUP_AT_MESSAGE_CREATE",
                "d": {
                    "author": { "user_openid": "u_grp_1" },
                    "content": "#7 allow"
                }
            });
            sink.send(WsMessage::Text(grp_dispatch.to_string().into()))
                .await
                .unwrap();

            tokio::time::sleep(std::time::Duration::from_millis(80)).await;
        });

        hub.start_qq_official_worker(
            format!("ws://127.0.0.1:{port}/ws"),
            "my_official_token".to_string(),
        );
        srv.await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(60)).await;

        assert_eq!(hub.status().blocked_group_commands, 1);
        hub.shutdown();
    }

    #[tokio::test]
    async fn bilibili_dm_poll_persists_backoff_and_parses_sessions() {
        let hub = ImHub::new(Arc::new(DummyDelegate));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();

        let srv = tokio::spawn(async move {
            // 1st request -> 429 rate limit
            let (mut s1, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 1024];
            let _ = s1.read(&mut buf).await;
            let resp1 = "HTTP/1.1 429 Too Many Requests\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            s1.write_all(resp1.as_bytes()).await.unwrap();

            // 2nd request -> 200 OK with 1 session item
            let (mut s2, _) = listener.accept().await.unwrap();
            let _ = s2.read(&mut buf).await;
            let body = json!({
                "code": 0,
                "data": {
                    "session_list": [
                        {
                            "talker_id": 435181713_u64,
                            "last_msg": {
                                "content": "status",
                                "timestamp": 1700000000_u64
                            }
                        }
                    ]
                }
            })
            .to_string();
            let resp2 = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            s2.write_all(resp2.as_bytes()).await.unwrap();
        });

        let url = format!("http://127.0.0.1:{port}/sessions");
        let err = hub.poll_bilibili_dm_once(&url, "valid_sessdata").await.unwrap_err();
        assert!(err.contains("429"));
        assert_eq!(hub.bilibili_dm_state().backoff_seconds, 16);

        let items = hub.poll_bilibili_dm_once(&url, "valid_sessdata").await.unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].talker_id, 435181713);
        assert_eq!(items[0].last_msg, "status");
        assert_eq!(hub.bilibili_dm_state().backoff_seconds, 8);

        srv.await.unwrap();
    }
}
