//! Track 1: MapleOS Native Rust Agent Kernel Driver (`NativeKernelDriver`).
//!
//! Bridges `maple-agent-kernel` (`AgentKernel` + 10-stage `ToolPipeline` + `SqliteEventStore` +
//! `WorkspaceLeaseRegistry`) to `magpie-core`'s live `ResolvedLlmProvider` and monotonic `ApprovalAsk`.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use magpie_contracts::approvals::{ApprovalAsk, AskKind, AskStatus, RiskLevel};
use maple_agent_kernel::{
    AgentKernel, ApprovalDecision, ApprovalHandler, AttentionKind, AttentionRecordInput,
    BoxFuture, InboxQueue, KernelRunConfig, LocalExecHost, ModelBackend, ModelStepOutput,
    ModelStepRequest, ModelStreamEvent, PostExecuteEffect, PostExecuteHook, SpillManager,
    ToolPipeline,
};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::agent_runtime::{
    diff_git_fingerprints, snapshot_git_fingerprint, AgentDriverOutcome, AgentDriverRequest,
    DriverStreamDelta,
};
use crate::llm::{complete_kernel_step, ResolvedLlmProvider};
use crate::risk::classify_command_risk;
use crate::server::{broadcast_local_snapshot_from, get_cached_or_fresh_sessions, now_ms, AppState};

struct CoreModelBackend {
    provider: ResolvedLlmProvider,
}

impl ModelBackend for CoreModelBackend {
    fn complete_step<'a>(
        &'a self,
        req: ModelStepRequest,
        on_stream: Arc<dyn Fn(ModelStreamEvent) + Send + Sync>,
    ) -> BoxFuture<'a, Result<ModelStepOutput, String>> {
        Box::pin(async move {
            complete_kernel_step(&self.provider, &req, |ev| on_stream(ev)).await
        })
    }
}

/// Bridges `maple-agent-kernel` mutating-tool approvals directly into `magpie-core`'s monotonic
/// `ApprovalAsk` ledger (`kern_*`), broadcasting to Desktop HUD, Cockpit, Mobile Mesh, and IM.
struct CoreApprovalBridge {
    state: AppState,
    inbox: InboxQueue,
    auto_approve: bool,
}

