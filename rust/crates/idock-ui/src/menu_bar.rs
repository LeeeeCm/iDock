use idock_core::preferences::DesktopPreferences;
use idock_glass::contrast::{LOCAL_DARK_INK, LOCAL_LIGHT_INK, sample_local_dark};
use idock_glass::palette::ThemePalette;
use std::collections::HashMap;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{
    D2D1_CAP_STYLE_ROUND, D2D1_LINE_JOIN_ROUND, D2D1_STROKE_STYLE_PROPERTIES1, ID2D1Bitmap,
    ID2D1RenderTarget, ID2D1StrokeStyle,
};
use windows_core::Result;

use crate::device::{FontFace, FontWeight, GraphicsDevice, d2d_color, pt};
use crate::vector_art;
use crate::widgets;

pub const MENU_BAR_HEIGHT_DIP: f32 = 31.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MenuBarHit {
    Home,
    CurrentApp,
    AppHeading(usize),
    Files,
    View,
    Windows,
    Desktop,
    Tray,
    Battery,
    Network,
    Volume,
    Search,
    ControlCenter,
    Clock,
}

fn split_distances(items: &[(MenuBarHit, D2D_RECT_F, String)], width: f32, progress: f32) -> (f32, f32) {
    if progress <= 0. { return (0., 0.); }
    let mut left = 0f32;
    let mut right = 0f32;
    for (_, r, _) in items {
        if r.left + r.right < width { left = left.max(r.right); }
        else { right = right.max(width - r.left); }
    }
    (left * progress, right * progress)
}

#[derive(Debug, Clone)]
pub struct MenuBarState {
    pub prefs: DesktopPreferences,
    pub system_light: bool,
    pub high_contrast: bool,
    pub dark_ink: Option<bool>,
    pub front_name: String,
    pub app_headings: Vec<String>,
    pub battery_percent: Option<u8>,
    pub battery_charging: bool,
    pub battery_saver: bool,
    pub wifi_online: Option<bool>,
    pub volume_muted: bool,
    pub tray_open: bool,
    pub clock_text: String,
    pub hovered: Option<MenuBarHit>,
    pub active_hit: Option<MenuBarHit>,
    pub local_dark: HashMap<MenuBarHit, bool>,
}

impl Default for MenuBarState {
    fn default() -> Self {
        Self {
            prefs: DesktopPreferences::default(),
            system_light: false,
            high_contrast: false,
            dark_ink: None,
            front_name: "桌面".into(),
            app_headings: Vec::new(),
            battery_percent: None,
            battery_charging: false,
            battery_saver: false,
            wifi_online: Some(true),
            volume_muted: false,
            tray_open: false,
            clock_text: "12月30日 周三  16:00".into(),
            hovered: None,
            active_hit: None,
            local_dark: HashMap::new(),
        }
    }
}

impl MenuBarState {
    pub fn palette(&self) -> ThemePalette {
        if let Some(dark) = self.dark_ink {
            return ThemePalette::glass_ink(dark, true);
        }
        if self.system_light && !self.high_contrast {
            ThemePalette::LIGHT
        } else {
            ThemePalette::DARK
        }
    }

