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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledCliInfo {
    pub id: String,
    pub label: String,
    pub installed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binary_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_model: Option<String>,
    pub models: Vec<String>,
}

const SUPPORTED_CLIENTS: &[&str] = &["claude", "codex", "opencode", "gemini", "qwen", "dsh"];

pub fn normalize_cli_client(client: &str) -> String {
    match client.trim().to_ascii_lowercase().as_str() {
        "claude-code" | "claude_code" => "claude".to_string(),
        "deepseek" | "deepseek-harness" | "deepseek_harness" => "dsh".to_string(),
        other => other.to_string(),
    }
}

pub fn is_supported_cli_client(client: &str) -> bool {
    let norm = normalize_cli_client(client);
    SUPPORTED_CLIENTS.contains(&norm.as_str())
}

/// Resolves a CLI binary name on `PATH` (handling `.EXE` / `.CMD` / `.BAT` shims on Windows).
pub fn resolve_cli_binary(binary: &str) -> Option<PathBuf> {
    let p = Path::new(binary);
    if p.is_absolute() && p.is_file() {
        return Some(p.to_path_buf());
    }
    let path_var = std::env::var_os("PATH")?;
    #[cfg(target_os = "windows")]
    let exts: Vec<String> = {
        let raw = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".to_string());
        raw.split(';')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    };

    for dir in std::env::split_paths(&path_var) {
        let direct = dir.join(binary);
        if direct.is_file() {
            return Some(direct);
        }
        #[cfg(target_os = "windows")]
        {
            if p.extension().is_none() {
                for ext in &exts {
                    let cand = dir.join(format!("{binary}{ext}"));
                    if cand.is_file() {
                        return Some(cand);
                    }
                    let cand_lower = dir.join(format!("{binary}{}", ext.to_ascii_lowercase()));
                    if cand_lower.is_file() {
                        return Some(cand_lower);
                    }
                }
            }
        }
    }
    None
}

/// Detects which supported Agent CLIs are installed on this host alongside curated model presets.
pub fn detect_installed_clis() -> Vec<InstalledCliInfo> {
    let specs: &[(&str, &str, &str, &[&str])] = &[
        (
            "claude",
            "Claude Code",
            "claude-sonnet-4-5",
            &["claude-sonnet-4-5", "claude-opus-4-1", "claude-haiku-4-5"],
        ),
        (
            "codex",
            "Codex CLI",
            "gpt-5.3-codex",
            &["gpt-5.3-codex", "gpt-5-codex", "o4-mini"],
        ),
        (
            "opencode",
            "OpenCode",
            "anthropic/claude-sonnet-4-5",
            &[
                "anthropic/claude-sonnet-4-5",
                "openai/gpt-5",
                "deepseek/deepseek-chat",
            ],
        ),
        (
            "gemini",
            "Gemini CLI",
            "gemini-2.5-pro",
            &["gemini-2.5-pro", "gemini-2.5-flash"],
        ),
        (
            "qwen",
            "Qwen Code",
            "qwen3-coder-plus",
            &["qwen3-coder-plus", "qwen-max"],
        ),
        (
            "dsh",
            "DeepSeek Harness (DSH)",
            "deepseek-chat",
            &["deepseek-chat", "deepseek-reasoner"],
        ),
    ];

    specs
        .iter()
        .map(|(id, label, def_model, models)| {
            let resolved = resolve_cli_binary(id);
            InstalledCliInfo {
                id: (*id).to_string(),
                label: (*label).to_string(),
                installed: resolved.is_some(),
                binary_path: resolved.map(|p| p.to_string_lossy().into_owned()),
                default_model: Some((*def_model).to_string()),
                models: models.iter().map(|s| (*s).to_string()).collect(),
            }
        })
        .collect()
}

/// Resolves binary & arguments for launching/resuming an Agent CLI while strictly upholding
/// Double-Zero-Interference: never reads, writes, or injects any `*_API_KEY` or provider configs.
pub fn build_launch_spec(
    client: &str,
    repo_path: &Path,
    prompt: &str,
    resume_session_id: Option<&str>,
) -> Result<CliLaunchSpec, String> {
    build_launch_spec_with_options(client, repo_path, prompt, resume_session_id, None, None, None)
}

