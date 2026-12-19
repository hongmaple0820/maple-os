//! 10-Stage Tool Execution Pipeline with Rolling Concurrency Pool & Unbypassable Monotonic Guards.
//!
//! Stages per `KernelToolCall` (modeled directly on `deepseek-harness/docs/tool-execution-pipeline.zh.md`):
//! 1. `tool/call` classification (`ReadOnlyConcurrent` vs `MutatingBarrier`)
//! 2. `tools/pre-execute` waterfall hooks (`Allow | RewriteArgs | Ask | Deny`)
//! 3. `ApprovalHandler` one-shot prompt (if `Ask` or `spec.requires_approval`; absent/refused => `Deny`)
//! 4. **Monotonic Guards** (unbypassable & unreorderable safety invariants: secret path, traversal, destructive shell)
//! 5. `WorkspaceLeaseRegistry` exclusive lease acquisition (for `MutatingBarrier` tools)
//! 6. `tools/execute` body + `fs/write-intent` read-before-edit enforcement
//! 7. `projectContent` (raw tool output + mutated paths)
//! 8. `tools/post-execute` hooks (may transform output & queue FIFO `additionalContexts`)
//! 9. `SpillManager` overflow protection (oversized output -> `.maple/spill/<call_id>.txt`)
//! 10. `finalizeContent` -> frozen authoritative `ToolExecutionOutcome`

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::stream::{FuturesUnordered, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::events::KernelToolCall;
use crate::exec_host::{resolve_contained_path, BoxFuture, ExecHost, ReadTracker};
use crate::lease::WorkspaceLeaseRegistry;
use crate::spill::SpillManager;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolExecutionMode {
    /// Safe to execute concurrently in the bounded rolling pool.
    ReadOnlyConcurrent,
    /// Mutates workspace/state; acts as a strict serial barrier and acquires `workspace:<root>` lease.
    MutatingBarrier,
}

#[derive(Clone)]
pub struct ToolExecutionContext {
    pub session_id: String,
    pub actor_id: String,
    pub exec_host: Arc<dyn ExecHost>,
    pub read_tracker: ReadTracker,
    pub require_read_before_edit: bool,
}

#[derive(Debug, Clone)]
pub struct ToolBodyResult {
    pub content: String,
    pub is_error: bool,
    pub mutated_paths: Vec<String>,
}

pub trait KernelTool: Send + Sync {
    fn name(&self) -> &str;
    fn description(&self) -> &str;
    fn input_schema(&self) -> Value;
    fn execution_mode(&self) -> ToolExecutionMode;
    fn requires_approval(&self) -> bool;
    fn execute<'a>(
        &'a self,
        ctx: &'a ToolExecutionContext,
        args: &'a Value,
    ) -> BoxFuture<'a, Result<ToolBodyResult, String>>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreExecuteVerdict {
    Allow,
    RewriteArgs(Value),
    Ask { reason: String },
    Deny { code: String, reason: String },
}

pub trait PreExecuteHook: Send + Sync {
    fn name(&self) -> &str;
    fn on_pre_execute(&self, tool_name: &str, args: &Value) -> PreExecuteVerdict;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuardVerdict {
    Abstain,
    Deny { code: String, reason: String },
}

/// Unbypassable monotonic guard executed AFTER pre-execute hooks and approval.
/// No plugin hook or user "allow-once" can override a `GuardVerdict::Deny`.
pub trait MonotonicGuard: Send + Sync {
    fn name(&self) -> &str;
    fn check(&self, tool_name: &str, args: &Value, ctx: &ToolExecutionContext) -> GuardVerdict;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApprovalDecision {
    ApprovedOnce,
    Denied { reason: String },
}

pub trait ApprovalHandler: Send + Sync {
    fn request_approval<'a>(
        &'a self,
        session_id: &'a str,
        tool_name: &'a str,
        args: &'a Value,
        reason: &'a str,
    ) -> BoxFuture<'a, ApprovalDecision>;
}

#[derive(Debug, Clone, Default)]
pub struct PostExecuteEffect {
    pub replaced_content: Option<String>,
    pub additional_contexts: Vec<String>,
}

pub trait PostExecuteHook: Send + Sync {
    fn name(&self) -> &str;
    fn on_post_execute(
        &self,
        tool_name: &str,
        args: &Value,
        content: &str,
        is_error: bool,
    ) -> PostExecuteEffect;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolSchemaDescriptor {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
    pub execution_mode: ToolExecutionMode,
    pub requires_approval: bool,
}

#[derive(Debug, Clone)]
pub struct ToolExecutionOutcome {
    pub call_id: String,
    pub name: String,
    pub content: String,
    pub is_error: bool,
    pub spilled_path: Option<String>,
    pub duration_ms: u64,
    pub mutated_paths: Vec<String>,
    pub additional_contexts: Vec<String>,
}

// --- Built-in Unbypassable Monotonic Guards ---

pub struct SecretPathGuard;

impl MonotonicGuard for SecretPathGuard {
    fn name(&self) -> &str {
        "monotonic.secret_path"
    }