    pub fn layout_hits(&self, dev: &GraphicsDevice, width: f32) -> Vec<(MenuBarHit, D2D_RECT_F, String)> {
        let mut items = Vec::new();
        let top = 3.0f32;
        let bottom = MENU_BAR_HEIGHT_DIP - 3.0;
        let pad = 9.0f32;

        // Left side
        let mut x = 11.0f32;
        items.push((
            MenuBarHit::Home,
            D2D_RECT_F { left: x, top, right: x + 47.0, bottom },
            String::new(),
        ));
        x += 47.0;

        let bold_fmt = dev.ui_format(13.0, FontWeight::Bold).ok();
        let norm_fmt = dev.ui_format(13.0, FontWeight::Normal).ok();
        let front_max = (width - 620.0).clamp(64.0, 192.0);
        let front_w = bold_fmt
            .as_ref()
            .map(|f| dev.measure_text(&self.front_name, f, front_max, 25.0).0)
            .unwrap_or(48.0)
            .min(front_max)
            + pad * 2.0;
        items.push((
            MenuBarHit::CurrentApp,
            D2D_RECT_F { left: x, top, right: x + front_w, bottom },
            self.front_name.clone(),
        ));
        x += front_w;

        let max_headings = (((width - 760.0) / 90.0).floor().max(0.0) as usize).min(10);
        for (i, title) in self.app_headings.iter().take(max_headings).enumerate() {
            let tw = norm_fmt
                .as_ref()
                .map(|f| dev.measure_text(title, f, 68.0, 25.0).0)
                .unwrap_or(36.0)
                .min(68.0)
                + pad * 2.0;
            items.push((
                MenuBarHit::AppHeading(i),
                D2D_RECT_F { left: x, top, right: x + tw, bottom },
                title.clone(),
            ));
            x += tw;
        }

        let static_menus: &[(MenuBarHit, &str)] = if width < 710.0 {
            &[
                (MenuBarHit::Files, "文件"),
                (MenuBarHit::View, "显示"),
                (MenuBarHit::Windows, "窗口"),
            ]
        } else {
            &[
                (MenuBarHit::Files, "文件"),
                (MenuBarHit::View, "显示"),
                (MenuBarHit::Windows, "窗口"),
                (MenuBarHit::Desktop, "桌面"),
            ]
        };
        for &(hit, label) in static_menus {
            let tw = norm_fmt
                .as_ref()
                .map(|f| dev.measure_text(label, f, 80.0, 25.0).0)
                .unwrap_or(28.0)
                + pad * 2.0;
            items.push((
                hit,
                D2D_RECT_F { left: x, top, right: x + tw, bottom },
                label.to_string(),
            ));
            x += tw;
        }

        // Right side (right-to-left)
        let mut rx = width - 11.0;
        let med_fmt = dev.ui_format(13.0, FontWeight::Medium).ok();
        let clock_w = med_fmt
            .as_ref()
            .map(|f| dev.measure_text(&self.clock_text, f, 220.0, 25.0).0)
            .unwrap_or(112.0)
            + pad * 2.0;
        items.push((
            MenuBarHit::Clock,
            D2D_RECT_F { left: rx - clock_w, top, right: rx, bottom },
            self.clock_text.clone(),
        ));
        rx -= clock_w;

        let push_icon = |items: &mut Vec<(MenuBarHit, D2D_RECT_F, String)>, rx: &mut f32, hit: MenuBarHit, w: f32, glyph: &str| {
            items.push((
                hit,
                D2D_RECT_F { left: *rx - w, top, right: *rx, bottom },
                glyph.to_string(),
            ));
            *rx -= w;
        };

        push_icon(&mut items, &mut rx, MenuBarHit::ControlCenter, 36.0, "");
        push_icon(&mut items, &mut rx, MenuBarHit::Search, 34.0, "\u{E721}");
        push_icon(
            &mut items,
            &mut rx,
            MenuBarHit::Volume,
            34.0,
            if self.volume_muted { "\u{E74F}" } else { "\u{E767}" },
        );
        let net_glyph = match self.wifi_online {
            Some(true) => "\u{E701}",
            Some(false) => "\u{F384}",
            None => "\u{E774}",
        };
        push_icon(&mut items, &mut rx, MenuBarHit::Network, 34.0, net_glyph);

        if let Some(pct) = self.battery_percent {
            let txt = format!("{pct}%");
            let tw = norm_fmt
                .as_ref()
                .map(|f| dev.measure_text(&txt, f, 60.0, 25.0).0)
                .unwrap_or(32.0)
                + 32.0
                + pad * 2.0;
            items.push((
                MenuBarHit::Battery,
                D2D_RECT_F { left: rx - tw, top, right: rx, bottom },
                txt,
            ));
            rx -= tw;
        }

        push_icon(&mut items, &mut rx, MenuBarHit::Tray, 34.0, "");
        if self.prefs.island != idock_core::preferences::IslandStyle::Off {
            // Reserve the widest compact activity, keeping the tray reachable on small displays.
            let half = width * 0.5;
            let gap = crate::runtime::island::compact_width(width) * 0.5 + 6.0;
            if rx < half + gap {
                for optional in [MenuBarHit::Battery, MenuBarHit::Network, MenuBarHit::Volume, MenuBarHit::Search, MenuBarHit::Clock] {
                    if rx >= half + gap { break; }
                    if let Some(i) = items.iter().position(|t| t.0 == optional) {
                        let (_, r, _) = items.remove(i);
                        let dx = r.right - r.left;
                        for (_, rect, _) in &mut items[i..] {
                            rect.left += dx;
                            rect.right += dx;
                        }
                        rx += dx;
                    }
                }
            }
            items.retain(|(hit,rect,_)| match hit {
                MenuBarHit::CurrentApp | MenuBarHit::AppHeading(_) | MenuBarHit::Files |
                MenuBarHit::View | MenuBarHit::Windows | MenuBarHit::Desktop => rect.right <= half-gap,
                _ => true,
            });
        }
        items
    }

