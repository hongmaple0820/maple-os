use magpie_contracts::approvals::{
    validate_approval_decision, ApprovalAsk, AskKind, AskStatus, DecisionAction, DecisionChannel,
    DecisionRequest, RiskLevel,
};
use magpie_contracts::bridge::{
    BridgeHandshakeResponse, DaemonLock, ALL_10_MCP_TOOLS, BRIDGE_PROTOCOL_VERSION,
};
use magpie_contracts::honesty::{
    enforce_honesty, is_valid_unknown_reason, validate_unified_session, HonestyViolation,
    OriginMode, SessionPhase, SessionSource, SourceKind, UnifiedSession, UnknownDetail,
};
use magpie_contracts::ipc::{
    FocusReason, FocusShieldReason, HitRect, StageToTauriMsg, TauriToStageMsg, WindowRole,
};
use magpie_contracts::mesh::{
    encode_compact_frame, validate_remote_mesh_url, HapticWaveform, WearableAskSummary,
    WearableCompactFrame, MAX_WEARABLE_FRAME_BYTES,
};
use magpie_contracts::plugin::{
    validate_petpack_manifest, validate_plugin_manifest, LocalizedText, PetMetrics,
    PetPackManifest, PetVocab, PluginManifest, PluginPermission, PluginRuntime, PluginTier,
    PluginUiSlot,
};
use magpie_contracts::settings::{HudMode, HudSettings};
use magpie_contracts::usage::{
    validate_quota_window, validate_usage_entry, CostQuality, QuotaWindow, UsageEntry,
    UsageHonestyError,
};

fn base_session(kind: SourceKind, phase: SessionPhase, verified: bool) -> UnifiedSession {
    UnifiedSession {
        id: "sess-1".to_string(),
        environment_id: "env_local_01".to_string(),
        host_label: "4090-workstation".to_string(),
        client: "claude-code".to_string(),
        origin_mode: OriginMode::AttachedExternal,
        title: "Implement Wave 0 contracts".to_string(),
        project_path: "E:/project/maple/magpie-deck".to_string(),
        worktree_path: None,
        phase,
        source: SessionSource {
            kind,
            verified,
            observed_at: 1_765_100_000_000,
        },
        unknown: None,
        last_seq: 42,
        updated_at: 1_765_100_000_000,
    }
}

#[test]
fn honesty_rejects_mtime_claiming_running_or_verified() {
    let bad = base_session(SourceKind::Mtime, SessionPhase::Running, true);
    let errs = validate_unified_session(&bad).expect_err("mtime claiming running must fail");
    assert!(errs
        .iter()
        .any(|e| matches!(e, HonestyViolation::MtimeClaimsVerifiedOrPhase { .. })));

    let coerced = enforce_honesty(bad);
    assert_eq!(coerced.phase, SessionPhase::Unknown);
    assert!(!coerced.source.verified);
    assert!(validate_unified_session(&coerced).is_ok());
}

#[test]
fn honesty_requires_closed_set_reason_without_whitespace_on_non_mtime_unknown() {
    assert!(is_valid_unknown_reason("no-truth-source"));
    assert!(is_valid_unknown_reason("no-evidence"));
    assert!(is_valid_unknown_reason("unread"));
    assert!(is_valid_unknown_reason("tap-mismatch"));
    assert!(is_valid_unknown_reason("decode:zstd-eof"));
    assert!(is_valid_unknown_reason("seq-gap:expected:5:got:7"));
    assert!(!is_valid_unknown_reason("cannot read session log"));
    assert!(!is_valid_unknown_reason("decode:"));
    assert!(!is_valid_unknown_reason(""));

    let missing_reason = base_session(SourceKind::Events, SessionPhase::Unknown, true);
    assert!(validate_unified_session(&missing_reason).is_err());

    let mut prose_reason = base_session(SourceKind::Events, SessionPhase::Unknown, true);
    prose_reason.unknown = Some(UnknownDetail {
        reason: "free form prose".to_string(),
    });
    assert!(validate_unified_session(&prose_reason).is_err());

    let mut valid_unknown = base_session(SourceKind::Events, SessionPhase::Unknown, true);
    valid_unknown.unknown = Some(UnknownDetail {
        reason: "seq-gap:expected:5:got:7".to_string(),
    });
    assert!(validate_unified_session(&valid_unknown).is_ok());
}