    fn check(&self, tool_name: &str, args: &Value, _ctx: &ToolExecutionContext) -> GuardVerdict {
        if !matches!(tool_name, "read_file" | "write_file" | "list_dir") {
            return GuardVerdict::Abstain;
        }
        let Some(p) = args.get("path").and_then(|v| v.as_str()) else {
            return GuardVerdict::Abstain;
        };
        let lower = p.replace('\\', "/").to_ascii_lowercase();
        let blocked_tokens = [
            "daemon.token",
            "id_rsa",
            "id_ed25519",
            ".env",
            "secrets/",
            ".pem",
            ".key",
        ];
        if blocked_tokens.iter().any(|tok| lower.contains(tok)) {
            return GuardVerdict::Deny {
                code: "MONOTONIC_SECRET_PATH_BLOCKED".to_string(),
                reason: format!("Access to protected secret path `{p}` is unconditionally blocked"),
            };
        }
        GuardVerdict::Abstain
    }
}

pub struct PathTraversalGuard;

impl MonotonicGuard for PathTraversalGuard {
    fn name(&self) -> &str {
        "monotonic.path_traversal"
    }

    fn check(&self, tool_name: &str, args: &Value, ctx: &ToolExecutionContext) -> GuardVerdict {
        let candidate = match tool_name {
            "read_file" | "write_file" | "list_dir" => args.get("path").and_then(|v| v.as_str()),
            "run_shell" => args.get("cwd").and_then(|v| v.as_str()),
            _ => None,
        };
        let Some(raw) = candidate.map(str::trim).filter(|s| !s.is_empty()) else {
            return GuardVerdict::Abstain;
        };
        if let Err(err) = resolve_contained_path(ctx.exec_host.workspace_root(), raw) {
            return GuardVerdict::Deny {
                code: "MONOTONIC_WORKSPACE_ESCAPE".to_string(),
                reason: err,
            };
        }
        GuardVerdict::Abstain
    }
}

pub struct DestructiveShellGuard;

impl MonotonicGuard for DestructiveShellGuard {
    fn name(&self) -> &str {
        "monotonic.destructive_shell"
    }

    fn check(&self, tool_name: &str, args: &Value, _ctx: &ToolExecutionContext) -> GuardVerdict {
        if tool_name != "run_shell" {
            return GuardVerdict::Abstain;
        }
        let Some(cmd) = args.get("command").and_then(|v| v.as_str()) else {
            return GuardVerdict::Abstain;
        };
        let lower = cmd.to_ascii_lowercase();
        let forbidden = [
            "rm -rf /",
            "rm -rf /*",
            "format c:",
            "mkfs.",
            "dd if=/dev/zero",
            ":(){:|:&};:",
            "shutdown /s",
            "remove-item -recurse -force c:\\",
        ];
        if forbidden.iter().any(|p| lower.contains(p)) {
            return GuardVerdict::Deny {
                code: "MONOTONIC_DESTRUCTIVE_CMD_BLOCKED".to_string(),
                reason: format!("Catastrophic destructive command blocked by monotonic guard: `{cmd}`"),
            };
        }
        GuardVerdict::Abstain
    }
}

// --- Built-in Native Tools (powered by ExecHost Seam) ---

pub struct ReadFileTool;

impl KernelTool for ReadFileTool {
    fn name(&self) -> &str {
        "read_file"
    }
    fn description(&self) -> &str {
        "Read UTF-8 text from a file within the authorized workspace (optional 1-based startLine/endLine)."
    }
    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "required": ["path"],
            "properties": {
                "path": { "type": "string" },
                "startLine": { "type": "integer", "minimum": 1 },
                "endLine": { "type": "integer", "minimum": 1 }
            }
        })
    }
    fn execution_mode(&self) -> ToolExecutionMode {
        ToolExecutionMode::ReadOnlyConcurrent
    }
    fn requires_approval(&self) -> bool {
        false
    }
    fn execute<'a>(
        &'a self,
        ctx: &'a ToolExecutionContext,
        args: &'a Value,
    ) -> BoxFuture<'a, Result<ToolBodyResult, String>> {
        Box::pin(async move {
            let path = args
                .get("path")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "missing required argument `path`".to_string())?;
            let start = args.get("startLine").and_then(|v| v.as_u64()).map(|n| n as usize);
            let end = args.get("endLine").and_then(|v| v.as_u64()).map(|n| n as usize);
            let (resolved, text) = ctx.exec_host.read_file(path, start, end).await?;
            ctx.read_tracker.mark_read(&resolved);
            Ok(ToolBodyResult {
                content: text,
                is_error: false,
                mutated_paths: Vec::new(),
            })
        })
    }
}

