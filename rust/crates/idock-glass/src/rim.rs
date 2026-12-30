use crate::palette::Rgba;

pub const RIM_STEPS: usize = 12;

/// 12-stop luminance-adaptive crown and underside rim strokes matching `GlassPanel.Rim.cs`.
#[derive(Debug, Clone)]
pub struct GlassRim {
    pub crown: [Rgba; RIM_STEPS + 1],
    pub underside: [Rgba; RIM_STEPS + 1],
}

impl Default for GlassRim {
    fn default() -> Self {
        let mut crown = [Rgba::TRANSPARENT; RIM_STEPS + 1];
        let mut underside = [Rgba::TRANSPARENT; RIM_STEPS + 1];
        for i in 0..=RIM_STEPS {
            let u = (i as f64) / (RIM_STEPS as f64);
            crown[i] = Self::tint(84.0, u, true);
            underside[i] = Self::tint(84.0, u, false);
        }
        Self { crown, underside }
    }
}

impl GlassRim {
    pub fn tint(luminance: f64, u: f64, above: bool) -> Rgba {
        let v = if above { u } else { 1.0 - u };
        let angle = (u.min(1.0 - u) * (RIM_STEPS as f64)).min(1.0);
        let light = angle * if above { 1.0 } else { 0.56 } * (0.48 + 0.52 * (-14.0 * v * v).exp());
        let dark = angle * if above { 0.56 } else { 1.0 } * (0.72 + 0.28 * v);
        let mut t = ((luminance - 97.0) / 86.0).clamp(0.0, 1.0);
        t = t * t * (3.0 - 2.0 * t);
        let mix = |a: f64, b: f64| -> u8 { (a + (b - a) * t).round().clamp(0.0, 255.0) as u8 };
        Rgba::new(
            mix(231.0, 26.0),
            mix(246.0, 43.0),
            mix(255.0, 68.0),
            mix(29.0 + 82.0 * light, 28.0 + 62.0 * dark),
        )
    }

    pub fn update(&mut self, pixels: &[u32], w: usize, h: usize) {
        if w == 0 || h == 0 || pixels.len() < w * h {
            return;
        }
        for i in 0..=RIM_STEPS {
            let u = (i as f64) / (RIM_STEPS as f64);
            let x = (u * (w - 1) as f64).round() as usize;
            let end = i == 0 || i == RIM_STEPS;
            let y = if end { h / 2 } else { (h / 16).max(1).min(h / 2) };
            let bot_y = if end { y } else { h - 1 - y };
            self.crown[i] = Self::tint(Self::sample_light(pixels, w, x, y), u, true);
            self.underside[i] = Self::tint(Self::sample_light(pixels, w, x, bot_y), u, false);
        }
    }

    fn sample_light(pixels: &[u32], w: usize, x: usize, y: usize) -> f64 {
        let mut sum = 0u32;
        let step = (w / (RIM_STEPS * 6)).clamp(1, 12) as isize;
        let max_x = (w - 1) as isize;
        for j in -2isize..=2 {
            let sx = ((x as isize) + j * step).clamp(0, max_x) as usize;
            let rgb = pixels[y * w + sx];
            sum += ((rgb >> 16) & 255) * 54 + ((rgb >> 8) & 255) * 183 + (rgb & 255) * 19;
        }
        (sum as f64) / (256.0 * 5.0)
    }
}

/// Inner lip gradient stops matching `GlassPanel.Rim.Lip` (0.72px stroke, inflated -0.79px).
pub const RIM_LIP_STOPS: [(f32, Rgba); 5] = [
    (0.00, Rgba::new(0xFF, 0xFF, 0xFF, 0x57)),
    (0.18, Rgba::new(0xE9, 0xF6, 0xFF, 0x10)),
    (0.37, Rgba::new(0xFF, 0xFF, 0xFF, 0x00)),
    (0.76, Rgba::new(0xFF, 0xFF, 0xFF, 0x00)),
    (1.00, Rgba::new(0xED, 0xF9, 0xFF, 0x3B)),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rim_adapts_from_light_on_dark_to_dark_on_bright() {
        let mut rim = GlassRim::default();
        let dark_bg = vec![0xFF23_2323u32; 200 * 60];
        rim.update(&dark_bg, 200, 60);
        let mid_dark = rim.crown[6];
        assert!(mid_dark.r > 200 && mid_dark.b > 230);

        let bright_bg = vec![0xFFEE_EEEEu32; 200 * 60];
        rim.update(&bright_bg, 200, 60);
        let mid_bright = rim.crown[6];
        assert!(mid_bright.r < 60 && mid_bright.b < 90);
    }
}
