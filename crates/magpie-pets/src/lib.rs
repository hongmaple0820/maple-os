pub mod petpack;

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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaperPlaneFlight {
    pub id: String,
    pub from_pet: String,
    pub to_pet: String,
    pub summary: String,
    pub started_at: u64,
    pub duration_ms: u64,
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
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub bubble: Option<String>,
    pub bubble_x: f64,
    pub bubble_until: u64,
    pub last_say_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PetStageState {
    pub focus_shield: bool,
    pub pets: Vec<PetActor>,
    pub active_planes: Vec<PaperPlaneFlight>,
}

fn companion_meta(client: &str, lang: &str) -> (&'static str, &'static str) {
    let zh = lang != "en";
    match client {
        "claude" => (if zh { "赤羽 · Claude" } else { "Crimson · Claude" }, "#f59e0b"),
        "codex" => (if zh { "蓝羽 · Codex" } else { "Cobalt · Codex" }, "#60a5fa"),
        "dsh" => (if zh { "墨羽 · DSH" } else { "Jade · DSH" }, "#34d399"),
        "antigravity" => (if zh { "星羽 · AGY" } else { "Violet · AGY" }, "#a78bfa"),
        "opencode" => (if zh { "青羽 · OpenCode" } else { "Teal · OpenCode" }, "#2dd4bf"),
        _ => (if zh { "羽伴" } else { "Companion" }, "#94a3b8"),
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
}

impl Default for PetDirector {
    fn default() -> Self {
        Self::new(960.0)
    }
}

impl PetDirector {
    pub fn new(strip_width: f64) -> Self {
        let pip = PetActor {
            pet_id: "pip".to_string(),
            client: "pip".to_string(),
            display_name: "小鹊 · Pip".to_string(),
            accent_hex: "#34d399".to_string(),
            mood: "idle".to_string(),
            emote: None,
            x: (strip_width * 0.5).max(80.0),
            y: 0.0,
            vx: 18.0,
            bubble: None,
            bubble_x: (strip_width * 0.5).max(80.0),
            bubble_until: 0,
            last_say_at: 0,
        };
        Self {
            strip_width,
            focus_shield: false,
            last_social_at: 0,
            pets: vec![pip],
            active_planes: Vec::new(),
            plane_seq: 0,
        }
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

    /// Synchronizes formation from real `UnifiedSession[]` and `ApprovalAsk[]` (max 6 pets).
    pub fn sync_from_state(
        &mut self,
        sessions: &[UnifiedSession],
        asks: &[ApprovalAsk],
        lang: &str,
        now_ms: u64,
    ) {
        let mut active_clients: Vec<String> = Vec::new();
        for s in sessions {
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
            if !active_clients.contains(&s.client) {
                active_clients.push(s.client.clone());
            }
        }
        active_clients.truncate(MAX_STAGE_PETS - 1);

        let existing: HashMap<String, PetActor> = self
            .pets
            .drain(..)
            .map(|p| (p.pet_id.clone(), p))
            .collect();

        let pending_count = asks
            .iter()
            .filter(|a| a.status == AskStatus::Pending)
            .count();
        let running_count = sessions
            .iter()
            .filter(|s| s.phase == SessionPhase::Running)
            .count();

        let mut next_pets = Vec::new();
        let mut pip = existing.get("pip").cloned().unwrap_or_else(|| PetActor {
            pet_id: "pip".to_string(),
            client: "pip".to_string(),
            display_name: "小鹊 · Pip".to_string(),
            accent_hex: "#34d399".to_string(),
            mood: "idle".to_string(),
            emote: None,
            x: 120.0,
            y: 0.0,
            vx: 16.0,
            bubble: None,
            bubble_x: 120.0,
            bubble_until: 0,
            last_say_at: 0,
        });
        pip.mood = if pending_count > 0 {
            "waiting".to_string()
        } else if running_count > 0 {
            "working".to_string()
        } else {
            "idle".to_string()
        };
        if pip.bubble_until > 0 && now_ms > pip.bubble_until {
            pip.bubble = None;
            pip.bubble_until = 0;
        }
        next_pets.push(pip);

        for (idx, client) in active_clients.iter().enumerate() {
            let pet_id = format!("agent:{client}");
            let (name, hex) = companion_meta(client, lang);
            let mut actor = existing.get(&pet_id).cloned().unwrap_or_else(|| PetActor {
                pet_id: pet_id.clone(),
                client: client.clone(),
                display_name: name.to_string(),
                accent_hex: hex.to_string(),
                mood: "idle".to_string(),
                emote: None,
                x: 180.0 + (idx as f64) * 110.0,
                y: 0.0,
                vx: if idx % 2 == 0 { 14.0 } else { -14.0 },
                bubble: None,
                bubble_x: 180.0 + (idx as f64) * 110.0,
                bubble_until: 0,
                last_say_at: 0,
            });
            actor.display_name = name.to_string();
            actor.accent_hex = hex.to_string();

            let client_waiting = sessions
                .iter()
                .any(|s| s.client == *client && s.phase == SessionPhase::Waiting)
                || asks.iter().any(|a| {
                    a.status == AskStatus::Pending
                        && sessions
                            .iter()
                            .any(|s| s.id == a.session_id && s.client == *client)
                });
            let client_running = sessions
                .iter()
                .any(|s| s.client == *client && s.phase == SessionPhase::Running);

            actor.mood = if client_waiting {
                "waiting".to_string()
            } else if client_running {
                "working".to_string()
            } else {
                "idle".to_string()
            };
            if actor.bubble_until > 0 && now_ms > actor.bubble_until {
                actor.bubble = None;
                actor.bubble_until = 0;
            }
            next_pets.push(actor);
        }

        self.pets = next_pets;
        self.repack_positions();
        self.active_planes
            .retain(|p| now_ms.saturating_sub(p.started_at) <= p.duration_ms);
    }

    pub fn tick_physics(&mut self, dt_sec: f64, now_ms: u64) {
        let dt = dt_sec.clamp(0.0, 0.2);
        let max_x = (self.strip_width - 56.0).max(56.0);
        for pet in &mut self.pets {
            if matches!(pet.mood.as_str(), "idle" | "working") && !self.focus_shield {
                pet.x += pet.vx * dt;
                if pet.x <= 56.0 {
                    pet.x = 56.0;
                    pet.vx = pet.vx.abs();
                } else if pet.x >= max_x {
                    pet.x = max_x;
                    pet.vx = -pet.vx.abs();
                }
            }
            if pet.bubble_until > 0 && now_ms > pet.bubble_until {
                pet.bubble = None;
                pet.bubble_until = 0;
            }
        }
        // Elastic collision impulse when two pets overlap
        for i in 0..self.pets.len() {
            for j in (i + 1)..self.pets.len() {
                if (self.pets[i].x - self.pets[j].x).abs() < MIN_PET_SPACING_PX {
                    let v_i = self.pets[i].vx;
                    self.pets[i].vx = self.pets[j].vx;
                    self.pets[j].vx = v_i;
                }
            }
        }
        self.repack_positions();
        self.active_planes
            .retain(|p| now_ms.saturating_sub(p.started_at) <= p.duration_ms);
    }

    fn repack_positions(&mut self) {
        let mut xs: Vec<f64> = self.pets.iter().map(|p| p.x).collect();
        resolve_1d_repulsion(&mut xs, MIN_PET_SPACING_PX, self.strip_width, 56.0);
        for (pet, x) in self.pets.iter_mut().zip(xs.into_iter()) {
            pet.x = x;
            pet.bubble_x = x;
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

    /// Triggers a deterministic paper-plane handoff between two agents (zero LLM cost).
    pub fn trigger_paper_plane(
        &mut self,
        from_client: &str,
        to_client: &str,
        summary: &str,
        now_ms: u64,
    ) -> PaperPlaneFlight {
        self.plane_seq += 1;
        let from_id = if self.pets.iter().any(|p| p.client == from_client) {
            format!("agent:{from_client}")
        } else {
            "pip".to_string()
        };
        let to_id = if self.pets.iter().any(|p| p.client == to_client) {
            format!("agent:{to_client}")
        } else {
            "pip".to_string()
        };
        let flight = PaperPlaneFlight {
            id: format!("plane-{}", self.plane_seq),
            from_pet: from_id,
            to_pet: to_id,
            summary: summary.chars().take(64).collect(),
            started_at: now_ms,
            duration_ms: 2_400,
        };
        self.active_planes.push(flight.clone());
        flight
    }

    /// Fires a zero-LLM friendly encounter bubble only when the 15-minute cooldown has elapsed.
    pub fn maybe_social_encounter(&mut self, lang: &str, now_ms: u64) -> bool {
        if self.focus_shield || self.pets.len() < 2 {
            return false;
        }
        if self.last_social_at > 0 && now_ms.saturating_sub(self.last_social_at) < SOCIAL_COOLDOWN_MS
        {
            return false;
        }
        self.last_social_at = now_ms;
        let line = if lang == "en" {
            "Pip checking in — all companions look steady!"
        } else {
            "小鹊巡检中：各位同伴状态稳定，有事随时喊我～"
        };
        if let Some(pip) = self.pets.first_mut() {
            pip.bubble = Some(line.to_string());
            pip.bubble_until = now_ms + 4_000;
        }
        self.repack_positions();
        true
    }

    /// Rate-limited `POST /api/pets/say`.
    pub fn say(&mut self, req: &PetSayRequest, now_ms: u64) -> Result<(), String> {
        let target_id = req.pet_id.as_deref().unwrap_or("pip");
        let pet = self
            .pets
            .iter_mut()
            .find(|p| p.pet_id == target_id || p.client == target_id)
            .ok_or_else(|| format!("pet `{target_id}` not found on stage"))?;
        if pet.last_say_at > 0 && now_ms.saturating_sub(pet.last_say_at) < SAY_RATE_LIMIT_MS {
            return Err("pet speech rate limit exceeded (cooldown 1500ms)".to_string());
        }
        let duration = u64::from(req.duration_ms.unwrap_or(4000).clamp(1000, 12_000));
        pet.bubble = Some(req.text.trim().chars().take(120).collect());
        pet.bubble_until = now_ms + duration;
        pet.last_say_at = now_ms;
        self.repack_positions();
        Ok(())
    }

    /// Triggers an explicit animation emote (`POST /api/pets/emote`).
    pub fn emote(&mut self, req: &PetEmoteRequest, _now_ms: u64) -> Result<(), String> {
        let target_id = req.pet_id.as_deref().unwrap_or("pip");
        let pet = self
            .pets
            .iter_mut()
            .find(|p| p.pet_id == target_id || p.client == target_id)
            .ok_or_else(|| format!("pet `{target_id}` not found on stage"))?;
        pet.emote = Some(req.emote.trim().to_string());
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
}
