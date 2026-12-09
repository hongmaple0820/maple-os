use magpie_contracts::approvals::{ApprovalAsk, DecisionAction, DecisionChannel, DecisionError};
use magpie_contracts::mesh::{
    encode_compact_frame, HapticWaveform, WearableAskSummary, WearableCompactFrame,
    MAX_WEARABLE_FRAME_BYTES,
};
use magpie_contracts::plugin::PluginPermission;
use magpie_plugin_host::{builtin_manifest, BuiltinModulePlugin};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// Tier-1A + Tier-1B Android/generic wrist notification payload derived from an `ApprovalAsk`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tier1NotificationPayload {
    pub ask_id: String,
    pub fence_token: u64,
    pub channel_tier: String,
    pub title: String,
    pub body: String,
    pub high_risk_blocked: bool,
    pub allow_preset_replies: Vec<String>,
    pub deny_preset_replies: Vec<String>,
}

/// Safe UTF-8 char-boundary truncation.
fn truncate_utf8(input: &str, max_bytes: usize) -> String {
    if input.len() <= max_bytes {
        return input.to_string();
    }
    let mut end = 0;
    for (idx, ch) in input.char_indices() {
        let next = idx + ch.len_utf8();
        if next > max_bytes {
            break;
        }
        end = next;
    }
    input[..end].to_string()
}

/// Builds a compact `< 512` byte wearable frame, progressively trimming summary/node/agent fields if needed.
pub fn build_compact_frame(
    ts: u64,
    busy: u16,
    q_min: u8,
    top_ask: Option<(&ApprovalAsk, &str, &str)>,
) -> Result<(WearableCompactFrame, String), String> {
    let mut ask_summary = top_ask.map(|(ask, node_label, agent_label)| WearableAskSummary {
        id: truncate_utf8(&ask.ask_id, 40),
        ft: ask.fence_token,
        nd: truncate_utf8(node_label, 24),
        ag: truncate_utf8(agent_label, 20),
        rk: ask.risk_level.rank(),
        sm: truncate_utf8(&ask.summary, 180),
    });

    let mut frame = WearableCompactFrame {
        v: 1,
        ts,
        busy,
        q_min: if q_min == 255 { 255 } else { q_min.min(100) },
        ask: ask_summary.take(),
    };

    if let Ok(encoded) = encode_compact_frame(&frame) {
        return Ok((frame, encoded));
    }

    for max_sm in [96usize, 48, 24, 12, 0] {
        if let Some(ref mut ask) = frame.ask {
            ask.sm = truncate_utf8(&ask.sm, max_sm);
            if max_sm == 0 {
                ask.nd = truncate_utf8(&ask.nd, 12);
                ask.ag = truncate_utf8(&ask.ag, 12);
            }
        }
        if let Ok(encoded) = encode_compact_frame(&frame) {
            return Ok((frame, encoded));
        }
    }

    frame.ask = None;
    let encoded = encode_compact_frame(&frame).map_err(|e| {
        format!("wearable frame exceeded {MAX_WEARABLE_FRAME_BYTES}B even after shrinking: {e}")
    })?;
    Ok((frame, encoded))
}

/// Builds Tier-1A high-signal notification text and Tier-1B quick-reply actions with `rk >= 2` circuit breaker.
pub fn build_tier1_notification(
    ask: &ApprovalAsk,
    node_label: &str,
    agent_label: &str,
) -> Tier1NotificationPayload {
    let high_risk_blocked = ask.risk_level.is_high_risk();
    let prefix = if high_risk_blocked {
        format!("[高危拦截] 请回手机/PC确认 · {node_label}·{agent_label}")
    } else {
        format!("[{node_label}·{agent_label}] 待批")
    };
    let clean_summary = truncate_utf8(ask.summary.trim(), 120);
    let body = if clean_summary.is_empty() {
        format!("{} #{}", ask.tool_name, ask.fence_token)
    } else {
        clean_summary
    };
    let allow_preset_replies = if high_risk_blocked {
        Vec::new()
    } else {
        vec!["批准".to_string(), "允许".to_string()]
    };
    let deny_preset_replies = vec!["拒绝".to_string()];

    Tier1NotificationPayload {
        ask_id: ask.ask_id.clone(),
        fence_token: ask.fence_token,
        channel_tier: "tier-1b".to_string(),
        title: prefix,
        body,
        high_risk_blocked,
        allow_preset_replies,
        deny_preset_replies,
    }
}

/// Parses a wearable RemoteInput / button reply and enforces the `rk >= 2` circuit breaker.
pub fn parse_wearable_quick_reply(
    reply_text: &str,
    ask: &ApprovalAsk,
) -> Result<DecisionAction, DecisionError> {
    let norm = reply_text.trim().to_ascii_lowercase();
    let lower_zh = reply_text.trim();
    let wants_deny = matches!(
        norm.as_str(),
        "deny" | "reject" | "no" | "n" | "block" | "cancel"
    ) || matches!(lower_zh, "拒绝" | "驳回" | "拦截" | "取消" | "不批准");

    let wants_allow = matches!(
        norm.as_str(),
        "allow" | "allow-once" | "approve" | "yes" | "y" | "ok"
    ) || matches!(lower_zh, "批准" | "允许" | "同意" | "放行");

    let action = if wants_deny {
        DecisionAction::Deny
    } else if wants_allow {
        DecisionAction::AllowOnce
    } else {
        return Err(DecisionError::InvalidAnswer {
            reason: format!("unrecognized wearable quick-reply `{reply_text}`"),
        });
    };

    if ask.risk_level.is_high_risk() && action != DecisionAction::Deny {
        return Err(DecisionError::HighRiskCircuitBreaker {
            channel: DecisionChannel::Wearable,
            risk: ask.risk_level,
        });
    }

    Ok(action)
}

