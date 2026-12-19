//! MapleOS Native Agent Loop Driver (`AgentKernel`).
//!
//! Faithfully implements the deterministic turn/step lifecycle:
//! - Claim inbox batch (`Steer` + at most 1 `Followup`)
//! - `PreStepHook` waterfall: cancel or reject BEFORE `prepare` commits ZERO dirty system/user events
//! - `StepStart` -> commit `SystemMessage` & `UserMessage` -> `derive_model_messages` + `prune_old_tool_results`
//! - Call `ModelBackend`; errors/cancellations record `AssistantAttempt` (never polluting history)
//! - On `tool_calls`: execute via 10-stage `ToolPipeline`, commit `ToolCall`/`ToolResult`/`additionalContexts`,
//!   accumulate real `mutated_files` & `artifact_delta`, and continue loop (absorbing any mid-turn `Steer`)
//! - On natural stop: run `TurnStoppingHook` -> `TurnEnd`

use std::collections::BTreeSet;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::events::{
    derive_model_messages, EventStore, KernelMessage, KernelToolCall, SessionEventPayload,
};
use crate::exec_host::{BoxFuture, ExecHost, ReadTracker};
use crate::inbox::{InboxMessage, InboxPriority, InboxQueue};
use crate::spill::prune_old_tool_results;
use crate::tools::{ToolExecutionContext, ToolPipeline, ToolSchemaDescriptor};

#[derive(Debug, Clone)]
pub struct ModelStepRequest {
    pub session_id: String,
    pub step_index: u32,
    pub model: String,
    pub messages: Vec<KernelMessage>,
    pub tools: Vec<ToolSchemaDescriptor>,
}

#[derive(Debug, Clone, Default)]
pub struct ModelStepOutput {
    pub content: String,
    pub reasoning: Option<String>,
    pub tool_calls: Vec<KernelToolCall>,
    pub model: String,
    pub tokens_in: Option<u64>,
    pub tokens_out: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelStreamEvent {
    TextDelta(String),
    ReasoningDelta(String),
}

pub trait ModelBackend: Send + Sync {
    fn complete_step<'a>(
        &'a self,
        req: ModelStepRequest,
        on_stream: Arc<dyn Fn(ModelStreamEvent) + Send + Sync>,
    ) -> BoxFuture<'a, Result<ModelStepOutput, String>>;
}

#[derive(Debug, Clone)]
pub enum PreStepDecision {
    Enter(Vec<InboxMessage>),
    Reject { reason: String },
}

pub trait PreStepHook: Send + Sync {
    fn on_pre_step(&self, session_id: &str, claimed: Vec<InboxMessage>) -> PreStepDecision;
}

pub trait TurnStoppingHook: Send + Sync {
    fn on_turn_stopping(&self, session_id: &str, final_text: &str);
}

#[derive(Debug, Clone)]
pub struct KernelRunConfig {
    pub session_id: String,
    pub actor_id: String,
    pub model: String,
    pub system_prompt: String,
    pub max_steps: u32,
    pub keep_recent_tool_results: usize,
    pub prune_old_tool_chars: usize,
    pub require_read_before_edit: bool,
}

