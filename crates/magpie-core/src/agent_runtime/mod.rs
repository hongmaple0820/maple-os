//! Unified Dual-Track Agent Runtime (`NativeKernelDriver` + `CliStreamDriver`) with
//! Automatic Git Worktree Isolation, Real `artifact_delta`, Exclusive Leases, and Live Steer/Cancel.

pub mod cli_drivers;
pub mod native_driver;

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use magpie_contracts::approvals::DecisionAction;
use magpie_contracts::domain::{
    AgentPlatformKind, BotThreadWorktreeRecord, WorkspaceIsolationPolicy,
};
use magpie_im::BotProfile;
use magpie_workbench::git_ops::{compute_line_diff, create_worktree, resolve_git_root};
use maple_agent_kernel::{
    ApprovalDecision, AttentionEntry, AttentionKind, AttentionLedger, AttentionRecordInput,
    AttentionRecordResult, EventStore, InboxEnqueueResult, InboxMessage, InboxPriority,
    InboxQueue, SqliteEventStore, SqliteInboxStore, WorkspaceLeaseRegistry,
};
use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;

use crate::llm::ResolvedLlmProvider;
use crate::server::{now_ms, AppState};

#[derive(Debug, Clone)]
pub struct AgentDriverRequest {
    pub session_id: String,
    pub actor_id: String,
    pub platform: AgentPlatformKind,
    pub workspace_dir: PathBuf,
    pub system_prompt: String,
    pub user_prompt: String,
    pub model_override: Option<String>,
    pub resume_session_id: Option<String>,
    pub provider: Option<ResolvedLlmProvider>,
    pub max_steps: u32,
    pub require_read_before_edit: bool,
    pub auto_approve_tools: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentDriverOutcome {
    pub content: String,
    pub reasoning: Option<String>,
    pub model_used: String,
    pub driver_kind: String,
    pub worktree_path: String,
    pub agent_session_id: Option<String>,
    pub mutated_files: Vec<String>,
    pub artifact_delta: u32,
    pub tool_calls_executed: u32,
    pub steps_executed: u32,
    pub tokens_in: Option<u64>,
    pub tokens_out: Option<u64>,
    pub cancelled: bool,
}

#[derive(Debug, Clone, Default)]
pub struct DriverStreamDelta {
    pub content: String,
    pub reasoning: String,
}

/// Shared runtime coordinator attached to `AppState`.
pub struct AgentRuntimeManager {
    pub event_store: Arc<SqliteEventStore>,
    pub inbox_store: Arc<SqliteInboxStore>,
    pub attention_ledger: Arc<AttentionLedger>,
    pub leases: WorkspaceLeaseRegistry,
    pub spill_dir: PathBuf,
    active_inboxes: Mutex<HashMap<String, InboxQueue>>,
    pending_approvals: Mutex<HashMap<String, oneshot::Sender<ApprovalDecision>>>,
}

impl AgentRuntimeManager {
    pub fn open(deck_home: &Path) -> Result<Self, String> {
        let db_path = deck_home.join("kernel_events.sqlite");
        let inbox_db_path = deck_home.join("kernel_inbox.sqlite");
        let attention_db_path = deck_home.join("kernel_attention.sqlite");
        let spill_dir = deck_home.join("spill");
        let event_store = Arc::new(SqliteEventStore::open(&db_path)?);
        let inbox_store = Arc::new(SqliteInboxStore::open(&inbox_db_path)?);
        let attention_ledger = Arc::new(AttentionLedger::open(&attention_db_path)?);
        Ok(Self {
            event_store,
            inbox_store,
            attention_ledger,
            leases: WorkspaceLeaseRegistry::new(),
            spill_dir,
            active_inboxes: Mutex::new(HashMap::new()),
            pending_approvals: Mutex::new(HashMap::new()),
        })
    }

    pub fn register_inbox(&self, key: &str, inbox: InboxQueue) {
        if let Ok(mut g) = self.active_inboxes.lock() {
            g.insert(key.to_string(), inbox);
        }
    }

