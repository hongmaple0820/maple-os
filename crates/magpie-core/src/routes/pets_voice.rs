use axum::body::{Body, Bytes};
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::header::{CONTENT_TYPE, HeaderName};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use magpie_contracts::honesty::SessionPhase;
use magpie_contracts::plugin::{PetEmoteRequest, PetSayRequest};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::collab_runner::record_llm_usage;
use crate::llm::{complete_chat, LlmMessage, ResolvedLlmProvider};
use crate::server::{
    get_cached_or_fresh_sessions_with_remote, now_ms, perform_send_message, AppState,
};
use crate::storage::{PetAgentBindingRecord, PetConversationTurnRecord};
use crate::voice_backend::{
    load_voice_config, normalize_stt_provider, normalize_tts_provider, probe_voice_capabilities,
    save_voice_config, synthesize_speech, transcribe_audio, VoicePublicConfig,
};

fn default_pip_binding() -> PetAgentBindingRecord {
    PetAgentBindingRecord {
        pet_id: "pip".to_string(),
        display_name: "小鹊 · Pip".to_string(),
        persona_prompt: "你是 MapleOS 桌面主管家「小鹊 · Pip」，语气精炼友善、真实诚实，擅长向用户播报多 Agent 状态、待审批事项，并把语音/文字指令准确路由给对应的工作会话。".to_string(),
        agent_definition_id: None,
        runtime_client: "pip".to_string(),
        provider_id: None,
        model: None,
        session_id: None,
        project_id: None,
        voice_lang: "zh-CN".to_string(),
        voice_name: None,
        voice_rate: 1.0,
        auto_speak: true,
        continuous_voice: false,
        updated_at: now_ms(),
    }
}

fn ensure_default_bindings(state: &AppState) -> Vec<PetAgentBindingRecord> {
    let mut list = state.storage.list_pet_bindings().unwrap_or_default();
    if !list.iter().any(|b| b.pet_id == "pip") {
        let pip = default_pip_binding();
        let _ = state.storage.upsert_pet_binding(&pip);
        list.insert(0, pip);
    }
    list
}

fn resolve_pet_llm_provider(
    state: &AppState,
    provider_id: Option<&str>,
) -> Option<ResolvedLlmProvider> {
    if let Some(pid) = provider_id.map(str::trim).filter(|s| !s.is_empty()) {
        if let Ok(Some((record, api_key))) = state.storage.get_llm_provider_with_secret(pid) {
            if record.enabled {
                return Some(ResolvedLlmProvider { record, api_key });
            }
        }
    }
    let providers = state.storage.list_llm_providers().unwrap_or_default();
    for p in providers {
        if !p.enabled {
            continue;
        }
        if let Ok(Some((record, api_key))) = state.storage.get_llm_provider_with_secret(&p.id) {
            return Some(ResolvedLlmProvider { record, api_key });
        }
    }
    None
}

fn truncate_bubble(text: &str, max_chars: usize) -> String {
    let clean = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut it = clean.chars();
    let taken: String = it.by_ref().take(max_chars).collect();
    if it.next().is_some() {
        format!("{taken}…")
    } else {
        taken
    }
}

