//! Replaceable Execution Host Seam (`ExecHost`) & Read-Before-Edit Tracker (`ReadTracker`).
//!
//! By abstracting `fs` and `shell` behind `ExecHost`, the exact same `AgentKernel` and `ToolPipeline`
//! can run seamlessly against `LocalExecHost`, future `SshExecHost`, `MeshRemoteExecHost`, or
//! `AndroidCompanionExecHost` without forking a single tool definition.

use std::collections::HashSet;
use std::fs;
use std::future::Future;
use std::path::{Component, Path, PathBuf};
use std::pin::Pin;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecCommandOutput {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
}

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

pub trait ExecHost: Send + Sync {
    fn host_id(&self) -> &str;
    fn workspace_root(&self) -> &Path;

    fn read_file(&self, rel_or_abs: &str, start_line: Option<usize>, end_line: Option<usize>) -> BoxFuture<'_, Result<(PathBuf, String), String>>;
    fn write_file(&self, rel_or_abs: &str, content: &str, append: bool) -> BoxFuture<'_, Result<PathBuf, String>>;
    fn list_dir(&self, rel_or_abs: &str, max_entries: usize) -> BoxFuture<'_, Result<Vec<String>, String>>;
    fn run_command(&self, command: &str, cwd: Option<&str>, timeout: Duration) -> BoxFuture<'_, Result<ExecCommandOutput, String>>;
}

/// Tracks canonical file paths read during a session to enforce `fs/write-intent` (read-before-edit).
#[derive(Debug, Clone, Default)]
pub struct ReadTracker {
    read_paths: Arc<Mutex<HashSet<String>>>,
}

impl ReadTracker {
    pub fn new() -> Self {
        Self::default()
    }

    fn norm_key(path: &Path) -> String {
        let canon = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let raw = canon.to_string_lossy().replace('\\', "/");
        #[cfg(windows)]
        {
            raw.to_ascii_lowercase()
        }
        #[cfg(not(windows))]
        {
            raw
        }
    }

    pub fn mark_read(&self, path: &Path) {
        if let Ok(mut g) = self.read_paths.lock() {
            g.insert(Self::norm_key(path));
        }
    }

    pub fn was_read(&self, path: &Path) -> bool {
        self.read_paths
            .lock()
            .map(|g| g.contains(&Self::norm_key(path)))
            .unwrap_or(false)
    }
}

pub fn path_is_within(child: &Path, root: &Path) -> bool {
    let c = child.to_string_lossy().replace('\\', "/");
    let r = root.to_string_lossy().replace('\\', "/");
    #[cfg(windows)]
    let (c, r) = (c.to_ascii_lowercase(), r.to_ascii_lowercase());
    let r_trim = r.trim_end_matches('/');
    c == r_trim || c.starts_with(&format!("{r_trim}/"))
}

pub fn resolve_contained_path(workspace_root: &Path, raw: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("path must not be empty".to_string());
    }
    let root_canon = fs::canonicalize(workspace_root).unwrap_or_else(|_| workspace_root.to_path_buf());
    let candidate = PathBuf::from(trimmed);
    let joined = if candidate.is_absolute() {
        candidate
    } else {
        root_canon.join(candidate)
    };

    // Normalize lexical components without allowing traversal escape
    let mut normalized = PathBuf::new();
    for comp in joined.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !normalized.pop() {
                    return Err(format!("PATH_TRAVERSAL_BLOCKED: `{raw}`"));
                }
            }
            other => normalized.push(other),
        }
    }

    // Canonicalize existing ancestor to prevent symlink escape
    let mut cursor = normalized.as_path();
    let mut tail = Vec::new();
    while !cursor.exists() {
        let Some(name) = cursor.file_name() else {
            break;
        };
        tail.push(name.to_os_string());
        let Some(parent) = cursor.parent() else {
            break;
        };
        cursor = parent;
    }
    let mut resolved = fs::canonicalize(cursor).unwrap_or_else(|_| cursor.to_path_buf());
    for part in tail.into_iter().rev() {
        resolved.push(part);
    }

    if !path_is_within(&resolved, &root_canon) {
        return Err(format!(
            "WORKSPACE_BOUNDARY_DENIED: `{}` is outside workspace `{}`",
            resolved.display(),
            root_canon.display()
        ));
    }
    Ok(resolved)
}

/// Native local workstation `ExecHost` strictly contained within `workspace_root`.
#[derive(Debug, Clone)]
pub struct LocalExecHost {
    host_id: String,
    workspace_root: PathBuf,
}

impl LocalExecHost {
    pub fn new(host_id: impl Into<String>, workspace_root: PathBuf) -> Self {
        let canon = fs::canonicalize(&workspace_root).unwrap_or(workspace_root);
        Self {
            host_id: host_id.into(),
            workspace_root: canon,
        }
    }
}

impl ExecHost for LocalExecHost {
    fn host_id(&self) -> &str {
        &self.host_id
    }

