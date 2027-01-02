use idock_core::layout::{GalleryMode, PixelRect, gallery_metrics};
use idock_core::motion::Spring;
use idock_core::preferences::{DesktopPreferences, Finish};
use idock_glass::palette::{Rgba, ThemePalette};
use idock_win32::shell_artwork::IconBitmap;
use idock_win32::windows_api::WindowRef;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{
    D2D1_ROUNDED_RECT, ID2D1Bitmap, ID2D1RenderTarget,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
};
use windows_core::Result;

use crate::device::{FontFace, FontWeight, GraphicsDevice, d2d_color};
use crate::dock_window::draw_icon_bitmap;
use crate::glass_renderer::{GlassDrawParams, draw_glass_panel};
use crate::panels::draw_text_aligned;
use crate::vector_art;
use crate::widgets;

#[derive(Debug, Clone)]
pub struct GalleryCardItem {
    pub window: WindowRef,
    pub app_name: String,
    pub icon: Option<IconBitmap>,
    /// Optional asynchronous `PrintWindow` snapshot used by Stage Manager.
    pub preview: Option<IconBitmap>,
}

/// Application-level group for macOS-style `Alt+Tab` HUD and persistent `Stage Manager` stack counts.
#[derive(Debug, Clone)]
pub struct SwitchAppGroup {
    pub app_id: String,
    pub app_name: String,
    pub icon: Option<IconBitmap>,
    pub windows: Vec<GalleryCardItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GalleryHit {
    Backdrop,
    Dismiss,
    AppGroup(usize),
    CloseAppWindow(usize),
    Card(usize),
    CloseCard(usize),
    ExpandGroup(usize),
    PrevPage,
    NextPage,
}

/// Complete macOS-grade WindowGallery renderer supporting 4 distinct visual architectures,
/// all faithfully inheriting the user's chosen `prefs.finish` (Liquid Glass / Frost / Black / Clear):
/// - `Preview`: Compact live-glass preview sheet anchored directly above the hovered Dock icon.
/// - `Switch`: macOS `Cmd+Tab` floating glass icon-strip HUD with spring-sliding squircle highlight
///   and expandable App Exposé live-thumbnail strip (`↑`/`↓`).
/// - `Overview`: macOS Mission Control full-screen veil, floating live-glass top pill, airy live
///   thumbnail cards with a separate icon and title row and luminous selection rings.
/// - `Stage`: macOS persistent Stage Manager — frameless flat window cards
///   floating directly on the desktop edge with stacked multi-window deck peeks, user-finish
///   specular glass rims, and signature floating 30×30 real app icons at the bottom-left corner.
pub struct WindowGalleryState {
    pub mode: GalleryMode,
    pub heading: String,
    pub cards: Vec<GalleryCardItem>,
    pub app_groups: Vec<SwitchAppGroup>,
    pub selected: usize,
    pub selected_app: usize,
    pub show_app_windows: bool,
    pub switch_pill_x: Spring,
    pub switch_pill_init: bool,
    // Rasterize once per rail presentation. Direct2D scales the padded frames during hover.
    pub(crate) stage_frames: [Option<(bool, bool, IconBitmap)>; 5],
    pub(crate) stage_backs: [Option<IconBitmap>; 5],
    stage_reduced: bool,
    stage_caption: Option<usize>,
    pub stage_focus: [Spring; 5],
    pub stage_right_side: bool,
    pub stage_live: Vec<Option<(i32, i32)>>,
    pub page: usize,
    pub hover_motion: crate::motion_fx::HoverMotion<GalleryHit>,
    pub hovered: Option<GalleryHit>,
    pub hits: Vec<(GalleryHit, D2D_RECT_F)>,
    /// Physical DIP rects where live `DwmRegisterThumbnail` destinations should be positioned.
    pub thumb_slots: Vec<(usize, D2D_RECT_F)>,
}

impl Default for WindowGalleryState {
    fn default() -> Self {
        Self {
            mode: GalleryMode::Preview,
            heading: String::new(),
            cards: Vec::new(),
            app_groups: Vec::new(),
            selected: 0,
            selected_app: 0,
            show_app_windows: false,
            switch_pill_x: Spring::new(0.0),
            switch_pill_init: false,
            stage_backs: Default::default(),
            stage_frames: Default::default(),
            stage_reduced: false,
            stage_caption: None,
            stage_focus: Default::default(),
            stage_right_side: false,
            stage_live: Vec::new(),
            page: 0,
            hover_motion: Default::default(),
            hovered: None,
            hits: Vec::new(),
            thumb_slots: Vec::new(),
        }
    }
}

fn draw_app_art(
    dev: &GraphicsDevice,
    rt: &ID2D1RenderTarget,
    rect: D2D_RECT_F,
    app_name: &str,
    icon: Option<&IconBitmap>,
) -> Result<()> {
    if let Some(bmp) = icon {
        draw_icon_bitmap(rt, rect, bmp)
    } else if app_name == "文件资源管理器" || app_name.eq_ignore_ascii_case("File Explorer") {
        vector_art::draw_files_art(&dev.d2d_factory, rt, rect)
    } else {
        vector_art::draw_default_art(dev, rt, rect, app_name)
    }
}

/// Synthesizes a Windows-style miniature window preview matching the user's selected
/// `Finish` when a background window is minimized or hasn't finished its first `PrintWindow` capture.
fn synth_window_glass_fallback(
    w: u32,
    h: u32,
    finish: Finish,
    light_panel: bool,
) -> IconBitmap {
    let mut bgra = vec![0u8; (w * h * 4) as usize];
    let (top_r, top_g, top_b, bot_r, bot_g, bot_b, bar_r, bar_g, bar_b, alpha) = match finish {
        Finish::Liquid => {
            if light_panel {
                (238.0, 243.0, 252.0, 214.0, 224.0, 240.0, 248.0, 251.0, 255.0, 228u8)
            } else {
                (44.0, 56.0, 78.0, 28.0, 36.0, 54.0, 58.0, 72.0, 96.0, 224u8)
            }
        }
        Finish::Frost => (240.0, 244.0, 250.0, 224.0, 230.0, 240.0, 248.0, 250.0, 254.0, 236u8),
        Finish::Black => (32.0, 38.0, 50.0, 18.0, 22.0, 30.0, 42.0, 48.0, 62.0, 240u8),
        Finish::Clear => {
            if light_panel {
                (244.0, 247.0, 252.0, 230.0, 236.0, 246.0, 252.0, 254.0, 255.0, 198u8)
            } else {
                (38.0, 46.0, 62.0, 26.0, 32.0, 46.0, 50.0, 60.0, 78.0, 192u8)
            }
        }
    };
    let bar_h = (h / 6).clamp(16, 26);
    let side_w = w / 4;
    for y in 0..h {
        let v = y as f32 / h.max(1) as f32;
        for x in 0..w {
            let u = x as f32 / w.max(1) as f32;
            let (mut r, mut g, mut b) = if y < bar_h {
                (bar_r, bar_g, bar_b)
            } else {
                (
                    top_r + (bot_r - top_r) * v,
                    top_g + (bot_g - top_g) * v,
                    top_b + (bot_b - top_b) * v,
                )
            };
            // Subtle sidebar split + content placeholder lines for the placeholder
            if y >= bar_h && x < side_w {
                r *= 0.94;
                g *= 0.95;
                b *= 0.97;
            }
            // Delicate diagonal glass sheen for Liquid/Frost
            if matches!(finish, Finish::Liquid | Finish::Frost) {
                let sheen = (1.0 - (u * 0.7 + v * 0.7)).clamp(0.0, 1.0) * 14.0;
                r = (r + sheen).min(255.0);
                g = (g + sheen).min(255.0);
                b = (b + sheen).min(255.0);
            }
            let a = alpha as f32 / 255.0;
            let idx = ((y * w + x) * 4) as usize;
            bgra[idx] = (b * a).round().clamp(0.0, 255.0) as u8;
            bgra[idx + 1] = (g * a).round().clamp(0.0, 255.0) as u8;
            bgra[idx + 2] = (r * a).round().clamp(0.0, 255.0) as u8;
            bgra[idx + 3] = alpha;
        }
    }
    // Windows caption symbols, right-aligned. These are decorative, not hit targets.
    let ink = if bar_r > 128.0 { 48 } else { 235 };
    for (i, offset) in [46, 28, 10].into_iter().enumerate() {
        for dy in -3i32..=3 {
            for dx in -3i32..=3 {
                let stroke = match i {
                    0 => dy == 0,
                    1 => dx.abs() == 3 || dy.abs() == 3,
                    _ => dx.abs() == dy.abs(),
                };
                let x = w as i32 - offset + dx;
                let y = (bar_h / 2) as i32 + dy;
                if stroke && (0..w as i32).contains(&x) && (0..h as i32).contains(&y) {
                    let idx = ((y as u32 * w + x as u32) * 4) as usize;
                    bgra[idx..idx + 4].copy_from_slice(&[ink, ink, ink, 255]);
                }
            }
        }
    }
    IconBitmap { width: w, height: h, bgra: bgra.into() }
}

// Use native capitalization when the title is just the app name, never a document title.
fn stage_label(item: &GalleryCardItem) -> &str {
    let compact = |s: &str| s.chars().filter(|c|c.is_alphanumeric()).collect::<String>().to_lowercase();
    let title = item.window.title.trim();
    if !title.is_empty() && compact(title) == compact(&item.app_name) { title } else { &item.app_name }
}

const STAGE_WIDTH: f32 = 124.;
const STAGE_HEIGHT: f32 = 102.;
const STAGE_GAP: f32 = 34.;
const STAGE_CAPTION_GAP: f32 = 5.;
const STAGE_CAPTION_HEIGHT: f32 = 19.;
const STAGE_PITCH: f32 = STAGE_HEIGHT + STAGE_GAP;
pub(crate) const STAGE_RADIUS: f32 = 3.;

/// The projected surface is exactly the fitted source, with no enclosing plate.
fn stage_fit(sw: f32, sh: f32, width: f32, height: f32) -> (f32, f32) {
    let scale = (width / sw).min(height / sh);
    (sw * scale, sh * scale)
}

const STAGE_ZOOM: f32 = 0.14;

fn stage_spacing(height: f32, content: f32, count: usize) -> (f32, f32) {
    // Keep the first shadow and the final caption inside a short rail.
    let gaps = count.saturating_sub(1) as f32;
    let gap = ((height - content - 50.) / gaps.max(1.)).clamp(STAGE_GAP, 40.);
    ((height - content - gap * gaps) * 0.5 - 9., gap)
}

#[test]
fn stage_caption_and_close_fit_on_short_rails() {
    for count in 1..=5 {
        let height = STAGE_PITCH * count as f32 + 16.;
        for h in [62., 90., STAGE_HEIGHT] {
            let (top, gap) = stage_spacing(height, h * count as f32, count);
            for i in 0..count {
                let y = top + i as f32 * (h + gap);
                let card = stage_rect(26., y, STAGE_WIDTH, h, 1.);
                assert!(card.top >= 0. && card.left > 16. && card.right + 16. < STAGE_WIDTH + 52.);
                let bottom = card.bottom + STAGE_CAPTION_GAP + STAGE_CAPTION_HEIGHT;
                assert!(bottom < height && bottom < y + h + gap);
                assert!((card.right - card.left - STAGE_WIDTH * 1.14).abs() < 0.001);
            }
        }
    }
}

fn stage_rect(x: f32, y: f32, w: f32, h: f32, progress: f32) -> D2D_RECT_F {
    let grow = STAGE_ZOOM * progress * 0.5;
    D2D_RECT_F {
        left: x - w * grow, top: y - h * grow,
        right: x + w + w * grow, bottom: y + h + h * grow,
    }
}

const STAGE_BADGE_SIZE: f32 = 30.;
const STAGE_BADGE_OVERHANG: f32 = 3.;

fn stage_badge(card: D2D_RECT_F) -> D2D_RECT_F {
    let left = card.left - 7.;
    let bottom = card.bottom + STAGE_BADGE_OVERHANG;
    D2D_RECT_F { left, top: bottom - STAGE_BADGE_SIZE, right: left + STAGE_BADGE_SIZE, bottom }
}

#[test]
fn badge_stays_on_lower_left_during_zoom() {
    for progress in [0., 0.5, 1.] {
        let card = stage_rect(26., 42., 124., 70., progress);
        let badge = stage_badge(card);
        assert!((badge.bottom - card.bottom - 3.).abs() < 0.001);
        assert!((card.bottom - badge.top - 27.).abs() < 0.001);
        assert_eq!(badge.left, card.left - 7.);
        assert!((badge.right - card.left - 23.).abs() < 0.001);
    }
}

fn render_stage_card(
    src: &IconBitmap,
    hollow: bool,
    out_w: u32,
    out_h: u32,
    right_side: bool,
    hovered: bool,
    dim_back: bool,
    finish: Finish,
    light_panel: bool,
) -> IconBitmap {
    let pad = 12u32;
    let total_w = out_w + pad * 2;
    let total_h = out_h + pad * 2;
    let mut dst = vec![0u8; (total_w * total_h * 4) as usize];

    let cw = out_w as f32;
    let ch = out_h as f32;
    let radius = STAGE_RADIUS.min(ch * 0.4).min(cw * 0.4);
    let sw = src.width.max(1) as f32;
    let sh = src.height.max(1) as f32;
    let sw_u = src.width as usize;
    let sh_u = src.height as usize;

    // Signed distance to rounded rectangle in `[0, cw] x [0, ch]`
    let rounded_sdf = |ux: f32, vy: f32| -> f32 {
        let hx = cw * 0.5 - radius;
        let hy = ch * 0.5 - radius;
        let qx = (ux - cw * 0.5).abs() - hx;
        let qy = (vy - ch * 0.5).abs() - hy;
        qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius
    };

    let rim_col: (f32, f32, f32, f32) = if hovered {
        match finish {
            Finish::Liquid => (255.0, 255.0, 255.0, 0.82),
            Finish::Frost => (255.0, 255.0, 255.0, 0.78),
            Finish::Black => (148.0, 198.0, 255.0, 0.75),
            Finish::Clear => (255.0, 255.0, 255.0, 0.72),
        }
    } else {
        match finish {
            Finish::Liquid => (255.0, 255.0, 255.0, if light_panel { 0.62 } else { 0.46 }),
            Finish::Frost => (255.0, 255.0, 255.0, 0.54),
            Finish::Black => (255.0, 255.0, 255.0, 0.24),
            Finish::Clear => (255.0, 255.0, 255.0, 0.34),
        }
    };
    let dim_mul = if dim_back { 0.82f32 } else { 1.0f32 };

    for py in 0..total_h {
        let ly = py as f32 - pad as f32 + 0.5;
        for px in 0..total_w {
            let lx = px as f32 - pad as f32 + 0.5;

            // 1. Soft multi-layer macOS drop shadow (offset down by +4px, slight inward shift)
            let sh_dx = if right_side { -1.0 } else { 1.0 };
            let sh_sdf = rounded_sdf(lx - sh_dx, ly - 3.0);
            let mut out_r = 0.0f32;
            let mut out_g = 0.0f32;
            let mut out_b = 0.0f32;
            let mut out_a = 0.0f32;
            if sh_sdf < 11.0 {
                let s = ((11.0 - sh_sdf) / 11.0).clamp(0.0, 1.0);
                let contact = (1. - sh_sdf.max(0.) / 4.).max(0.);
                out_a = (0.17 * s * s + 0.11 * contact * contact)
                    * if hovered { 1.15 } else if dim_back { 0.68 } else { 1. };
            }

            let v_card = ly / ch;
            let sdf = rounded_sdf(lx, ly);
            if sdf <= 0.75 {
                let cov = (0.5 - sdf * 0.82).clamp(0., 1.);
                // Bilinear sample from `src`
                let fx = (lx / cw * (sw - 1.0)).clamp(0.0, sw - 1.0);
                let fy = (v_card * (sh - 1.0)).clamp(0.0, sh - 1.0);
                let x0 = fx.floor() as usize;
                let y0 = fy.floor() as usize;
                let x1 = (x0 + 1).min(sw_u - 1);
                let y1 = (y0 + 1).min(sh_u - 1);
                let tx = fx - x0 as f32;
                let ty = fy - y0 as f32;
                let sample = |x: usize, y: usize| -> (f32, f32, f32, f32) {
                    let i = (y * sw_u + x) * 4;
                    (
                        src.bgra[i + 2] as f32,
                        src.bgra[i + 1] as f32,
                        src.bgra[i] as f32,
                        src.bgra[i + 3] as f32 / 255.0,
                    )
                };
                let c00 = sample(x0, y0);
                let c10 = sample(x1, y0);
                let c01 = sample(x0, y1);
                let c11 = sample(x1, y1);
                let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
                let bilerp = |idx_fn: fn((f32, f32, f32, f32)) -> f32| {
                    let top = lerp(idx_fn(c00), idx_fn(c10), tx);
                    let bot = lerp(idx_fn(c01), idx_fn(c11), tx);
                    lerp(top, bot, ty)
                };
                let mut sr = bilerp(|c| c.0) * dim_mul;
                let mut sg = bilerp(|c| c.1) * dim_mul;
                let mut sb = bilerp(|c| c.2) * dim_mul;
                let mut sa = bilerp(|c| c.3);

                if matches!(finish, Finish::Liquid | Finish::Frost) && v_card < 0.25 {
                    let gloss = (1.0 - v_card / 0.25) * 8.0 * sa;
                    sr = (sr + gloss).min(255.0);
                    sg = (sg + gloss).min(255.0);
                    sb = (sb + gloss).min(255.0);
                }

                // Crisp anti-aliased specular perimeter rim (`-1.5..0.5` SDF band)
                if sdf > -1.55 {
                    let rim_band = (1.0 - ((sdf + 0.45).abs() / 1.1)).clamp(0.0, 1.0);
                    // Brighter specular catchlight along the top & screen-edge rim
                    let edge_boost = if v_card < 0.5 { 1.15 } else { 0.72 };
                    let ra = (rim_col.3 * rim_band * edge_boost * 0.68).clamp(0.0, 1.0);
                    sr = sr * (1.0 - ra) + rim_col.0 * ra;
                    sg = sg * (1.0 - ra) + rim_col.1 * ra;
                    sb = sb * (1.0 - ra) + rim_col.2 * ra;
                    sa = sa.max(ra);
                }

                // Premultiplied alpha composite card over drop shadow
                if hollow { out_a *= 1. - cov; }
                let card_a = sa * cov;
                let inv = 1.0 - card_a;
                out_r = sr * cov + out_r * inv;
                out_g = sg * cov + out_g * inv;
                out_b = sb * cov + out_b * inv;
                out_a = card_a + out_a * inv;
            }

            let di = ((py * total_w + px) * 4) as usize;
            let a_u8 = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
            dst[di] = out_b.round().clamp(0.0, a_u8 as f32) as u8;
            dst[di + 1] = out_g.round().clamp(0.0, a_u8 as f32) as u8;
            dst[di + 2] = out_r.round().clamp(0.0, a_u8 as f32) as u8;
            dst[di + 3] = a_u8;
        }
    }

    IconBitmap {
        width: total_w,
        height: total_h,
        bgra: dst.into(),
    }
}

impl WindowGalleryState {
    pub fn close_target(&self, hit: GalleryHit) -> Option<WindowRef> {
        let card = match hit {
            GalleryHit::CloseAppWindow(i) if self.mode == GalleryMode::Switch => {
                self.app_groups.get(i)?.windows.first()?
            }
            GalleryHit::CloseCard(i) => self.cards.get(i)?,
            _ => return None,
        };
        Some(card.window.clone())
    }

