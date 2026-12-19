//! Track 2: Structured CLI Agent Drivers (`ClaudeCode` stream-json, `Codex` exec --json, `OpenCode`).
//!
//! Absorbs Orca's structured CLI streaming pattern:
//! - Launches the CLI inside the Bot's dedicated Git Worktree (`cwd`) with exclusive `workspace:<path>` lease.
//! - Parses NDJSON structured events (`text_delta`, `thinking_delta`, `tool_use`, `session_id`, `usage`)
//!   in real time instead of fragile PTY screen scraping.
//! - Monitors `InboxQueue::is_cancelled()` to kill the child process cleanly on user cancel.
//! - Computes real `artifact_delta` from before/after `git diff` + untracked files inside the worktree.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use magpie_contracts::domain::AgentPlatformKind;
use magpie_workbench::launcher::resolve_cli_binary;
use maple_agent_kernel::{InboxQueue, WorkspaceLeaseRegistry};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

use crate::agent_runtime::{
    diff_git_fingerprints, snapshot_git_fingerprint, AgentDriverOutcome, AgentDriverRequest,
    DriverStreamDelta,
};
use crate::server::AppState;

/// Resolves the CLI executable for a given `AgentPlatformKind`.
/// Checks explicit env override first (`MAPLE_TEST_CLAUDE_BIN` / `MAPLE_TEST_CODEX_BIN` /
/// `MAPLE_TEST_OPENCODE_BIN`) so both custom installations and automated tests work cleanly.
pub fn resolve_platform_cli_binary(platform: AgentPlatformKind) -> Option<PathBuf> {
    let (env_key, default_bin) = match platform {
        AgentPlatformKind::ClaudeCode => ("MAPLE_TEST_CLAUDE_BIN", "claude"),
        AgentPlatformKind::Codex => ("MAPLE_TEST_CODEX_BIN", "codex"),
        AgentPlatformKind::OpenCode => ("MAPLE_TEST_OPENCODE_BIN", "opencode"),
        _ => return None,
    };

    if let Ok(custom) = std::env::var(env_key) {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            if p.is_file() {
                return Some(p);
            }
            if let Some(found) = resolve_cli_binary(trimmed) {
                return Some(found);
            }
        }
    }

    resolve_cli_binary(default_bin)
}

#[derive(Debug, Default)]
pub struct ParsedCliEvent {
    pub text_delta: String,
    pub reasoning_delta: String,
    pub final_result: Option<String>,
    pub session_id: Option<String>,
    pub tool_calls: u32,
    pub tokens_in: Option<u64>,
    pub tokens_out: Option<u64>,
    pub model: Option<String>,
    pub is_error: bool,
}

/// Parses one NDJSON line emitted by `claude -p --output-format stream-json --verbose`.
pub fn parse_claude_stream_json_line(line: &str) -> Option<ParsedCliEvent> {
    let v: Value = serde_json::from_str(line.trim()).ok()?;
    let mut ev = ParsedCliEvent::default();

    if let Some(sid) = v.get("session_id").and_then(|x| x.as_str()) {
        if !sid.trim().is_empty() {
            ev.session_id = Some(sid.trim().to_string());
        }
    }

    match v.get("type").and_then(|x| x.as_str()).unwrap_or("") {
        "system" => {
            if let Some(m) = v.get("model").and_then(|x| x.as_str()) {
                ev.model = Some(m.to_string());
            }
        }
        "stream_event" => {
            let delta = v.pointer("/event/delta");
            if let Some(t) = delta.and_then(|d| d.get("text")).and_then(|x| x.as_str()) {
                ev.text_delta.push_str(t);
            }
            if let Some(r) = delta.and_then(|d| d.get("thinking")).and_then(|x| x.as_str()) {
                ev.reasoning_delta.push_str(r);
            }
        }
        "assistant" => {
            if let Some(m) = v.pointer("/message/model").and_then(|x| x.as_str()) {
                ev.model = Some(m.to_string());
            }
            if let Some(arr) = v.pointer("/message/content").and_then(|x| x.as_array()) {
                for b in arr {
                    match b.get("type").and_then(|x| x.as_str()).unwrap_or("") {
                        "text" => {
                            if let Some(t) = b.get("text").and_then(|x| x.as_str()) {
                                ev.text_delta.push_str(t);
                            }
                        }
                        "thinking" => {
                            if let Some(r) = b.get("thinking").and_then(|x| x.as_str()) {
                                ev.reasoning_delta.push_str(r);
                            }
                        }
                        "tool_use" => {
                            ev.tool_calls += 1;
                        }
                        _ => {}
                    }
                }
            }
            ev.tokens_in = v.pointer("/message/usage/input_tokens").and_then(|x| x.as_u64());
            ev.tokens_out = v.pointer("/message/usage/output_tokens").and_then(|x| x.as_u64());
        }
        "result" => {
            if let Some(r) = v.get("result").and_then(|x| x.as_str()) {
                ev.final_result = Some(r.to_string());
            }
            ev.is_error = v.get("is_error").and_then(|x| x.as_bool()).unwrap_or(false);
            ev.tokens_in = v.pointer("/usage/input_tokens").and_then(|x| x.as_u64());
            ev.tokens_out = v.pointer("/usage/output_tokens").and_then(|x| x.as_u64());
        }
        _ => {}
    }

    Some(ev)
}

