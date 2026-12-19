pub mod petpack;
pub mod tool_copy;

use std::collections::HashMap;

use magpie_contracts::approvals::{AskStatus, ApprovalAsk};
use magpie_contracts::honesty::{SessionPhase, UnifiedSession};
use magpie_contracts::plugin::{PetEmoteRequest, PetSayRequest, PetStateSnapshot};
use serde::{Deserialize, Serialize};

pub const MAX_STAGE_PETS: usize = 6;
pub const MIN_PET_SPACING_PX: f64 = 92.0;
pub const MIN_BUBBLE_SPACING_PX: f64 = 164.0;
pub const SOCIAL_COOLDOWN_MS: u64 = 15 * 60 * 1000;
pub const SAY_RATE_LIMIT_MS: u64 = 1_500;
pub const RECENT_SESSION_WINDOW_MS: u64 = 600_000;

fn default_true() -> bool {
    true
}

fn default_facing() -> i8 {
    1
}

fn default_energy() -> u8 {
    85
}

fn default_happiness() -> u8 {
    80
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaperPlaneFlight {
    pub id: String,
    pub from_pet: String,
    pub to_pet: String,
    pub summary: String,
    pub started_at: u64,
    pub duration_ms: u64,
    #[serde(default = "default_true")]
    pub delivered: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PetActor {
    pub pet_id: String,
    pub client: String,
    pub display_name: String,
    pub accent_hex: String,
    pub mood: String,
    pub emote: Option<String>,
    #[serde(default)]
    pub emote_until: u64,
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    #[serde(default)]
    pub vy: f64,
    #[serde(default = "default_facing")]
    pub facing: i8,
    #[serde(default)]
    pub sleep_manual: bool,
    #[serde(default = "default_energy")]
    pub energy: u8,
    #[serde(default = "default_happiness")]
    pub happiness: u8,
    #[serde(default)]
    pub affection: u16,
    #[serde(default)]
    pub active_session_id: Option<String>,
    #[serde(default)]
    pub active_project_path: Option<String>,
    #[serde(default)]
    pub social_partner: Option<String>,
    pub bubble: Option<String>,
    pub bubble_x: f64,
    pub bubble_until: u64,
    pub last_say_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quota_tier: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quota_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_tool_hint: Option<String>,
    #[serde(default)]
    pub tts_hold_until: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PetStageState {
    pub focus_shield: bool,
    pub pets: Vec<PetActor>,
    pub active_planes: Vec<PaperPlaneFlight>,
}

const FALLBACK_ACCENTS: &[&str] = &["#f472b6", "#22d3ee", "#a3e635", "#fb7185", "#c084fc"];

fn format_client_label(client: &str) -> String {
    let trimmed = client.trim();
    if trimmed.is_empty() {
        return "Agent".to_string();
    }
    let mut chars = trimmed.chars();
    match chars.next() {
        Some(first) => {
            let mut out = first.to_uppercase().to_string();
            out.push_str(chars.as_str());
            out
        }
        None => "Agent".to_string(),
    }
}

/// Returns `(display_name, accent_hex)` for any flagship or unknown agent client without duplicate fallbacks.
pub fn companion_identity(client: &str, lang: &str) -> (String, &'static str) {
    let zh = lang != "en";
    let key = client.trim().to_ascii_lowercase();
    match key.as_str() {
        "pip" => (
            if zh { "小鹊 · Pip" } else { "Pip · Steward" }.to_string(),
            "#34d399",
        ),
        "claude" => (
            if zh { "赤羽 · Claude" } else { "Crimson · Claude" }.to_string(),
            "#f59e0b",
        ),
        "codex" => (
            if zh { "蓝羽 · Codex" } else { "Cobalt · Codex" }.to_string(),
            "#60a5fa",
        ),
        "dsh" => (
            if zh { "墨羽 · DSH" } else { "Jade · DSH" }.to_string(),
            "#34d399",
        ),
        "antigravity" => (
            if zh { "星羽 · AGY" } else { "Violet · AGY" }.to_string(),
            "#a78bfa",
        ),
        "opencode" => (
            if zh { "青羽 · OpenCode" } else { "Teal · OpenCode" }.to_string(),
            "#2dd4bf",
        ),
        "gemini" => (
            if zh { "曜羽 · Gemini" } else { "Sapphire · Gemini" }.to_string(),
            "#38bdf8",
        ),
        "qwen" => (
            if zh { "玄羽 · Qwen" } else { "Indigo · Qwen" }.to_string(),
            "#818cf8",
        ),
        "cursor" => (
            if zh { "银羽 · Cursor" } else { "Silver · Cursor" }.to_string(),
            "#cbd5e1",
        ),
        "cline" => (
            if zh { "琥羽 · Cline" } else { "Amber · Cline" }.to_string(),
            "#fb923c",
        ),
        _ => {
            let label = format_client_label(client);
            let hash: usize = key.bytes().fold(0usize, |acc, b| acc.wrapping_add(b as usize));
            let accent = FALLBACK_ACCENTS[hash % FALLBACK_ACCENTS.len()];
            let suffix = if zh { "协作" } else { "Collab" };
            (format!("{label} · {suffix}"), accent)
        }
    }
}

/// Solves deterministic 1D non-overlapping center positions within `[margin, strip_width - margin]`.
pub fn resolve_1d_repulsion(positions: &mut [f64], min_spacing: f64, strip_width: f64, margin: f64) {
    if positions.len() <= 1 {
        if let Some(p) = positions.first_mut() {
            *p = p.clamp(margin, (strip_width - margin).max(margin));
        }
        return;
    }
    let mut indexed: Vec<(usize, f64)> = positions.iter().copied().enumerate().collect();
    indexed.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));

    for _ in 0..4 {
        for i in 1..indexed.len() {
            let gap = indexed[i].1 - indexed[i - 1].1;
            if gap < min_spacing {
                let push = (min_spacing - gap) * 0.5;
                indexed[i - 1].1 -= push;
                indexed[i].1 += push;
            }
        }
        let max_x = (strip_width - margin).max(margin);
        for item in &mut indexed {
            item.1 = item.1.clamp(margin, max_x);
        }
        // Backward pass to keep right-edge bounds from re-compressing neighbors
        for i in (0..indexed.len() - 1).rev() {
            let gap = indexed[i + 1].1 - indexed[i].1;
            if gap < min_spacing {
                indexed[i].1 = (indexed[i + 1].1 - min_spacing).max(margin);
            }
        }
    }

    for (orig_idx, x) in indexed {
        positions[orig_idx] = x;
    }
}

/// Multi-pet formation director driving main butler Pip + active flagship companions.
pub struct PetDirector {
    pub strip_width: f64,
    pub focus_shield: bool,
    pub last_social_at: u64,
    pets: Vec<PetActor>,
    active_planes: Vec<PaperPlaneFlight>,
    plane_seq: u64,
    pinned_companions: Vec<String>,
    prev_session_phases: HashMap<String, (String, SessionPhase)>,
    completion_settler: tool_copy::CompletionSettler,
    social_seq: u64,
    last_lang: String,
}

impl Default for PetDirector {
    fn default() -> Self {
        Self::new(960.0)
    }
}

fn new_pet_actor(
    pet_id: String,
    client: String,
    display_name: String,
    accent_hex: String,
    x: f64,
    vx: f64,
) -> PetActor {
    PetActor {
        pet_id,
        client,
        display_name,
        accent_hex,
        mood: "idle".to_string(),
        emote: None,
        emote_until: 0,
        x,
        y: 0.0,
        vx,
        vy: 0.0,
        facing: if vx < 0.0 { -1 } else { 1 },
        sleep_manual: false,
        energy: default_energy(),
        happiness: default_happiness(),
        affection: 0,
        active_session_id: None,
        active_project_path: None,
        social_partner: None,
        bubble: None,
        bubble_x: x,
        bubble_until: 0,
        last_say_at: 0,
        quota_tier: None,
        quota_label: None,
        active_tool_hint: None,
        tts_hold_until: 0,
    }
}

impl PetDirector {
    pub fn new(strip_width: f64) -> Self {
        let pip = new_pet_actor(
            "pip".to_string(),
            "pip".to_string(),
            "小鹊 · Pip".to_string(),
            "#34d399".to_string(),
            (strip_width * 0.5).max(80.0),
            18.0,
        );
        Self {
            strip_width,
            focus_shield: false,
            last_social_at: 0,
            pets: vec![pip],
            active_planes: Vec::new(),
            plane_seq: 0,
            pinned_companions: Vec::new(),
            prev_session_phases: HashMap::new(),
            completion_settler: tool_copy::CompletionSettler::new(),
            social_seq: 0,
            last_lang: "zh".to_string(),
        }
    }

    pub fn has_airborne_pets(&self) -> bool {
        self.pets
            .iter()
            .any(|p| p.y > 0.5 || p.vy.abs() > 1.0)
    }

    pub fn set_focus_shield(&mut self, active: bool) {
        self.focus_shield = active;
        if active {
            for pet in &mut self.pets {
                if pet.mood != "waiting" {
                    pet.bubble = None;
                }
            }
        }
    }

    /// Announces live semantic tool activity on a target pet (or Pip if unspecified), keeping the
    /// bubble open at least through `tts_duration_ms` so bubbles wait for TTS playback to finish.
    pub fn announce_tool_activity(
        &mut self,
        pet_id: Option<&str>,
        tool_name: &str,
        detail: &str,
        lang: &str,
        tts_duration_ms: Option<u64>,
        now_ms: u64,
    ) -> String {
        let bubble_text = tool_copy::format_semantic_tool_bubble(tool_name, detail, lang);
        let hold_ms = tts_duration_ms.unwrap_or(4_200).clamp(1_500, 30_000);
        let target_key = pet_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("pip")
            .to_ascii_lowercase();

        let idx = self
            .pets
            .iter()
            .position(|p| {
                p.pet_id.eq_ignore_ascii_case(&target_key)
                    || p.client.eq_ignore_ascii_case(&target_key)
            })
            .unwrap_or(0);

        if let Some(pet) = self.pets.get_mut(idx) {
            if !pet.sleep_manual {
                pet.mood = "working".to_string();
                pet.active_tool_hint = Some(tool_name.to_string());
                pet.bubble = Some(bubble_text.clone());
                pet.bubble_until = now_ms.saturating_add(hold_ms);
                pet.tts_hold_until = now_ms.saturating_add(tts_duration_ms.unwrap_or(0));
                pet.last_say_at = now_ms;
            }
        }
        bubble_text
    }

    /// Updates 6-tier quota panic state across stage pets from honest remaining quota percent
    /// (`None` clears fabricated panic state; `0..=100` sets tier `0..=5` + label).
    pub fn update_quota_panic(
        &mut self,
        remaining_pct: Option<u8>,
        lang: &str,
        announce: bool,
        now_ms: u64,
    ) -> Option<tool_copy::QuotaPanicInfo> {
        let info = tool_copy::classify_quota_panic_tier(remaining_pct, lang);
        for pet in &mut self.pets {
            match &info {
                Some(q) => {
                    pet.quota_tier = Some(q.tier);
                    pet.quota_label = Some(q.label.to_string());
                    if q.tier >= 4 && !pet.sleep_manual {
                        pet.emote = q.emote_hint.map(str::to_string);
                        pet.emote_until = now_ms.saturating_add(6_000);
                        if announce && pet.pet_id == "pip" {
                            let pct_val = remaining_pct.unwrap_or(0);
                            pet.bubble = Some(if lang != "en" {
                                format!("{}（剩余 {}%）", q.label, pct_val)
                            } else {
                                format!("{} ({}% left)", q.label, pct_val)
                            });
                            pet.bubble_until = now_ms.saturating_add(6_000);
                        }
                    }
                }
                None => {
                    pet.quota_tier = None;
                    pet.quota_label = None;
                }
            }
        }
        info
    }

    /// Synchronizes formation from real `UnifiedSession[]` and `ApprovalAsk[]` (max 6 pets).
    /// Keeps Pip, active/recent companions, and manually summoned companions.
    /// Returns `true` when visible stage state changed.
    pub fn sync_from_state(
        &mut self,
        sessions: &[UnifiedSession],
        asks: &[ApprovalAsk],
        lang: &str,
        now_ms: u64,
    ) -> bool {
        self.last_lang = lang.to_string();
        let before_sig = self.stage_signature();

        // Track Running -> Idle completions through CompletionSettler (1500ms settle window)
        for s in sessions {
            if let Some((_, prev_phase)) = self.prev_session_phases.get(&s.id) {
                if *prev_phase == SessionPhase::Running && s.phase == SessionPhase::Idle {
                    self.completion_settler.schedule_completion(&s.id, now_ms);
                } else if s.phase == SessionPhase::Running {
                    self.completion_settler.cancel_completion(&s.id);
                }
            }
            self.prev_session_phases
                .insert(s.id.clone(), (s.client.clone(), s.phase));
        }

        let mut active_clients: Vec<String> = Vec::new();
        for s in sessions {
            if s.client.eq_ignore_ascii_case("pip") {
                continue;
            }
            if matches!(s.phase, SessionPhase::Running | SessionPhase::Waiting)
                && !active_clients.contains(&s.client)
            {
                active_clients.push(s.client.clone());
            }
        }
        for s in sessions {
            if active_clients.len() >= MAX_STAGE_PETS - 1 {
                break;
            }
            if s.client.eq_ignore_ascii_case("pip") {
                continue;
            }
            let recently_active = now_ms.saturating_sub(s.updated_at) <= RECENT_SESSION_WINDOW_MS;
            if recently_active && !active_clients.contains(&s.client) {
                active_clients.push(s.client.clone());
            }
        }
        for pinned in &self.pinned_companions {
            if active_clients.len() >= MAX_STAGE_PETS - 1 {
                break;
            }
            if !pinned.eq_ignore_ascii_case("pip") && !active_clients.contains(pinned) {
                active_clients.push(pinned.clone());
            }
        }
        active_clients.truncate(MAX_STAGE_PETS - 1);

        let existing: HashMap<String, PetActor> = self
            .pets
            .drain(..)
            .map(|p| (p.pet_id.clone(), p))
            .collect();

        let pending_asks: Vec<&ApprovalAsk> = asks
            .iter()
            .filter(|a| a.status == AskStatus::Pending)
            .collect();
        let pending_count = pending_asks.len();
        let running_count = sessions
            .iter()
            .filter(|s| s.phase == SessionPhase::Running)
            .count();

        let (pip_name, pip_accent) = companion_identity("pip", lang);
        let mut next_pets = Vec::new();
        let mut pip = existing.get("pip").cloned().unwrap_or_else(|| {
            new_pet_actor(
                "pip".to_string(),
                "pip".to_string(),
                pip_name.clone(),
                pip_accent.to_string(),
                120.0,
                16.0,
            )
        });
        pip.display_name = pip_name;
        pip.accent_hex = pip_accent.to_string();
        if pip.emote_until > 0 && now_ms > pip.emote_until {
            pip.emote = None;
            pip.emote_until = 0;
            pip.social_partner = None;
        }
        let pip_happy_active = pip.emote_until > now_ms
            && matches!(
                pip.emote.as_deref(),
                Some("heart" | "snack" | "party" | "sparkle")
            );
        pip.mood = if pending_count > 0 {
            pip.sleep_manual = false;
            "waiting".to_string()
        } else if pip.sleep_manual {
            "sleep".to_string()
        } else if pip_happy_active {
            "happy".to_string()
        } else if running_count > 0 {
            "working".to_string()
        } else {
            "idle".to_string()
        };
        if let Some(top_sess) = sessions
            .iter()
            .find(|s| matches!(s.phase, SessionPhase::Waiting | SessionPhase::Running))
            .or_else(|| sessions.first())
        {
            pip.active_session_id = Some(top_sess.id.clone());
            pip.active_project_path = Some(top_sess.project_path.clone());
        } else {
            pip.active_session_id = None;
            pip.active_project_path = None;
        }
        if pip.bubble_until > 0 && now_ms > pip.bubble_until {
            pip.bubble = None;
            pip.bubble_until = 0;
        }
        if pending_count > 0 && pip.bubble.is_none() && !self.focus_shield {
            if let Some(top_ask) = pending_asks.first() {
                pip.bubble = Some(tool_copy::translate_tool_speech(
                    &top_ask.tool_name,
                    &top_ask.summary,
                    lang,
                ));
                pip.bubble_until = now_ms + 6_000;
            }
        }
        next_pets.push(pip);

        for (idx, client) in active_clients.iter().enumerate() {
            let pet_id = format!("agent:{client}");
            let (name, hex) = companion_identity(client, lang);
            let mut actor = existing.get(&pet_id).cloned().unwrap_or_else(|| {
                new_pet_actor(
                    pet_id.clone(),
                    client.clone(),
                    name.clone(),
                    hex.to_string(),
                    180.0 + (idx as f64) * 110.0,
                    if idx % 2 == 0 { 14.0 } else { -14.0 },
                )
            });
            actor.display_name = name;
            actor.accent_hex = hex.to_string();
            if actor.emote_until > 0 && now_ms > actor.emote_until {
                actor.emote = None;
                actor.emote_until = 0;
                actor.social_partner = None;
            }

            let matching_ask = pending_asks.iter().find(|a| {
                sessions
                    .iter()
                    .any(|s| s.id == a.session_id && s.client == *client)
            });
            let client_waiting = sessions
                .iter()
                .any(|s| s.client == *client && s.phase == SessionPhase::Waiting)
                || matching_ask.is_some();
            let client_running = sessions
                .iter()
                .any(|s| s.client == *client && s.phase == SessionPhase::Running);
            let happy_active = actor.emote_until > now_ms
                && matches!(
                    actor.emote.as_deref(),
                    Some("heart" | "snack" | "party" | "sparkle")
                );

            if let Some(best_sess) = sessions
                .iter()
                .find(|s| s.client == *client && matches!(s.phase, SessionPhase::Waiting | SessionPhase::Running))
                .or_else(|| sessions.iter().find(|s| s.client == *client))
            {
                actor.active_session_id = Some(best_sess.id.clone());
                actor.active_project_path = Some(best_sess.project_path.clone());
            } else {
                actor.active_session_id = None;
                actor.active_project_path = None;
            }

            actor.mood = if client_waiting {
                actor.sleep_manual = false;
                "waiting".to_string()
            } else if actor.sleep_manual {
                "sleep".to_string()
            } else if happy_active {
                "happy".to_string()
            } else if client_running {
                "working".to_string()
            } else {
                "idle".to_string()
            };
            if actor.bubble_until > 0 && now_ms > actor.bubble_until {
                actor.bubble = None;
                actor.bubble_until = 0;
            }
            if let Some(ask) = matching_ask {
                if actor.bubble.is_none() && !self.focus_shield {
                    actor.bubble = Some(tool_copy::translate_tool_speech(
                        &ask.tool_name,
                        &ask.summary,
                        lang,
                    ));
                    actor.bubble_until = now_ms + 6_000;
                }
            }
            next_pets.push(actor);
        }

        self.pets = next_pets;
        self.apply_settled_completions(now_ms, lang);
        self.repack_positions();
        self.active_planes
            .retain(|p| now_ms.saturating_sub(p.started_at) <= p.duration_ms);
        self.stage_signature() != before_sig
    }

    fn apply_settled_completions(&mut self, now_ms: u64, lang: &str) -> bool {
        let settled = self.completion_settler.poll_settled(now_ms);
        if settled.is_empty() {
            return false;
        }
        let zh = lang != "en";
        for sid in settled {
            if let Some((client, _)) = self.prev_session_phases.get(&sid) {
                if let Some(pet) = self
                    .pets
                    .iter_mut()
                    .find(|p| p.client.eq_ignore_ascii_case(client))
                {
                    if !pet.sleep_manual && pet.mood != "waiting" {
                        pet.mood = "happy".to_string();
                        pet.emote = Some("sparkle".to_string());
                        pet.emote_until = now_ms + 3_600;
                        pet.happiness = pet.happiness.saturating_add(4).min(100);
                        if !self.focus_shield {
                            pet.bubble = Some(if zh {
                                "任务告一段落，成果已就绪！".to_string()
                            } else {
                                "Task wrapped up cleanly!".to_string()
                            });
                            pet.bubble_until = now_ms + 4_000;
                        }
                    }
                }
            }
        }
        true
    }

    fn stage_signature(&self) -> String {
        let mut s = format!("{}:{}:", self.focus_shield, self.active_planes.len());
        for p in &self.pets {
            s.push_str(&format!(
                "{}|{}|{}|{}|{}|{}|{}|",
                p.pet_id,
                p.mood,
                p.emote.as_deref().unwrap_or(""),
                p.bubble.as_deref().unwrap_or(""),
                p.x.round() as i64,
                p.y.round() as i64,
                p.affection
            ));
        }
        s
    }

    /// Advances 2D throw/gravity/bounce physics, 1D patrol/repulsion, bubbles, emotes,
    /// settled completions, and paper-plane flights.
    /// Returns `false` immediately for strict 0-CPU idle when nothing is moving or expiring.
    pub fn tick_physics(&mut self, dt_secs: f64, now_ms: u64) -> bool {
        let dt = dt_secs.clamp(0.0, 0.2);
        let bubbles_expiring = self
            .pets
            .iter()
            .any(|p| p.bubble_until > 0 && now_ms > p.bubble_until);
        let emotes_expiring = self
            .pets
            .iter()
            .any(|p| p.emote_until > 0 && now_ms > p.emote_until);
        let has_planes = !self.active_planes.is_empty();
        let has_airborne = dt > 0.0 && self.has_airborne_pets();
        let has_pending_completions = self.completion_settler.pending_count() > 0;
        let has_active_motion = !self.focus_shield
            && dt > 0.0
            && self
                .pets
                .iter()
                .any(|p| p.mood == "working" && !p.sleep_manual && p.vx.abs() > f64::EPSILON);

        if !bubbles_expiring
            && !emotes_expiring
            && !has_planes
            && !has_airborne
            && !has_active_motion
            && !has_pending_completions
        {
            return false;
        }

        let max_x = (self.strip_width - 56.0).max(56.0);
        const GRAVITY_PX_S2: f64 = -980.0;
        const MAX_HEIGHT_PX: f64 = 240.0;

        for pet in &mut self.pets {
            // 2D ballistic throw + gravity + floor/wall bounce (semi-implicit Euler)
            if dt > 0.0 && (pet.y > 0.5 || pet.vy.abs() > 1.0) {
                pet.vy += GRAVITY_PX_S2 * dt;
                pet.x += pet.vx * dt;
                pet.y += pet.vy * dt;

                if pet.x <= 56.0 {
                    pet.x = 56.0;
                    pet.vx = pet.vx.abs() * 0.72;
                } else if pet.x >= max_x {
                    pet.x = max_x;
                    pet.vx = -pet.vx.abs() * 0.72;
                }

                if pet.y > MAX_HEIGHT_PX {
                    pet.y = MAX_HEIGHT_PX;
                    pet.vy = -pet.vy.abs() * 0.4;
                }

                if pet.y <= 0.0 {
                    pet.y = 0.0;
                    let rebound_vy = pet.vy.abs() * 0.44;
                    if rebound_vy > (GRAVITY_PX_S2.abs() * dt).max(65.0) {
                        pet.vy = rebound_vy;
                        pet.vx *= 0.82;
                    } else {
                        pet.vy = 0.0;
                        pet.vx = if pet.mood == "working" {
                            if pet.facing < 0 { -16.0 } else { 16.0 }
                        } else {
                            0.0
                        };
                    }
                }
                if pet.vx.abs() > 1.0 {
                    pet.facing = if pet.vx >= 0.0 { 1 } else { -1 };
                }
            } else if has_active_motion && pet.mood == "working" && !pet.sleep_manual {
                pet.x += pet.vx * dt;
                if pet.x <= 56.0 {
                    pet.x = 56.0;
                    pet.vx = pet.vx.abs();
                } else if pet.x >= max_x {
                    pet.x = max_x;
                    pet.vx = -pet.vx.abs();
                }
                if pet.vx.abs() > 0.5 {
                    pet.facing = if pet.vx >= 0.0 { 1 } else { -1 };
                }
            }

            if pet.bubble_until > 0 && now_ms > pet.bubble_until {
                pet.bubble = None;
                pet.bubble_until = 0;
            }
            if pet.emote_until > 0 && now_ms > pet.emote_until {
                pet.emote = None;
                pet.emote_until = 0;
                pet.social_partner = None;
                if pet.mood == "happy" {
                    pet.mood = if pet.sleep_manual {
                        "sleep".to_string()
                    } else {
                        "idle".to_string()
                    };
                }
            }
        }

        if has_active_motion {
            // Elastic collision impulse when two grounded pets overlap
            for i in 0..self.pets.len() {
                for j in (i + 1)..self.pets.len() {
                    if self.pets[i].y < 1.0
                        && self.pets[j].y < 1.0
                        && (self.pets[i].x - self.pets[j].x).abs() < MIN_PET_SPACING_PX
                    {
                        let v_i = self.pets[i].vx;
                        self.pets[i].vx = self.pets[j].vx;
                        self.pets[j].vx = v_i;
                    }
                }
            }
        }

        let lang_owned = self.last_lang.clone();
        let settled_any = self.apply_settled_completions(now_ms, &lang_owned);

        if has_active_motion || bubbles_expiring || settled_any || (!has_airborne && emotes_expiring) {
            self.repack_positions();
        }
        self.active_planes
            .retain(|p| now_ms.saturating_sub(p.started_at) <= p.duration_ms);
        true
    }

    fn repack_positions(&mut self) {
        let grounded_indices: Vec<usize> = self
            .pets
            .iter()
            .enumerate()
            .filter(|(_, p)| p.y <= 0.5 && p.vy.abs() <= 1.0)
            .map(|(i, _)| i)
            .collect();
        if !grounded_indices.is_empty() {
            let mut xs: Vec<f64> = grounded_indices.iter().map(|&i| self.pets[i].x).collect();
            resolve_1d_repulsion(&mut xs, MIN_PET_SPACING_PX, self.strip_width, 56.0);
            for (idx, x) in grounded_indices.into_iter().zip(xs.into_iter()) {
                self.pets[idx].x = x;
                self.pets[idx].bubble_x = x;
            }
        }
        for pet in &mut self.pets {
            if pet.y > 0.5 || pet.vy.abs() > 1.0 {
                pet.bubble_x = pet.x;
            }
        }

        let bubble_indices: Vec<usize> = self
            .pets
            .iter()
            .enumerate()
            .filter(|(_, p)| p.bubble.is_some())
            .map(|(i, _)| i)
            .collect();
        if bubble_indices.len() > 1 {
            let mut bxs: Vec<f64> = bubble_indices
                .iter()
                .map(|&i| self.pets[i].bubble_x)
                .collect();
            resolve_1d_repulsion(&mut bxs, MIN_BUBBLE_SPACING_PX, self.strip_width, 84.0);
            for (idx, bx) in bubble_indices.into_iter().zip(bxs.into_iter()) {
                self.pets[idx].bubble_x = bx;
            }
        }
    }

    fn resolve_pet_id(&self, target: &str) -> String {
        self.resolve_pet_id_avoiding(target, None)
    }

    fn resolve_pet_id_avoiding(&self, target: &str, avoid_id: Option<&str>) -> String {
        let key = target.trim().to_ascii_lowercase();
        if let Some(p) = self.pets.iter().find(|p| {
            p.pet_id.eq_ignore_ascii_case(&key) || p.client.eq_ignore_ascii_case(&key)
        }) {
            return p.pet_id.clone();
        }
        if !key.is_empty() {
            if let Some(p) = self.pets.iter().find(|p| {
                let id_lc = p.pet_id.to_ascii_lowercase();
                let cli_lc = p.client.to_ascii_lowercase();
                (key.contains(&cli_lc) || cli_lc.contains(&key) || id_lc.contains(&key))
                    && avoid_id != Some(p.pet_id.as_str())
            }) {
                return p.pet_id.clone();
            }
        }
        if let Some(avoid) = avoid_id {
            if let Some(other) = self.pets.iter().find(|p| p.pet_id != avoid) {
                return other.pet_id.clone();
            }
        }
        "pip".to_string()
    }

    /// Triggers a deterministic paper-plane handoff with explicit delivery status (zero LLM cost).
    pub fn trigger_paper_plane_with_status(
        &mut self,
        from_pet: &str,
        to_pet: &str,
        summary: &str,
        delivered: bool,
        now_ms: u64,
    ) -> PaperPlaneFlight {
        self.plane_seq += 1;
        let from_id = self.resolve_pet_id(from_pet);
        let to_id = self.resolve_pet_id_avoiding(to_pet, Some(&from_id));
        let clean_summary = tool_copy::redact_sensitive_args(summary);
        let flight = PaperPlaneFlight {
            id: format!("plane-{}", self.plane_seq),
            from_pet: from_id,
            to_pet: to_id,
            summary: clean_summary.chars().take(64).collect(),
            started_at: now_ms,
            duration_ms: 2_400,
            delivered,
        };
        self.active_planes.push(flight.clone());
        flight
    }

    /// Triggers a deterministic paper-plane handoff between two agents (zero LLM cost).
    pub fn trigger_paper_plane(
        &mut self,
        from_client: &str,
        to_client: &str,
        summary: &str,
        now_ms: u64,
    ) -> PaperPlaneFlight {
        self.trigger_paper_plane_with_status(from_client, to_client, summary, true, now_ms)
    }

    /// Updates a pet's 2D coordinates and optional throw impulse `(vx, vy)` from user drag/throw.
    pub fn move_pet(
        &mut self,
        pet_id: &str,
        x: f64,
        y: f64,
        vx: Option<f64>,
        vy: Option<f64>,
        now_ms: u64,
    ) -> Result<(), String> {
        let max_x = (self.strip_width - 56.0).max(56.0);
        let pet = self
            .pets
            .iter_mut()
            .find(|p| p.pet_id == pet_id || p.client == pet_id)
            .ok_or_else(|| format!("pet `{pet_id}` not found on stage"))?;
        pet.x = x.clamp(56.0, max_x);
        pet.y = y.clamp(0.0, 240.0);
        pet.bubble_x = pet.x;
        if let Some(nvx) = vx {
            pet.vx = nvx.clamp(-900.0, 900.0);
            if pet.vx.abs() > 4.0 {
                pet.facing = if pet.vx >= 0.0 { 1 } else { -1 };
            }
        }
        if let Some(nvy) = vy {
            pet.vy = nvy.clamp(-900.0, 900.0);
        }
        if pet.vx.hypot(pet.vy) > 220.0 {
            pet.emote = Some("whee".to_string());
            pet.emote_until = now_ms + 2_200;
            if pet.sleep_manual {
                pet.sleep_manual = false;
                pet.mood = "happy".to_string();
            }
        }
        Ok(())
    }

    /// Performs an interactive user care/social action (`pet`, `feed`, `sleep`, `wake`, `play`, `summon`, `dismiss`).
    pub fn interact(
        &mut self,
        pet_id: Option<&str>,
        action: &str,
        target_pet_id: Option<&str>,
        client_hint: Option<&str>,
        lang: &str,
        now_ms: u64,
    ) -> Result<String, String> {
        let zh = lang != "en";
        let act = action.trim().to_ascii_lowercase();
        match act.as_str() {
            "summon" => {
                let raw_client = client_hint
                    .or(pet_id)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| "client is required for summon".to_string())?;
                let client = raw_client.to_ascii_lowercase();
                if client == "pip" {
                    return Ok(if zh { "小鹊 · Pip 已在舞台上" } else { "Pip is already on stage" }.to_string());
                }
                let pid = format!("agent:{client}");
                if !self.pinned_companions.contains(&client) {
                    self.pinned_companions.push(client.clone());
                }
                if !self.pets.iter().any(|p| p.pet_id == pid) {
                    if self.pets.len() >= MAX_STAGE_PETS {
                        return Err(format!("stage full (max {MAX_STAGE_PETS} pets)"));
                    }
                    let (name, hex) = companion_identity(&client, lang);
                    let spawn_x = 150.0 + (self.pets.len() as f64) * 120.0;
                    let mut actor = new_pet_actor(
                        pid,
                        client.clone(),
                        name.clone(),
                        hex.to_string(),
                        spawn_x,
                        16.0,
                    );
                    actor.y = 48.0;
                    actor.vy = 180.0;
                    actor.mood = "happy".to_string();
                    actor.emote = Some("sparkle".to_string());
                    actor.emote_until = now_ms + 3_200;
                    actor.bubble = Some(if zh {
                        format!("{name} 报道！随时准备协作～")
                    } else {
                        format!("{name} reporting in!")
                    });
                    actor.bubble_until = now_ms + 4_000;
                    self.pets.push(actor);
                    self.repack_positions();
                    return Ok(if zh {
                        format!("已召唤同伴 {name}")
                    } else {
                        format!("Summoned {name}")
                    });
                }
                Ok(if zh { "同伴已在舞台" } else { "Companion already on stage" }.to_string())
            }
            "dismiss" => {
                let target = pet_id
                    .or(client_hint)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| "petId is required for dismiss".to_string())?;
                if target.eq_ignore_ascii_case("pip") {
                    return Err("cannot dismiss main steward pip".to_string());
                }
                let client_lc = target.strip_prefix("agent:").unwrap_or(target).to_ascii_lowercase();
                self.pinned_companions.retain(|c| !c.eq_ignore_ascii_case(&client_lc));
                let before = self.pets.len();
                self.pets.retain(|p| {
                    !p.pet_id.eq_ignore_ascii_case(target) && !p.client.eq_ignore_ascii_case(&client_lc)
                });
                if self.pets.len() == before {
                    return Err(format!("pet `{target}` not found on stage"));
                }
                self.repack_positions();
                Ok(if zh { "已遣回同伴" } else { "Dismissed companion" }.to_string())
            }
            "pet" | "feed" | "sleep" | "wake" => {
                let target_id = pet_id.unwrap_or("pip");
                let pet = self
                    .pets
                    .iter_mut()
                    .find(|p| p.pet_id == target_id || p.client == target_id)
                    .ok_or_else(|| format!("pet `{target_id}` not found on stage"))?;
                let msg = match act.as_str() {
                    "pet" => {
                        pet.sleep_manual = false;
                        pet.mood = "happy".to_string();
                        pet.emote = Some("heart".to_string());
                        pet.emote_until = now_ms + 3_200;
                        pet.happiness = pet.happiness.saturating_add(8).min(100);
                        pet.affection = pet.affection.saturating_add(1);
                        pet.vy = 140.0;
                        let line = if zh {
                            format!("好舒服～ 亲密度 +1 ({})", pet.affection)
                        } else {
                            format!("Purr~ Affection +1 ({})", pet.affection)
                        };
                        pet.bubble = Some(line.clone());
                        pet.bubble_until = now_ms + 3_600;
                        line
                    }
                    "feed" => {
                        pet.sleep_manual = false;
                        pet.mood = "happy".to_string();
                        pet.emote = Some("snack".to_string());
                        pet.emote_until = now_ms + 3_500;
                        pet.energy = pet.energy.saturating_add(18).min(100);
                        pet.happiness = pet.happiness.saturating_add(6).min(100);
                        pet.affection = pet.affection.saturating_add(1);
                        let line = if zh {
                            format!("能量 +18！当前元气 {}%", pet.energy)
                        } else {
                            format!("Snack time! Energy {}%", pet.energy)
                        };
                        pet.bubble = Some(line.clone());
                        pet.bubble_until = now_ms + 3_800;
                        line
                    }
                    "sleep" => {
                        pet.sleep_manual = true;
                        pet.mood = "sleep".to_string();
                        pet.emote = Some("zzz".to_string());
                        pet.emote_until = now_ms + 60_000;
                        pet.vx = 0.0;
                        let line = if zh { "进入小憩模式… Zzz" } else { "Taking a nap… Zzz" }.to_string();
                        pet.bubble = Some(line.clone());
                        pet.bubble_until = now_ms + 3_200;
                        line
                    }
                    _ => {
                        pet.sleep_manual = false;
                        pet.mood = "happy".to_string();
                        pet.emote = Some("sparkle".to_string());
                        pet.emote_until = now_ms + 3_000;
                        pet.energy = pet.energy.saturating_add(10).min(100);
                        pet.vy = 130.0;
                        let line = if zh { "醒来啦！元气满满继续值守～" } else { "Wide awake and ready!" }.to_string();
                        pet.bubble = Some(line.clone());
                        pet.bubble_until = now_ms + 3_400;
                        line
                    }
                };
                self.repack_positions();
                Ok(msg)
            }
            "play" => {
                if self.pets.len() < 2 {
                    return Err(if zh {
                        "需要至少 2 只桌宠在舞台才能互动玩耍，请先召唤同伴或启动 Agent 会话"
                    } else {
                        "Need at least 2 pets on stage to play together"
                    }
                    .to_string());
                }
                let src_id = self.resolve_pet_id(pet_id.unwrap_or("pip"));
                let dst_id = if let Some(tp) = target_pet_id {
                    self.resolve_pet_id_avoiding(tp, Some(&src_id))
                } else {
                    self.pets
                        .iter()
                        .find(|p| p.pet_id != src_id)
                        .map(|p| p.pet_id.clone())
                        .unwrap_or_else(|| "pip".to_string())
                };
                let (src_idx, dst_idx) = (
                    self.pets.iter().position(|p| p.pet_id == src_id),
                    self.pets.iter().position(|p| p.pet_id == dst_id),
                );
                let (Some(si), Some(di)) = (src_idx, dst_idx) else {
                    return Err("play partner not found".to_string());
                };
                let src_name = self.pets[si].display_name.clone();
                let dst_name = self.pets[di].display_name.clone();
                let src_x = self.pets[si].x;
                let dst_x = self.pets[di].x;

                self.pets[si].sleep_manual = false;
                self.pets[si].mood = "happy".to_string();
                self.pets[si].emote = Some("party".to_string());
                self.pets[si].emote_until = now_ms + 4_000;
                self.pets[si].happiness = self.pets[si].happiness.saturating_add(10).min(100);
                self.pets[si].energy = self.pets[si].energy.saturating_sub(4).max(10);
                self.pets[si].affection = self.pets[si].affection.saturating_add(2);
                self.pets[si].facing = if dst_x >= src_x { 1 } else { -1 };
                self.pets[si].vy = 160.0;
                self.pets[si].social_partner = Some(dst_id.clone());
                self.pets[si].bubble = Some(if zh {
                    format!("接住纸飞机呀，{dst_name}！")
                } else {
                    format!("Catch this paper plane, {dst_name}!")
                });
                self.pets[si].bubble_until = now_ms + 4_200;

                if di != si {
                    self.pets[di].sleep_manual = false;
                    self.pets[di].mood = "happy".to_string();
                    self.pets[di].emote = Some("heart".to_string());
                    self.pets[di].emote_until = now_ms + 4_000;
                    self.pets[di].happiness = self.pets[di].happiness.saturating_add(10).min(100);
                    self.pets[di].affection = self.pets[di].affection.saturating_add(2);
                    self.pets[di].facing = if src_x >= dst_x { 1 } else { -1 };
                    self.pets[di].vy = 180.0;
                    self.pets[di].social_partner = Some(src_id.clone());
                    self.pets[di].bubble = Some(if zh {
                        format!("收到 {src_name} 的击掌！开心 +10")
                    } else {
                        format!("High-five {src_name}! Joy +10")
                    });
                    self.pets[di].bubble_until = now_ms + 4_500;
                }

                let summary = if zh { "击掌纸飞机" } else { "High-five plane" };
                self.trigger_paper_plane(&src_id, &dst_id, summary, now_ms);
                self.repack_positions();
                Ok(if zh {
                    format!("{src_name} 与 {dst_name} 正在快乐互动")
                } else {
                    format!("{src_name} and {dst_name} are playing together")
                })
            }
            other => Err(format!("unknown pet interaction action `{other}`")),
        }
    }

    /// Fires a zero-LLM 2-pet friendly social dialogue when the 15-minute cooldown has elapsed.
    pub fn maybe_social_encounter(&mut self, lang: &str, now_ms: u64) -> bool {
        if self.focus_shield || self.pets.len() < 2 {
            return false;
        }
        if self.last_social_at > 0 && now_ms.saturating_sub(self.last_social_at) < SOCIAL_COOLDOWN_MS
        {
            return false;
        }
        self.last_social_at = now_ms;
        self.social_seq += 1;
        let zh = lang != "en";
        let partner_idx = 1 + ((self.social_seq as usize) % (self.pets.len() - 1));
        let partner_id = self.pets[partner_idx].pet_id.clone();
        let partner_name = self.pets[partner_idx].display_name.clone();
        let (pip_line, partner_line) = if zh {
            match self.social_seq % 3 {
                0 => (
                    format!("小鹊巡检：{partner_name} 状态稳定，一起加油～"),
                    "收到小鹊！正在随时待命，有任务随时丢纸飞机过来。".to_string(),
                ),
                1 => (
                    format!("给 {partner_name} 递一杯赛博热茶，注意护眼！"),
                    "谢谢小鹊！元气满满，继续守护代码库。".to_string(),
                ),
                _ => (
                    format!("小鹊巡检中：各位同伴状态稳定，{partner_name} 击个掌！"),
                    "啪！协作同步率 100%！".to_string(),
                ),
            }
        } else {
            match self.social_seq % 3 {
                0 => (
                    format!("Pip checking in — {partner_name} looking steady!"),
                    "Copy that Pip! Ready for the next paper-plane handoff.".to_string(),
                ),
                1 => (
                    format!("Fresh cyber-tea for {partner_name}!"),
                    "Thanks Pip! Recharge complete, standing by.".to_string(),
                ),
                _ => (
                    format!("High-five {partner_name}, all systems nominal!"),
                    "High-five! Sync at 100%.".to_string(),
                ),
            }
        };

        let pip_x = self.pets[0].x;
        let partner_x = self.pets[partner_idx].x;
        if let Some(pip) = self.pets.first_mut() {
            pip.bubble = Some(pip_line);
            pip.bubble_until = now_ms + 4_500;
            pip.emote = Some("sparkle".to_string());
            pip.emote_until = now_ms + 3_500;
            pip.facing = if partner_x >= pip_x { 1 } else { -1 };
            pip.social_partner = Some(partner_id);
        }
        if let Some(partner) = self.pets.get_mut(partner_idx) {
            if !partner.sleep_manual {
                partner.bubble = Some(partner_line);
                partner.bubble_until = now_ms + 4_800;
                partner.emote = Some("heart".to_string());
                partner.emote_until = now_ms + 3_500;
                partner.facing = if pip_x >= partner_x { 1 } else { -1 };
                partner.social_partner = Some("pip".to_string());
            }
        }
        self.repack_positions();
        true
    }

    /// Rate-limited `POST /api/pets/say` (automatically redacts secrets).
    pub fn say(&mut self, req: &PetSayRequest, now_ms: u64) -> Result<(), String> {
        let target_id = req.pet_id.as_deref().unwrap_or("pip");
        let pet = self
            .pets
            .iter_mut()
            .find(|p| p.pet_id == target_id || p.client == target_id)
            .ok_or_else(|| format!("NOT_FOUND: pet `{target_id}` not found on stage"))?;
        if pet.last_say_at > 0 && now_ms.saturating_sub(pet.last_say_at) < SAY_RATE_LIMIT_MS {
            return Err("RATE_LIMIT: pet speech rate limit exceeded (cooldown 1500ms)".to_string());
        }
        let duration = u64::from(req.duration_ms.unwrap_or(4000).clamp(1000, 12_000));
        let clean = tool_copy::redact_sensitive_args(req.text.trim());
        pet.bubble = Some(clean.chars().take(120).collect());
        pet.bubble_until = now_ms + duration;
        pet.last_say_at = now_ms;
        self.repack_positions();
        Ok(())
    }

    /// Triggers an explicit animation emote (`POST /api/pets/emote`) with automatic expiry.
    pub fn emote(&mut self, req: &PetEmoteRequest, now_ms: u64) -> Result<(), String> {
        let target_id = req.pet_id.as_deref().unwrap_or("pip");
        let pet = self
            .pets
            .iter_mut()
            .find(|p| p.pet_id == target_id || p.client == target_id)
            .ok_or_else(|| format!("NOT_FOUND: pet `{target_id}` not found on stage"))?;
        let clean = req.emote.trim().to_ascii_lowercase();
        if clean.is_empty() {
            pet.emote = None;
            pet.emote_until = 0;
            return Ok(());
        }
        pet.emote = Some(clean.clone());
        pet.emote_until = now_ms + 4_500;
        if matches!(clean.as_str(), "heart" | "snack" | "party" | "sparkle") && pet.mood != "waiting" {
            pet.sleep_manual = false;
            pet.mood = "happy".to_string();
        } else if matches!(clean.as_str(), "zzz" | "sleep") && pet.mood != "waiting" {
            pet.sleep_manual = true;
            pet.mood = "sleep".to_string();
            pet.emote_until = now_ms + 60_000;
        }
        Ok(())
    }

    pub fn stage_state(&self) -> PetStageState {
        PetStageState {
            focus_shield: self.focus_shield,
            pets: self.pets.clone(),
            active_planes: self.active_planes.clone(),
        }
    }

    pub fn snapshots(&self) -> Vec<PetStateSnapshot> {
        self.pets
            .iter()
            .map(|p| {
                let mut extra = HashMap::new();
                extra.insert("client".to_string(), p.client.clone());
                extra.insert("accentHex".to_string(), p.accent_hex.clone());
                if let Some(em) = &p.emote {
                    extra.insert("emote".to_string(), em.clone());
                }
                PetStateSnapshot {
                    pet_id: p.pet_id.clone(),
                    mood: p.mood.clone(),
                    x: p.x,
                    y: p.y,
                    bubble: p.bubble.clone(),
                    extra,
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use magpie_contracts::honesty::{OriginMode, SessionSource, SourceKind};

    fn sess(id: &str, client: &str, phase: SessionPhase) -> UnifiedSession {
        UnifiedSession {
            id: id.to_string(),
            environment_id: "env_1".to_string(),
            host_label: "pc".to_string(),
            client: client.to_string(),
            origin_mode: OriginMode::AttachedExternal,
            title: "Task".to_string(),
            project_path: "/repo".to_string(),
            worktree_path: None,
            phase,
            source: SessionSource {
                kind: SourceKind::Events,
                verified: true,
                observed_at: 1000,
            },
            unknown: None,
            last_seq: 1,
            updated_at: 1000,
        }
    }

    #[test]
    fn repulsion_prevents_overlap_and_respects_social_cooldown_and_rate_limit() {
        let mut dir = PetDirector::new(960.0);
        let sessions = vec![
            sess("s1", "claude", SessionPhase::Running),
            sess("s2", "codex", SessionPhase::Waiting),
            sess("s3", "dsh", SessionPhase::Idle),
        ];
        dir.sync_from_state(&sessions, &[], "zh", 10_000);
        assert_eq!(dir.stage_state().pets.len(), 4);

        // Verify 1D spacing invariant across all pets
        let mut xs: Vec<f64> = dir.stage_state().pets.iter().map(|p| p.x).collect();
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
        for w in xs.windows(2) {
            assert!(w[1] - w[0] >= MIN_PET_SPACING_PX - 0.5);
        }

        // Paper-plane handoff
        let plane = dir.trigger_paper_plane("claude", "codex", "Review tests", 11_000);
        assert_eq!(plane.from_pet, "agent:claude");
        assert_eq!(plane.to_pet, "agent:codex");

        // Social encounter cooldown (15 minutes)
        assert!(dir.maybe_social_encounter("zh", 1_000_000));
        assert!(!dir.maybe_social_encounter("zh", 1_000_000 + 60_000));
        assert!(dir.maybe_social_encounter("zh", 1_000_000 + SOCIAL_COOLDOWN_MS + 1));

        // Pet Control API rate limit
        dir.say(
            &PetSayRequest {
                pet_id: Some("pip".to_string()),
                text: "Hello!".to_string(),
                duration_ms: Some(3000),
                source_plugin: None,
            },
            2_000_000,
        )
        .unwrap();
        assert!(dir
            .say(
                &PetSayRequest {
                    pet_id: Some("pip".to_string()),
                    text: "Spam!".to_string(),
                    duration_ms: None,
                    source_plugin: None,
                },
                2_000_500,
            )
            .is_err());
    }

    #[test]
    fn companion_identity_has_zero_duplicate_yuban_fallback() {
        let known = [
            "pip",
            "claude",
            "codex",
            "dsh",
            "antigravity",
            "opencode",
            "gemini",
            "qwen",
            "cursor",
            "cline",
        ];
        let mut zh_names = std::collections::HashSet::new();
        for c in known {
            let (zh_name, accent) = companion_identity(c, "zh");
            let (en_name, _) = companion_identity(c, "en");
            assert!(!zh_name.contains("羽伴"), "unexpected 羽伴 for {c}");
            assert!(!en_name.is_empty());
            assert!(accent.starts_with('#'));
            assert!(zh_names.insert(zh_name), "duplicate name for {c}");
        }

        let (ws_zh, _) = companion_identity("windsurf", "zh");
        let (ws_en, _) = companion_identity("windsurf", "en");
        let (aider_zh, _) = companion_identity("aider", "zh");
        assert_eq!(ws_zh, "Windsurf · 协作");
        assert_eq!(ws_en, "Windsurf · Collab");
        assert_eq!(aider_zh, "Aider · 协作");
        assert_ne!(ws_zh, aider_zh);
    }

    #[test]
    fn sync_from_state_only_summons_active_or_recent_sessions() {
        let mut dir = PetDirector::new(960.0);
        let now_ms = 2_000_000;

        let mut stale_1 = sess("s_stale_1", "claude", SessionPhase::Idle);
        stale_1.updated_at = 1_000;
        let mut stale_2 = sess("s_stale_2", "codex", SessionPhase::Ended);
        stale_2.updated_at = 2_000;
        let mut stale_3 = sess("s_stale_3", "gemini", SessionPhase::Idle);
        stale_3.updated_at = now_ms - RECENT_SESSION_WINDOW_MS - 1;
        let mut recent_idle = sess("s_recent", "qwen", SessionPhase::Idle);
        recent_idle.updated_at = now_ms - 120_000;
        let mut active_run = sess("s_run", "cursor", SessionPhase::Running);
        active_run.updated_at = 1_000;
        let mut active_wait = sess("s_wait", "cline", SessionPhase::Waiting);
        active_wait.updated_at = 1_000;

        dir.sync_from_state(
            &[stale_1, stale_2, stale_3, recent_idle, active_run, active_wait],
            &[],
            "zh",
            now_ms,
        );

        let ids: Vec<String> = dir
            .stage_state()
            .pets
            .into_iter()
            .map(|p| p.pet_id)
            .collect();
        assert_eq!(
            ids,
            vec![
                "pip".to_string(),
                "agent:cursor".to_string(),
                "agent:cline".to_string(),
                "agent:qwen".to_string(),
            ]
        );
    }

    #[test]
    fn paper_plane_status_and_tick_physics_idle_vs_motion() {
        let mut dir = PetDirector::new(960.0);

        // Strict 0-CPU idle: no working pets, no planes, no expiring bubbles
        assert!(!dir.tick_physics(0.1, 10_000));

        // Failed plane flight sets delivered=false and ticks until duration expires
        let failed_plane = dir.trigger_paper_plane_with_status(
            "pip",
            "claude",
            "TOKEN=secret123 handoff",
            false,
            10_000,
        );
        assert!(!failed_plane.delivered);
        assert!(!failed_plane.summary.contains("secret123"));
        assert!(failed_plane.summary.contains("[REDACTED]"));

        assert!(dir.tick_physics(0.1, 11_000));
        assert_eq!(dir.stage_state().active_planes.len(), 1);
        // Expiration tick returns true and removes expired plane
        assert!(dir.tick_physics(0.1, 13_000));
        assert!(dir.stage_state().active_planes.is_empty());
        // Next tick with idle stage returns false again
        assert!(!dir.tick_physics(0.1, 13_100));

        // Working pets move, bounce/repel >= MIN_PET_SPACING_PX, and return true
        let s1 = sess("s1", "claude", SessionPhase::Running);
        let s2 = sess("s2", "codex", SessionPhase::Running);
        dir.sync_from_state(&[s1, s2], &[], "zh", 20_000);
        assert!(dir.tick_physics(0.1, 20_100));
        let mut xs: Vec<f64> = dir.stage_state().pets.iter().map(|p| p.x).collect();
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
        for w in xs.windows(2) {
            assert!(w[1] - w[0] >= MIN_PET_SPACING_PX - 0.5);
        }

        // Focus shield pauses motion -> returns false when no planes/expiring bubbles
        dir.set_focus_shield(true);
        assert!(!dir.tick_physics(0.1, 20_200));
        dir.set_focus_shield(false);
        assert!(dir.maybe_social_encounter("zh", 2_000_000));
    }

    #[test]
    fn tool_copy_redacts_secrets_translates_verbs_and_settles_completions() {
        let raw = "API_KEY=abc123 TOKEN=\"tok_999\" SECRET=sec1 PASSWORD='pw!' SESSDATA=cookie_val Authorization: Bearer jwt.token.here sk-proj-99887766 disk-0";
        let redacted = tool_copy::redact_sensitive_args(raw);
        for leak in [
            "abc123",
            "tok_999",
            "sec1",
            "pw!",
            "cookie_val",
            "jwt.token.here",
            "sk-proj-99887766",
        ] {
            assert!(!redacted.contains(leak), "leaked secret `{leak}` in `{redacted}`");
        }
        assert!(redacted.contains("disk-0"));
        assert!(redacted.contains("Bearer [REDACTED]"));

        // 14+ deterministic tool/shell verbs
        let cases = [
            ("edit", "src/lib.rs", "zh", "改写文件"),
            ("read", "src/main.rs", "en", "Reading files"),
            ("grep", "fn main", "zh", "检索线索"),
            ("bash", "git commit -m 'init'", "en", "Committing changes"),
            ("bash", "git push origin main", "zh", "推送分支"),
            ("bash", "cargo test -p magpie-pets", "zh", "Rust 测试"),
            ("bash", "npm test", "en", "Running test suite"),
            ("build", "cargo build --release", "zh", "构建编译"),
            ("bash", "echo TOKEN=xyz", "zh", "终端命令"),
            ("sql", "SELECT * FROM runs", "en", "SQL query"),
            ("deploy", "vercel --prod", "zh", "部署"),
            ("fetch", "https://example.com", "en", "Fetching remote data"),
            ("approval", "#10 allow", "zh", "审批"),
            ("ask", "Choose target", "en", "Asking for input"),
        ];
        for (tool, detail, lang, expected_sub) in cases {
            let speech = tool_copy::translate_tool_speech(tool, detail, lang);
            assert!(
                speech.contains(expected_sub),
                "expected `{expected_sub}` in `{speech}` for ({tool}, {detail})"
            );
            assert!(!speech.contains("xyz"));
        }

        // 1500ms completion settle window
        let mut settler = tool_copy::CompletionSettler::new();
        settler.schedule_completion("s1", 10_000);
        settler.schedule_completion("s2", 10_000);
        assert!(settler.cancel_completion("s2"));
        assert!(settler.poll_settled(11_499).is_empty());
        assert_eq!(settler.poll_settled(11_500), vec!["s1".to_string()]);
        assert!(settler.poll_settled(12_000).is_empty());
    }

    #[test]
    fn pet_2d_throw_gravity_bounce_care_and_multi_pet_play() {
        let mut dir = PetDirector::new(960.0);

        // Summon companion, pet, feed, sleep, wake, play
        dir.interact(None, "summon", None, Some("claude"), "zh", 1_000)
            .unwrap();
        assert_eq!(dir.stage_state().pets.len(), 2);

        dir.interact(Some("pip"), "pet", None, None, "zh", 2_000)
            .unwrap();
        let pip = &dir.stage_state().pets[0];
        assert_eq!(pip.mood, "happy");
        assert_eq!(pip.emote.as_deref(), Some("heart"));
        assert_eq!(pip.affection, 1);

        dir.interact(Some("pip"), "feed", None, None, "zh", 3_000)
            .unwrap();
        assert_eq!(dir.stage_state().pets[0].energy, 100);

        dir.interact(Some("pip"), "sleep", None, None, "zh", 4_000)
            .unwrap();
        assert_eq!(dir.stage_state().pets[0].mood, "sleep");

        dir.interact(Some("pip"), "wake", None, None, "zh", 5_000)
            .unwrap();
        assert_eq!(dir.stage_state().pets[0].mood, "happy");

        dir.interact(Some("pip"), "play", Some("agent:claude"), None, "zh", 6_000)
            .unwrap();
        assert_eq!(dir.stage_state().active_planes.len(), 1);
        assert_eq!(dir.stage_state().active_planes[0].from_pet, "pip");
        assert_eq!(dir.stage_state().active_planes[0].to_pet, "agent:claude");

        // 2D throw & gravity settling
        dir.move_pet("pip", 300.0, 90.0, Some(260.0), Some(240.0), 7_000)
            .unwrap();
        assert!(dir.has_airborne_pets());
        let mut t = 7_000;
        for _ in 0..80 {
            t += 50;
            dir.tick_physics(0.05, t);
        }
        let landed = &dir.stage_state().pets[0];
        assert!(landed.y <= 0.1, "expected landed pet, y={}", landed.y);
        assert!(!dir.has_airborne_pets());

        // Distinct collab paper plane even for generic coordinator -> reviewer strings
        let p = dir.trigger_paper_plane("coordinator", "reviewer", "audit", 99_000);
        assert_ne!(p.from_pet, p.to_pet);
    }

    #[test]
    fn semantic_tool_bubbles_and_six_tier_quota_panic_work_honestly() {
        let b1 = tool_copy::format_semantic_tool_bubble(
            "read_file",
            "crates/magpie-core/src/computer_use.rs TOKEN=secret_val",
            "zh",
        );
        assert!(b1.contains("computer_use.rs"));
        assert!(!b1.contains("secret_val"));

        let b2 = tool_copy::format_semantic_tool_bubble("write_file", "apps/cockpit-ui/src/views/HudView.tsx", "zh");
        assert!(b2.contains("HudView.tsx"));

        let b3 = tool_copy::format_semantic_tool_bubble("run_shell", "git push origin main", "zh");
        assert!(b3.contains("推上去"));

        // 6-tier quota panic (every 20% + exact 0% empty; None stays None!)
        assert!(tool_copy::classify_quota_panic_tier(None, "zh").is_none());
        assert_eq!(tool_copy::classify_quota_panic_tier(Some(95), "zh").unwrap().tier, 0);
        assert_eq!(tool_copy::classify_quota_panic_tier(Some(72), "zh").unwrap().tier, 1);
        assert_eq!(tool_copy::classify_quota_panic_tier(Some(50), "zh").unwrap().tier, 2);
        assert_eq!(tool_copy::classify_quota_panic_tier(Some(30), "zh").unwrap().tier, 3);
        assert_eq!(tool_copy::classify_quota_panic_tier(Some(10), "zh").unwrap().tier, 4);
        assert_eq!(tool_copy::classify_quota_panic_tier(Some(0), "zh").unwrap().tier, 5);

        let mut dir = PetDirector::new(960.0);
        let said = dir.announce_tool_activity(Some("pip"), "read_file", "src/main.rs", "zh", Some(5_000), 10_000);
        assert!(said.contains("main.rs"));
        assert_eq!(dir.stage_state().pets[0].tts_hold_until, 15_000);

        let q = dir.update_quota_panic(Some(12), "zh", true, 12_000).unwrap();
        assert_eq!(q.tier, 4);
        assert_eq!(dir.stage_state().pets[0].quota_tier, Some(4));
        assert_eq!(dir.stage_state().pets[0].quota_label.as_deref(), Some("袋空如洗"));

        // Unknown quota clears panic state honestly
        assert!(dir.update_quota_panic(None, "zh", false, 13_000).is_none());
        assert_eq!(dir.stage_state().pets[0].quota_tier, None);
    }
}
