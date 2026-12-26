use serde::{Deserialize, Serialize};

use crate::approvals::DecisionAction;

/// Role of a compact transparent window per monitor (replacing fullscreen WebView2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WindowRole {
    Hud,
    PetStrip,
}

/// Compact interactive hit region reported to the Tauri shell for click-through control.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HitRect {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub interactive: bool,
}

/// Reason the transparent stage requests temporary foreground input focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FocusReason {
    ReplyBox,
    Search,
}

/// Messages sent from the compact transparent WebView stage to the Tauri Rust shell.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum StageToTauriMsg {
    StageReady {
        #[serde(rename = "monitorId")]
        monitor_id: String,
        #[serde(rename = "windowRole")]
        window_role: WindowRole,
    },
    UpdateHitRects {
        #[serde(rename = "monitorId")]
        monitor_id: String,
        #[serde(rename = "windowRole")]
        window_role: WindowRole,
        rects: Vec<HitRect>,
    },
    ResizePetStrip {
        #[serde(rename = "monitorId")]
        monitor_id: String,
        #[serde(rename = "heightPx")]
        height_px: f64,
        #[serde(rename = "expandedForDrag")]
        expanded_for_drag: bool,
    },
    ResizeHud {
        #[serde(rename = "monitorId")]
        monitor_id: String,
        #[serde(rename = "widthPx")]
        width_px: f64,
        #[serde(rename = "heightPx")]
        height_px: f64,
        #[serde(default)]
        anchor: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        x: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        y: Option<f64>,
    },
    MoveHud {
        #[serde(rename = "monitorId")]
        monitor_id: String,
        #[serde(rename = "deltaX")]
        delta_x: f64,
        #[serde(rename = "deltaY")]
        delta_y: f64,
        #[serde(rename = "snapEdge", default)]
        snap_edge: bool,
        #[serde(rename = "autoOrient", default)]
        auto_orient: bool,
    },
    SetAlwaysOnTop {
        enabled: bool,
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
    },
    SetClickThroughLock {
        locked: bool,
    },
    SetHideFromCapture {
        hidden: bool,
    },
    FocusCockpitTarget {
        domain: String,
        #[serde(rename = "targetKind", default, skip_serializing_if = "Option::is_none")]
        target_kind: Option<String>,
        #[serde(rename = "targetId", default, skip_serializing_if = "Option::is_none")]
        target_id: Option<String>,
        #[serde(rename = "askId", default, skip_serializing_if = "Option::is_none")]
        ask_id: Option<String>,
    },
    NotifyActiveContext {
        #[serde(rename = "activeRoomTitle", default, skip_serializing_if = "Option::is_none")]
        active_room_title: Option<String>,
        #[serde(rename = "activeSessionId", default, skip_serializing_if = "Option::is_none")]
        active_session_id: Option<String>,
        #[serde(rename = "activePetId", default, skip_serializing_if = "Option::is_none")]
        active_pet_id: Option<String>,
    },
}

/// Reason the focus shield activated or cleared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FocusShieldReason {
    Fullscreen,
    TypingBurst,
    None,
}

/// Events pushed from the Tauri Rust shell to the compact transparent stage.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "evt", rename_all = "snake_case")]
pub enum TauriToStageMsg {
    HotkeyDecision {
        slot: u8,
        action: DecisionAction,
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
        avg_luma: f32,
    },
    HudSnapped {
        position: String,
        #[serde(rename = "suggestedMode", default, skip_serializing_if = "Option::is_none")]
        suggested_mode: Option<String>,
        x: i32,
        y: i32,
    },
    VoiceWakeTriggered {
        #[serde(rename = "petId", default, skip_serializing_if = "Option::is_none")]
        pet_id: Option<String>,
        chord: String,
    },
    CockpitFocusRequested {
        domain: String,
        #[serde(rename = "targetKind", default, skip_serializing_if = "Option::is_none")]
        target_kind: Option<String>,
        #[serde(rename = "targetId", default, skip_serializing_if = "Option::is_none")]
        target_id: Option<String>,
        #[serde(rename = "askId", default, skip_serializing_if = "Option::is_none")]
        ask_id: Option<String>,
    },
    ActiveContextChanged {
        #[serde(rename = "activeRoomTitle", default, skip_serializing_if = "Option::is_none")]
        active_room_title: Option<String>,
        #[serde(rename = "activeSessionId", default, skip_serializing_if = "Option::is_none")]
        active_session_id: Option<String>,
        #[serde(rename = "activePetId", default, skip_serializing_if = "Option::is_none")]
        active_pet_id: Option<String>,
    },
}
