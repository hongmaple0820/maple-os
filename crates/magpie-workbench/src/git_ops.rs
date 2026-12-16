use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TreeEntry {
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffLine {
    pub kind: String, // "hunk" | "add" | "del" | "ctx"
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffFile {
    pub path: String,
    pub status: String,
    pub additions: usize,
    pub deletions: usize,
    pub lines: Vec<DiffLine>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeInfo {
    pub slug: String,
    pub path: String,
    pub branch: String,
    pub head: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckpointEntry {
    pub git_ref: String,
    pub commit: String,
    pub session_id: String,
    pub seq: u64,
    pub message: String,
    pub created_at: String,
}

fn git_cmd(repo_root: &Path, args: &[&str], extra_env: &[(&str, &str)]) -> Result<Vec<u8>, String> {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(repo_root).args(args);
    for (k, v) in extra_env {
        cmd.env(k, v);
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = cmd
        .output()
        .map_err(|e| format!("failed spawning git {:?}: {e}", args))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let msg = if err.is_empty() {
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        } else {
            err
        };
        return Err(format!("git {:?} failed: {msg}", args));
    }
    Ok(out.stdout)
}

pub fn resolve_git_root(path: &Path) -> Result<PathBuf, String> {
    if !path.exists() {
        return Err(format!("repository path does not exist: {}", path.display()));
    }
    let out = git_cmd(path, &["rev-parse", "--show-toplevel"], &[])?;
    let s = String::from_utf8_lossy(&out).trim().to_string();
    Ok(PathBuf::from(s))
}

fn is_safe_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 64
        && slug
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        && !slug.contains("..")
}

pub fn list_file_tree(repo_root: &Path, max_entries: usize) -> Result<Vec<TreeEntry>, String> {
    let root = resolve_git_root(repo_root)?;
    let mut out = Vec::new();
    walk_tree(&root, &root, max_entries.clamp(10, 500), &mut out);
    Ok(out)
}

fn walk_tree(root: &Path, dir: &Path, cap: usize, out: &mut Vec<TreeEntry>) {
    if out.len() >= cap {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut sorted: Vec<_> = entries.flatten().collect();
    sorted.sort_by_key(|e| e.file_name());
    for entry in sorted {
        if out.len() >= cap {
            break;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if matches!(
            name.as_str(),
            ".git" | "node_modules" | "target" | ".magpie-worktrees" | "dist"
        ) {
            continue;
        }
        let full = entry.path();
        let is_dir = full.is_dir();
        let size = if is_dir {
            0
        } else {
            entry.metadata().map(|m| m.len()).unwrap_or(0)
        };
        if let Ok(rel) = full.strip_prefix(root) {
            out.push(TreeEntry {
                path: rel.to_string_lossy().replace('\\', "/"),
                is_dir,
                size,
            });
        }
        if is_dir {
            walk_tree(root, &full, cap, out);
        }
    }
}

pub fn list_worktrees(repo_root: &Path) -> Result<Vec<WorktreeInfo>, String> {
    let root = resolve_git_root(repo_root)?;
    let out = git_cmd(&root, &["worktree", "list", "--porcelain"], &[])?;
    let text = String::from_utf8_lossy(&out);
    let mut items = Vec::new();
    let mut cur_path: Option<String> = None;
    let mut cur_head = String::new();
    let mut cur_branch = String::new();

    for line in text.lines().chain(std::iter::once("")) {
        if line.is_empty() {
            if let Some(p) = cur_path.take() {
                let norm = p.replace('\\', "/");
                if norm.contains(".magpie-worktrees/") {
                    let slug = norm
                        .rsplit('/')
                        .next()
                        .unwrap_or_default()
                        .to_string();
                    items.push(WorktreeInfo {
                        slug,
                        path: p,
                        branch: std::mem::take(&mut cur_branch),
                        head: std::mem::take(&mut cur_head),
                    });
                } else {
                    cur_branch.clear();
                    cur_head.clear();
                }
            }
            continue;
        }
        if let Some(p) = line.strip_prefix("worktree ") {
            cur_path = Some(p.to_string());
        } else if let Some(h) = line.strip_prefix("HEAD ") {
            cur_head = h.to_string();
        } else if let Some(b) = line.strip_prefix("branch ") {
            cur_branch = b.strip_prefix("refs/heads/").unwrap_or(b).to_string();
        }
    }
    Ok(items)
}

pub fn create_worktree(
    repo_root: &Path,
    slug: &str,
    branch_name: Option<&str>,
) -> Result<WorktreeInfo, String> {
    if !is_safe_slug(slug) {
        return Err(format!("invalid worktree slug `{slug}`"));
    }
    let root = resolve_git_root(repo_root)?;
    let wt_dir = root.join(".magpie-worktrees").join(slug);
    if wt_dir.exists() {
        return Err(format!("worktree `{slug}` already exists"));
    }
    fs::create_dir_all(root.join(".magpie-worktrees"))
        .map_err(|e| format!("create .magpie-worktrees failed: {e}"))?;

    let branch = branch_name
        .map(str::trim)
        .filter(|s| !s.is_empty() && is_safe_slug(s))
        .map(str::to_string)
        .unwrap_or_else(|| format!("magpie-wt-{slug}"));

    let wt_str = wt_dir.to_string_lossy().into_owned();
    let _ = git_cmd(&root, &["worktree", "add", "-b", &branch, &wt_str], &[])?;
    let head_bytes = git_cmd(&wt_dir, &["rev-parse", "HEAD"], &[]).unwrap_or_default();
    let head = String::from_utf8_lossy(&head_bytes).trim().to_string();
    Ok(WorktreeInfo {
        slug: slug.to_string(),
        path: wt_str,
        branch,
        head,
    })
}

pub fn remove_worktree(repo_root: &Path, slug: &str) -> Result<(), String> {
    if !is_safe_slug(slug) {
        return Err(format!("invalid worktree slug `{slug}`"));
    }
    let root = resolve_git_root(repo_root)?;
    let wt_dir = root.join(".magpie-worktrees").join(slug);
    let wt_str = wt_dir.to_string_lossy().into_owned();
    git_cmd(&root, &["worktree", "remove", "--force", &wt_str], &[])?;
    let branch = format!("magpie-wt-{slug}");
    let _ = git_cmd(&root, &["branch", "-D", &branch], &[]);
    Ok(())
}

pub fn compute_line_diff(repo_root: &Path) -> Result<Vec<DiffFile>, String> {
    let root = resolve_git_root(repo_root)?;
    let has_head = git_cmd(&root, &["rev-parse", "--verify", "HEAD"], &[]).is_ok();
    let raw_diff = if has_head {
        git_cmd(&root, &["diff", "--no-color", "HEAD"], &[])?
    } else {
        git_cmd(&root, &["diff", "--no-color"], &[])?
    };

    let mut files = parse_unified_diff(&String::from_utf8_lossy(&raw_diff));

    // Include untracked non-ignored files so newly created agent files appear cleanly
    let untracked = git_cmd(
        &root,
        &["ls-files", "--others", "--exclude-standard"],
        &[],
    )?;
    for rel in String::from_utf8_lossy(&untracked).lines() {
        let rel_trim = rel.trim();
        if rel_trim.is_empty() || rel_trim.starts_with(".magpie-worktrees/") {
            continue;
        }
        let full = root.join(rel_trim);
        if let Ok(content) = fs::read_to_string(&full) {
            let mut lines = Vec::new();
            let line_count = content.lines().count();
            lines.push(DiffLine {
                kind: "hunk".to_string(),
                text: format!("@@ -0,0 +1,{line_count} @@"),
            });
            for l in content.lines().take(200) {
                lines.push(DiffLine {
                    kind: "add".to_string(),
                    text: format!("+{l}"),
                });
            }
            files.push(DiffFile {
                path: rel_trim.replace('\\', "/"),
                status: "untracked".to_string(),
                additions: line_count,
                deletions: 0,
                lines,
            });
        }
    }

    Ok(files)
}

fn parse_unified_diff(raw: &str) -> Vec<DiffFile> {
    let mut out = Vec::new();
    let mut current: Option<DiffFile> = None;

    for line in raw.lines() {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            if let Some(prev) = current.take() {
                out.push(prev);
            }
            let path = rest
                .split_whitespace()
                .nth(1)
                .map(|s| s.strip_prefix("b/").unwrap_or(s))
                .unwrap_or("unknown")
                .to_string();
            current = Some(DiffFile {
                path,
                status: "modified".to_string(),
                additions: 0,
                deletions: 0,
                lines: Vec::new(),
            });
            continue;
        }
        let Some(ref mut cur) = current else {
            continue;
        };
        if line.starts_with("new file mode") {
            cur.status = "added".to_string();
        } else if line.starts_with("deleted file mode") {
            cur.status = "deleted".to_string();
        } else if line.starts_with("@@") {
            cur.lines.push(DiffLine {
                kind: "hunk".to_string(),
                text: line.to_string(),
            });
        } else if line.starts_with('+') && !line.starts_with("+++") {
            cur.additions += 1;
            cur.lines.push(DiffLine {
                kind: "add".to_string(),
                text: line.to_string(),
            });
        } else if line.starts_with('-') && !line.starts_with("---") {
            cur.deletions += 1;
            cur.lines.push(DiffLine {
                kind: "del".to_string(),
                text: line.to_string(),
            });
        } else if line.starts_with(' ') {
            cur.lines.push(DiffLine {
                kind: "ctx".to_string(),
                text: line.to_string(),
            });
        }
    }
    if let Some(last) = current {
        out.push(last);
    }
    out
}

/// Captures an exact working-tree snapshot (including untracked files, excluding `.magpie-worktrees`)
/// into hidden ref `refs/magpie-deck/checkpoints/<session>/<seq>` via a temporary `GIT_INDEX_FILE`,
/// causing zero pollution to user `git status` and `git log`.
pub fn create_hidden_checkpoint(
    repo_root: &Path,
    session_id: &str,
    seq: u64,
    summary: &str,
) -> Result<CheckpointEntry, String> {
    let safe_sess = if is_safe_slug(session_id) {
        session_id.to_string()
    } else {
        "default".to_string()
    };
    let root = resolve_git_root(repo_root)?;
    let tmp_idx = std::env::temp_dir().join(format!("magpie-git-idx-{}.idx", Uuid::new_v4().simple()));
    let tmp_idx_str = tmp_idx.to_string_lossy().into_owned();
    let idx_env = [("GIT_INDEX_FILE", tmp_idx_str.as_str())];

    let _ = fs::remove_file(&tmp_idx);
    let res = (|| -> Result<CheckpointEntry, String> {
        let has_head = git_cmd(&root, &["rev-parse", "--verify", "HEAD"], &[]).is_ok();
        if has_head {
            git_cmd(&root, &["read-tree", "HEAD"], &idx_env)?;
        } else {
            git_cmd(&root, &["read-tree", "--empty"], &idx_env)?;
        }
        // Stage working tree snapshot excluding nested worktrees
        git_cmd(
            &root,
            &["add", "-A", "--", ".", ":!.magpie-worktrees"],
            &idx_env,
        )?;
        let tree_out = git_cmd(&root, &["write-tree"], &idx_env)?;
        let tree_oid = String::from_utf8_lossy(&tree_out).trim().to_string();

        let msg = if summary.trim().is_empty() {
            format!("magpie-checkpoint {safe_sess} #{seq}")
        } else {
            summary.trim().to_string()
        };
        let author_env = [
            ("GIT_AUTHOR_NAME", "Magpie Deck Checkpoint"),
            ("GIT_AUTHOR_EMAIL", "checkpoint@magpie-deck.local"),
            ("GIT_COMMITTER_NAME", "Magpie Deck Checkpoint"),
            ("GIT_COMMITTER_EMAIL", "checkpoint@magpie-deck.local"),
        ];
        let commit_out = git_cmd(&root, &["commit-tree", &tree_oid, "-m", &msg], &author_env)?;
        let commit_oid = String::from_utf8_lossy(&commit_out).trim().to_string();

        let git_ref = format!("refs/magpie-deck/checkpoints/{safe_sess}/{seq}");
        git_cmd(&root, &["update-ref", &git_ref, &commit_oid], &[])?;
        let date_out =
            git_cmd(&root, &["show", "-s", "--format=%cI", &commit_oid], &[]).unwrap_or_default();
        Ok(CheckpointEntry {
            git_ref,
            commit: commit_oid,
            session_id: safe_sess,
            seq,
            message: msg,
            created_at: String::from_utf8_lossy(&date_out).trim().to_string(),
        })
    })();

    let _ = fs::remove_file(&tmp_idx);
    res
}

pub fn list_checkpoints(repo_root: &Path) -> Result<Vec<CheckpointEntry>, String> {
    let root = resolve_git_root(repo_root)?;
    let out = git_cmd(
        &root,
        &[
            "for-each-ref",
            "--sort=-committerdate",
            "--format=%(refname)\t%(objectname)\t%(contents:subject)\t%(committerdate:iso-strict)",
            "refs/magpie-deck/checkpoints/",
        ],
        &[],
    )?;
    let mut items = Vec::new();
    for line in String::from_utf8_lossy(&out).lines() {
        let parts: Vec<&str> = line.splitn(4, '\t').collect();
        if parts.len() < 4 {
            continue;
        }
        let git_ref = parts[0].to_string();
        let trimmed = git_ref
            .strip_prefix("refs/magpie-deck/checkpoints/")
            .unwrap_or(&git_ref);
        let mut segs = trimmed.split('/');
        let session_id = segs.next().unwrap_or("default").to_string();
        let seq = segs.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
        items.push(CheckpointEntry {
            git_ref,
            commit: parts[1].to_string(),
            session_id,
            seq,
            message: parts[2].to_string(),
            created_at: parts[3].to_string(),
        });
    }
    Ok(items)
}

/// Losslessly restores the working tree to exact snapshot `<git_ref>` while keeping user `HEAD` and `.git/index` untouched.
pub fn restore_checkpoint(repo_root: &Path, git_ref: &str) -> Result<(), String> {
    if !git_ref.starts_with("refs/magpie-deck/checkpoints/") || git_ref.contains("..") {
        return Err(format!("invalid hidden checkpoint ref `{git_ref}`"));
    }
    let root = resolve_git_root(repo_root)?;

    // Gather files present in target checkpoint tree
    let target_files_raw = git_cmd(&root, &["ls-tree", "-r", "--name-only", git_ref], &[])?;
    let target_files: BTreeSet<String> = String::from_utf8_lossy(&target_files_raw)
        .lines()
        .map(|s| s.trim().replace('\\', "/"))
        .filter(|s| !s.is_empty())
        .collect();

    // Remove working tree files not in checkpoint (excluding .git & .magpie-worktrees & ignored files)
    let mut existing_candidates = BTreeSet::new();
    if let Ok(tracked) = git_cmd(&root, &["ls-files"], &[]) {
        for l in String::from_utf8_lossy(&tracked).lines() {
            existing_candidates.insert(l.trim().replace('\\', "/"));
        }
    }
    if let Ok(untracked) = git_cmd(&root, &["ls-files", "--others", "--exclude-standard"], &[]) {
        for l in String::from_utf8_lossy(&untracked).lines() {
            existing_candidates.insert(l.trim().replace('\\', "/"));
        }
    }
    for rel in existing_candidates {
        if rel.is_empty()
            || rel.starts_with(".magpie-worktrees/")
            || target_files.contains(&rel)
        {
            continue;
        }
        let _ = fs::remove_file(root.join(&rel));
    }

    // Materialize exact checkpoint tree into working tree using temp GIT_INDEX_FILE
    let tmp_idx = std::env::temp_dir().join(format!("magpie-restore-{}.idx", Uuid::new_v4().simple()));
    let tmp_idx_str = tmp_idx.to_string_lossy().into_owned();
    let idx_env = [("GIT_INDEX_FILE", tmp_idx_str.as_str())];
    let _ = fs::remove_file(&tmp_idx);
    let res = (|| -> Result<(), String> {
        git_cmd(&root, &["read-tree", git_ref], &idx_env)?;
        git_cmd(&root, &["checkout-index", "-a", "-f"], &idx_env)?;
        Ok(())
    })();
    let _ = fs::remove_file(&tmp_idx);
    res
}
