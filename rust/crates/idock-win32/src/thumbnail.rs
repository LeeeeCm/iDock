use idock_core::layout::PixelRect;
use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};
use windows::Win32::Foundation::{HWND, RECT, SIZE};
use windows::Win32::Graphics::Dwm::{
    DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION, DWM_TNP_VISIBLE,
    DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmUnregisterThumbnail,
    DwmUpdateThumbnailProperties,
};

use crate::windows_api::{WindowRef, same_window, window_identity};

static LIVE_COUNT: AtomicUsize = AtomicUsize::new(0);

pub fn live_thumbnail_count() -> usize {
    LIVE_COUNT.load(Ordering::Relaxed)
}

/// Live DWM compositor window thumbnail matching `WindowThumbnail.cs`.
/// Zero screen capture or disk cache; unregisters automatically on `Drop`.
pub struct WindowThumbnail {
    handle: isize,
    source_size: SIZE,
    source: WindowRef,
}

impl WindowThumbnail {
    pub fn attach(dest_hwnd: isize, source: &WindowRef, dest_rect: PixelRect, opacity: f32) -> Option<Self> {
        if dest_hwnd == 0 || !same_window(source, window_identity(source.handle).as_ref()) {
            return None;
        }
        let reg = unsafe {
            DwmRegisterThumbnail(
                HWND(dest_hwnd as *mut c_void),
                HWND(source.handle as *mut c_void),
            )
            .ok()?
        };
        if reg == 0 {
            return None;
        }
        LIVE_COUNT.fetch_add(1, Ordering::Relaxed);
        let mut thumb = Self {
            handle: reg,
            source_size: SIZE::default(),
            source: source.clone(),
        };
        let Ok(sz) = (unsafe { DwmQueryThumbnailSourceSize(reg) }) else {
            return None;
        };
        if sz.cx <= 0 || sz.cy <= 0 {
            return None;
        }
        thumb.source_size = sz;
        if thumb.update(dest_rect, opacity) {
            Some(thumb)
        } else {
            None
        }
    }

    pub fn matches(&self, source: &WindowRef) -> bool {
        same_window(&self.source, Some(source))
    }

    pub fn size(&self) -> (i32, i32) {
        (self.source_size.cx, self.source_size.cy)
    }

    pub fn project(&self, src: PixelRect, dest: PixelRect, opacity: f32) -> bool {
        use windows::Win32::Graphics::Dwm::DWM_TNP_RECTSOURCE;
        let props = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTSOURCE | DWM_TNP_RECTDESTINATION | DWM_TNP_OPACITY | DWM_TNP_VISIBLE,
            rcSource: crate::displays::pixel_to_rect(src),
            rcDestination: crate::displays::pixel_to_rect(dest),
            opacity: (opacity.clamp(0., 1.) * 255.).round() as u8,
            fVisible: true.into(),
            ..Default::default()
        };
        unsafe { DwmUpdateThumbnailProperties(self.handle, &props).is_ok() }
    }

    pub fn update(&self, slot: PixelRect, opacity: f32) -> bool {
        let width = slot.width().max(0) as f64;
        let height = slot.height().max(0) as f64;
        if width <= 0.0 || height <= 0.0 || self.source_size.cx <= 0 || self.source_size.cy <= 0 {
            return false;
        }
        let sx = self.source_size.cx as f64;
        let sy = self.source_size.cy as f64;
        let scale = (width / sx).min(height / sy);
        let w = (sx * scale) as i32;
        let h = (sy * scale) as i32;
        if w <= 0 || h <= 0 {
            return false;
        }
        let left = slot.left + ((width - w as f64) * 0.5).round() as i32;
        let top = slot.top + ((height - h as f64) * 0.5).round() as i32;
        let props = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_OPACITY | DWM_TNP_VISIBLE,
            rcDestination: RECT {
                left,
                top,
                right: left + w,
                bottom: top + h,
            },
            rcSource: RECT::default(),
            opacity: (opacity.clamp(0.0, 1.0) * 255.0).round() as u8,
            fVisible: true.into(),
            fSourceClientAreaOnly: false.into(),
        };
        unsafe { DwmUpdateThumbnailProperties(self.handle, &props).is_ok() }
    }
}

impl Drop for WindowThumbnail {
    fn drop(&mut self) {
        if self.handle != 0 {
            unsafe {
                let _ = DwmUnregisterThumbnail(self.handle);
            }
            self.handle = 0;
            LIVE_COUNT.fetch_sub(1, Ordering::Relaxed);
        }
    }
}
