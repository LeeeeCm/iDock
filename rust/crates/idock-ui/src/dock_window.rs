use idock_core::controls::{DockDragTracker, DockItemKind};
use idock_core::layout::{Activity, DockEdge, PixelRect, visible_dock_count};
use idock_core::motion::{
    BOUNCE_LIFT, LENS_LIFT, Spring, click_bounce_pose, lens_overflow, lens_pose,
};
use idock_core::preferences::{DesktopPreferences, Finish};
use idock_glass::palette::{Rgba, ThemePalette};
use idock_glass::rim::GlassRim;
use idock_win32::shell_artwork::IconBitmap;
use std::collections::HashMap;
use std::time::Instant;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES, D2D1_ROUNDED_RECT, ID2D1Bitmap,
    ID2D1RenderTarget,
};
use windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT_CENTER;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows_core::Result;
use windows_numerics::Matrix3x2;

use crate::device::{FontWeight, GraphicsDevice, d2d_color};
use crate::glass_renderer::{GlassDrawParams, draw_glass_panel};
use crate::panels::draw_text_aligned;
use crate::surface::SurfaceBitmapCache;
use crate::vector_art::{self, mul_m3x2};

#[derive(Debug, Clone)]
pub struct DockIconItem {
    pub id: String,
    pub display_name: String,
    pub kind: DockItemKind,
    pub is_pinned: bool,
    pub running: bool,
    pub active: bool,
    pub is_recent: bool,
    pub icon: Option<IconBitmap>,
    pub activity: Activity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockHit {
    Start,
    Launchpad,
    Search,
    TaskView,
    SizeGrip,
    Item(usize),
    Overflow,
    RecycleBin,
    Clock,
    ControlCenter,
}

#[derive(Debug, Clone, Default)]
pub struct SlotAnim {
    pub zoom: Spring,
    pub shift_x: Spring,
    pub bounce_start_ms: Option<i64>,
    pub bounce_start_zoom: f64,
    pub bounce_start_y: f64,
}

#[derive(Debug, Clone)]
pub struct DockLayout {
    pub total_w: f32,
    pub total_h: f32,
    pub surface_rect: D2D_RECT_F,
    pub dot_rect: D2D_RECT_F,
    pub slots: Vec<(DockHit, D2D_RECT_F)>,
    pub divider_rect: D2D_RECT_F,
    pub recent_rule_x: Option<f32>,
    pub bin_rule_x: Option<f32>,
    pub visible_items: usize,
    pub overflow_count: usize,
    pub overflow_active: bool,
}

#[derive(Debug, Clone)]
pub struct DragVisual {
    pub source_item_idx: usize,
    pub original_centers: Vec<f64>,
    pub down_along: f64,
    pub down_across: f64,
    pub cur_along: f64,
    pub cur_across: f64,
    pub drop_slot_along: Spring,
    pub neighbor_offsets: Vec<Spring>,
}

/// Complete retained state & Direct2D renderer for the floating iDock strip
/// (horizontal lowercase "i" = main `Surface` + `Dot` control center capsule).
pub struct DockStripState {
    pub prefs: DesktopPreferences,
    pub system_light: bool,
    pub high_contrast: bool,
    pub items: Vec<DockIconItem>,
    pub pointer_x: Option<f32>,
    pub pointer_in_strip: bool,
    pub pointer_in_dot: bool,
    pub hovered_hit: Option<DockHit>,
    pub hover_motion: crate::motion_fx::HoverMotion<DockHit>,
    pub tooltip_bounds: std::cell::Cell<Option<D2D_RECT_F>>,
    pub tooltip_dark_ink: Option<bool>,
    pub suppress_tooltip: bool,
    pub grip_hovered: bool,
    pub grip_active: bool,
    pub slot_anims: Vec<SlotAnim>,
    pub glint_x: Spring,
    pub glint_opacity: f32,
    pub drag: DockDragTracker,
    pub drag_visual: Option<DragVisual>,
    pub settle_offsets: HashMap<String, (f64, Instant)>,
    pub surface_rim: GlassRim,
    pub dot_rim: GlassRim,
    pub surface_dark_ink: Option<bool>,
    pub dot_dark_ink: Option<bool>,
    pub max_strip_length: f64,
}

impl DockStripState {
    pub fn new(prefs: DesktopPreferences) -> Self {
        Self {
            prefs,
            system_light: false,
            high_contrast: false,
            items: vec![DockIconItem {
                id: "Files".into(),
                display_name: "文件资源管理器".into(),
                kind: DockItemKind::Application,
                is_pinned: true,
                running: false,
                active: true,
                is_recent: false,
                icon: None,
                activity: Activity::default(),
            }],
            pointer_x: None,
            pointer_in_strip: false,
            pointer_in_dot: false,
            hovered_hit: None,
            hover_motion: Default::default(),
            tooltip_bounds: Default::default(),
            tooltip_dark_ink: None,
            suppress_tooltip: false,
            grip_hovered: false,
            grip_active: false,
            slot_anims: Vec::new(),
            glint_x: Spring::new(0.5),
            glint_opacity: 0.0,
            drag: DockDragTracker::default(),
            drag_visual: None,
            settle_offsets: HashMap::new(),
            surface_rim: GlassRim::default(),
            dot_rim: GlassRim::default(),
            surface_dark_ink: None,
            dot_dark_ink: None,
            max_strip_length: f64::INFINITY,
        }
    }

    pub fn palette_for(&self, adaptive_dark: Option<bool>) -> ThemePalette {
        // A stale sample from another finish must never override an opaque fill.
        if self.high_contrast || self.prefs.finish == Finish::Black {
            return ThemePalette::glass_ink(false, true);
        }
        if self.prefs.finish == Finish::Frost {
            return ThemePalette::glass_ink(true, true);
        }
        if let Some(dark) = adaptive_dark {
            return ThemePalette::glass_ink(dark, true);
        }
        let light = self.prefs.is_light_panel(self.system_light);
        if light {
            ThemePalette::LIGHT
        } else {
            ThemePalette::DARK
        }
    }

