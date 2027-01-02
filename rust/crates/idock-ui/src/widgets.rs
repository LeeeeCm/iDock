use idock_glass::palette::{Rgba, ThemePalette};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE, D2D1_ROUNDED_RECT,
    ID2D1RenderTarget,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING,
};
use windows_core::Result;

use crate::device::{FontFace, FontWeight, GraphicsDevice, d2d_color, pt};
use crate::ime::SearchInputState;

/// Draws a rounded `ToolButton` matching `DockArt.xaml` (`CornerRadius=8`, `HoverWash` fade).
pub fn draw_tool_button(
    dev: &GraphicsDevice,
    rt: &ID2D1RenderTarget,
    rect: D2D_RECT_F,
    label: &str,
    font_size: f32,
    weight: FontWeight,
    face: FontFace,
    ink: Rgba,
    hover_fill: Rgba,
    bg_fill: Option<Rgba>,
    hover_alpha: f32,
    radius: f32,
) -> Result<()> {
    let rrect = D2D1_ROUNDED_RECT {
        rect,
        radiusX: radius,
        radiusY: radius,
    };
    unsafe {
        if let Some(bg) = bg_fill
            && bg.a > 0
        {
            let b = rt.CreateSolidColorBrush(&d2d_color(bg), None)?;
            rt.FillRoundedRectangle(&rrect, &b);
        }
        if hover_alpha > 0.005 {
            let mut hv = hover_fill;
            hv.a = ((hv.a as f32) * hover_alpha).round().clamp(0.0, 255.0) as u8;
            let b = rt.CreateSolidColorBrush(&d2d_color(hv), None)?;
            rt.FillRoundedRectangle(&rrect, &b);
        }
    }
    if !label.is_empty() {
        let fmt = dev.text_format(
            face,
            font_size,
            weight,
            false,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        )?;
        let ink = dev.ink.borrow_mut().resolve(rect, ink);
        let brush = unsafe { rt.CreateSolidColorBrush(&d2d_color(ink), None)? };
        let w: Vec<u16> = label.encode_utf16().collect();
        unsafe {
            rt.DrawText(
                &w,
                &fmt,
                &rect,
                &brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }
    Ok(())
}

/// Draws the pill `ToggleSwitch` matching `DockArt.xaml` & `SwitchMotion.cs`
/// (`39x23` track, `#808A919C` off / `#32B977` on, `19x19` white knob with `16 DIP` travel).
pub fn draw_toggle_switch(
    rt: &ID2D1RenderTarget,
    rect: D2D_RECT_F,
    progress: f32,
    enabled: bool,
) -> Result<()> {
    let p = progress.clamp(0.0, 1.0);
    let alpha_mul = if enabled { 1.0 } else { 0.56 };
    let track = D2D1_ROUNDED_RECT {
        rect,
        radiusX: 11.5,
        radiusY: 11.5,
    };
    let mut off_col = Rgba::from_argb(0x808A_919C);
    off_col.a = ((off_col.a as f32) * alpha_mul).round() as u8;
    let mut on_col = Rgba::from_argb(0xFF32_B977);
    on_col.a = (255.0 * p * alpha_mul).round() as u8;
    let mut knob_col = Rgba::WHITE;
    knob_col.a = (255.0 * alpha_mul).round() as u8;

    let knob_cx = rect.left + 11.5 + 16.0 * p;
    let knob_cy = (rect.top + rect.bottom) * 0.5;
    unsafe {
        let off_b = rt.CreateSolidColorBrush(&d2d_color(off_col), None)?;
        rt.FillRoundedRectangle(&track, &off_b);
        if on_col.a > 0 {
            let on_b = rt.CreateSolidColorBrush(&d2d_color(on_col), None)?;
            rt.FillRoundedRectangle(&track, &on_b);
        }
        let knob_b = rt.CreateSolidColorBrush(&d2d_color(knob_col), None)?;
        let stroke_b = rt.CreateSolidColorBrush(&d2d_color(Rgba::from_argb(0x1800_0000)), None)?;
        let ell = D2D1_ELLIPSE {
            point: pt(knob_cx, knob_cy),
            radiusX: 9.5 + 0.9 * (4. * p * (1. - p)),
            radiusY: 9.5,
        };
        rt.FillEllipse(&ell, &knob_b);
        rt.DrawEllipse(&ell, &stroke_b, 0.6, None);
    }
    Ok(())
}

/// Draws `DockSlider` matching `DockArt.xaml` (height 26, 4px rail, Accent fill, 12px white knob).
pub fn draw_slider(
    rt: &ID2D1RenderTarget,
    rect: D2D_RECT_F,
    fraction: f32,
    palette: &ThemePalette,
    knob_scale: f32,
) -> Result<()> {
    let f = fraction.clamp(0.0, 1.0);
    let cy = (rect.top + rect.bottom) * 0.5;
    let left = rect.left + 10.0;
    let right = (rect.right - 10.0).max(left + 1.0);
    let knob_x = left + (right - left) * f;

    let mut rail_col = palette.ink;
    rail_col.a = ((rail_col.a as f32) * 0.19).round() as u8;
    unsafe {
        let rail_b = rt.CreateSolidColorBrush(&d2d_color(rail_col), None)?;
        rt.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F { left, top: cy - 2.0, right, bottom: cy + 2.0 },
                radiusX: 2.0,
                radiusY: 2.0,
            },
            &rail_b,
        );
        let fill_b = rt.CreateSolidColorBrush(&d2d_color(palette.accent), None)?;
        rt.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F { left, top: cy - 2.0, right: knob_x.max(left + 2.0), bottom: cy + 2.0 },
                radiusX: 2.0,
                radiusY: 2.0,
            },
            &fill_b,
        );
        // Subtle drop shadow + knob
        let kr = 6.0 * knob_scale.clamp(1.0, 1.2);
        let shadow_b = rt.CreateSolidColorBrush(&d2d_color(Rgba::from_argb(0x4500_0000)), None)?;
        rt.FillEllipse(
            &D2D1_ELLIPSE {
                point: pt(knob_x, cy + 1.0),
                radiusX: kr + 0.8,
                radiusY: kr + 0.8,
            },
            &shadow_b,
        );
        let white_b = rt.CreateSolidColorBrush(&d2d_color(Rgba::WHITE), None)?;
        let ring_b = rt.CreateSolidColorBrush(&d2d_color(Rgba::from_argb(0x2800_0000)), None)?;
        let knob = D2D1_ELLIPSE {
            point: pt(knob_x, cy),
            radiusX: kr,
            radiusY: kr,
        };
        rt.FillEllipse(&knob, &white_b);
        rt.DrawEllipse(&knob, &ring_b, 0.6, None);
    }
    Ok(())
}

