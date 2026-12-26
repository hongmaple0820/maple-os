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

use crate::jump::{jump_to_session as resolve_window_jump, JumpOutcome};
use crate::win32_chrome::{
    apply_transparent_chrome, capture_foreground_window, cursor_relative_to_window,
    ensure_frameless_popup, hwnd_isize, inspect_chrome, is_fullscreen_app_active,
    is_modifier_unlock_held, is_window_visible, position_hud_anchored, position_hud_window,
    position_pet_strip_window, primary_work_area_logical, restore_foreground_window,
    set_click_through, set_hide_from_capture, set_window_bounds_logical, set_window_topmost,
    set_window_visible, snap_hud_bounds, window_bounds_logical, HitRectRegistry,
};

pub struct DesktopAppState {
    pub base_url: String,
    pub token: String,
    pub daemon: Arc<Mutex<Option<RunningDaemon>>>,
    pub hit_rects: Arc<Mutex<HitRectRegistry>>,
    pub click_through_locked: Arc<Mutex<bool>>,
    pub saved_foreground_hwnd: Arc<Mutex<isize>>,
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
    pub download_url: Option<String>,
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
                    WindowRole::Hud => {
                        position_hud_window(&win);
                        let _ = set_click_through(&win, true);
                        set_window_visible(&win, true);
                        set_window_topmost(&win, true);
                    }
                    WindowRole::PetStrip => {
                        position_pet_strip_window(&win, 180.0);
                        let _ = set_click_through(&win, true);
                    }
                }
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
        StageToTauriMsg::ResizeHud {
            width_px,
            height_px,
            anchor,
            x,
            y,
            ..
        } => {
            if let Some(win) = app.get_webview_window("hud") {
                position_hud_anchored(&win, width_px, height_px, &anchor, x, y);
                ensure_frameless_popup(&win);
            }
        }
        StageToTauriMsg::MoveHud {
            delta_x,
            delta_y,
            snap_edge,
            auto_orient,
            ..
        } => {
            if let Some(win) = app.get_webview_window("hud") {
                let wa = primary_work_area_logical(&win);
                let (bx, by, bw, bh) = window_bounds_logical(&win)
                    .unwrap_or((wa.0 + (wa.2 - 480.0) * 0.5, wa.1 + 8.0, 480.0, 64.0));
                let nx = bx + delta_x;
                let ny = by + delta_y;
                if snap_edge {
                    let (sx, sy, pos, suggested_mode) =
                        snap_hud_bounds(nx, ny, bw, bh, wa, 28.0, auto_orient);
                    set_window_bounds_logical(&win, sx, sy, bw, bh);
                    ensure_frameless_popup(&win);
                    let evt = TauriToStageMsg::HudSnapped {
                        position: pos,
                        suggested_mode,
                        x: sx.round() as i32,
                        y: sy.round() as i32,
                    };
                    let _ = app.emit("tauri-stage-event", &evt);
                } else {
                    let cx = nx.clamp(wa.0, (wa.0 + wa.2 - bw).max(wa.0));
                    let cy = ny.clamp(wa.1, (wa.1 + wa.3 - bh).max(wa.1));
                    set_window_bounds_logical(&win, cx, cy, bw, bh);
                    ensure_frameless_popup(&win);
                }
            }
        }
        StageToTauriMsg::SetAlwaysOnTop { enabled } => {
            for label in ["hud", "pet-strip"] {
                if let Some(win) = app.get_webview_window(label) {
                    set_window_topmost(&win, enabled);
                }
            }
        }
        StageToTauriMsg::RequestFocusForInput { .. } => {
            if let Some(win) = app.get_webview_window("hud") {
                let fg = capture_foreground_window();
                let hud_hwnd = hwnd_isize(&win);
                if fg != 0 && fg != hud_hwnd {
                    if let Ok(mut g) = state.saved_foreground_hwnd.lock() {
                        *g = fg;
                    }
                }
                let _ = set_click_through(&win, false);
                let _ = win.set_focus();
            }
        }
        StageToTauriMsg::RestorePreviousForeground => {
            if let Some(win) = app.get_webview_window("hud") {
                let locked = state.click_through_locked.lock().map(|g| *g).unwrap_or(false);
                if !locked {
                    let _ = set_click_through(&win, true);
                }
            }
            let prev = state
                .saved_foreground_hwnd
                .lock()
                .ok()
                .map(|mut g| std::mem::replace(&mut *g, 0))
                .unwrap_or(0);
            if prev != 0 {
                let _ = restore_foreground_window(prev);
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
        StageToTauriMsg::FocusCockpitTarget {
            domain,
            target_kind,
            target_id,
            ask_id,
        } => {
            if let Some(win) = app.get_webview_window("cockpit") {
                let _ = win.show();
                let _ = win.unminimize();
                let _ = win.set_focus();
            }
            let evt = TauriToStageMsg::CockpitFocusRequested {
                domain,
                target_kind,
                target_id,
                ask_id,
            };
            let _ = app.emit("tauri-stage-event", &evt);
        }
        StageToTauriMsg::NotifyActiveContext {
            active_room_title,
            active_session_id,
            active_pet_id,
        } => {
            let evt = TauriToStageMsg::ActiveContextChanged {
                active_room_title,
                active_session_id,
                active_pet_id,
            };
            let _ = app.emit("tauri-stage-event", &evt);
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
        if label == "cockpit" {
            let _ = win.show();
            let _ = win.unminimize();
            let _ = win.set_focus();
        } else {
            let visible = is_window_visible(&win);
            set_window_visible(&win, !visible);
            if !visible {
                set_window_topmost(&win, true);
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
fn open_external_url(url: String) -> Result<(), String> {
    let trimmed = url.trim();
    if !trimmed.starts_with("https://") && !trimmed.starts_with("http://") {
        return Err("Only http:// or https:// URLs are permitted".to_string());
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", trimmed])
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(trimmed)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(trimmed)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
async fn check_for_updates(mirror_base: Option<String>) -> Result<UpdateCheckDto, String> {
    let custom_url = mirror_base
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let endpoint = custom_url
        .clone()
        .unwrap_or_else(|| "https://api.github.com/repos/hongmaple0820/maple-os/releases/latest".to_string());

    let client = match reqwest::Client::builder()
        .user_agent(concat!("maple-os/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(8))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            return Ok(UpdateCheckDto {
                status: "error".to_string(),
                version: None,
                notes: None,
                endpoint: Some(endpoint),
                download_url: None,
                message: Some(e.to_string()),
            });
        }
    };

    let resp = match client.get(&endpoint).send().await {
        Ok(r) => r,
        Err(e) => {
            return Ok(UpdateCheckDto {
                status: "error".to_string(),
                version: None,
                notes: None,
                endpoint: Some(endpoint),
                download_url: None,
                message: Some(e.to_string()),
            });
        }
    };

    if !resp.status().is_success() {
        return Ok(UpdateCheckDto {
            status: "error".to_string(),
            version: None,
            notes: None,
            endpoint: Some(endpoint),
            download_url: None,
            message: Some(format!("HTTP {}", resp.status())),
        });
    }

    let body_text = match resp.text().await {
        Ok(t) => t,
        Err(e) => {
            return Ok(UpdateCheckDto {
                status: "error".to_string(),
                version: None,
                notes: None,
                endpoint: Some(endpoint),
                download_url: None,
                message: Some(e.to_string()),
            });
        }
    };

    let json: Value = match serde_json::from_str(&body_text) {
        Ok(v) => v,
        Err(e) => {
            return Ok(UpdateCheckDto {
                status: "error".to_string(),
                version: None,
                notes: None,
                endpoint: Some(endpoint),
                download_url: None,
                message: Some(e.to_string()),
            });
        }
    };

    let raw_ver = json
        .get("version")
        .or_else(|| json.get("tag_name"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .trim_start_matches('v')
        .to_string();

    if raw_ver.is_empty() {
        return Ok(UpdateCheckDto {
            status: "error".to_string(),
            version: None,
            notes: None,
            endpoint: Some(endpoint),
            download_url: None,
            message: Some("Update metadata missing version/tag_name".to_string()),
        });
    }

    let notes = json
        .get("notes")
        .or_else(|| json.get("body"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let download_url = json
        .get("platforms")
        .and_then(|p| p.get("windows-x86_64").or_else(|| p.get("darwin-aarch64")))
        .and_then(|p| p.get("url"))
        .and_then(|v| v.as_str())
        .or_else(|| {
            json.get("assets")
                .and_then(|a| a.as_array())
                .and_then(|arr| {
                    arr.iter()
                        .find(|item| {
                            item.get("name")
                                .and_then(|n| n.as_str())
                                .is_some_and(|n| n.ends_with(".exe") || n.ends_with(".msi"))
                        })
                        .or_else(|| arr.first())
                })
                .and_then(|a| a.get("browser_download_url"))
                .and_then(|v| v.as_str())
        })
        .or_else(|| json.get("html_url").and_then(|v| v.as_str()))
        .map(|s| s.to_string());

    if is_semver_newer(&raw_ver, env!("CARGO_PKG_VERSION")) {
        Ok(UpdateCheckDto {
            status: "available".to_string(),
            version: Some(raw_ver),
            notes,
            endpoint: Some(endpoint),
            download_url,
            message: None,
        })
    } else {
        Ok(UpdateCheckDto {
            status: "up-to-date".to_string(),
            version: Some(env!("CARGO_PKG_VERSION").to_string()),
            notes,
            endpoint: Some(endpoint),
            download_url,
            message: None,
        })
    }
}

fn parse_semver_key(raw: &str) -> (u64, u64, u64, bool, String) {
    let trimmed = raw.trim().trim_start_matches('v');
    let without_build = trimmed.split('+').next().unwrap_or(trimmed);
    let (core, pre) = match without_build.split_once('-') {
        Some((c, p)) => (c, p.to_string()),
        None => (without_build, String::new()),
    };
    let mut parts = core.split('.');
    let major = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let minor = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let patch = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    // Stable release (pre.is_empty()) ranks higher than prerelease of same triplet
    (major, minor, patch, pre.is_empty(), pre)
}

pub fn is_semver_newer(candidate: &str, current: &str) -> bool {
    parse_semver_key(candidate) > parse_semver_key(current)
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
                if !is_window_visible(&win) {
                    continue;
                }
                ensure_frameless_popup(&win);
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

    // 3. Dedicated lightweight Win32 hotkey thread (registers slots only while pending asks > 0, plus leader & voice wake)
    std::thread::spawn(move || {
        let mut mgr = crate::hotkeys::ActiveHotkeyManager::default();
        let mut last_sync = std::time::Instant::now() - Duration::from_secs(5);
        let mut current_voice_chord = "Ctrl+Alt+V".to_string();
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
                if let Some(ref vw) = plan.voice_wake {
                    current_voice_chord = vw.clone();
                }
                mgr.reconcile(&plan);
            }

            for triggered in mgr.poll_triggered_slots() {
                if triggered == crate::hotkeys::LEADER_HOTKEY_ID {
                    let _ = toggle_window(app.clone(), "hud".to_string());
                } else if triggered == crate::hotkeys::VOICE_WAKE_HOTKEY_ID {
                    let pet_visible = app
                        .get_webview_window("pet-strip")
                        .map(|w| is_window_visible(&w))
                        .unwrap_or(false);
                    if !pet_visible {
                        if let Some(w) = app.get_webview_window("cockpit") {
                            let _ = w.show();
                            let _ = w.unminimize();
                            let _ = w.set_focus();
                        }
                    }
                    let msg = TauriToStageMsg::VoiceWakeTriggered {
                        pet_id: None,
                        chord: current_voice_chord.clone(),
                    };
                    let _ = app.emit("tauri-stage-event", &msg);
                    let wake_body = serde_json::json!({
                        "chord": current_voice_chord,
                        "source": "global-hotkey",
                    })
                    .to_string();
                    let _ = loopback_http_json(
                        port,
                        "POST",
                        "/api/pets/voice/wake",
                        &token,
                        Some(&wake_body),
                    );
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
    let quit_item = MenuItem::with_id(app, "quit", "Quit / 退出 MapleOS", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show_cockpit, &toggle_hud, &toggle_pets, &quit_item])?;

    let mut builder = TrayIconBuilder::new()
        .menu(&menu)
        .tooltip("MapleOS")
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

fn report_fatal_startup(msg: &str) {
    let cfg = DaemonConfig::from_env(None, None);
    let _ = std::fs::create_dir_all(&cfg.deck_home);
    let log_path = cfg.deck_home.join("desktop-crash.log");
    let _ = std::fs::write(&log_path, format!("{msg}\n"));
    eprintln!("{msg}");

    #[cfg(target_os = "windows")]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;

        #[link(name = "user32")]
        extern "system" {
            fn MessageBoxW(hwnd: isize, text: *const u16, caption: *const u16, utype: u32) -> i32;
        }
        let text: Vec<u16> = OsStr::new(msg).encode_wide().chain(Some(0)).collect();
        let title: Vec<u16> = OsStr::new("MapleOS 启动失败")
            .encode_wide()
            .chain(Some(0))
            .collect();
        unsafe {
            MessageBoxW(0, text.as_ptr(), title.as_ptr(), 0x0000_0010);
        }
    }
}

fn try_attach_existing_daemon(cfg: &DaemonConfig) -> Option<(u16, String)> {
    let lock_raw = std::fs::read_to_string(cfg.deck_home.join("daemon.lock")).ok()?;
    let lock_json: Value = serde_json::from_str(&lock_raw).ok()?;
    let port = lock_json
        .get("httpPort")
        .or_else(|| lock_json.get("port"))?
        .as_u64()? as u16;
    let token = std::fs::read_to_string(cfg.deck_home.join("daemon.token"))
        .ok()?
        .trim()
        .to_string();
    if token.is_empty() {
        return None;
    }
    if let Some(health) = loopback_http_json(port, "GET", "/api/health", &token, None) {
        if health.get("ok").and_then(|v| v.as_bool()) == Some(true) {
            return Some((port, token));
        }
    }
    let state = loopback_http_json(port, "GET", "/api/state", &token, None)?;
    if state
        .get("environmentId")
        .and_then(|v| v.as_str())
        .is_some_and(|s| !s.is_empty())
    {
        Some((port, token))
    } else {
        None
    }
}

async fn start_or_attach_daemon() -> Result<(u16, String, Option<RunningDaemon>), String> {
    let cfg = DaemonConfig::from_env(None, None);
    match start_daemon(cfg.clone()).await {
        Ok(d) => Ok((d.port, d.token.clone(), Some(d))),
        Err(first_err) => {
            if let Some((port, token)) = try_attach_existing_daemon(&cfg) {
                return Ok((port, token, None));
            }
            let fallback_cfg = DaemonConfig::from_env(Some(0), None);
            start_daemon(fallback_cfg)
                .await
                .map(|d| (d.port, d.token.clone(), Some(d)))
                .map_err(|fallback_err| format!("{first_err}; ephemeral fallback failed: {fallback_err}"))
        }
    }
}

/// Single expansion point for `tauri::generate_context!()` so macOS debug/test builds
/// do not emit duplicate `_EMBED_INFO_PLIST` linker symbols across `run` and `run_selftest_chrome`.
fn build_tauri_context() -> tauri::Context {
    tauri::generate_context!()
}

fn run_selftest_chrome() {
    let builder = tauri::Builder::default().setup(|app| {
        let hud_cfg = app
            .config()
            .app
            .windows
            .iter()
            .find(|w| w.label == "hud")
            .cloned()
            .ok_or_else(|| "Missing `hud` window config".to_string())?;
        let selftest_data_dir = std::env::temp_dir().join("magpie-deck-selftest-wv2");
        let _ = std::fs::create_dir_all(&selftest_data_dir);
        let hud = match tauri::WebviewWindowBuilder::from_config(app.handle(), &hud_cfg) {
            Ok(wb) => match wb.data_directory(selftest_data_dir).build() {
                Ok(w) => w,
                Err(err) => {
                    eprintln!("selftest-chrome blocked (exit 2): WebView2 unavailable in isolated desktop: {err}");
                    std::process::exit(2);
                }
            },
            Err(err) => {
                eprintln!("selftest-chrome failed building HUD config: {err}");
                std::process::exit(1);
            }
        };
        apply_transparent_chrome(&hud);
        position_hud_window(&hud);
        set_window_visible(&hud, true);
        set_window_topmost(&hud, true);

        let app_handle = app.handle().clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(120)).await;
            let app_main = app_handle.clone();
            let _ = app_handle.run_on_main_thread(move || {
                let Some(hud) = app_main.get_webview_window("hud") else {
                    eprintln!("selftest-chrome failed: missing `hud` window");
                    std::process::exit(1);
                };
                ensure_frameless_popup(&hud);
                let ct_on = set_click_through(&hud, true);
                let ct_off = set_click_through(&hud, false);
                let (style, ex, ww, wh, cw, ch) = inspect_chrome(&hud);
                let has_caption = (style & 0x00C8_0000) != 0;
                let has_popup = (style & 0x8000_0000) != 0;
                let has_win_edge = (ex & 0x0000_0100) != 0;
                let has_no_redir = (ex & 0x0020_0000) != 0;
                let exact_rect = ww > 0 && ww == cw && wh > 0 && wh == ch;

                set_window_bounds_logical(&hud, 8.0, 120.0, 70.0, 260.0);
                ensure_frameless_popup(&hud);
                let (ds, de, dww, dwh, dcw, dch) = inspect_chrome(&hud);
                let scale = hud.scale_factor().unwrap_or(1.0).max(1.0);
                let dock_ok = dww > 0
                    && dww == dcw
                    && dwh > 0
                    && dwh == dch
                    && (dww as f64 - 70.0 * scale).abs() <= 2.0
                    && (dwh as f64 - 260.0 * scale).abs() <= 2.0
                    && (ds & 0x00C8_0000) == 0
                    && (ds & 0x8000_0000) != 0
                    && (de & 0x0000_0100) == 0;

                println!(
                    "style=0x{style:08X} ex=0x{ex:08X} hasCaption={has_caption} hasPopup={has_popup} hasWinEdge={has_win_edge} hasNoRedir={has_no_redir} ctOn={ct_on} ctOff={ct_off} win={ww}x{wh} client={cw}x{ch} dockWin={dww}x{dwh} dockClient={dcw}x{dch} dockOk={dock_ok}"
                );
                let pass = !has_caption && has_popup && !has_win_edge && exact_rect && dock_ok;
                std::process::exit(if pass { 0 } else { 1 });
            });
        });
        Ok(())
    });

    match builder.build(build_tauri_context()) {
        Ok(app) => app.run(|_, _| {}),
        Err(e) => {
            eprintln!("selftest-chrome failed to build Tauri app: {e}");
            std::process::exit(1);
        }
    }
}

pub fn run() {
    if std::env::args().any(|a| a == "--selftest-chrome") {
        run_selftest_chrome();
        return;
    }

    let minimized_launch = std::env::args().any(|a| a == "--minimized");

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
        .invoke_handler(tauri::generate_handler![
            get_daemon_connection,
            stage_ipc,
            jump_to_session,
            toggle_window,
            get_autostart,
            set_autostart,
            check_for_updates,
            open_external_url,
        ])
        .setup(move |app| {
            let (daemon_port, token, owned_daemon) = tauri::async_runtime::block_on(start_or_attach_daemon())
                .map_err(|e| {
                    report_fatal_startup(&format!("Failed to start MapleOS daemon: {e}"));
                    e
                })?;

            let base_url = format!("http://127.0.0.1:{daemon_port}");
            let token_for_monitors = token.clone();
            let hit_rects = Arc::new(Mutex::new(HitRectRegistry::default()));
            let click_through_locked = Arc::new(Mutex::new(false));
            let hit_rects_ref = Arc::clone(&hit_rects);
            let lock_ref = Arc::clone(&click_through_locked);

            app.manage(DesktopAppState {
                base_url,
                token,
                daemon: Arc::new(Mutex::new(owned_daemon)),
                hit_rects,
                click_through_locked,
                saved_foreground_hwnd: Arc::new(Mutex::new(0)),
            });

            setup_tray(app.handle())?;

            let win_configs = app.config().app.windows.clone();
            for wc in &win_configs {
                match tauri::WebviewWindowBuilder::from_config(app.handle(), wc) {
                    Ok(wb) => {
                        if let Err(err) = wb.build() {
                            let msg = format!("Window `{}` failed to build: {err}", wc.label);
                            eprintln!("{msg}");
                            if wc.label == "cockpit" {
                                report_fatal_startup(&msg);
                                return Err(err.into());
                            }
                        }
                    }
                    Err(err) => {
                        let msg = format!("Window `{}` config error: {err}", wc.label);
                        eprintln!("{msg}");
                        if wc.label == "cockpit" {
                            report_fatal_startup(&msg);
                            return Err(err.into());
                        }
                    }
                }
            }

            if let Some(cockpit) = app.get_webview_window("cockpit") {
                if minimized_launch {
                    let _ = cockpit.hide();
                } else {
                    let _ = cockpit.show();
                    let _ = cockpit.unminimize();
                    let _ = cockpit.set_focus();
                }
            }

            if let Some(hud) = app.get_webview_window("hud") {
                apply_transparent_chrome(&hud);
                position_hud_window(&hud);
                let _ = set_click_through(&hud, true);
            }
            if let Some(strip) = app.get_webview_window("pet-strip") {
                apply_transparent_chrome(&strip);
                position_pet_strip_window(&strip, 180.0);
                let _ = set_click_through(&strip, true);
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

    let app = match builder.build(build_tauri_context()) {
        Ok(app) => app,
        Err(e) => {
            report_fatal_startup(&format!("Failed to initialize MapleOS window shell: {e}"));
            return;
        }
    };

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

#[cfg(test)]
mod semver_tests {
    use super::is_semver_newer;

    #[test]
    fn semver_handles_stable_and_prerelease_correctly() {
        assert!(is_semver_newer("2.1.0", "2.0.0"));
        assert!(is_semver_newer("v2.0.1", "2.0.0"));
        assert!(is_semver_newer("2.0.0", "2.0.0-rc.1"));
        assert!(!is_semver_newer("2.0.0-beta.1", "2.0.0"));
        assert!(!is_semver_newer("2.0.0", "2.0.0"));
    }
}