pub struct ListDirTool;

impl KernelTool for ListDirTool {
    fn name(&self) -> &str {
        "list_dir"
    }
    fn description(&self) -> &str {
        "List files and directories inside the authorized workspace."
    }
    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string" },
                "maxEntries": { "type": "integer", "minimum": 1, "maximum": 500 }
            }
        })
    }
    fn execution_mode(&self) -> ToolExecutionMode {
        ToolExecutionMode::ReadOnlyConcurrent
    }
    fn requires_approval(&self) -> bool {
        false
    }
    fn execute<'a>(
        &'a self,
        ctx: &'a ToolExecutionContext,
        args: &'a Value,
    ) -> BoxFuture<'a, Result<ToolBodyResult, String>> {
        Box::pin(async move {
            let path = args.get("path").and_then(|v| v.as_str()).unwrap_or(".");
            let max_entries = args
                .get("maxEntries")
                .and_then(|v| v.as_u64())
                .unwrap_or(200) as usize;
            let entries = ctx.exec_host.list_dir(path, max_entries).await?;
            Ok(ToolBodyResult {
                content: entries.join("\n"),
                is_error: false,
                mutated_paths: Vec::new(),
            })
        })
    }
}

pub struct WriteFileTool;

impl KernelTool for WriteFileTool {
    fn name(&self) -> &str {
        "write_file"
    }
    fn description(&self) -> &str {
        "Create or overwrite/append a file inside the authorized workspace. Existing files must be read first."
    }
    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "required": ["path", "content"],
            "properties": {
                "path": { "type": "string" },
                "content": { "type": "string" },
                "append": { "type": "boolean" }
            }
        })
    }
    fn execution_mode(&self) -> ToolExecutionMode {
        ToolExecutionMode::MutatingBarrier
    }
    fn requires_approval(&self) -> bool {
        true
    }
    fn execute<'a>(
        &'a self,
        ctx: &'a ToolExecutionContext,
        args: &'a Value,
    ) -> BoxFuture<'a, Result<ToolBodyResult, String>> {
        Box::pin(async move {
            let path = args
                .get("path")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "missing required argument `path`".to_string())?;
            let content = args
                .get("content")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "missing required argument `content`".to_string())?;
            let append = args.get("append").and_then(|v| v.as_bool()).unwrap_or(false);

            // fs/write-intent: enforce read-before-edit on pre-existing files
            let candidate = resolve_contained_path(ctx.exec_host.workspace_root(), path)?;
            if ctx.require_read_before_edit
                && candidate.exists()
                && !ctx.read_tracker.was_read(&candidate)
            {
                return Err(format!(
                    "READ_BEFORE_EDIT_REQUIRED: existing file `{path}` must be inspected with `read_file` before overwriting"
                ));
            }

            let written = ctx.exec_host.write_file(path, content, append).await?;
            ctx.read_tracker.mark_read(&written);
            let rel = written
                .strip_prefix(ctx.exec_host.workspace_root())
                .unwrap_or(&written)
                .to_string_lossy()
                .replace('\\', "/");
            Ok(ToolBodyResult {
                content: format!("Wrote {} bytes to `{rel}`", content.len()),
                is_error: false,
                mutated_paths: vec![rel],
            })
        })
    }
}

