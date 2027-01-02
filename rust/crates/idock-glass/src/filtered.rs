//! Capture only the requested glass region. Exclusion belongs to our sampler,
//! never to global desktop recording. All HWNDs here live on the glass thread.
use idock_core::layout::PixelRect;
use std::{cell::RefCell, ffi::c_void};
use windows::Win32::{
    Foundation::{HWND, LPARAM, RECT},
    Graphics::Gdi::HRGN,
    UI::{Magnification::*, WindowsAndMessaging::*},
};
use windows_core::{BOOL, GUID, w};

thread_local! {
    static FRAME: RefCell<(usize, usize, Vec<u32>)> = const { RefCell::new((0,0,Vec::new())) };
}

unsafe extern "system" fn copy_rgba(
    _: HWND,
    src: *mut c_void,
    info: MAGIMAGEHEADER,
    _: *mut c_void,
    _: MAGIMAGEHEADER,
    _: RECT,
    _: RECT,
    _: HRGN,
) -> BOOL {
    let (w, h) = (info.width as usize, info.height as usize);
    let stride = info.stride as usize;
    if src.is_null()
        || w == 0
        || h == 0
        || w > 32768
        || h > 32768
        || info.format != GUID::from_u128(0xf5c7ad2d_6a8d_43dd_a7a8_a29935261ae9)
        || stride < w * 4
        || (info.offset as usize).saturating_add(stride.saturating_mul(h)) > info.cbSize
    {
        return BOOL(0);
    }
    FRAME.with(|cell| {
        let mut buf = cell.borrow_mut();
        if (buf.0, buf.1) != (w, h) {
            return;
        }
        let bytes = unsafe {
            std::slice::from_raw_parts(src.cast::<u8>().add(info.offset as usize), stride * h)
        };
        buf.2.clear();
        buf.2.reserve_exact(w * h);
        for row in bytes.chunks_exact(stride) {
            buf.2.extend(
                row[..w * 4]
                    .chunks_exact(4)
                    .map(|c| u32::from_le_bytes([c[2], c[1], c[0], 255])),
            );
        }
    });
    BOOL(1)
}

unsafe extern "system" fn collect(hwnd: HWND, ptr: LPARAM) -> BOOL {
    if unsafe { IsWindowVisible(hwnd) }.as_bool() {
        unsafe { &mut *(ptr.0 as *mut Vec<HWND>) }.push(hwnd);
    }
    BOOL(1)
}

pub(super) fn release_idle_heap() {
    // The LFH may keep whole empty subsegments after a popup closes.
    // Request decommit of unused heap pages, never evict live pages.
    use windows::Win32::System::Memory::{HeapOptimizeResources, HeapSetInformation};
    let info = [1u32, 0]; // HEAP_OPTIMIZE_RESOURCES_INFORMATION v1, no flags
    unsafe {
        // NULL covers private heaps owned by rendering libraries as well.
        let _ = HeapSetInformation(
            None,
            HeapOptimizeResources,
            Some(info.as_ptr().cast()),
            std::mem::size_of_val(&info),
        );
    }
}

/// Drop the popup-sized readback buffer on the worker thread when its last
/// consumer closes. Do not resize it between individual jobs in one batch.
pub(super) fn release_oversized(remaining: usize) {
    FRAME.with_borrow_mut(|frame| {
        if frame.2.capacity() > remaining.saturating_mul(2) {
            frame.2 = Vec::new();
            release_idle_heap();
        }
    });
}

#[test]
fn callback_staging_tracks_live_regions() {
    FRAME.with_borrow_mut(|frame| frame.2 = vec![0; 8192]);
    release_oversized(4096);
    FRAME.with_borrow(|frame| assert_eq!(frame.2.len(), 8192));
    release_oversized(512);
    FRAME.with_borrow(|frame| assert_eq!(frame.2.capacity(), 0));
}

pub(super) fn pump() {
    unsafe {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&msg);
        }
    }
}

