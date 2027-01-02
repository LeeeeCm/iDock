use super::*;
use crate::device::{FontFace, FontWeight, d2d_color};
use crate::surface::SurfaceBitmapCache;
use idock_glass::palette::{Rgba, ThemePalette};
use windows::Win32::Graphics::{Direct2D::*, DirectWrite::*};
use windows_core::Result;

const PAL: ThemePalette = ThemePalette::DARK;
const CORAL: Rgba = Rgba::from_argb(0xffff7869);
const AMBER: Rgba = Rgba::from_argb(0xffffbd61);
const MUTED: Rgba = Rgba::from_argb(0xffb1b5be);
const TRACK: Rgba = Rgba::from_argb(0xff393b41);
const ACTIVE: Rgba = Rgba::from_argb(0xff80ebbd);
fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}
/// One device-independent silhouette for painting and pointer hit testing.
/// The geometry is reused while only text, artwork or playback changes.
pub(super) struct Contour {
    pub rect: Rect,
    path: ID2D1PathGeometry1,
}
impl Contour {
    pub fn new(dev: &GraphicsDevice, rect: Rect, style: IslandStyle) -> Result<Self> {
        use crate::device::pt;
        use windows::Win32::Graphics::Direct2D::Common::*;
        let (l, t, r, b) = (rect.left, rect.top, rect.right, rect.bottom);
        let notch = style == IslandStyle::Notch;
        let radius = if notch {
            (14. + (b - t - 30.) * 0.065).clamp(14., 26.)
        } else {
            ((b - t) / 2.).min(24.)
        };
        // Negative top radius reverses the tangent for concave notch shoulders.
        let top = if notch { -7. } else { radius };
        let depth = top.abs();
        let k = if notch { 0.62 } else { 0.5522848 };
        let path = unsafe { dev.d2d_factory.CreatePathGeometry()? };
        let sink = unsafe { path.Open()? };
        let curve = |point1, point2, point3| unsafe {
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1,
                point2,
                point3,
            });
        };
        unsafe {
            sink.BeginFigure(pt(l + top, t), D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLine(pt(r - top, t));
            curve(
                pt(r - top * (1. - k), t),
                pt(r, t + depth * (1. - k)),
                pt(r, t + depth),
            );
            sink.AddLine(pt(r, b - radius));
            curve(
                pt(r, b - radius * (1. - k)),
                pt(r - radius * (1. - k), b),
                pt(r - radius, b),
            );
            sink.AddLine(pt(l + radius, b));
            curve(
                pt(l + radius * (1. - k), b),
                pt(l, b - radius * (1. - k)),
                pt(l, b - radius),
            );
            sink.AddLine(pt(l, t + depth));
            curve(
                pt(l, t + depth * (1. - k)),
                pt(l + top * (1. - k), t),
                pt(l + top, t),
            );
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
        }
        Ok(Self { rect, path })
    }
    pub fn contains(&self, p: windows_numerics::Vector2) -> bool {
        unsafe {
            self.path
                .FillContainsPoint(p, None, 0.1)
                .is_ok_and(|v| v.as_bool())
        }
    }
    pub fn fill(&self, rt: &ID2D1RenderTarget) -> Result<()> {
        unsafe {
            let brush = rt.CreateSolidColorBrush(&d2d_color(Rgba::BLACK), None)?;
            let previous = rt.GetAntialiasMode();
            rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            rt.FillGeometry(&self.path, &brush, None);
            rt.SetAntialiasMode(previous);
        }
        Ok(())
    }
}