    /// Computes exact DIP geometry matching `DockWindow.xaml` + `DockWindow.Sliders.cs` + `EdgeBehavior.cs`.
    pub fn layout(&self) -> DockLayout {
        let size = self.prefs.icon_size as f32;
        let gap = (self.prefs.spacing as f32).max(6.0);
        let strip_h = size + 22.0;
        let max_zoom_frac = (self.prefs.zoom / 100.0).clamp(0.58, 1.08);
        let rise = lens_overflow(size as f64, max_zoom_frac, BOUNCE_LIFT)
            .ceil()
            .max(44.0) as f32
            + 22.0; // extra transparent headroom for 100% magnification, click hop, and hover text

        let options = usize::from(self.prefs.search)
            + usize::from(self.prefs.task_view)
            + usize::from(self.prefs.recycle_bin);
        let limit = if self.prefs.recycle_bin {
            self.max_strip_length - 6.0
        } else {
            self.max_strip_length
        };
        let clock = self.prefs.dock_clock && !self.prefs.edge.is_side() && limit >= 520.;
        let limit = limit - if clock { 64. } else { 0. };
        let visible_items = visible_dock_count(self.items.len(), limit, size as f64, gap as f64, options);
        let overflow_count = self.items.len().saturating_sub(visible_items);
        let overflow_active = self.items[visible_items..].iter().any(|i| i.active);

        let expand_pad = if self.prefs.magnify {
            (size * (self.prefs.zoom as f32 / 100.0) * 0.96).ceil()
        } else {
            0.0
        };
        let pad_x = 17.0f32 + expand_pad;
        let top_y = rise;
        let icon_y = top_y + (strip_h - size) * 0.5;

        let mut slots = Vec::new();
        let mut cursor = pad_x + 10.0; // Surface padding left = 10

        // Start button (margin left 5)
        cursor += 5.0;
        slots.push((
            DockHit::Start,
            D2D_RECT_F { left: cursor, top: icon_y, right: cursor + size, bottom: icon_y + size },
        ));
        cursor += size;

        // Launchpad (margin left gap*0.6, right 1)
        cursor += gap * 0.6;
        slots.push((
            DockHit::Launchpad,
            D2D_RECT_F { left: cursor, top: icon_y, right: cursor + size, bottom: icon_y + size },
        ));
        cursor += size + 1.0;

        if self.prefs.search {
            cursor += gap * 0.25;
            slots.push((
                DockHit::Search,
                D2D_RECT_F { left: cursor, top: icon_y, right: cursor + size, bottom: icon_y + size },
            ));
            cursor += size + gap * 0.25;
        }
        if self.prefs.task_view {
            cursor += gap * 0.25;
            slots.push((
                DockHit::TaskView,
                D2D_RECT_F { left: cursor, top: icon_y, right: cursor + size, bottom: icon_y + size },
            ));
            cursor += size + gap * 0.25;
        }

        // SizeGrip divider (width 14, inner bar 2px high = size * 0.82)
        let grip_rect = D2D_RECT_F {
            left: cursor,
            top: top_y,
            right: cursor + 14.0,
            bottom: top_y + strip_h,
        };
        let rest_shift = (gap * 0.5
            - if self.prefs.search || self.prefs.task_view {
                gap * 0.25
            } else {
                1.0
            })
            * 0.5;
        let div_x = cursor + 6.0 + rest_shift;
        let div_h = size * 0.82;
        let div_y = top_y + (strip_h - div_h) * 0.5;
        let divider_rect = D2D_RECT_F {
            left: div_x,
            top: div_y,
            right: div_x + 2.0,
            bottom: div_y + div_h,
        };
        slots.push((DockHit::SizeGrip, grip_rect));
        cursor += 14.0;

        let slot_margin = (gap - 6.0) * 0.5;
        let mut recent_rule_x = None;
        let mut prev_was_recent = false;
        for i in 0..visible_items {
            if self.items[i].is_recent && !prev_was_recent && i > 0 {
                recent_rule_x = Some(cursor + slot_margin * 0.5);
                cursor += 6.0;
            }
            prev_was_recent = self.items[i].is_recent;
            cursor += slot_margin + 3.0;
            slots.push((
                DockHit::Item(i),
                D2D_RECT_F { left: cursor, top: icon_y, right: cursor + size, bottom: icon_y + size },
            ));
            cursor += size + slot_margin + 3.0;
        }

        if overflow_count > 0 {
            cursor += gap * 0.5;
            slots.push((
                DockHit::Overflow,
                D2D_RECT_F { left: cursor, top: icon_y, right: cursor + size, bottom: icon_y + size },
            ));
            cursor += size + gap * 0.5;
        }

        let mut bin_rule_x = None;
        if self.prefs.recycle_bin {
            bin_rule_x = Some(cursor + 2.0);
            cursor += gap * 0.25 + 6.0;
            slots.push((
                DockHit::RecycleBin,
                D2D_RECT_F { left: cursor, top: icon_y, right: cursor + size, bottom: icon_y + size },
            ));
            cursor += size + gap * 0.25;
        }

        if clock {
            slots.push((DockHit::Clock, D2D_RECT_F {
                left: cursor + 4., right: cursor + 64., top: icon_y, bottom: icon_y + size,
            }));
            cursor += 64.;
        }
        let surface_right = cursor + 10.0; // Surface padding right = 10
        let surface_rect = D2D_RECT_F {
            left: pad_x,
            top: top_y,
            right: surface_right,
            bottom: top_y + strip_h,
        };

        let dot_left = surface_right + 12.0;
        let dot_rect = D2D_RECT_F {
            left: dot_left,
            top: top_y,
            right: dot_left + strip_h,
            bottom: top_y + strip_h,
        };
        let cc_inset = (strip_h - size) * 0.5;
        slots.push((
            DockHit::ControlCenter,
            D2D_RECT_F {
                left: dot_left + cc_inset,
                top: top_y + cc_inset,
                right: dot_left + cc_inset + size,
                bottom: top_y + cc_inset + size,
            },
        ));

        let total_w = dot_rect.right + pad_x;
        let total_h = top_y + strip_h + 9.0;

        DockLayout {
            total_w,
            total_h,
            surface_rect,
            dot_rect,
            slots,
            divider_rect,
            recent_rule_x,
            bin_rule_x,
            visible_items,
            overflow_count,
            overflow_active,
        }
    }

    /// Advances all hover springs, click bounce, and pointer glint by `dt` seconds.
    /// Returns `true` while any animation is active (driving frame loop strictly on-demand).
    pub fn step_animations(&mut self, dt: f64, now_ms: i64, reduced_motion: bool) -> bool {
        let layout = self.layout();
        if self.slot_anims.len() != layout.slots.len() {
            self.slot_anims.resize_with(layout.slots.len(), SlotAnim::default);
        }
        let mut active = self.hover_motion.step(self.hovered_hit, dt, reduced_motion);
        let size = self.prefs.icon_size;
        let spacing = self.prefs.spacing;
        let zoom_pct = if self.prefs.magnify && !reduced_motion {
            self.prefs.zoom
        } else {
            0.0
        };
        let rate_in = self.prefs.response;
        let rate_out = rate_in * 0.6;
        let surf_w = (layout.surface_rect.right - layout.surface_rect.left) as f64;

        // First pass: compute target scale for every icon inside the Dock capsule and accumulate
        // exact macOS non-overlapping horizontal expansion so adjacent icons (including RecycleBin
        // and dividers) maintain constant spacing even at 100% zoom!
        let mut target_scales = vec![0.0f64; layout.slots.len()];
        let mut total_growth = 0.0f64;
        if self.pointer_in_strip && zoom_pct > 0.0
            && let Some(px) = self.pointer_x
        {
            for (idx, (hit, rect)) in layout.slots.iter().enumerate() {
                if !matches!(hit, DockHit::SizeGrip | DockHit::Clock | DockHit::ControlCenter) {
                    let cx = ((rect.left + rect.right) * 0.5) as f64;
                    let pose = lens_pose(cx - px as f64, size, spacing, zoom_pct);
                    let z = (pose.scale - 1.0).max(0.0);
                    target_scales[idx] = z;
                    total_growth += z * size;
                }
            }
        }
        let mut target_shifts = vec![0.0f64; layout.slots.len()];
        if total_growth > 0.0 {
            let mut cum = 0.0f64;
            for (idx, (hit, _)) in layout.slots.iter().enumerate() {
                if !matches!(hit, DockHit::SizeGrip | DockHit::Clock | DockHit::ControlCenter) {
                    let g = target_scales[idx] * size;
                    target_shifts[idx] = cum + g * 0.5 - total_growth * 0.5;
                    cum += g;
                } else if matches!(hit, DockHit::Clock | DockHit::ControlCenter) {
                    // Glide the detached Control Center dot outward with the breathing glass capsule!
                    target_shifts[idx] = total_growth * 0.5;
                }
            }
        }

        for (idx, (hit, _rect)) in layout.slots.iter().enumerate() {
            let anim = &mut self.slot_anims[idx];
            let is_moving_slot = !matches!(hit, DockHit::SizeGrip);
            let (target_z, target_x, rate) = if is_moving_slot && self.pointer_in_strip && zoom_pct > 0.0 && self.pointer_x.is_some() {
                (target_scales[idx], target_shifts[idx], rate_in)
            } else {
                (0.0, 0.0, rate_out)
            };

            if reduced_motion {
                anim.zoom.position = 0.0;
                anim.zoom.velocity = 0.0;
                anim.shift_x.position = 0.0;
                anim.shift_x.velocity = 0.0;
            } else {
                active |= anim.zoom.step(target_z, dt, rate);
                active |= anim.shift_x.step(target_x, dt, rate);
            }

            if let Some(start) = anim.bounce_start_ms {
                let elapsed = (now_ms - start) as f64;
                if elapsed >= idock_core::motion::FEEDBACK_TOTAL_MS || reduced_motion {
                    anim.bounce_start_ms = None;
                } else {
                    active = true;
                }
            }
        }

        // Drag-reorder springs (`DropSlot` + sliding neighbor slots matching `DockControl.Reorder.cs`)
        if let Some(ref mut dv) = self.drag_visual
            && self.drag.is_active()
            && !dv.original_centers.is_empty()
        {
            let target = self.drag.target_index().min(dv.original_centers.len() - 1);
            let target_along = dv.original_centers[target];
            if reduced_motion {
                dv.drop_slot_along.position = target_along;
                dv.drop_slot_along.velocity = 0.0;
            } else {
                active |= dv.drop_slot_along.step(target_along, dt, 44.0);
            }
            if dv.neighbor_offsets.len() != dv.original_centers.len() {
                dv.neighbor_offsets = vec![Spring::new(0.0); dv.original_centers.len()];
            }
            for i in 0..dv.original_centers.len() {
                if i == dv.source_item_idx {
                    continue;
                }
                let mut slot = i;
                if i > dv.source_item_idx && i <= target {
                    slot = slot.saturating_sub(1);
                } else if i < dv.source_item_idx && i >= target {
                    slot += 1;
                }
                let desired = dv.original_centers[slot.min(dv.original_centers.len() - 1)]
                    - dv.original_centers[i];
                if reduced_motion {
                    dv.neighbor_offsets[i].position = desired;
                    dv.neighbor_offsets[i].velocity = 0.0;
                } else {
                    active |= dv.neighbor_offsets[i].step(desired, dt, 38.0);
                }
            }
        }

        // Post-drop 155ms CubicOut settle offsets (`DockControl.Reorder.cs:SettlePositions`)
        if !self.settle_offsets.is_empty() {
            let now_inst = Instant::now();
            self.settle_offsets
                .retain(|_, (_, started)| !reduced_motion && now_inst.duration_since(*started).as_millis() < 155);
            if !self.settle_offsets.is_empty() {
                active = true;
            }
        }

        // Glint tracking
        if self.prefs.finish == Finish::Liquid && !reduced_motion && !self.drag.is_active() {
            if self.pointer_in_strip
                && let Some(px) = self.pointer_x
                && surf_w > 1.0
            {
                let norm = ((px as f64 - layout.surface_rect.left as f64) / surf_w).clamp(0.0, 1.0);
                active |= self.glint_x.step(norm, dt, 83.0);
                let next_op = (self.glint_opacity + (dt as f32) / 0.115).min(1.0);
                if (next_op - self.glint_opacity).abs() > 0.001 {
                    self.glint_opacity = next_op;
                    active = true;
                }
            } else if self.glint_opacity > 0.0 {
                self.glint_opacity = (self.glint_opacity - (dt as f32) / 0.180).max(0.0);
                if self.glint_opacity > 0.0 {
                    active = true;
                }
            }
        } else {
            self.glint_opacity = 0.0;
        }

        active
    }

