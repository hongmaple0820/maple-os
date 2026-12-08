mod focus_shield;
mod hit_lease;
mod ipc;
mod jump;
mod placement;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use tao::dpi::{LogicalPosition, LogicalSize};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoop, EventLoopWindowTarget};
use tao::window::{Window, WindowBuilder};
use wry::WebViewBuilder;

use crate::focus_shield::{FocusShieldStateMachine, HotkeySlotMapper};
use crate::hit_lease::HitLeaseMachine;
use crate::ipc::{parse_stage_msg, serialize_rust_msg, RustToStageMsg, StageToRustMsg};
use crate::jump::{JumpRequest, OsJumpBackend};
use crate::placement::{
    global_physical_cursor_to_stage_logical, monitor_spec_from_tao, place_stage_on_monitor,
    MonitorSpec, PhysicalRect, SingleInstanceGuard, StagePlacement,
};

const DEFAULT_PORT: u16 = 3477;
const CURSOR_TICK: Duration = Duration::from_millis(32);
const FOCUS_POLL_INTERVAL: Duration = Duration::from_millis(500);
const READY_FALLBACK_TIMEOUT: Duration = Duration::from_millis(3500);

#[derive(Debug, Clone, PartialEq, Eq)]
struct CliArgs {
    port: u16,
    token: Option<String>,
    open_cockpit: bool,
    selftest_ipc: bool,
    selftest_hitlease: bool,
}

fn parse_cli_args<I>(args: I) -> CliArgs
where
    I: IntoIterator<Item = String>,
{
    let mut out = CliArgs {
        port: DEFAULT_PORT,
        token: None,
        open_cockpit: false,
        selftest_ipc: false,
        selftest_hitlease: false,
    };
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--port" => {
                if let Some(val) = iter.next() {
                    if let Ok(p) = val.parse::<u16>() {
                        if p > 0 {
                            out.port = p;
                        }
                    }
                }
            }
            "--token" => {
                if let Some(val) = iter.next() {
                    let trimmed = val.trim().to_string();
                    if !trimmed.is_empty() {
                        out.token = Some(trimmed);
                    }
                }
            }
            "--open-cockpit" | "--cockpit" => out.open_cockpit = true,
            "--selftest-ipc" => out.selftest_ipc = true,
            "--selftest-hitlease" => out.selftest_hitlease = true,
            _ => {}
        }
    }
    out
}

fn resolve_deck_home() -> Option<PathBuf> {
    if let Some(home) = std::env::var_os("MAGPIE_DECK_HOME") {
        let p = PathBuf::from(home);
        if !p.as_os_str().is_empty() {
            return Some(p);
        }
    }
    let user_home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)?;
    Some(user_home.join(".magpie-deck"))
}

fn resolve_token(cli_token: Option<String>) -> Option<String> {
    if let Some(tok) = cli_token.filter(|s| !s.trim().is_empty()) {
        return Some(tok);
    }
    let home = resolve_deck_home()?;
    let raw = std::fs::read_to_string(home.join("daemon.token")).ok()?;
    let trimmed = raw.trim().to_string();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

fn resolve_local_environment_id() -> String {
    if let Some(home) = resolve_deck_home() {
        if let Ok(lock_text) = std::fs::read_to_string(home.join("daemon.lock")) {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&lock_text) {
                if let Some(env_id) = val.get("environmentId").and_then(|v| v.as_str()) {
                    if !env_id.trim().is_empty() {
                        return env_id.to_string();
                    }
                }
            }
        }
    }
    "local-env".to_string()
}

fn build_stage_url(port: u16, token: Option<&str>) -> String {
    match token.filter(|t| !t.trim().is_empty()) {
        Some(tok) => format!("http://127.0.0.1:{port}/stage.html#token={tok}"),
        None => format!("http://127.0.0.1:{port}/stage.html"),
    }
}

fn build_cockpit_url(port: u16, token: Option<&str>) -> String {
    match token.filter(|t| !t.trim().is_empty()) {
        Some(tok) => format!("http://127.0.0.1:{port}/#token={tok}"),
        None => format!("http://127.0.0.1:{port}/"),
    }
}

fn build_init_script(token: Option<&str>) -> String {
    let token_line = match token.filter(|t| !t.trim().is_empty()) {
        Some(tok) => {
            let encoded = serde_json::to_string(tok).unwrap_or_else(|_| "\"\"".to_string());
            format!("window.__MAGPIE_TOKEN__ = {encoded};")
        }
        None => String::new(),
    };
    format!(
        r#"
{token_line}
window.__magpieEmitRustEvent = function(msg) {{
  try {{
    window.dispatchEvent(new CustomEvent("magpie-rust-event", {{ detail: msg }}));
    if (typeof window.__magpieOnRustEvent === "function") {{
      window.__magpieOnRustEvent(msg);
    }}
  }} catch (_e) {{}}
}};
"#
    )
}

