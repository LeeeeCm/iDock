use idock_core::preferences::Finish;
use idock_glass::palette::{
    self, BLACK_BORDER, FROST_BORDER, FROST_TINT, GLINT_CENTER, GLINT_EDGE, INK_GRADIENT,
    MILK_GRADIENT, Rgba, SHADOW_RINGS,
};
use idock_glass::rim::{GlassRim, RIM_LIP_STOPS, RIM_STEPS};
use std::cell::RefCell;
use std::collections::HashMap;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW,
    D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_FILL_MODE_ALTERNATE, D2D1_GRADIENT_STOP,
    D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_F, D2D_SIZE_U,
};
use windows_numerics::Matrix3x2;
use windows::Win32::Graphics::Direct2D::{
    D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_SMALL, D2D1_BITMAP_BRUSH_PROPERTIES,
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES, D2D1_BRUSH_PROPERTIES,
    D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2, D2D1_LAYER_PARAMETERS1,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES,
    D2D1_ROUNDED_RECT, D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
    ID2D1Bitmap, ID2D1Factory1, ID2D1GeometrySink, ID2D1PathGeometry, ID2D1RenderTarget,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows_core::Result;

use crate::device::{d2d_color, pt};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct ShadowCacheKey {
    l: i32,
    t: i32,
    r: i32,
    b: i32,
    rad: i32,
    shadow: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct RimCacheKey {
    l: i32,
    t: i32,
    r: i32,
    b: i32,
    rad: i32,
}

thread_local! {
    /// Device-independent `ID2D1PathGeometry` caches (bounded at 16 entries) so 120fps hover
    /// animations NEVER re-tessellate 24 EvenOdd rounded shadow rings or rim arcs on CPU.
    /// Cleared deterministically in `GraphicsDevice::drop` before `ID2D1Factory1` teardown!
    static SHADOW_CACHE: RefCell<HashMap<ShadowCacheKey, Vec<ID2D1PathGeometry>>> = RefCell::new(HashMap::new());
    static RIM_CACHE: RefCell<HashMap<RimCacheKey, (ID2D1PathGeometry, ID2D1PathGeometry)>> = RefCell::new(HashMap::new());
}

/// Releases all cached `ID2D1PathGeometry` COM objects while the owning `ID2D1Factory1` is still alive.
pub fn clear_geometry_caches() {
    SHADOW_CACHE.with(|c| c.borrow_mut().clear());
    RIM_CACHE.with(|c| c.borrow_mut().clear());
}

#[inline]
fn q4(v: f32) -> i32 {
    (v * 4.0).round() as i32
}

#[derive(Debug, Clone, Copy)]
pub struct GlassDrawParams<'a> {
    pub bounds: D2D_RECT_F,
    pub corner_radius: f32,
    pub shadow_radius: f32,
    pub finish: Finish,
    pub dense: bool,
    pub panel: bool,
    pub flat: bool,
    pub light_panel: bool,
    pub high_contrast: bool,
    pub live_bitmap: Option<&'a ID2D1Bitmap>,
    pub rim: Option<&'a GlassRim>,
    /// Pointer glint `(normalized_x, opacity)` when hovering a Liquid surface.
    pub glint: Option<(f32, f32)>,
}

/// Uploads premultiplied BGRA `u32` lens output into a D2D bitmap for direct drawing.
pub fn upload_glass_bitmap(
    rt: &ID2D1RenderTarget,
    width: u32,
    height: u32,
    pixels: &[u32],
) -> Result<ID2D1Bitmap> {
    let props = D2D1_BITMAP_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
    };
    let size = D2D_SIZE_U { width, height };
    let pitch = width * 4;
    unsafe {
        rt.CreateBitmap(size, Some(pixels.as_ptr().cast()), pitch, &props)
    }
}

