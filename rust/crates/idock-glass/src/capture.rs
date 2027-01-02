use idock_core::layout::PixelRect;
use std::ffi::c_void;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, GetDC, HBITMAP, HDC, HGDIOBJ, ReleaseDC,
    SRCCOPY, SelectObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowDisplayAffinity, SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE,
    WDA_NONE, WINDOW_DISPLAY_AFFINITY,
};

pub fn legacy_capture() -> bool {
    static LEGACY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *LEGACY.get_or_init(|| std::env::args_os().any(|a| a == "--legacy-capture"))
}

/// Only the opt-in legacy BitBlt path requires global capture exclusion.
pub fn exclude_window_from_capture(hwnd: isize) -> bool {
    if !legacy_capture() { return false; }
    let h = HWND(hwnd as *mut c_void);
    let mut current = 0u32;
    unsafe {
        if GetWindowDisplayAffinity(h, &mut current).is_err() || current != WDA_NONE.0 {
            return current == WDA_EXCLUDEFROMCAPTURE.0;
        }
        SetWindowDisplayAffinity(h, WDA_EXCLUDEFROMCAPTURE).is_ok()
    }
}

pub fn restore_window_capture_affinity(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    unsafe {
        let _ = SetWindowDisplayAffinity(HWND(hwnd as *mut c_void), WINDOW_DISPLAY_AFFINITY(0));
    }
}

pub fn is_window_excluded(hwnd: isize) -> bool {
    if hwnd == 0 {
        return false;
    }
    let mut flags = 0u32;
    unsafe {
        GetWindowDisplayAffinity(HWND(hwnd as *mut c_void), &mut flags).is_ok()
            && flags == WDA_EXCLUDEFROMCAPTURE.0
    }
}

/// Reusable 32bpp top-down DIB screen sampler matching `DesktopPixels.cs`.
/// Owned exclusively by the sampler worker thread; immediately frees GDI handles on `Drop`.
pub struct DesktopPixels {
    dest_dc: HDC,
    bitmap: HBITMAP,
    bits: *mut u32,
    original: HGDIOBJ,
    width: i32,
    height: i32,
}

// DesktopPixels is created, used, and dropped exclusively on the glass worker thread.
unsafe impl Send for DesktopPixels {}

impl Default for DesktopPixels {
    fn default() -> Self {
        Self::new()
    }
}

impl DesktopPixels {
    pub fn new() -> Self {
        Self {
            dest_dc: HDC::default(),
            bitmap: HBITMAP::default(),
            bits: std::ptr::null_mut(),
            original: HGDIOBJ::default(),
            width: 0,
            height: 0,
        }
    }

    /// Samples screen pixels using a caller-provided desktop `HDC` (so a batch
    /// across multiple glass surfaces acquires/releases `GetDC(None)` only once).
    pub fn read_with_dc<F>(&mut self, screen: HDC, rect: PixelRect, consume: F) -> bool
    where
        F: FnOnce(&[u32]),
    {
        let w = rect.width();
        let h = rect.height();
        if w <= 0 || h <= 0 || (w as i64) * (h as i64) > (i32::MAX / 4) as i64 || screen.is_invalid()
        {
            return false;
        }
        let blt_ok = (|| -> bool {
            if self.width != w || self.height != h || self.bits.is_null() {
                self.release_gdi();
                self.width = w;
                self.height = h;
                let info = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: w,
                        biHeight: -h, // top-down
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                unsafe {
                    self.dest_dc = CreateCompatibleDC(Some(screen));
                    if self.dest_dc.is_invalid() {
                        self.release_gdi();
                        return false;
                    }
                    let mut raw_bits: *mut c_void = std::ptr::null_mut();
                    let Ok(bmp) = CreateDIBSection(
                        Some(screen),
                        &info,
                        DIB_RGB_COLORS,
                        &mut raw_bits,
                        None,
                        0,
                    ) else {
                        self.release_gdi();
                        return false;
                    };
                    if bmp.is_invalid() || raw_bits.is_null() {
                        self.release_gdi();
                        return false;
                    }
                    self.bitmap = bmp;
                    self.bits = raw_bits.cast::<u32>();
                    self.original = SelectObject(self.dest_dc, HGDIOBJ(self.bitmap.0));
                    if self.original.is_invalid() {
                        self.release_gdi();
                        return false;
                    }
                }
            }
            unsafe {
                BitBlt(
                    self.dest_dc,
                    0,
                    0,
                    w,
                    h,
                    Some(screen),
                    rect.left,
                    rect.top,
                    SRCCOPY,
                )
                .is_ok()
                    && GdiFlush().as_bool()
            }
        })();

        if !blt_ok || self.bits.is_null() {
            return false;
        }
        let slice = unsafe { std::slice::from_raw_parts(self.bits, (w * h) as usize) };
        consume(slice);
        true
    }

    pub fn read<F>(&mut self, rect: PixelRect, consume: F) -> bool
    where
        F: FnOnce(&[u32]),
    {
        let screen = unsafe { GetDC(None) };
        if screen.is_invalid() {
            return false;
        }
        let ok = self.read_with_dc(screen, rect, consume);
        unsafe {
            let _ = ReleaseDC(None, screen);
        }
        ok
    }

    pub fn release_gdi(&mut self) {
        unsafe {
            if !self.original.is_invalid() && !self.dest_dc.is_invalid() {
                let _ = SelectObject(self.dest_dc, self.original);
            }
            if !self.bitmap.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(self.bitmap.0));
            }
            if !self.dest_dc.is_invalid() {
                let _ = DeleteDC(self.dest_dc);
            }
        }
        self.dest_dc = HDC::default();
        self.bitmap = HBITMAP::default();
        self.bits = std::ptr::null_mut();
        self.original = HGDIOBJ::default();
        self.width = 0;
        self.height = 0;
    }
}

impl Drop for DesktopPixels {
    fn drop(&mut self) {
        self.release_gdi();
    }
}
