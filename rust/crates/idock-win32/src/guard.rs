use std::cell::RefCell;
use std::ffi::c_void;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, LRESULT, WAIT_OBJECT_0, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, WaitForSingleObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, KillTimer,
    MSG, PostMessageW, PostQuitMessage, RegisterClassW, SetTimer, TranslateMessage,
    WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_TIMER, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_POPUP,
};
use windows_core::PCWSTR;

use crate::clock;
use crate::displays::Display;
use crate::events::DesktopEvents;
use crate::shell_layout::{APPBAR_CALLBACK_MSG, MenuReservations, NativeTaskbarMode};
use crate::taskbar::{
    ExplorerTrays, TaskbarLease, TaskbarOpacity, Tray, TrayWindows, process_image_path, wide,
};

const CREATE_NO_WINDOW: u32 = 0x08000000;
const WM_GUARD_LINE: u32 = WM_APP + 10;
const WM_GUARD_EOF: u32 = WM_APP + 11;
const TIMER_POLL: usize = 1;

pub fn tray_key(list: &[Tray]) -> String {
    list.iter()
        .map(|t| {
            format!(
                "{}/{}/{}",
                t.process,
                t.handle,
                if t.primary { "True" } else { "False" }
            )
        })
        .collect::<Vec<_>>()
        .join(",")
}

/// Parent-side handle to the isolated `--taskbar-guard` child process.
pub struct TaskbarGuard {
    windows: ExplorerTrays,
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    fallback: Option<TaskbarLease<ExplorerTrays>>,
    fallback_opacity: Option<TaskbarOpacity>,
    fallback_mode: Option<NativeTaskbarMode>,
    baseline: Vec<Display>,
    reserve_menu: bool,
    overlay_devices: Vec<String>,
    stopping: bool,
    pub bars: Vec<Tray>,
}

impl Default for TaskbarGuard {
    fn default() -> Self {
        Self::new()
    }
}

impl TaskbarGuard {
    pub fn new() -> Self {
        Self {
            windows: ExplorerTrays,
            child: None,
            stdin: None,
            fallback: None,
            fallback_opacity: None,
            fallback_mode: None,
            baseline: Vec::new(),
            reserve_menu: false,
            overlay_devices: Vec::new(),
            stopping: false,
            bars: Vec::new(),
        }
    }

