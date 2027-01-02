use idock_core::layout::DockEdge;
use idock_core::motion::{Easing, duration_for};
use std::time::Instant;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_LAYER_OPTIONS_NONE, D2D1_LAYER_PARAMETERS,
    ID2D1RenderTarget,
};
use windows_core::Result;
use windows_numerics::Matrix3x2;

use crate::vector_art::mul_m3x2;

#[derive(Debug, Clone, Copy)]
pub struct MotionPose {
    pub scale: f32,
    pub offset_x: f32,
    pub offset_y: f32,
    pub opacity: f32,
    pub active: bool,
    pub finished_close: bool,
}

impl MotionPose {
    pub const IDENTITY: Self = Self {
        scale: 1.0,
        offset_x: 0.0,
        offset_y: 0.0,
        opacity: 1.0,
        active: false,
        finished_close: false,
    };
}

/// Only active rows have springs. Hit testing always uses the current input.
#[derive(Debug, Clone)]
pub struct HoverMotion<T>(Vec<(T, idock_core::motion::Spring)>);

impl<T> Default for HoverMotion<T> {
    fn default() -> Self { Self(Vec::new()) }
}

impl<T: Copy + PartialEq> HoverMotion<T> {
    pub fn amount(&self, key: T) -> f32 {
        self.0.iter().find(|(k, _)| *k == key).map_or(0., |(_, v)| v.position as f32)
    }

    pub fn step(&mut self, target: Option<T>, dt: f64, reduced: bool) -> bool {
        if let Some(k) = target && !self.0.iter().any(|(key, _)| *key == k) {
            self.0.push((k, Default::default()));
        }
        let mut moving = false;
        self.0.retain_mut(|(key, spring)| {
            let on = Some(*key) == target;
            let goal = if on { 1. } else { 0. };
            moving |= spring.position != goal || spring.velocity != 0.;
            if reduced {
                *spring = idock_core::motion::Spring::new(goal);
            } else {
                moving |= spring.step(goal, dt, if on { 48. } else { 54. });
            }
            on || spring.position != 0. || spring.velocity != 0.
        });
        moving
    }
}

/// Exact port of `PanelMotion.Play` + `DockWindow.Desktop.cs` + `DockWindow.Overlay` + `MenuBar.Reveal`
/// with smooth mid-flight reversal via `duration_for(ms, remaining)`.
#[derive(Debug, Clone)]
pub struct TransitionAnim {
    pub opening: bool,
    pub active: bool,
    started: Instant,
    duration_ms: f64,
    fade_ms: f64,
    from_scale: f64,
    to_scale: f64,
    from_x: f64,
    to_x: f64,
    from_y: f64,
    to_y: f64,
    from_opacity: f64,
    to_opacity: f64,
    reversing: bool,
    sine_move: bool,
    pub origin_x: f32,
    pub origin_y: f32,
    last_pose: MotionPose,
}

impl Default for TransitionAnim {
    fn default() -> Self {
        Self {
            opening: true,
            active: false,
            started: Instant::now(),
            duration_ms: 170.0,
            fade_ms: 125.0,
            from_scale: 1.0,
            to_scale: 1.0,
            from_x: 0.0,
            to_x: 0.0,
            from_y: 0.0,
            to_y: 0.0,
            from_opacity: 1.0,
            to_opacity: 1.0,
            reversing: false,
            sine_move: false,
            origin_x: 0.5,
            origin_y: 0.5,
            last_pose: MotionPose::IDENTITY,
        }
    }
}

