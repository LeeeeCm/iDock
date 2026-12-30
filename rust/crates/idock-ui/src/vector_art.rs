use idock_core::layout::Activity;
use idock_glass::palette::Rgba;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D1_GRADIENT_STOP, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_CAP_STYLE_ROUND, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_LINE_JOIN_ROUND, D2D1_ROUNDED_RECT,
    D2D1_STROKE_STYLE_PROPERTIES1, ID2D1Factory1, ID2D1RenderTarget, ID2D1StrokeStyle,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
};
use windows_core::Result;
use windows_numerics::Matrix3x2;

use crate::device::{FontFace, FontWeight, GraphicsDevice, d2d_color, pt};

fn linear_brush(
    rt: &ID2D1RenderTarget,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    stops: &[(f32, u32)],
) -> Result<windows::Win32::Graphics::Direct2D::ID2D1LinearGradientBrush> {
    let d2d_stops: Vec<D2D1_GRADIENT_STOP> = stops
        .iter()
        .map(|&(pos, argb)| D2D1_GRADIENT_STOP {
            position: pos,
            color: d2d_color(Rgba::from_argb(argb)),
        })
        .collect();
    unsafe {
        let col = rt.CreateGradientStopCollection(&d2d_stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
        rt.CreateLinearGradientBrush(
            &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: pt(x0, y0),
                endPoint: pt(x1, y1),
            },
            None,
            &col,
        )
    }
}

/// Helper to execute drawing inside a scaled coordinate space `(0..coord_w, 0..coord_h)` mapped to `dst`.
fn with_scaled<F>(rt: &ID2D1RenderTarget, dst: D2D_RECT_F, coord_w: f32, coord_h: f32, f: F) -> Result<()>
where
    F: FnOnce(&ID2D1RenderTarget) -> Result<()>,
{
    let mut prev = Matrix3x2::identity();
    unsafe { rt.GetTransform(&mut prev) };
    let sx = (dst.right - dst.left) / coord_w;
    let sy = (dst.bottom - dst.top) / coord_h;
    let local = Matrix3x2 {
        M11: sx,
        M12: 0.0,
        M21: 0.0,
        M22: sy,
        M31: dst.left,
        M32: dst.top,
    };
    let combined = mul_m3x2(local, prev);
    unsafe { rt.SetTransform(&combined) };
    let res = f(rt);
    unsafe { rt.SetTransform(&prev) };
    res
}

pub fn mul_m3x2(a: Matrix3x2, b: Matrix3x2) -> Matrix3x2 {
    Matrix3x2 {
        M11: a.M11 * b.M11 + a.M12 * b.M21,
        M12: a.M11 * b.M12 + a.M12 * b.M22,
        M21: a.M21 * b.M11 + a.M22 * b.M21,
        M22: a.M21 * b.M12 + a.M22 * b.M22,
        M31: a.M31 * b.M11 + a.M32 * b.M21 + b.M31,
        M32: a.M31 * b.M12 + a.M32 * b.M22 + b.M32,
    }
}

/// Windows 11 4-pane blue gradient logo (`DockWindow.xaml` Start button).
pub fn draw_windows_logo(rt: &ID2D1RenderTarget, dst: D2D_RECT_F) -> Result<()> {
    let inset = (dst.right - dst.left) * 0.083;
    let inner = D2D_RECT_F {
        left: dst.left + inset,
        top: dst.top + inset,
        right: dst.right - inset,
        bottom: dst.bottom - inset,
    };
    with_scaled(rt, inner, 35.0, 35.0, |rt| {
        let brush = linear_brush(
            rt,
            5.25,
            0.0,
            28.0,
            35.0,
            &[(0.0, 0xFF44_CBFF), (0.53, 0xFF12_92FF), (1.0, 0xFF12_73F9)],
        )?;
        unsafe {
            rt.FillRectangle(&D2D_RECT_F { left: 0.0, top: 0.0, right: 16.0, bottom: 16.0 }, &brush);
            rt.FillRectangle(&D2D_RECT_F { left: 19.0, top: 0.0, right: 35.0, bottom: 16.0 }, &brush);
            rt.FillRectangle(&D2D_RECT_F { left: 0.0, top: 19.0, right: 16.0, bottom: 35.0 }, &brush);
            rt.FillRectangle(&D2D_RECT_F { left: 19.0, top: 19.0, right: 35.0, bottom: 35.0 }, &brush);
        }
        Ok(())
    })
}