    pub fn unregister_inbox(&self, key: &str) {
        if let Ok(mut g) = self.active_inboxes.lock() {
            g.remove(key);
        }
    }

    pub fn steer_active(&self, key: &str, content: &str) -> bool {
        let Ok(g) = self.active_inboxes.lock() else {
            return false;
        };
        if let Some(inbox) = g.get(key) {
            inbox.push_steer(content);
            return true;
        }
        false
    }

    /// Persists and deduplicates an inbox message by optional `source_id`, and mirrors new
    /// messages into the live in-memory `InboxQueue` when a turn is active for `session_id`.
    pub fn enqueue_inbox(
        &self,
        session_id: &str,
        priority: InboxPriority,
        content: &str,
        source_id: Option<&str>,
    ) -> Result<(InboxEnqueueResult, bool), String> {
        let res = self
            .inbox_store
            .enqueue(session_id, priority, content, source_id)?;
        if res.deduplicated {
            return Ok((res, false));
        }

        let delivered_live = self
            .active_inboxes
            .lock()
            .ok()
            .and_then(|g| g.get(session_id).cloned())
            .map(|inbox| {
                let live_res = inbox.push_with_source(
                    content.to_string(),
                    priority,
                    res.message.source_id.clone(),
                );
                !live_res.deduplicated
            })
            .unwrap_or(false);

        if delivered_live && priority == InboxPriority::Steer {
            // Live active turn received the steer immediately; mark claimed in SQLite while
            // keeping its `source_id` dedupe record intact across restarts.
            let _ = self.inbox_store.claim_steers_only(session_id);
        }

        Ok((res, delivered_live))
    }

    pub fn list_pending_inbox(&self, session_id: &str) -> Result<Vec<InboxMessage>, String> {
        self.inbox_store.pending_messages(session_id)
    }

    pub fn cancel_active(&self, key: &str) -> bool {
        let Ok(g) = self.active_inboxes.lock() else {
            return false;
        };
        if let Some(inbox) = g.get(key) {
            inbox.request_cancel();
            return true;
        }
        false
    }

    pub fn register_approval_waiter(&self, ask_id: &str) -> oneshot::Receiver<ApprovalDecision> {
        let (tx, rx) = oneshot::channel();
        if let Ok(mut g) = self.pending_approvals.lock() {
            g.insert(ask_id.to_string(), tx);
        }
        rx
    }

    pub fn resolve_approval(
        &self,
        ask_id: &str,
        action: DecisionAction,
        answer_text: Option<String>,
    ) -> bool {
        let sender = self
            .pending_approvals
            .lock()
            .ok()
            .and_then(|mut g| g.remove(ask_id));
        let Some(tx) = sender else {
            return false;
        };
        let decision = match action {
            DecisionAction::AllowOnce | DecisionAction::AllowAlways | DecisionAction::Answer => {
                ApprovalDecision::ApprovedOnce
            }
            DecisionAction::Deny => ApprovalDecision::Denied {
                reason: answer_text
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| "Denied by user".to_string()),
            },
        };
        tx.send(decision).is_ok()
    }

    pub fn list_events(
        &self,
        session_id: &str,
        after_seq: u64,
    ) -> Result<Vec<maple_agent_kernel::SessionEvent>, String> {
        self.event_store.list_events(session_id, after_seq)
    }

    pub fn record_attention(
        &self,
        input: AttentionRecordInput,
    ) -> Result<AttentionRecordResult, String> {
        self.attention_ledger.record(input)
    }

    pub fn get_attention(&self, id: &str) -> Result<Option<AttentionEntry>, String> {
        self.attention_ledger.get(id)
    }

    pub fn list_active_attention(
        &self,
        session_id: Option<&str>,
    ) -> Result<Vec<AttentionEntry>, String> {
        self.attention_ledger.list_active(session_id)
    }

    pub fn list_session_attention(
        &self,
        session_id: &str,
        include_settled: bool,
    ) -> Result<Vec<AttentionEntry>, String> {
        self.attention_ledger
            .list_for_session(session_id, include_settled)
    }