fn emit_rust_event(webview: &wry::WebView, msg: &RustToStageMsg) {
    if let Ok(json) = serialize_rust_msg(msg) {
        let js = format!("window.__magpieEmitRustEvent&&window.__magpieEmitRustEvent({json});");
        let _ = webview.evaluate_script(&js);
    }
}

fn configure_webview2_user_data_dir() {
    #[cfg(windows)]
    {
        if std::env::var_os("WEBVIEW2_USER_DATA_FOLDER").is_none() {
            let base = std::env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .unwrap_or_else(std::env::temp_dir);
            let dir = base.join("magpie-deck").join("webview");
            let _ = std::fs::create_dir_all(&dir);
            std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", dir);
        }
    }
}

#[cfg(windows)]
mod platform {
    use tao::platform::windows::WindowExtWindows;
    use tao::window::Window;

    #[repr(C)]
    struct POINT {
        x: i32,
        y: i32,
    }

    #[link(name = "user32")]
    extern "system" {
        fn GetWindowLongPtrW(hwnd: isize, index: i32) -> isize;
        fn SetWindowLongPtrW(hwnd: isize, index: i32, value: isize) -> isize;
        fn SetWindowPos(
            hwnd: isize,
            insert_after: isize,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            flags: u32,
        ) -> i32;
        fn ShowWindow(hwnd: isize, cmd_show: i32) -> i32;
        fn GetCursorPos(point: *mut POINT) -> i32;
        fn GetAsyncKeyState(vkey: i32) -> i16;
        fn GetForegroundWindow() -> isize;
        fn SetForegroundWindow(hwnd: isize) -> i32;
        fn SetWindowDisplayAffinity(hwnd: isize, affinity: u32) -> i32;
    }

    const GWL_STYLE: i32 = -16;
    const GWL_EXSTYLE: i32 = -20;

    const WS_CAPTION: u32 = 0x00C0_0000;
    const WS_THICKFRAME: u32 = 0x0004_0000;
    const WS_MINIMIZEBOX: u32 = 0x0002_0000;
    const WS_MAXIMIZEBOX: u32 = 0x0001_0000;
    const WS_SYSMENU: u32 = 0x0008_0000;
    const WS_BORDER: u32 = 0x0080_0000;
    const WS_DLGFRAME: u32 = 0x0040_0000;
    const WS_POPUP: u32 = 0x8000_0000;
    const WS_CLIPSIBLINGS: u32 = 0x0400_0000;
    const WS_CLIPCHILDREN: u32 = 0x0200_0000;

    const FORBIDDEN_STYLE: u32 = WS_CAPTION
        | WS_THICKFRAME
        | WS_MINIMIZEBOX
        | WS_MAXIMIZEBOX
        | WS_SYSMENU
        | WS_BORDER
        | WS_DLGFRAME;

    const WS_EX_TRANSPARENT: isize = 0x0000_0020;
    const WS_EX_TOOLWINDOW: isize = 0x0000_0080;
    const WS_EX_LAYERED: isize = 0x0008_0000;
    const WS_EX_NOACTIVATE: isize = 0x0800_0000;
    const WS_EX_NOREDIRECTIONBITMAP: isize = 0x0020_0000;
    const WS_EX_APPWINDOW: isize = 0x0004_0000;
    const WS_EX_WINDOWEDGE: isize = 0x0000_0100;
    const WS_EX_CLIENTEDGE: isize = 0x0000_0200;
    const WS_EX_DLGMODALFRAME: isize = 0x0000_0001;
    const WS_EX_STATICEDGE: isize = 0x0002_0000;

    const FORBIDDEN_EX: isize = WS_EX_WINDOWEDGE
        | WS_EX_CLIENTEDGE
        | WS_EX_DLGMODALFRAME
        | WS_EX_STATICEDGE
        | WS_EX_APPWINDOW;

    const SWP_NOSIZE: u32 = 0x0001;
    const SWP_NOMOVE: u32 = 0x0002;
    const SWP_NOZORDER: u32 = 0x0004;
    const SWP_NOACTIVATE: u32 = 0x0010;
    const SWP_FRAMECHANGED: u32 = 0x0020;
    const SW_SHOWNOACTIVATE: i32 = 4;
    const SW_HIDE: i32 = 0;

    const WDA_NONE: u32 = 0x0000_0000;
    const WDA_EXCLUDEFROMCAPTURE: u32 = 0x0000_0011;