/// Paints a complete `GlassPanel` silhouette with exact parity to `GlassPanel.cs`,
/// `GlassPanel.Shadow.cs`, and `GlassPanel.Rim.cs`.
pub fn draw_glass_panel(
    factory: &ID2D1Factory1,
    rt: &ID2D1RenderTarget,
    p: &GlassDrawParams<'_>,
) -> Result<()> {
    let w = p.bounds.right - p.bounds.left;
    let h = p.bounds.bottom - p.bounds.top;
    if w < 3.0 || h < 3.0 {
        return Ok(());
    }
    let bounds = D2D_RECT_F {
        left: p.bounds.left + 0.75,
        top: p.bounds.top + 0.75,
        right: p.bounds.right - 0.75,
        bottom: p.bounds.bottom - 0.75,
    };
    let bw = bounds.right - bounds.left;
    let bh = bounds.bottom - bounds.top;
    let r = p.corner_radius.clamp(0.0, bw.min(bh) * 0.5);
    let rrect = D2D1_ROUNDED_RECT {
        rect: bounds,
        radiusX: r,
        radiusY: r,
    };

    // 1. 12-ring EvenOdd outer shadow (matching `GlassPanel.Shadow.cs`).
    if p.shadow_radius > 0.0 && (p.finish != Finish::Clear || p.panel) && !p.high_contrast {
        draw_shadow_rings(factory, rt, bounds, r, p.shadow_radius)?;
    }

    // 2. Backdrop fill or live refracted/blurred bitmap clipped to rounded silhouette.
    // Use a zero-allocation `ID2D1BitmapBrush` directly on `FillRoundedRectangle` instead of
    // allocating an offscreen `CreateLayer`/`PushLayer` surface every frame!
    if let Some(bmp) = p.live_bitmap
        && !p.high_contrast
        && matches!(p.finish, Finish::Liquid | Finish::Frost)
    {
        let bmp_sz = unsafe { bmp.GetSize() };
        let sx = if bmp_sz.width > 0.0 { bw / bmp_sz.width } else { 1.0 };
        let sy = if bmp_sz.height > 0.0 { bh / bmp_sz.height } else { 1.0 };
        let bmp_props = D2D1_BITMAP_BRUSH_PROPERTIES {
            extendModeX: D2D1_EXTEND_MODE_CLAMP,
            extendModeY: D2D1_EXTEND_MODE_CLAMP,
            interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
        };
        let brush_props = D2D1_BRUSH_PROPERTIES {
            opacity: 1.0,
            transform: Matrix3x2 {
                M11: sx,
                M12: 0.0,
                M21: 0.0,
                M22: sy,
                M31: bounds.left,
                M32: bounds.top,
            },
        };
        let bmp_brush = unsafe { rt.CreateBitmapBrush(Some(bmp), Some(&bmp_props), Some(&brush_props))? };
        unsafe {
            rt.FillRoundedRectangle(&rrect, &bmp_brush);
        }
        if p.finish == Finish::Frost {
            let tint = unsafe { rt.CreateSolidColorBrush(&d2d_color(FROST_TINT), None)? };
            unsafe {
                rt.FillRoundedRectangle(&rrect, &tint);
            }
        }
    } else {
        let fill = if p.high_contrast {
            Rgba::BLACK
        } else {
            palette::material_fill(p.finish, p.dense, p.panel, p.light_panel)
        };
        if fill.a > 0 {
            let brush = unsafe { rt.CreateSolidColorBrush(&d2d_color(fill), None)? };
            unsafe {
                rt.FillRoundedRectangle(&rrect, &brush);
            }
        }
    }

    // 3. High-contrast outline
    if p.high_contrast {
        let pen = unsafe { rt.CreateSolidColorBrush(&d2d_color(Rgba::WHITE), None)? };
        unsafe {
            rt.DrawRoundedRectangle(&rrect, &pen, 1.5, None);
        }
        return Ok(());
    }

    if p.finish == Finish::Clear {
        return Ok(());
    }

    // 4. Liquid glass glint + 12-stop adaptive rim
    if p.finish == Finish::Liquid {
        if let Some((gx, opacity)) = p.glint
            && opacity > 0.005
        {
            draw_glint(rt, bounds, rrect, gx, opacity, p.panel)?;
        }
        if !p.panel && !p.flat
            && let Some(rim) = p.rim
        {
            draw_rim(factory, rt, bounds, r, rim)?;
        }
        return Ok(());
    }

    // 5. Frost / Black surface sheen gradient + perimeter hairline
    let border_color = if p.finish == Finish::Frost {
        FROST_BORDER
    } else {
        BLACK_BORDER
    };
    let border_brush = unsafe { rt.CreateSolidColorBrush(&d2d_color(border_color), None)? };
    if !p.flat {
        let (stops, end_pt) = if p.finish == Finish::Frost {
            (&MILK_GRADIENT, pt(bounds.left, bounds.bottom))
        } else {
            (&INK_GRADIENT, pt(bounds.left + bw * 0.12, bounds.bottom))
        };
        let d2d_stops: Vec<D2D1_GRADIENT_STOP> = stops
            .iter()
            .map(|&(pos, col)| D2D1_GRADIENT_STOP {
                position: pos,
                color: d2d_color(col),
            })
            .collect();
        let sheen = unsafe {
            let col = rt.CreateGradientStopCollection(&d2d_stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
            rt.CreateLinearGradientBrush(
                &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: pt(bounds.left, bounds.top),
                    endPoint: end_pt,
                },
                None,
                &col,
            )?
        };
        unsafe {
            rt.FillRoundedRectangle(&rrect, &sheen);
            rt.DrawRoundedRectangle(&rrect, &border_brush, 1.25, None);
        }
    } else {
        unsafe {
            rt.DrawLine(
                pt(p.bounds.left, p.bounds.bottom - 0.5),
                pt(p.bounds.right, p.bounds.bottom - 0.5),
                &border_brush,
                1.0,
                None,
            );
        }
    }

    Ok(())
}