pub(super) struct Desktop {
    host: HWND,
    thread: u32,
    windows: Vec<HWND>,
}
impl Desktop {
    pub fn new(owner: isize) -> Option<Self> {
        unsafe {
            let thread = GetWindowThreadProcessId(HWND(owner as _), None);
            if thread == 0 || !MagInitialize().as_bool() {
                return None;
            }
            let mut this = Self {
                host: HWND::default(),
                thread,
                windows: Vec::new(),
            };
            this.host = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("Static"),
                None,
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
            .ok()?;
            SetLayeredWindowAttributes(this.host, Default::default(), 0, LWA_ALPHA).ok()?;
            let _ = ShowWindow(this.host, SW_SHOWNOACTIVATE);
            Some(this)
        }
    }
    pub fn refresh(&mut self) {
        self.windows.clear();
        unsafe {
            let _ = EnumThreadWindows(
                self.thread,
                Some(collect),
                LPARAM((&mut self.windows as *mut Vec<HWND>) as isize),
            );
        }
        self.windows.sort_unstable_by_key(|h| h.0 as usize);
    }
}
impl Drop for Desktop {
    fn drop(&mut self) {
        unsafe {
            if !self.host.is_invalid() {
                let _ = DestroyWindow(self.host);
            }
            let _ = MagUninitialize();
        }
    }
}