    /// Maps window DIP `(wx, wy)` to canonical strip `(along, across)` where `across=0` is screen interior
    /// and `across=total_h` is the outer screen edge.
    pub fn window_to_strip(&self, wx: f32, wy: f32) -> (f32, f32) {
        let lay = self.layout();
        match self.prefs.edge {
            DockEdge::Bottom => (wx, wy),
            DockEdge::Top => (wx, lay.total_h - wy),
            DockEdge::Right => (wy, wx),
            DockEdge::Left => (wy, lay.total_h - wx),
        }
    }

    /// Maps canonical strip rect `(along, across)` to window DIP rect for ALL 4 screen edges.
    pub fn strip_to_window_rect(&self, r: D2D_RECT_F) -> D2D_RECT_F {
        let lay = self.layout();
        match self.prefs.edge {
            DockEdge::Bottom => r,
            DockEdge::Top => D2D_RECT_F {
                left: r.left,
                top: lay.total_h - r.bottom,
                right: r.right,
                bottom: lay.total_h - r.top,
            },
            DockEdge::Right => D2D_RECT_F {
                left: r.top,
                top: r.left,
                right: r.bottom,
                bottom: r.right,
            },
            DockEdge::Left => D2D_RECT_F {
                left: lay.total_h - r.bottom,
                top: r.left,
                right: lay.total_h - r.top,
                bottom: r.right,
            },
        }
    }

    /// Computes the live breathing `surface_rect` and `dot_rect` as icons magnify symmetrically.
    pub fn live_surface_and_dot(&self, layout: &DockLayout) -> (D2D_RECT_F, D2D_RECT_F) {
        let size = self.prefs.icon_size as f32;
        let mut left_exp = 0.0f32;
        let mut right_exp = 0.0f32;
        if let Some(first_i) = layout
            .slots
            .iter()
            .position(|(h, _)| !matches!(h, DockHit::SizeGrip | DockHit::Clock | DockHit::ControlCenter))
            && let Some(sa) = self.slot_anims.get(first_i)
        {
            left_exp = (sa.shift_x.position as f32 - sa.zoom.position as f32 * size * 0.5).min(0.0);
        }
        if let Some(last_i) = layout
            .slots
            .iter()
            .rposition(|(h, _)| !matches!(h, DockHit::SizeGrip | DockHit::Clock | DockHit::ControlCenter))
            && let Some(sb) = self.slot_anims.get(last_i)
        {
            right_exp = (sb.shift_x.position as f32 + sb.zoom.position as f32 * size * 0.5).max(0.0);
        }
        let max_left = (layout.surface_rect.left - 12.0).max(0.0);
        let max_right = (layout.total_w - layout.dot_rect.right - 12.0).max(0.0);
        let dl = left_exp.clamp(-max_left, 0.0);
        let dr = right_exp.clamp(0.0, max_right);
        let surf = D2D_RECT_F {
            left: layout.surface_rect.left + dl,
            top: layout.surface_rect.top,
            right: layout.surface_rect.right + dr,
            bottom: layout.surface_rect.bottom,
        };
        let dot = D2D_RECT_F {
            left: layout.dot_rect.left + dr,
            top: layout.dot_rect.top,
            right: layout.dot_rect.right + dr,
            bottom: layout.dot_rect.bottom,
        };
        (surf, dot)
    }

    /// Returns `true` when window DIP `(wx, wy)` lies inside the visible glass capsule, Control Center
    /// dot, or currently magnified icon region (otherwise `WM_NCHITTEST` returns `HTTRANSPARENT` so
    /// clicks pass cleanly through the empty transparent headroom above the Dock!).
    pub fn is_point_interactive(&self, wx: f32, wy: f32) -> bool {
        if self.drag.is_active() || self.grip_active {
            return true;
        }
        let (along, across) = self.window_to_strip(wx, wy);
        let lay = self.layout();
        let (surf, dot) = self.live_surface_and_dot(&lay);
        let in_rect = |r: D2D_RECT_F, pad_top: f32| {
            along >= r.left - 3.0
                && along <= r.right + 3.0
                && across >= r.top - pad_top
                && across <= r.bottom + 4.0
        };
        if in_rect(dot, 2.0) {
            return true;
        }
        let top_pad = if self.pointer_in_strip {
            let zoom_f = (self.prefs.zoom as f32 / 100.0).max(0.45);
            (self.prefs.icon_size as f32 * zoom_f + 22.0).min(surf.top)
        } else {
            4.0
        };
        in_rect(surf, top_pad)
    }

    pub fn begin_drag_visual(&mut self, item_idx: usize, down_along: f64, down_across: f64) -> bool {
        let lay = self.layout();
        let pinned_centers: Vec<f64> = lay
            .slots
            .iter()
            .filter_map(|(h, r)| {
                if let DockHit::Item(i) = *h
                    && self.items.get(i).is_some_and(|it| it.is_pinned)
                {
                    Some(((r.left + r.right) * 0.5) as f64)
                } else {
                    None
                }
            })
            .collect();
        let Some(item) = self.items.get(item_idx) else {
            return false;
        };
        if !item.is_pinned || item_idx >= pinned_centers.len() {
            return false;
        }
        if !self.drag.begin_item_drag(&item.id, item_idx, &pinned_centers) {
            return false;
        }
        // Release hover magnification lens cleanly when starting item drag (`DockWindow.Pins.cs`)
        self.pointer_in_strip = false;
        self.pointer_x = None;
        self.drag_visual = Some(DragVisual {
            source_item_idx: item_idx,
            drop_slot_along: Spring::new(pinned_centers[item_idx]),
            neighbor_offsets: vec![Spring::new(0.0); pinned_centers.len()],
            original_centers: pinned_centers,
            down_along,
            down_across,
            cur_along: down_along,
            cur_across: down_across,
        });
        true
    }

    pub fn update_drag_visual(&mut self, along: f64, across: f64, now_ms: i64) {
        let lay = self.layout();
        let strip_mid_across = ((lay.surface_rect.top + lay.surface_rect.bottom) * 0.5) as f64;
        let strip_half = ((lay.surface_rect.bottom - lay.surface_rect.top) * 0.5) as f64;
        let outside = ((across - strip_mid_across).abs() - strip_half).max(0.0);
        if let Some(ref mut dv) = self.drag_visual {
            dv.cur_along = along;
            dv.cur_across = across;
        }
        let _ = self.drag.update(along, outside, now_ms);
    }

