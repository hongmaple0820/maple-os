use std::fs;
use std::path::PathBuf;

use magpie_orchestrator::{
    detect_cycle, list_mode_templates, CollabMode, NewTaskInput, OrchestratorStore,
};
use rusqlite::Connection;
use serde_json::Value;
use uuid::Uuid;

fn temp_db_path(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("magpie_orch_{label}_{}", Uuid::new_v4()));
    fs::create_dir_all(&dir).expect("create temp test dir");
    dir.join("orchestrator.db")
}

fn task_input(key: &str, title: &str, role: &str, deps: &[&str]) -> NewTaskInput {
    NewTaskInput {
        key: Some(key.to_string()),
        parent_task_id: None,
        title: title.to_string(),
        spec_md: format!("Spec for {title}"),
        role: role.to_string(),
        deps: deps.iter().map(|s| (*s).to_string()).collect(),
        runtime_id: None,
        provider_id: None,
        model: None,
        requires_gate: false,
    }
}

#[test]
fn camel_case_serde_and_all_six_mode_templates_work() {
    let templates = list_mode_templates();
    assert_eq!(templates.len(), 6);
    assert_eq!(
        OrchestratorStore::list_mode_templates().len(),
        6,
        "associated list_mode_templates should match"
    );

    let mode_strings: Vec<String> = templates
        .iter()
        .map(|t| serde_json::to_value(t.mode).unwrap().as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        mode_strings,
        vec![
            "manager_worker",
            "planner_exec",
            "research_review",
            "parallel_agents",
            "pipeline",
            "human_in_the_loop",
        ]
    );

    let db_path = temp_db_path("templates");
    let store = OrchestratorStore::open(&db_path).expect("open store");

    for tpl in templates {
        let tpl_json = serde_json::to_value(&tpl).expect("serialize template");
        assert!(tpl_json.get("starterTasks").is_some());
        assert!(tpl_json["starterTasks"][0].get("specMd").is_some());

        let inputs: Vec<NewTaskInput> = tpl.starter_tasks.iter().map(Into::into).collect();
        let snap = store
            .create_run("proj_tpl", &tpl.name, tpl.mode, 2, 3, inputs)
            .expect("create run from template");
        assert!(!snap.tasks.is_empty());
        assert!(snap.tasks.iter().any(|t| t.status == "ready"));
        assert!(!snap.convergence.converged);

        let snap_json: Value = serde_json::to_value(&snap).expect("serialize snapshot");
        assert!(snap_json["run"].get("projectId").is_some());
        assert!(snap_json["run"].get("maxConcurrency").is_some());
        assert!(snap_json["run"].get("maxDepth").is_some());
        assert!(snap_json["run"].get("createdAt").is_some());
        assert!(snap_json["tasks"][0].get("runId").is_some());
        assert!(snap_json["tasks"][0].get("specMd").is_some());
        assert!(snap_json["tasks"][0].get("attemptNo").is_some());
    }

    assert_eq!(store.list_runs().expect("list_runs").len(), 6);

    // Verify SQLite WAL mode is active on the database file
    let raw = Connection::open(&db_path).expect("open raw sqlite");
    let journal_mode: String = raw
        .query_row("PRAGMA journal_mode;", [], |r| r.get(0))
        .expect("read journal_mode");
    assert_eq!(journal_mode.to_lowercase(), "wal");
}

#[test]
fn rejects_missing_dependency_in_create_and_add_task() {
    let db_path = temp_db_path("missing_dep");
    let store = OrchestratorStore::open(&db_path).expect("open store");

    let err = store
        .create_run(
            "proj_1",
            "Missing dep run",
            CollabMode::Pipeline,
            2,
            3,
            vec![task_input("t1", "T1", "worker", &["nonexistent_dep"])],
        )
        .expect_err("must reject missing dependency");
    assert!(
        err.starts_with("MISSING_DEPENDENCY:"),
        "unexpected error: {err}"
    );

    let snap = store
        .create_run(
            "proj_1",
            "Valid run",
            CollabMode::Pipeline,
            2,
            3,
            vec![task_input("t1", "T1", "worker", &[])],
        )
        .expect("create valid run");

    let err2 = store
        .add_task(
            &snap.run.id,
            None,
            "T2",
            "spec",
            "worker",
            vec!["missing_task_id".to_string()],
        )
        .expect_err("must reject missing dependency in add_task");
    assert!(
        err2.starts_with("MISSING_DEPENDENCY:"),
        "unexpected error: {err2}"
    );
}

