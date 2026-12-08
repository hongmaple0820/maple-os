/// Multi-monitor workspace rects, DPI conversion, 8px margin clamping,
/// full-work-area stage placement, and single-instance mutex guard.

#[allow(dead_code)]
pub const MARGIN_PX: f64 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PhysicalRect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorkAreaRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl WorkAreaRect {
    pub fn right(&self) -> f64 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }

    pub fn contains_logical(&self, px: f64, py: f64) -> bool {
        px >= self.x && px < self.right() && py >= self.y && py < self.bottom()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MonitorSpec {
    pub id: String,
    pub name: String,
    pub physical_bounds: PhysicalRect,
    pub physical_work_area: PhysicalRect,
    pub scale_factor: f64,
    pub is_primary: bool,
}

impl MonitorSpec {
    pub fn effective_scale(&self) -> f64 {
        if self.scale_factor.is_finite() && self.scale_factor >= 0.5 {
            self.scale_factor
        } else {
            1.0
        }
    }

    #[allow(dead_code)]
    pub fn logical_bounds(&self) -> WorkAreaRect {
        physical_rect_to_logical(self.physical_bounds, self.effective_scale())
    }

    pub fn logical_work_area(&self) -> WorkAreaRect {
        physical_rect_to_logical(self.physical_work_area, self.effective_scale())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct StagePlacement {
    pub monitor_id: String,
    pub scale_factor: f64,
    pub work_area: WorkAreaRect,
    pub physical_bounds: PhysicalRect,
}

pub fn physical_to_logical(px: f64, scale_factor: f64) -> f64 {
    let scale = if scale_factor.is_finite() && scale_factor >= 0.5 {
        scale_factor
    } else {
        1.0
    };
    px / scale
}

#[allow(dead_code)]
pub fn logical_to_physical(logical: f64, scale_factor: f64) -> i32 {
    let scale = if scale_factor.is_finite() && scale_factor >= 0.5 {
        scale_factor
    } else {
        1.0
    };
    (logical * scale).round() as i32
}

pub fn physical_rect_to_logical(rect: PhysicalRect, scale_factor: f64) -> WorkAreaRect {
    WorkAreaRect {
        x: physical_to_logical(rect.x as f64, scale_factor),
        y: physical_to_logical(rect.y as f64, scale_factor),
        w: physical_to_logical(rect.w as f64, scale_factor).max(1.0),
        h: physical_to_logical(rect.h as f64, scale_factor).max(1.0),
    }
}

/// Converts global physical cursor coordinates into monitor-local logical coordinates
/// relative to the stage work area origin `(0, 0)` when the cursor is inside the work area.
pub fn global_physical_cursor_to_stage_logical(
    cursor_px_x: i32,
    cursor_px_y: i32,
    placement: &StagePlacement,
) -> Option<(f64, f64)> {
    let scale = placement.scale_factor;
    let lx = physical_to_logical(cursor_px_x as f64, scale);
    let ly = physical_to_logical(cursor_px_y as f64, scale);
    if !placement.work_area.contains_logical(lx, ly) {
        return None;
    }
    Some((lx - placement.work_area.x, ly - placement.work_area.y))
}

/// Clamps a logical widget/panel rect inside `work` preserving `margin` (default `8px`).
#[allow(dead_code)]
pub fn clamp_rect_to_work_area(
    work: WorkAreaRect,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    margin: f64,
) -> WorkAreaRect {
    let m = margin.max(0.0);
    let max_w = (work.w - 2.0 * m).max(1.0);
    let max_h = (work.h - 2.0 * m).max(1.0);
    let cw = w.max(1.0).min(if work.w > 2.0 * m { max_w } else { work.w.max(1.0) });
    let ch = h.max(1.0).min(if work.h > 2.0 * m { max_h } else { work.h.max(1.0) });

    let cx = if cw + 2.0 * m <= work.w {
        x.clamp(work.x + m, work.right() - cw - m)
    } else {
        work.x
    };
    let cy = if ch + 2.0 * m <= work.h {
        y.clamp(work.y + m, work.bottom() - ch - m)
    } else {
        work.y
    };

    WorkAreaRect {
        x: cx,
        y: cy,
        w: cw,
        h: ch,
    }
}

/// Computes full-work-area stage placement for a single transparent per-display stage window.
pub fn place_stage_on_monitor(monitor: &MonitorSpec) -> StagePlacement {
    let scale = monitor.effective_scale();
    let work_area = monitor.logical_work_area();
    StagePlacement {
        monitor_id: monitor.id.clone(),
        scale_factor: scale,
        work_area,
        physical_bounds: monitor.physical_work_area,
    }
}

/// Selects a monitor by `preferred_id`, falling back to primary or first available monitor.
#[allow(dead_code)]
pub fn select_monitor<'a>(
    monitors: &'a [MonitorSpec],
    preferred_id: Option<&str>,
) -> Option<&'a MonitorSpec> {
    if let Some(id) = preferred_id.filter(|s| !s.trim().is_empty()) {
        if let Some(found) = monitors.iter().find(|m| m.id == id || m.name == id) {
            return Some(found);
        }
    }
    monitors
        .iter()
        .find(|m| m.is_primary)
        .or_else(|| monitors.first())
}

/// Extracts monitor specification from a live `tao::monitor::MonitorHandle`.
pub fn monitor_spec_from_tao(m: &tao::monitor::MonitorHandle, is_primary: bool) -> MonitorSpec {
    let pos = m.position();
    let size = m.size();
    let scale = m.scale_factor();
    let name = m
        .name()
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| format!("DISPLAY_{}_{}x{}", pos.x, size.width, size.height));
    let id = format!("{}_{}_{}x{}", name, pos.x, size.width, size.height);
    let full = PhysicalRect {
        x: pos.x,
        y: pos.y,
        w: size.width,
        h: size.height,
    };
    let work = query_tao_work_area(m).unwrap_or(full);
    MonitorSpec {
        id,
        name,
        physical_bounds: full,
        physical_work_area: work,
        scale_factor: scale,
        is_primary,
    }
}