/// Parses one NDJSON line emitted by `codex exec --json`.
pub fn parse_codex_json_line(line: &str) -> Option<ParsedCliEvent> {
    let v: Value = serde_json::from_str(line.trim()).ok()?;
    let mut ev = ParsedCliEvent::default();

    match v.get("type").and_then(|x| x.as_str()).unwrap_or("") {
        "thread.started" => {
            if let Some(tid) = v.get("thread_id").and_then(|x| x.as_str()) {
                ev.session_id = Some(tid.to_string());
            }
        }
        "item.completed" => {
            let item_type = v.pointer("/item/type").and_then(|x| x.as_str()).unwrap_or("");
            match item_type {
                "agent_message" => {
                    if let Some(t) = v.pointer("/item/text").and_then(|x| x.as_str()) {
                        ev.text_delta.push_str(t);
                    }
                }
                "reasoning" => {
                    if let Some(r) = v.pointer("/item/text").and_then(|x| x.as_str()) {
                        ev.reasoning_delta.push_str(r);
                    }
                }
                "command_execution" | "file_change" | "mcp_tool_call" => {
                    ev.tool_calls += 1;
                }
                _ => {}
            }
        }
        "turn.completed" => {
            ev.tokens_in = v.pointer("/usage/input_tokens").and_then(|x| x.as_u64());
            ev.tokens_out = v.pointer("/usage/output_tokens").and_then(|x| x.as_u64());
        }
        "error" | "turn.failed" => {
            ev.is_error = true;
            if let Some(msg) = v.get("message").and_then(|x| x.as_str()) {
                ev.final_result = Some(msg.to_string());
            }
        }
        _ => {}
    }

    Some(ev)
}

/// Parses one JSON line emitted by `opencode run --format json`.
pub fn parse_opencode_json_line(line: &str) -> Option<ParsedCliEvent> {
    let v: Value = serde_json::from_str(line.trim()).ok()?;
    let mut ev = ParsedCliEvent::default();

    if let Some(sid) = v.get("sessionID").and_then(|x| x.as_str()) {
        ev.session_id = Some(sid.to_string());
    }
    match v.get("type").and_then(|x| x.as_str()).unwrap_or("") {
        "text" => {
            if let Some(t) = v
                .pointer("/part/text")
                .or_else(|| v.get("text"))
                .and_then(|x| x.as_str())
            {
                ev.text_delta.push_str(t);
            }
        }
        "tool_use" => {
            ev.tool_calls += 1;
        }
        "step_finish" => {
            ev.tokens_in = v.pointer("/part/tokens/input").and_then(|x| x.as_u64());
            ev.tokens_out = v.pointer("/part/tokens/output").and_then(|x| x.as_u64());
        }
        _ => {}
    }
    Some(ev)
}