    /// Snapshots visual along-positions of every pinned item before committing reorder so icons
    /// smoothly settle (`155ms` CubicOut) into their new positions (`DockControl.Reorder.cs`).
    pub fn snapshot_before_reorder(&self) -> HashMap<String, f64> {
        let mut map = HashMap::new();
        let lay = self.layout();
        for &(hit, rect) in &lay.slots {
            if let DockHit::Item(i) = hit
                && let Some(item) = self.items.get(i)
            {
                let mut cx = ((rect.left + rect.right) * 0.5) as f64;
                if let Some(ref dv) = self.drag_visual
                    && i < dv.original_centers.len()
                {
                    if i == dv.source_item_idx {
                        let lo = dv.original_centers[0];
                        let hi = *dv.original_centers.last().unwrap_or(&lo);
                        cx = (dv.original_centers[i] + (dv.cur_along - dv.down_along)).clamp(lo, hi);
                    } else if let Some(sp) = dv.neighbor_offsets.get(i) {
                        cx += sp.position;
                    }
                }
                map.insert(item.id.clone(), cx);
            }
        }
        map
    }

    pub fn apply_settle_from(&mut self, before: &HashMap<String, f64>) {
        self.settle_offsets.clear();
        let lay = self.layout();
        let now = Instant::now();
        for &(hit, rect) in &lay.slots {
            if let DockHit::Item(i) = hit
                && let Some(item) = self.items.get(i)
                && let Some(&old_cx) = before.get(&item.id)
            {
                let new_cx = ((rect.left + rect.right) * 0.5) as f64;
                let delta = old_cx - new_cx;
                if delta.abs() > 0.5 {
                    self.settle_offsets.insert(item.id.clone(), (delta, now));
                }
            }
        }
    }

    pub fn trigger_bounce(&mut self, slot_index: usize, now_ms: i64) {
        let len = self.layout().slots.len();
        if self.slot_anims.len() != len {
            self.slot_anims.resize_with(len, SlotAnim::default);
        }
        if let Some(anim) = self.slot_anims.get_mut(slot_index) {
            anim.bounce_start_ms = Some(now_ms);
            anim.bounce_start_zoom = anim.zoom.position;
            anim.bounce_start_y = -LENS_LIFT * anim.zoom.position;
        }
    }

    pub fn hit_test(&self, wx_dip: f32, wy_dip: f32) -> Option<(usize, DockHit)> {
        let (along, across) = self.window_to_strip(wx_dip, wy_dip);
        let layout = self.layout();
        let (_, dot) = self.live_surface_and_dot(&layout);
        if along >= dot.left && along <= dot.right && across >= dot.top && across <= dot.bottom {
            return Some((layout.slots.len() - 1, DockHit::ControlCenter));
        }
        for (i, &(hit, rect)) in layout.slots.iter().enumerate() {
            if hit == DockHit::ControlCenter { continue; }
            // Account for magnified icon visual shift when hovering!
            let (extra_top, shift_x) = if let Some(a) = self.slot_anims.get(i) {
                let s = a.zoom.position as f32;
                let lift = (LENS_LIFT as f32 + self.prefs.icon_size as f32) * s.max(0.0);
                (lift, a.shift_x.position as f32)
            } else {
                (0.0, 0.0)
            };
            if along >= rect.left + shift_x - 2.0
                && along <= rect.right + shift_x + 2.0
                && across >= rect.top - extra_top
                && across <= rect.bottom + 4.0
            {
                return Some((i, hit));
            }
        }
        None
    }

    /// Returns the screen-pixel center of a Dock slot for anchoring hover previews and flight animations.
    pub fn slot_center_px(&self, slot_index: usize, win_rect: PixelRect, scale: f64) -> Option<(i32, i32)> {
        let r = self.slot_screen_rect(slot_index, win_rect, scale)?;
        Some(((r.left + r.right) / 2, (r.top + r.bottom) / 2))
    }

    /// Returns the screen-pixel bounding box of a Dock slot (in window-oriented screen space).
    pub fn slot_screen_rect(&self, slot_index: usize, win_rect: PixelRect, scale: f64) -> Option<PixelRect> {
        let layout = self.layout();
        let (_, canon) = layout.slots.get(slot_index)?;
        let wr = self.strip_to_window_rect(*canon);
        Some(PixelRect::new(
            win_rect.left + (wr.left as f64 * scale).round() as i32,
            win_rect.top + (wr.top as f64 * scale).round() as i32,
            win_rect.left + (wr.right as f64 * scale).round() as i32,
            win_rect.top + (wr.bottom as f64 * scale).round() as i32,
        ))
    }

    /// Returns the screen-pixel bounding box of the visible Dock strip (`Surface` + `Dot`) for ALL 4 edges.
    pub fn strip_screen_rect(&self, win_rect: PixelRect, scale: f64) -> PixelRect {
        let layout = self.layout();
        let s = self.strip_to_window_rect(layout.surface_rect);
        let d = self.strip_to_window_rect(layout.dot_rect);
        let left = s.left.min(d.left);
        let top = s.top.min(d.top);
        let right = s.right.max(d.right);
        let bottom = s.bottom.max(d.bottom);
        PixelRect::new(
            win_rect.left + (left as f64 * scale).round() as i32,
            win_rect.top + (top as f64 * scale).round() as i32,
            win_rect.left + (right as f64 * scale).round() as i32,
            win_rect.top + (bottom as f64 * scale).round() as i32,
        )
    }

    /// Window-oriented `surface_rect` and `dot_rect` in DIPs (for LiveGlass capture!).
    pub fn glass_window_rects(&self) -> (D2D_RECT_F, D2D_RECT_F) {
        let layout = self.layout();
        (
            self.strip_to_window_rect(layout.surface_rect),
            self.strip_to_window_rect(layout.dot_rect),
        )
    }

    pub fn tooltip_label(&self, hit: DockHit) -> Option<String> {
        match hit {
            DockHit::Start => Some("开始".into()),
            DockHit::Launchpad => Some("桌面菜单".into()),
            DockHit::Search => Some("iDock 搜索".into()),
            DockHit::TaskView => Some("任务视图".into()),
            DockHit::SizeGrip => Some("拖动调整大小 · 双击恢复默认".into()),
            DockHit::Overflow => Some("更多应用".into()),
            DockHit::RecycleBin => Some("回收站".into()),
            DockHit::Clock => Some("日历".into()),
            DockHit::ControlCenter => Some("系统托盘".into()),
            DockHit::Item(i) => self.items.get(i).map(|it| it.display_name.clone()),
        }
    }

    /// Renders the complete Dock (main glass capsule + control center dot + all animated icons & indicators)
    /// into a Direct2D render target.
    pub fn render(
        &self,
        dev: &GraphicsDevice,
        rt: &ID2D1RenderTarget,
        surface_bmp: Option<&ID2D1Bitmap>,
        dot_bmp: Option<&ID2D1Bitmap>,
        now_ms: i64,
    ) -> Result<()> {
        self.render_cached(dev, rt, surface_bmp, dot_bmp, None, now_ms)
    }