/// Draws `SearchInput` matching `DockArt.xaml` (CornerRadius 11, Cutout film + Hover wash, MDL2 search icon, CJK IME composition).
struct SearchLayout {
    layout: windows::Win32::Graphics::DirectWrite::IDWriteTextLayout,
    caret: f32,
    scroll: f32,
}

fn search_layout(dev: &GraphicsDevice, rect: D2D_RECT_F, state: &SearchInputState) -> Result<SearchLayout> {
    let fmt = dev.text_format(FontFace::Ui, 14., FontWeight::Normal, false,
        DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
    let layout = dev.create_text_layout(&state.display_text(), &fmt, 100_000., rect.bottom - rect.top)?;
    let pos = state.text.chars().take(state.caret).map(char::len_utf16).sum::<usize>()
        + state.composition.encode_utf16().count();
    let mut caret = 0.;
    if pos > 0 {
        unsafe { layout.HitTestTextPosition(pos as u32, false, &mut caret, &mut 0., &mut Default::default())?; }
    }
    let scroll = (caret - (rect.right - rect.left - 71.)).max(0.);
    Ok(SearchLayout { layout, caret, scroll })
}

pub fn search_click(dev: &GraphicsDevice, rect: D2D_RECT_F, state: &mut SearchInputState, x: f32) {
    if state.composing { return; }
    let Ok(info) = search_layout(dev, rect, state) else { return };
    let mut trailing = windows_core::BOOL::default();
    let mut hit = Default::default();
    let px = (x - rect.left - 36. + info.scroll).max(0.);
    if unsafe { info.layout.HitTestPoint(px, (rect.bottom-rect.top)*0.5, &mut trailing, &mut Default::default(), &mut hit) }.is_ok() {
        let units = hit.textPosition + if trailing.as_bool() { hit.length } else { 0 };
        state.caret = char::decode_utf16(state.text.encode_utf16().take(units as usize)).count();
    }
}

pub fn search_caret_x(dev: &GraphicsDevice, rect: D2D_RECT_F, state: &SearchInputState) -> f32 {
    rect.left + 36. + search_layout(dev,rect,state).map_or(0., |info| info.caret - info.scroll)
}

pub fn draw_search_input(
    dev: &GraphicsDevice,
    rt: &ID2D1RenderTarget,
    rect: D2D_RECT_F,
    state: &SearchInputState,
    palette: &ThemePalette,
    show_caret: bool,
) -> Result<()> {
    let rrect = D2D1_ROUNDED_RECT {
        rect,
        radiusX: 11.0,
        radiusY: 11.0,
    };
    let local = dev.ink.borrow_mut().resolve(rect, palette.ink);
    let adaptive = ThemePalette::glass_ink(local.r < 128, true);
    let palette = if dev.ink.borrow().background.is_some() { &adaptive } else { palette };
    let mut film = palette.cutout;
    film.a = (255.0f32 * if state.focused { 0.84 } else { 0.68 }).round() as u8;

    unsafe {
        let film_b = rt.CreateSolidColorBrush(&d2d_color(film), None)?;
        let hover_b = rt.CreateSolidColorBrush(&d2d_color(palette.hover), None)?;
        let ink_b = rt.CreateSolidColorBrush(&d2d_color(palette.ink), None)?;
        rt.FillRoundedRectangle(&rrect, &film_b);
        rt.FillRoundedRectangle(&rrect, &hover_b);

        // Search icon glyph \uE721
        let icon_fmt = dev.text_format(
            FontFace::Symbol,
            14.0,
            FontWeight::Normal,
            false,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        )?;
        let icon_rect = D2D_RECT_F {
            left: rect.left + 10.0,
            top: rect.top,
            right: rect.left + 31.0,
            bottom: rect.bottom,
        };
        let glyph = [0xE721u16];
        rt.DrawText(
            &glyph,
            &icon_fmt,
            &icon_rect,
            &ink_b,
            D2D1_DRAW_TEXT_OPTIONS_NONE,
            DWRITE_MEASURING_MODE_NATURAL,
        );

        let text_rect = D2D_RECT_F {
            left: rect.left + 36.0,
            top: rect.top,
            right: rect.right - 32.0,
            bottom: rect.bottom,
        };
        let mut caret_x = text_rect.left;
        if state.show_placeholder() {
            let mut hint_col = palette.ink;
            hint_col.a = ((hint_col.a as f32) * 0.76).round() as u8;
            let hint_b = rt.CreateSolidColorBrush(&d2d_color(hint_col), None)?;
            let fmt = dev.text_format(
                FontFace::Ui,
                13.0,
                FontWeight::Normal,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            )?;
            let w: Vec<u16> = state.placeholder.encode_utf16().collect();
            rt.DrawText(
                &w,
                &fmt,
                &D2D_RECT_F { left: text_rect.left + 3., ..text_rect },
                &hint_b,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        } else {
            let info = search_layout(dev,rect,state)?;
            caret_x += info.caret - info.scroll;
            rt.PushAxisAlignedClip(&text_rect, windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_ALIASED);
            rt.DrawTextLayout(pt(text_rect.left-info.scroll,rect.top), &info.layout, &ink_b, D2D1_DRAW_TEXT_OPTIONS_NONE);
            rt.PopAxisAlignedClip();
        }
        if state.focused && show_caret {
            let cx = caret_x.round() + 0.5;
            rt.DrawLine(pt(cx, rect.top + 8.), pt(cx, rect.bottom - 8.), &ink_b, 1.5, None);
        }
    }
    Ok(())
}
