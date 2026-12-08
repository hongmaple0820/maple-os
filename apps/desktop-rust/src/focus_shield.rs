use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::ipc::{FocusShieldReason, HotkeyAction, RustToStageMsg};

pub const DEFAULT_BURST_WINDOW: Duration = Duration::from_secs(15);
pub const DEFAULT_QUIET_RECOVERY: Duration = Duration::from_secs(8);
pub const DEFAULT_WPM_THRESHOLD: f64 = 60.0;
pub const DEFAULT_MIN_BURST_KEYSTROKES: usize = 15;
pub const MAX_KEYSTROKE_HISTORY: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FocusShieldConfig {
    pub burst_window: Duration,
    pub quiet_recovery: Duration,
    pub wpm_threshold: f64,
    pub min_burst_keystrokes: usize,
}

impl Default for FocusShieldConfig {
    fn default() -> Self {
        Self {
            burst_window: DEFAULT_BURST_WINDOW,
            quiet_recovery: DEFAULT_QUIET_RECOVERY,
            wpm_threshold: DEFAULT_WPM_THRESHOLD,
            min_burst_keystrokes: DEFAULT_MIN_BURST_KEYSTROKES,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FocusShieldStatus {
    pub active: bool,
    pub reason: FocusShieldReason,
}

impl FocusShieldStatus {
    pub fn to_rust_msg(self) -> RustToStageMsg {
        RustToStageMsg::FocusShieldState {
            active: self.active,
            reason: self.reason,
        }
    }
}

/// Estimates WPM assuming 5 keystrokes per word.
pub fn estimate_wpm(keystrokes: usize, window: Duration) -> f64 {
    let secs = window.as_secs_f64();
    if secs <= 0.0 || keystrokes == 0 {
        return 0.0;
    }
    (keystrokes as f64 / 5.0) / (secs / 60.0)
}

/// Focus Shield state machine: detects fullscreen apps and >60 WPM typing bursts
/// with an 8-second quiet recovery backoff.
#[derive(Debug, Clone)]
pub struct FocusShieldStateMachine {
    config: FocusShieldConfig,
    fullscreen_active: bool,
    keystrokes: VecDeque<Instant>,
    last_burst_at: Option<Instant>,
    status: FocusShieldStatus,
}

impl Default for FocusShieldStateMachine {
    fn default() -> Self {
        Self::new(FocusShieldConfig::default())
    }
}

impl FocusShieldStateMachine {
    pub fn new(config: FocusShieldConfig) -> Self {
        Self {
            config,
            fullscreen_active: false,
            keystrokes: VecDeque::with_capacity(MAX_KEYSTROKE_HISTORY),
            last_burst_at: None,
            status: FocusShieldStatus {
                active: false,
                reason: FocusShieldReason::None,
            },
        }
    }

    #[allow(dead_code)]
    pub fn status(&self) -> FocusShieldStatus {
        self.status
    }

    pub fn set_fullscreen(&mut self, active: bool) {
        self.fullscreen_active = active;
    }

    pub fn record_keystroke(&mut self, now: Instant) {
        self.prune_old(now);
        if self.keystrokes.len() >= MAX_KEYSTROKE_HISTORY {
            self.keystrokes.pop_front();
        }
        self.keystrokes.push_back(now);
    }

    #[allow(dead_code)]
    pub fn record_keystrokes(&mut self, count: usize, now: Instant) {
        for _ in 0..count.min(MAX_KEYSTROKE_HISTORY) {
            self.record_keystroke(now);
        }
    }

    fn prune_old(&mut self, now: Instant) {
        while let Some(&front) = self.keystrokes.front() {
            if now.saturating_duration_since(front) > self.config.burst_window {
                self.keystrokes.pop_front();
            } else {
                break;
            }
        }
    }

    pub fn current_wpm(&mut self, now: Instant) -> f64 {
        self.prune_old(now);
        if self.keystrokes.len() < self.config.min_burst_keystrokes {
            return 0.0;
        }
        let Some(&oldest) = self.keystrokes.front() else {
            return 0.0;
        };
        let elapsed = now
            .saturating_duration_since(oldest)
            .max(Duration::from_secs(2))
            .min(self.config.burst_window);
        estimate_wpm(self.keystrokes.len(), elapsed)
    }

    /// Evaluates the current shield state and returns `Some(new_status)` on transition.
    pub fn evaluate(&mut self, now: Instant) -> Option<FocusShieldStatus> {
        let wpm = self.current_wpm(now);
        if wpm > self.config.wpm_threshold {
            self.last_burst_at = Some(now);
        }

        let in_burst_or_backoff = self
            .last_burst_at
            .map(|t| now.saturating_duration_since(t) < self.config.quiet_recovery)
            .unwrap_or(false);

        let next = if self.fullscreen_active {
            FocusShieldStatus {
                active: true,
                reason: FocusShieldReason::Fullscreen,
            }
        } else if in_burst_or_backoff {
            FocusShieldStatus {
                active: true,
                reason: FocusShieldReason::TypingBurst,
            }
        } else {
            self.last_burst_at = None;
            FocusShieldStatus {
                active: false,
                reason: FocusShieldReason::None,
            }
        };

        if next != self.status {
            self.status = next;
            Some(next)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HotkeyDecision {
    pub slot: u8,
    pub action: HotkeyAction,
}

impl HotkeyDecision {
    pub fn to_rust_msg(self) -> RustToStageMsg {
        RustToStageMsg::HotkeyDecision {
            slot: self.slot,
            action: self.action,
        }
    }
}

/// Maps `Alt+1..9`, `Alt+Shift+1..9`, and `Alt+Ctrl+1..9` to `HotkeyDecision`.
pub struct HotkeySlotMapper;

impl HotkeySlotMapper {
    pub fn map_hotkey(alt: bool, shift: bool, ctrl: bool, slot: u8) -> Option<HotkeyDecision> {
        if !alt || !(1..=9).contains(&slot) {
            return None;
        }
        let action = match (shift, ctrl) {
            (false, false) => HotkeyAction::AllowOnce,
            (true, false) => HotkeyAction::AlwaysAllow,
            (false, true) => HotkeyAction::Deny,
            (true, true) => return None,
        };
        Some(HotkeyDecision { slot, action })
    }
}

/// Returns `true` when the OS reports an exclusive fullscreen or presentation app active.
#[cfg(windows)]
pub fn fullscreen_app_active() -> bool {
    #[link(name = "shell32")]
    extern "system" {
        fn SHQueryUserNotificationState(state: *mut i32) -> i32;
    }
    let mut state: i32 = 0;
    let hr = unsafe { SHQueryUserNotificationState(&mut state) };
    hr == 0 && matches!(state, 3 | 4)
}

#[cfg(not(windows))]
pub fn fullscreen_app_active() -> bool {
    false
}

/// Returns milliseconds since the last OS keyboard/mouse input event via `GetLastInputInfo`.
#[cfg(windows)]
pub fn last_input_idle_ms() -> Option<u64> {
    #[repr(C)]
    struct LASTINPUTINFO {
        cb_size: u32,
        dw_time: u32,
    }
    #[link(name = "user32")]
    extern "system" {
        fn GetLastInputInfo(plii: *mut LASTINPUTINFO) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetTickCount() -> u32;
    }
    let mut info = LASTINPUTINFO {
        cb_size: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dw_time: 0,
    };
    if unsafe { GetLastInputInfo(&mut info) } == 0 {
        return None;
    }
    let now = unsafe { GetTickCount() };
    Some(now.wrapping_sub(info.dw_time) as u64)
}

#[cfg(not(windows))]
pub fn last_input_idle_ms() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fullscreen_activates_and_recovers() {
        let mut fs = FocusShieldStateMachine::default();
        let t0 = Instant::now();
        assert!(fs.evaluate(t0).is_none());

        fs.set_fullscreen(true);
        let s1 = fs.evaluate(t0 + Duration::from_millis(50)).unwrap();
        assert!(s1.active);
        assert_eq!(s1.reason, FocusShieldReason::Fullscreen);

        fs.set_fullscreen(false);
        let s2 = fs.evaluate(t0 + Duration::from_millis(100)).unwrap();
        assert!(!s2.active);
        assert_eq!(s2.reason, FocusShieldReason::None);
    }

    #[test]
    fn typing_burst_above_60_wpm_activates_and_waits_8s_quiet_recovery() {
        let mut fs = FocusShieldStateMachine::default();
        let t0 = Instant::now();

        // Simulate 20 keystrokes over 3 seconds -> 80 WPM (> 60 WPM)
        for i in 0..20 {
            fs.record_keystroke(t0 + Duration::from_millis(i * 150));
        }

        let burst_time = t0 + Duration::from_secs(3);
        assert!(fs.current_wpm(burst_time) > 60.0);
        let entered = fs.evaluate(burst_time).unwrap();
        assert!(entered.active);
        assert_eq!(entered.reason, FocusShieldReason::TypingBurst);

        // At +5s quiet (< 8s) -> still shielded
        assert!(fs.evaluate(burst_time + Duration::from_secs(5)).is_none());
        assert!(fs.status().active);

        // At +8s quiet -> recovers to none
        let recovered = fs.evaluate(burst_time + Duration::from_secs(8)).unwrap();
        assert!(!recovered.active);
        assert_eq!(recovered.reason, FocusShieldReason::None);
    }

    #[test]
    fn slow_typing_never_triggers_burst() {
        let mut fs = FocusShieldStateMachine::default();
        let t0 = Instant::now();
        // 15 keys over 15s -> 12 WPM
        for i in 0..15 {
            fs.record_keystroke(t0 + Duration::from_secs(i));
        }
        let end = t0 + Duration::from_secs(15);
        assert!(fs.current_wpm(end) < 60.0);
        assert!(fs.evaluate(end).is_none());
        assert!(!fs.status().active);
    }

    #[test]
    fn hotkey_slot_mapper_covers_all_combinations() {
        for slot in 1..=9 {
            let allow_once = HotkeySlotMapper::map_hotkey(true, false, false, slot).unwrap();
            assert_eq!(allow_once.slot, slot);
            assert_eq!(allow_once.action, HotkeyAction::AllowOnce);

            let always_allow = HotkeySlotMapper::map_hotkey(true, true, false, slot).unwrap();
            assert_eq!(always_allow.slot, slot);
            assert_eq!(always_allow.action, HotkeyAction::AlwaysAllow);

            let deny = HotkeySlotMapper::map_hotkey(true, false, true, slot).unwrap();
            assert_eq!(deny.slot, slot);
            assert_eq!(deny.action, HotkeyAction::Deny);
        }

        assert!(HotkeySlotMapper::map_hotkey(false, false, false, 1).is_none());
        assert!(HotkeySlotMapper::map_hotkey(true, false, false, 0).is_none());
        assert!(HotkeySlotMapper::map_hotkey(true, false, false, 10).is_none());
        assert!(HotkeySlotMapper::map_hotkey(true, true, true, 1).is_none());
    }
}
