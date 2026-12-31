use idock_core::layout::PixelRect;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_DOWN, VK_ESCAPE, VK_LCONTROL, VK_LEFT, VK_LMENU, VK_LSHIFT,
    VK_LWIN, VK_MENU, VK_RCONTROL, VK_RETURN, VK_RIGHT, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT,
    VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetCursorPos, GetMessageW, HHOOK, KBDLLHOOKSTRUCT, MSG,
    PM_NOREMOVE, PeekMessageW, PostMessageW, PostThreadMessageW, SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx,
    WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

use crate::shell_commands;

pub const SWITCH_APPS: u8 = 1;
pub const SWITCH_OVERVIEW: u8 = 2;
pub const SWITCH_VIEWING: u8 = 4;
pub const SWITCH_START: u8 = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputHookEvent {
    PointerDown(i32, i32),
    ToggleStart,
    ToggleSearch,
    SwitchNext,
    SwitchPrev,
    SwitchLeft,
    SwitchRight,
    SwitchUp,
    SwitchDown,
    SwitchCommit,
    SwitchCancel,
    ToggleOverview,
}

struct SharedHookState {
    stopping: std::sync::atomic::AtomicBool,
    watch_panels: std::sync::atomic::AtomicBool,
    bindings: AtomicU8,
    pass_through: Mutex<Vec<PixelRect>>,
    tx: mpsc::Sender<InputHookEvent>,
    notify: Option<(isize, u32)>,
}

impl SharedHookState {
    fn emit(&self, ev: InputHookEvent) {
        let _ = self.tx.send(ev);
        if let Some((hwnd, msg)) = self.notify {
            unsafe {
                let _ = PostMessageW(Some(HWND(hwnd as *mut c_void)), msg, WPARAM(0), LPARAM(0));
            }
        }
    }
}

/// Dedicated low-level keyboard hook thread (`WH_KEYBOARD_LL`) matching `StartKey.cs` + `SwitchGesture.cs`.
/// Tracks Alt/Win/Ctrl/Shift states directly inside the hook (plus `LLKHF_ALTDOWN = 0x20`) and
/// wakes the UI thread immediately via `PostMessageW` so Alt+Tab & Win+Tab intercept with <1ms latency.
pub struct InputHookService {
    shared: Arc<SharedHookState>,
    rx: mpsc::Receiver<InputHookEvent>,
    thread_id: Arc<AtomicU32>,
    worker: Option<JoinHandle<()>>,
}

impl InputHookService {
    pub fn start() -> Self {
        Self::start_with_notify(None)
    }

    pub fn start_with_notify(notify: Option<(isize, u32)>) -> Self {
        let (tx, rx) = mpsc::channel();
        let shared = Arc::new(SharedHookState {
            stopping: Default::default(),
            watch_panels: Default::default(),
            bindings: AtomicU8::new(0),
            pass_through: Mutex::new(Vec::new()),
            tx,
            notify,
        });
        let thread_id = Arc::new(AtomicU32::new(0));
        let s = Arc::clone(&shared);
        let tid = Arc::clone(&thread_id);
        let worker = thread::Builder::new()
            .name("iDock InputHook".into())
            .spawn(move || run_hook_thread(s, tid))
            .ok();
        Self {
            shared,
            rx,
            thread_id,
            worker,
        }
    }

    pub fn set_bindings(&self, mask: u8) {
        self.shared.bindings.store(mask, Ordering::SeqCst);
    }

    pub fn set_pass_through(&self, rects: Vec<PixelRect>) {
        *self.shared.pass_through.lock().unwrap() = rects;
    }

    pub fn watch_panels(&self, active: bool) {
        self.shared.watch_panels.store(active, Ordering::Relaxed);
    }

    pub fn try_recv(&self) -> Option<InputHookEvent> {
        self.rx.try_recv().ok()
    }
}

impl Drop for InputHookService {
    fn drop(&mut self) {
        self.shared.stopping.store(true, Ordering::SeqCst);
        let tid = self.thread_id.load(Ordering::SeqCst);
        if tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}

#[test]
fn immediate_hook_shutdown_does_not_wait_for_input() {
    let (done, finished) = mpsc::channel();
    let worker = thread::spawn(move || {
        drop(InputHookService::start());
        done.send(()).unwrap();
    });
    finished.recv_timeout(std::time::Duration::from_secs(3))
        .expect("hook thread missed shutdown during startup");
    worker.join().unwrap();
}

struct LocalHookMachine {
    shared: Arc<SharedHookState>,
    win_down: Option<u16>,
    win_dirty: bool,
    alt_down_phys: bool,
    shift_down_phys: bool,
    ctrl_down_phys: bool,
    alt_tab_active: bool,
    captured: [bool; 256],
}

thread_local! {
    static MACHINE: std::cell::RefCell<Option<LocalHookMachine>> = const { std::cell::RefCell::new(None) };
}

fn run_hook_thread(shared: Arc<SharedHookState>, tid_out: Arc<AtomicU32>) {
    let tid = unsafe { windows::Win32::System::Threading::GetCurrentThreadId() };
    // Publish the ID only after PostThreadMessage can reach this thread.
    let mut msg = MSG::default();
    unsafe { let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE); }
    tid_out.store(tid, Ordering::SeqCst);
    if shared.stopping.load(Ordering::SeqCst) {
        return;
    }

