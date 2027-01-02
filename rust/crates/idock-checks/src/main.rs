use idock_core::chinese_dates::chinese_date_for;
use idock_core::layout::{GalleryMode, PixelRect};
use idock_core::preferences::{DesktopPreferences, Finish};
use idock_core::update::UpdatePackage;
use idock_glass::lens::{GlassInsets, GlassRegion, LiveLens};
use idock_glass::palette::Rgba;
use idock_glass::rim::GlassRim;
use idock_ui::context_menu::{ContextAction, ContextMenuItem, ContextMenuState};
use idock_ui::device::{GraphicsDevice, d2d_color};
use idock_ui::dock_window::{DockHit, DockIconItem, DockStripState};
use idock_ui::gallery::{GalleryCardItem, GalleryHit, SwitchAppGroup, WindowGalleryState};
use idock_ui::glass_renderer::upload_glass_bitmap;
use idock_ui::menu_bar::MenuBarState;
use idock_ui::panels::{BarPage, BarPanelState, SettingsPanelState};
use idock_ui::surface::{TransparentSurface, render_offscreen_bgra};
use idock_win32::displays::Display;
use idock_win32::login_startup::LoginStartup;
use idock_win32::programs::CatalogEntry;
use idock_win32::running_apps::{CloseOutcome, close_window_blocking};
use idock_win32::taskbar::{ExplorerTrays, TrayWindows, wide};
use idock_win32::windows_api::WindowRef;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, PeekMessageW, PM_REMOVE,
    RegisterClassW, SW_HIDE, SW_SHOWNOACTIVATE, ShowWindow, TranslateMessage, WINDOW_EX_STYLE,
    WINDOW_STYLE, WM_CLOSE, WM_SYSCOMMAND, WNDCLASSW, WS_DISABLED, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows_core::PCWSTR;
use windows_numerics::Matrix3x2;
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;
use std::process::ExitCode;
use std::time::Instant;

fn dump_calendar_years(start: i32, end: i32) {
    for year in start..=end {
        for month in 1..=12u32 {
            let days = match month {
                1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
                4 | 6 | 9 | 11 => 30,
                2 => {
                    if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 {
                        29
                    } else {
                        28
                    }
                }
                _ => unreachable!(),
            };
            for day in 1..=days {
                let d = chinese_date_for(year, month, day);
                println!("{year:04}-{month:02}-{day:02}|{}|{}|{}|{}", d.lunar, d.short, d.events, d.shift);
            }
        }
    }
}

fn run_rays_bench() -> bool {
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
            .map(|&k| LiveLens::new(GlassRegion { strength: k, ..region }, false))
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
                    delta[i] += (red - ((lenses[0].pixels[p] >> 16) & 255) as i32).abs() as f64;
                    steps[i] += (red - ((lenses[i - 1].pixels[p] >> 16) & 255) as i32).abs() as f64;
                }
            }
        }

        let norm = (count as f64) * (len as f64);
        let t0 = Instant::now();
        for _ in 0..64 {
            lenses[2].render_internal(&frame, &mut scratch);
        }
        let mean_ms = t0.elapsed().as_secs_f64() * 1000.0 / 64.0;
        let fmt = |v: &[f64; 5]| {
            v.iter()
                .map(|d| format!("{:.2}", d / norm))
                .collect::<Vec<_>>()
                .join("/")
        };
        println!(
            "{name} red MAE vs 0 {}, adjacent {}, mean={mean_ms:.3}ms",
            fmt(&delta),
            fmt(&steps)
        );
        if delta[4] / norm < 15.0 {
            eprintln!("FAIL {name}: weak refraction");
            return false;
        }
    }
    true
}

