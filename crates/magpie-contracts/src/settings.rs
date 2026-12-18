use std::collections::HashMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum HudMode {
    #[default]
    Bar,
    Notch,
    Orb,
    Dock,
    Simple,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum HudPosition {
    #[default]
    TopCenter,
    TopLeft,
    TopRight,
    BottomCenter,
    BottomLeft,
    BottomRight,
    Left,
    Right,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeMode {
    Auto,
    Dark,
    #[default]
    Light,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum QuotaPolarity {
    #[default]
    Remaining,
    Used,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Currency {
    #[default]
    USD,
    CNY,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EdgeSnapEdges {
    pub left: bool,
    pub right: bool,
    pub top: bool,
    pub bottom: bool,
}

impl Default for EdgeSnapEdges {
    fn default() -> Self {
        Self {
            left: true,
            right: true,
            top: true,
            bottom: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HudSections {
    pub quotas: bool,
    pub tokens: bool,
    pub sessions: bool,
    pub journal: bool,
}

impl Default for HudSections {
    fn default() -> Self {
        Self {
            quotas: true,
            tokens: true,
            sessions: true,
            journal: true,
        }
    }
}

/// Low-conflict global hotkeys replacing `Alt+1..9`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HotkeySettings {
    pub enabled: bool,
    pub chord: String,
    pub leader: String,
    pub voice_wake: String,
    pub only_when_pending: bool,
}

impl Default for HotkeySettings {
    fn default() -> Self {
        Self {
            enabled: true,
            chord: "Ctrl+Alt+Shift".to_string(),
            leader: "Alt+Shift+M".to_string(),
            voice_wake: "Ctrl+Alt+V".to_string(),
            only_when_pending: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NotificationSettings {
    pub enabled: bool,
    pub on_approval: bool,
    pub on_question: bool,
    pub on_complete: bool,
    pub on_quota: bool,
    pub on_reset_forecast: bool,
    pub dnd_start: String,
    pub dnd_end: String,
}

impl Default for NotificationSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            on_approval: true,
            on_question: true,
            on_complete: true,
            on_quota: true,
            on_reset_forecast: true,
            dnd_start: String::new(),
            dnd_end: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IntelSettings {
    pub enabled: bool,
    pub notify_resets: bool,
    pub inject_hud_carousel: bool,
    pub providers: HashMap<String, bool>,
}

impl Default for IntelSettings {
    fn default() -> Self {
        let mut providers = HashMap::new();
        for id in ["aihot", "si-reset", "vendor-status", "openrouter", "hn", "hf"] {
            providers.insert(id.to_string(), true);
        }
        Self {
            enabled: true,
            notify_resets: true,
            inject_hud_carousel: true,
            providers,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SoundSettings {
    pub enabled: bool,
    pub preset: String,
    pub volume: f64,
}

impl Default for SoundSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            preset: "magpie".to_string(),
            volume: 0.72,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PetSettings {
    pub enabled: bool,
    pub skin: String,
    pub size: String,
    pub x: i32,
    pub y: i32,
    pub auto_bubble: bool,
    pub show_ring: bool,
    pub interactive: bool,
    #[serde(default)]
    pub accessories: HashMap<String, Vec<String>>,
    #[serde(default)]
    pub per_pet_skin: HashMap<String, String>,
}

impl Default for PetSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            skin: "cyber".to_string(),
            size: "md".to_string(),
            x: -1,
            y: -1,
            auto_bubble: true,
            show_ring: true,
            interactive: true,
            accessories: HashMap::new(),
            per_pet_skin: HashMap::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UpdateSettings {
    pub auto_check: bool,
    pub mode: String,
    pub check_interval_hours: u32,
    pub use_mirror: String,
    pub ignored_version: String,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        Self {
            auto_check: true,
            mode: "notify".to_string(),
            check_interval_hours: 6,
            use_mirror: "auto".to_string(),
            ignored_version: String::new(),
        }
    }
}

/// Unified settings schema compatible with legacy `~/.magpie-agents/hud-settings.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HudSettings {
    pub enabled: bool,
    pub hud_mode: HudMode,
    pub position: HudPosition,
    pub screen: String,
    pub x: i32,
    pub y: i32,
    pub auto_shape: bool,
    pub theme: ThemeMode,
    pub language: String,
    pub quota_polarity: QuotaPolarity,
    pub currency: Currency,
    pub cny_rate: f64,
    pub usage_scope: String,
    pub receipt_theme: String,
    pub privacy_mode: bool,
    pub orb_providers: Vec<String>,
    pub plan_budgets: HashMap<String, f64>,
    pub width: u32,
    pub height: u32,
    pub opacity: f64,
    pub notch: bool,
    pub notch_width: u32,
    pub edge_auto_hide: bool,
    pub edge_snap: bool,
    pub edge_snap_threshold: u32,
    pub edge_auto_orient: bool,
    pub edge_snap_edges: EdgeSnapEdges,
    pub always_on_top: bool,
    pub hide_from_capture: bool,
    pub click_through_locked: bool,
    pub sections: HudSections,
    pub agents: Vec<String>,
    pub hud_agents: Vec<String>,
    pub hud_pinned_agents: Vec<String>,
    pub hud_show_only_active: bool,
    pub hud_max_engines: u32,
    pub only_active: bool,
    pub show_all_providers: bool,
    pub auto_connect_channels: bool,
    pub hotkeys: HotkeySettings,
    pub notifications: NotificationSettings,
    pub intel: IntelSettings,
    pub sound: SoundSettings,
    pub pet: PetSettings,
    pub updates: UpdateSettings,
}

impl Default for HudSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            hud_mode: HudMode::Bar,
            position: HudPosition::TopCenter,
            screen: String::new(),
            x: 0,
            y: 0,
            auto_shape: true,
            theme: ThemeMode::Light,
            language: "zh".to_string(),
            quota_polarity: QuotaPolarity::Remaining,
            currency: Currency::USD,
            cny_rate: 7.25,
            usage_scope: "all".to_string(),
            receipt_theme: "thermal".to_string(),
            privacy_mode: false,
            orb_providers: Vec::new(),
            plan_budgets: HashMap::new(),
            width: 560,
            height: 160,
            opacity: 0.94,
            notch: false,
            notch_width: 180,
            edge_auto_hide: false,
            edge_snap: true,
            edge_snap_threshold: 28,
            edge_auto_orient: true,
            edge_snap_edges: EdgeSnapEdges::default(),
            always_on_top: true,
            hide_from_capture: false,
            click_through_locked: false,
            sections: HudSections::default(),
            agents: Vec::new(),
            hud_agents: Vec::new(),
            hud_pinned_agents: Vec::new(),
            hud_show_only_active: true,
            hud_max_engines: 6,
            only_active: false,
            show_all_providers: false,
            auto_connect_channels: true,
            hotkeys: HotkeySettings::default(),
            notifications: NotificationSettings::default(),
            intel: IntelSettings::default(),
            sound: SoundSettings::default(),
            pet: PetSettings::default(),
            updates: UpdateSettings::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_theme_is_light_frosted_glass() {
        assert_eq!(ThemeMode::default(), ThemeMode::Light);
        assert_eq!(HudSettings::default().theme, ThemeMode::Light);
    }
}
