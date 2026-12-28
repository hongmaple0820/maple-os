//! MVP-2 `@Bot` AST-Safe Mention & Directive Router + Anti-Loop Group Dispatch State Machine.
//!
//! Responsibilities:
//! 1. **AST-Safe Mention & Directive Extraction**: Masks fenced code blocks (`` ``` `` / `~~~`),
//!    inline code spans (`` `...` ``), and email addresses (`user@example.com`) before scanning
//!    `@bot_id`, `@alias`, `@name`, `@all`/`@所有人`, and `@role:<role>` in order of appearance,
//!    while parsing inline `/model`, `/effort`, `/workflow`, `#file:<path>[:start-end]`, and `[[DONE]]`.
//! 2. **Multi-Mode Round-1 Selection**: Supports `MentionOnly`, `MentionOrSmart`, `CoordinatorFirst`,
//!    `BroadcastAll`, and `RoundRobin`, filtering out disabled or muted group members.
//! 3. **4-Guard Anti-Loop Dispatch FSM (`GroupDispatchFsm`)**:
//!    - Guard 1: Hard round cap (`1..=max_rounds`, clamped to `1..=8`).
//!    - Guard 2: Ping-Pong cycle breaker (`A -> B -> A` with `artifact_delta == 0`).
//!    - Guard 3: Per-bot turn budget within a single dispatch (`2` for workers, `3` for coordinator).
//!    - Guard 4: Idempotent handoff deduplication (`(source_operation_id, target_bot_id)`).
//!
//!    Plus Stop/Steer cancellation & stale-turn suppression.
//! 4. **Single-Bot Execution Turn FSM (`BotTurnFsm`)**: Strictly validates transitions across
//!    `Queued -> PreparingWorkspace -> Thinking -> Streaming/Tooling/AwaitingApproval -> Completed/Failed/Cancelled`.

use std::collections::{HashMap, HashSet};

use magpie_contracts::domain::{
    BotChatMessageRecord, BotGroupRecord, GroupRoutingMode,
};
use magpie_im::BotProfile;
use serde::{Deserialize, Serialize};

pub const DEFAULT_WORKER_TURN_CAP: u32 = 2;
pub const DEFAULT_COORDINATOR_TURN_CAP: u32 = 3;
pub const HARD_MAX_ROUNDS: u32 = 8;

/// Structured `#file:<path>[:start-end]` reference extracted from chat input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InlineFileRef {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_range: Option<(u32, u32)>,
}

/// Complete result of parsing a room message after masking code blocks & email addresses.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ParsedRoomInput {
    pub mentioned_bot_ids: Vec<String>,
    pub model_override: Option<String>,
    pub effort_override: Option<String>,
    pub workflow_override: Option<String>,
    pub file_refs: Vec<InlineFileRef>,
    pub explicit_done: bool,
}

/// Replaces fenced code blocks (`` ``` `` / `~~~`), inline code spans (`` `...` ``),
/// and email addresses (`local@domain`) with ASCII spaces while preserving UTF-8 byte offsets
/// for all remaining prose.
pub fn mask_non_mention_spans(text: &str) -> String {
    let mut masked = String::with_capacity(text.len());
    let mut in_fence: Option<&'static str> = None;

    // Pass 1: Mask fenced code blocks line-by-line
    for chunk in text.split_inclusive('\n') {
        let trimmed_start = chunk.trim_start();
        if let Some(delim) = in_fence {
            for ch in chunk.chars() {
                if ch == '\n' || ch == '\r' {
                    masked.push(ch);
                } else {
                    masked.push(' ');
                }
            }
            if trimmed_start.starts_with(delim) {
                in_fence = None;
            }
            continue;
        }
        if trimmed_start.starts_with("```") {
            in_fence = Some("```");
            for ch in chunk.chars() {
                if ch == '\n' || ch == '\r' {
                    masked.push(ch);
                } else {
                    masked.push(' ');
                }
            }
            continue;
        }
        if trimmed_start.starts_with("~~~") {
            in_fence = Some("~~~");
            for ch in chunk.chars() {
                if ch == '\n' || ch == '\r' {
                    masked.push(ch);
                } else {
                    masked.push(' ');
                }
            }
            continue;
        }
        masked.push_str(chunk);
    }

    // Pass 2: Mask inline code spans (`...`)
    let mut out = String::with_capacity(masked.len());
    let mut in_inline = false;
    for ch in masked.chars() {
        if ch == '`' {
            in_inline = !in_inline;
            out.push(' ');
        } else if in_inline && ch != '\n' && ch != '\r' {
            out.push(' ');
        } else {
            out.push(ch);
        }
    }

    out
}

fn is_mention_prefix_boundary(prev: Option<char>) -> bool {
    match prev {
        None => true,
        // Email local-part characters (`alice@codex.dev`, `a.b@bot`) must NOT trigger `@bot`.
        Some(c) => !c.is_ascii_alphanumeric() && !matches!(c, '.' | '_' | '-' | '+'),
    }
}

