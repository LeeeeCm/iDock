use crate::gallery::{GalleryHit, WindowGalleryState, stage_column, stage_row};
use idock_core::layout::PixelRect;
use idock_win32::thumbnail::WindowThumbnail;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::{
    CreatePolyPolygonRgn, DeleteObject, HGDIOBJ, SetWindowRgn, WINDING,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::w;

// DWM accepts only axis-aligned rectangles. Project adjacent source bands into the
// same columns as the bitmap renderer, below the independent glass/controls HWND.
const BANDS: i32 = 18;
pub struct StageBackdrop {
    hwnd: HWND,
    bands: Vec<Vec<WindowThumbnail>>,
}

impl Drop for StageBackdrop {
    fn drop(&mut self) {
        self.bands.clear();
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
            bands: Vec::new(),
        })
    }

    pub fn bind(&mut self, state: &mut WindowGalleryState) {
        state.stage_live.clear();
        self.bands.resize_with(state.cards.len(), Vec::new);
        for (card, bands) in state.cards.iter().zip(&mut self.bands) {
            if card.preview.is_some() && !card.window.minimized {
                bands.clear();
            } else if !bands.first().is_some_and(|b| b.matches(&card.window)) {
                bands.clear();
                for _ in 0..BANDS {
                    let Some(t) = WindowThumbnail::attach(
                        self.hwnd.0 as isize,
                        &card.window,
                        PixelRect::new(0, 0, 4, 4),
                        0.,
                    ) else {
                        bands.clear();
                        break;
                    };
                    bands.push(t);
                }
            }
            state.stage_live.push(bands.first().map(WindowThumbnail::size));
        }
    }

    pub fn place(&self, front: HWND, area: PixelRect) {
        unsafe {
            if self.bands.iter().all(Vec::is_empty) {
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
        // Clip all bands to one projected silhouette per card. Individual rectangular
        // thumbnail edges stay behind the antialiased rim on the foreground surface.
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
            let row = stage_row(i, state.cards.len());
            let hover = matches!(state.hovered,Some(GalleryHit::Card(k) | GalleryHit::CloseCard(k)) if k==i);
            let column = |x: f32| stage_column(x, row, state.stage_right_side, hover);
            let shape = outline(rect, scale, row, state.stage_right_side, hover);
            counts.push(shape.len() as i32);
            points.extend(shape);
            let Some((sw, sh)) = state.stage_live[i] else { continue };
            let edge = |n: i32| {
                let dx = (rect.width() * n + BANDS / 2) / BANDS;
                let u = column(dx as f32 / rect.width().max(1) as f32).0;
                let sx = match n {
                    0 => 0,
                    BANDS => sw,
                    _ => (sw as f32 * u).round() as i32,
                };
                (rect.left + dx, sx)
            };
            for (j, thumb) in self.bands[i].iter().enumerate() {
                let (x0, s0) = edge(j as i32);
                let (x1, s1) = edge(j as i32 + 1);
                let (_, top, h) =
                    column(((x0 + x1) as f32 / 2. - rect.left as f32) / rect.width() as f32);
                let y0 = rect.top + (rect.height() as f32 * top).round() as i32;
                let y1 = rect.top + (rect.height() as f32 * (top + h)).round() as i32;
                thumb.project(
                    PixelRect::new(s0, 0, s1, sh),
                    PixelRect::new(x0, y0, x1, y1),
                    pose.opacity,
                );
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

fn outline(r: PixelRect, scale: f64, row: f32, right: bool, hover: bool) -> Vec<POINT> {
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
            let (_, top, height) = stage_column(dx / w, row, right, hover);
            points.push(POINT {
                x: r.left + dx.round() as i32,
                y: r.top
                    + (h * top + (y + (radius - 0.8).max(0.) * a.sin()) * height).round() as i32,
            });
        }
    }
    points
}

#[test]
fn rounded_stage_mask_stays_inside_horizontal_bounds() {
    for scale in [1., 1.25, 1.5, 2.] {
        let r = PixelRect::new(18, 32, 154, 128);
        for side in [false, true] {
            let pts = outline(r, scale, 1., side, false);
            assert!(pts.iter().all(|p| p.x >= r.left && p.x <= r.right));
            assert!(!pts.iter().any(|p| p.x == r.left && p.y == r.top));
        }
    }
}