pub async fn handle_list_pet_bindings(State(state): State<AppState>) -> impl IntoResponse {
    let bindings = ensure_default_bindings(&state);
    Json(json!({
        "at": now_ms(),
        "bindings": bindings,
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpsertPetBindingBody {
    pub pet_id: String,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub persona_prompt: Option<String>,
    #[serde(default)]
    pub agent_definition_id: Option<String>,
    #[serde(default)]
    pub runtime_client: Option<String>,
    #[serde(default)]
    pub provider_id: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub voice_lang: Option<String>,
    #[serde(default)]
    pub voice_name: Option<String>,
    #[serde(default)]
    pub voice_rate: Option<f64>,
    #[serde(default)]
    pub auto_speak: Option<bool>,
    #[serde(default)]
    pub continuous_voice: Option<bool>,
    #[serde(default)]
    pub summon_to_stage: Option<bool>,
}

pub async fn handle_upsert_pet_binding(
    State(state): State<AppState>,
    Json(body): Json<UpsertPetBindingBody>,
) -> Response {
    let pet_id = body.pet_id.trim().to_ascii_lowercase();
    if pet_id.is_empty() || pet_id.len() > 48 {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "petId must be 1..48 characters" })),
        )
            .into_response();
    }

    let existing = state.storage.get_pet_binding(&pet_id).ok().flatten();
    let def_rec = body
        .agent_definition_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|id| state.storage.get_agent_definition(id).ok().flatten());

    let runtime_client = body
        .runtime_client
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| def_rec.as_ref().map(|d| d.runtime_id.clone()))
        .or_else(|| existing.as_ref().map(|e| e.runtime_client.clone()))
        .unwrap_or_else(|| pet_id.clone());

    let display_name = body
        .display_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| def_rec.as_ref().map(|d| d.name.clone()))
        .or_else(|| existing.as_ref().map(|e| e.display_name.clone()))
        .unwrap_or_else(|| {
            if pet_id == "pip" {
                "小鹊 · Pip".to_string()
            } else {
                runtime_client.to_uppercase()
            }
        });

    let persona_prompt = body
        .persona_prompt
        .as_deref()
        .map(str::trim)
        .map(str::to_string)
        .or_else(|| def_rec.as_ref().map(|d| d.system_notes.clone()))
        .or_else(|| existing.as_ref().map(|e| e.persona_prompt.clone()))
        .unwrap_or_default();

    let rec = PetAgentBindingRecord {
        pet_id: pet_id.clone(),
        display_name,
        persona_prompt,
        agent_definition_id: body
            .agent_definition_id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        runtime_client: runtime_client.clone(),
        provider_id: body
            .provider_id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        model: body
            .model
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| def_rec.and_then(|d| d.model)),
        session_id: body
            .session_id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        project_id: body
            .project_id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        voice_lang: body
            .voice_lang
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| existing.as_ref().map(|e| e.voice_lang.clone()))
            .unwrap_or_else(|| "zh-CN".to_string()),
        voice_name: body
            .voice_name
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        voice_rate: body
            .voice_rate
            .or_else(|| existing.as_ref().map(|e| e.voice_rate))
            .unwrap_or(1.0)
            .clamp(0.6, 1.8),
        auto_speak: body
            .auto_speak
            .or_else(|| existing.as_ref().map(|e| e.auto_speak))
            .unwrap_or(true),
        continuous_voice: body
            .continuous_voice
            .or_else(|| existing.as_ref().map(|e| e.continuous_voice))
            .unwrap_or(false),
        updated_at: now_ms(),
    };

    if let Err(err) = state.storage.upsert_pet_binding(&rec) {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response();
    }

    if body.summon_to_stage.unwrap_or(false) && pet_id != "pip" {
        let lang = state
            .storage
            .load_settings()
            .ok()
            .flatten()
            .map(|s| s.language)
            .unwrap_or_else(|| "zh".to_string());
        if let Ok(mut pets) = state.pets.lock() {
            let _ = pets.interact(
                None,
                "summon",
                None,
                Some(&runtime_client),
                &lang,
                now_ms(),
            );
        }
    }

    let stage = state.pets.lock().map(|p| p.stage_state()).ok();
    state.event_bus.publish_with_meta(
        "pets",
        Some(&pet_id),
        json!({ "action": "binding-updated", "binding": rec, "stage": stage }),
        None,
    );

    Json(json!({
        "ok": true,
        "binding": rec,
        "stage": stage,
    }))
    .into_response()
}