fn draw_shadow_rings(
    factory: &ID2D1Factory1,
    rt: &ID2D1RenderTarget,
    bounds: D2D_RECT_F,
    r: f32,
    shadow_radius: f32,
) -> Result<()> {
    let key = ShadowCacheKey {
        l: q4(bounds.left),
        t: q4(bounds.top),
        r: q4(bounds.right),
        b: q4(bounds.bottom),
        rad: q4(r),
        shadow: q4(shadow_radius),
    };
    let rings: Vec<ID2D1PathGeometry> = SHADOW_CACHE.with(|cell| -> Result<Vec<ID2D1PathGeometry>> {
        let mut map = cell.borrow_mut();
        if let Some(existing) = map.get(&key) {
            return Ok(existing.clone());
        }
        if map.len() >= 16 {
            map.clear();
        }
        let count = SHADOW_RINGS.len() as f32;
        let mut built = Vec::with_capacity(SHADOW_RINGS.len());
        for i in 0..SHADOW_RINGS.len() {
            let spread = (i as f32 + 0.5) * shadow_radius / count;
            let outer = D2D_RECT_F {
                left: bounds.left - spread + spread * 0.12,
                top: bounds.top - spread + spread * 0.36,
                right: bounds.right + spread + spread * 0.12,
                bottom: bounds.bottom + spread + spread * 0.36,
            };
            let ring: ID2D1PathGeometry = unsafe { factory.CreatePathGeometry()?.into() };
            let sink = unsafe { ring.Open()? };
            unsafe {
                sink.SetFillMode(D2D1_FILL_MODE_ALTERNATE);
                add_rounded_contour(&sink, bounds, r);
                add_rounded_contour(&sink, outer, r + spread);
                sink.Close()?;
            }
            built.push(ring);
        }
        map.insert(key, built.clone());
        Ok(built)
    })?;

    let brush = unsafe { rt.CreateSolidColorBrush(&d2d_color(SHADOW_RINGS[0]), None)? };
    for (ring, &col) in rings.iter().zip(SHADOW_RINGS.iter()) {
        unsafe {
            brush.SetColor(&d2d_color(col));
            rt.FillGeometry(ring, &brush, None);
        }
    }
    Ok(())
}