pub struct RunShellTool;

impl KernelTool for RunShellTool {
    fn name(&self) -> &str {
        "run_shell"
    }
    fn description(&self) -> &str {
        "Execute a bounded shell command inside the authorized workspace."
    }
    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "required": ["command"],
            "properties": {
                "command": { "type": "string" },
                "cwd": { "type": "string" },
                "timeoutMs": { "type": "integer", "minimum": 1000, "maximum": 120000 }
            }
        })
    }
    fn execution_mode(&self) -> ToolExecutionMode {
        ToolExecutionMode::MutatingBarrier
    }
    fn requires_approval(&self) -> bool {
        true
    }
    fn execute<'a>(
        &'a self,
        ctx: &'a ToolExecutionContext,
        args: &'a Value,
    ) -> BoxFuture<'a, Result<ToolBodyResult, String>> {
        Box::pin(async move {
            let cmd = args
                .get("command")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "missing required argument `command`".to_string())?;
            let cwd = args.get("cwd").and_then(|v| v.as_str());
            let timeout_ms = args
                .get("timeoutMs")
                .and_then(|v| v.as_u64())
                .unwrap_or(30_000)
                .clamp(1_000, 120_000);
            let out = ctx
                .exec_host
                .run_command(cmd, cwd, Duration::from_millis(timeout_ms))
                .await?;
            let combined = if out.stderr.trim().is_empty() {
                format!("exitCode={}\n{}", out.exit_code, out.stdout)
            } else {
                format!(
                    "exitCode={}\n--- stdout ---\n{}\n--- stderr ---\n{}",
                    out.exit_code, out.stdout, out.stderr
                )
            };
            Ok(ToolBodyResult {
                content: combined,
                is_error: out.timed_out || out.exit_code != 0,
                mutated_paths: Vec::new(),
            })
        })
    }
}

/// Complete 10-stage Tool Execution Pipeline.
pub struct ToolPipeline {
    tools: HashMap<String, Arc<dyn KernelTool>>,
    order: Vec<String>,
    pre_hooks: Vec<Arc<dyn PreExecuteHook>>,
    monotonic_guards: Vec<Arc<dyn MonotonicGuard>>,
    post_hooks: Vec<Arc<dyn PostExecuteHook>>,
    approval: Option<Arc<dyn ApprovalHandler>>,
    leases: WorkspaceLeaseRegistry,
    spill: SpillManager,
    max_concurrent_readonly: usize,
}

impl ToolPipeline {
    pub fn with_defaults(spill_dir: PathBuf, leases: WorkspaceLeaseRegistry) -> Self {
        let mut p = Self {
            tools: HashMap::new(),
            order: Vec::new(),
            pre_hooks: Vec::new(),
            monotonic_guards: vec![
                Arc::new(SecretPathGuard),
                Arc::new(PathTraversalGuard),
                Arc::new(DestructiveShellGuard),
            ],
            post_hooks: Vec::new(),
            approval: None,
            leases,
            spill: SpillManager::new(spill_dir),
            max_concurrent_readonly: 4,
        };
        p.register_tool(Arc::new(ReadFileTool));
        p.register_tool(Arc::new(ListDirTool));
        p.register_tool(Arc::new(WriteFileTool));
        p.register_tool(Arc::new(RunShellTool));
        p
    }

    pub fn with_spill(mut self, spill: SpillManager) -> Self {
        self.spill = spill;
        self
    }

    pub fn with_approval(mut self, handler: Arc<dyn ApprovalHandler>) -> Self {
        self.approval = Some(handler);
        self
    }

    pub fn with_max_concurrent_readonly(mut self, max_conc: usize) -> Self {
        self.max_concurrent_readonly = max_conc.clamp(1, 16);
        self
    }

    pub fn register_tool(&mut self, tool: Arc<dyn KernelTool>) {
        let name = tool.name().to_string();
        if !self.tools.contains_key(&name) {
            self.order.push(name.clone());
        }
        self.tools.insert(name, tool);
    }

    pub fn add_pre_hook(&mut self, hook: Arc<dyn PreExecuteHook>) {
        self.pre_hooks.push(hook);
    }