pub async fn handle_delete_pet_binding(
    State(state): State<AppState>,
    AxumPath(pet_id): AxumPath<String>,
) -> Response {
    let clean = pet_id.trim().to_ascii_lowercase();
    if clean == "pip" {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "Cannot delete primary butler `pip` binding" })),
        )
            .into_response();
    }
    match state.storage.delete_pet_binding(&clean) {
        Ok(deleted) => {
            state.event_bus.publish_with_meta(
                "pets",
                Some(&clean),
                json!({ "action": "binding-deleted", "petId": clean, "deleted": deleted }),
                None,
            );
            Json(json!({ "ok": true, "deleted": deleted })).into_response()
        }
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

#[derive(Deserialize, Default)]
pub struct HistoryQuery {
    #[serde(default)]
    pub limit: Option<usize>,
}

pub async fn handle_pet_history(
    State(state): State<AppState>,
    AxumPath(pet_id): AxumPath<String>,
    Query(q): Query<HistoryQuery>,
) -> Response {
    let clean = pet_id.trim().to_ascii_lowercase();
    match state
        .storage
        .list_pet_conversation_turns(&clean, q.limit.unwrap_or(50))
    {
        Ok(turns) => Json(json!({
            "at": now_ms(),
            "petId": clean,
            "turns": turns,
        }))
        .into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

pub async fn handle_clear_pet_history(
    State(state): State<AppState>,
    AxumPath(pet_id): AxumPath<String>,
) -> Response {
    let clean = pet_id.trim().to_ascii_lowercase();
    match state.storage.clear_pet_conversation_turns(&clean) {
        Ok(cleared) => {
            state.event_bus.publish_with_meta(
                "pets",
                Some(&clean),
                json!({ "action": "history-cleared", "petId": clean, "cleared": cleared }),
                None,
            );
            Json(json!({ "ok": true, "cleared": cleared })).into_response()
        }
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PetConverseBody {
    pub text: String,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub dispatch_to_session: Option<bool>,
    #[serde(default)]
    pub session_id_override: Option<String>,
}

/// Real text & voice conversation endpoint for any multi-pet actor.
///
/// Routing priority:
/// 1. Explicit session dispatch (`dispatchToSession == true` or `/task ` / `/run ` prefix) -> dispatches to bound Agent session via `perform_send_message` + paper-plane flight.
/// 2. Live operational voice queries (`状态` / `status` / `审批` / `approvals`) when no LLM is needed or configured -> honest real-time telemetry reply.
/// 3. Configured OpenAI/Anthropic compatible LLM provider -> real persona-driven completion + usage ledger recording.
/// 4. Honest guidance when neither an LLM provider nor a target session is configured (zero fabricated AI replies).
pub async fn handle_pet_converse(
    State(state): State<AppState>,
    AxumPath(pet_id): AxumPath<String>,
    Json(body): Json<PetConverseBody>,
) -> Response {
    let clean_pet = pet_id.trim().to_ascii_lowercase();
    let raw_text = body.text.trim();
    if raw_text.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "text must not be empty" })),
        )
            .into_response();
    }

    let source = match body.source.as_deref().unwrap_or("text").trim() {
        "voice" => "voice",
        _ => "text",
    };

    let binding = state
        .storage
        .get_pet_binding(&clean_pet)
        .ok()
        .flatten()
        .unwrap_or_else(|| {
            if clean_pet == "pip" {
                default_pip_binding()
            } else {
                PetAgentBindingRecord {
                    pet_id: clean_pet.clone(),
                    display_name: clean_pet.to_uppercase(),
                    persona_prompt: String::new(),
                    agent_definition_id: None,
                    runtime_client: clean_pet.clone(),
                    provider_id: None,
                    model: None,
                    session_id: None,
                    project_id: None,
                    voice_lang: "zh-CN".to_string(),
                    voice_name: None,
                    voice_rate: 1.0,
                    auto_speak: true,
                    continuous_voice: false,
                    updated_at: now_ms(),
                }
            }
        });

    let now = now_ms();
    let user_turn = PetConversationTurnRecord {
        id: format!("pt_{}", Uuid::new_v4().simple()),
        pet_id: clean_pet.clone(),
        role: "user".to_string(),
        content: raw_text.to_string(),
        source: source.to_string(),
        dispatched_session_id: None,
        model: None,
        created_at: now,
    };
    let _ = state.storage.append_pet_conversation_turn(&user_turn);

    let (cmd_prefix_dispatch, clean_instruction) = if let Some(rest) = raw_text.strip_prefix("/task ") {
        (true, rest.trim())
    } else if let Some(rest) = raw_text.strip_prefix("/run ") {
        (true, rest.trim())
    } else {
        (false, raw_text)
    };

    let target_session = body
        .session_id_override
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| binding.session_id.clone());

    let should_dispatch = body.dispatch_to_session.unwrap_or(false) || cmd_prefix_dispatch;

    // Track 1: Dispatch directly to bound Agent session
    if should_dispatch {
        let Some(sid) = target_session else {
            let reply_text = format!(
                "{} 尚未绑定目标 Agent 会话，请先在桌宠与语音中心为该角色绑定一个活跃会话。",
                binding.display_name
            );
            let reply_turn = PetConversationTurnRecord {
                id: format!("pt_{}", Uuid::new_v4().simple()),
                pet_id: clean_pet.clone(),
                role: "assistant".to_string(),
                content: reply_text.clone(),
                source: source.to_string(),
                dispatched_session_id: None,
                model: Some("maple-pet-router".to_string()),
                created_at: now_ms(),
            };
            let _ = state.storage.append_pet_conversation_turn(&reply_turn);
            return Json(json!({
                "ok": true,
                "mode": "unmapped-session",
                "userTurn": user_turn,
                "replyTurn": reply_turn,
                "speakText": reply_text,
            }))
            .into_response();
        };

        match perform_send_message(&state, &sid, clean_instruction).await {
            Ok(stored_msg) => {
                let reply_text = format!(
                    "已把指令投递给关联会话 {}（状态：{}）。",
                    sid, stored_msg.state
                );
                if let Ok(mut pets) = state.pets.lock() {
                    let _ = pets.say(
                        &PetSayRequest {
                            pet_id: Some(clean_pet.clone()),
                            text: truncate_bubble(&reply_text, 48),
                            duration_ms: Some(5000),
                            source_plugin: Some("maple.pets.voice".to_string()),
                        },
                        now_ms(),
                    );
                }
                let reply_turn = PetConversationTurnRecord {
                    id: format!("pt_{}", Uuid::new_v4().simple()),
                    pet_id: clean_pet.clone(),
                    role: "assistant".to_string(),
                    content: reply_text.clone(),
                    source: source.to_string(),
                    dispatched_session_id: Some(sid.clone()),
                    model: Some(format!("dispatch:{}", stored_msg.client)),
                    created_at: now_ms(),
                };
                let _ = state.storage.append_pet_conversation_turn(&reply_turn);
                let stage = state.pets.lock().map(|p| p.stage_state()).ok();
                state.event_bus.publish_with_meta(
                    "pets",
                    Some(&clean_pet),
                    json!({
                        "action": "converse-dispatched",
                        "petId": clean_pet,
                        "sessionId": sid,
                        "stage": stage,
                    }),
                    None,
                );
                return Json(json!({
                    "ok": true,
                    "mode": "dispatched-session",
                    "userTurn": user_turn,
                    "replyTurn": reply_turn,
                    "speakText": reply_text,
                    "dispatchedMessage": stored_msg,
                    "stage": stage,
                }))
                .into_response();
            }
            Err((status, err_val)) => {
                return (status, Json(err_val)).into_response();
            }
        }
    }

    // Gather honest live runtime telemetry for context & deterministic voice commands
    let sessions = get_cached_or_fresh_sessions_with_remote(&state, false).await;
    let running_count = sessions
        .iter()
        .filter(|s| matches!(s.session.phase, SessionPhase::Running))
        .count();
    let waiting_count = sessions
        .iter()
        .filter(|s| matches!(s.session.phase, SessionPhase::Waiting))
        .count();
    let pending_asks = state.storage.list_pending_asks().unwrap_or_default();
    let peers_connected = state
        .mesh
        .list_peer_statuses()
        .into_iter()
        .filter(|p| p.connected)
        .count();

    let lower = raw_text.to_ascii_lowercase();
    let is_status_query = lower == "status"
        || lower.contains("运行状态")
        || lower.contains("汇报状态")
        || lower.contains("现在状态")
        || lower.contains("待审批")
        || lower.contains("pending approvals");

    // Track 2: Real configured LLM provider conversation (if available and not pure deterministic shortcut without LLM)
    if let Some(provider) = resolve_pet_llm_provider(&state, binding.provider_id.as_deref()) {
        let recent = state
            .storage
            .list_pet_conversation_turns(&clean_pet, 12)
            .unwrap_or_default();
        let system_prompt = format!(
            "{}\n\n[MapleOS 实时运行态]\n- 当前角色: {} (id: {}, runtime: {})\n- 活跃运行中会话: {}, 等待中会话: {}, 总索引会话: {}\n- 待人工审批事项: {}\n- 已连线 Mesh 远程设备: {}\n- 绑定目标会话: {}\n请用简洁自然的口语回复（适合语音朗读，控制在 2~4 句内），绝不编造不存在的运行状态。",
            if binding.persona_prompt.trim().is_empty() {
                "你是 MapleOS 桌面智能桌宠助手。"
            } else {
                binding.persona_prompt.trim()
            },
            binding.display_name,
            binding.pet_id,
            binding.runtime_client,
            running_count,
            waiting_count,
            sessions.len(),
            pending_asks.len(),
            peers_connected,
            target_session.as_deref().unwrap_or("未绑定"),
        );

        let mut msgs = vec![LlmMessage {
            role: "system".to_string(),
            content: system_prompt,
        }];
        for t in recent {
            if t.content.trim().is_empty() {
                continue;
            }
            msgs.push(LlmMessage {
                role: if t.role == "user" {
                    "user".to_string()
                } else {
                    "assistant".to_string()
                },
                content: t.content,
            });
        }

        match complete_chat(&provider, binding.model.as_deref(), &msgs, None).await {
            Ok(res) => {
                record_llm_usage(
                    &state,
                    &format!("pet:{clean_pet}"),
                    &provider.record.name,
                    &res.model,
                    res.tokens_in,
                    res.tokens_out,
                    res.latency_ms,
                    res.ttft_ms,
                    false,
                );
                let reply_text = res.content.trim().to_string();
                if let Ok(mut pets) = state.pets.lock() {
                    let _ = pets.say(
                        &PetSayRequest {
                            pet_id: Some(clean_pet.clone()),
                            text: truncate_bubble(&reply_text, 56),
                            duration_ms: Some(6000),
                            source_plugin: Some("maple.pets.voice".to_string()),
                        },
                        now_ms(),
                    );
                }
                let reply_turn = PetConversationTurnRecord {
                    id: format!("pt_{}", Uuid::new_v4().simple()),
                    pet_id: clean_pet.clone(),
                    role: "assistant".to_string(),
                    content: reply_text.clone(),
                    source: source.to_string(),
                    dispatched_session_id: None,
                    model: Some(res.model),
                    created_at: now_ms(),
                };
                let _ = state.storage.append_pet_conversation_turn(&reply_turn);
                let stage = state.pets.lock().map(|p| p.stage_state()).ok();
                state.event_bus.publish_with_meta(
                    "pets",
                    Some(&clean_pet),
                    json!({ "action": "converse-reply", "petId": clean_pet, "stage": stage }),
                    None,
                );
                return Json(json!({
                    "ok": true,
                    "mode": "llm",
                    "userTurn": user_turn,
                    "replyTurn": reply_turn,
                    "speakText": reply_text,
                    "stage": stage,
                }))
                .into_response();
            }
            Err(err) => {
                let err_reply = format!("调用模型供应商失败：{err}");
                let reply_turn = PetConversationTurnRecord {
                    id: format!("pt_{}", Uuid::new_v4().simple()),
                    pet_id: clean_pet.clone(),
                    role: "system".to_string(),
                    content: err_reply.clone(),
                    source: source.to_string(),
                    dispatched_session_id: None,
                    model: Some(provider.record.name),
                    created_at: now_ms(),
                };
                let _ = state.storage.append_pet_conversation_turn(&reply_turn);
                return (
                    StatusCode::BAD_GATEWAY,
                    Json(json!({
                        "ok": false,
                        "error": err,
                        "userTurn": user_turn,
                        "replyTurn": reply_turn,
                    })),
                )
                    .into_response();
            }
        }
    }

    // Track 3: Honest live runtime telemetry / zero-fabrication guidance when no LLM provider is enabled
    let reply_text = if is_status_query {
        if pending_asks.is_empty() {
            format!(
                "{} 汇报实时状态：当前 {} 个运行中会话、{} 个等待中会话，待人工审批 0 项，已连线远程设备 {} 台。",
                binding.display_name, running_count, waiting_count, peers_connected
            )
        } else {
            let first = &pending_asks[0];
            format!(
                "{} 提醒：当前 {} 个运行中会话，有 {} 项待审批（最新 #{}：{}），可在工作台、HUD 或手机端处理。",
                binding.display_name,
                running_count,
                pending_asks.len(),
                first.fence_token,
                first.tool_name
            )
        }
    } else {
        format!(
            "{} 已收到你的{}指令。当前未启用内置 LLM 供应商：你可以说「汇报状态」查询真实运行态，或在「设置 → LLM 供应商」配置模型，也可以勾选「派发到绑定会话」直接下达给 Agent。",
            binding.display_name,
            if source == "voice" { "语音" } else { "文字" }
        )
    };

    if let Ok(mut pets) = state.pets.lock() {
        let _ = pets.say(
            &PetSayRequest {
                pet_id: Some(clean_pet.clone()),
                text: truncate_bubble(&reply_text, 56),
                duration_ms: Some(5500),
                source_plugin: Some("maple.pets.voice".to_string()),
            },
            now_ms(),
        );
    }

    let reply_turn = PetConversationTurnRecord {
        id: format!("pt_{}", Uuid::new_v4().simple()),
        pet_id: clean_pet.clone(),
        role: "assistant".to_string(),
        content: reply_text.clone(),
        source: source.to_string(),
        dispatched_session_id: None,
        model: Some("maple-telemetry-local".to_string()),
        created_at: now_ms(),
    };
    let _ = state.storage.append_pet_conversation_turn(&reply_turn);
    let stage = state.pets.lock().map(|p| p.stage_state()).ok();
    state.event_bus.publish_with_meta(
        "pets",
        Some(&clean_pet),
        json!({ "action": "converse-reply", "petId": clean_pet, "stage": stage }),
        None,
    );

    Json(json!({
        "ok": true,
        "mode": if is_status_query { "live-telemetry" } else { "no-llm-configured" },
        "userTurn": user_turn,
        "replyTurn": reply_turn,
        "speakText": reply_text,
        "stage": stage,
    }))
    .into_response()
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct VoiceWakeBody {
    #[serde(default)]
    pub pet_id: Option<String>,
    #[serde(default)]
    pub chord: Option<String>,
    #[serde(default)]
    pub source: Option<String>,
}

