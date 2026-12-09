use std::path::Path;
use std::process::Command;

fn opencode_command() -> Vec<String> {
    std::env::var("MAGPIE_AGENTS_OPENCODE_CMD")
        .unwrap_or_else(|_| "opencode".to_string())
        .split_whitespace()
        .map(ToString::to_string)
        .collect()
}

/// Sends a message or starts an OpenCode CLI run, strictly inheriting user env without touching API keys.
pub fn run_opencode_headless(
    session_id: Option<&str>,
    folder: Option<&Path>,
    text: &str,
) -> Result<String, String> {
    let parts = opencode_command();
    let Some((bin, base)) = parts.split_first() else {
        return Err("empty opencode command".to_string());
    };
    let mut cmd = Command::new(bin);
    cmd.args(base).arg("run");
    if let Some(sid) = session_id {
        let clean = sid.strip_prefix("opencode:").unwrap_or(sid);
        if !clean.is_empty() {
            cmd.args(["--session", clean]);
        }
    }
    cmd.arg(text);
    if let Some(dir) = folder.filter(|p| p.exists()) {
        cmd.current_dir(dir);
    }

    let out = cmd
        .output()
        .map_err(|e| format!("failed to launch opencode CLI: {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!(
            "opencode exited with {}: {}",
            out.status,
            stderr.trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}
