use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CliLaunchSpec {
    pub client: String,
    pub binary: String,
    pub args: Vec<String>,
    pub cwd: String,
    pub double_zero_interference: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchedCliProcess {
    pub pid: u32,
    pub client: String,
    pub binary: String,
    pub cwd: String,
}

const SUPPORTED_CLIENTS: &[&str] = &["claude", "codex", "opencode", "gemini", "qwen", "dsh"];

pub fn is_supported_cli_client(client: &str) -> bool {
    SUPPORTED_CLIENTS.contains(&client.trim().to_ascii_lowercase().as_str())
}

/// Resolves binary & arguments for launching/resuming an Agent CLI while strictly upholding
/// Double-Zero-Interference: never reads, writes, or injects any `*_API_KEY` or provider configs.
pub fn build_launch_spec(
    client: &str,
    repo_path: &Path,
    prompt: &str,
    resume_session_id: Option<&str>,
) -> Result<CliLaunchSpec, String> {
    let clean_client = client.trim().to_ascii_lowercase();
    if !is_supported_cli_client(&clean_client) {
        return Err(format!("unsupported T3 CLI client `{client}`"));
    }
    let clean_prompt = prompt.trim();
    if clean_prompt.is_empty() && resume_session_id.is_none() {
        return Err("prompt or resumeSessionId is required to launch session".to_string());
    }

    let binary = match clean_client.as_str() {
        "claude" => "claude",
        "codex" => "codex",
        "opencode" => "opencode",
        "gemini" => "gemini",
        "qwen" => "qwen",
        "dsh" => "dsh",
        other => other,
    }
    .to_string();

    let mut args = Vec::new();
    match clean_client.as_str() {
        "claude" => {
            if let Some(res) = resume_session_id.filter(|s| !s.trim().is_empty()) {
                args.push("--resume".to_string());
                args.push(res.trim().to_string());
            }
            if !clean_prompt.is_empty() {
                args.push("-p".to_string());
                args.push(clean_prompt.to_string());
            }
        }
        "codex" => {
            if let Some(res) = resume_session_id.filter(|s| !s.trim().is_empty()) {
                args.push("resume".to_string());
                args.push(res.trim().to_string());
            } else if !clean_prompt.is_empty() {
                args.push(clean_prompt.to_string());
            }
        }
        "opencode" | "gemini" | "qwen" | "dsh" => {
            if let Some(res) = resume_session_id.filter(|s| !s.trim().is_empty()) {
                args.push("--session".to_string());
                args.push(res.trim().to_string());
            }
            if !clean_prompt.is_empty() {
                args.push(clean_prompt.to_string());
            }
        }
        _ => {}
    }

    Ok(CliLaunchSpec {
        client: clean_client,
        binary,
        args,
        cwd: repo_path.to_string_lossy().into_owned(),
        double_zero_interference: true,
    })
}

/// Spawns the configured Agent CLI process inheriting host environment without modifying provider keys.
pub fn spawn_cli_session(spec: &CliLaunchSpec) -> Result<LaunchedCliProcess, String> {
    let cwd = PathBuf::from(&spec.cwd);
    if !cwd.is_dir() {
        return Err(format!("launch cwd does not exist: {}", spec.cwd));
    }

    let mut cmd = Command::new(&spec.binary);
    cmd.args(&spec.args)
        .current_dir(&cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let child = cmd
        .spawn()
        .map_err(|e| format!("failed to spawn `{}`: {e}", spec.binary))?;

    Ok(LaunchedCliProcess {
        pid: child.id(),
        client: spec.client.clone(),
        binary: spec.binary.clone(),
        cwd: spec.cwd.clone(),
    })
}

pub fn interrupt_pid(pid: u32) -> Result<(), String> {
    if pid == 0 {
        return Err("invalid pid 0".to_string());
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let out = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("taskkill failed: {e}"))?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
        }
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let out = Command::new("kill")
            .args(["-TERM", &pid.to_string()])
            .output()
            .map_err(|e| format!("kill -TERM failed: {e}"))?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
        }
        Ok(())
    }
}
