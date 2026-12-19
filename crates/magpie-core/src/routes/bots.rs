use std::sync::Arc;

use axum::extract::{Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use magpie_contracts::domain::{
    AgentPlatformKind, BotAgentBinding, BotGroupRecord, BotThreadWorktreeRecord, GroupMemberSpec,
    GroupThreadRecord, MessageAttachment,
};
use magpie_im::{AutomationRule, BotProfile};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::bot_chat::{
    dispatch_bot_action, send_bot_dm, send_bot_group_message_with_options, BotDispatchRequest,
    GroupChatSendOptions,
};
use crate::server::{now_ms, AppState};

pub async fn handle_list_bots(State(state): State<AppState>) -> impl IntoResponse {
    let bots = state
        .bots
        .lock()
        .map(|c| c.list_bots())
        .unwrap_or_default();
    Json(json!({
        "at": now_ms(),
        "bots": bots,
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveBotBody {
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub aliases: Option<Vec<String>>,
    #[serde(default = "default_bot_role")]
    pub role: String,
    #[serde(default)]
    pub agent: Option<BotAgentBinding>,
    #[serde(default)]
    pub agent_platform: Option<String>,
    #[serde(default)]
    pub pet_id: Option<String>,
    #[serde(default)]
    pub default_project_id: Option<String>,
    #[serde(default)]
    pub default_agent_def_id: Option<String>,
    #[serde(default)]
    pub provider_id: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    #[serde(default)]
    pub avatar_skin: Option<String>,
    #[serde(default)]
    pub auto_memory: Option<bool>,
    #[serde(default)]
    pub channels: Option<Vec<String>>,
    #[serde(default)]
    pub soul_md: Option<String>,
    #[serde(default)]
    pub memory_md: Option<String>,
    #[serde(default)]
    pub enabled: Option<bool>,
}

fn default_bot_role() -> String {
    "assistant".to_string()
}

pub async fn handle_save_bot(
    State(state): State<AppState>,
    Json(body): Json<SaveBotBody>,
) -> Response {
    let name = body.name.trim().to_string();
    if name.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "bot name must not be empty" })),
        )
            .into_response();
    }
    let id = body
        .id
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("bot_{}", Uuid::new_v4().simple()));

    let bots_arc = Arc::clone(&state.bots);
    let bus = state.event_bus.clone();
    let res = tokio::task::spawn_blocking(move || {
        let mut center = bots_arc.lock().map_err(|_| "bots lock poisoned".to_string())?;
        let existing = center.get_bot(&id);
        let mut agent = match body.agent {
            Some(a) => a,
            None => existing
                .as_ref()
                .map(|e| e.agent.clone())
                .unwrap_or_default(),
        };
        if let Some(ref raw_plat) = body.agent_platform {
            let trimmed = raw_plat.trim();
            if !trimmed.is_empty() {
                let parsed = AgentPlatformKind::parse_loose(trimmed)
                    .ok_or_else(|| format!("unsupported agentPlatform `{trimmed}`"))?;
                agent.platform = parsed;
            }
        }
        let profile = BotProfile {
            id: id.clone(),
            name,
            aliases: body
                .aliases
                .unwrap_or_else(|| existing.as_ref().map(|e| e.aliases.clone()).unwrap_or_default()),
            role: body.role.trim().to_string(),
            agent,
            pet_id: match body.pet_id {
                Some(s) => (!s.trim().is_empty()).then(|| s.trim().to_string()),
                None => existing.as_ref().and_then(|e| e.pet_id.clone()),
            },
            default_project_id: body
                .default_project_id
                .or_else(|| existing.as_ref().and_then(|e| e.default_project_id.clone())),
            default_agent_def_id: body
                .default_agent_def_id
                .or_else(|| existing.as_ref().and_then(|e| e.default_agent_def_id.clone())),
            provider_id: match body.provider_id {
                Some(s) => (!s.trim().is_empty()).then(|| s.trim().to_string()),
                None => existing.as_ref().and_then(|e| e.provider_id.clone()),
            },
            model: match body.model {
                Some(s) => (!s.trim().is_empty()).then(|| s.trim().to_string()),
                None => existing.as_ref().and_then(|e| e.model.clone()),
            },
            reasoning_effort: match body.reasoning_effort {
                Some(s) => (!s.trim().is_empty()).then(|| s.trim().to_string()),
                None => existing.as_ref().and_then(|e| e.reasoning_effort.clone()),
            },
            avatar_skin: match body.avatar_skin {
                Some(s) => (!s.trim().is_empty()).then(|| s.trim().to_string()),
                None => existing.as_ref().and_then(|e| e.avatar_skin.clone()),
            },
            auto_memory: body
                .auto_memory
                .unwrap_or_else(|| existing.as_ref().is_some_and(|e| e.auto_memory)),
            channels: body
                .channels
                .unwrap_or_else(|| existing.as_ref().map(|e| e.channels.clone()).unwrap_or_default()),
            enabled: body
                .enabled
                .unwrap_or_else(|| existing.as_ref().is_none_or(|e| e.enabled)),
            soul_md: body
                .soul_md
                .unwrap_or_else(|| existing.as_ref().map(|e| e.soul_md.clone()).unwrap_or_default()),
            memory_md: body
                .memory_md
                .unwrap_or_else(|| existing.as_ref().map(|e| e.memory_md.clone()).unwrap_or_default()),
            created_at: existing.as_ref().map(|e| e.created_at).unwrap_or(0),
            updated_at: 0,
        };
        center.save_bot(profile)
    })
    .await
    .unwrap_or_else(|e| Err(format!("spawn_blocking failed: {e}")));

    match res {
        Ok(bot) => {
            bus.publish_with_meta(
                "bots",
                Some(&bot.id),
                json!({ "action": "bot-saved", "bot": bot }),
                None,
            );
            Json(json!({ "ok": true, "bot": bot })).into_response()
        }
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_delete_bot(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let res = state
        .bots
        .lock()
        .map_err(|_| "bots lock poisoned".to_string())
        .and_then(|mut c| c.delete_bot(&id));
    match res {
        Ok(deleted) => {
            state.event_bus.publish_with_meta(
                "bots",
                Some(&id),
                json!({ "action": "bot-deleted", "id": id, "deleted": deleted }),
                None,
            );
            Json(json!({ "ok": true, "deleted": deleted })).into_response()
        }
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_bot_history(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> impl IntoResponse {
    let entries = state
        .bots
        .lock()
        .map(|c| c.list_memory_history(&id))
        .unwrap_or_default();
    Json(json!({
        "at": now_ms(),
        "entries": entries,
    }))
}

pub async fn handle_list_automations(State(state): State<AppState>) -> impl IntoResponse {
    let (rules, runs) = state
        .bots
        .lock()
        .map(|c| (c.list_automations(), c.list_automation_runs(None)))
        .unwrap_or_default();
    Json(json!({
        "at": now_ms(),
        "rules": rules,
        "runs": runs,
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveAutomationBody {
    #[serde(default)]
    pub id: Option<String>,
    pub bot_id: String,
    pub name: String,
    pub schedule: String,
    #[serde(default)]
    pub precheck_cmd: Option<String>,
    pub action_kind: String,
    #[serde(default)]
    pub target_project_id: Option<String>,
    #[serde(default)]
    pub enabled: Option<bool>,
}

pub async fn handle_save_automation(
    State(state): State<AppState>,
    Json(body): Json<SaveAutomationBody>,
) -> Response {
    let id = body
        .id
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("auto_{}", Uuid::new_v4().simple()));

    let res = state
        .bots
        .lock()
        .map_err(|_| "bots lock poisoned".to_string())
        .and_then(|mut c| {
            let existing = c.list_automations().into_iter().find(|r| r.id == id);
            let rule = AutomationRule {
                id: id.clone(),
                bot_id: body.bot_id.trim().to_string(),
                name: body.name.trim().to_string(),
                schedule: body.schedule.trim().to_string(),
                precheck_cmd: body.precheck_cmd,
                action_kind: body.action_kind.trim().to_string(),
                target_project_id: body.target_project_id,
                enabled: body.enabled.unwrap_or(true),
                last_run_at: existing.as_ref().and_then(|r| r.last_run_at),
                last_status: existing.as_ref().and_then(|r| r.last_status.clone()),
                last_output: existing.and_then(|r| r.last_output),
            };
            c.save_automation(rule)
        });

    match res {
        Ok(rule) => {
            state.event_bus.publish_with_meta(
                "bots",
                Some(&rule.id),
                json!({ "action": "automation-saved", "rule": rule }),
                None,
            );
            Json(json!({ "ok": true, "rule": rule })).into_response()
        }
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_run_automation_now(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let bots_arc = Arc::clone(&state.bots);
    let rule_id = id.clone();
    let res = tokio::task::spawn_blocking(move || {
        let mut center = bots_arc.lock().map_err(|_| "bots lock poisoned".to_string())?;
        center.run_automation_now(&rule_id)
    })
    .await
    .unwrap_or_else(|e| Err(format!("spawn_blocking failed: {e}")));

    match res {
        Ok(run) => {
            state.event_bus.publish_with_meta(
                "bots",
                Some(&id),
                json!({ "action": "automation-run", "run": run }),
                None,
            );
            Json(json!({ "ok": true, "run": run })).into_response()
        }
        Err(err) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_delete_automation(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let res = state
        .bots
        .lock()
        .map_err(|_| "bots lock poisoned".to_string())
        .and_then(|mut c| c.delete_automation(&id));
    match res {
        Ok(deleted) => {
            state.event_bus.publish_with_meta(
                "bots",
                Some(&id),
                json!({ "action": "automation-deleted", "id": id, "deleted": deleted }),
                None,
            );
            Json(json!({ "ok": true, "deleted": deleted })).into_response()
        }
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

// --- Campaign 2: Bot Private Chat, Memory Append, Group Chat & Task Dispatch ---

pub async fn handle_list_bot_messages(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> impl IntoResponse {
    let messages = state
        .storage
        .list_bot_chat_messages("dm", &id, 200)
        .unwrap_or_default();
    Json(json!({ "at": now_ms(), "messages": messages }))
}

pub async fn handle_clear_bot_messages(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> impl IntoResponse {
    let cleared = state.storage.clear_bot_chat_messages("dm", &id).unwrap_or(0);
    state.event_bus.publish_with_meta(
        "bots",
        Some(&id),
        json!({ "action": "messages-cleared", "roomKind": "dm", "roomId": id }),
        None,
    );
    Json(json!({ "ok": true, "cleared": cleared }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotChatBody {
    pub text: String,
    #[serde(default)]
    pub provider_id: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub thread_id: Option<String>,
    #[serde(default)]
    pub attachments: Vec<MessageAttachment>,
    #[serde(default)]
    pub input_source: Option<String>,
}

pub async fn handle_bot_dm_chat(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<BotChatBody>,
) -> Response {
    match send_bot_dm(state, id, body.text, body.provider_id, body.model).await {
        Ok((user_turn, reply_message_id)) => Json(json!({
            "ok": true,
            "userTurn": user_turn,
            "replyMessageId": reply_message_id,
        }))
        .into_response(),
        Err((code, err)) => (code, Json(err)).into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppendMemoryBody {
    pub note: String,
}

pub async fn handle_bot_append_memory(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<AppendMemoryBody>,
) -> Response {
    let bots_arc = Arc::clone(&state.bots);
    let bid = id.clone();
    let note = body.note;
    let res = tokio::task::spawn_blocking(move || {
        let mut center = bots_arc.lock().map_err(|_| "bots lock poisoned".to_string())?;
        center.append_memory(&bid, &note)
    })
    .await
    .unwrap_or_else(|e| Err(format!("spawn_blocking failed: {e}")));

    match res {
        Ok(bot) => {
            state.event_bus.publish_with_meta(
                "bots",
                Some(&bot.id),
                json!({ "action": "memory-committed", "bot": bot }),
                None,
            );
            Json(json!({ "ok": true, "bot": bot })).into_response()
        }
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_list_bot_groups(State(state): State<AppState>) -> impl IntoResponse {
    let groups = state.storage.list_bot_groups().unwrap_or_default();
    Json(json!({ "at": now_ms(), "groups": groups }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveBotGroupBody {
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub topic: Option<String>,
    #[serde(default)]
    pub member_bot_ids: Vec<String>,
    #[serde(default)]
    pub default_project_id: Option<String>,
    #[serde(default)]
    pub workspace_root: Option<String>,
    #[serde(default)]
    pub coordinator_bot_id: Option<String>,
    #[serde(default)]
    pub members: Vec<GroupMemberSpec>,
    #[serde(default)]
    pub max_rounds: Option<u32>,
    #[serde(default)]
    pub max_parallel_bots: Option<u32>,
    #[serde(default)]
    pub routing_mode: Option<String>,
    #[serde(default)]
    pub default_scale_workflow_id: Option<String>,
}

pub async fn handle_save_bot_group(
    State(state): State<AppState>,
    Json(body): Json<SaveBotGroupBody>,
) -> Response {
    let name = body.name.trim().to_string();
    if name.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "group name must not be empty" })),
        )
            .into_response();
    }
    let grp = BotGroupRecord {
        id: body
            .id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("bgrp_{}", Uuid::new_v4().simple())),
        name,
        topic: body.topic.unwrap_or_default().trim().to_string(),
        member_bot_ids: body.member_bot_ids,
        default_project_id: body
            .default_project_id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        max_rounds: body.max_rounds.unwrap_or(4).clamp(1, 8),
        routing_mode: body
            .routing_mode
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "mention-or-auto".to_string()),
        workspace_root: body
            .workspace_root
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        coordinator_bot_id: body
            .coordinator_bot_id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        members: body.members,
        max_parallel_bots: body.max_parallel_bots.unwrap_or(3).clamp(1, 16),
        default_scale_workflow_id: body
            .default_scale_workflow_id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        created_at: 0,
        updated_at: 0,
    };
    match state.storage.upsert_bot_group(grp) {
        Ok(saved) => {
            state.event_bus.publish_with_meta(
                "bots",
                Some(&saved.id),
                json!({ "action": "group-saved", "group": saved }),
                None,
            );
            Json(json!({ "ok": true, "group": saved })).into_response()
        }
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_delete_bot_group(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> impl IntoResponse {
    let deleted = state.storage.delete_bot_group(&id).unwrap_or(false);
    state.event_bus.publish_with_meta(
        "bots",
        Some(&id),
        json!({ "action": "group-deleted", "id": id, "deleted": deleted }),
        None,
    );
    Json(json!({ "ok": true, "deleted": deleted }))
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct GroupMessagesQuery {
    #[serde(default)]
    pub thread_id: Option<String>,
}

pub async fn handle_list_group_messages(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Query(q): Query<GroupMessagesQuery>,
) -> impl IntoResponse {
    let messages = if let Some(tid) = q.thread_id.as_deref().map(str::trim).filter(|s| !s.is_empty())
    {
        state
            .storage
            .list_bot_chat_messages_for_thread("group", &id, tid, 200)
            .unwrap_or_default()
    } else {
        state
            .storage
            .list_bot_chat_messages("group", &id, 200)
            .unwrap_or_default()
    };
    Json(json!({ "at": now_ms(), "messages": messages }))
}

pub async fn handle_clear_group_messages(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> impl IntoResponse {
    let cleared = state
        .storage
        .clear_bot_chat_messages("group", &id)
        .unwrap_or(0);
    state.event_bus.publish_with_meta(
        "bots",
        Some(&id),
        json!({ "action": "messages-cleared", "roomKind": "group", "roomId": id }),
        None,
    );
    Json(json!({ "ok": true, "cleared": cleared }))
}

pub async fn handle_group_chat(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<BotChatBody>,
) -> Response {
    let opts = GroupChatSendOptions {
        thread_id: body.thread_id,
        provider_override: body.provider_id,
        model_override: body.model,
        attachments: body.attachments,
        input_source: body.input_source,
    };
    match send_bot_group_message_with_options(state, id, body.text, opts).await {
        Ok((user_turn, responders)) => Json(json!({
            "ok": true,
            "userTurn": user_turn,
            "responders": responders,
        }))
        .into_response(),
        Err((code, err)) => (code, Json(err)).into_response(),
    }
}

pub async fn handle_bot_dispatch(
    State(state): State<AppState>,
    Json(body): Json<BotDispatchRequest>,
) -> Response {
    match dispatch_bot_action(state, body).await {
        Ok(val) => Json(val).into_response(),
        Err((code, err)) => (code, Json(err)).into_response(),
    }
}

// --- MVP-2: Group Threads, Worktrees & Turn Dispatches Endpoints ---

pub async fn handle_list_group_threads(
    State(state): State<AppState>,
    AxumPath(group_id): AxumPath<String>,
) -> impl IntoResponse {
    let threads = state
        .storage
        .list_bot_threads("group", &group_id)
        .unwrap_or_default();
    Json(json!({ "at": now_ms(), "threads": threads }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateGroupThreadBody {
    pub title: String,
}

pub async fn handle_create_group_thread(
    State(state): State<AppState>,
    AxumPath(group_id): AxumPath<String>,
    Json(body): Json<CreateGroupThreadBody>,
) -> Response {
    if state.storage.get_bot_group(&group_id).ok().flatten().is_none() {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "ok": false, "error": format!("bot group `{group_id}` not found") })),
        )
            .into_response();
    }
    let title = body.title.trim().to_string();
    if title.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "thread title must not be empty" })),
        )
            .into_response();
    }
    let rec = GroupThreadRecord {
        id: format!("thr_{}", &Uuid::new_v4().simple().to_string()[..12]),
        room_kind: "group".to_string(),
        room_id: group_id.clone(),
        title,
        parent_thread_id: None,
        fork_from_message_id: None,
        status: "active".to_string(),
        active_dispatch_id: None,
        created_at: 0,
        updated_at: 0,
    };
    match state.storage.create_bot_thread(rec) {
        Ok(thread) => {
            state.event_bus.publish_with_meta(
                "bot-room",
                Some(&group_id),
                json!({ "action": "thread_created", "thread": thread }),
                None,
            );
            Json(json!({ "ok": true, "thread": thread })).into_response()
        }
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ForkBotThreadBody {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub from_message_id: Option<String>,
}

pub async fn handle_fork_bot_thread(
    State(state): State<AppState>,
    AxumPath(thread_id): AxumPath<String>,
    body: Option<Json<ForkBotThreadBody>>,
) -> Response {
    let opts = body.map(|b| b.0).unwrap_or_default();
    match state.storage.fork_bot_thread(
        &thread_id,
        opts.title.as_deref(),
        opts.from_message_id.as_deref(),
    ) {
        Ok((thread, copied_messages)) => {
            state.event_bus.publish_with_meta(
                "bot-room",
                Some(&thread.room_id),
                json!({
                    "action": "thread_forked",
                    "thread": thread,
                    "copiedMessages": copied_messages,
                }),
                None,
            );
            Json(json!({
                "ok": true,
                "thread": thread,
                "copiedMessages": copied_messages,
            }))
            .into_response()
        }
        Err(err) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_delete_bot_thread(
    State(state): State<AppState>,
    AxumPath(thread_id): AxumPath<String>,
) -> impl IntoResponse {
    let deleted = state.storage.delete_bot_thread(&thread_id).unwrap_or(false);
    state.event_bus.publish_with_meta(
        "bot-room",
        Some(&thread_id),
        json!({ "action": "thread_deleted", "threadId": thread_id, "deleted": deleted }),
        None,
    );
    Json(json!({ "ok": true, "deleted": deleted }))
}

pub async fn handle_list_group_dispatches(
    State(state): State<AppState>,
    AxumPath(group_id): AxumPath<String>,
) -> impl IntoResponse {
    let dispatches = state
        .storage
        .list_turn_dispatches_by_group(&group_id, 100)
        .unwrap_or_default();
    Json(json!({ "at": now_ms(), "dispatches": dispatches }))
}

pub async fn handle_list_thread_worktrees(
    State(state): State<AppState>,
    AxumPath(thread_id): AxumPath<String>,
) -> impl IntoResponse {
    let worktrees = state
        .storage
        .list_bot_thread_worktrees(&thread_id)
        .unwrap_or_default();
    Json(json!({ "at": now_ms(), "worktrees": worktrees }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpsertThreadWorktreeBody {
    pub bot_id: String,
    #[serde(default)]
    pub host_env_id: Option<String>,
    #[serde(default)]
    pub agent_session_id: Option<String>,
    pub worktree_path: String,
    #[serde(default)]
    pub git_branch: Option<String>,
    #[serde(default)]
    pub last_checkpoint_ref: Option<String>,
}

pub async fn handle_upsert_thread_worktree(
    State(state): State<AppState>,
    AxumPath(thread_id): AxumPath<String>,
    Json(body): Json<UpsertThreadWorktreeBody>,
) -> Response {
    if state.storage.get_bot_thread(&thread_id).ok().flatten().is_none() {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "ok": false, "error": format!("thread `{thread_id}` not found") })),
        )
            .into_response();
    }
    let rec = BotThreadWorktreeRecord {
        thread_id,
        bot_id: body.bot_id.trim().to_string(),
        host_env_id: body
            .host_env_id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "local".to_string()),
        agent_session_id: body.agent_session_id,
        worktree_path: body.worktree_path.trim().to_string(),
        git_branch: body.git_branch,
        last_checkpoint_ref: body.last_checkpoint_ref,
        updated_at: 0,
    };
    match state.storage.upsert_bot_thread_worktree(rec) {
        Ok(saved) => Json(json!({ "ok": true, "worktree": saved })).into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupSteerBody {
    pub text: String,
    #[serde(default)]
    pub thread_id: Option<String>,
}

pub async fn handle_group_steer(
    State(state): State<AppState>,
    AxumPath(group_id): AxumPath<String>,
    Json(body): Json<GroupSteerBody>,
) -> Response {
    let text = body.text.trim();
    if text.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "steer text must not be empty" })),
        )
            .into_response();
    }
    let key = body
        .thread_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&group_id);
    let delivered = state.agent_runtime.steer_active(key, text)
        || (key != group_id && state.agent_runtime.steer_active(&group_id, text));
    Json(json!({
        "ok": true,
        "groupId": group_id,
        "delivered": delivered,
    }))
    .into_response()
}

pub async fn handle_group_cancel(
    State(state): State<AppState>,
    AxumPath(group_id): AxumPath<String>,
) -> impl IntoResponse {
    let cancelled = state.agent_runtime.cancel_active(&group_id);
    state.event_bus.publish_with_meta(
        "bot-stream",
        Some(&group_id),
        json!({
            "roomKind": "group",
            "roomId": group_id,
            "event": "cancelled",
            "cancelled": cancelled,
        }),
        None,
    );
    Json(json!({
        "ok": true,
        "groupId": group_id,
        "cancelled": cancelled,
    }))
}