unsafe fn add_rounded_contour(sink: &ID2D1GeometrySink, box_r: D2D_RECT_F, radius: f32) {
    let l = box_r.left;
    let t = box_r.top;
    let r = box_r.right;
    let b = box_r.bottom;
    let rad = radius.clamp(0.0, ((r - l) * 0.5).min((b - t) * 0.5));
    let arc_sz = D2D_SIZE_F {
        width: rad,
        height: rad,
    };
    unsafe {
        sink.BeginFigure(pt(l + rad, t), D2D1_FIGURE_BEGIN_FILLED);
        sink.AddLine(pt(r - rad, t));
        if rad > 0.0 {
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: pt(r, t + rad),
                size: arc_sz,
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
        }
        sink.AddLine(pt(r, b - rad));
        if rad > 0.0 {
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: pt(r - rad, b),
                size: arc_sz,
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
        }
        sink.AddLine(pt(l + rad, b));
        if rad > 0.0 {
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: pt(l, b - rad),
                size: arc_sz,
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
        }
        sink.AddLine(pt(l, t + rad));
        if rad > 0.0 {
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: pt(l + rad, t),
                size: arc_sz,
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
        }
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
    }
}

fn draw_glint(
    rt: &ID2D1RenderTarget,
    bounds: D2D_RECT_F,
    rrect: D2D1_ROUNDED_RECT,
    norm_x: f32,
    opacity: f32,
    panel: bool,
) -> Result<()> {
    let bw = bounds.right - bounds.left;
    let bh = bounds.bottom - bounds.top;
    let cx = bounds.left + bw * norm_x.clamp(0.0, 1.0);
    let cy = bounds.top + bh * 0.03;
    let rx = (104.0f32).min(bw * 0.94);
    let ry = bh * if panel { 0.21 } else { 0.88 };
    let mut c0 = GLINT_CENTER;
    c0.a = ((c0.a as f32) * opacity).round().clamp(0.0, 255.0) as u8;
    let stops = [
        D2D1_GRADIENT_STOP {
            position: 0.0,
            color: d2d_color(c0),
        },
        D2D1_GRADIENT_STOP {
            position: 1.0,
            color: d2d_color(GLINT_EDGE),
        },
    ];
    unsafe {
        let col = rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
        let brush = rt.CreateRadialGradientBrush(
            &D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                center: pt(cx, cy),
                gradientOriginOffset: pt(0.0, 0.0),
                radiusX: rx,
                radiusY: ry,
            },
            None,
            &col,
        )?;
        rt.FillRoundedRectangle(&rrect, &brush);
    }
    Ok(())
}

