use std::cell::RefCell;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};

const WINEVENT_OUTOFCONTEXT: u32 = 0x0002;

struct HookHandlers {
    tray_pid: u32,
    on_refresh: Box<dyn FnMut()>,
    on_shown: Box<dyn FnMut(isize)>,
    on_resize: Option<Box<dyn FnMut()>>,
    on_move: Option<Box<dyn FnMut()>>,
}

thread_local! {
    static HANDLER: RefCell<Option<HookHandlers>> = const { RefCell::new(None) };
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    kind: u32,
    hwnd: HWND,
    obj: i32,
    child: i32,
    _thread: u32,
    _time: u32,
) {
    HANDLER.with(|cell| {
        let Ok(mut slot) = cell.try_borrow_mut() else {
            return;
        };
        let Some(h) = slot.as_mut() else {
            return;
        };
        if h.tray_pid != 0 {
            if !hwnd.is_invalid() && child == 0 {
                (h.on_shown)(hwnd.0 as isize);
            }
            return;
        }
        if hwnd.is_invalid() || obj != 0 || child != 0 {
            return;
        }
        match kind {
            0x000A | 0x000B => {
                if let Some(ref mut cb) = h.on_move {
                    cb();
                }
            }
            0x800B => {
                if let Some(ref mut cb) = h.on_resize {
                    cb();
                }
            }
            _ => {
                if kind == 0x8002 {
                    (h.on_shown)(hwnd.0 as isize);
                }
                (h.on_refresh)();
            }
        }
    });
}

/// Out-of-context WinEvent subscriber running on the owning thread's message loop.
pub struct DesktopEvents {
    hooks: Vec<HWINEVENTHOOK>,
}

impl DesktopEvents {
    pub fn new(
        tray_pid: u32,
        on_refresh: impl FnMut() + 'static,
        on_shown: impl FnMut(isize) + 'static,
        on_resize: Option<Box<dyn FnMut()>>,
        on_move: Option<Box<dyn FnMut()>>,
    ) -> Self {
        HANDLER.with(|cell| {
            *cell.borrow_mut() = Some(HookHandlers {
                tray_pid,
                on_refresh: Box::new(on_refresh),
                on_shown: Box::new(on_shown),
                on_resize,
                on_move,
            });
        });

        let ranges: &[(u32, u32)] = if tray_pid == 0 {
            &[
                (0x0003, 0x0003),
                (0x000A, 0x000B),
                (0x0016, 0x0017),
                (0x8001, 0x8003),
                (0x800B, 0x800B),
            ]
        } else {
            &[(0x8002, 0x8002), (0x800A, 0x800B)]
        };

        let mut hooks = Vec::with_capacity(ranges.len());
        for &(first, last) in ranges {
            let hook = unsafe {
                SetWinEventHook(
                    first,
                    last,
                    None,
                    Some(win_event_proc),
                    tray_pid,
                    0,
                    WINEVENT_OUTOFCONTEXT,
                )
            };
            if !hook.is_invalid() {
                hooks.push(hook);
            }
        }
        Self { hooks }
    }
}

impl Drop for DesktopEvents {
    fn drop(&mut self) {
        for hook in self.hooks.drain(..) {
            unsafe {
                let _ = UnhookWinEvent(hook);
            }
        }
        HANDLER.with(|cell| {
            *cell.borrow_mut() = None;
        });
    }
}