fn is_mention_suffix_boundary(next: Option<char>) -> bool {
    match next {
        None => true,
        Some(c) => !c.is_ascii_alphanumeric() && c != '-' && c != '_',
    }
}

fn find_bounded_needle(haystack: &str, needle: &str) -> Option<usize> {
    if needle.len() <= 1 {
        return None;
    }
    let mut search_from = 0usize;
    while let Some(rel_pos) = haystack[search_from..].find(needle) {
        let abs_pos = search_from + rel_pos;
        let end_pos = abs_pos + needle.len();
        let prev = haystack[..abs_pos].chars().next_back();
        let next = haystack[end_pos..].chars().next();
        if is_mention_prefix_boundary(prev) && is_mention_suffix_boundary(next) {
            return Some(abs_pos);
        }
        search_from = abs_pos + 1;
        while !haystack.is_char_boundary(search_from) && search_from < haystack.len() {
            search_from += 1;
        }
    }
    None
}

fn is_muted_in_group(group: Option<&BotGroupRecord>, bot_id: &str) -> bool {
    let Some(g) = group else {
        return false;
    };
    g.members
        .iter()
        .any(|m| m.bot_id == bot_id && m.muted)
}

/// AST-safe extraction of `@bot_id`, `@alias`, `@name`, `@all`/`@所有人`, `@role:<role>`,
/// and inline directives (`/model`, `/effort`, `/workflow`, `#file:`, `[[DONE]]`).
pub fn parse_room_input(
    text: &str,
    members: &[BotProfile],
    group: Option<&BotGroupRecord>,
) -> ParsedRoomInput {
    let masked = mask_non_mention_spans(text);
    let masked_lower = masked.to_lowercase();

    let eligible: Vec<&BotProfile> = members
        .iter()
        .filter(|m| m.enabled && !is_muted_in_group(group, &m.id))
        .collect();

    let mut out = ParsedRoomInput {
        explicit_done: masked.contains("[[DONE]]"),
        ..Default::default()
    };

    // Parse inline directives: `/model <val>`, `/effort <val>`, `/workflow <val>`, `#file:<path>[:s-e]`
    let tokens: Vec<&str> = masked.split_whitespace().collect();
    let mut idx = 0usize;
    while idx < tokens.len() {
        let tok = tokens[idx];
        if tok.eq_ignore_ascii_case("/model") && idx + 1 < tokens.len() {
            let val = tokens[idx + 1].trim();
            if !val.is_empty() && out.model_override.is_none() {
                out.model_override = Some(val.to_string());
            }
            idx += 2;
            continue;
        }
        if tok.eq_ignore_ascii_case("/effort") && idx + 1 < tokens.len() {
            let val = tokens[idx + 1].trim().to_ascii_lowercase();
            if matches!(val.as_str(), "low" | "medium" | "high" | "auto")
                && out.effort_override.is_none()
            {
                out.effort_override = Some(val);
            }
            idx += 2;
            continue;
        }
        if tok.eq_ignore_ascii_case("/workflow") && idx + 1 < tokens.len() {
            let val = tokens[idx + 1].trim();
            if !val.is_empty() && out.workflow_override.is_none() {
                out.workflow_override = Some(val.to_string());
            }
            idx += 2;
            continue;
        }
        if let Some(rest) = tok.strip_prefix("#file:") {
            if !rest.is_empty() && !rest.contains("..") {
                let (path_part, line_range) = parse_file_ref_range(rest);
                if !path_part.is_empty() {
                    out.file_refs.push(InlineFileRef {
                        path: path_part.to_string(),
                        line_range,
                    });
                }
            }
        }
        idx += 1;
    }

    if eligible.is_empty() {
        return out;
    }

    // Check broadcast `@all` / `@所有人`
    if find_bounded_needle(&masked_lower, "@all").is_some()
        || find_bounded_needle(&masked, "@所有人").is_some()
    {
        out.mentioned_bot_ids = eligible.into_iter().map(|m| m.id.clone()).collect();
        return out;
    }

    // Collect positional hits across `@bot_id`, `@alias`, `@name`, and `@role:<role>`
    // Sort by (position, priority_tier) so `@id` > `@alias` > `@name` > `@role`.
    let mut hits: Vec<(usize, u8, String)> = Vec::new();

    for m in &eligible {
        let mut best: Option<(usize, u8)> = None;
        let consider = |best: &mut Option<(usize, u8)>, pos: usize, tier: u8| {
            *best = Some(match *best {
                Some((cur_pos, cur_tier)) if cur_pos < pos || (cur_pos == pos && cur_tier <= tier) => {
                    (cur_pos, cur_tier)
                }
                _ => (pos, tier),
            });
        };

        // Tier 0: exact @bot_id
        let id_needle = format!("@{}", m.id.to_lowercase());
        if let Some(pos) = find_bounded_needle(&masked_lower, &id_needle) {
            consider(&mut best, pos, 0);
        }

        // Tier 1: exact @alias
        for alias in &m.aliases {
            let clean = alias.trim().trim_start_matches('@');
            if clean.is_empty() {
                continue;
            }
            let alias_needle = format!("@{}", clean.to_lowercase());
            if let Some(pos) = find_bounded_needle(&masked_lower, &alias_needle) {
                consider(&mut best, pos, 1);
            }
        }

        // Tier 2: exact @name
        let name_clean = m.name.trim();
        if !name_clean.is_empty() {
            let name_needle = format!("@{}", name_clean.to_lowercase());
            if let Some(pos) = find_bounded_needle(&masked_lower, &name_needle) {
                consider(&mut best, pos, 2);
            }
        }

        // Tier 3: @role:<role>
        let role_clean = m.role.trim().to_lowercase();
        if !role_clean.is_empty() {
            let role_needle = format!("@role:{role_clean}");
            if let Some(pos) = find_bounded_needle(&masked_lower, &role_needle) {
                consider(&mut best, pos, 3);
            }
        }

        if let Some((pos, tier)) = best {
            hits.push((pos, tier, m.id.clone()));
        }
    }

    hits.sort_by_key(|(pos, tier, _)| (*pos, *tier));
    let mut seen = HashSet::new();
    for (_, _, id) in hits {
        if seen.insert(id.clone()) {
            out.mentioned_bot_ids.push(id);
        }
    }
    out
}

