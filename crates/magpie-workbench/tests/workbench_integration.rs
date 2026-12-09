use std::fs;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use magpie_plugin_host::{PluginRegistry, PluginState};
use magpie_workbench::git_ops::{
    compute_line_diff, create_hidden_checkpoint, create_worktree, list_checkpoints,
    list_file_tree, list_worktrees, remove_worktree, restore_checkpoint,
};
use magpie_workbench::launcher::build_launch_spec;
use magpie_workbench::{LazyWorkbenchPlugin, WorkbenchState};

fn git(dir: &std::path::Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .expect("run git");
    assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn lazy_zero_memory_startup_and_git_worktree_checkpoint_restore_and_real_pty() {
    // 1. Lazy activation: 0 bytes & inactive until explicitly opened
    let wb_state = Arc::new(Mutex::new(WorkbenchState::default()));
    let mut reg = PluginRegistry::new();
    reg.register(Box::new(LazyWorkbenchPlugin::new(Arc::clone(&wb_state))))
        .unwrap();
    reg.start_startup_plugins(&[]);
    let init_health = reg
        .list()
        .into_iter()
        .find(|p| p.id == "builtin.workbench")
        .unwrap();
    assert_eq!(init_health.state, PluginState::Registered);
    assert_eq!(init_health.memory_bytes_estimate, 0);
    assert!(wb_state.lock().unwrap().runtime().is_err());

    let activated = reg.toggle("builtin.workbench", true).unwrap();
    assert_eq!(activated.state, PluginState::Active);
    assert!(activated.memory_bytes_estimate > 0);

    // 2. Real temp Git repo -> Worktree -> Line Diff -> Hidden Ref Checkpoint -> Zero pollution -> Restore
    let root = std::env::temp_dir().join(format!("magpie-wb-it-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let repo = root.join("repo");
    fs::create_dir_all(&repo).unwrap();

    git(&repo, &["init"]);
    git(&repo, &["config", "core.autocrlf", "false"]);
    git(&repo, &["config", "user.name", "Test User"]);
    git(&repo, &["config", "user.email", "test@example.com"]);
    fs::write(repo.join("app.txt"), "line1\nline2\n").unwrap();
    git(&repo, &["add", "app.txt"]);
    git(&repo, &["commit", "-m", "init"]);

    // Worktree isolation
    let wt = create_worktree(&repo, "feat-a", None).unwrap();
    assert!(std::path::Path::new(&wt.path).join("app.txt").exists());
    assert_eq!(list_worktrees(&repo).unwrap().len(), 1);

    // Tracked modification + new untracked file -> visible in line Diff
    fs::write(repo.join("app.txt"), "line1\nline2-edited\n").unwrap();
    fs::write(repo.join("extra.txt"), "untracked-content\n").unwrap();

    let tree = list_file_tree(&repo, 100).unwrap();
    assert!(tree.iter().any(|t| t.path == "extra.txt"));
    let diffs = compute_line_diff(&repo).unwrap();
    assert!(diffs.iter().any(|d| d.path == "app.txt" && d.additions >= 1));
    assert!(diffs.iter().any(|d| d.path == "extra.txt" && d.status == "untracked"));

    let baseline_log = git(&repo, &["log", "--oneline"]);
    let cp = create_hidden_checkpoint(&repo, "sess_wb_1", 1, "before refactor").unwrap();
    assert!(cp.git_ref.starts_with("refs/magpie-deck/checkpoints/sess_wb_1/1"));
    // Zero pollution: git log & git status ignore hidden refs completely
    assert_eq!(git(&repo, &["log", "--oneline"]), baseline_log);
    let status = git(&repo, &["status", "--short"]);
    assert!(status.contains("app.txt"));
    assert!(status.contains("extra.txt"));
    assert_eq!(list_checkpoints(&repo).unwrap().len(), 1);

    // Mutate after checkpoint + add rogue file, then restore cleanly
    fs::write(repo.join("app.txt"), "corrupted\n").unwrap();
    fs::write(repo.join("rogue.txt"), "should-be-removed\n").unwrap();
    restore_checkpoint(&repo, &cp.git_ref).unwrap();

    assert_eq!(fs::read_to_string(repo.join("app.txt")).unwrap(), "line1\nline2-edited\n");
    assert_eq!(fs::read_to_string(repo.join("extra.txt")).unwrap(), "untracked-content\n");
    assert!(!repo.join("rogue.txt").exists());

    remove_worktree(&repo, "feat-a").unwrap();
    assert!(list_worktrees(&repo).unwrap().is_empty());

    // 3. Double-Zero-Interference CLI launch spec verification
    let spec = build_launch_spec("codex", &repo, "run unit tests", None).unwrap();
    assert!(spec.double_zero_interference);
    assert_eq!(spec.binary, "codex");

    // 4. Real portable-pty shell spawn -> echo -> 2 MiB RingBuffer cursor read -> kill
    let pty_info = {
        let mut guard = wb_state.lock().unwrap();
        let rt = guard.runtime_mut().unwrap();
        let shell = if cfg!(target_os = "windows") { "cmd.exe" } else { "sh" };
        let info = rt.spawn_pty(&repo, 80, 24, Some(shell)).unwrap();
        rt.write_input(&info.id, b"echo MAGPIE_PTY_ALIVE\r\n").unwrap();
        info
    };

    let deadline = Instant::now() + Duration::from_secs(6);
    let mut collected = String::new();
    let mut cursor = 0u64;
    while Instant::now() < deadline {
        {
            let guard = wb_state.lock().unwrap();
            let rt = guard.runtime().unwrap();
            let (chunk, next_cur, _) = rt.read_buffer(&pty_info.id, cursor).unwrap();
            cursor = next_cur;
            collected.push_str(&String::from_utf8_lossy(&chunk));
            if collected.contains("MAGPIE_PTY_ALIVE") {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    assert!(
        collected.contains("MAGPIE_PTY_ALIVE"),
        "PTY output did not contain marker: {collected}"
    );

    reg.toggle("builtin.workbench", false).unwrap();
    assert_eq!(wb_state.lock().unwrap().memory_bytes(), 0);

    let _ = fs::remove_dir_all(&root);
}
