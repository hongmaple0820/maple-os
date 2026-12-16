use std::collections::HashMap;

use magpie_contracts::ipc::HitRect;
use tauri::WebviewWindow;

/// Tracks compact interactive hit regions per window for click-through routing.
#[derive(Debug, Default)]
pub struct HitRectRegistry {
    by_window: HashMap<String, Vec<HitRect>>,
}

impl HitRectRegistry {
    pub fn set_rects(&mut self, window_label: &str, rects: Vec<HitRect>) {
        self.by_window.insert(window_label.to_string(), rects);
    }

    pub fn get_rects(&self, window_label: &str) -> &[HitRect] {
        self.by_window
            .get(window_label)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Returns the ID of the topmost interactive rect containing `(rel_x, rel_y)` in logical px.
    pub fn hit_test(&self, window_label: &str, rel_x: f64, rel_y: f64) -> Option<String> {
        let rects = self.by_window.get(window_label)?;
        for rect in rects.iter().rev() {
            if !rect.interactive || rect.w <= 0.0 || rect.h <= 0.0 {
                continue;
            }
            if rel_x >= rect.x
                && rel_x <= rect.x + rect.w
                && rel_y >= rect.y
                && rel_y <= rect.y + rect.h
            {
                return Some(rect.id.clone());
            }
        }
        None
    }
}

/// Pure-Rust fullscreen notification-state check (`3 = D3D_FULLSCREEN`, `4 = PRESENTATION_MODE`).
pub fn should_hide_for_notification_state(state: i32) -> bool {
    matches!(state, 3 | 4)
}

#[cfg(windows)]
pub fn hwnd_isize(window: &WebviewWindow) -> isize {
    window.hwnd().map(|h| h.0 as isize).unwrap_or(0)
}

#[cfg(not(windows))]
pub fn hwnd_isize(_window: &WebviewWindow) -> isize {
    0
}

#[cfg(windows)]
mod win32 {
    use core::ffi::c_void;

    #[repr(C)]
    pub struct Point {
        pub x: i32,
        pub y: i32,
    }