    pub fn show_header_dismiss(&self) -> bool {
        !matches!(self.mode, GalleryMode::Preview | GalleryMode::Switch | GalleryMode::Stage)
    }

    pub fn title_strip_at_top(&self) -> bool {
        self.mode == GalleryMode::Preview
    }

    pub fn close_glyph_size(&self) -> f32 {
        if self.mode == GalleryMode::Stage {
            12.0
        } else {
            11.0
        }
    }

    /// Separate springs preserve velocity when crossing rows or reversing mid-flight.
    pub fn step_stage_focus(&mut self, dt: f64, reduced: bool) -> bool {
        if let Some(GalleryHit::Card(i) | GalleryHit::CloseCard(i)) = self.hovered {
            self.stage_caption = Some(i);
        }
        self.stage_reduced = reduced;
        let mut moving = false;
        for (i, spring) in self.stage_focus.iter_mut().enumerate() {
            let active = matches!(self.hovered, Some(GalleryHit::Card(k) | GalleryHit::CloseCard(k)) if i == k);
            if reduced {
                *spring = Spring::default();
            } else {
                moving |= spring.step(if active { 1. } else { 0. }, dt, if active { 32. } else { 38. });
            }
        }
        moving
    }

    /// Steps the sliding macOS `Alt+Tab` selection squircle spring; returns true while moving.
    pub fn step_animations(&mut self, dt: f64, reduced_motion: bool) -> bool {
        if self.mode != GalleryMode::Switch || self.app_groups.is_empty() {
            return false;
        }
        let target = self.selected_app as f64;
        if reduced_motion || !self.switch_pill_init {
            self.switch_pill_x.position = target;
            self.switch_pill_x.velocity = 0.0;
            self.switch_pill_init = true;
            return false;
        }
        self.switch_pill_x.step(target, dt, 34.0)
    }

