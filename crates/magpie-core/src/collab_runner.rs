use std::path::{Path, PathBuf};
use std::time::Duration;

use magpie_contracts::approvals::{ApprovalAsk, AskKind, AskStatus, RiskLevel};
use magpie_contracts::domain::AgentDefinitionRecord;
use magpie_orchestrator::CollabMode;
use magpie_usage::ledger::UsageLedgerEntry;
use magpie_usage::pricing::{cost_of, load_snapshots};
use serde_json::json;
use uuid::Uuid;

use crate::llm::{complete_chat, LlmMessage, ResolvedLlmProvider};
use crate::server::{now_ms, AppState};

fn truncate_str(s: &str, max_chars: usize) -> String {
    let trimmed = s.trim();
    let mut it = trimmed.chars();
    let taken: String = it.by_ref().take(max_chars).collect();
    if it.next().is_some() {
        format!("{taken}...")
    } else {
        taken
    }
}

fn find_matching_definition(
    defs: &[AgentDefinitionRecord],
    project_id: &str,
    role: &str,
) -> Option<AgentDefinitionRecord> {
    defs.iter()
        .find(|d| d.project_id.as_deref() == Some(project_id) && d.role.eq_ignore_ascii_case(role))
        .or_else(|| defs.iter().find(|d| d.role.eq_ignore_ascii_case(role)))
        .cloned()
}