    fn workspace_root(&self) -> &Path {
        &self.workspace_root
    }

    fn read_file(
        &self,
        rel_or_abs: &str,
        start_line: Option<usize>,
        end_line: Option<usize>,
    ) -> BoxFuture<'_, Result<(PathBuf, String), String>> {
        let raw = rel_or_abs.to_string();
        Box::pin(async move {
            let resolved = resolve_contained_path(&self.workspace_root, &raw)?;
            let text = fs::read_to_string(&resolved)
                .map_err(|e| format!("read `{}` failed: {e}", resolved.display()))?;
            if start_line.is_none() && end_line.is_none() {
                return Ok((resolved, text));
            }
            let s = start_line.unwrap_or(1).max(1);
            let e = end_line.unwrap_or(usize::MAX).max(s);
            let sliced: Vec<String> = text
                .lines()
                .enumerate()
                .filter_map(|(idx, line)| {
                    let ln = idx + 1;
                    (ln >= s && ln <= e).then(|| format!("{ln}: {line}"))
                })
                .collect();
            Ok((resolved, sliced.join("\n")))
        })
    }

    fn write_file(
        &self,
        rel_or_abs: &str,
        content: &str,
        append: bool,
    ) -> BoxFuture<'_, Result<PathBuf, String>> {
        let raw = rel_or_abs.to_string();
        let data = content.to_string();
        Box::pin(async move {
            let resolved = resolve_contained_path(&self.workspace_root, &raw)?;
            if let Some(parent) = resolved.parent() {
                fs::create_dir_all(parent).map_err(|e| format!("create parent dir failed: {e}"))?;
            }
            if append && resolved.exists() {
                use std::io::Write;
                let mut f = fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&resolved)
                    .map_err(|e| format!("open `{}` failed: {e}", resolved.display()))?;
                f.write_all(data.as_bytes())
                    .map_err(|e| format!("append `{}` failed: {e}", resolved.display()))?;
            } else {
                fs::write(&resolved, data.as_bytes())
                    .map_err(|e| format!("write `{}` failed: {e}", resolved.display()))?;
            }
            Ok(resolved)
        })
    }

    fn list_dir(
        &self,
        rel_or_abs: &str,
        max_entries: usize,
    ) -> BoxFuture<'_, Result<Vec<String>, String>> {
        let raw = rel_or_abs.to_string();
        Box::pin(async move {
            let target = if raw.trim().is_empty() || raw.trim() == "." {
                self.workspace_root.clone()
            } else {
                resolve_contained_path(&self.workspace_root, &raw)?
            };
            let rd = fs::read_dir(&target)
                .map_err(|e| format!("list_dir `{}` failed: {e}", target.display()))?;
            let mut entries = Vec::new();
            for entry in rd.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if matches!(name.as_str(), ".git" | "node_modules" | "target") {
                    continue;
                }
                let tag = if entry.path().is_dir() { "[DIR]" } else { "[FILE]" };
                entries.push(format!("{tag} {name}"));
                if entries.len() >= max_entries.clamp(1, 500) {
                    break;
                }
            }
            entries.sort();
            Ok(entries)
        })
    }

    fn run_command(
        &self,
        command: &str,
        cwd: Option<&str>,
        timeout: Duration,
    ) -> BoxFuture<'_, Result<ExecCommandOutput, String>> {
        let cmd_str = command.to_string();
        let cwd_opt = cwd.map(str::to_string);
        Box::pin(async move {
            let work_dir = match cwd_opt.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                Some(rel) => resolve_contained_path(&self.workspace_root, rel)?,
                None => self.workspace_root.clone(),
            };

            #[cfg(target_os = "windows")]
            let mut proc = {
                let mut c = Command::new("cmd");
                c.args(["/C", &cmd_str]);
                c
            };
            #[cfg(not(target_os = "windows"))]
            let mut proc = {
                let mut c = Command::new("sh");
                c.args(["-c", &cmd_str]);
                c
            };

            proc.current_dir(&work_dir)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .kill_on_drop(true);

            let child = proc
                .spawn()
                .map_err(|e| format!("spawn command failed: {e}"))?;

            match tokio::time::timeout(timeout, child.wait_with_output()).await {
                Ok(Ok(out)) => Ok(ExecCommandOutput {
                    exit_code: out.status.code().unwrap_or(-1),
                    stdout: String::from_utf8_lossy(&out.stdout).to_string(),
                    stderr: String::from_utf8_lossy(&out.stderr).to_string(),
                    timed_out: false,
                }),
                Ok(Err(e)) => Err(format!("wait command failed: {e}")),
                Err(_) => Ok(ExecCommandOutput {
                    exit_code: -1,
                    stdout: String::new(),
                    stderr: format!("command timed out after {}ms", timeout.as_millis()),
                    timed_out: true,
                }),
            }
        })
    }
}
