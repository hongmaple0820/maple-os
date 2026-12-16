#[cfg(not(windows))]
use std::collections::HashSet;

use magpie_contracts::settings::HotkeySettings;

/// Low-conflict hotkey registration plan enforcing non-hijack rules (`Alt+1..9` forbidden).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotkeyPlan {
    pub active: bool,
    pub chord: String,
    pub slots: Vec<String>,
    pub leader: Option<String>,
    pub voice_wake: Option<String>,
    pub rejected_reason: Option<String>,
}

pub fn is_safe_chord(chord: &str) -> bool {
    let norm = chord
        .split('+')
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    // Must require at least two modifiers (e.g. Ctrl+Alt+Shift or Ctrl+Shift) so Alt+1..9 is never hijacked
    let mod_count = norm
        .iter()
        .filter(|m| matches!(m.as_str(), "ctrl" | "control" | "alt" | "shift" | "win" | "super"))
        .count();
    mod_count >= 2
}

/// Parses chord string (e.g. `"Ctrl+Alt+Shift"`) into Win32 `MOD_* | MOD_NOREPEAT` flags.
/// Returns `None` if fewer than 2 modifiers are present (guarding against `Alt+1..9` hijack).
pub fn parse_win32_modifiers(chord: &str) -> Option<u32> {
    const MOD_ALT: u32 = 0x0001;
    const MOD_CONTROL: u32 = 0x0002;
    const MOD_SHIFT: u32 = 0x0004;
    const MOD_WIN: u32 = 0x0008;
    const MOD_NOREPEAT: u32 = 0x4000;

    if !is_safe_chord(chord) {
        return None;
    }

    let mut flags = 0_u32;
    for part in chord.split('+') {
        match part.trim().to_ascii_lowercase().as_str() {
            "alt" => flags |= MOD_ALT,
            "ctrl" | "control" => flags |= MOD_CONTROL,
            "shift" => flags |= MOD_SHIFT,
            "win" | "super" => flags |= MOD_WIN,
            _ => {}
        }
    }
    if flags == 0 {
        return None;
    }
    Some(flags | MOD_NOREPEAT)
}

pub fn compute_hotkey_plan(settings: &HotkeySettings, pending_ask_count: usize) -> HotkeyPlan {
    if !settings.enabled {
        return HotkeyPlan {
            active: false,
            chord: settings.chord.clone(),
            slots: Vec::new(),
            leader: None,
            voice_wake: None,
            rejected_reason: None,
        };
    }

    let safe_voice_wake = (!settings.voice_wake.trim().is_empty()
        && is_safe_chord(&settings.voice_wake))
    .then(|| settings.voice_wake.trim().to_string());

    if !is_safe_chord(&settings.chord) {
        return HotkeyPlan {
            active: false,
            chord: settings.chord.clone(),
            slots: Vec::new(),
            leader: None,
            voice_wake: safe_voice_wake,
            rejected_reason: Some(
                "Unsafe single-modifier hotkey chord rejected (e.g. Alt+1..9)".to_string(),
            ),
        };
    }

    if settings.only_when_pending && pending_ask_count == 0 {
        return HotkeyPlan {
            active: false,
            chord: settings.chord.clone(),
            slots: Vec::new(),
            leader: Some(settings.leader.clone()),
            voice_wake: safe_voice_wake,
            rejected_reason: None,
        };
    }

    let slot_count = pending_ask_count.clamp(1, 9);
    let slots = (1..=slot_count)
        .map(|n| format!("{}+{n}", settings.chord))
        .collect();
    HotkeyPlan {
        active: true,
        chord: settings.chord.clone(),
        slots,
        leader: Some(settings.leader.clone()),
        voice_wake: safe_voice_wake,
        rejected_reason: None,
    }
}