fn build_cli_command(
    platform: AgentPlatformKind,
    bin: &Path,
    req: &AgentDriverRequest,
) -> (Command, &'static str) {
    let full_prompt = if req.system_prompt.trim().is_empty() {
        req.user_prompt.clone()
    } else {
        format!(
            "[MapleOS Role Context]\n{}\n\n[Task]\n{}",
            req.system_prompt.trim(),
            req.user_prompt.trim()
        )
    };

    let is_js_shim = bin
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "js" | "mjs" | "cjs"));

    let mut cmd = if is_js_shim {
        let mut c = Command::new("node");
        c.arg(bin);
        c
    } else {
        Command::new(bin)
    };

    let driver_kind = match platform {
        AgentPlatformKind::ClaudeCode => {
            cmd.args(["-p", "--output-format", "stream-json", "--verbose"]);
            if let Some(ref sid) = req.resume_session_id {
                if !sid.trim().is_empty() {
                    cmd.args(["--resume", sid.trim()]);
                }
            }
            if let Some(ref m) = req.model_override {
                if !m.trim().is_empty() {
                    cmd.args(["--model", m.trim()]);
                }
            }
            cmd.arg(&full_prompt);
            "cli_claude_stream_json"
        }
        AgentPlatformKind::Codex => {
            cmd.args(["exec", "--json"]);
            if let Some(ref m) = req.model_override {
                if !m.trim().is_empty() {
                    cmd.args(["--model", m.trim()]);
                }
            }
            cmd.arg(&full_prompt);
            "cli_codex_json"
        }
        AgentPlatformKind::OpenCode => {
            cmd.args(["run", "--format", "json"]);
            if let Some(ref m) = req.model_override {
                if !m.trim().is_empty() {
                    cmd.args(["--model", m.trim()]);
                }
            }
            cmd.arg(&full_prompt);
            "cli_opencode_json"
        }
        _ => "cli_generic",
    };

    cmd.current_dir(&req.workspace_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    #[cfg(target_os = "windows")]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    (cmd, driver_kind)
}

