use std::ffi::c_void;
use std::path::PathBuf;
use std::thread;
use std::time::Duration;
use windows::Win32::Foundation::{COLORREF, CloseHandle, GetLastError, HWND, SetLastError, WIN32_ERROR};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GWL_EXSTYLE, GetClassNameW, GetLayeredWindowAttributes, GetShellWindow,
    GetWindowLongW, GetWindowThreadProcessId, IsWindowVisible, LAYERED_WINDOW_ATTRIBUTES_FLAGS,
    LWA_ALPHA, SW_HIDE, SW_SHOWNA, SetLayeredWindowAttributes, SetWindowLongW, ShowWindowAsync,
    WS_EX_LAYERED,
};
use windows_core::{PCWSTR, PWSTR};

use crate::clock;
use crate::displays;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Tray {
    pub handle: isize,
    pub process: u32,
    pub primary: bool,
}

pub fn explorer_exe_path() -> PathBuf {
    let root = std::env::var_os("SystemRoot")
        .or_else(|| std::env::var_os("WINDIR"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    root.join("explorer.exe")
}

pub fn process_image_path(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = vec![0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if ok && len > 0 {
            Some(String::from_utf16_lossy(&buf[..len as usize]))
        } else {
            None
        }
    }
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub trait TrayWindows {
    fn visible(&self) -> Vec<Tray>;
    fn exists(&self, bar: Tray) -> bool;
    fn shown(&self, bar: Tray) -> bool;
    fn set_visible(&self, bar: Tray, visible: bool) -> bool;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct ExplorerTrays;

impl ExplorerTrays {
    fn class_name(primary: bool) -> &'static str {
        if primary {
            "Shell_TrayWnd"
        } else {
            "Shell_SecondaryTrayWnd"
        }
    }

    pub fn hide_again(&self, bar: Tray) {
        if !self.shown(bar) || !self.exists(bar) {
            return;
        }
        // SWP_ASYNCWINDOWPOS(0x4000) | SWP_NOOWNERZORDER(0x0200) | SWP_HIDEWINDOW(0x0080) |
        // SWP_NOACTIVATE(0x0010) | SWP_NOZORDER(0x0004) | SWP_NOMOVE(0x0002) | SWP_NOSIZE(0x0001) = 0x4297
        if !displays::set_window_pos(bar.handle, 0, 0, 0, 0, 0, 0x4297) {
            unsafe {
                let _ = ShowWindowAsync(HWND(bar.handle as *mut c_void), SW_HIDE);
            }
        }
    }
}

impl TrayWindows for ExplorerTrays {
    fn visible(&self) -> Vec<Tray> {
        let mut result = Vec::new();
        let shell_hwnd = unsafe { GetShellWindow() };
        if shell_hwnd.is_invalid() {
            return result;
        }
        let mut shell_pid = 0u32;
        if unsafe { GetWindowThreadProcessId(shell_hwnd, Some(&mut shell_pid)) } == 0
            || shell_pid == 0
        {
            return result;
        }
        let Some(actual_exe) = process_image_path(shell_pid) else {
            return result;
        };
        let expected_exe = explorer_exe_path().to_string_lossy().into_owned();
        if !actual_exe.eq_ignore_ascii_case(&expected_exe) {
            return result;
        }

        for primary in [true, false] {
            let cls = wide(Self::class_name(primary));
            let mut after = HWND::default();
            loop {
                let found = unsafe {
                    FindWindowExW(None, Some(after), PCWSTR(cls.as_ptr()), PCWSTR::null())
                };
                let Ok(hwnd) = found else {
                    break;
                };
                if hwnd.is_invalid() {
                    break;
                }
                let bar = Tray {
                    handle: hwnd.0 as isize,
                    process: shell_pid,
                    primary,
                };
                if self.exists(bar) && self.shown(bar) {
                    result.push(bar);
                }
                after = hwnd;
            }
        }
        result.sort_by_key(|t| t.handle);
        result
    }

    fn exists(&self, bar: Tray) -> bool {
        let shell_hwnd = unsafe { GetShellWindow() };
        let mut shell_pid = 0u32;
        if unsafe { GetWindowThreadProcessId(shell_hwnd, Some(&mut shell_pid)) } == 0
            || shell_pid != bar.process
        {
            return false;
        }
        let mut pid = 0u32;
        let hwnd = HWND(bar.handle as *mut c_void);
        if unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) } == 0 || pid != shell_pid {
            return false;
        }
        let mut buf = [0u16; 64];
        let n = unsafe { GetClassNameW(hwnd, &mut buf) };
        if n <= 0 {
            return false;
        }
        let cls = String::from_utf16_lossy(&buf[..n as usize]);
        cls == Self::class_name(bar.primary)
    }

    fn shown(&self, bar: Tray) -> bool {
        unsafe { IsWindowVisible(HWND(bar.handle as *mut c_void)).as_bool() }
    }

    fn set_visible(&self, bar: Tray, visible: bool) -> bool {
        if !self.exists(bar) {
            return false;
        }
        if self.shown(bar) == visible {
            return true;
        }
        let cmd = if visible { SW_SHOWNA } else { SW_HIDE };
        let hwnd = HWND(bar.handle as *mut c_void);
        unsafe {
            let _ = ShowWindowAsync(hwnd, cmd);
        }
        for i in 0..25 {
            if !self.exists(bar) {
                return false;
            }
            if self.shown(bar) == visible {
                return true;
            }
            if i % 4 == 3 {
                unsafe {
                    let _ = ShowWindowAsync(hwnd, cmd);
                }
            }
            thread::sleep(Duration::from_millis(12));
        }
        false
    }
}

pub struct TaskbarLease<W: TrayWindows> {
    windows: W,
    snapshot: Vec<Tray>,
}

impl<W: TrayWindows> TaskbarLease<W> {
    pub fn new(windows: W, snapshot: Vec<Tray>) -> Self {
        Self { windows, snapshot }
    }

    pub fn acquire(&self) -> bool {
        if self.snapshot.iter().filter(|t| t.primary).count() != 1
            || self.snapshot != self.windows.visible()
        {
            return false;
        }
        if self.maintain() {
            return true;
        }
        self.restore();
        false
    }

    pub fn maintain(&self) -> bool {
        self.snapshot.iter().all(|&t| {
            self.windows.exists(t)
                && (!self.windows.shown(t) || self.windows.set_visible(t, false))
        })
    }

    pub fn restore(&self) -> bool {
        let mut ok = true;
        for &bar in &self.snapshot {
            if self.windows.exists(bar) && !self.windows.shown(bar) {
                ok &= self.windows.set_visible(bar, true);
            }
        }
        ok
    }
}

#[derive(Debug, Clone, Copy)]
struct SavedOpacity {
    bar: Tray,
    layered: bool,
    key: u32,
    opacity: u8,
    flags: u32,
}

impl SavedOpacity {
    fn from_layered(bar: Tray, key: u32, opacity: u8, flags: u32) -> Self {
        // A previous interrupted takeover can leave exactly the mask installed by
        // maintain(). Replaying that snapshot makes a shown taskbar click-through.
        if key == 0 && opacity == 0 && flags == LWA_ALPHA.0 {
            return Self { bar, layered: false, key: 0, opacity: 255, flags: 0 };
        }
        Self { bar, layered: true, key, opacity, flags }
    }
}

#[cfg(test)]
mod opacity_tests {
    use super::*;

    #[test]
    fn never_restore_a_stale_idock_hide_layer() {
        for primary in [true, false] {
            let bar = Tray { handle: 1, process: 2, primary };
            let saved = SavedOpacity::from_layered(bar, 0, 0, LWA_ALPHA.0);
            assert!(!saved.layered);
            assert_eq!(saved.opacity, 255);
        }
    }

    #[test]
    fn preserve_existing_translucency_and_color_keys() {
        let bar = Tray { handle: 1, process: 2, primary: true };
        for (key, opacity, flags) in [(0, 172, LWA_ALPHA.0), (0x112233, 0, 1), (0, 224, 3)] {
            let saved = SavedOpacity::from_layered(bar, key, opacity, flags);
            assert!(saved.layered);
            assert_eq!((saved.key, saved.opacity, saved.flags), (key, opacity, flags));
        }
    }
}

/// Zero-alpha anti-flash layer matching `TaskbarOpacity.cs`.
pub struct TaskbarOpacity {
    windows: ExplorerTrays,
    saved: Vec<SavedOpacity>,
    disposed: bool,
}

impl TaskbarOpacity {
    pub fn new(windows: ExplorerTrays, bars: &[Tray]) -> Self {
        let mut saved = Vec::new();
        for &bar in bars {
            if !windows.exists(bar) {
                continue;
            }
            let hwnd = HWND(bar.handle as *mut c_void);
            unsafe {
                SetLastError(WIN32_ERROR(0));
                let style = GetWindowLongW(hwnd, GWL_EXSTYLE);
                if style == 0 && GetLastError().0 != 0 {
                    continue;
                }
                if (style as u32 & WS_EX_LAYERED.0) == 0 {
                    saved.push(SavedOpacity {
                        bar,
                        layered: false,
                        key: 0,
                        opacity: 255,
                        flags: 0,
                    });
                } else {
                    let mut key = COLORREF(0);
                    let mut opacity = 0u8;
                    let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
                    if GetLayeredWindowAttributes(
                        hwnd,
                        Some(&mut key),
                        Some(&mut opacity),
                        Some(&mut flags),
                    )
                    .is_ok()
                    {
                        saved.push(SavedOpacity::from_layered(bar, key.0, opacity, flags.0));
                    }
                }
            }
        }
        Self {
            windows,
            saved,
            disposed: false,
        }
    }

    pub fn is_transparent(bar: Tray) -> bool {
        let hwnd = HWND(bar.handle as *mut c_void);
        let mut opacity = 0u8;
        let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
        unsafe {
            GetLayeredWindowAttributes(hwnd, None, Some(&mut opacity), Some(&mut flags)).is_ok()
                && (flags.0 & LWA_ALPHA.0) != 0
                && opacity == 0
        }
    }

    pub fn maintain(&self) {
        if self.disposed {
            return;
        }
        for state in &self.saved {
            let bar = state.bar;
            if Self::is_transparent(bar) || !self.windows.exists(bar) {
                continue;
            }
            let hwnd = HWND(bar.handle as *mut c_void);
            unsafe {
                SetLastError(WIN32_ERROR(0));
                let style = GetWindowLongW(hwnd, GWL_EXSTYLE);
                if style == 0 && GetLastError().0 != 0 {
                    continue;
                }
                let add = (style as u32 & WS_EX_LAYERED.0) == 0;
                if add {
                    SetLastError(WIN32_ERROR(0));
                    let prev = SetWindowLongW(hwnd, GWL_EXSTYLE, (style as u32 | WS_EX_LAYERED.0) as i32);
                    if prev == 0 && GetLastError().0 != 0 {
                        continue;
                    }
                }
                if SetLayeredWindowAttributes(hwnd, COLORREF(0), 0, LWA_ALPHA).is_ok()
                    && Self::is_transparent(bar)
                {
                    continue;
                }
                if add && self.windows.exists(bar) {
                    Self::remove_layer(hwnd);
                }
                clock::mark("taskbar-alpha-unavailable", bar.handle as i64);
            }
        }
    }

    fn remove_layer(hwnd: HWND) {
        unsafe {
            let style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            if (style & WS_EX_LAYERED.0) != 0 {
                let _ = SetWindowLongW(hwnd, GWL_EXSTYLE, (style & !WS_EX_LAYERED.0) as i32);
            }
        }
    }

    pub fn restore(&mut self) {
        if self.disposed {
            return;
        }
        self.disposed = true;
        for state in &self.saved {
            let bar = state.bar;
            if !self.windows.exists(bar) || !Self::is_transparent(bar) {
                continue;
            }
            let hwnd = HWND(bar.handle as *mut c_void);
            unsafe {
                if state.layered {
                    let _ = SetLayeredWindowAttributes(
                        hwnd,
                        COLORREF(state.key),
                        state.opacity,
                        LAYERED_WINDOW_ATTRIBUTES_FLAGS(state.flags),
                    );
                } else {
                    // Reset alpha first. Explorer can retain the previous alpha when it
                    // recreates its layered surface during the auto-hide transition.
                    let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
                    Self::remove_layer(hwnd);
                    use windows::Win32::UI::WindowsAndMessaging::{
                        SWP_ASYNCWINDOWPOS, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
                        SWP_NOSIZE, SWP_NOZORDER,
                    };
                    let flags = SWP_ASYNCWINDOWPOS | SWP_FRAMECHANGED | SWP_NOACTIVATE
                        | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER;
                    displays::set_window_pos(bar.handle, 0, 0, 0, 0, 0, flags.0);
                }
            }
        }
        self.saved.clear();
    }
}

impl Drop for TaskbarOpacity {
    fn drop(&mut self) {
        self.restore();
    }
}