/// 3x3 chamfered Launchpad grid matching `LaunchpadGlyph.cs` (36x36, 10x10 tiles, step 13, cut 1.3).
pub fn draw_launchpad_glyph(
    factory: &ID2D1Factory1,
    rt: &ID2D1RenderTarget,
    dst: D2D_RECT_F,
    ink: Rgba,
) -> Result<()> {
    let inset = (dst.right - dst.left) * 0.125;
    let inner = D2D_RECT_F {
        left: dst.left + inset,
        top: dst.top + inset,
        right: dst.right - inset,
        bottom: dst.bottom - inset,
    };
    with_scaled(rt, inner, 36.0, 36.0, |rt| {
        let brush = unsafe { rt.CreateSolidColorBrush(&d2d_color(ink), None)? };
        for row in 0..3 {
            for col in 0..3 {
                let x = (col * 13) as f32;
                let y = (row * 13) as f32;
                let c = 1.3f32;
                let geo = unsafe { factory.CreatePathGeometry()? };
                let sink = unsafe { geo.Open()? };
                unsafe {
                    sink.BeginFigure(pt(x + c, y), D2D1_FIGURE_BEGIN_FILLED);
                    sink.AddLine(pt(x + 10.0 - c, y));
                    sink.AddLine(pt(x + 10.0, y + c));
                    sink.AddLine(pt(x + 10.0, y + 10.0 - c));
                    sink.AddLine(pt(x + 10.0 - c, y + 10.0));
                    sink.AddLine(pt(x + c, y + 10.0));
                    sink.AddLine(pt(x, y + 10.0 - c));
                    sink.AddLine(pt(x, y + c));
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    sink.Close()?;
                    rt.FillGeometry(&geo, &brush, None);
                }
            }
        }
        Ok(())
    })
}

