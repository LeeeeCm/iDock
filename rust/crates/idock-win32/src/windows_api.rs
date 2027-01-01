use idock_core::layout::{Foreground, PixelRect, covers_display};
use std::ffi::c_void;
use std::thread;
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, GetLastError, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONULL, MONITOR_DEFAULTTONEAREST, MonitorFromWindow};
use windows::Win32::Storage::Packaging::Appx::{GetApplicationUserModelId, GetPackageFamilyName};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GWL_EXSTYLE, GWL_STYLE, GW_ENABLEDPOPUP, GW_OWNER, GetClassNameW,
    GetForegroundWindow, GetLastActivePopup, GetShellWindow, GetWindow, GetWindowLongW,
    GetWindowPlacement, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow,
    IsWindowVisible, IsZoomed, PostMessageW, SC_RESTORE, SW_RESTORE,
    SW_SHOWMAXIMIZED, SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE, SetForegroundWindow,
    SetWindowPlacement, ShowWindowAsync, WINDOWPLACEMENT, WINDOWPLACEMENT_FLAGS, WM_SYSCOMMAND,
    WPF_ASYNCWINDOWPLACEMENT, WPF_RESTORETOMAXIMIZED, WS_CAPTION, WS_EX_APPWINDOW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};
use windows_core::{BOOL, PWSTR};

use crate::displays::{self, Display};
use crate::restore::process_creation_time;
use crate::taskbar::process_image_path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowRef {
    pub handle: isize,
    pub pid: u32,
    pub born: i64,
    pub monitor: isize,
    pub title: String,
    pub class_name: String,
    pub minimized: bool,
    pub maximized: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivateResult {
    Active,
    Stale,
    Denied,
    RestoreDenied,
}

pub fn foreground_handle() -> isize {
    unsafe { GetForegroundWindow().0 as isize }
}

pub fn window_class_name(hwnd: isize) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(HWND(hwnd as *mut c_void), &mut buf) };
    if n <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&buf[..n as usize])
    }
}

pub fn window_title(hwnd: isize) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetWindowTextW(HWND(hwnd as *mut c_void), &mut buf) };
    if n <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&buf[..n as usize])
    }
}

pub fn is_cloaked(hwnd: isize) -> bool {
    let mut cloaked = 0i32;
    unsafe {
        DwmGetWindowAttribute(
            HWND(hwnd as *mut c_void),
            DWMWA_CLOAKED,
            (&mut cloaked as *mut i32).cast(),
            4,
        )
        .is_ok()
            && cloaked != 0
    }
}

pub fn is_app_window(hwnd: isize) -> bool {
    let h = HWND(hwnd as *mut c_void);
    unsafe {
        let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        if (ex & (WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0)) != 0 {
            return false;
        }
        let owner = GetWindow(h, GW_OWNER).unwrap_or_default();
        owner.is_invalid() || (ex & WS_EX_APPWINDOW.0) != 0
    }
}

pub fn window_identity(hwnd: isize) -> Option<WindowRef> {
    if hwnd == 0 {
        return None;
    }
    let h = HWND(hwnd as *mut c_void);
    let mut pid = 0u32;
    unsafe {
        if !IsWindow(Some(h)).as_bool() || GetWindowThreadProcessId(h, Some(&mut pid)) == 0 || pid == 0 {
            return None;
        }
    }
    let born = process_creation_time(pid)?;
    let monitor = unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST).0 as isize };
    Some(WindowRef {
        handle: hwnd,
        pid,
        born,
        monitor,
        title: window_title(hwnd),
        class_name: window_class_name(hwnd),
        minimized: unsafe { IsIconic(h).as_bool() },
        maximized: unsafe { IsZoomed(h).as_bool() },
    })
}

pub fn same_window(a: &WindowRef, b: Option<&WindowRef>) -> bool {
    match b {
        Some(other) => a.handle != 0 && a.handle == other.handle && a.pid == other.pid && a.born == other.born,
        None => false,
    }
}