    /// Computes exact DIP HWND dimensions so `Preview`, `Stage`, and `Switch` are compact popups!
    pub fn compute_sheet_size(&self, work_w: f64, work_h: f64) -> (f32, f32) {
        match self.mode {
            GalleryMode::Switch => {
                let count = self.app_groups.len().max(self.cards.len()).clamp(1, 9);
                let slot_w = 92.0f32;
                let row_w = (count as f32) * slot_w + 40.0;
                let max_w = (work_w as f32 - 80.0).max(320.0);
                let w = row_w.clamp(280.0, max_w);
                let base_h = 158.0f32;
                let win_strip_h = if self.show_app_windows && !self.cards.is_empty() {
                    168.0
                } else {
                    0.0
                };
                (w + 32.0, base_h + win_strip_h + 32.0)
            }
            GalleryMode::Stage => {
                let max_visible = ((work_h as f32 - 120.0) / 130.0).floor().clamp(1.0, 5.0) as usize;
                let visible = self.cards.len().min(max_visible).max(1);
                let h = (visible as f32) * STAGE_PITCH + 16.;
                (STAGE_WIDTH + 52., h.min((work_h as f32 - 64.0).max(150.0)))
            }
            GalleryMode::Preview | GalleryMode::Overview => {
                let metrics = gallery_metrics(self.mode, self.cards.len(), work_w, work_h);
                let page_size = (metrics.columns * metrics.rows).max(1);
                let page_count = self.cards.len().div_ceil(page_size).max(1);
                let page = self.page.min(page_count - 1);
                let start = page * page_size;
                let visible_len = (self.cards.len().saturating_sub(start)).min(page_size);

                let grid_w = (metrics.columns as f32) * (metrics.cell_width as f32);
                let used_rows = visible_len.div_ceil(metrics.columns).max(1);
                let grid_h = (used_rows as f32) * (metrics.cell_height as f32);
                let sheet_w = (grid_w + 26.0).max(200.0);
                let header_h = if !self.heading.is_empty() || self.show_header_dismiss() {
                    34.0
                } else {
                    0.0
                };
                let pager_h = if page_count > 1 { 34.0 } else { 0.0 };
                let sheet_h = header_h + grid_h + pager_h + 24.0;
                (sheet_w + 24.0, sheet_h + 24.0)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        dev: &GraphicsDevice,
        rt: &ID2D1RenderTarget,
        width: f32,
        height: f32,
        work_w: f64,
        work_h: f64,
        prefs: &DesktopPreferences,
        system_light: bool,
        high_contrast: bool,
        dark_ink: Option<bool>,
        live_bmp: Option<&ID2D1Bitmap>,
    ) -> Result<()> {
        self.hits.clear();
        self.thumb_slots.clear();

        match self.mode {
            GalleryMode::Switch => {
                self.render_macos_switch(dev, rt, width, height, prefs, system_light, high_contrast, dark_ink, live_bmp)
            }
            GalleryMode::Overview => {
                self.render_macos_overview(dev, rt, width, height, work_w, work_h, prefs, system_light, high_contrast, dark_ink, live_bmp)
            }
            GalleryMode::Stage => {
                self.render_stage(dev, rt, width, height, prefs, system_light, high_contrast)
            }
            GalleryMode::Preview => {
                self.render_preview_sheet(dev, rt, width, height, work_w, work_h, prefs, system_light, high_contrast, dark_ink, live_bmp)
            }
        }
    }

    /// macOS `Cmd+Tab` floating glass HUD capsule inheriting `prefs.finish` (Liquid Glass / Frost /
    /// Black / Clear) with spring-sliding squircle highlight and expandable App Exposé (`↑`/`↓`).
    #[allow(clippy::too_many_arguments)]
    fn render_macos_switch(
        &mut self,
        dev: &GraphicsDevice,
        rt: &ID2D1RenderTarget,
        width: f32,
        height: f32,
        prefs: &DesktopPreferences,
        system_light: bool,
        high_contrast: bool,
        dark_ink: Option<bool>,
        live_bmp: Option<&ID2D1Bitmap>,
    ) -> Result<()> {
        let light_panel = prefs.is_light_panel(system_light);
        let pal = if let Some(dark) = dark_ink {
            ThemePalette::glass_ink(dark, true)
        } else if prefs.finish == Finish::Frost || light_panel {
            ThemePalette::LIGHT
        } else {
            ThemePalette::DARK
        };
        let pad = 16.0f32;
        let sheet = D2D_RECT_F {
            left: pad,
            top: pad,
            right: (width - pad).max(pad + 120.0),
            bottom: (height - pad).max(pad + 120.0),
        };
        draw_glass_panel(
            &dev.d2d_factory,
            rt,
            &GlassDrawParams {
                bounds: sheet,
                corner_radius: 28.0,
                shadow_radius: 16.0,
                finish: prefs.finish,
                dense: true,
                panel: true,
                flat: false,
                light_panel,
                high_contrast,
                live_bitmap: live_bmp,
                rim: None,
                glint: None,
            },
        )?;

        let groups = self.app_groups.clone();
        if groups.is_empty() {
            return Ok(());
        }
        let max_slots = ((sheet.right - sheet.left - 32.0) / 92.0).floor().clamp(1.0, 9.0) as usize;
        let total = groups.len();
        let page_start = if total <= max_slots {
            0
        } else {
            self.selected_app
                .saturating_sub(max_slots / 2)
                .min(total - max_slots)
        };
        let visible = (total - page_start).min(max_slots);
        let slot_w = 92.0f32;
        let row_w = (visible as f32) * slot_w;
        let start_x = (sheet.left + sheet.right - row_w) * 0.5;
        let row_top = sheet.top + 18.0;

        // Snap the sliding selection squircle on frame 0 so it never starts misaligned at slot 0!
        if !self.switch_pill_init {
            self.switch_pill_x = Spring::new(self.selected_app as f64);
            self.switch_pill_init = true;
        }
        let sel_local = (self.switch_pill_x.position as f32 - page_start as f32)
            .clamp(0.0, (visible.saturating_sub(1)) as f32);
        let pill_cx = start_x + (sel_local + 0.5) * slot_w;
        let pill_r = D2D_RECT_F {
            left: pill_cx - 42.0,
            top: row_top,
            right: pill_cx + 42.0,
            bottom: row_top + 84.0,
        };
        let pill_bg = if pal.ink.r < 128 {
            Rgba::from_argb(0x2818_2438)
        } else {
            Rgba::from_argb(0x36FF_FFFF)
        };
        let pill_bd = if pal.ink.r < 128 {
            Rgba::from_argb(0x5518_2438)
        } else {
            Rgba::from_argb(0x66FF_FFFF)
        };
        let pb = unsafe { rt.CreateSolidColorBrush(&d2d_color(pill_bg), None)? };
        let pbd = unsafe { rt.CreateSolidColorBrush(&d2d_color(pill_bd), None)? };
        let prr = D2D1_ROUNDED_RECT { rect: pill_r, radiusX: 18.0, radiusY: 18.0 };
        unsafe {
            rt.FillRoundedRectangle(&prr, &pb);
            rt.DrawRoundedRectangle(&prr, &pbd, 1.25, None);
        }

        for slot in 0..visible {
            let g_idx = page_start + slot;
            let grp = &groups[g_idx];
            let cx = start_x + (slot as f32 + 0.5) * slot_w;
            let hit_r = D2D_RECT_F {
                left: cx - 42.0,
                top: row_top,
                right: cx + 42.0,
                bottom: row_top + 84.0,
            };
            self.hits.push((GalleryHit::AppGroup(g_idx), hit_r));
            let hover = self.hover_motion.amount(GalleryHit::AppGroup(g_idx))
                .max(self.hover_motion.amount(GalleryHit::CloseAppWindow(g_idx)));
            if hover > 0. && g_idx != self.selected_app {
                let mut tint = pal.hover;
                tint.a = (tint.a as f32 * hover).round() as u8;
                let hb = unsafe { rt.CreateSolidColorBrush(&d2d_color(tint), None)? };
                unsafe {
                    rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: hit_r, radiusX: 18.0, radiusY: 18.0 }, &hb);
                }
            }
            let icon_sz = if g_idx == self.selected_app { 62. } else { 56. + 3. * hover };
            let ir = D2D_RECT_F {
                left: cx - icon_sz * 0.5,
                top: row_top + (84.0 - icon_sz) * 0.5,
                right: cx + icon_sz * 0.5,
                bottom: row_top + (84.0 + icon_sz) * 0.5,
            };
            draw_app_art(dev, rt, ir, &grp.app_name, grp.icon.as_ref())?;
            let close = GalleryHit::CloseAppWindow(g_idx);
            if self.hovered == Some(GalleryHit::AppGroup(g_idx)) || self.hovered == Some(close) {
                let r = D2D_RECT_F {
                    left: hit_r.right - 24., top: hit_r.top,
                    right: hit_r.right, bottom: hit_r.top + 24.,
                };
                self.hits.push((close, r));
                draw_floating_close(dev, rt, r, self.hovered == Some(close))?;
            }
            if grp.windows.len() > 1 {
                let br = D2D_RECT_F {
                    left: hit_r.right - 22.0,
                    top: hit_r.bottom - 20.0,
                    right: hit_r.right - 4.0,
                    bottom: hit_r.bottom - 4.0,
                };
                let bcol = Rgba::from_argb(0xCC24_6AC6);
                let bb = unsafe { rt.CreateSolidColorBrush(&d2d_color(bcol), None)? };
                unsafe {
                    rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: br, radiusX: 8.0, radiusY: 8.0 }, &bb);
                }
                let _ = draw_text_aligned(
                    dev,
                    rt,
                    &grp.windows.len().to_string(),
                    br,
                    10.5,
                    FontWeight::SemiBold,
                    Rgba::WHITE,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                );
            }
        }