    /// Updates per-control local contrast (`3x7` grid with `112/130` hysteresis) from the latest
    /// live glass pixels so left & right MenuBar controls adapt independently across split wallpapers.
    pub fn update_local_contrast(
        &mut self,
        dev: &GraphicsDevice,
        width: f32,
        pixels: &[u32],
        pixel_w: usize,
        pixel_h: usize,
    ) {
        if self.high_contrast {
            self.local_dark.clear();
            return;
        }
        for (hit, rect, _) in self.layout_hits(dev, width) {
            let cx = ((rect.left + rect.right) * 0.5) as f64;
            let cy = ((rect.top + rect.bottom) * 0.5) as f64;
            let ew = (rect.right - rect.left) as f64;
            let eh = (rect.bottom - rect.top) as f64;
            let prev = self.local_dark.get(&hit).copied();
            let dark = sample_local_dark(
                pixels,
                pixel_w,
                pixel_h,
                width as f64,
                MENU_BAR_HEIGHT_DIP as f64,
                cx,
                cy,
                ew,
                eh,
                prev,
            );
            self.local_dark.insert(hit, dark);
        }
    }

    pub fn render(
        &self,
        dev: &GraphicsDevice,
        rt: &ID2D1RenderTarget,
        width: f32,
        _live_bmp: Option<&ID2D1Bitmap>,
    ) -> Result<()> {
        self.render_split(dev, rt, width, 0.0)
    }