fn save_rgba_png(path: &Path, width: u32, height: u32, rgba: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = File::create(path)?;
    let w = BufWriter::new(file);
    let mut encoder = png::Encoder::new(w, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(std::io::Error::other)?;
    writer.write_image_data(rgba).map_err(std::io::Error::other)?;
    Ok(())
}

/// Renders a synthetic 3-tier refraction comparison (0% / 50% / 100%) with rounded pill mask
/// and 12-stop adaptive glass rim to verify visual quality against `docs/render/refraction.png`.
fn render_refraction_preview(out_path: &Path) -> std::io::Result<()> {
    let w = 480usize;
    let strip_h = 96usize;
    let total_h = strip_h * 3;
    let mut bg = vec![0u32; w * strip_h];

    // Vivid diagonal multi-color synthetic backdrop
    for y in 0..strip_h {
        for x in 0..w {
            let u = x as f64 / w as f64;
            let v = y as f64 / strip_h as f64;
            let band = ((x as i32 + y as i32 * 2) / 56) % 3;
            let (r, g, b) = match band {
                0 => (
                    (30.0 + 95.0 * u) as u32,
                    (75.0 + 115.0 * (1.0 - v)) as u32,
                    (175.0 + 70.0 * u) as u32,
                ),
                1 => (
                    (236.0 - 20.0 * v) as u32,
                    (128.0 + 55.0 * u) as u32,
                    (120.0 + 60.0 * v) as u32,
                ),
                _ => (
                    (24.0 + 45.0 * v) as u32,
                    (34.0 + 50.0 * u) as u32,
                    (92.0 + 95.0 * u) as u32,
                ),
            };
            bg[y * w + x] = 0xFF00_0000 | (r << 16) | (g << 8) | b;
        }
    }

    let mut out_rgba = vec![0u8; w * total_h * 4];
    let pw = 360usize;
    let ph = 64usize;
    let px0 = (w - pw) / 2;
    let py0 = (strip_h - ph) / 2;
    let radius = 22.0f64;

    for (tier, &strength) in [0.0f64, 50.0, 100.0].iter().enumerate() {
        let margin = 5i32;
        let cap_w = pw + (margin as usize) * 2;
        let cap_h = ph + (margin as usize) * 2;
        let mut capture = vec![0u32; cap_w * cap_h];
        for cy in 0..cap_h {
            for cx in 0..cap_w {
                let sx = (px0 as isize - margin as isize + cx as isize).clamp(0, (w - 1) as isize) as usize;
                let sy = (py0 as isize - margin as isize + cy as isize).clamp(0, (strip_h - 1) as isize) as usize;
                capture[cy * cap_w + cx] = bg[sy * w + sx];
            }
        }

        let region = GlassRegion {
            box_rect: PixelRect::new(px0 as i32, py0 as i32, (px0 + pw) as i32, (py0 + ph) as i32),
            side: false,
            radius: radius as i32,
            blur: 4,
            strength,
            material: Finish::Liquid,
            scale: 1.0,
            insets: GlassInsets {
                left: margin,
                top: margin,
                right: margin,
                bottom: margin,
            },
        };
        let mut lens = LiveLens::new(region, false);
        let mut scratch = vec![0u32; pw * ph];
        lens.render_internal(&capture, &mut scratch);

        let mut rim = GlassRim::default();
        rim.update(&lens.pixels, pw, ph);

        let y_off = tier * strip_h;
        for y in 0..strip_h {
            for x in 0..w {
                let mut px = bg[y * w + x];
                if x >= px0 && x < px0 + pw && y >= py0 && y < py0 + ph {
                    let lx = (x - px0) as f64 + 0.5;
                    let ly = (y - py0) as f64 + 0.5;
                    // Signed distance to rounded rectangle
                    let hx = pw as f64 * 0.5 - radius;
                    let hy = ph as f64 * 0.5 - radius;
                    let qx = (lx - pw as f64 * 0.5).abs() - hx;
                    let qy = (ly - ph as f64 * 0.5).abs() - hy;
                    let sdf = (qx.max(0.0).hypot(qy.max(0.0))) + qx.max(qy).min(0.0) - radius;
                    if sdf <= 0.5 {
                        let cov = (0.5 - sdf).clamp(0.0, 1.0);
                        let gpx = lens.pixels[(y - py0) * pw + (x - px0)];
                        px = blend_argb(px, gpx, cov);
                        // Rim stroke around perimeter (-1.2..0.4)
                        if sdf > -1.35 && sdf <= 0.35 {
                            let idx = (((lx / pw as f64) * 12.0).round() as usize).min(12);
                            let rc = if ly < ph as f64 * 0.5 {
                                rim.crown[idx]
                            } else {
                                rim.underside[idx]
                            };
                            let rim_cov = (1.0 - (sdf + 0.5).abs() / 0.85).clamp(0.0, 1.0)
                                * (rc.a as f64 / 255.0);
                            let rim_argb = 0xFF00_0000
                                | ((rc.r as u32) << 16)
                                | ((rc.g as u32) << 8)
                                | (rc.b as u32);
                            px = blend_argb(px, rim_argb, rim_cov);
                        }
                    }
                }
                let dst = ((y_off + y) * w + x) * 4;
                out_rgba[dst] = ((px >> 16) & 255) as u8;
                out_rgba[dst + 1] = ((px >> 8) & 255) as u8;
                out_rgba[dst + 2] = (px & 255) as u8;
                out_rgba[dst + 3] = 255;
            }
        }
    }

    save_rgba_png(out_path, w as u32, total_h as u32, &out_rgba)
}

fn blend_argb(dst: u32, src: u32, alpha: f64) -> u32 {
    let a = alpha.clamp(0.0, 1.0);
    let inv = 1.0 - a;
    let mix = |shift: u32| -> u32 {
        let d = ((dst >> shift) & 255) as f64;
        let s = ((src >> shift) & 255) as f64;
        (d * inv + s * a).round().clamp(0.0, 255.0) as u32
    };
    0xFF00_0000 | (mix(16) << 16) | (mix(8) << 8) | mix(0)
}

/// Renders all 4 iDock materials (Liquid, Frost, Black, Clear) using the REAL `idock-ui`
/// Direct2D `DockStripState` + `MenuBarState` + `LiveLens` onto a vivid synthetic backdrop.
fn render_materials_comparison(out_path: &Path) -> std::io::Result<()> {
    let dev = GraphicsDevice::new(true).map_err(|e| std::io::Error::other(e.to_string()))?;
    let w = 640u32;
    let row_h = 135u32;
    let finishes = [Finish::Liquid, Finish::Frost, Finish::Black, Finish::Clear];
    let total_h = row_h * finishes.len() as u32 + 40;

    // Synthesize colorful gradient wave backdrop (BGRA premultiplied u32)
    let make_bg = |bw: usize, bh: usize| -> Vec<u32> {
        let mut bg = vec![0u32; bw * bh];
        for y in 0..bh {
            for x in 0..bw {
                let u = x as f64 / bw as f64;
                let v = y as f64 / bh as f64;
                let wave = ((u * 5.2 + v * 2.1).sin() * 0.5 + 0.5)
                    + ((u * 2.7 - v * 3.8).cos() * 0.35 + 0.35);
                let (r, g, b) = if wave > 1.05 {
                    (238.0 - 30.0 * v, 134.0 + 35.0 * u, 136.0 + 30.0 * v)
                } else if wave > 0.65 {
                    (36.0 + 68.0 * u, 95.0 + 80.0 * (1.0 - v), 186.0 + 45.0 * u)
                } else {
                    (46.0 + 60.0 * u, 36.0 + 30.0 * v, 130.0 + 60.0 * (1.0 - u))
                };
                bg[y * bw + x] = 0xFF00_0000
                    | ((r.clamp(0.0, 255.0) as u32) << 16)
                    | ((g.clamp(0.0, 255.0) as u32) << 8)
                    | (b.clamp(0.0, 255.0) as u32);
            }
        }
        bg
    };

    let strip_bg = make_bg(w as usize, row_h as usize);
    let top_bg = make_bg(w as usize, 40);

    let bgra = render_offscreen_bgra(&dev, w, total_h, 96.0, |rt| {
        let bmp_props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        let bg_bmp = unsafe {
            rt.CreateBitmap(
                D2D_SIZE_U { width: w, height: row_h },
                Some(strip_bg.as_ptr().cast()),
                w * 4,
                &bmp_props,
            )
            .unwrap()
        };
        let top_bmp = unsafe {
            rt.CreateBitmap(
                D2D_SIZE_U { width: w, height: 40 },
                Some(top_bg.as_ptr().cast()),
                w * 4,
                &bmp_props,
            )
            .unwrap()
        };

        // Top preview: MenuBar (Liquid glass)
        unsafe {
            rt.DrawBitmap(
                &top_bmp,
                Some(&D2D_RECT_F { left: 0.0, top: 0.0, right: w as f32, bottom: 40.0 }),
                1.0,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
        }
        let mut bar = MenuBarState::default();
        bar.battery_percent = Some(92);
        let bar_region = GlassRegion {
            box_rect: PixelRect::new(0, 0, w as i32, 31),
            side: false,
            radius: 0,
            blur: 6,
            strength: 78.0,
            material: Finish::Liquid,
            scale: 1.0,
            insets: GlassInsets::default(),
        };
        let mut bar_lens = LiveLens::new(bar_region, false);
        let mut bar_scratch = vec![0u32; (w * 31) as usize];
        bar_lens.render_internal(&top_bg[..(w * 31) as usize], &mut bar_scratch);
        bar.dark_ink = Some(idock_glass::contrast::panel_uses_dark_ink(
            false,
            bar_lens.luminance(),
            None,
        ));
        let bar_live = upload_glass_bitmap(rt, w, 31, &bar_lens.pixels).ok();
        let _ = bar.render(&dev, rt, w as f32, bar_live.as_ref());

        // 4 material Dock rows
        for (idx, &finish) in finishes.iter().enumerate() {
            let y0 = 40.0 + (idx as f32) * (row_h as f32);
            unsafe {
                rt.DrawBitmap(
                    &bg_bmp,
                    Some(&D2D_RECT_F {
                        left: 0.0,
                        top: y0,
                        right: w as f32,
                        bottom: y0 + row_h as f32,
                    }),
                    1.0,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
            }

            let mut state = DockStripState::new(DesktopPreferences {
                finish,
                ..DesktopPreferences::default()
            });
            let layout = state.layout();
            let dx = ((w as f32) - layout.total_w) * 0.5;
            let dy = y0 + ((row_h as f32) - (layout.surface_rect.bottom - layout.surface_rect.top)) * 0.5
                - layout.surface_rect.top;

            let sample_panel = |rect: D2D_RECT_F, rim: &mut GlassRim, dark_slot: &mut Option<bool>| {
                if !matches!(finish, Finish::Liquid | Finish::Frost) {
                    return None;
                }
                let pw = (rect.right - rect.left).round() as usize;
                let ph = (rect.bottom - rect.top).round() as usize;
                let sx0 = (dx + rect.left).round() as isize;
                let sy0 = (dy - y0 + rect.top).round() as isize;
                let margin = if finish == Finish::Liquid { 5isize } else { 0 };
                let cw = pw + (margin as usize) * 2;
                let ch = ph + (margin as usize) * 2;
                let mut cap = vec![0u32; cw * ch];
                for cy in 0..ch {
                    for cx in 0..cw {
                        let gx = (sx0 - margin + cx as isize).clamp(0, w as isize - 1) as usize;
                        let gy = (sy0 - margin + cy as isize).clamp(0, row_h as isize - 1) as usize;
                        cap[cy * cw + cx] = strip_bg[gy * w as usize + gx];
                    }
                }
                let r_px = ((rect.bottom - rect.top) * 58.0 / 200.0).round() as i32;
                let region = GlassRegion {
                    box_rect: PixelRect::new(0, 0, pw as i32, ph as i32),
                    side: false,
                    radius: r_px,
                    blur: if finish == Finish::Frost { 19 } else { 4 },
                    strength: if finish == Finish::Liquid { 78.0 } else { 0.0 },
                    material: finish,
                    scale: 1.0,
                    insets: GlassInsets {
                        left: margin as i32,
                        top: margin as i32,
                        right: margin as i32,
                        bottom: margin as i32,
                    },
                };
                let mut lens = LiveLens::new(region, false);
                let mut scratch = vec![0u32; pw * ph];
                lens.render_internal(&cap, &mut scratch);
                rim.update(&lens.pixels, pw, ph);
                *dark_slot = Some(idock_glass::contrast::panel_uses_dark_ink(
                    finish == Finish::Frost,
                    lens.luminance(),
                    None,
                ));
                upload_glass_bitmap(rt, pw as u32, ph as u32, &lens.pixels).ok()
            };

            let surf_bmp = sample_panel(layout.surface_rect, &mut state.surface_rim, &mut state.surface_dark_ink);
            let dot_bmp = sample_panel(layout.dot_rect, &mut state.dot_rim, &mut state.dot_dark_ink);

            unsafe {
                rt.SetTransform(&Matrix3x2::translation(dx, dy));
            }
            let _ = state.render(&dev, rt, surf_bmp.as_ref(), dot_bmp.as_ref(), 0);
            unsafe {
                rt.SetTransform(&Matrix3x2::identity());
            }
            let _ = d2d_color(Rgba::WHITE);
        }
    })
    .map_err(|e| std::io::Error::other(e.to_string()))?;

    // Convert BGRA -> RGBA for PNG
    let mut rgba = vec![0u8; bgra.len()];
    for (dst, src) in rgba.chunks_exact_mut(4).zip(bgra.chunks_exact(4)) {
        dst[0] = src[2];
        dst[1] = src[1];
        dst[2] = src[0];
        dst[3] = src[3];
    }
    save_rgba_png(out_path, w, total_h, &rgba)
}

fn bgra_to_rgba_png(out_path: &Path, w: u32, h: u32, bgra: &[u8]) -> std::io::Result<()> {
    let mut rgba = vec![0u8; bgra.len()];
    for (dst, src) in rgba.chunks_exact_mut(4).zip(bgra.chunks_exact(4)) {
        dst[0] = src[2];
        dst[1] = src[1];
        dst[2] = src[0];
        dst[3] = src[3];
    }
    save_rgba_png(out_path, w, h, &rgba)
}

/// Renders Settings + Calendar (Chinese lunar & shifts) + ControlCenter + ContextMenu +
/// WindowGallery Preview (verifying top title strip, hidden dismiss, 11 DIP close button)
/// onto rich liquid-glass backdrops for direct visual inspection.
fn render_ui_scenes(out_dir: &Path) -> std::io::Result<()> {
    let dev = GraphicsDevice::new(true).map_err(|e| std::io::Error::other(e.to_string()))?;
    let prefs = DesktopPreferences::default();

    // 1. Composite Panels Showcase (1280x640): Settings + Calendar (2026-05 holiday) + ContextMenu
    let w = 1280u32;
    for left in [true, false] {
        let pixels = render_offscreen_bgra(&dev, w, 31, 96., |rt| {
            let mut bar = MenuBarState::default();
            bar.prefs.status_on_left = left;
            bar.battery_percent = Some(92);
            bar.dark_ink = Some(false);
            unsafe { rt.Clear(Some(&d2d_color(Rgba::new(41, 56, 78, 255)))) };
            bar.render(&dev, rt, w as f32, None).unwrap();
        }).map_err(|e| std::io::Error::other(e.to_string()))?;
        let name = if left { "status-left.png" } else { "status-right.png" };
        bgra_to_rgba_png(&out_dir.join(name), w, 31, &pixels)?;
    }
    let h = 640u32;
    let mut bg = vec![0u32; (w * h) as usize];
    for y in 0..h as usize {
        for x in 0..w as usize {
            let u = x as f64 / w as f64;
            let v = y as f64 / h as f64;
            let r = (28.0 + 145.0 * u * (1.0 - v * 0.45) + 42.0 * (u * 6.0).sin().abs()) as u32;
            let g = (42.0 + 115.0 * (1.0 - u * 0.5) * (1.0 - v * 0.35)) as u32;
            let b = (98.0 + 125.0 * (0.3 + 0.7 * v)) as u32;
            bg[y * w as usize + x] =
                0xFF00_0000 | (r.min(255) << 16) | (g.min(255) << 8) | b.min(255);
        }
    }

    let sample_box = |bx: i32, by: i32, bw: usize, bh: usize, r_px: i32, blur: i32| -> (Vec<u32>, f64) {
        let mut cap = vec![0u32; bw * bh];
        for cy in 0..bh {
            for cx in 0..bw {
                let gx = (bx + cx as i32).clamp(0, w as i32 - 1) as usize;
                let gy = (by + cy as i32).clamp(0, h as i32 - 1) as usize;
                cap[cy * bw + cx] = bg[gy * w as usize + gx];
            }
        }
        let region = GlassRegion {
            box_rect: PixelRect::new(0, 0, bw as i32, bh as i32),
            side: false,
            radius: r_px,
            blur,
            strength: prefs.refraction,
            material: prefs.finish,
            scale: 1.0,
            insets: GlassInsets::default(),
        };
        let mut lens = LiveLens::new(region, false);
        let mut scratch = vec![0u32; bw * bh];
        lens.render_internal(&cap, &mut scratch);
        let lum = lens.luminance();
        (lens.pixels, lum)
    };

    let bgra = render_offscreen_bgra(&dev, w, h, 96.0, |rt| {
        let bmp_props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        let bg_bmp = unsafe {
            rt.CreateBitmap(D2D_SIZE_U { width: w, height: h }, Some(bg.as_ptr().cast()), w * 4, &bmp_props).unwrap()
        };
        unsafe {
            rt.DrawBitmap(&bg_bmp, Some(&D2D_RECT_F { left: 0.0, top: 0.0, right: w as f32, bottom: h as f32 }), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
        }

        // Settings panel at (20, 16)
        let mut settings = SettingsPanelState::default();
        settings.section = idock_ui::panels::SettingsSection::Details;
        let (spix, slum) = sample_box(36, 32, SettingsPanelState::WIDTH as usize, SettingsPanelState::HEIGHT as usize, 18, 10);
        let sbmp = upload_glass_bitmap(rt, SettingsPanelState::WIDTH as u32, SettingsPanelState::HEIGHT as u32, &spix).ok();
        let sdark = Some(idock_glass::contrast::panel_uses_dark_ink(false, slum, None));
        unsafe { rt.SetTransform(&Matrix3x2::translation(20.0, 16.0)); }
        let _ = settings.render(&dev, rt, &prefs, false, false, sdark, sbmp.as_ref());

        // Calendar BarPanel at (474, 24) showing May 2026 (劳动节 + 调休班/休 badges + 农历)
        let mut cal = BarPanelState::default();
        cal.page = BarPage::Calendar;
        cal.width = 338.0;
        cal.height = 440.0;
        cal.today = (2026, 5, 1);
        cal.cal_year = 2026;
        cal.cal_month = 5;
        cal.cal_selected = (2026, 5, 1);
        let (cpix, clum) = sample_box(488, 33, 310, 414, 18, 10);
        let cbmp = upload_glass_bitmap(rt, 310, 414, &cpix).ok();
        let cdark = Some(idock_glass::contrast::panel_uses_dark_ink(false, clum, None));
        unsafe { rt.SetTransform(&Matrix3x2::translation(474.0, 24.0)); }
        let _ = cal.render(&dev, rt, &prefs, false, false, cdark, cbmp.as_ref());

        // Start + PowerStrip BarPanel at (832, 24) using REAL scanned Windows Start Menu programs & icons!
        let mut start = BarPanelState::default();
        start.page = BarPage::Start;
        start.width = 412.0;
        start.height = 532.0;
        let mut scanned = idock_win32::programs::scan_installed_programs();
        if scanned.is_empty() {
            scanned = vec![
                CatalogEntry { id: "code".into(), label: "Visual Studio Code".into(), target_path: "code.exe".into(), arguments: None, icon_path: String::new(), is_folder: false },
                CatalogEntry { id: "wt".into(), label: "Windows 终端".into(), target_path: "wt.exe".into(), arguments: None, icon_path: String::new(), is_folder: false },
                CatalogEntry { id: "edge".into(), label: "Microsoft Edge".into(), target_path: "msedge.exe".into(), arguments: None, icon_path: String::new(), is_folder: false },
                CatalogEntry { id: "notepad".into(), label: "记事本".into(), target_path: "notepad.exe".into(), arguments: None, icon_path: String::new(), is_folder: false },
            ];
        }
        for entry in scanned.iter().take(16) {
            if !entry.is_folder && !entry.icon_path.is_empty() {
                let ic = idock_win32::shell_artwork::load_shell_icon(&entry.icon_path, 64, 48);
                start.catalog_icons.insert(entry.icon_path.clone(), ic);
            }
        }
        start.catalog_items = scanned;
        let (stpix, stlum) = sample_box(846, 33, 384, 490, 18, 10);
        let stbmp = upload_glass_bitmap(rt, 384, 490, &stpix).ok();
        let stdark = Some(idock_glass::contrast::panel_uses_dark_ink(false, stlum, None));
        unsafe { rt.SetTransform(&Matrix3x2::translation(832.0, 24.0)); }
        let _ = start.render(&dev, rt, &prefs, false, false, stdark, stbmp.as_ref());

        // ContextMenu glass popup below Calendar at (490, 472)
        let mut ctx = ContextMenuState::default();
        ctx.items = vec![
            ContextMenuItem::command("撤销取消固定", ContextAction::UndoUnpin),
            ContextMenuItem::command("固定到 Dock", ContextAction::TogglePin("Files".into())),
            ContextMenuItem::separator(),
            ContextMenuItem::command("iDock 设置", ContextAction::OpenSettings),
        ];
        ctx.hovered = Some(0);
        ctx.hover_motion.step(ctx.hovered, 0., true);
        let (mw, mh) = ctx.compute_size(&dev);
        let (mpix, mlum) = sample_box(502, 484, (mw - 24.0).max(40.0) as usize, (mh - 24.0).max(40.0) as usize, 12, 10);
        let mbmp = upload_glass_bitmap(rt, (mw - 24.0).max(40.0) as u32, (mh - 24.0).max(40.0) as u32, &mpix).ok();
        let mdark = Some(idock_glass::contrast::panel_uses_dark_ink(false, mlum, None));
        unsafe { rt.SetTransform(&Matrix3x2::translation(490.0, 466.0)); }
        let _ = ctx.render(&dev, rt, mw, mh, &prefs, false, false, mdark, mbmp.as_ref());

        unsafe { rt.SetTransform(&Matrix3x2::identity()); }
    }).map_err(|e| std::io::Error::other(e.to_string()))?;
    bgra_to_rgba_png(&out_dir.join("panels-scene.png"), w, h, &bgra)?;

    // 2. WindowGallery Preview Showcase (840x360) verifying uncommitted Preview card layout
    let gw = 840u32;
    let gh = 360u32;
    let mut gbg = vec![0u32; (gw * gh) as usize];
    for y in 0..gh as usize {
        for x in 0..gw as usize {
            let u = x as f64 / gw as f64;
            let v = y as f64 / gh as f64;
            let r = (24.0 + 75.0 * u) as u32;
            let g = (48.0 + 90.0 * (1.0 - v)) as u32;
            let b = (112.0 + 100.0 * u) as u32;
            gbg[y * gw as usize + x] = 0xFF00_0000 | (r << 16) | (g << 8) | b;
        }
    }
    let g_bgra = render_offscreen_bgra(&dev, gw, gh, 96.0, |rt| {
        let bmp_props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        let bg_bmp = unsafe {
            rt.CreateBitmap(D2D_SIZE_U { width: gw, height: gh }, Some(gbg.as_ptr().cast()), gw * 4, &bmp_props).unwrap()
        };
        unsafe {
            rt.DrawBitmap(&bg_bmp, Some(&D2D_RECT_F { left: 0.0, top: 0.0, right: gw as f32, bottom: gh as f32 }), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
        }
        let mut gal = WindowGalleryState::default();
        gal.mode = GalleryMode::Preview;
        gal.heading = "Visual Studio Code".into();
        let sample_icon = idock_win32::shell_artwork::load_shell_icon(r"C:\Windows\explorer.exe", 64, 48);
        gal.cards = vec![
            GalleryCardItem {
                window: WindowRef { handle: 1, pid: 100, born: 1, title: "runtime.rs — iDock".into(), class_name: String::new(), monitor: 0, minimized: false, maximized: false },
                app_name: "Visual Studio Code".into(),
                icon: sample_icon.clone(),
                preview: None,
            },
            GalleryCardItem {
                window: WindowRef { handle: 2, pid: 100, born: 2, title: "DESIGN.md — iDock".into(), class_name: String::new(), monitor: 0, minimized: false, maximized: false },
                app_name: "Visual Studio Code".into(),
                icon: sample_icon,
                preview: None,
            },
        ];
        gal.hovered = Some(idock_ui::gallery::GalleryHit::CloseCard(0));
        assert!(!gal.show_header_dismiss());
        assert!(gal.title_strip_at_top());
        assert_eq!(gal.close_glyph_size(), 11.0);
        let (pw_f, ph_f) = gal.compute_sheet_size(1920.0, 1040.0);
        let px0 = ((gw as f32 - pw_f) * 0.5 + 12.0).round() as i32;
        let py0 = ((gh as f32 - ph_f) * 0.5 + 12.0).round() as i32;
        let bw = (pw_f - 24.0).max(40.0).round() as usize;
        let bh = (ph_f - 24.0).max(40.0).round() as usize;
        let mut cap = vec![0u32; bw * bh];
        for cy in 0..bh {
            for cx in 0..bw {
                let gx = (px0 + cx as i32).clamp(0, gw as i32 - 1) as usize;
                let gy = (py0 + cy as i32).clamp(0, gh as i32 - 1) as usize;
                cap[cy * bw + cx] = gbg[gy * gw as usize + gx];
            }
        }
        let mut lens = LiveLens::new(
            GlassRegion {
                box_rect: PixelRect::new(0, 0, bw as i32, bh as i32),
                side: false,
                radius: 18,
                blur: 10,
                strength: prefs.refraction,
                material: prefs.finish,
                scale: 1.0,
                insets: GlassInsets::default(),
            },
            false,
        );
        let mut scratch = vec![0u32; bw * bh];
        lens.render_internal(&cap, &mut scratch);
        let gdark = Some(idock_glass::contrast::panel_uses_dark_ink(false, lens.luminance(), None));
        let gbmp = upload_glass_bitmap(rt, bw as u32, bh as u32, &lens.pixels).ok();
        let _ = gal.render(&dev, rt, gw as f32, gh as f32, 1920.0, 1040.0, &prefs, false, false, gdark, gbmp.as_ref());
    }).map_err(|e| std::io::Error::other(e.to_string()))?;
    bgra_to_rgba_png(&out_dir.join("gallery-preview.png"), gw, gh, &g_bgra)?;

    // 3. Dock 100% Hover Magnification (dynamic moving divider) + Peak Click-Bounce Showcase (960x360)
    {
        let dw = 960u32;
        let dh = 360u32;
        let mut dbg = vec![0u32; (dw * dh) as usize];
        for y in 0..dh as usize {
            for x in 0..dw as usize {
                let u = x as f64 / dw as f64;
                let v = y as f64 / dh as f64;
                let wave = (u * 4.5 + v * 1.8).sin() * 0.5 + 0.5;
                let r = (34.0 + 170.0 * wave * (1.0 - v * 0.35)) as u32;
                let g = (62.0 + 110.0 * (1.0 - u * 0.45)) as u32;
                let b = (135.0 + 95.0 * (0.4 + 0.6 * v)) as u32;
                dbg[y * dw as usize + x] = 0xFF00_0000 | (r.min(255) << 16) | (g.min(255) << 8) | b.min(255);
            }
        }
        let d_bgra = render_offscreen_bgra(&dev, dw, dh, 96.0, |rt| {
            let bmp_props = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            let bg_bmp = unsafe {
                rt.CreateBitmap(D2D_SIZE_U { width: dw, height: dh }, Some(dbg.as_ptr().cast()), dw * 4, &bmp_props).unwrap()
            };
            unsafe {
                rt.DrawBitmap(&bg_bmp, Some(&D2D_RECT_F { left: 0.0, top: 0.0, right: dw as f32, bottom: dh as f32 }), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
            }
            let make_dock_state = |zoom: f64| -> DockStripState {
                let mut p = DesktopPreferences::default();
                p.zoom = zoom;
                p.recycle_bin = true;
                let mut st = DockStripState::new(p);
                for (id, name, running, active) in [
                    ("Edge", "Microsoft Edge", true, true),
                    ("Code", "Visual Studio Code", true, false),
                    ("Terminal", "Windows 终端", true, false),
                    ("Notes", "记事本", false, false),
                ] {
                    st.items.push(DockIconItem {
                        id: id.into(),
                        display_name: name.into(),
                        kind: idock_core::controls::DockItemKind::Application,
                        is_pinned: id != "Notes",
                        running,
                        active,
                        is_recent: id == "Notes",
                        icon: None,
                        activity: idock_core::layout::Activity::default(),
                    });
                }
                st
            };
            // Top row: 100% zoom hovering directly on Launchpad right beside SizeGrip divider!
            let mut st_mag = make_dock_state(100.0);
            let lay1 = st_mag.layout();
            if let Some((_, lr)) = lay1.slots.iter().find(|(h, _)| *h == DockHit::Launchpad) {
                st_mag.pointer_in_strip = true;
                st_mag.pointer_x = Some((lr.left + lr.right) * 0.5);
                st_mag.hovered_hit = Some(DockHit::Launchpad);
                for _ in 0..45 {
                    st_mag.step_animations(1.0 / 60.0, 0, false);
                }
            }
            let dx1 = ((dw as f32) - lay1.total_w) * 0.5;
            let dy1 = 175.0 - lay1.total_h;
            unsafe { rt.SetTransform(&Matrix3x2::translation(dx1, dy1)); }
            let _ = st_mag.render(&dev, rt, None, None, 0);

            // Bottom row: Click-bounce hop at 110ms peak on Code item!
            let mut st_bounce = make_dock_state(65.0);
            let lay2 = st_bounce.layout();
            if let Some(code_slot) = lay2.slots.iter().position(|(h, _)| *h == DockHit::Item(2)) {
                st_bounce.trigger_bounce(code_slot, 0);
                st_bounce.step_animations(1.0 / 60.0, 110, false);
            }
            let dx2 = ((dw as f32) - lay2.total_w) * 0.5;
            let dy2 = 345.0 - lay2.total_h;
            unsafe { rt.SetTransform(&Matrix3x2::translation(dx2, dy2)); }
            let _ = st_bounce.render(&dev, rt, None, None, 110);
            unsafe { rt.SetTransform(&Matrix3x2::identity()); }
        }).map_err(|e| std::io::Error::other(e.to_string()))?;
        bgra_to_rgba_png(&out_dir.join("dock-magnify-100.png"), dw, dh, &d_bgra)?;
    }

    // 4. Wi-Fi Panel Showcase (420x460) verifying signal-strength icons on EVERY Wi-Fi row
    {
        let ww = 420u32;
        let wh = 460u32;
        let mut wbg = vec![0u32; (ww * wh) as usize];
        for y in 0..wh as usize {
            for x in 0..ww as usize {
                let u = x as f64 / ww as f64;
                let v = y as f64 / wh as f64;
                let r = (36.0 + 110.0 * u) as u32;
                let g = (78.0 + 80.0 * (1.0 - v)) as u32;
                let b = (148.0 + 82.0 * v) as u32;
                wbg[y * ww as usize + x] = 0xFF00_0000 | (r << 16) | (g << 8) | b;
            }
        }
        let w_bgra = render_offscreen_bgra(&dev, ww, wh, 96.0, |rt| {
            let bmp_props = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            let bg_bmp = unsafe {
                rt.CreateBitmap(D2D_SIZE_U { width: ww, height: wh }, Some(wbg.as_ptr().cast()), ww * 4, &bmp_props).unwrap()
            };
            unsafe {
                rt.DrawBitmap(&bg_bmp, Some(&D2D_RECT_F { left: 0.0, top: 0.0, right: ww as f32, bottom: wh as f32 }), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
            }
            let mut wifi = BarPanelState::default();
            wifi.page = BarPage::Wifi;
            wifi.width = 366.0;
            wifi.height = 420.0;
            wifi.networks = vec![
                idock_win32::wlan::WirelessNetwork {
                    adapter: windows_core::GUID::zeroed(),
                    hex: "1".into(),
                    name: "Studio-5G".into(),
                    profile: "Studio-5G".into(),
                    signal: 96,
                    connected: true,
                    secured: true,
                    auth: 7,
                    cipher: 4,
                    available: true,
                },
                idock_win32::wlan::WirelessNetwork {
                    adapter: windows_core::GUID::zeroed(),
                    hex: "2".into(),
                    name: "Office-WiFi6".into(),
                    profile: "Office-WiFi6".into(),
                    signal: 74,
                    connected: false,
                    secured: true,
                    auth: 7,
                    cipher: 4,
                    available: true,
                },
                idock_win32::wlan::WirelessNetwork {
                    adapter: windows_core::GUID::zeroed(),
                    hex: "3".into(),
                    name: "CoffeeShop_Free".into(),
                    profile: String::new(),
                    signal: 48,
                    connected: false,
                    secured: false,
                    auth: 1,
                    cipher: 0,
                    available: true,
                },
                idock_win32::wlan::WirelessNetwork {
                    adapter: windows_core::GUID::zeroed(),
                    hex: "4".into(),
                    name: "Neighbor_2.4G".into(),
                    profile: String::new(),
                    signal: 18,
                    connected: false,
                    secured: true,
                    auth: 7,
                    cipher: 4,
                    available: true,
                },
            ];
            let (wpix, wlum) = sample_box(27, 20, 338, 394, 18, 10);
            let wbmp = upload_glass_bitmap(rt, 338, 394, &wpix).ok();
            let wdark = Some(idock_glass::contrast::panel_uses_dark_ink(false, wlum, None));
            unsafe { rt.SetTransform(&Matrix3x2::translation(27.0, 20.0)); }
            let _ = wifi.render(&dev, rt, &prefs, false, false, wdark, wbmp.as_ref());
            unsafe { rt.SetTransform(&Matrix3x2::identity()); }
        }).map_err(|e| std::io::Error::other(e.to_string()))?;
        bgra_to_rgba_png(&out_dir.join("wifi-panel.png"), ww, wh, &w_bgra)?;
    }

    // 5. macOS Alt+Tab App Switcher HUD + Overview + Stage Manager with REAL local Windows app icons!
    let scanned_for_icons = idock_win32::programs::scan_installed_programs();
    let real_icons: Vec<Option<idock_win32::shell_artwork::IconBitmap>> = {
        let mut list = Vec::new();
        for p in [
            r"C:\Windows\explorer.exe",
            r"C:\Windows\System32\notepad.exe",
            r"C:\Windows\System32\cmd.exe",
            r"C:\Windows\System32\calc.exe",
        ] {
            if let Some(ic) = idock_win32::shell_artwork::load_shell_icon(p, 64, 48) {
                list.push(Some(ic));
            }
        }
        for e in scanned_for_icons.iter().filter(|e| !e.is_folder && !e.icon_path.is_empty()).take(10) {
            if list.len() >= 5 {
                break;
            }
            if let Some(ic) = idock_win32::shell_artwork::load_shell_icon(&e.icon_path, 64, 48) {
                list.push(Some(ic));
            }
        }
        list
    };
    let get_ic = |idx: usize| -> Option<idock_win32::shell_artwork::IconBitmap> {
        real_icons.get(idx).cloned().flatten()
    };
    let make_mock_win_preview = |accent_r: u8, accent_g: u8, accent_b: u8, dark: bool| -> idock_win32::shell_artwork::IconBitmap {
        let (pw, ph) = (220u32, 152u32);
        let mut bgra = vec![0u8; (pw * ph * 4) as usize];
        let (br, bgc, bb) = if dark { (28u8, 33u8, 44u8) } else { (248u8, 250u8, 253u8) };
        let (sr, sg, sb) = if dark { (22u8, 26u8, 35u8) } else { (236u8, 240u8, 246u8) };
        for y in 0..ph {
            for x in 0..pw {
                let (r, g, b) = if y < 22 {
                    if dark { (36, 42, 54) } else { (242, 244, 248) }
                } else if x < 56 {
                    if y > 32 && y < 44 && x > 10 && x < 48 {
                        (accent_r, accent_g, accent_b)
                    } else {
                        (sr, sg, sb)
                    }
                } else if y > 34 && y < 46 && x > 70 && x < 168 {
                    (accent_r, accent_g, accent_b)
                } else if y > 58 && ((y - 58) % 16) < 7 && x > 70 && x < 200 {
                    if dark { (52, 60, 76) } else { (212, 218, 228) }
                } else {
                    (br, bgc, bb)
                };
                let i = ((y * pw + x) * 4) as usize;
                bgra[i] = b;
                bgra[i + 1] = g;
                bgra[i + 2] = r;
                bgra[i + 3] = 255;
            }
        }
        idock_win32::shell_artwork::IconBitmap { width: pw, height: ph, bgra: bgra.into() }
    };

    let make_sample_groups = || -> Vec<SwitchAppGroup> {
        let mk_win = |h: isize, app: &str, title: &str, ic: Option<idock_win32::shell_artwork::IconBitmap>, pv: Option<idock_win32::shell_artwork::IconBitmap>| GalleryCardItem {
            window: WindowRef {
                handle: h,
                pid: 100 + h as u32,
                born: h as i64,
                title: title.into(),
                class_name: String::new(),
                monitor: 0,
                minimized: false,
                maximized: false,
            },
            app_name: app.into(),
            icon: ic,
            preview: pv,
        };
        let ic0 = get_ic(1);
        let ic1 = get_ic(3);
        let ic2 = get_ic(2);
        let ic3 = get_ic(0);
        let ic4 = get_ic(4);
        vec![
            SwitchAppGroup {
                app_id: "Code".into(),
                app_name: "Visual Studio Code".into(),
                icon: ic0.clone(),
                windows: vec![
                    mk_win(1, "Visual Studio Code", "runtime.rs — iDock", ic0.clone(), Some(make_mock_win_preview(88, 166, 255, false))),
                    mk_win(2, "Visual Studio Code", "gallery.rs — iDock", ic0, Some(make_mock_win_preview(110, 190, 255, false))),
                ],
            },
            SwitchAppGroup {
                app_id: "Edge".into(),
                app_name: "Microsoft Edge".into(),
                icon: ic1.clone(),
                windows: vec![
                    mk_win(3, "Microsoft Edge", "GitHub — iDock", ic1.clone(), Some(make_mock_win_preview(240, 108, 96, false))),
                    mk_win(4, "Microsoft Edge", "Direct2D Reference", ic1.clone(), Some(make_mock_win_preview(245, 160, 80, false))),
                    mk_win(5, "Microsoft Edge", "Rust Docs", ic1, Some(make_mock_win_preview(96, 180, 130, false))),
                ],
            },
            SwitchAppGroup {
                app_id: "Terminal".into(),
                app_name: "Windows 终端".into(),
                icon: ic2.clone(),
                windows: vec![mk_win(6, "Windows 终端", "PowerShell — cargo test", ic2, Some(make_mock_win_preview(64, 200, 140, true)))],
            },
            SwitchAppGroup {
                app_id: "Files".into(),
                app_name: "文件资源管理器".into(),
                icon: ic3.clone(),
                windows: vec![mk_win(7, "文件资源管理器", "F:\\PROJECT001\\iDock", ic3, Some(make_mock_win_preview(74, 152, 245, false)))],
            },
            SwitchAppGroup {
                app_id: "Notes".into(),
                app_name: "备忘录".into(),
                icon: ic4.clone(),
                windows: vec![mk_win(8, "备忘录", "产品需求清单", ic4, Some(make_mock_win_preview(245, 195, 68, false)))],
            },
        ]
    };

    {
        let sw = 980u32;
        let sh = 560u32;
        let mut sbg = vec![0u32; (sw * sh) as usize];
        for y in 0..sh as usize {
            for x in 0..sw as usize {
                let u = x as f64 / sw as f64;
                let v = y as f64 / sh as f64;
                let r = (28.0 + 115.0 * u * (1.0 - v * 0.4)) as u32;
                let g = (44.0 + 78.0 * (1.0 - v)) as u32;
                let b = (110.0 + 110.0 * (0.3 + 0.7 * u)) as u32;
                sbg[y * sw as usize + x] = 0xFF00_0000 | (r << 16) | (g << 8) | b;
            }
        }
        let sample_sbg = |bx: i32, by: i32, bw: usize, bh: usize, rad: i32| -> (Vec<u32>, f64) {
            let mut cap = vec![0u32; bw * bh];
            for cy in 0..bh {
                for cx in 0..bw {
                    let gx = (bx + cx as i32).clamp(0, sw as i32 - 1) as usize;
                    let gy = (by + cy as i32).clamp(0, sh as i32 - 1) as usize;
                    cap[cy * bw + cx] = sbg[gy * sw as usize + gx];
                }
            }
            let mut lens = LiveLens::new(
                GlassRegion {
                    box_rect: PixelRect::new(0, 0, bw as i32, bh as i32),
                    side: false,
                    radius: rad,
                    blur: 10,
                    strength: prefs.refraction,
                    material: prefs.finish,
                    scale: 1.0,
                    insets: GlassInsets::default(),
                },
                false,
            );
            let mut scratch = vec![0u32; bw * bh];
            lens.render_internal(&cap, &mut scratch);
            let lum = lens.luminance();
            (lens.pixels, lum)
        };
        let s_bgra = render_offscreen_bgra(&dev, sw, sh, 96.0, |rt| {
            let bmp_props = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            let bg_bmp = unsafe {
                rt.CreateBitmap(D2D_SIZE_U { width: sw, height: sh }, Some(sbg.as_ptr().cast()), sw * 4, &bmp_props).unwrap()
            };
            unsafe {
                rt.DrawBitmap(&bg_bmp, Some(&D2D_RECT_F { left: 0.0, top: 0.0, right: sw as f32, bottom: sh as f32 }), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
            }
            // Top: compact macOS Cmd+Tab HUD with REAL Liquid Glass + REAL app icons
            let mut hud1 = WindowGalleryState::default();
            hud1.mode = GalleryMode::Switch;
            hud1.app_groups = make_sample_groups();
            hud1.selected_app = 1;
            hud1.cards = hud1.app_groups[1].windows.clone();
            let (w1, h1) = hud1.compute_sheet_size(1920.0, 1040.0);
            let x1 = ((sw as f32) - w1) * 0.5;
            let (p1, l1) = sample_sbg((x1 + 16.0) as i32, 38, (w1 - 32.0) as usize, (h1 - 32.0) as usize, 28);
            let b1 = upload_glass_bitmap(rt, (w1 - 32.0) as u32, (h1 - 32.0) as u32, &p1).ok();
            let d1 = Some(idock_glass::contrast::panel_uses_dark_ink(false, l1, None));
            unsafe { rt.SetTransform(&Matrix3x2::translation(x1, 22.0)); }
            let _ = hud1.render(&dev, rt, w1, h1, 1920.0, 1040.0, &prefs, false, false, d1, b1.as_ref());

            // Bottom: expanded App Exposé HUD (after pressing Down arrow)
            let mut hud2 = WindowGalleryState::default();
            hud2.mode = GalleryMode::Switch;
            hud2.app_groups = make_sample_groups();
            hud2.selected_app = 1;
            hud2.show_app_windows = true;
            hud2.selected = 0;
            hud2.cards = hud2.app_groups[1].windows.clone();
            let (w2, h2) = hud2.compute_sheet_size(1920.0, 1040.0);
            let x2 = ((sw as f32) - w2) * 0.5;
            let (p2, l2) = sample_sbg((x2 + 16.0) as i32, 226, (w2 - 32.0) as usize, (h2 - 32.0) as usize, 28);
            let b2 = upload_glass_bitmap(rt, (w2 - 32.0) as u32, (h2 - 32.0) as u32, &p2).ok();
            let d2 = Some(idock_glass::contrast::panel_uses_dark_ink(false, l2, None));
            unsafe { rt.SetTransform(&Matrix3x2::translation(x2, 210.0)); }
            let _ = hud2.render(&dev, rt, w2, h2, 1920.0, 1040.0, &prefs, false, false, d2, b2.as_ref());
            unsafe { rt.SetTransform(&Matrix3x2::identity()); }
        }).map_err(|e| std::io::Error::other(e.to_string()))?;
        bgra_to_rgba_png(&out_dir.join("switch-macos.png"), sw, sh, &s_bgra)?;
    }

    // 6. macOS Win+Tab Mission Control Overview Showcase (1280x720) with Liquid Glass pill & real icons
    {
        let ow = 1280u32;
        let oh = 720u32;
        let o_bgra = render_offscreen_bgra(&dev, ow, oh, 96.0, |rt| {
            let bmp_props = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            let bg_bmp = unsafe {
                rt.CreateBitmap(D2D_SIZE_U { width: w, height: h }, Some(bg.as_ptr().cast()), w * 4, &bmp_props).unwrap()
            };
            unsafe {
                rt.DrawBitmap(&bg_bmp, Some(&D2D_RECT_F { left: 0.0, top: 0.0, right: ow as f32, bottom: oh as f32 }), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
            }
            let groups = make_sample_groups();
            let mut ov = WindowGalleryState::default();
            ov.mode = GalleryMode::Overview;
            ov.heading = "窗口总览    ·    显示器 1    ·    5 个窗口".into();
            ov.cards = groups.into_iter().flat_map(|g| g.windows).take(5).collect();
            ov.selected = 1;
            ov.hovered = Some(GalleryHit::Card(2));
            let (ppix, plum) = sample_box(360, 24, 560, 42, 21, 10);
            let pbmp = upload_glass_bitmap(rt, 560, 42, &ppix).ok();
            let pdark = Some(idock_glass::contrast::panel_uses_dark_ink(false, plum, None));
            let _ = ov.render(&dev, rt, ow as f32, oh as f32, ow as f64, oh as f64, &prefs, false, false, pdark, pbmp.as_ref());
        }).map_err(|e| std::io::Error::other(e.to_string()))?;
        bgra_to_rgba_png(&out_dir.join("overview-macos.png"), ow, oh, &o_bgra)?;
    }

    // 7. Flat Stage Manager previews with one focused app.
    {
        let stw = 420u32;
        let sth = 720u32;
        let mut stbg = vec![0u32; (stw * sth) as usize];
        // Warm macOS-style silky neutral wave wallpaper matching the reference aesthetic
        for y in 0..sth as usize {
            for x in 0..stw as usize {
                let u = x as f64 / stw as f64;
                let v = y as f64 / sth as f64;
                let wave = (u * 3.0 + v * 2.4).sin() * 0.5 + 0.5;
                let r = (132.0 + 78.0 * wave * (1.0 - v * 0.25)) as u32;
                let g = (118.0 + 72.0 * wave * (1.0 - v * 0.2)) as u32;
                let b = (104.0 + 68.0 * (0.3 + 0.7 * (1.0 - u))) as u32;
                stbg[y * stw as usize + x] = 0xFF00_0000 | (r.min(255) << 16) | (g.min(255) << 8) | b.min(255);
            }
        }
        let st_bgra = render_offscreen_bgra(&dev, stw, sth, 96.0, |rt| {
            let bmp_props = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            let bg_bmp = unsafe {
                rt.CreateBitmap(D2D_SIZE_U { width: stw, height: sth }, Some(stbg.as_ptr().cast()), stw * 4, &bmp_props).unwrap()
            };
            unsafe {
                rt.DrawBitmap(&bg_bmp, Some(&D2D_RECT_F { left: 0.0, top: 0.0, right: stw as f32, bottom: sth as f32 }), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
            }
            let groups = make_sample_groups();
            let mut stg = WindowGalleryState::default();
            stg.mode = GalleryMode::Stage;
            stg.heading = "台前调度".into();
            stg.cards = groups.iter().filter_map(|g| g.windows.first().cloned()).take(4).collect();
            stg.app_groups = groups;
            stg.hovered = Some(GalleryHit::Card(1));
            for _ in 0..30 {
                if !stg.step_stage_focus(0.016, false) { break; }
            }
            let (sw_dip, sh_dip) = stg.compute_sheet_size(1920.0, 1040.0);
            unsafe { rt.SetTransform(&Matrix3x2::translation(12.0, ((sth as f32) - sh_dip) * 0.5)); }
            let _ = stg.render(&dev, rt, sw_dip, sh_dip, 1920.0, 1040.0, &prefs, true, false, None, None);
            unsafe { rt.SetTransform(&Matrix3x2::identity()); }
        }).map_err(|e| std::io::Error::other(e.to_string()))?;
        bgra_to_rgba_png(&out_dir.join("stage-macos.png"), stw, sth, &st_bgra)?;
    }

    // 8. Liquid Glass DesktopPicker Showcase (1040x720) verifying Liquid Glass material parity!
    {
        let pw = 1040u32;
        let ph = 720u32;
        let p_bgra = render_offscreen_bgra(&dev, pw, ph, 96.0, |rt| {
            let bmp_props = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            let bg_bmp = unsafe {
                rt.CreateBitmap(D2D_SIZE_U { width: w, height: h }, Some(bg.as_ptr().cast()), w * 4, &bmp_props).unwrap()
            };
            unsafe {
                rt.DrawBitmap(&bg_bmp, Some(&D2D_RECT_F { left: 0.0, top: 0.0, right: pw as f32, bottom: ph as f32 }), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
            }
            let mut picker = idock_ui::panels::DesktopPickerState::default();
            picker.desktop_tab = false;
            picker.hovered = Some(idock_ui::panels::PickerHit::Tile(3));
            for _ in 0..32 {
                picker.hover_motion.step(picker.hovered, 1. / 120., false);
            }
            picker.app_items = scanned_for_icons
                .iter()
                .take(14)
                .map(|e| {
                    let ic = if !e.is_folder && !e.icon_path.is_empty() {
                        idock_win32::shell_artwork::load_shell_icon(&e.icon_path, 64, 48)
                    } else {
                        None
                    };
                    (e.clone(), ic)
                })
                .collect();
            let (ppix, plum) = sample_box(70, 40, 900, 640, 32, 10);
            let pbmp = upload_glass_bitmap(rt, 900, 640, &ppix).ok();
            let pdark = Some(idock_glass::contrast::panel_uses_dark_ink(false, plum, None));
            let _ = picker.render(&dev, rt, pw as f32, ph as f32, &prefs, false, false, pdark, pbmp.as_ref());
        }).map_err(|e| std::io::Error::other(e.to_string()))?;
        bgra_to_rgba_png(&out_dir.join("picker-liquid.png"), pw, ph, &p_bgra)?;
    }
    Ok(())
}

fn memory_breakdown(stage: &str) {
    use windows::Win32::System::Memory::{
        MEM_COMMIT, MEM_IMAGE, MEM_MAPPED, MEM_PRIVATE, MEMORY_BASIC_INFORMATION, VirtualQuery,
    };
    let mut address = 0usize;
    let mut private = 0usize;
    let mut mapped = 0usize;
    let mut image = 0usize;
    let mut large = 0usize;
    let mut info = MEMORY_BASIC_INFORMATION::default();
    while unsafe {
        VirtualQuery(Some(address as *const _), &mut info, std::mem::size_of_val(&info))
    } != 0 {
        if info.State == MEM_COMMIT {
            match info.Type {
                MEM_PRIVATE => {
                    private += info.RegionSize;
                    if info.RegionSize >= 1024 * 1024 {
                        large += info.RegionSize;
                    }
                }
                MEM_MAPPED => mapped += info.RegionSize,
                MEM_IMAGE => image += info.RegionSize,
                _ => {}
            }
        }
        let Some(next) = (info.BaseAddress as usize).checked_add(info.RegionSize) else {
            break;
        };
        if next <= address {
            break;
        }
        address = next;
    }
    let mib = |n: usize| n as f64 / 1048576.;
    println!(
        "{stage}: usage={:.2} private={:.2} large_private={:.2} mapped={:.2} image={:.2} MiB",
        current_private_mib(), mib(private), mib(large), mib(mapped), mib(image)
    );
}

fn current_private_mib() -> f64 {
    let mut pmc = PROCESS_MEMORY_COUNTERS_EX::default();
    pmc.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    let ok = unsafe {
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            (&mut pmc as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
            pmc.cb,
        )
        .is_ok()
    };
    if ok {
        pmc.PrivateUsage as f64 / (1024.0 * 1024.0)
    } else {
        panic!("GetProcessMemoryInfo failed")
    }
}

/// Repeatedly opens, paints, and closes popup surfaces (Settings, BarPanel, Gallery)
/// across repeated cycles in hardware DirectComposition (or `--low-memory`) mode, verifying that
/// `release_graphics()` reclaims DXGI SwapChains + D2D bitmaps back near idle baseline!
fn run_panel_lab(low_memory: bool, cycles: usize) -> bool {
    let Ok(dev) = GraphicsDevice::new(low_memory) else {
        eprintln!("FAIL: GraphicsDevice::new failed");
        return false;
    };
    let hinst = unsafe { GetModuleHandleW(None).unwrap_or_default() };
    let cls = wide("iDockPanelLabWnd");
    unsafe extern "system" fn def_wndproc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(hwnd, msg, w, l) }
    }
    let wc = WNDCLASSW {
        lpfnWndProc: Some(def_wndproc),
        hInstance: hinst.into(),
        lpszClassName: PCWSTR(cls.as_ptr()),
        ..Default::default()
    };
    unsafe { let _ = RegisterClassW(&wc); }
    let ex = WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0
        | if dev.hardware { WS_EX_NOREDIRECTIONBITMAP.0 } else { WS_EX_LAYERED.0 };
    let Ok(hwnd) = (unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(ex),
            PCWSTR(cls.as_ptr()),
            PCWSTR::null(),
            WINDOW_STYLE(WS_POPUP.0),
            -2000,
            -2000,
            440,
            608,
            None,
            None,
            Some(hinst.into()),
            None,
        )
    }) else {
        eprintln!("FAIL: CreateWindowExW failed");
        return false;
    };

    let prefs = DesktopPreferences::default();
    let mut surface = TransparentSurface::new(hwnd.0 as isize, 96.0);
    let mut settings = SettingsPanelState::default();
    let mut bar = BarPanelState::default();
    bar.page = BarPage::Calendar;
    let mut gal = WindowGalleryState::default();
    gal.mode = GalleryMode::Overview;

    // Warmup 1 full cycle across all 3 panels (Settings, Calendar, Gallery) so one-time
    // DWrite CJK font face caches & WARP tile pools initialize before measuring 12-cycle retention.
    let trace = std::env::args().any(|a| a == "--memory-breakdown");
    let hardware = dev.hardware;
    let cold_before = current_private_mib();
    let mut timings = Vec::with_capacity(cycles);
    let mut retained = Vec::with_capacity(cycles);
    let started = std::time::Instant::now();
    let mut baseline = 0.0;
    let mut peak: f64 = 0.0;
    for cycle in 0..=cycles {
        let start = std::time::Instant::now();
        unsafe { let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE); }
        macro_rules! paint {
            ($w:expr, $h:expr, $rt:ident, $body:expr) => {
                let mut result = Ok(());
                if let Err(err) = surface.paint(&dev, $w, $h, |$rt| result = $body).and(result) {
                    eprintln!("FAIL: cycle={cycle} {}x{}: {err}", $w, $h);
                    return false;
                }
            };
        }
        paint!(440, 608, rt, settings.render(&dev, rt, &prefs, false, false, Some(false), None));
        paint!(338, 440, rt, bar.render(&dev, rt, &prefs, false, false, Some(false), None));
        paint!(1280, 720, rt, gal.render(&dev, rt, 1280.0, 720.0, 1920.0, 1040.0, &prefs, false, false, None, None));
        let elapsed = start.elapsed().as_secs_f64() * 1000.0;
        peak = peak.max(current_private_mib());
        surface.release_graphics();
        unsafe { let _ = ShowWindow(hwnd, SW_HIDE); }
        if cycle == 0 {
            std::thread::sleep(std::time::Duration::from_millis(200));
            baseline = current_private_mib();
            if trace {
                memory_breakdown("warmup");
            }
        } else {
            timings.push(elapsed);
            retained.push(current_private_mib());
        }
    }
    let c1_after = retained[0];
    let summarize = |name: &str, values: &mut [f64]| {
        values.sort_by(f64::total_cmp);
        let median = (values[(cycles - 1) / 2] + values[cycles / 2]) / 2.0;
        println!("{name}: min={:.2} median={median:.2} p95={:.2} max={:.2}",
            values[0], values[(cycles * 95).div_ceil(100) - 1], values[cycles - 1]);
    };
    println!("cycles={cycles}/{cycles} errors=0 elapsed_ms={} retained_mib={retained:.2?}", started.elapsed().as_millis());
    summarize("three_paints_ms", &mut timings);
    summarize("post_release_mib", &mut retained);
    std::thread::sleep(std::time::Duration::from_millis(500));
    let after = current_private_mib();
    if trace {
        memory_breakdown("closed_500ms");
    }
    unsafe { let _ = DestroyWindow(hwnd); }
    if trace {
        memory_breakdown("destroy_window");
        drop((gal, bar, settings, surface));
        memory_breakdown("drop_panels");
        drop(dev);
        memory_breakdown("drop_device");
        std::thread::sleep(std::time::Duration::from_secs(2));
        memory_breakdown("idle_2s");
    }
    let glass_bytes = idock_glass::buffers::bytes_in_use();
    let delta = after - baseline;
    println!(
        "panel-lab (hardware={}): cold={cold_before:.2}MiB baseline={baseline:.2}MiB c1={c1_after:.2}MiB peak={peak:.2}MiB after_close={after:.2}MiB {cycles}_cycle_delta={delta:+.2}MiB glass_bytes={glass_bytes}",
        hardware
    );
    delta <= (if cycles == 100 { 5.0 } else { 6.0 }) && glass_bytes == 0
}

/// Regression check for uncommitted `CloseWindowAsync` semantics:
/// 1. Standard window closes cleanly via `SC_CLOSE` (`CloseOutcome::Closed`)
/// 2. Window ignoring `SC_CLOSE` falls back to `WM_CLOSE` (`CloseOutcome::Closed`)
/// 3. Disabled/modal window returns `CloseOutcome::NeedsAttention`
/// 4. Stale `Born+1` window identity returns `CloseOutcome::Stale`
fn run_window_actions_check() -> bool {
    let hinst = unsafe { GetModuleHandleW(None).unwrap_or_default() };

    unsafe extern "system" fn ignore_sys_close_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        if msg == WM_SYSCOMMAND && (w.0 & 0xFFF0) == 0xF060 {
            return LRESULT(0); // ignore SC_CLOSE; allow WM_CLOSE fallback!
        }
        if msg == WM_CLOSE {
            unsafe { let _ = DestroyWindow(hwnd); }
            return LRESULT(0);
        }
        unsafe { DefWindowProcW(hwnd, msg, w, l) }
    }

    unsafe extern "system" fn normal_wndproc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        // Elevated games may accept SC_CLOSE but reject direct WM_CLOSE.
        if msg == WM_CLOSE {
            return LRESULT(0);
        }
        if msg == WM_SYSCOMMAND && (w.0 & 0xFFF0) == 0xF060 {
            unsafe { let _ = DestroyWindow(hwnd); }
            return LRESULT(0);
        }
        unsafe { DefWindowProcW(hwnd, msg, w, l) }
    }
    let cls1 = wide("iDockCloseTestNormal");
    let cls2 = wide("iDockCloseTestFallback");
    unsafe {
        let _ = RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(normal_wndproc),
            hInstance: hinst.into(),
            lpszClassName: PCWSTR(cls1.as_ptr()),
            ..Default::default()
        });
        let _ = RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(ignore_sys_close_proc),
            hInstance: hinst.into(),
            lpszClassName: PCWSTR(cls2.as_ptr()),
            ..Default::default()
        });
    }

    let spawn_win = |cls: &[u16], disabled: bool| -> HWND {
        let style = WS_POPUP.0 | if disabled { WS_DISABLED.0 } else { 0 };
        unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0),
                PCWSTR(cls.as_ptr()),
                PCWSTR::null(),
                WINDOW_STYLE(style),
                -2000,
                -2000,
                120,
                80,
                None,
                None,
                Some(hinst.into()),
                None,
            )
            .unwrap()
        }
    };

    let pump_while = |win_ref: WindowRef| -> CloseOutcome {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(close_window_blocking(&win_ref));
        });
        let mut msg = windows::Win32::UI::WindowsAndMessaging::MSG::default();
        loop {
            if let Ok(out) = rx.try_recv() {
                return out;
            }
            unsafe {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    };

    // Case 1: Stale Born+1
    let w_stale = spawn_win(&cls1, false);
    let mut r_stale = idock_win32::windows_api::window_identity(w_stale.0 as isize).unwrap();
    r_stale.born += 1;
    let out_stale = pump_while(r_stale);
    unsafe { let _ = DestroyWindow(w_stale); }

    // Case 2: Disabled (modal) -> NeedsAttention
    let w_modal = spawn_win(&cls1, true);
    let r_modal = idock_win32::windows_api::window_identity(w_modal.0 as isize).unwrap();
    let out_modal = pump_while(r_modal);
    unsafe { let _ = DestroyWindow(w_modal); }

    // Case 3: SC_CLOSE ignored -> WM_CLOSE fallback -> Closed
    let w_fb = spawn_win(&cls2, false);
    let r_fb = idock_win32::windows_api::window_identity(w_fb.0 as isize).unwrap();
    let out_fb = pump_while(r_fb);

    let game = spawn_win(&cls1, false);
    unsafe {
        let _ = ShowWindow(game, windows::Win32::UI::WindowsAndMessaging::SW_SHOWMINNOACTIVE);
    }
    let minimized = idock_win32::windows_api::window_identity(game.0 as isize).unwrap();
    assert!(minimized.minimized);
    let out_game = pump_while(minimized);
    if out_game != CloseOutcome::Closed {
        unsafe { let _ = DestroyWindow(game); }
    }

    println!(
        "window-actions: stale={out_stale:?} modal={out_modal:?} wm_close_fallback={out_fb:?} minimized_sys_close={out_game:?}"
    );
    out_stale == CloseOutcome::Stale
        && out_modal == CloseOutcome::NeedsAttention
        && out_fb == CloseOutcome::Closed
        && out_game == CloseOutcome::Closed
}

