use std::collections::{HashMap, HashSet};
use std::str::FromStr;
use std::sync::Arc;

use axum::http::StatusCode;
use magpie_contracts::domain::{BotChatMessageRecord, BotGroupRecord};
use magpie_contracts::honesty::SessionPhase;
use magpie_im::{BotProfile, ImChannel};
use magpie_orchestrator::{CollabMode, NewTaskInput};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::collab_runner::{record_llm_usage, trigger_run_execution};
use crate::llm::{complete_chat, stream_chat_completion, LlmMessage, ResolvedLlmProvider};
use crate::server::{now_ms, AppState};

/// Extracts `@bot_id`, `@bot_name`, `@all`, or `@所有人` mentions in order of appearance.
pub fn extract_mentions(text: &str, members: &[BotProfile]) -> Vec<String> {
    let enabled_members: Vec<&BotProfile> = members.iter().filter(|m| m.enabled).collect();
    if enabled_members.is_empty() {
        return Vec::new();
    }
    let lower = text.to_lowercase();
    if lower.contains("@all") || text.contains("@所有人") {
        return enabled_members.into_iter().map(|m| m.id.clone()).collect();
    }

    let mut found: Vec<(usize, String)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    for m in &enabled_members {
        let needles = [format!("@{}", m.id.to_lowercase()), format!("@{}", m.name.to_lowercase())];
        let mut best_idx: Option<usize> = None;
        for needle in &needles {
            if needle.len() <= 1 {
                continue;
            }
            let mut search_from = 0usize;
            while let Some(pos) = lower[search_from..].find(needle) {
                let abs_pos = search_from + pos;
                let end_pos = abs_pos + needle.len();
                let boundary_ok = match lower[end_pos..].chars().next() {
                    None => true,
                    Some(c) => !c.is_ascii_alphanumeric() && c != '-' && c != '_',
                };
                if boundary_ok {
                    best_idx = Some(best_idx.map_or(abs_pos, |cur| cur.min(abs_pos)));
                    break;
                }
                search_from = end_pos;
            }
        }
        if let Some(idx) = best_idx {
            if seen.insert(m.id.clone()) {
                found.push((idx, m.id.clone()));
            }
        }
    }

    found.sort_by_key(|(idx, _)| *idx);
    found.into_iter().map(|(_, id)| id).collect()
}

