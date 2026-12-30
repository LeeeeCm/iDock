use idock_core::layout::{DisplayGeom, PixelRect};
use std::ffi::c_void;
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
    MONITOR_DEFAULTTONULL, MonitorFromRect,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongW, GetWindowRect, HWND_TOP, HWND_TOPMOST, SET_WINDOW_POS_FLAGS,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SetWindowLongW,
    SetWindowPos, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT,
};
use windows_core::BOOL;

use crate::clock;
use crate::taskbar::Tray;

#[derive(Debug, Clone, PartialEq)]
pub struct Display {
    pub handle: isize,
    pub device: String,
    pub bounds: PixelRect,
    pub work: PixelRect,
    pub primary: bool,
    pub scale: f64,
}

impl Display {
    pub fn geom(&self) -> DisplayGeom {
        DisplayGeom {
            bounds: self.bounds,
            work: self.work,
            primary: self.primary,
            scale: self.scale,
        }
    }

    pub fn px(&self, dip: f64) -> i32 {
        (dip * self.scale).round() as i32
    }

    pub fn menu_height(&self) -> i32 {
        self.px(31.0)
    }

    pub fn all() -> Vec<Self> {
        let mut list: Vec<Display> = Vec::new();
        unsafe extern "system" fn callback(
            monitor: HMONITOR,
            _dc: HDC,
            _clip: *mut RECT,
            data: LPARAM,
        ) -> BOOL {
            let list = unsafe { &mut *(data.0 as *mut Vec<Display>) };
            let mut info = MONITORINFOEXW::default();
            info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
            if unsafe { GetMonitorInfoW(monitor, (&mut info as *mut MONITORINFOEXW).cast()) }.as_bool() {
                let mi = info.monitorInfo;
                let mut dpi_x = 96u32;
                let mut dpi_y = 96u32;
                let scale = if unsafe {
                    GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y)
                }
                .is_ok()
                    && dpi_x >= 96
                {
                    dpi_x as f64 / 96.0
                } else {
                    1.0
                };
                let end = info
                    .szDevice
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(info.szDevice.len());
                let device = String::from_utf16_lossy(&info.szDevice[..end]);
                list.push(Display {
                    handle: monitor.0 as isize,
                    device: if device.is_empty() {
                        (monitor.0 as isize).to_string()
                    } else {
                        device
                    },
                    bounds: rect_to_pixel(mi.rcMonitor),
                    work: rect_to_pixel(mi.rcWork),
                    primary: (mi.dwFlags & 1) != 0,
                    scale,
                });
            }
            BOOL(1)
        }

        unsafe {
            let _ = EnumDisplayMonitors(
                None,
                None,
                Some(callback),
                LPARAM((&mut list as *mut Vec<Display>) as isize),
            );
        }
        list.sort_by(|a, b| b.primary.cmp(&a.primary).then_with(|| a.handle.cmp(&b.handle)));
        list
    }

    pub fn missing_menu_inset(&self) -> bool {
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let monitor = HMONITOR(self.handle as *mut c_void);
        if !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
            return false;
        }
        rect_to_pixel(info.rcMonitor) == self.bounds
            && (info.rcWork.top - info.rcMonitor.top) < self.menu_height()
    }

    pub fn occupied_by_tray(&self, trays: &[Tray]) -> (i32, i32) {
        for tray in trays {
            let Some(r) = get_window_rect(tray.handle) else {
                continue;
            };
            if r.left != self.bounds.left || r.right != self.bounds.right {
                continue;
            }
            if r.top == self.bounds.top && r.bottom == self.work.top {
                return (r.height(), 0);
            }
            if r.bottom == self.bounds.bottom && r.top == self.work.bottom {
                return (0, r.height());
            }
        }
        (0, 0)
    }
}

pub fn reflection_margin(box_rect: PixelRect, pixels: i32) -> (i32, i32, i32, i32) {
    let rect = pixel_to_rect(box_rect);
    let monitor = unsafe { MonitorFromRect(&rect, MONITOR_DEFAULTTONULL) };
    if monitor.is_invalid() {
        return (0, 0, 0, 0);
    }
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
        return (0, 0, 0, 0);
    }
    let b = rect_to_pixel(info.rcMonitor);
    let p = pixels.max(0);
    (
        (box_rect.left - b.left).clamp(0, p),
        (box_rect.top - b.top).clamp(0, p),
        (b.right - box_rect.right).clamp(0, p),
        (b.bottom - box_rect.bottom).clamp(0, p),
    )
}

pub fn rect_to_pixel(r: RECT) -> PixelRect {
    PixelRect::new(r.left, r.top, r.right, r.bottom)
}

pub fn pixel_to_rect(r: PixelRect) -> RECT {
    RECT {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}

pub fn get_window_rect(hwnd: isize) -> Option<PixelRect> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(HWND(hwnd as *mut c_void), &mut r).ok()? };
    Some(rect_to_pixel(r))
}

pub fn is_topmost(hwnd: isize) -> bool {
    let ex = unsafe { GetWindowLongW(HWND(hwnd as *mut c_void), GWL_EXSTYLE) } as u32;
    (ex & WS_EX_TOPMOST.0) != 0
}

pub fn set_window_pos(
    hwnd: isize,
    after: isize,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    flags: u32,
) -> bool {
    unsafe {
        SetWindowPos(
            HWND(hwnd as *mut c_void),
            Some(HWND(after as *mut c_void)),
            x,
            y,
            w,
            h,
            SET_WINDOW_POS_FLAGS(flags),
        )
        .is_ok()
    }
}

pub fn exclude_from_switcher(hwnd: isize) {
    let h = HWND(hwnd as *mut c_void);
    unsafe {
        let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        let next = (ex | WS_EX_TOOLWINDOW.0) & !WS_EX_APPWINDOW.0;
        let _ = SetWindowLongW(h, GWL_EXSTYLE, next as i32);
    }
}

pub fn ignore_pointer(hwnd: isize) {
    let h = HWND(hwnd as *mut c_void);
    unsafe {
        let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        let _ = SetWindowLongW(
            h,
            GWL_EXSTYLE,
            (ex | WS_EX_NOACTIVATE.0 | WS_EX_TRANSPARENT.0) as i32,
        );
    }
}

pub fn raise_overlay(hwnd: isize) {
    let h = HWND(hwnd as *mut c_void);
    let flags = SWP_NOOWNERZORDER | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE;
    unsafe {
        let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
        if is_topmost(hwnd) {
            return;
        }
        let _ = SetWindowPos(h, Some(HWND_TOP), 0, 0, 0, 0, flags);
        let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
    }
    clock::mark(
        if is_topmost(hwnd) {
            "dock-raised"
        } else {
            "dock-raise-missed"
        },
        hwnd as i64,
    );
}

pub fn move_window(hwnd: isize, x: i32, y: i32, width: Option<i32>, height: Option<i32>) {
    let Some(cur) = get_window_rect(hwnd) else {
        return;
    };
    let w = width.unwrap_or_else(|| cur.width());
    let h = height.unwrap_or_else(|| cur.height());
    if cur.left != x || cur.top != y || cur.width() != w || cur.height() != h {
        let _ = set_window_pos(
            hwnd,
            0,
            x,
            y,
            w,
            h,
            (SWP_NOACTIVATE | SWP_NOZORDER).0,
        );
    }
}