#[test]
fn rejects_cycles_with_dag_cycle_detected() {
    let db_path = temp_db_path("cycles");
    let store = OrchestratorStore::open(&db_path).expect("open store");

    // Multi-node cycle in create_run
    let err = store
        .create_run(
            "proj_cycle",
            "Cyclic initial DAG",
            CollabMode::ManagerWorker,
            2,
            3,
            vec![
                task_input("a", "A", "worker", &["b"]),
                task_input("b", "B", "worker", &["a"]),
            ],
        )
        .expect_err("must reject 2-node cycle");
    assert_eq!(err, "DAG_CYCLE_DETECTED");

    // Self-loop cycle in create_run
    let self_err = store
        .create_run(
            "proj_cycle",
            "Self loop",
            CollabMode::ManagerWorker,
            2,
            3,
            vec![task_input("a", "A", "worker", &["a"])],
        )
        .expect_err("must reject self-loop");
    assert_eq!(self_err, "DAG_CYCLE_DETECTED");

    // Persisted DAG cycle check via update_task_deps
    let snap = store
        .create_run(
            "proj_cycle",
            "Acyclic then cycle attempt",
            CollabMode::Pipeline,
            2,
            3,
            vec![
                task_input("t1", "T1", "planner", &[]),
                task_input("t2", "T2", "executor", &["t1"]),
            ],
        )
        .expect("create acyclic run");
    let t1_id = snap
        .tasks
        .iter()
        .find(|t| t.title == "T1")
        .unwrap()
        .id
        .clone();
    let t2_id = snap
        .tasks
        .iter()
        .find(|t| t.title == "T2")
        .unwrap()
        .id
        .clone();

    assert!(!store.detect_cycle(&snap.run.id).expect("detect_cycle"));

    let update_err = store
        .update_task_deps(&t1_id, vec![t2_id.clone()])
        .expect_err("closing T1 -> T2 -> T1 cycle must fail");
    assert_eq!(update_err, "DAG_CYCLE_DETECTED");
    assert!(!store.detect_cycle(&snap.run.id).expect("still acyclic"));
    assert!(detect_cycle(&[
        ("x".into(), vec!["y".into()]),
        ("y".into(), vec!["x".into()])
    ]));
}

#[test]
fn enforces_max_depth_three_ceiling_and_run_max_depth() {
    let db_path = temp_db_path("depth");
    let store = OrchestratorStore::open(&db_path).expect("open store");

    // Even if max_depth is requested as 10, hard cap is 3 (depths 0, 1, 2, 3 allowed; 4 rejected)
    let snap = store
        .create_run(
            "proj_depth",
            "Depth guard test",
            CollabMode::Pipeline,
            2,
            10,
            vec![task_input("d0", "D0", "planner", &[])],
        )
        .expect("create run");
    let d0 = snap.tasks[0].id.clone();
    assert_eq!(snap.tasks[0].depth, 0);

    let (d1, _) = store
        .add_task(&snap.run.id, None, "D1", "spec", "worker", vec![d0])
        .expect("depth 1");
    assert_eq!(d1.depth, 1);

    let (d2, _) = store
        .add_task(&snap.run.id, None, "D2", "spec", "worker", vec![d1.id])
        .expect("depth 2");
    assert_eq!(d2.depth, 2);

    let (d3, _) = store
        .add_task(&snap.run.id, None, "D3", "spec", "worker", vec![d2.id])
        .expect("depth 3");
    assert_eq!(d3.depth, 3);

    let err_d4 = store
        .add_task(&snap.run.id, None, "D4", "spec", "worker", vec![d3.id.clone()])
        .expect_err("depth 4 via deps must fail");
    assert_eq!(err_d4, "MAX_DEPTH_EXCEEDED");

    let err_parent_d4 = store
        .add_task(&snap.run.id, Some(&d3.id), "D4_parent", "spec", "worker", vec![])
        .expect_err("depth 4 via parent_task_id must fail");
    assert_eq!(err_parent_d4, "MAX_DEPTH_EXCEEDED");

    // Also respect smaller run.max_depth = 1
    let shallow = store
        .create_run(
            "proj_shallow",
            "Shallow run",
            CollabMode::PlannerExec,
            1,
            1,
            vec![
                task_input("s0", "S0", "planner", &[]),
                task_input("s1", "S1", "executor", &["s0"]),
            ],
        )
        .expect("depth 1 allowed");
    let s1 = shallow.tasks.iter().find(|t| t.title == "S1").unwrap().id.clone();
    let err_s2 = store
        .add_task(&shallow.run.id, None, "S2", "spec", "verifier", vec![s1])
        .expect_err("depth 2 exceeds run.max_depth=1");
    assert_eq!(err_s2, "MAX_DEPTH_EXCEEDED");
}