#[allow(clippy::too_many_arguments)]
pub fn build_launch_spec_with_options(
    client: &str,
    repo_path: &Path,
    prompt: &str,
    resume_session_id: Option<&str>,
    model: Option<&str>,
    reasoning_effort: Option<&str>,
    system_notes: Option<&str>,
) -> Result<CliLaunchSpec, String> {
    let clean_client = normalize_cli_client(client);
    if !is_supported_cli_client(&clean_client) {
        return Err(format!("unsupported T3 CLI client `{client}`"));
    }
    let clean_prompt = prompt.trim();
    let clean_resume = resume_session_id.map(str::trim).filter(|s| !s.is_empty());
    if clean_prompt.is_empty() && clean_resume.is_none() {
        return Err("prompt or resumeSessionId is required to launch session".to_string());
    }
    let clean_model = model.map(str::trim).filter(|s| !s.is_empty());
    let clean_effort = reasoning_effort.map(str::trim).filter(|s| !s.is_empty());
    let clean_notes = system_notes.map(str::trim).filter(|s| !s.is_empty());

    let binary = clean_client.clone();
    let mut args = Vec::new();

    match clean_client.as_str() {
        "claude" => {
            if let Some(res) = clean_resume {
                args.push("--resume".to_string());
                args.push(res.to_string());
            }
            if let Some(m) = clean_model {
                args.push("--model".to_string());
                args.push(m.to_string());
            }
            if let Some(notes) = clean_notes {
                args.push("--append-system-prompt".to_string());
                args.push(notes.to_string());
            }
            if !clean_prompt.is_empty() {
                args.push("-p".to_string());
                args.push(clean_prompt.to_string());
                args.push("--output-format".to_string());
                args.push("text".to_string());
            }
        }
        "codex" => {
            args.push("exec".to_string());
            if let Some(res) = clean_resume {
                args.push("resume".to_string());
                args.push(res.to_string());
            }
            if let Some(m) = clean_model {
                args.push("--model".to_string());
                args.push(m.to_string());
            }
            if let Some(eff) = clean_effort {
                args.push("-c".to_string());
                args.push(format!("model_reasoning_effort={eff}"));
            }
            if !clean_prompt.is_empty() {
                args.push(clean_prompt.to_string());
            }
        }
        "opencode" => {
            args.push("run".to_string());
            if let Some(res) = clean_resume {
                let clean_id = res.strip_prefix("opencode:").unwrap_or(res);
                args.push("--session".to_string());
                args.push(clean_id.to_string());
            }
            if let Some(m) = clean_model {
                args.push("--model".to_string());
                args.push(m.to_string());
            }
            if !clean_prompt.is_empty() {
                args.push(clean_prompt.to_string());
            }
        }
        "gemini" | "qwen" => {
            if let Some(m) = clean_model {
                args.push("--model".to_string());
                args.push(m.to_string());
            }
            if let Some(res) = clean_resume {
                args.push("--resume".to_string());
                args.push(res.to_string());
            }
            if !clean_prompt.is_empty() {
                args.push("-p".to_string());
                args.push(clean_prompt.to_string());
            }
        }
        "dsh" => {
            if let Some(res) = clean_resume {
                args.push("--session".to_string());
                args.push(res.to_string());
            }
            if let Some(m) = clean_model {
                args.push("--model".to_string());
                args.push(m.to_string());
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

    let exe = resolve_cli_binary(&spec.binary).unwrap_or_else(|| PathBuf::from(&spec.binary));
    let mut cmd = Command::new(&exe);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_clean_cli_specs_with_model_passthrough_and_aliases() {
        let cwd = std::env::temp_dir();
        let dsh = build_launch_spec_with_options(
            "deepseek",
            &cwd,
            "audit",
            None,
            Some("deepseek-reasoner"),
            None,
            None,
        )
        .unwrap();
        assert_eq!(dsh.client, "dsh");
        assert_eq!(dsh.binary, "dsh");
        assert!(dsh.args.windows(2).any(|w| w == ["--model", "deepseek-reasoner"]));

        let codex = build_launch_spec_with_options(
            "codex",
            &cwd,
            "fix test",
            Some("th_1"),
            Some("gpt-5.3-codex"),
            Some("high"),
            None,
        )
        .unwrap();
        assert_eq!(codex.args[0], "exec");
        assert_eq!(codex.args[1], "resume");
        assert_eq!(codex.args[2], "th_1");
        assert!(codex.args.contains(&"fix test".to_string()));
        assert!(codex.args.contains(&"model_reasoning_effort=high".to_string()));

        let oc = build_launch_spec_with_options(
            "opencode",
            &cwd,
            "explain",
            Some("opencode:s9"),
            Some("anthropic/claude-sonnet-4-5"),
            None,
            None,
        )
        .unwrap();
        assert_eq!(oc.args[0], "run");
        assert!(oc.args.windows(2).any(|w| w == ["--session", "s9"]));
        assert!(oc
            .args
            .windows(2)
            .any(|w| w == ["--model", "anthropic/claude-sonnet-4-5"]));
    }
}
