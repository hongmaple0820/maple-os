use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::str::FromStr;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension, Row, TransactionBehavior};
use uuid::Uuid;

use crate::dag::{detect_cycle, validate_dag_and_depths};
use crate::models::{
    validate_message_kind, validate_risk_level, validate_run_status, CollabAssignment,
    CollabMessage, CollabMode, CollabTask, ConvergenceStats, DecisionGate, ModeTemplate,
    NewTaskInput, PaperPlaneDescriptor, RunSnapshot, WorkflowRun,
};
use crate::templates;

/// Thread-safe SQLite WAL-backed orchestration store for multi-agent runs,
/// task DAGs, worker assignments, actor mailboxes, and fenced decision gates.
pub struct OrchestratorStore {
    conn: Mutex<Connection>,
}

impl OrchestratorStore {
    /// Opens (or initializes) a SQLite WAL orchestration database at `db_path`.
    pub fn open(db_path: &Path) -> Result<Self, String> {
        if let Some(parent) = db_path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|e| format!("create db dir failed: {e}"))?;
            }
        }
        let conn = Connection::open(db_path).map_err(|e| format!("open sqlite failed: {e}"))?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 5000;

             CREATE TABLE IF NOT EXISTS collab_runs (
               id                      TEXT PRIMARY KEY,
               project_id              TEXT NOT NULL,
               objective               TEXT NOT NULL,
               mode                    TEXT NOT NULL CHECK (mode IN ('manager_worker', 'planner_exec', 'research_review', 'parallel_agents', 'pipeline', 'human_in_the_loop')),
               coordinator_instance_id TEXT,
               max_concurrency         INTEGER NOT NULL CHECK (max_concurrency >= 1),
               max_depth               INTEGER NOT NULL CHECK (max_depth >= 0),
               status                  TEXT NOT NULL CHECK (status IN ('active', 'paused', 'completed', 'failed')),
               created_at              INTEGER NOT NULL,
               updated_at              INTEGER NOT NULL
             );

             CREATE TABLE IF NOT EXISTS collab_tasks (
               id                   TEXT PRIMARY KEY,
               run_id               TEXT NOT NULL REFERENCES collab_runs(id) ON DELETE CASCADE,
               parent_task_id       TEXT REFERENCES collab_tasks(id) ON DELETE SET NULL,
               title                TEXT NOT NULL,
               spec_md              TEXT NOT NULL,
               role                 TEXT NOT NULL,
               deps_json            TEXT NOT NULL,
               status               TEXT NOT NULL CHECK (status IN ('pending', 'ready', 'dispatched', 'blocked', 'completed', 'failed')),
               depth                INTEGER NOT NULL CHECK (depth >= 0),
               attempt_no           INTEGER NOT NULL DEFAULT 0,
               assigned_instance_id TEXT,
               worktree_slug        TEXT,
               artifact_summary     TEXT,
               retry_of             TEXT,
               created_at           INTEGER NOT NULL,
               updated_at           INTEGER NOT NULL
             );

             CREATE TABLE IF NOT EXISTS collab_assignments (
               id            TEXT PRIMARY KEY,
               task_id       TEXT NOT NULL REFERENCES collab_tasks(id) ON DELETE CASCADE,
               run_id        TEXT NOT NULL REFERENCES collab_runs(id) ON DELETE CASCADE,
               instance_id   TEXT NOT NULL,
               worktree_path TEXT,
               state         TEXT NOT NULL CHECK (state IN ('active', 'succeeded', 'failed', 'abandoned')),
               attempt_no    INTEGER NOT NULL,
               started_at    INTEGER NOT NULL,
               ended_at      INTEGER
             );

             CREATE TABLE IF NOT EXISTS collab_messages (
               id          TEXT PRIMARY KEY,
               run_id      TEXT NOT NULL REFERENCES collab_runs(id) ON DELETE CASCADE,
               from_actor  TEXT NOT NULL,
               to_target   TEXT NOT NULL,
               kind        TEXT NOT NULL CHECK (kind IN ('dispatch', 'worker_done', 'question', 'handoff', 'broadcast')),
               body        TEXT NOT NULL,
               created_at  INTEGER NOT NULL,
               acked_at    INTEGER
             );

             CREATE TABLE IF NOT EXISTS collab_gates (
               id            TEXT PRIMARY KEY,
               run_id        TEXT NOT NULL REFERENCES collab_runs(id) ON DELETE CASCADE,
               task_id       TEXT NOT NULL REFERENCES collab_tasks(id) ON DELETE CASCADE,
               title         TEXT NOT NULL,
               summary       TEXT NOT NULL,
               risk_level    TEXT NOT NULL CHECK (risk_level IN ('low', 'medium', 'high', 'critical')),
               fence_token   INTEGER NOT NULL,
               status        TEXT NOT NULL CHECK (status IN ('pending', 'approved', 'rejected')),
               decision_note TEXT,
               created_at    INTEGER NOT NULL,
               resolved_at   INTEGER
             );

             CREATE INDEX IF NOT EXISTS idx_collab_tasks_run_status ON collab_tasks(run_id, status);
             CREATE INDEX IF NOT EXISTS idx_collab_assignments_task ON collab_assignments(task_id, state);
             CREATE INDEX IF NOT EXISTS idx_collab_messages_run ON collab_messages(run_id, created_at);
             CREATE INDEX IF NOT EXISTS idx_collab_gates_run_task ON collab_gates(run_id, task_id, status);",
        )
        .map_err(|e| format!("init orchestrator schema failed: {e}"))?;

        Self::ensure_column(&conn, "collab_runs", "use_worktree", "INTEGER NOT NULL DEFAULT 1")?;
        Self::ensure_column(&conn, "collab_runs", "default_runtime", "TEXT NOT NULL DEFAULT 'llm'")?;
        Self::ensure_column(&conn, "collab_runs", "default_provider_id", "TEXT")?;
        Self::ensure_column(&conn, "collab_runs", "default_model", "TEXT")?;
        Self::ensure_column(&conn, "collab_runs", "max_rounds", "INTEGER NOT NULL DEFAULT 12")?;
        Self::ensure_column(&conn, "collab_runs", "rounds_used", "INTEGER NOT NULL DEFAULT 0")?;

        Self::ensure_column(&conn, "collab_tasks", "runtime_id", "TEXT")?;
        Self::ensure_column(&conn, "collab_tasks", "provider_id", "TEXT")?;
        Self::ensure_column(&conn, "collab_tasks", "model", "TEXT")?;
        Self::ensure_column(&conn, "collab_tasks", "requires_gate", "INTEGER NOT NULL DEFAULT 0")?;
        Self::ensure_column(&conn, "collab_tasks", "output_log", "TEXT")?;

        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn ensure_column(conn: &Connection, table: &str, column: &str, ddl: &str) -> Result<(), String> {
        let mut stmt = conn
            .prepare(&format!("PRAGMA table_info({table})"))
            .map_err(|e| e.to_string())?;
        let existing: Vec<String> = stmt
            .query_map([], |r| r.get::<_, String>(1))
            .map_err(|e| e.to_string())?
            .flatten()
            .collect();
        drop(stmt);
        if !existing.iter().any(|c| c == column) {
            conn.execute(&format!("ALTER TABLE {table} ADD COLUMN {column} {ddl}"), [])
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Returns all 6 built-in collaboration mode templates with concrete starter DAGs.
    pub fn list_mode_templates() -> Vec<ModeTemplate> {
        templates::list_mode_templates()
    }

    /// Creates a new collaboration run, inserts its initial task DAG (resolving symbolic
    /// keys to generated task IDs), promotes root tasks with empty `deps` to `"ready"`,
    /// and returns the initial `RunSnapshot`.
    pub fn create_run(
        &self,
        project_id: &str,
        objective: &str,
        mode: CollabMode,
        max_concurrency: u32,
        max_depth: u32,
        initial_tasks: Vec<NewTaskInput>,
    ) -> Result<RunSnapshot, String> {
        self.create_run_with_options(
            project_id,
            objective,
            mode,
            max_concurrency,
            max_depth,
            true,
            "llm",
            None,
            None,
            12,
            initial_tasks,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_run_with_options(
        &self,
        project_id: &str,
        objective: &str,
        mode: CollabMode,
        max_concurrency: u32,
        max_depth: u32,
        use_worktree: bool,
        default_runtime: &str,
        default_provider_id: Option<&str>,
        default_model: Option<&str>,
        max_rounds: u32,
        initial_tasks: Vec<NewTaskInput>,
    ) -> Result<RunSnapshot, String> {
        let now = now_ms();
        let run_id = format!("run_{}", Uuid::new_v4());
        let max_concurrency = max_concurrency.max(1);

        let mut key_to_id: HashMap<String, String> = HashMap::new();
        let mut generated_ids: Vec<String> = Vec::with_capacity(initial_tasks.len());
        for task in &initial_tasks {
            let task_id = format!("task_{}", Uuid::new_v4());
            if let Some(key) = &task.key {
                if key_to_id.insert(key.clone(), task_id.clone()).is_some() {
                    return Err(format!("DUPLICATE_TASK_KEY: {key}"));
                }
            }
            generated_ids.push(task_id);
        }

        let mut resolved_nodes: Vec<(String, Option<String>, Vec<String>)> =
            Vec::with_capacity(initial_tasks.len());
        let mut resolved_deps_per_task: Vec<Vec<String>> = Vec::with_capacity(initial_tasks.len());
        let mut resolved_parents: Vec<Option<String>> = Vec::with_capacity(initial_tasks.len());

        for (idx, task) in initial_tasks.iter().enumerate() {
            let id = generated_ids[idx].clone();
            let parent = task
                .parent_task_id
                .as_ref()
                .map(|p| key_to_id.get(p).cloned().unwrap_or_else(|| p.clone()));
            let deps = dedup_preserve_order(
                task.deps
                    .iter()
                    .map(|d| key_to_id.get(d).cloned().unwrap_or_else(|| d.clone()))
                    .collect(),
            );
            resolved_nodes.push((id, parent.clone(), deps.clone()));
            resolved_parents.push(parent);
            resolved_deps_per_task.push(deps);
        }

        let depths = validate_dag_and_depths(&resolved_nodes, max_depth)?;
        let topo_order = topological_sort(&resolved_nodes);

        let mut conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| format!("begin tx failed: {e}"))?;

        let clean_runtime = if default_runtime.trim().is_empty() {
            "llm"
        } else {
            default_runtime.trim()
        };
        let max_rounds = max_rounds.max(1);
        tx.execute(
            "INSERT INTO collab_runs (id, project_id, objective, mode, coordinator_instance_id, max_concurrency, max_depth, use_worktree, default_runtime, default_provider_id, default_model, max_rounds, rounds_used, status, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, NULL, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 0, 'active', ?12, ?12)",
            params![
                run_id,
                project_id,
                objective,
                mode.as_str(),
                max_concurrency as i64,
                max_depth as i64,
                if use_worktree { 1 } else { 0 },
                clean_runtime,
                default_provider_id,
                default_model,
                max_rounds as i64,
                now as i64
            ],
        )
        .map_err(|e| format!("insert collab_run failed: {e}"))?;

        for idx in topo_order {
            let input = &initial_tasks[idx];
            let task_id = &generated_ids[idx];
            let parent_id = &resolved_parents[idx];
            let deps = &resolved_deps_per_task[idx];
            let depth = depths[task_id];
            let status = if deps.is_empty() { "ready" } else { "pending" };
            let deps_json = serde_json::to_string(deps).map_err(|e| e.to_string())?;

            tx.execute(
                "INSERT INTO collab_tasks (id, run_id, parent_task_id, title, spec_md, role, deps_json, status, depth, attempt_no, assigned_instance_id, worktree_slug, artifact_summary, retry_of, runtime_id, provider_id, model, requires_gate, output_log, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, NULL, NULL, NULL, NULL, ?10, ?11, ?12, ?13, NULL, ?14, ?14)",
                params![
                    task_id,
                    run_id,
                    parent_id,
                    input.title,
                    input.spec_md,
                    input.role,
                    deps_json,
                    status,
                    depth as i64,
                    input.runtime_id,
                    input.provider_id,
                    input.model,
                    if input.requires_gate { 1 } else { 0 },
                    now as i64
                ],
            )
            .map_err(|e| format!("insert initial collab_task failed: {e}"))?;
        }

        let snapshot = Self::load_snapshot_tx(&tx, &run_id)?;
        tx.commit().map_err(|e| format!("commit tx failed: {e}"))?;
        Ok(snapshot)
    }

    /// Adds a task to an existing collaboration run after validating missing dependencies,
    /// 3-color DFS acyclicity (`DAG_CYCLE_DETECTED`), and depth ceiling (`MAX_DEPTH_EXCEEDED`).
    pub fn add_task(
        &self,
        run_id: &str,
        parent_task_id: Option<&str>,
        title: &str,
        spec_md: &str,
        role: &str,
        deps: Vec<String>,
    ) -> Result<(CollabTask, RunSnapshot), String> {
        self.add_task_with_options(
            run_id,
            parent_task_id,
            title,
            spec_md,
            role,
            deps,
            None,
            None,
            None,
            false,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_task_with_options(
        &self,
        run_id: &str,
        parent_task_id: Option<&str>,
        title: &str,
        spec_md: &str,
        role: &str,
        deps: Vec<String>,
        runtime_id: Option<&str>,
        provider_id: Option<&str>,
        model: Option<&str>,
        requires_gate: bool,
    ) -> Result<(CollabTask, RunSnapshot), String> {
        let now = now_ms();
        let mut conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| format!("begin tx failed: {e}"))?;

        let run = Self::load_run_tx(&tx, run_id)?;
        let existing_tasks = Self::load_tasks_tx(&tx, run_id)?;
        let status_by_id: HashMap<&str, &str> = existing_tasks
            .iter()
            .map(|t| (t.id.as_str(), t.status.as_str()))
            .collect();

        if let Some(pid) = parent_task_id {
            if !status_by_id.contains_key(pid) {
                return Err(format!("MISSING_DEPENDENCY: parent task {pid}"));
            }
        }
        let deps = dedup_preserve_order(deps);
        for dep in &deps {
            if !status_by_id.contains_key(dep.as_str()) {
                return Err(format!("MISSING_DEPENDENCY: {dep}"));
            }
        }

        let new_id = format!("task_{}", Uuid::new_v4());
        let mut nodes: Vec<(String, Option<String>, Vec<String>)> = existing_tasks
            .iter()
            .map(|t| (t.id.clone(), t.parent_task_id.clone(), t.deps.clone()))
            .collect();
        nodes.push((
            new_id.clone(),
            parent_task_id.map(str::to_string),
            deps.clone(),
        ));

        let depths = validate_dag_and_depths(&nodes, run.max_depth)?;
        let depth = depths[&new_id];
        let all_deps_completed = deps
            .iter()
            .all(|dep| status_by_id.get(dep.as_str()) == Some(&"completed"));
        let status = if all_deps_completed {
            "ready"
        } else {
            "pending"
        };
        let deps_json = serde_json::to_string(&deps).map_err(|e| e.to_string())?;

        tx.execute(
            "INSERT INTO collab_tasks (id, run_id, parent_task_id, title, spec_md, role, deps_json, status, depth, attempt_no, assigned_instance_id, worktree_slug, artifact_summary, retry_of, runtime_id, provider_id, model, requires_gate, output_log, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, NULL, NULL, NULL, NULL, ?10, ?11, ?12, ?13, NULL, ?14, ?14)",
            params![
                new_id,
                run_id,
                parent_task_id,
                title,
                spec_md,
                role,
                deps_json,
                status,
                depth as i64,
                runtime_id,
                provider_id,
                model,
                if requires_gate { 1 } else { 0 },
                now as i64
            ],
        )
        .map_err(|e| format!("insert collab_task failed: {e}"))?;

        if run.status == "completed" {
            tx.execute(
                "UPDATE collab_runs SET status = 'active', updated_at = ?1 WHERE id = ?2",
                params![now as i64, run_id],
            )
            .map_err(|e| format!("reactivate collab_run failed: {e}"))?;
        } else {
            Self::touch_run_tx(&tx, run_id, now)?;
        }

        let task = Self::load_task_tx(&tx, &new_id)?;
        let snapshot = Self::load_snapshot_tx(&tx, run_id)?;
        tx.commit().map_err(|e| format!("commit tx failed: {e}"))?;
        Ok((task, snapshot))
    }

    /// Updates a task's dependency edges after validating missing dependencies,
    /// DFS acyclicity (`DAG_CYCLE_DETECTED`), and depth ceiling (`MAX_DEPTH_EXCEEDED`).
    pub fn update_task_deps(
        &self,
        task_id: &str,
        new_deps: Vec<String>,
    ) -> Result<RunSnapshot, String> {
        let now = now_ms();
        let mut conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| format!("begin tx failed: {e}"))?;

        let target = Self::load_task_tx(&tx, task_id)?;
        let run = Self::load_run_tx(&tx, &target.run_id)?;
        let tasks = Self::load_tasks_tx(&tx, &target.run_id)?;
        let status_by_id: HashMap<&str, &str> = tasks
            .iter()
            .map(|t| (t.id.as_str(), t.status.as_str()))
            .collect();

        let new_deps = dedup_preserve_order(new_deps);
        for dep in &new_deps {
            if !status_by_id.contains_key(dep.as_str()) {
                return Err(format!("MISSING_DEPENDENCY: {dep}"));
            }
        }

        let nodes: Vec<(String, Option<String>, Vec<String>)> = tasks
            .iter()
            .map(|t| {
                if t.id == task_id {
                    (t.id.clone(), t.parent_task_id.clone(), new_deps.clone())
                } else {
                    (t.id.clone(), t.parent_task_id.clone(), t.deps.clone())
                }
            })
            .collect();

        let depths = validate_dag_and_depths(&nodes, run.max_depth)?;
        let deps_json = serde_json::to_string(&new_deps).map_err(|e| e.to_string())?;
        let all_deps_completed = new_deps
            .iter()
            .all(|dep| status_by_id.get(dep.as_str()) == Some(&"completed"));

        let next_status = if target.status == "pending" || target.status == "ready" {
            if all_deps_completed {
                "ready"
            } else {
                "pending"
            }
        } else {
            target.status.as_str()
        };

        tx.execute(
            "UPDATE collab_tasks SET deps_json = ?1, depth = ?2, status = ?3, updated_at = ?4 WHERE id = ?5",
            params![deps_json, depths[task_id] as i64, next_status, now as i64, task_id],
        )
        .map_err(|e| format!("update task deps failed: {e}"))?;

        for t in &tasks {
            if t.id != task_id {
                if let Some(&d) = depths.get(&t.id) {
                    if d != t.depth {
                        tx.execute(
                            "UPDATE collab_tasks SET depth = ?1, updated_at = ?2 WHERE id = ?3",
                            params![d as i64, now as i64, t.id],
                        )
                        .map_err(|e| format!("update downstream depth failed: {e}"))?;
                    }
                }
            }
        }

        Self::touch_run_tx(&tx, &target.run_id, now)?;
        let snapshot = Self::load_snapshot_tx(&tx, &target.run_id)?;
        tx.commit().map_err(|e| format!("commit tx failed: {e}"))?;
        Ok(snapshot)
    }

    /// Runs 3-color DFS cycle detection over the persisted task graph of `run_id`.
    pub fn detect_cycle(&self, run_id: &str) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        Self::load_run_tx(&conn, run_id)?;
        let tasks = Self::load_tasks_tx(&conn, run_id)?;
        let edges: Vec<(String, Vec<String>)> = tasks
            .into_iter()
            .map(|t| {
                let mut deps = t.deps;
                if let Some(pid) = t.parent_task_id {
                    deps.push(pid);
                }
                (t.id, deps)
            })
            .collect();
        Ok(detect_cycle(&edges))
    }

    /// Lists all collaboration runs ordered from newest to oldest.
    pub fn list_runs(&self) -> Result<Vec<WorkflowRun>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, project_id, objective, mode, coordinator_instance_id, max_concurrency, max_depth, use_worktree, default_runtime, default_provider_id, default_model, max_rounds, rounds_used, status, created_at, updated_at
                 FROM collab_runs
                 ORDER BY created_at DESC, rowid DESC",
            )
            .map_err(|e| format!("prepare list_runs failed: {e}"))?;
        let rows = stmt
            .query_map([], Self::row_to_run)
            .map_err(|e| format!("query list_runs failed: {e}"))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("read list_runs row failed: {e}"))
    }

    /// Updates a run's assigned coordinator instance ID.
    pub fn set_coordinator_instance(
        &self,
        run_id: &str,
        coordinator_instance_id: Option<&str>,
    ) -> Result<WorkflowRun, String> {
        let now = now_ms();
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let updated = conn
            .execute(
                "UPDATE collab_runs SET coordinator_instance_id = ?1, updated_at = ?2 WHERE id = ?3",
                params![coordinator_instance_id, now as i64, run_id],
            )
            .map_err(|e| format!("update coordinator_instance_id failed: {e}"))?;
        if updated == 0 {
            return Err(format!("RUN_NOT_FOUND: {run_id}"));
        }
        Self::load_run_tx(&conn, run_id)
    }

    /// Updates a run's lifecycle status (`"active" | "paused" | "completed" | "failed"`).
    pub fn set_run_status(&self, run_id: &str, status: &str) -> Result<WorkflowRun, String> {
        validate_run_status(status)?;
        let now = now_ms();
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let updated = conn
            .execute(
                "UPDATE collab_runs SET status = ?1, updated_at = ?2 WHERE id = ?3",
                params![status, now as i64, run_id],
            )
            .map_err(|e| format!("update run status failed: {e}"))?;
        if updated == 0 {
            return Err(format!("RUN_NOT_FOUND: {run_id}"));
        }
        Self::load_run_tx(&conn, run_id)
    }

    /// Returns the complete `RunSnapshot` (run, tasks, assignments, messages, gates, convergence).
    pub fn get_snapshot(&self, run_id: &str) -> Result<RunSnapshot, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        Self::load_snapshot_tx(&conn, run_id)
    }

    /// Promotes `"pending"` tasks in `run_id` whose `deps` are all `"completed"` to `"ready"`.
    pub fn recompute_ready_tasks(&self, run_id: &str) -> Result<Vec<CollabTask>, String> {
        let now = now_ms();
        let mut conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| format!("begin tx failed: {e}"))?;
        Self::load_run_tx(&tx, run_id)?;
        let promoted = Self::recompute_ready_tasks_tx(&tx, run_id, now)?;
        tx.commit().map_err(|e| format!("commit tx failed: {e}"))?;
        Ok(promoted)
    }

    /// Computes `ConvergenceStats` for `run_id` and marks `run.status = "completed"`
    /// when `total > 0 && completed == total`.
    pub fn evaluate_convergence(&self, run_id: &str) -> Result<ConvergenceStats, String> {
        let now = now_ms();
        let mut conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| format!("begin tx failed: {e}"))?;
        let stats = Self::evaluate_convergence_tx(&tx, run_id, now)?;
        tx.commit().map_err(|e| format!("commit tx failed: {e}"))?;
        Ok(stats)
    }

    /// Dispatches `"ready"` tasks up to `run.max_concurrency`, creating `CollabAssignment`
    /// records, `"dispatch"` mailbox messages, and `PaperPlaneDescriptor` animations.
    pub fn dispatch_ready_tasks(
        &self,
        run_id: &str,
        available_instance_id: &str,
        worktree_path: Option<&str>,
    ) -> Result<(Vec<CollabTask>, Vec<PaperPlaneDescriptor>, RunSnapshot), String> {
        let now = now_ms();
        let mut conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| format!("begin tx failed: {e}"))?;

        let run = Self::load_run_tx(&tx, run_id)?;
        if run.status != "active" {
            let snapshot = Self::load_snapshot_tx(&tx, run_id)?;
            tx.commit().map_err(|e| format!("commit tx failed: {e}"))?;
            return Ok((Vec::new(), Vec::new(), snapshot));
        }

        let tasks = Self::load_tasks_tx(&tx, run_id)?;
        let active_dispatched = tasks.iter().filter(|t| t.status == "dispatched").count() as u32;
        let available_slots = run.max_concurrency.saturating_sub(active_dispatched) as usize;
        if available_slots == 0 {
            let snapshot = Self::load_snapshot_tx(&tx, run_id)?;
            tx.commit().map_err(|e| format!("commit tx failed: {e}"))?;
            return Ok((Vec::new(), Vec::new(), snapshot));
        }

        let mut ready_tasks: Vec<CollabTask> = tasks
            .into_iter()
            .filter(|t| t.status == "ready")
            .collect();
        ready_tasks.sort_by_key(|t| (t.depth, t.created_at));
        ready_tasks.truncate(available_slots);

        let from_actor = run
            .coordinator_instance_id
            .clone()
            .unwrap_or_else(|| "coordinator".to_string());
        let derived_slug = worktree_path.and_then(derive_worktree_slug);

        let mut dispatched = Vec::with_capacity(ready_tasks.len());
        let mut planes = Vec::with_capacity(ready_tasks.len());

        for task in ready_tasks {
            let new_attempt = task.attempt_no + 1;
            let worktree_slug = derived_slug.clone().or_else(|| task.worktree_slug.clone());

            tx.execute(
                "UPDATE collab_tasks
                 SET status = 'dispatched',
                     assigned_instance_id = ?1,
                     worktree_slug = ?2,
                     attempt_no = ?3,
                     updated_at = ?4
                 WHERE id = ?5",
                params![
                    available_instance_id,
                    worktree_slug,
                    new_attempt as i64,
                    now as i64,
                    task.id
                ],
            )
            .map_err(|e| format!("dispatch update collab_task failed: {e}"))?;

            let assignment_id = format!("asgn_{}", Uuid::new_v4());
            tx.execute(
                "INSERT INTO collab_assignments (id, task_id, run_id, instance_id, worktree_path, state, attempt_no, started_at, ended_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, 'active', ?6, ?7, NULL)",
                params![
                    assignment_id,
                    task.id,
                    run_id,
                    available_instance_id,
                    worktree_path,
                    new_attempt as i64,
                    now as i64
                ],
            )
            .map_err(|e| format!("insert collab_assignment failed: {e}"))?;

            let msg_id = format!("msg_{}", Uuid::new_v4());
            let body = format!(
                "Dispatching task '{}' ({}) [role={}] to instance {}",
                task.title, task.id, task.role, available_instance_id
            );
            tx.execute(
                "INSERT INTO collab_messages (id, run_id, from_actor, to_target, kind, body, created_at, acked_at)
                 VALUES (?1, ?2, ?3, ?4, 'dispatch', ?5, ?6, NULL)",
                params![msg_id, run_id, from_actor, available_instance_id, body, now as i64],
            )
            .map_err(|e| format!("insert dispatch message failed: {e}"))?;

            planes.push(PaperPlaneDescriptor {
                from_actor: from_actor.clone(),
                to_role: task.role.clone(),
                summary: format!("{} -> {}", task.title, available_instance_id),
            });
            dispatched.push(Self::load_task_tx(&tx, &task.id)?);
        }

        if !dispatched.is_empty() {
            Self::touch_run_tx(&tx, run_id, now)?;
        }

        let snapshot = Self::load_snapshot_tx(&tx, run_id)?;
        tx.commit().map_err(|e| format!("commit tx failed: {e}"))?;
        Ok((dispatched, planes, snapshot))
    }

    /// Marks a task `"completed"`, closes its active assignment as `"succeeded"`,
    /// posts a `"worker_done"` message to `"coordinator"`, promotes unblocked downstream
    /// tasks to `"ready"`, and evaluates run convergence.
    pub fn complete_task(
        &self,
        task_id: &str,
        artifact_summary: Option<&str>,
    ) -> Result<RunSnapshot, String> {
        let now = now_ms();
        let mut conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| format!("begin tx failed: {e}"))?;

        let task = Self::load_task_tx(&tx, task_id)?;
        if task.status != "dispatched" && task.status != "ready" {
            return Err(format!("TASK_NOT_COMPLETABLE: status is {}", task.status));
        }

        let pending_gates: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM collab_gates WHERE task_id = ?1 AND status = 'pending'",
                [task_id],
                |row| row.get(0),
            )
            .map_err(|e| format!("check pending gates failed: {e}"))?;
        if pending_gates > 0 {
            return Err(format!("TASK_BLOCKED_BY_GATE: {task_id}"));
        }

        tx.execute(
            "UPDATE collab_tasks SET status = 'completed', artifact_summary = ?1, updated_at = ?2 WHERE id = ?3",
            params![artifact_summary, now as i64, task_id],
        )
        .map_err(|e| format!("complete collab_task failed: {e}"))?;

        tx.execute(
            "UPDATE collab_assignments SET state = 'succeeded', ended_at = ?1 WHERE task_id = ?2 AND state = 'active'",
            params![now as i64, task_id],
        )
        .map_err(|e| format!("update assignment succeeded failed: {e}"))?;

        let from_actor = task
            .assigned_instance_id
            .clone()
            .unwrap_or_else(|| task.role.clone());
        let msg_id = format!("msg_{}", Uuid::new_v4());
        let body = match artifact_summary {
            Some(summary) if !summary.is_empty() => {
                format!("Task '{}' ({}) completed: {}", task.title, task.id, summary)
            }
            _ => format!("Task '{}' ({}) completed", task.title, task.id),
        };
        tx.execute(
            "INSERT INTO collab_messages (id, run_id, from_actor, to_target, kind, body, created_at, acked_at)
             VALUES (?1, ?2, ?3, 'coordinator', 'worker_done', ?4, ?5, NULL)",
            params![msg_id, task.run_id, from_actor, body, now as i64],
        )
        .map_err(|e| format!("insert worker_done message failed: {e}"))?;

        Self::recompute_ready_tasks_tx(&tx, &task.run_id, now)?;
        Self::evaluate_convergence_tx(&tx, &task.run_id, now)?;
        Self::touch_run_tx(&tx, &task.run_id, now)?;

        let snapshot = Self::load_snapshot_tx(&tx, &task.run_id)?;
        tx.commit().map_err(|e| format!("commit tx failed: {e}"))?;
        Ok(snapshot)
    }

    /// Marks a task `"failed"` with `reason` and closes any active assignment as `"failed"`.
    pub fn fail_task(&self, task_id: &str, reason: &str) -> Result<RunSnapshot, String> {
        let now = now_ms();
        let mut conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| format!("begin tx failed: {e}"))?;

        let task = Self::load_task_tx(&tx, task_id)?;
        if task.status == "completed" {
            return Err("TASK_ALREADY_COMPLETED".to_string());
        }

        tx.execute(
            "UPDATE collab_tasks SET status = 'failed', artifact_summary = ?1, updated_at = ?2 WHERE id = ?3",
            params![reason, now as i64, task_id],
        )
        .map_err(|e| format!("fail collab_task failed: {e}"))?;

        tx.execute(
            "UPDATE collab_assignments SET state = 'failed', ended_at = ?1 WHERE task_id = ?2 AND state = 'active'",
            params![now as i64, task_id],
        )
        .map_err(|e| format!("update assignment failed state failed: {e}"))?;

        Self::touch_run_tx(&tx, &task.run_id, now)?;
        let snapshot = Self::load_snapshot_tx(&tx, &task.run_id)?;
        tx.commit().map_err(|e| format!("commit tx failed: {e}"))?;
        Ok(snapshot)
    }

    /// Resets a failed (or blocked) task back to `"ready"`, records `retry_of`,
    /// clears stale pending gate blocks, abandons leftover active assignments,
    /// increments `attempt_no`, and returns the updated `RunSnapshot`.
    pub fn retry_task(&self, task_id: &str) -> Result<RunSnapshot, String> {
        let now = now_ms();
        let mut conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| format!("begin tx failed: {e}"))?;

        let task = Self::load_task_tx(&tx, task_id)?;
        if task.status != "failed" && task.status != "blocked" {
            return Err(format!("TASK_NOT_RETRYABLE: status is {}", task.status));
        }

        let prev_ref = format!("{}:attempt-{}", task.id, task.attempt_no);
        let next_attempt = task.attempt_no + 1;

        let all_tasks = Self::load_tasks_tx(&tx, &task.run_id)?;
        let status_by_id: HashMap<&str, &str> = all_tasks
            .iter()
            .map(|t| (t.id.as_str(), t.status.as_str()))
            .collect();
        let all_deps_completed = task
            .deps
            .iter()
            .all(|dep| status_by_id.get(dep.as_str()) == Some(&"completed"));
        let next_status = if all_deps_completed {
            "ready"
        } else {
            "pending"
        };

        tx.execute(
            "UPDATE collab_gates
             SET status = 'rejected',
                 decision_note = COALESCE(decision_note, 'cleared on task retry'),
                 resolved_at = ?1
             WHERE task_id = ?2 AND status = 'pending'",
            params![now as i64, task_id],
        )
        .map_err(|e| format!("clear stale gate failed: {e}"))?;

        tx.execute(
            "UPDATE collab_assignments SET state = 'abandoned', ended_at = ?1 WHERE task_id = ?2 AND state = 'active'",
            params![now as i64, task_id],
        )
        .map_err(|e| format!("abandon active assignments failed: {e}"))?;

        tx.execute(
            "UPDATE collab_tasks
             SET status = ?1,
                 retry_of = ?2,
                 attempt_no = ?3,
                 assigned_instance_id = NULL,
                 artifact_summary = NULL,
                 updated_at = ?4
             WHERE id = ?5",
            params![next_status, prev_ref, next_attempt as i64, now as i64, task_id],
        )
        .map_err(|e| format!("retry collab_task failed: {e}"))?;

        let run = Self::load_run_tx(&tx, &task.run_id)?;
        if run.status == "failed" || run.status == "completed" {
            tx.execute(
                "UPDATE collab_runs SET status = 'active', updated_at = ?1 WHERE id = ?2",
                params![now as i64, task.run_id],
            )
            .map_err(|e| format!("reactivate run on retry failed: {e}"))?;
        } else {
            Self::touch_run_tx(&tx, &task.run_id, now)?;
        }

        let snapshot = Self::load_snapshot_tx(&tx, &task.run_id)?;
        tx.commit().map_err(|e| format!("commit tx failed: {e}"))?;
        Ok(snapshot)
    }

    /// Posts a durable `CollabMessage` into the run's mailbox and returns `(CollabMessage, RunSnapshot)`.
    pub fn post_message(
        &self,
        run_id: &str,
        from_actor: &str,
        to_target: &str,
        kind: &str,
        body: &str,
    ) -> Result<(CollabMessage, RunSnapshot), String> {
        validate_message_kind(kind)?;
        let now = now_ms();
        let mut conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| format!("begin tx failed: {e}"))?;

        Self::load_run_tx(&tx, run_id)?;
        let msg_id = format!("msg_{}", Uuid::new_v4());
        tx.execute(
            "INSERT INTO collab_messages (id, run_id, from_actor, to_target, kind, body, created_at, acked_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL)",
            params![msg_id, run_id, from_actor, to_target, kind, body, now as i64],
        )
        .map_err(|e| format!("insert collab_message failed: {e}"))?;

        Self::touch_run_tx(&tx, run_id, now)?;
        let message = Self::load_message_tx(&tx, &msg_id)?;
        let snapshot = Self::load_snapshot_tx(&tx, run_id)?;
        tx.commit().map_err(|e| format!("commit tx failed: {e}"))?;
        Ok((message, snapshot))
    }

    /// Marks a mailbox message as acknowledged.
    pub fn ack_message(&self, message_id: &str) -> Result<CollabMessage, String> {
        let now = now_ms();
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let updated = conn
            .execute(
                "UPDATE collab_messages SET acked_at = COALESCE(acked_at, ?1) WHERE id = ?2",
                params![now as i64, message_id],
            )
            .map_err(|e| format!("ack message failed: {e}"))?;
        if updated == 0 {
            return Err(format!("MESSAGE_NOT_FOUND: {message_id}"));
        }
        Self::load_message_tx(&conn, message_id)
    }

    /// Opens a pending `DecisionGate` for `task_id` and transitions the task to `"blocked"`.
    pub fn open_decision_gate(
        &self,
        run_id: &str,
        task_id: &str,
        title: &str,
        summary: &str,
        risk_level: &str,
        fence_token: u64,
    ) -> Result<(DecisionGate, RunSnapshot), String> {
        validate_risk_level(risk_level)?;
        let now = now_ms();
        let mut conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| format!("begin tx failed: {e}"))?;

        Self::load_run_tx(&tx, run_id)?;
        let task = Self::load_task_tx(&tx, task_id)?;
        if task.run_id != run_id {
            return Err(format!(
                "TASK_RUN_MISMATCH: task {task_id} belongs to {}",
                task.run_id
            ));
        }

        let gate_id = format!("gate_{}", Uuid::new_v4());
        tx.execute(
            "INSERT INTO collab_gates (id, run_id, task_id, title, summary, risk_level, fence_token, status, decision_note, created_at, resolved_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'pending', NULL, ?8, NULL)",
            params![
                gate_id,
                run_id,
                task_id,
                title,
                summary,
                risk_level,
                fence_token as i64,
                now as i64
            ],
        )
        .map_err(|e| format!("insert collab_gate failed: {e}"))?;

        tx.execute(
            "UPDATE collab_tasks SET status = 'blocked', updated_at = ?1 WHERE id = ?2",
            params![now as i64, task_id],
        )
        .map_err(|e| format!("block task for gate failed: {e}"))?;

        Self::touch_run_tx(&tx, run_id, now)?;
        let gate = Self::load_gate_tx(&tx, &gate_id)?;
        let snapshot = Self::load_snapshot_tx(&tx, run_id)?;
        tx.commit().map_err(|e| format!("commit tx failed: {e}"))?;
        Ok((gate, snapshot))
    }

    /// Atomically resolves a pending `DecisionGate`, enforcing `gate.fence_token == fence_token`
    /// (returning an error starting with `"409 FENCE_CONFLICT"` on mismatch or already-resolved gates).
    pub fn resolve_decision_gate(
        &self,
        gate_id: &str,
        fence_token: u64,
        approved: bool,
        note: Option<&str>,
    ) -> Result<(DecisionGate, RunSnapshot), String> {
        let now = now_ms();
        let mut conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| format!("begin tx failed: {e}"))?;

        let gate = Self::load_gate_tx(&tx, gate_id)?;
        if gate.status != "pending" {
            return Err(format!(
                "409 FENCE_CONFLICT: gate {gate_id} already resolved with status {}",
                gate.status
            ));
        }
        if gate.fence_token != fence_token {
            return Err(format!(
                "409 FENCE_CONFLICT: expected fenceToken {}, got {fence_token}",
                gate.fence_token
            ));
        }

        let new_gate_status = if approved { "approved" } else { "rejected" };
        let updated = tx
            .execute(
                "UPDATE collab_gates
                 SET status = ?1, decision_note = ?2, resolved_at = ?3
                 WHERE id = ?4 AND status = 'pending' AND fence_token = ?5",
                params![
                    new_gate_status,
                    note,
                    now as i64,
                    gate_id,
                    fence_token as i64
                ],
            )
            .map_err(|e| format!("update collab_gate failed: {e}"))?;
        if updated == 0 {
            return Err(format!(
                "409 FENCE_CONFLICT: concurrent resolution on gate {gate_id}"
            ));
        }

        let task = Self::load_task_tx(&tx, &gate.task_id)?;
        if approved {
            let remaining_pending: i64 = tx
                .query_row(
                    "SELECT COUNT(*) FROM collab_gates WHERE task_id = ?1 AND status = 'pending'",
                    [&gate.task_id],
                    |row| row.get(0),
                )
                .map_err(|e| format!("check remaining gates failed: {e}"))?;
            if remaining_pending == 0 {
                let target_status = if task.assigned_instance_id.is_some() {
                    "dispatched"
                } else {
                    let all_tasks = Self::load_tasks_tx(&tx, &gate.run_id)?;
                    let status_by_id: HashMap<&str, &str> = all_tasks
                        .iter()
                        .map(|t| (t.id.as_str(), t.status.as_str()))
                        .collect();
                    let deps_done = task
                        .deps
                        .iter()
                        .all(|d| status_by_id.get(d.as_str()) == Some(&"completed"));
                    if deps_done {
                        "ready"
                    } else {
                        "pending"
                    }
                };
                tx.execute(
                    "UPDATE collab_tasks SET status = ?1, updated_at = ?2 WHERE id = ?3",
                    params![target_status, now as i64, gate.task_id],
                )
                .map_err(|e| format!("unblock approved task failed: {e}"))?;
            }
        } else {
            let failure_summary = note.map(str::to_string).or(task.artifact_summary.clone());
            tx.execute(
                "UPDATE collab_tasks SET status = 'failed', artifact_summary = ?1, updated_at = ?2 WHERE id = ?3",
                params![failure_summary, now as i64, gate.task_id],
            )
            .map_err(|e| format!("fail rejected gate task failed: {e}"))?;

            tx.execute(
                "UPDATE collab_assignments SET state = 'failed', ended_at = ?1 WHERE task_id = ?2 AND state = 'active'",
                params![now as i64, gate.task_id],
            )
            .map_err(|e| format!("fail active assignment on gate rejection failed: {e}"))?;
        }

        Self::recompute_ready_tasks_tx(&tx, &gate.run_id, now)?;
        Self::evaluate_convergence_tx(&tx, &gate.run_id, now)?;
        Self::touch_run_tx(&tx, &gate.run_id, now)?;

        let updated_gate = Self::load_gate_tx(&tx, gate_id)?;
        let snapshot = Self::load_snapshot_tx(&tx, &gate.run_id)?;
        tx.commit().map_err(|e| format!("commit tx failed: {e}"))?;
        Ok((updated_gate, snapshot))
    }

    // ---- Internal transactional helpers ----

    fn recompute_ready_tasks_tx(
        conn: &Connection,
        run_id: &str,
        now: u64,
    ) -> Result<Vec<CollabTask>, String> {
        let tasks = Self::load_tasks_tx(conn, run_id)?;
        let status_by_id: HashMap<&str, &str> = tasks
            .iter()
            .map(|t| (t.id.as_str(), t.status.as_str()))
            .collect();

        let mut promoted = Vec::new();
        for task in &tasks {
            if task.status != "pending" {
                continue;
            }
            let ready = task
                .deps
                .iter()
                .all(|dep| status_by_id.get(dep.as_str()) == Some(&"completed"));
            if ready {
                conn.execute(
                    "UPDATE collab_tasks SET status = 'ready', updated_at = ?1 WHERE id = ?2 AND status = 'pending'",
                    params![now as i64, task.id],
                )
                .map_err(|e| format!("promote task to ready failed: {e}"))?;
                promoted.push(Self::load_task_tx(conn, &task.id)?);
            }
        }
        Ok(promoted)
    }

    fn evaluate_convergence_tx(
        conn: &Connection,
        run_id: &str,
        now: u64,
    ) -> Result<ConvergenceStats, String> {
        let run = Self::load_run_tx(conn, run_id)?;
        let tasks = Self::load_tasks_tx(conn, run_id)?;
        let stats = compute_convergence(&tasks);
        if stats.converged && run.status != "completed" {
            conn.execute(
                "UPDATE collab_runs SET status = 'completed', updated_at = ?1 WHERE id = ?2",
                params![now as i64, run_id],
            )
            .map_err(|e| format!("mark run completed failed: {e}"))?;
        }
        Ok(stats)
    }

    fn touch_run_tx(conn: &Connection, run_id: &str, now: u64) -> Result<(), String> {
        conn.execute(
            "UPDATE collab_runs SET updated_at = ?1 WHERE id = ?2",
            params![now as i64, run_id],
        )
        .map_err(|e| format!("touch run updated_at failed: {e}"))?;
        Ok(())
    }

    pub fn increment_run_rounds(&self, run_id: &str) -> Result<u32, String> {
        let now = now_ms();
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.execute(
            "UPDATE collab_runs SET rounds_used = rounds_used + 1, updated_at = ?1 WHERE id = ?2",
            params![now as i64, run_id],
        )
        .map_err(|e| format!("increment rounds_used failed: {e}"))?;
        let used: i64 = conn
            .query_row(
                "SELECT rounds_used FROM collab_runs WHERE id = ?1",
                [run_id],
                |r| r.get(0),
            )
            .map_err(|e| format!("query rounds_used failed: {e}"))?;
        Ok(used.max(0) as u32)
    }

    pub fn claim_ready_tasks(&self, run_id: &str) -> Result<Vec<CollabTask>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let run = Self::load_run_tx(&conn, run_id)?;
        if run.status != "active" {
            return Ok(Vec::new());
        }
        let tasks = Self::load_tasks_tx(&conn, run_id)?;
        let active_dispatched = tasks.iter().filter(|t| t.status == "dispatched").count() as u32;
        let available_slots = run.max_concurrency.saturating_sub(active_dispatched) as usize;
        if available_slots == 0 {
            return Ok(Vec::new());
        }
        let mut ready: Vec<CollabTask> = tasks.into_iter().filter(|t| t.status == "ready").collect();
        ready.sort_by_key(|t| (t.depth, t.created_at));
        ready.truncate(available_slots);
        Ok(ready)
    }

    pub fn mark_task_dispatched(
        &self,
        task_id: &str,
        instance_id: &str,
        worktree_path: Option<&str>,
    ) -> Result<(CollabTask, PaperPlaneDescriptor, RunSnapshot), String> {
        let now = now_ms();
        let mut conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| format!("begin tx failed: {e}"))?;
        let task = Self::load_task_tx(&tx, task_id)?;
        if task.status != "ready" {
            return Err(format!("TASK_NOT_READY: status is {}", task.status));
        }
        let run = Self::load_run_tx(&tx, &task.run_id)?;
        let new_attempt = task.attempt_no + 1;
        let worktree_slug = worktree_path
            .and_then(derive_worktree_slug)
            .or_else(|| task.worktree_slug.clone());

        tx.execute(
            "UPDATE collab_tasks
             SET status = 'dispatched',
                 assigned_instance_id = ?1,
                 worktree_slug = ?2,
                 attempt_no = ?3,
                 updated_at = ?4
             WHERE id = ?5",
            params![
                instance_id,
                worktree_slug,
                new_attempt as i64,
                now as i64,
                task_id
            ],
        )
        .map_err(|e| format!("mark_task_dispatched update failed: {e}"))?;

        let assignment_id = format!("asgn_{}", Uuid::new_v4());
        tx.execute(
            "INSERT INTO collab_assignments (id, task_id, run_id, instance_id, worktree_path, state, attempt_no, started_at, ended_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 'active', ?6, ?7, NULL)",
            params![
                assignment_id,
                task.id,
                task.run_id,
                instance_id,
                worktree_path,
                new_attempt as i64,
                now as i64
            ],
        )
        .map_err(|e| format!("insert collab_assignment failed: {e}"))?;

        let from_actor = run
            .coordinator_instance_id
            .clone()
            .unwrap_or_else(|| "pip".to_string());
        let msg_id = format!("msg_{}", Uuid::new_v4());
        let body = format!(
            "Dispatching task '{}' ({}) [role={}] to {}",
            task.title, task.id, task.role, instance_id
        );
        tx.execute(
            "INSERT INTO collab_messages (id, run_id, from_actor, to_target, kind, body, created_at, acked_at)
             VALUES (?1, ?2, ?3, ?4, 'dispatch', ?5, ?6, NULL)",
            params![msg_id, task.run_id, from_actor, instance_id, body, now as i64],
        )
        .map_err(|e| format!("insert dispatch message failed: {e}"))?;

        Self::touch_run_tx(&tx, &task.run_id, now)?;
        let updated_task = Self::load_task_tx(&tx, task_id)?;
        let snapshot = Self::load_snapshot_tx(&tx, &task.run_id)?;
        tx.commit().map_err(|e| format!("commit tx failed: {e}"))?;

        let plane = PaperPlaneDescriptor {
            from_actor,
            to_role: task.role,
            summary: format!("{} -> {}", updated_task.title, instance_id),
        };
        Ok((updated_task, plane, snapshot))
    }

    pub fn get_upstream_artifacts(
        &self,
        run_id: &str,
        dep_ids: &[String],
    ) -> Result<Vec<(String, String, String)>, String> {
        if dep_ids.is_empty() {
            return Ok(Vec::new());
        }
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let tasks = Self::load_tasks_tx(&conn, run_id)?;
        let mut out = Vec::new();
        for t in tasks {
            if dep_ids.contains(&t.id) {
                if let Some(summary) = t.artifact_summary.filter(|s| !s.trim().is_empty()) {
                    out.push((t.id, t.title, summary));
                }
            }
        }
        Ok(out)
    }

    pub fn update_task_runtime(
        &self,
        task_id: &str,
        runtime_id: Option<&str>,
        provider_id: Option<&str>,
        model: Option<&str>,
    ) -> Result<CollabTask, String> {
        let now = now_ms();
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.execute(
            "UPDATE collab_tasks
             SET runtime_id = COALESCE(?1, runtime_id),
                 provider_id = COALESCE(?2, provider_id),
                 model = COALESCE(?3, model),
                 updated_at = ?4
             WHERE id = ?5",
            params![runtime_id, provider_id, model, now as i64, task_id],
        )
        .map_err(|e| format!("update task runtime failed: {e}"))?;
        Self::load_task_tx(&conn, task_id)
    }

    pub fn set_task_output_log(&self, task_id: &str, log: &str) -> Result<(), String> {
        let now = now_ms();
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.execute(
            "UPDATE collab_tasks SET output_log = ?1, updated_at = ?2 WHERE id = ?3",
            params![log, now as i64, task_id],
        )
        .map_err(|e| format!("set task output_log failed: {e}"))?;
        Ok(())
    }

    pub fn find_gate_by_id(&self, gate_id: &str) -> Result<Option<DecisionGate>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.query_row(
            "SELECT id, run_id, task_id, title, summary, risk_level, fence_token, status, decision_note, created_at, resolved_at
             FROM collab_gates WHERE id = ?1",
            [gate_id],
            Self::row_to_gate,
        )
        .optional()
        .map_err(|e| format!("query gate failed: {e}"))
    }

    fn load_run_tx(conn: &Connection, run_id: &str) -> Result<WorkflowRun, String> {
        conn.query_row(
            "SELECT id, project_id, objective, mode, coordinator_instance_id, max_concurrency, max_depth, use_worktree, default_runtime, default_provider_id, default_model, max_rounds, rounds_used, status, created_at, updated_at
             FROM collab_runs WHERE id = ?1",
            [run_id],
            Self::row_to_run,
        )
        .optional()
        .map_err(|e| format!("query collab_run failed: {e}"))?
        .ok_or_else(|| format!("RUN_NOT_FOUND: {run_id}"))
    }

    fn load_task_tx(conn: &Connection, task_id: &str) -> Result<CollabTask, String> {
        conn.query_row(
            "SELECT id, run_id, parent_task_id, title, spec_md, role, deps_json, status, depth, attempt_no, assigned_instance_id, worktree_slug, artifact_summary, retry_of, runtime_id, provider_id, model, requires_gate, output_log, created_at, updated_at
             FROM collab_tasks WHERE id = ?1",
            [task_id],
            Self::row_to_task,
        )
        .optional()
        .map_err(|e| format!("query collab_task failed: {e}"))?
        .ok_or_else(|| format!("TASK_NOT_FOUND: {task_id}"))
    }

    fn load_tasks_tx(conn: &Connection, run_id: &str) -> Result<Vec<CollabTask>, String> {
        let mut stmt = conn
            .prepare(
                "SELECT id, run_id, parent_task_id, title, spec_md, role, deps_json, status, depth, attempt_no, assigned_instance_id, worktree_slug, artifact_summary, retry_of, runtime_id, provider_id, model, requires_gate, output_log, created_at, updated_at
                 FROM collab_tasks WHERE run_id = ?1 ORDER BY created_at ASC, rowid ASC",
            )
            .map_err(|e| format!("prepare load_tasks failed: {e}"))?;
        let rows = stmt
            .query_map([run_id], Self::row_to_task)
            .map_err(|e| format!("query load_tasks failed: {e}"))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("read task row failed: {e}"))
    }

    fn load_assignments_tx(
        conn: &Connection,
        run_id: &str,
    ) -> Result<Vec<CollabAssignment>, String> {
        let mut stmt = conn
            .prepare(
                "SELECT id, task_id, run_id, instance_id, worktree_path, state, attempt_no, started_at, ended_at
                 FROM collab_assignments WHERE run_id = ?1 ORDER BY started_at ASC, rowid ASC",
            )
            .map_err(|e| format!("prepare load_assignments failed: {e}"))?;
        let rows = stmt
            .query_map([run_id], Self::row_to_assignment)
            .map_err(|e| format!("query load_assignments failed: {e}"))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("read assignment row failed: {e}"))
    }

    fn load_message_tx(conn: &Connection, message_id: &str) -> Result<CollabMessage, String> {
        conn.query_row(
            "SELECT id, run_id, from_actor, to_target, kind, body, created_at, acked_at
             FROM collab_messages WHERE id = ?1",
            [message_id],
            Self::row_to_message,
        )
        .optional()
        .map_err(|e| format!("query collab_message failed: {e}"))?
        .ok_or_else(|| format!("MESSAGE_NOT_FOUND: {message_id}"))
    }

    fn load_messages_tx(conn: &Connection, run_id: &str) -> Result<Vec<CollabMessage>, String> {
        let mut stmt = conn
            .prepare(
                "SELECT id, run_id, from_actor, to_target, kind, body, created_at, acked_at
                 FROM collab_messages WHERE run_id = ?1 ORDER BY created_at ASC, rowid ASC",
            )
            .map_err(|e| format!("prepare load_messages failed: {e}"))?;
        let rows = stmt
            .query_map([run_id], Self::row_to_message)
            .map_err(|e| format!("query load_messages failed: {e}"))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("read message row failed: {e}"))
    }

    fn load_gate_tx(conn: &Connection, gate_id: &str) -> Result<DecisionGate, String> {
        conn.query_row(
            "SELECT id, run_id, task_id, title, summary, risk_level, fence_token, status, decision_note, created_at, resolved_at
             FROM collab_gates WHERE id = ?1",
            [gate_id],
            Self::row_to_gate,
        )
        .optional()
        .map_err(|e| format!("query collab_gate failed: {e}"))?
        .ok_or_else(|| format!("GATE_NOT_FOUND: {gate_id}"))
    }

    fn load_gates_tx(conn: &Connection, run_id: &str) -> Result<Vec<DecisionGate>, String> {
        let mut stmt = conn
            .prepare(
                "SELECT id, run_id, task_id, title, summary, risk_level, fence_token, status, decision_note, created_at, resolved_at
                 FROM collab_gates WHERE run_id = ?1 ORDER BY created_at ASC, rowid ASC",
            )
            .map_err(|e| format!("prepare load_gates failed: {e}"))?;
        let rows = stmt
            .query_map([run_id], Self::row_to_gate)
            .map_err(|e| format!("query load_gates failed: {e}"))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("read gate row failed: {e}"))
    }

    fn load_snapshot_tx(conn: &Connection, run_id: &str) -> Result<RunSnapshot, String> {
        let run = Self::load_run_tx(conn, run_id)?;
        let tasks = Self::load_tasks_tx(conn, run_id)?;
        let assignments = Self::load_assignments_tx(conn, run_id)?;
        let messages = Self::load_messages_tx(conn, run_id)?;
        let gates = Self::load_gates_tx(conn, run_id)?;
        let convergence = compute_convergence(&tasks);
        Ok(RunSnapshot {
            run,
            tasks,
            assignments,
            messages,
            gates,
            convergence,
        })
    }

    fn row_to_run(row: &Row<'_>) -> rusqlite::Result<WorkflowRun> {
        let mode_str: String = row.get(3)?;
        let mode = CollabMode::from_str(&mode_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(
                3,
                rusqlite::types::Type::Text,
                Box::new(std::io::Error::new(std::io::ErrorKind::InvalidData, e)),
            )
        })?;
        Ok(WorkflowRun {
            id: row.get(0)?,
            project_id: row.get(1)?,
            objective: row.get(2)?,
            mode,
            coordinator_instance_id: row.get(4)?,
            max_concurrency: row.get::<_, i64>(5)? as u32,
            max_depth: row.get::<_, i64>(6)? as u32,
            use_worktree: row.get::<_, i64>(7).unwrap_or(1) != 0,
            default_runtime: row
                .get::<_, Option<String>>(8)?
                .unwrap_or_else(|| "llm".to_string()),
            default_provider_id: row.get(9)?,
            default_model: row.get(10)?,
            max_rounds: row.get::<_, i64>(11).unwrap_or(12).max(1) as u32,
            rounds_used: row.get::<_, i64>(12).unwrap_or(0).max(0) as u32,
            status: row.get(13)?,
            created_at: row.get::<_, i64>(14)? as u64,
            updated_at: row.get::<_, i64>(15)? as u64,
        })
    }

    fn row_to_task(row: &Row<'_>) -> rusqlite::Result<CollabTask> {
        let deps_json: String = row.get(6)?;
        let deps: Vec<String> = serde_json::from_str(&deps_json).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(6, rusqlite::types::Type::Text, Box::new(e))
        })?;
        Ok(CollabTask {
            id: row.get(0)?,
            run_id: row.get(1)?,
            parent_task_id: row.get(2)?,
            title: row.get(3)?,
            spec_md: row.get(4)?,
            role: row.get(5)?,
            deps,
            status: row.get(7)?,
            depth: row.get::<_, i64>(8)? as u32,
            attempt_no: row.get::<_, i64>(9)? as u32,
            assigned_instance_id: row.get(10)?,
            worktree_slug: row.get(11)?,
            artifact_summary: row.get(12)?,
            retry_of: row.get(13)?,
            runtime_id: row.get(14)?,
            provider_id: row.get(15)?,
            model: row.get(16)?,
            requires_gate: row.get::<_, i64>(17).unwrap_or(0) != 0,
            output_log: row.get(18)?,
            created_at: row.get::<_, i64>(19)? as u64,
            updated_at: row.get::<_, i64>(20)? as u64,
        })
    }

    fn row_to_assignment(row: &Row<'_>) -> rusqlite::Result<CollabAssignment> {
        Ok(CollabAssignment {
            id: row.get(0)?,
            task_id: row.get(1)?,
            run_id: row.get(2)?,
            instance_id: row.get(3)?,
            worktree_path: row.get(4)?,
            state: row.get(5)?,
            attempt_no: row.get::<_, i64>(6)? as u32,
            started_at: row.get::<_, i64>(7)? as u64,
            ended_at: row.get::<_, Option<i64>>(8)?.map(|v| v as u64),
        })
    }

    fn row_to_message(row: &Row<'_>) -> rusqlite::Result<CollabMessage> {
        Ok(CollabMessage {
            id: row.get(0)?,
            run_id: row.get(1)?,
            from_actor: row.get(2)?,
            to_target: row.get(3)?,
            kind: row.get(4)?,
            body: row.get(5)?,
            created_at: row.get::<_, i64>(6)? as u64,
            acked_at: row.get::<_, Option<i64>>(7)?.map(|v| v as u64),
        })
    }

    fn row_to_gate(row: &Row<'_>) -> rusqlite::Result<DecisionGate> {
        Ok(DecisionGate {
            id: row.get(0)?,
            run_id: row.get(1)?,
            task_id: row.get(2)?,
            title: row.get(3)?,
            summary: row.get(4)?,
            risk_level: row.get(5)?,
            fence_token: row.get::<_, i64>(6)? as u64,
            status: row.get(7)?,
            decision_note: row.get(8)?,
            created_at: row.get::<_, i64>(9)? as u64,
            resolved_at: row.get::<_, Option<i64>>(10)?.map(|v| v as u64),
        })
    }
}

