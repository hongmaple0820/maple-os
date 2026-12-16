use std::collections::HashMap;
use std::sync::Mutex;

use magpie_contracts::approvals::{DecisionAction, RiskLevel};
use rand::Rng;
use serde::{Deserialize, Serialize};

pub const BIND_CODE_TTL_MS: u64 = 300_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ImChannel {
    Wecom,
    WechatKf,
    QqOfficial,
    QqOnebot,
    Feishu,
    Dingtalk,
    BilibiliDm,
}

impl ImChannel {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Wecom => "wecom",
            Self::WechatKf => "wechat-kf",
            Self::QqOfficial => "qq-official",
            Self::QqOnebot => "qq-onebot",
            Self::Feishu => "feishu",
            Self::Dingtalk => "dingtalk",
            Self::BilibiliDm => "bilibili-dm",
        }
    }

    pub fn parse_str(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "wecom" => Some(Self::Wecom),
            "wechat-kf" => Some(Self::WechatKf),
            "qq-official" => Some(Self::QqOfficial),
            "qq-onebot" => Some(Self::QqOnebot),
            "feishu" | "lark" => Some(Self::Feishu),
            "dingtalk" | "dingding" => Some(Self::Dingtalk),
            "bilibili-dm" => Some(Self::BilibiliDm),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BindCodeChallenge {
    pub code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<ImChannel>,
    pub created_at: u64,
    pub expires_at: u64,
}

pub struct BindCodeManager {
    codes: Mutex<HashMap<String, BindCodeChallenge>>,
}

impl Default for BindCodeManager {
    fn default() -> Self {
        Self::new()
    }
}

impl BindCodeManager {
    pub fn new() -> Self {
        Self {
            codes: Mutex::new(HashMap::new()),
        }
    }

    pub fn issue(&self, channel: Option<ImChannel>, now_ms: u64) -> BindCodeChallenge {
        let mut rng = rand::thread_rng();
        let code = format!("{:06}", rng.gen_range(100_000..=999_999));
        let challenge = BindCodeChallenge {
            code: code.clone(),
            channel,
            created_at: now_ms,
            expires_at: now_ms.saturating_add(BIND_CODE_TTL_MS),
        };
        if let Ok(mut guard) = self.codes.lock() {
            guard.retain(|_, v| v.expires_at > now_ms);
            guard.insert(code, challenge.clone());
        }
        challenge
    }

    pub fn verify_and_consume(
        &self,
        code: &str,
        channel: ImChannel,
        now_ms: u64,
    ) -> Result<BindCodeChallenge, ImGateError> {
        let clean = code.trim();
        if clean.len() != 6 || !clean.bytes().all(|b| b.is_ascii_digit()) {
            return Err(ImGateError::InvalidBindCode);
        }
        let mut guard = self
            .codes
            .lock()
            .map_err(|_| ImGateError::InvalidBindCode)?;
        guard.retain(|_, v| v.expires_at > now_ms);
        let Some(found) = guard.get(clean).cloned() else {
            return Err(ImGateError::InvalidBindCode);
        };
        if let Some(expected_ch) = found.channel {
            if expected_ch != channel {
                return Err(ImGateError::InvalidBindCode);
            }
        }
        guard.remove(clean);
        Ok(found)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImCommand {
    Bind { code: String },
    Status,
    Decide {
        fence_token: Option<u64>,
        action: DecisionAction,
        answer_text: Option<String>,
    },
    Prompt {
        text: String,
    },
    BotChat {
        bot_hint: Option<String>,
        text: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImGateError {
    GroupDecisionForbidden,
    UnboundUser,
    InvalidBindCode,
    HighRiskCircuitBreaker,
    DanmakuPetOnly,
}

impl ImGateError {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::GroupDecisionForbidden => "GROUP_DECISION_FORBIDDEN",
            Self::UnboundUser => "UNBOUND_USER",
            Self::InvalidBindCode => "INVALID_BIND_CODE",
            Self::HighRiskCircuitBreaker => "HIGH_RISK_CIRCUIT_BREAKER",
            Self::DanmakuPetOnly => "DANMAKU_PET_ONLY",
        }
    }

    pub fn message(&self) -> &'static str {
        match self {
            Self::GroupDecisionForbidden => {
                "Group chat approval and session control commands are physically disabled"
            }
            Self::UnboundUser => "Sender UID is not bound; DM `/bind <6-digit-code>` first",
            Self::InvalidBindCode => "Bind code missing, expired, or channel mismatch",
            Self::HighRiskCircuitBreaker => {
                "403 HIGH_RISK_CIRCUIT_BREAKER: rk >= 2 approve is forbidden on IM channels"
            }
            Self::DanmakuPetOnly => {
                "Bilibili Live Danmaku can only trigger pet bubbles/emotes and cannot control sessions"
            }
        }
    }
}

pub fn parse_im_command(raw: &str) -> Option<ImCommand> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("/bind") {
        let code = rest.trim();
        if !code.is_empty() {
            return Some(ImCommand::Bind {
                code: code.to_string(),
            });
        }
    }
    if lower == "/status" || trimmed == "状态" {
        return Some(ImCommand::Status);
    }
    if lower == "/bot" || lower.starts_with("/bot ") {
        let rest = trimmed.get(4..).unwrap_or("").trim();
        if !rest.is_empty() {
            if let Some(after_at) = rest.strip_prefix('@') {
                let mut parts = after_at.splitn(2, char::is_whitespace);
                let hint = parts.next().unwrap_or("").trim();
                let msg = parts.next().unwrap_or("").trim();
                if !msg.is_empty() {
                    return Some(ImCommand::BotChat {
                        bot_hint: (!hint.is_empty()).then(|| hint.to_string()),
                        text: msg.to_string(),
                    });
                }
            }
            return Some(ImCommand::BotChat {
                bot_hint: None,
                text: rest.to_string(),
            });
        }
    }

    // `#<ft> 批准` / `#<ft> allow` / `@<ft> 拒绝` / `#<ft> deny`
    if let Some(body) = trimmed.strip_prefix('#').or_else(|| trimmed.strip_prefix('@')) {
        let mut parts = body.trim().splitn(2, char::is_whitespace);
        if let Some(ft_str) = parts.next() {
            if let Ok(ft) = ft_str.parse::<u64>() {
                let verb = parts.next().unwrap_or("").trim();
                if let Some(action) = parse_action_word(verb) {
                    return Some(ImCommand::Decide {
                        fence_token: Some(ft),
                        action,
                        answer_text: None,
                    });
                }
                if !verb.is_empty() {
                    return Some(ImCommand::Decide {
                        fence_token: Some(ft),
                        action: DecisionAction::Answer,
                        answer_text: Some(verb.to_string()),
                    });
                }
            } else if trimmed.starts_with('@') {
                let rest = parts.next().unwrap_or("").trim();
                if !rest.is_empty() {
                    return Some(ImCommand::BotChat {
                        bot_hint: Some(ft_str.trim().to_string()),
                        text: rest.to_string(),
                    });
                }
            }
        }
    }

    if let Some(action) = parse_action_word(trimmed) {
        return Some(ImCommand::Decide {
            fence_token: None,
            action,
            answer_text: None,
        });
    }

    Some(ImCommand::Prompt {
        text: trimmed.to_string(),
    })
}

fn parse_action_word(word: &str) -> Option<DecisionAction> {
    let w = word.trim();
    let lower = w.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "allow" | "allow-once" | "approve" | "yes" | "y" | "ok"
    ) || matches!(w, "批准" | "允许" | "同意" | "放行")
    {
        return Some(DecisionAction::AllowOnce);
    }
    if matches!(lower.as_str(), "deny" | "reject" | "no" | "n" | "block")
        || matches!(w, "拒绝" | "驳回" | "拦截" | "不同意")
    {
        return Some(DecisionAction::Deny);
    }
    None
}

pub struct ImSecurityGate;

impl ImSecurityGate {
    /// Validates channel context before any approval or session control command can execute.
    pub fn check_inbound_command(
        is_group: bool,
        is_bound: bool,
        cmd: &ImCommand,
    ) -> Result<(), ImGateError> {
        if is_group {
            return Err(ImGateError::GroupDecisionForbidden);
        }
        match cmd {
            ImCommand::Bind { .. } => Ok(()),
            _ if !is_bound => Err(ImGateError::UnboundUser),
            _ => Ok(()),
        }
    }

    /// Enforces `rk >= 2` circuit breaker on IM approvals.
    pub fn check_ask_risk(risk: RiskLevel, action: DecisionAction) -> Result<(), ImGateError> {
        if risk.is_high_risk()
            && matches!(action, DecisionAction::AllowOnce | DecisionAction::AllowAlways)
        {
            return Err(ImGateError::HighRiskCircuitBreaker);
        }
        Ok(())
    }
}