/// Golden layered folder matching `DockArt.xaml` `FilesArt` (exact Bezier tab contour, 48x48).
pub fn draw_files_art(factory: &ID2D1Factory1, rt: &ID2D1RenderTarget, dst: D2D_RECT_F) -> Result<()> {
    with_scaled(rt, dst, 48.0, 48.0, |rt| {
        let back = linear_brush(
            rt,
            1.0,
            7.0,
            10.2,
            42.0,
            &[(0.0, 0xFFFF_DF6B), (0.55, 0xFFFF_9815), (1.0, 0xFFDF_7410)],
        )?;
        let front = linear_brush(
            rt,
            0.0,
            20.0,
            0.0,
            42.0,
            &[(0.0, 0xFFFF_E382), (1.0, 0xFFFF_B526)],
        )?;
        // Exact contour: M1,13 Q1,7 7,7 H18 Q20,7 22,9 L25,12 H41 Q47,12 47,18 V36 Q47,42 41,42 H7 Q1,42 1,36 Z
        let body_geo = unsafe { factory.CreatePathGeometry()? };
        let sink = unsafe { body_geo.Open()? };
        unsafe {
            use windows::Win32::Graphics::Direct2D::D2D1_QUADRATIC_BEZIER_SEGMENT;
            sink.BeginFigure(pt(1.0, 13.0), D2D1_FIGURE_BEGIN_FILLED);
            sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT { point1: pt(1.0, 7.0), point2: pt(7.0, 7.0) });
            sink.AddLine(pt(18.0, 7.0));
            sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT { point1: pt(20.0, 7.0), point2: pt(22.0, 9.0) });
            sink.AddLine(pt(25.0, 12.0));
            sink.AddLine(pt(41.0, 12.0));
            sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT { point1: pt(47.0, 12.0), point2: pt(47.0, 18.0) });
            sink.AddLine(pt(47.0, 36.0));
            sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT { point1: pt(47.0, 42.0), point2: pt(41.0, 42.0) });
            sink.AddLine(pt(7.0, 42.0));
            sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT { point1: pt(1.0, 42.0), point2: pt(1.0, 36.0) });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            rt.FillGeometry(&body_geo, &back, None);

            // Paper sheets
            let sheet1 = rt.CreateSolidColorBrush(&d2d_color(Rgba::from_argb(0xFFFF_F7DC)), None)?;
            rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F { left: 5.0, top: 15.0, right: 43.0, bottom: 34.0 },
                    radiusX: 3.0,
                    radiusY: 3.0,
                },
                &sheet1,
            );
            let sheet2 = rt.CreateSolidColorBrush(&d2d_color(Rgba::WHITE), None)?;
            rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F { left: 3.0, top: 18.0, right: 45.0, bottom: 37.0 },
                    radiusX: 2.0,
                    radiusY: 2.0,
                },
                &sheet2,
            );
            // Front golden flap with exact curved taper:
            // M.6,23 Q.4,20 4,20 H44 Q47.6,20 47.4,23 L46,37 Q45.6,42 40,42 H8 Q2.4,42 2,37 Z
            let flap_geo = factory.CreatePathGeometry()?;
            let fs = flap_geo.Open()?;
            fs.BeginFigure(pt(0.6, 23.0), D2D1_FIGURE_BEGIN_FILLED);
            fs.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT { point1: pt(0.4, 20.0), point2: pt(4.0, 20.0) });
            fs.AddLine(pt(44.0, 20.0));
            fs.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT { point1: pt(47.6, 20.0), point2: pt(47.4, 23.0) });
            fs.AddLine(pt(46.0, 37.0));
            fs.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT { point1: pt(45.6, 42.0), point2: pt(40.0, 42.0) });
            fs.AddLine(pt(8.0, 42.0));
            fs.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT { point1: pt(2.4, 42.0), point2: pt(2.0, 37.0) });
            fs.EndFigure(D2D1_FIGURE_END_CLOSED);
            fs.Close()?;
            rt.FillGeometry(&flap_geo, &front, None);
            let stroke = rt.CreateSolidColorBrush(&d2d_color(Rgba::from_argb(0xA6FF_DC78)), None)?;
            rt.DrawGeometry(&flap_geo, &stroke, 0.7, None);
            let hi = rt.CreateSolidColorBrush(&d2d_color(Rgba::from_argb(0xCAFF_FFFF)), None)?;
            rt.DrawLine(pt(4.0, 20.5), pt(44.0, 20.5), &hi, 1.0, None);
        }
        Ok(())
    })
}

/// Compact 18x15 Control Center toggle glyph matching `MenuBar.xaml`.
pub fn draw_menubar_cc_icon(
    rt: &ID2D1RenderTarget,
    dst: D2D_RECT_F,
    ink: Rgba,
    cutout: Rgba,
) -> Result<()> {
    with_scaled(rt, dst, 18.0, 15.0, |rt| {
        unsafe {
            let ink_b = rt.CreateSolidColorBrush(&d2d_color(ink), None)?;
            let cut_b = rt.CreateSolidColorBrush(&d2d_color(cutout), None)?;
            rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F { left: 0.0, top: 1.0, right: 17.0, bottom: 6.0 },
                    radiusX: 2.5,
                    radiusY: 2.5,
                },
                &ink_b,
            );
            rt.FillEllipse(
                &D2D1_ELLIPSE { point: pt(3.5, 3.5), radiusX: 1.5, radiusY: 1.5 },
                &cut_b,
            );
            rt.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F { left: 0.5, top: 9.0, right: 16.5, bottom: 14.0 },
                    radiusX: 2.5,
                    radiusY: 2.5,
                },
                &ink_b,
                1.3,
                None,
            );
            rt.FillEllipse(
                &D2D1_ELLIPSE { point: pt(12.5, 11.5), radiusX: 1.5, radiusY: 1.5 },
                &ink_b,
            );
        }
        Ok(())
    })
}