impl TransitionAnim {
    /// Standard `BarPanel` / `Settings` / `ContextMenu` / `Stage` open or close transition (`PanelMotion.Play`).
    pub fn play_panel(
        &mut self,
        edge: DockEdge,
        open: bool,
        resume: bool,
        duration: i32,
        fade_duration: i32,
        travel: f64,
        origin_x: f32,
        origin_y: f32,
        reduced_motion: bool,
    ) {
        self.origin_x = origin_x.clamp(0.05, 0.95);
        self.origin_y = origin_y.clamp(0.0, 1.0);
        if reduced_motion {
            self.active = false;
            self.opening = open;
            self.last_pose = MotionPose {
                scale: 1.0,
                offset_x: 0.0,
                offset_y: 0.0,
                opacity: if open { 1.0 } else { 0.0 },
                active: false,
                finished_close: !open,
            };
            return;
        }
        let (dx, dy) = edge.direction();
        let cur = if resume && self.active {
            self.sample()
        } else if resume {
            self.last_pose
        } else {
            MotionPose {
                scale: 0.955,
                offset_x: (dx as f64 * travel) as f32,
                offset_y: (dy as f64 * travel) as f32,
                opacity: 0.0,
                active: true,
                finished_close: false,
            }
        };
        let reversing = resume && self.active;
        let mut dur = duration;
        let mut fdur = fade_duration;
        if reversing {
            let target_s = if open { 1.0 } else { 0.965 };
            let target_o = if open { 1.0 } else { 0.0 };
            let remaining = ((cur.scale as f64 - target_s).abs() / 0.045)
                .max((cur.opacity as f64 - target_o).abs());
            dur = duration_for(duration.max(0) as u32, remaining) as i32;
            fdur = dur.min(duration_for(fade_duration.max(0) as u32, remaining) as i32);
        }

        let end_travel = if open { 0.0 } else { travel.min(12.0) };
        self.opening = open;
        self.active = true;
        self.started = Instant::now();
        self.duration_ms = dur.max(1) as f64;
        self.fade_ms = fdur.max(1) as f64;
        self.from_scale = cur.scale as f64;
        self.to_scale = if open { 1.0 } else { 0.965 };
        self.from_x = cur.offset_x as f64;
        self.to_x = dx as f64 * end_travel;
        self.from_y = cur.offset_y as f64;
        self.to_y = dy as f64 * end_travel;
        self.from_opacity = cur.opacity as f64;
        self.to_opacity = if open { 1.0 } else { 0.0 };
        self.reversing = reversing;
        self.sine_move = false;
        self.last_pose = self.sample();
    }

    /// `DesktopPicker` full-screen launchpad zoom + backdrop fade (`DockWindow.Desktop.cs`).
    pub fn play_picker(&mut self, open: bool, reduced_motion: bool) {
        self.origin_x = 0.5;
        self.origin_y = 0.5;
        if reduced_motion {
            self.active = false;
            self.opening = open;
            self.last_pose = MotionPose {
                scale: 1.0,
                offset_x: 0.0,
                offset_y: 0.0,
                opacity: if open { 1.0 } else { 0.0 },
                active: false,
                finished_close: !open,
            };
            return;
        }
        let reversing = self.active && self.opening != open;
        let cur = self.sample();
        self.opening = open;
        self.active = true;
        self.started = Instant::now();
        let remaining = if reversing { if open { 1. - cur.opacity } else { cur.opacity } } else { 1. };
        self.duration_ms = duration_for(if open { 215 } else { 145 }, remaining as f64) as f64;
        self.fade_ms = self.duration_ms.min(if open { 150. } else { 125. });
        self.from_scale = if open && !reversing { 0.945 } else { cur.scale as f64 };
        self.to_scale = if open { 1.0 } else { 0.96 };
        self.from_x = 0.0;
        self.to_x = 0.0;
        self.from_y = 0.0;
        self.to_y = 0.0;
        self.from_opacity = if open && !reversing { 0.0 } else { cur.opacity as f64 };
        self.to_opacity = if open { 1.0 } else { 0.0 };
        self.reversing = reversing;
        self.sine_move = false;
        self.last_pose = self.sample();
    }

    /// `WindowGallery` crisp Preview/Switch/Overview fade (`85ms`, `0.65 -> 1.0`).
    pub fn play_fade(&mut self, open: bool, from_alpha: f64, duration_ms: f64, reduced_motion: bool) {
        self.origin_x = 0.5;
        self.origin_y = 0.5;
        if reduced_motion {
            self.active = false;
            self.opening = open;
            self.last_pose = MotionPose {
                scale: 1.0,
                offset_x: 0.0,
                offset_y: 0.0,
                opacity: if open { 1.0 } else { 0.0 },
                active: false,
                finished_close: !open,
            };
            return;
        }
        let reversing = self.active && self.opening != open;
        let cur = self.sample();
        self.opening = open;
        self.active = true;
        self.started = Instant::now();
        self.duration_ms = duration_ms.max(1.0);
        self.fade_ms = duration_ms.max(1.0);
        self.from_scale = if open && !reversing { 0.985 } else { cur.scale as f64 };
        self.to_scale = if open { 1.0 } else { 0.985 };
        self.from_x = 0.0;
        self.to_x = 0.0;
        self.from_y = 0.0;
        self.to_y = 0.0;
        self.from_opacity = if open && !reversing { from_alpha } else { cur.opacity as f64 };
        self.to_opacity = if open { 1.0 } else { 0.0 };
        self.reversing = reversing;
        self.sine_move = true;
        self.last_pose = self.sample();
    }