struct Canvas<'a> {
    dev: &'a GraphicsDevice,
    rt: &'a ID2D1RenderTarget,
    w: &'a Island,
    hits: &'a mut Vec<(Rect, Action)>,
}
impl Canvas<'_> {
    fn fill(&self, rect: Rect, rad: f32, color: Rgba) -> Result<()> {
        unsafe {
            let b = self.rt.CreateSolidColorBrush(&d2d_color(color), None)?;
            self.rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect,
                    radiusX: rad,
                    radiusY: rad,
                },
                &b,
            );
        }
        Ok(())
    }
    fn label(&self, text: &str, rect: Rect, size: f32, color: Rgba, left: bool) -> Result<()> {
        let symbol = text.starts_with(|ch: char| ('\u{e000}'..='\u{f8ff}').contains(&ch));
        if symbol && self.rounded_glyph(text, rect, size, color)? {
            return Ok(());
        }
        let fmt = self.dev.text_format(
            if symbol {
                FontFace::Symbol
            } else {
                FontFace::Ui
            },
            size,
            if size >= 15. && !symbol {
                FontWeight::SemiBold
            } else {
                FontWeight::Normal
            },
            false,
            if left {
                DWRITE_TEXT_ALIGNMENT_LEADING
            } else {
                DWRITE_TEXT_ALIGNMENT_CENTER
            },
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        )?;
        unsafe {
            let brush = self.rt.CreateSolidColorBrush(&d2d_color(color), None)?;
            self.rt.DrawText(
                &text.encode_utf16().collect::<Vec<_>>(),
                &fmt,
                &rect,
                &brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
        Ok(())
    }
    fn button(
        &mut self,
        a: Action,
        text: &str,
        rect: Rect,
        selected: bool,
        size: f32,
    ) -> Result<()> {
        let focused = self.w.focus == Some(self.hits.len());
        self.hits.push((rect, a));
        let hover = self.w.hover_motion.amount(a);
        if focused || hover > 0. || selected {
            self.fill(
                rect,
                (rect.bottom - rect.top).min(rect.right - rect.left) * 0.5,
                if focused {
                    PAL.accent
                } else if selected {
                    TRACK
                } else {
                    Rgba { a: (PAL.hover.a as f32 * hover).round() as u8, ..PAL.hover }
                },
            )?;
        }
        self.label(
            text,
            rect,
            size,
            if focused {
                Rgba::BLACK
            } else if selected {
                PAL.ink
            } else {
                MUTED.lerp(PAL.ink, hover)
            },
            false,
        )
    }
    fn bar(&mut self, a: Action, rect: Rect, value: f32, enabled: bool) -> Result<()> {
        let focus = enabled && self.w.focus == Some(self.hits.len());
        if enabled {
            self.hits.push((rect, a));
        }
        let y = (rect.top + rect.bottom) * 0.5;
        let width = rect.right - rect.left;
        let x = width * value.clamp(0., 1.);
        let seeking = matches!(
            (a, self.w.drag),
            (Action::Volume, Some(Drag::Volume { .. })) | (Action::Seek, Some(Drag::Seek { .. }))
        );
        let radius = if seeking { 3.5 } else { 2. };
        self.fill(r(rect.left, y - radius, width, radius * 2.), radius, TRACK)?;
        if x > 0. {
            self.fill(r(rect.left, y - radius, x, radius * 2.), radius, PAL.ink)?;
        }
        if enabled {
            let thumb = if seeking {
                7.
            } else if focus {
                5.
            } else {
                3.5 + 1.5 * self.w.hover_motion.amount(a)
            };
            self.fill(
                r(rect.left + x - thumb, y - thumb, thumb * 2., thumb * 2.),
                thumb,
                if seeking || focus {
                    PAL.accent
                } else {
                    PAL.ink
                },
            )?;
        }
        Ok(())
    }
    fn cover(&self, m: &Model, cache: &mut SurfaceBitmapCache, rect: Rect) -> Result<()> {
        let size = rect.right - rect.left;
        self.fill(rect, size * 0.21, PAL.cutout)?;
        if let Some((key, cover)) = m.track.as_ref().and_then(|t| t.cover.as_ref())
            && let Some(b) = cache.get_or_upload_icon(self.rt, *key, cover)
        {
            unsafe {
                let source = b.GetSize();
                let sx = size / source.width;
                let sy = size / source.height;
                let transform = windows_numerics::Matrix3x2 {
                    M11: sx,
                    M22: sy,
                    M31: rect.left,
                    M32: rect.top,
                    ..windows_numerics::Matrix3x2::identity()
                };
                let brush = self.rt.CreateBitmapBrush(
                    Some(&b),
                    None,
                    Some(&D2D1_BRUSH_PROPERTIES {
                        opacity: 1.,
                        transform,
                    }),
                )?;
                self.rt.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect,
                        radiusX: size * 0.21,
                        radiusY: size * 0.21,
                    },
                    &brush,
                );
            }
        } else {
            self.label("\u{e8d6}", rect, (size * 0.44).max(11.), PAL.accent, false)?;
        }
        Ok(())
    }
}
pub(super) fn draw(
    w: &Island,
    m: &Model,
    dev: &GraphicsDevice,
    rt: &ID2D1RenderTarget,
    cache: &mut SurfaceBitmapCache,
    hits: &mut Vec<(Rect, Action)>,
) -> Result<()> {
    let mut c = Canvas { dev, rt, w, hits };
    let rect = w.rect(m);
    let Some(contour) = &w.contour else {
        return Ok(());
    };
    contour.fill(rt)?;
    let p = w.progress.clamp(0., 1.);
    let body = smooth((p - 0.36) / 0.60);
    let compact = 1. - smooth(p / 0.34);
    let show_art = m.track.is_some() && m.hud.is_none() && m.timer.phase == Phase::Setting;
    if compact > 0. {
        layer(rt, None, compact, 1., || c.compact(m, rect, p))?;
    }
    let s = ((rect.bottom - rect.top) / 208.)
        .min((rect.right - rect.left) / 580.)
        .min(1.);
    if body > 0. {
        layer(rt, (p < 1.).then_some(contour), body, s, || c.expanded(m))?;
        for (hit, _) in &mut *c.hits {
            hit.left = CENTER + (hit.left - CENTER) * s;
            hit.right = CENTER + (hit.right - CENTER) * s;
            hit.top *= s;
            hit.bottom *= s;
        }
    }
    let home = w.tab == 0;
    let alpha = match (show_art, home) {
        (true, true) => 1.,
        (true, false) => compact,
        (false, true) => body,
        _ => 0.,
    };
    if alpha > 0. {
        let blend = smooth(p / 0.72);
        let size = (18. + 42. * p) * (1. - blend) + 60. * s * blend;
        let x = (rect.left + 10. + 12. * p) * (1. - blend) + (CENTER + (36. - CENTER) * s) * blend;
        let y = rect.top
            + if w.style == IslandStyle::Capsule {
                3.
            } else {
                6.
            };
        let top = if m.track.is_some() { 54. } else { 84. };
        let y = (y + (top - y) * p) * (1. - blend) + top * s * blend;
        layer(rt, None, alpha, 1., || {
            c.cover(m, cache, r(x, y, size, size))
        })?;
    }
    Ok(())
}
fn smooth(x: f32) -> f32 {
    let x = x.clamp(0., 1.);
    x * x * (3. - 2. * x)
}

