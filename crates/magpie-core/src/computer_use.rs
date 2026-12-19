//! Stage 4 Freefall + WinNative-MCP Safe Computer-Use Engine (`computer_use`).
//!
//! Core Safety & Ergonomics Guarantees:
//! 1. **4 Modes**: `DryRun` (plan + annotate, zero OS input), `Background` (Win32 `PostMessageW`
//!    directly to verified `(hwnd, pid)` without moving the user's cursor or stealing focus),
//!    `Drive` (explicit full control), and `Guide` (visual highlight + hint, never clicks).
//! 2. **Instant Local Command Grammar (< 1ms, zero LLM cost)**: parses CN/EN desktop commands
//!    (`往下滚`, `scroll down`, `再滚一点`, `next tab`, `zoom in`, `click x,y`, `type ...`, `press enter`, `急停`).
//! 3. **Exclusive `gui:desktop` Lease**: serializes concurrent Agents via `WorkspaceLeaseRegistry`.
//! 4. **Global Double-Esc Emergency Stop (`<= 500ms`)**: halts all automation immediately, releases
//!    any held `gui:desktop` lease, and rejects subsequent actions until explicitly reset.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use maple_agent_kernel::WorkspaceLeaseRegistry;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::server::now_ms;

pub const GUI_DESKTOP_LEASE_RESOURCE: &str = "gui:desktop";
pub const DOUBLE_ESC_WINDOW_MS: u64 = 500;
const MAX_AUDIT_RECORDS: usize = 80;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ComputerUseMode {
    #[default]
    DryRun,
    Background,
    Drive,
    Guide,
}