#[test]
fn three_task_dag_promotion_dispatch_messages_and_convergence() {
    let db_path = temp_db_path("three_task_dag");
    let store = OrchestratorStore::open(&db_path).expect("open store");

    let snap = store
        .create_run(
            "proj_dag",
            "Ship Phase 2",
            CollabMode::Pipeline,
            2,
            3,
            vec![
                task_input("t1", "T1 Plan", "planner", &[]),
                task_input("t2", "T2 Build", "builder", &["t1"]),
                task_input("t3", "T3 Verify", "verifier", &["t2"]),
            ],
        )
        .expect("create 3-task run");

    let run_id = snap.run.id.clone();
    let t1_id = snap.tasks.iter().find(|t| t.title == "T1 Plan").unwrap().id.clone();
    let t2_id = snap.tasks.iter().find(|t| t.title == "T2 Build").unwrap().id.clone();
    let t3_id = snap.tasks.iter().find(|t| t.title == "T3 Verify").unwrap().id.clone();

    assert_eq!(snap.convergence.total, 3);
    assert_eq!(snap.convergence.ready, 1);
    assert_eq!(snap.convergence.pending, 2);
    assert!(!snap.convergence.converged);

    // Dispatch T1
    let (dispatched, planes, snap_after_d1) = store
        .dispatch_ready_tasks(&run_id, "inst_planner", Some("E:/repo/.worktrees/wt-plan"))
        .expect("dispatch T1");
    assert_eq!(dispatched.len(), 1);
    assert_eq!(dispatched[0].id, t1_id);
    assert_eq!(dispatched[0].status, "dispatched");
    assert_eq!(dispatched[0].attempt_no, 1);
    assert_eq!(dispatched[0].worktree_slug.as_deref(), Some("wt-plan"));
    assert_eq!(planes.len(), 1);
    assert_eq!(planes[0].to_role, "planner");
    assert_eq!(snap_after_d1.assignments.len(), 1);
    assert_eq!(snap_after_d1.assignments[0].state, "active");

    // Complete T1 -> promotes T2 to ready, T3 stays pending
    let snap_after_c1 = store
        .complete_task(&t1_id, Some("Plan spec approved"))
        .expect("complete T1");
    let t2 = snap_after_c1.tasks.iter().find(|t| t.id == t2_id).unwrap();
    let t3 = snap_after_c1.tasks.iter().find(|t| t.id == t3_id).unwrap();
    assert_eq!(t2.status, "ready");
    assert_eq!(t3.status, "pending");
    assert!(snap_after_c1
        .messages
        .iter()
        .any(|m| m.kind == "worker_done" && m.to_target == "coordinator"));

    // Dispatch & complete T2 -> promotes T3 to ready
    let (d2, _, _) = store
        .dispatch_ready_tasks(&run_id, "inst_builder", None)
        .expect("dispatch T2");
    assert_eq!(d2.len(), 1);
    assert_eq!(d2[0].id, t2_id);
    let snap_after_c2 = store
        .complete_task(&t2_id, Some("Built crate"))
        .expect("complete T2");
    let t3 = snap_after_c2.tasks.iter().find(|t| t.id == t3_id).unwrap();
    assert_eq!(t3.status, "ready");

    // Dispatch & complete T3 -> converges run!
    let (d3, _, _) = store
        .dispatch_ready_tasks(&run_id, "inst_verifier", None)
        .expect("dispatch T3");
    assert_eq!(d3.len(), 1);
    let final_snap = store
        .complete_task(&t3_id, Some("All tests passed"))
        .expect("complete T3");

    assert_eq!(final_snap.convergence.completed, 3);
    assert!(final_snap.convergence.converged);
    assert_eq!(final_snap.run.status, "completed");
    assert!(final_snap
        .assignments
        .iter()
        .all(|a| a.state == "succeeded" && a.ended_at.is_some()));

    // Verify persistence after reopening DB from disk
    drop(store);
    let reopened = OrchestratorStore::open(&db_path).expect("reopen store");
    let reloaded = reopened.get_snapshot(&run_id).expect("reload snapshot");
    assert!(reloaded.convergence.converged);
    assert_eq!(reloaded.run.status, "completed");
}