// Clip and fade the incoming content, keeping the outer contour fully opaque.
fn layer(
    rt: &ID2D1RenderTarget,
    clip: Option<&Contour>,
    opacity: f32,
    scale: f32,
    draw: impl FnOnce() -> Result<()>,
) -> Result<()> {
    use windows_core::Interface;
    use windows_numerics::Matrix3x2;
    if opacity >= 1. && scale == 1. && clip.is_none() {
        return draw();
    }
    let layer = unsafe { rt.CreateLayer(None)? };
    let mut params = D2D1_LAYER_PARAMETERS {
        contentBounds: r(0., 0., WIDTH, HEIGHT),
        geometricMask: std::mem::ManuallyDrop::new(clip.map(|c| c.path.cast()).transpose()?),
        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
        maskTransform: Matrix3x2::identity(),
        opacity,
        opacityBrush: std::mem::ManuallyDrop::new(None),
        layerOptions: D2D1_LAYER_OPTIONS_NONE,
    };
    let mut old = Matrix3x2::identity();
    unsafe {
        rt.GetTransform(&mut old);
        rt.PushLayer(&params, &layer);
        std::mem::ManuallyDrop::drop(&mut params.geometricMask);
        if scale != 1. {
            rt.SetTransform(&Matrix3x2 {
                M11: scale,
                M22: scale,
                M31: CENTER * (1. - scale),
                ..Matrix3x2::identity()
            });
        }
    }
    let result = draw();
    unsafe {
        rt.SetTransform(&old);
        rt.PopLayer();
    }
    result
}