    pub fn render_split(&self, dev: &GraphicsDevice, rt: &ID2D1RenderTarget, width: f32, progress: f32) -> Result<()> {
        // Translate each group as a unit, using its real extent rather than half the screen.
        let items = self.layout_hits(dev, width);
        let (left, right) = split_distances(&items, width, progress);
        // The menu is always transparent. Its samples are for text contrast only.
        let base_pal = self.palette();
        for (hit, mut rect, label) in items {
            let dx = if rect.left + rect.right < width { -left } else { right };
            rect.left += dx;
            rect.right += dx;
            if rect.right <= 0. || rect.left >= width { continue; }
            let mut pal = base_pal;
            if !self.high_contrast && let Some(&dark) = self.local_dark.get(&hit)
            {
                pal = ThemePalette::glass_ink(dark, true);
                pal.ink = if dark { LOCAL_DARK_INK } else { LOCAL_LIGHT_INK };
            }
            let hover_alpha = if self.hovered == Some(hit) { 1.0 } else { 0.0 };
            let active_bg = if self.active_hit == Some(hit) {
                Some(pal.selection)
            } else {
                None
            };
            match hit {
                MenuBarHit::Home => {
                    widgets::draw_tool_button(
                        dev, rt, rect, "", 13.0, FontWeight::Normal, FontFace::Ui, pal.ink, pal.hover, active_bg, hover_alpha, 8.0,
                    )?;
                    let cx = (rect.left + rect.right) * 0.5;
                    let cy = (rect.top + rect.bottom) * 0.5;
                    vector_art::draw_idock_mark(
                        rt,
                        D2D_RECT_F { left: cx - 14.5, top: cy - 5.0, right: cx + 14.5, bottom: cy + 5.0 },
                        pal.ink,
                    )?;
                }
                MenuBarHit::ControlCenter => {
                    widgets::draw_tool_button(
                        dev, rt, rect, "", 13.0, FontWeight::Normal, FontFace::Ui, pal.ink, pal.hover, active_bg, hover_alpha, 8.0,
                    )?;
                    let cx = (rect.left + rect.right) * 0.5;
                    let cy = (rect.top + rect.bottom) * 0.5;
                    vector_art::draw_menubar_cc_icon(
                        rt,
                        D2D_RECT_F { left: cx - 9.0, top: cy - 7.5, right: cx + 9.0, bottom: cy + 7.5 },
                        pal.ink,
                        pal.cutout,
                    )?;
                }
                MenuBarHit::Tray => {
                    widgets::draw_tool_button(
                        dev, rt, rect, "", 13.0, FontWeight::Normal, FontFace::Ui, pal.ink, pal.hover, active_bg, hover_alpha, 8.0,
                    )?;
                    let cx = (rect.left + rect.right) * 0.5;
                    let cy = (rect.top + rect.bottom) * 0.5;
                    let dy = if self.tray_open { -2.5 } else { 2.5 };
                    let brush = unsafe { rt.CreateSolidColorBrush(&d2d_color(pal.ink), None)? };
                    let style: ID2D1StrokeStyle = unsafe {
                        dev.d2d_factory.CreateStrokeStyle(
                            &D2D1_STROKE_STYLE_PROPERTIES1 {
                                startCap: D2D1_CAP_STYLE_ROUND,
                                endCap: D2D1_CAP_STYLE_ROUND,
                                lineJoin: D2D1_LINE_JOIN_ROUND,
                                ..Default::default()
                            },
                            None,
                        )?.into()
                    };
                    unsafe {
                        rt.DrawLine(pt(cx - 5.0, cy - dy), pt(cx, cy + dy), &brush, 1.7, &style);
                        rt.DrawLine(pt(cx, cy + dy), pt(cx + 5.0, cy - dy), &brush, 1.7, &style);
                    }
                }
                MenuBarHit::Battery => {
                    widgets::draw_tool_button(
                        dev, rt, rect, "", 13.0, FontWeight::Normal, FontFace::Ui, pal.ink, pal.hover, active_bg, hover_alpha, 8.0,
                    )?;
                    let txt_rect = D2D_RECT_F {
                        left: rect.left + 8.0,
                        top: rect.top,
                        right: rect.right - 34.0,
                        bottom: rect.bottom,
                    };
                    widgets::draw_tool_button(
                        dev, rt, txt_rect, &label, 13.0, FontWeight::Normal, FontFace::Ui, pal.ink, pal.hover, None, 0.0, 0.0,
                    )?;
                    let cy = (rect.top + rect.bottom) * 0.5;
                    vector_art::draw_battery_icon(
                        rt,
                        D2D_RECT_F { left: rect.right - 33.0, top: cy - 6.0, right: rect.right - 7.0, bottom: cy + 6.0 },
                        self.battery_percent.unwrap_or(100),
                        self.battery_charging,
                        self.battery_saver,
                        pal.ink,
                        pal.cutout,
                    )?;
                }
                MenuBarHit::Network | MenuBarHit::Volume | MenuBarHit::Search => {
                    widgets::draw_tool_button(
                        dev, rt, rect, &label, 15.0, FontWeight::Normal, FontFace::Symbol, pal.ink, pal.hover, active_bg, hover_alpha, 8.0,
                    )?;
                }
                MenuBarHit::CurrentApp => {
                    widgets::draw_tool_button(
                        dev, rt, rect, &label, 13.0, FontWeight::Bold, FontFace::Ui, pal.ink, pal.hover, active_bg, hover_alpha, 8.0,
                    )?;
                }
                MenuBarHit::Clock => {
                    widgets::draw_tool_button(
                        dev, rt, rect, &label, 13.0, FontWeight::Medium, FontFace::Ui, pal.ink, pal.hover, active_bg, hover_alpha, 8.0,
                    )?;
                }
                _ => {
                    widgets::draw_tool_button(
                        dev, rt, rect, &label, 13.0, FontWeight::Normal, FontFace::Ui, pal.ink, pal.hover, active_bg, hover_alpha, 8.0,
                    )?;
                }
            }
        }
        Ok(())
    }
}