#[cfg(windows)]
fn query_tao_work_area(monitor: &tao::monitor::MonitorHandle) -> Option<PhysicalRect> {
    use tao::platform::windows::MonitorHandleExtWindows;

    #[repr(C)]
    struct RECT {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }
    #[repr(C)]
    struct MONITORINFO {
        cb_size: u32,
        rc_monitor: RECT,
        rc_work: RECT,
        flags: u32,
    }
    #[link(name = "user32")]
    extern "system" {
        fn GetMonitorInfoW(monitor: *mut core::ffi::c_void, info: *mut MONITORINFO) -> i32;
    }

    let mut info = MONITORINFO {
        cb_size: std::mem::size_of::<MONITORINFO>() as u32,
        rc_monitor: RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
        rc_work: RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
        flags: 0,
    };
    let ok = unsafe { GetMonitorInfoW(monitor.hmonitor() as *mut core::ffi::c_void, &mut info) };
    if ok == 0 {
        return None;
    }
    let w = info.rc_work.right - info.rc_work.left;
    let h = info.rc_work.bottom - info.rc_work.top;
    if w <= 0 || h <= 0 {
        return None;
    }
    Some(PhysicalRect {
        x: info.rc_work.left,
        y: info.rc_work.top,
        w: w as u32,
        h: h as u32,
    })
}

#[cfg(target_os = "macos")]
fn query_tao_work_area(monitor: &tao::monitor::MonitorHandle) -> Option<PhysicalRect> {
    let scale = monitor.scale_factor().max(1.0);
    let pos = monitor.position();
    let siz = monitor.size();
    let menubar_px = (25.0 * scale).round() as i32;
    if siz.height as i32 <= menubar_px {
        return None;
    }
    Some(PhysicalRect {
        x: pos.x,
        y: pos.y + menubar_px,
        w: siz.width,
        h: siz.height - menubar_px as u32,
    })
}

#[cfg(all(not(windows), not(target_os = "macos")))]
fn query_tao_work_area(_monitor: &tao::monitor::MonitorHandle) -> Option<PhysicalRect> {
    None
}

/// RAII single-instance mutex/lock guard per daemon port.
pub struct SingleInstanceGuard {
    #[cfg(windows)]
    handle: isize,
    #[cfg(unix)]
    _file: std::fs::File,
    #[cfg(all(not(windows), not(unix)))]
    _dummy: (),
}

impl SingleInstanceGuard {
    /// Attempts to claim single-instance ownership for `port`.
    /// Returns `None` if another instance already owns the mutex.
    pub fn acquire(port: u16) -> Option<Self> {
        Self::acquire_named(&format!("magpie-deck-stage-{port}"))
    }

    #[cfg(windows)]
    pub fn acquire_named(key: &str) -> Option<Self> {
        #[link(name = "kernel32")]
        extern "system" {
            fn CreateMutexW(
                attrs: *mut core::ffi::c_void,
                owner: i32,
                name: *const u16,
            ) -> isize;
            fn GetLastError() -> u32;
            fn CloseHandle(handle: isize) -> i32;
        }
        const ERROR_ALREADY_EXISTS: u32 = 183;
        let wide: Vec<u16> = format!("Local\\{key}\0").encode_utf16().collect();
        let handle = unsafe { CreateMutexW(std::ptr::null_mut(), 0, wide.as_ptr()) };
        if handle == 0 {
            return Some(Self { handle: 0 });
        }
        let err = unsafe { GetLastError() };
        if err == ERROR_ALREADY_EXISTS {
            unsafe {
                CloseHandle(handle);
            }
            return None;
        }
        Some(Self { handle })
    }

