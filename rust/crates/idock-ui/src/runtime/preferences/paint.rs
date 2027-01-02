use super::layout::{Layout, Style, rect};
use super::{Action, Window, model::*};
use crate::device::{FontWeight, d2d_color};
use crate::panels::draw_text_aligned;
use crate::runtime::HostState;
use crate::widgets::{draw_search_input, draw_slider, draw_toggle_switch};
use idock_core::preferences::Finish;
use idock_glass::palette::{Rgba, ThemePalette};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F as Rect;
use windows::Win32::Graphics::Direct2D::{D2D1_ROUNDED_RECT, ID2D1RenderTarget};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
};
use windows_core::Result;

fn shape(rt: &ID2D1RenderTarget, r: Rect, radius: f32, color: Rgba, border: bool) -> Result<()> {
    let rr = D2D1_ROUNDED_RECT {
        rect: r,
        radiusX: radius,
        radiusY: radius,
    };
    unsafe {
        let b = rt.CreateSolidColorBrush(&d2d_color(color), None)?;
        if border {
            rt.DrawRoundedRectangle(&rr, &b, 1.6, None);
        } else {
            rt.FillRoundedRectangle(&rr, &b);
        }
    }
    Ok(())
}

fn dock_preview(
    rt: &ID2D1RenderTarget,
    h: &HostState,
    area: Rect,
    pal: ThemePalette,
) -> Result<()> {
    let p = &h.prefs;
    let base = pal.accent.lerp(pal.cutout, 0.6);
    shape(rt, area, 12., base, false)?;
    let width = (area.right - area.left - 28.).min(232. + p.spacing as f32 * 5.);
    let x = (area.left + area.right - width) / 2.;
    let surface = match p.finish {
        Finish::Liquid => pal.cutout.lerp(base, 0.44),
        Finish::Frost => ThemePalette::LIGHT.cutout,
        Finish::Black => ThemePalette::DARK.cutout,
        Finish::Clear => Rgba::TRANSPARENT,
    };
    let r = rect(x, area.top + 9., width, 50.);
    shape(rt, r, 5. + 0.18 * p.roundness as f32, surface, false)?;
    if p.finish == Finish::Liquid {
        let mut edge = Rgba::WHITE;
        edge.a = (90. + p.refraction * 1.5) as u8;
        shape(rt, r, 5. + 0.18 * p.roundness as f32, edge, true)?;
    }
    let slot = (width - 20.) / 6.;
    for j in 0..6 {
        let side = (p.icon_size as f32 * 0.6).clamp(18., slot.min(36.) - 2.);
        let tile = rect(
            x + 10. + (j as f32 + 0.5) * slot - side / 2.,
            area.top + 33. - side / 2.,
            side,
            side,
        );
        let ink = match p.finish {
            Finish::Black => ThemePalette::DARK.ink,
            Finish::Frost => ThemePalette::LIGHT.ink,
            _ => pal.ink,
        };
        use crate::vector_art;
        let factory = &h.dev.d2d_factory;
        match j {
            0 => vector_art::draw_windows_logo(rt, tile)?,
            1 => vector_art::draw_launchpad_glyph(factory, rt, tile, ink)?,
            2 => vector_art::draw_files_art(factory, rt, tile)?,
            3 => vector_art::draw_search_icon(factory, rt, tile, ink)?,
            4 => vector_art::draw_task_view_icon(rt, tile, ink)?,
            _ => draw_text_aligned(&h.dev, rt, "•••", tile, 12., FontWeight::Bold, ink, DWRITE_TEXT_ALIGNMENT_CENTER)?,
        }
    }
    Ok(())
}