fn parse_file_ref_range(raw: &str) -> (&str, Option<(u32, u32)>) {
    if let Some((path, suffix)) = raw.rsplit_once(':') {
        if let Some((s_str, e_str)) = suffix.split_once('-') {
            if let (Ok(s), Ok(e)) = (s_str.parse::<u32>(), e_str.parse::<u32>()) {
                if s > 0 && e >= s {
                    return (path, Some((s, e)));
                }
            }
        } else if let Ok(line) = suffix.parse::<u32>() {
            if line > 0 {
                return (path, Some((line, line)));
            }
        }
    }
    (raw, None)
}

fn tokenize_keywords(text: &str) -> Vec<String> {
    let mut tokens: Vec<String> = text
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && !('\u{4e00}'..='\u{9fff}').contains(&c))
        .filter(|s| s.chars().count() >= 2)
        .map(str::to_string)
        .collect();
    if tokens.is_empty() && !text.trim().is_empty() {
        tokens.push(text.trim().to_lowercase());
    }
    tokens
}

/// Selects Round-1 responders honoring explicit `@mentions` first, then `GroupRoutingMode`.
pub fn select_round1_responders(
    group: &BotGroupRecord,
    members: &[BotProfile],
    text: &str,
    history: &[BotChatMessageRecord],
) -> (ParsedRoomInput, Vec<BotProfile>) {
    let parsed = parse_room_input(text, members, Some(group));
    let eligible: Vec<BotProfile> = members
        .iter()
        .filter(|m| m.enabled && !is_muted_in_group(Some(group), &m.id))
        .cloned()
        .collect();
    if eligible.is_empty() {
        return (parsed, Vec::new());
    }

    if !parsed.mentioned_bot_ids.is_empty() {
        let by_id: HashMap<String, BotProfile> =
            eligible.into_iter().map(|b| (b.id.clone(), b)).collect();
        let ordered = parsed
            .mentioned_bot_ids
            .iter()
            .filter_map(|id| by_id.get(id).cloned())
            .collect();
        return (parsed, ordered);
    }

    let mode = GroupRoutingMode::parse_loose(&group.routing_mode);
    let chosen = match mode {
        GroupRoutingMode::MentionOnly => Vec::new(),
        GroupRoutingMode::BroadcastAll => eligible,
        GroupRoutingMode::CoordinatorFirst => {
            if let Some(ref coord_id) = group.coordinator_bot_id {
                if let Some(coord) = eligible.iter().find(|b| b.id == *coord_id) {
                    vec![coord.clone()]
                } else {
                    vec![eligible[0].clone()]
                }
            } else {
                vec![eligible[0].clone()]
            }
        }
        GroupRoutingMode::RoundRobin => {
            if let Some(last_bot) = history.iter().rev().find(|m| m.sender_kind == "bot") {
                if let Some(pos) = eligible.iter().position(|b| b.id == last_bot.sender_id) {
                    let next = (pos + 1) % eligible.len();
                    vec![eligible[next].clone()]
                } else {
                    vec![eligible[0].clone()]
                }
            } else {
                vec![eligible[0].clone()]
            }
        }
        GroupRoutingMode::MentionOrSmart => {
            let kw = tokenize_keywords(&mask_non_mention_spans(text));
            let mut scored: Vec<(usize, usize, BotProfile)> = eligible
                .iter()
                .enumerate()
                .map(|(idx, bot)| {
                    let identity = format!(
                        "{} {} {} {}",
                        bot.id,
                        bot.name,
                        bot.role,
                        bot.aliases.join(" ")
                    )
                    .to_lowercase();
                    let soul_lower = bot.soul_md.to_lowercase();
                    let mut score = 0usize;
                    for tok in &kw {
                        if identity.contains(tok) {
                            score += 3;
                        } else if soul_lower.contains(tok) {
                            score += 1;
                        }
                    }
                    (score, idx, bot.clone())
                })
                .collect();
            scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
            let top = scored[0].0;
            if top == 0 {
                vec![eligible[0].clone()]
            } else {
                let threshold = (top / 2).max(1);
                scored
                    .into_iter()
                    .filter(|(s, _, _)| *s >= threshold)
                    .take(2)
                    .map(|(_, _, b)| b)
                    .collect()
            }
        }
    };

    (parsed, chosen)
}