    pub fn replay_attention(
        &self,
        after_updated_at_ms: u64,
        session_id: Option<&str>,
    ) -> Result<Vec<AttentionEntry>, String> {
        self.attention_ledger
            .replay_after(after_updated_at_ms, session_id)
    }

    pub fn pending_attention_count(&self, session_id: Option<&str>) -> Result<usize, String> {
        self.attention_ledger.pending_count(session_id)
    }

    pub fn ack_attention(
        &self,
        id: &str,
        expected_revision: Option<u64>,
    ) -> Result<AttentionEntry, String> {
        self.attention_ledger.ack(id, expected_revision)
    }

    pub fn resolve_attention(
        &self,
        id: &str,
        resolution_json: serde_json::Value,
        expected_revision: Option<u64>,
    ) -> Result<AttentionEntry, String> {
        let entry = self
            .attention_ledger
            .resolve(id, resolution_json.clone(), expected_revision)?;
        // If this attention entry mirrors a live `kern_*` approval waiter, wake it cleanly.
        if entry.kind == AttentionKind::Approval && entry.source_id.starts_with("kern_") {
            let action = resolution_json
                .get("action")
                .and_then(|v| v.as_str())
                .map(|raw| match raw.trim().to_ascii_lowercase().as_str() {
                    "deny" => DecisionAction::Deny,
                    "allow-always" | "allow_always" => DecisionAction::AllowAlways,
                    "answer" => DecisionAction::Answer,
                    _ => DecisionAction::AllowOnce,
                })
                .unwrap_or(DecisionAction::AllowOnce);
            let answer_text = resolution_json
                .get("answerText")
                .or_else(|| resolution_json.get("reason"))
                .and_then(|v| v.as_str())
                .map(ToOwned::to_owned);
            let _ = self.resolve_approval(&entry.source_id, action, answer_text);
        }
        Ok(entry)
    }

    pub fn dismiss_attention(
        &self,
        id: &str,
        expected_revision: Option<u64>,
    ) -> Result<AttentionEntry, String> {
        self.attention_ledger.dismiss(id, expected_revision)
    }

    pub fn attach_attention_outbox(
        &self,
        id: &str,
        outbox_id: &str,
    ) -> Result<AttentionEntry, String> {
        self.attention_ledger.attach_outbox_id(id, outbox_id)
    }
}

/// Captures a lightweight per-file change fingerprint `(path -> (status, additions, deletions))`
/// from `git diff` + untracked files, or an empty map if `dir` is not inside a git repository.
pub fn snapshot_git_fingerprint(dir: &Path) -> BTreeMap<String, (String, usize, usize)> {
    let mut out = BTreeMap::new();
    if let Ok(files) = compute_line_diff(dir) {
        for f in files {
            out.insert(f.path, (f.status, f.additions, f.deletions));
        }
    }
    out
}

/// Computes which files changed compared to `before` inside `dir`.
pub fn diff_git_fingerprints(
    before: &BTreeMap<String, (String, usize, usize)>,
    after: &BTreeMap<String, (String, usize, usize)>,
) -> Vec<String> {
    let mut changed = Vec::new();
    for (path, sig) in after {
        if before.get(path) != Some(sig) {
            changed.push(path.clone());
        }
    }
    for path in before.keys() {
        if !after.contains_key(path) {
            changed.push(path.clone());
        }
    }
    changed.sort();
    changed.dedup();
    changed
}

fn sanitize_slug_part(raw: &str, max_len: usize) -> String {
    let clean: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = clean.trim_matches('-');
    let chosen = if trimmed.is_empty() { "bot" } else { trimmed };
    chosen.chars().take(max_len).collect()
}