    MACHINE.with(|m| {
        *m.borrow_mut() = Some(LocalHookMachine {
            shared: Arc::clone(&shared),
            win_down: None,
            win_dirty: false,
            alt_down_phys: false,
            shift_down_phys: false,
            ctrl_down_phys: false,
            alt_tab_active: false,
            captured: [false; 256],
        });
    });

    let hmod = unsafe { GetModuleHandleW(None).ok() };
    let hook: HHOOK = unsafe {
        SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard_proc), hmod.map(Into::into), 0)
            .unwrap_or_default()
    };
    let pointer = unsafe {
        use windows::Win32::UI::WindowsAndMessaging::WH_MOUSE_LL;
        SetWindowsHookExW(WH_MOUSE_LL, Some(panel_pointer), hmod.map(Into::into), 0).unwrap_or_default()
    };
    if !hook.is_invalid() || !pointer.is_invalid() {
        while !shared.stopping.load(Ordering::SeqCst)
            && unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0
        {
            unsafe {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        unsafe {
            if !hook.is_invalid() { let _ = UnhookWindowsHookEx(hook); }
            if !pointer.is_invalid() { let _ = UnhookWindowsHookEx(pointer); }
        }
    }
    MACHINE.with(|m| *m.borrow_mut() = None);
    tid_out.store(0, Ordering::SeqCst);
}

// Only forward button presses while a panel is open. Never consume the target's click.
unsafe extern "system" fn panel_pointer(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    use windows::Win32::UI::WindowsAndMessaging::{MSLLHOOKSTRUCT, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_RBUTTONDOWN};
    if code >= 0 && matches!(wp.0 as u32, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN) {
        MACHINE.with(|cell| {
            if let Ok(machine) = cell.try_borrow()
                && let Some(m) = machine.as_ref()
                && m.shared.watch_panels.load(Ordering::Relaxed)
            {
                let pt = unsafe { (*(lp.0 as *const MSLLHOOKSTRUCT)).pt };
                m.shared.emit(InputHookEvent::PointerDown(pt.x, pt.y));
            }
        });
    }
    unsafe { CallNextHookEx(None, code, wp, lp) }
}

fn cursor_in_passthrough(shared: &SharedHookState) -> bool {
    let mut pt = POINT::default();
    if unsafe { GetCursorPos(&mut pt) }.is_err() {
        return false;
    }
    let guard = shared.pass_through.lock().unwrap();
    guard.iter().any(|r| r.contains(pt.x, pt.y))
}

unsafe extern "system" fn ll_keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code < 0 {
        return unsafe { CallNextHookEx(None, code, wparam, lparam) };
    }
    let kb = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
    let vk = kb.vkCode as u16;
    // Ignore our own injected 0xE8 modifier-mask keystrokes
    if vk == 0xE8 && (kb.flags.0 & 0x10) != 0 {
        return unsafe { CallNextHookEx(None, code, wparam, lparam) };
    }

    let msg = wparam.0 as u32;
    let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
    let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
    let ll_alt_flag = (kb.flags.0 & 0x20) != 0; // LLKHF_ALTDOWN
    let mut swallow = false;
    let mut mask_modifier = false;

    MACHINE.with(|cell| {
        // A nested system callback must never unwind across the Win32 ABI.
        let Ok(mut borrow) = cell.try_borrow_mut() else { return };
        let Some(m) = borrow.as_mut() else {
            return;
        };

        // Track physical modifiers directly inside WH_KEYBOARD_LL (zero GetAsyncKeyState lag!)
        if vk == VK_MENU.0 || vk == VK_LMENU.0 || vk == VK_RMENU.0 {
            m.alt_down_phys = is_down;
        } else if vk == VK_SHIFT.0 || vk == VK_LSHIFT.0 || vk == VK_RSHIFT.0 {
            m.shift_down_phys = is_down;
        } else if vk == VK_CONTROL.0 || vk == VK_LCONTROL.0 || vk == VK_RCONTROL.0 {
            m.ctrl_down_phys = is_down;
        }

        let bindings = m.shared.bindings.load(Ordering::SeqCst);
        let alt_down = m.alt_down_phys
            || ll_alt_flag
            || unsafe { GetAsyncKeyState(VK_MENU.0 as i32) < 0 };
        let ctrl_down = m.ctrl_down_phys || unsafe { GetAsyncKeyState(VK_CONTROL.0 as i32) < 0 };
        let shift_down = m.shift_down_phys || unsafe { GetAsyncKeyState(VK_SHIFT.0 as i32) < 0 };
        let win_held = m.win_down.is_some()
            || unsafe {
                GetAsyncKeyState(VK_LWIN.0 as i32) < 0 || GetAsyncKeyState(VK_RWIN.0 as i32) < 0
            };
        let viewing = (bindings & SWITCH_VIEWING) != 0;

        // Pair key-up swallow for previously captured keys
        if is_up && (vk as usize) < 256 && m.captured[vk as usize] {
            m.captured[vk as usize] = false;
            swallow = true;
            return;
        }

        // Alt release commits active Alt+Tab session
        if is_up && m.alt_tab_active && (vk == VK_MENU.0 || vk == VK_LMENU.0 || vk == VK_RMENU.0) {
            m.alt_tab_active = false;
            m.shared.emit(InputHookEvent::SwitchCommit);
            return;
        }

        // Track Win key (single Win tap -> ToggleStart only when SWITCH_START is enabled)
        if vk == VK_LWIN.0 || vk == VK_RWIN.0 {
            if is_down {
                if m.win_down.is_none() {
                    m.win_down = Some(vk);
                    m.win_dirty = alt_down || ctrl_down || shift_down;
                }
            } else if is_up && m.win_down == Some(vk) {
                let clean = !m.win_dirty && !cursor_in_passthrough(&m.shared);
                m.win_down = None;
                m.win_dirty = false;
                if clean && (bindings & SWITCH_START) != 0 {
                    // SendInput can synchronously re-enter this hook for the injected Win-up.
                    let shared = Arc::clone(&m.shared);
                    drop(borrow);
                    if shell_commands::release_start_key(vk) {
                        shared.emit(InputHookEvent::ToggleStart);
                        swallow = true;
                    }
                }
            }
            return;
        } else if is_down && m.win_down.is_some() {
            m.win_dirty = true;
        }

        if is_down && vk == 0x53 && win_held && !alt_down && !ctrl_down && !shift_down
            && (bindings & SWITCH_START) != 0 && !cursor_in_passthrough(&m.shared)
        {
            if !m.captured[vk as usize] {
                m.win_dirty = true;
                mask_modifier = true;
                m.captured[vk as usize] = true;
                m.shared.emit(InputHookEvent::ToggleSearch);
            }
            swallow = true;
            return;
        }

        // Win + Tab -> macOS Mission Control Overview (swallows Windows Task View cleanly!)
        if is_down && vk == VK_TAB.0 && win_held && !alt_down && !ctrl_down && !shift_down {
            if (bindings & SWITCH_OVERVIEW) != 0 && !cursor_in_passthrough(&m.shared) {
                if !m.captured[vk as usize] {
                    m.win_dirty = true;
                    mask_modifier = true;
                    m.captured[vk as usize] = true;
                    m.shared.emit(InputHookEvent::ToggleOverview);
                }
                swallow = true;
                return;
            }
        }

        // Alt + Tab (or Alt+Shift+Tab) -> macOS App Switcher HUD (swallows Windows Alt+Tab cleanly!)
        if is_down && vk == VK_TAB.0 && alt_down && !ctrl_down && !win_held {
            if (bindings & SWITCH_APPS) != 0 && !cursor_in_passthrough(&m.shared) {
                mask_modifier = true;
                m.alt_tab_active = true;
                m.captured[vk as usize] = true;
                let ev = if shift_down {
                    InputHookEvent::SwitchPrev
                } else {
                    InputHookEvent::SwitchNext
                };
                m.shared.emit(ev);
                swallow = true;
                return;
            }
        }

        // Active Alt+Tab or Mission Control Overview keyboard navigation
        if is_down && !ctrl_down && !win_held && (m.alt_tab_active || viewing) {
            let ev = match vk {
                v if v == VK_ESCAPE.0 => {
                    m.alt_tab_active = false;
                    Some(InputHookEvent::SwitchCancel)
                }
                v if v == VK_RETURN.0 => {
                    m.alt_tab_active = false;
                    Some(InputHookEvent::SwitchCommit)
                }
                v if v == VK_LEFT.0 => Some(InputHookEvent::SwitchLeft),
                v if v == VK_RIGHT.0 => Some(InputHookEvent::SwitchRight),
                v if v == VK_UP.0 => Some(InputHookEvent::SwitchUp),
                v if v == VK_DOWN.0 => Some(InputHookEvent::SwitchDown),
                v if v == VK_TAB.0 && viewing => Some(if shift_down {
                    InputHookEvent::SwitchLeft
                } else {
                    InputHookEvent::SwitchRight
                }),
                _ => None,
            };
            if let Some(ev) = ev {
                if (vk as usize) < 256 {
                    m.captured[vk as usize] = true;
                }
                m.shared.emit(ev);
                swallow = true;
                return;
            }
            if m.alt_tab_active
                && !matches!(
                    vk,
                    v if v == VK_SHIFT.0
                        || v == VK_LSHIFT.0
                        || v == VK_RSHIFT.0
                        || v == VK_MENU.0
                        || v == VK_LMENU.0
                        || v == VK_RMENU.0
                        || v == 0xE8
                )
            {
                m.alt_tab_active = false;
                m.shared.emit(InputHookEvent::SwitchCancel);
            }
        }
    });

    // As with Win-up, inject only after releasing the hook state.
    if mask_modifier {
        let _ = shell_commands::mask_modifier();
    }
    if swallow {
        LRESULT(1)
    } else {
        unsafe { CallNextHookEx(None, code, wparam, lparam) }
    }
}