/// Control Center dual-toggle icon (`DockWindow.xaml` & `MenuBar.xaml`).
pub fn draw_control_center_icon(
    rt: &ID2D1RenderTarget,
    dst: D2D_RECT_F,
    ink: Rgba,
    cutout: Rgba,
) -> Result<()> {
    with_scaled(rt, dst, 48.0, 48.0, |rt| {
        unsafe {
            let ink_b = rt.CreateSolidColorBrush(&d2d_color(ink), None)?;
            let cut_b = rt.CreateSolidColorBrush(&d2d_color(cutout), None)?;
            rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F { left: 8.0, top: 11.0, right: 40.0, bottom: 21.0 },
                    radiusX: 5.0,
                    radiusY: 5.0,
                },
                &ink_b,
            );
            rt.FillEllipse(
                &D2D1_ELLIPSE {
                    point: pt(14.0, 16.0),
                    radiusX: 3.0,
                    radiusY: 3.0,
                },
                &cut_b,
            );
            rt.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F { left: 9.0, top: 28.0, right: 39.0, bottom: 37.0 },
                    radiusX: 4.5,
                    radiusY: 4.5,
                },
                &ink_b,
                2.2,
                None,
            );
            rt.FillEllipse(
                &D2D1_ELLIPSE {
                    point: pt(31.5, 32.5),
                    radiusX: 2.5,
                    radiusY: 2.5,
                },
                &ink_b,
            );
        }
        Ok(())
    })
}

/// Horizontal lowercase "i" brand mark (`DockArt.xaml` `IDockMark`, 37x11).
pub fn draw_idock_mark(rt: &ID2D1RenderTarget, dst: D2D_RECT_F, ink: Rgba) -> Result<()> {
    with_scaled(rt, dst, 37.0, 11.0, |rt| {
        unsafe {
            let brush = rt.CreateSolidColorBrush(&d2d_color(ink), None)?;
            rt.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F { left: 1.0, top: 1.0, right: 24.0, bottom: 10.0 },
                    radiusX: 3.0,
                    radiusY: 3.0,
                },
                &brush,
                1.85,
                None,
            );
            rt.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F { left: 28.0, top: 1.0, right: 36.0, bottom: 10.0 },
                    radiusX: 2.0,
                    radiusY: 2.0,
                },
                &brush,
                1.85,
                None,
            );
        }
        Ok(())
    })
}

/// Search magnifying glass (`DockWindow.xaml` `SystemSearch`).
pub fn draw_search_icon(factory: &ID2D1Factory1, rt: &ID2D1RenderTarget, dst: D2D_RECT_F, ink: Rgba) -> Result<()> {
    let inset = (dst.right - dst.left) * 0.125;
    let inner = D2D_RECT_F {
        left: dst.left + inset,
        top: dst.top + inset,
        right: dst.right - inset,
        bottom: dst.bottom - inset,
    };
    with_scaled(rt, inner, 34.0, 34.0, |rt| {
        unsafe {
            let brush = rt.CreateSolidColorBrush(&d2d_color(ink), None)?;
            let style: ID2D1StrokeStyle = factory.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES1 {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    ..Default::default()
                },
                None,
            )?.into();
            rt.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: pt(14.0, 14.0),
                    radiusX: 11.5,
                    radiusY: 11.5,
                },
                &brush,
                3.0,
                None,
            );
            rt.DrawLine(pt(23.0, 23.0), pt(32.0, 32.0), &brush, 3.0, &style);
        }
        Ok(())
    })
}