    #[repr(C)]
    pub struct Rect {
        pub left: i32,
        pub top: i32,
        pub right: i32,
        pub bottom: i32,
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
        fn GetCursorPos(pt: *mut Point) -> i32;
        fn GetWindowRect(hwnd: isize, rect: *mut Rect) -> i32;
        fn GetClientRect(hwnd: isize, rect: *mut Rect) -> i32;
        fn ShowWindow(hwnd: isize, cmd_show: i32) -> i32;
        fn IsWindowVisible(hwnd: isize) -> i32;
        fn GetAsyncKeyState(vkey: i32) -> i16;
        fn SystemParametersInfoW(ui_action: u32, ui_param: u32, pv_param: *mut Rect, f_win_ini: u32) -> i32;
        fn SetWindowDisplayAffinity(hwnd: isize, affinity: u32) -> i32;
        fn GetForegroundWindow() -> isize;
        fn SetForegroundWindow(hwnd: isize) -> i32;
        fn IsWindow(hwnd: isize) -> i32;
    }

    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: isize,
            attr: u32,
            value: *const c_void,
            size: u32,
        ) -> i32;
    }

    #[link(name = "shell32")]
    extern "system" {
        fn SHQueryUserNotificationState(state: *mut i32) -> i32;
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

    const WS_EX_WINDOWEDGE: u32 = 0x0000_0100;
    const WS_EX_CLIENTEDGE: u32 = 0x0000_0200;
    const WS_EX_DLGMODALFRAME: u32 = 0x0000_0001;
    const WS_EX_STATICEDGE: u32 = 0x0002_0000;
    const WS_EX_APPWINDOW: u32 = 0x0004_0000;
    const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
    const WS_EX_NOREDIRECTIONBITMAP: u32 = 0x0020_0000;
    const WS_EX_NOACTIVATE: u32 = 0x0800_0000;
    const WS_EX_TRANSPARENT: u32 = 0x0000_0020;
    const WS_EX_LAYERED: u32 = 0x0008_0000;

    const FORBIDDEN_EX: u32 = WS_EX_WINDOWEDGE
        | WS_EX_CLIENTEDGE
        | WS_EX_DLGMODALFRAME
        | WS_EX_STATICEDGE
        | WS_EX_APPWINDOW;

    const SWP_NOSIZE: u32 = 0x0001;
    const SWP_NOMOVE: u32 = 0x0002;
    const SWP_NOZORDER: u32 = 0x0004;
    const SWP_NOACTIVATE: u32 = 0x0010;
    const SWP_FRAMECHANGED: u32 = 0x0020;

    const HWND_TOPMOST: isize = -1;
    const HWND_NOTOPMOST: isize = -2;
    const SW_HIDE: i32 = 0;
    const SW_SHOWNOACTIVATE: i32 = 4;

    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWCP_DONOTROUND: u32 = 1;
    const DWMWA_BORDER_COLOR: u32 = 34;
    const DWMWA_COLOR_NONE: u32 = 0xFFFFFFFE;
    const SPI_GETWORKAREA: u32 = 0x0030;
    const WDA_NONE: u32 = 0x0000_0000;
    const WDA_EXCLUDEFROMCAPTURE: u32 = 0x0000_0011;
    const VK_RCONTROL: i32 = 0xA3;

    pub fn apply_transparent_chrome(hwnd: isize) {
        if hwnd == 0 {
            return;
        }
        unsafe {
            let mut style = GetWindowLongPtrW(hwnd, GWL_STYLE) as usize as u32;
            style &= !FORBIDDEN_STYLE;
            style |= WS_POPUP | WS_CLIPSIBLINGS | WS_CLIPCHILDREN;
            SetWindowLongPtrW(hwnd, GWL_STYLE, style as usize as isize);

            let mut ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as usize as u32;
            ex_style &= !FORBIDDEN_EX;
            ex_style |= WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP;
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex_style as usize as isize);

            SetWindowPos(
                hwnd,
                0,
                0,
                0,
                0,
                0,
                SWP_NOSIZE | SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );

            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &DWMWCP_DONOTROUND as *const u32 as *const c_void,
                std::mem::size_of::<u32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR,
                &DWMWA_COLOR_NONE as *const u32 as *const c_void,
                std::mem::size_of::<u32>() as u32,
            );
        }
    }

    pub fn ensure_frameless_popup(hwnd: isize) {
        if hwnd == 0 {
            return;
        }
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as usize as u32;
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as usize as u32;
            if (style & FORBIDDEN_STYLE) != 0
                || (style & WS_POPUP) == 0
                || (ex & FORBIDDEN_EX) != 0
                || (ex & WS_EX_TOOLWINDOW) == 0
            {
                apply_transparent_chrome(hwnd);
            }
        }
    }

    pub fn set_window_visible(hwnd: isize, visible: bool) {
        if hwnd == 0 {
            return;
        }
        ensure_frameless_popup(hwnd);
        unsafe {
            ShowWindow(hwnd, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
    }

    pub fn is_window_visible(hwnd: isize) -> bool {
        if hwnd == 0 {
            return false;
        }
        unsafe { IsWindowVisible(hwnd) != 0 }
    }

    pub fn set_window_topmost(hwnd: isize, topmost: bool) {
        if hwnd == 0 {
            return;
        }
        ensure_frameless_popup(hwnd);
        unsafe {
            SetWindowPos(
                hwnd,
                if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST },
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    pub fn set_window_bounds(hwnd: isize, scale: f64, x: f64, y: f64, w: f64, h: f64) {
        if hwnd == 0 {
            return;
        }
        ensure_frameless_popup(hwnd);
        let s = scale.max(1.0);
        let px = (x * s).round() as i32;
        let py = (y * s).round() as i32;
        let pw = (w * s).round().max(1.0) as i32;
        let ph = (h * s).round().max(1.0) as i32;
        unsafe {
            SetWindowPos(
                hwnd,
                0,
                px,
                py,
                pw,
                ph,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    pub fn inspect_chrome(hwnd: isize) -> (u32, u32, i32, i32, i32, i32) {
        if hwnd == 0 {
            return (0, 0, 0, 0, 0, 0);
        }
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as usize as u32;
            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as usize as u32;
            let mut wr = Rect { left: 0, top: 0, right: 0, bottom: 0 };
            let mut cr = Rect { left: 0, top: 0, right: 0, bottom: 0 };
            GetWindowRect(hwnd, &mut wr);
            GetClientRect(hwnd, &mut cr);
            (
                style,
                ex_style,
                wr.right - wr.left,
                wr.bottom - wr.top,
                cr.right - cr.left,
                cr.bottom - cr.top,
            )
        }
    }

    pub fn set_click_through(hwnd: isize, on: bool) -> bool {
        if hwnd == 0 {
            return false;
        }
        ensure_frameless_popup(hwnd);
        unsafe {
            let mut style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as usize as u32;
            style |= WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            if on {
                style |= WS_EX_TRANSPARENT | WS_EX_LAYERED;
            } else {
                style &= !WS_EX_TRANSPARENT;
            }
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style as usize as isize);
            let after = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as usize as u32;
            ((after & WS_EX_TRANSPARENT) != 0) == on
        }
    }

    pub fn set_hide_from_capture(hwnd: isize, hidden: bool) -> bool {
        if hwnd == 0 {
            return false;
        }
        unsafe {
            SetWindowDisplayAffinity(hwnd, if hidden { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE }) != 0
        }
    }

    pub fn right_ctrl_held() -> bool {
        unsafe { ((GetAsyncKeyState(VK_RCONTROL) as u16) & 0x8000) != 0 }
    }

    pub fn cursor_relative_to_hwnd(hwnd: isize, scale: f64) -> Option<(f64, f64)> {
        if hwnd == 0 {
            return None;
        }
        let mut pt = Point { x: 0, y: 0 };
        let mut wr = Rect { left: 0, top: 0, right: 0, bottom: 0 };
        unsafe {
            if GetCursorPos(&mut pt) == 0 || GetWindowRect(hwnd, &mut wr) == 0 {
                return None;
            }
        }
        if pt.x < wr.left || pt.x > wr.right || pt.y < wr.top || pt.y > wr.bottom {
            return None;
        }
        let s = scale.max(1.0);
        Some(((pt.x - wr.left) as f64 / s, (pt.y - wr.top) as f64 / s))
    }

    pub fn primary_work_area() -> Option<(i32, i32, i32, i32)> {
        let mut rc = Rect { left: 0, top: 0, right: 0, bottom: 0 };
        let ok = unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut rc, 0) };
        if ok == 0 {
            return None;
        }
        Some((rc.left, rc.top, rc.right - rc.left, rc.bottom - rc.top))
    }

    pub fn is_fullscreen_active() -> bool {
        let mut state: i32 = 0;
        let hr = unsafe { SHQueryUserNotificationState(&mut state) };
        hr == 0 && super::should_hide_for_notification_state(state)
    }

    pub fn capture_foreground_hwnd() -> isize {
        unsafe { GetForegroundWindow() }
    }

    pub fn restore_foreground_hwnd(hwnd: isize) -> bool {
        if hwnd == 0 {
            return false;
        }
        unsafe {
            if IsWindow(hwnd) == 0 {
                return false;
            }
            SetForegroundWindow(hwnd) != 0
        }
    }

    pub fn window_rect_logical(hwnd: isize, scale: f64) -> Option<(f64, f64, f64, f64)> {
        if hwnd == 0 {
            return None;
        }
        let mut wr = Rect { left: 0, top: 0, right: 0, bottom: 0 };
        let ok = unsafe { GetWindowRect(hwnd, &mut wr) };
        if ok == 0 {
            return None;
        }
        let s = scale.max(1.0);
        Some((
            wr.left as f64 / s,
            wr.top as f64 / s,
            (wr.right - wr.left) as f64 / s,
            (wr.bottom - wr.top) as f64 / s,
        ))
    }
}

pub fn apply_transparent_chrome(window: &WebviewWindow) {
    #[cfg(windows)]
    win32::apply_transparent_chrome(hwnd_isize(window));
    #[cfg(not(windows))]
    let _ = window;
}

/// O(1) check that strips any restored caption/border styles back to a frameless popup.
pub fn ensure_frameless_popup(window: &WebviewWindow) {
    #[cfg(windows)]
    win32::ensure_frameless_popup(hwnd_isize(window));
    #[cfg(not(windows))]
    let _ = window;
}

/// Synchronously toggles window visibility via Win32 `ShowWindow(SW_SHOWNOACTIVATE / SW_HIDE)`.
pub fn set_window_visible(window: &WebviewWindow, visible: bool) {
    #[cfg(windows)]
    win32::set_window_visible(hwnd_isize(window), visible);
    #[cfg(not(windows))]
    {
        if visible {
            let _ = window.show();
        } else {
            let _ = window.hide();
        }
    }
}

/// Checks native window visibility via Win32 `IsWindowVisible` to avoid `tao` state drift.
pub fn is_window_visible(window: &WebviewWindow) -> bool {
    #[cfg(windows)]
    {
        win32::is_window_visible(hwnd_isize(window))
    }
    #[cfg(not(windows))]
    {
        window.is_visible().unwrap_or(false)
    }
}

/// Synchronously updates topmost Z-order without activating or restoring window chrome.
pub fn set_window_topmost(window: &WebviewWindow, topmost: bool) {
    #[cfg(windows)]
    win32::set_window_topmost(hwnd_isize(window), topmost);
    #[cfg(not(windows))]
    {
        let _ = window.set_always_on_top(topmost);
    }
}

/// Synchronously sets window position and size in logical pixels via Win32 `SetWindowPos`.
pub fn set_window_bounds_logical(window: &WebviewWindow, x: f64, y: f64, w: f64, h: f64) {
    #[cfg(windows)]
    {
        let scale = window.scale_factor().unwrap_or(1.0).max(1.0);
        win32::set_window_bounds(hwnd_isize(window), scale, x, y, w, h);
    }
    #[cfg(not(windows))]
    {
        let _ = window.set_size(tauri::LogicalSize::new(w, h));
        let _ = window.set_position(tauri::LogicalPosition::new(x, y));
    }
}

/// Inspects `(style, ex_style, win_w, win_h, client_w, client_h)` for chrome self-testing.
pub fn inspect_chrome(window: &WebviewWindow) -> (u32, u32, i32, i32, i32, i32) {
    #[cfg(windows)]
    {
        win32::inspect_chrome(hwnd_isize(window))
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        (0, 0, 0, 0, 0, 0)
    }
}

pub fn set_click_through(window: &WebviewWindow, on: bool) -> bool {
    ensure_frameless_popup(window);
    #[cfg(windows)]
    {
        win32::set_click_through(hwnd_isize(window), on)
    }
    #[cfg(not(windows))]
    {
        window.set_ignore_cursor_events(on).is_ok()
    }
}

pub fn capture_foreground_window() -> isize {
    #[cfg(windows)]
    {
        win32::capture_foreground_hwnd()
    }
    #[cfg(not(windows))]
    {
        0
    }
}

pub fn restore_foreground_window(hwnd: isize) -> bool {
    #[cfg(windows)]
    {
        win32::restore_foreground_hwnd(hwnd)
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd;
        false
    }
}

pub fn window_bounds_logical(window: &WebviewWindow) -> Option<(f64, f64, f64, f64)> {
    #[cfg(windows)]
    {
        let scale = window.scale_factor().unwrap_or(1.0).max(1.0);
        win32::window_rect_logical(hwnd_isize(window), scale)
    }
    #[cfg(not(windows))]
    {
        let scale = window.scale_factor().unwrap_or(1.0).max(1.0);
        let pos = window.outer_position().ok()?;
        let size = window.outer_size().ok()?;
        Some((
            pos.x as f64 / scale,
            pos.y as f64 / scale,
            size.width as f64 / scale,
            size.height as f64 / scale,
        ))
    }
}

pub fn primary_work_area_logical(window: &WebviewWindow) -> (f64, f64, f64, f64) {
    #[cfg(windows)]
    if let Some((wx, wy, ww, wh)) = win32::primary_work_area() {
        let scale = window.scale_factor().unwrap_or(1.0).max(1.0);
        return (
            wx as f64 / scale,
            wy as f64 / scale,
            (ww as f64 / scale).round(),
            (wh as f64 / scale).round(),
        );
    }
    let _ = window;
    (0.0, 0.0, 1440.0, 900.0)
}

/// Pure-Rust HUD edge-snapping & auto-orientation math.
pub fn snap_hud_bounds(
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    work_area: (f64, f64, f64, f64),
    threshold: f64,
    auto_orient: bool,
) -> (f64, f64, String, Option<String>) {
    let (wx, wy, ww, wh) = work_area;
    let max_x = (wx + ww - w).max(wx);
    let max_y = (wy + wh - h).max(wy);
    let mut cx = x.clamp(wx, max_x);
    let mut cy = y.clamp(wy, max_y);

    let near_left = (cx - wx) <= threshold;
    let near_right = (wx + ww - (cx + w)) <= threshold;
    let near_top = (cy - wy) <= threshold;
    let near_bottom = (wy + wh - (cy + h)) <= threshold;

    if near_left {
        cx = wx + 6.0;
        let pos = if near_top { "top-left" } else if near_bottom { "bottom-left" } else { "left" };
        let suggested = if auto_orient && pos == "left" { Some("dock".to_string()) } else { None };
        return (cx, cy, pos.to_string(), suggested);
    }
    if near_right {
        cx = (wx + ww - w - 6.0).max(wx);
        let pos = if near_top { "top-right" } else if near_bottom { "bottom-right" } else { "right" };
        let suggested = if auto_orient && pos == "right" { Some("dock".to_string()) } else { None };
        return (cx, cy, pos.to_string(), suggested);
    }
    if near_top {
        cy = wy;
        let suggested = if auto_orient { Some("notch".to_string()) } else { None };
        return (cx, cy, "top-center".to_string(), suggested);
    }
    if near_bottom {
        cy = (wy + wh - h - 8.0).max(wy);
        let suggested = if auto_orient { Some("bar".to_string()) } else { None };
        return (cx, cy, "bottom-center".to_string(), suggested);
    }

    (cx, cy, "custom".to_string(), None)
}

pub fn position_hud_anchored(
    window: &WebviewWindow,
    width_px: f64,
    height_px: f64,
    anchor: &str,
    custom_x: Option<f64>,
    custom_y: Option<f64>,
) {
    let (wx, wy, ww, wh) = primary_work_area_logical(window);
    let target_w = width_px.clamp(68.0, ww.max(320.0));
    let target_h = height_px.clamp(48.0, (wh - 12.0).max(120.0));
    let (x, y) = match anchor.trim().to_ascii_lowercase().as_str() {
        "notch" | "top-flush" => (wx + (ww - target_w) * 0.5, wy),
        "top-left" => (wx + 12.0, wy + 12.0),
        "top-right" | "orb" => ((wx + ww - target_w - 14.0).max(wx), wy + 14.0),
        "left" | "dock-left" => (wx + 6.0, wy + ((wh - target_h) * 0.5).max(16.0)),
        "right" | "dock-right" | "dock" => (
            (wx + ww - target_w - 6.0).max(wx),
            wy + ((wh - target_h) * 0.5).max(16.0),
        ),
        "bottom-center" => (wx + (ww - target_w) * 0.5, (wy + wh - target_h - 10.0).max(wy)),
        "bottom-left" => (wx + 12.0, (wy + wh - target_h - 10.0).max(wy)),
        "bottom-right" => ((wx + ww - target_w - 12.0).max(wx), (wy + wh - target_h - 10.0).max(wy)),
        "custom" => {
            let cur = window_bounds_logical(window);
            let cx = custom_x
                .or_else(|| cur.map(|b| b.0))
                .unwrap_or(wx + (ww - target_w) * 0.5);
            let cy = custom_y.or_else(|| cur.map(|b| b.1)).unwrap_or(wy + 8.0);
            (
                cx.clamp(wx, (wx + ww - target_w).max(wx)),
                cy.clamp(wy, (wy + wh - target_h).max(wy)),
            )
        }
        _ => (wx + (ww - target_w) * 0.5, wy + 8.0),
    };
    set_window_bounds_logical(window, x, y, target_w, target_h);
}

pub fn set_hide_from_capture(window: &WebviewWindow, hidden: bool) -> bool {
    #[cfg(windows)]
    {
        win32::set_hide_from_capture(hwnd_isize(window), hidden)
    }
    #[cfg(not(windows))]
    {
        let _ = (window, hidden);
        false
    }
}

pub fn is_modifier_unlock_held() -> bool {
    #[cfg(windows)]
    {
        win32::right_ctrl_held()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

pub fn cursor_relative_to_window(window: &WebviewWindow) -> Option<(f64, f64)> {
    #[cfg(windows)]
    {
        let scale = window.scale_factor().unwrap_or(1.0);
        win32::cursor_relative_to_hwnd(hwnd_isize(window), scale)
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        None
    }
}

pub fn is_fullscreen_app_active() -> bool {
    #[cfg(windows)]
    {
        win32::is_fullscreen_active()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

pub fn position_hud_window(window: &WebviewWindow) {
    #[cfg(windows)]
    if let Some((wx, wy, ww, _wh)) = win32::primary_work_area() {
        let scale = window.scale_factor().unwrap_or(1.0).max(1.0);
        let log_w = (ww as f64 / scale).round();
        let target_w = 480.0_f64.min(log_w);
        let x = (wx as f64 / scale) + (log_w - target_w) * 0.5;
        let y = (wy as f64 / scale) + 8.0;
        set_window_bounds_logical(window, x, y, target_w, 260.0);
        return;
    }
    set_window_bounds_logical(window, 320.0, 8.0, 480.0, 260.0);
}

pub fn position_pet_strip_window(window: &WebviewWindow, height_px: f64) {
    let clamped_h = height_px.clamp(160.0, 420.0);
    #[cfg(windows)]
    if let Some((wx, wy, ww, wh)) = win32::primary_work_area() {
        let scale = window.scale_factor().unwrap_or(1.0).max(1.0);
        let log_w = (ww as f64 / scale).round();
        let log_h = (wh as f64 / scale).round();
        let target_w = 960.0_f64.min(log_w);
        let x = (wx as f64 / scale) + (log_w - target_w) * 0.5;
        let y = (wy as f64 / scale) + log_h - clamped_h;
        set_window_bounds_logical(window, x, y, target_w, clamped_h);
        return;
    }
    set_window_bounds_logical(window, 160.0, 600.0, 960.0, clamped_h);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hit_rect_registry_respects_interactive_and_bounds() {
        let mut reg = HitRectRegistry::default();
        reg.set_rects(
            "pet-strip",
            vec![
                HitRect {
                    id: "bg".to_string(),
                    x: 0.0,
                    y: 0.0,
                    w: 960.0,
                    h: 180.0,
                    interactive: false,
                },
                HitRect {
                    id: "pet-pip".to_string(),
                    x: 430.0,
                    y: 70.0,
                    w: 84.0,
                    h: 96.0,
                    interactive: true,
                },
            ],
        );

        assert_eq!(reg.hit_test("pet-strip", 460.0, 100.0), Some("pet-pip".to_string()));
        assert_eq!(reg.hit_test("pet-strip", 10.0, 10.0), None);
        assert_eq!(reg.hit_test("hud", 460.0, 100.0), None);
    }

    #[test]
    fn notification_state_only_hides_on_fullscreen_or_presentation() {
        assert!(!should_hide_for_notification_state(2));
        assert!(should_hide_for_notification_state(3));
        assert!(should_hide_for_notification_state(4));
        assert!(!should_hide_for_notification_state(5));
    }

    #[test]
    fn hud_edge_snap_and_auto_orient_work_deterministically() {
        let wa = (0.0, 0.0, 1920.0, 1040.0);
        let (x, _y, pos, mode) = snap_hud_bounds(10.0, 300.0, 72.0, 260.0, wa, 28.0, true);
        assert_eq!(x, 6.0);
        assert_eq!(pos, "left");
        assert_eq!(mode.as_deref(), Some("dock"));

        let (_rx, ry, rpos, rmode) = snap_hud_bounds(600.0, 12.0, 520.0, 60.0, wa, 28.0, true);
        assert_eq!(ry, 0.0);
        assert_eq!(rpos, "top-center");
        assert_eq!(rmode.as_deref(), Some("notch"));
    }

    #[cfg(windows)]
    #[test]
    fn win32_frameless_popup_strips_caption_and_keeps_exact_dock_rect() {
        use core::ffi::c_void;

        #[link(name = "user32")]
        extern "system" {
            fn CreateWindowExW(
                ex_style: u32,
                class_name: *const u16,
                window_name: *const u16,
                style: u32,
                x: i32,
                y: i32,
                width: i32,
                height: i32,
                parent: isize,
                menu: isize,
                instance: *const c_void,
                param: *const c_void,
            ) -> isize;
            fn DestroyWindow(hwnd: isize) -> i32;
            fn GetWindowLongPtrW(hwnd: isize, index: i32) -> isize;
            fn SetWindowLongPtrW(hwnd: isize, index: i32, value: isize) -> isize;
        }

        let class_name: Vec<u16> = "STATIC\0".encode_utf16().collect();
        let title: Vec<u16> = "magpie-chrome-test\0".encode_utf16().collect();
        let ws_overlapped_window: u32 = 0x00CF_0000;
        let ws_ex_app_window: u32 = 0x0004_0000;
        let ws_ex_window_edge: u32 = 0x0000_0100;

        let hwnd = unsafe {
            CreateWindowExW(
                ws_ex_app_window | ws_ex_window_edge,
                class_name.as_ptr(),
                title.as_ptr(),
                ws_overlapped_window,
                100,
                100,
                480,
                260,
                0,
                0,
                core::ptr::null(),
                core::ptr::null(),
            )
        };
        assert_ne!(hwnd, 0, "CreateWindowExW should succeed for test HWND");

        win32::apply_transparent_chrome(hwnd);
        win32::set_window_visible(hwnd, true);
        assert!(win32::is_window_visible(hwnd));
        win32::set_window_topmost(hwnd, true);
        assert!(win32::set_click_through(hwnd, true));
        assert!(win32::set_click_through(hwnd, false));

        // Simulate tao async style restoration and verify ensure_frameless_popup strips it.
        unsafe {
            let cur = GetWindowLongPtrW(hwnd, -16) as usize as u32;
            SetWindowLongPtrW(hwnd, -16, (cur | 0x00C0_0000) as usize as isize);
        }
        win32::ensure_frameless_popup(hwnd);
        win32::set_window_bounds(hwnd, 1.0, 8.0, 120.0, 70.0, 260.0);

        let (style, ex, ww, wh, cw, ch) = win32::inspect_chrome(hwnd);
        assert_eq!(style & 0x00C8_0000, 0, "WS_CAPTION/WS_SYSMENU must be stripped");
        assert_ne!(style & 0x8000_0000, 0, "WS_POPUP must be set");
        assert_eq!(ex & 0x0000_0100, 0, "WS_EX_WINDOWEDGE must be stripped");
        assert_ne!(ex & 0x0000_0080, 0, "WS_EX_TOOLWINDOW must be preserved");
        assert_eq!((ww, wh, cw, ch), (70, 260, 70, 260));

        win32::set_window_visible(hwnd, false);
        assert!(!win32::is_window_visible(hwnd));
        unsafe {
            DestroyWindow(hwnd);
        }
    }
}
