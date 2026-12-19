use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::str::FromStr;
use std::sync::Arc;

use axum::http::StatusCode;
use magpie_contracts::domain::{
    AgentPlatformKind, BotChatMessageRecord, BotGroupRecord, BotThreadWorktreeRecord,
    MessageAttachment, TurnDispatchRecord,
};
use magpie_contracts::honesty::SessionPhase;
use magpie_im::{BotProfile, ImChannel};
use magpie_orchestrator::{CollabMode, NewTaskInput};
use maple_agent_kernel::InboxQueue;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::agent_runtime::{
    cli_drivers::resolve_platform_cli_binary, dispatch_agent_turn, ensure_bot_workspace,
    AgentDriverRequest,
};
use crate::bot_router::{
    parse_room_input, select_round1_responders, CircuitBreakerReason, GroupDispatchFsm,
    RoundTransition, SettledTurnReport,
};
use crate::collab_runner::{record_llm_usage, trigger_run_execution};
use crate::llm::{complete_chat, stream_chat_completion, LlmMessage, ResolvedLlmProvider};
use crate::server::{now_ms, AppState};

/// AST-safe extraction of `@bot_id`, `@alias`, `@name`, `@role:<role>`, `@all`, or `@所有人`.
pub fn extract_mentions(text: &str, members: &[BotProfile]) -> Vec<String> {
    parse_room_input(text, members, None).mentioned_bot_ids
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

/// Chooses Round-1 group responders from AST-safe `@mentions` or `group.routing_mode`.
pub fn select_initial_group_responders(
    group: &BotGroupRecord,
    members: &[BotProfile],
    text: &str,
    history: &[BotChatMessageRecord],
) -> Vec<BotProfile> {
    select_round1_responders(group, members, text, history).1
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

#[allow(clippy::too_many_arguments)]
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
    thread_id: Option<&str>,
    dispatch_id: Option<&str>,
    operation_id: Option<&str>,
) -> Result<BotChatMessageRecord, String> {
    let history = if let Some(tid) = thread_id {
        state
            .storage
            .list_bot_chat_messages_for_thread(room_kind, room_id, tid, 40)
            .unwrap_or_default()
    } else {
        state
            .storage
            .list_bot_chat_messages(room_kind, room_id, 40)
            .unwrap_or_default()
    };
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
                Some((grp, members)) => parse_room_input(&res.content, members, Some(grp))
                    .mentioned_bot_ids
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
                thread_id: thread_id.map(str::to_string),
                dispatch_id: dispatch_id.map(str::to_string),
                operation_id: operation_id.map(str::to_string),
                attachments: Vec::new(),
                input_source: Some("agent".to_string()),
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
        thread_id: None,
        dispatch_id: None,
        operation_id: None,
        attachments: Vec::new(),
        input_source: Some("text".to_string()),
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
            None,
            None,
            None,
        )
        .await;
    });

    Ok((user_msg, reply_id))
}

#[derive(Debug, Clone, Default)]
pub struct GroupChatSendOptions {
    pub thread_id: Option<String>,
    pub provider_override: Option<String>,
    pub model_override: Option<String>,
    pub attachments: Vec<MessageAttachment>,
    pub input_source: Option<String>,
}

/// Posts a user message into a multi-bot group chat and runs bounded turn-limited discussion rounds.
pub async fn send_bot_group_message(
    state: AppState,
    group_id: String,
    text: String,
) -> Result<(BotChatMessageRecord, Vec<String>), (StatusCode, Value)> {
    send_bot_group_message_with_options(state, group_id, text, GroupChatSendOptions::default()).await
}