impl Default for KernelRunConfig {
    fn default() -> Self {
        Self {
            session_id: "sess_default".to_string(),
            actor_id: "maple-native".to_string(),
            model: "default".to_string(),
            system_prompt: "You are MapleOS Native Agent Kernel.".to_string(),
            max_steps: 12,
            keep_recent_tool_results: 4,
            prune_old_tool_chars: 400,
            require_read_before_edit: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnOutcome {
    pub turn_id: String,
    pub final_text: String,
    pub reasoning: Option<String>,
    pub model_used: String,
    pub steps_executed: u32,
    pub tool_calls_executed: u32,
    pub mutated_files: Vec<String>,
    pub artifact_delta: u32,
    pub tokens_in: u64,
    pub tokens_out: u64,
    pub stop_reason: String,
    pub cancelled: bool,
}

pub struct AgentKernel {
    store: Arc<dyn EventStore>,
    model: Arc<dyn ModelBackend>,
    pipeline: Arc<ToolPipeline>,
    exec_host: Arc<dyn ExecHost>,
    pre_step_hooks: Vec<Arc<dyn PreStepHook>>,
    turn_stopping_hooks: Vec<Arc<dyn TurnStoppingHook>>,
}

impl AgentKernel {
    pub fn new(
        store: Arc<dyn EventStore>,
        model: Arc<dyn ModelBackend>,
        pipeline: Arc<ToolPipeline>,
        exec_host: Arc<dyn ExecHost>,
    ) -> Self {
        Self {
            store,
            model,
            pipeline,
            exec_host,
            pre_step_hooks: Vec::new(),
            turn_stopping_hooks: Vec::new(),
        }
    }

    pub fn add_pre_step_hook(&mut self, hook: Arc<dyn PreStepHook>) {
        self.pre_step_hooks.push(hook);
    }

    pub fn add_turn_stopping_hook(&mut self, hook: Arc<dyn TurnStoppingHook>) {
        self.turn_stopping_hooks.push(hook);
    }

    pub fn store(&self) -> &Arc<dyn EventStore> {
        &self.store
    }

    /// Executes a complete bounded multi-step turn driven by `inbox`, persisting every state transition
    /// into `EventStore`.
    pub async fn run_turn(
        &self,
        cfg: &KernelRunConfig,
        inbox: &InboxQueue,
        on_stream: Arc<dyn Fn(ModelStreamEvent) + Send + Sync>,
    ) -> Result<TurnOutcome, String> {
        let turn_id = format!("trn_{}", &Uuid::new_v4().simple().to_string()[..12]);
        let max_steps = cfg.max_steps.clamp(1, 32);
        let read_tracker = ReadTracker::new();
        let tool_ctx = ToolExecutionContext {
            session_id: cfg.session_id.clone(),
            actor_id: cfg.actor_id.clone(),
            exec_host: Arc::clone(&self.exec_host),
            read_tracker,
            require_read_before_edit: cfg.require_read_before_edit,
        };

        // Pre-check: claim initial batch and run pre-step hooks BEFORE opening TurnStart if rejected/cancelled
        let initial_claimed = inbox.claim_step_batch();
        if inbox.is_cancelled() {
            return Ok(TurnOutcome {
                turn_id,
                final_text: String::new(),
                reasoning: None,
                model_used: cfg.model.clone(),
                steps_executed: 0,
                tool_calls_executed: 0,
                mutated_files: Vec::new(),
                artifact_delta: 0,
                tokens_in: 0,
                tokens_out: 0,
                stop_reason: "cancelled_before_step".to_string(),
                cancelled: true,
            });
        }

        let mut entered = initial_claimed;
        for hook in &self.pre_step_hooks {
            match hook.on_pre_step(&cfg.session_id, entered) {
                PreStepDecision::Enter(msgs) => entered = msgs,
                PreStepDecision::Reject { reason } => {
                    // Zero dirty commit: neither system nor user messages committed!
                    return Ok(TurnOutcome {
                        turn_id,
                        final_text: String::new(),
                        reasoning: None,
                        model_used: cfg.model.clone(),
                        steps_executed: 0,
                        tool_calls_executed: 0,
                        mutated_files: Vec::new(),
                        artifact_delta: 0,
                        tokens_in: 0,
                        tokens_out: 0,
                        stop_reason: format!("pre_step_rejected:{reason}"),
                        cancelled: false,
                    });
                }
            }
        }
        if entered.is_empty() {
            return Ok(TurnOutcome {
                turn_id,
                final_text: String::new(),
                reasoning: None,
                model_used: cfg.model.clone(),
                steps_executed: 0,
                tool_calls_executed: 0,
                mutated_files: Vec::new(),
                artifact_delta: 0,
                tokens_in: 0,
                tokens_out: 0,
                stop_reason: "empty_input".to_string(),
                cancelled: false,
            });
        }

        // Open durable turn
        self.store.append(
            &cfg.session_id,
            SessionEventPayload::TurnStart {
                turn_id: turn_id.clone(),
            },
        )?;

        // Commit system prompt once if session doesn't yet have this exact latest system prompt
        let existing = self.store.list_events(&cfg.session_id, 0)?;
        let last_sys = existing.iter().rev().find_map(|e| match &e.payload {
            SessionEventPayload::SystemMessage { content, .. } => Some(content.as_str()),
            _ => None,
        });
        if !cfg.system_prompt.trim().is_empty() && last_sys != Some(cfg.system_prompt.as_str()) {
            self.store.append(
                &cfg.session_id,
                SessionEventPayload::SystemMessage {
                    content: cfg.system_prompt.clone(),
                    generation: 1,
                },
            )?;
        }

        let mut pending_inputs: Vec<InboxMessage> = entered;
        let mut final_text = String::new();
        let mut final_reasoning: Option<String> = None;
        let mut model_used = cfg.model.clone();
        let mut steps_executed = 0u32;
        let mut tool_calls_executed = 0u32;
        let mut mutated_set: BTreeSet<String> = BTreeSet::new();
        let mut total_in = 0u64;
        let mut total_out = 0u64;
        let mut stop_reason = "completed".to_string();
        let mut cancelled = false;

        for step_idx in 1..=max_steps {
            if inbox.is_cancelled() {
                cancelled = true;
                stop_reason = "cancelled".to_string();
                break;
            }

            // Commit pending entered / steer user messages for this step
            for m in pending_inputs.drain(..) {
                let src = match m.priority {
                    InboxPriority::Steer => "steer",
                    InboxPriority::Followup => "user",
                };
                self.store.append(
                    &cfg.session_id,
                    SessionEventPayload::UserMessage {
                        message_id: m.id,
                        content: m.content,
                        source: src.to_string(),
                    },
                )?;
            }

            self.store.append(
                &cfg.session_id,
                SessionEventPayload::StepStart {
                    turn_id: turn_id.clone(),
                    step_index: step_idx,
                    model: cfg.model.clone(),
                },
            )?;
            steps_executed += 1;

            // Derive frozen model history + apply model-free old tool-result pruner
            let log_events = self.store.list_events(&cfg.session_id, 0)?;
            let mut derived = derive_model_messages(&log_events);
            let _ = prune_old_tool_results(
                &mut derived,
                cfg.keep_recent_tool_results,
                cfg.prune_old_tool_chars,
            );

            let req = ModelStepRequest {
                session_id: cfg.session_id.clone(),
                step_index: step_idx,
                model: cfg.model.clone(),
                messages: derived,
                tools: self.pipeline.schemas(),
            };

            let step_out = match self.model.complete_step(req, Arc::clone(&on_stream)).await {
                Ok(out) => {
                    if inbox.is_cancelled() {
                        // Record cancelled attempt without polluting model history!
                        let _ = self.store.append(
                            &cfg.session_id,
                            SessionEventPayload::AssistantAttempt {
                                attempt_id: format!("att_{}", &Uuid::new_v4().simple().to_string()[..12]),
                                reason: "cancelled".to_string(),
                                partial_content: out.content,
                                error: "Turn cancelled during model response".to_string(),
                            },
                        );
                        let _ = self.store.append(
                            &cfg.session_id,
                            SessionEventPayload::StepEnd {
                                turn_id: turn_id.clone(),
                                step_index: step_idx,
                            },
                        );
                        cancelled = true;
                        stop_reason = "cancelled".to_string();
                        break;
                    }
                    out
                }
                Err(err) => {
                    // Failed provider call is stored strictly as AssistantAttempt (never pollutes history!)
                    let _ = self.store.append(
                        &cfg.session_id,
                        SessionEventPayload::AssistantAttempt {
                            attempt_id: format!("att_{}", &Uuid::new_v4().simple().to_string()[..12]),
                            reason: "provider_error".to_string(),
                            partial_content: String::new(),
                            error: err.clone(),
                        },
                    );
                    let _ = self.store.append(
                        &cfg.session_id,
                        SessionEventPayload::StepEnd {
                            turn_id: turn_id.clone(),
                            step_index: step_idx,
                        },
                    );
                    let _ = self.store.append(
                        &cfg.session_id,
                        SessionEventPayload::TurnEnd {
                            turn_id: turn_id.clone(),
                            reason: "provider_error".to_string(),
                        },
                    );
                    return Err(err);
                }
            };

            if !step_out.model.trim().is_empty() {
                model_used = step_out.model.clone();
            }
            total_in = total_in.saturating_add(step_out.tokens_in.unwrap_or(0));
            total_out = total_out.saturating_add(step_out.tokens_out.unwrap_or(0));
            if !step_out.content.trim().is_empty() {
                final_text = step_out.content.clone();
            }
            if step_out.reasoning.is_some() {
                final_reasoning = step_out.reasoning.clone();
            }

            self.store.append(
                &cfg.session_id,
                SessionEventPayload::AssistantMessage {
                    message_id: format!("amsg_{}", &Uuid::new_v4().simple().to_string()[..12]),
                    content: step_out.content.clone(),
                    reasoning: step_out.reasoning.clone(),
                    tool_calls: step_out.tool_calls.clone(),
                    model: model_used.clone(),
                    tokens_in: step_out.tokens_in,
                    tokens_out: step_out.tokens_out,
                },
            )?;

            if !step_out.tool_calls.is_empty() {
                for tc in &step_out.tool_calls {
                    self.store.append(
                        &cfg.session_id,
                        SessionEventPayload::ToolCall {
                            call_id: tc.call_id.clone(),
                            name: tc.name.clone(),
                            arguments: tc.arguments.clone(),
                        },
                    )?;
                }

                let outcomes = self
                    .pipeline
                    .execute_batch(&tool_ctx, &step_out.tool_calls)
                    .await;
                tool_calls_executed += outcomes.len() as u32;

                let mut extra_contexts = Vec::new();
                for out in outcomes {
                    for p in &out.mutated_paths {
                        mutated_set.insert(p.clone());
                    }
                    extra_contexts.extend(out.additional_contexts);
                    self.store.append(
                        &cfg.session_id,
                        SessionEventPayload::ToolResult {
                            call_id: out.call_id,
                            name: out.name,
                            content: out.content,
                            is_error: out.is_error,
                            spilled_path: out.spilled_path,
                            duration_ms: out.duration_ms,
                            mutated_paths: out.mutated_paths,
                        },
                    )?;
                }

                // Append post-execute FIFO additionalContexts after recorded tool results
                for ctx_note in extra_contexts {
                    self.store.append(
                        &cfg.session_id,
                        SessionEventPayload::UserMessage {
                            message_id: format!("ctx_{}", &Uuid::new_v4().simple().to_string()[..12]),
                            content: ctx_note,
                            source: "additional_context".to_string(),
                        },
                    )?;
                }

                self.store.append(
                    &cfg.session_id,
                    SessionEventPayload::StepEnd {
                        turn_id: turn_id.clone(),
                        step_index: step_idx,
                    },
                )?;

                // Absorb any mid-turn Steer messages before next step
                pending_inputs.extend(inbox.claim_steers_only());
                if step_idx == max_steps {
                    stop_reason = "max_steps_reached".to_string();
                }
                continue;
            }

            // No tool calls in this step
            self.store.append(
                &cfg.session_id,
                SessionEventPayload::StepEnd {
                    turn_id: turn_id.clone(),
                    step_index: step_idx,
                },
            )?;

            // Check if a mid-turn Steer arrived during generation -> keep turn open for steering!
            let steers = inbox.claim_steers_only();
            if !steers.is_empty() && step_idx < max_steps {
                pending_inputs = steers;
                continue;
            }

            stop_reason = "completed".to_string();
            break;
        }

        if !cancelled {
            for hook in &self.turn_stopping_hooks {
                hook.on_turn_stopping(&cfg.session_id, &final_text);
            }
        }

        self.store.append(
            &cfg.session_id,
            SessionEventPayload::TurnEnd {
                turn_id: turn_id.clone(),
                reason: stop_reason.clone(),
            },
        )?;

        let mutated_files: Vec<String> = mutated_set.into_iter().collect();
        let artifact_delta = mutated_files.len() as u32;

        Ok(TurnOutcome {
            turn_id,
            final_text,
            reasoning: final_reasoning,
            model_used,
            steps_executed,
            tool_calls_executed,
            mutated_files,
            artifact_delta,
            tokens_in: total_in,
            tokens_out: total_out,
            stop_reason,
            cancelled,
        })
    }
}
