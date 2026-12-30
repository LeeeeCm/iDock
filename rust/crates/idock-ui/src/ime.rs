use std::ffi::c_void;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::Input::Ime::{
    CFS_POINT, COMPOSITIONFORM, GCS_COMPSTR, GCS_CURSORPOS, GCS_RESULTSTR, ImmGetCompositionStringW,
    ImmGetContext, ImmReleaseContext, ImmSetCompositionWindow,
};

/// Single-line text editor state with full Windows IMM32 CJK composition support,
/// matching `SearchInput.cs` (blocks Enter confirmation while `composing == true`).
#[derive(Debug, Default, Clone)]
pub struct SearchInputState {
    pub text: String,
    pub caret: usize, // char index in `text`
    pub composition: String,
    pub composing: bool,
    pub focused: bool,
    pub caret_visible: bool,
    next_blink: i64,
    blink_ms: i64,
    pub placeholder: String,
}

impl SearchInputState {
    pub fn new(placeholder: impl Into<String>) -> Self {
        Self {
            placeholder: placeholder.into(),
            ..Default::default()
        }
    }

    pub fn focus_caret(&mut self, now: i64) {
        self.focused = true;
        self.caret_visible = true;
        let interval = unsafe { windows::Win32::UI::WindowsAndMessaging::GetCaretBlinkTime() };
        self.blink_ms = if interval == 0 { 530 } else { i64::from(interval) };
        self.next_blink = now + self.blink_ms;
    }

    pub fn blink(&mut self, now: i64) -> bool {
        if !self.focused || self.blink_ms == i64::from(u32::MAX) || now < self.next_blink {
            return false;
        }
        self.caret_visible = !self.caret_visible;
        self.next_blink = now + self.blink_ms;
        true
    }

    pub fn display_text(&self) -> String {
        if self.composition.is_empty() {
            return self.text.clone();
        }
        let byte_pos = self.caret_byte_index();
        let mut out = String::with_capacity(self.text.len() + self.composition.len());
        out.push_str(&self.text[..byte_pos]);
        out.push_str(&self.composition);
        out.push_str(&self.text[byte_pos..]);
        out
    }

    pub fn show_placeholder(&self) -> bool {
        self.text.is_empty() && !self.composing && self.composition.is_empty()
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.caret = 0;
        self.composition.clear();
        self.composing = false;
    }

    fn caret_byte_index(&self) -> usize {
        self.text
            .char_indices()
            .nth(self.caret)
            .map(|(i, _)| i)
            .unwrap_or(self.text.len())
    }

    pub fn insert_str(&mut self, s: &str) {
        let filtered: String = s.chars().filter(|&c| !c.is_control()).collect();
        if filtered.is_empty() {
            return;
        }
        let byte_pos = self.caret_byte_index();
        self.text.insert_str(byte_pos, &filtered);
        self.caret += filtered.chars().count();
    }

    pub fn on_char(&mut self, ch: char) -> bool {
        match ch {
            '\u{08}' => {
                // Backspace
                if self.caret > 0 {
                    let prev_idx = self.caret - 1;
                    let start = self
                        .text
                        .char_indices()
                        .nth(prev_idx)
                        .map(|(i, _)| i)
                        .unwrap_or(0);
                    let end = self.caret_byte_index();
                    self.text.replace_range(start..end, "");
                    self.caret = prev_idx;
                    return true;
                }
                false
            }
            c if !c.is_control() => {
                let mut buf = [0u8; 4];
                self.insert_str(c.encode_utf8(&mut buf));
                true
            }
            _ => false,
        }
    }