/// Task view overlapping windows (`DockWindow.xaml` `TaskView`).
pub fn draw_task_view_icon(rt: &ID2D1RenderTarget, dst: D2D_RECT_F, ink: Rgba) -> Result<()> {
    let inset = (dst.right - dst.left) * 0.125;
    let inner = D2D_RECT_F {
        left: dst.left + inset,
        top: dst.top + inset,
        right: dst.right - inset,
        bottom: dst.bottom - inset,
    };
    with_scaled(rt, inner, 36.0, 29.0, |rt| {
        unsafe {
            let brush = rt.CreateSolidColorBrush(&d2d_color(ink), None)?;
            rt.DrawRectangle(&D2D_RECT_F { left: 1.5, top: 1.5, right: 26.0, bottom: 20.0 }, &brush, 2.6, None);
            rt.DrawRectangle(&D2D_RECT_F { left: 9.0, top: 8.5, right: 34.0, bottom: 27.0 }, &brush, 2.6, None);
        }
        Ok(())
    })
}

/// Recycle bin icon (`DockWindow.xaml` `RecycleBin`).
pub fn draw_recycle_bin_icon(factory: &ID2D1Factory1, rt: &ID2D1RenderTarget, dst: D2D_RECT_F, ink: Rgba) -> Result<()> {
    let inset = (dst.right - dst.left) * 0.105;
    let inner = D2D_RECT_F {
        left: dst.left + inset,
        top: dst.top + inset,
        right: dst.right - inset,
        bottom: dst.bottom - inset,
    };
    with_scaled(rt, inner, 30.0, 34.0, |rt| {
        unsafe {
            let brush = rt.CreateSolidColorBrush(&d2d_color(ink), None)?;
            let style: ID2D1StrokeStyle = factory.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES1 {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    ..Default::default()
                },
                None,
            )?.into();
            rt.DrawLine(pt(1.0, 7.0), pt(29.0, 7.0), &brush, 2.5, &style);
            rt.DrawRectangle(&D2D_RECT_F { left: 10.0, top: 2.0, right: 20.0, bottom: 7.0 }, &brush, 2.5, &style);
            rt.DrawLine(pt(4.0, 7.0), pt(6.0, 32.0), &brush, 2.5, &style);
            rt.DrawLine(pt(6.0, 32.0), pt(24.0, 32.0), &brush, 2.5, &style);
            rt.DrawLine(pt(24.0, 32.0), pt(26.0, 7.0), &brush, 2.5, &style);
            rt.DrawLine(pt(11.0, 13.0), pt(12.0, 26.0), &brush, 2.5, &style);
            rt.DrawLine(pt(19.0, 13.0), pt(18.0, 26.0), &brush, 2.5, &style);
        }
        Ok(())
    })
}