#[test]
fn enforces_max_concurrency_cap_on_dispatch() {
    let db_path = temp_db_path("concurrency");
    let store = OrchestratorStore::open(&db_path).expect("open store");

    let snap = store
        .create_run(
            "proj_conc",
            "Parallel fanout",
            CollabMode::ParallelAgents,
            2,
            3,
            vec![
                task_input("p1", "P1", "worker", &[]),
                task_input("p2", "P2", "worker", &[]),
                task_input("p3", "P3", "worker", &[]),
            ],
        )
        .expect("create parallel run");

    let (batch1, planes1, snap1) = store
        .dispatch_ready_tasks(&snap.run.id, "inst_worker_pool", None)
        .expect("first dispatch");
    assert_eq!(batch1.len(), 2, "must cap at max_concurrency=2");
    assert_eq!(planes1.len(), 2);
    assert_eq!(snap1.convergence.dispatched, 2);
    assert_eq!(snap1.convergence.ready, 1);

    // Calling dispatch again while 2 tasks are dispatched must dispatch 0
    let (batch2, _, _) = store
        .dispatch_ready_tasks(&snap.run.id, "inst_worker_pool", None)
        .expect("second dispatch when full");
    assert!(batch2.is_empty(), "must respect active dispatched count");

    // Completing 1 task frees 1 slot for P3
    store
        .complete_task(&batch1[0].id, Some("done p1"))
        .expect("complete first task");
    let (batch3, _, snap3) = store
        .dispatch_ready_tasks(&snap.run.id, "inst_worker_pool", None)
        .expect("dispatch remaining ready task");
    assert_eq!(batch3.len(), 1);
    assert_eq!(snap3.convergence.dispatched, 2);
    assert_eq!(snap3.convergence.completed, 1);
    assert_eq!(snap3.convergence.ready, 0);
}