impl Canvas<'_> {
    fn compact(&self, m: &Model, rect: Rect, p: f32) -> Result<()> {
        let y = rect.top
            + if self.w.style == IslandStyle::Capsule {
                12.
            } else {
                15.
            }
            + p * 10.;
        let x = rect.left + 10.;
        if let Some((text, _)) = &m.hud {
            let level = if text.starts_with("音量") || text == "已静音" {
                m.sound.map(|s| {
                    (
                        if s.muted { "\u{e74f}" } else { "\u{e767}" },
                        if s.muted { 0 } else { s.level },
                    )
                })
            } else if text.starts_with("亮度") {
                text.trim_end_matches('%')
                    .split_whitespace()
                    .last()
                    .and_then(|s| s.parse::<u8>().ok())
                    .map(|v| ("\u{e706}", v))
            } else {
                None
            };
            if let Some((icon, level)) = level {
                self.label(icon, r(x, y - 10., 20., 20.), 14., PAL.ink, false)?;
                let width = rect.right - x - 76.;
                self.fill(r(x + 27., y - 2., width, 4.), 2., TRACK)?;
                if level > 0 {
                    self.fill(
                        r(x + 27., y - 2., width * level as f32 / 100., 4.),
                        2.,
                        PAL.ink,
                    )?;
                }
                self.label(
                    &format!("{level}%"),
                    r(rect.right - 47., y - 10., 42., 20.),
                    11.,
                    PAL.ink,
                    false,
                )?;
            } else {
                self.label(
                    text,
                    r(x, y - 11., rect.right - x - 10., 22.),
                    12.,
                    ACTIVE,
                    false,
                )?;
            }
        } else if let Some(time) = m.remaining() {
            self.label("\u{e916}", r(x, y - 10., 20., 20.), 14., AMBER, false)?;
            self.label(
                &time,
                r(rect.right - 82., y - 11., 74., 22.),
                13.,
                AMBER,
                false,
            )?;
        } else if let Some(t) = &m.track {
            if m.track_hint > 0 {
                self.label(
                    &t.title,
                    r(x + 26., y - 11., rect.right - x - 66., 22.),
                    12.,
                    PAL.ink,
                    true,
                )?;
            }
            if t.playing {
                for i in 0..5 {
                    let height = if self.w.reduced {
                        [5., 11., 15., 9., 6.][i]
                    } else {
                        let level = if m.sound.is_some_and(|s| s.muted) {
                            0.
                        } else {
                            m.levels[i]
                        };
                        3. + level * [9., 12., 14., 12., 9.][i]
                    };
                    self.fill(
                        r(
                            rect.right - 29. + i as f32 * 4.,
                            y - height / 2.,
                            2.4,
                            height,
                        ),
                        1.2,
                        ACTIVE,
                    )?;
                }
            } else {
                self.label(
                    "\u{e769}",
                    r(rect.right - 32., y - 10., 22., 20.),
                    12.,
                    MUTED,
                    false,
                )?;
            }
        } else if !m.files.is_empty() {
            self.label("\u{e8b7}", r(x, y - 10., 20., 20.), 13., PAL.ink, false)?;
            self.label(
                &m.files.len().to_string(),
                r(rect.right - 36., y - 10., 28., 20.),
                12.,
                ACTIVE,
                false,
            )?;
        }
        Ok(())
    }

    fn expanded(&mut self, m: &Model) -> Result<()> {
        let w = self.w;
        let st = unsafe { GetLocalTime() };
        self.button(
            Action::Tab(0),
            "\u{e80f}",
            r(33., 9., 34., 26.),
            w.tab == 0,
            14.,
        )?;
        self.button(
            Action::Tab(1),
            "\u{e8b7}",
            r(71., 9., 34., 26.),
            w.tab == 1,
            15.,
        )?;
        if !m.files.is_empty() {
            self.label(
                &m.files.len().to_string(),
                r(105., 10., 24., 24.),
                12.,
                ACTIVE,
                false,
            )?;
        }
        if let Some(Drag::Volume { level, .. }) = w.drag {
            self.label(
                &format!("{level}%"),
                r(366., 10., 50., 24.),
                12.,
                PAL.ink,
                false,
            )?;
        } else if let Some((text, _)) = &m.hud {
            let bounds = if w.tab == 3 {
                r(346., 10., 146., 24.)
            } else if w.tab == 0 {
                r(
                    355.,
                    10.,
                    if m.remaining().is_some() { 94. } else { 135. },
                    24.,
                )
            } else {
                r(260., 10., 192., 24.)
            };
            self.label(text, bounds, 12., ACTIVE, false)?;
        }
        if let Some(time) = m.remaining().filter(|_| w.tab != 3) {
            self.button(
                Action::Tab(3),
                &time,
                r(451., 9., 80., 26.),
                w.tab == 3,
                13.,
            )?;
        } else {
            self.button(
                Action::Tab(3),
                "\u{e916}",
                r(495., 9., 34., 26.),
                w.tab == 3,
                15.,
            )?;
        }
        self.button(Action::Close, "\u{e70e}", r(536., 9., 34., 26.), false, 13.)?;
        match w.tab {
            0 => {
                self.fill(r(362., 46., 1., 138.), 0.5, TRACK)?;
                let clock_bounds = r(375., 50., 200., 130.);
                let focused = self.w.focus == Some(self.hits.len());
                self.hits.push((clock_bounds, Action::Tab(2)));
                let hover = w.hover_motion.amount(Action::Tab(2));
                if focused || hover > 0. {
                    self.fill(
                        clock_bounds,
                        18.,
                        if focused { PAL.accent } else { Rgba { a: (PAL.hover.a as f32 * hover) as u8, ..PAL.hover } },
                    )?;
                }
                self.digits(
                    &format!("{:02}:{:02}", st.wHour, st.wMinute),
                    475.,
                    96.,
                    62.,
                    if focused { Rgba::BLACK } else { PAL.ink },
                )?;
                let weekday = ["日", "一", "二", "三", "四", "五", "六"][st.wDayOfWeek as usize];
                self.label(
                    &format!("{}月{}日   星期{}", st.wMonth, st.wDay, weekday),
                    r(375., 133., 200., 24.),
                    14.,
                    if focused { Rgba::BLACK } else { MUTED },
                    false,
                )?;
                if let Some(track) = m.track.as_ref() {
                    self.playback(track)?;
                } else {
                    self.label("暂无播放", r(113., 89., 230., 26.), 17., PAL.ink, true)?;
                    self.label("在播放器中开始播放", r(113., 117., 230., 22.), 13., MUTED, true)?;
                }
                if let Some(s) = m.sound {
                    self.button(
                        Action::Mute,
                        if s.muted { "\u{e74f}" } else { "\u{e767}" },
                        r(128., 9., 28., 26.),
                        false,
                        13.,
                    )?;
                    self.bar(
                        Action::Volume,
                        r(159., 10., 76., 24.),
                        match w.drag {
                            Some(Drag::Volume { level, .. }) => level as f32 / 100.,
                            _ => s.level as f32 / 100.,
                        },
                        true,
                    )?;
                }
            }
            1 => {
                if m.files.is_empty() || w.drag_from.is_some() {
                    self.label("\u{e8b7}", r(54., 68., 500., 34.), 30., PAL.accent, false)?;
                    self.label(
                        if w.drag_from.is_some() {
                            "松开即可暂存"
                        } else {
                            "拖入文件或文件夹"
                        },
                        r(54., 110., 500., 26.),
                        16.,
                        PAL.ink,
                        false,
                    )?;
                    self.label(
                        "拖出即可复制，原文件保留在原处",
                        r(54., 140., 500., 22.),
                        12.,
                        MUTED,
                        false,
                    )?;
                } else {
                    let page = w.page.min((m.files.len() - 1) / 3);
                    for (i, path) in m.files.iter().enumerate().skip(page * 3).take(3) {
                        let x = 37. + (i % 3) as f32 * 182.;
                        let name = std::path::Path::new(path)
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or(path);
                        let a = Action::Reveal(i);
                        self.button(a, "", r(x, 48., 170., 85.), false, 13.)?;
                        self.label("\u{e8a5}", r(x, 57., 170., 36.), 29., PAL.accent, false)?;
                        self.label(name, r(x + 6., 100., 158., 24.), 12., PAL.ink, false)?;
                        self.button(
                            Action::Copy(i),
                            "复制",
                            r(x + 11., 136., 52., 26.),
                            false,
                            12.,
                        )?;
                        self.button(
                            Action::Share(i),
                            "共享",
                            r(x + 64., 136., 52., 26.),
                            false,
                            12.,
                        )?;
                        self.button(
                            Action::Remove(i),
                            "\u{e711}",
                            r(x + 120., 136., 32., 26.),
                            false,
                            11.,
                        )?;
                    }
                    if page > 0 {
                        self.button(
                            Action::Page(-1),
                            "\u{e76b}",
                            r(35., 166., 32., 28.),
                            false,
                            13.,
                        )?;
                    }
                    if (page + 1) * 3 < m.files.len() {
                        self.button(
                            Action::Page(1),
                            "\u{e76c}",
                            r(540., 166., 32., 28.),
                            false,
                            13.,
                        )?;
                    }
                    self.label(
                        &format!("共 {} 项 · 点按定位，拖出复制", m.files.len()),
                        r(120., 166., 368., 28.),
                        12.,
                        MUTED,
                        false,
                    )?;
                }
            }
            2 => {
                self.label(
                    &format!("{} 月 {} 日", st.wMonth, st.wDay),
                    r(53., 58., 238., 54.),
                    29.,
                    PAL.ink,
                    true,
                )?;
                let today = idock_core::chinese_dates::chinese_date_for(
                    st.wYear as i32,
                    st.wMonth as u32,
                    st.wDay as u32,
                );
                self.label(&today.summary(), r(54., 115., 245., 24.), 13., MUTED, true)?;
                self.button(
                    Action::Tab(0),
                    "返回播放",
                    r(49., 151., 90., 30.),
                    true,
                    13.,
                )?;
                self.calendar(353.)?;
            }
            _ => self.countdown(m)?,
        }
        Ok(())
    }
    fn playback(&mut self, track: &Track) -> Result<()> {
        let w = self.w;
        let title = if track.title.is_empty() { "媒体播放" } else { &track.title };
        let artist = if track.artist.is_empty() { "系统媒体" } else { &track.artist };
        self.label(title, r(113., 59., 230., 25.), 17., PAL.ink, true)?;
        let artist_width=if track.sources>1 {
            self.button(Action::SwitchSource, &format!("切换 {}/{}",track.source+1,track.sources),
                r(259.,84.,84.,26.), true,12.)?;
            140.
        } else {230.};
        self.label(artist, r(113., 85., artist_width, 21.), 13., MUTED, true)?;
        let timeline = Some(track).filter(|t| t.duration > 0);
        let position = timeline.map_or(0, |t| match w.drag {
            Some(Drag::Seek {
                revision, position, ..
            }) if revision == t.revision => position,
            _ => t.position,
        });
        let time = |v: i64| format!("{}:{:02}", v / 600_000_000, v / 10_000_000 % 60);
        self.label(
            &timeline.map_or_else(|| "–:––".into(), |_| time(position)),
            r(30., 120., 50., 24.),
            11.,
            MUTED,
            false,
        )?;
        self.bar(
            Action::Seek,
            r(86., 120., 206., 24.),
            timeline.map_or(0., |t| position as f32 / t.duration as f32),
            timeline.is_some_and(|t| t.enabled[3]),
        )?;
        self.label(
            &timeline.map_or_else(|| "–:––".into(), |t| time(t.duration)),
            r(298., 120., 50., 24.),
            11.,
            MUTED,
            false,
        )?;
        for (i, (act, s)) in [
            (Action::Skip(-10), "\u{ed3c}"),
            (Action::Playback(0), "\u{e892}"),
            (
                Action::Playback(1),
                if track.playing {
                    "\u{e769}"
                } else {
                    "\u{e768}"
                },
            ),
            (Action::Playback(2), "\u{e893}"),
            (Action::Skip(30), "\u{ed3d}"),
        ]
        .into_iter()
        .enumerate()
        {
            let box_ = r(189. - 24. + (i as f32 - 2.) * 63., 149., 48., 42.);
            let enabled = match act {
                Action::Playback(k) => track.enabled[k],
                _ => timeline.is_some_and(|t| t.enabled[3]),
            };
            let size = if i == 2 { 23. } else { 17. };
            if enabled {
                self.button(act, s, box_, false, size)?;
            } else {
                self.label(s, box_, size, TRACK, false)?;
            }
        }
        Ok(())
    }
    fn calendar(&mut self, x: f32) -> Result<()> {
        let st = unsafe { GetLocalTime() };
        let n = st.wYear as i32 * 12 + st.wMonth as i32 - 1 + self.w.month;
        let (year, month) = (n / 12, (n % 12 + 1) as u32);
        let first = idock_core::chinese_dates::weekday_sun0(year, month, 1);
        self.button(
            Action::Tab(0),
            &format!("{year} 年 {month} 月"),
            r(x, 38., 98., 26.),
            false,
            13.,
        )?;
        self.button(
            Action::Month(-1),
            "\u{e76b}",
            r(x + 112., 38., 26., 26.),
            false,
            11.,
        )?;
        self.button(
            Action::Month(0),
            "今天",
            r(x + 139., 38., 42., 26.),
            false,
            12.,
        )?;
        self.button(
            Action::Month(1),
            "\u{e76c}",
            r(x + 182., 38., 26., 26.),
            false,
            11.,
        )?;
        for (i, label) in ["日", "一", "二", "三", "四", "五", "六"]
            .iter()
            .enumerate()
        {
            self.label(
                label,
                r(x + i as f32 * 30., 65., 28., 18.),
                11.,
                MUTED,
                false,
            )?;
        }
        for d in 1..=crate::panels::days_in_gregorian_month(year, month) {
            let i = first + d - 1;
            let rect = r(
                x + 4. + (i % 7) as f32 * 30.,
                83. + (i / 7) as f32 * 19.,
                20.,
                19.,
            );
            let today = self.w.month == 0 && st.wDay as u32 == d;
            if today {
                self.fill(rect, 9.5, CORAL)?;
            }
            self.label(
                &d.to_string(),
                rect,
                11.5,
                if today {
                    Rgba::BLACK
                } else if matches!(i % 7, 0 | 6) {
                    MUTED
                } else {
                    PAL.ink
                },
                false,
            )?;
        }
        Ok(())
    }
}