    #[cfg(unix)]
    pub fn acquire_named(key: &str) -> Option<Self> {
        use std::fs::OpenOptions;
        use std::os::unix::io::AsRawFd;

        const LOCK_EX: i32 = 2;
        const LOCK_NB: i32 = 4;
        extern "C" {
            fn flock(fd: i32, operation: i32) -> i32;
        }

        let path = std::env::temp_dir().join(format!("{key}.lock"));
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .open(&path)
            .ok()?;
        let rc = unsafe { flock(file.as_raw_fd(), LOCK_EX | LOCK_NB) };
        if rc == 0 {
            Some(Self { _file: file })
        } else {
            None
        }
    }

    #[cfg(all(not(windows), not(unix)))]
    pub fn acquire_named(_key: &str) -> Option<Self> {
        Some(Self { _dummy: () })
    }
}

#[cfg(windows)]
impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if self.handle != 0 {
            #[link(name = "kernel32")]
            extern "system" {
                fn CloseHandle(handle: isize) -> i32;
            }
            unsafe {
                CloseHandle(self.handle);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_monitors() -> Vec<MonitorSpec> {
        vec![
            MonitorSpec {
                id: "PRIMARY".into(),
                name: "Display 1".into(),
                physical_bounds: PhysicalRect {
                    x: 0,
                    y: 0,
                    w: 2560,
                    h: 1440,
                },
                physical_work_area: PhysicalRect {
                    x: 0,
                    y: 0,
                    w: 2560,
                    h: 1392,
                },
                scale_factor: 1.25,
                is_primary: true,
            },
            MonitorSpec {
                id: "LEFT".into(),
                name: "Display 2".into(),
                physical_bounds: PhysicalRect {
                    x: -1920,
                    y: 0,
                    w: 1920,
                    h: 1080,
                },
                physical_work_area: PhysicalRect {
                    x: -1920,
                    y: 0,
                    w: 1920,
                    h: 1040,
                },
                scale_factor: 1.0,
                is_primary: false,
            },
        ]
    }

    #[test]
    fn converts_dpi_and_places_full_work_area_stage() {
        let mons = sample_monitors();
        let primary = select_monitor(&mons, None).unwrap();
        let placed = place_stage_on_monitor(primary);
        assert_eq!(placed.monitor_id, "PRIMARY");
        assert!((placed.work_area.w - 2048.0).abs() < 0.01);
        assert!((placed.work_area.h - 1113.6).abs() < 0.01);

        assert_eq!(logical_to_physical(2048.0, 1.25), 2560);
        assert!((physical_to_logical(1920.0, 1.5) - 1280.0).abs() < 0.01);
    }

    #[test]
    fn clamps_widgets_with_8px_margin_including_negative_monitor_origins() {
        let mons = sample_monitors();
        let left_work = mons[1].logical_work_area();
        let clamped = clamp_rect_to_work_area(left_work, -2200.0, 2000.0, 440.0, 56.0, MARGIN_PX);
        assert_eq!(clamped.x, -1920.0 + MARGIN_PX);
        assert_eq!(clamped.y, 1040.0 - 56.0 - MARGIN_PX);

        let right_clamped = clamp_rect_to_work_area(left_work, 500.0, -50.0, 440.0, 56.0, MARGIN_PX);
        assert_eq!(right_clamped.x, 0.0 - 440.0 - MARGIN_PX);
        assert_eq!(right_clamped.y, MARGIN_PX);
    }

    #[test]
    fn maps_global_physical_cursor_to_stage_logical() {
        let mons = sample_monitors();
        let placed = place_stage_on_monitor(&mons[0]);
        let pt = global_physical_cursor_to_stage_logical(1280, 720, &placed).unwrap();
        assert!((pt.0 - 1024.0).abs() < 0.01);
        assert!((pt.1 - 576.0).abs() < 0.01);
        // Inside taskbar area -> outside work area
        assert!(global_physical_cursor_to_stage_logical(1280, 1420, &placed).is_none());
    }

    #[test]
    fn single_instance_guard_blocks_duplicate_and_releases_on_drop() {
        let key = format!("magpie-deck-stage-test-{}", std::process::id());
        let first = SingleInstanceGuard::acquire_named(&key);
        assert!(first.is_some(), "first acquire should succeed");

        let second = SingleInstanceGuard::acquire_named(&key);
        assert!(second.is_none(), "second acquire while held should fail");

        drop(first);
        let third = SingleInstanceGuard::acquire_named(&key);
        assert!(third.is_some(), "acquire after drop should succeed");
    }
}
