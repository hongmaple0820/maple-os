use serde::{Deserialize, Serialize};

/// Logical-pixel bounding rectangle reported by the stage webview for click-through leasing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HitRect {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub interactive: bool,
}

impl HitRect {
    pub fn contains_logical(&self, px: f64, py: f64) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FocusReason {
    #[serde(rename = "reply-box")]
    ReplyBox,
    #[serde(rename = "search")]
    Search,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HotkeyAction {
    #[serde(rename = "allow-once")]
    AllowOnce,
    #[serde(rename = "deny")]
    Deny,
    #[serde(rename = "allow-always")]
    AlwaysAllow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FocusShieldReason {
    #[serde(rename = "fullscreen")]
    Fullscreen,
    #[serde(rename = "typing-burst")]
    TypingBurst,
    #[serde(rename = "none")]
    None,
}

/// Frontend Stage (WebView2/WKWebView) -> Rust Native Shell IPC messages (Blueprint §9.2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum StageToRustMsg {
    StageReady {
        #[serde(rename = "monitorId")]
        monitor_id: String,
    },
    UpdateHitRects {
        #[serde(rename = "monitorId")]
        monitor_id: String,
        rects: Vec<HitRect>,
    },
    RequestFocusForInput {
        reason: FocusReason,
    },
    RestorePreviousForeground,
    JumpToSession {
        #[serde(rename = "sessionId")]
        session_id: String,
        client: String,
        #[serde(rename = "projectPath")]
        project_path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pid: Option<u32>,
        #[serde(default, rename = "environmentId", skip_serializing_if = "Option::is_none")]
        environment_id: Option<String>,
    },
    SetClickThroughLock {
        locked: bool,
    },
    SetHideFromCapture {
        hidden: bool,
    },
    OpenCockpit,
}

/// Rust Native Shell -> Frontend Stage IPC events (Blueprint §9.2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "evt", rename_all = "snake_case")]
pub enum RustToStageMsg {
    HotkeyDecision {
        slot: u8,
        action: HotkeyAction,
    },
    FocusShieldState {
        active: bool,
        reason: FocusShieldReason,
    },
    CursorHoverState {
        #[serde(rename = "hoveredRectId")]
        hovered_rect_id: Option<String>,
        #[serde(rename = "modifierUnlockHeld")]
        modifier_unlock_held: bool,
    },
    ForegroundScreenLuma {
        #[serde(rename = "avgLuma")]
        avg_luma: f64,
    },
}

pub const MAX_HIT_RECTS: usize = 256;

/// Validates hit rects received from the frontend stage.
pub fn validate_hit_rects(rects: &[HitRect]) -> Result<Vec<HitRect>, String> {
    if rects.len() > MAX_HIT_RECTS {
        return Err(format!(
            "hit rect count {} exceeds maximum {}",
            rects.len(),
            MAX_HIT_RECTS
        ));
    }
    let mut out = Vec::with_capacity(rects.len());
    for (idx, r) in rects.iter().enumerate() {
        if r.id.trim().is_empty() {
            return Err(format!("hit rect[{idx}] has empty id"));
        }
        if !r.x.is_finite() || !r.y.is_finite() || !r.w.is_finite() || !r.h.is_finite() {
            return Err(format!("hit rect '{}' has non-finite coordinates", r.id));
        }
        if r.w <= 0.0 || r.h <= 0.0 {
            return Err(format!(
                "hit rect '{}' must have positive dimensions (got {}x{})",
                r.id, r.w, r.h
            ));
        }
        out.push(r.clone());
    }
    Ok(out)
}

/// Parses and validates a JSON IPC payload sent from the frontend stage.
pub fn parse_stage_msg(raw: &str) -> Result<StageToRustMsg, String> {
    let msg: StageToRustMsg =
        serde_json::from_str(raw).map_err(|e| format!("invalid stage IPC JSON: {e}"))?;
    match &msg {
        StageToRustMsg::StageReady { monitor_id } => {
            if monitor_id.trim().is_empty() {
                return Err("stage_ready monitorId cannot be empty".to_string());
            }
        }
        StageToRustMsg::UpdateHitRects { monitor_id, rects } => {
            if monitor_id.trim().is_empty() {
                return Err("update_hit_rects monitorId cannot be empty".to_string());
            }
            validate_hit_rects(rects)?;
        }
        StageToRustMsg::JumpToSession {
            session_id, client, ..
        } => {
            if session_id.trim().is_empty() {
                return Err("jump_to_session sessionId cannot be empty".to_string());
            }
            if client.trim().is_empty() {
                return Err("jump_to_session client cannot be empty".to_string());
            }
        }
        _ => {}
    }
    Ok(msg)
}

pub fn serialize_rust_msg(msg: &RustToStageMsg) -> Result<String, String> {
    serde_json::to_string(msg).map_err(|e| format!("failed to serialize rust IPC event: {e}"))
}

/// Headless IPC contract verification invoked via `--selftest-ipc`.
pub fn selftest_ipc() -> Result<(), String> {
    let stage_cases = vec![
        r#"{"cmd":"stage_ready","monitorId":"DISPLAY1"}"#,
        r#"{"cmd":"update_hit_rects","monitorId":"DISPLAY1","rects":[{"id":"hud-bar","x":400.0,"y":8.0,"w":440.0,"h":56.0,"interactive":true},{"id":"pip-pet","x":900.0,"y":600.0,"w":84.0,"h":84.0,"interactive":true}]}"#,
        r#"{"cmd":"request_focus_for_input","reason":"reply-box"}"#,
        r#"{"cmd":"restore_previous_foreground"}"#,
        r#"{"cmd":"jump_to_session","sessionId":"sess-1","client":"codex","projectPath":"E:/project/demo","pid":4242}"#,
        r#"{"cmd":"set_click_through_lock","locked":true}"#,
        r#"{"cmd":"set_hide_from_capture","hidden":true}"#,
        r#"{"cmd":"open_cockpit"}"#,
    ];

    for raw in stage_cases {
        let parsed = parse_stage_msg(raw)?;
        let reencoded = serde_json::to_string(&parsed)
            .map_err(|e| format!("failed to re-encode stage msg: {e}"))?;
        let reparsed = parse_stage_msg(&reencoded)?;
        if parsed != reparsed {
            return Err(format!("round-trip mismatch for {raw}"));
        }
    }

    let invalid_rect = r#"{"cmd":"update_hit_rects","monitorId":"DISPLAY1","rects":[{"id":"bad","x":0,"y":0,"w":-10,"h":20,"interactive":true}]}"#;
    if parse_stage_msg(invalid_rect).is_ok() {
        return Err("expected negative width hit rect to be rejected".to_string());
    }

    let rust_events = vec![
        RustToStageMsg::HotkeyDecision {
            slot: 1,
            action: HotkeyAction::AllowOnce,
        },
        RustToStageMsg::FocusShieldState {
            active: true,
            reason: FocusShieldReason::TypingBurst,
        },
        RustToStageMsg::CursorHoverState {
            hovered_rect_id: Some("hud-bar".to_string()),
            modifier_unlock_held: false,
        },
        RustToStageMsg::ForegroundScreenLuma { avg_luma: 0.35 },
    ];

    for evt in rust_events {
        let json = serialize_rust_msg(&evt)?;
        let back: RustToStageMsg =
            serde_json::from_str(&json).map_err(|e| format!("rust evt round-trip fail: {e}"))?;
        if back != evt {
            return Err(format!("rust evt mismatch after round-trip: {json}"));
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_stage_to_rust_messages_exact_schema() {
        assert_eq!(
            parse_stage_msg(r#"{"cmd":"stage_ready","monitorId":"MON-0"}"#).unwrap(),
            StageToRustMsg::StageReady {
                monitor_id: "MON-0".into()
            }
        );

        assert_eq!(
            parse_stage_msg(
                r#"{"cmd":"update_hit_rects","monitorId":"MON-0","rects":[{"id":"pip","x":12,"y":34,"w":84,"h":84,"interactive":true}]}"#
            )
            .unwrap(),
            StageToRustMsg::UpdateHitRects {
                monitor_id: "MON-0".into(),
                rects: vec![HitRect {
                    id: "pip".into(),
                    x: 12.0,
                    y: 34.0,
                    w: 84.0,
                    h: 84.0,
                    interactive: true,
                }],
            }
        );

        assert_eq!(
            parse_stage_msg(r#"{"cmd":"request_focus_for_input","reason":"search"}"#).unwrap(),
            StageToRustMsg::RequestFocusForInput {
                reason: FocusReason::Search
            }
        );

        assert_eq!(
            parse_stage_msg(r#"{"cmd":"restore_previous_foreground"}"#).unwrap(),
            StageToRustMsg::RestorePreviousForeground
        );

        assert_eq!(
            parse_stage_msg(
                r#"{"cmd":"jump_to_session","sessionId":"s1","client":"claude","projectPath":"/repo","pid":9001}"#
            )
            .unwrap(),
            StageToRustMsg::JumpToSession {
                session_id: "s1".into(),
                client: "claude".into(),
                project_path: "/repo".into(),
                pid: Some(9001),
                environment_id: None,
            }
        );

        assert_eq!(
            parse_stage_msg(r#"{"cmd":"set_click_through_lock","locked":true}"#).unwrap(),
            StageToRustMsg::SetClickThroughLock { locked: true }
        );

        assert_eq!(
            parse_stage_msg(r#"{"cmd":"set_hide_from_capture","hidden":false}"#).unwrap(),
            StageToRustMsg::SetHideFromCapture { hidden: false }
        );

        assert_eq!(
            parse_stage_msg(r#"{"cmd":"open_cockpit"}"#).unwrap(),
            StageToRustMsg::OpenCockpit
        );
    }

    #[test]
    fn serializes_rust_to_stage_events_with_exact_blueprint_fields() {
        let hk = serialize_rust_msg(&RustToStageMsg::HotkeyDecision {
            slot: 2,
            action: HotkeyAction::AlwaysAllow,
        })
        .unwrap();
        let v: serde_json::Value = serde_json::from_str(&hk).unwrap();
        assert_eq!(v["evt"], "hotkey_decision");
        assert_eq!(v["slot"], 2);
        assert_eq!(v["action"], "allow-always");

        let fs = serialize_rust_msg(&RustToStageMsg::FocusShieldState {
            active: true,
            reason: FocusShieldReason::Fullscreen,
        })
        .unwrap();
        let v: serde_json::Value = serde_json::from_str(&fs).unwrap();
        assert_eq!(v["evt"], "focus_shield_state");
        assert_eq!(v["active"], true);
        assert_eq!(v["reason"], "fullscreen");

        let ch = serialize_rust_msg(&RustToStageMsg::CursorHoverState {
            hovered_rect_id: None,
            modifier_unlock_held: true,
        })
        .unwrap();
        let v: serde_json::Value = serde_json::from_str(&ch).unwrap();
        assert_eq!(v["evt"], "cursor_hover_state");
        assert!(v["hoveredRectId"].is_null());
        assert_eq!(v["modifierUnlockHeld"], true);

        let luma = serialize_rust_msg(&RustToStageMsg::ForegroundScreenLuma { avg_luma: 0.78 })
            .unwrap();
        let v: serde_json::Value = serde_json::from_str(&luma).unwrap();
        assert_eq!(v["evt"], "foreground_screen_luma");
        assert_eq!(v["avgLuma"], 0.78);
    }

    #[test]
    fn validates_and_rejects_bad_hit_rects() {
        assert!(validate_hit_rects(&[HitRect {
            id: "".into(),
            x: 0.0,
            y: 0.0,
            w: 10.0,
            h: 10.0,
            interactive: true,
        }])
        .is_err());

        assert!(validate_hit_rects(&[HitRect {
            id: "zero".into(),
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 10.0,
            interactive: true,
        }])
        .is_err());

        assert!(validate_hit_rects(&[HitRect {
            id: "nan".into(),
            x: f64::NAN,
            y: 0.0,
            w: 10.0,
            h: 10.0,
            interactive: true,
        }])
        .is_err());

        assert!(selftest_ipc().is_ok());
    }
}