/// Maps lifecycle events to the 4 canonical phone / Tier-2 wrist Morse haptic waveforms.
pub const fn waveform_for_event(
    high_risk_or_low_quota: bool,
    pending_ask: bool,
    paper_plane_collab: bool,
) -> HapticWaveform {
    if high_risk_or_low_quota {
        HapticWaveform::HighRiskOrLowQuota
    } else if pending_ask {
        HapticWaveform::PendingNormalAsk
    } else if paper_plane_collab {
        HapticWaveform::PaperPlaneCollab
    } else {
        HapticWaveform::TaskCompleted
    }
}

pub fn wearable_plugin() -> BuiltinModulePlugin {
    BuiltinModulePlugin::new(
        builtin_manifest(
            "builtin.wearable",
            "Wearable Compact Frame & Tier-1/2 Bridge",
            "穿戴压缩帧与双层手环通道",
            vec![PluginPermission::ApprovalsRead],
            true,
        ),
        || Ok(()),
        || Ok(()),
        || 650 * 1024,
    )
}

/// Diagnostic summary of wearable invariants for `/api/wearable/frame`.
pub fn tier_capabilities_summary() -> serde_json::Value {
    json!({
        "maxFrameBytes": MAX_WEARABLE_FRAME_BYTES,
        "tier1a": {
            "name": "Universal High-Signal Mirroring",
            "vibration": "OS default wrist mirror vibration (no fabricated custom patterns)"
        },
        "tier1b": {
            "name": "MessagingStyle + RemoteInput Quick Reply",
            "highRiskCircuitBreaker": true
        },
        "tier2": {
            "name": "Vela / HarmonyOS / watchOS Native Micro-Apps",
            "hapticWaveforms": ["task-completed", "pending-normal-ask", "high-risk-or-low-quota", "paper-plane-collab"]
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use magpie_contracts::approvals::{AskKind, AskStatus, RiskLevel};

    fn sample_ask(risk: RiskLevel, summary: &str) -> ApprovalAsk {
        ApprovalAsk {
            ask_id: "ask_very_long_identifier_for_wearable_0001".to_string(),
            session_id: "sess_1".to_string(),
            environment_id: "env_home_4090".to_string(),
            kind: AskKind::Approval,
            fence_token: 42,
            tool_name: "Bash".to_string(),
            summary: summary.to_string(),
            raw_args: "npm test".to_string(),
            risk_level: risk,
            status: AskStatus::Pending,
            created_at: 1000,
            expires_at: 9999,
            resolved_at: None,
        }
    }

    #[test]
    fn compact_frame_never_exceeds_512_bytes_even_with_dense_cjk() {
        let huge_cjk = "高危命令确认需要返回手机端或桌面驾驶舱仔细检查差异以及测试用例执行详情".repeat(12);
        let ask = sample_ask(RiskLevel::Medium, &huge_cjk);
        let (frame, raw) =
            build_compact_frame(1_765_000_000, 3, 24, Some((&ask, "家里-4090工作站", "claude-code")))
                .expect("frame build");
        assert!(
            raw.len() <= MAX_WEARABLE_FRAME_BYTES,
            "encoded length {} > 512",
            raw.len()
        );
        assert_eq!(frame.v, 1);
        assert_eq!(frame.busy, 3);
        assert_eq!(frame.q_min, 24);
    }

    #[test]
    fn tier1_and_quick_reply_enforce_rk2_circuit_breaker() {
        let low_ask = sample_ask(RiskLevel::Low, "Run cargo test");
        let n_low = build_tier1_notification(&low_ask, "4090", "claude");
        assert!(!n_low.high_risk_blocked);
        assert!(n_low.allow_preset_replies.contains(&"批准".to_string()));
        assert_eq!(
            parse_wearable_quick_reply("批准", &low_ask).unwrap(),
            DecisionAction::AllowOnce
        );

        let high_ask = sample_ask(RiskLevel::High, "git push --force origin main");
        let n_high = build_tier1_notification(&high_ask, "4090", "claude");
        assert!(n_high.high_risk_blocked);
        assert!(n_high.title.contains("[高危拦截]"));
        assert!(n_high.allow_preset_replies.is_empty());

        let err = parse_wearable_quick_reply("批准", &high_ask).unwrap_err();
        assert_eq!(err.http_status(), 403);
        assert_eq!(err.error_code(), "HIGH_RISK_CIRCUIT_BREAKER");
        assert_eq!(
            parse_wearable_quick_reply("拒绝", &high_ask).unwrap(),
            DecisionAction::Deny
        );
    }
}
