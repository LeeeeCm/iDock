use idock_core::layout::PixelRect;
use idock_core::preferences::Finish;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GlassInsets {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlassRegion {
    pub box_rect: PixelRect,
    pub side: bool,
    pub radius: i32,
    pub blur: i32,
    pub strength: f64,
    pub material: Finish,
    pub scale: f64,
    pub insets: GlassInsets,
}

impl GlassRegion {
    pub fn capture(&self) -> PixelRect {
        PixelRect::new(
            self.box_rect.left - self.insets.left,
            self.box_rect.top - self.insets.top,
            self.box_rect.right + self.insets.right,
            self.box_rect.bottom + self.insets.bottom,
        )
    }

    pub fn geometry_key(&self) -> Self {
        Self {
            box_rect: PixelRect::new(0, 0, self.box_rect.width(), self.box_rect.height()),
            ..*self
        }
    }

    pub fn output_dimensions(&self) -> (usize, usize) {
        let w = self.box_rect.width().max(0) as usize;
        let h = self.box_rect.height().max(0) as usize;
        if self.side { (h, w) } else { (w, h) }
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct Ray {
    dx: u16,
    dy: u16,
    outside_x: u8,
    outside_y: u8,
    reflection: u8,
    shine: u8,
}

const ALPHA_MASK: u32 = 0xFF00_0000;

/// Exact 1:1 port of `LiveLens.cs`:
/// - 4-pass separable fixed-point box blur (no per-pixel division)
/// - 4-quadrant symmetric 1/256-pixel optical refraction table with radial/planar smoothstep blend
/// - Outward-ray environment reflection + Fresnel specular sparkle
/// - Side-dock transposition and stride-32 luminance metering
pub struct LiveLens {
    area: GlassRegion,
    w: usize,
    h: usize,
    stride: usize,
    origin: usize,
    profile: Vec<Ray>,
    extent: usize,
    pub pixels: Vec<u32>,
    luminance: f64,
}

impl LiveLens {
    pub fn new(region: GlassRegion, external_output: bool) -> Self {
        let w = region.box_rect.width().max(1) as usize;
        let h = region.box_rect.height().max(1) as usize;
        let stride = region.capture().width().max(1) as usize;
        let origin = (region.insets.top.max(0) as usize) * stride
            + (region.insets.left.max(0) as usize);
        let pixels = if external_output { Vec::new() } else { vec![0u32; w * h] };
        let mut lens = Self {
            area: region,
            w,
            h,
            stride,
            origin,
            profile: Vec::new(),
            extent: 0,
            pixels,
            luminance: 0.0,
        };
        lens.set_optics(region.radius, region.strength);
        lens
    }

    pub fn luminance(&self) -> f64 {
        self.luminance
    }

    pub fn region(&self) -> GlassRegion {
        self.area
    }

    pub fn set_strength(&mut self, strength: f64) {
        self.set_optics(self.area.radius, strength);
    }

    pub fn set_optics(&mut self, radius: i32, strength: f64) {
        self.area.radius = radius;
        self.area.strength = strength.clamp(0.0, 100.0);
        if self.area.material != Finish::Liquid {
            return;
        }
        let k = self.area.strength / 100.0;
        let scale = self.area.scale;
        let half = (self.w.min(self.h) as f64) * 0.5;
        let r = (self.area.radius as f64).clamp(0.0, half);
        let required = half.min(r.max((44.0 * scale).min(80.0))).ceil() as usize;

        if self.profile.is_empty() || required > self.extent {
            self.extent = required;
            self.profile = vec![Ray::default(); (self.extent + 1) * (self.extent + 1)];
        }
        if self.area.strength == 0.0 {
            return;
        }

        let width = half.min(80.0f64.min((44.0 * scale).min(22.0 * scale + r * 0.82)))
            * (0.54 + 0.46 * k);
        let travel = (half * 1.14).min(width * (1.08 + 0.46 * k)) * k;
        let shine = width.min(scale * (3.0 + 6.0 * k));
        let bend = |distance: f64| -> f64 {
            let slope = (1.0 - distance / width).max(0.0);
            travel * slope * (0.36 + 0.64 * slope)
        };

        let row_stride = self.extent + 1;
        for y in 0..=self.extent {
            let yf = y as f64;
            let b = r - yf - 0.5;
            let v = b.max(0.0);
            for x in 0..=self.extent {
                let xf = x as f64;
                let a = r - xf - 0.5;
                let u = a.max(0.0);
                let norm = (u * u + v * v).sqrt();
                let depth = (r - norm - a.max(b).min(0.0)).max(0.0);
                let index = y * row_stride + x;
                if depth >= width {
                    self.profile[index] = Ray::default();
                    continue;
                }
                let mut nx = if norm > 0.0 {
                    u / norm
                } else if a > b {
                    1.0
                } else {
                    0.0
                };
                let mut ny = if norm > 0.0 {
                    v / norm
                } else if b >= a {
                    1.0
                } else {
                    0.0
                };
                if 2 * x + 1 >= self.w {
                    nx = 0.0;
                }
                if 2 * y + 1 >= self.h {
                    ny = 0.0;
                }
                let mut blend = if r > 0.0 { (norm / r).min(1.0) } else { 0.0 };
                blend *= blend * (3.0 - 2.0 * blend);
                let b_val = bend(depth);
                let dx = nx * b_val * blend + bend(xf + 0.5) * (1.0 - blend);
                let dy = ny * b_val * blend + bend(yf + 0.5) * (1.0 - blend);
                let fresnel = (1.0 - depth / shine).max(0.0);
                let outside = depth + scale * 5.0;
                let corner = (1.0 - (x.max(y) as f64) / half.min(width * 1.4)).max(0.0);
                let sparkle = corner * fresnel * fresnel * fresnel;

                self.profile[index] = Ray {
                    dx: (((self.w - 1 - x) as f64).min(dx) * 256.0).round().clamp(0.0, 65535.0) as u16,
                    dy: (((self.h - 1 - y) as f64).min(dy) * 256.0).round().clamp(0.0, 65535.0) as u16,
                    outside_x: (nx * outside).round().clamp(0.0, 255.0) as u8,
                    outside_y: (ny * outside).round().clamp(0.0, 255.0) as u8,
                    reflection: (150.0 * k * fresnel * fresnel).round().clamp(0.0, 255.0) as u8,
                    shine: (152.0 * k * sparkle).round().clamp(0.0, 255.0) as u8,
                };
            }
        }
    }

    #[inline(always)]
    fn pack(p: u32) -> u64 {
        ((p & 255) as u64) | ((((p >> 8) & 255) as u64) << 20) | ((((p >> 16) & 255) as u64) << 40)
    }

    fn blur_pass(
        src: &[u32],
        dst: &mut [u32],
        length: usize,
        count: usize,
        radius: usize,
        start: usize,
        pitch: usize,
    ) {
        let span = (radius * 2 + 1) as u64;
        let reciprocal = ((1u64 << 32) + span - 1) / span;
        let last = length - 1;
        for row in 0..count {
            let offset = start + row * pitch;
            let mut sum = Self::pack(src[offset]) * (radius as u64 + 1);
            for i in 1..=radius {
                sum += Self::pack(src[offset + i.min(last)]);
            }
            for col in 0..length {
                let b = (((sum & 0xFFFFF) * reciprocal) >> 32) as u32;
                let g = ((((sum >> 20) & 0xFFFFF) * reciprocal) >> 32) as u32;
                let r = (((sum >> 40) * reciprocal) >> 32) as u32;
                dst[col * count + row] = b | (g << 8) | (r << 16);

                let add_idx = offset + (col + radius + 1).min(last);
                let sub_idx = offset + col.saturating_sub(radius);
                sum = sum + Self::pack(src[add_idx]) - Self::pack(src[sub_idx]);
            }
        }
    }

    #[inline(always)]
    fn mix(a: u32, b: u32, t: u32) -> u32 {
        const RB: u32 = 0x00FF_00FF;
        let inv = 256 - t;
        let rb = ((((a & RB) * inv) + ((b & RB) * t)) >> 8) & RB;
        let g = ((((a & 0xFF00) * inv) + ((b & 0xFF00) * t)) >> 8) & 0xFF00;
        rb | g
    }

    #[inline(always)]
    fn sample(image: &[u32], p: usize, dx: isize, dy: isize, fx: u32, fy: u32) -> u32 {
        let mut c = image[p];
        if fx != 0 {
            let p_dx = (p as isize + dx) as usize;
            c = Self::mix(c, image[p_dx], fx);
        }
        if fy == 0 {
            return c;
        }
        let p_dy = (p as isize + dy) as usize;
        let d = image[p_dy];
        let lower = if fx == 0 {
            d
        } else {
            Self::mix(d, image[(p_dy as isize + dx) as usize], fx)
        };
        Self::mix(c, lower, fy)
    }

    #[inline(always)]
    #[allow(clippy::too_many_arguments)]
    fn reflect(
        &self,
        frame: &[u32],
        x: i32,
        y: i32,
        ox: i32,
        oy: i32,
        color: u32,
        weight: u32,
        shine: u32,
    ) -> u32 {
        let x = x + self.area.insets.left;
        let y = y + self.area.insets.top;
        let max_x = (self.stride as i32) - 1;
        let max_y = (self.h as i32) + self.area.insets.top + self.area.insets.bottom - 1;
        let ex = (x + ox).clamp(0, max_x);
        let ey = (y + oy).clamp(0, max_y);
        let mid_idx = ((y + (ey - y) / 2) as usize) * self.stride + ((x + (ex - x) / 2) as usize);
        let far_idx = (ey as usize) * self.stride + (ex as usize);
        let near_idx = (y as usize) * self.stride + (x as usize);
        let env = Self::mix(Self::mix(frame[near_idx], frame[far_idx], 128), frame[mid_idx], 128);
        let level = ((((env >> 16) & 255) * 54 + ((env >> 8) & 255) * 183 + (env & 255) * 19) >> 8)
            as i32;
        let light = ((((level - 100) * weight as i32) + (shine as i32) * (104 + level)) >> 8).min(192);
        let reflected = Self::mix(color, env, weight);
        Self::mix(
            reflected,
            if light < 0 { 0 } else { 0x00FF_FFFF },
            light.unsigned_abs(),
        )
    }

    fn refract(&self, frame: &[u32], blurred: &[u32], pixels: &mut [u32]) {
        let w = self.w;
        let h = self.h;
        let cols = (w + 1) / 2;
        let rows = (h + 1) / 2;
        let side = self.area.side;
        let step: isize = if side { -(h as isize) } else { 1 };
        let row_stride = self.extent + 1;

        for y in 0..rows {
            let mut left: isize = if side {
                ((w - 1) * h + y) as isize
            } else {
                (y * w) as isize
            };
            let mut right: isize = if side {
                y as isize
            } else {
                (y * w + w - 1) as isize
            };
            let below: isize = if side {
                (h - 1 - 2 * y) as isize
            } else {
                ((h - 1 - 2 * y) * w) as isize
            };
            let prof_row = y.min(self.extent) * row_stride;

            for x in 0..cols {
                let ray = self.profile[prof_row + x.min(self.extent)];
                let sx = x + ((ray.dx >> 8) as usize);
                let sy = y + ((ray.dy >> 8) as usize);
                let top = sy * w;
                let bottom = (h - 1 - sy) * w;
                let opposite = w - 1 - sx;
                let fx = (ray.dx & 255) as u32;
                let fy = (ray.dy & 255) as u32;

                let wi = w as isize;
                let mut tl = Self::sample(blurred, top + sx, 1, wi, fx, fy);
                let mut tr = Self::sample(blurred, top + opposite, -1, wi, fx, fy);
                let mut bl = Self::sample(blurred, bottom + sx, 1, -wi, fx, fy);
                let mut br = Self::sample(blurred, bottom + opposite, -1, -wi, fx, fy);

                if ray.reflection != 0 {
                    let ox = ray.outside_x as i32;
                    let oy = ray.outside_y as i32;
                    let t = ray.reflection as u32;
                    let shine = ray.shine as u32;
                    let xi = x as i32;
                    let yi = y as i32;
                    let rx = (w - 1 - x) as i32;
                    let by = (h - 1 - y) as i32;
                    tl = self.reflect(frame, xi, yi, -ox, -oy, tl, t, shine);
                    tr = self.reflect(frame, rx, yi, ox, -oy, tr, t, 0);
                    bl = self.reflect(frame, xi, by, -ox, oy, bl, t, 0);
                    br = self.reflect(frame, rx, by, ox, oy, br, t, shine);
                }

                pixels[left as usize] = tl | ALPHA_MASK;
                pixels[right as usize] = tr | ALPHA_MASK;
                pixels[(left + below) as usize] = bl | ALPHA_MASK;
                pixels[(right + below) as usize] = br | ALPHA_MASK;

                left += step;
                right -= step;
            }
        }
    }

    pub fn render_internal(&mut self, frame: &[u32], scratch: &mut [u32]) {
        let mut out = std::mem::take(&mut self.pixels);
        self.render_into(frame, scratch, &mut out);
        self.pixels = out;
    }

    pub fn render_into(&mut self, frame: &[u32], blurred: &mut [u32], pixels: &mut [u32]) {
        let expected = self.w * self.h;
        assert!(
            pixels.len() == expected && blurred.len() >= expected,
            "mismatched lens storage"
        );
        if self.area.material == Finish::Clear && !self.area.side {
            // Contrast-only surfaces never upload this buffer or draw a backdrop.
            for (y, row) in pixels.chunks_exact_mut(self.w).enumerate() {
                let start = self.origin + y * self.stride;
                row.copy_from_slice(&frame[start..start + self.w]);
            }
        } else {
            let radius = self.area.blur.clamp(1, 46) as usize;
            Self::blur_pass(frame, pixels, self.w, self.h, radius, self.origin, self.stride);
            Self::blur_pass(pixels, blurred, self.h, self.w, radius, 0, self.h);
            Self::blur_pass(blurred, pixels, self.w, self.h, radius, 0, self.w);
            Self::blur_pass(pixels, blurred, self.h, self.w, radius, 0, self.h);

            if !self.profile.is_empty() && self.area.strength > 0.0 {
                self.refract(frame, blurred, pixels);
            } else if !self.area.side {
                for (dst, &src) in pixels.iter_mut().zip(blurred.iter()) {
                    *dst = src | ALPHA_MASK;
                }
            } else {
                for x in 0..self.w {
                    for y in 0..self.h {
                        pixels[(self.w - 1 - x) * self.h + y] = blurred[y * self.w + x] | ALPHA_MASK;
                    }
                }
            }
        }

        let mut light: u64 = 0;
        let mut samples: usize = 0;
        let mut i = 0usize;
        while i < pixels.len() {
            let color = pixels[i] & 0x00FF_FFFF;
            light += (((color >> 16) & 255) * 54 + ((color >> 8) & 255) * 183 + (color & 255) * 19)
                as u64;
            samples += 1;
            i += 32;
        }
        self.luminance = (light as f64) / (256.0 * (samples.max(1) as f64));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ray_checks_match_csharp_invariants() {
        for (name, w, h, r, blur) in [
            ("Dock", 800, 70, 17, 4),
            ("Menu", 2560, 31, 0, 6),
            ("Panel", 338, 420, 20, 10),
        ] {
            let region = GlassRegion {
                box_rect: PixelRect::new(0, 0, w, h),
                side: false,
                radius: r,
                blur,
                strength: 0.0,
                material: Finish::Liquid,
                scale: 1.0,
                insets: GlassInsets::default(),
            };
            let levels = [0.0, 25.0, 50.0, 75.0, 100.0];
            let mut lenses: Vec<LiveLens> = levels
                .iter()
                .map(|&k| {
                    LiveLens::new(
                        GlassRegion {
                            strength: k,
                            ..region
                        },
                        false,
                    )
                })
                .collect();

            let len = (w * h) as usize;
            let mut frame = vec![0u32; len];
            let mut scratch = vec![0u32; len];
            let mut delta = [0.0f64; 5];
            let mut steps = [0.0f64; 5];
            let count = 8;

            for step in 0..count {
                for y in 0..h {
                    for x in 0..w {
                        frame[(y * w + x) as usize] = if ((x + 2 * y + step * 9) / 52) % 2 == 0 {
                            0x0011_3054
                        } else {
                            0x00EA_C77B
                        };
                    }
                }
                for pane in &mut lenses {
                    pane.render_internal(&frame, &mut scratch);
                }
                for i in 1..levels.len() {
                    for p in 0..len {
                        let red = ((lenses[i].pixels[p] >> 16) & 255) as i32;
                        let red0 = ((lenses[0].pixels[p] >> 16) & 255) as i32;
                        let red_prev = ((lenses[i - 1].pixels[p] >> 16) & 255) as i32;
                        delta[i] += (red - red0).abs() as f64;
                        steps[i] += (red - red_prev).abs() as f64;
                    }
                }
            }
            let norm = (count as f64) * (len as f64);
            assert!(
                delta[4] / norm >= 15.0,
                "{name}: weak refraction MAE={:.2}",
                delta[4] / norm
            );
            for i in 1..levels.len() {
                assert!(
                    steps[i] / norm >= 2.0 && delta[i] > delta[i - 1],
                    "{name}: indistinct step {i}"
                );
            }

            // Reversal sweep matches fresh lenses bit-for-bit.
            let mut sweep = LiveLens::new(region, false);
            for idx in [4usize, 3, 1, 0, 2, 4] {
                sweep.set_strength(levels[idx]);
                sweep.render_internal(&frame, &mut scratch);
                assert_eq!(sweep.pixels, lenses[idx].pixels, "{name} sweep idx={idx}");
            }

            // Strength 0 matches Frost (no displacement).
            let mut zero_frost = LiveLens::new(
                GlassRegion {
                    material: Finish::Frost,
                    ..region
                },
                false,
            );
            zero_frost.render_internal(&frame, &mut scratch);
            assert_eq!(zero_frost.pixels, lenses[0].pixels, "{name} frost == zero");

            // Corner radius edits match fresh lenses bit-for-bit.
            for corner in [0, 25, 16, 4, 23, 0] {
                let mut reference = LiveLens::new(
                    GlassRegion {
                        radius: corner,
                        strength: 72.0,
                        ..region
                    },
                    false,
                );
                reference.render_internal(&frame, &mut scratch);
                sweep.set_optics(corner, 72.0);
                sweep.render_internal(&frame, &mut scratch);
                assert_eq!(sweep.pixels, reference.pixels, "{name} corner={corner}");
            }
        }
    }
}
