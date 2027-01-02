//! Read only the exposed desktop strips, without capturing the Dock itself.
//! The DWM redirection bitmap must be readable and belong to the desktop tree.
//! Any overlapping application, protected surface or invalid DC falls back to
//! composited capture. Never use a process name or a wallpaper file as pixels.
use crate::{capture::DesktopPixels, live_glass::GlassJob};
use idock_core::layout::PixelRect;
use std::collections::HashMap;
use windows::Win32::{
    Foundation::{HWND, LPARAM, RECT},
    Graphics::{
        Dwm::*,
        Gdi::{GetWindowDC, ReleaseDC},
    },
    UI::WindowsAndMessaging::*,
};
use windows_core::BOOL;

#[derive(Default)]
pub(super) struct Scene {
    owner: u32,
    layers: Vec<(HWND, PixelRect)>,
    blocked: Vec<PixelRect>,
    buffers: HashMap<isize, DesktopPixels>,
}

fn intersects(a: PixelRect, b: PixelRect) -> bool {
    a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top
}

fn bounds(hwnd: HWND) -> Option<PixelRect> {
    let mut r = RECT::default();
    unsafe {
        GetWindowRect(hwnd, &mut r).ok()?;
    }
    (r.right > r.left && r.bottom > r.top)
        .then_some(PixelRect::new(r.left, r.top, r.right, r.bottom))
}

fn class(hwnd: HWND) -> String {
    let mut buf = [0u16; 96];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..len as usize])
}

unsafe extern "system" fn child(hwnd: HWND, param: LPARAM) -> BOOL {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() {
            return BOOL(1);
        }
        let s = &mut *(param.0 as *mut Scene);
        if let Some(r) = bounds(hwnd) {
            match class(hwnd).as_str() {
                "WPEVideoWallpaper" => s.layers.push((hwnd, r)),
                "SysListView32" => s.blocked.push(r),
                _ => {}
            }
        }
    }
    BOOL(1)
}

unsafe extern "system" fn window(hwnd: HWND, param: LPARAM) -> BOOL {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return BOOL(1);
        }
        let s = &mut *(param.0 as *mut Scene);
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == s.owner {
            return BOOL(1);
        }
        let Some(r) = bounds(hwnd) else {
            return BOOL(1);
        };
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), 4);
        if cloaked != 0 {
            return BOOL(1);
        }
        let mut affinity = 0;
        if GetWindowDisplayAffinity(hwnd, &mut affinity).is_ok()
            && affinity == WDA_EXCLUDEFROMCAPTURE.0
        {
            return BOOL(1);
        }
        if matches!(class(hwnd).as_str(), "WorkerW" | "Progman") {
            let _ = EnumChildWindows(Some(hwnd), Some(child), param);
            return BOOL(1);
        }
        if GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_LAYERED.0 != 0 {
            let mut alpha = 255;
            let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS::default();
            if GetLayeredWindowAttributes(hwnd, None, Some(&mut alpha), Some(&mut flags)).is_ok()
                && flags.contains(LWA_ALPHA)
                && alpha == 0
            {
                return BOOL(1);
            }
        }
        s.blocked.push(r);
    }
    BOOL(1)
}

impl Scene {
    pub fn refresh(&mut self, owner: isize, jobs: &[GlassJob]) {
        self.layers.clear();
        self.blocked.clear();
        if jobs.is_empty() {
            self.buffers.clear();
            return;
        }
        unsafe {
            GetWindowThreadProcessId(HWND(owner as _), Some(&mut self.owner));
            if self.owner == 0
                || EnumWindows(Some(window), LPARAM(self as *mut Self as isize)).is_err()
            {
                self.layers.clear();
            }
        }
        self.buffers.retain(|key, _| {
            self.layers.iter().any(|(hwnd, r)| {
                hwnd.0 as isize == *key
                    && jobs
                        .iter()
                        .any(|j| j.id % 10 != 3 && r.covers(j.region.capture()))
            })
        });
    }

