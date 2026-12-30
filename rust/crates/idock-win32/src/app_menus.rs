use std::ffi::c_void;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows::Win32::UI::WindowsAndMessaging::{
    GetMenu, GetMenuItemCount, GetMenuItemInfoW, HMENU, MENUITEMINFOW, MFS_CHECKED,
    MFS_DISABLED, MFS_GRAYED, MFT_BITMAP, MFT_OWNERDRAW, MFT_SEPARATOR, MIIM_FTYPE, MIIM_ID,
    MIIM_STATE, MIIM_STRING, MIIM_SUBMENU, PostMessageW, WM_COMMAND,
};

use crate::windows_api::{WindowRef, activate_window, foreground_handle, same_window, window_identity};

#[derive(Debug, Clone)]
pub struct AppMenuItem {
    pub label: String,
    pub command_id: u32,
    pub enabled: bool,
    pub checked: bool,
    pub separator: bool,
    pub children: Vec<AppMenuItem>,
}

/// Safe read-only Win32 menu mirror matching `AppMenus.cs`.
/// Never sends `WM_INITMENUPOPUP`; skips owner-drawn/bitmap items and caps at 96 items/level, depth 6.
pub fn read_window_menu(hwnd: isize) -> Vec<AppMenuItem> {
    if hwnd == 0 {
        return Vec::new();
    }
    let hmenu = unsafe { GetMenu(HWND(hwnd as *mut c_void)) };
    if hmenu.is_invalid() {
        return Vec::new();
    }
    read_hmenu(hmenu, 0, 10)
}

pub fn read_hmenu(hmenu: HMENU, depth: usize, max_items: usize) -> Vec<AppMenuItem> {
    if hmenu.is_invalid() || depth >= 6 {
        return Vec::new();
    }
    let count = unsafe { GetMenuItemCount(Some(hmenu)) };
    if count <= 0 {
        return Vec::new();
    }
    let limit = (count as usize).min(max_items.min(96));
    let mut out = Vec::with_capacity(limit);

    for pos in 0..limit as u32 {
        let mut text_buf = [0u16; 512];
        let mut info = MENUITEMINFOW {
            cbSize: std::mem::size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_STATE | MIIM_ID | MIIM_SUBMENU | MIIM_FTYPE | MIIM_STRING,
            dwTypeData: windows_core::PWSTR(text_buf.as_mut_ptr()),
            cch: (text_buf.len() - 1) as u32,
            ..Default::default()
        };
        if unsafe { GetMenuItemInfoW(hmenu, pos, true, &mut info) }.is_err() {
            continue;
        }
        if (info.fType.0 & (MFT_OWNERDRAW.0 | MFT_BITMAP.0)) != 0 {
            continue;
        }
        if (info.fType.0 & MFT_SEPARATOR.0) != 0 {
            out.push(AppMenuItem {
                label: String::new(),
                command_id: 0,
                enabled: false,
                checked: false,
                separator: true,
                children: Vec::new(),
            });
            continue;
        }
        if info.cch == 0 || info.cch >= 511 {
            continue;
        }
        let raw = String::from_utf16_lossy(&text_buf[..info.cch as usize]);
        let clean = strip_mnemonics(&raw);
        let children = if !info.hSubMenu.is_invalid() {
            read_hmenu(info.hSubMenu, depth + 1, 96)
        } else {
            Vec::new()
        };
        let disabled = (info.fState.0 & (MFS_DISABLED.0 | MFS_GRAYED.0)) != 0;
        let checked = (info.fState.0 & MFS_CHECKED.0) != 0;
        out.push(AppMenuItem {
            label: clean,
            command_id: info.wID,
            enabled: !disabled,
            checked,
            separator: false,
            children,
        });
    }
    out
}

fn strip_mnemonics(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '&' {
            if let Some(&next) = chars.peek() {
                if next == '&' {
                    out.push('&');
                    chars.next();
                }
                continue;
            }
        }
        out.push(c);
    }
    out.trim().to_string()
}

pub fn invoke_menu_command(window: &WindowRef, command_id: u32) -> bool {
    if command_id == 0 || !same_window(window, window_identity(window.handle).as_ref()) {
        return false;
    }
    let hwnd = HWND(window.handle as *mut c_void);
    if !unsafe { IsWindowEnabled(hwnd).as_bool() } {
        return false;
    }
    let _ = activate_window(window);
    if foreground_handle() != window.handle
        || !same_window(window, window_identity(window.handle).as_ref())
    {
        return false;
    }
    unsafe { PostMessageW(Some(hwnd), WM_COMMAND, WPARAM(command_id as usize), LPARAM(0)).is_ok() }
}
