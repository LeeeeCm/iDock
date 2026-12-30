use crate::palette::Rgba;

pub const LOCAL_DARK_INK: Rgba = Rgba::new(0x11, 0x13, 0x17, 0xFF);
pub const LOCAL_LIGHT_INK: Rgba = Rgba::new(0xFF, 0xFF, 0xFF, 0xFF);
pub const CONTRAST_THROTTLE_MS: i64 = 120;

/// Evaluates whether text/icons centered at `(cx, cy)` with size `(ew, eh)` in DIP
/// inside a glass surface of `(panel_w, panel_h)` DIP should use dark ink,
/// matching `GlassPanel.Contrast.cs` (`3x7` grid, hysteresis `112 / 130`).
pub fn sample_local_dark(
    pixels: &[u32],
    pixel_w: usize,
    pixel_h: usize,
    panel_w: f64,
    panel_h: f64,
    cx: f64,
    cy: f64,
    ew: f64,
    eh: f64,
    previous: Option<bool>,
) -> bool {
    if pixel_w == 0 || pixel_h == 0 || panel_w <= 0.0 || panel_h <= 0.0 || pixels.len() < pixel_w * pixel_h {
        return previous.unwrap_or(false);
    }
    let sx = (pixel_w as f64) / panel_w;
    let sy = (pixel_h as f64) / panel_h;
    let radius = (ew * 0.34).min(86.0);
    let dy = (eh * 0.22).min(5.0);
    let max_x = (pixel_w - 1) as isize;
    let max_y = (pixel_h - 1) as isize;

    let mut light: u64 = 0;
    for row in -1isize..=1 {
        for col in -3isize..=3 {
            let x = (((cx + radius * (col as f64) / 3.0) * sx) as isize).clamp(0, max_x) as usize;
            let y = (((cy + dy * (row as f64)) * sy) as isize).clamp(0, max_y) as usize;
            let rgb = pixels[y * pixel_w + x];
            light += (((rgb >> 16) & 255) * 54 + ((rgb >> 8) & 255) * 183 + (rgb & 255) * 19) as u64;
        }
    }
    let threshold = if previous == Some(true) { 112 } else { 130 } * 256 * 21;
    light >= threshold
}

/// Panel-level dark ink hysteresis matching `GlassPanel.PresentPixels` (`130 / 151`).
pub fn panel_uses_dark_ink(is_frost: bool, luminance: f64, previous: Option<bool>) -> bool {
    if is_frost {
        return true;
    }
    luminance > if previous == Some(true) { 130.0 } else { 151.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_contrast_splits_dark_and_bright_halves() {
        let w = 200;
        let h = 40;
        let mut pixels = vec![0u32; w * h];
        for y in 0..h {
            for x in 0..w {
                pixels[y * w + x] = if x < 100 { 0xFF20_2020 } else { 0xFFF0_F0F0 };
            }
        }
        assert!(!sample_local_dark(&pixels, w, h, 200.0, 40.0, 40.0, 20.0, 40.0, 20.0, None));
        assert!(sample_local_dark(&pixels, w, h, 200.0, 40.0, 160.0, 20.0, 40.0, 20.0, None));
    }
}