pub async fn handle_voice_wake(
    State(state): State<AppState>,
    body: Option<Json<VoiceWakeBody>>,
) -> impl IntoResponse {
    let opts = body.map(|b| b.0).unwrap_or_default();
    let target_pet = opts
        .pet_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("pip")
        .to_ascii_lowercase();
    let chord = opts
        .chord
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Ctrl+Alt+V")
        .to_string();
    let source = opts
        .source
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("api")
        .to_string();
    let now = now_ms();

    if let Ok(mut pets) = state.pets.lock() {
        let _ = pets.emote(
            &PetEmoteRequest {
                pet_id: Some(target_pet.clone()),
                emote: "sparkle".to_string(),
            },
            now,
        );
        let _ = pets.say(
            &PetSayRequest {
                pet_id: Some(target_pet.clone()),
                text: "正在聆听语音指令…".to_string(),
                duration_ms: Some(3500),
                source_plugin: Some("maple.pets.voice".to_string()),
            },
            now,
        );
    }

    let stage = state.pets.lock().map(|p| p.stage_state()).ok();
    state.event_bus.publish_with_meta(
        "voice-wake",
        Some(&target_pet),
        json!({
            "at": now,
            "petId": target_pet,
            "chord": chord,
            "source": source,
        }),
        None,
    );
    state.event_bus.publish(
        "pets",
        json!({ "action": "voice-wake", "petId": target_pet, "stage": stage }),
    );

    Json(json!({
        "ok": true,
        "at": now,
        "petId": target_pet,
        "chord": chord,
        "source": source,
        "stage": stage,
    }))
}

