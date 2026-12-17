use std::path::Path;
use std::process::Command;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct JumpOutcome {
    pub jumped: bool,
    pub method: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matched_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Pure-Rust window candidate scorer (shared by Win32 EnumWindows and unit tests).
pub fn score_window_candidate(
    title: &str,
    exe_name: &str,
    client: &str,
    project_path: &str,
) -> u32 {
    let title_low = title.to_ascii_lowercase();
    let exe_low = exe_name.to_ascii_lowercase();
    let client_low = client.to_ascii_lowercase();

    if title_low.is_empty() || title_low.contains("magpie deck") {
        return 0;
    }

    let norm_proj = project_path
        .trim()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_ascii_lowercase();
    let proj_base = norm_proj
        .rsplit('/')
        .next()
        .filter(|seg| !seg.is_empty() && !seg.ends_with(':'))
        .unwrap_or("");

    let mut score = 0_u32;
    if !proj_base.is_empty() && title_low.contains(proj_base) {
        score += 60;
    }
    if !norm_proj.is_empty() && title_low.replace('\\', "/").contains(&norm_proj) {
        score += 40;
    }

    let is_ide = matches!(
        exe_low.as_str(),
        "code.exe"
            | "cursor.exe"
            | "windsurf.exe"
            | "antigravity.exe"
            | "idea64.exe"
            | "zed.exe"
    );
    let is_terminal = matches!(
        exe_low.as_str(),
        "windowsterminal.exe"
            | "wezterm-gui.exe"
            | "alacritty.exe"
            | "powershell.exe"
            | "pwsh.exe"
            | "cmd.exe"
            | "mintty.exe"
    );

    if is_ide {
        score += 20;
        if client_low == "antigravity" && exe_low.contains("antigravity") {
            score += 35;
        }
        if matches!(client_low.as_str(), "dsh" | "claude" | "codex")
            && (exe_low == "code.exe" || exe_low == "cursor.exe")
        {
            score += 15;
        }
    } else if is_terminal {
        score += 18;
        if title_low.contains(&client_low) {
            score += 20;
        }
    }

    // Never elevate random desktop browser tabs just by process match without project context
    if score < 35 {
        return 0;
    }
    score
}

#[cfg(windows)]
mod win32_jump {
    use std::path::Path;

    #[link(name = "user32")]
    extern "system" {
        fn EnumWindows(cb: unsafe extern "system" fn(isize, isize) -> i32, lparam: isize) -> i32;
        fn IsWindowVisible(hwnd: isize) -> i32;
        fn IsIconic(hwnd: isize) -> i32;
        fn GetWindowTextW(hwnd: isize, buf: *mut u16, max_count: i32) -> i32;
        fn GetWindowTextLengthW(hwnd: isize) -> i32;
        fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
        fn ShowWindow(hwnd: isize, cmd_show: i32) -> i32;
        fn SetForegroundWindow(hwnd: isize) -> i32;
        fn AllowSetForegroundWindow(process_id: u32) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
        fn CloseHandle(handle: isize) -> i32;
        fn QueryFullProcessImageNameW(
            process: isize,
            flags: u32,
            exe_name: *mut u16,
            size: *mut u32,
        ) -> i32;
    }

    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const ASFW_ANY: u32 = 0xFFFF_FFFF;
    const SW_RESTORE: i32 = 9;
    const SW_SHOW: i32 = 5;

    struct SearchState<'a> {
        client: &'a str,
        project_path: &'a str,
        target_pid: Option<u32>,
        best_score: u32,
        best_hwnd: isize,
        best_title: String,
    }

    fn process_exe_name(pid: u32) -> String {
        if pid == 0 {
            return String::new();
        }
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle == 0 {
                return String::new();
            }
            let mut buf = [0u16; 512];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len);
            CloseHandle(handle);
            if ok == 0 || len == 0 {
                return String::new();
            }
            let full = String::from_utf16_lossy(&buf[..len as usize]);
            Path::new(&full)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_string()
        }
    }

    unsafe extern "system" fn enum_cb(hwnd: isize, lparam: isize) -> i32 {
        let state = &mut *(lparam as *mut SearchState<'_>);
        if IsWindowVisible(hwnd) == 0 {
            return 1;
        }
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return 1;
        }
        let mut buf = vec![0u16; (len as usize) + 1];
        let copied = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        if copied <= 0 {
            return 1;
        }
        let title = String::from_utf16_lossy(&buf[..copied as usize]);
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let exe = process_exe_name(pid);

        let mut score = super::score_window_candidate(&title, &exe, state.client, state.project_path);
        if state.target_pid == Some(pid) && score > 0 {
            score += 50;
        }
        if score > state.best_score {
            state.best_score = score;
            state.best_hwnd = hwnd;
            state.best_title = title;
        }
        1
    }

    pub fn focus_best_window(
        client: &str,
        project_path: &str,
        target_pid: Option<u32>,
    ) -> Option<String> {
        let mut state = SearchState {
            client,
            project_path,
            target_pid,
            best_score: 0,
            best_hwnd: 0,
            best_title: String::new(),
        };
        unsafe {
            EnumWindows(enum_cb, &mut state as *mut SearchState<'_> as isize);
            if state.best_hwnd != 0 {
                let _ = AllowSetForegroundWindow(ASFW_ANY);
                if IsIconic(state.best_hwnd) != 0 {
                    ShowWindow(state.best_hwnd, SW_RESTORE);
                } else {
                    ShowWindow(state.best_hwnd, SW_SHOW);
                }
                let _ = SetForegroundWindow(state.best_hwnd);
                return Some(state.best_title);
            }
        }
        None
    }
}