#[derive(Default)]
pub(super) struct Region {
    hwnd: HWND,
    rect: Option<PixelRect>,
    excluded: Vec<HWND>,
}
impl Region {
    // On this Windows build destroying a Magnifier after each popup retains one
    // handle and a frame per cycle. Keep only a hidden 1x1 control for reuse.
    pub fn park(&mut self) {
        if self.hwnd.is_invalid() {
            return;
        }
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
            if MagSetImageScalingCallback(self.hwnd, None).as_bool() {
                let _ = MoveWindow(self.hwnd, 0, 0, 1, 1, false);
            }
        }
        self.rect = None;
        self.excluded.clear();
    }

    pub fn read(
        &mut self,
        desktop: &Desktop,
        rect: PixelRect,
        mut consume: impl FnMut(&[u32]),
    ) -> bool {
        let (w, h) = (rect.width(), rect.height());
        if w <= 0 || h <= 0 || desktop.windows.is_empty() {
            return false;
        }
        unsafe {
            if self.hwnd.is_invalid() {
                let Ok(hwnd) = CreateWindowExW(
                    WINDOW_EX_STYLE::default(),
                    w!("Magnifier"),
                    None,
                    WS_CHILD | WS_VISIBLE,
                    0,
                    0,
                    w,
                    h,
                    Some(desktop.host),
                    None,
                    None,
                    None,
                ) else {
                    return false;
                };
                self.hwnd = hwnd;
            }
            if self.rect != Some(rect) {
                // Never resize while a callback is bound to the previous buffer.
                if !MagSetImageScalingCallback(self.hwnd, None).as_bool()
                    || MoveWindow(self.hwnd, 0, 0, w, h, false).is_err()
                    || !MagSetImageScalingCallback(self.hwnd, Some(copy_rgba)).as_bool()
                {
                    self.rect = None;
                    return false;
                }

                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                self.rect = Some(rect);
            }
            if self.excluded != desktop.windows {
                self.excluded.clone_from(&desktop.windows);
                if !MagSetWindowFilterList(
                    self.hwnd,
                    MW_FILTERMODE_EXCLUDE,
                    self.excluded.len() as i32,
                    self.excluded.as_mut_ptr(),
                )
                .as_bool()
                {
                    self.excluded.clear();
                    return false;
                }
            }
            FRAME.with(|cell| {
                let mut b = cell.borrow_mut();
                b.0 = w as usize;
                b.1 = h as usize;
                b.2.clear();
            });
            let src = RECT {
                left: rect.left,
                top: rect.top,
                right: rect.right,
                bottom: rect.bottom,
            };
            if !MagSetWindowSource(self.hwnd, src).as_bool() {
                return false;
            }
        }
        FRAME.with(|cell| {
            let mut b = cell.borrow_mut();
            b.0 = 0;
            if b.2.len() != w as usize * h as usize {
                return false;
            }
            consume(&b.2);
            true
        })
    }
}
impl Drop for Region {
    fn drop(&mut self) {
        if !self.hwnd.is_invalid() {
            unsafe {
                let _ = MagSetImageScalingCallback(self.hwnd, None);
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

#[test]
#[ignore = "real Windows compositor, temporary test window"]
fn live_filtered_capture() {
    use crate::capture::DesktopPixels;
    use std::{thread, time::Duration};
    let rect = PixelRect::new(156, 163, 276, 223);
    let sample = |r| {
        let mut value = 0;
        assert!(DesktopPixels::new().read(r, |pixels| value = pixels[30 * 120 + 60] & 0xffffff));
        value
    };
    unsafe {
        // A moving wallpaper can change between the reference and filtered
        // samples. Use a known white layer behind the excluded test window.
        let backing = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            w!("Static"),
            None,
            WS_POPUP | WS_VISIBLE | WINDOW_STYLE(6),
            156,
            163,
            120,
            60,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let _ = windows::Win32::Graphics::Gdi::UpdateWindow(backing);
        thread::sleep(Duration::from_millis(150));
        let before = sample(rect);
        let target = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            w!("Static"),
            None,
            WS_POPUP | WS_VISIBLE | WINDOW_STYLE(4),
            156,
            163,
            120,
            60,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let _ = windows::Win32::Graphics::Gdi::UpdateWindow(target);
        thread::sleep(Duration::from_millis(150));
        let external = sample(rect);
        let mut desktop = Desktop::new(target.0 as isize).unwrap();
        desktop.refresh();
        desktop.windows.retain(|hwnd| *hwnd != backing);
        let mut channel = Region::default();
        let mut filtered = None;
        for _ in 0..4 {
            thread::sleep(Duration::from_millis(50));
            channel.read(&desktop, rect, |p| {
                filtered = Some(p[30 * 120 + 60] & 0xffffff)
            });
        }
        let _ = DestroyWindow(target);
        let _ = DestroyWindow(backing);
        eprintln!(
            "external_changed={} filtered_present={} background_match={}",
            external != before,
            filtered.is_some(),
            filtered == Some(before)
        );
        assert_ne!(external, before);
        assert_eq!(filtered, Some(before));
        let first = channel.hwnd;
        for w in [128, 200, 120, 300, 120] {
            channel.park();
            let r = PixelRect::new(156, 163, 156 + w, 223);
            assert!(channel.read(&desktop, r, |p| assert_eq!(p.len(), w as usize * 60)));
            assert_eq!(channel.hwnd, first);
        }
    }
}

#[test]
#[ignore = "measure driver lifetime after releasing native sampler"]
fn live_sampler_lifetime() {
    use std::{thread::sleep, time::Duration};
    use windows::Win32::System::{
        ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX},
        Threading::GetCurrentProcess,
    };
    let sample = || unsafe {
        let mut m = PROCESS_MEMORY_COUNTERS_EX::default();
        m.cb = std::mem::size_of_val(&m) as u32;
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            (&mut m as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
            m.cb,
        )
        .unwrap();
        eprintln!("commit={:.2}", m.PrivateUsage as f64 / 1048576.);
    };
    unsafe {
        let w = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("Static"),
            None,
            WS_POPUP | WS_VISIBLE,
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
        sample();
        for _ in 0..4 {
            let mut desktop = Desktop::new(w.0 as isize).unwrap();
            desktop.refresh();
            let mut region = Region::default();
            let start = std::time::Instant::now();
            assert!(region.read(&desktop, PixelRect::new(250, 200, 850, 710), |_| {}));
            eprintln!("acquire_ms={}", start.elapsed().as_millis());
            sample();
            region.park();
            drop(region);
            drop(desktop);
            release_oversized(0);
            sleep(Duration::from_millis(500));
            sample();
        }
        let _ = DestroyWindow(w);
    }
}