/// Extracts structured memory facts formatted as `[MEMORY: ...]` or `MEMORY: ...`.
pub fn extract_memory_notes(reply: &str) -> Vec<String> {
    let mut notes = Vec::new();
    let mut seen = HashSet::new();
    for line in reply.lines() {
        let trimmed = line.trim();
        let mut rest = trimmed;
        while let Some(start) = rest.find("[MEMORY:") {
            let after = &rest[start + 8..];
            if let Some(end) = after.find(']') {
                let item = after[..end].trim();
                if !item.is_empty() && seen.insert(item.to_string()) {
                    notes.push(item.to_string());
                }
                rest = &after[end + 1..];
            } else {
                break;
            }
        }
        if let Some(after_prefix) = trimmed.strip_prefix("MEMORY:") {
            let item = after_prefix.trim();
            if !item.is_empty() && seen.insert(item.to_string()) {
                notes.push(item.to_string());
            }
        }
    }
    notes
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

/// Chooses Round-1 group responders from explicit `@mentions` or `group.routing_mode`.
pub fn select_initial_group_responders(
    group: &BotGroupRecord,
    members: &[BotProfile],
    text: &str,
    history: &[BotChatMessageRecord],
) -> Vec<BotProfile> {
    let enabled: Vec<BotProfile> = members.iter().filter(|m| m.enabled).cloned().collect();
    if enabled.is_empty() {
        return Vec::new();
    }

    let explicit = extract_mentions(text, &enabled);
    if !explicit.is_empty() {
        let by_id: HashMap<String, BotProfile> =
            enabled.into_iter().map(|b| (b.id.clone(), b)).collect();
        return explicit
            .into_iter()
            .filter_map(|id| by_id.get(&id).cloned())
            .collect();
    }

    match group.routing_mode.as_str() {
        "all-members" => enabled,
        "round-robin" => {
            if let Some(last_bot) = history.iter().rev().find(|m| m.sender_kind == "bot") {
                if let Some(pos) = enabled.iter().position(|b| b.id == last_bot.sender_id) {
                    let next = (pos + 1) % enabled.len();
                    return vec![enabled[next].clone()];
                }
            }
            vec![enabled[0].clone()]
        }
        _ => {
            let kw = tokenize_keywords(text);
            let mut scored: Vec<(usize, usize, BotProfile)> = enabled
                .iter()
                .enumerate()
                .map(|(idx, bot)| {
                    let name_role =
                        format!("{} {} {}", bot.id, bot.name, bot.role).to_lowercase();
                    let soul_lower = bot.soul_md.to_lowercase();
                    let mut score = 0usize;
                    for tok in &kw {
                        if name_role.contains(tok) {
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
                vec![enabled[0].clone()]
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
    }
}

pub fn resolve_bot_llm(
    state: &AppState,
    bot: &BotProfile,
    provider_override: Option<&str>,
    model_override: Option<&str>,
) -> Result<(ResolvedLlmProvider, String), String> {
    let want_provider = provider_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| bot.provider_id.as_deref().map(str::trim).filter(|s| !s.is_empty()));

    let resolved = if let Some(pid) = want_provider {
        match state.storage.get_llm_provider_with_secret(pid)? {
            Some((record, api_key)) if record.enabled => ResolvedLlmProvider { record, api_key },
            Some(_) => return Err(format!("LLM provider `{pid}` is disabled")),
            None => return Err(format!("LLM provider `{pid}` not found")),
        }
    } else {
        let providers = state.storage.list_llm_providers()?;
        let Some(first) = providers.into_iter().find(|p| p.enabled) else {
            return Err(
                "No enabled LLM provider configured. Add an OpenAI/Anthropic provider in Settings."
                    .to_string(),
            );
        };
        let (record, api_key) = state
            .storage
            .get_llm_provider_with_secret(&first.id)?
            .ok_or_else(|| format!("LLM provider `{}` not found", first.id))?;
        ResolvedLlmProvider { record, api_key }
    };

    let model = model_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| bot.model.as_deref().map(str::trim).filter(|s| !s.is_empty()))
        .unwrap_or(resolved.record.default_model.trim())
        .to_string();
    Ok((resolved, model))
}

fn build_bot_messages(
    bot: &BotProfile,
    history: &[BotChatMessageRecord],
    group_ctx: Option<(&BotGroupRecord, &[BotProfile])>,
    project_context: Option<&str>,
) -> Vec<LlmMessage> {
    let mut sys = Vec::new();
    sys.push(format!(
        "You are `{}` (id: `{}`, role: `{}`), an autonomous Smart Bot inside Magpie Deck.",
        bot.name, bot.id, bot.role
    ));
    if !bot.soul_md.trim().is_empty() {
        sys.push(format!("## SOUL\n{}", bot.soul_md.trim()));
    }
    if !bot.memory_md.trim().is_empty() {
        sys.push(format!("## MEMORY\n{}", bot.memory_md.trim()));
    }
    if let Some(proj) = project_context.filter(|s| !s.trim().is_empty()) {
        sys.push(format!("## Default Workspace\n{}", proj));
    }
    if bot.auto_memory {
        sys.push(
            "If you learn a durable preference or decision worth retaining in MEMORY.md, append `[MEMORY: <short fact>]` on its own line."
                .to_string(),
        );
    }
    if let Some((group, members)) = group_ctx {
        let roster = members
            .iter()
            .filter(|m| m.enabled)
            .map(|m| format!("- `@{} ` ({}, role: {})", m.id, m.name, m.role))
            .collect::<Vec<_>>()
            .join("\n");
        sys.push(format!(
            "## Multi-Bot Discussion Room: `{}`\nTopic: {}\nMembers:\n{}\n\nCollaboration rule: Only `@<bot_id>` a peer if you specifically need them to respond in the next round. Omit `@` mentions when your answer completes the discussion.",
            group.name, group.topic, roster
        ));
    }

    let mut msgs = vec![LlmMessage {
        role: "system".to_string(),
        content: sys.join("\n\n"),
    }];

    for turn in history.iter().rev().take(24).rev() {
        if turn.content.trim().is_empty() {
            continue;
        }
        if turn.sender_kind == "bot" && turn.sender_id == bot.id {
            msgs.push(LlmMessage {
                role: "assistant".to_string(),
                content: turn.content.clone(),
            });
        } else if turn.sender_kind == "bot" {
            msgs.push(LlmMessage {
                role: "user".to_string(),
                content: format!("[{} (@{})]: {}", turn.sender_name, turn.sender_id, turn.content),
            });
        } else {
            msgs.push(LlmMessage {
                role: "user".to_string(),
                content: turn.content.clone(),
            });
        }
    }
    msgs
}

fn commit_auto_memory_notes(state: &AppState, bot_id: &str, reply_text: &str) {
    let notes = extract_memory_notes(reply_text);
    if notes.is_empty() {
        return;
    }
    let mut committed = false;
    if let Ok(mut center) = state.bots.lock() {
        for note in &notes {
            if center.append_memory(bot_id, note).is_ok() {
                committed = true;
            }
        }
    }
    if committed {
        state.event_bus.publish_with_meta(
            "bots",
            Some(bot_id),
            json!({ "action": "memory-committed", "botId": bot_id, "notesCount": notes.len() }),
            None,
        );
    }
}

async fn execute_bot_reply(
    state: &AppState,
    room_kind: &str,
    room_id: &str,
    bot: &BotProfile,
    provider: &ResolvedLlmProvider,
    model: &str,
    round_no: u32,
    group_ctx: Option<(&BotGroupRecord, &[BotProfile])>,
    reply_msg_id: String,
) -> Result<BotChatMessageRecord, String> {
    let history = state
        .storage
        .list_bot_chat_messages(room_kind, room_id, 40)
        .unwrap_or_default();
    let proj_path = bot.default_project_id.as_deref().and_then(|pid| {
        state
            .storage
            .get_project(pid)
            .ok()
            .flatten()
            .map(|p| format!("{} ({})", p.name, p.root_path))
    });
    let llm_msgs = build_bot_messages(bot, &history, group_ctx, proj_path.as_deref());

    let bus = state.event_bus.clone();
    let rk = room_kind.to_string();
    let rid = room_id.to_string();
    let bid = bot.id.clone();
    let bname = bot.name.clone();
    let mid = reply_msg_id.clone();

    let stream_res = stream_chat_completion(
        provider,
        Some(model),
        &llm_msgs,
        bot.reasoning_effort.as_deref(),
        |delta| {
            bus.publish_with_meta(
                "bot-stream",
                Some(&rid),
                json!({
                    "roomKind": rk,
                    "roomId": rid,
                    "messageId": mid,
                    "botId": bid,
                    "botName": bname,
                    "roundNo": round_no,
                    "event": "delta",
                    "delta": delta.content,
                    "reasoningDelta": delta.reasoning,
                }),
                None,
            );
        },
    )
    .await;

    let usage_sid = format!("bot:{room_kind}:{room_id}");
    match stream_res {
        Ok(res) => {
            record_llm_usage(
                state,
                &usage_sid,
                &provider.record.name,
                &res.model,
                res.tokens_in,
                res.tokens_out,
                res.latency_ms,
                res.ttft_ms,
                false,
            );
            let mentions = match group_ctx {
                Some((_, members)) => extract_mentions(&res.content, members)
                    .into_iter()
                    .filter(|id| id != &bot.id)
                    .collect(),
                None => Vec::new(),
            };
            let msg_rec = BotChatMessageRecord {
                id: reply_msg_id,
                room_kind: room_kind.to_string(),
                room_id: room_id.to_string(),
                sender_kind: "bot".to_string(),
                sender_id: bot.id.clone(),
                sender_name: bot.name.clone(),
                content: res.content,
                reasoning: res.reasoning,
                mentions,
                round_no,
                model: Some(res.model),
                provider_id: Some(provider.record.id.clone()),
                tokens_in: res.tokens_in,
                tokens_out: res.tokens_out,
                dispatched_ref: None,
                created_at: now_ms(),
            };
            state
                .storage
                .append_bot_chat_message(&msg_rec)
                .map_err(|e| format!("persist bot reply failed: {e}"))?;
            if bot.auto_memory {
                commit_auto_memory_notes(state, &bot.id, &msg_rec.content);
            }
            state.event_bus.publish_with_meta(
                "bot-stream",
                Some(room_id),
                json!({
                    "roomKind": room_kind,
                    "roomId": room_id,
                    "messageId": msg_rec.id,
                    "botId": bot.id,
                    "botName": bot.name,
                    "roundNo": round_no,
                    "event": "done",
                    "turn": msg_rec,
                }),
                None,
            );
            state.event_bus.publish_with_meta(
                "bots",
                Some(room_id),
                json!({ "action": "message-added", "roomKind": room_kind, "roomId": room_id }),
                None,
            );
            Ok(msg_rec)
        }
        Err(err) => {
            record_llm_usage(
                state,
                &usage_sid,
                &provider.record.name,
                model,
                None,
                None,
                0.0,
                None,
                true,
            );
            state.event_bus.publish_with_meta(
                "bot-stream",
                Some(room_id),
                json!({
                    "roomKind": room_kind,
                    "roomId": room_id,
                    "messageId": reply_msg_id,
                    "botId": bot.id,
                    "botName": bot.name,
                    "roundNo": round_no,
                    "event": "error",
                    "error": err,
                }),
                None,
            );
            Err(err)
        }
    }
}

/// Sends a 1:1 DM to `bot_id`, streaming its reply asynchronously over SSE `"bot-stream"`.
pub async fn send_bot_dm(
    state: AppState,
    bot_id: String,
    text: String,
    provider_override: Option<String>,
    model_override: Option<String>,
) -> Result<(BotChatMessageRecord, String), (StatusCode, Value)> {
    let clean = text.trim();
    if clean.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "text must not be empty" }),
        ));
    }

    let bot = state
        .bots
        .lock()
        .ok()
        .and_then(|c| c.get_bot(&bot_id))
        .ok_or_else(|| {
            (
                StatusCode::NOT_FOUND,
                json!({ "ok": false, "error": format!("bot `{bot_id}` not found") }),
            )
        })?;
    if !bot.enabled {
        return Err((
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": format!("bot `{bot_id}` is disabled") }),
        ));
    }

    let (provider, model) = resolve_bot_llm(
        &state,
        &bot,
        provider_override.as_deref(),
        model_override.as_deref(),
    )
    .map_err(|e| (StatusCode::BAD_REQUEST, json!({ "ok": false, "error": e })))?;

    let user_msg = BotChatMessageRecord {
        id: format!("bmsg_{}", Uuid::new_v4().simple()),
        room_kind: "dm".to_string(),
        room_id: bot.id.clone(),
        sender_kind: "user".to_string(),
        sender_id: "user".to_string(),
        sender_name: "Operator".to_string(),
        content: clean.to_string(),
        reasoning: None,
        mentions: Vec::new(),
        round_no: 0,
        model: None,
        provider_id: None,
        tokens_in: None,
        tokens_out: None,
        dispatched_ref: None,
        created_at: now_ms(),
    };
    state
        .storage
        .append_bot_chat_message(&user_msg)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, json!({ "ok": false, "error": e })))?;
    state.event_bus.publish_with_meta(
        "bots",
        Some(&bot.id),
        json!({ "action": "message-added", "roomKind": "dm", "roomId": bot.id }),
        None,
    );

    let reply_id = format!("bmsg_{}", Uuid::new_v4().simple());
    let rid_clone = reply_id.clone();
    tokio::spawn(async move {
        let _ = execute_bot_reply(
            &state,
            "dm",
            &bot.id,
            &bot,
            &provider,
            &model,
            0,
            None,
            rid_clone,
        )
        .await;
    });

    Ok((user_msg, reply_id))
}