fn compute_convergence(tasks: &[CollabTask]) -> ConvergenceStats {
    let mut stats = ConvergenceStats {
        total: tasks.len() as u32,
        pending: 0,
        ready: 0,
        dispatched: 0,
        blocked: 0,
        completed: 0,
        failed: 0,
        converged: false,
    };
    for task in tasks {
        match task.status.as_str() {
            "pending" => stats.pending += 1,
            "ready" => stats.ready += 1,
            "dispatched" => stats.dispatched += 1,
            "blocked" => stats.blocked += 1,
            "completed" => stats.completed += 1,
            "failed" => stats.failed += 1,
            _ => {}
        }
    }
    stats.converged = stats.total > 0 && stats.completed == stats.total;
    stats
}

fn dedup_preserve_order(items: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        if seen.insert(item.clone()) {
            out.push(item);
        }
    }
    out
}

/// Topological ordering of initial tasks (parents & deps inserted before dependents)
/// so SQLite `parent_task_id` foreign-key constraints are always satisfied regardless
/// of input order.
fn topological_sort(nodes: &[(String, Option<String>, Vec<String>)]) -> Vec<usize> {
    let index_by_id: HashMap<&str, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, (id, _, _))| (id.as_str(), i))
        .collect();
    let mut visited = vec![false; nodes.len()];
    let mut order = Vec::with_capacity(nodes.len());

    fn visit(
        idx: usize,
        nodes: &[(String, Option<String>, Vec<String>)],
        index_by_id: &HashMap<&str, usize>,
        visited: &mut [bool],
        order: &mut Vec<usize>,
    ) {
        if visited[idx] {
            return;
        }
        visited[idx] = true;
        if let Some(pid) = &nodes[idx].1 {
            if let Some(&p_idx) = index_by_id.get(pid.as_str()) {
                visit(p_idx, nodes, index_by_id, visited, order);
            }
        }
        for dep in &nodes[idx].2 {
            if let Some(&d_idx) = index_by_id.get(dep.as_str()) {
                visit(d_idx, nodes, index_by_id, visited, order);
            }
        }
        order.push(idx);
    }

    for idx in 0..nodes.len() {
        visit(idx, nodes, &index_by_id, &mut visited, &mut order);
    }
    order
}

fn derive_worktree_slug(path: &str) -> Option<String> {
    let trimmed = path.trim().trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        return None;
    }
    Path::new(trimmed)
        .file_name()
        .and_then(|s| s.to_str())
        .map(str::to_string)
        .or_else(|| Some(trimmed.to_string()))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