    pub fn start(&mut self, top_bar: bool) -> bool {
        if self.child.is_some() {
            return false;
        }
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        self.bars = self.windows.visible();
        let primaries: Vec<Tray> = self.bars.iter().copied().filter(|t| t.primary).collect();
        if primaries.len() != 1 {
            return false;
        }
        self.reserve_menu = top_bar;
        self.baseline = Display::all();
        self.fallback_mode = Some(NativeTaskbarMode::new(primaries[0]));

        let mut cmd = Command::new(exe);
        cmd.arg("--taskbar-guard")
            .arg(std::process::id().to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW);

        let Ok(mut child) = cmd.spawn() else {
            self.stop();
            return false;
        };
        let Some(mut stdin) = child.stdin.take() else {
            let _ = child.kill();
            self.stop();
            return false;
        };
        let Some(stdout) = child.stdout.take() else {
            let _ = child.kill();
            self.stop();
            return false;
        };

        self.fallback_opacity = Some(TaskbarOpacity::new(self.windows, &self.bars));
        self.fallback = Some(TaskbarLease::new(self.windows, self.bars.clone()));

        let header = format!(
            "{}{}\n",
            tray_key(&self.bars),
            if top_bar { "|menu" } else { "|dock" }
        );
        if stdin.write_all(header.as_bytes()).is_err() || stdin.flush().is_err() {
            let _ = child.kill();
            self.stop();
            return false;
        }

        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut line = String::new();
            let res = reader.read_line(&mut line).ok().map(|_| line.trim().to_string());
            let _ = tx.send(res);
        });

        let ready = matches!(
            rx.recv_timeout(Duration::from_secs(5)),
            Ok(Some(ref s)) if s == "ready"
        );
        self.child = Some(child);
        self.stdin = Some(stdin);

        if ready && self.pulse(None) {
            return true;
        }
        self.stop();
        false
    }

    pub fn sync_menu(&mut self, enabled: bool, overlays: Vec<String>) {
        if self.reserve_menu != enabled || self.overlay_devices != overlays {
            self.overlay_devices = overlays;
            let _ = self.pulse(Some(enabled));
        }
    }

    pub fn pulse(&mut self, top_bar: Option<bool>) -> bool {
        if let Some(ref mut child) = self.child {
            if let Ok(Some(status)) = child.try_wait() {
                clock::mark("guard-exit", status.code().unwrap_or(-1) as i64);
                return false;
            }
        } else {
            return false;
        }
        if let Some(tb) = top_bar {
            self.reserve_menu = tb;
        }
        let Some(ref mut stdin) = self.stdin else {
            return false;
        };
        if self.reserve_menu && !self.overlay_devices.is_empty() {
            return writeln!(stdin, "live-menu|{}", self.overlay_devices.join("|")).is_ok()
                && stdin.flush().is_ok();
        }
        let msg = if self.reserve_menu {
            "live-menu\n"
        } else {
            "live-dock\n"
        };
        stdin.write_all(msg.as_bytes()).is_ok() && stdin.flush().is_ok()
    }

    pub fn on_show(&self, hwnd: isize) {
        if self.stopping || self.child.is_none() {
            return;
        }
        for &tray in &self.bars {
            if tray.handle == hwnd {
                clock::mark("tray-show", hwnd as i64);
                self.windows.hide_again(tray);
            }
        }
    }

    pub fn stop(&mut self) {
        if self.child.is_none() {
            return;
        }
        self.stopping = true;
        self.stdin.take(); // Closes pipe -> signals clean EOF to guard.

        let mut clean_exit = false;
        if let Some(mut child) = self.child.take() {
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                if let Ok(Some(status)) = child.try_wait() {
                    clean_exit = status.code() == Some(0);
                    if !clean_exit {
                        clock::mark("guard-release-exit", status.code().unwrap_or(-1) as i64);
                    }
                    break;
                }
                if Instant::now() >= deadline {
                    clock::mark("guard-release-exit", -1);
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
                thread::sleep(Duration::from_millis(15));
            }
        }

        if !clean_exit {
            if let Some(mut op) = self.fallback_opacity.take() {
                op.restore();
            }
            MenuReservations::restore_after_guard_failure(&self.baseline);
            if let Some(ref mut mode) = self.fallback_mode {
                mode.restore(true);
            }
        }
        if let Some(mut op) = self.fallback_opacity.take() {
            op.restore();
        }
        if let Some(lease) = self.fallback.take() {
            let _ = lease.restore();
        }
        self.fallback_mode = None;
        self.stopping = false;
    }
}

impl Drop for TaskbarGuard {
    fn drop(&mut self) {
        self.stop();
    }
}

// ============================================================================
// Child-side `--taskbar-guard <parent_pid>` ultra-light pure Win32 loop
// Zero D3D11 / D2D1 / DirectWrite DLLs loaded!
// ============================================================================

struct GuardRuntime {
    parent_handle: windows::Win32::Foundation::HANDLE,
    windows: ExplorerTrays,
    snapshot: Vec<Tray>,
    lease: TaskbarLease<ExplorerTrays>,
    opacity: TaskbarOpacity,
    reservations: MenuReservations,
    line_rx: mpsc::Receiver<String>,
    last_heartbeat: Instant,
    exit_code: i32,
}

thread_local! {
    static GUARD_STATE: RefCell<Option<GuardRuntime>> = const { RefCell::new(None) };
    static TRAY_CHANGE_PENDING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn parent_has_exited(handle: windows::Win32::Foundation::HANDLE) -> bool {
    unsafe { WaitForSingleObject(handle, 0) == WAIT_OBJECT_0 }
}

unsafe extern "system" fn guard_listener_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    dispatch_guard_message(hwnd, msg, wparam, lparam)
}