    const VK_SHIFT: i32 = 0x10;
    const VK_CONTROL: i32 = 0x11;
    const VK_MENU: i32 = 0x12;
    const VK_RCONTROL: i32 = 0xA3;

    pub fn apply_stage_chrome(window: &Window) {
        let hwnd = window.hwnd();
        if hwnd == 0 {
            return;
        }
        unsafe {
            let mut style = GetWindowLongPtrW(hwnd, GWL_STYLE) as usize as u32;
            style &= !FORBIDDEN_STYLE;
            style |= WS_POPUP | WS_CLIPSIBLINGS | WS_CLIPCHILDREN;
            SetWindowLongPtrW(hwnd, GWL_STYLE, style as usize as isize);

            let mut ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            ex &= !FORBIDDEN_EX;
            ex |= WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP;
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex);
            SetWindowPos(
                hwnd,
                0,
                0,
                0,
                0,
                0,
                SWP_NOSIZE | SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }

    pub fn enable_stage_overlay_exstyle(window: &Window, click_through: bool) {
        let hwnd = window.hwnd();
        if hwnd == 0 {
            return;
        }
        unsafe {
            let mut ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            ex |= WS_EX_NOACTIVATE;
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex);
        }
        let _ = set_click_through(window, click_through);
    }

    pub fn set_window_visible_noactivate(window: &Window, visible: bool) {
        let hwnd = window.hwnd();
        if hwnd == 0 {
            return;
        }
        unsafe {
            ShowWindow(hwnd, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
    }

    pub fn set_window_bounds_logical(window: &Window, x: f64, y: f64, w: f64, h: f64) {
        let hwnd = window.hwnd();
        if hwnd == 0 {
            return;
        }
        let scale = window.scale_factor().max(0.5);
        let px = (x * scale).round() as i32;
        let py = (y * scale).round() as i32;
        let pw = (w * scale).round().max(1.0) as i32;
        let ph = (h * scale).round().max(1.0) as i32;
        unsafe {
            SetWindowPos(hwnd, 0, px, py, pw, ph, SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }

    pub fn set_click_through(window: &Window, on: bool) -> bool {
        let hwnd = window.hwnd();
        if hwnd == 0 {
            return false;
        }
        let mut ex = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) };
        if on {
            ex |= WS_EX_TRANSPARENT | WS_EX_LAYERED;
        } else {
            ex &= !WS_EX_TRANSPARENT;
        }
        unsafe { SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex) };
        let after = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) };
        ((after & WS_EX_TRANSPARENT) != 0) == on
    }

    pub fn set_hide_from_capture(window: &Window, hidden: bool) -> bool {
        let hwnd = window.hwnd();
        if hwnd == 0 {
            return false;
        }
        let affinity = if hidden {
            WDA_EXCLUDEFROMCAPTURE
        } else {
            WDA_NONE
        };
        unsafe { SetWindowDisplayAffinity(hwnd, affinity) != 0 }
    }

    pub fn request_focus_saving_previous(window: &Window) -> Option<isize> {
        let hwnd = window.hwnd();
        if hwnd == 0 {
            return None;
        }
        let prev = unsafe { GetForegroundWindow() };
        let mut ex = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) };
        ex &= !(WS_EX_NOACTIVATE | WS_EX_TRANSPARENT);
        unsafe {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex);
            SetForegroundWindow(hwnd);
        }
        if prev != 0 && prev != hwnd {
            Some(prev)
        } else {
            None
        }
    }

    pub fn restore_previous_foreground(window: &Window, prev_hwnd: Option<isize>, click_through: bool) {
        let hwnd = window.hwnd();
        if hwnd != 0 {
            let mut ex = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) };
            ex |= WS_EX_NOACTIVATE;
            if click_through {
                ex |= WS_EX_TRANSPARENT;
            }
            unsafe {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex);
            }
        }
        if let Some(prev) = prev_hwnd {
            if prev != 0 {
                unsafe {
                    SetForegroundWindow(prev);
                }
            }
        }
    }

    pub fn cursor_pos_physical() -> Option<(i32, i32)> {
        let mut pt = POINT { x: 0, y: 0 };
        if unsafe { GetCursorPos(&mut pt) } != 0 {
            Some((pt.x, pt.y))
        } else {
            None
        }
    }

    fn key_down(vk: i32) -> bool {
        let state = unsafe { GetAsyncKeyState(vk) };
        ((state as u16) & 0x8000) != 0
    }

    pub fn modifier_unlock_held() -> bool {
        key_down(VK_RCONTROL)
    }

    /// Returns `(alt, shift, ctrl, currently_pressed_slot_1_to_9)`.
    pub fn poll_hotkey_combo() -> Option<(bool, bool, bool, u8)> {
        let alt = key_down(VK_MENU);
        if !alt {
            return None;
        }
        let shift = key_down(VK_SHIFT);
        let ctrl = key_down(VK_CONTROL);
        for slot in 1u8..=9 {
            let vk = 0x30 + slot as i32; // '1'..'9'
            if key_down(vk) {
                return Some((alt, shift, ctrl, slot));
            }
        }
        None
    }
}