/// Automatically provisions or reuses an isolated Git Worktree for `(thread_id, bot_id)` when the
/// Bot's `WorkspaceIsolationPolicy` is `DedicatedWorktree` and `base_dir` is a Git repository.
/// Persists the binding in `bot_thread_worktrees`.
pub fn ensure_bot_workspace(
    state: &AppState,
    base_dir: &Path,
    thread_id: &str,
    bot: &BotProfile,
) -> (PathBuf, Option<String>) {
    match bot.agent.isolation {
        WorkspaceIsolationPolicy::BotHomeSandbox => {
            let dir = state.config.deck_home.join("bot-sandboxes").join(&bot.id);
            let _ = std::fs::create_dir_all(&dir);
            return (dir, None);
        }
        WorkspaceIsolationPolicy::SharedProjectRoot => {
            return (base_dir.to_path_buf(), None);
        }
        WorkspaceIsolationPolicy::DedicatedWorktree => {}
    }

    // 1. Check persisted binding first
    if let Ok(existing) = state.storage.list_bot_thread_worktrees(thread_id) {
        if let Some(rec) = existing.into_iter().find(|r| r.bot_id == bot.id) {
            let p = PathBuf::from(&rec.worktree_path);
            if p.is_dir() {
                return (p, rec.agent_session_id);
            }
        }
    }

    // 2. If base_dir is a git repository, create a dedicated worktree via `magpie_workbench::git_ops`
    let Ok(git_root) = resolve_git_root(base_dir) else {
        return (base_dir.to_path_buf(), None);
    };

    let t_part = sanitize_slug_part(thread_id, 18);
    let b_part = sanitize_slug_part(&bot.id, 18);
    let slug = format!("wt-{t_part}-{b_part}");
    let branch = format!("maple-wt-{t_part}-{b_part}");

    // If the worktree folder already exists on disk from a previous run, reuse it cleanly
    let expected_dir = git_root.join(".magpie-worktrees").join(&slug);
    let (wt_path, wt_branch) = if expected_dir.is_dir() {
        (expected_dir, branch)
    } else {
        match create_worktree(&git_root, &slug, Some(&branch)) {
            Ok(info) => (PathBuf::from(info.path), info.branch),
            Err(_) => {
                // Retry with unique suffix in case branch name collided
                let uniq = format!("{slug}-{}", &uuid::Uuid::new_v4().simple().to_string()[..4]);
                match create_worktree(&git_root, &uniq, Some(&uniq)) {
                    Ok(info) => (PathBuf::from(info.path), info.branch),
                    Err(_) => return (base_dir.to_path_buf(), None),
                }
            }
        }
    };

    let _ = state
        .storage
        .upsert_bot_thread_worktree(BotThreadWorktreeRecord {
            thread_id: thread_id.to_string(),
            bot_id: bot.id.clone(),
            host_env_id: bot.agent.execution_host_id.clone(),
            agent_session_id: None,
            worktree_path: wt_path.to_string_lossy().to_string(),
            git_branch: Some(wt_branch),
            last_checkpoint_ref: None,
            updated_at: now_ms(),
        });

    (wt_path, None)
}

/// Dispatches an Agent turn across the dual-track runtime:
/// - Track 2 (`CliStreamDriver`): when `platform` is `ClaudeCode`, `Codex`, or `OpenCode` and a
///   CLI binary is available (including explicit test/custom env overrides).
/// - Track 1 (`NativeKernelDriver`): when `platform` is `OpenAiCompat` / `OllamaTool`, OR when a
///   CLI binary is not installed on this machine and a configured `ResolvedLlmProvider` is available.
pub async fn dispatch_agent_turn<F>(
    state: &AppState,
    req: AgentDriverRequest,
    inbox: &InboxQueue,
    on_delta: F,
) -> Result<AgentDriverOutcome, String>
where
    F: Fn(DriverStreamDelta) + Send + Sync + 'static,
{
    let is_cli_platform = matches!(
        req.platform,
        AgentPlatformKind::ClaudeCode | AgentPlatformKind::Codex | AgentPlatformKind::OpenCode
    );

    if is_cli_platform {
        if let Some(bin) = cli_drivers::resolve_platform_cli_binary(req.platform) {
            return cli_drivers::run_cli_agent_turn(state, &req, &bin, inbox, on_delta).await;
        }
        if req.provider.is_none() {
            return Err(format!(
                "CLI_BINARY_NOT_FOUND: `{}` binary not installed on PATH and no fallback LLM provider configured",
                req.platform.as_str()
            ));
        }
    }

    native_driver::run_native_kernel_turn(state, &req, inbox, on_delta).await
}
