pub mod hotkeys;
pub mod jump;
pub mod win32_chrome;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use magpie_contracts::approvals::DecisionAction;
use magpie_contracts::ipc::{FocusShieldReason, StageToTauriMsg, TauriToStageMsg, WindowRole};
use magpie_contracts::settings::HotkeySettings;
use magpie_core::server::{start_daemon, DaemonConfig, RunningDaemon};
use serde::Serialize;
use serde_json::Value;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt as AutostartManagerExt};
use tauri_plugin_updater::UpdaterExt;

use crate::jump::{jump_to_session as resolve_window_jump, JumpOutcome};
use crate::win32_chrome::{
    apply_transparent_chrome, cursor_relative_to_window, is_fullscreen_app_active,
    is_modifier_unlock_held, position_hud_window, position_pet_strip_window, set_click_through,
    set_hide_from_capture, HitRectRegistry,
};

pub struct DesktopAppState {
    pub base_url: String,
    pub token: String,
    pub daemon: Arc<Mutex<Option<RunningDaemon>>>,
    pub hit_rects: Arc<Mutex<HitRectRegistry>>,
    pub click_through_locked: Arc<Mutex<bool>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DaemonConnectionDto {
    pub base_url: String,
    pub token: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckDto {
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[tauri::command]
fn get_daemon_connection(state: State<'_, DesktopAppState>) -> DaemonConnectionDto {
    DaemonConnectionDto {
        base_url: state.base_url.clone(),
        token: state.token.clone(),
    }
}

#[tauri::command]
fn stage_ipc(
    app: AppHandle,
    state: State<'_, DesktopAppState>,
    msg: StageToTauriMsg,
) -> Result<(), String> {
    match msg {
        StageToTauriMsg::StageReady { window_role, .. } => {
            let label = match window_role {
                WindowRole::Hud => "hud",
                WindowRole::PetStrip => "pet-strip",
            };
            if let Some(win) = app.get_webview_window(label) {
                apply_transparent_chrome(&win);
                match window_role {
                    WindowRole::Hud => position_hud_window(&win),
                    WindowRole::PetStrip => position_pet_strip_window(&win, 180.0),
                }
                let _ = set_click_through(&win, true);
            }
        }
        StageToTauriMsg::UpdateHitRects {
            window_role, rects, ..
        } => {
            let label = match window_role {
                WindowRole::Hud => "hud",
                WindowRole::PetStrip => "pet-strip",
            };
            if let Ok(mut reg) = state.hit_rects.lock() {
                reg.set_rects(label, rects);
            }
        }
        StageToTauriMsg::ResizePetStrip {
            height_px, ..
        } => {
            if let Some(win) = app.get_webview_window("pet-strip") {
                position_pet_strip_window(&win, height_px);
            }
        }
        StageToTauriMsg::RequestFocusForInput { .. } => {
            if let Some(win) = app.get_webview_window("hud") {
                let _ = set_click_through(&win, false);
                let _ = win.set_focus();
            }
        }
        StageToTauriMsg::RestorePreviousForeground => {
            if let Some(win) = app.get_webview_window("hud") {
                let _ = set_click_through(&win, true);
            }
        }
        StageToTauriMsg::JumpToSession {
            session_id,
            client,
            project_path,
            pid,
        } => {
            let _ = resolve_window_jump(&session_id, &client, &project_path, pid);
        }
        StageToTauriMsg::SetClickThroughLock { locked } => {
            if let Ok(mut g) = state.click_through_locked.lock() {
                *g = locked;
            }
            for label in ["hud", "pet-strip"] {
                if let Some(win) = app.get_webview_window(label) {
                    let _ = set_click_through(&win, !locked);
                }
            }
        }
        StageToTauriMsg::SetHideFromCapture { hidden } => {
            for label in ["cockpit", "hud", "pet-strip"] {
                if let Some(win) = app.get_webview_window(label) {
                    let _ = set_hide_from_capture(&win, hidden);
                }
            }
        }
    }
    Ok(())
}

#[tauri::command]
fn jump_to_session(
    session_id: String,
    client: String,
    project_path: String,
    pid: Option<u32>,
) -> JumpOutcome {
    resolve_window_jump(&session_id, &client, &project_path, pid)
}

#[tauri::command]
fn toggle_window(app: AppHandle, role: String) -> Result<(), String> {
    let label = match role.as_str() {
        "hud" | "pet-strip" | "cockpit" => role.as_str(),
        _ => return Err(format!("Unknown window role: {role}")),
    };
    if let Some(win) = app.get_webview_window(label) {
        let visible = win.is_visible().unwrap_or(false);
        if visible && label != "cockpit" {
            let _ = win.hide();
        } else {
            let _ = win.show();
            if label == "cockpit" {
                let _ = win.unminimize();
                let _ = win.set_focus();
            } else {
                apply_transparent_chrome(&win);
            }
        }
    }
    Ok(())
}

#[tauri::command]
fn get_autostart(app: AppHandle) -> Result<bool, String> {
    app.autolaunch().is_enabled().map_err(|e| e.to_string())
}

#[tauri::command]
fn set_autostart(app: AppHandle, enabled: bool) -> Result<bool, String> {
    let mgr = app.autolaunch();
    if enabled {
        mgr.enable().map_err(|e| e.to_string())?;
    } else {
        mgr.disable().map_err(|e| e.to_string())?;
    }
    mgr.is_enabled().map_err(|e| e.to_string())
}

#[tauri::command]
async fn check_for_updates(
    app: AppHandle,
    mirror_base: Option<String>,
) -> Result<UpdateCheckDto, String> {
    let custom_url = mirror_base
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let mut builder = app.updater_builder();
    if let Some(ref endpoint_str) = custom_url {
        let parsed = tauri::Url::parse(endpoint_str).map_err(|e| e.to_string())?;
        builder = builder
            .endpoints(vec![parsed])
            .map_err(|e| e.to_string())?;
    }

    let updater = match builder.build() {
        Ok(u) => u,
        Err(e) => {
            return Ok(UpdateCheckDto {
                status: "error".to_string(),
                version: None,
                notes: None,
                endpoint: custom_url,
                message: Some(e.to_string()),
            });
        }
    };

    match updater.check().await {
        Ok(Some(upd)) => Ok(UpdateCheckDto {
            status: "available".to_string(),
            version: Some(upd.version.clone()),
            notes: upd.body.clone(),
            endpoint: custom_url,
            message: None,
        }),
        Ok(None) => Ok(UpdateCheckDto {
            status: "up-to-date".to_string(),
            version: Some(env!("CARGO_PKG_VERSION").to_string()),
            notes: None,
            endpoint: custom_url,
            message: None,
        }),
        Err(e) => Ok(UpdateCheckDto {
            status: "error".to_string(),
            version: None,
            notes: None,
            endpoint: custom_url,
            message: Some(e.to_string()),
        }),
    }
}

fn loopback_http_json(
    port: u16,
    method: &str,
    path: &str,
    token: &str,
    body: Option<&str>,
) -> Option<Value> {
    use std::io::{Read, Write};
    use std::net::TcpStream;

    let mut stream = TcpStream::connect(("127.0.0.1", port)).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(800)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(800)));

    let payload = body.unwrap_or("");
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\nConnection: close\r\n"
    );
    if !payload.is_empty() {
        req.push_str("Content-Type: application/json\r\n");
        req.push_str(&format!("Content-Length: {}\r\n", payload.len()));
    }
    req.push_str("\r\n");
    req.push_str(payload);