/// Posts a user message into a multi-bot group chat and runs bounded turn-limited discussion rounds.
pub async fn send_bot_group_message(
    state: AppState,
    group_id: String,
    text: String,
) -> Result<(BotChatMessageRecord, Vec<String>), (StatusCode, Value)> {
    let clean = text.trim();
    if clean.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "text must not be empty" }),
        ));
    }

    let group = state
        .storage
        .get_bot_group(&group_id)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, json!({ "ok": false, "error": e })))?
        .ok_or_else(|| {
            (
                StatusCode::NOT_FOUND,
                json!({ "ok": false, "error": format!("bot group `{group_id}` not found") }),
            )
        })?;

    let all_bots = state
        .bots
        .lock()
        .map(|c| c.list_bots())
        .unwrap_or_default();
    let bot_map: HashMap<String, BotProfile> =
        all_bots.into_iter().map(|b| (b.id.clone(), b)).collect();
    let members: Vec<BotProfile> = group
        .member_bot_ids
        .iter()
        .filter_map(|id| bot_map.get(id).cloned())
        .filter(|b| b.enabled)
        .collect();
    if members.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "bot group has no enabled member bots" }),
        ));
    }

    // Ensure at least one responder can resolve an enabled LLM provider before accepting
    resolve_bot_llm(&state, &members[0], None, None)
        .map_err(|e| (StatusCode::BAD_REQUEST, json!({ "ok": false, "error": e })))?;

    let prior_history = state
        .storage
        .list_bot_chat_messages("group", &group.id, 40)
        .unwrap_or_default();
    let round1 = select_initial_group_responders(&group, &members, clean, &prior_history);
    let round1_ids: Vec<String> = round1.iter().map(|b| b.id.clone()).collect();

    let user_msg = BotChatMessageRecord {
        id: format!("bmsg_{}", Uuid::new_v4().simple()),
        room_kind: "group".to_string(),
        room_id: group.id.clone(),
        sender_kind: "user".to_string(),
        sender_id: "user".to_string(),
        sender_name: "Operator".to_string(),
        content: clean.to_string(),
        reasoning: None,
        mentions: extract_mentions(clean, &members),
        round_no: 0,
        model: None,
        provider_id: None,
        tokens_in: None,
        tokens_out: None,
        dispatched_ref: None,
        created_at: now_ms(),
    };
    state
        .storage
        .append_bot_chat_message(&user_msg)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, json!({ "ok": false, "error": e })))?;
    state.event_bus.publish_with_meta(
        "bots",
        Some(&group.id),
        json!({ "action": "message-added", "roomKind": "group", "roomId": group.id }),
        None,
    );

    let max_rounds = group.max_rounds.clamp(1, 8);
    let st = state.clone();
    tokio::spawn(async move {
        let mut queue = round1;
        for round in 1..=max_rounds {
            if queue.is_empty() {
                break;
            }
            let mut next_round_ids: Vec<String> = Vec::new();
            let mut next_seen: HashSet<String> = HashSet::new();
            let mut spoke_this_round: HashSet<String> = HashSet::new();

            for bot in queue {
                if !spoke_this_round.insert(bot.id.clone()) {
                    continue;
                }
                let Ok((prov, model)) = resolve_bot_llm(&st, &bot, None, None) else {
                    continue;
                };
                let reply_id = format!("bmsg_{}", Uuid::new_v4().simple());
                if let Ok(reply) = execute_bot_reply(
                    &st,
                    "group",
                    &group.id,
                    &bot,
                    &prov,
                    &model,
                    round,
                    Some((&group, &members)),
                    reply_id,
                )
                .await
                {
                    for m_id in reply.mentions {
                        if m_id != bot.id && next_seen.insert(m_id.clone()) {
                            next_round_ids.push(m_id);
                        }
                    }
                }
            }

            if next_round_ids.is_empty() {
                st.event_bus.publish_with_meta(
                    "bot-stream",
                    Some(&group.id),
                    json!({
                        "roomKind": "group",
                        "roomId": group.id,
                        "event": "discussion-complete",
                        "roundNo": round,
                    }),
                    None,
                );
                return;
            }

            if round == max_rounds {
                let breaker_msg = BotChatMessageRecord {
                    id: format!("bmsg_{}", Uuid::new_v4().simple()),
                    room_kind: "group".to_string(),
                    room_id: group.id.clone(),
                    sender_kind: "system".to_string(),
                    sender_id: "circuit-breaker".to_string(),
                    sender_name: "Convergence Guard".to_string(),
                    content: format!(
                        "Reached maxRounds ({max_rounds}); halting further @mention handoffs ({}).",
                        next_round_ids.join(", ")
                    ),
                    reasoning: None,
                    mentions: Vec::new(),
                    round_no: round,
                    model: None,
                    provider_id: None,
                    tokens_in: None,
                    tokens_out: None,
                    dispatched_ref: None,
                    created_at: now_ms(),
                };
                let _ = st.storage.append_bot_chat_message(&breaker_msg);
                st.event_bus.publish_with_meta(
                    "bot-stream",
                    Some(&group.id),
                    json!({
                        "roomKind": "group",
                        "roomId": group.id,
                        "event": "circuit-breaker",
                        "roundNo": round,
                        "turn": breaker_msg,
                    }),
                    None,
                );
                st.event_bus.publish_with_meta(
                    "bots",
                    Some(&group.id),
                    json!({ "action": "message-added", "roomKind": "group", "roomId": group.id }),
                    None,
                );
                return;
            }

            queue = next_round_ids
                .into_iter()
                .filter_map(|id| members.iter().find(|m| m.id == id).cloned())
                .collect();
        }
    });

    Ok((user_msg, round1_ids))
}

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotDispatchRequest {
    pub target_kind: String,
    #[serde(default)]
    pub title: Option<String>,
    pub prompt: String,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub runtime: Option<String>,
    #[serde(default)]
    pub provider_id: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub auto_start: Option<bool>,
    #[serde(default)]
    pub message_id: Option<String>,
}