        if let Some(cur) = groups.get(self.selected_app) {
            let label_y = row_top + 92.0;
            draw_text_aligned(
                dev,
                rt,
                &cur.app_name,
                D2D_RECT_F { left: sheet.left + 16.0, top: label_y, right: sheet.right - 16.0, bottom: label_y + 22.0 },
                15.0,
                FontWeight::SemiBold,
                pal.ink,
                DWRITE_TEXT_ALIGNMENT_CENTER,
            )?;
            let mut sub_col = pal.ink;
            sub_col.a = ((sub_col.a as f32) * 0.68).round() as u8;
            let sub = if self.show_app_windows {
                "↑ ↓ 选择窗口  ·  松开 Alt 切换".into()
            } else if cur.windows.len() > 1 {
                format!("{} 个窗口  ·  按 ↓ 展开  ·  松开 Alt 切换", cur.windows.len())
            } else if let Some(first) = cur.windows.first() && !first.window.title.is_empty() {
                first.window.title.clone()
            } else {
                "松开 Alt 切换到此应用".into()
            };
            draw_text_aligned(
                dev,
                rt,
                &sub,
                D2D_RECT_F { left: sheet.left + 20.0, top: label_y + 21.0, right: sheet.right - 20.0, bottom: label_y + 39.0 },
                11.5,
                FontWeight::Normal,
                sub_col,
                DWRITE_TEXT_ALIGNMENT_CENTER,
            )?;
        }