impl Canvas<'_> {
    fn digits(&self, text: &str, cx: f32, cy: f32, size: f32, color: Rgba) -> Result<()> {
        let fmt = self.dev.text_format(
            FontFace::Timer,
            size,
            if size >= 36. {
                FontWeight::Light
            } else {
                FontWeight::Normal
            },
            false,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        )?;
        let advance = |c: u8| if c == b':' { size * 0.26 } else { size * 0.555 };
        let mut x = cx - text.bytes().map(advance).sum::<f32>() / 2.;
        unsafe {
            let brush = self.rt.CreateSolidColorBrush(&d2d_color(color), None)?;
            for c in text.bytes() {
                let slot = advance(c);
                self.rt.DrawText(
                    &[u16::from(c)],
                    &fmt,
                    &r(
                        x + slot / 2. - size / 2.,
                        cy - size * 0.79,
                        size,
                        size * 1.5,
                    ),
                    &brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
                x += slot;
            }
        }
        Ok(())
    }
    fn timer_button(&mut self, cx: f32, a: Action, enabled: bool) -> Result<()> {
        use super::timer::MID;
        let (bg, fg) = match a {
            Action::Start | Action::Resume | Action::Restart => {
                (Rgba::from_argb(0xff0a321a), Rgba::from_argb(0xff46df76))
            }
            Action::Pause => (Rgba::from_argb(0xff412709), AMBER),
            _ => (TRACK, PAL.ink),
        };
        let circle = |rad: f32| r(cx - rad, MID - rad, rad * 2., rad * 2.);
        let focus = enabled && self.w.focus == Some(self.hits.len());
        if enabled {
            self.hits.push((circle(37.), a));
        }
        self.fill(
            circle(37.),
            37.,
            if focus {
                PAL.accent
            } else if enabled {
                bg.lerp(fg, self.w.hover_motion.amount(a))
            } else {
                bg
            },
        )?;
        self.fill(circle(35.), 35., Rgba::from_argb(0xff000000))?;
        self.fill(circle(33.), 33., bg)?;
        self.timer_icon(cx, MID, a, if enabled { fg } else { MUTED })
    }
    fn timer_icon(&self, x: f32, y: f32, a: Action, color: Rgba) -> Result<()> {
        use windows::Win32::Graphics::Direct2D::Common::*;
        let p = |dx, dy| crate::device::pt(x + dx, y + dy);
        if a == Action::Pause {
            for dx in [-9., 3.] {
                self.fill(r(x + dx, y - 11., 6., 22.), 2., color)?;
            }
            return Ok(());
        }
        unsafe {
            let brush = self.rt.CreateSolidColorBrush(&d2d_color(color), None)?;
            let path = self.dev.d2d_factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            let curve = |point1, point2, point3| {
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1,
                    point2,
                    point3,
                })
            };
            let line = |points: &[windows_numerics::Vector2]| {
                sink.BeginFigure(points[0], D2D1_FIGURE_BEGIN_HOLLOW);
                sink.AddLines(&points[1..]);
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
            };
            match a {
                Action::Start | Action::Resume => {
                    sink.BeginFigure(p(-8., -9.5), D2D1_FIGURE_BEGIN_FILLED);
                    curve(p(-8., -12.), p(-6., -13.), p(-4., -11.75));
                    sink.AddLine(p(11., -2.5));
                    curve(p(13.5, -1.), p(13.5, 1.), p(11., 2.5));
                    sink.AddLine(p(-4., 11.75));
                    curve(p(-6., 13.), p(-8., 12.), p(-8., 9.5));
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                }
                Action::Cancel => {
                    line(&[p(-8.5, -8.5), p(8.5, 8.5)]);
                    line(&[p(-8.5, 8.5), p(8.5, -8.5)]);
                }
                Action::Done => line(&[p(-10., 0.), p(-3., 7.), p(10., -8.)]),
                Action::Restart => {
                    sink.BeginFigure(p(-9., 5.), D2D1_FIGURE_BEGIN_HOLLOW);
                    curve(p(-5., 14.), p(10., 12.), p(10., 0.));
                    curve(p(10., -11.), p(-4., -14.), p(-9., -4.));
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    line(&[p(-10., -11.), p(-9.5, -3.), p(-2., -4.)]);
                }
                _ => unreachable!(),
            }
            sink.Close()?;
            if matches!(a, Action::Start | Action::Resume) {
                self.rt.FillGeometry(&path, &brush, None);
            } else {
                let style = self.dev.d2d_factory.CreateStrokeStyle(
                    &D2D1_STROKE_STYLE_PROPERTIES1 {
                        startCap: D2D1_CAP_STYLE_ROUND,
                        endCap: D2D1_CAP_STYLE_ROUND,
                        lineJoin: D2D1_LINE_JOIN_ROUND,
                        ..Default::default()
                    },
                    None,
                )?;
                self.rt.DrawGeometry(&path, &brush, 3.5, &style);
            }
        }
        Ok(())
    }
    fn countdown(&mut self, m: &Model) -> Result<()> {
        use super::timer::{LIMITS, MID, ROW};
        let t = &m.timer;
        let finished = t.phase == Phase::Finished;
        if t.phase == Phase::Setting {
            for (i, (minutes, label)) in [(5, "5 分钟"), (15, "15 分钟"), (25, "25 分钟")].into_iter().enumerate() {
                self.button(
                    Action::Preset(minutes),
                    label,
                    r(138. + i as f32 * 68., 9., 60., 26.),
                    t.duration() == i64::from(minutes) * 60_000,
                    12.,
                )?;
            }
        } else if t.can_extend() {
            self.button(Action::AddMinute, "+1 分钟", r(266., 9., 76., 26.), true, 13.)?;
        }
        if finished {
            self.timer_button(76., Action::Done, true)?;
        } else {
            self.timer_button(76., Action::Cancel, true)?;
        }
        match t.phase {
            Phase::Setting => {
                self.fill(
                    r(136., MID - 23., 336., 46.),
                    11.,
                    Rgba::from_argb(0xff262628),
                )?;
                for (col, unit) in ["小时", "分钟", "秒"].into_iter().enumerate() {
                    let center = 192. + 112. * col as f32;
                    let a = Action::Wheel(col);
                    let hover = if self.w.focus == Some(self.hits.len()) { 1. } else { self.w.hover_motion.amount(a) };
                    if hover > 0. {
                        let tint = Rgba { a: (TRACK.a as f32 * hover) as u8, ..TRACK };
                        self.fill(r(center - 55., MID - 23., 110., 46.), 10., tint)?;
                    }
                    self.hits.push((r(center - 56., 44., 112., 148.), a));
                    for k in -3..=3 {
                        let dy = k as f32 * ROW + self.w.wheels.offset[col];
                        if dy.abs() > 70. {
                            continue;
                        }
                        let fade = (dy.abs() / ROW).min(1.);
                        let shade =
                            ((255. - fade * 113.) * ((70. - dy.abs()) / 26.).min(1.)) as u32;
                        let color = Rgba::from_argb(0xff000000 | shade * 0x10101);
                        let value = (t.digits[col] + k).rem_euclid(LIMITS[col]);
                        self.digits(
                            &format!("{value:02}"),
                            center - 15.,
                            MID + dy,
                            (40. - fade * 12.).round(),
                            color,
                        )?;
                    }
                    self.label(
                        unit,
                        r(center + 11., MID - 19., 40., 40.),
                        15.,
                        PAL.ink,
                        false,
                    )?;
                }
                self.timer_button(532., Action::Start, t.duration() > 0)?;
            }
            phase => {
                let left = t.left(clock::tick_ms()).unwrap_or_default();
                let paused = matches!(phase, Phase::Paused(_));
                let title = if finished {
                    "计时结束"
                } else if paused {
                    "已暂停"
                } else {
                    "倒计时"
                };
                self.label(title, r(170., 48., 268., 26.), 16., AMBER, false)?;
                self.digits(&Countdown::format(left, true), CENTER, 116., 58., PAL.ink)?;
                self.fill(r(194., 164., 220., 4.), 2., TRACK)?;
                let progress = if finished {
                    1.
                } else {
                    left as f32 / t.duration().max(1) as f32
                };
                if progress > 0. {
                    self.fill(r(194., 164., 220. * progress, 4.), 2., AMBER)?;
                }
                let a = if finished {
                    Action::Restart
                } else if paused {
                    Action::Resume
                } else {
                    Action::Pause
                };
                self.timer_button(532., a, true)?;
            }
        }
        Ok(())
    }
}