#[cfg(not(windows))]
mod platform {
    use tao::dpi::{LogicalPosition, LogicalSize};
    use tao::window::Window;

    pub fn apply_stage_chrome(_window: &Window) {}

    pub fn enable_stage_overlay_exstyle(window: &Window, click_through: bool) {
        let _ = set_click_through(window, click_through);
    }

    pub fn set_window_visible_noactivate(window: &Window, visible: bool) {
        window.set_visible(visible);
    }

    pub fn set_window_bounds_logical(window: &Window, x: f64, y: f64, w: f64, h: f64) {
        window.set_inner_size(LogicalSize::new(w, h));
        window.set_outer_position(LogicalPosition::new(x, y));
    }

    #[cfg(target_os = "macos")]
    pub fn set_click_through(window: &Window, on: bool) -> bool {
        use core::ffi::{c_char, c_void};
        use tao::platform::macos::WindowExtMacOS;

        #[link(name = "objc")]
        extern "C" {
            fn sel_registerName(name: *const c_char) -> *const c_void;
            fn objc_msgSend();
        }

        let ns_window = window.ns_window();
        if ns_window.is_null() {
            return false;
        }
        unsafe {
            let sel = sel_registerName(b"setIgnoresMouseEvents:\0".as_ptr() as *const c_char);
            let send: extern "C" fn(*mut c_void, *const c_void, i8) =
                std::mem::transmute(objc_msgSend as *const ());
            send(ns_window, sel, if on { 1 } else { 0 });
        }
        true
    }

    #[cfg(not(target_os = "macos"))]
    pub fn set_click_through(_window: &Window, _on: bool) -> bool {
        false
    }

    pub fn set_hide_from_capture(_window: &Window, _hidden: bool) -> bool {
        false
    }

    pub fn request_focus_saving_previous(window: &Window) -> Option<isize> {
        window.set_focus();
        None
    }

    pub fn restore_previous_foreground(
        _window: &Window,
        _prev_hwnd: Option<isize>,
        _click_through: bool,
    ) {
    }

    pub fn cursor_pos_physical() -> Option<(i32, i32)> {
        None
    }

    pub fn modifier_unlock_held() -> bool {
        false
    }

    pub fn poll_hotkey_combo() -> Option<(bool, bool, bool, u8)> {
        None
    }
}

#[cfg(any(windows, target_os = "macos"))]
mod tray {
    use tray_icon::menu::{Menu, MenuId, MenuItem};
    use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

    pub struct StageTray {
        #[allow(dead_code)]
        pub icon: TrayIcon,
        pub toggle_lock: MenuId,
        pub open_cockpit: MenuId,
        pub quit: MenuId,
    }

    fn make_icon() -> Icon {
        const S: u32 = 32;
        let mut rgba = vec![0u8; (S * S * 4) as usize];
        for y in 0..S {
            for x in 0..S {
                let i = ((y * S + x) * 4) as usize;
                let cx = x as i32 - 16;
                let cy = y as i32 - 16;
                if cx * cx + cy * cy > 225 {
                    continue;
                }
                let (r, g, b) = if cx * cx + cy * cy <= 25 {
                    (0x32, 0xD5, 0x83)
                } else {
                    (0x18, 0x1A, 0x20)
                };
                rgba[i] = r;
                rgba[i + 1] = g;
                rgba[i + 2] = b;
                rgba[i + 3] = 255;
            }
        }
        Icon::from_rgba(rgba, S, S).expect("tray icon")
    }