    stream.write_all(req.as_bytes()).ok()?;
    let mut buf = Vec::new();
    let _ = stream.read_to_end(&mut buf);
    let raw = String::from_utf8_lossy(&buf);
    let (_, body_part) = raw.split_once("\r\n\r\n")?;
    serde_json::from_str::<Value>(body_part.trim()).ok()
}

fn spawn_stage_monitors(
    app: AppHandle,
    port: u16,
    token: String,
    hit_rects: Arc<Mutex<HitRectRegistry>>,
    click_through_locked: Arc<Mutex<bool>>,
) {
    // 1. Lightweight cursor hit-rect click-through controller (120ms)
    let app_cursor = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_millis(120));
        loop {
            interval.tick().await;
            let locked = click_through_locked.lock().map(|g| *g).unwrap_or(false);
            let unlock_mod = is_modifier_unlock_held();

            for label in ["hud", "pet-strip"] {
                let Some(win) = app_cursor.get_webview_window(label) else {
                    continue;
                };
                if !win.is_visible().unwrap_or(false) {
                    continue;
                }
                if locked || unlock_mod {
                    let _ = set_click_through(&win, false);
                    continue;
                }
                let hit = cursor_relative_to_window(&win).and_then(|(rx, ry)| {
                    hit_rects
                        .lock()
                        .ok()
                        .and_then(|reg| reg.hit_test(label, rx, ry))
                });
                let _ = set_click_through(&win, hit.is_none());
            }
        }
    });

    // 2. Fullscreen Focus Shield poller (1500ms) -> pushes TauriToStageMsg AND updates PetDirector
    let app_shield = app.clone();
    let token_shield = token.clone();
    tauri::async_runtime::spawn(async move {
        let mut prev_fullscreen = false;
        let mut interval = tokio::time::interval(Duration::from_millis(1500));
        loop {
            interval.tick().await;
            let now_fs = is_fullscreen_app_active();
            if now_fs != prev_fullscreen {
                prev_fullscreen = now_fs;
                let msg = TauriToStageMsg::FocusShieldState {
                    active: now_fs,
                    reason: if now_fs {
                        FocusShieldReason::Fullscreen
                    } else {
                        FocusShieldReason::None
                    },
                };
                let _ = app_shield.emit("tauri-stage-event", &msg);
                let body = format!(r#"{{"active":{now_fs}}}"#);
                let tok = token_shield.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    loopback_http_json(port, "POST", "/api/pets/focus-shield", &tok, Some(&body));
                })
                .await;
            }
        }
    });

    // 3. Dedicated lightweight Win32 hotkey thread (registers only while pending asks > 0)
    std::thread::spawn(move || {
        let mut mgr = crate::hotkeys::ActiveHotkeyManager::default();
        let mut last_sync = std::time::Instant::now() - Duration::from_secs(5);
        loop {
            if last_sync.elapsed() >= Duration::from_millis(1200) {
                last_sync = std::time::Instant::now();
                let pending_count = loopback_http_json(port, "GET", "/api/asks", &token, None)
                    .and_then(|v| v.get("asks").and_then(|a| a.as_array()).map(|a| a.len()))
                    .unwrap_or(0);
                let hk_settings = loopback_http_json(port, "GET", "/api/settings", &token, None)
                    .and_then(|v| v.get("hotkeys").cloned())
                    .and_then(|v| serde_json::from_value::<HotkeySettings>(v).ok())
                    .unwrap_or_default();
                let plan = crate::hotkeys::compute_hotkey_plan(&hk_settings, pending_count);
                mgr.reconcile(&plan);
            }

            for triggered in mgr.poll_triggered_slots() {
                if triggered == crate::hotkeys::LEADER_HOTKEY_ID {
                    let _ = toggle_window(app.clone(), "hud".to_string());
                } else if (1..=9).contains(&triggered) {
                    let msg = TauriToStageMsg::HotkeyDecision {
                        slot: triggered as u8,
                        action: DecisionAction::AllowOnce,
                    };
                    let _ = app.emit("tauri-stage-event", &msg);
                }
            }
            std::thread::sleep(Duration::from_millis(80));
        }
    });
}

fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let show_cockpit = MenuItem::with_id(app, "show_cockpit", "Show Cockpit / 显示主控台", true, None::<&str>)?;
    let toggle_hud = MenuItem::with_id(app, "toggle_hud", "Toggle HUD / 显隐 HUD", true, None::<&str>)?;
    let toggle_pets = MenuItem::with_id(app, "toggle_pets", "Toggle Pet Stage / 显隐桌宠", true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "quit", "Quit / 退出 Magpie Deck", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show_cockpit, &toggle_hud, &toggle_pets, &quit_item])?;

    let mut builder = TrayIconBuilder::new()
        .menu(&menu)
        .tooltip("Magpie Deck · 鹊枢")
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show_cockpit" => {
                if let Some(w) = app.get_webview_window("cockpit") {
                    let _ = w.show();
                    let _ = w.unminimize();
                    let _ = w.set_focus();
                }
            }
            "toggle_hud" => {
                let _ = toggle_window(app.clone(), "hud".to_string());
            }
            "toggle_pets" => {
                let _ = toggle_window(app.clone(), "pet-strip".to_string());
            }
            "quit" => {
                if let Some(st) = app.try_state::<DesktopAppState>() {
                    let daemon_opt = st.daemon.lock().ok().and_then(|mut g| g.take());
                    if let Some(d) = daemon_opt {
                        drop(d);
                    }
                }
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let app = tray.app_handle();
                if let Some(w) = app.get_webview_window("cockpit") {
                    let _ = w.show();
                    let _ = w.unminimize();
                    let _ = w.set_focus();
                }
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    let _ = builder.build(app)?;
    Ok(())
}