    pub fn on_key_nav(&mut self, vk: u16) -> bool {
        let len = self.text.chars().count();
        match vk {
            0x25 => {
                // VK_LEFT
                if self.caret > 0 {
                    self.caret -= 1;
                    return true;
                }
                false
            }
            0x27 => {
                // VK_RIGHT
                if self.caret < len {
                    self.caret += 1;
                    return true;
                }
                false
            }
            0x24 => {
                // VK_HOME
                self.caret = 0;
                true
            }
            0x23 => {
                // VK_END
                self.caret = len;
                true
            }
            0x2E => {
                // VK_DELETE
                if self.caret < len {
                    let start = self.caret_byte_index();
                    let end = self
                        .text
                        .char_indices()
                        .nth(self.caret + 1)
                        .map(|(i, _)| i)
                        .unwrap_or(self.text.len());
                    self.text.replace_range(start..end, "");
                    return true;
                }
                false
            }
            _ => false,
        }
    }

    pub fn on_ime_start(&mut self) {
        self.composing = true;
    }

    pub fn on_ime_end(&mut self) {
        self.composing = false;
        self.composition.clear();
    }

    /// Reads `GCS_COMPSTR` and `GCS_RESULTSTR` from `WM_IME_COMPOSITION`.
    /// Returns `true` if committed text changed.
    pub fn on_ime_composition(&mut self, hwnd: isize, lparam: isize) -> bool {
        let h = HWND(hwnd as *mut c_void);
        let himc = unsafe { ImmGetContext(h) };
        if himc.is_invalid() {
            return false;
        }
        let mut changed = false;
        let flags = lparam as u32;
        if (flags & GCS_RESULTSTR.0) != 0 {
            if let Some(committed) = read_ime_string(himc, GCS_RESULTSTR) {
                self.composition.clear();
                self.insert_str(&committed);
                changed = true;
            }
        }
        if (flags & GCS_COMPSTR.0) != 0 {
            let comp = read_ime_string(himc, GCS_COMPSTR).unwrap_or_default();
            self.composing = !comp.is_empty();
            self.composition = comp;
        }
        let _ = GCS_CURSORPOS;
        unsafe {
            let _ = ImmReleaseContext(h, himc);
        }
        changed
    }

    /// Anchors the Windows IME candidate popup immediately below the caret position (in physical px).
    pub fn anchor_ime_window(&self, hwnd: isize, x_px: i32, y_px: i32) {
        let h = HWND(hwnd as *mut c_void);
        let himc = unsafe { ImmGetContext(h) };
        if himc.is_invalid() {
            return;
        }
        let form = COMPOSITIONFORM {
            dwStyle: CFS_POINT,
            ptCurrentPos: POINT { x: x_px, y: y_px },
            rcArea: Default::default(),
        };
        unsafe {
            let _ = ImmSetCompositionWindow(himc, &form);
            let _ = ImmReleaseContext(h, himc);
        }
    }
}

fn read_ime_string(
    himc: windows::Win32::UI::Input::Ime::HIMC,
    flag: windows::Win32::UI::Input::Ime::IME_COMPOSITION_STRING,
) -> Option<String> {
    let bytes = unsafe { ImmGetCompositionStringW(himc, flag, None, 0) };
    if bytes <= 0 {
        return Some(String::new());
    }
    let mut buf = vec![0u16; (bytes as usize) / 2];
    let read = unsafe {
        ImmGetCompositionStringW(himc, flag, Some(buf.as_mut_ptr().cast()), bytes as u32)
    };
    if read <= 0 {
        return None;
    }
    Some(String::from_utf16_lossy(&buf[..(read as usize) / 2]))
}

#[test]
fn search_caret_restarts_and_stops_when_unfocused() {
    let mut input = SearchInputState::new("搜索");
    input.focus_caret(10);
    input.blink_ms = 500;
    input.next_blink = 510;
    assert!(input.show_placeholder() && input.caret_visible);
    assert!(!input.blink(509));
    assert!(input.blink(510) && !input.caret_visible);
    input.insert_str("文件");
    input.focus_caret(590);
    assert!(input.caret_visible);
    input.focused = false;
    assert!(!input.blink(10000));
}
