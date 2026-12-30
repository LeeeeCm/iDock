use idock_core::layout::PixelRect;
use std::ffi::c_void;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::System::Threading::GetCurrentThreadStackLimits;
use windows::Win32::UI::WindowsAndMessaging::{
    DeregisterShellHookWindow, RegisterShellHookWindow, RegisterWindowMessageW,
};
use windows_core::PCWSTR;

use crate::taskbar::wide;

pub const HSHELL_GETMINRECT: usize = 5;

#[repr(C)]
struct ShellHookInfo {
    hwnd: HWND,
    rc: RECT,
}

/// Registers `SHELLHOOK` (`HSHELL_GETMINRECT`) so native Windows minimize/restore animations
/// aim at the exact Dock icon rectangle, matching `WindowTarget.cs`.
pub struct ShellHook {
    hwnd: HWND,
    pub message: u32,
    registered: bool,
}

impl ShellHook {
    pub fn register(hwnd: isize) -> Self {
        let h = HWND(hwnd as *mut c_void);
        let msg_w = wide("SHELLHOOK");
        let message = unsafe { RegisterWindowMessageW(PCWSTR(msg_w.as_ptr())) };
        let registered = message != 0 && unsafe { RegisterShellHookWindow(h).as_bool() };
        Self {
            hwnd: h,
            message,
            registered,
        }
    }

    /// Safely handles `HSHELL_GETMINRECT` with stack-bounds verification & Win11 `POINTS` encoding.
    pub fn handle_get_min_rect(
        &self,
        wparam: usize,
        lparam: isize,
        resolve_rect: impl FnOnce(isize) -> Option<PixelRect>,
    ) -> Option<isize> {
        if !self.registered || wparam != HSHELL_GETMINRECT || lparam == 0 {
            return None;
        }
        let ptr = lparam as usize;
        let align = std::mem::align_of::<ShellHookInfo>();
        let size = std::mem::size_of::<ShellHookInfo>();
        let mut low = 0usize;
        let mut high = 0usize;
        unsafe { GetCurrentThreadStackLimits(&mut low, &mut high) };
        if ptr % align != 0 || ptr < low || ptr.saturating_add(size) > high {
            return None;
        }

        let info = unsafe { &mut *(ptr as *mut ShellHookInfo) };
        let target_hwnd = info.hwnd.0 as isize;
        let target_rect = resolve_rect(target_hwnd)?;
        let clamp_i16 = |v: i32| v.clamp(i16::MIN as i32, i16::MAX as i32);
        let l = clamp_i16(target_rect.left);
        let t = clamp_i16(target_rect.top);
        let r = clamp_i16(target_rect.right);
        let b = clamp_i16(target_rect.bottom);

        // Win11 passes two packed 16-bit POINTS when right==0 && bottom==0.
        if info.rc.right == 0 && info.rc.bottom == 0 {
            info.rc.left = ((l as u16) as u32 | (((t as u16) as u32) << 16)) as i32;
            info.rc.top = ((r as u16) as u32 | (((b as u16) as u32) << 16)) as i32;
        } else {
            info.rc = RECT {
                left: l,
                top: t,
                right: r,
                bottom: b,
            };
        }
        Some(1)
    }
}

impl Drop for ShellHook {
    fn drop(&mut self) {
        if self.registered {
            unsafe {
                let _ = DeregisterShellHookWindow(self.hwnd);
            }
            self.registered = false;
        }
    }
}