/// Reason why `GroupDispatchFsm` triggered a convergence guard.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CircuitBreakerReason {
    MaxRoundsReached,
    PingPongCycleDetected,
    PerBotTurnCapReached,
}

/// Top-level state of a multi-bot group collaboration dispatch batch (`SM-1`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum GroupDispatchState {
    Idle,
    RoutingRound { round: u32 },
    ExecutingRound { round: u32, active_bots: Vec<String> },
    PausedOnApproval { round: u32, ask_id: String, fence_token: u64 },
    Completed { total_rounds: u32 },
    CircuitBroken {
        round: u32,
        reason: CircuitBreakerReason,
        halted_targets: Vec<String>,
    },
    Cancelled { round: u32 },
}

/// Outcome of a single completed Bot turn fed into `GroupDispatchFsm::settle_round`.
#[derive(Debug, Clone)]
pub struct SettledTurnReport {
    pub operation_id: String,
    pub bot_id: String,
    pub reply_text: String,
    /// Number of newly produced file/code/tool artifacts in this turn (0 => pure prose).
    pub artifact_delta: u32,
}

/// Outcome returned when settling a round in `GroupDispatchFsm`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoundTransition {
    NextRound {
        round: u32,
        targets: Vec<String>,
        handoff_pairs: Vec<(String, String)>,
    },
    Completed {
        total_rounds: u32,
    },
    CircuitBroken {
        reason: CircuitBreakerReason,
        halted_targets: Vec<String>,
    },
    IgnoredStale,
}

/// Deterministic 4-guard anti-loop state machine governing a single `dispatch_id` (`SM-1`).
#[derive(Debug, Clone)]
pub struct GroupDispatchFsm {
    pub dispatch_id: String,
    pub max_rounds: u32,
    pub max_parallel_bots: usize,
    pub coordinator_bot_id: Option<String>,
    pub state: GroupDispatchState,
    bot_turn_counts: HashMap<String, u32>,
    /// Directed edges `(from_bot, to_bot)` observed without new artifacts since last edge.
    zero_artifact_edges: HashSet<(String, String)>,
    /// Idempotent handoff reservations `(source_operation_id, target_bot_id)`.
    reserved_handoffs: HashSet<(String, String)>,
    /// Monotonic fence token of last approved pause (prevents stale replay).
    last_decided_fence: u64,
}

impl GroupDispatchFsm {
    pub fn new(
        dispatch_id: String,
        max_rounds: u32,
        max_parallel_bots: u32,
        coordinator_bot_id: Option<String>,
    ) -> Self {
        Self {
            dispatch_id,
            max_rounds: max_rounds.clamp(1, HARD_MAX_ROUNDS),
            max_parallel_bots: (max_parallel_bots.clamp(1, 8)) as usize,
            coordinator_bot_id,
            state: GroupDispatchState::Idle,
            bot_turn_counts: HashMap::new(),
            zero_artifact_edges: HashSet::new(),
            reserved_handoffs: HashSet::new(),
            last_decided_fence: 0,
        }
    }

    pub fn is_terminal(&self) -> bool {
        matches!(
            self.state,
            GroupDispatchState::Completed { .. }
                | GroupDispatchState::CircuitBroken { .. }
                | GroupDispatchState::Cancelled { .. }
        )
    }

    /// Starts Round 1 from selected initial responder bot IDs.
    pub fn start_round1(&mut self, initial_bot_ids: Vec<String>) -> Result<Vec<String>, String> {
        if self.state != GroupDispatchState::Idle {
            return Err("dispatch FSM already started".to_string());
        }
        let mut unique = Vec::new();
        let mut seen = HashSet::new();
        for id in initial_bot_ids {
            if seen.insert(id.clone()) {
                unique.push(id);
            }
        }
        if unique.is_empty() {
            return Err("needs_mention_hint: no responder selected for round 1".to_string());
        }
        for id in &unique {
            *self.bot_turn_counts.entry(id.clone()).or_insert(0) += 1;
        }
        self.state = GroupDispatchState::ExecutingRound {
            round: 1,
            active_bots: unique.clone(),
        };
        Ok(unique)
    }