    /// Renders the Dock using a persistent per-surface GPU bitmap cache so hover magnification
    /// runs at 120fps with ZERO per-frame CPU->GPU icon texture uploads.
    pub fn render_cached(
        &self,
        dev: &GraphicsDevice,
        rt: &ID2D1RenderTarget,
        surface_bmp: Option<&ID2D1Bitmap>,
        dot_bmp: Option<&ID2D1Bitmap>,
        mut cache: Option<&mut SurfaceBitmapCache>,
        now_ms: i64,
    ) -> Result<()> {
        let layout = self.layout();
        let size = self.prefs.icon_size as f32;
        let strip_h = size + 22.0;
        let radius = strip_h * (self.prefs.roundness as f32) / 200.0;
        let light_panel = self.prefs.is_light_panel(self.system_light);
        let surf_pal = self.palette_for(self.surface_dark_ink);
        let dot_pal = self.palette_for(self.dot_dark_ink);
        let (live_surf, live_dot) = self.live_surface_and_dot(&layout);
        let surf_win = self.strip_to_window_rect(live_surf);
        let dot_win = self.strip_to_window_rect(live_dot);

        // 1. Paint main Surface glass panel (works natively on all 4 edges!)
        draw_glass_panel(
            &dev.d2d_factory,
            rt,
            &GlassDrawParams {
                bounds: surf_win,
                corner_radius: radius,
                shadow_radius: 12.0,
                finish: self.prefs.finish,
                dense: false,
                panel: false,
                flat: false,
                light_panel,
                high_contrast: self.high_contrast,
                live_bitmap: surface_bmp,
                rim: Some(&self.surface_rim),
                glint: if self.glint_opacity > 0.005 && !self.prefs.edge.is_side() {
                    Some((self.glint_x.position as f32, self.glint_opacity))
                } else {
                    None
                },
            },
        )?;

        // 2. Paint Dot (Control Center) glass panel
        draw_glass_panel(
            &dev.d2d_factory,
            rt,
            &GlassDrawParams {
                bounds: dot_win,
                corner_radius: radius,
                shadow_radius: 12.0,
                finish: self.prefs.finish,
                dense: false,
                panel: false,
                flat: false,
                light_panel,
                high_contrast: self.high_contrast,
                live_bitmap: dot_bmp,
                rim: Some(&self.dot_rim),
                glint: None,
            },
        )?;

        // 3. Paint divider (highlighted to Accent on SizeGrip hover/drag!) & section rules.
        //    Exact port of `DockWindow.Appearance.cs:465-476` + `DockWindow.Sections.cs`:
        //    Every vertical rule dynamically bisects its two flanking magnified icons, lifts inward,
        //    and stretches vertically (`1 + (a + b) / 2`) in lockstep with the hover wave!
        let mut rule_col = surf_pal.ink;
        if !self.high_contrast {
            rule_col.a = ((rule_col.a as f32) * 0.62).round() as u8;
        }
        let grip_col = if self.grip_active {
            surf_pal.accent
        } else {
            rule_col.lerp(surf_pal.accent, self.hover_motion.amount(DockHit::SizeGrip))
        };
        let rule_brush = |rect, color| {
            let ink = dev.ink.borrow_mut().resolve(rect, color);
            unsafe { rt.CreateSolidColorBrush(&d2d_color(ink), None) }
        };

        let grip_idx = layout.slots.iter().position(|(h, _)| *h == DockHit::SizeGrip);
        let div_left = grip_idx.and_then(|g| g.checked_sub(1));
        let div_right = grip_idx.and_then(|g| (g + 1 < layout.slots.len()).then_some(g + 1));
        let div_canon = self.dynamic_rule_rect(layout.divider_rect, div_left, div_right, size);
        let div_win = self.strip_to_window_rect(div_canon);
        unsafe {
            rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: div_win,
                    radiusX: 1.0,
                    radiusY: 1.0,
                },
                &rule_brush(div_win, grip_col)?,
            );
            if let Some(rx) = layout.recent_rule_x {
                let first_recent = layout.slots.iter().position(|(h, _)| {
                    matches!(*h, DockHit::Item(i) if self.items.get(i).is_some_and(|it| it.is_recent))
                });
                let base = D2D_RECT_F {
                    left: rx,
                    top: layout.divider_rect.top,
                    right: rx + 2.0,
                    bottom: layout.divider_rect.bottom,
                };
                let canon = self.dynamic_rule_rect(base, first_recent.and_then(|i| i.checked_sub(1)), first_recent, size);
                let r_win = self.strip_to_window_rect(canon);
                rt.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT { rect: r_win, radiusX: 1.0, radiusY: 1.0 },
                    &rule_brush(r_win, rule_col)?,
                );
            }
            if let Some(rx) = layout.bin_rule_x {
                let bin_idx = layout.slots.iter().position(|(h, _)| *h == DockHit::RecycleBin);
                let base = D2D_RECT_F {
                    left: rx,
                    top: layout.divider_rect.top,
                    right: rx + 2.0,
                    bottom: layout.divider_rect.bottom,
                };
                let canon = self.dynamic_rule_rect(base, bin_idx.and_then(|i| i.checked_sub(1)), bin_idx, size);
                let r_win = self.strip_to_window_rect(canon);
                rt.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT { rect: r_win, radiusX: 1.0, radiusY: 1.0 },
                    &rule_brush(r_win, rule_col)?,
                );
            }
        }

        // 3b. Paint live drag-reorder `DropSlot` (`DockControl.Reorder.cs` parity)
        let dragging_item_idx = if self.drag.is_active() {
            self.drag_visual.as_ref().map(|dv| dv.source_item_idx)
        } else {
            None
        };
        if let Some(ref dv) = self.drag_visual
            && self.drag.is_active()
            && !self.drag.is_outside()
        {
            let slot_sz = size + 4.0;
            let cx = dv.drop_slot_along.position as f32;
            let cy = (layout.surface_rect.top + layout.surface_rect.bottom) * 0.5;
            let ds_canon = D2D_RECT_F {
                left: cx - slot_sz * 0.5,
                top: cy - slot_sz * 0.5,
                right: cx + slot_sz * 0.5,
                bottom: cy + slot_sz * 0.5,
            };
            let ds_win = self.strip_to_window_rect(ds_canon);
            let ds_r = (size * 0.25).max(7.0);
            let ds_col = if self.high_contrast {
                surf_pal.accent
            } else {
                Rgba::new(174, 208, 250, 54)
            };
            let ds_brush = unsafe { rt.CreateSolidColorBrush(&d2d_color(ds_col), None)? };
            unsafe {
                rt.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: ds_win,
                        radiusX: ds_r,
                        radiusY: ds_r,
                    },
                    &ds_brush,
                );
            }
            // Subtle bottom accent bar inside DropSlot (`13 x 3`, opacity 0.78)
            let mut bar_col = surf_pal.ink;
            bar_col.a = ((bar_col.a as f32) * 0.78).round() as u8;
            let bar_brush = unsafe { rt.CreateSolidColorBrush(&d2d_color(bar_col), None)? };
            let bar_canon = D2D_RECT_F {
                left: cx - 6.5,
                top: ds_canon.bottom - 6.0,
                right: cx + 6.5,
                bottom: ds_canon.bottom - 3.0,
            };
            let bar_win = self.strip_to_window_rect(bar_canon);
            unsafe {
                rt.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: bar_win,
                        radiusX: 1.5,
                        radiusY: 1.5,
                    },
                    &bar_brush,
                );
            }
        }

        // 4. Paint every slot with spring magnification + click bounce + drag slide + settle offsets!
        //    When dragging, render the lifted source item LAST so it floats cleanly above neighbors!
        let mut base_xf = Matrix3x2::identity();
        unsafe { rt.GetTransform(&mut base_xf) };
        let now_inst = Instant::now();
        let mut deferred_drag_slot: Option<(usize, DockHit, D2D_RECT_F)> = None;
        self.tooltip_bounds.set(None);
        let mut hovered_tooltip_anchor: Option<(String, D2D_RECT_F)> = None;

        for (idx, &(hit, canon_rect)) in layout.slots.iter().enumerate() {
            if hit == DockHit::SizeGrip {
                continue;
            }
            if let DockHit::Item(i) = hit
                && dragging_item_idx == Some(i)
            {
                deferred_drag_slot = Some((idx, hit, canon_rect));
                continue;
            }
            let drawn_rect = self.draw_dock_slot(
                dev,
                rt,
                &layout,
                base_xf,
                idx,
                hit,
                canon_rect,
                size,
                &surf_pal,
                &dot_pal,
                &mut cache,
                now_ms,
                now_inst,
                false,
            )?;
            if self.hovered_hit == Some(hit)
                && !self.suppress_tooltip
                && !self.drag.is_active()
                && let Some(lbl) = self.tooltip_label(hit)
            {
                hovered_tooltip_anchor = Some((lbl, drawn_rect));
            }
        }

        // Paint lifted dragged icon on top (z-index 2, opacity 0.84)
        if let Some((idx, hit, canon_rect)) = deferred_drag_slot {
            let _ = self.draw_dock_slot(
                dev,
                rt,
                &layout,
                base_xf,
                idx,
                hit,
                canon_rect,
                size,
                &surf_pal,
                &dot_pal,
                &mut cache,
                now_ms,
                now_inst,
                true,
            )?;
        }

        unsafe { rt.SetTransform(&base_xf) };

        // 5. Paint `UnpinCue` pill when pulled >48 DIP outside strip for >200ms (`DockControl.xaml`)
        if self.drag.is_active() && self.drag.is_unpin_armed() {
            let text = "释放以取消固定；拖回 Dock 撤销";
            let fmt = dev.ui_format(12.0, FontWeight::Medium)?;
            let tw = dev.measure_text(text, &fmt, 360.0, 26.0).0 + 20.0;
            let th = 26.0f32;
            let cx = (surf_win.left + surf_win.right) * 0.5;
            let pill = match self.prefs.edge {
                DockEdge::Top => D2D_RECT_F {
                    left: (cx - tw * 0.5).max(4.0),
                    top: surf_win.bottom + 8.0,
                    right: (cx + tw * 0.5).min(layout.total_w - 4.0),
                    bottom: surf_win.bottom + 8.0 + th,
                },
                DockEdge::Bottom => D2D_RECT_F {
                    left: (cx - tw * 0.5).max(4.0),
                    top: (surf_win.top - th - 8.0).max(2.0),
                    right: (cx + tw * 0.5).min(layout.total_w - 4.0),
                    bottom: (surf_win.top - 8.0).max(2.0 + th),
                },
                DockEdge::Left | DockEdge::Right => D2D_RECT_F {
                    left: 4.0,
                    top: 6.0,
                    right: (4.0 + tw).min(layout.total_h - 4.0),
                    bottom: 6.0 + th,
                },
            };
            let bg = unsafe { rt.CreateSolidColorBrush(&d2d_color(Rgba::from_argb(0xE04B_2020)), None)? };
            let bd = unsafe { rt.CreateSolidColorBrush(&d2d_color(Rgba::from_argb(0xFFE0_8A8A)), None)? };
            let rr = D2D1_ROUNDED_RECT { rect: pill, radiusX: 8.0, radiusY: 8.0 };
            unsafe {
                rt.FillRoundedRectangle(&rr, &bg);
                rt.DrawRoundedRectangle(&rr, &bd, 1.0, None);
            }
            let _ = draw_text_aligned(
                dev,
                rt,
                text,
                pill,
                12.0,
                FontWeight::Medium,
                Rgba::WHITE,
                DWRITE_TEXT_ALIGNMENT_CENTER,
            );
        } else if let Some((label, icon_rect)) = hovered_tooltip_anchor {
            // Keep hover text aligned with the magnified icon on every Dock edge.
            let fmt = dev.ui_format(12.0, FontWeight::SemiBold)?;
            let tw = (dev.measure_text(&label, &fmt, 220.0, 22.0).0 + 18.0).clamp(42.0, 220.0);
            let th = 22.0f32;
            let (win_w, win_h) = if self.prefs.edge.is_side() {
                (layout.total_h, layout.total_w)
            } else {
                (layout.total_w, layout.total_h)
            };
            let label_rect = match self.prefs.edge {
                DockEdge::Bottom => {
                    let cx = (icon_rect.left + icon_rect.right) * 0.5;
                    let left = (cx - tw * 0.5).clamp(4.0, (win_w - tw - 4.0).max(4.0));
                    let bottom = (icon_rect.top - 14.0).max(th + 2.0);
                    D2D_RECT_F { left, top: bottom - th, right: left + tw, bottom }
                }
                DockEdge::Top => {
                    let cx = (icon_rect.left + icon_rect.right) * 0.5;
                    let left = (cx - tw * 0.5).clamp(4.0, (win_w - tw - 4.0).max(4.0));
                    let top = (icon_rect.bottom + 14.0).min((win_h - th - 2.0).max(2.0));
                    D2D_RECT_F { left, top, right: left + tw, bottom: top + th }
                }
                DockEdge::Left => {
                    let cy = (icon_rect.top + icon_rect.bottom) * 0.5;
                    let top = (cy - th * 0.5).clamp(4.0, (win_h - th - 4.0).max(4.0));
                    let left = (icon_rect.right + 11.0).min((win_w - tw - 2.0).max(2.0));
                    D2D_RECT_F { left, top, right: (left + tw).min(win_w - 2.0), bottom: top + th }
                }
                DockEdge::Right => {
                    let cy = (icon_rect.top + icon_rect.bottom) * 0.5;
                    let top = (cy - th * 0.5).clamp(4.0, (win_h - th - 4.0).max(4.0));
                    let right = (icon_rect.left - 11.0).max(tw + 2.0);
                    D2D_RECT_F { left: (right - tw).max(2.0), top, right, bottom: top + th }
                }
            };
            self.tooltip_bounds.set(Some(label_rect));
            let dark_text = self.tooltip_dark_ink.unwrap_or(light_panel);
            let alpha = self.hovered_hit.map_or(1., |hit| 0.36 + 0.64 * self.hover_motion.amount(hit));
            let fade = |c: Rgba| Rgba { a: (c.a as f32 * alpha).round() as u8, ..c };
            let fg_col = if dark_text {
                Rgba::from_argb(0xFF1F_242D)
            } else {
                Rgba::from_argb(0xFFF6_F7F9)
            };
            // Opaque finishes have no local backdrop sample. Shade only the glyphs.
            if self.tooltip_dark_ink.is_none() && dev.ink.borrow().background.is_none() {
                let shadow = if light_panel { 0x70FF_FFFF } else { 0x7000_0000 };
                for (dx, dy) in [(-1., 0.), (1., 0.), (0., -1.), (0., 1.)] {
                    let shifted = D2D_RECT_F {
                        left: label_rect.left + dx, right: label_rect.right + dx,
                        top: label_rect.top + dy, bottom: label_rect.bottom + dy,
                    };
                    draw_text_aligned(dev, rt, &label, shifted, 12.0, FontWeight::SemiBold,
                        fade(Rgba::from_argb(shadow)), DWRITE_TEXT_ALIGNMENT_CENTER)?;
                }
            }
            draw_text_aligned(
                dev,
                rt,
                &label,
                label_rect,
                12.0,
                FontWeight::SemiBold,
                fade(fg_col),
                DWRITE_TEXT_ALIGNMENT_CENTER,
            )?;
        }

        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_dock_slot(
        &self,
        dev: &GraphicsDevice,
        rt: &ID2D1RenderTarget,
        layout: &DockLayout,
        base_xf: Matrix3x2,
        idx: usize,
        hit: DockHit,
        canon_rect: D2D_RECT_F,
        size: f32,
        surf_pal: &ThemePalette,
        dot_pal: &ThemePalette,
        cache: &mut Option<&mut SurfaceBitmapCache>,
        now_ms: i64,
        now_inst: Instant,
        is_lifted_drag: bool,
    ) -> Result<D2D_RECT_F> {
        let anim = self.slot_anims.get(idx);
        let mut scale = 1.0 + anim.map_or(0.0, |a| a.zoom.position);
        let mut shift_along = anim.map_or(0.0, |a| a.shift_x.position);
        let mut shift_across = -LENS_LIFT * (scale - 1.0); // negative = toward screen interior

        // Drag neighbor slide & lifted dragged icon follow (`DockControl.Reorder.cs`)
        if let DockHit::Item(i) = hit {
            if let Some(ref dv) = self.drag_visual
                && self.drag.is_active()
                && i < dv.original_centers.len()
            {
                scale = 1.0;
                if is_lifted_drag {
                    let lo = dv.original_centers[0];
                    let hi = *dv.original_centers.last().unwrap_or(&lo);
                    let dest = (dv.original_centers[i] + (dv.cur_along - dv.down_along)).clamp(lo, hi);
                    shift_along = dest - dv.original_centers[i];
                    let perp = (dv.cur_across - dv.down_across).clamp(-16.0, 16.0);
                    shift_across = perp - 6.0;
                } else if let Some(sp) = dv.neighbor_offsets.get(i) {
                    shift_along = sp.position;
                    shift_across = 0.0;
                }
            } else if let Some(&(delta, started)) = self.settle_offsets.get(&self.items[i].id) {
                let t = (now_inst.duration_since(started).as_secs_f64() / 0.155).clamp(0.0, 1.0);
                let rem = (1.0 - t).powi(3);
                shift_along += delta * rem;
            }
        }

        if !is_lifted_drag
            && let Some(a) = anim
            && let Some(start) = a.bounce_start_ms
        {
            // Bounce hops relative to the live magnified height so clicking a hovered icon jumps unmistakably!
            let live_zoom = a.zoom.position;
            let live_y = -LENS_LIFT * live_zoom;
            let b = click_bounce_pose(
                (now_ms - start) as f64,
                live_zoom,
                live_y,
                size as f64,
                -1.0,
            );
            if b.active {
                scale = b.scale;
                shift_across = b.offset_y;
            }
        }

        let rect = self.strip_to_window_rect(canon_rect);
        let (dx_win, dy_win, pivot_x, pivot_y) = match self.prefs.edge {
            DockEdge::Bottom => (
                shift_along as f32,
                shift_across as f32,
                (rect.left + rect.right) * 0.5,
                rect.bottom,
            ),
            DockEdge::Top => (
                shift_along as f32,
                -(shift_across as f32),
                (rect.left + rect.right) * 0.5,
                rect.top,
            ),
            DockEdge::Right => (
                shift_across as f32,
                shift_along as f32,
                rect.right,
                (rect.top + rect.bottom) * 0.5,
            ),
            DockEdge::Left => (
                -(shift_across as f32),
                shift_along as f32,
                rect.left,
                (rect.top + rect.bottom) * 0.5,
            ),
        };

        let s = scale as f32;
        let local = Matrix3x2 {
            M11: s,
            M12: 0.0,
            M21: 0.0,
            M22: s,
            M31: pivot_x - pivot_x * s + dx_win,
            M32: pivot_y - pivot_y * s + dy_win,
        };
        unsafe { rt.SetTransform(&mul_m3x2(local, base_xf)) };

        // In Clear (`无界`) mode paint soft drop shadow halo behind every icon
        if self.prefs.finish == Finish::Clear && !self.high_contrast {
            let halo_r = (rect.right - rect.left) * 0.28;
            for &(pad, dy, alpha) in &[(5.0f32, 3.0f32, 0x07u8), (2.5, 2.0, 0x0Bu8), (0.5, 1.5, 0x0Fu8)] {
                let sr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: rect.left - pad,
                        top: rect.top - pad + dy,
                        right: rect.right + pad,
                        bottom: rect.bottom + pad + dy,
                    },
                    radiusX: halo_r + pad * 0.5,
                    radiusY: halo_r + pad * 0.5,
                };
                if let Ok(sb) = unsafe { rt.CreateSolidColorBrush(&d2d_color(Rgba::new(0, 0, 0, alpha)), None) } {
                    unsafe { rt.FillRoundedRectangle(&sr, &sb) };
                }
            }
        }

        let icon_opacity = if is_lifted_drag {
            if self.drag.is_unpin_armed() { 0.52 } else { 0.84 }
        } else {
            1.0
        };

        let glyph_ink = if matches!(hit, DockHit::Launchpad | DockHit::Search | DockHit::TaskView | DockHit::RecycleBin)
            && matches!(self.prefs.finish, Finish::Liquid | Finish::Clear) && !self.high_contrast {
            let sample = D2D_RECT_F {
                left: rect.left * s + local.M31, right: rect.right * s + local.M31,
                top: rect.top * s + local.M32, bottom: rect.bottom * s + local.M32,
            };
            dev.ink.borrow_mut().resolve(sample, surf_pal.ink)
        } else {
            surf_pal.ink
        };
        match hit {
            DockHit::Start => vector_art::draw_windows_logo(rt, rect)?,
            DockHit::Launchpad => vector_art::draw_launchpad_glyph(&dev.d2d_factory, rt, rect, glyph_ink)?,
            DockHit::Search => vector_art::draw_search_icon(&dev.d2d_factory, rt, rect, glyph_ink)?,
            DockHit::TaskView => vector_art::draw_task_view_icon(rt, rect, glyph_ink)?,
            DockHit::RecycleBin => vector_art::draw_recycle_bin_icon(&dev.d2d_factory, rt, rect, glyph_ink)?,
            DockHit::Overflow => vector_art::draw_overflow_icon(
                dev,
                rt,
                rect,
                layout.overflow_count,
                layout.overflow_active,
                surf_pal.ink,
            )?,
            DockHit::ControlCenter => {
                crate::widgets::draw_tool_button(dev, rt, rect, "\u{E712}", (rect.right - rect.left) * 0.58,
                    FontWeight::Normal, crate::device::FontFace::Symbol, dot_pal.ink,
                    dot_pal.hover, None, 0., 0.)?;
            }
            DockHit::Clock => {
                let now = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
                let mid = (rect.top + rect.bottom) * 0.5;
                for (label, top, size, weight) in [
                    (format!("{:02}:{:02}", now.wHour, now.wMinute), mid - 17., 13., FontWeight::Bold),
                    (format!("{:02}/{:02}", now.wMonth, now.wDay), mid, 11., FontWeight::Normal),
                ] {
                    crate::panels::draw_text_aligned(dev, rt, &label,
                        D2D_RECT_F {top, bottom: top + 17., ..rect}, size, weight, surf_pal.ink, DWRITE_TEXT_ALIGNMENT_CENTER)?;
                }
            }
            DockHit::Item(i) => {
                let item = &self.items[i];
                if item.id == "Files" || item.kind == DockItemKind::Stack {
                    vector_art::draw_files_art(&dev.d2d_factory, rt, rect)?;
                } else if let Some(ref bmp) = item.icon {
                    let key = {
                        use std::hash::{Hash, Hasher};
                        let mut h = std::collections::hash_map::DefaultHasher::new();
                        item.id.hash(&mut h);
                        bmp.width.hash(&mut h);
                        bmp.height.hash(&mut h);
                        bmp.bgra.as_ptr().hash(&mut h);
                        h.finish()
                    };
                    if let Some(c) = cache.as_deref_mut()
                        && let Some(cached_bmp) = c.get_or_upload_icon(rt, key, bmp)
                    {
                        unsafe {
                            rt.DrawBitmap(
                                &cached_bmp,
                                Some(&rect),
                                icon_opacity,
                                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                                None,
                            );
                        }
                    } else {
                        draw_icon_bitmap(rt, rect, bmp)?;
                    }
                } else {
                    vector_art::draw_default_art(dev, rt, rect, &item.display_name)?;
                }
                if item.activity != Activity::default() {
                    vector_art::draw_activity_overlay(dev, rt, rect, item.activity)?;
                }
                if item.is_recent {
                    use crate::device::pt;
                    use windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE;
                    let r = ((rect.right - rect.left) * 0.16).clamp(5., 10.);
                    let x = rect.right - r;
                    let y = rect.bottom - r;
                    let face = D2D1_ELLIPSE { point: pt(x, y), radiusX: r, radiusY: r };
                    unsafe {
                        let fill = rt.CreateSolidColorBrush(&d2d_color(Rgba::new(32, 39, 54, 245)), None)?;
                        let ink = rt.CreateSolidColorBrush(&d2d_color(Rgba::WHITE), None)?;
                        rt.FillEllipse(&face, &fill);
                        rt.DrawEllipse(&face, &ink, 1., None);
                        rt.DrawLine(pt(x, y - r * 0.64), pt(x, y), &ink, 1.35, None);
                        rt.DrawLine(pt(x, y), pt(x + r * 0.48, y + r * 0.25), &ink, 1.35, None);
                    }
                }
                // Running dot / active pill shares icon transform and adapts to all 4 edges!
                if !is_lifted_drag && self.prefs.indicators && (item.running || item.active) {
                    let ind_len = if item.active { 14.0 } else { 4.0 };
                    let ind_rect = match self.prefs.edge {
                        DockEdge::Bottom => {
                            let cx = (rect.left + rect.right) * 0.5;
                            D2D_RECT_F { left: cx - ind_len * 0.5, top: rect.bottom + 1.0, right: cx + ind_len * 0.5, bottom: rect.bottom + 5.0 }
                        }
                        DockEdge::Top => {
                            let cx = (rect.left + rect.right) * 0.5;
                            D2D_RECT_F { left: cx - ind_len * 0.5, top: rect.top - 5.0, right: cx + ind_len * 0.5, bottom: rect.top - 1.0 }
                        }
                        DockEdge::Right => {
                            let cy = (rect.top + rect.bottom) * 0.5;
                            D2D_RECT_F { left: rect.right + 1.0, top: cy - ind_len * 0.5, right: rect.right + 5.0, bottom: cy + ind_len * 0.5 }
                        }
                        DockEdge::Left => {
                            let cy = (rect.top + rect.bottom) * 0.5;
                            D2D_RECT_F { left: rect.left - 5.0, top: cy - ind_len * 0.5, right: rect.left - 1.0, bottom: cy + ind_len * 0.5 }
                        }
                    };
                    let ind_ink = dev.ink.borrow_mut().resolve(ind_rect, surf_pal.ink);
                    let ind_b = unsafe { rt.CreateSolidColorBrush(&d2d_color(ind_ink), None)? };
                    unsafe {
                        rt.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT { rect: ind_rect, radiusX: 2.0, radiusY: 2.0 },
                            &ind_b,
                        );
                    }
                }
            }
            DockHit::SizeGrip => {}
        }

        Ok(D2D_RECT_F {
            left: (rect.left - pivot_x) * s + pivot_x + dx_win,
            top: (rect.top - pivot_y) * s + pivot_y + dy_win,
            right: (rect.right - pivot_x) * s + pivot_x + dx_win,
            bottom: (rect.bottom - pivot_y) * s + pivot_y + dy_win,
        })
    }

    pub fn dynamic_rule_rect(
        &self,
        base_r: D2D_RECT_F,
        left_slot: Option<usize>,
        right_slot: Option<usize>,
        size: f32,
    ) -> D2D_RECT_F {
        let (mut a, mut ax) = (0.0f32, 0.0f32);
        let (mut b, mut bx) = (0.0f32, 0.0f32);
        if let Some(li) = left_slot
            && let Some(sa) = self.slot_anims.get(li)
        {
            a = sa.zoom.position as f32;
            ax = sa.shift_x.position as f32;
        }
        if let Some(ri) = right_slot
            && let Some(sb) = self.slot_anims.get(ri)
        {
            b = sb.zoom.position as f32;
            bx = sb.shift_x.position as f32;
        }
        let left_edge = ax + a * size * 0.5;
        let right_edge = bx - b * size * 0.5;
        let shift_along = (left_edge + right_edge) * 0.5;
        let lift_l = -(LENS_LIFT as f32) * a;
        let lift_r = -(LENS_LIFT as f32) * b;
        let shift_across = (lift_l + lift_r) * 0.5 - (a + b) * size * 0.25;
        let stretch = 1.0 + (a + b) * 0.5;
        let mid_y = (base_r.top + base_r.bottom) * 0.5 + shift_across;
        let half_h = (base_r.bottom - base_r.top) * 0.5 * stretch;
        D2D_RECT_F {
            left: base_r.left + shift_along,
            top: mid_y - half_h,
            right: base_r.right + shift_along,
            bottom: mid_y + half_h,
        }
    }

    pub fn window_pixel_rect(&self, work: PixelRect, bounds: PixelRect, scale: f64) -> PixelRect {
        let layout = self.layout();
        let (w_dip, h_dip) = if self.prefs.edge.is_side() {
            (layout.total_h, layout.total_w)
        } else {
            (layout.total_w, layout.total_h)
        };
        let w = (w_dip as f64 * scale).round() as i32;
        let h = (h_dip as f64 * scale).round() as i32;
        let outer = self.prefs.edge.boundary(bounds);
        let (x, y) = self.prefs.edge.place(work, outer, w, h, scale);
        PixelRect::new(x, y, x + w, y + h)
    }
}