/// MVP-2 Multi-Bot Group Chat entry point driven by `GroupDispatchFsm` (4-guard anti-loop protection),
/// `TurnDispatchRecord` SQLite ledger, inline `/model` directives, and Pet paper-plane handoffs.
pub async fn send_bot_group_message_with_options(
    state: AppState,
    group_id: String,
    text: String,
    opts: GroupChatSendOptions,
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

    let prior_history = if let Some(ref tid) = opts.thread_id {
        state
            .storage
            .list_bot_chat_messages_for_thread("group", &group.id, tid, 40)
            .unwrap_or_default()
    } else {
        state
            .storage
            .list_bot_chat_messages("group", &group.id, 40)
            .unwrap_or_default()
    };

    let (parsed, round1) = select_round1_responders(&group, &members, clean, &prior_history);
    let round1_ids: Vec<String> = round1.iter().map(|b| b.id.clone()).collect();
    let effective_model_override = opts.model_override.or(parsed.model_override.clone());
    let dispatch_id = format!("dsp_{}", &Uuid::new_v4().simple().to_string()[..12]);
    let effective_thread_id = opts.thread_id.clone().unwrap_or_else(|| group.id.clone());

    // Validate execution capability only when at least one responder will be woken:
    // CLI-bound bots with an installed CLI binary do not require an HTTP LLM provider.
    if let Some(first_bot) = round1.first() {
        let has_cli = matches!(
            first_bot.agent.platform,
            AgentPlatformKind::ClaudeCode | AgentPlatformKind::Codex | AgentPlatformKind::OpenCode
        ) && resolve_platform_cli_binary(first_bot.agent.platform).is_some();
        if !has_cli {
            resolve_bot_llm(
                &state,
                first_bot,
                opts.provider_override.as_deref(),
                effective_model_override.as_deref(),
            )
            .map_err(|e| (StatusCode::BAD_REQUEST, json!({ "ok": false, "error": e })))?;
        }
    }

    let user_msg = BotChatMessageRecord {
        id: format!("bmsg_{}", Uuid::new_v4().simple()),
        room_kind: "group".to_string(),
        room_id: group.id.clone(),
        sender_kind: "user".to_string(),
        sender_id: "user".to_string(),
        sender_name: "Operator".to_string(),
        content: clean.to_string(),
        reasoning: None,
        mentions: parsed.mentioned_bot_ids.clone(),
        round_no: 0,
        model: effective_model_override.clone(),
        provider_id: opts.provider_override.clone(),
        tokens_in: None,
        tokens_out: None,
        dispatched_ref: None,
        thread_id: opts.thread_id.clone(),
        dispatch_id: Some(dispatch_id.clone()),
        operation_id: None,
        attachments: opts.attachments,
        input_source: Some(opts.input_source.unwrap_or_else(|| "text".to_string())),
        created_at: now_ms(),
    };
    state
        .storage
        .append_bot_chat_message(&user_msg)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, json!({ "ok": false, "error": e })))?;
    state.event_bus.publish_with_meta(
        "bots",
        Some(&group.id),
        json!({
            "action": "message-added",
            "roomKind": "group",
            "roomId": group.id,
            "threadId": opts.thread_id,
            "dispatchId": dispatch_id,
        }),
        None,
    );

    if round1_ids.is_empty() {
        return Ok((user_msg, round1_ids));
    }

    let st = state.clone();
    let user_msg_id = user_msg.id.clone();
    let thread_opt = opts.thread_id.clone();
    let prov_override = opts.provider_override.clone();
    let initial_round1_ids = round1_ids.clone();
    let group_inbox = InboxQueue::new();
    st.agent_runtime.register_inbox(&group.id, group_inbox.clone());
    if let Some(ref tid) = thread_opt {
        st.agent_runtime.register_inbox(tid, group_inbox.clone());
    }

    tokio::spawn(async move {
        let mut fsm = GroupDispatchFsm::new(
            dispatch_id.clone(),
            group.max_rounds,
            group.max_parallel_bots,
            group.coordinator_bot_id.clone(),
        );
        let Ok(mut active_ids) = fsm.start_round1(initial_round1_ids) else {
            st.agent_runtime.unregister_inbox(&group.id);
            if let Some(ref tid) = thread_opt {
                st.agent_runtime.unregister_inbox(tid);
            }
            return;
        };
        if let Some(ref tid) = thread_opt {
            let _ = st
                .storage
                .update_bot_thread_status(tid, "running", Some(&dispatch_id));
        }

        let mut round: u32 = 1;
        let mut triggered_by_actor = "user".to_string();

        loop {
            if active_ids.is_empty() || fsm.is_terminal() || group_inbox.is_cancelled() {
                if group_inbox.is_cancelled() {
                    fsm.cancel();
                }
                break;
            }

            // Absorb any mid-turn user Steer messages into the thread history before next round
            for steer in group_inbox.claim_steers_only() {
                let steer_msg = BotChatMessageRecord {
                    id: format!("bmsg_{}", Uuid::new_v4().simple()),
                    room_kind: "group".to_string(),
                    room_id: group.id.clone(),
                    sender_kind: "user".to_string(),
                    sender_id: "user".to_string(),
                    sender_name: "Operator (Steer)".to_string(),
                    content: steer.content,
                    reasoning: None,
                    mentions: Vec::new(),
                    round_no: round,
                    model: None,
                    provider_id: None,
                    tokens_in: None,
                    tokens_out: None,
                    dispatched_ref: None,
                    thread_id: thread_opt.clone(),
                    dispatch_id: Some(dispatch_id.clone()),
                    operation_id: None,
                    attachments: Vec::new(),
                    input_source: Some("steer".to_string()),
                    created_at: now_ms(),
                };
                let _ = st.storage.append_bot_chat_message(&steer_msg);
            }

            let mut reports: Vec<SettledTurnReport> = Vec::new();
            let mut next_trigger_actor = triggered_by_actor.clone();

            for bot_id in &active_ids {
                if group_inbox.is_cancelled() {
                    fsm.cancel();
                    break;
                }
                let Some(bot) = members.iter().find(|m| &m.id == bot_id) else {
                    continue;
                };

                let is_cli_platform = matches!(
                    bot.agent.platform,
                    AgentPlatformKind::ClaudeCode
                        | AgentPlatformKind::Codex
                        | AgentPlatformKind::OpenCode
                );
                let cli_available =
                    is_cli_platform && resolve_platform_cli_binary(bot.agent.platform).is_some();

                let llm_resolved = resolve_bot_llm(
                    &st,
                    bot,
                    prov_override.as_deref(),
                    effective_model_override.as_deref(),
                )
                .ok();
                if !cli_available && llm_resolved.is_none() {
                    continue;
                }

                // Resolve workspace root & auto-provision isolated Git Worktree when configured
                let base_dir = bot
                    .default_project_id
                    .as_deref()
                    .or(group.default_project_id.as_deref())
                    .and_then(|pid| st.storage.get_project(pid).ok().flatten())
                    .map(|p| PathBuf::from(p.root_path))
                    .or_else(|| group.workspace_root.as_deref().map(PathBuf::from))
                    .filter(|p| p.exists())
                    .unwrap_or_else(|| st.config.deck_home.clone());
                let (worktree_dir, resume_sid) =
                    ensure_bot_workspace(&st, &base_dir, &effective_thread_id, bot);

                let op_id = format!("op_{}", &Uuid::new_v4().simple().to_string()[..12]);
                let reply_id = format!("bmsg_{}", Uuid::new_v4().simple());
                let started_at = now_ms();
                let planned_model = effective_model_override
                    .clone()
                    .or_else(|| bot.agent.default_model.clone())
                    .or_else(|| llm_resolved.as_ref().map(|(_, m)| m.clone()))
                    .unwrap_or_else(|| bot.agent.platform.as_str().to_string());

                let mut turn_rec = TurnDispatchRecord {
                    operation_id: op_id.clone(),
                    dispatch_id: dispatch_id.clone(),
                    thread_id: effective_thread_id.clone(),
                    round_no: round,
                    bot_id: bot.id.clone(),
                    host_env_id: bot.agent.execution_host_id.clone(),
                    platform: bot.agent.platform,
                    agent_session_id: resume_sid.clone(),
                    worktree_path: Some(worktree_dir.to_string_lossy().to_string()),
                    model_used: Some(planned_model.clone()),
                    triggered_by_message_id: user_msg_id.clone(),
                    triggered_by_actor: triggered_by_actor.clone(),
                    status: "thinking".to_string(),
                    pending_ask_id: None,
                    fence_token: None,
                    handed_off_bot_ids: Vec::new(),
                    tokens_in: None,
                    tokens_out: None,
                    duration_ms: None,
                    error_code: None,
                    error_message: None,
                    created_at: started_at,
                    finished_at: None,
                };
                let _ = st.storage.upsert_turn_dispatch(&turn_rec);

                // Dual-track execution: CLI-bound bots with installed CLI binary run via CliStreamDriver
                // inside their dedicated Git Worktree; LLM bots run via existing streaming/native flow.
                if cli_available {
                    let history = if let Some(ref tid) = thread_opt {
                        st.storage
                            .list_bot_chat_messages_for_thread("group", &group.id, tid, 20)
                            .unwrap_or_default()
                    } else {
                        st.storage
                            .list_bot_chat_messages("group", &group.id, 20)
                            .unwrap_or_default()
                    };
                    let transcript_lines: Vec<String> = history
                        .iter()
                        .map(|m| format!("[{} (@{})]: {}", m.sender_name, m.sender_id, m.content))
                        .collect();
                    let member_tags: Vec<String> = members
                        .iter()
                        .map(|m| format!("@{} ({})", m.id, m.role))
                        .collect();
                    let sys_prompt = format!(
                        "{}\n\nGroup: {} | Members: {}\nWorkspace: {}",
                        bot.soul_md.trim(),
                        group.name,
                        member_tags.join(", "),
                        worktree_dir.display()
                    );
                    let user_prompt = transcript_lines.join("\n");

                    let bus = st.event_bus.clone();
                    let rid = group.id.clone();
                    let bid = bot.id.clone();
                    let bname = bot.name.clone();
                    let mid = reply_id.clone();
                    let drv_req = AgentDriverRequest {
                        session_id: format!("bot:{}:{}", effective_thread_id, bot.id),
                        actor_id: format!("bot:{}", bot.id),
                        platform: bot.agent.platform,
                        workspace_dir: worktree_dir.clone(),
                        system_prompt: sys_prompt,
                        user_prompt,
                        model_override: Some(planned_model.clone()),
                        resume_session_id: resume_sid,
                        provider: llm_resolved.map(|(p, _)| p),
                        max_steps: 8,
                        require_read_before_edit: true,
                        auto_approve_tools: false,
                    };

                    match dispatch_agent_turn(&st, drv_req, &group_inbox, move |delta| {
                        bus.publish_with_meta(
                            "bot-stream",
                            Some(&rid),
                            json!({
                                "roomKind": "group",
                                "roomId": rid,
                                "messageId": mid,
                                "botId": bid,
                                "botName": bname,
                                "roundNo": round,
                                "event": "delta",
                                "delta": delta.content,
                                "reasoningDelta": delta.reasoning,
                            }),
                            None,
                        );
                    })
                    .await
                    {
                        Ok(outcome) => {
                            let finished = now_ms();
                            if let Some(ref sid) = outcome.agent_session_id {
                                let _ = st.storage.upsert_bot_thread_worktree(
                                    BotThreadWorktreeRecord {
                                        thread_id: effective_thread_id.clone(),
                                        bot_id: bot.id.clone(),
                                        host_env_id: bot.agent.execution_host_id.clone(),
                                        agent_session_id: Some(sid.clone()),
                                        worktree_path: outcome.worktree_path.clone(),
                                        git_branch: None,
                                        last_checkpoint_ref: None,
                                        updated_at: finished,
                                    },
                                );
                            }
                            let mentions: Vec<String> =
                                parse_room_input(&outcome.content, &members, Some(&group))
                                    .mentioned_bot_ids
                                    .into_iter()
                                    .filter(|id| id != &bot.id)
                                    .collect();
                            let msg_rec = BotChatMessageRecord {
                                id: reply_id,
                                room_kind: "group".to_string(),
                                room_id: group.id.clone(),
                                sender_kind: "bot".to_string(),
                                sender_id: bot.id.clone(),
                                sender_name: bot.name.clone(),
                                content: outcome.content.clone(),
                                reasoning: outcome.reasoning,
                                mentions: mentions.clone(),
                                round_no: round,
                                model: Some(outcome.model_used.clone()),
                                provider_id: Some(outcome.driver_kind.clone()),
                                tokens_in: outcome.tokens_in,
                                tokens_out: outcome.tokens_out,
                                dispatched_ref: outcome.agent_session_id.clone(),
                                thread_id: thread_opt.clone(),
                                dispatch_id: Some(dispatch_id.clone()),
                                operation_id: Some(op_id.clone()),
                                attachments: Vec::new(),
                                input_source: Some("cli_agent".to_string()),
                                created_at: finished,
                            };
                            let _ = st.storage.append_bot_chat_message(&msg_rec);
                            if bot.auto_memory {
                                commit_auto_memory_notes(&st, &bot.id, &msg_rec.content);
                            }
                            st.event_bus.publish_with_meta(
                                "bot-stream",
                                Some(&group.id),
                                json!({
                                    "roomKind": "group",
                                    "roomId": group.id,
                                    "messageId": msg_rec.id,
                                    "botId": bot.id,
                                    "botName": bot.name,
                                    "roundNo": round,
                                    "event": "done",
                                    "turn": msg_rec,
                                    "artifactDelta": outcome.artifact_delta,
                                    "mutatedFiles": outcome.mutated_files,
                                    "worktreePath": outcome.worktree_path,
                                }),
                                None,
                            );
                            st.event_bus.publish_with_meta(
                                "bots",
                                Some(&group.id),
                                json!({ "action": "message-added", "roomKind": "group", "roomId": group.id }),
                                None,
                            );

                            turn_rec.status = if outcome.cancelled {
                                "cancelled".to_string()
                            } else {
                                "completed".to_string()
                            };
                            turn_rec.agent_session_id = outcome.agent_session_id;
                            turn_rec.worktree_path = Some(outcome.worktree_path);
                            turn_rec.model_used = Some(outcome.model_used);
                            turn_rec.handed_off_bot_ids = mentions;
                            turn_rec.tokens_in = outcome.tokens_in;
                            turn_rec.tokens_out = outcome.tokens_out;
                            turn_rec.duration_ms = Some(finished.saturating_sub(started_at));
                            turn_rec.finished_at = Some(finished);
                            let _ = st.storage.upsert_turn_dispatch(&turn_rec);
                            next_trigger_actor = format!("@{}", bot.id);
                            reports.push(SettledTurnReport {
                                operation_id: op_id,
                                bot_id: bot.id.clone(),
                                reply_text: outcome.content,
                                artifact_delta: outcome.artifact_delta,
                            });
                        }
                        Err(err) => {
                            let finished = now_ms();
                            turn_rec.status = "failed".to_string();
                            turn_rec.duration_ms = Some(finished.saturating_sub(started_at));
                            turn_rec.error_code = Some("CLI_AGENT_FAILED".to_string());
                            turn_rec.error_message = Some(err);
                            turn_rec.finished_at = Some(finished);
                            let _ = st.storage.upsert_turn_dispatch(&turn_rec);
                        }
                    }
                    continue;
                }

                let Some((prov, model)) = llm_resolved else {
                    continue;
                };
                match execute_bot_reply(
                    &st,
                    "group",
                    &group.id,
                    bot,
                    &prov,
                    &model,
                    round,
                    Some((&group, &members)),
                    reply_id,
                    thread_opt.as_deref(),
                    Some(&dispatch_id),
                    Some(&op_id),
                )
                .await
                {
                    Ok(reply) => {
                        let finished = now_ms();
                        turn_rec.status = "completed".to_string();
                        turn_rec.handed_off_bot_ids = reply.mentions.clone();
                        turn_rec.tokens_in = reply.tokens_in;
                        turn_rec.tokens_out = reply.tokens_out;
                        turn_rec.duration_ms = Some(finished.saturating_sub(started_at));
                        turn_rec.finished_at = Some(finished);
                        let _ = st.storage.upsert_turn_dispatch(&turn_rec);
                        next_trigger_actor = format!("@{}", bot.id);
                        reports.push(SettledTurnReport {
                            operation_id: op_id,
                            bot_id: bot.id.clone(),
                            reply_text: reply.content,
                            artifact_delta: 0,
                        });
                    }
                    Err(err) => {
                        let finished = now_ms();
                        turn_rec.status = "failed".to_string();
                        turn_rec.duration_ms = Some(finished.saturating_sub(started_at));
                        turn_rec.error_code = Some("LLM_COMPLETION_FAILED".to_string());
                        turn_rec.error_message = Some(err);
                        turn_rec.finished_at = Some(finished);
                        let _ = st.storage.upsert_turn_dispatch(&turn_rec);
                    }
                }
            }

            match fsm.settle_round(&group, &members, &reports) {
                RoundTransition::NextRound {
                    round: next_round,
                    targets,
                    handoff_pairs,
                } => {
                    // Trigger desktop/mobile Pet paper-plane handoff animations
                    for (from_id, to_id) in &handoff_pairs {
                        let from_pet = members
                            .iter()
                            .find(|m| &m.id == from_id)
                            .and_then(|m| m.pet_id.as_deref())
                            .unwrap_or(from_id.as_str());
                        let to_pet = members
                            .iter()
                            .find(|m| &m.id == to_id)
                            .and_then(|m| m.pet_id.as_deref())
                            .unwrap_or(to_id.as_str());
                        if let Ok(mut director) = st.pets.lock() {
                            director.trigger_paper_plane(
                                from_pet,
                                to_pet,
                                &format!("@{from_id} → @{to_id} (R{next_round})"),
                                now_ms(),
                            );
                        }
                        st.event_bus.publish_with_meta(
                            "pets",
                            Some(&group.id),
                            json!({
                                "action": "paper-plane-flight",
                                "fromBot": from_id,
                                "toBot": to_id,
                                "fromPet": from_pet,
                                "toPet": to_pet,
                                "roundNo": next_round,
                            }),
                            None,
                        );
                    }
                    round = next_round;
                    active_ids = targets;
                    triggered_by_actor = next_trigger_actor;
                }
                RoundTransition::Completed { total_rounds } => {
                    if let Some(ref tid) = thread_opt {
                        let _ = st.storage.update_bot_thread_status(tid, "active", None);
                    }
                    st.event_bus.publish_with_meta(
                        "bot-stream",
                        Some(&group.id),
                        json!({
                            "roomKind": "group",
                            "roomId": group.id,
                            "threadId": thread_opt,
                            "dispatchId": dispatch_id,
                            "event": "discussion-complete",
                            "roundNo": total_rounds,
                        }),
                        None,
                    );
                    return;
                }
                RoundTransition::CircuitBroken {
                    reason,
                    halted_targets,
                } => {
                    let reason_text = match reason {
                        CircuitBreakerReason::MaxRoundsReached => {
                            format!("Reached maxRounds ({})", fsm.max_rounds)
                        }
                        CircuitBreakerReason::PingPongCycleDetected => {
                            "Detected zero-progress ping-pong @mention cycle".to_string()
                        }
                        CircuitBreakerReason::PerBotTurnCapReached => {
                            "Reached per-bot turn quota within dispatch batch".to_string()
                        }
                    };
                    let breaker_msg = BotChatMessageRecord {
                        id: format!("bmsg_{}", Uuid::new_v4().simple()),
                        room_kind: "group".to_string(),
                        room_id: group.id.clone(),
                        sender_kind: "system".to_string(),
                        sender_id: "circuit-breaker".to_string(),
                        sender_name: "Convergence Guard".to_string(),
                        content: format!(
                            "{reason_text}; halting further @mention handoffs ({}).",
                            halted_targets.join(", ")
                        ),
                        reasoning: None,
                        mentions: Vec::new(),
                        round_no: round,
                        model: None,
                        provider_id: None,
                        tokens_in: None,
                        tokens_out: None,
                        dispatched_ref: None,
                        thread_id: thread_opt.clone(),
                        dispatch_id: Some(dispatch_id.clone()),
                        operation_id: None,
                        attachments: Vec::new(),
                        input_source: Some("system".to_string()),
                        created_at: now_ms(),
                    };
                    let _ = st.storage.append_bot_chat_message(&breaker_msg);
                    if let Some(ref tid) = thread_opt {
                        let _ = st.storage.update_bot_thread_status(tid, "active", None);
                    }
                    st.event_bus.publish_with_meta(
                        "bot-stream",
                        Some(&group.id),
                        json!({
                            "roomKind": "group",
                            "roomId": group.id,
                            "threadId": thread_opt,
                            "dispatchId": dispatch_id,
                            "event": "circuit-breaker",
                            "reason": reason,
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
                RoundTransition::IgnoredStale => {
                    if let Some(ref tid) = thread_opt {
                        let _ = st.storage.update_bot_thread_status(tid, "active", None);
                    }
                    return;
                }
            }
        }

        if let Some(ref tid) = thread_opt {
            let _ = st.storage.update_bot_thread_status(tid, "active", None);
            st.agent_runtime.unregister_inbox(tid);
        }
        st.agent_runtime.unregister_inbox(&group.id);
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
        thread_id: None,
        dispatch_id: None,
        operation_id: None,
        attachments: Vec::new(),
        input_source: Some("im".to_string()),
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
        thread_id: None,
        dispatch_id: None,
        operation_id: None,
        attachments: Vec::new(),
        input_source: Some("im".to_string()),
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
            aliases: Vec::new(),
            role: role.to_string(),
            agent: magpie_contracts::domain::BotAgentBinding::default(),
            pet_id: None,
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
            workspace_root: None,
            coordinator_bot_id: None,
            members: Vec::new(),
            max_parallel_bots: 3,
            default_scale_workflow_id: None,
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