/// Default blue gradient tile for apps without a shell icon (`DockArt.xaml` `DefaultArt`).
pub fn draw_default_art(dev: &GraphicsDevice, rt: &ID2D1RenderTarget, dst: D2D_RECT_F, name: &str) -> Result<()> {
    let w = dst.right - dst.left;
    let r = w * 0.25;
    let rrect = D2D1_ROUNDED_RECT {
        rect: dst,
        radiusX: r,
        radiusY: r,
    };
    let bg = linear_brush(
        rt,
        dst.left,
        dst.top,
        dst.left + w * 0.6,
        dst.bottom,
        &[(0.0, 0xFF79_A9E1), (1.0, 0xFF39_5B92)],
    )?;
    unsafe {
        rt.FillRoundedRectangle(&rrect, &bg);
        let border = rt.CreateSolidColorBrush(&d2d_color(Rgba::from_argb(0x6DFF_FFFF)), None)?;
        rt.DrawRoundedRectangle(&rrect, &border, 1.0, None);
    }
    let ch: String = if w < 26.0 && name.chars().next().is_some_and(|c| !c.is_ascii()) {
        name.chars().take(1).collect()
    } else {
        name.chars().take(2).collect()
    };
    if !ch.is_empty() {
        let fmt = dev.text_format(
            FontFace::Ui,
            if w < 26.0 { (w * 0.48).clamp(8.5, 13.0) } else { (w * 0.34).clamp(9.0, 20.0) },
            FontWeight::SemiBold,
            false,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        )?;
        let white = unsafe { rt.CreateSolidColorBrush(&d2d_color(Rgba::WHITE), None)? };
        let text_w: Vec<u16> = ch.encode_utf16().collect();
        unsafe {
            rt.DrawText(
                &text_w,
                &fmt,
                &dst,
                &white,
                windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_CLIP,
                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }
    Ok(())
}

/// Unread red pill & task progress bar matching `DockActivity.cs`.
pub fn draw_activity_overlay(
    dev: &GraphicsDevice,
    rt: &ID2D1RenderTarget,
    dst: D2D_RECT_F,
    activity: Activity,
) -> Result<()> {
    let size = (dst.right - dst.left).min(dst.bottom - dst.top);
    if size <= 0.0 || activity == Activity::default() {
        return Ok(());
    }
    if activity.unread > 0 {
        let h = (size * 0.36).clamp(13.0, 21.0);
        let label = if activity.unread > 99 {
            "99+".to_string()
        } else {
            activity.unread.to_string()
        };
        let fmt = dev.text_format(
            FontFace::Badge,
            h * 0.64,
            FontWeight::SemiBold,
            false,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        )?;
        let (tw, _) = dev.measure_text(&label, &fmt, 120.0, h);
        let w = h.max(tw + 7.0);
        let pill = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: dst.left + size - w + 1.0,
                top: dst.top - 1.0,
                right: dst.left + size + 1.0,
                bottom: dst.top - 1.0 + h,
            },
            radiusX: h * 0.5,
            radiusY: h * 0.5,
        };
        unsafe {
            let fill = rt.CreateSolidColorBrush(&d2d_color(Rgba::from_argb(0xFFCF_2339)), None)?;
            let stroke = rt.CreateSolidColorBrush(&d2d_color(Rgba::from_argb(0xDDFF_FFFF)), None)?;
            let white = rt.CreateSolidColorBrush(&d2d_color(Rgba::WHITE), None)?;
            rt.FillRoundedRectangle(&pill, &fill);
            rt.DrawRoundedRectangle(&pill, &stroke, 1.0, None);
            let text_w: Vec<u16> = label.encode_utf16().collect();
            rt.DrawText(
                &text_w,
                &fmt,
                &pill.rect,
                &white,
                windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_NONE,
                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }
    if let Some(p) = activity.percent {
        let x = dst.left + size * 0.12;
        let y = dst.top + size * 0.83;
        let w = size * 0.76;
        unsafe {
            let track = rt.CreateSolidColorBrush(&d2d_color(Rgba::from_argb(0xDB12_171F)), None)?;
            let bar = rt.CreateSolidColorBrush(&d2d_color(Rgba::from_argb(0xFF77_CEFF)), None)?;
            rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F { left: x - 1.0, top: y - 1.0, right: x + w + 1.0, bottom: y + 5.0 },
                    radiusX: 3.0,
                    radiusY: 3.0,
                },
                &track,
            );
            rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x,
                        top: y,
                        right: x + (w * p as f32 / 100.0).max(2.0),
                        bottom: y + 4.0,
                    },
                    radiusX: 2.0,
                    radiusY: 2.0,
                },
                &bar,
            );
        }
    }
    Ok(())
}