impl ApprovalHandler for CoreApprovalBridge {
    fn request_approval<'a>(
        &'a self,
        session_id: &'a str,
        tool_name: &'a str,
        args: &'a Value,
        reason: &'a str,
    ) -> BoxFuture<'a, ApprovalDecision> {
        let sid = session_id.to_string();
        let tname = tool_name.to_string();
        let args_val = args.clone();
        let reason_str = reason.to_string();
        Box::pin(async move {
            if self.inbox.is_cancelled() {
                return ApprovalDecision::Denied {
                    reason: "Turn cancelled while awaiting approval".to_string(),
                };
            }
            if self.auto_approve {
                return ApprovalDecision::ApprovedOnce;
            }

            let Ok(fence_token) = self.state.storage.next_fence_token() else {
                return ApprovalDecision::Denied {
                    reason: "Failed to allocate monotonic fence token".to_string(),
                };
            };
            let ask_id = format!("kern_{}", Uuid::new_v4().simple());
            let raw_args = serde_json::to_string(&args_val).unwrap_or_else(|_| "{}".to_string());
            let risk_level = if tname == "run_shell" {
                let cmd = args_val.get("command").and_then(|v| v.as_str()).unwrap_or("");
                classify_command_risk(&tname, cmd)
            } else {
                RiskLevel::Medium
            };
            let now = now_ms();
            let ask = ApprovalAsk {
                ask_id: ask_id.clone(),
                session_id: sid.clone(),
                environment_id: self.state.config.environment_id.clone(),
                kind: AskKind::Approval,
                fence_token,
                tool_name: tname.clone(),
                summary: format!("Kernel tool `{tname}`: {reason_str}"),
                raw_args,
                risk_level,
                status: AskStatus::Pending,
                created_at: now,
                expires_at: now + 10 * 60 * 1000,
                resolved_at: None,
            };

            let rx = self.state.agent_runtime.register_approval_waiter(&ask_id);
            if let Err(err) = self.state.storage.create_ask(&ask) {
                return ApprovalDecision::Denied {
                    reason: format!("persist approval ask failed: {err}"),
                };
            }
            let attention_id = self
                .state
                .agent_runtime
                .record_attention(AttentionRecordInput {
                    session_id: sid.clone(),
                    source_id: ask_id.clone(),
                    kind: AttentionKind::Approval,
                    title: format!("Approve kernel tool `{tname}`"),
                    summary: ask.summary.clone(),
                    payload_json: json!({
                        "askId": ask.ask_id,
                        "fenceToken": ask.fence_token,
                        "toolName": ask.tool_name,
                        "riskLevel": ask.risk_level,
                    }),
                    outbox_id: None,
                })
                .ok()
                .map(|r| r.entry.id);

            self.state.event_bus.publish_with_meta(
                "asks",
                Some(&ask.ask_id),
                json!({ "action": "created", "ask": ask }),
                None,
            );
            let sessions = get_cached_or_fresh_sessions(&self.state, false).await;
            broadcast_local_snapshot_from(&self.state, &sessions);

            // Wait for user decision (or cancellation / 10-minute expiry)
            let mut rx = rx;
            let deadline = tokio::time::Instant::now() + Duration::from_secs(600);
            loop {
                if self.inbox.is_cancelled() {
                    if let Some(ref att_id) = attention_id {
                        let _ = self.state.agent_runtime.dismiss_attention(att_id, None);
                    }
                    return ApprovalDecision::Denied {
                        reason: "Cancelled while awaiting approval".to_string(),
                    };
                }
                match tokio::time::timeout(Duration::from_millis(120), &mut rx).await {
                    Ok(Ok(decision)) => {
                        if let Some(ref att_id) = attention_id {
                            let res_json = match &decision {
                                ApprovalDecision::ApprovedOnce => {
                                    json!({ "action": "allow-once" })
                                }
                                ApprovalDecision::Denied { reason } => {
                                    json!({ "action": "deny", "reason": reason })
                                }
                            };
                            let _ = self
                                .state
                                .agent_runtime
                                .attention_ledger
                                .resolve(att_id, res_json, None);
                        }
                        return decision;
                    }
                    Ok(Err(_)) => {
                        return ApprovalDecision::Denied {
                            reason: "Approval waiter channel closed".to_string(),
                        };
                    }
                    Err(_) => {
                        if tokio::time::Instant::now() >= deadline {
                            return ApprovalDecision::Denied {
                                reason: "Approval request timed out".to_string(),
                            };
                        }
                    }
                }
            }
        })
    }
}

/// Announces live semantic tool bubbles onto the Pet Stage whenever NativeKernelDriver executes a tool.
struct PetToolBubblePostHook {
    state: AppState,
    actor_id: String,
}

impl PostExecuteHook for PetToolBubblePostHook {
    fn name(&self) -> &str {
        "pets.semantic_tool_bubble"
    }