impl Canvas<'_> {
    fn rounded_glyph(&self, text: &str, rect: Rect, size: f32, color: Rgba) -> Result<bool> {
        use windows::Win32::Graphics::Direct2D::Common::*;
        let code = text.chars().next().unwrap_or_default() as u32;
        let x = (rect.left + rect.right) * 0.5;
        let y = (rect.top + rect.bottom) * 0.5;
        let scale = size / 24.;
        let p = |dx: f32, dy: f32| crate::device::pt(x + dx * scale, y + dy * scale);
        let block = |dx: f32, dy: f32, w: f32, h: f32, rad: f32| {
            self.fill(
                r(x + dx * scale, y + dy * scale, w * scale, h * scale),
                rad * scale,
                color,
            )
        };
        match code {
            0xe769 if size < 20. => {
                for dx in [-9., 3.] {
                    block(dx, -10., 6., 20., 2.)?;
                }
                return Ok(true);
            }
            0xe768 | 0xe769 => {
                self.timer_icon(
                    x,
                    y,
                    if code == 0xe768 {
                        Action::Start
                    } else {
                        Action::Pause
                    },
                    color,
                )?;
                return Ok(true);
            }
            0xe8d6 => {
                for (left, top) in [(-6., 6.), (7., 3.)] {
                    block(left - 6., top - 3., 7., 6., 3.)?;
                    block(left - 1., top - 13., 2., 13., 1.)?;
                }
            }
            0xe80f | 0xe8b7 | 0xe916 | 0xe70e | 0xe76b | 0xe76c | 0xe711 | 0xe767 | 0xe74f
            | 0xe892 | 0xe893 | 0xed3c | 0xed3d => (),
            _ => return Ok(false),
        }
        unsafe {
            let brush = self.rt.CreateSolidColorBrush(&d2d_color(color), None)?;
            let path = self.dev.d2d_factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            let line = |points: &[windows_numerics::Vector2]| {
                sink.BeginFigure(points[0], D2D1_FIGURE_BEGIN_HOLLOW);
                sink.AddLines(&points[1..]);
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
            };
            let curve = |point1, point2, point3| {
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1,
                    point2,
                    point3,
                })
            };
            let mut filled = false;
            match code {
                0xe80f => {
                    line(&[p(-10., -1.), p(0., -10.), p(10., -1.)]);
                    line(&[
                        p(-8., -2.),
                        p(-8., 9.),
                        p(-2.5, 9.),
                        p(-2.5, 2.),
                        p(2.5, 2.),
                        p(2.5, 9.),
                        p(8., 9.),
                        p(8., -2.),
                    ]);
                }
                0xe8b7 => {
                    sink.BeginFigure(p(-10., -5.), D2D1_FIGURE_BEGIN_HOLLOW);
                    sink.AddLine(p(-10., -6.));
                    curve(p(-10., -11.), p(-4., -10.), p(-2., -7.));
                    sink.AddLine(p(7., -7.));
                    curve(p(10., -7.), p(10., -6.), p(10., -3.));
                    sink.AddLine(p(10., 5.));
                    curve(p(10., 8.), p(9., 8.), p(7., 8.));
                    sink.AddLine(p(-7., 8.));
                    curve(p(-10., 8.), p(-10., 7.), p(-10., 5.));
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    line(&[p(-10., -3.), p(10., -3.)]);
                }
                0xe916 => {
                    let ring = D2D1_ELLIPSE {
                        point: p(0., 2.),
                        radiusX: 8. * scale,
                        radiusY: 8. * scale,
                    };
                    self.rt.DrawEllipse(&ring, &brush, 2.1 * scale, None);
                    line(&[p(-3., -10.), p(3., -10.)]);
                    line(&[p(0., -10.), p(0., -6.)]);
                    line(&[p(6., -4.), p(8., -6.)]);
                    line(&[p(0., 2.), p(3., -1.)]);
                }
                0xe70e => line(&[p(-8., 4.), p(0., -4.), p(8., 4.)]),
                0xe711 => {
                    line(&[p(-6., -6.), p(6., 6.)]);
                    line(&[p(6., -6.), p(-6., 6.)]);
                }
                0xe76b | 0xe76c => {
                    let d = if code == 0xe76b { -1. } else { 1. };
                    line(&[p(-4. * d, -8.), p(4. * d, 0.), p(-4. * d, 8.)]);
                }
                0xe767 | 0xe74f => {
                    line(&[
                        p(-10., -4.),
                        p(-6., -4.),
                        p(0., -9.),
                        p(0., 9.),
                        p(-6., 4.),
                        p(-10., 4.),
                        p(-10., -4.),
                    ]);
                    if code == 0xe74f {
                        line(&[p(4., -3.), p(10., 3.)]);
                        line(&[p(10., -3.), p(4., 3.)]);
                    } else {
                        for f in [0.55, 1.] {
                            sink.BeginFigure(p(7. * f, -8. * f), D2D1_FIGURE_BEGIN_HOLLOW);
                            curve(p(12. * f, -4. * f), p(12. * f, 4. * f), p(7. * f, 8. * f));
                            sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        }
                    }
                }
                0xe892 | 0xe893 => {
                    let d = if code == 0xe892 { -1. } else { 1. };
                    block(8. * d - 1.8, -9., 3.6, 18., 1.8)?;
                    sink.BeginFigure(p(-9. * d, -7.), D2D1_FIGURE_BEGIN_FILLED);
                    curve(p(-9. * d, -9.), p(-8. * d, -10.), p(-6. * d, -8.5));
                    sink.AddLine(p(5. * d, -1.8));
                    curve(p(7. * d, -0.7), p(7. * d, 0.7), p(5. * d, 1.8));
                    sink.AddLine(p(-6. * d, 8.5));
                    curve(p(-8. * d, 10.), p(-9. * d, 9.), p(-9. * d, 7.));
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    filled = true;
                }
                0xed3c | 0xed3d => {
                    let d = if code == 0xed3c { -1. } else { 1. };
                    sink.BeginFigure(p(-9. * d, 3.), D2D1_FIGURE_BEGIN_HOLLOW);
                    curve(p(-11. * d, -4.), p(-6. * d, -8.), p(0., -8.));
                    sink.AddLine(p(6. * d, -8.));
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    line(&[p(3. * d, -11.5), p(7. * d, -8.), p(3. * d, -4.5)]);
                    self.label(
                        if d < 0. { "10" } else { "30" },
                        r(x - 9., y - 4., 18., 15.),
                        10.,
                        color,
                        false,
                    )?;
                }
                0xe8d6 => line(&[p(-6., -7.), p(7., -10.)]),
                _ => unreachable!(),
            }
            sink.Close()?;
            if filled {
                self.rt.FillGeometry(&path, &brush, None);
            } else {
                let style = self.dev.d2d_factory.CreateStrokeStyle(
                    &D2D1_STROKE_STYLE_PROPERTIES1 {
                        startCap: D2D1_CAP_STYLE_ROUND,
                        endCap: D2D1_CAP_STYLE_ROUND,
                        lineJoin: D2D1_LINE_JOIN_ROUND,
                        ..Default::default()
                    },
                    None,
                )?;
                self.rt
                    .DrawGeometry(&path, &brush, (2.25 * scale).max(1.45), &style);
            }
        }
        Ok(true)
    }
}