    /// `DockWindow.Overlay` (175ms/145ms) & `MenuBar.Reveal` (155ms/125ms) slide + fade transition.
    pub fn play_slide(
        &mut self,
        dx: i32,
        dy: i32,
        distance: f64,
        open: bool,
        open_ms: i32,
        close_ms: i32,
        sine: bool,
        reduced_motion: bool,
    ) {
        self.origin_x = 0.5;
        self.origin_y = 0.5;
        if reduced_motion {
            self.active = false;
            self.opening = open;
            self.last_pose = MotionPose {
                scale: 1.0,
                offset_x: if open { 0.0 } else { (dx as f64 * distance) as f32 },
                offset_y: if open { 0.0 } else { (dy as f64 * distance) as f32 },
                opacity: if open { 1.0 } else { 0.0 },
                active: false,
                finished_close: !open,
            };
            return;
        }
        let reversing = self.active;
        let cur = if reversing {
            self.sample()
        } else {
            MotionPose {
                scale: 1.0,
                offset_x: if open { (dx as f64 * distance) as f32 } else { 0.0 },
                offset_y: if open { (dy as f64 * distance) as f32 } else { 0.0 },
                opacity: if open { 0.0 } else { 1.0 },
                active: true,
                finished_close: false,
            }
        };
        let end_x = if open { 0.0 } else { dx as f64 * distance };
        let end_y = if open { 0.0 } else { dy as f64 * distance };
        let end_o = if open { 1.0 } else { 0.0 };
        let dist_rem = if dx != 0 {
            (cur.offset_x as f64 - end_x).abs() / distance.max(1.0)
        } else {
            (cur.offset_y as f64 - end_y).abs() / distance.max(1.0)
        };
        let remaining = dist_rem.max((cur.opacity as f64 - end_o).abs());
        let base_ms = if open { open_ms } else { close_ms };
        let travel_ms = duration_for(base_ms.max(0) as u32, remaining);
        let fade_base = if open { 120u32 } else { close_ms.max(0) as u32 };
        let fade_ms = travel_ms.min(duration_for(fade_base, remaining));

        self.opening = open;
        self.active = true;
        self.started = Instant::now();
        self.duration_ms = travel_ms.max(1) as f64;
        self.fade_ms = fade_ms.max(1) as f64;
        self.from_scale = 1.0;
        self.to_scale = 1.0;
        self.from_x = cur.offset_x as f64;
        self.to_x = end_x;
        self.from_y = cur.offset_y as f64;
        self.to_y = end_y;
        self.from_opacity = cur.opacity as f64;
        self.to_opacity = end_o;
        self.reversing = reversing;
        self.sine_move = sine;
        self.last_pose = self.sample();
    }

    pub fn sample(&mut self) -> MotionPose {
        if !self.active {
            return self.last_pose;
        }
        let elapsed = self.started.elapsed().as_secs_f64() * 1000.0;
        let t_move = (elapsed / self.duration_ms).clamp(0.0, 1.0);
        let t_fade = (elapsed / self.fade_ms).clamp(0.0, 1.0);

        let move_ease = if self.reversing || self.sine_move {
            if self.opening && !self.reversing {
                Easing::SineEaseOut
            } else {
                Easing::SineEaseInOut
            }
        } else if self.opening {
            Easing::CubicEaseOut
        } else {
            Easing::CubicEaseInOut
        };
        let fade_ease = if self.reversing || !self.opening {
            Easing::SineEaseInOut
        } else {
            Easing::SineEaseOut
        };

        let em = move_ease.sample(t_move);
        let ef = fade_ease.sample(t_fade);
        let done = t_move >= 1.0 && t_fade >= 1.0;
        if done {
            self.active = false;
        }

        let pose = MotionPose {
            scale: (self.from_scale + (self.to_scale - self.from_scale) * em) as f32,
            offset_x: (self.from_x + (self.to_x - self.from_x) * em) as f32,
            offset_y: (self.from_y + (self.to_y - self.from_y) * em) as f32,
            opacity: (self.from_opacity + (self.to_opacity - self.from_opacity) * ef).clamp(0.0, 1.0) as f32,
            active: !done,
            finished_close: done && !self.opening,
        };
        self.last_pose = pose;
        pose
    }