#[test]
fn decision_gate_enforces_fence_conflict_and_unblocks_or_rejects() {
    let db_path = temp_db_path("gates");
    let store = OrchestratorStore::open(&db_path).expect("open store");

    let snap = store
        .create_run(
            "proj_hitl",
            "HITL run",
            CollabMode::HumanInTheLoop,
            2,
            3,
            vec![
                task_input("t1", "T1 Dispatched", "executor", &[]),
                task_input("t2", "T2 Ready", "reviewer", &[]),
            ],
        )
        .expect("create HITL run");
    let t1_id = snap.tasks[0].id.clone();
    let t2_id = snap.tasks[1].id.clone();

    // Dispatch only T1 using max_concurrency=2? Let's test both:
    // Actually dispatch_ready_tasks will dispatch both since max_concurrency=2.
    // Let's create a 3rd task via add_task (stays ready, unassigned) to test both branches!
    let (t3, _) = store
        .add_task(&snap.run.id, None, "T3 Unassigned Ready", "spec", "executor", vec![])
        .expect("add T3");

    // Dispatch T1 and T2, leave T3 ready by setting concurrency? No, let's open gate on T3 before dispatching it,
    // and dispatch T1 first by using a run with max_concurrency=1 or completing T2.
    // Simpler: open gate on T3 while T3 is unassigned `"ready"`, and dispatch T1 first via a separate call:
    let (gate_unassigned, snap_g1) = store
        .open_decision_gate(
            &snap.run.id,
            &t3.id,
            "Approve Unassigned Gate",
            "Check before dispatch",
            "medium",
            101,
        )
        .expect("open gate on unassigned task");
    assert_eq!(gate_unassigned.status, "pending");
    assert_eq!(
        snap_g1.tasks.iter().find(|t| t.id == t3.id).unwrap().status,
        "blocked"
    );

    // Dispatch T1 and T2 (T3 is blocked so it won't be dispatched)
    let (dispatched, _, _) = store
        .dispatch_ready_tasks(&snap.run.id, "inst_exec", None)
        .expect("dispatch T1 & T2");
    assert_eq!(dispatched.len(), 2);

    // Open gate on dispatched T1
    let (gate_dispatched, snap_g2) = store
        .open_decision_gate(
            &snap.run.id,
            &t1_id,
            "Deploy Prod",
            "Requires fence token 202",
            "high",
            202,
        )
        .expect("open gate on dispatched task");
    assert_eq!(
        snap_g2.tasks.iter().find(|t| t.id == t1_id).unwrap().status,
        "blocked"
    );

    // Cannot complete blocked task directly
    let blocked_err = store
        .complete_task(&t1_id, Some("bypass"))
        .expect_err("blocked task cannot complete");
    assert!(blocked_err.contains("TASK_NOT_COMPLETABLE"));

    // Wrong fence token returns 409 FENCE_CONFLICT
    let conflict_err = store
        .resolve_decision_gate(&gate_dispatched.id, 999, true, Some("stale"))
        .expect_err("wrong fence must conflict");
    assert!(
        conflict_err.starts_with("409 FENCE_CONFLICT"),
        "unexpected error: {conflict_err}"
    );

    // Approve unassigned gate -> task returns to "ready"
    let (resolved_unassigned, snap_u) = store
        .resolve_decision_gate(&gate_unassigned.id, 101, true, Some("looks safe"))
        .expect("approve unassigned gate");
    assert_eq!(resolved_unassigned.status, "approved");
    assert_eq!(
        snap_u.tasks.iter().find(|t| t.id == t3.id).unwrap().status,
        "ready"
    );

    // Approve dispatched gate -> task returns to "dispatched"
    let (resolved_dispatched, snap_d) = store
        .resolve_decision_gate(&gate_dispatched.id, 202, true, Some("approved"))
        .expect("approve dispatched gate");
    assert_eq!(resolved_dispatched.status, "approved");
    assert_eq!(
        snap_d.tasks.iter().find(|t| t.id == t1_id).unwrap().status,
        "dispatched"
    );

    // Re-resolving already resolved gate returns 409 FENCE_CONFLICT
    let replay_err = store
        .resolve_decision_gate(&gate_dispatched.id, 202, true, Some("replay"))
        .expect_err("replay must conflict");
    assert!(
        replay_err.starts_with("409 FENCE_CONFLICT"),
        "unexpected error: {replay_err}"
    );

    // Rejecting a gate marks task "failed" and closes active assignment as "failed"
    let (gate_reject, _) = store
        .open_decision_gate(
            &snap.run.id,
            &t2_id,
            "Risky Migration",
            "Deny test",
            "critical",
            303,
        )
        .expect("open gate for rejection");
    let (rejected_gate, snap_rej) = store
        .resolve_decision_gate(&gate_reject.id, 303, false, Some("denied by policy"))
        .expect("reject gate");
    assert_eq!(rejected_gate.status, "rejected");
    let t2_after = snap_rej.tasks.iter().find(|t| t.id == t2_id).unwrap();
    assert_eq!(t2_after.status, "failed");
    assert_eq!(t2_after.artifact_summary.as_deref(), Some("denied by policy"));
    assert!(snap_rej
        .assignments
        .iter()
        .any(|a| a.task_id == t2_id && a.state == "failed"));
}

