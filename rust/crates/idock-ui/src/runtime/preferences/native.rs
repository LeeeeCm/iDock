use super::super::HOST;
use super::layout::Style;
use super::*;
use windows::Win32::Foundation::{LPARAM, LRESULT, RECT};
use windows::Win32::Graphics::Direct2D::{
    Common::D2D_SIZE_U, D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_TYPE_SOFTWARE,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT, ValidateRect,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, GetFocus};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows_core::{PCWSTR, Result};

const INVOKE: u32 = WM_APP + 63;
const FOCUS: u32 = WM_APP + 64;

pub(super) struct Control {
    hwnd: HWND,
    action: Action,
    style: Style,
    name: String,
    bounds: [i32; 4],
    enabled: bool,
    checked: bool,
}

impl Drop for Control {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

// Native children supply standard names, roles and checked states to UIA.
// The parent draws their pixels together, in the same device domain.
unsafe extern "system" fn control_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    parent: usize,
) -> LRESULT {
    unsafe {
        let owner = HWND(parent as *mut _);
        match msg {
            WM_NCHITTEST => return LRESULT(HTTRANSPARENT as isize),
            WM_PAINT => {
                let _ = ValidateRect(Some(hwnd), None);
                return LRESULT(0);
            }
            WM_ERASEBKGND | WM_PRINTCLIENT => return LRESULT(1),
            WM_SETFOCUS => {
                let _ = PostMessageW(Some(owner), FOCUS, WPARAM(hwnd.0 as usize), LPARAM(0));
            }
            BM_CLICK => {
                let _ = PostMessageW(Some(owner), INVOKE, WPARAM(hwnd.0 as usize), LPARAM(0));
                return LRESULT(0);
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, wp, lp)
    }
}

impl Window {
    pub(super) fn create(h: &HostState, index: usize) -> Option<Self> {
        let display = &h.monitors.get(index)?.display;
        let area = display.work;
        let scale = display.scale as f32;
        let width = display.px(900.).min(area.width());
        let height = display.px(680.).min(area.height());
        unsafe {
            let module = GetModuleHandleW(None).ok()?;
            let class = w!("iDockPreferencesWindow");
            let wc = WNDCLASSW {
                hInstance: module.into(),
                lpfnWndProc: Some(proc),
                lpszClassName: class,
                hCursor: LoadCursorW(None, IDC_ARROW).ok()?,
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                class,
                w!("iDock 偏好设置"),
                WS_OVERLAPPEDWINDOW,
                area.left + (area.width() - width) / 2,
                area.top + (area.height() - height) / 2,
                width,
                height,
                None,
                None,
                Some(module.into()),
                None,
            )
            .ok()?;
            let Some(edit) = picker_edit::create(hwnd) else {
                let _ = DestroyWindow(hwnd);
                return None;
            };
            #[cfg(not(test))]
            let _ = idock_glass::capture::exclude_window_from_capture(hwnd.0 as isize);
            Some(Self {
                hwnd,
                edit,
                scale,
                target: None,
                controls: Vec::new(),
                input: SearchInputState::new("搜索设置  Ctrl+F"),
                results: Vec::new(),
                selected: 0,
                page: 0,
                scroll: 0,
                menu: false,
                highlight: None,
                back: Vec::new(),
                forward: Vec::new(),
                focus: None,
                hover: None,
                pressed: None,
                dragging: None,
                undo: None,
                previous_look: None,
                view: Layout::default(),
            })
        }
    }

    pub(super) fn redraw(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    fn sync_controls(&mut self, h: &HostState) {
        let mut old = std::mem::take(&mut self.controls);
        let px = |v: f32| (v * self.scale).round() as i32;
        for e in &self.view.elements {
            let Some(action) = e.action else {
                continue;
            };
            let name = match action {
                Action::Set(i, _) => format!("{}：{}", ENTRIES[i].name, e.label),
                Action::Slider(i) => {
                    format!("{} {}", e.label, ENTRIES[i].kind.read(&h.prefs).unwrap())
                }
                _ => e.label.clone(),
            };
            let r = e.area;
            let bounds = [
                px(r.left),
                px(r.top),
                px(r.right - r.left),
                px(r.bottom - r.top),
            ];
            unsafe {
                let mut c = if let Some(idx) = old
                    .iter()
                    .position(|c| c.action == action && c.style == e.style)
                {
                    old.swap_remove(idx)
                } else {
                    let check = matches!(e.style, Style::Toggle | Style::Choice);
                    let class = if e.style == Style::Slider {
                        w!("msctls_trackbar32")
                    } else {
                        w!("BUTTON")
                    };
                    let extra = if check { BS_CHECKBOX as u32 } else { 0 };
                    let Ok(hwnd) = CreateWindowExW(
                        WS_EX_TRANSPARENT,
                        class,
                        w!(""),
                        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(extra),
                        0,
                        0,
                        1,
                        1,
                        Some(self.hwnd),
                        None,
                        None,
                        None,
                    ) else {
                        continue;
                    };
                    if !SetWindowSubclass(hwnd, Some(control_proc), 1, self.hwnd.0 as usize)
                        .as_bool()
                    {
                        let _ = DestroyWindow(hwnd);
                        continue;
                    }
                    Control {
                        hwnd,
                        action,
                        style: e.style,
                        name: String::new(),
                        bounds: [0; 4],
                        enabled: true,
                        checked: false,
                    }
                };
                if c.name != name {
                    let wide: Vec<_> = name.encode_utf16().chain([0]).collect();
                    let _ = SetWindowTextW(c.hwnd, PCWSTR(wide.as_ptr()));
                    c.name = name;
                    if let Action::Slider(i) = action
                        && let Kind::Slider(lo, hi, ..) = ENTRIES[i].kind
                    {
                        SendMessageW(
                            c.hwnd,
                            WM_USER + 6,
                            None,
                            Some(LPARAM(lo as isize | ((hi as isize) << 16))),
                        );
                        SendMessageW(
                            c.hwnd,
                            WM_USER + 5,
                            None,
                            Some(LPARAM(ENTRIES[i].kind.read(&h.prefs).unwrap() as isize)),
                        );
                    }
                }
                if c.bounds != bounds {
                    let _ = MoveWindow(c.hwnd, bounds[0], bounds[1], bounds[2], bounds[3], false);
                    c.bounds = bounds;
                }
                if c.enabled != e.enabled {
                    let _ = EnableWindow(c.hwnd, e.enabled);
                    c.enabled = e.enabled;
                }
                if c.checked != e.selected && matches!(e.style, Style::Toggle | Style::Choice) {
                    SendMessageW(c.hwnd, BM_SETCHECK, Some(WPARAM(e.selected as usize)), None);
                    c.checked = e.selected;
                }
                self.controls.push(c);
            }
        }
    }
    fn paint(&mut self, h: &HostState) -> Result<()> {
        let mut rc = RECT::default();
        unsafe {
            GetClientRect(self.hwnd, &mut rc)?;
        }
        if rc.right <= 0 || rc.bottom <= 0 {
            return Ok(());
        }
        let size = D2D_SIZE_U {
            width: rc.right as u32,
            height: rc.bottom as u32,
        };
        let width = rc.right as f32 / self.scale;
        let height = rc.bottom as f32 / self.scale;
        self.view = self.layout(h, width, height);
        self.sync_controls(h);
        let dpi = self.scale * 96.;
        unsafe {
            if self.target.is_none() {
                let props = D2D1_RENDER_TARGET_PROPERTIES {
                    r#type: if h.dev.hardware {
                        D2D1_RENDER_TARGET_TYPE_DEFAULT
                    } else {
                        D2D1_RENDER_TARGET_TYPE_SOFTWARE
                    },
                    dpiX: dpi,
                    dpiY: dpi,
                    ..Default::default()
                };
                self.target = Some(h.dev.d2d_factory.CreateHwndRenderTarget(
                    &props,
                    &D2D1_HWND_RENDER_TARGET_PROPERTIES {
                        hwnd: self.hwnd,
                        pixelSize: size,
                        ..Default::default()
                    },
                )?);
            }
            let rt = self.target.as_ref().unwrap();
            let old = rt.GetPixelSize();
            if old.width != size.width || old.height != size.height {
                rt.Resize(&size)?;
            }
            rt.SetDpi(dpi, dpi);
            rt.BeginDraw();
            let result = self.draw(h, rt, &self.view, height);
            rt.EndDraw(None, None)?;
            result
        }
    }

    fn message(&mut self, h: &mut HostState, msg: u32, wp: WPARAM, lp: LPARAM) -> bool {
        let hwnd = self.hwnd;
        match msg {
            WM_PAINT => unsafe {
                let mut ps = PAINTSTRUCT::default();
                let _ = BeginPaint(hwnd, &mut ps);
                let retry = self.target.is_some();
                let res = self.paint(h);
                let _ = EndPaint(hwnd, &ps);
                if res.is_err() {
                    self.target = None;
                    if retry {
                        self.redraw();
                    }
                }
                return true;
            },
            WM_SIZE => {
                if wp.0 == SIZE_MINIMIZED as usize {
                    self.target = None;
                    return true;
                }
                self.menu = false;
            }
            WM_DPICHANGED => unsafe {
                self.scale = (wp.0 & 65535) as f32 / 96.;
                let r = &*(lp.0 as *const RECT);
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            },
            WM_MOUSEWHEEL => {
                let up = (wp.0 >> 16) as i16 > 0;
                self.activate(h, if up { Action::Up } else { Action::Down });
            }
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP => {
                let (x, y) = super::super::lparam_xy(lp);
                let old = self.hover;
                self.mouse(h, msg, x as f32 / self.scale, y as f32 / self.scale);
                if msg == WM_MOUSEMOVE && old == self.hover && self.dragging.is_none() {
                    return true;
                }
            }
            WM_CAPTURECHANGED => {
                self.pressed = None;
                self.dragging = None;
            }
            WM_ACTIVATE => {
                self.input.focused = wp.0 & 0xffff != 0 && unsafe { GetFocus() } == self.edit;
                if !self.input.focused {
                    unsafe {
                        let _ = KillTimer(Some(hwnd), 1);
                    }
                }
            }
            WM_TIMER if wp.0 == 1 => {
                if !self.input.focused || !self.input.blink(clock::tick_ms()) {
                    return true;
                }
            }
            picker_edit::SYNC if lp.0 == self.edit.0 as isize => self.sync_input(wp.0 as u32),
            INVOKE | FOCUS | WM_COMMAND => {
                let raw = if msg == WM_COMMAND {
                    lp.0 as usize
                } else {
                    wp.0
                };
                if let Some(c) = self
                    .controls
                    .iter()
                    .find(|c| c.hwnd.0 as usize == raw && c.enabled)
                {
                    if msg == FOCUS {
                        self.focus = Some(c.action);
                    } else if msg != WM_COMMAND || wp.0 >> 16 == 0 {
                        self.activate(h, c.action);
                    }
                } else {
                    return false;
                }
            }
            WM_HSCROLL => {
                if let Some(c) = self
                    .controls
                    .iter()
                    .find(|c| c.hwnd.0 as isize == lp.0 && c.enabled)
                    && let Action::Slider(i) = c.action
                {
                    let value = unsafe { SendMessageW(c.hwnd, WM_USER, None, None) }.0;
                    self.adjust(h, i, value.max(0) as usize);
                }
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let down = |key| unsafe { GetKeyState(key) < 0 };
                if !self.key(
                    h,
                    wp.0,
                    down(17),
                    down(18) || msg == WM_SYSKEYDOWN,
                    down(16),
                ) {
                    return false;
                }
            }
            _ => return false,
        }
        self.redraw();
        true
    }
}

pub(crate) fn translate(msg: &MSG) -> bool {
    if !matches!(msg.message, WM_KEYDOWN | WM_SYSKEYDOWN) {
        return false;
    }
    let parent = HOST.with(|cell| {
        let host = cell.borrow();
        let win = host.as_ref()?.preferences.as_ref()?;
        if unsafe { GetAncestor(msg.hwnd, GA_ROOT) } != win.hwnd {
            return None;
        }
        if msg.hwnd == win.edit
            && (win.input.composing
                || !matches!(msg.wParam.0, 9 | 13 | 27 | 33 | 34 | 38 | 40)
                    && msg.message != WM_SYSKEYDOWN
                    && !(msg.wParam.0 == 70 && unsafe { GetKeyState(17) } < 0))
        {
            return None;
        }
        Some(win.hwnd)
    });
    if let Some(hwnd) = parent {
        unsafe {
            SendMessageW(hwnd, msg.message, Some(msg.wParam), Some(msg.lParam));
        }
        true
    } else {
        false
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_ERASEBKGND {
        return LRESULT(1);
    }
    if msg == WM_GETMINMAXINFO {
        unsafe {
            let scale = GetDpiForWindow(hwnd).max(96) as f32 / 96.;
            let info = &mut *(lp.0 as *mut MINMAXINFO);
            info.ptMinTrackSize.x = (380. * scale) as i32;
            info.ptMinTrackSize.y = (340. * scale) as i32;
        }
        return LRESULT(0);
    }
    let handled = HOST.with(|cell| {
        let Ok(mut borrow) = cell.try_borrow_mut() else {
            return false;
        };
        let Some(h) = borrow.as_mut() else {
            return false;
        };
        if h.preferences.as_ref().is_none_or(|p| p.hwnd != hwnd) {
            return false;
        }
        let mut win = h.preferences.take().unwrap();
        if msg == WM_CLOSE {
            drop(win);
            return true;
        }
        let handled = win.message(h, msg, wp, lp);
        h.preferences = Some(win);
        handled
    });
    if handled {
        LRESULT(0)
    } else {
        unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        self.controls.clear();
        self.target = None;
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}