    fn on_post_execute(
        &self,
        tool_name: &str,
        args: &Value,
        _content: &str,
        _is_error: bool,
    ) -> PostExecuteEffect {
        if !self.state.pets_active.lock().map(|g| *g).unwrap_or(true) {
            return PostExecuteEffect::default();
        }
        let detail = args
            .get("path")
            .or_else(|| args.get("command"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let lang = self
            .state
            .storage
            .load_settings()
            .ok()
            .flatten()
            .map(|s| s.language)
            .unwrap_or_else(|| "zh".to_string());
        if let Ok(mut pets) = self.state.pets.lock() {
            pets.announce_tool_activity(
                Some(&self.actor_id),
                tool_name,
                detail,
                &lang,
                Some(4_200),
                now_ms(),
            );
            let stage = pets.stage_state();
            self.state
                .event_bus
                .publish("pets", json!({ "action": "tool-activity", "stage": stage }));
        }
        PostExecuteEffect::default()
    }
}

pub async fn run_native_kernel_turn<F>(
    state: &AppState,
    req: &AgentDriverRequest,
    inbox: &InboxQueue,
    on_delta: F,
) -> Result<AgentDriverOutcome, String>
where
    F: Fn(DriverStreamDelta) + Send + Sync + 'static,
{
    let provider = req
        .provider
        .clone()
        .ok_or_else(|| "NativeKernelDriver requires a configured LLM provider".to_string())?;
    let model = req
        .model_override
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| provider.record.default_model.clone());

    let before_git = snapshot_git_fingerprint(&req.workspace_dir);

    let approval = Arc::new(CoreApprovalBridge {
        state: state.clone(),
        inbox: inbox.clone(),
        auto_approve: req.auto_approve_tools,
    });
    let mut raw_pipeline = ToolPipeline::with_defaults(
        state.agent_runtime.spill_dir.clone(),
        state.agent_runtime.leases.clone(),
    )
    .with_spill(SpillManager::new(state.agent_runtime.spill_dir.clone()))
    .with_approval(approval);
    // Attach external Claude/ZCode/Antigravity PreToolUse hooks into Native Agent Kernel
    raw_pipeline.add_pre_hook(Arc::new(state.ecosystem.compat.active_pre_execute_adapter()));
    raw_pipeline.add_post_hook(Arc::new(PetToolBubblePostHook {
        state: state.clone(),
        actor_id: req.actor_id.clone(),
    }));
    let pipeline = Arc::new(raw_pipeline);
    let exec_host = Arc::new(LocalExecHost::new(
        state.config.environment_id.clone(),
        req.workspace_dir.clone(),
    ));
    let model_backend = Arc::new(CoreModelBackend { provider });
    let kernel = AgentKernel::new(
        state.agent_runtime.event_store.clone(),
        model_backend,
        pipeline,
        exec_host,
    );

    if !req.user_prompt.trim().is_empty() {
        inbox.push_followup(req.user_prompt.clone());
    }

    // Automatically inject byte-budgeted Memloom L0–L2 memories into system prompt when detected
    let mem_block = state
        .ecosystem
        .memloom
        .build_context_block(&req.user_prompt, 3072);
    let effective_sys_prompt = if mem_block.is_empty() {
        req.system_prompt.clone()
    } else {
        format!("{}\n\n{mem_block}", req.system_prompt)
    };

    let run_cfg = KernelRunConfig {
        session_id: req.session_id.clone(),
        actor_id: req.actor_id.clone(),
        model: model.clone(),
        system_prompt: effective_sys_prompt,
        max_steps: req.max_steps.clamp(1, 24),
        keep_recent_tool_results: 4,
        prune_old_tool_chars: 400,
        require_read_before_edit: req.require_read_before_edit,
    };

    let on_delta_arc = Arc::new(on_delta);
    let stream_cb: Arc<dyn Fn(ModelStreamEvent) + Send + Sync> = Arc::new(move |ev| match ev {
        ModelStreamEvent::TextDelta(t) => on_delta_arc(DriverStreamDelta {
            content: t,
            reasoning: String::new(),
        }),
        ModelStreamEvent::ReasoningDelta(r) => on_delta_arc(DriverStreamDelta {
            content: String::new(),
            reasoning: r,
        }),
    });

    let outcome = kernel.run_turn(&run_cfg, inbox, stream_cb).await?;

    let after_git = snapshot_git_fingerprint(&req.workspace_dir);
    let git_changed = diff_git_fingerprints(&before_git, &after_git);
    let mut merged: BTreeSet<String> = outcome.mutated_files.into_iter().collect();
    for p in git_changed {
        merged.insert(p);
    }
    let mutated_files: Vec<String> = merged.into_iter().collect();
    let artifact_delta = (mutated_files.len() as u32).max(outcome.artifact_delta);

    Ok(AgentDriverOutcome {
        content: outcome.final_text,
        reasoning: outcome.reasoning,
        model_used: outcome.model_used,
        driver_kind: "native_kernel".to_string(),
        worktree_path: req.workspace_dir.to_string_lossy().to_string(),
        agent_session_id: Some(req.session_id.clone()),
        mutated_files,
        artifact_delta,
        tool_calls_executed: outcome.tool_calls_executed,
        steps_executed: outcome.steps_executed,
        tokens_in: (outcome.tokens_in > 0).then_some(outcome.tokens_in),
        tokens_out: (outcome.tokens_out > 0).then_some(outcome.tokens_out),
        cancelled: outcome.cancelled,
    })
}
