use idock_core::layout::{DockEdge, PixelRect};
use idock_core::motion::{FLIGHT_DURATION_MS, flight_pose};
use idock_win32::displays::{self, Display};
use idock_win32::taskbar::wide;
use idock_win32::thumbnail::WindowThumbnail;
use idock_win32::windows_api::WindowRef;
use std::time::Instant;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, SW_SHOWNOACTIVATE, ShowWindow,
    WINDOW_EX_STYLE, WINDOW_STYLE, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_core::PCWSTR;

/// 216x184 DIP 205ms live DWM thumbnail flight animation adjacent to a Dock icon
/// when minimizing or restoring a window (`DockWindow.Flight.cs` parity).
pub struct FlightOverlay {
    hwnd: HWND,
    thumbnail: WindowThumbnail,
    display: Display,
    edge: DockEdge,
    restore: bool,
    anchor_px: (i32, i32),
    win_left: i32,
    win_top: i32,
    started: Instant,
}

impl FlightOverlay {
    pub fn start(
        window: &WindowRef,
        display: &Display,
        edge: DockEdge,
        anchor_px: (i32, i32),
        restore: bool,
    ) -> Option<Self> {
        if window.monitor != display.handle {
            return None;
        }
        let width = display.px(216.0);
        let height = display.px(184.0);
        if width > display.bounds.width() || height > display.bounds.height() {
            return None;
        }
        let (dx, dy) = edge.direction();
        let left = (anchor_px.0 - width / 2 - dx * display.px(66.0))
            .clamp(display.bounds.left, display.bounds.right - width);
        let top = (anchor_px.1 - height / 2 - dy * display.px(64.0))
            .clamp(display.bounds.top, display.bounds.bottom - height);

        let hinst = unsafe { GetModuleHandleW(None).unwrap_or_default() };
        let cls = wide("iDockFlightWnd");
        unsafe extern "system" fn flight_wndproc(
            hwnd: HWND,
            msg: u32,
            w: windows::Win32::Foundation::WPARAM,
            l: windows::Win32::Foundation::LPARAM,
        ) -> windows::Win32::Foundation::LRESULT {
            unsafe { DefWindowProcW(hwnd, msg, w, l) }
        }
        let wc = WNDCLASSW {
            lpfnWndProc: Some(flight_wndproc),
            hInstance: hinst.into(),
            lpszClassName: PCWSTR(cls.as_ptr()),
            ..Default::default()
        };
        unsafe {
            let _ = RegisterClassW(&wc);
        }
        let ex = WS_EX_TOOLWINDOW.0
            | WS_EX_TOPMOST.0
            | WS_EX_NOACTIVATE.0
            | WS_EX_TRANSPARENT.0
            | WS_EX_LAYERED.0;
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(ex),
                PCWSTR(cls.as_ptr()),
                PCWSTR::null(),
                WINDOW_STYLE(WS_POPUP.0),
                left,
                top,
                width,
                height,
                None,
                None,
                Some(hinst.into()),
                None,
            )
            .ok()?
        };
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        displays::move_window(hwnd.0 as isize, left, top, Some(width), Some(height));

        let rect0 = compute_thumb_rect(0.0, restore, edge, display, anchor_px, left, top);
        let Some(thumbnail) = WindowThumbnail::attach(hwnd.0 as isize, window, rect0, 0.0) else {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            return None;
        };

        Some(Self {
            hwnd,
            thumbnail,
            display: display.clone(),
            edge,
            restore,
            anchor_px,
            win_left: left,
            win_top: top,
            started: Instant::now(),
        })
    }

    /// Advances the 205ms flight animation; returns `false` when finished and ready to drop.
    pub fn step(&mut self) -> bool {
        let t = self.started.elapsed().as_secs_f64() * 1000. / FLIGHT_DURATION_MS;
        if t >= 1.0 {
            return false;
        }
        let (dx, dy) = self.edge.direction();
        let pose = flight_pose(t, self.restore, dx, dy);
        let rect = compute_thumb_rect(
            t,
            self.restore,
            self.edge,
            &self.display,
            self.anchor_px,
            self.win_left,
            self.win_top,
        );
        self.thumbnail.update(rect, pose.opacity as f32)
    }
}

impl Drop for FlightOverlay {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

fn compute_thumb_rect(
    t: f64,
    restore: bool,
    edge: DockEdge,
    display: &Display,
    anchor_px: (i32, i32),
    win_left: i32,
    win_top: i32,
) -> PixelRect {
    let (dx, dy) = edge.direction();
    let pose = flight_pose(t, restore, dx, dy);
    let cx = (anchor_px.0 - win_left) as f64 / display.scale + pose.center_offset_x;
    let cy = (anchor_px.1 - win_top) as f64 / display.scale + pose.center_offset_y;
    let w = pose.scale * 152.0;
    let h = pose.scale * 94.0;
    let left = ((cx - w * 0.5) * display.scale).round() as i32;
    let top = ((cy - h * 0.5) * display.scale).round() as i32;
    let right = (left + (w * display.scale).round().max(1.0) as i32).max(left + 1);
    let bottom = (top + (h * display.scale).round().max(1.0) as i32).max(top + 1);
    PixelRect::new(left, top, right, bottom)
}
