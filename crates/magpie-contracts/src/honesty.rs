use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Honest execution phase of a discovered AI coding agent session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SessionPhase {
    Running,
    Waiting,
    Idle,
    Ended,
    Unknown,
}

/// Evidence source backing a session's reported phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SourceKind {
    Events,
    Tap,
    Registry,
    Transcript,
    Mtime,
    None,
}

/// Whether the session is attached from an external host/CLI or spawned by the deck.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OriginMode {
    AttachedExternal,
    ManagedDeck,
}

/// Source honesty metadata attached to every `UnifiedSession`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSource {
    pub kind: SourceKind,
    pub verified: bool,
    pub observed_at: u64,
}

/// Structured closed-set reason attached when `phase == Unknown`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnknownDetail {
    pub reason: String,
}

/// Canonical cross-device session representation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnifiedSession {
    pub id: String,
    pub environment_id: String,
    pub host_label: String,
    pub client: String,
    pub origin_mode: OriginMode,
    pub title: String,
    pub project_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_path: Option<String>,
    pub phase: SessionPhase,
    pub source: SessionSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unknown: Option<UnknownDetail>,
    #[serde(default)]
    pub last_seq: u64,
    #[serde(default)]
    pub updated_at: u64,
}

/// Machine-checkable honesty violation raised by `validate_unified_session`.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum HonestyViolation {
    #[error("session `{id}` is missing required non-empty client or environmentId")]
    MissingIdentity { id: String },

    #[error("session `{id}` has source.kind == mtime, which MUST report phase == unknown and verified == false")]
    MtimeClaimsVerifiedOrPhase { id: String },

    #[error("session `{id}` has source.kind == none, which cannot claim running or waiting")]
    NoneClaimsActivePhase { id: String },

    #[error("session `{id}` has phase == unknown on source `{kind:?}` without a closed-set unknown.reason")]
    UnknownMissingReason { id: String, kind: SourceKind },

    #[error("session `{id}` has invalid unknown.reason `{reason}`; must be a closed-set code without whitespace")]
    InvalidUnknownReason { id: String, reason: String },
}

const CLOSED_UNKNOWN_ROOTS: &[&str] = &[
    "no-truth-source",
    "no-evidence",
    "unread",
    "tap-mismatch",
    "decode",
    "seq-gap",
];

/// Returns `true` iff `reason` matches the closed-set code taxonomy with no whitespace or control chars.
pub fn is_valid_unknown_reason(reason: &str) -> bool {
    if reason.is_empty() {
        return false;
    }
    if reason.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    if CLOSED_UNKNOWN_ROOTS.contains(&reason) {
        return true;
    }
    if let Some(rest) = reason.strip_prefix("decode:") {
        return !rest.is_empty();
    }
    if let Some(rest) = reason.strip_prefix("seq-gap:") {
        return !rest.is_empty();
    }
    false
}

/// Validates a `UnifiedSession` against all truth-honesty invariants.
pub fn validate_unified_session(session: &UnifiedSession) -> Result<(), Vec<HonestyViolation>> {
    let mut violations = Vec::new();
    let id = session.id.clone();

    if session.id.trim().is_empty()
        || session.environment_id.trim().is_empty()
        || session.client.trim().is_empty()
    {
        violations.push(HonestyViolation::MissingIdentity { id: id.clone() });
    }

    if session.source.kind == SourceKind::Mtime
        && (session.phase != SessionPhase::Unknown || session.source.verified)
    {
        violations.push(HonestyViolation::MtimeClaimsVerifiedOrPhase { id: id.clone() });
    }

    if session.source.kind == SourceKind::None
        && matches!(session.phase, SessionPhase::Running | SessionPhase::Waiting)
    {
        violations.push(HonestyViolation::NoneClaimsActivePhase { id: id.clone() });
    }

    if session.phase == SessionPhase::Unknown {
        match session.unknown.as_ref().map(|u| u.reason.as_str()) {
            None => {
                if !matches!(session.source.kind, SourceKind::Mtime | SourceKind::None) {
                    violations.push(HonestyViolation::UnknownMissingReason {
                        id,
                        kind: session.source.kind,
                    });
                }
            }
            Some(reason) => {
                if !is_valid_unknown_reason(reason) {
                    violations.push(HonestyViolation::InvalidUnknownReason {
                        id,
                        reason: reason.to_string(),
                    });
                }
            }
        }
    }

    if violations.is_empty() {
        Ok(())
    } else {
        Err(violations)
    }
}

/// Coerces any incoming session into a strictly honest representation before storage or broadcast.
pub fn enforce_honesty(mut session: UnifiedSession) -> UnifiedSession {
    if session.source.kind == SourceKind::Mtime {
        session.phase = SessionPhase::Unknown;
        session.source.verified = false;
        if session.unknown.as_ref().is_none_or(|u| !is_valid_unknown_reason(&u.reason)) {
            session.unknown = Some(UnknownDetail {
                reason: "no-truth-source".to_string(),
            });
        }
    } else if session.source.kind == SourceKind::None {
        session.source.verified = false;
        if matches!(session.phase, SessionPhase::Running | SessionPhase::Waiting) {
            session.phase = SessionPhase::Unknown;
            session.unknown = Some(UnknownDetail {
                reason: "no-evidence".to_string(),
            });
        }
    } else if session.phase == SessionPhase::Unknown {
        let valid = session
            .unknown
            .as_ref()
            .is_some_and(|u| is_valid_unknown_reason(&u.reason));
        if !valid {
            session.unknown = Some(UnknownDetail {
                reason: "no-evidence".to_string(),
            });
        }
    }
    session
}