#[cfg(windows)]
mod win32_hotkeys {
    use super::parse_win32_modifiers;
    use std::collections::HashSet;

    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    struct Msg {
        hwnd: isize,
        message: u32,
        w_param: usize,
        l_param: isize,
        time: u32,
        pt: Point,
    }

    #[link(name = "user32")]
    extern "system" {
        fn RegisterHotKey(hwnd: isize, id: i32, modifiers: u32, vk: u32) -> i32;
        fn UnregisterHotKey(hwnd: isize, id: i32) -> i32;
        fn PeekMessageW(
            msg: *mut Msg,
            hwnd: isize,
            msg_filter_min: u32,
            msg_filter_max: u32,
            remove_msg: u32,
        ) -> i32;
    }

    const WM_HOTKEY: u32 = 0x0312;
    const PM_REMOVE: u32 = 0x0001;
    pub const LEADER_HOTKEY_ID: i32 = 100;
    pub const VOICE_WAKE_HOTKEY_ID: i32 = 101;

    fn parse_trailing_vk(chord: &str, fallback: u32) -> u32 {
        let Some(last) = chord.split('+').next_back().map(str::trim) else {
            return fallback;
        };
        if last.eq_ignore_ascii_case("space") {
            return 0x20;
        }
        last.bytes()
            .next()
            .map(|b| b.to_ascii_uppercase() as u32)
            .unwrap_or(fallback)
    }

    /// Thread-affine Win32 hotkey manager (must be created and polled on the same Win32 thread).
    #[derive(Default)]
    pub struct ActiveHotkeyManager {
        registered_ids: HashSet<i32>,
        current_chord: String,
        current_leader: Option<String>,
        current_voice_wake: Option<String>,
    }

    impl ActiveHotkeyManager {
        pub fn reconcile(&mut self, plan: &super::HotkeyPlan) {
            if self.current_chord != plan.chord
                || self.current_leader != plan.leader
                || self.current_voice_wake != plan.voice_wake
            {
                self.unregister_all();
                self.current_chord = plan.chord.clone();
                self.current_leader = plan.leader.clone();
                self.current_voice_wake = plan.voice_wake.clone();
            }

            let mut desired_ids: HashSet<i32> = HashSet::new();
            let slot_mods = if plan.active {
                parse_win32_modifiers(&plan.chord)
            } else {
                None
            };
            if slot_mods.is_some() {
                let desired_slots = plan.slots.len().min(9) as i32;
                for id in 1..=desired_slots {
                    desired_ids.insert(id);
                }
            }
            if let Some(ref leader) = plan.leader {
                if parse_win32_modifiers(leader).is_some() {
                    desired_ids.insert(LEADER_HOTKEY_ID);
                }
            }
            if let Some(ref voice_wake) = plan.voice_wake {
                if parse_win32_modifiers(voice_wake).is_some() {
                    desired_ids.insert(VOICE_WAKE_HOTKEY_ID);
                }
            }

            if desired_ids.is_empty() {
                self.unregister_all();
                return;
            }

            let existing: Vec<i32> = self.registered_ids.iter().copied().collect();
            for id in existing {
                if !desired_ids.contains(&id) {
                    unsafe {
                        let _ = UnregisterHotKey(0, id);
                    }
                    self.registered_ids.remove(&id);
                }
            }

            for id in desired_ids {
                if self.registered_ids.contains(&id) {
                    continue;
                }
                let ok = if id == LEADER_HOTKEY_ID {
                    let leader_mods = plan
                        .leader
                        .as_deref()
                        .and_then(parse_win32_modifiers)
                        .unwrap_or(0);
                    let leader_key = plan
                        .leader
                        .as_deref()
                        .map(|s| parse_trailing_vk(s, b'M' as u32))
                        .unwrap_or(b'M' as u32);
                    leader_mods != 0
                        && unsafe { RegisterHotKey(0, id, leader_mods, leader_key) != 0 }
                } else if id == VOICE_WAKE_HOTKEY_ID {
                    let wake_mods = plan
                        .voice_wake
                        .as_deref()
                        .and_then(parse_win32_modifiers)
                        .unwrap_or(0);
                    let wake_key = plan
                        .voice_wake
                        .as_deref()
                        .map(|s| parse_trailing_vk(s, b'V' as u32))
                        .unwrap_or(b'V' as u32);
                    wake_mods != 0 && unsafe { RegisterHotKey(0, id, wake_mods, wake_key) != 0 }
                } else if let Some(mods) = slot_mods {
                    // Virtual key '1'..'9' is 0x31..=0x39
                    let vk = 0x30_u32 + (id as u32);
                    unsafe { RegisterHotKey(0, id, mods, vk) != 0 }
                } else {
                    false
                };
                if ok {
                    self.registered_ids.insert(id);
                }
            }
        }