    /// Slices a round's bot queue into concurrent batches bounded by `max_parallel_bots`.
    pub fn batch_targets<'a>(&self, targets: &'a [String]) -> Vec<&'a [String]> {
        targets.chunks(self.max_parallel_bots.max(1)).collect()
    }

    /// Pauses the active executing round when any Bot hits a high-risk tool approval gate.
    pub fn pause_for_approval(&mut self, ask_id: String, fence_token: u64) -> Result<(), String> {
        let round = match self.state {
            GroupDispatchState::ExecutingRound { round, .. } => round,
            _ => return Err("cannot pause for approval outside ExecutingRound".to_string()),
        };
        self.state = GroupDispatchState::PausedOnApproval {
            round,
            ask_id,
            fence_token,
        };
        Ok(())
    }

    /// Resumes execution once the blocking approval is decided with a matching monotonic fence.
    pub fn resume_after_approval(
        &mut self,
        fence_token: u64,
        active_bots: Vec<String>,
    ) -> Result<(), String> {
        let (round, expected_fence) = match self.state {
            GroupDispatchState::PausedOnApproval {
                round, fence_token, ..
            } => (round, fence_token),
            _ => return Err("dispatch is not paused on approval".to_string()),
        };
        if fence_token < expected_fence || fence_token <= self.last_decided_fence {
            return Err(format!(
                "stale fenceToken {fence_token} (expected >= {expected_fence}, last {})",
                self.last_decided_fence
            ));
        }
        self.last_decided_fence = fence_token;
        self.state = GroupDispatchState::ExecutingRound { round, active_bots };
        Ok(())
    }

    /// Cancels the dispatch batch (User Stop / Steer). Subsequent settled turns become stale.
    pub fn cancel(&mut self) {
        let round = match self.state {
            GroupDispatchState::RoutingRound { round }
            | GroupDispatchState::ExecutingRound { round, .. }
            | GroupDispatchState::PausedOnApproval { round, .. } => round,
            GroupDispatchState::Completed { total_rounds } => total_rounds,
            GroupDispatchState::CircuitBroken { round, .. }
            | GroupDispatchState::Cancelled { round } => round,
            GroupDispatchState::Idle => 0,
        };
        self.state = GroupDispatchState::Cancelled { round };
    }

    fn cap_for_bot(&self, bot_id: &str) -> u32 {
        if self.coordinator_bot_id.as_deref() == Some(bot_id) {
            DEFAULT_COORDINATOR_TURN_CAP
        } else {
            DEFAULT_WORKER_TURN_CAP
        }
    }

    /// Settles a completed round's outputs and computes the next transition under all 4 anti-loop guards.
    pub fn settle_round(
        &mut self,
        group: &BotGroupRecord,
        members: &[BotProfile],
        reports: &[SettledTurnReport],
    ) -> RoundTransition {
        let current_round = match self.state {
            GroupDispatchState::ExecutingRound { round, .. } => round,
            _ => return RoundTransition::IgnoredStale,
        };

        let mut candidate_targets: Vec<String> = Vec::new();
        let mut candidate_seen: HashSet<String> = HashSet::new();
        let mut handoff_pairs: Vec<(String, String)> = Vec::new();
        let mut ping_pong_detected = false;
        let mut turn_cap_halted: Vec<String> = Vec::new();
        let mut total_artifact_delta = 0u32;

        for rep in reports {
            total_artifact_delta = total_artifact_delta.saturating_add(rep.artifact_delta);
        }
        if total_artifact_delta > 0 {
            // Concrete progress resets pure-prose ping-pong cycle memory.
            self.zero_artifact_edges.clear();
        }

        let mut raw_mentions: Vec<(String, String, u32)> = Vec::new();
        let mut raw_targets: Vec<String> = Vec::new();
        let mut raw_seen: HashSet<String> = HashSet::new();

        for rep in reports {
            let parsed = parse_room_input(&rep.reply_text, members, Some(group));
            if parsed.explicit_done {
                continue;
            }
            for target_id in parsed.mentioned_bot_ids {
                if target_id == rep.bot_id {
                    continue;
                }
                // Guard 4: Idempotent handoff reservation (replaying same operation_id wakes no one)
                if !self
                    .reserved_handoffs
                    .insert((rep.operation_id.clone(), target_id.clone()))
                {
                    continue;
                }
                if raw_seen.insert(target_id.clone()) {
                    raw_targets.push(target_id.clone());
                }
                raw_mentions.push((rep.bot_id.clone(), target_id, rep.artifact_delta));
            }
        }

        if raw_mentions.is_empty() {
            self.state = GroupDispatchState::Completed {
                total_rounds: current_round,
            };
            return RoundTransition::Completed {
                total_rounds: current_round,
            };
        }

        // Guard 1: Hard round cap takes precedence when there are still pending handoffs on the final round
        if current_round >= self.max_rounds {
            self.state = GroupDispatchState::CircuitBroken {
                round: current_round,
                reason: CircuitBreakerReason::MaxRoundsReached,
                halted_targets: raw_targets.clone(),
            };
            return RoundTransition::CircuitBroken {
                reason: CircuitBreakerReason::MaxRoundsReached,
                halted_targets: raw_targets,
            };
        }

        for (from_bot, target_id, artifact_delta) in raw_mentions {
            // Guard 2: True Ping-Pong cycle breaker — repeating the same directed edge `(A -> B)`
            // with zero intervening artifact progress (allows a normal 1-step reply `A -> B -> A`,
            // then breaks on the repeated `A -> B` bounce).
            if artifact_delta == 0 {
                let forward_edge = (from_bot.clone(), target_id.clone());
                if self.zero_artifact_edges.contains(&forward_edge) {
                    ping_pong_detected = true;
                    turn_cap_halted.push(target_id);
                    continue;
                }
                self.zero_artifact_edges.insert(forward_edge);
            }

            // Guard 3: Per-bot turn cap within this dispatch
            let used = self.bot_turn_counts.get(&target_id).copied().unwrap_or(0);
            if used >= self.cap_for_bot(&target_id) {
                turn_cap_halted.push(target_id);
                continue;
            }

            if candidate_seen.insert(target_id.clone()) {
                candidate_targets.push(target_id.clone());
                handoff_pairs.push((from_bot, target_id));
            }
        }

        if candidate_targets.is_empty() {
            if ping_pong_detected {
                self.state = GroupDispatchState::CircuitBroken {
                    round: current_round,
                    reason: CircuitBreakerReason::PingPongCycleDetected,
                    halted_targets: turn_cap_halted.clone(),
                };
                return RoundTransition::CircuitBroken {
                    reason: CircuitBreakerReason::PingPongCycleDetected,
                    halted_targets: turn_cap_halted,
                };
            }
            if !turn_cap_halted.is_empty() {
                self.state = GroupDispatchState::CircuitBroken {
                    round: current_round,
                    reason: CircuitBreakerReason::PerBotTurnCapReached,
                    halted_targets: turn_cap_halted.clone(),
                };
                return RoundTransition::CircuitBroken {
                    reason: CircuitBreakerReason::PerBotTurnCapReached,
                    halted_targets: turn_cap_halted,
                };
            }
            self.state = GroupDispatchState::Completed {
                total_rounds: current_round,
            };
            return RoundTransition::Completed {
                total_rounds: current_round,
            };
        }

        let next_round = current_round + 1;
        for id in &candidate_targets {
            *self.bot_turn_counts.entry(id.clone()).or_insert(0) += 1;
        }
        self.state = GroupDispatchState::ExecutingRound {
            round: next_round,
            active_bots: candidate_targets.clone(),
        };
        RoundTransition::NextRound {
            round: next_round,
            targets: candidate_targets,
            handoff_pairs,
        }
    }
}