/// Dispatches a Bot chat conclusion into either a managed coding session or a Collab DAG run.
pub async fn dispatch_bot_action(
    state: AppState,
    body: BotDispatchRequest,
) -> Result<Value, (StatusCode, Value)> {
    let prompt = body.prompt.trim().to_string();
    if prompt.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "prompt must not be empty" }),
        ));
    }
    let kind = body.target_kind.trim().to_ascii_lowercase();
    let proj_opt = body
        .project_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|pid| state.storage.get_project(pid).ok().flatten());
    let project_id = proj_opt
        .as_ref()
        .map(|p| p.id.clone())
        .unwrap_or_else(|| "default".to_string());
    let project_path = proj_opt
        .as_ref()
        .map(|p| p.root_path.clone())
        .unwrap_or_default();

    if kind == "collab" {
        let mode_str = body.mode.as_deref().unwrap_or("planner_exec");
        let mode = CollabMode::from_str(mode_str).unwrap_or(CollabMode::PlannerExec);
        let runtime = body
            .runtime
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("llm");
        let title = body
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Bot Dispatched Task");
        let tasks = vec![NewTaskInput {
            key: Some("exec".to_string()),
            parent_task_id: None,
            title: title.to_string(),
            spec_md: prompt.clone(),
            role: "engineer".to_string(),
            deps: Vec::new(),
            runtime_id: Some(runtime.to_string()),
            provider_id: body.provider_id.clone(),
            model: body.model.clone(),
            requires_gate: false,
        }];
        let snapshot = state
            .orchestrator
            .create_run_with_options(
                &project_id,
                &prompt.chars().take(120).collect::<String>(),
                mode,
                2,
                3,
                true,
                runtime,
                body.provider_id.as_deref(),
                body.model.as_deref(),
                10,
                tasks,
            )
            .map_err(|e| (StatusCode::BAD_REQUEST, json!({ "ok": false, "error": e })))?;

        if let Some(ref mid) = body.message_id {
            let _ = state
                .storage
                .update_bot_chat_dispatched_ref(mid, &format!("collab:{}", snapshot.run.id));
        }
        state.event_bus.publish_with_meta(
            "collab",
            Some(&snapshot.run.id),
            json!({ "action": "run-created", "runId": snapshot.run.id, "snapshot": snapshot }),
            None,
        );
        if body.auto_start.unwrap_or(true) {
            trigger_run_execution(state.clone(), snapshot.run.id.clone());
        }
        return Ok(json!({
            "ok": true,
            "targetKind": "collab",
            "refId": snapshot.run.id,
            "snapshot": snapshot,
        }));
    }

    // Default: "session"
    let session_id = format!("sess_{}", &Uuid::new_v4().simple().to_string()[..12]);
    let client = body
        .runtime
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("llm")
        .to_string();
    let title = body
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| prompt.chars().take(48).collect());
    let session = state
        .storage
        .upsert_managed_session(
            &session_id,
            &state.config.environment_id,
            &state.config.host_name,
            &client,
            &title,
            &project_path,
            None,
            SessionPhase::Idle,
            body.model.as_deref(),
            None,
            body.provider_id.as_deref(),
            None,
        )
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, json!({ "ok": false, "error": e })))?;

    if let Some(ref mid) = body.message_id {
        let _ = state
            .storage
            .update_bot_chat_dispatched_ref(mid, &format!("session:{}", session.id));
    }
    state.event_bus.publish_with_meta(
        "sessions",
        Some(&session.id),
        json!({ "action": "created", "session": session }),
        None,
    );

    let turn_id = if body.auto_start.unwrap_or(true) {
        crate::routes::sessions::execute_session_chat_turn(
            &state,
            &session.id,
            &prompt,
            body.model,
            None,
            body.provider_id,
            Vec::new(),
        )
        .await
        .ok()
    } else {
        None
    };

    Ok(json!({
        "ok": true,
        "targetKind": "session",
        "refId": session.id,
        "session": session,
        "turnId": turn_id,
    }))
}