        // Optional App Exposé live DWM window strip (`↑`/`↓`)
        if self.show_app_windows && !self.cards.is_empty() {
            let strip_y = row_top + 138.0;
            let sep_b = unsafe { rt.CreateSolidColorBrush(&d2d_color(pal.hover), None)? };
            unsafe {
                rt.FillRectangle(
                    &D2D_RECT_F { left: sheet.left + 20.0, top: strip_y - 4.0, right: sheet.right - 20.0, bottom: strip_y - 3.0 },
                    &sep_b,
                );
            }
            let n = self.cards.len().min(4);
            let avail_w = (sheet.right - sheet.left - 32.0).max(180.0);
            let cw = (avail_w / n as f32).min(210.0);
            let ch = (sheet.bottom - strip_y - 12.0).clamp(96.0, 148.0);
            let gx0 = (sheet.left + sheet.right - cw * n as f32) * 0.5;
            for i in 0..n {
                let card = D2D_RECT_F {
                    left: gx0 + i as f32 * cw + 4.0,
                    top: strip_y + 4.0,
                    right: gx0 + (i + 1) as f32 * cw - 4.0,
                    bottom: strip_y + 4.0 + ch,
                };
                self.hits.push((GalleryHit::Card(i), card));
                let is_sel = i == self.selected;
                let hv = self.hover_motion.amount(GalleryHit::Card(i));
                widgets::draw_tool_button(
                    dev,
                    rt,
                    card,
                    "",
                    12.0,
                    FontWeight::Normal,
                    FontFace::Ui,
                    pal.ink,
                    pal.hover,
                    if is_sel { Some(pal.selection) } else { None },
                    hv,
                    12.0,
                )?;
                if is_sel {
                    let ab = unsafe { rt.CreateSolidColorBrush(&d2d_color(pal.accent), None)? };
                    unsafe {
                        rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: card, radiusX: 12.0, radiusY: 12.0 }, &ab, 1.8, None);
                    }
                }
                let thumb_r = D2D_RECT_F {
                    left: card.left + 6.0,
                    top: card.top + 6.0,
                    right: card.right - 6.0,
                    bottom: card.bottom - 26.0,
                };
                let tb = unsafe { rt.CreateSolidColorBrush(&d2d_color(Rgba::from_argb(0x360C_121E)), None)? };
                unsafe {
                    rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: thumb_r, radiusX: 8.0, radiusY: 8.0 }, &tb);
                }
                self.thumb_slots.push((i, thumb_r));
                let title = if self.cards[i].window.title.is_empty() {
                    &self.cards[i].app_name
                } else {
                    &self.cards[i].window.title
                };
                let close = GalleryHit::CloseCard(i);
                let close_r = D2D_RECT_F {
                    left: card.right - 27., right: card.right - 3.,
                    top: card.bottom - 26., bottom: card.bottom - 2.,
                };
                self.hits.push((close, close_r));
                let hover = self.hover_motion.amount(close);
                widgets::draw_tool_button(dev, rt, close_r, "\u{E711}", 11., FontWeight::Normal,
                    FontFace::Symbol, pal.ink, pal.hover, None, hover, 6.)?;
                draw_text_aligned(
                    dev,
                    rt,
                    title,
                    D2D_RECT_F { left: card.left + 8.0, top: card.bottom - 24.0, right: close_r.left - 3.0, bottom: card.bottom - 4.0 },
                    11.5,
                    FontWeight::Normal,
                    pal.ink,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                )?;
            }
        }

        Ok(())
    }

    /// macOS Mission Control (`Win+Tab`): matches the user's selected `prefs.finish` with a
    /// Glass header, live thumbnails and a separate application row.
    #[allow(clippy::too_many_arguments)]
    fn render_macos_overview(
        &mut self,
        dev: &GraphicsDevice,
        rt: &ID2D1RenderTarget,
        width: f32,
        height: f32,
        work_w: f64,
        work_h: f64,
        prefs: &DesktopPreferences,
        system_light: bool,
        high_contrast: bool,
        dark_ink: Option<bool>,
        live_bmp: Option<&ID2D1Bitmap>,
    ) -> Result<()> {
        let light_panel = prefs.is_light_panel(system_light);
        let veil_col = match prefs.finish {
            Finish::Frost => Rgba::from_argb(0x78D8_E2F2),
            Finish::Clear => Rgba::from_argb(if light_panel { 0x64EC_F1FA } else { 0x8C0D_1320 }),
            Finish::Black => Rgba::from_argb(0xBC08_0D16),
            Finish::Liquid => Rgba::from_argb(if light_panel { 0x6010_1828 } else { 0x9009_101E }),
        };
        let veil = unsafe { rt.CreateSolidColorBrush(&d2d_color(veil_col), None)? };
        unsafe {
            rt.FillRectangle(&D2D_RECT_F { left: 0.0, top: 0.0, right: width, bottom: height }, &veil);
        }
        let pill_pal = if let Some(dark) = dark_ink {
            ThemePalette::glass_ink(dark, true)
        } else if prefs.finish == Finish::Frost {
            ThemePalette::LIGHT
        } else {
            ThemePalette::DARK
        };
        let text_pal = if prefs.finish == Finish::Frost || (prefs.finish == Finish::Clear && light_panel) {
            ThemePalette::LIGHT
        } else {
            ThemePalette::DARK
        };

        // Floating macOS Mission Control top glass pill header rendered with the user's Finish!
        let pill_w = (width - 80.0).clamp(320.0, 560.0);
        let pill = D2D_RECT_F {
            left: (width - pill_w) * 0.5,
            top: 24.0,
            right: (width + pill_w) * 0.5,
            bottom: 66.0,
        };
        draw_glass_panel(
            &dev.d2d_factory,
            rt,
            &GlassDrawParams {
                bounds: pill,
                corner_radius: 21.0,
                shadow_radius: 12.0,
                finish: prefs.finish,
                dense: true,
                panel: true,
                flat: false,
                light_panel,
                high_contrast,
                live_bitmap: live_bmp,
                rim: None,
                glint: None,
            },
        )?;
        draw_text_aligned(
            dev,
            rt,
            &self.heading,
            D2D_RECT_F { left: pill.left + 20.0, top: pill.top, right: pill.right - 46.0, bottom: pill.bottom },
            14.5,
            FontWeight::SemiBold,
            pill_pal.ink,
            DWRITE_TEXT_ALIGNMENT_LEADING,
        )?;
        let dr = D2D_RECT_F { left: pill.right - 38.0, top: pill.top + 7.0, right: pill.right - 10.0, bottom: pill.bottom - 7.0 };
        self.hits.push((GalleryHit::Dismiss, dr));
        let dhv = self.hover_motion.amount(GalleryHit::Dismiss);
        widgets::draw_tool_button(dev, rt, dr, "\u{E711}", 12.0, FontWeight::Normal, FontFace::Symbol, pill_pal.ink, pill_pal.hover, None, dhv, 14.0)?;

        // Spacious airy grid of Mission Control window cards
        let pad_x = 56.0f32;
        let top_y = 92.0f32;
        let bot_y = height - 56.0;
        let avail_w = (width - pad_x * 2.0).max(200.0);
        let avail_h = (bot_y - top_y).max(160.0);
        let metrics = gallery_metrics(GalleryMode::Overview, self.cards.len(), work_w, work_h);
        let cols = metrics.columns.max(1);
        let rows = metrics.rows.max(1);
        let page_size = (cols * rows).max(1);
        let page_count = self.cards.len().div_ceil(page_size).max(1);
        self.page = self.page.min(page_count - 1);
        let start = self.page * page_size;
        let visible_len = (self.cards.len().saturating_sub(start)).min(page_size);

        let used_rows = visible_len.div_ceil(cols).max(1);
        let gap_x = 24.0f32;
        let gap_y = 26.0f32;
        let cw = ((avail_w - gap_x * (cols.saturating_sub(1)) as f32) / cols as f32).clamp(180.0, 440.0);
        let ch = ((avail_h - gap_y * (used_rows.saturating_sub(1)) as f32) / used_rows as f32).clamp(140.0, 290.0);
        let grid_w = cw * cols as f32 + gap_x * (cols.saturating_sub(1)) as f32;
        let grid_h = ch * used_rows as f32 + gap_y * (used_rows.saturating_sub(1)) as f32;
        let gx0 = (width - grid_w) * 0.5;
        let gy0 = top_y + ((avail_h - grid_h) * 0.5).max(0.0);

        for i in 0..visible_len {
            let idx = start + i;
            let col = (i % cols) as f32;
            let row = (i / cols) as f32;
            let card = D2D_RECT_F {
                left: gx0 + col * (cw + gap_x),
                top: gy0 + row * (ch + gap_y),
                right: gx0 + col * (cw + gap_x) + cw,
                bottom: gy0 + row * (ch + gap_y) + ch,
            };
            self.hits.push((GalleryHit::Card(idx), card));
            let is_sel = idx == self.selected;
            let hover = self.hover_motion.amount(GalleryHit::Card(idx))
                .max(self.hover_motion.amount(GalleryHit::CloseCard(idx)));

            let thumb_r = D2D_RECT_F {
                left: card.left,
                top: card.top,
                right: card.right,
                bottom: card.bottom - 44.0,
            };
            if !high_contrast {
                let sh_r = D2D_RECT_F {
                    left: thumb_r.left - 2.0,
                    top: thumb_r.top + 6.0,
                    right: thumb_r.right + 2.0,
                    bottom: thumb_r.bottom + 8.0,
                };
                let sh_b = unsafe { rt.CreateSolidColorBrush(&d2d_color(Rgba::from_argb(0x4200_0000)), None)? };
                unsafe {
                    rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: sh_r, radiusX: 15.0, radiusY: 15.0 }, &sh_b);
                }
            }
            let bg_col = match prefs.finish {
                Finish::Frost => {
                    if is_sel { Rgba::from_argb(0xEFF9_F9FB) } else { Rgba::from_argb(0xCCE6_EEF9) }
                }
                Finish::Liquid => {
                    if is_sel { Rgba::from_argb(0xA824_334C) } else { Rgba::from_argb(0x8217_2236).lerp(Rgba::from_argb(0x941E_2A40), hover) }
                }
                Finish::Clear => {
                    if is_sel { Rgba::from_argb(0x8824_3046) } else { Rgba::from_argb(0x6416_2030) }
                }
                Finish::Black => {
                    if is_sel { Rgba::from_argb(0xE81C_2536) } else { Rgba::from_argb(0xD412_1824) }
                }
            };
            let bd_col = if is_sel {
                Rgba::from_argb(0xFF60_A5FA)
            } else {
                Rgba::from_argb(0x44FF_FFFF).lerp(Rgba::from_argb(0x99FF_FFFF), hover)
            };
            let tb = unsafe { rt.CreateSolidColorBrush(&d2d_color(bg_col), None)? };
            let tbd = unsafe { rt.CreateSolidColorBrush(&d2d_color(bd_col), None)? };
            let trr = D2D1_ROUNDED_RECT { rect: thumb_r, radiusX: 14.0, radiusY: 14.0 };
            unsafe {
                rt.FillRoundedRectangle(&trr, &tb);
                rt.DrawRoundedRectangle(&trr, &tbd, if is_sel { 2.4 } else { 1.1 }, None);
            }
            let inner_thumb = D2D_RECT_F {
                left: thumb_r.left + 6.0,
                top: thumb_r.top + 6.0,
                right: thumb_r.right - 6.0,
                bottom: thumb_r.bottom - 6.0,
            };
            self.thumb_slots.push((idx, inner_thumb));

            let item = &self.cards[idx];
            // DWM composites above the Direct2D surface. Keep all controls outside its destination.
            let (sm_ir, title_rect, close_r) = overview_footer(card);
            draw_app_art(dev, rt, sm_ir, &item.app_name, item.icon.as_ref())?;

            self.hits.push((GalleryHit::CloseCard(idx), close_r));
            let chv = self.hover_motion.amount(GalleryHit::CloseCard(idx));
            let cbg = Some(Rgba::from_argb(0xAA0F_172A).lerp(Rgba::from_argb(0xE0DC_2626), chv));
            widgets::draw_tool_button(dev, rt, close_r, "\u{E711}", 10.5, FontWeight::Normal, FontFace::Symbol, Rgba::WHITE, pill_pal.hover, cbg, chv, 11.0)?;

            let title = if item.window.title.is_empty() {
                &item.app_name
            } else {
                &item.window.title
            };
            draw_text_aligned(
                dev,
                rt,
                title,
                title_rect,
                12.5,
                if is_sel { FontWeight::SemiBold } else { FontWeight::Normal },
                text_pal.ink,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            )?;
        }

        let mut hint_col = text_pal.ink;
        hint_col.a = ((hint_col.a as f32) * 0.68).round() as u8;
        draw_text_aligned(
            dev,
            rt,
            "← → ↑ ↓ 切换窗口   ·   Enter 打开   ·   Esc 退出",
            D2D_RECT_F { left: 24.0, top: height - 38.0, right: width - 24.0, bottom: height - 14.0 },
            12.0,
            FontWeight::Normal,
            hint_col,
            DWRITE_TEXT_ALIGNMENT_CENTER,
        )?;
        Ok(())
    }

    fn render_stage(
        &mut self,
        dev: &GraphicsDevice,
        rt: &ID2D1RenderTarget,
        width: f32,
        height: f32,
        prefs: &DesktopPreferences,
        system_light: bool,
        high_contrast: bool,
    ) -> Result<()> {
        let light_panel = prefs.is_light_panel(system_light);
        let right_side = self.stage_right_side;
        let max_cards = ((height - 15.) / STAGE_PITCH).floor().clamp(1.0, 5.0) as usize;
        let visible = self.cards.len().min(max_cards);
        if visible == 0 {
            return Ok(());
        }
        let max_w = (width - 52.).clamp(1., STAGE_WIDTH);
        let sizes: Vec<_> = self.cards[..visible].iter().enumerate().map(|(i, item)| {
            let (sw, sh) = self.stage_live.get(i).copied().flatten()
                .or_else(|| item.preview.as_ref().map(|p| (p.width as i32, p.height as i32)))
                .unwrap_or((180, 126));
            stage_fit(sw.max(1) as f32, sh.max(1) as f32, max_w, STAGE_HEIGHT)
        }).collect();
        let content = sizes.iter().map(|(_, h)| h).sum::<f32>();
        let (mut cy, gap) = stage_spacing(height, content, visible);

        for (i, (w, h)) in sizes.into_iter().enumerate() {
            let is_hov = self.hovered == Some(GalleryHit::Card(i))
                || self.hovered == Some(GalleryHit::CloseCard(i));
            let progress = self.stage_focus[i].position as f32;
            let x = if right_side { width - 26. - w } else { 26. };
            let card = stage_rect(x, cy, w, h, progress);
            let target = stage_rect(x, cy, w, h, if self.stage_reduced { 0. } else { 1. });
            cy += h + gap;
            self.hits.push((GalleryHit::Card(i), card));

            let item = &self.cards[i];
            let group_wins = self.app_groups.get(i).map(|g| &g.windows);
            let group_count = group_wins.map_or(1, Vec::len);

            let zoom = 1. + STAGE_ZOOM * progress;
            let pad = 12. * zoom;
            let cw_u = w.round().max(1.) as u32;
            let ch_u = h.round().max(1.) as u32;

            // A second opaque bitmap on this plane would cover the live DWM surface below.
            let live = self.stage_live.get(i).copied().flatten().is_some();
            if group_count > 1 && !high_contrast && !live {
                let back = self.stage_backs[i].get_or_insert_with(|| {
                    let back_src = group_wins
                        .and_then(|ws| ws.get(1))
                        .and_then(|w| w.preview.clone())
                        .unwrap_or_else(|| synth_window_glass_fallback(160, 112, prefs.finish, light_panel));
                    let (bw, bh) = stage_fit(back_src.width.max(1) as f32, back_src.height.max(1) as f32,
                        cw_u as f32 * 0.9, ch_u as f32 * 0.9);
                    let (bw, bh) = (bw.round().max(1.) as u32, bh.round().max(1.) as u32);
                    render_stage_card(
                        &back_src,
                        false,
                        bw,
                        bh,
                        right_side,
                        false,
                        true,
                        prefs.finish,
                        light_panel,
                    )
                });
                let (bw, bh) = (back.width - 24, back.height - 24);
                let bx_shift = if right_side { -12.0 } else { 14.0 };
                let br = D2D_RECT_F {
                    left: card.left + bx_shift - pad,
                    top: card.top - 3.0 - pad,
                    right: card.left + bx_shift + bw as f32 * zoom + pad,
                    bottom: card.top - 3.0 + bh as f32 * zoom + pad,
                };
                draw_icon_bitmap(rt, br, back)?;
            }

            let slot = &mut self.stage_frames[i];
            if !matches!(slot, Some((active, light, _)) if *active == is_hov && *light == light_panel) {
                let fallback;
                let front_src = if live {
                    // The DWM image is behind this surface. Only paint the glass rim and controls here.
                    fallback = IconBitmap { width: 1, height: 1, bgra: vec![0; 4].into() };
                    &fallback
                } else if let Some(src) = &item.preview {
                    src
                } else {
                    fallback = synth_window_glass_fallback(180, 126, prefs.finish, light_panel);
                    &fallback
                };
                let frame = render_stage_card(
                    front_src,
                    live,
                    cw_u,
                    ch_u,
                    right_side,
                    is_hov,
                    false,
                    prefs.finish,
                    light_panel,
                );
                *slot = Some((is_hov, light_panel, frame));
            }
            let frame = &slot.as_ref().unwrap().2;
            let draw_r = D2D_RECT_F {
                left: card.left - pad,
                top: card.top - pad,
                right: card.right + pad,
                bottom: card.bottom + pad,
            };
            draw_icon_bitmap(rt, draw_r, frame)?;

            if live {
                self.thumb_slots.push((i, card));
            }

            let icon_r = stage_badge(card);
            self.hits.push((GalleryHit::Card(i), icon_r));
            draw_app_art(dev, rt, icon_r, &item.app_name, item.icon.as_ref())?;

            // 4. Hover-only floating `×` close pill & minimalist app-name tooltip
            if is_hov {
                // Anchor the close target beyond the resting card so it cannot move under a click.
                let edge = if right_side { x.min(target.left + 8.) } else { (x + w).max(target.right - 8.) };
                let close_x = if right_side { edge - 20. } else { edge + 4. };
                let close_r = D2D_RECT_F {
                    left: close_x, top: target.top + 4., right: close_x + 16., bottom: target.top + 20.,
                };
                self.hits.push((GalleryHit::CloseCard(i), D2D_RECT_F {
                    left: if right_side { close_x - 4. } else { x + w },
                    top: target.top,
                    right: if right_side { x } else { close_x + 20. },
                    bottom: target.top + 24.,
                }));
                draw_floating_close(dev, rt, close_r, self.hovered == Some(GalleryHit::CloseCard(i)))?;

            }
            if is_hov || (progress > 0.01 && self.stage_caption == Some(i)) {
                let opacity = if self.stage_reduced { 1. } else { (progress * 1.6).min(1.) };
                let fade = |mut c: Rgba| {
                    c.a = (c.a as f32 * opacity).round() as u8;
                    c
                };
                let label = stage_label(item);
                let fmt = dev.ui_format(11., FontWeight::Medium)?;
                let (text_w, _) = dev.measure_text(label, &fmt, 640., 19.);
                let pill_w = (text_w.ceil() + 16.).min(width - 10.);
                let pill_l = ((card.left + card.right - pill_w) * 0.5).clamp(5., width - 5. - pill_w);
                let pill_top = card.bottom + STAGE_CAPTION_GAP;
                let pill = D2D_RECT_F {
                    left: pill_l, top: pill_top, right: pill_l + pill_w, bottom: pill_top + STAGE_CAPTION_HEIGHT,
                };
                if is_hov {
                    self.hits.push((GalleryHit::Card(i), D2D_RECT_F { top: card.bottom, ..pill }));
                }
                let pbg = unsafe {
                    rt.CreateSolidColorBrush(
                        &d2d_color(fade(if light_panel { Rgba::from_argb(0xEFF9_F9FB) } else { Rgba::from_argb(0xC822_2226) })),
                        None,
                    )?
                };
                let pbd = unsafe { rt.CreateSolidColorBrush(&d2d_color(fade(Rgba::from_argb(0x40FF_FFFF))), None)? };
                let prr = D2D1_ROUNDED_RECT { rect: pill, radiusX: 7.0, radiusY: 7.0 };
                unsafe {
                    rt.FillRoundedRectangle(&prr, &pbg);
                    rt.DrawRoundedRectangle(&prr, &pbd, 0.8, None);
                }
                draw_text_aligned(
                    dev,
                    rt,
                    label,
                    D2D_RECT_F { left: pill.left + 6.0, top: pill.top, right: pill.right - 6.0, bottom: pill.bottom },
                    11.0,
                    FontWeight::Medium,
                    fade(if light_panel { Rgba::from_argb(0xFF1A_202C) } else { Rgba::WHITE }),
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                )?;
            }
        }
        Ok(())
    }

    /// Hover Preview sheet: faithfully uses the user's selected `prefs.finish` (REAL Liquid Glass
    /// with live refracted `live_bmp`, Frost, Black, or Clear!) and real app icons!
    #[allow(clippy::too_many_arguments)]
    fn render_preview_sheet(
        &mut self,
        dev: &GraphicsDevice,
        rt: &ID2D1RenderTarget,
        width: f32,
        height: f32,
        work_w: f64,
        work_h: f64,
        prefs: &DesktopPreferences,
        system_light: bool,
        high_contrast: bool,
        dark_ink: Option<bool>,
        live_bmp: Option<&ID2D1Bitmap>,
    ) -> Result<()> {
        let metrics = gallery_metrics(self.mode, self.cards.len(), work_w, work_h);
        let page_size = (metrics.columns * metrics.rows).max(1);
        let page_count = self.cards.len().div_ceil(page_size).max(1);
        self.page = self.page.min(page_count - 1);
        let start = self.page * page_size;
        let visible_len = (self.cards.len().saturating_sub(start)).min(page_size);

        let grid_w = (metrics.columns as f32) * (metrics.cell_width as f32);
        let used_rows = visible_len.div_ceil(metrics.columns).max(1);
        let grid_h = (used_rows as f32) * (metrics.cell_height as f32);
        let sheet_w = (grid_w + 26.0).min((width - 24.0).max(120.0));
        let header_h = if !self.heading.is_empty() { 34.0 } else { 0.0 };
        let pager_h = if page_count > 1 { 34.0 } else { 0.0 };
        let sheet_h = (header_h + grid_h + pager_h + 24.0).min((height - 24.0).max(80.0));
        let sheet = D2D_RECT_F {
            left: (width - sheet_w) * 0.5,
            top: (height - sheet_h) * 0.5,
            right: (width + sheet_w) * 0.5,
            bottom: (height + sheet_h) * 0.5,
        };

        let light_panel = prefs.is_light_panel(system_light);
        let pal = if let Some(dark) = dark_ink {
            ThemePalette::glass_ink(dark, true)
        } else if light_panel {
            ThemePalette::LIGHT
        } else {
            ThemePalette::DARK
        };
        let corner = 9.0 + prefs.roundness as f32 * 0.165;

        draw_glass_panel(
            &dev.d2d_factory,
            rt,
            &GlassDrawParams {
                bounds: sheet,
                corner_radius: corner,
                shadow_radius: 14.0,
                finish: prefs.finish,
                dense: true,
                panel: true,
                flat: false,
                light_panel,
                high_contrast,
                live_bitmap: live_bmp,
                rim: None,
                glint: None,
            },
        )?;

        let mut y = sheet.top + 12.0;
        if header_h > 0.0 {
            draw_text_aligned(
                dev,
                rt,
                &self.heading,
                D2D_RECT_F { left: sheet.left + 16.0, top: y, right: sheet.right - 16.0, bottom: y + 26.0 },
                15.0,
                FontWeight::SemiBold,
                pal.ink,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            )?;
            y += header_h;
        }

        let cw = metrics.cell_width as f32;
        let ch = metrics.cell_height as f32;
        let gx0 = sheet.left + 13.0;

        for i in 0..visible_len {
            let idx = start + i;
            let col = (i % metrics.columns) as f32;
            let row = (i / metrics.columns) as f32;
            let card = D2D_RECT_F {
                left: gx0 + col * cw + 2.0,
                top: y + row * ch + 2.0,
                right: gx0 + (col + 1.0) * cw - 2.0,
                bottom: y + (row + 1.0) * ch - 2.0,
            };
            self.hits.push((GalleryHit::Card(idx), card));

            let hv = self.hover_motion.amount(GalleryHit::Card(idx));
            widgets::draw_tool_button(dev, rt, card, "", 13.0, FontWeight::Normal, FontFace::Ui, pal.ink, pal.hover, None, hv, 13.0)?;

            let inner = D2D_RECT_F {
                left: card.left + 7.0,
                top: card.top + 7.0,
                right: card.right - 7.0,
                bottom: card.bottom - 7.0,
            };
            let strip_h = 30.0f32;
            let strip_r = D2D_RECT_F { left: inner.left, top: inner.top, right: inner.right, bottom: inner.top + strip_h };
            let thumb_r = D2D_RECT_F { left: inner.left, top: inner.top + strip_h + 4.0, right: inner.right, bottom: inner.bottom };

            let tb = unsafe { rt.CreateSolidColorBrush(&d2d_color(Rgba::from_argb(0x2710_1721)), None)? };
            unsafe {
                rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: thumb_r, radiusX: 8.0, radiusY: 8.0 }, &tb);
            }
            self.thumb_slots.push((idx, thumb_r));

            let item = &self.cards[idx];
            let tcx = (thumb_r.left + thumb_r.right) * 0.5;
            let tcy = (thumb_r.top + thumb_r.bottom) * 0.5;
            let ir = D2D_RECT_F { left: tcx - 22.0, top: tcy - 22.0, right: tcx + 22.0, bottom: tcy + 22.0 };
            draw_app_art(dev, rt, ir, &item.app_name, item.icon.as_ref())?;

            let close_r = D2D_RECT_F {
                left: strip_r.right - 26.0,
                top: strip_r.top + 2.0,
                right: strip_r.right,
                bottom: strip_r.bottom - 2.0,
            };
            self.hits.push((GalleryHit::CloseCard(idx), close_r));
            let chv = self.hover_motion.amount(GalleryHit::CloseCard(idx));
            widgets::draw_tool_button(dev, rt, close_r, "\u{E711}", 11.0, FontWeight::Normal, FontFace::Symbol, pal.ink, pal.hover, None, chv, 6.0)?;

            let title = if item.window.title.is_empty() {
                &item.app_name
            } else {
                &item.window.title
            };
            draw_text_aligned(
                dev,
                rt,
                title,
                D2D_RECT_F { left: strip_r.left + 4.0, top: strip_r.top, right: close_r.left - 4.0, bottom: strip_r.bottom },
                12.5,
                FontWeight::Normal,
                pal.ink,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            )?;
        }

        Ok(())
    }

    pub fn thumbnail_pixel_rect(&self, dip_rect: D2D_RECT_F, scale: f64) -> PixelRect {
        PixelRect::new(
            (dip_rect.left as f64 * scale).round() as i32,
            (dip_rect.top as f64 * scale).round() as i32,
            (dip_rect.right as f64 * scale).round() as i32,
            (dip_rect.bottom as f64 * scale).round() as i32,
        )
    }

    pub fn hit_test(&self, x: f32, y: f32) -> GalleryHit {
        self.hits
            .iter()
            .rev()
            .find(|(_, r)| x >= r.left && x <= r.right && y >= r.top && y <= r.bottom)
            .map(|(h, _)| *h)
            .unwrap_or(GalleryHit::Backdrop)
    }
}