    pub fn add_monotonic_guard(&mut self, guard: Arc<dyn MonotonicGuard>) {
        self.monotonic_guards.push(guard);
    }

    pub fn add_post_hook(&mut self, hook: Arc<dyn PostExecuteHook>) {
        self.post_hooks.push(hook);
    }

    pub fn schemas(&self) -> Vec<ToolSchemaDescriptor> {
        self.order
            .iter()
            .filter_map(|k| self.tools.get(k))
            .map(|t| ToolSchemaDescriptor {
                name: t.name().to_string(),
                description: t.description().to_string(),
                input_schema: t.input_schema(),
                execution_mode: t.execution_mode(),
                requires_approval: t.requires_approval(),
            })
            .collect()
    }

    /// Executes a batch of tool calls preserving exact model result order:
    /// - Contiguous `ReadOnlyConcurrent` calls execute concurrently up to `max_concurrent_readonly`.
    /// - Any `MutatingBarrier` call acts as a strict serial barrier and acquires the workspace lease.
    pub async fn execute_batch(
        &self,
        ctx: &ToolExecutionContext,
        calls: &[KernelToolCall],
    ) -> Vec<ToolExecutionOutcome> {
        let mut results: Vec<Option<ToolExecutionOutcome>> = vec![None; calls.len()];
        let mut idx = 0usize;

        while idx < calls.len() {
            let is_concurrent = self
                .tools
                .get(&calls[idx].name)
                .is_some_and(|t| t.execution_mode() == ToolExecutionMode::ReadOnlyConcurrent);

            if !is_concurrent {
                let outcome = self.execute_single(ctx, &calls[idx]).await;
                results[idx] = Some(outcome);
                idx += 1;
                continue;
            }

            // Collect contiguous ReadOnlyConcurrent slice and run in bounded rolling pool
            let start = idx;
            while idx < calls.len()
                && self
                    .tools
                    .get(&calls[idx].name)
                    .is_some_and(|t| t.execution_mode() == ToolExecutionMode::ReadOnlyConcurrent)
            {
                idx += 1;
            }

            let mut pending = start;
            let mut in_flight: FuturesUnordered<BoxFuture<'_, (usize, ToolExecutionOutcome)>> =
                FuturesUnordered::new();
            while pending < idx && in_flight.len() < self.max_concurrent_readonly {
                let pos = pending;
                pending += 1;
                let call = &calls[pos];
                in_flight.push(Box::pin(async move { (pos, self.execute_single(ctx, call).await) }));
            }
            while let Some((pos, outcome)) = in_flight.next().await {
                results[pos] = Some(outcome);
                if pending < idx {
                    let next_pos = pending;
                    pending += 1;
                    let call = &calls[next_pos];
                    in_flight.push(Box::pin(async move {
                        (next_pos, self.execute_single(ctx, call).await)
                    }));
                }
            }
        }

        results.into_iter().flatten().collect()
    }