    pub fn build() -> Option<StageTray> {
        let menu = Menu::new();
        let toggle_lock = MenuItem::new("Toggle Click-Through Lock", true, None);
        let open_cockpit = MenuItem::new("Open Magpie Deck Cockpit", true, None);
        let quit = MenuItem::new("Quit Stage", true, None);
        menu.append(&toggle_lock).ok()?;
        menu.append(&open_cockpit).ok()?;
        menu.append(&quit).ok()?;
        let icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("Magpie Deck Stage")
            .with_icon(make_icon())
            .build()
            .ok()?;
        Some(StageTray {
            icon,
            toggle_lock: toggle_lock.id().clone(),
            open_cockpit: open_cockpit.id().clone(),
            quit: quit.id().clone(),
        })
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod tray {
    pub struct StageTray;
    pub fn build() -> Option<StageTray> {
        None
    }
}

struct CockpitWindow {
    window: Window,
    #[allow(dead_code)]
    webview: wry::WebView,
}

fn ensure_and_show_cockpit_window(
    slot: &mut Option<CockpitWindow>,
    event_loop: &EventLoopWindowTarget<()>,
    port: u16,
    token: Option<&str>,
    init_js: &str,
    ipc_queue: &Rc<SharedIpcQueue>,
) {
    if let Some(cw) = slot.as_ref() {
        cw.window.set_visible(true);
        cw.window.set_minimized(false);
        cw.window.set_focus();
        return;
    }

    let cockpit_url = build_cockpit_url(port, token);
    let wb = WindowBuilder::new()
        .with_title("Magpie Deck — Command Cockpit")
        .with_decorations(true)
        .with_resizable(true)
        .with_inner_size(LogicalSize::new(1240.0, 820.0))
        .with_visible(true);

    let window = match wb.build(event_loop) {
        Ok(w) => w,
        Err(err) => {
            eprintln!("Failed to create native Cockpit window: {err}");
            return;
        }
    };

    let queue_ref = Rc::clone(ipc_queue);
    let wv_builder = WebViewBuilder::new()
        .with_url(&cockpit_url)
        .with_devtools(false)
        .with_initialization_script(init_js)
        .with_ipc_handler(move |req: wry::http::Request<String>| {
            if let Ok(msg) = parse_stage_msg(req.body()) {
                queue_ref
                    .pending
                    .borrow_mut()
                    .push(("COCKPIT".to_string(), msg));
            }
        });

    #[cfg(target_os = "linux")]
    let webview_res = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        match window.default_vbox() {
            Some(vbox) => wv_builder.build_gtk(vbox),
            None => Err(wry::Error::InitScriptError),
        }
    };
    #[cfg(not(target_os = "linux"))]
    let webview_res = wv_builder.build(&window);

    match webview_res {
        Ok(webview) => {
            window.set_focus();
            *slot = Some(CockpitWindow { window, webview });
        }
        Err(err) => {
            eprintln!("Failed to create native Cockpit WebView: {err}");
        }
    }
}

struct DisplayStage {
    placement: StagePlacement,
    window: Rc<Window>,
    webview: wry::WebView,
    hit_lease: Rc<RefCell<HitLeaseMachine>>,
    ready: Rc<Cell<bool>>,
    visible: bool,
    saved_foreground: Option<isize>,
}

#[derive(Default)]
struct SharedIpcQueue {
    pending: RefCell<Vec<(String, StageToRustMsg)>>,
}

fn main() {
    let cli = parse_cli_args(std::env::args().skip(1));

    if cli.selftest_ipc {
        match ipc::selftest_ipc() {
            Ok(()) => {
                println!("selftest-ipc: OK");
                std::process::exit(0);
            }
            Err(err) => {
                eprintln!("selftest-ipc: FAILED: {err}");
                std::process::exit(1);
            }
        }
    }

    if cli.selftest_hitlease {
        match hit_lease::selftest_hitlease() {
            Ok(()) => {
                println!("selftest-hitlease: OK");
                std::process::exit(0);
            }
            Err(err) => {
                eprintln!("selftest-hitlease: FAILED: {err}");
                std::process::exit(1);
            }
        }
    }

    let _instance_guard = match SingleInstanceGuard::acquire(cli.port) {
        Some(g) => g,
        None => {
            eprintln!("magpie-deck-stage is already running for port {}", cli.port);
            std::process::exit(0);
        }
    };

    configure_webview2_user_data_dir();

    let token = resolve_token(cli.token.clone());
    let local_env_id = resolve_local_environment_id();
    let stage_url = build_stage_url(cli.port, token.as_deref());
    let init_js = build_init_script(token.as_deref());

    let event_loop = EventLoop::new();

    let primary_pos = event_loop.primary_monitor().map(|m| (m.position().x, m.position().y));
    let mut monitor_specs: Vec<MonitorSpec> = event_loop
        .available_monitors()
        .map(|m| {
            let is_primary = primary_pos
                .map(|(px, py)| m.position().x == px && m.position().y == py)
                .unwrap_or(false);
            monitor_spec_from_tao(&m, is_primary)
        })
        .collect();

    if monitor_specs.is_empty() {
        monitor_specs.push(MonitorSpec {
            id: "DEFAULT_0".into(),
            name: "Default Display".into(),
            physical_bounds: PhysicalRect {
                x: 0,
                y: 0,
                w: 1920,
                h: 1080,
            },
            physical_work_area: PhysicalRect {
                x: 0,
                y: 0,
                w: 1920,
                h: 1040,
            },
            scale_factor: 1.0,
            is_primary: true,
        });
    }

    let ipc_queue = Rc::new(SharedIpcQueue::default());
    let mut stages: Vec<DisplayStage> = Vec::new();

    for spec in &monitor_specs {
        let placed = place_stage_on_monitor(spec);
        let mon_id = placed.monitor_id.clone();

        #[allow(unused_mut)]
        let mut wb = WindowBuilder::new()
            .with_title(format!("Magpie Deck Stage ({mon_id})"))
            .with_decorations(false)
            .with_resizable(false)
            .with_minimizable(false)
            .with_maximizable(false)
            .with_always_on_top(true)
            .with_transparent(true)
            .with_visible(false)
            .with_position(LogicalPosition::new(placed.work_area.x, placed.work_area.y))
            .with_inner_size(LogicalSize::new(placed.work_area.w, placed.work_area.h));

        #[cfg(windows)]
        {
            use tao::platform::windows::WindowBuilderExtWindows;
            wb = wb
                .with_skip_taskbar(true)
                .with_undecorated_shadow(false)
                .with_no_redirection_bitmap(true);
        }
        #[cfg(target_os = "macos")]
        {
            use tao::platform::macos::WindowBuilderExtMacOS;
            wb = wb.with_has_shadow(false);
        }

        let window = match wb.build(&event_loop) {
            Ok(w) => Rc::new(w),
            Err(err) => {
                eprintln!("Failed to create stage window for {mon_id}: {err}");
                continue;
            }
        };

        platform::apply_stage_chrome(&window);

        let queue_ref = Rc::clone(&ipc_queue);
        let mon_id_for_ipc = mon_id.clone();
        let wv_builder = WebViewBuilder::new()
            .with_url(&stage_url)
            .with_transparent(true)
            .with_background_color((0, 0, 0, 0))
            .with_devtools(false)
            .with_initialization_script(&init_js)
            .with_ipc_handler(move |req: wry::http::Request<String>| {
                match parse_stage_msg(req.body()) {
                    Ok(msg) => {
                        queue_ref
                            .pending
                            .borrow_mut()
                            .push((mon_id_for_ipc.clone(), msg));
                    }
                    Err(err) => {
                        eprintln!("Invalid stage IPC on {mon_id_for_ipc}: {err}");
                    }
                }
            });

        #[cfg(target_os = "linux")]
        let webview_res = {
            use tao::platform::unix::WindowExtUnix;
            use wry::WebViewBuilderExtUnix;
            match window.default_vbox() {
                Some(vbox) => wv_builder.build_gtk(vbox),
                None => Err(wry::Error::InitScriptError),
            }
        };
        #[cfg(not(target_os = "linux"))]
        let webview_res = wv_builder.build(&*window);

        let webview = match webview_res {
            Ok(wv) => wv,
            Err(err) => {
                eprintln!("Failed to create WebView for {mon_id}: {err}");
                continue;
            }
        };

        platform::set_window_bounds_logical(
            &window,
            placed.work_area.x,
            placed.work_area.y,
            placed.work_area.w,
            placed.work_area.h,
        );
        platform::enable_stage_overlay_exstyle(&window, true);

        stages.push(DisplayStage {
            placement: placed,
            window,
            webview,
            hit_lease: Rc::new(RefCell::new(HitLeaseMachine::default())),
            ready: Rc::new(Cell::new(false)),
            visible: false,
            saved_foreground: None,
        });
    }

    let tray_handle = tray::build();
    let mut cockpit_window: Option<CockpitWindow> = None;
    if cli.open_cockpit {
        ensure_and_show_cockpit_window(
            &mut cockpit_window,
            &event_loop,
            cli.port,
            token.as_deref(),
            &init_js,
            &ipc_queue,
        );
    }

    if stages.is_empty() && cockpit_window.is_none() {
        eprintln!("No display stages or cockpit window could be initialized.");
        std::process::exit(1);
    }

    let started_at = Instant::now();
    let mut focus_shield = FocusShieldStateMachine::default();
    let mut last_focus_poll = Instant::now() - FOCUS_POLL_INTERVAL;
    let mut last_idle_ms: Option<u64> = None;
    let mut prev_hotkey: Option<(bool, bool, u8)> = None;
    let mut global_lock = false;

    event_loop.run(move |event, target, control_flow| {
        *control_flow = ControlFlow::WaitUntil(Instant::now() + CURSOR_TICK);

        match event {
            Event::WindowEvent {
                window_id,
                event: WindowEvent::CloseRequested,
                ..
            } => {
                if let Some(cw) = cockpit_window.as_ref() {
                    if cw.window.id() == window_id {
                        cw.window.set_visible(false);
                        return;
                    }
                }
                *control_flow = ControlFlow::Exit;
            }
            Event::MainEventsCleared => {
                let now = Instant::now();

                // 1. Drain IPC commands from stage webviews
                let msgs: Vec<(String, StageToRustMsg)> =
                    ipc_queue.pending.borrow_mut().drain(..).collect();

                let mut stage_map: HashMap<String, usize> = HashMap::new();
                for (idx, st) in stages.iter().enumerate() {
                    stage_map.insert(st.placement.monitor_id.clone(), idx);
                }

                for (origin_mon, msg) in msgs {
                    match msg {
                        StageToRustMsg::StageReady { monitor_id } => {
                            let target_idx = stage_map
                                .get(&monitor_id)
                                .or_else(|| stage_map.get(&origin_mon))
                                .copied();
                            if let Some(idx) = target_idx {
                                stages[idx].ready.set(true);
                            }
                        }
                        StageToRustMsg::UpdateHitRects { monitor_id, rects } => {
                            let target_idx = stage_map
                                .get(&monitor_id)
                                .or_else(|| stage_map.get(&origin_mon))
                                .copied();
                            if let Some(idx) = target_idx {
                                stages[idx].hit_lease.borrow_mut().set_rects(rects);
                            }
                        }
                        StageToRustMsg::RequestFocusForInput { .. } => {
                            if let Some(&idx) = stage_map.get(&origin_mon) {
                                stages[idx].hit_lease.borrow_mut().set_input_focus_active(true);
                                let prev = platform::request_focus_saving_previous(&stages[idx].window);
                                if prev.is_some() {
                                    stages[idx].saved_foreground = prev;
                                }
                            }
                        }
                        StageToRustMsg::RestorePreviousForeground => {
                            if let Some(&idx) = stage_map.get(&origin_mon) {
                                let ct = {
                                    let mut hl = stages[idx].hit_lease.borrow_mut();
                                    hl.set_input_focus_active(false);
                                    hl.is_click_through()
                                };
                                let prev = stages[idx].saved_foreground.take();
                                platform::restore_previous_foreground(&stages[idx].window, prev, ct);
                            }
                        }
                        StageToRustMsg::JumpToSession {
                            session_id,
                            client,
                            project_path,
                            pid,
                            environment_id,
                        } => {
                            let resolver = OsJumpBackend::resolver();
                            let outcome = resolver.resolve(&JumpRequest {
                                session_id,
                                client,
                                project_path,
                                pid,
                                session_env_id: environment_id,
                                local_env_id: local_env_id.clone(),
                            });
                            if let jump::JumpOutcome::RemoteGuard { .. } = outcome {
                                eprintln!("Jump blocked by remote-node guard: {outcome:?}");
                            }
                        }
                        StageToRustMsg::SetClickThroughLock { locked } => {
                            global_lock = locked;
                            for st in &stages {
                                st.hit_lease.borrow_mut().set_click_through_lock(locked);
                                let _ = platform::set_click_through(&st.window, locked);
                            }
                        }
                        StageToRustMsg::SetHideFromCapture { hidden } => {
                            for st in &stages {
                                let _ = platform::set_hide_from_capture(&st.window, hidden);
                            }
                        }
                        StageToRustMsg::OpenCockpit => {
                            ensure_and_show_cockpit_window(
                                &mut cockpit_window,
                                target,
                                cli.port,
                                token.as_deref(),
                                &init_js,
                                &ipc_queue,
                            );
                        }
                    }
                }

                // 2. Tray events
                #[cfg(any(windows, target_os = "macos"))]
                while let Ok(ev) = tray_icon::menu::MenuEvent::receiver().try_recv() {
                    if let Some(t) = &tray_handle {
                        if ev.id == t.toggle_lock {
                            global_lock = !global_lock;
                            for st in &stages {
                                st.hit_lease.borrow_mut().set_click_through_lock(global_lock);
                                let _ = platform::set_click_through(&st.window, global_lock);
                            }
                        } else if ev.id == t.open_cockpit {
                            ensure_and_show_cockpit_window(
                                &mut cockpit_window,
                                target,
                                cli.port,
                                token.as_deref(),
                                &init_js,
                                &ipc_queue,
                            );
                        } else if ev.id == t.quit {
                            *control_flow = ControlFlow::Exit;
                            return;
                        }
                    }
                }
                let _ = &tray_handle;

                // 3. Reveal stage windows non-activating once ready (or 3.5s fallback)
                let fallback_ready = started_at.elapsed() >= READY_FALLBACK_TIMEOUT;
                for st in &mut stages {
                    let should_show = st.ready.get() || fallback_ready;
                    if should_show && !st.visible {
                        platform::set_window_visible_noactivate(&st.window, true);
                        st.visible = true;
                    }
                }

                // 4. 32ms hitbox click-through leasing evaluation
                let cursor_px = platform::cursor_pos_physical();
                let unlock_held = platform::modifier_unlock_held();

                for st in &stages {
                    let logical_pt = cursor_px.and_then(|(cx, cy)| {
                        global_physical_cursor_to_stage_logical(cx, cy, &st.placement)
                    });
                    let decision = {
                        let mut lease = st.hit_lease.borrow_mut();
                        lease.set_modifier_unlock_held(unlock_held);
                        lease.evaluate(logical_pt, now)
                    };
                    if decision.click_through_changed {
                        let _ = platform::set_click_through(&st.window, decision.click_through);
                    }
                    if decision.hover_changed {
                        emit_rust_event(
                            &st.webview,
                            &RustToStageMsg::CursorHoverState {
                                hovered_rect_id: decision.hovered_rect_id,
                                modifier_unlock_held: decision.modifier_unlock_held,
                            },
                        );
                    }
                }

                // 5. Focus Shield polling (fullscreen + typing activity)
                if now.saturating_duration_since(last_focus_poll) >= FOCUS_POLL_INTERVAL {
                    last_focus_poll = now;
                    focus_shield.set_fullscreen(focus_shield::fullscreen_app_active());
                    if let Some(idle_ms) = focus_shield::last_input_idle_ms() {
                        if let Some(prev) = last_idle_ms {
                            if idle_ms < prev || idle_ms < 250 {
                                focus_shield.record_keystroke(now);
                            }
                        }
                        last_idle_ms = Some(idle_ms);
                    }
                    if let Some(status) = focus_shield.evaluate(now) {
                        let msg = status.to_rust_msg();
                        for st in &stages {
                            emit_rust_event(&st.webview, &msg);
                        }
                    }
                }

                // 6. Alt+1..9 / Alt+Shift+1..9 / Alt+Ctrl+1..9 global slot hotkeys
                if let Some((alt, shift, ctrl, slot)) = platform::poll_hotkey_combo() {
                    let cur_key = (shift, ctrl, slot);
                    if prev_hotkey != Some(cur_key) {
                        prev_hotkey = Some(cur_key);
                        if let Some(decision) = HotkeySlotMapper::map_hotkey(alt, shift, ctrl, slot) {
                            let evt = decision.to_rust_msg();
                            if let Some(primary) = stages.first() {
                                emit_rust_event(&primary.webview, &evt);
                            }
                        }
                    }
                } else {
                    prev_hotkey = None;
                }
            }
            _ => {}
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cli_flags_and_defaults() {
        let def = parse_cli_args(Vec::<String>::new());
        assert_eq!(def.port, 3477);
        assert!(def.token.is_none());
        assert!(!def.open_cockpit);
        assert!(!def.selftest_ipc);
        assert!(!def.selftest_hitlease);

        let custom = parse_cli_args(vec![
            "--port".into(),
            "4555".into(),
            "--token".into(),
            "secret-tok".into(),
            "--open-cockpit".into(),
            "--selftest-ipc".into(),
            "--selftest-hitlease".into(),
        ]);
        assert_eq!(custom.port, 4555);
        assert_eq!(custom.token.as_deref(), Some("secret-tok"));
        assert!(custom.open_cockpit);
        assert!(custom.selftest_ipc);
        assert!(custom.selftest_hitlease);
    }

    #[test]
    fn builds_stage_url_with_fragment_never_query_and_injects_init_script() {
        let url = build_stage_url(3477, Some("tok_abc"));
        assert_eq!(url, "http://127.0.0.1:3477/stage.html#token=tok_abc");
        assert!(!url.contains("?token="));

        let cockpit = build_cockpit_url(3477, Some("tok_abc"));
        assert_eq!(cockpit, "http://127.0.0.1:3477/#token=tok_abc");
        assert!(!cockpit.contains("?token="));

        let init = build_init_script(Some("tok_abc"));
        assert!(init.contains("window.__MAGPIE_TOKEN__ = \"tok_abc\";"));

        let no_tok_url = build_stage_url(3477, None);
        assert_eq!(no_tok_url, "http://127.0.0.1:3477/stage.html");
    }
}