#[test]
fn fail_and_retry_task_clears_stale_gate_and_converges() {
    let db_path = temp_db_path("fail_retry");
    let store = OrchestratorStore::open(&db_path).expect("open store");

    let snap = store
        .create_run(
            "proj_retry",
            "Recoverable failure",
            CollabMode::PlannerExec,
            2,
            3,
            vec![task_input("t1", "Flaky Step", "executor", &[])],
        )
        .expect("create run");
    let t1_id = snap.tasks[0].id.clone();

    let (d1, _, _) = store
        .dispatch_ready_tasks(&snap.run.id, "inst_1", Some("/wt/a1"))
        .expect("dispatch attempt 1");
    assert_eq!(d1[0].attempt_no, 1);

    let snap_fail = store
        .fail_task(&t1_id, "transient timeout")
        .expect("fail task");
    let failed_t1 = &snap_fail.tasks[0];
    assert_eq!(failed_t1.status, "failed");
    assert_eq!(failed_t1.artifact_summary.as_deref(), Some("transient timeout"));
    assert_eq!(snap_fail.assignments[0].state, "failed");

    let snap_retry = store.retry_task(&t1_id).expect("retry failed task");
    let retried_t1 = &snap_retry.tasks[0];
    assert_eq!(retried_t1.status, "ready");
    assert_eq!(retried_t1.attempt_no, 2);
    assert!(retried_t1.retry_of.is_some());
    assert!(retried_t1.assigned_instance_id.is_none());

    // Also test retry_task clearing a stale gate block
    let (d2, _, _) = store
        .dispatch_ready_tasks(&snap.run.id, "inst_2", Some("/wt/a2"))
        .expect("dispatch attempt 2");
    assert_eq!(d2[0].attempt_no, 3);
    let (stale_gate, _) = store
        .open_decision_gate(
            &snap.run.id,
            &t1_id,
            "Stale Gate",
            "Should clear on retry",
            "low",
            404,
        )
        .expect("open stale gate");
    let snap_retry2 = store.retry_task(&t1_id).expect("retry blocked task");
    assert_eq!(snap_retry2.tasks[0].status, "ready");
    assert_eq!(
        snap_retry2
            .gates
            .iter()
            .find(|g| g.id == stale_gate.id)
            .unwrap()
            .status,
        "rejected"
    );
    assert!(snap_retry2
        .assignments
        .iter()
        .any(|a| a.attempt_no == 3 && a.state == "abandoned"));

    // Post actor message & ack
    let (msg, _) = store
        .post_message(
            &snap.run.id,
            "coordinator",
            "inst_3",
            "handoff",
            "Retrying with fresh worker",
        )
        .expect("post handoff message");
    assert!(msg.acked_at.is_none());
    let acked = store.ack_message(&msg.id).expect("ack message");
    assert!(acked.acked_at.is_some());

    // Final dispatch + completion -> converges
    store
        .dispatch_ready_tasks(&snap.run.id, "inst_3", Some("/wt/a3"))
        .expect("dispatch attempt 3");
    let final_snap = store
        .complete_task(&t1_id, Some("Succeeded after retry"))
        .expect("complete retried task");
    assert!(final_snap.convergence.converged);
    assert_eq!(final_snap.run.status, "completed");

    let eval_stats = store
        .evaluate_convergence(&snap.run.id)
        .expect("evaluate_convergence");
    assert!(eval_stats.converged);
    assert_eq!(eval_stats.completed, 1);

    let promoted = store
        .recompute_ready_tasks(&snap.run.id)
        .expect("recompute_ready_tasks");
    assert!(promoted.is_empty());
}
