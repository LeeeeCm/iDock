use std::f64::consts::PI;

pub const LENS_LIFT: f64 = 12.0;
pub const PEAK_ZOOM: f64 = 1.08;
pub const BOUNCE_LIFT: f64 = 18.0;
pub const FEEDBACK_RISE_MS: f64 = 110.0;
pub const FEEDBACK_TOTAL_MS: f64 = 380.0;
pub const FLIGHT_DURATION_MS: f64 = 205.0;

/// Critically damped analytic spring matching `DockWindow.Spring`.
#[derive(Debug, Clone, Copy, Default)]
pub struct Spring {
    pub position: f64,
    pub velocity: f64,
}

impl Spring {
    pub fn new(position: f64) -> Self {
        Self {
            position,
            velocity: 0.0,
        }
    }

    /// Advances the spring by `dt` seconds toward `target` with angular frequency `rate`.
    /// Returns `true` if still moving, `false` once converged and snapped to `target`.
    pub fn step(&mut self, target: f64, dt: f64, rate: f64) -> bool {
        let dt = dt.clamp(0.0, 0.05);
        let displacement = self.position - target;
        let c = self.velocity + rate * displacement;
        let decay = (-rate * dt).exp();
        self.position = target + (displacement + dt * c) * decay;
        self.velocity = (self.velocity - rate * dt * c) * decay;
        if (self.position - target).abs() <= 0.0005 && self.velocity.abs() <= 0.025 {
            self.position = target;
            self.velocity = 0.0;
            false
        } else {
            true
        }
    }
}

/// Hover magnification target pose matching `DockWindow.Lens`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LensPose {
    pub scale: f64,
    pub offset: f64,
}

pub fn lens_pose(distance: f64, size: f64, spacing: f64, zoom_percent: f64) -> LensPose {
    let denom = (size + spacing) * 1.65;
    if denom <= 0.0 {
        return LensPose {
            scale: 1.0,
            offset: 0.0,
        };
    }
    let t = (distance / denom).clamp(-1.0, 1.0);
    let angle = t * (PI * 0.5);
    let influence = angle.cos();
    LensPose {
        scale: 1.0 + (zoom_percent / 100.0) * influence * influence,
        offset: size * zoom_percent * 0.009 * angle.sin(),
    }
}

pub fn lens_edge_falloff(center: f64, surface_width: f64, icon_size: f64) -> f64 {
    if icon_size <= 0.0 {
        return 1.0;
    }
    (center.min(surface_width - center) / (icon_size * 1.7)).clamp(0.0, 1.0)
}

pub fn lens_overflow(size: f64, zoom: f64, lift: f64) -> f64 {
    ((size + 12.0) * zoom + lift - 11.0).max(0.0)
}

/// Click bounce feedback evaluation matching `DockWindow.Feedback.cs`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BouncePose {
    pub scale: f64,
    pub offset_y: f64,
    pub active: bool,
}

/// macOS-inspired snappy Dock click-bounce hop: fast upward jump (+16 DIP lift + crisp scale pop),
/// smooth parabolic return, and a subtle soft landing cushion (`380ms` total).
pub fn click_bounce_pose(
    elapsed_ms: f64,
    start_zoom: f64,
    start_y: f64,
    button_height: f64,
    inward_sign: f64,
) -> BouncePose {
    if elapsed_ms < 0.0 || elapsed_ms >= FEEDBACK_TOTAL_MS {
        return BouncePose {
            scale: 1.0 + start_zoom,
            offset_y: start_y,
            active: false,
        };
    }
    let extra = (PEAK_ZOOM - start_zoom)
        .max(0.0)
        .min(if start_zoom > 0.02 { 0.095 } else { 0.14 });
    let hop = (button_height * 0.34).clamp(11.0, BOUNCE_LIFT);
    let lift = inward_sign * hop;

    let (jump, pop) = if elapsed_ms <= FEEDBACK_RISE_MS {
        let t = (elapsed_ms / FEEDBACK_RISE_MS).clamp(0.0, 1.0);
        let ease = 1.0 - (1.0 - t).powi(3);
        (ease, ease)
    } else if elapsed_ms <= 290.0 {
        let p = ((elapsed_ms - FEEDBACK_RISE_MS) / (290.0 - FEEDBACK_RISE_MS)).clamp(0.0, 1.0);
        let down = 1.0 - p * p * (3.0 - 2.0 * p);
        (down, down)
    } else {
        // Subtle macOS soft secondary bounce cushion (290ms -> 380ms)
        let p = ((elapsed_ms - 290.0) / (FEEDBACK_TOTAL_MS - 290.0)).clamp(0.0, 1.0);
        let cushion = (p * PI).sin() * 0.18;
        (cushion, cushion * 0.4)
    };
    BouncePose {
        scale: 1.0 + start_zoom + extra * pop,
        offset_y: start_y + lift * jump,
        active: true,
    }
}