    pub async fn execute_single(
        &self,
        ctx: &ToolExecutionContext,
        call: &KernelToolCall,
    ) -> ToolExecutionOutcome {
        let started = Instant::now();
        let Some(tool) = self.tools.get(&call.name).cloned() else {
            return ToolExecutionOutcome {
                call_id: call.call_id.clone(),
                name: call.name.clone(),
                content: format!("UNKNOWN_TOOL: `{}` is not registered in ToolPipeline", call.name),
                is_error: true,
                spilled_path: None,
                duration_ms: started.elapsed().as_millis() as u64,
                mutated_paths: Vec::new(),
                additional_contexts: Vec::new(),
            };
        };

        // Stage 2: tools/pre-execute waterfall
        let mut effective_args = call.arguments.clone();
        let mut ask_reason: Option<String> = if tool.requires_approval() {
            Some(format!("Tool `{}` requires user approval", call.name))
        } else {
            None
        };

        for hook in &self.pre_hooks {
            match hook.on_pre_execute(&call.name, &effective_args) {
                PreExecuteVerdict::Allow => {}
                PreExecuteVerdict::RewriteArgs(next_args) => {
                    effective_args = next_args;
                }
                PreExecuteVerdict::Ask { reason } => {
                    ask_reason = Some(reason);
                }
                PreExecuteVerdict::Deny { code, reason } => {
                    return ToolExecutionOutcome {
                        call_id: call.call_id.clone(),
                        name: call.name.clone(),
                        content: format!("{code}: {reason}"),
                        is_error: true,
                        spilled_path: None,
                        duration_ms: started.elapsed().as_millis() as u64,
                        mutated_paths: Vec::new(),
                        additional_contexts: Vec::new(),
                    };
                }
            }
        }

        // Stage 3: Approval one-shot prompt (absent or refused => Deny)
        if let Some(reason) = ask_reason {
            let decision = match &self.approval {
                Some(handler) => {
                    handler
                        .request_approval(&ctx.session_id, &call.name, &effective_args, &reason)
                        .await
                }
                None => ApprovalDecision::Denied {
                    reason: "APPROVAL_HANDLER_UNAVAILABLE: mutating tool requires active ApprovalHandler"
                        .to_string(),
                },
            };
            if let ApprovalDecision::Denied { reason: deny_msg } = decision {
                return ToolExecutionOutcome {
                    call_id: call.call_id.clone(),
                    name: call.name.clone(),
                    content: format!("APPROVAL_DENIED: {deny_msg}"),
                    is_error: true,
                    spilled_path: None,
                    duration_ms: started.elapsed().as_millis() as u64,
                    mutated_paths: Vec::new(),
                    additional_contexts: Vec::new(),
                };
            }
        }

        // Stage 4: Unbypassable Monotonic Guards (ALWAYS run after hooks & approval!)
        for guard in &self.monotonic_guards {
            if let GuardVerdict::Deny { code, reason } =
                guard.check(&call.name, &effective_args, ctx)
            {
                return ToolExecutionOutcome {
                    call_id: call.call_id.clone(),
                    name: call.name.clone(),
                    content: format!("{code}: {reason}"),
                    is_error: true,
                    spilled_path: None,
                    duration_ms: started.elapsed().as_millis() as u64,
                    mutated_paths: Vec::new(),
                    additional_contexts: Vec::new(),
                };
            }
        }

        // Stage 5: Acquire exclusive workspace lease for MutatingBarrier tools
        let _lease_guard = if tool.execution_mode() == ToolExecutionMode::MutatingBarrier {
            let resource =
                WorkspaceLeaseRegistry::canonical_workspace_resource(ctx.exec_host.workspace_root());
            match self
                .leases
                .acquire_wait(
                    &resource,
                    &ctx.actor_id,
                    &format!("tool:{}", call.name),
                    Duration::from_secs(30),
                    Duration::from_secs(5),
                )
                .await
            {
                Ok(g) => Some(g),
                Err(err) => {
                    return ToolExecutionOutcome {
                        call_id: call.call_id.clone(),
                        name: call.name.clone(),
                        content: err,
                        is_error: true,
                        spilled_path: None,
                        duration_ms: started.elapsed().as_millis() as u64,
                        mutated_paths: Vec::new(),
                        additional_contexts: Vec::new(),
                    };
                }
            }
        } else {
            None
        };

        // Stage 6 & 7: Execute tool body & project content
        let body = match tool.execute(ctx, &effective_args).await {
            Ok(ok) => ok,
            Err(err) => ToolBodyResult {
                content: err,
                is_error: true,
                mutated_paths: Vec::new(),
            },
        };

        // Stage 8: tools/post-execute waterfall & FIFO additionalContexts
        let mut content = body.content;
        let mut additional_contexts = Vec::new();
        for hook in &self.post_hooks {
            let eff = hook.on_post_execute(&call.name, &effective_args, &content, body.is_error);
            if let Some(replaced) = eff.replaced_content {
                content = replaced;
            }
            additional_contexts.extend(eff.additional_contexts);
        }

        // Stage 9 & 10: Spill oversized outputs & finalize
        let spilled = self.spill.maybe_spill(&call.call_id, &content);
        ToolExecutionOutcome {
            call_id: call.call_id.clone(),
            name: call.name.clone(),
            content: spilled.content,
            is_error: body.is_error,
            spilled_path: spilled.spilled_path,
            duration_ms: started.elapsed().as_millis() as u64,
            mutated_paths: body.mutated_paths,
            additional_contexts,
        }
    }
}