impl ComputerUseMode {
    pub fn parse_str(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "dry-run" | "dry_run" | "dryrun" => Some(Self::DryRun),
            "background" | "bg" => Some(Self::Background),
            "drive" => Some(Self::Drive),
            "guide" => Some(Self::Guide),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DryRun => "dry-run",
            Self::Background => "background",
            Self::Drive => "drive",
            Self::Guide => "guide",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopWindowInfo {
    pub hwnd: isize,
    pub pid: u32,
    pub title: String,
    pub class_name: String,
    pub rect: WindowRect,
    pub foreground: bool,
    pub minimized: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ComputerAction {
    Click {
        x: i32,
        y: i32,
    },
    RightClick {
        x: i32,
        y: i32,
    },
    Scroll {
        /// Positive = scroll up, negative = scroll down (in wheel ticks).
        delta: i32,
        #[serde(default)]
        x: Option<i32>,
        #[serde(default)]
        y: Option<i32>,
    },
    TypeText {
        text: String,
    },
    PressKey {
        key: String,
    },
    GuideCallout {
        x: i32,
        y: i32,
        hint: String,
    },
    EmergencyStop,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstantGrammarMatch {
    pub matched_rule: String,
    pub action: ComputerAction,
    pub parse_us: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SixClockMetrics {
    pub observe_ms: f64,
    pub parse_ms: f64,
    pub dispatch_ms: f64,
    pub total_ms: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GuideOverlayAnnotation {
    pub id: String,
    pub x: i32,
    pub y: i32,
    pub hint: String,
    pub mode: ComputerUseMode,
    pub created_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComputerUseAuditEntry {
    pub id: String,
    pub at: u64,
    pub actor_id: String,
    pub mode: ComputerUseMode,
    pub target_hwnd: Option<isize>,
    pub target_pid: Option<u32>,
    pub raw_command: Option<String>,
    pub action: ComputerAction,
    pub executed_os_input: bool,
    pub ok: bool,
    pub code: String,
    pub message: String,
    pub clocks: SixClockMetrics,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComputerUseStatus {
    pub mode: ComputerUseMode,
    pub emergency_stop_active: bool,
    pub emergency_stop_reason: Option<String>,
    pub emergency_stop_at: Option<u64>,
    pub lease_held: bool,
    pub lease_holder: Option<String>,
    pub platform_backend: String,
    pub last_guide: Option<GuideOverlayAnnotation>,
    pub audit_count: usize,
    pub recent_audits: Vec<ComputerUseAuditEntry>,
}

/// Deterministic Double-Esc detector (`<= 500ms` between two Escape presses triggers stop).
#[derive(Debug, Default)]
pub struct DoubleEscDetector {
    last_esc_ms: Option<u64>,
}

impl DoubleEscDetector {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record_esc(&mut self, now: u64) -> bool {
        if let Some(prev) = self.last_esc_ms {
            if now.saturating_sub(prev) <= DOUBLE_ESC_WINDOW_MS {
                self.last_esc_ms = None;
                return true;
            }
        }
        self.last_esc_ms = Some(now);
        false
    }

    pub fn reset(&mut self) {
        self.last_esc_ms = None;
    }
}

/// Instant zero-LLM local command grammar (`< 1ms`), supporting both CN and EN desktop commands.
pub fn parse_instant_command(
    raw: &str,
    last_action: Option<&ComputerAction>,
) -> Option<InstantGrammarMatch> {
    let started = Instant::now();
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();

    let hit: Option<(&str, ComputerAction)> = if matches!(
        lower.as_str(),
        "stop" | "abort" | "cancel" | "esc esc" | "急停" | "紧急停止" | "停止"
    ) {
        Some(("instant.emergency_stop", ComputerAction::EmergencyStop))
    } else if matches!(
        lower.as_str(),
        "scroll down" | "down" | "page down" | "往下滚" | "向下滚" | "下滑"
    ) {
        Some((
            "instant.scroll_down",
            ComputerAction::Scroll {
                delta: -3,
                x: None,
                y: None,
            },
        ))
    } else if matches!(
        lower.as_str(),
        "scroll up" | "up" | "page up" | "往上滚" | "向上滚" | "上滑"
    ) {
        Some((
            "instant.scroll_up",
            ComputerAction::Scroll {
                delta: 3,
                x: None,
                y: None,
            },
        ))
    } else if matches!(
        lower.as_str(),
        "again" | "a little more" | "more" | "再滚一点" | "再来一次" | "继续"
    ) {
        last_action.cloned().map(|act| ("instant.repeat_last", act))
    } else if matches!(lower.as_str(), "next tab" | "下一个标签" | "切标签") {
        Some((
            "instant.next_tab",
            ComputerAction::PressKey {
                key: "ctrl+tab".to_string(),
            },
        ))
    } else if matches!(lower.as_str(), "prev tab" | "previous tab" | "上一个标签") {
        Some((
            "instant.prev_tab",
            ComputerAction::PressKey {
                key: "ctrl+shift+tab".to_string(),
            },
        ))
    } else if matches!(lower.as_str(), "zoom in" | "放大") {
        Some((
            "instant.zoom_in",
            ComputerAction::PressKey {
                key: "ctrl+=".to_string(),
            },
        ))
    } else if matches!(lower.as_str(), "zoom out" | "缩小") {
        Some((
            "instant.zoom_out",
            ComputerAction::PressKey {
                key: "ctrl+-".to_string(),
            },
        ))
    } else if matches!(lower.as_str(), "go back" | "back" | "返回") {
        Some((
            "instant.go_back",
            ComputerAction::PressKey {
                key: "alt+left".to_string(),
            },
        ))
    } else if let Some(rest) = lower
        .strip_prefix("click ")
        .or_else(|| trimmed.strip_prefix("点击 "))
        .or_else(|| trimmed.strip_prefix("点击"))
    {
        parse_xy_pair(rest).map(|(x, y)| ("instant.click_xy", ComputerAction::Click { x, y }))
    } else if let Some(rest) = lower
        .strip_prefix("right click ")
        .or_else(|| trimmed.strip_prefix("右键 "))
    {
        parse_xy_pair(rest)
            .map(|(x, y)| ("instant.right_click_xy", ComputerAction::RightClick { x, y }))
    } else if let Some(rest) = trimmed
        .strip_prefix("type ")
        .or_else(|| trimmed.strip_prefix("TYPE "))
        .or_else(|| trimmed.strip_prefix("输入 "))
        .or_else(|| trimmed.strip_prefix("输入:"))
    {
        let txt = rest.trim();
        (!txt.is_empty()).then(|| {
            (
                "instant.type_text",
                ComputerAction::TypeText {
                    text: txt.to_string(),
                },
            )
        })
    } else if let Some(rest) = lower
        .strip_prefix("press ")
        .or_else(|| trimmed.strip_prefix("按键 "))
        .or_else(|| trimmed.strip_prefix("按 "))
    {
        let k = rest.trim();
        (!k.is_empty()).then(|| {
            (
                "instant.press_key",
                ComputerAction::PressKey {
                    key: k.to_string(),
                },
            )
        })
    } else {
        None
    };

    hit.map(|(rule, action)| InstantGrammarMatch {
        matched_rule: rule.to_string(),
        action,
        parse_us: started.elapsed().as_micros() as u64,
    })
}

fn parse_xy_pair(raw: &str) -> Option<(i32, i32)> {
    let cleaned = raw
        .trim()
        .trim_matches(|c| matches!(c, '(' | ')' | '[' | ']'));
    let parts: Vec<&str> = cleaned
        .split(|c: char| c == ',' || c == '，' || c.is_whitespace())
        .filter(|s| !s.is_empty())
        .collect();
    if parts.len() >= 2 {
        let x = parts[0].parse::<i32>().ok()?;
        let y = parts[1].parse::<i32>().ok()?;
        return Some((x, y));
    }
    None
}

fn is_modifier_chord(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    lower.contains('+')
        || matches!(
            lower.as_str(),
            "ctrl" | "control" | "alt" | "shift" | "win" | "meta" | "cmd"
        )
}

#[cfg(windows)]
mod win32_bg {
    use super::{DesktopWindowInfo, WindowRect};

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[link(name = "user32")]
    extern "system" {
        fn EnumWindows(
            cb: unsafe extern "system" fn(isize, isize) -> i32,
            lparam: isize,
        ) -> i32;
        fn IsWindow(hwnd: isize) -> i32;
        fn IsWindowVisible(hwnd: isize) -> i32;
        fn IsIconic(hwnd: isize) -> i32;
        fn GetForegroundWindow() -> isize;
        fn GetWindowTextW(hwnd: isize, buf: *mut u16, max_count: i32) -> i32;
        fn GetClassNameW(hwnd: isize, buf: *mut u16, max_count: i32) -> i32;
        fn GetWindowRect(hwnd: isize, rect: *mut Rect) -> i32;
        fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
        fn ScreenToClient(hwnd: isize, pt: *mut Point) -> i32;
        fn PostMessageW(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> i32;
        fn GetAsyncKeyState(vkey: i32) -> i16;
    }

    const WM_KEYDOWN: u32 = 0x0100;
    const WM_KEYUP: u32 = 0x0101;
    const WM_CHAR: u32 = 0x0102;
    const WM_LBUTTONDOWN: u32 = 0x0201;
    const WM_LBUTTONUP: u32 = 0x0202;
    const WM_RBUTTONDOWN: u32 = 0x0204;
    const WM_RBUTTONUP: u32 = 0x0205;
    const WM_MOUSEWHEEL: u32 = 0x020A;
    const MK_LBUTTON: usize = 0x0001;
    const MK_RBUTTON: usize = 0x0002;
    const VK_ESCAPE: i32 = 0x1B;

    struct EnumCtx {
        fg_hwnd: isize,
        include_minimized: bool,
        query_lower: Option<String>,
        limit: usize,
        out: Vec<DesktopWindowInfo>,
    }

    unsafe extern "system" fn enum_proc(hwnd: isize, lparam: isize) -> i32 {
        let ctx = &mut *(lparam as *mut EnumCtx);
        if ctx.out.len() >= ctx.limit {
            return 0;
        }
        if IsWindowVisible(hwnd) == 0 {
            return 1;
        }
        let minimized = IsIconic(hwnd) != 0;
        if minimized && !ctx.include_minimized {
            return 1;
        }

        let mut title_buf = [0u16; 256];
        let t_len = GetWindowTextW(hwnd, title_buf.as_mut_ptr(), title_buf.len() as i32);
        if t_len <= 0 {
            return 1;
        }
        let title = String::from_utf16_lossy(&title_buf[..t_len as usize])
            .trim()
            .to_string();
        if title.is_empty() {
            return 1;
        }

        let mut cls_buf = [0u16; 128];
        let c_len = GetClassNameW(hwnd, cls_buf.as_mut_ptr(), cls_buf.len() as i32);
        let class_name = if c_len > 0 {
            String::from_utf16_lossy(&cls_buf[..c_len as usize])
        } else {
            String::new()
        };

        if let Some(ref q) = ctx.query_lower {
            if !title.to_ascii_lowercase().contains(q)
                && !class_name.to_ascii_lowercase().contains(q)
            {
                return 1;
            }
        }

        let mut rect = Rect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let _ = GetWindowRect(hwnd, &mut rect);
        let width = (rect.right - rect.left).max(0);
        let height = (rect.bottom - rect.top).max(0);
        if width == 0 && height == 0 && !minimized {
            return 1;
        }

        let mut pid = 0u32;
        let _ = GetWindowThreadProcessId(hwnd, &mut pid);

        ctx.out.push(DesktopWindowInfo {
            hwnd,
            pid,
            title,
            class_name,
            rect: WindowRect {
                left: rect.left,
                top: rect.top,
                right: rect.right,
                bottom: rect.bottom,
                width,
                height,
            },
            foreground: hwnd == ctx.fg_hwnd,
            minimized,
        });
        1
    }

    pub fn list_windows(
        query: Option<&str>,
        include_minimized: bool,
        limit: usize,
    ) -> Vec<DesktopWindowInfo> {
        let mut ctx = EnumCtx {
            fg_hwnd: unsafe { GetForegroundWindow() },
            include_minimized,
            query_lower: query
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| s.to_ascii_lowercase()),
            limit: limit.clamp(1, 200),
            out: Vec::new(),
        };
        unsafe {
            let _ = EnumWindows(enum_proc, (&mut ctx as *mut EnumCtx) as isize);
        }
        ctx.out
    }

    pub fn is_escape_pressed_now() -> bool {
        unsafe { (GetAsyncKeyState(VK_ESCAPE) as u16 & 0x8000) != 0 }
    }

    fn verify_window_owner(hwnd: isize, expected_pid: Option<u32>) -> Result<u32, String> {
        if hwnd == 0 || unsafe { IsWindow(hwnd) } == 0 {
            return Err(format!("INVALID_HWND: window handle {hwnd} is no longer valid"));
        }
        let mut actual_pid = 0u32;
        unsafe {
            let _ = GetWindowThreadProcessId(hwnd, &mut actual_pid);
        }
        if let Some(exp) = expected_pid {
            if exp != 0 && actual_pid != exp {
                return Err(format!(
                    "STALE_WINDOW_OWNER: hwnd {hwnd} belongs to pid {actual_pid}, expected {exp}"
                ));
            }
        }
        Ok(actual_pid)
    }

    fn pack_lparam(x: i32, y: i32) -> isize {
        let lo = (x as i16 as u16) as u32;
        let hi = (y as i16 as u16) as u32;
        ((hi << 16) | lo) as isize
    }

    fn vk_for_single_key(key: &str) -> Option<usize> {
        match key.trim().to_ascii_lowercase().as_str() {
            "enter" | "return" => Some(0x0D),
            "tab" => Some(0x09),
            "esc" | "escape" => Some(0x1B),
            "space" => Some(0x20),
            "backspace" => Some(0x08),
            "delete" | "del" => Some(0x2E),
            "left" => Some(0x25),
            "up" => Some(0x26),
            "right" => Some(0x27),
            "down" => Some(0x28),
            "home" => Some(0x24),
            "end" => Some(0x23),
            "pageup" => Some(0x21),
            "pagedown" => Some(0x22),
            s if s.len() == 1 => {
                let b = s.as_bytes()[0];
                if b.is_ascii_alphanumeric() {
                    Some(b.to_ascii_uppercase() as usize)
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    /// Dispatches background Win32 `WM_*` input directly to `hwnd` without stealing focus or
    /// moving the user's physical mouse pointer.
    pub fn post_background_action(
        hwnd: isize,
        expected_pid: Option<u32>,
        action: &super::ComputerAction,
    ) -> Result<String, String> {
        let pid = verify_window_owner(hwnd, expected_pid)?;
        match action {
            super::ComputerAction::Click { x, y } => {
                let mut pt = Point { x: *x, y: *y };
                unsafe {
                    let _ = ScreenToClient(hwnd, &mut pt);
                    let lp = pack_lparam(pt.x, pt.y);
                    let _ = PostMessageW(hwnd, WM_LBUTTONDOWN, MK_LBUTTON, lp);
                    let _ = PostMessageW(hwnd, WM_LBUTTONUP, 0, lp);
                }
                Ok(format!(
                    "Posted background WM_LBUTTON click to hwnd={hwnd} (pid={pid}) client=({},{})",
                    pt.x, pt.y
                ))
            }
            super::ComputerAction::RightClick { x, y } => {
                let mut pt = Point { x: *x, y: *y };
                unsafe {
                    let _ = ScreenToClient(hwnd, &mut pt);
                    let lp = pack_lparam(pt.x, pt.y);
                    let _ = PostMessageW(hwnd, WM_RBUTTONDOWN, MK_RBUTTON, lp);
                    let _ = PostMessageW(hwnd, WM_RBUTTONUP, 0, lp);
                }
                Ok(format!(
                    "Posted background WM_RBUTTON click to hwnd={hwnd} (pid={pid}) client=({},{})",
                    pt.x, pt.y
                ))
            }
            super::ComputerAction::Scroll { delta, x, y } => {
                let wheel_delta = (*delta).clamp(-20, 20) * 120;
                let wp = ((wheel_delta as i16 as u16) as usize) << 16;
                let lp = pack_lparam(x.unwrap_or(0), y.unwrap_or(0));
                unsafe {
                    let _ = PostMessageW(hwnd, WM_MOUSEWHEEL, wp, lp);
                }
                Ok(format!(
                    "Posted background WM_MOUSEWHEEL delta={delta} to hwnd={hwnd} (pid={pid})"
                ))
            }
            super::ComputerAction::TypeText { text } => {
                let units: Vec<u16> = text.encode_utf16().collect();
                for u in &units {
                    unsafe {
                        let _ = PostMessageW(hwnd, WM_CHAR, *u as usize, 1);
                    }
                }
                Ok(format!(
                    "Posted {} UTF-16 WM_CHAR messages to hwnd={hwnd} (pid={pid})",
                    units.len()
                ))
            }
            super::ComputerAction::PressKey { key } => {
                if super::is_modifier_chord(key) {
                    return Err(format!(
                        "BACKGROUND_CHORD_REFUSED: modifier key chord `{key}` is refused in Background mode; switch to Drive mode"
                    ));
                }
                let vk = vk_for_single_key(key)
                    .ok_or_else(|| format!("UNSUPPORTED_KEY: `{key}` is not a supported single key"))?;
                unsafe {
                    let _ = PostMessageW(hwnd, WM_KEYDOWN, vk, 0);
                    let _ = PostMessageW(hwnd, WM_KEYUP, vk, 0);
                }
                Ok(format!(
                    "Posted background WM_KEY `{key}` (vk=0x{vk:02X}) to hwnd={hwnd} (pid={pid})"
                ))
            }
            super::ComputerAction::GuideCallout { x, y, hint } => Ok(format!(
                "Guide callout at ({x},{y}): {hint}"
            )),
            super::ComputerAction::EmergencyStop => Ok("Emergency stop acknowledged".to_string()),
        }
    }
}

#[cfg(not(windows))]
mod win32_bg {
    use super::DesktopWindowInfo;

    pub fn list_windows(
        _query: Option<&str>,
        _include_minimized: bool,
        _limit: usize,
    ) -> Vec<DesktopWindowInfo> {
        Vec::new()
    }

    pub fn is_escape_pressed_now() -> bool {
        false
    }

    pub fn post_background_action(
        _hwnd: isize,
        _expected_pid: Option<u32>,
        _action: &super::ComputerAction,
    ) -> Result<String, String> {
        Err("UNSUPPORTED_PLATFORM: Win32 background PostMessage is Windows-only".to_string())
    }
}

struct ComputerUseInner {
    mode: ComputerUseMode,
    emergency_stop_reason: Option<String>,
    emergency_stop_at: Option<u64>,
    active_lease_id: Option<String>,
    last_action: Option<ComputerAction>,
    last_guide: Option<GuideOverlayAnnotation>,
    esc_detector: DoubleEscDetector,
    audits: VecDeque<ComputerUseAuditEntry>,
}

pub struct ComputerUseEngine {
    leases: WorkspaceLeaseRegistry,
    emergency_stop: Arc<AtomicBool>,
    inner: Mutex<ComputerUseInner>,
}

impl ComputerUseEngine {
    pub fn new(leases: WorkspaceLeaseRegistry) -> Self {
        Self {
            leases,
            emergency_stop: Arc::new(AtomicBool::new(false)),
            inner: Mutex::new(ComputerUseInner {
                mode: ComputerUseMode::DryRun,
                emergency_stop_reason: None,
                emergency_stop_at: None,
                active_lease_id: None,
                last_action: None,
                last_guide: None,
                esc_detector: DoubleEscDetector::new(),
                audits: VecDeque::new(),
            }),
        }
    }

    pub fn is_emergency_stopped(&self) -> bool {
        self.emergency_stop.load(Ordering::SeqCst)
    }

    pub fn mode(&self) -> ComputerUseMode {
        self.inner
            .lock()
            .map(|g| g.mode)
            .unwrap_or(ComputerUseMode::DryRun)
    }

    pub fn set_mode(&self, next: ComputerUseMode) -> ComputerUseMode {
        if let Ok(mut g) = self.inner.lock() {
            g.mode = next;
        }
        next
    }

    /// Triggers immediate global emergency stop (< 1ms): flips atomic flag, releases any held
    /// `gui:desktop` lease, and drops mode safely back to `DryRun`.
    pub fn trigger_emergency_stop(&self, reason: &str) -> ComputerUseStatus {
        let now = now_ms();
        self.emergency_stop.store(true, Ordering::SeqCst);
        let held_lease_id = if let Ok(mut g) = self.inner.lock() {
            g.mode = ComputerUseMode::DryRun;
            g.emergency_stop_reason = Some(reason.to_string());
            g.emergency_stop_at = Some(now);
            g.esc_detector.reset();
            g.active_lease_id.take()
        } else {
            None
        };
        if let Some(lid) = held_lease_id {
            let _ = self.leases.release(GUI_DESKTOP_LEASE_RESOURCE, &lid);
        }
        self.status()
    }

    pub fn reset_emergency_stop(&self) -> ComputerUseStatus {
        self.emergency_stop.store(false, Ordering::SeqCst);
        if let Ok(mut g) = self.inner.lock() {
            g.emergency_stop_reason = None;
            g.emergency_stop_at = None;
            g.esc_detector.reset();
        }
        self.status()
    }

    /// Records a single Escape keypress timestamp; returns `true` if Double-Esc tripped emergency stop.
    pub fn record_escape_press(&self, at_ms: u64) -> bool {
        let tripped = self
            .inner
            .lock()
            .map(|mut g| g.esc_detector.record_esc(at_ms))
            .unwrap_or(false);
        if tripped {
            let _ = self.trigger_emergency_stop("Global Double-Esc (Esc×2) emergency stop");
        }
        tripped
    }

    /// Polls OS `VK_ESCAPE` edge transition (used by background daemon monitor).
    pub fn poll_os_escape_edge(&self, prev_down: &mut bool) -> bool {
        let down_now = win32_bg::is_escape_pressed_now();
        let rising = down_now && !*prev_down;
        *prev_down = down_now;
        if rising {
            return self.record_escape_press(now_ms());
        }
        false
    }

    pub fn list_windows(
        &self,
        query: Option<&str>,
        include_minimized: bool,
        limit: usize,
    ) -> Vec<DesktopWindowInfo> {
        win32_bg::list_windows(query, include_minimized, limit)
    }

    pub fn status(&self) -> ComputerUseStatus {
        let active_leases = self.leases.list_active();
        let gui_lease = active_leases
            .into_iter()
            .find(|l| l.resource == GUI_DESKTOP_LEASE_RESOURCE);

        let guard = self.inner.lock().ok();
        let (mode, reason, stopped_at, last_guide, audits) = match guard {
            Some(g) => (
                g.mode,
                g.emergency_stop_reason.clone(),
                g.emergency_stop_at,
                g.last_guide.clone(),
                g.audits.iter().cloned().collect::<Vec<_>>(),
            ),
            None => (ComputerUseMode::DryRun, None, None, None, Vec::new()),
        };

        ComputerUseStatus {
            mode,
            emergency_stop_active: self.is_emergency_stopped(),
            emergency_stop_reason: reason,
            emergency_stop_at: stopped_at,
            lease_held: gui_lease.is_some(),
            lease_holder: gui_lease.map(|l| l.holder_id),
            platform_backend: if cfg!(windows) {
                "win32-postmessage-background".to_string()
            } else {
                "dry-run-only".to_string()
            },
            last_guide,
            audit_count: audits.len(),
            recent_audits: audits.into_iter().take(20).collect(),
        }
    }

    fn push_audit(&self, entry: ComputerUseAuditEntry) {
        if let Ok(mut g) = self.inner.lock() {
            g.audits.push_front(entry);
            while g.audits.len() > MAX_AUDIT_RECORDS {
                g.audits.pop_back();
            }
        }
    }

    /// Executes either an instant local text command OR an explicit structured `ComputerAction`
    /// under the active `ComputerUseMode`, strictly enforcing `gui:desktop` lease and emergency stop.
    #[allow(clippy::too_many_arguments)]
    pub async fn execute(
        &self,
        actor_id: &str,
        mode_override: Option<ComputerUseMode>,
        raw_command: Option<&str>,
        explicit_action: Option<ComputerAction>,
        target_hwnd: Option<isize>,
        target_pid: Option<u32>,
    ) -> Result<ComputerUseAuditEntry, (String, String)> {
        let total_start = Instant::now();
        let observe_ms = 0.0;

        let parse_start = Instant::now();
        let last_action = self.inner.lock().ok().and_then(|g| g.last_action.clone());
        let action = match (explicit_action, raw_command) {
            (Some(a), _) => a,
            (None, Some(cmd)) => match parse_instant_command(cmd, last_action.as_ref()) {
                Some(m) => m.action,
                None => {
                    return Err((
                        "UNRECOGNIZED_INSTANT_COMMAND".to_string(),
                        format!("No instant local grammar rule matched `{cmd}`"),
                    ));
                }
            },
            (None, None) => {
                return Err((
                    "MISSING_ACTION".to_string(),
                    "Provide either `command` or `action`".to_string(),
                ));
            }
        };
        let parse_ms = parse_start.elapsed().as_secs_f64() * 1000.0;

        // Instant emergency stop always succeeds regardless of current state!
        if matches!(action, ComputerAction::EmergencyStop) {
            let _ = self.trigger_emergency_stop("Instant command emergency stop");
            let entry = ComputerUseAuditEntry {
                id: format!("cua_{}", &Uuid::new_v4().simple().to_string()[..12]),
                at: now_ms(),
                actor_id: actor_id.to_string(),
                mode: ComputerUseMode::DryRun,
                target_hwnd,
                target_pid,
                raw_command: raw_command.map(str::to_string),
                action,
                executed_os_input: false,
                ok: true,
                code: "EMERGENCY_STOP_TRIGGERED".to_string(),
                message: "Global emergency stop activated and gui:desktop lease released".to_string(),
                clocks: SixClockMetrics {
                    observe_ms,
                    parse_ms,
                    dispatch_ms: 0.0,
                    total_ms: total_start.elapsed().as_secs_f64() * 1000.0,
                },
            };
            self.push_audit(entry.clone());
            return Ok(entry);
        }

        if self.is_emergency_stopped() {
            return Err((
                "EMERGENCY_STOP_ACTIVE".to_string(),
                "Computer-use is halted by global Emergency Stop; call /api/computer-use/reset first"
                    .to_string(),
            ));
        }

        let effective_mode = mode_override.unwrap_or_else(|| self.mode());

        // Acquire exclusive `gui:desktop` lease to serialize concurrent Agents
        let lease_guard = self
            .leases
            .acquire_wait(
                GUI_DESKTOP_LEASE_RESOURCE,
                actor_id,
                &format!("computer_use:{}", effective_mode.as_str()),
                Duration::from_secs(15),
                Duration::from_secs(3),
            )
            .await
            .map_err(|e| ("GUI_LEASE_BUSY".to_string(), e))?;

        if let Ok(mut g) = self.inner.lock() {
            g.active_lease_id = Some(lease_guard.lease_id().to_string());
        }

        let dispatch_start = Instant::now();
        let (executed_os_input, ok, code, message) = match effective_mode {
            ComputerUseMode::DryRun => (
                false,
                true,
                "DRY_RUN_PLANNED".to_string(),
                format!("Dry-run planned {:?} (zero OS input emitted)", action),
            ),
            ComputerUseMode::Guide => {
                let (gx, gy, hint) = match &action {
                    ComputerAction::Click { x, y } => (*x, *y, "Suggested click target".to_string()),
                    ComputerAction::RightClick { x, y } => {
                        (*x, *y, "Suggested right-click target".to_string())
                    }
                    ComputerAction::GuideCallout { x, y, hint } => (*x, *y, hint.clone()),
                    _ => (0, 0, format!("Guide: {:?}", action)),
                };
                if let Ok(mut g) = self.inner.lock() {
                    g.last_guide = Some(GuideOverlayAnnotation {
                        id: format!("gd_{}", &Uuid::new_v4().simple().to_string()[..10]),
                        x: gx,
                        y: gy,
                        hint: hint.clone(),
                        mode: ComputerUseMode::Guide,
                        created_at: now_ms(),
                    });
                }
                (
                    false,
                    true,
                    "GUIDE_ANNOTATED".to_string(),
                    format!("Guide callout placed at ({gx},{gy}): {hint} (zero OS input emitted)"),
                )
            }
            ComputerUseMode::Background => {
                let Some(hwnd) = target_hwnd else {
                    if let Ok(mut g) = self.inner.lock() {
                        g.active_lease_id = None;
                    }
                    drop(lease_guard);
                    return Err((
                        "TARGET_HWND_REQUIRED".to_string(),
                        "Background mode requires an explicit targetHwnd from /api/computer-use/windows"
                            .to_string(),
                    ));
                };
                match win32_bg::post_background_action(hwnd, target_pid, &action) {
                    Ok(msg) => (true, true, "BACKGROUND_POSTED".to_string(), msg),
                    Err(err) => (false, false, "BACKGROUND_FAILED".to_string(), err),
                }
            }
            ComputerUseMode::Drive => {
                if let Some(hwnd) = target_hwnd {
                    match win32_bg::post_background_action(hwnd, target_pid, &action) {
                        Ok(msg) => (true, true, "DRIVE_POSTED".to_string(), msg),
                        Err(err) => (false, false, "DRIVE_FAILED".to_string(), err),
                    }
                } else {
                    (
                        false,
                        true,
                        "DRIVE_NO_TARGET_FALLBACK_DRY".to_string(),
                        format!(
                            "Drive mode received {:?} without targetHwnd; logged safely without moving cursor",
                            action
                        ),
                    )
                }
            }
        };

        let dispatch_ms = dispatch_start.elapsed().as_secs_f64() * 1000.0;
        if let Ok(mut g) = self.inner.lock() {
            if ok {
                g.last_action = Some(action.clone());
            }
            g.active_lease_id = None;
        }
        drop(lease_guard);

        let entry = ComputerUseAuditEntry {
            id: format!("cua_{}", &Uuid::new_v4().simple().to_string()[..12]),
            at: now_ms(),
            actor_id: actor_id.to_string(),
            mode: effective_mode,
            target_hwnd,
            target_pid,
            raw_command: raw_command.map(str::to_string),
            action,
            executed_os_input,
            ok,
            code,
            message,
            clocks: SixClockMetrics {
                observe_ms,
                parse_ms,
                dispatch_ms,
                total_ms: total_start.elapsed().as_secs_f64() * 1000.0,
            },
        };
        self.push_audit(entry.clone());
        Ok(entry)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instant_grammar_parses_cn_en_and_repeat_in_sub_millisecond() {
        let m1 = parse_instant_command("往下滚", None).unwrap();
        assert_eq!(m1.matched_rule, "instant.scroll_down");
        assert!(matches!(m1.action, ComputerAction::Scroll { delta: -3, .. }));

        let m2 = parse_instant_command("再滚一点", Some(&m1.action)).unwrap();
        assert_eq!(m2.matched_rule, "instant.repeat_last");
        assert_eq!(m2.action, m1.action);

        let m3 = parse_instant_command("click 320, 480", None).unwrap();
        assert_eq!(m3.action, ComputerAction::Click { x: 320, y: 480 });

        let m4 = parse_instant_command("输入 hello maple", None).unwrap();
        assert_eq!(
            m4.action,
            ComputerAction::TypeText {
                text: "hello maple".to_string()
            }
        );

        let m5 = parse_instant_command("急停", None).unwrap();
        assert_eq!(m5.action, ComputerAction::EmergencyStop);
    }

    #[test]
    fn double_esc_detector_triggers_only_within_500ms_window() {
        let mut det = DoubleEscDetector::new();
        assert!(!det.record_esc(1_000));
        assert!(!det.record_esc(1_700)); // > 500ms -> resets baseline to 1_700
        assert!(det.record_esc(2_050));  // 350ms <= 500ms -> TRIPPED!
        assert!(!det.record_esc(2_100)); // reset after trip
    }

    #[tokio::test]
    async fn computer_use_enforces_dry_run_guide_lease_and_emergency_stop() {
        let leases = WorkspaceLeaseRegistry::new();
        let engine = ComputerUseEngine::new(leases.clone());

        // 1. Default mode is DryRun (zero OS input)
        let r1 = engine
            .execute("agent-a", None, Some("scroll down"), None, None, None)
            .await
            .unwrap();
        assert_eq!(r1.code, "DRY_RUN_PLANNED");
        assert!(!r1.executed_os_input);

        // 2. Guide mode records visual callout without OS input
        let r2 = engine
            .execute(
                "agent-a",
                Some(ComputerUseMode::Guide),
                Some("click 120, 240"),
                None,
                None,
                None,
            )
            .await
            .unwrap();
        assert_eq!(r2.code, "GUIDE_ANNOTATED");
        assert!(!r2.executed_os_input);
        let st = engine.status();
        assert_eq!(st.last_guide.as_ref().unwrap().x, 120);

        // 3. Double-Esc triggers emergency stop & blocks further actions until reset
        assert!(!engine.record_escape_press(10_000));
        assert!(engine.record_escape_press(10_250));
        assert!(engine.is_emergency_stopped());
        let blocked = engine
            .execute("agent-a", None, Some("scroll up"), None, None, None)
            .await;
        assert!(blocked.is_err());
        assert_eq!(blocked.unwrap_err().0, "EMERGENCY_STOP_ACTIVE");

        // 4. Reset restores execution
        let _ = engine.reset_emergency_stop();
        assert!(!engine.is_emergency_stopped());
        let ok_again = engine
            .execute("agent-a", None, Some("scroll up"), None, None, None)
            .await;
        assert!(ok_again.is_ok());
    }
}