        pub fn poll_triggered_slots(&self) -> Vec<i32> {
            let mut out = Vec::new();
            let mut msg = Msg {
                hwnd: 0,
                message: 0,
                w_param: 0,
                l_param: 0,
                time: 0,
                pt: Point { x: 0, y: 0 },
            };
            unsafe {
                while PeekMessageW(&mut msg, 0, WM_HOTKEY, WM_HOTKEY, PM_REMOVE) != 0 {
                    out.push(msg.w_param as i32);
                }
            }
            out
        }

        pub fn unregister_all(&mut self) {
            for id in self.registered_ids.drain() {
                unsafe {
                    let _ = UnregisterHotKey(0, id);
                }
            }
        }
    }

    impl Drop for ActiveHotkeyManager {
        fn drop(&mut self) {
            self.unregister_all();
        }
    }
}

#[cfg(windows)]
pub use win32_hotkeys::{ActiveHotkeyManager, LEADER_HOTKEY_ID, VOICE_WAKE_HOTKEY_ID};

#[cfg(not(windows))]
pub const LEADER_HOTKEY_ID: i32 = 100;

#[cfg(not(windows))]
pub const VOICE_WAKE_HOTKEY_ID: i32 = 101;

#[cfg(not(windows))]
#[derive(Default)]
pub struct ActiveHotkeyManager {
    _unused: HashSet<i32>,
}

#[cfg(not(windows))]
impl ActiveHotkeyManager {
    pub fn reconcile(&mut self, _plan: &HotkeyPlan) {}
    pub fn poll_triggered_slots(&self) -> Vec<i32> {
        Vec::new()
    }
    pub fn unregister_all(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_plain_alt_1_to_9_and_unregisters_when_idle() {
        let unsafe_cfg = HotkeySettings {
            enabled: true,
            chord: "Alt".to_string(),
            leader: "Alt+Shift+M".to_string(),
            voice_wake: "Ctrl+Alt+V".to_string(),
            only_when_pending: false,
        };
        let rejected = compute_hotkey_plan(&unsafe_cfg, 2);
        assert!(!rejected.active);
        assert!(rejected.rejected_reason.is_some());
        assert_eq!(rejected.voice_wake.as_deref(), Some("Ctrl+Alt+V"));
        assert_eq!(parse_win32_modifiers("Alt"), None);

        let safe_cfg = HotkeySettings::default();
        assert_eq!(
            parse_win32_modifiers(&safe_cfg.chord),
            Some(0x0002 | 0x0001 | 0x0004 | 0x4000)
        );
        let idle = compute_hotkey_plan(&safe_cfg, 0);
        assert!(!idle.active);
        assert!(idle.slots.is_empty());
        assert_eq!(idle.leader.as_deref(), Some("Alt+Shift+M"));
        assert_eq!(idle.voice_wake.as_deref(), Some("Ctrl+Alt+V"));

        let pending = compute_hotkey_plan(&safe_cfg, 3);
        assert!(pending.active);
        assert_eq!(pending.slots.len(), 3);
        assert_eq!(pending.slots[0], "Ctrl+Alt+Shift+1");
    }
}
