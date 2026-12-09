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
        fn GetAsyncKeyState(vkey: i32) -> i16;
        fn SystemParametersInfoW(ui_action: u32, ui_param: u32, pv_param: *mut Rect, f_win_ini: u32) -> i32;
        fn SetWindowDisplayAffinity(hwnd: isize, affinity: u32) -> i32;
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
            ex_style |= WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE;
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

    pub fn set_click_through(hwnd: isize, on: bool) -> bool {
        if hwnd == 0 {
            return false;
        }
        unsafe {
            let mut style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as usize as u32;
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
}

pub fn apply_transparent_chrome(window: &WebviewWindow) {
    #[cfg(windows)]
    win32::apply_transparent_chrome(hwnd_isize(window));
    #[cfg(not(windows))]
    let _ = window;
}

pub fn set_click_through(window: &WebviewWindow, on: bool) -> bool {
    #[cfg(windows)]
    {
        win32::set_click_through(hwnd_isize(window), on)
    }
    #[cfg(not(windows))]
    {
        let _ = (window, on);
        false
    }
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
        let _ = window.set_position(tauri::LogicalPosition::new(x, y));
        let _ = window.set_size(tauri::LogicalSize::new(target_w, 260.0));
        return;
    }
    let _ = window.set_position(tauri::LogicalPosition::new(320.0, 8.0));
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
        let _ = window.set_size(tauri::LogicalSize::new(target_w, clamped_h));
        let _ = window.set_position(tauri::LogicalPosition::new(x, y));
        return;
    }
    let _ = window.set_size(tauri::LogicalSize::new(960.0, clamped_h));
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
}