fn emit_paper_plane(state: &AppState, from_actor: &str, to_target: &str, summary: &str) {
    if !state.pets_active.lock().map(|g| *g).unwrap_or(true) {
        return;
    }
    if let Ok(mut pets) = state.pets.lock() {
        let flight = pets.trigger_paper_plane(from_actor, to_target, summary, now_ms());
        state.event_bus.publish_with_meta(
            "pets",
            Some(&flight.id),
            json!({ "action": "paper-plane", "plane": flight }),
            None,
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub fn record_llm_usage(
    state: &AppState,
    session_id: &str,
    provider_name: &str,
    model: &str,
    tokens_in: Option<u64>,
    tokens_out: Option<u64>,
    latency_ms: f64,
    ttft_ms: Option<f64>,
    is_error: bool,
) {
    let in_t = tokens_in.unwrap_or(0);
    let out_t = tokens_out.unwrap_or(0);
    if in_t == 0 && out_t == 0 {
        return;
    }
    let now = now_ms() as i64;
    let snaps = load_snapshots(&state.config.agents_home);
    let priced = cost_of(
        &snaps,
        model,
        in_t,
        out_t,
        0,
        0,
        None,
        now,
    );
    let quality = serde_json::to_value(priced.quality)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_else(|| "unknown".to_string());
    let entry = UsageLedgerEntry {
        entry_id: format!("ul_{}", Uuid::new_v4().simple()),
        session_id: session_id.to_string(),
        provider: provider_name.to_string(),
        model: model.to_string(),
        tokens_in: in_t,
        tokens_out: out_t,
        cache_read: 0,
        cache_write: 0,
        cost_usd: priced.usd,
        cost_quality: quality,
        price_snap_at: priced.snapshot_effective_from,
        observed_at: now,
        cache_saved_usd: 0.0,
        latency_ms: Some(latency_ms),
        ttft_ms,
        is_error,
    };
    if state.storage.insert_usage_ledger_entry(&entry).unwrap_or(0) > 0 {
        state
            .event_bus
            .publish("usage", json!({ "action": "entry-added", "entryId": entry.entry_id }));
    }
}

/// Triggers automated scheduling & execution of all currently `"ready"` tasks in `run_id`.
pub fn trigger_run_execution(state: AppState, run_id: String) {
    tokio::spawn(async move {
        run_scheduler_tick(state, run_id).await;
    });
}

async fn run_scheduler_tick(state: AppState, run_id: String) {
    let Ok(snap) = state.orchestrator.get_snapshot(&run_id) else {
        return;
    };
    if snap.run.status != "active" {
        return;
    }
    if snap.run.rounds_used >= snap.run.max_rounds {
        let _ = state.orchestrator.post_message(
            &run_id,
            "coordinator",
            "@all",
            "broadcast",
            &format!(
                "Circuit breaker reached: roundsUsed ({}) >= maxRounds ({})",
                snap.run.rounds_used, snap.run.max_rounds
            ),
        );
        let _ = state.orchestrator.set_run_status(&run_id, "paused");
        state.event_bus.publish_with_meta(
            "collab",
            Some(&run_id),
            json!({ "action": "run-circuit-breaker", "runId": run_id }),
            None,
        );
        return;
    }

    let ready_tasks = match state.orchestrator.claim_ready_tasks(&run_id) {
        Ok(list) => list,
        Err(_) => return,
    };
    if ready_tasks.is_empty() {
        return;
    }

    let _ = state.orchestrator.increment_run_rounds(&run_id);
    let defs = state.storage.list_agent_definitions().unwrap_or_default();
    let project_root = state
        .storage
        .get_project(&snap.run.project_id)
        .ok()
        .flatten()
        .map(|p| p.root_path)
        .filter(|p| !p.trim().is_empty() && Path::new(p).is_dir());

    for task in ready_tasks {
        let needs_gate = task.requires_gate || snap.run.mode == CollabMode::HumanInTheLoop;
        let already_approved = snap
            .gates
            .iter()
            .any(|g| g.task_id == task.id && g.status == "approved");
        let already_pending = snap
            .gates
            .iter()
            .any(|g| g.task_id == task.id && g.status == "pending");

        if needs_gate && !already_approved {
            if !already_pending {
                if let Ok(ft) = state.storage.next_fence_token() {
                    let gate_title = format!("Decision Gate: {}", task.title);
                    let gate_summary = if task.spec_md.trim().is_empty() {
                        format!("Approve execution of `{}` [{}]", task.title, task.role)
                    } else {
                        truncate_str(&task.spec_md, 160)
                    };
                    if let Ok((gate, _)) = state.orchestrator.open_decision_gate(
                        &run_id,
                        &task.id,
                        &gate_title,
                        &gate_summary,
                        "medium",
                        ft,
                    ) {
                        let now = now_ms();
                        let ask = ApprovalAsk {
                            ask_id: format!("gate_{}", gate.id),
                            session_id: format!("collab:{run_id}"),
                            environment_id: state.config.environment_id.clone(),
                            kind: AskKind::PlanReview,
                            fence_token: gate.fence_token,
                            tool_name: format!("CollabGate:{}", task.role),
                            summary: format!("[{}] {}", snap.run.objective, gate.summary),
                            raw_args: task.spec_md.clone(),
                            risk_level: RiskLevel::Medium,
                            status: AskStatus::Pending,
                            created_at: now,
                            expires_at: now + 3_600_000,
                            resolved_at: None,
                        };
                        let _ = state.storage.create_ask(&ask);
                        state.event_bus.publish_with_meta(
                            "asks",
                            Some(&ask.ask_id),
                            json!({ "action": "created", "ask": ask }),
                            None,
                        );
                        state.event_bus.publish_with_meta(
                            "collab",
                            Some(&run_id),
                            json!({ "action": "gate-opened", "runId": run_id, "gate": gate }),
                            None,
                        );
                    }
                }
            }
            continue;
        }

        let matched_def = find_matching_definition(&defs, &snap.run.project_id, &task.role);
        let raw_runtime = task
            .runtime_id
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| {
                if !snap.run.default_runtime.trim().is_empty() {
                    snap.run.default_runtime.clone()
                } else if let Some(ref d) = matched_def {
                    d.runtime_id.clone()
                } else {
                    "llm".to_string()
                }
            });

        let (runtime_kind, explicit_provider_id) = if let Some(pid) = raw_runtime.strip_prefix("llm:") {
            ("llm".to_string(), Some(pid.to_string()))
        } else {
            (raw_runtime.trim().to_ascii_lowercase(), None)
        };

        let provider_id = task
            .provider_id
            .clone()
            .or(explicit_provider_id)
            .or_else(|| snap.run.default_provider_id.clone());

        let model = task
            .model
            .clone()
            .or_else(|| snap.run.default_model.clone())
            .or_else(|| matched_def.as_ref().and_then(|d| d.model.clone()));

        let system_notes = matched_def
            .as_ref()
            .map(|d| d.system_notes.clone())
            .filter(|s| !s.trim().is_empty());

        let upstream = state
            .orchestrator
            .get_upstream_artifacts(&run_id, &task.deps)
            .unwrap_or_default();

        let mailbox_tail: Vec<String> = snap
            .messages
            .iter()
            .rev()
            .take(6)
            .rev()
            .map(|m| format!("[{} -> {} ({})]: {}", m.from_actor, m.to_target, m.kind, m.body))
            .collect();

        let mut prompt_sections = vec![
            format!("# Collaboration Run Objective\n{}", snap.run.objective),
            format!("# Task: {} (role: {})", task.title, task.role),
        ];
        if !task.spec_md.trim().is_empty() {
            prompt_sections.push(format!("## Specification\n{}", task.spec_md));
        }
        if let Some(ref notes) = system_notes {
            prompt_sections.push(format!("## Role Instructions\n{notes}"));
        }
        if !upstream.is_empty() {
            let up_text = upstream
                .iter()
                .map(|(tid, title, summary)| format!("### Upstream `{title}` ({tid})\n{summary}"))
                .collect::<Vec<_>>()
                .join("\n\n");
            prompt_sections.push(format!("## Upstream Task Outputs\n{up_text}"));
        }
        if !mailbox_tail.is_empty() {
            prompt_sections.push(format!("## Recent Mailbox Context\n{}", mailbox_tail.join("\n")));
        }
        let full_prompt = prompt_sections.join("\n\n");

        // Prepare optional isolated Git worktree
        let mut work_dir = project_root
            .as_ref()
            .map(PathBuf::from)
            .unwrap_or_else(|| state.config.deck_home.clone());
        let mut created_worktree: Option<String> = None;
        if snap.run.use_worktree {
            if let Some(ref root) = project_root {
                let root_pb = PathBuf::from(root);
                let run_short: String = run_id.chars().filter(|c| c.is_ascii_alphanumeric()).take(10).collect();
                let task_short: String = task.id.chars().filter(|c| c.is_ascii_alphanumeric()).take(10).collect();
                let slug = format!("wt-{run_short}-{task_short}-a{}", task.attempt_no + 1);
                let wt_res = tokio::task::spawn_blocking(move || {
                    magpie_workbench::git_ops::create_worktree(&root_pb, &slug, None)
                })
                .await
                .ok()
                .and_then(|r| r.ok());
                if let Some(wt) = wt_res {
                    work_dir = PathBuf::from(&wt.path);
                    created_worktree = Some(wt.path);
                }
            }
        }

        if runtime_kind == "llm" {
            let resolved_provider = resolve_provider_for_task(&state, provider_id.as_deref());
            let Some(prov) = resolved_provider else {
                let _ = state.orchestrator.fail_task(
                    &task.id,
                    "No enabled LLM provider configured. Add an OpenAI/Anthropic provider in Settings or select an installed CLI runtime.",
                );
                state.event_bus.publish_with_meta(
                    "collab",
                    Some(&run_id),
                    json!({ "action": "task-failed", "runId": run_id, "taskId": task.id }),
                    None,
                );
                continue;
            };

            let inst_id = format!("llm_{}", &Uuid::new_v4().simple().to_string()[..12]);
            let Ok((_, plane, _)) = state.orchestrator.mark_task_dispatched(
                &task.id,
                &inst_id,
                created_worktree.as_deref(),
            ) else {
                continue;
            };
            emit_paper_plane(&state, &plane.from_actor, "pip", &plane.summary);
            state.event_bus.publish_with_meta(
                "collab",
                Some(&run_id),
                json!({ "action": "task-dispatched", "runId": run_id, "taskId": task.id, "instanceId": inst_id }),
                None,
            );

            let st = state.clone();
            let rid = run_id.clone();
            let tid = task.id.clone();
            let role_label = task.role.clone();
            let model_opt = model.clone();
            tokio::spawn(async move {
                let messages = vec![
                    LlmMessage {
                        role: "system".to_string(),
                        content: format!(
                            "You are executing role `{role_label}` inside a multi-agent DAG workflow. Produce concrete, concise, verifiable output that downstream tasks can directly consume."
                        ),
                    },
                    LlmMessage {
                        role: "user".to_string(),
                        content: full_prompt,
                    },
                ];
                match complete_chat(&prov, model_opt.as_deref(), &messages, None).await {
                    Ok(res) => {
                        record_llm_usage(
                            &st,
                            &format!("collab:{rid}"),
                            &prov.record.name,
                            &res.model,
                            res.tokens_in,
                            res.tokens_out,
                            res.latency_ms,
                            res.ttft_ms,
                            false,
                        );
                        let _ = st.orchestrator.set_task_output_log(&tid, &res.content);
                        let summary = truncate_str(&res.content, 1200);
                        let _ = st.orchestrator.complete_task(&tid, Some(&summary));
                        emit_paper_plane(&st, "pip", &role_label, &format!("Done: {}", truncate_str(&summary, 48)));
                        st.event_bus.publish_with_meta(
                            "collab",
                            Some(&rid),
                            json!({ "action": "task-completed", "runId": rid, "taskId": tid }),
                            None,
                        );
                        trigger_run_execution(st, rid);
                    }
                    Err(err) => {
                        record_llm_usage(
                            &st,
                            &format!("collab:{rid}"),
                            &prov.record.name,
                            model_opt.as_deref().unwrap_or(&prov.record.default_model),
                            None,
                            None,
                            0.0,
                            None,
                            true,
                        );
                        let _ = st.orchestrator.set_task_output_log(&tid, &err);
                        let _ = st.orchestrator.fail_task(&tid, &err);
                        st.event_bus.publish_with_meta(
                            "collab",
                            Some(&rid),
                            json!({ "action": "task-failed", "runId": rid, "taskId": tid, "error": err }),
                            None,
                        );
                    }
                }
            });
        } else {
            // Real CLI execution via AgentSupervisor
            let spawn_res = state.supervisor.lock().map_err(|_| "supervisor lock poisoned".to_string()).and_then(|mut sup| {
                sup.spawn_cli_with_options(
                    &state.config.environment_id,
                    matched_def.as_ref().map(|d| d.id.clone()),
                    Some(snap.run.project_id.clone()),
                    &runtime_kind,
                    &work_dir,
                    &full_prompt,
                    None,
                    model.clone(),
                    matched_def.as_ref().and_then(|d| d.reasoning_effort.clone()),
                    system_notes.clone(),
                )
            });

            match spawn_res {
                Ok(inst) => {
                    let _ = state.storage.upsert_agent_instance(&inst);
                    let Ok((_, plane, _)) = state.orchestrator.mark_task_dispatched(
                        &task.id,
                        &inst.id,
                        created_worktree.as_deref(),
                    ) else {
                        continue;
                    };
                    emit_paper_plane(&state, &plane.from_actor, &inst.client, &plane.summary);
                    state.event_bus.publish_with_meta(
                        "agents",
                        Some(&inst.id),
                        json!({ "action": "instance-spawned", "instance": inst }),
                        None,
                    );
                    state.event_bus.publish_with_meta(
                        "collab",
                        Some(&run_id),
                        json!({ "action": "task-dispatched", "runId": run_id, "taskId": task.id, "instanceId": inst.id }),
                        None,
                    );

                    let st = state.clone();
                    let rid = run_id.clone();
                    let tid = task.id.clone();
                    let iid = inst.id.clone();
                    let client_name = inst.client.clone();
                    let wd = work_dir.clone();
                    tokio::spawn(async move {
                        loop {
                            tokio::time::sleep(Duration::from_millis(150)).await;
                            let run_status = st
                                .orchestrator
                                .get_snapshot(&rid)
                                .map(|s| s.run.status)
                                .unwrap_or_else(|_| "failed".to_string());
                            if run_status != "active" {
                                if let Ok(mut sup) = st.supervisor.lock() {
                                    let _ = sup.stop(&iid);
                                }
                                return;
                            }
                            let cur = st.supervisor.lock().ok().and_then(|s| s.get(&iid));
                            let Some(rec) = cur else {
                                break;
                            };
                            if rec.status != "running" {
                                let _ = st.storage.upsert_agent_instance(&rec);
                                st.event_bus.publish_with_meta(
                                    "agents",
                                    Some(&iid),
                                    json!({ "action": "instance-finished", "instance": rec }),
                                    None,
                                );
                                let logs = st
                                    .supervisor
                                    .lock()
                                    .ok()
                                    .and_then(|s| s.read_logs(&iid, 0).ok())
                                    .map(|c| c.chunk)
                                    .unwrap_or_default();
                                let diff_stat = tokio::task::spawn_blocking(move || {
                                    magpie_workbench::git_ops::compute_line_diff(&wd).ok()
                                })
                                .await
                                .ok()
                                .flatten()
                                .map(|files| {
                                    files
                                        .iter()
                                        .map(|f| format!("{} (+{}/-{})", f.path, f.additions, f.deletions))
                                        .collect::<Vec<_>>()
                                        .join(", ")
                                })
                                .unwrap_or_default();
                                let full_log = if diff_stat.is_empty() {
                                    logs.clone()
                                } else {
                                    format!("{logs}\n\n[Git Diff]: {diff_stat}")
                                };
                                let _ = st.orchestrator.set_task_output_log(&tid, &full_log);
                                if rec.status == "exited" && rec.exit_code.unwrap_or(0) == 0 {
                                    let summary = if !full_log.trim().is_empty() {
                                        truncate_str(&full_log, 1200)
                                    } else {
                                        format!("CLI `{client_name}` exited 0")
                                    };
                                    let _ = st.orchestrator.complete_task(&tid, Some(&summary));
                                    emit_paper_plane(&st, &client_name, "pip", "Task completed");
                                    st.event_bus.publish_with_meta(
                                        "collab",
                                        Some(&rid),
                                        json!({ "action": "task-completed", "runId": rid, "taskId": tid }),
                                        None,
                                    );
                                    trigger_run_execution(st, rid);
                                } else {
                                    let err_msg = format!(
                                        "CLI `{client_name}` ended with status={} exit={:?}: {}",
                                        rec.status,
                                        rec.exit_code,
                                        truncate_str(&logs, 300)
                                    );
                                    let _ = st.orchestrator.fail_task(&tid, &err_msg);
                                    st.event_bus.publish_with_meta(
                                        "collab",
                                        Some(&rid),
                                        json!({ "action": "task-failed", "runId": rid, "taskId": tid, "error": err_msg }),
                                        None,
                                    );
                                }
                                break;
                            }
                        }
                    });
                }
                Err(err) => {
                    let _ = state.orchestrator.fail_task(&task.id, &err);
                    state.event_bus.publish_with_meta(
                        "collab",
                        Some(&run_id),
                        json!({ "action": "task-failed", "runId": run_id, "taskId": task.id, "error": err }),
                        None,
                    );
                }
            }
        }
    }
}

fn resolve_provider_for_task(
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
    let list = state.storage.list_llm_providers().ok()?;
    for p in list {
        if p.enabled {
            if let Ok(Some((record, api_key))) = state.storage.get_llm_provider_with_secret(&p.id) {
                return Some(ResolvedLlmProvider { record, api_key });
            }
        }
    }
    None
}