    pub fn reset_visible(&mut self) {
        self.active = false;
        self.opening = true;
        self.last_pose = MotionPose::IDENTITY;
    }
}

/// Applies a GPU transform (`scale` around `(origin_x * w, origin_y * h)` + `offset`) and
/// optional opacity layer ONLY while a transition is in flight (0 overhead when settled!).
pub fn paint_with_motion<F>(
    rt: &ID2D1RenderTarget,
    width_dip: f32,
    height_dip: f32,
    anim: &mut TransitionAnim,
    draw: F,
) -> Result<MotionPose>
where
    F: FnOnce(&ID2D1RenderTarget) -> Result<()>,
{
    let pose = anim.sample();
    if pose.opacity <= 0.002 {
        return Ok(pose);
    }
    let has_xf = (pose.scale - 1.0).abs() > 0.0005
        || pose.offset_x.abs() > 0.05
        || pose.offset_y.abs() > 0.05;
    let has_alpha = pose.opacity < 0.998;

    let mut base_xf = Matrix3x2::identity();
    if has_xf {
        unsafe { rt.GetTransform(&mut base_xf) };
        let px = width_dip * anim.origin_x;
        let py = height_dip * anim.origin_y;
        let s = pose.scale;
        let local = Matrix3x2 {
            M11: s,
            M12: 0.0,
            M21: 0.0,
            M22: s,
            M31: px - px * s + pose.offset_x,
            M32: py - py * s + pose.offset_y,
        };
        unsafe { rt.SetTransform(&mul_m3x2(local, base_xf)) };
    }

    let res = if has_alpha {
        let layer = unsafe { rt.CreateLayer(None)? };
        let params = D2D1_LAYER_PARAMETERS {
            contentBounds: D2D_RECT_F {
                left: -64.0,
                top: -64.0,
                right: width_dip + 64.0,
                bottom: height_dip + 64.0,
            },
            geometricMask: std::mem::ManuallyDrop::new(None),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity: pose.opacity,
            opacityBrush: std::mem::ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS_NONE,
        };
        unsafe { rt.PushLayer(&params, &layer) };
        let r = draw(rt);
        unsafe { rt.PopLayer() };
        r
    } else {
        draw(rt)
    };

    if has_xf {
        unsafe { rt.SetTransform(&base_xf) };
    }
    res.map(|()| pose)
}

/// Smooth directional slide + fade transition for in-panel page/tab switching
/// (`Settings` tabs, `BarPanel` drill-down/back, `Calendar` month flip, `DesktopPicker` pages).
#[derive(Debug, Clone)]
pub struct ContentSlideAnim {
    pub active: bool,
    started: Instant,
    duration_ms: f64,
    from_x: f32,
}

impl Default for ContentSlideAnim {
    fn default() -> Self {
        Self {
            active: false,
            started: Instant::now(),
            duration_ms: 190.0,
            from_x: 0.0,
        }
    }
}

impl ContentSlideAnim {
    /// Triggers a smooth horizontal slide (`dir > 0`: slides in from right; `dir < 0`: from left).
    pub fn trigger(&mut self, dir: i32, distance_dip: f32, reduced_motion: bool) {
        if reduced_motion || dir == 0 {
            self.active = false;
            self.from_x = 0.0;
            return;
        }
        self.active = true;
        self.started = Instant::now();
        self.duration_ms = 170.;
        self.from_x = dir.signum() as f32 * (distance_dip * 0.45).min(18.);
    }

    pub fn sample(&mut self) -> (f32, f32) {
        if !self.active {
            return (0.0, 1.0);
        }
        let elapsed = self.started.elapsed().as_secs_f64() * 1000.0;
        let t = (elapsed / self.duration_ms).clamp(0.0, 1.0);
        if t >= 1.0 {
            self.active = false;
            return (0.0, 1.0);
        }
        let e_move = Easing::CubicEaseOut.sample(t) as f32;
        let e_fade = Easing::SineEaseOut.sample((t * 1.35).min(1.0)) as f32;
        (self.from_x * (1.0 - e_move), 0.48 + 0.52 * e_fade)
    }
}