#[test]
fn honesty_rejects_fabricated_unknown_costs_and_quotas() {
    let bad_usage = UsageEntry {
        entry_id: "u1".to_string(),
        session_id: "s1".to_string(),
        provider: "custom".to_string(),
        model: "unpriced-model".to_string(),
        tokens_in: 1000,
        tokens_out: 200,
        cache_read: 0,
        cache_write: 0,
        cost_usd: Some(0.0),
        cost_quality: CostQuality::Unknown,
        price_snap_at: None,
        observed_at: 1_765_100_000_000,
    };
    assert_eq!(
        validate_usage_entry(&bad_usage),
        Err(UsageHonestyError::FabricatedUnknownCost {
            entry_id: "u1".to_string()
        })
    );

    let honest_usage = UsageEntry {
        cost_usd: None,
        ..bad_usage
    };
    assert!(validate_usage_entry(&honest_usage).is_ok());

    let bad_quota = QuotaWindow {
        provider: "claude".to_string(),
        window_label: "5h".to_string(),
        remaining_pct: Some(0.0),
        quality: CostQuality::Unknown,
        reset_at: None,
        observed_at: 1_765_100_000_000,
    };
    assert!(validate_quota_window(&bad_quota).is_err());

    let honest_quota = QuotaWindow {
        remaining_pct: None,
        ..bad_quota
    };
    assert!(validate_quota_window(&honest_quota).is_ok());
}

#[test]
fn approval_fence_monotonicity_and_high_risk_circuit_breaker() {
    let ask = ApprovalAsk {
        ask_id: "ask-42".to_string(),
        session_id: "sess-1".to_string(),
        environment_id: "env_local_01".to_string(),
        kind: AskKind::Approval,
        fence_token: 42,
        tool_name: "Bash".to_string(),
        summary: "Run git push --force".to_string(),
        raw_args: "{\"command\":\"git push --force\"}".to_string(),
        risk_level: RiskLevel::Critical,
        status: AskStatus::Pending,
        created_at: 1000,
        expires_at: 600_000,
        resolved_at: None,
    };

    // Stale fence token -> 409 FENCE_CONFLICT
    let stale_req = DecisionRequest {
        ask_id: "ask-42".to_string(),
        fence_token: 41,
        action: DecisionAction::AllowOnce,
        channel: DecisionChannel::Desktop,
        answer_text: None,
        biometric_verified: false,
    };
    let fence_err = validate_approval_decision(&ask, &stale_req).unwrap_err();
    assert_eq!(fence_err.http_status(), 409);
    assert_eq!(fence_err.error_code(), "FENCE_CONFLICT");

    // High-risk approval on wearable or IM -> 403 HIGH_RISK_CIRCUIT_BREAKER
    for channel in [DecisionChannel::Wearable, DecisionChannel::Im] {
        let blocked = DecisionRequest {
            ask_id: "ask-42".to_string(),
            fence_token: 42,
            action: DecisionAction::AllowOnce,
            channel,
            answer_text: None,
            biometric_verified: false,
        };
        let err = validate_approval_decision(&ask, &blocked).unwrap_err();
        assert_eq!(err.http_status(), 403);
        assert_eq!(err.error_code(), "HIGH_RISK_CIRCUIT_BREAKER");

        // Deny MUST still be allowed from wearable/IM
        let deny_req = DecisionRequest {
            action: DecisionAction::Deny,
            ..blocked
        };
        assert!(validate_approval_decision(&ask, &deny_req).is_ok());
    }

    // Desktop approval succeeds with matching fence token
    let ok_req = DecisionRequest {
        ask_id: "ask-42".to_string(),
        fence_token: 42,
        action: DecisionAction::AllowOnce,
        channel: DecisionChannel::Desktop,
        answer_text: None,
        biometric_verified: true,
    };
    assert!(validate_approval_decision(&ask, &ok_req).is_ok());
}

#[test]
fn bridge_10_mcp_tools_and_lock_roundtrip() {
    assert_eq!(BRIDGE_PROTOCOL_VERSION, 1);
    assert_eq!(ALL_10_MCP_TOOLS.len(), 10);
    assert!(ALL_10_MCP_TOOLS.contains(&"get_reset_radar"));
    assert!(ALL_10_MCP_TOOLS.contains(&"get_free_token_deals"));

    let lock = DaemonLock {
        version: 1,
        pid: 12345,
        environment_id: "env_local_01".to_string(),
        host_name: "4090-PC".to_string(),
        http_port: 3477,
        ws_port: 3478,
        capabilities: vec!["truth-v2".into(), "mcp-proxy-10".into()],
        started_at: 1_765_100_000_000,
    };
    let json = serde_json::to_string(&lock).unwrap();
    let parsed: DaemonLock = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed, lock);

    let handshake = BridgeHandshakeResponse {
        ok: true,
        protocol_version: BRIDGE_PROTOCOL_VERSION,
        daemon_version: "2.0.0-rc.0".to_string(),
        environment_id: "env_local_01".to_string(),
        host_name: "4090-PC".to_string(),
        capabilities: vec!["truth-v2".into()],
        mcp_tools: ALL_10_MCP_TOOLS.iter().map(|s| (*s).to_string()).collect(),
    };
    let hs_json = serde_json::to_string(&handshake).unwrap();
    assert!(hs_json.contains("protocolVersion"));
    assert!(hs_json.contains("mcpTools"));
}