pub fn run() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("Failed to initialize Tokio runtime for Magpie Deck");

    let daemon = rt
        .block_on(async { start_daemon(DaemonConfig::from_env(None, None)).await })
        .expect("Failed to start embedded magpie-core Rust daemon");

    let daemon_port = daemon.port;
    let base_url = format!("http://127.0.0.1:{daemon_port}");
    let token = daemon.token.clone();
    let token_for_monitors = token.clone();

    let state = DesktopAppState {
        base_url,
        token,
        daemon: Arc::new(Mutex::new(Some(daemon))),
        hit_rects: Arc::new(Mutex::new(HitRectRegistry::default())),
        click_through_locked: Arc::new(Mutex::new(false)),
    };

    let hit_rects_ref = Arc::clone(&state.hit_rects);
    let lock_ref = Arc::clone(&state.click_through_locked);

    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(w) = app.get_webview_window("cockpit") {
                let _ = w.show();
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec!["--minimized"]),
        ))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            get_daemon_connection,
            stage_ipc,
            jump_to_session,
            toggle_window,
            get_autostart,
            set_autostart,
            check_for_updates,
        ])
        .setup(move |app| {
            setup_tray(app.handle())?;

            if let Some(hud) = app.get_webview_window("hud") {
                apply_transparent_chrome(&hud);
                position_hud_window(&hud);
                let _ = set_click_through(&hud, true);
                let _ = hud.show();
            }
            if let Some(strip) = app.get_webview_window("pet-strip") {
                apply_transparent_chrome(&strip);
                position_pet_strip_window(&strip, 180.0);
                let _ = set_click_through(&strip, true);
                let _ = strip.show();
            }

            spawn_stage_monitors(
                app.handle().clone(),
                daemon_port,
                token_for_monitors,
                hit_rects_ref,
                lock_ref,
            );
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "cockpit" {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        });

    let app = builder
        .build(tauri::generate_context!())
        .expect("Failed to build Tauri application");

    app.run(|app_handle, event| {
        if let tauri::RunEvent::Exit = event {
            if let Some(st) = app_handle.try_state::<DesktopAppState>() {
                if let Ok(mut g) = st.daemon.lock() {
                    if let Some(d) = g.take() {
                        drop(d);
                    }
                }
            }
        }
    });
}