fn draw_rim(
    factory: &ID2D1Factory1,
    rt: &ID2D1RenderTarget,
    bounds: D2D_RECT_F,
    r: f32,
    rim: &GlassRim,
) -> Result<()> {
    let crown_stops: Vec<D2D1_GRADIENT_STOP> = (0..=RIM_STEPS)
        .map(|i| D2D1_GRADIENT_STOP {
            position: i as f32 / RIM_STEPS as f32,
            color: d2d_color(rim.crown[i]),
        })
        .collect();
    let under_stops: Vec<D2D1_GRADIENT_STOP> = (0..=RIM_STEPS)
        .map(|i| D2D1_GRADIENT_STOP {
            position: i as f32 / RIM_STEPS as f32,
            color: d2d_color(rim.underside[i]),
        })
        .collect();

    let mid_y = (bounds.top + bounds.bottom) * 0.5;
    let linear_props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
        startPoint: pt(bounds.left, mid_y),
        endPoint: pt(bounds.right, mid_y),
    };

    let rim_key = RimCacheKey {
        l: q4(bounds.left),
        t: q4(bounds.top),
        r: q4(bounds.right),
        b: q4(bounds.bottom),
        rad: q4(r),
    };
    let (upper, lower) = RIM_CACHE.with(|cell| -> Result<(ID2D1PathGeometry, ID2D1PathGeometry)> {
        let mut map = cell.borrow_mut();
        if let Some(pair) = map.get(&rim_key) {
            return Ok(pair.clone());
        }
        if map.len() >= 16 {
            map.clear();
        }
        let u = build_half_rim(factory, bounds, r, true)?;
        let l = build_half_rim(factory, bounds, r, false)?;
        map.insert(rim_key, (u.clone(), l.clone()));
        Ok((u, l))
    })?;

    unsafe {
        let c_col = rt.CreateGradientStopCollection(&crown_stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
        let c_brush = rt.CreateLinearGradientBrush(&linear_props, None, &c_col)?;
        rt.DrawGeometry(&upper, &c_brush, 0.94, None);

        let u_col = rt.CreateGradientStopCollection(&under_stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
        let u_brush = rt.CreateLinearGradientBrush(&linear_props, None, &u_col)?;
        rt.DrawGeometry(&lower, &u_brush, 0.90, None);
    }

    let bw = bounds.right - bounds.left;
    let bh = bounds.bottom - bounds.top;
    if bw > 4.0 && bh > 4.0 {
        let inner = D2D_RECT_F {
            left: bounds.left + 0.79,
            top: bounds.top + 0.79,
            right: bounds.right - 0.79,
            bottom: bounds.bottom - 0.79,
        };
        let ir = (r - 0.79).max(0.0);
        let lip_stops: Vec<D2D1_GRADIENT_STOP> = RIM_LIP_STOPS
            .iter()
            .map(|&(pos, col)| D2D1_GRADIENT_STOP {
                position: pos,
                color: d2d_color(col),
            })
            .collect();
        unsafe {
            let l_col = rt.CreateGradientStopCollection(&lip_stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
            let l_brush = rt.CreateLinearGradientBrush(
                &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: pt(inner.left, inner.top),
                    endPoint: pt(inner.left + (inner.right - inner.left) * 0.97, inner.bottom),
                },
                None,
                &l_col,
            )?;
            rt.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: inner,
                    radiusX: ir,
                    radiusY: ir,
                },
                &l_brush,
                0.72,
                None,
            );
        }
    }
    Ok(())
}

fn build_half_rim(
    factory: &ID2D1Factory1,
    b: D2D_RECT_F,
    r: f32,
    above: bool,
) -> Result<ID2D1PathGeometry> {
    let geo = unsafe { factory.CreatePathGeometry()? };
    let sink = unsafe { geo.Open()? };
    let y = if above { b.top } else { b.bottom };
    let tangent = y + if above { r } else { -r };
    let mid = (b.top + b.bottom) * 0.5;
    let dir = if above {
        D2D1_SWEEP_DIRECTION_CLOCKWISE
    } else {
        D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE
    };
    let arc_sz = D2D_SIZE_F { width: r, height: r };
    unsafe {
        sink.BeginFigure(pt(b.left, mid), D2D1_FIGURE_BEGIN_HOLLOW);
        sink.AddLine(pt(b.left, tangent));
        if r > 0.0 {
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: pt(b.left + r, y),
                size: arc_sz,
                rotationAngle: 0.0,
                sweepDirection: dir,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
        }
        sink.AddLine(pt(b.right - r, y));
        if r > 0.0 {
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: pt(b.right, tangent),
                size: arc_sz,
                rotationAngle: 0.0,
                sweepDirection: dir,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
        }
        sink.AddLine(pt(b.right, mid));
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
        sink.Close()?;
    }
    Ok(geo.into())
}

#[allow(dead_code)]
const _ENSURE_LAYER_IMPORT: Option<D2D1_LAYER_PARAMETERS1> = None;