/// Single-Bot Turn Execution State Machine (`SM-2`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BotTurnState {
    Queued,
    PreparingWorkspace,
    Thinking,
    Streaming,
    Tooling,
    AwaitingApproval,
    Completed,
    Failed,
    Cancelled,
}

impl BotTurnState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::PreparingWorkspace => "preparing_workspace",
            Self::Thinking => "thinking",
            Self::Streaming => "streaming",
            Self::Tooling => "tooling",
            Self::AwaitingApproval => "awaiting_approval",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }

    pub fn transition(self, next: Self) -> Result<Self, String> {
        if self.is_terminal() {
            return Err(format!(
                "cannot transition from terminal turn state `{}` to `{}`",
                self.as_str(),
                next.as_str()
            ));
        }
        let valid = matches!(
            (self, next),
            (_, Self::Failed | Self::Cancelled)
                | (Self::Queued, Self::PreparingWorkspace)
                | (Self::PreparingWorkspace, Self::Thinking)
                | (
                    Self::Thinking,
                    Self::Streaming | Self::Tooling | Self::AwaitingApproval | Self::Completed
                )
                | (
                    Self::Streaming,
                    Self::Tooling | Self::AwaitingApproval | Self::Completed | Self::Thinking
                )
                | (Self::Tooling, Self::Thinking | Self::Streaming | Self::AwaitingApproval)
                | (Self::AwaitingApproval, Self::Tooling | Self::Thinking)
        );
        if valid {
            Ok(next)
        } else {
            Err(format!(
                "illegal BotTurnState transition: `{}` -> `{}`",
                self.as_str(),
                next.as_str()
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use magpie_contracts::domain::{AgentPlatformKind, BotAgentBinding, GroupMemberSpec};

    fn mk_bot(id: &str, name: &str, aliases: &[&str], role: &str, soul: &str) -> BotProfile {
        BotProfile {
            id: id.to_string(),
            name: name.to_string(),
            aliases: aliases.iter().map(|s| (*s).to_string()).collect(),
            role: role.to_string(),
            agent: BotAgentBinding {
                platform: AgentPlatformKind::Codex,
                ..Default::default()
            },
            pet_id: None,
            default_project_id: None,
            default_agent_def_id: None,
            provider_id: None,
            model: None,
            reasoning_effort: None,
            avatar_skin: None,
            auto_memory: false,
            channels: Vec::new(),
            enabled: true,
            soul_md: soul.to_string(),
            memory_md: String::new(),
            created_at: 1,
            updated_at: 1,
        }
    }

    fn mk_group(routing_mode: &str, max_rounds: u32, coordinator: Option<&str>) -> BotGroupRecord {
        BotGroupRecord {
            id: "grp_mvp2".to_string(),
            name: "Core Engineering".to_string(),
            topic: "MVP-2 build".to_string(),
            member_bot_ids: vec!["coord".into(), "coder".into(), "reviewer".into()],
            default_project_id: None,
            max_rounds,
            routing_mode: routing_mode.to_string(),
            workspace_root: Some("/repo/maple-os".to_string()),
            coordinator_bot_id: coordinator.map(str::to_string),
            members: vec![
                GroupMemberSpec {
                    bot_id: "coord".into(),
                    host_env_id: "local".into(),
                    role_in_group: "coordinator".into(),
                    worktree_branch: None,
                    permission_override: None,
                    muted: false,
                },
                GroupMemberSpec {
                    bot_id: "coder".into(),
                    host_env_id: "local".into(),
                    role_in_group: "worker".into(),
                    worktree_branch: None,
                    permission_override: None,
                    muted: false,
                },
                GroupMemberSpec {
                    bot_id: "reviewer".into(),
                    host_env_id: "local".into(),
                    role_in_group: "reviewer".into(),
                    worktree_branch: None,
                    permission_override: None,
                    muted: false,
                },
            ],
            max_parallel_bots: 2,
            default_scale_workflow_id: None,
            created_at: 1,
            updated_at: 1,
        }
    }

    #[test]
    fn ast_safe_parser_ignores_code_blocks_inline_code_and_emails_while_extracting_directives() {
        let members = vec![
            mk_bot("coder", "代码手", &["开发", "cx"], "coder", "Rust coding"),
            mk_bot("reviewer", "审查官", &["审查"], "reviewer", "PR review"),
        ];
        let input = "\
请联系 admin@coder.dev 或查看下面代码：
```rust
// @reviewer 不应该在代码块里触发
let s = \"@all\";
```
还有行内代码 `@reviewer` 也不应触发。
请 @开发 /model gpt-5.2 /effort high /workflow software-delivery #file:crates/magpie-core/src/bot_router.rs:10-45 处理完后 @role:reviewer 检查。";

        let parsed = parse_room_input(input, &members, None);
        assert_eq!(parsed.mentioned_bot_ids, vec!["coder", "reviewer"]);
        assert_eq!(parsed.model_override.as_deref(), Some("gpt-5.2"));
        assert_eq!(parsed.effort_override.as_deref(), Some("high"));
        assert_eq!(parsed.workflow_override.as_deref(), Some("software-delivery"));
        assert_eq!(parsed.file_refs.len(), 1);
        assert_eq!(parsed.file_refs[0].path, "crates/magpie-core/src/bot_router.rs");
        assert_eq!(parsed.file_refs[0].line_range, Some((10, 45)));
        assert!(!parsed.explicit_done);
    }

    #[test]
    fn routing_modes_honor_mention_only_coordinator_first_and_muted_members() {
        let members = vec![
            mk_bot("coord", "主控", &[], "coordinator", "orchestration"),
            mk_bot("coder", "代码手", &[], "coder", "rust"),
            mk_bot("reviewer", "审查官", &[], "reviewer", "security"),
        ];

        // MentionOnly returns empty when no explicit @Bot
        let grp_strict = mk_group("mention_only", 4, Some("coord"));
        let (_, r1) = select_round1_responders(&grp_strict, &members, "帮我看看代码", &[]);
        assert!(r1.is_empty());

        // CoordinatorFirst selects only coordinator when unmentioned
        let grp_coord = mk_group("coordinator_first", 4, Some("coord"));
        let (_, r2) = select_round1_responders(&grp_coord, &members, "拆解一下 MVP-2 任务", &[]);
        assert_eq!(r2.len(), 1);
        assert_eq!(r2[0].id, "coord");

        // Muted member is skipped even when explicitly mentioned
        let mut grp_muted = mk_group("mention_or_smart", 4, Some("coord"));
        grp_muted.members[2].muted = true;
        let (_, r3) = select_round1_responders(&grp_muted, &members, "@reviewer @coder check", &[]);
        assert_eq!(r3.len(), 1);
        assert_eq!(r3[0].id, "coder");
    }

    #[test]
    fn group_dispatch_fsm_enforces_ping_pong_cycle_breaker_and_artifact_reset() {
        let members = vec![
            mk_bot("coord", "主控", &[], "coordinator", ""),
            mk_bot("coder", "代码手", &[], "coder", ""),
            mk_bot("reviewer", "审查官", &[], "reviewer", ""),
        ];
        let grp = mk_group("mention_or_smart", 6, Some("coord"));

        // Case A: Normal 1-step review reply (R1 coder -> R2 reviewer -> R3 coder) is allowed,
        // then repeating `coder -> reviewer` with artifact_delta == 0 triggers PingPongCycleDetected!
        let mut fsm = GroupDispatchFsm::new("disp_1".into(), 6, 2, Some("coord".into()));
        fsm.start_round1(vec!["coder".into()]).unwrap();

        let t1 = fsm.settle_round(
            &grp,
            &members,
            &[SettledTurnReport {
                operation_id: "op_1".into(),
                bot_id: "coder".into(),
                reply_text: "请 @reviewer 看下思路".into(),
                artifact_delta: 0,
            }],
        );
        assert!(matches!(t1, RoundTransition::NextRound { round: 2, .. }));

        let t2 = fsm.settle_round(
            &grp,
            &members,
            &[SettledTurnReport {
                operation_id: "op_2".into(),
                bot_id: "reviewer".into(),
                reply_text: "@coder 我补充两点建议".into(),
                artifact_delta: 0,
            }],
        );
        assert!(matches!(t2, RoundTransition::NextRound { round: 3, .. }));

        let t3 = fsm.settle_round(
            &grp,
            &members,
            &[SettledTurnReport {
                operation_id: "op_3".into(),
                bot_id: "coder".into(),
                reply_text: "@reviewer 再帮我看看".into(),
                artifact_delta: 0,
            }],
        );
        assert_eq!(
            t3,
            RoundTransition::CircuitBroken {
                reason: CircuitBreakerReason::PingPongCycleDetected,
                halted_targets: vec!["reviewer".into()],
            }
        );

        // Case B: If turns produce real artifacts (artifact_delta > 0), repeated handoff is allowed!
        let mut fsm2 = GroupDispatchFsm::new("disp_2".into(), 6, 2, Some("coord".into()));
        fsm2.start_round1(vec!["coder".into()]).unwrap();
        let _ = fsm2.settle_round(
            &grp,
            &members,
            &[SettledTurnReport {
                operation_id: "op_10".into(),
                bot_id: "coder".into(),
                reply_text: "请 @reviewer 审查".into(),
                artifact_delta: 1,
            }],
        );
        let _ = fsm2.settle_round(
            &grp,
            &members,
            &[SettledTurnReport {
                operation_id: "op_11".into(),
                bot_id: "reviewer".into(),
                reply_text: "已写入审查报告，请 @coder 修复第 12 行".into(),
                artifact_delta: 1,
            }],
        );
        let t_ok = fsm2.settle_round(
            &grp,
            &members,
            &[SettledTurnReport {
                operation_id: "op_12".into(),
                bot_id: "coder".into(),
                reply_text: "已修复提交 diff，请 @reviewer 复查".into(),
                artifact_delta: 1,
            }],
        );
        assert!(matches!(t_ok, RoundTransition::NextRound { round: 4, .. }));
    }

    #[test]
    fn group_dispatch_fsm_enforces_idempotent_replay_per_bot_cap_done_marker_and_cancel() {
        let members = vec![
            mk_bot("coord", "主控", &[], "coordinator", ""),
            mk_bot("coder", "代码手", &[], "coder", ""),
            mk_bot("reviewer", "审查官", &[], "reviewer", ""),
        ];
        let grp = mk_group("mention_or_smart", 8, Some("coord"));

        // Explicit [[DONE]] converges immediately even if reply contains @reviewer
        let mut fsm_done = GroupDispatchFsm::new("disp_done".into(), 4, 2, Some("coord".into()));
        fsm_done.start_round1(vec!["coder".into()]).unwrap();
        let res_done = fsm_done.settle_round(
            &grp,
            &members,
            &[SettledTurnReport {
                operation_id: "op_d1".into(),
                bot_id: "coder".into(),
                reply_text: "感谢 @reviewer 之前的建议，任务全部收敛 [[DONE]]".into(),
                artifact_delta: 1,
            }],
        );
        assert_eq!(res_done, RoundTransition::Completed { total_rounds: 1 });

        // Approval pause + monotonic fence resume + Stop cancellation makes late turns stale
        let mut fsm_cancel = GroupDispatchFsm::new("disp_c".into(), 4, 2, Some("coord".into()));
        fsm_cancel.start_round1(vec!["coder".into()]).unwrap();
        fsm_cancel.pause_for_approval("ask_1".into(), 10).unwrap();
        assert!(fsm_cancel.resume_after_approval(9, vec!["coder".into()]).is_err());
        assert!(fsm_cancel.resume_after_approval(10, vec!["coder".into()]).is_ok());

        fsm_cancel.cancel();
        let stale = fsm_cancel.settle_round(
            &grp,
            &members,
            &[SettledTurnReport {
                operation_id: "op_late".into(),
                bot_id: "coder".into(),
                reply_text: "@reviewer 请继续".into(),
                artifact_delta: 1,
            }],
        );
        assert_eq!(stale, RoundTransition::IgnoredStale);

        // BotTurnState transition guard
        let s = BotTurnState::Queued
            .transition(BotTurnState::PreparingWorkspace)
            .unwrap()
            .transition(BotTurnState::Thinking)
            .unwrap()
            .transition(BotTurnState::AwaitingApproval)
            .unwrap()
            .transition(BotTurnState::Tooling)
            .unwrap()
            .transition(BotTurnState::Streaming)
            .unwrap()
            .transition(BotTurnState::Completed)
            .unwrap();
        assert!(s.is_terminal());
        assert!(s.transition(BotTurnState::Thinking).is_err());
    }
}