#[test]
fn nested_guard_notification_during_layout_is_safe() {
    GUARD_STATE.with(|state| {
        let _layout = state.borrow_mut();
        dispatch_guard_message(HWND::default(), APPBAR_CALLBACK_MSG, WPARAM(1), LPARAM(0));
        assert!(TRAY_CHANGE_PENDING.replace(false));
    });
}

fn dispatch_guard_message(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_GUARD_LINE => {
            let mut should_quit = false;
            GUARD_STATE.with(|cell| {
                // A queued heartbeat is drained together with the next one.
                let Ok(mut borrow) = cell.try_borrow_mut() else { return };
                let Some(rt) = borrow.as_mut() else {
                    return;
                };
                while let Ok(line) = rt.line_rx.try_recv() {
                    let mut fields = line.split('|');
                    let mode = fields.next().unwrap_or_default();
                    if mode != "live-menu" && mode != "live-dock" {
                        rt.exit_code = 0;
                        should_quit = true;
                        break;
                    }
                    rt.last_heartbeat = Instant::now();
                    if rt.snapshot.iter().any(|&t| !rt.windows.exists(t)) {
                        rt.exit_code = 6;
                        should_quit = true;
                        break;
                    }
                    let tray_shown = || rt.snapshot.iter().any(|&t| rt.windows.shown(t));
                    rt.reservations.set_overlays(fields.map(str::to_owned).collect());
                    let ok = rt.reservations.update(mode == "live-menu", false, &tray_shown);
                    rt.opacity.maintain();
                    for &bar in &rt.snapshot {
                        rt.windows.hide_again(bar);
                    }
                    if !ok {
                        rt.exit_code = 8;
                        should_quit = true;
                        break;
                    }
                    if rt
                        .snapshot
                        .iter()
                        .any(|&t| rt.windows.shown(t) && !TaskbarOpacity::is_transparent(t))
                    {
                        let mut hidden = false;
                        for _ in 0..3 {
                            if rt.lease.maintain() {
                                hidden = true;
                                break;
                            }
                            if parent_has_exited(rt.parent_handle)
                                || rt.snapshot.iter().any(|&t| !rt.windows.exists(t))
                            {
                                break;
                            }
                            thread::sleep(Duration::from_millis(60));
                        }
                        if !hidden {
                            rt.exit_code = 6;
                            should_quit = true;
                            break;
                        }
                    }
                }
            });
            if should_quit {
                unsafe { PostQuitMessage(0) };
            }
            return LRESULT(0);
        }
        WM_GUARD_EOF => {
            unsafe { PostQuitMessage(0) };
            return LRESULT(0);
        }
        WM_TIMER if wparam.0 == TIMER_POLL => {
            let mut should_quit = false;
            GUARD_STATE.with(|cell| {
                let Ok(mut borrow) = cell.try_borrow_mut() else { return };
                let Some(rt) = borrow.as_mut() else {
                    return;
                };
                if parent_has_exited(rt.parent_handle) {
                    rt.exit_code = 0;
                    should_quit = true;
                    return;
                }
                if rt.last_heartbeat.elapsed() > Duration::from_secs(6) {
                    rt.exit_code = 5;
                    should_quit = true;
                    return;
                }
                let tray_shown = || rt.snapshot.iter().any(|&t| rt.windows.shown(t));
                if TRAY_CHANGE_PENDING.replace(false) {
                    rt.reservations.on_tray_change();
                }
                rt.reservations.poll_timers(&tray_shown);
            });
            if should_quit {
                unsafe { PostQuitMessage(0) };
            }
            return LRESULT(0);
        }
        APPBAR_CALLBACK_MSG => {
            GUARD_STATE.with(|cell| {
                // Shell calls may synchronously dispatch messages while updating work areas.
                let Ok(mut slot) = cell.try_borrow_mut() else {
                    TRAY_CHANGE_PENDING.set(true);
                    return;
                };
                if let Some(rt) = slot.as_mut() {
                    rt.reservations.on_tray_change();
                }
            });
            return LRESULT(0);
        }
        _ => {
            GUARD_STATE.with(|cell| {
                // Match MenuReservations::on_broadcast's suppression during update.
                let Ok(mut slot) = cell.try_borrow_mut() else { return };
                if let Some(rt) = slot.as_mut() {
                    let tray_shown = || rt.snapshot.iter().any(|&t| rt.windows.shown(t));
                    rt.reservations.on_broadcast(msg, wparam.0, &tray_shown);
                }
            });
        }
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

pub fn run_guard(parent_pid_str: &str) -> i32 {
    let Ok(parent_pid) = parent_pid_str.parse::<u32>() else {
        return 2;
    };
    if parent_pid == 0 {
        return 2;
    }
    if std::env::var("IDOCK_TEST_GUARD").as_deref() == Ok("1") {
        clock::enable_timing();
    }

    let Ok(self_exe) = std::env::current_exe() else {
        return 2;
    };
    let Some(parent_exe) = process_image_path(parent_pid) else {
        return 2;
    };
    if !parent_exe.eq_ignore_ascii_case(&self_exe.to_string_lossy()) {
        return 2;
    }
    let Ok(parent_handle) = (unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            false,
            parent_pid,
        )
    }) else {
        return 2;
    };

    let (init_tx, init_rx) = mpsc::channel::<Option<String>>();
    let (line_tx, line_rx) = mpsc::channel::<String>();
    let (hwnd_tx, hwnd_rx) = mpsc::channel::<isize>();

    thread::spawn(move || {
        let stdin = std::io::stdin();
        let mut reader = BufReader::new(stdin.lock());
        let mut first = String::new();
        match reader.read_line(&mut first) {
            Ok(n) if n > 0 => {
                let _ = init_tx.send(Some(first.trim().to_string()));
            }
            _ => {
                let _ = init_tx.send(None);
                return;
            }
        }
        let Ok(hwnd_raw) = hwnd_rx.recv() else {
            return;
        };
        let target = HWND(hwnd_raw as *mut c_void);
        loop {
            let mut line = String::new();
            match reader.read_line(&mut line) {
                Ok(n) if n > 0 => {
                    if line_tx.send(line.trim().to_string()).is_err() {
                        break;
                    }
                    unsafe {
                        let _ = PostMessageW(Some(target), WM_GUARD_LINE, WPARAM(0), LPARAM(0));
                    }
                }
                _ => {
                    unsafe {
                        let _ = PostMessageW(Some(target), WM_GUARD_EOF, WPARAM(0), LPARAM(0));
                    }
                    break;
                }
            }
        }
    });

    let init = match init_rx.recv_timeout(Duration::from_secs(6)) {
        Ok(Some(line)) => line,
        _ => {
            unsafe {
                let _ = CloseHandle(parent_handle);
            }
            return 5;
        }
    };

    let windows = ExplorerTrays;
    let mut snapshot = windows.visible();
    for _ in 0..12 {
        let key = tray_key(&snapshot);
        if init == format!("{key}|menu") || init == format!("{key}|dock") {
            break;
        }
        thread::sleep(Duration::from_millis(40));
        snapshot = windows.visible();
    }
    let key = tray_key(&snapshot);
    let primaries: Vec<Tray> = snapshot.iter().copied().filter(|t| t.primary).collect();
    if parent_has_exited(parent_handle)
        || primaries.len() != 1
        || (init != format!("{key}|menu") && init != format!("{key}|dock"))
    {
        unsafe {
            let _ = CloseHandle(parent_handle);
        }
        return 3;
    }

    let menu = init == format!("{key}|menu");
    let lease = TaskbarLease::new(windows, snapshot.clone());
    let mut mode = NativeTaskbarMode::new(primaries[0]);
    let opacity = TaskbarOpacity::new(windows, &snapshot);

    // Create hidden listener window for broadcasts & timers.
    let hinst = unsafe { GetModuleHandleW(None).unwrap_or_default() };
    let cls = wide("iDockGuardListener");
    let title = wide("iDock work area");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(guard_listener_proc),
        hInstance: hinst.into(),
        lpszClassName: PCWSTR(cls.as_ptr()),
        ..Default::default()
    };
    unsafe {
        let _ = RegisterClassW(&wc);
    }
    let Ok(listener_hwnd) = (unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0),
            PCWSTR(cls.as_ptr()),
            PCWSTR(title.as_ptr()),
            WINDOW_STYLE(WS_POPUP.0),
            0,
            0,
            1,
            1,
            None,
            None,
            Some(hinst.into()),
            None,
        )
    }) else {
        unsafe {
            let _ = CloseHandle(parent_handle);
        }
        return 5;
    };

    let mut reservations = MenuReservations::new(listener_hwnd.0 as isize);

    let exit_code = (|| -> i32 {
        if !mode.apply() {
            return 7;
        }
        let mut hidden = false;
        for _ in 0..3 {
            if lease.maintain() {
                hidden = true;
                break;
            }
            if parent_has_exited(parent_handle) || snapshot.iter().any(|&t| !windows.exists(t)) {
                break;
            }
            thread::sleep(Duration::from_millis(60));
        }
        if !hidden {
            return 4;
        }
        opacity.maintain();

        let tray_shown = || snapshot.iter().any(|&t| windows.shown(t));
        if !reservations.update(menu, false, &tray_shown) {
            return 8;
        }
        opacity.maintain();
        for &bar in &snapshot {
            windows.hide_again(bar);
        }

        let explorer_pid = snapshot[0].process;
        GUARD_STATE.with(|cell| {
            *cell.borrow_mut() = Some(GuardRuntime {
                parent_handle,
                windows,
                snapshot: snapshot.clone(),
                lease,
                opacity,
                reservations,
                line_rx,
                last_heartbeat: Instant::now(),
                exit_code: 0,
            });
        });

        let _events = DesktopEvents::new(
            explorer_pid,
            || {},
            move |hwnd| {
                GUARD_STATE.with(|cell| {
                    let Ok(mut slot) = cell.try_borrow_mut() else {
                        TRAY_CHANGE_PENDING.set(true);
                        return;
                    };
                    if let Some(rt) = slot.as_mut() {
                        for &bar in &rt.snapshot {
                            if bar.handle == hwnd {
                                if !TaskbarOpacity::is_transparent(bar) {
                                    rt.opacity.maintain();
                                }
                                rt.windows.hide_again(bar);
                                rt.reservations.on_tray_change();
                            }
                        }
                    }
                });
            },
            None,
            None,
        );

        let _ = hwnd_tx.send(listener_hwnd.0 as isize);
        unsafe {
            let _ = SetTimer(Some(listener_hwnd), TIMER_POLL, 80, None);
        }
        let mut out = std::io::stdout().lock();
        if writeln!(out, "ready").is_err() || out.flush().is_err() {
            return 5;
        }
        drop(out);

        let mut msg = MSG::default();
        while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
            unsafe {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        unsafe {
            let _ = KillTimer(Some(listener_hwnd), TIMER_POLL);
        }
        GUARD_STATE.with(|cell| cell.borrow().as_ref().map(|r| r.exit_code).unwrap_or(0))
    })();

    // Guaranteed restoration in reverse order matching TaskbarGuard.cs finally block.
    GUARD_STATE.with(|cell| {
        let runtime = cell.borrow_mut().take();
        if let Some(mut rt) = runtime {
            let tray_shown = || rt.snapshot.iter().any(|&t| rt.windows.shown(t));
            rt.reservations.dispose(&tray_shown);
            rt.opacity.restore();
            for _ in 0..3 {
                if rt.lease.restore() {
                    break;
                }
                thread::sleep(Duration::from_millis(80));
            }
            // Restore native ABM_SETSTATE AFTER showing Shell_TrayWnd so Explorer immediately
            // docks the taskbar back into its visible resting rect `(0, 1032, 1920, 1080)`!
            mode.restore(false);
            let _ = rt.lease.restore();
        } else {
            let fallback_lease = TaskbarLease::new(windows, snapshot);
            for _ in 0..3 {
                if fallback_lease.restore() {
                    break;
                }
                thread::sleep(Duration::from_millis(80));
            }
            mode.restore(false);
        }
    });

    unsafe {
        let _ = DestroyWindow(listener_hwnd);
        let _ = CloseHandle(parent_handle);
    }
    clock::close_timing();
    exit_code
}
