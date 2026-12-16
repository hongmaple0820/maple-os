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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeCapabilities {
    pub can_spawn_managed: bool,
    pub can_resume_session: bool,
    pub supports_structured_chat: bool,
    pub supports_bidirectional_ask: bool,
    pub supports_model_passthrough: bool,
    pub supports_reasoning_effort: bool,
    pub truth_source: String,
    #[serde(default)]
    pub limitations: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledCliInfo {
    pub id: String,
    pub label: String,
    pub adapter_kind: String,
    pub installed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binary_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_model: Option<String>,
    pub models: Vec<String>,
    pub capabilities: RuntimeCapabilities,
}

const SUPPORTED_CLIENTS: &[&str] = &[
    "claude",
    "codex",
    "opencode",
    "gemini",
    "qwen",
    "dsh",
    "hermes",
    "agy",
];

pub fn normalize_cli_client(client: &str) -> String {
    match client.trim().to_ascii_lowercase().as_str() {
        "claude-code" | "claude_code" => "claude".to_string(),
        "deepseek" | "deepseek-harness" | "deepseek_harness" => "dsh".to_string(),
        "hermes-agent" | "hermes_agent" => "hermes".to_string(),
        "antigravity" | "antigravity-cli" | "antigravity_cli" => "agy".to_string(),
        "mcp" | "mcp_agent" | "mcp-agent" | "external-mcp" => "mcp-agent".to_string(),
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

/// Returns the honest, platform-specific capability matrix for a known runtime ID.
pub fn runtime_capabilities_for(runtime_id: &str) -> RuntimeCapabilities {
    match normalize_cli_client(runtime_id).as_str() {
        "claude" => RuntimeCapabilities {
            can_spawn_managed: true,
            can_resume_session: true,
            supports_structured_chat: true,
            supports_bidirectional_ask: true,
            supports_model_passthrough: true,
            supports_reasoning_effort: false,
            truth_source: "events".to_string(),
            limitations: vec![
                "Reasoning effort flag is not exposed via CLI passthrough".to_string(),
            ],
        },
        "codex" => RuntimeCapabilities {
            can_spawn_managed: true,
            can_resume_session: true,
            supports_structured_chat: true,
            supports_bidirectional_ask: true,
            supports_model_passthrough: true,
            supports_reasoning_effort: true,
            truth_source: "events".to_string(),
            limitations: Vec::new(),
        },
        "dsh" => RuntimeCapabilities {
            can_spawn_managed: true,
            can_resume_session: true,
            supports_structured_chat: true,
            supports_bidirectional_ask: true,
            supports_model_passthrough: true,
            supports_reasoning_effort: false,
            truth_source: "tap".to_string(),
            limitations: vec![
                "Reasoning effort uses model selection (deepseek-reasoner)".to_string(),
            ],
        },
        "opencode" => RuntimeCapabilities {
            can_spawn_managed: true,
            can_resume_session: true,
            supports_structured_chat: true,
            supports_bidirectional_ask: false,
            supports_model_passthrough: true,
            supports_reasoning_effort: false,
            truth_source: "transcript".to_string(),
            limitations: vec![
                "No live bidirectional approval hook; status derived from session transcript"
                    .to_string(),
            ],
        },
        "gemini" => RuntimeCapabilities {
            can_spawn_managed: true,
            can_resume_session: true,
            supports_structured_chat: false,
            supports_bidirectional_ask: false,
            supports_model_passthrough: true,
            supports_reasoning_effort: false,
            truth_source: "transcript".to_string(),
            limitations: vec![
                "No bidirectional approval writeback; use PTY or Gateway tools for gated actions"
                    .to_string(),
            ],
        },
        "qwen" => RuntimeCapabilities {
            can_spawn_managed: true,
            can_resume_session: true,
            supports_structured_chat: false,
            supports_bidirectional_ask: false,
            supports_model_passthrough: true,
            supports_reasoning_effort: false,
            truth_source: "transcript".to_string(),
            limitations: vec![
                "No bidirectional approval writeback; monitored via session transcript".to_string(),
            ],
        },
        "hermes" => RuntimeCapabilities {
            can_spawn_managed: true,
            can_resume_session: true,
            supports_structured_chat: false,
            supports_bidirectional_ask: false,
            supports_model_passthrough: true,
            supports_reasoning_effort: false,
            truth_source: "transcript".to_string(),
            limitations: vec![
                "CLI supervision & log streaming supported; approval hooks depend on MapleOS MCP Gateway"
                    .to_string(),
            ],
        },
        "agy" => RuntimeCapabilities {
            can_spawn_managed: true,
            can_resume_session: false,
            supports_structured_chat: false,
            supports_bidirectional_ask: false,
            supports_model_passthrough: true,
            supports_reasoning_effort: false,
            truth_source: "transcript".to_string(),
            limitations: vec![
                "Official agy CLI route only (no internal LS hijacking); avoid concurrent agy sessions and use MCP Gateway for approvals"
                    .to_string(),
            ],
        },
        "mcp-agent" => RuntimeCapabilities {
            can_spawn_managed: false,
            can_resume_session: true,
            supports_structured_chat: false,
            supports_bidirectional_ask: true,
            supports_model_passthrough: false,
            supports_reasoning_effort: false,
            truth_source: "mcp".to_string(),
            limitations: vec![
                "Inbound external agent via Streamable HTTP POST /mcp; cannot be spawned locally by AgentSupervisor"
                    .to_string(),
            ],
        },
        _ => RuntimeCapabilities {
            can_spawn_managed: false,
            can_resume_session: false,
            supports_structured_chat: false,
            supports_bidirectional_ask: false,
            supports_model_passthrough: false,
            supports_reasoning_effort: false,
            truth_source: "mtime".to_string(),
            limitations: vec!["Read-only external runtime without native adapter".to_string()],
        },
    }
}

/// Detects which supported Agent CLIs and built-in MCP adapters are available on this host,
/// along with curated model presets and honest capability declarations.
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
        (
            "hermes",
            "Hermes Agent",
            "hermes-default",
            &["hermes-default", "claude-sonnet-4-5", "gpt-5"],
        ),
        (
            "agy",
            "Antigravity CLI (agy)",
            "gemini-2.5-pro",
            &["gemini-2.5-pro", "claude-sonnet-4-5"],
        ),
    ];

    let mut out: Vec<InstalledCliInfo> = specs
        .iter()
        .map(|(id, label, def_model, models)| {
            let resolved = resolve_cli_binary(id);
            InstalledCliInfo {
                id: (*id).to_string(),
                label: (*label).to_string(),
                adapter_kind: "cli".to_string(),
                installed: resolved.is_some(),
                binary_path: resolved.map(|p| p.to_string_lossy().into_owned()),
                default_model: Some((*def_model).to_string()),
                models: models.iter().map(|s| (*s).to_string()).collect(),
                capabilities: runtime_capabilities_for(id),
            }
        })
        .collect();

    out.push(InstalledCliInfo {
        id: "mcp-agent".to_string(),
        label: "External MCP Agent (POST /mcp)".to_string(),
        adapter_kind: "mcp".to_string(),
        installed: true,
        binary_path: Some("/mcp".to_string()),
        default_model: None,
        models: Vec::new(),
        capabilities: runtime_capabilities_for("mcp-agent"),
    });

    out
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
    if clean_client == "mcp-agent" {
        return Err(
            "mcp-agent connects inbound via Streamable HTTP POST /mcp and cannot be spawned as a local CLI process"
                .to_string(),
        );
    }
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
        "hermes" => {
            if let Some(res) = clean_resume {
                args.push("--resume".to_string());
                args.push(res.to_string());
            }
            if let Some(m) = clean_model {
                args.push("--model".to_string());
                args.push(m.to_string());
            }
            if !clean_prompt.is_empty() {
                args.push("-p".to_string());
                args.push(clean_prompt.to_string());
            }
        }
        "agy" => {
            if let Some(m) = clean_model {
                args.push("--model".to_string());
                args.push(m.to_string());
            }
            if !clean_prompt.is_empty() {
                args.push("-p".to_string());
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

        let hermes = build_launch_spec_with_options(
            "hermes-agent",
            &cwd,
            "inspect architecture",
            Some("hm_7"),
            Some("claude-sonnet-4-5"),
            None,
            None,
        )
        .unwrap();
        assert_eq!(hermes.client, "hermes");
        assert_eq!(hermes.binary, "hermes");
        assert!(hermes.args.windows(2).any(|w| w == ["--resume", "hm_7"]));
        assert!(hermes.args.windows(2).any(|w| w == ["-p", "inspect architecture"]));

        let agy = build_launch_spec_with_options(
            "antigravity",
            &cwd,
            "summarize diff",
            None,
            Some("gemini-2.5-pro"),
            None,
            None,
        )
        .unwrap();
        assert_eq!(agy.client, "agy");
        assert_eq!(agy.binary, "agy");
        assert!(agy.args.windows(2).any(|w| w == ["--model", "gemini-2.5-pro"]));

        let mcp_err = build_launch_spec_with_options("mcp-agent", &cwd, "hi", None, None, None, None)
            .unwrap_err();
        assert!(mcp_err.contains("POST /mcp"));
    }

    #[test]
    fn runtime_capability_matrix_declares_honest_limits_for_each_adapter() {
        let detected = detect_installed_clis();
        assert!(detected.iter().any(|c| c.id == "hermes" && c.adapter_kind == "cli"));
        assert!(detected.iter().any(|c| c.id == "agy" && c.adapter_kind == "cli"));
        let mcp = detected.iter().find(|c| c.id == "mcp-agent").unwrap();
        assert_eq!(mcp.adapter_kind, "mcp");
        assert!(!mcp.capabilities.can_spawn_managed);
        assert!(mcp.capabilities.supports_bidirectional_ask);
        assert_eq!(mcp.capabilities.truth_source, "mcp");

        let agy_caps = runtime_capabilities_for("agy");
        assert!(agy_caps.can_spawn_managed);
        assert!(!agy_caps.can_resume_session);
        assert!(!agy_caps.supports_bidirectional_ask);
        assert!(!agy_caps.limitations.is_empty());

        let codex_caps = runtime_capabilities_for("codex");
        assert!(codex_caps.supports_reasoning_effort);
        assert!(codex_caps.supports_bidirectional_ask);
    }
}