pub fn draw_icon_bitmap(rt: &ID2D1RenderTarget, dst: D2D_RECT_F, icon: &IconBitmap) -> Result<()> {
    let props = D2D1_BITMAP_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
    };
    let bmp = unsafe {
        rt.CreateBitmap(
            D2D_SIZE_U {
                width: icon.width,
                height: icon.height,
            },
            Some(icon.bgra.as_ptr().cast()),
            icon.width * 4,
            &props,
        )?
    };
    unsafe {
        rt.DrawBitmap(
            &bmp,
            Some(&dst),
            1.0,
            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
            None,
        );
    }
    Ok(())
}

#[allow(dead_code)]
const _KEEP_EDGE_IMPORT: Option<DockEdge> = None;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_edge_coordinate_roundtrip_and_transparent_headroom() {
        for edge in [DockEdge::Bottom, DockEdge::Top, DockEdge::Left, DockEdge::Right] {
            let mut prefs = DesktopPreferences::default();
            prefs.edge = edge;
            let state = DockStripState::new(prefs);
            let lay = state.layout();
            let surf_win = state.strip_to_window_rect(lay.surface_rect);
            let cx = (surf_win.left + surf_win.right) * 0.5;
            let cy = (surf_win.top + surf_win.bottom) * 0.5;
            assert!(state.is_point_interactive(cx, cy), "center of capsule must be interactive on {edge:?}");

            // Empty transparent rise headroom must pass clicks through (HTTRANSPARENT)!
            let empty_canon = D2D_RECT_F {
                left: lay.surface_rect.left + 10.0,
                top: 2.0,
                right: lay.surface_rect.left + 20.0,
                bottom: 6.0,
            };
            let empty_win = state.strip_to_window_rect(empty_canon);
            assert!(
                !state.is_point_interactive(
                    (empty_win.left + empty_win.right) * 0.5,
                    (empty_win.top + empty_win.bottom) * 0.5
                ),
                "empty transparent headroom must be click-through on {edge:?}"
            );
        }
    }

    #[test]
    fn drag_visual_reorders_pinned_items_and_computes_settle() {
        let mut state = DockStripState::new(DesktopPreferences::default());
        state.items.push(DockIconItem {
            id: "AppB".into(),
            display_name: "AppB".into(),
            kind: DockItemKind::Application,
            is_pinned: true,
            running: false,
            active: false,
            is_recent: false,
            icon: None,
            activity: Activity::default(),
        });
        state.items.push(DockIconItem {
            id: "AppC".into(),
            display_name: "AppC".into(),
            kind: DockItemKind::Application,
            is_pinned: true,
            running: false,
            active: false,
            is_recent: false,
            icon: None,
            activity: Activity::default(),
        });
        let lay = state.layout();
        let centers: Vec<f64> = lay
            .slots
            .iter()
            .filter_map(|(h, r)| matches!(h, DockHit::Item(_)).then_some(((r.left + r.right) * 0.5) as f64))
            .collect();
        assert_eq!(centers.len(), 3);
        let mid_y = ((lay.surface_rect.top + lay.surface_rect.bottom) * 0.5) as f64;
        assert!(state.begin_drag_visual(0, centers[0], mid_y));
        assert!(state.drag.is_active());
        state.update_drag_visual(centers[2] + 5.0, mid_y, 100);
        assert_eq!(state.drag.target_index(), 2);
        let before = state.snapshot_before_reorder();
        let res = state.drag.complete().unwrap();
        assert!(res.requests_reorder);
        assert_eq!(res.start_index, 0);
        assert_eq!(res.target_index, 2);
        let moved = state.items.remove(0);
        state.items.insert(2, moved);
        state.apply_settle_from(&before);
        assert!(!state.settle_offsets.is_empty());
    }

    #[test]
    fn dynamic_divider_shifts_lifts_and_stretches_with_magnification() {
        let mut prefs = DesktopPreferences::default();
        prefs.zoom = 100.0;
        let mut state = DockStripState::new(prefs);
        let lay = state.layout();
        let grip_idx = lay.slots.iter().position(|(h, _)| *h == DockHit::SizeGrip).unwrap();
        let left_slot = grip_idx.checked_sub(1).unwrap();
        let right_slot = grip_idx + 1;
        // Hover right on the left flanking icon (Launchpad) with 100% magnification
        let (_, left_rect) = lay.slots[left_slot];
        state.pointer_in_strip = true;
        state.pointer_x = Some((left_rect.left + left_rect.right) * 0.5);
        for _ in 0..40 {
            state.step_animations(1.0 / 60.0, 0, false);
        }
        let base = lay.divider_rect;
        let dyn_r = state.dynamic_rule_rect(base, Some(left_slot), Some(right_slot), state.prefs.icon_size as f32);
        let base_h = base.bottom - base.top;
        let dyn_h = dyn_r.bottom - dyn_r.top;
        assert!(dyn_h > base_h * 1.45, "divider must stretch vertically at 100% zoom: base={base_h}, dyn={dyn_h}");
        assert!(dyn_r.top < base.top - 10.0, "divider must lift upward with magnified flanking icons");
        assert!(dyn_r.left > base.left + 8.0, "divider must shift rightward away from enlarged left icon");
    }

    #[test]
    fn magnification_100_percent_never_overlaps_any_adjacent_icons() {
        let mut prefs = DesktopPreferences::default();
        prefs.zoom = 100.0;
        prefs.recycle_bin = true;
        let mut state = DockStripState::new(prefs);
        for name in ["Edge", "Code", "Terminal", "Notes"] {
            state.items.push(DockIconItem {
                id: name.into(),
                display_name: name.into(),
                kind: DockItemKind::Application,
                is_pinned: true,
                running: true,
                active: false,
                is_recent: false,
                icon: None,
                activity: Activity::default(),
            });
        }
        let lay = state.layout();
        let size = state.prefs.icon_size as f32;
        for &(_, target_rect) in lay.slots.iter().filter(|(h, _)| !matches!(h, DockHit::SizeGrip | DockHit::Clock | DockHit::ControlCenter)) {
            state.pointer_in_strip = true;
            state.pointer_x = Some((target_rect.left + target_rect.right) * 0.5);
            for _ in 0..50 {
                state.step_animations(1.0 / 60.0, 0, false);
            }
            let mut prev_right = f32::NEG_INFINITY;
            for (idx, &(hit, rect)) in lay.slots.iter().enumerate() {
                if matches!(hit, DockHit::SizeGrip | DockHit::Clock | DockHit::ControlCenter) {
                    continue;
                }
                let a = &state.slot_anims[idx];
                let half_grow = a.zoom.position as f32 * size * 0.5;
                let shift = a.shift_x.position as f32;
                let left = rect.left + shift - half_grow;
                let right = rect.right + shift + half_grow;
                assert!(
                    left >= prev_right - 0.5,
                    "icon overlap detected at slot {idx} ({hit:?}): left={left}, prev_right={prev_right}"
                );
                prev_right = right;
            }
        }
    }
}