pub async fn handle_voice_capabilities(State(state): State<AppState>) -> impl IntoResponse {
    let cfg = load_voice_config(&state.storage);
    let caps = probe_voice_capabilities(&cfg);
    Json(json!({
        "at": now_ms(),
        "capabilities": caps,
        "config": VoicePublicConfig::from(&cfg),
    }))
}

pub async fn handle_get_voice_config(State(state): State<AppState>) -> impl IntoResponse {
    let cfg = load_voice_config(&state.storage);
    let caps = probe_voice_capabilities(&cfg);
    Json(json!({
        "at": now_ms(),
        "config": VoicePublicConfig::from(&cfg),
        "capabilities": caps,
    }))
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct VoiceConfigUpdateBody {
    pub stt_provider: Option<String>,
    pub whisper_bin_path: Option<String>,
    pub whisper_model_path: Option<String>,
    pub whisper_language: Option<String>,
    pub whisper_use_gpu: Option<bool>,
    pub stt_base_url: Option<String>,
    pub stt_model: Option<String>,
    pub stt_api_key: Option<String>,
    pub clear_stt_api_key: Option<bool>,

    pub tts_provider: Option<String>,
    pub tts_base_url: Option<String>,
    pub tts_model: Option<String>,
    pub tts_voice: Option<String>,
    pub tts_speed: Option<f64>,
    pub tts_api_key: Option<String>,
    pub clear_tts_api_key: Option<bool>,
    pub piper_bin_path: Option<String>,
    pub piper_model_path: Option<String>,

    pub vad_silence_ms: Option<u32>,
    pub vad_threshold: Option<f64>,
}

pub async fn handle_save_voice_config(
    State(state): State<AppState>,
    Json(body): Json<VoiceConfigUpdateBody>,
) -> Response {
    let mut cfg = load_voice_config(&state.storage);
    if let Some(v) = body.stt_provider {
        cfg.stt_provider = normalize_stt_provider(&v).to_string();
    }
    if let Some(v) = body.whisper_bin_path {
        cfg.whisper_bin_path = v.trim().to_string();
    }
    if let Some(v) = body.whisper_model_path {
        cfg.whisper_model_path = v.trim().to_string();
    }
    if let Some(v) = body.whisper_language {
        cfg.whisper_language = v.trim().to_string();
    }
    if let Some(v) = body.whisper_use_gpu {
        cfg.whisper_use_gpu = v;
    }
    if let Some(v) = body.stt_base_url {
        cfg.stt_base_url = v.trim().to_string();
    }
    if let Some(v) = body.stt_model {
        cfg.stt_model = v.trim().to_string();
    }
    if body.clear_stt_api_key.unwrap_or(false) {
        cfg.stt_api_key.clear();
    } else if let Some(v) = body.stt_api_key.filter(|s| !s.trim().is_empty()) {
        cfg.stt_api_key = v.trim().to_string();
    }

    if let Some(v) = body.tts_provider {
        cfg.tts_provider = normalize_tts_provider(&v).to_string();
    }
    if let Some(v) = body.tts_base_url {
        cfg.tts_base_url = v.trim().to_string();
    }
    if let Some(v) = body.tts_model {
        cfg.tts_model = v.trim().to_string();
    }
    if let Some(v) = body.tts_voice {
        cfg.tts_voice = v.trim().to_string();
    }
    if let Some(v) = body.tts_speed {
        cfg.tts_speed = v.clamp(0.5, 2.0);
    }
    if body.clear_tts_api_key.unwrap_or(false) {
        cfg.tts_api_key.clear();
    } else if let Some(v) = body.tts_api_key.filter(|s| !s.trim().is_empty()) {
        cfg.tts_api_key = v.trim().to_string();
    }
    if let Some(v) = body.piper_bin_path {
        cfg.piper_bin_path = v.trim().to_string();
    }
    if let Some(v) = body.piper_model_path {
        cfg.piper_model_path = v.trim().to_string();
    }

    if let Some(v) = body.vad_silence_ms {
        cfg.vad_silence_ms = v.clamp(300, 4_000);
    }
    if let Some(v) = body.vad_threshold {
        cfg.vad_threshold = v.clamp(0.003, 0.25);
    }

    if let Err(err) = save_voice_config(&state.storage, &cfg) {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response();
    }
    let caps = probe_voice_capabilities(&cfg);
    let pub_cfg = VoicePublicConfig::from(&cfg);
    state.event_bus.publish(
        "voice",
        json!({ "action": "config-updated", "capabilities": caps }),
    );
    Json(json!({
        "ok": true,
        "at": now_ms(),
        "config": pub_cfg,
        "capabilities": caps,
    }))
    .into_response()
}

#[derive(Deserialize, Default)]
pub struct SttQuery {
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub filename: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SttJsonBody {
    pub audio_base64: String,
    #[serde(default)]
    pub filename: Option<String>,
    #[serde(default)]
    pub mime_type: Option<String>,
    #[serde(default)]
    pub language: Option<String>,
}

/// Accepts raw `audio/wav` (or `audio/*`) binary bytes OR JSON `{ audioBase64, language?, filename? }`.
pub async fn handle_voice_stt(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<SttQuery>,
    body: Bytes,
) -> Response {
    let cfg = load_voice_config(&state.storage);
    let content_type = headers
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("audio/wav")
        .to_ascii_lowercase();

    let (audio_bytes, filename, mime, lang_override) = if content_type.contains("application/json") {
        let parsed: SttJsonBody = match serde_json::from_slice(&body) {
            Ok(v) => v,
            Err(e) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "ok": false, "error": format!("invalid STT JSON: {e}") })),
                )
                    .into_response();
            }
        };
        let decoded = match STANDARD.decode(parsed.audio_base64.trim().as_bytes()) {
            Ok(b) => b,
            Err(e) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "ok": false, "error": format!("invalid audioBase64: {e}") })),
                )
                    .into_response();
            }
        };
        (
            decoded,
            parsed.filename.unwrap_or_else(|| "speech.wav".to_string()),
            parsed.mime_type.unwrap_or_else(|| "audio/wav".to_string()),
            parsed.language.or(q.language),
        )
    } else {
        (
            body.to_vec(),
            q.filename.unwrap_or_else(|| "speech.wav".to_string()),
            if content_type.starts_with("audio/") {
                content_type
            } else {
                "audio/wav".to_string()
            },
            q.language,
        )
    };

    match transcribe_audio(&cfg, &audio_bytes, &filename, &mime, lang_override.as_deref()).await {
        Ok(outcome) => Json(outcome).into_response(),
        Err((status, err)) => (status, Json(json!({ "ok": false, "error": err }))).into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceTtsBody {
    pub text: String,
    #[serde(default)]
    pub pet_id: Option<String>,
    #[serde(default)]
    pub voice: Option<String>,
    #[serde(default)]
    pub speed: Option<f64>,
}

pub async fn handle_voice_tts(
    State(state): State<AppState>,
    Json(body): Json<VoiceTtsBody>,
) -> Response {
    let cfg = load_voice_config(&state.storage);
    let pet_binding = body
        .pet_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|pid| state.storage.get_pet_binding(&pid.to_ascii_lowercase()).ok().flatten());

    let voice = body
        .voice
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| pet_binding.as_ref().and_then(|b| b.voice_name.as_deref()));
    let speed = body
        .speed
        .or_else(|| pet_binding.as_ref().map(|b| b.voice_rate));

    match synthesize_speech(&cfg, &body.text, voice, speed).await {
        Ok(outcome) => {
            let mut resp = Response::new(Body::from(outcome.audio_bytes));
            if let Ok(ct) = HeaderValue::from_str(&outcome.content_type) {
                resp.headers_mut().insert(CONTENT_TYPE, ct);
            }
            if let Ok(pv) = HeaderValue::from_str(&outcome.provider) {
                resp.headers_mut()
                    .insert(HeaderName::from_static("x-maple-tts-provider"), pv);
            }
            if let Ok(ms) = HeaderValue::from_str(&outcome.duration_ms.to_string()) {
                resp.headers_mut()
                    .insert(HeaderName::from_static("x-maple-tts-duration-ms"), ms);
            }
            resp
        }
        Err((status, err)) => (status, Json(json!({ "ok": false, "error": err }))).into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PetToolActivityBody {
    #[serde(default)]
    pub pet_id: Option<String>,
    pub tool_name: String,
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub tts_duration_ms: Option<u64>,
}

pub async fn handle_pet_tool_activity(
    State(state): State<AppState>,
    Json(body): Json<PetToolActivityBody>,
) -> impl IntoResponse {
    let lang = state
        .storage
        .load_settings()
        .ok()
        .flatten()
        .map(|s| s.language)
        .unwrap_or_else(|| "zh".to_string());
    let now = now_ms();
    let (bubble, stage) = match state.pets.lock() {
        Ok(mut pets) => {
            let text = pets.announce_tool_activity(
                body.pet_id.as_deref(),
                &body.tool_name,
                &body.detail,
                &lang,
                body.tts_duration_ms,
                now,
            );
            (text, pets.stage_state())
        }
        Err(_) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "ok": false, "error": "pet director lock poisoned" })),
            )
                .into_response();
        }
    };
    state
        .event_bus
        .publish("pets", json!({ "action": "tool-activity", "bubble": bubble, "stage": stage }));
    Json(json!({ "ok": true, "bubble": bubble, "stage": stage })).into_response()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PetQuotaMoodBody {
    #[serde(default)]
    pub remaining_pct: Option<u8>,
    #[serde(default = "default_true")]
    pub announce: bool,
}

fn default_true() -> bool {
    true
}

pub async fn handle_pet_quota_mood(
    State(state): State<AppState>,
    Json(body): Json<PetQuotaMoodBody>,
) -> impl IntoResponse {
    let lang = state
        .storage
        .load_settings()
        .ok()
        .flatten()
        .map(|s| s.language)
        .unwrap_or_else(|| "zh".to_string());
    let now = now_ms();
    let (tier_info, stage) = match state.pets.lock() {
        Ok(mut pets) => {
            let info = pets.update_quota_panic(body.remaining_pct, &lang, body.announce, now);
            (info, pets.stage_state())
        }
        Err(_) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "ok": false, "error": "pet director lock poisoned" })),
            )
                .into_response();
        }
    };
    state
        .event_bus
        .publish("pets", json!({ "action": "quota-mood", "stage": stage }));
    Json(json!({
        "ok": true,
        "tier": tier_info.as_ref().map(|t| t.tier),
        "code": tier_info.as_ref().map(|t| t.code),
        "label": tier_info.as_ref().map(|t| t.label),
        "stage": stage,
    }))
    .into_response()
}