pub async fn run_cli_agent_turn<F>(
    state: &AppState,
    req: &AgentDriverRequest,
    bin: &Path,
    inbox: &InboxQueue,
    on_delta: F,
) -> Result<AgentDriverOutcome, String>
where
    F: Fn(DriverStreamDelta) + Send + Sync + 'static,
{
    if inbox.is_cancelled() {
        return Ok(AgentDriverOutcome {
            content: String::new(),
            reasoning: None,
            model_used: req
                .model_override
                .clone()
                .unwrap_or_else(|| req.platform.as_str().to_string()),
            driver_kind: format!("cli_{}", req.platform.as_str()),
            worktree_path: req.workspace_dir.to_string_lossy().to_string(),
            agent_session_id: req.resume_session_id.clone(),
            mutated_files: Vec::new(),
            artifact_delta: 0,
            tool_calls_executed: 0,
            steps_executed: 0,
            tokens_in: None,
            tokens_out: None,
            cancelled: true,
        });
    }

    // Acquire exclusive workspace lease to prevent concurrent edits to the same worktree/repo
    let resource = WorkspaceLeaseRegistry::canonical_workspace_resource(&req.workspace_dir);
    let _lease_guard = state
        .agent_runtime
        .leases
        .acquire_wait(
            &resource,
            &req.actor_id,
            &format!("cli:{}", req.platform.as_str()),
            Duration::from_secs(180),
            Duration::from_secs(15),
        )
        .await?;

    let before_git = snapshot_git_fingerprint(&req.workspace_dir);
    let (mut cmd, driver_kind) = build_cli_command(req.platform, bin, req);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("spawn {} CLI failed: {e}", req.platform.as_str()))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "failed to capture CLI stdout".to_string())?;
    let stderr = child.stderr.take();

    let stderr_task = tokio::spawn(async move {
        let mut buf = String::new();
        if let Some(err) = stderr {
            let mut reader = BufReader::new(err);
            let mut line = String::new();
            while reader.read_line(&mut line).await.unwrap_or(0) > 0 {
                if buf.len() < 8192 {
                    buf.push_str(&line);
                }
                line.clear();
            }
        }
        buf
    });

    let mut reader = BufReader::new(stdout);
    let mut line = String::new();
    let mut accumulated_text = String::new();
    let mut accumulated_reasoning = String::new();
    let mut final_result: Option<String> = None;
    let mut agent_session_id = req.resume_session_id.clone();
    let mut model_used = req
        .model_override
        .clone()
        .unwrap_or_else(|| req.platform.as_str().to_string());
    let mut tool_calls_executed = 0u32;
    let mut tokens_in: Option<u64> = None;
    let mut tokens_out: Option<u64> = None;
    let mut stream_error = false;
    let mut cancelled = false;

    loop {
        if inbox.is_cancelled() {
            let _ = child.kill().await;
            cancelled = true;
            break;
        }
        line.clear();
        let read_res = tokio::time::timeout(Duration::from_millis(120), reader.read_line(&mut line)).await;
        match read_res {
            Ok(Ok(0)) => break,
            Ok(Ok(_)) => {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let parsed = match req.platform {
                    AgentPlatformKind::ClaudeCode => parse_claude_stream_json_line(trimmed),
                    AgentPlatformKind::Codex => parse_codex_json_line(trimmed),
                    AgentPlatformKind::OpenCode => parse_opencode_json_line(trimmed),
                    _ => None,
                };
                if let Some(ev) = parsed {
                    if ev.session_id.is_some() {
                        agent_session_id = ev.session_id;
                    }
                    if let Some(m) = ev.model {
                        model_used = m;
                    }
                    tool_calls_executed = tool_calls_executed.saturating_add(ev.tool_calls);
                    if ev.tokens_in.is_some() {
                        tokens_in = ev.tokens_in;
                    }
                    if ev.tokens_out.is_some() {
                        tokens_out = ev.tokens_out;
                    }
                    if ev.is_error {
                        stream_error = true;
                    }
                    if let Some(res_text) = ev.final_result {
                        final_result = Some(res_text);
                    }
                    if !ev.text_delta.is_empty() || !ev.reasoning_delta.is_empty() {
                        accumulated_text.push_str(&ev.text_delta);
                        accumulated_reasoning.push_str(&ev.reasoning_delta);
                        on_delta(DriverStreamDelta {
                            content: ev.text_delta,
                            reasoning: ev.reasoning_delta,
                        });
                    }
                } else {
                    // Non-JSON plain text line fallback
                    accumulated_text.push_str(trimmed);
                    accumulated_text.push('\n');
                    on_delta(DriverStreamDelta {
                        content: format!("{trimmed}\n"),
                        reasoning: String::new(),
                    });
                }
            }
            Ok(Err(e)) => return Err(format!("read CLI stdout failed: {e}")),
            Err(_) => {
                // Poll tick to re-check cancellation
                if let Ok(Some(_)) = child.try_wait() {
                    break;
                }
            }
        }
    }

    let status = child
        .wait()
        .await
        .map_err(|e| format!("wait CLI process failed: {e}"))?;
    let stderr_text = stderr_task.await.unwrap_or_default();

    let after_git = snapshot_git_fingerprint(&req.workspace_dir);
    let mutated_files = diff_git_fingerprints(&before_git, &after_git);
    let artifact_delta = mutated_files.len() as u32;

    let final_text = if !accumulated_text.trim().is_empty() {
        accumulated_text.trim().to_string()
    } else if let Some(res) = final_result {
        res
    } else {
        String::new()
    };

    if !cancelled && (!status.success() || stream_error) && final_text.is_empty() {
        return Err(format!(
            "{} CLI exited with {:?}: {}",
            req.platform.as_str(),
            status.code(),
            stderr_text.trim()
        ));
    }

    Ok(AgentDriverOutcome {
        content: final_text,
        reasoning: (!accumulated_reasoning.is_empty()).then_some(accumulated_reasoning),
        model_used,
        driver_kind: driver_kind.to_string(),
        worktree_path: req.workspace_dir.to_string_lossy().to_string(),
        agent_session_id,
        mutated_files,
        artifact_delta,
        tool_calls_executed,
        steps_executed: 1,
        tokens_in,
        tokens_out,
        cancelled,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_claude_codex_and_opencode_structured_ndjson() {
        let c1 = parse_claude_stream_json_line(
            r#"{"type":"system","session_id":"sess_cl_1","model":"claude-sonnet-4-5"}"#,
        )
        .unwrap();
        assert_eq!(c1.session_id.as_deref(), Some("sess_cl_1"));
        assert_eq!(c1.model.as_deref(), Some("claude-sonnet-4-5"));

        let c2 = parse_claude_stream_json_line(
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Write"},{"type":"text","text":"Patched auth.rs"}],"usage":{"input_tokens":120,"output_tokens":45}}}"#,
        )
        .unwrap();
        assert_eq!(c2.tool_calls, 1);
        assert_eq!(c2.text_delta, "Patched auth.rs");
        assert_eq!(c2.tokens_in, Some(120));

        let x1 = parse_codex_json_line(r#"{"type":"thread.started","thread_id":"thr_cdx_9"}"#).unwrap();
        assert_eq!(x1.session_id.as_deref(), Some("thr_cdx_9"));
        let x2 = parse_codex_json_line(
            r#"{"type":"item.completed","item":{"type":"agent_message","text":"Tests green"}}"#,
        )
        .unwrap();
        assert_eq!(x2.text_delta, "Tests green");

        let o1 = parse_opencode_json_line(
            r#"{"type":"text","sessionID":"oc_7","part":{"text":"Refactored handler"}}"#,
        )
        .unwrap();
        assert_eq!(o1.session_id.as_deref(), Some("oc_7"));
        assert_eq!(o1.text_delta, "Refactored handler");
    }
}