/// Overflow 3-card stack icon matching `DockWindow.xaml` `Overflow`.
pub fn draw_overflow_icon(
    dev: &GraphicsDevice,
    rt: &ID2D1RenderTarget,
    dst: D2D_RECT_F,
    count: usize,
    has_active: bool,
    ink: Rgba,
) -> Result<()> {
    with_scaled(rt, dst, 48.0, 48.0, |rt| {
        unsafe {
            let back1 = rt.CreateSolidColorBrush(&d2d_color(Rgba::from_argb(0x86A5_BCD5)), None)?;
            let back2 = rt.CreateSolidColorBrush(&d2d_color(Rgba::from_argb(0xA3E1_E9F2)), None)?;
            let front = rt.CreateSolidColorBrush(&d2d_color(Rgba::from_argb(0xFB34_4051)), None)?;
            rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F { left: 10.0, top: 2.0, right: 43.0, bottom: 35.0 },
                    radiusX: 9.0,
                    radiusY: 9.0,
                },
                &back1,
            );
            rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F { left: 5.0, top: 4.0, right: 39.0, bottom: 38.0 },
                    radiusX: 9.0,
                    radiusY: 9.0,
                },
                &back2,
            );
            rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F { left: 1.0, top: 7.0, right: 36.0, bottom: 42.0 },
                    radiusX: 9.0,
                    radiusY: 9.0,
                },
                &front,
            );
            // Count badge (#246AC6)
            let label = if count > 999 {
                "999+".to_string()
            } else {
                count.to_string()
            };
            let fmt = dev.text_format(
                FontFace::Badge,
                11.0,
                FontWeight::SemiBold,
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            )?;
            let (tw, _) = dev.measure_text(&label, &fmt, 44.0, 18.0);
            let bw = 18.0f32.max(tw + 8.0);
            let badge = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F { left: 48.0 - bw, top: 0.0, right: 48.0, bottom: 18.0 },
                radiusX: 9.0,
                radiusY: 9.0,
            };
            let blue = rt.CreateSolidColorBrush(&d2d_color(Rgba::from_argb(0xFF24_6AC6)), None)?;
            let white = rt.CreateSolidColorBrush(&d2d_color(Rgba::WHITE), None)?;
            rt.FillRoundedRectangle(&badge, &blue);
            let text_w: Vec<u16> = label.encode_utf16().collect();
            rt.DrawText(
                &text_w,
                &fmt,
                &badge.rect,
                &white,
                windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_NONE,
                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
            );
            if has_active {
                let act = rt.CreateSolidColorBrush(&d2d_color(ink), None)?;
                rt.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F { left: 17.5, top: 45.0, right: 30.5, bottom: 48.0 },
                        radiusX: 1.5,
                        radiusY: 1.5,
                    },
                    &act,
                );
            }
        }
        Ok(())
    })
}

/// MenuBar battery glyph (26x12 DIP) matching `MenuBar.xaml`.
pub fn draw_battery_icon(
    rt: &ID2D1RenderTarget,
    dst: D2D_RECT_F,
    percent: u8,
    charging: bool,
    saver: bool,
    ink: Rgba,
    cutout: Rgba,
) -> Result<()> {
    with_scaled(rt, dst, 26.0, 12.0, |rt| {
        let mut outline_col = ink;
        outline_col.a = ((ink.a as f32) * 0.82).round() as u8;
        let fill_col = if charging {
            Rgba::from_argb(0xFF37_C77C)
        } else if percent <= 20 {
            Rgba::from_argb(0xFFF0_5B51)
        } else if saver {
            Rgba::from_argb(0xFFE4_B238)
        } else {
            ink
        };
        unsafe {
            let out_b = rt.CreateSolidColorBrush(&d2d_color(outline_col), None)?;
            let fill_b = rt.CreateSolidColorBrush(&d2d_color(fill_col), None)?;
            rt.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F { left: 0.55, top: 0.55, right: 22.45, bottom: 11.45 },
                    radiusX: 3.0,
                    radiusY: 3.0,
                },
                &out_b,
                1.1,
                None,
            );
            rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F { left: 24.0, top: 3.5, right: 26.0, bottom: 8.5 },
                    radiusX: 1.0,
                    radiusY: 1.0,
                },
                &out_b,
            );
            let fw = 19.0 * (percent.min(100) as f32) / 100.0;
            if fw > 0.5 {
                rt.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F { left: 2.0, top: 2.0, right: 2.0 + fw, bottom: 10.0 },
                        radiusX: 1.4,
                        radiusY: 1.4,
                    },
                    &fill_b,
                );
            }
            if charging {
                let _ = cutout;
            }
        }
        Ok(())
    })
}