mod stage_live;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(|s| s.as_str()) {
        Some("--stage-live") => match stage_live::run(args.get(1).map(Path::new)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => { eprintln!("{e}"); ExitCode::FAILURE }
        },
        Some("--calendar-dump") => {
            dump_calendar_years(2020, 2035);
            ExitCode::SUCCESS
        }
        Some("--displays") => {
            let displays = Display::all();
            for (i, d) in displays.iter().enumerate() {
                println!(
                    "display[{i}] device={} primary={} scale={:.2} bounds=({},{},{},{}) work=({},{},{},{}) menu_h={}",
                    d.device, d.primary, d.scale,
                    d.bounds.left, d.bounds.top, d.bounds.right, d.bounds.bottom,
                    d.work.left, d.work.top, d.work.right, d.work.bottom,
                    d.menu_height()
                );
            }
            let trays = ExplorerTrays.visible();
            println!("explorer_trays={}", trays.len());
            for t in trays {
                println!("  tray hwnd=0x{:X} pid={} primary={}", t.handle, t.process, t.primary);
            }
            ExitCode::SUCCESS
        }
        Some("--update-key") => match UpdatePackage::embedded_key() {
            Ok(key) => {
                println!(
                    "embedded P-256 SPKI valid (point len = {})",
                    key.to_encoded_point(false).as_bytes().len()
                );
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("key error: {e}");
                ExitCode::FAILURE
            }
        },
        Some("--rays") => {
            if run_rays_bench() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Some("--render-refraction") => {
            let out = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../.artifacts/rust-render/refraction.png"));
            match render_refraction_preview(out) {
                Ok(()) => {
                    println!("rendered {}", out.display());
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("render failed: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        Some("--render-materials") => {
            let out = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../.artifacts/rust-render/materials.png"));
            match render_materials_comparison(out) {
                Ok(()) => {
                    println!("rendered {}", out.display());
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("render materials failed: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        Some("--render-scene") => {
            let dir = args.get(1).map(Path::new).unwrap_or_else(|| Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../.artifacts/rust-render")));
            match render_ui_scenes(dir) {
                Ok(()) => {
                    println!("rendered panels-scene.png and gallery-preview.png in {}", dir.display());
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("render scene failed: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        Some("--panel-lab") => {
            let low_mem = args.iter().any(|a| a == "--low-memory");
            if run_panel_lab(low_mem, if args.iter().any(|a| a == "--stress") { 100 } else { 12 }) {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Some("--window-actions") => {
            if run_window_actions_check() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Some("--tray-check") => {
            let items = idock_win32::tray::read_explorer_tray_items();
            let with_icons = items.iter().filter(|i| i.icon.is_some()).count();
            let needs_ov = idock_win32::tray::needs_explorer_overflow();
            println!(
                "explorer-tray: total={} with_icons={} needs_overflow={}",
                items.len(),
                with_icons,
                needs_ov
            );
            for (idx, it) in items.iter().enumerate() {
                println!(
                    "  [{idx:02}] icon={} name={:?} exe={:?}",
                    it.icon.is_some(),
                    it.name,
                    it.exe_path
                );
            }
            ExitCode::SUCCESS
        }
        Some("--login-startup") => {
            let ls = LoginStartup::for_user();
            let st = ls.read();
            println!(
                "login-startup: enabled={} editable={} help={:?}",
                st.enabled, st.editable, st.help
            );
            ExitCode::SUCCESS
        }
        Some("--verify-update") if args.len() == 4 => {
            let version = &args[1];
            let notes = match std::fs::read_to_string(&args[2]) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("failed reading notes: {e}");
                    return ExitCode::FAILURE;
                }
            };
            let pkg = match UpdatePackage::parse(&notes, version) {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("metadata/signature verification failed: {e}");
                    return ExitCode::FAILURE;
                }
            };
            let file = match std::fs::File::open(&args[3]) {
                Ok(f) => f,
                Err(e) => {
                    eprintln!("failed opening installer: {e}");
                    return ExitCode::FAILURE;
                }
            };
            let len = file.metadata().map(|m| m.len()).unwrap_or(0);
            if let Err(e) = pkg.verify_reader(file, len) {
                eprintln!("file verification failed: {e}");
                return ExitCode::FAILURE;
            }
            println!("verified {} ({} bytes)", pkg.version, pkg.size);
            ExitCode::SUCCESS
        }
        _ => {
            println!("idock-checks modes: --stage-live [output-directory] | --calendar-dump | --displays | --update-key | --rays | --render-refraction | --verify-update <ver> <notes> <exe>");
            ExitCode::SUCCESS
        }
    }
}
