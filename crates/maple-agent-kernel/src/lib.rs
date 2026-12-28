//! MapleOS Native Rust Agent Kernel (`maple-agent-kernel`).
//!
//! Combines `deepseek-harness`-grade event sourcing, inbox/steer interruption, 10-stage monotonic-guarded
//! tool execution, spill/pruner context hygiene, exclusive workspace leases, and replaceable `ExecHost`
//! seams into a zero-bloat Rust library crate.

pub mod attention;
pub mod events;
pub mod exec_host;
pub mod inbox;
pub mod lease;
pub mod loop_driver;
pub mod spill;
pub mod tools;

pub use attention::{
    AttentionEntry, AttentionKind, AttentionLedger, AttentionRecordInput, AttentionRecordResult,
    AttentionStatus,
};
pub use events::{
    derive_model_messages, EventStore, KernelMessage, KernelToolCall, MemoryEventStore,
    SessionEvent, SessionEventPayload, SqliteEventStore,
};
pub use exec_host::{
    resolve_contained_path, BoxFuture, ExecCommandOutput, ExecHost, LocalExecHost, ReadTracker,
};
pub use inbox::{InboxEnqueueResult, InboxMessage, InboxPriority, InboxQueue, SqliteInboxStore};
pub use lease::{LeaseEntry, LeaseGuard, WorkspaceLeaseRegistry};
pub use loop_driver::{
    AgentKernel, KernelRunConfig, ModelBackend, ModelStepOutput, ModelStepRequest,
    ModelStreamEvent, PreStepDecision, PreStepHook, TurnOutcome, TurnStoppingHook,
};
pub use spill::{prune_old_tool_results, SpillManager, SpillOutcome};
pub use tools::{
    ApprovalDecision, ApprovalHandler, DestructiveShellGuard, GuardVerdict, KernelTool,
    MonotonicGuard, PathTraversalGuard, PostExecuteEffect, PostExecuteHook, PreExecuteHook,
    PreExecuteVerdict, SecretPathGuard, ToolBodyResult, ToolExecutionContext, ToolExecutionMode,
    ToolExecutionOutcome, ToolPipeline, ToolSchemaDescriptor,
};

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    fn tmp_ws(label: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!(
            "maple-kernel-{label}-{}",
            uuid::Uuid::new_v4().simple()
        ));
        let _ = std::fs::create_dir_all(&p);
        p
    }

    struct AllowAllApproval;
    impl ApprovalHandler for AllowAllApproval {
        fn request_approval<'a>(
            &'a self,
            _session_id: &'a str,
            _tool_name: &'a str,
            _args: &'a Value,
            _reason: &'a str,
        ) -> BoxFuture<'a, ApprovalDecision> {
            Box::pin(async { ApprovalDecision::ApprovedOnce })
        }
    }

    struct ScriptedModel {
        responses: Mutex<std::collections::VecDeque<Result<ModelStepOutput, String>>>,
        seen_requests: Mutex<Vec<ModelStepRequest>>,
        on_call: Option<Arc<dyn Fn(u32) + Send + Sync>>,
    }

    impl ScriptedModel {
        fn new(items: Vec<Result<ModelStepOutput, String>>) -> Self {
            Self {
                responses: Mutex::new(items.into()),
                seen_requests: Mutex::new(Vec::new()),
                on_call: None,
            }
        }
    }

    impl ModelBackend for ScriptedModel {
        fn complete_step<'a>(
            &'a self,
            req: ModelStepRequest,
            _on_stream: Arc<dyn Fn(ModelStreamEvent) + Send + Sync>,
        ) -> BoxFuture<'a, Result<ModelStepOutput, String>> {
            let step = req.step_index;
            self.seen_requests.lock().unwrap().push(req);
            if let Some(cb) = &self.on_call {
                cb(step);
            }
            let next = self
                .responses
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or_else(|| Err("no scripted response left".to_string()));
            Box::pin(async move { next })
        }
    }

    struct RejectPreStep;
    impl PreStepHook for RejectPreStep {
        fn on_pre_step(&self, _session_id: &str, _claimed: Vec<InboxMessage>) -> PreStepDecision {
            PreStepDecision::Reject {
                reason: "policy_block".to_string(),
            }
        }
    }

    #[tokio::test]
    async fn pre_step_cancel_and_reject_commit_zero_dirty_events_and_attempt_never_pollutes_history() {
        let ws = tmp_ws("zero-dirty");
        let store = Arc::new(MemoryEventStore::new());
        let leases = WorkspaceLeaseRegistry::new();
        let pipeline = Arc::new(ToolPipeline::with_defaults(ws.join(".spill"), leases));
        let host = Arc::new(LocalExecHost::new("local", ws.clone()));

        // 1. Pre-step rejection commits ZERO events
        let model = Arc::new(ScriptedModel::new(vec![]));
        let mut kernel = AgentKernel::new(store.clone(), model, pipeline.clone(), host.clone());
        kernel.add_pre_step_hook(Arc::new(RejectPreStep));
        let inbox = InboxQueue::new();
        inbox.push_followup("should be rejected cleanly");
        let cfg = KernelRunConfig {
            session_id: "s_reject".to_string(),
            ..Default::default()
        };
        let out = kernel
            .run_turn(&cfg, &inbox, Arc::new(|_| {}))
            .await
            .unwrap();
        assert_eq!(out.steps_executed, 0);
        assert!(store.list_events("s_reject", 0).unwrap().is_empty());

        // 2. Cancelled before step commits ZERO events
        let inbox_c = InboxQueue::new();
        inbox_c.push_followup("cancelled before run");
        inbox_c.request_cancel();
        let cfg_c = KernelRunConfig {
            session_id: "s_cancel".to_string(),
            ..Default::default()
        };
        let out_c = kernel
            .run_turn(&cfg_c, &inbox_c, Arc::new(|_| {}))
            .await
            .unwrap();
        assert!(out_c.cancelled);
        assert!(store.list_events("s_cancel", 0).unwrap().is_empty());

        // 3. Provider error records AssistantAttempt, excluded from derive_model_messages
        let err_model = Arc::new(ScriptedModel::new(vec![Err("upstream 502".to_string())]));
        let kernel_err = AgentKernel::new(store.clone(), err_model, pipeline, host);
        let inbox_e = InboxQueue::new();
        inbox_e.push_followup("hello");
        let cfg_e = KernelRunConfig {
            session_id: "s_err".to_string(),
            ..Default::default()
        };
        assert!(kernel_err
            .run_turn(&cfg_e, &inbox_e, Arc::new(|_| {}))
            .await
            .is_err());

        let evs = store.list_events("s_err", 0).unwrap();
        assert!(evs
            .iter()
            .any(|e| matches!(e.payload, SessionEventPayload::AssistantAttempt { .. })));
        let derived = derive_model_messages(&evs);
        assert!(
            derived.iter().all(|m| m.role != "assistant"),
            "AssistantAttempt must NEVER leak into derived model history"
        );

        let _ = std::fs::remove_dir_all(&ws);
    }

    #[tokio::test]
    async fn tool_pipeline_enforces_monotonic_guards_read_before_edit_spill_and_readonly_concurrency() {
        let ws = tmp_ws("pipeline");
        std::fs::write(ws.join("existing.txt"), "old content\n").unwrap();
        std::fs::write(ws.join("daemon.token"), "super-secret-token").unwrap();

        let leases = WorkspaceLeaseRegistry::new();
        let spill = SpillManager::new(ws.join(".spill")).with_limits(256, 80);
        let mut pipeline = ToolPipeline::with_defaults(ws.join(".spill"), leases.clone())
            .with_spill(spill)
            .with_approval(Arc::new(AllowAllApproval));

        // Add a slow read-only probe tool to prove parallel rolling execution
        let active_cnt = Arc::new(AtomicUsize::new(0));
        let max_seen = Arc::new(AtomicUsize::new(0));
        struct SlowProbe {
            active: Arc<AtomicUsize>,
            max_seen: Arc<AtomicUsize>,
        }
        impl KernelTool for SlowProbe {
            fn name(&self) -> &str {
                "slow_probe"
            }
            fn description(&self) -> &str {
                "concurrent probe"
            }
            fn input_schema(&self) -> Value {
                json!({})
            }
            fn execution_mode(&self) -> ToolExecutionMode {
                ToolExecutionMode::ReadOnlyConcurrent
            }
            fn requires_approval(&self) -> bool {
                false
            }
            fn execute<'a>(
                &'a self,
                _ctx: &'a ToolExecutionContext,
                args: &'a Value,
            ) -> BoxFuture<'a, Result<ToolBodyResult, String>> {
                let tag = args.get("tag").and_then(|v| v.as_str()).unwrap_or("").to_string();
                Box::pin(async move {
                    let cur = self.active.fetch_add(1, Ordering::SeqCst) + 1;
                    self.max_seen.fetch_max(cur, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(60)).await;
                    self.active.fetch_sub(1, Ordering::SeqCst);
                    Ok(ToolBodyResult {
                        content: format!("probe:{tag}:{}", "x".repeat(400)),
                        is_error: false,
                        mutated_paths: Vec::new(),
                    })
                })
            }
        }
        pipeline.register_tool(Arc::new(SlowProbe {
            active: active_cnt,
            max_seen: max_seen.clone(),
        }));

        let host = Arc::new(LocalExecHost::new("local", ws.clone()));
        let ctx = ToolExecutionContext {
            session_id: "s1".to_string(),
            actor_id: "bot_a".to_string(),
            exec_host: host,
            read_tracker: ReadTracker::new(),
            require_read_before_edit: true,
        };

        // 1. SecretPathGuard cannot be bypassed even with AllowAllApproval!
        let sec = pipeline
            .execute_single(
                &ctx,
                &KernelToolCall {
                    call_id: "c_sec".into(),
                    name: "read_file".into(),
                    arguments: json!({ "path": "daemon.token" }),
                },
            )
            .await;
        assert!(sec.is_error && sec.content.contains("MONOTONIC_SECRET_PATH_BLOCKED"));

        // 2. DestructiveShellGuard blocks catastrophic commands even when approved!
        let dest = pipeline
            .execute_single(
                &ctx,
                &KernelToolCall {
                    call_id: "c_rm".into(),
                    name: "run_shell".into(),
                    arguments: json!({ "command": "rm -rf /" }),
                },
            )
            .await;
        assert!(dest.is_error && dest.content.contains("MONOTONIC_DESTRUCTIVE_CMD_BLOCKED"));

        // 3. Read-before-edit blocks blind overwrite of existing.txt, allows after read_file
        let blind_write = pipeline
            .execute_single(
                &ctx,
                &KernelToolCall {
                    call_id: "c_w1".into(),
                    name: "write_file".into(),
                    arguments: json!({ "path": "existing.txt", "content": "new" }),
                },
            )
            .await;
        assert!(blind_write.is_error && blind_write.content.contains("READ_BEFORE_EDIT_REQUIRED"));

        let read_ok = pipeline
            .execute_single(
                &ctx,
                &KernelToolCall {
                    call_id: "c_r1".into(),
                    name: "read_file".into(),
                    arguments: json!({ "path": "existing.txt" }),
                },
            )
            .await;
        assert!(!read_ok.is_error);

        let write_ok = pipeline
            .execute_single(
                &ctx,
                &KernelToolCall {
                    call_id: "c_w2".into(),
                    name: "write_file".into(),
                    arguments: json!({ "path": "existing.txt", "content": "updated content\n" }),
                },
            )
            .await;
        assert!(!write_ok.is_error);
        assert_eq!(write_ok.mutated_paths, vec!["existing.txt".to_string()]);

        // 4. Parallel ReadOnlyConcurrent batch + Spill to disk
        let batch = vec![
            KernelToolCall {
                call_id: "p1".into(),
                name: "slow_probe".into(),
                arguments: json!({ "tag": "A" }),
            },
            KernelToolCall {
                call_id: "p2".into(),
                name: "slow_probe".into(),
                arguments: json!({ "tag": "B" }),
            },
            KernelToolCall {
                call_id: "p3".into(),
                name: "slow_probe".into(),
                arguments: json!({ "tag": "C" }),
            },
        ];
        let outs = pipeline.execute_batch(&ctx, &batch).await;
        assert_eq!(outs.len(), 3);
        assert!(
            max_seen.load(Ordering::SeqCst) >= 2,
            "ReadOnlyConcurrent calls must execute in parallel"
        );
        assert!(outs[0].spilled_path.is_some(), "Oversized output must spill to disk");
        assert!(std::path::Path::new(outs[0].spilled_path.as_ref().unwrap()).is_file());

        // 5. Exclusive WorkspaceLeaseRegistry prevents concurrent writes by another actor
        let res_key = WorkspaceLeaseRegistry::canonical_workspace_resource(&ws);
        let _guard_a = leases
            .try_acquire(&res_key, "bot_a", "editing", Duration::from_secs(10))
            .unwrap();
        assert!(leases
            .try_acquire(&res_key, "bot_b", "competing", Duration::from_secs(10))
            .is_err());
        drop(_guard_a);
        assert!(leases
            .try_acquire(&res_key, "bot_b", "now_free", Duration::from_secs(10))
            .is_ok());

        let _ = std::fs::remove_dir_all(&ws);
    }

    #[tokio::test]
    async fn kernel_multi_step_tool_execution_mid_turn_steer_and_sqlite_fork() {
        let ws = tmp_ws("steer-sqlite");
        let db_path = ws.join("kernel.sqlite");
        let store = Arc::new(SqliteEventStore::open(&db_path).unwrap());
        let leases = WorkspaceLeaseRegistry::new();
        let pipeline = Arc::new(
            ToolPipeline::with_defaults(ws.join(".spill"), leases)
                .with_approval(Arc::new(AllowAllApproval)),
        );
        let host = Arc::new(LocalExecHost::new("local", ws.clone()));

        let inbox = InboxQueue::new();
        inbox.push_followup("Create hello.txt");

        let inbox_for_steer = inbox.clone();
        let mut model = ScriptedModel::new(vec![
            // Step 1: call write_file to create brand-new file hello.txt
            Ok(ModelStepOutput {
                content: "Creating hello.txt...".into(),
                reasoning: None,
                tool_calls: vec![KernelToolCall {
                    call_id: "call_1".into(),
                    name: "write_file".into(),
                    arguments: json!({ "path": "hello.txt", "content": "hello maple kernel\n" }),
                }],
                model: "mock-kernel".into(),
                tokens_in: Some(50),
                tokens_out: Some(30),
            }),
            // Step 2: model sees tool result + injected steer!
            Ok(ModelStepOutput {
                content: "Done with steered note.".into(),
                reasoning: None,
                tool_calls: Vec::new(),
                model: "mock-kernel".into(),
                tokens_in: Some(80),
                tokens_out: Some(25),
            }),
        ]);
        model.on_call = Some(Arc::new(move |step| {
            if step == 1 {
                // Simulate user steering mid-turn!
                inbox_for_steer.push_steer("Also add a concise sign-off");
            }
        }));
        let model = Arc::new(model);

        let kernel = AgentKernel::new(store.clone(), model.clone(), pipeline, host);
        let cfg = KernelRunConfig {
            session_id: "sess_live".into(),
            actor_id: "coder".into(),
            model: "mock-kernel".into(),
            ..Default::default()
        };
        let outcome = kernel
            .run_turn(&cfg, &inbox, Arc::new(|_| {}))
            .await
            .unwrap();

        assert_eq!(outcome.steps_executed, 2);
        assert_eq!(outcome.tool_calls_executed, 1);
        assert_eq!(outcome.artifact_delta, 1);
        assert_eq!(outcome.mutated_files, vec!["hello.txt".to_string()]);
        assert_eq!(outcome.final_text, "Done with steered note.");
        assert_eq!(
            std::fs::read_to_string(ws.join("hello.txt")).unwrap(),
            "hello maple kernel\n"
        );

        // Verify Step 2 received the mid-turn steer message in its derived prompt!
        let reqs = model.seen_requests.lock().unwrap();
        assert_eq!(reqs.len(), 2);
        assert!(reqs[1]
            .messages
            .iter()
            .any(|m| m.role == "user" && m.content.contains("concise sign-off")));

        // Verify SQLite fork copies exact prefix cleanly
        let evs = store.list_events("sess_live", 0).unwrap();
        assert!(evs.len() >= 8);
        let copied = store.fork_session("sess_live", "sess_forked", Some(4)).unwrap();
        assert_eq!(copied, 4);
        assert_eq!(store.list_events("sess_forked", 0).unwrap().len(), 4);

        // Verify model-free pruner shrinks older tool results while preserving recent ones
        let mut sample_msgs = vec![
            KernelMessage {
                role: "tool".into(),
                content: "A".repeat(600),
                tool_calls: vec![],
                tool_call_id: Some("t1".into()),
                tool_name: Some("read_file".into()),
            },
            KernelMessage {
                role: "tool".into(),
                content: "B".repeat(600),
                tool_calls: vec![],
                tool_call_id: Some("t2".into()),
                tool_name: Some("read_file".into()),
            },
        ];
        let pruned = prune_old_tool_results(&mut sample_msgs, 1, 100);
        assert_eq!(pruned, 1);
        assert!(sample_msgs[0].content.contains("PRUNED"));
        assert_eq!(sample_msgs[1].content.len(), 600);

        let _ = std::fs::remove_dir_all(&ws);
    }
}