    pub fn read(&mut self, r: PixelRect, mut consume: impl FnMut(&[u32])) -> bool {
        if self.blocked.iter().any(|&window| intersects(window, r)) {
            return false;
        }
        let Some(&(hwnd, screen)) = self.layers.iter().find(|(_, s)| s.covers(r)) else {
            return false;
        };
        unsafe {
            let mut affinity = 0;
            if GetWindowDisplayAffinity(GetAncestor(hwnd, GA_ROOT), &mut affinity).is_err()
                || affinity != 0
            {
                return false;
            }
            if bounds(hwnd) != Some(screen) {
                return false;
            }
            let dc = GetWindowDC(Some(hwnd));
            if dc.is_invalid() {
                return false;
            }
            let rect = PixelRect::new(
                r.left - screen.left,
                r.top - screen.top,
                r.right - screen.left,
                r.bottom - screen.top,
            );
            let mut valid = false;
            self.buffers
                .entry(hwnd.0 as isize)
                .or_default()
                .read_with_dc(dc, rect, |pixels| {
                    if pixels.iter().all(|p| *p >> 24 == 255) {
                        consume(pixels);
                        valid = true;
                    }
                });
            let _ = ReleaseDC(Some(hwnd), dc);
            valid
        }
    }
}

#[test]
fn overlap_includes_only_actual_intersections() {
    let r = PixelRect::new(-1680, 990, -230, 1078);
    assert!(!intersects(r, PixelRect::new(-1800, 0, -100, 990)));
    assert!(intersects(r, PixelRect::new(-1800, 0, -100, 991)));
    assert!(!intersects(r, PixelRect::new(0, 0, 1920, 1080)));
}

#[test]
#[ignore = "needs the exposed video desktop on each physical screen"]
fn live_video_desktop() {
    use crate::lens::GlassRegion;
    use idock_core::preferences::Finish;
    use idock_win32::displays::Display;
    use std::{thread::sleep, time::Duration};
    use windows::Win32::UI::HiDpi::*;
    use windows_core::w;
    unsafe {
        let old = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let window = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("Static"),
            None,
            WS_POPUP | WINDOW_STYLE(6),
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
        let mut scene = Scene::default();
        let screens = Display::all();
        assert!(!screens.is_empty());
        for screen in screens {
            let x = screen.bounds.left + 72;
            let y = screen.bounds.bottom - 48;
            let r = PixelRect::new(x, y, x + 120, y + 32);
            let jobs = [GlassJob {
                id: 1,
                generation: 1,
                needs_frame: true,
                region: GlassRegion {
                    box_rect: r,
                    side: false,
                    radius: 5,
                    blur: 4,
                    strength: 40.,
                    material: Finish::Liquid,
                    scale: screen.scale,
                    insets: Default::default(),
                },
            }];
            let mut last = vec![];
            let mut matched = false;
            let mut changes = 0;
            for i in 0..9 {
                if i == 3 {
                    MoveWindow(window, x, y, 120, 32, true).unwrap();
                    let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
                    let _ = windows::Win32::Graphics::Gdi::UpdateWindow(window);
                }
                sleep(Duration::from_millis(75));
                scene.refresh(window.0 as isize, &jobs);
                let mut visible = vec![];
                assert!(DesktopPixels::new().read(r, |p| visible.extend_from_slice(p)));
                assert!(
                    scene.read(r, |p| {
                        if i < 3 {
                            let equal = p
                                .iter()
                                .zip(&visible)
                                .filter(|(a, b)| (**a ^ **b) & 0xffffff == 0)
                                .count();
                            matched |= equal * 10 >= p.len() * 9;
                        } else {
                            assert_eq!(visible[16 * 120 + 60] & 0xffffff, 0xffffff);
                            assert!(p.iter().any(|c| c & 0xffffff != 0xffffff));
                            if i > 3 && p != last {
                                changes += 1;
                            }
                        }
                        last.clear();
                        last.extend_from_slice(p);
                    }),
                    "no unobstructed video source at {r:?}"
                );
            }
            let _ = ShowWindow(window, SW_HIDE);
            eprintln!(
                "scale={} match={matched} changing_frames={changes}/5",
                screen.scale
            );
            assert!(matched && changes > 0);
        }
        let _ = DestroyWindow(window);
        let _ = SetThreadDpiAwarenessContext(old);
    }
}
