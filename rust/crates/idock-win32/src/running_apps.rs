use std::collections::HashMap;
use std::ffi::c_void;
use std::path::Path;
use std::thread;
use std::time::Duration;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, EnumWindows, GetForegroundWindow, GetMenuState, GetShellWindow,
    GetSystemMenu, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible,
    MF_BYCOMMAND, PostMessageW, SC_CLOSE, SW_MINIMIZE, ShowWindowAsync, WM_CLOSE, WM_SYSCOMMAND,
};
use windows_core::BOOL;

use crate::launcher_links;
use crate::windows_api::{
    self, WindowRef, app_user_model_id, executable_for_pid, is_app_window, is_cloaked, same_window,
    window_identity,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseOutcome {
    Closed,
    NeedsAttention,
    Denied,
    Stale,
}

#[derive(Debug, Clone)]
pub struct RunningApp {
    pub id: String,
    pub display_name: String,
    pub exe_path: Option<String>,
    pub app_id: Option<String>,
    pub launcher_path: Option<String>,
    pub can_pin: bool,
    pub windows: Vec<WindowRef>,
    pub active: bool,
}

#[derive(Debug, Default)]
pub struct RunningSnapshot {
    pub apps: Vec<RunningApp>,
    pub z_order: Vec<isize>,
    pub foreground: isize,
}

#[derive(Debug, Default)]
pub struct AppTracker {
    order: HashMap<String, usize>,
    next_order: usize,
    launcher_cache: launcher_links::LauncherCache,
}

impl AppTracker {
    pub fn snapshot(&mut self) -> RunningSnapshot {
        let mut raw_windows: Vec<WindowRef> = Vec::new();
        let own_pid = std::process::id();
        let shell_hwnd = unsafe { GetShellWindow().0 as isize };

        struct Ctx {
            own_pid: u32,
            shell_hwnd: isize,
            list: Vec<WindowRef>,
        }
        unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
            let ctx = unsafe { &mut *(lparam.0 as *mut Ctx) };
            let raw = hwnd.0 as isize;
            unsafe {
                if raw == ctx.shell_hwnd
                    || !IsWindowVisible(hwnd).as_bool()
                    || !is_app_window(raw)
                    || is_cloaked(raw)
                {
                    return BOOL(1);
                }
                let mut pid = 0u32;
                if GetWindowThreadProcessId(hwnd, Some(&mut pid)) == 0 || pid == ctx.own_pid {
                    return BOOL(1);
                }
                if let Some(info) = window_identity(raw) {
                    if !matches!(
                        info.class_name.as_str(),
                        "WorkerW" | "Progman" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
                    ) {
                        ctx.list.push(info);
                    }
                }
            }
            BOOL(1)
        }

        let mut ctx = Ctx {
            own_pid,
            shell_hwnd,
            list: Vec::new(),
        };
        unsafe {
            let _ = EnumWindows(Some(enum_proc), LPARAM((&mut ctx as *mut Ctx) as isize));
        }
        raw_windows.append(&mut ctx.list);

        let foreground = unsafe { GetForegroundWindow().0 as isize };
        let z_order: Vec<isize> = raw_windows.iter().map(|w| w.handle).collect();

        let mut grouped: HashMap<String, RunningApp> = HashMap::new();
        let mut exe_cache: HashMap<u32, Option<String>> = HashMap::new();
        let mut aumid_cache: HashMap<u32, Option<String>> = HashMap::new();

        for win in raw_windows {
            let exe = exe_cache
                .entry(win.pid)
                .or_insert_with(|| executable_for_pid(win.pid))
                .clone();
            let aumid = aumid_cache
                .entry(win.pid)
                .or_insert_with(|| app_user_model_id(win.pid))
                .clone();

            let is_proxy = exe.as_deref().is_some_and(|p| {
                let stem = Path::new(p)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("");
                stem.eq_ignore_ascii_case("ApplicationFrameHost")
                    || stem.eq_ignore_ascii_case("mmc")
                    || stem.eq_ignore_ascii_case("rundll32")
            });

            let (id, display_name, can_pin) = if is_proxy || exe.is_none() {
                let title = if win.title.trim().is_empty() {
                    "应用".to_string()
                } else {
                    win.title.clone()
                };
                (format!("host:{}:{}", win.pid, win.handle), title, false)
            } else {
                let path = exe.as_deref().unwrap();
                let unc = path.starts_with("\\\\");
                let stem = Path::new(path)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or(path)
                    .to_string();
                let name = if win.class_name == "CabinetWClass" || win.class_name == "ExploreWClass" {
                    "文件资源管理器".to_string()
                } else {
                    stem
                };
                (path.to_string(), name, !unc)
            };

            let key = id.to_ascii_lowercase();
            let is_active = win.handle == foreground;
            let launcher = exe
                .as_deref()
                .and_then(|p| self.launcher_cache.find(win.pid, win.born, p));

            let entry = grouped.entry(key.clone()).or_insert_with(|| {
                let order_idx = *self.order.entry(key.clone()).or_insert_with(|| {
                    let v = self.next_order;
                    self.next_order += 1;
                    v
                });
                let _ = order_idx;
                RunningApp {
                    id: id.clone(),
                    display_name,
                    exe_path: exe.clone(),
                    app_id: aumid.clone(),
                    launcher_path: launcher.clone(),
                    can_pin,
                    windows: Vec::new(),
                    active: false,
                }
            });
            // Require all windows of an app to share the same launcher path.
            if entry.launcher_path != launcher {
                entry.launcher_path = None;
            }
            entry.active |= is_active;
            entry.windows.push(win);
        }

        // Prune vanished app order keys.
        self.order.retain(|k, _| grouped.contains_key(k));

        let mut apps: Vec<RunningApp> = grouped.into_values().collect();
        apps.sort_by_key(|a| {
            self.order
                .get(&a.id.to_ascii_lowercase())
                .copied()
                .unwrap_or(usize::MAX)
        });

        RunningSnapshot {
            apps,
            z_order,
            foreground,
        }
    }
}

