use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Kind of interactive blocking ask raised by a coding agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AskKind {
    Approval,
    Question,
    PlanReview,
}

/// Static risk tier assigned to an approval ask.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RiskLevel {
    Low,
    Medium,
    High,
    Critical,
}

impl RiskLevel {
    /// Numeric risk rank (`0` = low, `1` = medium, `2` = high, `3` = critical).
    pub const fn rank(self) -> u8 {
        match self {
            Self::Low => 0,
            Self::Medium => 1,
            Self::High => 2,
            Self::Critical => 3,
        }
    }

    /// Returns `true` when `rk >= 2` (`High` or `Critical`), triggering wearable/IM circuit breakers.
    pub const fn is_high_risk(self) -> bool {
        self.rank() >= 2
    }
}

/// Lifecycle state of an `ApprovalAsk`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AskStatus {
    Pending,
    Resolved,
    Expired,
}

/// Decision action submitted by a user across any channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DecisionAction {
    AllowOnce,
    AllowAlways,
    Deny,
    Answer,
}

/// Origin channel submitting an approval decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DecisionChannel {
    Desktop,
    Mobile,
    Wearable,
    Im,
    Mcp,
}

/// Canonical approval/question card synchronized across desktop, mobile, wearable, and IM.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalAsk {
    pub ask_id: String,
    pub session_id: String,
    pub environment_id: String,
    pub kind: AskKind,
    pub fence_token: u64,
    pub tool_name: String,
    pub summary: String,
    pub raw_args: String,
    pub risk_level: RiskLevel,
    pub status: AskStatus,
    pub created_at: u64,
    pub expires_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_at: Option<u64>,
}

/// Decision submission payload sent by any client channel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DecisionRequest {
    pub ask_id: String,
    pub fence_token: u64,
    pub action: DecisionAction,
    pub channel: DecisionChannel,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer_text: Option<String>,
    #[serde(default)]
    pub biometric_verified: bool,
}

/// Deterministic approval gate error with HTTP status & wire error code mapping.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DecisionError {
    #[error("fence token conflict: expected {expected}, got {got}")]
    FenceConflict { expected: u64, got: u64 },

    #[error("high-risk circuit breaker: approval blocked on `{channel:?}` for risk `{risk:?}`")]
    HighRiskCircuitBreaker {
        channel: DecisionChannel,
        risk: RiskLevel,
    },

    #[error("approval ask `{ask_id}` not found")]
    AskNotFound { ask_id: String },

    #[error("approval ask `{ask_id}` is already {status:?}")]
    AskAlreadyResolved { ask_id: String, status: AskStatus },

    #[error("invalid answer payload: {reason}")]
    InvalidAnswer { reason: String },
}

impl DecisionError {
    pub const fn http_status(&self) -> u16 {
        match self {
            Self::FenceConflict { .. } | Self::AskAlreadyResolved { .. } => 409,
            Self::HighRiskCircuitBreaker { .. } => 403,
            Self::AskNotFound { .. } => 404,
            Self::InvalidAnswer { .. } => 400,
        }
    }

    pub const fn error_code(&self) -> &'static str {
        match self {
            Self::FenceConflict { .. } => "FENCE_CONFLICT",
            Self::HighRiskCircuitBreaker { .. } => "HIGH_RISK_CIRCUIT_BREAKER",
            Self::AskNotFound { .. } => "ASK_NOT_FOUND",
            Self::AskAlreadyResolved { .. } => "ASK_ALREADY_RESOLVED",
            Self::InvalidAnswer { .. } => "INVALID_ANSWER",
        }
    }
}

/// Validates fence monotonicity, ask state, and wearable/IM high-risk circuit breakers.
pub fn validate_approval_decision(
    ask: &ApprovalAsk,
    req: &DecisionRequest,
) -> Result<(), DecisionError> {
    if ask.ask_id != req.ask_id {
        return Err(DecisionError::AskNotFound {
            ask_id: req.ask_id.clone(),
        });
    }
    if ask.status != AskStatus::Pending {
        return Err(DecisionError::AskAlreadyResolved {
            ask_id: ask.ask_id.clone(),
            status: ask.status,
        });
    }
    if req.fence_token != ask.fence_token {
        return Err(DecisionError::FenceConflict {
            expected: ask.fence_token,
            got: req.fence_token,
        });
    }

    let is_approval = matches!(
        req.action,
        DecisionAction::AllowOnce | DecisionAction::AllowAlways
    );
    if ask.risk_level.is_high_risk()
        && is_approval
        && matches!(req.channel, DecisionChannel::Wearable | DecisionChannel::Im)
    {
        return Err(DecisionError::HighRiskCircuitBreaker {
            channel: req.channel,
            risk: ask.risk_level,
        });
    }

    if req.action == DecisionAction::Answer {
        let valid_text = req
            .answer_text
            .as_deref()
            .is_some_and(|text| !text.trim().is_empty());
        if !valid_text {
            return Err(DecisionError::InvalidAnswer {
                reason: "answer action requires non-empty answerText".to_string(),
            });
        }
    }

    Ok(())
}
