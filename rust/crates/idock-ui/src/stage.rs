use crate::gallery::WindowGalleryState;
use idock_core::layout::PixelRect;
use idock_win32::thumbnail::WindowThumbnail;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::{
    CreatePolyPolygonRgn, DeleteObject, HGDIOBJ, SetWindowRgn, WINDING,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::w;

pub struct StageBackdrop {
    hwnd: HWND,
    thumbnails: Vec<Option<WindowThumbnail>>,
}

impl Drop for StageBackdrop {
    fn drop(&mut self) {
        self.thumbnails.clear();
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

impl StageBackdrop {
    pub fn create(exclude: bool) -> Option<Self> {
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOPMOST
                    | WS_EX_TRANSPARENT,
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
            .ok()?
        };
        if exclude {
            let _ = idock_glass::capture::exclude_window_from_capture(hwnd.0 as isize);
        }
        Some(Self {
            hwnd,
            thumbnails: Vec::new(),
        })
    }

    pub fn bind(&mut self, state: &mut WindowGalleryState) {
        state.stage_live.clear();
        self.thumbnails.resize_with(state.cards.len(), || None);
        for (card, slot) in state.cards.iter().zip(&mut self.thumbnails) {
            if card.preview.is_some() && !card.window.minimized {
                *slot = None;
            } else if !slot.as_ref().is_some_and(|t| t.matches(&card.window)) {
                *slot = WindowThumbnail::attach(
                    self.hwnd.0 as isize,
                    &card.window,
                    PixelRect::new(0, 0, 4, 4),
                    0.,
                );
            }
            state
                .stage_live
                .push(slot.as_ref().map(WindowThumbnail::size));
        }
    }

    pub fn place(&self, front: HWND, area: PixelRect) {
        unsafe {
            if self.thumbnails.iter().all(Option::is_none) {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            } else {
                let _ = SetWindowPos(
                    self.hwnd,
                    Some(front),
                    area.left,
                    area.top,
                    area.width(),
                    area.height(),
                    SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER,
                );
            }
        }
    }

    pub fn update(
        &self,
        state: &WindowGalleryState,
        scale: f64,
        pose: crate::motion_fx::MotionPose,
        (width, height): (f32, f32),
    ) {
        let mut points = Vec::new();
        let mut counts = Vec::new();
        for &(i, slot) in &state.thumb_slots {
            let tx = |x: f32| (x - width / 2.) * pose.scale + width / 2. + pose.offset_x;
            let ty = |y: f32| (y - height / 2.) * pose.scale + height / 2. + pose.offset_y;
            let rect = state.thumbnail_pixel_rect(
                windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F {
                    left: tx(slot.left),
                    right: tx(slot.right),
                    top: ty(slot.top),
                    bottom: ty(slot.bottom),
                },
                scale,
            );
            let shape = outline(rect, scale);
            counts.push(shape.len() as i32);
            points.extend(shape);
            if let Some(thumb) = &self.thumbnails[i] {
                thumb.update(rect, pose.opacity);
            }
        }

        if !counts.is_empty() {
            unsafe {
                let mask = CreatePolyPolygonRgn(points.as_ptr(), &counts, WINDING);
                // Windows takes ownership only on success.
                if !mask.is_invalid() && SetWindowRgn(self.hwnd, Some(mask), true) == 0 {
                    let _ = DeleteObject(HGDIOBJ(mask.0));
                }
            }
        }
    }
}

fn outline(r: PixelRect, scale: f64) -> Vec<POINT> {
    let w = r.width().max(1) as f32;
    let h = r.height().max(1) as f32;
    let radius = (crate::gallery::STAGE_RADIUS * scale as f32).min(w.min(h) * 0.4);
    let mut points = Vec::with_capacity(28);
    for (corner, (x, y)) in [
        (w - radius, radius),
        (w - radius, h - radius),
        (radius, h - radius),
        (radius, radius),
    ]
    .into_iter()
    .enumerate()
    {
        for step in 0..=6 {
            let a = (corner as f32 - 1. + step as f32 / 6.) * std::f32::consts::FRAC_PI_2;
            let dx = x + (radius - 0.8).max(0.) * a.cos();
            points.push(POINT {
                x: r.left + dx.round() as i32,
                y: r.top + (y + (radius - 0.8).max(0.) * a.sin()).round() as i32,
            });
        }
    }
    points
}

#[test]
fn rounded_stage_mask_stays_inside_horizontal_bounds() {
    for scale in [1., 1.25, 1.5, 2.] {
        let r = PixelRect::new(18, 32, 154, 128);
        let pts = outline(r, scale);
        assert!(pts.iter().all(|p| p.y >= r.top && p.y <= r.bottom));
        assert!(pts.iter().all(|p| p.x >= r.left && p.x <= r.right));
        assert!(!pts.iter().any(|p| p.x == r.left && p.y == r.top));
    }
}
