//! The menu is transparent. Locate background pixels in a raster of its
//! actual layout, then retain only 21 offsets per item across desktop frames.
use super::*;
use std::hash::{Hash, Hasher};

#[derive(Debug, Clone, Default)]
pub(crate) struct Probes {
    key: Option<u64>,
    points: Vec<(MenuBarHit, [usize; 21])>,
}

fn nearest(alpha: &[u8], w: usize, h: usize, x: usize, y: usize) -> usize {
    // Avoid antialias fringes as well as the glyph itself. The outer 3 DIPs
    // are always transparent, including for active/hovered controls.
    let edge = if y < h / 2 { 1 } else { h - 2 };
    if !alpha.is_empty() {
        for radius in 0..=6usize {
            for j in y.saturating_sub(radius)..=(y + radius).min(h - 2) {
                for i in x.saturating_sub(radius)..=(x + radius).min(w - 2) {
                    if i == 0 || j == 0 || i.abs_diff(x).max(j.abs_diff(y)) != radius {
                        continue;
                    }
                    let k = j * w + i;
                    if [k - w, k, k + w]
                        .into_iter()
                        .all(|pos| (pos - 1..=pos + 1).all(|p| alpha[4 * p + 3] == 0))
                    {
                        return k;
                    }
                }
            }
        }
    }
    edge * w + x
}

impl MenuBarState {
    pub(crate) fn refresh_visible_contrast(
        &mut self,
        dev: &GraphicsDevice,
        width: f32,
        pixels: &[u32],
        w: usize,
        h: usize,
    ) -> bool {
        if self.high_contrast || self.solid_backing || w < 4 || h < 6 || pixels.len() != w * h {
            return self.refresh_contrast(dev, width, pixels, w, h);
        }
        let items = self.layout_hits(dev, width);
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        (
            w,
            h,
            width.to_bits(),
            self.battery_percent,
            self.battery_charging,
            self.battery_saver,
        )
            .hash(&mut hash);
        for (hit, rect, label) in &items {
            (hit, rect.left.to_bits(), rect.right.to_bits(), label).hash(&mut hash);
        }
        let key = hash.finish();
        if self.probes.key != Some(key) {
            let scale = w as f32 / width;
            let mut ok = false;
            let mask = mask_pixels(dev, w as u32, h as u32, 96. * scale, |rt| {
                ok = self.render_split(dev, rt, width, 0.).is_ok();
            })
            .ok()
            .filter(|_| ok)
            .unwrap_or_default();
            self.probes.points.clear();
            for (hit, r, _) in items {
                let cx = (r.left + r.right) * 0.5;
                let radius = ((r.right - r.left) * 0.34).min(86.);
                let dy = ((r.bottom - r.top) * 0.22).min(5.);
                let offsets = std::array::from_fn(|i| {
                    let x = (((cx + (i % 7) as f32 * radius / 3. - radius) * scale) as usize)
                        .min(w - 1);
                    let y = (((r.top + r.bottom) * 0.5 + (i / 7) as f32 * dy - dy) * h as f32
                        / MENU_BAR_HEIGHT_DIP) as usize;
                    // Tray artwork may change independently of layout or clock.
                    let bytes = if matches!(hit, MenuBarHit::TrayIcon(_)) {
                        &[][..]
                    } else {
                        &mask
                    };
                    nearest(bytes, w, h, x, y.min(h - 1))
                });
                self.probes.points.push((hit, offsets));
            }
            self.probes.key = Some(key);
        }
        let mut changed = false;
        for &(hit, ref offsets) in &self.probes.points {
            let prev = self.local_dark.get(&hit).copied();
            let hover = self.hover_motion.amount(hit) > 0. || self.active_hit == Some(hit);
            let mut total = 0u64;
            for (n, &point) in offsets.iter().enumerate() {
                let i = if hover {
                    (if n % 2 == 0 { 1 } else { h - 2 }) * w + point % w
                } else {
                    point
                };
                let c = pixels[i];
                total += (((c >> 16) & 255) * 54 + ((c >> 8) & 255) * 183 + (c & 255) * 19) as u64;
            }
            let dark = total >= (if prev == Some(true) { 112 } else { 130 }) * 256 * 21;
            changed |= self.local_dark.insert(hit, dark) != Some(dark);
        }
        changed
    }
}

// Rasterize with the device already used by the menu. Only a layout change
// needs this readback; ordinary animation frames reuse the sample coordinates.
fn mask_pixels(
    dev: &GraphicsDevice,
    width: u32,
    height: u32,
    dpi: f32,
    draw: impl FnOnce(&ID2D1RenderTarget),
) -> Result<Vec<u8>> {
    use windows::Win32::Graphics::Direct2D::{Common::*, *};
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
    use windows_core::Interface;
    let Some(device) = &dev.d2d_device else {
        return crate::surface::render_offscreen_bgra(dev, width, height, dpi, draw);
    };
    let size = D2D_SIZE_U { width, height };
    let mut props = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: dpi,
        dpiY: dpi,
        bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET,
        colorContext: std::mem::ManuallyDrop::new(None),
    };
    unsafe {
        let ctx = device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
        let target = ctx.CreateBitmap(size, None, 0, &props)?;
        ctx.SetTarget(&target);
        ctx.SetDpi(dpi, dpi);
        ctx.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        let rt: ID2D1RenderTarget = ctx.cast()?;
        rt.BeginDraw();
        rt.Clear(Some(&D2D1_COLOR_F::default()));
        draw(&rt);
        rt.EndDraw(None, None)?;
        ctx.SetTarget(None);
        props.bitmapOptions = D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW;
        let staging = ctx.CreateBitmap(size, None, 0, &props)?;
        staging.CopyFromBitmap(None, &target, None)?;
        let row_bytes = width as usize * 4;
        let mut pixels = Vec::with_capacity(row_bytes * height as usize);
        let map = staging.Map(D2D1_MAP_OPTIONS_READ)?;
        if !map.bits.is_null() && map.pitch as usize >= row_bytes {
            for y in 0..height as usize {
                let row = map.bits.add(y * map.pitch as usize);
                pixels.extend_from_slice(std::slice::from_raw_parts(row, row_bytes));
            }
        }
        staging.Unmap()?;
        Ok(pixels)
    }
}

#[test]
fn probes_ignore_ink_and_track_swapped_backgrounds() {
    for software in [true, false] {
        let dev = GraphicsDevice::new(software).unwrap();
        let mut state = MenuBarState::default();
        for (w, h) in [(1280, 31), (1600, 39)] {
            for reverse in [false, true] {
                let image = mask_pixels(&dev, w, h, 96. * w as f32 / 1280., |rt| {
                    state.render_split(&dev, rt, 1280., 0.).unwrap();
                })
                .unwrap();
                assert!(image.chunks_exact(4).any(|p| p[3] > 0));
                let pixels: Vec<u32> = image
                    .chunks_exact(4)
                    .enumerate()
                    .map(|(i, p)| {
                        let light = (i % (w as usize) < w as usize / 2) ^ reverse;
                        if light ^ (p[3] != 0) { 0xffffff } else { 0 }
                    })
                    .collect();
                assert!(
                    state.refresh_visible_contrast(&dev, 1280., &pixels, w as usize, h as usize)
                );
                assert_eq!(state.local_dark[&MenuBarHit::Home], !reverse);
                assert_eq!(state.local_dark[&MenuBarHit::Clock], reverse);
                assert!(
                    !state.refresh_visible_contrast(&dev, 1280., &pixels, w as usize, h as usize)
                );
            }
        }
    }
}