pub fn package_family_name(pid: u32) -> Option<String> {
    unsafe {
        let proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut len = 0u32;
        let _ = GetPackageFamilyName(proc, &mut len, None);
        if len == 0 || len > 256 {
            let _ = CloseHandle(proc);
            return None;
        }
        let mut buf = vec![0u16; len as usize];
        let ok = GetPackageFamilyName(proc, &mut len, Some(PWSTR(buf.as_mut_ptr()))).is_ok();
        let _ = CloseHandle(proc);
        if ok && len > 1 {
            Some(String::from_utf16_lossy(&buf[..(len as usize - 1)]))
        } else {
            None
        }
    }
}

pub fn app_user_model_id(pid: u32) -> Option<String> {
    unsafe {
        let proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut len = 0u32;
        let _ = GetApplicationUserModelId(proc, &mut len, None);
        if len == 0 || len > 256 {
            let _ = CloseHandle(proc);
            return None;
        }
        let mut buf = vec![0u16; len as usize];
        let ok = GetApplicationUserModelId(proc, &mut len, Some(PWSTR(buf.as_mut_ptr()))).is_ok();
        let _ = CloseHandle(proc);
        if ok && len > 1 {
            Some(String::from_utf16_lossy(&buf[..(len as usize - 1)]))
        } else {
            None
        }
    }
}

pub fn inspect_front(hwnd: isize) -> Foreground {
    let h = HWND(hwnd as *mut c_void);
    unsafe {
        if hwnd == 0 || h == GetShellWindow() {
            return Foreground::default();
        }
        if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
            return Foreground {
                transient: true,
                ..Default::default()
            };
        }
        let Some(bounds) = displays::get_window_rect(hwnd) else {
            return Foreground {
                transient: true,
                ..Default::default()
            };
        };
        let name = window_class_name(hwnd);
        if matches!(name.as_str(), "WorkerW" | "Progman") {
            return Foreground::default();
        }
        if matches!(
            name.as_str(),
            "Shell_TrayWnd"
                | "Shell_SecondaryTrayWnd"
                | "TopLevelWindowForOverflowXamlIsland"
                | "Windows.UI.Core.CoreWindow"
                | "MultitaskingViewFrame"
        ) {
            return Foreground {
                transient: true,
                ..Default::default()
            };
        }
        let transient = matches!(name.as_str(), "IME" | "MSCTFIME UI" | "#32768" | "tooltips_class32")
            || !is_app_window(hwnd);
        let style = GetWindowLongW(h, GWL_STYLE) as u32;
        Foreground {
            handle: hwnd,
            rect: bounds,
            maximized: maximized_window(IsZoomed(h).as_bool(), style, || {
                use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITORINFO};
                let mon = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
                let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
                if !GetMonitorInfoW(mon, &mut info).as_bool() {
                    return false;
                }
                let monitor = displays::rect_to_pixel(info.rcMonitor);
                let work = displays::rect_to_pixel(info.rcWork);
                bounds.covers(monitor) && !maximized_work_area(style, work == monitor)
            }),
            own: false,
            transient,
        }
    }
}

pub fn front_window() -> Foreground {
    let h = unsafe { GetForegroundWindow() };
    if h.is_invalid() {
        return Foreground {
            transient: true,
            ..Default::default()
        };
    }
    let mut pid = 0u32;
    if unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) } == 0 {
        return Foreground {
            transient: true,
            ..Default::default()
        };
    }
    if pid == std::process::id() {
        return Foreground {
            handle: h.0 as isize,
            own: true,
            ..Default::default()
        };
    }
    inspect_front(h.0 as isize)
}

pub fn still_fullscreen(hwnd: isize, monitor: &Display) -> bool {
    hwnd != 0 && !is_cloaked(hwnd) && covers_display(inspect_front(hwnd), &monitor.geom(), false)
}

/// Dock follows the front app. Stage also needs underlying windows occupying the rail.