#[test]
fn ipc_compact_dual_window_messages_and_settings_compat() {
    let msg = StageToTauriMsg::UpdateHitRects {
        monitor_id: "mon-1".to_string(),
        window_role: WindowRole::PetStrip,
        rects: vec![HitRect {
            id: "pet-pip".to_string(),
            x: 12.0,
            y: 24.0,
            w: 96.0,
            h: 96.0,
            interactive: true,
        }],
    };
    let raw = serde_json::to_string(&msg).unwrap();
    assert!(raw.contains("\"cmd\":\"update_hit_rects\""));
    assert!(raw.contains("\"windowRole\":\"pet-strip\""));

    let evt = TauriToStageMsg::HotkeyDecision {
        slot: 1,
        action: DecisionAction::AllowOnce,
    };
    let evt_raw = serde_json::to_string(&evt).unwrap();
    assert!(evt_raw.contains("\"evt\":\"hotkey_decision\""));

    let req = StageToTauriMsg::RequestFocusForInput {
        reason: FocusReason::ReplyBox,
    };
    assert!(serde_json::to_string(&req).unwrap().contains("reply-box"));

    let shield = TauriToStageMsg::FocusShieldState {
        active: true,
        reason: FocusShieldReason::Fullscreen,
    };
    assert!(serde_json::to_string(&shield).unwrap().contains("fullscreen"));

    // Legacy ~/.magpie-agents/hud-settings.json partial subset deserializes cleanly
    let legacy_json = r#"{"enabled":true,"hudMode":"orb","opacity":0.88,"pet":{"skin":"ink","size":"lg"}}"#;
    let settings: HudSettings = serde_json::from_str(legacy_json).unwrap();
    assert_eq!(settings.hud_mode, HudMode::Orb);
    assert_eq!(settings.pet.skin, "ink");
    assert_eq!(settings.hotkeys.chord, "Ctrl+Alt+Shift");
    assert_eq!(settings.hotkeys.leader, "Alt+Shift+M");
}

#[test]
fn mesh_anti_downgrade_wearable_frame_budget_and_manifests() {
    assert!(validate_remote_mesh_url("wss://100.64.0.10:3478/mesh/v1").is_ok());
    assert!(validate_remote_mesh_url("https://home-pc.tailnet.ts.net:3477").is_ok());
    assert!(validate_remote_mesh_url("http://100.64.0.10:3477").is_err());
    assert!(validate_remote_mesh_url("ws://192.168.1.5:3478").is_err());

    let compact = WearableCompactFrame {
        v: 1,
        ts: 1_765_100_000,
        busy: 2,
        q_min: 34,
        ask: Some(WearableAskSummary {
            id: "a88".to_string(),
            ft: 42,
            nd: "4090".to_string(),
            ag: "claude".to_string(),
            rk: 1,
            sm: "Run npm test".to_string(),
        }),
    };
    let encoded = encode_compact_frame(&compact).unwrap();
    assert!(encoded.len() <= MAX_WEARABLE_FRAME_BYTES);
    assert!(encoded.contains("\"qMin\":34"));
    assert_eq!(HapticWaveform::PendingNormalAsk.pattern_ms(), &[80, 90, 80, 90, 220]);

    let plugin = PluginManifest {
        schema: "magpie-deck.plugin.v2".to_string(),
        id: "community.feishu-notifier".to_string(),
        name: LocalizedText {
            en: "Feishu Approval Notifier".to_string(),
            zh: "飞书审批通知扩展".to_string(),
        },
        version: "1.0.0".to_string(),
        tier: PluginTier::ExternalRpc,
        runtime: Some(PluginRuntime {
            command: "node".to_string(),
            args: vec!["dist/index.mjs".to_string()],
            transport: "stdio-jsonrpc".to_string(),
        }),
        activation_events: vec!["onStartup".to_string()],
        permissions: vec![
            PluginPermission::SessionsRead,
            PluginPermission::ApprovalsRead,
            PluginPermission::UiPanelSlot,
        ],
        allowed_hosts: vec!["open.feishu.cn".to_string()],
        ui_slot: Some(PluginUiSlot {
            id: "feishu-config".to_string(),
            title: LocalizedText {
                en: "Feishu Bot".to_string(),
                zh: "飞书配置".to_string(),
            },
            entry: "ui/panel.html".to_string(),
            sandbox: "allow-scripts".to_string(),
        }),
    };
    assert!(validate_plugin_manifest(&plugin).is_ok());

    let pack = PetPackManifest {
        schema: "magpie-deck.petpack.v1".to_string(),
        id: "pip-cyber-magpie".to_string(),
        name: LocalizedText {
            en: "Pip (Cyber Magpie)".to_string(),
            zh: "小鹊 · 赛博灵鹊".to_string(),
        },
        author: "鸿枫 / hongmaple".to_string(),
        license: "SEE LICENSE IN LICENSE".to_string(),
        renderer: "svg-rig".to_string(),
        video_assets: None,
        metrics: PetMetrics {
            base_width: 96,
            base_height: 96,
            ground_offset_y: 6,
            bubble_anchor_y: -14,
            hitbox_polygon: vec![[16.0, 12.0], [80.0, 12.0]],
        },
        vocab: PetVocab::default(),
    };
    assert!(validate_petpack_manifest(&pack).is_ok());
}
