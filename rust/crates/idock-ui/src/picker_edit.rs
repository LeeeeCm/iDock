//! Native single-line input for the DirectComposition picker. Windows owns text,
//! selection, paste and IME. The glass surface paints the resulting string.
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, SetFocus, VK_CONTROL};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::w;

pub const SYNC: u32 = WM_APP + 19;
const EM_GETSEL: u32 = 0xb0;
const EM_SETLIMITTEXT: u32 = 0xc5;

pub fn create(parent: HWND) -> Option<HWND> {
    unsafe {
        let edit = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("EDIT"),
            w!(""),
            WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
            0,
            0,
            1,
            1,
            Some(parent),
            None,
            None,
            None,
        )
        .ok()?;
        if !SetWindowSubclass(edit, Some(input_proc), 1, parent.0 as usize).as_bool() {
            let _ = DestroyWindow(edit);
            return None;
        }
        SendMessageW(edit, EM_SETLIMITTEXT, Some(WPARAM(512)), None);
        Some(edit)
    }
}

pub fn focus(edit: HWND, x: i32, y: i32, clear: bool) {
    unsafe {
        if clear {
            let _ = SetWindowTextW(edit, w!(""));
        }
        let _ = SetWindowPos(edit, None, x, y, 1, 1, SWP_NOZORDER | SWP_NOACTIVATE);
        let _ = SetFocus(Some(edit));
    }
}

pub fn place_caret(edit: HWND, utf16: usize) {
    unsafe {
        SendMessageW(edit, 0xb1 /* EM_SETSEL */, Some(WPARAM(utf16)), Some(LPARAM(utf16 as isize)));
    }
}

pub fn read(edit: HWND) -> (String, usize) {
    unsafe {
        let mut buf = [0u16; 513];
        let len = GetWindowTextW(edit, &mut buf).max(0) as usize;
        let end = SendMessageW(edit, EM_GETSEL, None, None).0 as usize >> 16;
        let caret = String::from_utf16_lossy(&buf[..end.min(len)])
            .chars()
            .count();
        (String::from_utf16_lossy(&buf[..len]), caret)
    }
}

unsafe extern "system" fn input_proc(
    edit: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    parent: usize,
) -> LRESULT {
    let parent = HWND(parent as *mut _);
    unsafe {
        if msg == WM_KEYDOWN {
            let vk = wp.0;
            let nav = matches!(vk, 13 | 27 | 33 | 34 | 38 | 40)
                || (vk == 9 && GetKeyState(VK_CONTROL.0 as i32) < 0)
                || (matches!(vk, 37 | 39) && GetWindowTextLengthW(edit) == 0);
            if nav {
                return SendMessageW(parent, msg, Some(wp), Some(lp));
            }
        }
        if msg == WM_CHAR && matches!(wp.0, 9 | 13 | 27) {
            return LRESULT(0);
        }
        let result = DefSubclassProc(edit, msg, wp, lp);
        if matches!(
            msg,
            WM_CHAR
                | WM_KEYDOWN
                | WM_PASTE
                | WM_CUT
                | WM_CLEAR
                | WM_UNDO
                | WM_IME_COMPOSITION
                | WM_IME_ENDCOMPOSITION
                | WM_IME_STARTCOMPOSITION
                | WM_SETTEXT
        ) {
            SendMessageW(
                parent,
                SYNC,
                Some(WPARAM(msg as usize)),
                Some(LPARAM(edit.0 as isize)),
            );
        }
        result
    }
}

#[cfg(test)]
#[test]
fn native_picker_accepts_text_and_backspace() {
    unsafe {
        let parent = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("STATIC"),
            w!(""),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let edit = create(parent).unwrap();
        for c in "A\u{684c}B".encode_utf16().chain([8]) {
            SendMessageW(edit, WM_CHAR, Some(WPARAM(c as usize)), None);
        }
        assert_eq!(read(edit), ("A\u{684c}".into(), 2));
        DestroyWindow(parent).unwrap();
    }
}