fn draw_floating_close(dev: &GraphicsDevice, rt: &ID2D1RenderTarget, r: D2D_RECT_F, hovered: bool) -> Result<()> {
    let bg = Rgba::from_argb(if hovered { 0xE8DC_2626 } else { 0xB520_2227 });
    widgets::draw_tool_button(
        dev, rt, r, "\u{E711}", 9.5, FontWeight::Normal, FontFace::Symbol, Rgba::WHITE,
        Rgba::from_argb(0x38FF_FFFF), Some(bg), if hovered { 1. } else { 0. }, 12.,
    )
}

fn overview_footer(card: D2D_RECT_F) -> (D2D_RECT_F, D2D_RECT_F, D2D_RECT_F) {
    let cy = card.bottom - 20.;
    let icon = D2D_RECT_F { left: card.left + 4., top: cy - 16., right: card.left + 36., bottom: cy + 16. };
    let close = D2D_RECT_F { left: card.right - 26., top: cy - 11., right: card.right - 4., bottom: cy + 11. };
    let title = D2D_RECT_F { left: icon.right + 9., right: close.left - 8., top: cy - 12., bottom: cy + 12. };
    (icon, title, close)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overview_controls_clear_live_preview() {
        for width in [180., 440.] {
            let rect = D2D_RECT_F { left: 10., top: 10., right: 10. + width, bottom: 150. };
            let (icon, title, close) = overview_footer(rect);
            assert!(icon.right < title.left && title.right < close.left);
            for part in [icon, title, close] {
                assert!(part.top > rect.bottom - 44. && part.bottom <= rect.bottom);
            }
        }
    }

    #[test]
    fn preview_sheet_size_is_compact_not_fullscreen() {
        let mut st = WindowGalleryState::default();
        st.mode = GalleryMode::Preview;
        st.heading = "记事本".into();
        st.cards.push(GalleryCardItem {
            window: WindowRef {
                handle: 1,
                pid: 1,
                born: 1,
                monitor: 1,
                title: "无标题".into(),
                class_name: "Notepad".into(),
                minimized: false,
                maximized: false,
            },
            app_name: "记事本".into(),
            icon: None,
            preview: None,
        });
        let (w, h) = st.compute_sheet_size(1920.0, 1080.0);
        assert!(w > 220.0 && w < 420.0, "preview width {w} should tightly fit 1 card");
        assert!(h > 180.0 && h < 340.0, "preview height {h} should tightly fit 1 card");
    }

    #[test]
    fn switch_close_hits_stay_separate_from_activation_and_thumbnails() {
        let dev = GraphicsDevice::new(true).unwrap();
        let mut st = WindowGalleryState::default();
        st.mode = GalleryMode::Switch;
        let card = GalleryCardItem {
            window: WindowRef {
                handle: 1, pid: 1, born: 1, monitor: 1, title: "Game".into(),
                class_name: "Game".into(), minimized: true, maximized: false,
            },
            app_name: "Game".into(), icon: None, preview: None,
        };
        st.cards.push(card);
        st.app_groups.push(SwitchAppGroup {
            app_id: "game".into(), app_name: "Game".into(), icon: None, windows: st.cards.clone(),
        });
        for expanded in [false, true] {
            st.show_app_windows = expanded;
            st.hovered = Some(GalleryHit::AppGroup(0));
            let (w,h) = st.compute_sheet_size(1024., 768.);
            crate::surface::render_offscreen_bgra(&dev, w as u32, h as u32, 96., |rt| {
                st.render(&dev, rt, w, h, 1024., 768., &DesktopPreferences::default(),
                    false, false, None, None).unwrap();
            }).unwrap();
            let check = |hit| {
                let r = st.hits.iter().find(|(h,_)| *h == hit).expect("missing hit").1;
                assert_eq!(st.hit_test((r.left+r.right)/2., (r.top+r.bottom)/2.), hit);
                r
            };
            check(GalleryHit::AppGroup(0));
            check(GalleryHit::CloseAppWindow(0));
            assert_eq!(st.close_target(GalleryHit::CloseAppWindow(0)).unwrap().handle, 1);
            assert!(st.close_target(GalleryHit::AppGroup(0)).is_none());
            if expanded {
                check(GalleryHit::Card(0));
                assert_eq!(st.close_target(GalleryHit::CloseCard(0)).unwrap().handle, 1);
                assert!(check(GalleryHit::CloseCard(0)).top >= st.thumb_slots[0].1.bottom);
            }
        }
    }

    #[test]
    fn switch_hud_size_fits_app_icon_row_compactly() {
        let mut st = WindowGalleryState::default();
        st.mode = GalleryMode::Switch;
        for i in 0..4 {
            st.app_groups.push(SwitchAppGroup {
                app_id: format!("app{i}"),
                app_name: format!("App {i}"),
                icon: None,
                windows: vec![],
            });
        }
        let (w, h) = st.compute_sheet_size(1920.0, 1080.0);
        assert!(w >= 360.0 && w <= 500.0, "4-app macOS switch HUD width={w}");
        assert!(h >= 170.0 && h <= 220.0, "compact switch HUD height={h}");
    }

    #[test]
    fn stage_flat_card_has_level_edges_and_transparent_padding() {
        let src = synth_window_glass_fallback(160, 112, Finish::Liquid, true);
        let warped = render_stage_card(&src, false, 148, 104, false, false, false, Finish::Liquid, true);
        assert_eq!(warped.width, 148 + 24);
        assert_eq!(warped.height, 104 + 24);
        // Center must be opaque, including near the top edge
        let mid = ((warped.height / 2) * warped.width + (warped.width / 2)) as usize * 4;
        assert!(warped.bgra[mid + 3] > 180);
        let top_right = (14 * warped.width + (warped.width - 20)) as usize * 4;
        assert!(warped.bgra[top_right + 3] > 180, "top edge must stay level");
        // Left & right padding margins outside the card must NEVER smear border pixels!
        let left_pad = ((warped.height / 2) * warped.width + 2) as usize * 4;
        let right_pad = ((warped.height / 2) * warped.width + (warped.width - 2)) as usize * 4;
        assert!(warped.bgra[left_pad + 3] < 40, "left margin alpha={}", warped.bgra[left_pad + 3]);
        assert!(warped.bgra[right_pad + 3] < 40, "right margin alpha={}", warped.bgra[right_pad + 3]);
    }
}

