use std::collections::HashSet;
use std::path::Path;

const MAX_PROCESS_CHAIN_DEPTH: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IdeKind {
    VsCode,
    Cursor,
    Antigravity,
    Trae,
    Windsurf,
}

impl IdeKind {
    pub fn from_client(client: &str) -> Option<Self> {
        let norm = client.trim().to_ascii_lowercase();
        if norm.contains("vscode") || norm == "code" || norm.starts_with("vs-code") {
            Some(Self::VsCode)
        } else if norm.contains("cursor") {
            Some(Self::Cursor)
        } else if norm.contains("antigravity") {
            Some(Self::Antigravity)
        } else if norm.contains("trae") {
            Some(Self::Trae)
        } else if norm.contains("windsurf") {
            Some(Self::Windsurf)
        } else {
            None
        }
    }

    pub fn uri_scheme(self) -> &'static str {
        match self {
            Self::VsCode => "vscode",
            Self::Cursor => "cursor",
            Self::Antigravity => "antigravity",
            Self::Trae => "trae",
            Self::Windsurf => "windsurf",
        }
    }

    pub fn process_hints(self) -> &'static [&'static str] {
        match self {
            Self::VsCode => &["code.exe", "code", "vscode"],
            Self::Cursor => &["cursor.exe", "cursor"],
            Self::Antigravity => &["antigravity.exe", "antigravity"],
            Self::Trae => &["trae.exe", "trae"],
            Self::Windsurf => &["windsurf.exe", "windsurf"],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalHost {
    WindowsTerminal,
    WezTerm,
    Alacritty,
    ITerm2,
    Tmux,
}

impl TerminalHost {
    pub fn from_process_name(name: &str) -> Option<Self> {
        let base = Path::new(name)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(name)
            .trim()
            .to_ascii_lowercase();
        match base.as_str() {
            "windowsterminal.exe" | "windowsterminal" => Some(Self::WindowsTerminal),
            "wezterm-gui.exe" | "wezterm-gui" | "wezterm.exe" | "wezterm" => Some(Self::WezTerm),
            "alacritty.exe" | "alacritty" => Some(Self::Alacritty),
            "iterm2" | "iterm" => Some(Self::ITerm2),
            "tmux" | "tmux.exe" => Some(Self::Tmux),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessInfo {
    pub pid: u32,
    pub ppid: u32,
    pub name: String,
}

pub trait ProcessTreeProvider {
    fn process_info(&self, pid: u32) -> Option<ProcessInfo>;
    fn focus_terminal_process(&self, pid: u32, host: TerminalHost) -> bool;
    fn activate_pane(&self, host: TerminalHost, pid: u32, session_id: &str) -> bool;
}

pub trait IdeWindowProvider {
    fn find_window_by_project(
        &self,
        ide: IdeKind,
        project_name: &str,
        project_path: &str,
    ) -> Option<u64>;
    fn focus_window(&self, handle: u64) -> bool;
    fn launch_uri_fallback(&self, ide: IdeKind, uri: &str, project_path: &str) -> bool;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JumpRequest {
    pub session_id: String,
    pub client: String,
    pub project_path: String,
    pub pid: Option<u32>,
    pub session_env_id: Option<String>,
    pub local_env_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JumpOutcome {
    RemoteGuard {
        session_id: String,
        session_env_id: String,
        local_env_id: String,
    },
    IdeWindowFocused {
        ide: IdeKind,
        window_handle: u64,
        project_name: String,
    },
    IdeUriFallback {
        ide: IdeKind,
        uri: String,
    },
    TerminalHostFocused {
        terminal: TerminalHost,
        host_pid: u32,
        pane_activated: bool,
    },
    Unresolved {
        reason: String,
    },
}

pub fn extract_project_name(project_path: &str) -> String {
    let trimmed = project_path.trim().trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        return String::new();
    }
    trimmed
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .to_string()
}

pub fn build_ide_uri(ide: IdeKind, project_path: &str) -> String {
    let norm = project_path.trim().replace('\\', "/");
    let encoded = percent_encode_path(&norm);
    if encoded.starts_with('/') {
        format!("{}://file{}", ide.uri_scheme(), encoded)
    } else {
        format!("{}://file/{}", ide.uri_scheme(), encoded)
    }
}

fn percent_encode_path(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'/'
            | b':'
            | b'-'
            | b'_'
            | b'.'
            | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

pub struct WindowJumpResolver<I, P> {
    pub ide_provider: I,
    pub proc_provider: P,
}

impl<I: IdeWindowProvider, P: ProcessTreeProvider> WindowJumpResolver<I, P> {
    pub fn new(ide_provider: I, proc_provider: P) -> Self {
        Self {
            ide_provider,
            proc_provider,
        }
    }

    pub fn resolve(&self, req: &JumpRequest) -> JumpOutcome {
        // Tier 3: Remote node guard — prevent local OS jump for remote sessions.
        if let Some(session_env) = req.session_env_id.as_deref() {
            let s_env = session_env.trim();
            let l_env = req.local_env_id.trim();
            if !s_env.is_empty() && !l_env.is_empty() && s_env != l_env {
                return JumpOutcome::RemoteGuard {
                    session_id: req.session_id.clone(),
                    session_env_id: s_env.to_string(),
                    local_env_id: l_env.to_string(),
                };
            }
        }

        // Tier 1: IDE project title match / URI fallback.
        if let Some(ide) = IdeKind::from_client(&req.client) {
            let project_name = extract_project_name(&req.project_path);
            if !project_name.is_empty() {
                if let Some(handle) =
                    self.ide_provider
                        .find_window_by_project(ide, &project_name, &req.project_path)
                {
                    if self.ide_provider.focus_window(handle) {
                        return JumpOutcome::IdeWindowFocused {
                            ide,
                            window_handle: handle,
                            project_name,
                        };
                    }
                }
            }

            if !req.project_path.trim().is_empty() {
                let uri = build_ide_uri(ide, &req.project_path);
                if self
                    .ide_provider
                    .launch_uri_fallback(ide, &uri, &req.project_path)
                {
                    return JumpOutcome::IdeUriFallback { ide, uri };
                }
            }
        }

        // Tier 2: Terminal parent process chain lookup.
        if let Some(start_pid) = req.pid.filter(|&p| p > 0) {
            let mut visited = HashSet::new();
            let mut cur_pid = start_pid;
            let mut tmux_match: Option<(u32, bool)> = None;

            for _ in 0..MAX_PROCESS_CHAIN_DEPTH {
                if !visited.insert(cur_pid) {
                    break;
                }
                let Some(info) = self.proc_provider.process_info(cur_pid) else {
                    break;
                };
                if let Some(host) = TerminalHost::from_process_name(&info.name) {
                    let pane_activated =
                        self.proc_provider
                            .activate_pane(host, info.pid, &req.session_id);
                    if host == TerminalHost::Tmux {
                        tmux_match = Some((info.pid, pane_activated));
                    } else {
                        let _ = self.proc_provider.focus_terminal_process(info.pid, host);
                        return JumpOutcome::TerminalHostFocused {
                            terminal: host,
                            host_pid: info.pid,
                            pane_activated: pane_activated
                                || tmux_match.map(|(_, a)| a).unwrap_or(false),
                        };
                    }
                }
                if info.ppid == 0 || info.ppid == info.pid {
                    break;
                }
                cur_pid = info.ppid;
            }

            if let Some((tmux_pid, pane_activated)) = tmux_match {
                let _ = self
                    .proc_provider
                    .focus_terminal_process(tmux_pid, TerminalHost::Tmux);
                return JumpOutcome::TerminalHostFocused {
                    terminal: TerminalHost::Tmux,
                    host_pid: tmux_pid,
                    pane_activated,
                };
            }
        }

        JumpOutcome::Unresolved {
            reason: format!(
                "no matching IDE window or terminal parent chain for client '{}'",
                req.client
            ),
        }
    }
}

/// Real OS backend for `WindowJumpResolver`.
pub struct OsJumpBackend;

impl OsJumpBackend {
    pub fn resolver() -> WindowJumpResolver<Self, Self> {
        WindowJumpResolver::new(Self, Self)
    }
}

#[cfg(windows)]
mod os_impl {
    use super::*;
    use std::process::Command;

    #[repr(C)]
    struct PROCESSENTRY32W {
        dw_size: u32,
        cnt_usage: u32,
        th32_process_id: u32,
        th32_default_heap_id: usize,
        th32_module_id: u32,
        cnt_threads: u32,
        th32_parent_process_id: u32,
        pc_pri_class_base: i32,
        dw_flags: u32,
        sz_exe_file: [u16; 260],
    }

    const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;
    const ASFW_ANY: u32 = u32::MAX;
    const SW_RESTORE: i32 = 9;

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> isize;
        fn Process32FirstW(snapshot: isize, entry: *mut PROCESSENTRY32W) -> i32;
        fn Process32NextW(snapshot: isize, entry: *mut PROCESSENTRY32W) -> i32;
        fn CloseHandle(handle: isize) -> i32;
    }

    #[link(name = "user32")]
    extern "system" {
        fn EnumWindows(
            cb: extern "system" fn(isize, isize) -> i32,
            lparam: isize,
        ) -> i32;
        fn IsWindowVisible(hwnd: isize) -> i32;
        fn GetWindowTextW(hwnd: isize, buf: *mut u16, max_count: i32) -> i32;
        fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
        fn AllowSetForegroundWindow(pid: u32) -> i32;
        fn ShowWindow(hwnd: isize, cmd_show: i32) -> i32;
        fn SetForegroundWindow(hwnd: isize) -> i32;
    }

    fn snapshot_processes() -> Vec<ProcessInfo> {
        let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if snap == -1 || snap == 0 {
            return Vec::new();
        }
        let mut entry = PROCESSENTRY32W {
            dw_size: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            cnt_usage: 0,
            th32_process_id: 0,
            th32_default_heap_id: 0,
            th32_module_id: 0,
            cnt_threads: 0,
            th32_parent_process_id: 0,
            pc_pri_class_base: 0,
            dw_flags: 0,
            sz_exe_file: [0; 260],
        };
        let mut out = Vec::new();
        if unsafe { Process32FirstW(snap, &mut entry) } != 0 {
            loop {
                let len = entry
                    .sz_exe_file
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.sz_exe_file.len());
                let name = String::from_utf16_lossy(&entry.sz_exe_file[..len]);
                out.push(ProcessInfo {
                    pid: entry.th32_process_id,
                    ppid: entry.th32_parent_process_id,
                    name,
                });
                if unsafe { Process32NextW(snap, &mut entry) } == 0 {
                    break;
                }
            }
        }
        unsafe {
            CloseHandle(snap);
        }
        out
    }

    struct EnumSearch<'a> {
        project_lower: String,
        process_hints: &'a [&'a str],
        procs: &'a [ProcessInfo],
        found_hwnd: Option<isize>,
    }

    extern "system" fn enum_ide_window_cb(hwnd: isize, lparam: isize) -> i32 {
        unsafe {
            if IsWindowVisible(hwnd) == 0 {
                return 1;
            }
            let state = &mut *(lparam as *mut EnumSearch<'_>);
            let mut buf = [0u16; 512];
            let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
            if len <= 0 {
                return 1;
            }
            let title = String::from_utf16_lossy(&buf[..len as usize]).to_ascii_lowercase();
            if !title.contains(&state.project_lower) {
                return 1;
            }
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if let Some(p) = state.procs.iter().find(|p| p.pid == pid) {
                let p_lower = p.name.to_ascii_lowercase();
                if state
                    .process_hints
                    .iter()
                    .any(|hint| p_lower.contains(hint))
                {
                    state.found_hwnd = Some(hwnd);
                    return 0;
                }
            }
            1
        }
    }

    struct PidWindowSearch {
        target_pid: u32,
        found_hwnd: Option<isize>,
    }

    extern "system" fn enum_pid_window_cb(hwnd: isize, lparam: isize) -> i32 {
        unsafe {
            if IsWindowVisible(hwnd) == 0 {
                return 1;
            }
            let state = &mut *(lparam as *mut PidWindowSearch);
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == state.target_pid {
                state.found_hwnd = Some(hwnd);
                return 0;
            }
            1
        }
    }

    fn bring_hwnd_to_front(hwnd: isize) -> bool {
        if hwnd == 0 {
            return false;
        }
        unsafe {
            AllowSetForegroundWindow(ASFW_ANY);
            ShowWindow(hwnd, SW_RESTORE);
            SetForegroundWindow(hwnd) != 0
        }
    }

    impl IdeWindowProvider for OsJumpBackend {
        fn find_window_by_project(
            &self,
            ide: IdeKind,
            project_name: &str,
            _project_path: &str,
        ) -> Option<u64> {
            let procs = snapshot_processes();
            let mut state = EnumSearch {
                project_lower: project_name.to_ascii_lowercase(),
                process_hints: ide.process_hints(),
                procs: &procs,
                found_hwnd: None,
            };
            unsafe {
                EnumWindows(enum_ide_window_cb, &mut state as *mut EnumSearch<'_> as isize);
            }
            state.found_hwnd.map(|h| h as u64)
        }

        fn focus_window(&self, handle: u64) -> bool {
            bring_hwnd_to_front(handle as isize)
        }

        fn launch_uri_fallback(&self, _ide: IdeKind, uri: &str, _project_path: &str) -> bool {
            unsafe {
                AllowSetForegroundWindow(ASFW_ANY);
            }
            Command::new("cmd")
                .args(["/c", "start", "", uri])
                .spawn()
                .is_ok()
        }
    }

    impl ProcessTreeProvider for OsJumpBackend {
        fn process_info(&self, pid: u32) -> Option<ProcessInfo> {
            snapshot_processes().into_iter().find(|p| p.pid == pid)
        }

        fn focus_terminal_process(&self, pid: u32, _host: TerminalHost) -> bool {
            let mut state = PidWindowSearch {
                target_pid: pid,
                found_hwnd: None,
            };
            unsafe {
                EnumWindows(
                    enum_pid_window_cb,
                    &mut state as *mut PidWindowSearch as isize,
                );
            }
            state.found_hwnd.map(bring_hwnd_to_front).unwrap_or(false)
        }

        fn activate_pane(&self, host: TerminalHost, _pid: u32, _session_id: &str) -> bool {
            match host {
                TerminalHost::WezTerm => Command::new("wezterm")
                    .args(["cli", "list"])
                    .output()
                    .map(|o| o.status.success())
                    .unwrap_or(false),
                _ => false,
            }
        }
    }
}

#[cfg(not(windows))]
mod os_impl {
    use super::*;
    use std::process::Command;

    impl IdeWindowProvider for OsJumpBackend {
        fn find_window_by_project(
            &self,
            _ide: IdeKind,
            _project_name: &str,
            _project_path: &str,
        ) -> Option<u64> {
            None
        }

        fn focus_window(&self, _handle: u64) -> bool {
            false
        }

        fn launch_uri_fallback(&self, _ide: IdeKind, uri: &str, _project_path: &str) -> bool {
            #[cfg(target_os = "macos")]
            {
                return Command::new("open").arg(uri).spawn().is_ok();
            }
            #[cfg(not(target_os = "macos"))]
            {
                Command::new("xdg-open").arg(uri).spawn().is_ok()
            }
        }
    }

    impl ProcessTreeProvider for OsJumpBackend {
        fn process_info(&self, pid: u32) -> Option<ProcessInfo> {
            let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
            let open_paren = stat.find('(')?;
            let close_paren = stat.rfind(')')?;
            let name = stat[open_paren + 1..close_paren].to_string();
            let rest: Vec<&str> = stat[close_paren + 2..].split_whitespace().collect();
            let ppid = rest.get(1)?.parse::<u32>().ok()?;
            Some(ProcessInfo { pid, ppid, name })
        }

        fn focus_terminal_process(&self, _pid: u32, _host: TerminalHost) -> bool {
            false
        }

        fn activate_pane(&self, host: TerminalHost, _pid: u32, _session_id: &str) -> bool {
            match host {
                TerminalHost::Tmux => Command::new("tmux")
                    .args(["display-message", "-p", "#S"])
                    .output()
                    .map(|o| o.status.success())
                    .unwrap_or(false),
                TerminalHost::WezTerm => Command::new("wezterm")
                    .args(["cli", "list"])
                    .output()
                    .map(|o| o.status.success())
                    .unwrap_or(false),
                _ => false,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;

    struct MockIdeProvider {
        windows: HashMap<(IdeKind, String), u64>,
        uri_launches: RefCell<Vec<(IdeKind, String)>>,
        focused: RefCell<Vec<u64>>,
    }

    impl MockIdeProvider {
        fn new() -> Self {
            Self {
                windows: HashMap::new(),
                uri_launches: RefCell::new(Vec::new()),
                focused: RefCell::new(Vec::new()),
            }
        }
    }

    impl IdeWindowProvider for MockIdeProvider {
        fn find_window_by_project(
            &self,
            ide: IdeKind,
            project_name: &str,
            _project_path: &str,
        ) -> Option<u64> {
            self.windows
                .get(&(ide, project_name.to_string()))
                .copied()
        }

        fn focus_window(&self, handle: u64) -> bool {
            self.focused.borrow_mut().push(handle);
            true
        }

        fn launch_uri_fallback(&self, ide: IdeKind, uri: &str, _project_path: &str) -> bool {
            self.uri_launches
                .borrow_mut()
                .push((ide, uri.to_string()));
            true
        }
    }

    struct MockProcessTree {
        procs: HashMap<u32, ProcessInfo>,
        focused_terminals: RefCell<Vec<(u32, TerminalHost)>>,
        activated_panes: RefCell<Vec<(TerminalHost, u32, String)>>,
    }

    impl MockProcessTree {
        fn new() -> Self {
            Self {
                procs: HashMap::new(),
                focused_terminals: RefCell::new(Vec::new()),
                activated_panes: RefCell::new(Vec::new()),
            }
        }

        fn insert(&mut self, pid: u32, ppid: u32, name: &str) {
            self.procs.insert(
                pid,
                ProcessInfo {
                    pid,
                    ppid,
                    name: name.to_string(),
                },
            );
        }
    }

    impl ProcessTreeProvider for MockProcessTree {
        fn process_info(&self, pid: u32) -> Option<ProcessInfo> {
            self.procs.get(&pid).cloned()
        }

        fn focus_terminal_process(&self, pid: u32, host: TerminalHost) -> bool {
            self.focused_terminals.borrow_mut().push((pid, host));
            true
        }

        fn activate_pane(&self, host: TerminalHost, pid: u32, session_id: &str) -> bool {
            if matches!(host, TerminalHost::Tmux | TerminalHost::WezTerm) {
                self.activated_panes
                    .borrow_mut()
                    .push((host, pid, session_id.to_string()));
                true
            } else {
                false
            }
        }
    }

    #[test]
    fn tier1_ide_window_match_and_uri_fallback_for_all_supported_ides() {
        let mut ide = MockIdeProvider::new();
        ide.windows.insert((IdeKind::VsCode, "magpie-deck".into()), 101);
        ide.windows.insert((IdeKind::Cursor, "demo".into()), 202);
        ide.windows.insert((IdeKind::Antigravity, "agy-proj".into()), 303);
        ide.windows.insert((IdeKind::Trae, "trae-proj".into()), 404);
        ide.windows.insert((IdeKind::Windsurf, "ws-proj".into()), 505);

        let resolver = WindowJumpResolver::new(ide, MockProcessTree::new());

        for (client, path, expected_ide, expected_hwnd) in [
            ("vscode", r"E:\project\maple\magpie-deck", IdeKind::VsCode, 101),
            ("cursor", "/Users/dev/demo", IdeKind::Cursor, 202),
            ("antigravity", "/src/agy-proj", IdeKind::Antigravity, 303),
            ("trae", "/src/trae-proj", IdeKind::Trae, 404),
            ("windsurf", "/src/ws-proj", IdeKind::Windsurf, 505),
        ] {
            let outcome = resolver.resolve(&JumpRequest {
                session_id: "s1".into(),
                client: client.into(),
                project_path: path.into(),
                pid: None,
                session_env_id: Some("env-local".into()),
                local_env_id: "env-local".into(),
            });
            assert!(matches!(
                outcome,
                JumpOutcome::IdeWindowFocused { ide, window_handle, .. }
                    if ide == expected_ide && window_handle == expected_hwnd
            ));
        }

        // Unmatched open window falls back to URI scheme
        let fallback = resolver.resolve(&JumpRequest {
            session_id: "s2".into(),
            client: "cursor".into(),
            project_path: r"E:\work\missing-window".into(),
            pid: None,
            session_env_id: None,
            local_env_id: "env-local".into(),
        });
        assert_eq!(
            fallback,
            JumpOutcome::IdeUriFallback {
                ide: IdeKind::Cursor,
                uri: "cursor://file/E:/work/missing-window".into(),
            }
        );
    }

    #[test]
    fn tier2_terminal_parent_process_chain_finds_all_hosts_and_breaks_cycles() {
        let mut procs = MockProcessTree::new();
        // WindowsTerminal.exe (10) -> pwsh.exe (20) -> codex.exe (30)
        procs.insert(10, 1, "WindowsTerminal.exe");
        procs.insert(20, 10, "pwsh.exe");
        procs.insert(30, 20, "codex.exe");

        // wezterm-gui.exe (100) -> bash (101) -> claude (102)
        procs.insert(100, 1, "wezterm-gui.exe");
        procs.insert(101, 100, "bash");
        procs.insert(102, 101, "claude");

        // Alacritty (200) -> tmux (201) -> zsh (202) -> opencode (203)
        procs.insert(200, 1, "Alacritty");
        procs.insert(201, 200, "tmux");
        procs.insert(202, 201, "zsh");
        procs.insert(203, 202, "opencode");

        // iTerm2 (300) -> zsh (301) -> dsh (302)
        procs.insert(300, 1, "iTerm2");
        procs.insert(301, 300, "zsh");
        procs.insert(302, 301, "dsh");

        // Pure tmux (400) -> bash (401)
        procs.insert(400, 1, "tmux");
        procs.insert(401, 400, "bash");

        // Cycle protection (500 <-> 501)
        procs.insert(500, 501, "node");
        procs.insert(501, 500, "sh");

        let resolver = WindowJumpResolver::new(MockIdeProvider::new(), procs);

        let r_wt = resolver.resolve(&JumpRequest {
            session_id: "s-wt".into(),
            client: "codex".into(),
            project_path: "".into(),
            pid: Some(30),
            session_env_id: None,
            local_env_id: "local".into(),
        });
        assert_eq!(
            r_wt,
            JumpOutcome::TerminalHostFocused {
                terminal: TerminalHost::WindowsTerminal,
                host_pid: 10,
                pane_activated: false,
            }
        );

        let r_wz = resolver.resolve(&JumpRequest {
            session_id: "s-wz".into(),
            client: "claude".into(),
            project_path: "".into(),
            pid: Some(102),
            session_env_id: None,
            local_env_id: "local".into(),
        });
        assert_eq!(
            r_wz,
            JumpOutcome::TerminalHostFocused {
                terminal: TerminalHost::WezTerm,
                host_pid: 100,
                pane_activated: true,
            }
        );

        let r_al = resolver.resolve(&JumpRequest {
            session_id: "s-al".into(),
            client: "opencode".into(),
            project_path: "".into(),
            pid: Some(203),
            session_env_id: None,
            local_env_id: "local".into(),
        });
        assert_eq!(
            r_al,
            JumpOutcome::TerminalHostFocused {
                terminal: TerminalHost::Alacritty,
                host_pid: 200,
                pane_activated: true,
            }
        );

        let r_it = resolver.resolve(&JumpRequest {
            session_id: "s-it".into(),
            client: "dsh".into(),
            project_path: "".into(),
            pid: Some(302),
            session_env_id: None,
            local_env_id: "local".into(),
        });
        assert_eq!(
            r_it,
            JumpOutcome::TerminalHostFocused {
                terminal: TerminalHost::ITerm2,
                host_pid: 300,
                pane_activated: false,
            }
        );

        let r_tmux = resolver.resolve(&JumpRequest {
            session_id: "s-tm".into(),
            client: "claude".into(),
            project_path: "".into(),
            pid: Some(401),
            session_env_id: None,
            local_env_id: "local".into(),
        });
        assert_eq!(
            r_tmux,
            JumpOutcome::TerminalHostFocused {
                terminal: TerminalHost::Tmux,
                host_pid: 400,
                pane_activated: true,
            }
        );

        let r_cycle = resolver.resolve(&JumpRequest {
            session_id: "s-cyc".into(),
            client: "claude".into(),
            project_path: "".into(),
            pid: Some(500),
            session_env_id: None,
            local_env_id: "local".into(),
        });
        assert!(matches!(r_cycle, JumpOutcome::Unresolved { .. }));
    }

    #[test]
    fn tier3_remote_node_guard_prevents_local_os_jump() {
        let mut ide = MockIdeProvider::new();
        ide.windows.insert((IdeKind::VsCode, "repo".into()), 999);
        let mut procs = MockProcessTree::new();
        procs.insert(10, 1, "WindowsTerminal.exe");

        let resolver = WindowJumpResolver::new(ide, procs);
        let out = resolver.resolve(&JumpRequest {
            session_id: "remote-sess-42".into(),
            client: "vscode".into(),
            project_path: "/home/dev/repo".into(),
            pid: Some(10),
            session_env_id: Some("env_remote_4090".into()),
            local_env_id: "env_laptop".into(),
        });

        assert_eq!(
            out,
            JumpOutcome::RemoteGuard {
                session_id: "remote-sess-42".into(),
                session_env_id: "env_remote_4090".into(),
                local_env_id: "env_laptop".into(),
            }
        );
        assert!(resolver.ide_provider.focused.borrow().is_empty());
        assert!(resolver.ide_provider.uri_launches.borrow().is_empty());
        assert!(resolver.proc_provider.focused_terminals.borrow().is_empty());
    }
}