/// Remaining-travel duration scaling matching `PanelMotion.DurationFor`.
pub fn duration_for(ms: u32, remaining: f64) -> u32 {
    let clamped = remaining.clamp(0.0, 1.0);
    ((ms as f64) * (0.36 + 0.64 * clamped.sqrt())).round() as u32
}

/// Switch toggle duration matching `SwitchMotion.cs`: `95 + 65 * |to - from|`.
pub fn switch_duration_ms(from: f64, to: f64) -> u32 {
    (95.0 + 65.0 * (to - from).abs()).round() as u32
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Easing {
    Linear,
    CubicEaseOut,
    CubicEaseInOut,
    SineEaseOut,
    SineEaseInOut,
}

impl Easing {
    pub fn sample(self, t: f64) -> f64 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Self::Linear => t,
            Self::CubicEaseOut => {
                let u = 1.0 - t;
                1.0 - u * u * u
            }
            Self::CubicEaseInOut => {
                if t < 0.5 {
                    4.0 * t * t * t
                } else {
                    let u = 2.0 * (1.0 - t);
                    1.0 - 0.5 * u * u * u
                }
            }
            Self::SineEaseOut => (t * (PI * 0.5)).sin(),
            Self::SineEaseInOut => 0.5 * (1.0 - (PI * t).cos()),
        }
    }
}

/// Window minimize/restore flight thumbnail pose matching `DockWindow.Flight.cs`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlightPose {
    pub scale: f64,
    pub opacity: f64,
    pub center_offset_x: f64,
    pub center_offset_y: f64,
}

pub fn flight_pose(t: f64, restoring: bool, dir_x: i32, dir_y: i32) -> FlightPose {
    let t = t.clamp(0.0, 1.0);
    let p = if restoring {
        let u = 1.0 - t;
        1.0 - u * u * u
    } else {
        1.0 - t * t
    };
    let scale = 0.16 + 0.84 * p;
    // Zero opacity velocity at both ends avoids a visible flash when the thumbnail detaches.
    let opacity = 0.85 * (PI * t).sin().powi(2);
    let u = (scale - 0.16) / 0.84;
    FlightPose {
        scale,
        opacity,
        center_offset_x: -(dir_x as f64) * (16.0 + 86.0 * u),
        center_offset_y: -(dir_y as f64) * (12.0 + 75.0 * u),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_converges_cleanly_without_overshoot() {
        let mut s = Spring::new(0.0);
        let mut steps = 0;
        while s.step(1.0, 1.0 / 120.0, 72.0) {
            assert!(s.position >= 0.0 && s.position <= 1.0001);
            steps += 1;
            assert!(steps < 500);
        }
        assert_eq!(s.position, 1.0);
        assert_eq!(s.velocity, 0.0);
    }

    #[test]
    fn lens_pose_symmetry_and_peak() {
        let peak = lens_pose(0.0, 48.0, 10.0, 32.0);
        assert!((peak.scale - 1.32).abs() < 1e-9);
        assert!(peak.offset.abs() < 1e-9);

        let left = lens_pose(-30.0, 48.0, 10.0, 32.0);
        let right = lens_pose(30.0, 48.0, 10.0, 32.0);
        assert!((left.scale - right.scale).abs() < 1e-9);
        assert!((left.offset + right.offset).abs() < 1e-9);

        let far = lens_pose(500.0, 48.0, 10.0, 32.0);
        assert!((far.scale - 1.0).abs() < 1e-9);
    }

    #[test]
    fn duration_for_matches_csharp() {
        assert_eq!(duration_for(185, 1.0), 185);
        assert_eq!(duration_for(185, 0.0), 67);
        assert_eq!(duration_for(185, 0.25), 126);
        assert_eq!(switch_duration_ms(0.0, 1.0), 160);
        assert_eq!(switch_duration_ms(0.5, 0.5), 95);
    }

    #[test]
    fn bounce_peaks_at_110ms_and_settles_at_380ms() {
        let p0 = click_bounce_pose(0.0, 0.0, 0.0, 48.0, -1.0);
        assert!((p0.scale - 1.0).abs() < 1e-9);
        let peak = click_bounce_pose(110.0, 0.0, 0.0, 48.0, -1.0);
        assert!((peak.scale - 1.14).abs() < 1e-9);
        assert!(peak.offset_y <= -16.0);
        let end = click_bounce_pose(380.0, 0.0, 0.0, 48.0, -1.0);
        assert!(!end.active);
        assert!((end.scale - 1.0).abs() < 1e-9);
    }
}