#[test]
fn stage_regression_windows_caption() {
    for finish in [Finish::Liquid, Finish::Black, Finish::Frost, Finish::Clear] {
        let bmp = synth_window_glass_fallback(180, 126, finish, true);
        let alpha = |x: usize, y: usize| bmp.bgra[4 * (180 * y + x) + 3];
        assert_ne!(alpha(12, 10), 255);
        assert_eq!(alpha(131, 10), 255);
        assert_eq!(alpha(149, 10), 255);
        assert_eq!(alpha(167, 7), 255);
    }
}

#[test]
fn stage_fit_keeps_all_source_edges_and_uniform_scale() {
    for (sw, sh) in [(1920., 1080.), (800., 600.), (540., 960.), (500., 500.), (3440., 1440.)] {
        let (w, h) = stage_fit(sw, sh, STAGE_WIDTH, STAGE_HEIGHT);
        assert!(w <= STAGE_WIDTH + 0.001 && h <= STAGE_HEIGHT + 0.001);
        assert!((w - STAGE_WIDTH).abs() < 0.001 || (h - STAGE_HEIGHT).abs() < 0.001);
        assert!((w / sw - h / sh).abs() < 0.00001);
    }
}

#[test]
fn stage_bitmap_preserves_all_four_edge_markers() {
    let mut src = IconBitmap { width: 240, height: 120, bgra: vec![0; 240 * 120 * 4].into() };
    for (i, pixel) in std::sync::Arc::make_mut(&mut src.bgra).chunks_exact_mut(4).enumerate() {
        let (x, y) = (i % 240, i / 240);
        pixel.copy_from_slice(match (x, y) {
            (0..=7, _) => &[255, 0, 0, 255],
            (232.., _) => &[0, 255, 0, 255],
            (_, 0..=7) => &[0, 0, 255, 255],
            (_, 112..) => &[255, 0, 255, 255],
            _ => &[0, 0, 0, 255],
        });
    }
    for right in [true, false] {
        for hover in [true, false] {
            let image = render_stage_card(&src, false, 124, 62, right, hover, false, Finish::Liquid, false);
            for marker in [[true, false, false], [false, true, false], [false, false, true], [true, false, true]] {
                assert!(image.bgra.chunks_exact(4).any(|p| [p[0] > 220, p[1] > 220, p[2] > 220] == marker));
            }
        }
    }
}