/// Exact port of uncommitted `RunningApps.CanSysClose`.
pub fn can_sys_close(hwnd: isize) -> bool {
    let h = HWND(hwnd as *mut c_void);
    unsafe {
        if IsIconic(h).as_bool() {
            return false;
        }
        let sys_menu = GetSystemMenu(h, false);
        if sys_menu.is_invalid() {
            return true;
        }
        let state = GetMenuState(sys_menu, SC_CLOSE, MF_BYCOMMAND);
        state == u32::MAX || (state & 3) == 0
    }
}

/// Minimizes or requests close of a window (matching uncommitted `RunningApps.ChangeWindow`).
pub fn change_window(selected: &WindowRef, close: bool) -> bool {
    if !same_window(selected, window_identity(selected.handle).as_ref()) {
        return false;
    }
    let hwnd = HWND(selected.handle as *mut c_void);
    if !close {
        return unsafe { ShowWindowAsync(hwnd, SW_MINIMIZE).as_bool() };
    }
    unsafe {
        if !IsWindowEnabled(hwnd).as_bool() {
            return false;
        }
        if selected.pid > 0 {
            let _ = AllowSetForegroundWindow(selected.pid);
        }
        if can_sys_close(selected.handle) {
            PostMessageW(
                Some(hwnd),
                WM_SYSCOMMAND,
                WPARAM(SC_CLOSE as usize),
                LPARAM(0),
            )
            .is_ok()
        } else {
            PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)).is_ok()
        }
    }
}

/// Exact port of uncommitted `RunningApps.CloseWindowAsync` (blocking helper for worker thread):
/// 1. Validates identity -> `Stale`
/// 2. Checks `!IsWindowEnabled` -> `NeedsAttention`
/// 3. `AllowSetForegroundWindow(pid)`, then `SC_CLOSE` (if `can_sys_close`) else `WM_CLOSE`
/// 4. Polls 300ms (25ms step); if `SC_CLOSE` swallowed while still enabled & not foreground,
///    falls back to `WM_CLOSE` and polls another 250ms.
pub fn close_window_blocking(selected: &WindowRef) -> CloseOutcome {
    if !same_window(selected, window_identity(selected.handle).as_ref()) {
        return CloseOutcome::Stale;
    }
    let hwnd = HWND(selected.handle as *mut c_void);
    let is_open = || -> bool {
        (unsafe { IsWindow(Some(hwnd)).as_bool() })
            && same_window(selected, window_identity(selected.handle).as_ref())
    };
    if !unsafe { IsWindowEnabled(hwnd).as_bool() } {
        return CloseOutcome::NeedsAttention;
    }
    if selected.pid > 0 {
        unsafe {
            let _ = AllowSetForegroundWindow(selected.pid);
        }
    }
    let sys_close = can_sys_close(selected.handle);
    let posted = unsafe {
        if sys_close {
            PostMessageW(
                Some(hwnd),
                WM_SYSCOMMAND,
                WPARAM(SC_CLOSE as usize),
                LPARAM(0),
            )
            .is_ok()
        } else {
            PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)).is_ok()
        }
    };
    if !posted {
        return CloseOutcome::Denied;
    }

    let wait_close = |total_ms: u64| -> Option<CloseOutcome> {
        let steps = total_ms / 25;
        for _ in 0..steps {
            thread::sleep(Duration::from_millis(25));
            if !is_open() {
                return Some(CloseOutcome::Closed);
            }
            if !unsafe { IsWindowEnabled(hwnd).as_bool() } {
                return Some(CloseOutcome::NeedsAttention);
            }
        }
        None
    };

    if let Some(outcome) = wait_close(300) {
        return outcome;
    }
    if sys_close
        && is_open()
        && unsafe { IsWindowEnabled(hwnd).as_bool() }
        && windows_api::foreground_handle() != selected.handle
    {
        let _ = unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        if let Some(outcome) = wait_close(250) {
            return outcome;
        }
    }
    if is_open() {
        CloseOutcome::NeedsAttention
    } else {
        CloseOutcome::Closed
    }
}

/// Safely minimizes a verified window identity via `ShowWindowAsync(SW_MINIMIZE)`.
pub fn minimize_window(selected: &WindowRef) -> bool {
    if !same_window(selected, window_identity(selected.handle).as_ref()) {
        return false;
    }
    let hwnd = HWND(selected.handle as *mut c_void);
    if unsafe { IsIconic(hwnd).as_bool() } {
        return false;
    }
    unsafe { ShowWindowAsync(hwnd, SW_MINIMIZE).as_bool() }
}
