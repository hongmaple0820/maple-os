use std::path::{Path, PathBuf};
use std::process::Command;

fn opencode_command() -> Vec<String> {
    std::env::var("MAGPIE_AGENTS_OPENCODE_CMD")
        .unwrap_or_else(|_| "opencode".to_string())
        .split_whitespace()
        .map(ToString::to_string)
        .collect()
}

fn resolve_bin(bin: &str) -> PathBuf {
    let p = Path::new(bin);
    if p.is_absolute() && p.is_file() {
        return p.to_path_buf();
    }
    if let Some(path_var) = std::env::var_os("PATH") {
        #[cfg(target_os = "windows")]
        let exts = [".EXE", ".CMD", ".BAT", ".COM"];
        for dir in std::env::split_paths(&path_var) {
            let direct = dir.join(bin);
            if direct.is_file() {
                return direct;
            }
            #[cfg(target_os = "windows")]
            if p.extension().is_none() {
                for ext in exts {
                    let cand = dir.join(format!("{bin}{ext}"));
                    if cand.is_file() {
                        return cand;
                    }
                    let cand_l = dir.join(format!("{bin}{}", ext.to_ascii_lowercase()));
                    if cand_l.is_file() {
                        return cand_l;
                    }
                }
            }
        }
    }
    PathBuf::from(bin)
}

/// Sends a message or starts an OpenCode CLI run, strictly inheriting user env without touching API keys.
pub fn run_opencode_headless(
    session_id: Option<&str>,
    folder: Option<&Path>,
    text: &str,
) -> Result<String, String> {
    run_opencode_headless_with_model(session_id, folder, text, None)
}

pub fn run_opencode_headless_with_model(
    session_id: Option<&str>,
    folder: Option<&Path>,
    text: &str,
    model: Option<&str>,
) -> Result<String, String> {
    let parts = opencode_command();
    let Some((bin, base)) = parts.split_first() else {
        return Err("empty opencode command".to_string());
    };
    let mut cmd = Command::new(resolve_bin(bin));
    cmd.args(base).arg("run");
    if let Some(sid) = session_id {
        let clean = sid.strip_prefix("opencode:").unwrap_or(sid);
        if !clean.is_empty() {
            cmd.args(["--session", clean]);
        }
    }
    if let Some(m) = model.map(str::trim).filter(|s| !s.is_empty()) {
        cmd.args(["--model", m]);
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
