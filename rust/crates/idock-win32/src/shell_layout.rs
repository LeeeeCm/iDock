use idock_core::layout::PixelRect;
use std::collections::HashMap;
use std::ffi::c_void;
use windows::Win32::Foundation::{GetLastError, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromWindow};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_DWORD, REG_VALUE_TYPE, RegCloseKey,
    RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows::Win32::UI::Shell::{
    ABE_TOP, ABM_GETSTATE, ABM_GETTASKBARPOS, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS,
    ABM_SETSTATE, APPBARDATA, SHAppBarMessage,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, EnumWindows, FindWindowW, GWL_EXSTYLE,
    GWL_STYLE, GetShellWindow, GetWindow, GetWindowLongW, GetWindowRect, GW_OWNER, IsIconic,
    IsWindowVisible, IsZoomed, PostMessageW, RegisterClassW, SMTO_ABORTIFHUNG, SMTO_BLOCK,
    SPI_SETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SendMessageTimeoutW,
    SystemParametersInfoW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_DISPLAYCHANGE, WM_DPICHANGED,
    WM_POWERBROADCAST, WM_SETTINGCHANGE, WNDCLASSW, WS_CAPTION, WS_EX_APPWINDOW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows_core::{BOOL, PCWSTR};

use crate::clock;
use crate::displays::{self, Display};
use crate::taskbar::{ExplorerTrays, Tray, TrayWindows, wide};

pub const APPBAR_CALLBACK_MSG: u32 = 0x8000 + 201;

fn appbar_data(hwnd: isize) -> APPBARDATA {
    APPBARDATA {
        cbSize: std::mem::size_of::<APPBARDATA>() as u32,
        hWnd: HWND(hwnd as *mut c_void),
        ..Default::default()
    }
}

/// Manages Windows taskbar auto-hide & edge location while taken over (lives in guard).
pub struct NativeTaskbarMode {
    tray: Tray,
    explorer: ExplorerTrays,
    original_state: u32,
    original_location: Option<u32>,
    changed_location: bool,
    changed_state: bool,
}

impl NativeTaskbarMode {
    const ADVANCED_SUBKEY: &'static str =
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
    const LOCATION_VALUE: &'static str = "TaskbarLocation";

    fn backup_path() -> std::path::PathBuf {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        base.join("iDock").join("taskbar-state.v1")
    }

    fn read_backup_state() -> Option<u32> {
        std::fs::read_to_string(Self::backup_path())
            .ok()?
            .trim()
            .parse::<u32>()
            .ok()
    }

    fn write_backup_state(state: u32) {
        let p = Self::backup_path();
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(p, state.to_string());
    }

    fn clear_backup_state() {
        let _ = std::fs::remove_file(Self::backup_path());
    }

    pub fn new(primary: Tray) -> Self {
        let live_state = Self::read_state(primary.handle);
        // If a previous run left a persisted backup (e.g. crashed/killed while ABS_AUTOHIDE=1),
        // honor the true pre-iDock state so Windows' native taskbar always comes back visible!
        let (original_state, recovered) = match Self::read_backup_state() {
            Some(saved) if (live_state & 1) != 0 && (saved & 1) == 0 => (saved, true),
            _ => (live_state, false),
        };
        let original_location = Self::read_reg_dword(Self::ADVANCED_SUBKEY, Self::LOCATION_VALUE)
            .filter(|&v| v <= 3);
        Self {
            tray: primary,
            explorer: ExplorerTrays,
            original_state,
            original_location,
            changed_location: false,
            changed_state: recovered,
        }
    }

    fn read_state(hwnd: isize) -> u32 {
        let mut data = appbar_data(hwnd);
        unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data) as u32 }
    }

    fn set_state(hwnd: isize, state: u32) {
        let mut data = appbar_data(hwnd);
        data.lParam = LPARAM(state as isize);
        unsafe {
            let _ = SHAppBarMessage(ABM_SETSTATE, &mut data);
        }
    }

    fn read_reg_dword(subkey: &str, value_name: &str) -> Option<u32> {
        let sub = wide(subkey);
        let val = wide(value_name);
        unsafe {
            let mut key = HKEY::default();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(sub.as_ptr()),
                Some(0),
                KEY_READ,
                &mut key,
            )
            .is_err()
            {
                return None;
            }
            let mut kind = REG_VALUE_TYPE(0);
            let mut data = 0u32;
            let mut size = std::mem::size_of::<u32>() as u32;
            let ok = RegQueryValueExW(
                key,
                PCWSTR(val.as_ptr()),
                None,
                Some(&mut kind),
                Some((&mut data as *mut u32).cast()),
                Some(&mut size),
            )
            .is_ok()
                && kind == REG_DWORD
                && size == 4;
            let _ = RegCloseKey(key);
            if ok { Some(data) } else { None }
        }
    }

    fn set_location(&mut self, value: u32, restoring: bool) {
        if self.original_location.is_none() {
            return;
        }
        let sub = wide(Self::ADVANCED_SUBKEY);
        let val = wide(Self::LOCATION_VALUE);
        unsafe {
            let mut key = HKEY::default();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(sub.as_ptr()),
                Some(0),
                KEY_READ | KEY_WRITE,
                &mut key,
            )
            .is_err()
            {
                return;
            }
            let mut kind = REG_VALUE_TYPE(0);
            let mut current = 0u32;
            let mut size = 4u32;
            let read_ok = RegQueryValueExW(
                key,
                PCWSTR(val.as_ptr()),
                None,
                Some(&mut kind),
                Some((&mut current as *mut u32).cast()),
                Some(&mut size),
            )
            .is_ok()
                && kind == REG_DWORD;
            if read_ok && current != value && (!restoring || current == 3) {
                let bytes = value.to_le_bytes();
                if RegSetValueExW(key, PCWSTR(val.as_ptr()), Some(0), REG_DWORD, Some(&bytes))
                    .is_ok()
                {
                    self.changed_location = true;
                    let setting = wide("TraySettings");
                    let mut result = 0usize;
                    let _ = SendMessageTimeoutW(
                        HWND(self.tray.handle as *mut c_void),
                        WM_SETTINGCHANGE,
                        WPARAM(0),
                        LPARAM(setting.as_ptr() as isize),
                        SMTO_ABORTIFHUNG | SMTO_BLOCK,
                        250,
                        Some(&mut result),
                    );
                }
            }
            let _ = RegCloseKey(key);
        }
    }

    pub fn apply(&mut self) -> bool {
        if !self.explorer.exists(self.tray) {
            return false;
        }
        let mut data = appbar_data(self.tray.handle);
        if unsafe { SHAppBarMessage(ABM_GETTASKBARPOS, &mut data) } != 0 && data.uEdge != 3 {
            self.set_location(3, false);
        }
        let state = Self::read_state(self.tray.handle);
        clock::mark("taskbar-state", state as i64);
        if (state & 1) == 0 {
            Self::write_backup_state(self.original_state);
            self.changed_state = true;
            Self::set_state(self.tray.handle, state | 1);
        }
        self.explorer.exists(self.tray) && (Self::read_state(self.tray.handle) & 1) != 0
    }

    pub fn restore(&mut self, fallback: bool) {
        if !self.explorer.exists(self.tray) {
            return;
        }
        // Wait briefly for any dying TrayService shadow `Shell_TrayWnd` to close so
        // `SHAppBarMessage(ABM_SETSTATE)` reaches Explorer's real `Shell_TrayWnd`!
        let cls = wide("Shell_TrayWnd");
        for _ in 0..20 {
            let top = unsafe { FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR::null()) }
                .map(|h| h.0 as isize)
                .unwrap_or(0);
            if top == 0 || top == self.tray.handle {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        if (self.changed_location || fallback)
            && let Some(edge) = self.original_location
        {
            self.set_location(edge, true);
        }
        if self.changed_state || fallback {
            for _ in 0..6 {
                if Self::read_state(self.tray.handle) == self.original_state {
                    break;
                }
                Self::set_state(self.tray.handle, self.original_state);
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            if Self::read_state(self.tray.handle) == self.original_state {
                Self::clear_backup_state();
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Claim {
    pub before: i32,
    pub applied: i32,
}

/// Pure planning math matching `MenuReservations.Plan`.
pub fn plan_menu_top(screen: &Display, previous: Option<Claim>, enabled: bool) -> (i32, Option<Claim>) {
    let current = screen.work.top - screen.bounds.top;
    let before = match previous {
        Some(c) if current == c.applied => c.before,
        _ => current,
    };
    let target = if enabled {
        before.max(screen.menu_height())
    } else {
        before
    };
    (
        screen.bounds.top + target,
        if target > before {
            Some(Claim {
                before,
                applied: target,
            })
        } else {
            None
        },
    )
}

pub fn needs_fit_maximized(screen: &Display, work: PixelRect, frame: PixelRect) -> bool {
    let old = screen.work;
    let tol = screen.px(8.0);
    old.top != work.top
        && (frame.top - work.top).abs() > 1
        && (frame.top - old.top).abs() <= tol
        && (frame.bottom - old.bottom).abs() <= tol
        && (frame.left - old.left).abs() <= tol
        && (frame.right - old.right).abs() <= tol
}

pub fn frame_current(screen: &Display, frame: PixelRect, box_rect: PixelRect) -> bool {
    let shadow = screen.px(16.0);
    (frame.top - box_rect.top).abs() <= shadow && (frame.bottom - box_rect.bottom).abs() <= shadow
}

fn is_app_window(hwnd: HWND) -> bool {
    unsafe {
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if (ex & (WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0)) != 0 {
            return false;
        }
        let owner = GetWindow(hwnd, GW_OWNER).unwrap_or_default();
        owner.is_invalid() || (ex & WS_EX_APPWINDOW.0) != 0
    }
}

pub fn fit_maximized(screen: &Display, work: PixelRect) {
    struct Ctx<'a> {
        screen: &'a Display,
        work: PixelRect,
    }
    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = unsafe { &*(lparam.0 as *const Ctx<'_>) };
        unsafe {
            if !IsZoomed(hwnd).as_bool()
                || !IsWindowVisible(hwnd).as_bool()
                || IsIconic(hwnd).as_bool()
                || !is_app_window(hwnd)
            {
                return BOOL(1);
            }
            let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
            if (style & WS_CAPTION.0) == 0 {
                return BOOL(1);
            }
            if MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL).0 as isize != ctx.screen.handle {
                return BOOL(1);
            }
            let mut cloaked = 0i32;
            if DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED,
                (&mut cloaked as *mut i32).cast(),
                4,
            )
            .is_err()
                || cloaked != 0
            {
                return BOOL(1);
            }
            let mut frame_rect = RECT::default();
            if DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                (&mut frame_rect as *mut RECT).cast(),
                std::mem::size_of::<RECT>() as u32,
            )
            .is_err()
            {
                return BOOL(1);
            }
            let mut win_rect = RECT::default();
            if GetWindowRect(hwnd, &mut win_rect).is_err() {
                return BOOL(1);
            }
            let frame = displays::rect_to_pixel(frame_rect);
            let box_rect = displays::rect_to_pixel(win_rect);
            if !needs_fit_maximized(ctx.screen, ctx.work, frame)
                || !frame_current(ctx.screen, frame, box_rect)
            {
                return BOOL(1);
            }
            let dy = ctx.work.top - frame.top;
            if dy != 0 && IsZoomed(hwnd).as_bool() && box_rect.height() > dy {
                let _ = displays::set_window_pos(
                    hwnd.0 as isize,
                    0,
                    box_rect.left,
                    box_rect.top + dy,
                    box_rect.width(),
                    box_rect.height() - dy,
                    0x4214,
                );
            }
        }
        BOOL(1)
    }

    let ctx = Ctx { screen, work };
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM((&ctx as *const Ctx<'_>) as isize));
    }
}

fn set_work_area(screen: &Display, work: PixelRect) -> bool {
    if work.width() <= 0 || work.height() <= 0 {
        return false;
    }
    let mut rect = displays::pixel_to_rect(work);
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_SETWORKAREA,
            0,
            Some((&mut rect as *mut RECT).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
    };
    if ok {
        fit_maximized(screen, work);
        true
    } else {
        clock::mark("workarea-error", unsafe { GetLastError().0 as i64 });
        false
    }
}

pub fn refresh_desktop() {
    unsafe {
        let desktop = GetShellWindow();
        if desktop.is_invalid() {
            return;
        }
        let mut res = 0usize;
        let sent = SendMessageTimeoutW(
            desktop,
            WM_SETTINGCHANGE,
            WPARAM(SPI_SETWORKAREA.0 as usize),
            LPARAM(0),
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            200,
            Some(&mut res),
        );
        if sent.0 == 0 {
            if desktop == GetShellWindow() {
                let _ = PostMessageW(
                    Some(desktop),
                    WM_SETTINGCHANGE,
                    WPARAM(SPI_SETWORKAREA.0 as usize),
                    LPARAM(0),
                );
            }
            clock::mark("desktop-refresh-timeout", 0);
        }
    }
}

/// Hidden per-display `SHAppBarMessage` window reserving 31 DIP at screen top.
pub struct MenuAppBar {
    hwnd: HWND,
    registered: bool,
    pub bounds: PixelRect,
    pub height: i32,
}

impl MenuAppBar {
    const CLASS: &'static str = "iDockMenuAppBar";

    fn ensure_class() -> isize {
        static REGISTERED: std::sync::OnceLock<isize> = std::sync::OnceLock::new();
        *REGISTERED.get_or_init(|| unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let cls = wide(Self::CLASS);
            let wc = WNDCLASSW {
                lpfnWndProc: Some(appbar_wndproc),
                hInstance: hinst.into(),
                lpszClassName: PCWSTR(cls.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
            hinst.0 as isize
        })
    }

    pub fn new(screen: &Display, callback_target: isize) -> Option<Self> {
        let hinst = Self::ensure_class();
        let cls = wide(Self::CLASS);
        let title = wide("iDock menu space");
        let height = screen.menu_height();
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0),
                PCWSTR(cls.as_ptr()),
                PCWSTR(title.as_ptr()),
                WINDOW_STYLE(WS_POPUP.0),
                screen.bounds.left,
                screen.bounds.top,
                screen.bounds.width(),
                height,
                None,
                None,
                Some(windows::Win32::Foundation::HINSTANCE(hinst as *mut c_void)),
                Some(callback_target as *const c_void),
            )
            .ok()?
        };
        Some(Self {
            hwnd,
            registered: false,
            bounds: screen.bounds,
            height,
        })
    }

    pub fn register(&mut self) -> bool {
        let mut data = appbar_data(self.hwnd.0 as isize);
        data.uCallbackMessage = APPBAR_CALLBACK_MSG;
        data.uEdge = ABE_TOP;
        self.registered = unsafe { SHAppBarMessage(ABM_NEW, &mut data) } != 0;
        if !self.registered {
            return false;
        }
        data.rc = RECT {
            left: self.bounds.left,
            top: self.bounds.top,
            right: self.bounds.right,
            bottom: self.bounds.top + self.height,
        };
        if unsafe { SHAppBarMessage(ABM_QUERYPOS, &mut data) } == 0 || data.rc.top != self.bounds.top
        {
            return false;
        }
        data.rc.bottom = self.bounds.top + self.height;
        if unsafe { SHAppBarMessage(ABM_SETPOS, &mut data) } == 0
            || data.rc.top != self.bounds.top
            || (data.rc.bottom - data.rc.top) != self.height
        {
            return false;
        }
        displays::set_window_pos(
            self.hwnd.0 as isize,
            0,
            data.rc.left,
            data.rc.top,
            data.rc.right - data.rc.left,
            data.rc.bottom - data.rc.top,
            0x14,
        )
    }
}

impl Drop for MenuAppBar {
    fn drop(&mut self) {
        if self.registered {
            self.registered = false;
            let mut data = appbar_data(self.hwnd.0 as isize);
            unsafe {
                let _ = SHAppBarMessage(ABM_REMOVE, &mut data);
            }
        }
        if !self.hwnd.is_invalid() {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

unsafe extern "system" fn appbar_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == windows::Win32::UI::WindowsAndMessaging::WM_NCCREATE {
        let cs = unsafe {
            &*(lparam.0 as *const windows::Win32::UI::WindowsAndMessaging::CREATESTRUCTW)
        };
        unsafe {
            windows::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW(
                hwnd,
                windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                cs.lpCreateParams as isize,
            );
        }
    } else if msg == APPBAR_CALLBACK_MSG && wparam.0 == 1 {
        let target = unsafe {
            windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                hwnd,
                windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
            )
        };
        if target != 0 {
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(target as *mut c_void)),
                    APPBAR_CALLBACK_MSG,
                    wparam,
                    lparam,
                );
            }
        }
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Guard-owned multi-monitor top menu reservation manager matching `MenuReservations`.
pub struct MenuReservations {
    overlays: Vec<String>,
    active: HashMap<String, Claim>,
    bars: HashMap<String, MenuAppBar>,
    declined: HashMap<String, (PixelRect, i32)>,
    last_repair: HashMap<String, i64>,
    pending: HashMap<String, i64>,
    enabled: bool,
    updating: bool,
    disposed: bool,
    deferred_since: Option<i64>,
    release_bars_deadline: Option<i64>,
    settle_deadline: Option<i64>,
    retry_deadline: Option<i64>,
    listener_hwnd: isize,
}

impl MenuReservations {
    pub fn new(listener_hwnd: isize) -> Self {
        Self {
            overlays: Vec::new(),
            active: HashMap::new(),
            bars: HashMap::new(),
            declined: HashMap::new(),
            last_repair: HashMap::new(),
            pending: HashMap::new(),
            enabled: false,
            updating: false,
            disposed: false,
            deferred_since: None,
            release_bars_deadline: None,
            settle_deadline: None,
            retry_deadline: None,
            listener_hwnd,
        }
    }

    pub fn set_overlays(&mut self, devices: Vec<String>) {
        self.overlays = devices;
    }

    pub fn on_tray_change(&mut self) {
        if !self.enabled || self.disposed {
            return;
        }
        self.settle_deadline = Some(clock::tick_ms() + 80);
    }

    pub fn on_broadcast(&mut self, message: u32, wparam: usize, tray_shown: &dyn Fn() -> bool) {
        if !self.enabled || self.updating || self.disposed {
            return;
        }
        let relevant = message == WM_DISPLAYCHANGE
            || message == WM_DPICHANGED
            || (message == WM_SETTINGCHANGE && (wparam == 0 || wparam == SPI_SETWORKAREA.0 as usize))
            || (message == WM_POWERBROADCAST && matches!(wparam, 6 | 7 | 18));
        if relevant {
            let _ = self.update(true, message == WM_SETTINGCHANGE, tray_shown);
        }
    }

    pub fn poll_timers(&mut self, tray_shown: &dyn Fn() -> bool) {
        if self.disposed {
            return;
        }
        let now = clock::tick_ms();
        if let Some(dl) = self.release_bars_deadline
            && now >= dl
        {
            self.release_bars_deadline = None;
            if !self.enabled {
                let _ = self.update(false, false, tray_shown);
            }
        }
        if let Some(dl) = self.retry_deadline
            && now >= dl
        {
            self.retry_deadline = None;
            if self.enabled {
                let _ = self.update(true, false, tray_shown);
            }
        }
        if let Some(dl) = self.settle_deadline
            && now >= dl
        {
            self.settle_deadline = None;
            if self.enabled {
                let _ = self.update(true, false, tray_shown);
            }
        }
    }

    fn register_bars(&mut self, screens: &[Display]) {
        let keep_releasing = self.release_bars_deadline.is_some();
        let to_remove: Vec<String> = self
            .bars
            .iter()
            .filter_map(|(dev, bar)| {
                let still_valid = !self.overlays.contains(dev) && (self.enabled || keep_releasing)
                    && screens
                        .iter()
                        .any(|d| d.device == *dev && d.bounds == bar.bounds && d.menu_height() == bar.height);
                if still_valid {
                    None
                } else {
                    Some(dev.clone())
                }
            })
            .collect();
        for dev in to_remove {
            self.bars.remove(&dev);
        }
        if !self.enabled {
            self.declined.clear();
            return;
        }
        for screen in screens {
            if self.overlays.contains(&screen.device) || self.bars.contains_key(&screen.device)
                || self.declined.get(&screen.device) == Some(&(screen.bounds, screen.menu_height()))
                || screen.work.top != screen.bounds.top
            {
                continue;
            }
            if let Some(mut bar) = MenuAppBar::new(screen, self.listener_hwnd) {
                if bar.register() {
                    self.bars.insert(screen.device.clone(), bar);
                } else {
                    drop(bar);
                    self.declined
                        .insert(screen.device.clone(), (screen.bounds, screen.menu_height()));
                }
            }
        }
    }

    fn wait_for_quiet(&mut self, device: &str, now: i64, broadcast: bool) -> bool {
        let Some(&last) = self.last_repair.get(device) else {
            return false;
        };
        if now - last >= 4000 {
            return false;
        }
        let due = if broadcast || !self.pending.contains_key(device) {
            let d = now + 600;
            self.pending.insert(device.to_string(), d);
            d
        } else {
            self.pending[device]
        };
        if now >= due {
            return false;
        }
        if self.retry_deadline.is_none() {
            self.retry_deadline = Some(now + 100);
        }
        true
    }

    pub fn update(
        &mut self,
        reserve: bool,
        broadcast: bool,
        tray_shown: &dyn Fn() -> bool,
    ) -> bool {
        if self.disposed || self.updating {
            return true;
        }
        let was_enabled = self.enabled;
        if reserve {
            self.release_bars_deadline = None;
        } else if self.enabled && !self.bars.is_empty() {
            self.release_bars_deadline = Some(clock::tick_ms() + 2000);
        }
        self.enabled = reserve;
        if !self.enabled {
            self.settle_deadline = None;
            self.retry_deadline = None;
            self.last_repair.clear();
            self.pending.clear();
            self.deferred_since = None;
        }
        if !self.enabled && self.active.is_empty() && self.bars.is_empty() {
            return true;
        }
        self.updating = true;

        let mut screens = Display::all();
        if screens.is_empty() {
            self.updating = false;
            return false;
        }

        let stale_devices: Vec<String> = self
            .active
            .keys()
            .filter(|k| !screens.iter().any(|d| d.device == **k))
            .cloned()
            .collect();
        for dev in stale_devices {
            self.active.remove(&dev);
            self.pending.remove(&dev);
            self.last_repair.remove(&dev);
            self.declined.remove(&dev);
        }

        let need_bar_sync = !self.enabled || screens.iter().any(|d| {
            if self.overlays.contains(&d.device) {
                self.bars.contains_key(&d.device)
            } else {
                self.bars.get(&d.device).is_none_or(|b| b.bounds != d.bounds || b.height != d.menu_height())
            }
        }) || self.bars.keys().any(|dev| !screens.iter().any(|d| &d.device == dev));
        if need_bar_sync {
            self.register_bars(&screens);
            screens = Display::all();
        }

        let mut changed = false;
        let mut ok = true;
        let mut deferred = false;
        let now = clock::tick_ms();
        let can_defer = self.deferred_since.is_none_or(|s| now - s < 4000);

        for screen in &screens {
            let mut claim = self.active.get(&screen.device).copied();
            if self.bars.contains_key(&screen.device)
                && screen.work.top <= screen.bounds.top + screen.menu_height()
            {
                claim = Some(Claim {
                    before: 0,
                    applied: screen.menu_height(),
                });
            }
            let (top, next) = plan_menu_top(screen, claim, self.enabled && !self.overlays.contains(&screen.device));
            if top != screen.work.top {
                let repair = was_enabled
                    && self.enabled
                    && claim.is_some()
                    && next.map(|n| n.applied) == claim.map(|c| c.applied);
                if can_defer && repair && (self.settle_deadline.is_some() || tray_shown()) {
                    deferred = true;
                    if self.settle_deadline.is_none() {
                        self.settle_deadline = Some(now + 80);
                    }
                    continue;
                }
                if repair && self.wait_for_quiet(&screen.device, now, broadcast) {
                    continue;
                }
                let mut target_work = screen.work;
                target_work.top = top;
                if !set_work_area(screen, target_work) {
                    ok = false;
                    continue;
                }
                if repair {
                    self.last_repair.insert(screen.device.clone(), now);
                } else {
                    self.last_repair.remove(&screen.device);
                }
                changed = true;
            }
            self.pending.remove(&screen.device);
            if let Some(entry) = next {
                self.active.insert(screen.device.clone(), entry);
            } else {
                self.active.remove(&screen.device);
                self.last_repair.remove(&screen.device);
            }
        }
        self.deferred_since = if deferred {
            Some(self.deferred_since.unwrap_or(now))
        } else {
            None
        };
        if changed {
            refresh_desktop();
        }
        self.updating = false;
        ok
    }

    pub fn restore_after_guard_failure(baseline: &[Display]) {
        let mut changed = false;
        for screen in Display::all() {
            let Some(prev) = baseline.iter().find(|d| d.device == screen.device) else {
                continue;
            };
            if screen.work.top - screen.bounds.top != screen.menu_height() {
                continue;
            }
            let top = screen.bounds.top + (prev.work.top - prev.bounds.top);
            if top < screen.work.top {
                let mut work = screen.work;
                work.top = top;
                changed |= set_work_area(&screen, work);
            }
        }
        if changed {
            refresh_desktop();
        }
    }

    pub fn dispose(&mut self, tray_shown: &dyn Fn() -> bool) {
        if self.disposed {
            return;
        }
        self.enabled = false;
        self.release_bars_deadline = None;
        let _ = self.update(false, false, tray_shown);
        self.disposed = true;
        self.bars.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_menu_top_preserves_foreign_inset_and_reclaims_own_strip() {
        let screen = Display {
            handle: 1,
            device: r"\\.\DISPLAY1".into(),
            bounds: PixelRect::new(0, 0, 1920, 1080),
            work: PixelRect::new(0, 0, 1920, 1080),
            primary: true,
            scale: 1.5,
        };
        assert_eq!(screen.menu_height(), 47);

        let (top, claim) = plan_menu_top(&screen, None, true);
        assert_eq!(top, 47);
        assert_eq!(claim, Some(Claim { before: 0, applied: 47 }));

        let mut reserved = screen.clone();
        reserved.work.top = 47;
        let (restored, next) = plan_menu_top(&reserved, claim, false);
        assert_eq!(restored, 0);
        assert_eq!(next, None);
    }
}