impl Window {
    pub(super) fn draw(
        &self,
        h: &HostState,
        rt: &ID2D1RenderTarget,
        layout: &Layout,
        height: f32,
    ) -> Result<()> {
        let light = super::super::read_system_light_theme();
        let pal = if light {
            ThemePalette::LIGHT
        } else {
            ThemePalette::DARK
        };
        let base = pal.cutout.lerp(pal.ink, if light { 0.035 } else { 0.045 });
        let muted = pal.ink.lerp(pal.cutout, 0.29);
        let active = pal.accent.lerp(pal.ink, 0.42);
        unsafe {
            rt.Clear(Some(&d2d_color(base)));
        }
        if layout.side > 0. {
            shape(rt, rect(0., 0., layout.side, height), 0., pal.cutout, false)?;
        }
        let draw = |label: &str, area: Rect, size: f32, color: Rgba, bold: bool, center: bool| {
            draw_text_aligned(
                &h.dev,
                rt,
                label,
                area,
                size,
                if bold {
                    FontWeight::SemiBold
                } else {
                    FontWeight::Normal
                },
                color,
                if center {
                    DWRITE_TEXT_ALIGNMENT_CENTER
                } else {
                    DWRITE_TEXT_ALIGNMENT_LEADING
                },
            )
        };
        draw_search_input(
            &h.dev,
            rt,
            layout.search,
            &self.input,
            &pal,
            self.input.focused && self.input.caret_visible,
        )?;
        if self.input.focused {
            shape(rt, layout.search, 10., active, true)?;
        }
        for e in &layout.elements {
            let r = e.area;
            let ink = if e.enabled { pal.ink } else { muted };
            let focused = e.action.is_some() && e.action == self.focus;
            let hover = e.action.is_some() && e.action == self.hover && e.enabled;
            match e.style {
                Style::Heading => draw(&e.label, r, 22., ink, true, false)?,
                Style::Note => draw(&e.label, r, 12., muted, false, false)?,
                Style::Label => draw(&e.label, r, 14., ink, true, false)?,
                Style::Row => {
                    shape(rt, r, 10., pal.cutout, false)?;
                    if e.selected {
                        shape(rt, r, 10., active, true)?;
                    }
                }
                Style::Preview => dock_preview(rt, h, r, pal)?,
                Style::Toggle => {
                    let x = (r.left + r.right) * 0.5;
                    let y = (r.top + r.bottom) * 0.5;
                    draw_toggle_switch(
                        rt,
                        rect(x - 19., y - 11., 38., 22.),
                        f32::from(e.selected),
                        e.enabled,
                    )?;
                }
                Style::Slider => {
                    if let Some(Action::Slider(i)) = e.action
                        && let Kind::Slider(lo, hi, ..) = ENTRIES[i].kind
                    {
                        let value = ENTRIES[i].kind.read(&h.prefs).unwrap() as f32;
                        draw_slider(
                            rt,
                            r,
                            (value - lo as f32) / (hi - lo) as f32,
                            &pal,
                            if hover { 1.1 } else { 1. },
                        )?;
                    }
                }
                Style::Nav | Style::Result => {
                    if e.selected || hover {
                        shape(
                            rt,
                            r,
                            8.,
                            if e.selected { pal.selection } else { pal.hover },
                            false,
                        )?;
                    }
                    if e.selected {
                        shape(
                            rt,
                            rect(r.left + 3., r.top + 9., 3., r.bottom - r.top - 18.),
                            1.5,
                            active,
                            false,
                        )?;
                    }
                    let mut text = r;
                    text.left += 14.;
                    draw(&e.label, text, 14., ink, e.selected, false)?;
                }
                Style::Choice | Style::Button => {
                    let color = if e.selected {
                        pal.selection
                    } else if hover {
                        pal.hover
                    } else {
                        base.lerp(pal.ink, 0.042)
                    };
                    shape(rt, r, 7., color, false)?;
                    if e.selected {
                        shape(rt, r, 7., pal.accent, true)?;
                    }
                    let label = match e.label.as_str() {
                        "后退" | "上一类" => "‹",
                        "前进" | "下一类" => "›",
                        "上滚" => "↑",
                        "下滚" => "↓",
                        t => t,
                    };
                    draw(
                        label,
                        r,
                        if label != e.label { 19. } else { 13. },
                        ink,
                        e.selected,
                        true,
                    )?;
                }
            }
            if focused {
                shape(rt, r, 7., active, true)?;
            }
        }
        Ok(())
    }
}