pub fn local_fronts(displays: &[Display]) -> (Vec<Foreground>, Vec<Vec<PixelRect>>, Vec<bool>) {
    struct Ctx<'a> {
        displays: &'a [Display],
        result: Vec<Foreground>,
        maximized: Vec<bool>,
        obstacles: Vec<Vec<PixelRect>>,
        own_pid: u32,
    }
    unsafe extern "system" fn proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = unsafe { &mut *(lparam.0 as *mut Ctx<'_>) };
        let raw = hwnd.0 as isize;
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() || !is_app_window(raw) {
                return BOOL(1);
            }
            let mut pid = 0u32;
            if GetWindowThreadProcessId(hwnd, Some(&mut pid)) == 0 || pid == ctx.own_pid {
                return BOOL(1);
            }
            let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL).0 as isize;
            let Some(idx) = ctx.displays.iter().position(|d| d.handle == mon) else {
                return BOOL(1);
            };
            if is_cloaked(raw) {
                return BOOL(1);
            }
            let local = inspect_front(raw);
            if local.handle == 0 {
                return BOOL(1);
            }
            if !local.transient && local.rect.width() > 0 && local.rect.height() > 0 {
                ctx.maximized[idx] |= local.maximized;
                for (display, rects) in ctx.displays.iter().zip(&mut ctx.obstacles) {
                    let b = display.bounds;
                    if local.rect.left < b.right && local.rect.right > b.left
                        && local.rect.top < b.bottom && local.rect.bottom > b.top
                        && rects.last() != Some(&local.rect)
                    {
                        rects.push(local.rect);
                    }
                }
                if ctx.result[idx].handle == 0 { ctx.result[idx] = local; }
            }
            BOOL(1)
        }
    }

    let mut ctx = Ctx {
        displays,
        result: vec![Foreground::default(); displays.len()],
        maximized: vec![false; displays.len()],
        obstacles: vec![Vec::new(); displays.len()],
        own_pid: std::process::id(),
    };
    unsafe {
        // A floating topmost utility must not mask the actual foreground maximized app.
        let active = GetForegroundWindow();
        if !active.is_invalid() && IsZoomed(active).as_bool() {
            let _ = proc(active, LPARAM((&mut ctx as *mut Ctx<'_>) as isize));
        }
        let _ = EnumWindows(Some(proc), LPARAM((&mut ctx as *mut Ctx<'_>) as isize));
    }
    (ctx.result, ctx.obstacles, ctx.maximized)
}

/// Resolves an active owned modal popup when the main window is disabled (`!IsWindowEnabled`).
pub fn focus_target(root: isize, expected_pid: u32) -> isize {
    let root_h = HWND(root as *mut c_void);
    if unsafe { IsWindowEnabled(root_h).as_bool() } {
        return root;
    }
    let candidates = unsafe {
        [
            GetLastActivePopup(root_h),
            GetWindow(root_h, GW_ENABLEDPOPUP).unwrap_or_default(),
        ]
    };
    for cand in candidates {
        if cand.is_invalid() || cand == root_h {
            continue;
        }
        let raw = cand.0 as isize;
        let mut pid = 0u32;
        unsafe {
            if !IsWindowVisible(cand).as_bool()
                || !IsWindowEnabled(cand).as_bool()
                || GetWindowThreadProcessId(cand, Some(&mut pid)) == 0
                || pid != expected_pid
                || (GetWindowLongW(cand, GWL_EXSTYLE) as u32 & WS_EX_NOACTIVATE.0) != 0
                || is_cloaked(raw)
            {
                continue;
            }
            let mut cur = cand;
            for _ in 0..8 {
                let owner = GetWindow(cur, GW_OWNER).unwrap_or_default();
                if owner.is_invalid() {
                    break;
                }
                if owner == root_h {
                    return raw;
                }
                cur = owner;
            }
        }
    }
    root
}

fn lost_activation(original: isize, current: isize, foreground_pid: u32, target_pid: u32) -> bool {
    current != original
        && foreground_pid != 0
        && foreground_pid != std::process::id()
        && foreground_pid != target_pid
}

#[test]
fn slow_restore_waits_for_original_foreground_but_respects_user_switch() {
    assert!(!lost_activation(100, 100, 42, 50));
    assert!(!lost_activation(100, 0, 0, 50));
    assert!(!lost_activation(100, 200, 50, 50));
    assert!(lost_activation(100, 300, 60, 50));
}

/// Activates an existing window with UIPI `SC_RESTORE` fallback and 400ms bounded retry.
pub fn activate_window(selected: &WindowRef) -> ActivateResult {
    let current = window_identity(selected.handle);
    if !same_window(selected, current.as_ref()) {
        return ActivateResult::Stale;
    }
    let hwnd = HWND(selected.handle as *mut c_void);
    let mut restore_denied = false;

    unsafe {
        let original = GetForegroundWindow();
        let mut restoring = IsIconic(hwnd).as_bool();
        if restoring {
            let ok = ShowWindowAsync(hwnd, SW_RESTORE).as_bool();
            if !ok && GetLastError().0 == 5 {
                restore_denied = true;
                if same_window(selected, window_identity(selected.handle).as_ref()) {
                    let _ = PostMessageW(
                        Some(hwnd),
                        WM_SYSCOMMAND,
                        WPARAM(SC_RESTORE as usize),
                        LPARAM(0),
                    );
                }
            }
        }
        let focus = HWND(focus_target(selected.handle, selected.pid) as *mut c_void);
        if focus != hwnd && IsIconic(focus).as_bool() {
            let _ = ShowWindowAsync(focus, SW_RESTORE);
        }
        let _ = SetForegroundWindow(focus);

        for i in 0..40 {
            thread::sleep(Duration::from_millis(10));
            if !same_window(selected, window_identity(selected.handle).as_ref()) {
                return ActivateResult::Stale;
            }
            let fg = GetForegroundWindow();
            if !fg.is_invalid() {
                let mut fg_pid = 0u32;
                let _ = GetWindowThreadProcessId(fg, Some(&mut fg_pid));
                if fg_pid == selected.pid && !IsIconic(hwnd).as_bool() {
                    return ActivateResult::Active;
                }
                if lost_activation(original.0 as isize, fg.0 as isize, fg_pid, selected.pid) {
                    return ActivateResult::Denied;
                }
            }
            // A slow restore can still be queued after 30 ms. Do not pile
            // SW_SHOW on top of it or abandon the request before it completes.
            if IsIconic(hwnd).as_bool() {
                continue;
            }
            if restoring || i == 2 || i == 9 {
                restoring = false;
                let f = HWND(focus_target(selected.handle, selected.pid) as *mut c_void);
                let _ = SetForegroundWindow(f);
            }
        }
        if IsIconic(hwnd).as_bool() && restore_denied {
            ActivateResult::RestoreDenied
        } else {
            ActivateResult::Denied
        }
    }
}

fn fullscreen_placement(style: u32, normal: PixelRect, screen: &Display) -> bool {
    // WINDOWPLACEMENT uses workspace coordinates, even for a minimized
    // borderless game whose current window rect is the off-screen icon.
    let b = screen.bounds;
    let dx = screen.work.left - b.left;
    let dy = screen.work.top - b.top;
    style & WS_CAPTION.0 == 0 && (normal == b
        || normal == PixelRect::new(b.left - dx, b.top - dy, b.right - dx, b.bottom - dy)
        // The top bar can release its inset while the game is minimized.
        || normal == PixelRect::new(b.left, b.top - screen.menu_height(), b.right, b.bottom - screen.menu_height()))
}

pub fn fullscreen_or_minimized(raw: isize, screen: &Display) -> bool {
    let hwnd = HWND(raw as *mut c_void);
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() {
            return false;
        }
        if !IsIconic(hwnd).as_bool() {
            return still_fullscreen(raw, screen);
        }
        let mut wp = WINDOWPLACEMENT {
            length: size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        GetWindowPlacement(hwnd, &mut wp).is_ok()
            && fullscreen_placement(
                GetWindowLongW(hwnd, GWL_STYLE) as u32,
                displays::rect_to_pixel(wp.rcNormalPosition),
                screen,
            )
    }
}

/// DPI-aware cross-monitor window placement matching `WindowPlacement.cs`.
pub fn place_window_on_display(window: &WindowRef, target: &Display, all_displays: &[Display]) -> bool {
    if !same_window(window, window_identity(window.handle).as_ref()) {
        return false;
    }
    let hwnd = HWND(window.handle as *mut c_void);
    unsafe {
        if !IsWindowEnabled(hwnd).as_bool() {
            return false;
        }
    }
    let source = all_displays
        .iter()
        .find(|d| d.handle == window.monitor)
        .unwrap_or(target);
    if source.handle == target.handle {
        return true;
    }
    if fullscreen_or_minimized(window.handle, source) {
        return false;
    }

    let mut wp = WINDOWPLACEMENT {
        length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    if unsafe { GetWindowPlacement(hwnd, &mut wp) }.is_err() {
        return false;
    }

    let zoomed = unsafe { IsZoomed(hwnd).as_bool() };
    let iconic = unsafe { IsIconic(hwnd).as_bool() };
    let ratio = if zoomed && source.scale > 0.0 {
        target.scale / source.scale
    } else {
        1.0
    };
    let old_w = (wp.rcNormalPosition.right - wp.rcNormalPosition.left).max(200);
    let old_h = (wp.rcNormalPosition.bottom - wp.rcNormalPosition.top).max(120);
    let w = ((old_w as f64 * ratio).round() as i32).min(target.work.width());
    let h = ((old_h as f64 * ratio).round() as i32).min(target.work.height());
    let left = target.work.left + (target.work.width() - w).max(0) / 2;
    let top = target.work.top + (target.work.height() - h).max(0) / 2;
    wp.rcNormalPosition = RECT {
        left,
        top,
        right: left + w,
        bottom: top + h,
    };
    wp.flags = WINDOWPLACEMENT_FLAGS(
        (wp.flags.0 & WPF_RESTORETOMAXIMIZED.0) | WPF_ASYNCWINDOWPLACEMENT.0,
    );
    wp.showCmd = if iconic {
        SW_SHOWMINNOACTIVE.0 as u32
    } else if zoomed {
        SW_SHOWMAXIMIZED.0 as u32
    } else {
        SW_SHOWNOACTIVATE.0 as u32
    };

    let ok = unsafe { SetWindowPlacement(hwnd, &wp).is_ok() };
    if ok && zoomed && !iconic {
        let _ = displays::set_window_pos(
            window.handle,
            0,
            target.work.left,
            target.work.top,
            target.work.width(),
            target.work.height(),
            0x4214,
        );
    }
    ok
}

pub fn executable_for_pid(pid: u32) -> Option<String> {
    process_image_path(pid)
}

pub fn rect_of(hwnd: isize) -> Option<PixelRect> {
    displays::get_window_rect(hwnd)
}

// With both system bars hidden a maximized frameless window can fill the monitor.
// Electron retains its resize frame and min/max controls in this state.
fn maximized_work_area(style: u32, work_fills_monitor: bool) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{WS_THICKFRAME, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP};
    let controls = WS_THICKFRAME.0 | WS_MAXIMIZEBOX.0 | WS_MINIMIZEBOX.0;
    work_fills_monitor && style & WS_POPUP.0 == 0 && style & controls == controls
}

fn maximized_window(zoomed: bool, style: u32, fills_monitor: impl FnOnce() -> bool) -> bool {
    // Frameless maximized apps respect the work area. Preserve borderless fullscreen.
    zoomed && ((style & WS_CAPTION.0) != 0 || !fills_monitor())
}

#[test]
fn fullscreen_restore_uses_workspace_coordinates() {
    let screen = Display {
        handle: 1, device: String::new(), primary: true, scale: 1.0,
        bounds: PixelRect::new(0, 0, 1920, 1080),
        work: PixelRect::new(0, 31, 1920, 1080),
    };
    let game = PixelRect::new(0, -31, 1920, 1049);
    assert!(fullscreen_placement(0xb6000000, game, &screen));
    let overlay = Display { work: screen.bounds, ..screen.clone() };
    assert!(fullscreen_placement(0xb6000000, game, &overlay));
    assert!(!fullscreen_placement(0x16cf0000, game, &screen));
    assert!(!fullscreen_placement(0xb6000000, screen.work, &screen));
    let left = Display { bounds: PixelRect::new(-1920, -80, 0, 1000), ..screen };
    assert!(fullscreen_placement(0xb6000000, left.bounds, &left));
}

#[test]
fn frameless_maximize_with_no_reserved_work_area() {
    let zoomed = |style, work_fills_monitor| {
        maximized_window(true, style, || !maximized_work_area(style, work_fills_monitor))
    };
    assert!(zoomed(0x15070000, true));
    assert!(!zoomed(0x15070000, false));
    assert!(!zoomed(0x15030000, true));
    assert!(!zoomed(0x95070000, true));
    assert!(!maximized_window(false, 0x15070000, || false));
}

#[test]
fn stage_regression_captionless_maximize() {
    assert!(maximized_window(true, 0x15070000, || false));
    assert!(!maximized_window(true, 0x15070000, || true));
    assert!(!maximized_window(false, 0x15070000, || false));
}