/// Applies a clipped horizontal slide + fade to a panel's inner content area ONLY while
/// `ContentSlideAnim` is active (zero overhead when settled).
pub fn paint_content_slide<F>(
    rt: &ID2D1RenderTarget,
    clip: D2D_RECT_F,
    anim: &mut ContentSlideAnim,
    draw: F,
) -> Result<()>
where
    F: FnOnce(&ID2D1RenderTarget) -> Result<()>,
{
    if !anim.active {
        return draw(rt);
    }
    let (dx, opacity) = anim.sample();
    let mut base_xf = Matrix3x2::identity();
    unsafe {
        rt.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        rt.GetTransform(&mut base_xf);
        let shift = Matrix3x2 {
            M11: 1.0,
            M12: 0.0,
            M21: 0.0,
            M22: 1.0,
            M31: dx,
            M32: 0.0,
        };
        rt.SetTransform(&mul_m3x2(shift, base_xf));
    }
    let res = if opacity < 0.995 {
        let layer = unsafe { rt.CreateLayer(None)? };
        let params = D2D1_LAYER_PARAMETERS {
            contentBounds: clip,
            geometricMask: std::mem::ManuallyDrop::new(None),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity,
            opacityBrush: std::mem::ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS_NONE,
        };
        unsafe { rt.PushLayer(&params, &layer) };
        let r = draw(rt);
        unsafe { rt.PopLayer() };
        r
    } else {
        draw(rt)
    };
    unsafe {
        rt.SetTransform(&base_xf);
        rt.PopAxisAlignedClip();
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_motion_starts_scaled_and_reverses_mid_flight() {
        let mut anim = TransitionAnim::default();
        anim.play_panel(DockEdge::Bottom, true, false, 210, 135, 16.0, 0.5, 1.0, false);
        let start = anim.sample();
        assert!(start.active);
        assert!(start.scale >= 0.85 && start.scale <= 1.0);
        anim.play_panel(DockEdge::Bottom, false, true, 135, 115, 12.0, 0.5, 1.0, false);
        assert!(!anim.opening);
        assert!(anim.active);
        assert!(anim.duration_ms <= 135.0);
    }

    #[test]
    fn content_slide_anim_tracks_direction_and_respects_reduced_motion() {
        let mut slide = ContentSlideAnim::default();
        slide.trigger(1, 28.0, false);
        let (dx, op) = slide.sample();
        assert!(dx > 0.0 && op < 1.0);
        slide.trigger(-1, 28.0, true);
        assert!(!slide.active);
        assert_eq!(slide.sample(), (0.0, 1.0));
    }

    #[test]
    fn reduced_motion_finishes_immediately() {
        let mut anim = TransitionAnim::default();
        anim.play_panel(DockEdge::Bottom, false, true, 125, 115, 7.0, 0.5, 1.0, true);
        let p = anim.sample();
        assert!(!p.active);
        assert!(p.finished_close);
        assert_eq!(p.opacity, 0.0);
    }

    #[test]
    fn picker_reopens_from_the_visible_frame() {
        let mut a = TransitionAnim::default();
        a.play_picker(false, false);
        a.started -= std::time::Duration::from_millis(50);
        let pose = a.sample();
        a.play_picker(true, false);
        assert!((a.from_scale - pose.scale as f64).abs() < 0.01);
        assert!((a.from_opacity - pose.opacity as f64).abs() < 0.03);
        a.play_picker(false, true);
        assert!(a.sample().finished_close && !a.active);
    }

    #[test]
    fn focus_changes_do_not_flash_or_leave_stale_rows() {
        let mut h = HoverMotion::default();
        assert!(h.step(Some(1), 0.016, false));
        let first = h.amount(1);
        assert!(first > 0. && first < 1.);
        h.step(Some(2), 0., false);
        assert_eq!(h.amount(1), first);
        for _ in 0..32 { h.step(Some(2), 0.016, false); }
        assert_eq!((h.amount(1), h.amount(2)), (0., 1.));
        assert!(h.step(None, 0.016, true));
        assert!(!h.step(None, 0.016, true));
        assert_eq!(h.amount(2), 0.);
    }
}