#[test]
fn stage_hover_is_reversible_and_reduced_motion_keeps_the_label_target() {
    let mut state = WindowGalleryState::default();
    state.hovered = Some(GalleryHit::Card(0));
    assert!(state.step_stage_focus(0.04, false));
    let first = state.stage_focus[0].position;
    assert!(first > 0. && first < 1.);
    assert_eq!(state.stage_focus[1].position, 0.);
    state.hovered = Some(GalleryHit::CloseCard(0));
    state.step_stage_focus(0.02, false);
    assert!(state.stage_focus[0].position > first);
    state.hovered = Some(GalleryHit::Card(1));
    for _ in 0..30 { state.step_stage_focus(0.016, false); }
    assert_eq!(state.stage_focus[0].position, 0.);
    assert_eq!(state.stage_focus[1].position, 1.);
    assert!(!state.step_stage_focus(0.016, true));
    assert_eq!(state.stage_focus[1].position, 0.);
    assert_eq!(state.hovered, Some(GalleryHit::Card(1)));
}

#[test]
fn live_preview_keeps_a_clear_center_and_antialiased_outline() {
    let empty = IconBitmap { width: 1, height: 1, bgra: vec![0; 4].into() };
    for hover in [true, false] {
        let image = render_stage_card(&empty, true, 136, 78, false, hover, false, Finish::Liquid, false);
        let alpha = |x: usize, y: usize| image.bgra[(y * image.width as usize + x) * 4 + 3];
        for y in 22..80 { assert_eq!(alpha(80, y), 0); }
        for x in 23..138 {
            assert!((6..23).any(|y| (5..190).contains(&alpha(x, y))));
        }
    }
}