pub fn jump_to_session(
    _session_id: &str,
    client: &str,
    project_path: &str,
    pid: Option<u32>,
) -> JumpOutcome {
    #[cfg(windows)]
    if let Some(title) = win32_jump::focus_best_window(client, project_path, pid) {
        return JumpOutcome {
            jumped: true,
            method: "hwnd".to_string(),
            matched_title: Some(title),
            reason: None,
        };
    }

    #[cfg(not(windows))]
    let _ = pid;

    let proj = Path::new(project_path);
    if !project_path.trim().is_empty() && proj.exists() {
        if matches!(client, "antigravity" | "dsh" | "claude" | "codex") {
            let cli = if client == "antigravity" { "agy" } else { "code" };
            if Command::new(cli)
                .args(["--reuse-window", project_path])
                .spawn()
                .is_ok()
            {
                return JumpOutcome {
                    jumped: true,
                    method: "cli-reuse".to_string(),
                    matched_title: None,
                    reason: None,
                };
            }
        }
        #[cfg(windows)]
        if Command::new("explorer.exe").arg(project_path).spawn().is_ok() {
            return JumpOutcome {
                jumped: true,
                method: "explorer".to_string(),
                matched_title: None,
                reason: None,
            };
        }
    }

    JumpOutcome {
        jumped: false,
        method: "none".to_string(),
        matched_title: None,
        reason: Some("No matching IDE/terminal window or project path found".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prioritizes_matching_ide_and_project_window() {
        let s_ide = score_window_candidate(
            "magpie-deck - Visual Studio Code",
            "Code.exe",
            "codex",
            r"E:\project\maple\magpie-deck",
        );
        let s_term = score_window_candidate(
            "WindowsTerminal - magpie-deck",
            "WindowsTerminal.exe",
            "codex",
            r"E:\project\maple\magpie-deck",
        );
        let s_other = score_window_candidate(
            "Spotify Free",
            "Spotify.exe",
            "codex",
            r"E:\project\maple\magpie-deck",
        );
        let s_self = score_window_candidate(
            "Magpie Deck · 鹊枢",
            "magpie-deck.exe",
            "codex",
            r"E:\project\maple\magpie-deck",
        );

        let s_unix = score_window_candidate(
            "maple-os - Visual Studio Code",
            "Code.exe",
            "codex",
            "/home/dev/maple-os/",
        );

        assert!(s_ide >= 80);
        assert!(s_term >= 70);
        assert!(s_unix >= 80);
        assert_eq!(s_other, 0);
        assert_eq!(s_self, 0);
    }
}