/// Synchronous bridge for IM bound DMs: selects the matching Bot and runs a completion cleanly
/// on a dedicated helper thread with a current-thread Tokio runtime (panic-safe).
pub fn reply_bot_im_blocking(
    state: Arc<AppState>,
    channel: ImChannel,
    bot_hint: Option<String>,
    text: String,
) -> Result<String, String> {
    let clean = text.trim().to_string();
    if clean.is_empty() {
        return Err("empty message".to_string());
    }
    let bots = state
        .bots
        .lock()
        .map(|c| c.list_bots())
        .unwrap_or_default();
    let ch_name = channel.as_str();
    let bot = bot_hint
        .as_deref()
        .and_then(|hint| {
            let h = hint.trim().to_lowercase();
            bots.iter()
                .find(|b| b.enabled && (b.id.to_lowercase() == h || b.name.to_lowercase() == h))
        })
        .or_else(|| {
            bots.iter()
                .find(|b| b.enabled && b.channels.iter().any(|c| c.eq_ignore_ascii_case(ch_name)))
        })
        .or_else(|| bots.iter().find(|b| b.enabled && b.id == "magpie-steward"))
        .or_else(|| bots.iter().find(|b| b.enabled))
        .cloned()
        .ok_or_else(|| "no enabled bot available".to_string())?;

    let (provider, model) = resolve_bot_llm(&state, &bot, None, None)?;
    let user_msg = BotChatMessageRecord {
        id: format!("bmsg_{}", Uuid::new_v4().simple()),
        room_kind: "dm".to_string(),
        room_id: bot.id.clone(),
        sender_kind: "user".to_string(),
        sender_id: format!("im:{ch_name}"),
        sender_name: format!("IM ({ch_name})"),
        content: clean,
        reasoning: None,
        mentions: Vec::new(),
        round_no: 0,
        model: None,
        provider_id: None,
        tokens_in: None,
        tokens_out: None,
        dispatched_ref: None,
        created_at: now_ms(),
    };
    state.storage.append_bot_chat_message(&user_msg)?;

    let history = state
        .storage
        .list_bot_chat_messages("dm", &bot.id, 20)
        .unwrap_or_default();
    let llm_msgs = build_bot_messages(&bot, &history, None, None);

    let result = std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| format!("build runtime failed: {e}"))?;
        rt.block_on(complete_chat(
            &provider,
            Some(&model),
            &llm_msgs,
            bot.reasoning_effort.as_deref(),
        ))
    })
    .join()
    .map_err(|_| "bot IM completion thread panicked".to_string())??;

    let reply_rec = BotChatMessageRecord {
        id: format!("bmsg_{}", Uuid::new_v4().simple()),
        room_kind: "dm".to_string(),
        room_id: bot.id.clone(),
        sender_kind: "bot".to_string(),
        sender_id: bot.id.clone(),
        sender_name: bot.name.clone(),
        content: result.content.clone(),
        reasoning: result.reasoning,
        mentions: Vec::new(),
        round_no: 0,
        model: Some(result.model),
        provider_id: Some(user_msg.id),
        tokens_in: result.tokens_in,
        tokens_out: result.tokens_out,
        dispatched_ref: None,
        created_at: now_ms(),
    };
    let _ = state.storage.append_bot_chat_message(&reply_rec);
    if bot.auto_memory {
        commit_auto_memory_notes(&state, &bot.id, &reply_rec.content);
    }
    state.event_bus.publish_with_meta(
        "bots",
        Some(&bot.id),
        json!({ "action": "message-added", "roomKind": "dm", "roomId": bot.id }),
        None,
    );

    Ok(format!("[{}] {}", bot.name, result.content))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_bot(id: &str, name: &str, role: &str, soul: &str) -> BotProfile {
        BotProfile {
            id: id.to_string(),
            name: name.to_string(),
            role: role.to_string(),
            default_project_id: None,
            default_agent_def_id: None,
            provider_id: None,
            model: None,
            reasoning_effort: None,
            avatar_skin: None,
            auto_memory: true,
            channels: Vec::new(),
            enabled: true,
            soul_md: soul.to_string(),
            memory_md: String::new(),
            created_at: 1,
            updated_at: 1,
        }
    }

    #[test]
    fn extract_mentions_and_memory_notes_work() {
        let members = vec![
            mk_bot("arch-bot", "架构师小鹊", "architect", "API architecture"),
            mk_bot("sec-bot", "安全审计官", "security", "auth & token safety"),
        ];
        assert_eq!(
            extract_mentions("Please ask @sec-bot and @架构师小鹊 to check.", &members),
            vec!["sec-bot".to_string(), "arch-bot".to_string()]
        );
        assert_eq!(
            extract_mentions("Calling @all now", &members),
            vec!["arch-bot".to_string(), "sec-bot".to_string()]
        );
        assert_eq!(
            extract_memory_notes("Done!\n[MEMORY: Prefer Rust reqwest over curl]\nOther line\nMEMORY: Keep DPAPI"),
            vec![
                "Prefer Rust reqwest over curl".to_string(),
                "Keep DPAPI".to_string()
            ]
        );
    }

    #[test]
    fn select_initial_group_responders_respects_mention_and_smart_routing() {
        let members = vec![
            mk_bot("arch-bot", "架构师", "architect", "Database schema design"),
            mk_bot("sec-bot", "安全官", "security", "DPAPI encryption and approval gate"),
        ];
        let grp = BotGroupRecord {
            id: "g1".to_string(),
            name: "Council".to_string(),
            topic: "Review".to_string(),
            member_bot_ids: vec!["arch-bot".into(), "sec-bot".into()],
            default_project_id: None,
            max_rounds: 3,
            routing_mode: "mention-or-auto".to_string(),
            created_at: 1,
            updated_at: 1,
        };
        let r1 = select_initial_group_responders(&grp, &members, "@sec-bot inspect this", &[]);
        assert_eq!(r1.len(), 1);
        assert_eq!(r1[0].id, "sec-bot");

        let r2 = select_initial_group_responders(&grp, &members, "audit DPAPI encryption token", &[]);
        assert_eq!(r2[0].id, "sec-bot");
    }
}
