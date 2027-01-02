use idock_core::chinese_dates::{chinese_date_for, weekday_sun0};
use idock_core::layout::DockEdge;
use idock_core::preferences::{DesktopPreferences, Finish, MenuHiding, PanelTone};
use idock_glass::palette::{Rgba, ThemePalette};
use idock_win32::programs::CatalogEntry;
use idock_win32::session::{BatteryStatus, SessionAction};
use idock_win32::shell_artwork::IconBitmap;
use idock_win32::tray::TrayItem;
use idock_win32::wlan::WirelessNetwork;
use std::collections::HashMap;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_OPEN, D2D_RECT_F, D2D_SIZE_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_SMALL, D2D1_CAP_STYLE_ROUND, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES1,
    D2D1_SWEEP_DIRECTION_CLOCKWISE, ID2D1Bitmap, ID2D1Factory1, ID2D1RenderTarget,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
};
use windows_core::Result;

use crate::device::{FontFace, FontWeight, GraphicsDevice, d2d_color, pt};
use crate::dock_window::draw_icon_bitmap;
use crate::glass_renderer::{GlassDrawParams, draw_glass_panel};
use crate::ime::SearchInputState;
use crate::motion_fx::{ContentSlideAnim, paint_content_slide};
use crate::vector_art;
use crate::widgets;
mod search;
mod commands;
pub use commands::SearchAction;

pub(crate) fn matches_name(label: &str, lowercase_query: &str) -> bool {
    let name = label.to_lowercase();
    name.contains(lowercase_query) || (name.contains(char::is_whitespace)
        && name.split_whitespace().collect::<String>().contains(lowercase_query))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsSection {
    Appearance,
    Windows,
    Behavior,
    Details,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsHit {
    Close,
    Tab(SettingsSection),
    Finish(Finish),
    Edge(DockEdge),
    Tone(PanelTone),
    SliderIconSize,
    SliderRoundness,
    SliderRefraction,
    SliderSpacing,
    SliderZoom,
    SliderResponse,
    Toggle(&'static str),
    MenuHide(MenuHiding),
    Island(idock_core::preferences::IslandStyle),
    CheckUpdates,
    RestoreDefaults,
    OpenTray,
    Preferences,
    Quit,
}

pub struct SettingsPanelState {
    pub section: SettingsSection,
    pub switches: std::collections::HashMap<&'static str, (idock_core::motion::Spring, bool)>,
    pub tab_position: Option<idock_core::motion::Spring>,
    pub scroll_y: f32,
    pub hover_motion: crate::motion_fx::HoverMotion<SettingsHit>,
    pub hovered: Option<SettingsHit>,
    pub hits: Vec<(SettingsHit, D2D_RECT_F)>,
    pub content_anim: ContentSlideAnim,
    pub login_enabled: bool,
    pub login_editable: bool,
    pub update_status: String,
    pub update_action_label: String,
    pub update_busy: bool,
    pub preview_mode: bool,
    pub replacing: bool,
}

impl Default for SettingsPanelState {
    fn default() -> Self {
        Self {
            switches: Default::default(),
            tab_position: None,
            section: SettingsSection::Appearance,
            scroll_y: 0.0,
            hover_motion: Default::default(),
            hovered: None,
            hits: Vec::new(),
            content_anim: ContentSlideAnim::default(),
            login_enabled: false,
            login_editable: false,
            update_status: format!("iDock {}", idock_core::update::SemVer::CURRENT),
            update_action_label: "检查更新".into(),
            update_busy: false,
            preview_mode: false,
            replacing: false,
        }
    }
}

impl SettingsSection {
    pub fn order(self) -> i32 {
        match self {
            Self::Appearance => 0,
            Self::Windows => 1,
            Self::Behavior => 2,
            Self::Details => 3,
        }
    }
}

impl SettingsPanelState {
    pub(crate) fn step_controls(&mut self, dt: f64, reduced: bool) -> bool {
        let mut moving = false;
        let mut advance = |spring: &mut idock_core::motion::Spring, target: f64| {
            moving |= spring.position != target || spring.velocity != 0.;
            if reduced {
                *spring = idock_core::motion::Spring::new(target);
            } else {
                moving |= spring.step(target, dt, 38.);
            }
        };
        for (spring, checked) in self.switches.values_mut() {
            advance(spring, if *checked { 1. } else { 0. });
        }
        if let Some(tab) = &mut self.tab_position {
            advance(tab, self.section.order() as f64);
        }
        moving
    }

    pub const WIDTH: f32 = 408.0;
    pub const HEIGHT: f32 = 576.0;

    pub fn render(
        &mut self,
        dev: &GraphicsDevice,
        rt: &ID2D1RenderTarget,
        prefs: &DesktopPreferences,
        system_light: bool,
        high_contrast: bool,
        dark_ink: Option<bool>,
        live_bmp: Option<&ID2D1Bitmap>,
    ) -> Result<()> {
        self.hits.clear();
        let pad = 16.0f32;
        let sheet = D2D_RECT_F {
            left: pad,
            top: pad,
            right: pad + Self::WIDTH,
            bottom: pad + Self::HEIGHT,
        };
        let corner = 9.0 + prefs.roundness as f32 * 0.165;
        let light_panel = prefs.is_light_panel(system_light);
        let pal = if let Some(dark) = dark_ink {
            ThemePalette::glass_ink(dark, true)
        } else if light_panel {
            ThemePalette::LIGHT
        } else {
            ThemePalette::DARK
        };

        draw_glass_panel(
            &dev.d2d_factory,
            rt,
            &GlassDrawParams {
                bounds: sheet,
                corner_radius: corner,
                shadow_radius: 14.0,
                finish: prefs.finish,
                dense: true,
                panel: true,
                flat: false,
                light_panel,
                high_contrast,
                live_bitmap: live_bmp,
                rim: None,
                glint: None,
            },
        )?;

        let x0 = sheet.left + 18.0;
        let x1 = sheet.right - 18.0;
        let content_w = x1 - x0;
        let mut y = sheet.top + 18.0;

        // Header
        draw_text_aligned(
            dev,
            rt,
            "iDock 设置",
            D2D_RECT_F { left: x0 + 2.0, top: y, right: x1 - 36.0, bottom: y + 28.0 },
            18.0,
            FontWeight::SemiBold,
            pal.ink,
            DWRITE_TEXT_ALIGNMENT_LEADING,
        )?;
        let close_r = D2D_RECT_F { left: x1 - 30.0, top: y, right: x1, bottom: y + 28.0 };
        self.push_button(dev, rt, SettingsHit::Close, close_r, "\u{E711}", 12.0, FontWeight::Normal, FontFace::Symbol, &pal, None)?;
        y += 38.0;

        // 4 section tabs
        let tabs = [
            (SettingsSection::Appearance, "外观"),
            (SettingsSection::Windows, "窗口管理"),
            (SettingsSection::Behavior, "交互"),
            (SettingsSection::Details, "更多设置"),
        ];
        let tab_w = content_w / 4.0;
        let track = D2D_RECT_F { left: x0 - 2., top: y - 2., right: x1, bottom: y + 32. };
        widgets::draw_tool_button(dev, rt, track, "", 13., FontWeight::Medium, FontFace::Ui,
            pal.ink, pal.hover, None, 0.5, 10.)?;
        let tab = self.tab_position.get_or_insert_with(|| idock_core::motion::Spring::new(self.section.order() as f64));
        let left = x0 + tab.position as f32 * tab_w;
        widgets::draw_tool_button(dev, rt, D2D_RECT_F {
            left, top: y, right: left + tab_w - 2., bottom: y + 30.,
        }, "", 13., FontWeight::Medium, FontFace::Ui, pal.ink, pal.hover, Some(pal.selection), 0., 8.)?;
        for (i, &(sec, label)) in tabs.iter().enumerate() {
            let r = D2D_RECT_F {
                left: x0 + i as f32 * tab_w,
                top: y,
                right: x0 + (i + 1) as f32 * tab_w - 2.0,
                bottom: y + 30.0,
            };
            let bg = None;
            self.push_button(dev, rt, SettingsHit::Tab(sec), r, label, 13.0, FontWeight::Medium, FontFace::Ui, &pal, bg)?;
        }
        y += 40.0;

        let foot_y = sheet.bottom - 48.0;
        let body_clip = D2D_RECT_F {
            left: sheet.left + 8.0,
            top: y - 4.0,
            right: sheet.right - 8.0,
            bottom: foot_y - 10.0,
        };
        let mut anim = std::mem::take(&mut self.content_anim);
        let section_res = paint_content_slide(rt, body_clip, &mut anim, |rt| {
        match self.section {
            SettingsSection::Appearance => {
                // 4 material tiles with live mini preview
                let finishes = [
                    (Finish::Liquid, "液态玻璃"),
                    (Finish::Frost, "磨砂玻璃"),
                    (Finish::Black, "曜石黑"),
                    (Finish::Clear, "无界"),
                ];
                let tile_w = content_w / 4.0;
                for (i, &(fin, label)) in finishes.iter().enumerate() {
                    let r = D2D_RECT_F {
                        left: x0 + i as f32 * tile_w + 1.0,
                        top: y,
                        right: x0 + (i + 1) as f32 * tile_w - 2.0,
                        bottom: y + 74.0,
                    };
                    let bg = if prefs.finish == fin { Some(pal.selection) } else { None };
                    self.push_button(dev, rt, SettingsHit::Finish(fin), r, "", 13.0, FontWeight::Normal, FontFace::Ui, &pal, bg)?;
                    let thumb = D2D_RECT_F {
                        left: r.left + (r.right - r.left - 70.0) * 0.5,
                        top: r.top + 6.0,
                        right: r.left + (r.right - r.left + 70.0) * 0.5,
                        bottom: r.top + 50.0,
                    };
                    draw_material_thumbnail(rt, thumb, fin, prefs.roundness as f32)?;
                    draw_text_aligned(
                        dev,
                        rt,
                        label,
                        D2D_RECT_F { left: r.left, top: r.top + 52.0, right: r.right, bottom: r.bottom },
                        12.0,
                        FontWeight::Normal,
                        pal.ink,
                        DWRITE_TEXT_ALIGNMENT_CENTER,
                    )?;
                }
                y += 84.0;

                // Dock edge selector
                draw_text_aligned(dev, rt, "停靠位置", D2D_RECT_F { left: x0 + 4.0, top: y, right: x0 + 74.0, bottom: y + 28.0 }, 13.0, FontWeight::Normal, pal.ink, DWRITE_TEXT_ALIGNMENT_LEADING)?;
                let edges = [
                    (DockEdge::Left, "左侧"),
                    (DockEdge::Bottom, "底部"),
                    (DockEdge::Right, "右侧"),
                    (DockEdge::Top, "顶部"),
                ];
                let ew = (content_w - 78.0) / 4.0;
                for (i, &(edge, label)) in edges.iter().enumerate() {
                    let r = D2D_RECT_F {
                        left: x0 + 78.0 + i as f32 * ew,
                        top: y,
                        right: x0 + 78.0 + (i + 1) as f32 * ew - 2.0,
                        bottom: y + 28.0,
                    };
                    let bg = if prefs.edge == edge { Some(pal.selection) } else { None };
                    self.push_button(dev, rt, SettingsHit::Edge(edge), r, label, 13.0, FontWeight::Normal, FontFace::Ui, &pal, bg)?;
                }
                y += 38.0;

                // Sliders
                y = self.draw_slider_row(dev, rt, x0, x1, y, "图标大小", &format!("{}", prefs.icon_size.round() as i32), ((prefs.icon_size - 24.0) / 72.0) as f32, SettingsHit::SliderIconSize, &pal)?;
                y = self.draw_slider_row(dev, rt, x0, x1, y, "圆角弧度", &format!("{}%", prefs.roundness.round() as i32), (prefs.roundness / 100.0) as f32, SettingsHit::SliderRoundness, &pal)?;
                if prefs.finish == Finish::Clear {
                    draw_text_aligned(dev, rt, "面板配色", D2D_RECT_F { left: x0 + 4.0, top: y, right: x0 + 74.0, bottom: y + 28.0 }, 13.0, FontWeight::Normal, pal.ink, DWRITE_TEXT_ALIGNMENT_LEADING)?;
                    let tones = [(PanelTone::System, "自动"), (PanelTone::Mist, "雾白"), (PanelTone::Graphite, "石墨灰")];
                    let tw = (content_w - 78.0) / 3.0;
                    for (i, &(tone, label)) in tones.iter().enumerate() {
                        let r = D2D_RECT_F { left: x0 + 78.0 + i as f32 * tw, top: y, right: x0 + 78.0 + (i + 1) as f32 * tw - 2.0, bottom: y + 28.0 };
                        let bg = if prefs.tone == tone { Some(pal.selection) } else { None };
                        self.push_button(dev, rt, SettingsHit::Tone(tone), r, label, 13.0, FontWeight::Normal, FontFace::Ui, &pal, bg)?;
                    }
                    y += 36.0;
                } else {
                    y = self.draw_slider_row(dev, rt, x0, x1, y, "折射强度", &format!("{}%", prefs.refraction.round() as i32), (prefs.refraction / 100.0) as f32, SettingsHit::SliderRefraction, &pal)?;
                }

                // Switches
                y = self.draw_toggle_row(dev, rt, x0, x1, y, "悬停放大", prefs.magnify, true, "magnify", &pal)?;
                y = self.draw_toggle_row(dev, rt, x0, x1, y, "顶部菜单栏", prefs.top_bar, true, "top_bar", &pal)?;
                y = self.draw_toggle_row(dev, rt, x0, x1, y, "替换 Windows 任务栏", self.replacing, !self.preview_mode, "replace", &pal)?;
                y = self.draw_toggle_row(dev, rt, x0, x1, y, "开机自启动", self.login_enabled, self.login_editable && !self.preview_mode, "login", &pal)?;
                let hint = if self.preview_mode {
                    "预览模式，不接管任务栏，也不保存修改。"
                } else if self.replacing {
                    "按 Ctrl+Alt+Shift+D 恢复系统任务栏。退出 iDock 也会恢复。"
                } else {
                    "仅本次运行生效。替换后可按 Ctrl+Alt+Shift+D 恢复。"
                };
                let mut hcol = pal.ink;
                hcol.a = ((hcol.a as f32) * 0.80).round() as u8;
                draw_text_aligned(dev, rt, hint, D2D_RECT_F { left: x0 + 4.0, top: y + 4.0, right: x1 - 4.0, bottom: y + 36.0 }, 12.0, FontWeight::Normal, hcol, DWRITE_TEXT_ALIGNMENT_LEADING)?;
            }
            SettingsSection::Windows => {
                use idock_core::preferences::IslandStyle;
                draw_text_aligned(dev, rt, "灵动岛", D2D_RECT_F { left:x0+4.0, top:y, right:x0+74.0, bottom:y+30.0 }, 13.0, FontWeight::Normal, pal.ink, DWRITE_TEXT_ALIGNMENT_LEADING)?;
                let w = (content_w - 80.0) / 3.0;
                for (i,(style,label)) in [(IslandStyle::Off,"关闭"), (IslandStyle::Notch,"刘海"), (IslandStyle::Capsule,"胶囊")].into_iter().enumerate() {
                    let left = x0 + 80.0 + i as f32 * w;
                    let rect = D2D_RECT_F {left, top:y, right:left+w-4.0, bottom:y+30.0};
                    self.push_button(dev, rt, SettingsHit::Island(style), rect, label, 13.0, FontWeight::Medium, FontFace::Ui, &pal, (prefs.island == style).then_some(pal.selection))?;
                }
                y += 50.;
                for (key, label, checked, detail) in [
                    ("window_previews", "悬停预览窗口", prefs.window_previews, "指向 Dock 中运行的应用，查看它的窗口。"),
                    ("app_switcher", "Alt + Tab  应用切换", prefs.app_switcher, "按应用分组切换，用上下键展开或收起窗口。"),
                    ("window_overview", "Win + Tab  窗口总览", prefs.window_overview, "同时查看打开的窗口，选择一个回到前台。"),
                    ("stage_manager", "台前调度", prefs.stage_manager, "在屏幕侧边平铺预览，悬停放大并显示应用名。"),
                ] {
                    y = self.draw_toggle_row(dev, rt, x0, x1, y, label, checked, true, key, &pal)?;
                    let muted = Rgba { a: (pal.ink.a as f32 * 0.78) as u8, ..pal.ink };
                    draw_text_aligned(dev, rt, detail, D2D_RECT_F {
                        left: x0 + 6., top: y - 3., right: x1 - 6., bottom: y + 17.,
                    }, 12., FontWeight::Normal, muted, DWRITE_TEXT_ALIGNMENT_LEADING)?;
                    y += 32.;
                }
            }
            SettingsSection::Behavior => {
                y = self.draw_toggle_row(dev, rt, x0, x1, y, "桌面上自动隐藏 Dock", prefs.auto_hide_dock, true, "auto_hide_dock", &pal)?;
                y = self.draw_toggle_row(dev, rt, x0, x1, y, "最大化时隐藏菜单栏", prefs.hide_menu_on_maximize, true, "hide_menu_on_maximize", &pal)?;
                y = self.draw_toggle_row(dev, rt, x0, x1, y, "全屏时允许使用 Dock 和菜单栏", prefs.allow_in_fullscreen, true, "allow_in_fullscreen", &pal)?;
                y = self.draw_toggle_row(dev, rt, x0, x1, y + 6.0, "显示运行指示点", prefs.indicators, true, "indicators", &pal)?;
                y = self.draw_toggle_row(dev, rt, x0, x1, y, "保留最近使用的应用", prefs.recent_apps, true, "recent_apps", &pal)?;
                y = self.draw_toggle_row(dev, rt, x0, x1, y, "使用 Windows 点击方式", prefs.windows_click, true, "windows_click", &pal)?;

                y += 12.0;
                draw_text_aligned(dev, rt, "菜单栏自动隐藏", D2D_RECT_F { left: x0 + 4.0, top: y, right: x1, bottom: y + 22.0 }, 13.0, FontWeight::SemiBold, pal.ink, DWRITE_TEXT_ALIGNMENT_LEADING)?;
                y += 26.0;
                let modes = [
                    (MenuHiding::FullScreen, "仅全屏"),
                    (MenuHiding::Desktop, "仅桌面"),
                    (MenuHiding::Always, "始终"),
                    (MenuHiding::Never, "永不"),
                ];
                let mw = content_w / 2.0;
                for (i, &(mode, label)) in modes.iter().enumerate() {
                    let col = (i % 2) as f32;
                    let row = (i / 2) as f32;
                    let r = D2D_RECT_F {
                        left: x0 + col * mw,
                        top: y + row * 34.0,
                        right: x0 + (col + 1.0) * mw - 4.0,
                        bottom: y + row * 34.0 + 30.0,
                    };
                    let bg = if prefs.menu_hide == mode { Some(pal.selection) } else { None };
                    self.push_button(dev, rt, SettingsHit::MenuHide(mode), r, label, 13.0, FontWeight::Normal, FontFace::Ui, &pal, bg)?;
                }
            }
            SettingsSection::Details => {
                y = self.draw_slider_row(dev, rt, x0, x1, y, "图标间距", &format!("{}", prefs.spacing.round() as i32), ((prefs.spacing - 6.0) / 18.0) as f32, SettingsHit::SliderSpacing, &pal)?;
                y = self.draw_slider_row(dev, rt, x0, x1, y, "放大幅度", &format!("{}%", prefs.zoom.round() as i32), ((prefs.zoom - 10.0) / 90.0) as f32, SettingsHit::SliderZoom, &pal)?;
                y = self.draw_slider_row(dev, rt, x0, x1, y, "响应速度", &format!("{}", prefs.response.round() as i32), ((prefs.response - 38.0) / 62.0) as f32, SettingsHit::SliderResponse, &pal)?;
                y = self.draw_toggle_row(dev, rt, x0, x1, y + 6.0, "iDock 搜索", prefs.search, true, "search", &pal)?;
                y = self.draw_toggle_row(dev, rt, x0, x1, y, "任务视图", prefs.task_view, true, "task_view", &pal)?;
                y = self.draw_toggle_row(dev, rt, x0, x1, y, "回收站", prefs.recycle_bin, true, "recycle_bin", &pal)?;
                y = self.draw_toggle_row(dev, rt, x0, x1, y + 6.0, "低内存模式（软件合成）", prefs.low_memory, true, "low_memory", &pal)?;
                let status = match (dev.hardware, prefs.low_memory) {
                    (true, false) => "当前使用系统合成。切换需重启，软件合成可能降低流畅度。",
                    (true, true) => "当前使用系统合成。重启后改用软件合成，可能降低流畅度。",
                    (false, true) => "软件合成已生效。内存变化因设备而异，可能降低流畅度。",
                    (false, false) => "当前使用软件合成。重启后将优先尝试系统合成。",
                };
                draw_text_aligned(dev, rt, status, D2D_RECT_F {
                    left: x0 + 4., top: y, right: x1, bottom: y + 22.,
                }, 12., FontWeight::Normal, pal.ink, DWRITE_TEXT_ALIGNMENT_LEADING)?;
                y += 24.0;
                draw_text_aligned(dev, rt, &self.update_status, D2D_RECT_F { left: x0 + 4.0, top: y, right: x1 - 106.0, bottom: y + 30.0 }, 12.0, FontWeight::Normal, pal.ink, DWRITE_TEXT_ALIGNMENT_LEADING)?;
                let upd_label = self.update_action_label.clone();
                self.push_button(dev, rt, SettingsHit::CheckUpdates, D2D_RECT_F { left: x1 - 100.0, top: y, right: x1, bottom: y + 30.0 }, &upd_label, 12.5, FontWeight::Medium, FontFace::Ui, &pal, Some(pal.hover))?;
                y += 40.0;
                self.push_button(dev, rt, SettingsHit::RestoreDefaults, D2D_RECT_F { left: x0, top: y, right: x0 + 122.0, bottom: y + 30.0 }, "恢复默认外观", 12.5, FontWeight::Normal, FontFace::Ui, &pal, Some(pal.hover))?;
            }
        }
        Ok(())
        });
        self.content_anim = anim;
        section_res?;

        // Footer bar
        let div_b = unsafe { rt.CreateSolidColorBrush(&d2d_color(pal.hover), None)? };
        unsafe {
            rt.FillRectangle(&D2D_RECT_F { left: x0, top: foot_y - 8.0, right: x1, bottom: foot_y - 7.0 }, &div_b);
        }
        self.push_button(dev, rt, SettingsHit::OpenTray, D2D_RECT_F { left: x0, top: foot_y, right: x0 + 88.0, bottom: foot_y + 32.0 }, "系统托盘", 13.0, FontWeight::Normal, FontFace::Ui, &pal, None)?;
        self.push_button(dev, rt, SettingsHit::Preferences, D2D_RECT_F { left: x0 + 96., top: foot_y, right: x1 - 100., bottom: foot_y + 32. }, "完整偏好设置", 13., FontWeight::Medium, FontFace::Ui, &pal, Some(pal.selection))?;
        self.push_button(dev, rt, SettingsHit::Quit, D2D_RECT_F { left: x1 - 92.0, top: foot_y, right: x1, bottom: foot_y + 32.0 }, "退出 iDock", 13.0, FontWeight::Normal, FontFace::Ui, &pal, None)?;

        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn push_button(
        &mut self,
        dev: &GraphicsDevice,
        rt: &ID2D1RenderTarget,
        hit: SettingsHit,
        rect: D2D_RECT_F,
        label: &str,
        font_size: f32,
        weight: FontWeight,
        face: FontFace,
        pal: &ThemePalette,
        bg: Option<Rgba>,
    ) -> Result<()> {
        self.hits.push((hit, rect));
        let hover = self.hover_motion.amount(hit);
        widgets::draw_tool_button(dev, rt, rect, label, font_size, weight, face, pal.ink, pal.hover, bg, hover, 8.0)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_slider_row(
        &mut self,
        dev: &GraphicsDevice,
        rt: &ID2D1RenderTarget,
        x0: f32,
        x1: f32,
        y: f32,
        label: &str,
        val_text: &str,
        frac: f32,
        hit: SettingsHit,
        pal: &ThemePalette,
    ) -> Result<f32> {
        draw_text_aligned(dev, rt, label, D2D_RECT_F { left: x0 + 4.0, top: y, right: x0 + 74.0, bottom: y + 26.0 }, 13.0, FontWeight::Normal, pal.ink, DWRITE_TEXT_ALIGNMENT_LEADING)?;
        let slider_r = D2D_RECT_F { left: x0 + 78.0, top: y, right: x1 - 44.0, bottom: y + 26.0 };
        self.hits.push((hit, slider_r));
        let scale = 1. + 0.16 * self.hover_motion.amount(hit);
        widgets::draw_slider(rt, slider_r, frac, pal, scale)?;
        draw_text_aligned(dev, rt, val_text, D2D_RECT_F { left: x1 - 42.0, top: y, right: x1, bottom: y + 26.0 }, 13.0, FontWeight::Normal, pal.ink, DWRITE_TEXT_ALIGNMENT_TRAILING)?;
        Ok(y + 34.0)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_toggle_row(
        &mut self,
        dev: &GraphicsDevice,
        rt: &ID2D1RenderTarget,
        x0: f32,
        x1: f32,
        y: f32,
        label: &str,
        checked: bool,
        enabled: bool,
        key: &'static str,
        pal: &ThemePalette,
    ) -> Result<f32> {
        let row_r = D2D_RECT_F { left: x0, top: y, right: x1, bottom: y + 32.0 };
        if enabled {
            self.hits.push((SettingsHit::Toggle(key), row_r));
            let hover = self.hover_motion.amount(SettingsHit::Toggle(key));
            widgets::draw_tool_button(dev, rt, row_r, "", 13., FontWeight::Normal, FontFace::Ui,
                pal.ink, pal.hover, None, hover * 0.72, 8.)?;
        }
        let mut ink = pal.ink;
        if !enabled {
            ink.a = ((ink.a as f32) * 0.56).round() as u8;
        }
        draw_text_aligned(dev, rt, label, D2D_RECT_F { left: x0 + 6.0, top: y, right: x1 - 48.0, bottom: y + 32.0 }, 13.0, FontWeight::Normal, ink, DWRITE_TEXT_ALIGNMENT_LEADING)?;
        let sw_r = D2D_RECT_F { left: x1 - 42.0, top: y + 4.5, right: x1 - 3.0, bottom: y + 27.5 };
        let (knob, target) = self.switches.entry(key).or_insert_with(||
            (idock_core::motion::Spring::new(if checked { 1. } else { 0. }), checked));
        *target = checked;
        widgets::draw_toggle_switch(rt, sw_r, knob.position as f32, enabled)?;
        Ok(y + 33.0)
    }

    pub fn hit_test(&self, x: f32, y: f32) -> Option<(SettingsHit, D2D_RECT_F)> {
        self.hits
            .iter()
            .rev()
            .find(|(_, r)| x >= r.left && x <= r.right && y >= r.top && y <= r.bottom)
            .copied()
    }
}

/// Miniature 70x44 material thumbnail matching `MaterialPreview.xaml`.
pub fn draw_material_thumbnail(
    rt: &ID2D1RenderTarget,
    rect: D2D_RECT_F,
    finish: Finish,
    roundness: f32,
) -> Result<()> {
    let r = (rect.bottom - rect.top) * 0.19;
    unsafe {
        let bg = rt.CreateSolidColorBrush(&d2d_color(Rgba::from_argb(0xFF73_767C)), None)?;
        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect, radiusX: r, radiusY: r }, &bg);
        let fill = match finish {
            Finish::Liquid => Rgba::from_argb(0x6890_B4D8),
            Finish::Frost => Rgba::from_argb(0xD5EF_F3F6),
            Finish::Black => Rgba::from_argb(0xFC10_1113),
            Finish::Clear => Rgba::TRANSPARENT,
        };
        let pill_r = ((rect.bottom - rect.top) * 0.40 * roundness / 200.0).clamp(1.0, 9.0);
        let w = rect.right - rect.left;
        let h = rect.bottom - rect.top;
        let body = D2D_RECT_F {
            left: rect.left + w * 0.043,
            top: rect.top + h * 0.30,
            right: rect.left + w * 0.665,
            bottom: rect.top + h * 0.70,
        };
        let dot = D2D_RECT_F {
            left: rect.left + w * 0.71,
            top: rect.top + h * 0.30,
            right: rect.left + w * 0.96,
            bottom: rect.top + h * 0.70,
        };
        if fill.a > 0 {
            let b = rt.CreateSolidColorBrush(&d2d_color(fill), None)?;
            rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: body, radiusX: pill_r, radiusY: pill_r }, &b);
            rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: dot, radiusX: pill_r, radiusY: pill_r }, &b);
            let border = rt.CreateSolidColorBrush(&d2d_color(Rgba::from_argb(0x90FF_FFFF)), None)?;
            rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: body, radiusX: pill_r, radiusY: pill_r }, &border, 0.7, None);
            rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: dot, radiusX: pill_r, radiusY: pill_r }, &border, 0.7, None);
        }
        // Tiny colorful icons inside preview pill
        let win_b = rt.CreateSolidColorBrush(&d2d_color(Rgba::from_argb(0xFF18_95FF)), None)?;
        let fold_b = rt.CreateSolidColorBrush(&d2d_color(Rgba::from_argb(0xFFFF_BA38)), None)?;
        let ink_b = rt.CreateSolidColorBrush(&d2d_color(if finish == Finish::Frost { Rgba::BLACK } else { Rgba::WHITE }), None)?;
        let iy = rect.top + h * 0.39;
        let isz = h * 0.22;
        rt.FillRectangle(&D2D_RECT_F { left: body.left + 4.0, top: iy, right: body.left + 4.0 + isz, bottom: iy + isz }, &win_b);
        rt.FillRectangle(&D2D_RECT_F { left: body.left + 7.0 + isz, top: iy, right: body.left + 7.0 + isz * 2.0, bottom: iy + isz }, &ink_b);
        rt.FillRectangle(&D2D_RECT_F { left: body.left + 12.0 + isz * 2.0, top: iy, right: body.left + 12.0 + isz * 3.0, bottom: iy + isz }, &fold_b);
        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: dot.left + 4.0, top: iy + 1.0, right: dot.right - 4.0, bottom: iy + isz - 1.0 }, radiusX: 2.0, radiusY: 2.0 }, &ink_b);
    }
    Ok(())
}

// ============================================================================
// BarPanel (Control Center / Wi-Fi / Volume / Battery / Calendar / Tray / Start / Folder / Overflow)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarPage {
    Center,
    Wifi,
    Volume,
    Power,
    Calendar,
    Tray,
    Folder,
    Overflow,
    Start,
    Search,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarHit {
    Back,
    Refresh,
    Dismiss,
    OpenPage(BarPage),
    OpenSettings,
    VolumeSlider,
    VolumeMute,
    WifiNetwork(usize),
    CalendarPrevMonth,
    CalendarNextMonth,
    CalendarDay(i32, u32, u32),
    TrayItem(usize),
    OpenWindowsOverflow,
    CatalogItem(usize),
    SearchTab(usize),
    Command(SearchAction),
    QuickFiles,
    QuickWinSettings,
    QuickDesktop,
    SearchBox,
    ClearSearch,
    PowerAction(SessionAction),
    ConfirmPower,
    CancelPower,
}

pub struct BarPanelState {
    pub page: BarPage,
    pub from_dock: bool,
    pub width: f32,
    pub height: f32,
    pub hover_motion: crate::motion_fx::HoverMotion<BarHit>,
    pub hovered: Option<BarHit>,
    pub hits: Vec<(BarHit, D2D_RECT_F)>,
    pub content_anim: ContentSlideAnim,
    pub volume_level: u8,
    pub volume_muted: bool,
    pub battery: Option<BatteryStatus>,
    pub networks: Vec<WirelessNetwork>,
    pub wifi_loading: bool,
    pub tray_items: Vec<TrayItem>,
    pub tray_loading: bool,
    pub tray_needs_overflow: bool,
    pub catalog_items: Vec<CatalogEntry>,
    pub catalog_icons: HashMap<String, Option<IconBitmap>>,
    pub catalog_loading: bool,
    pub start_scroll: usize,
    pub search_tab: usize,
    pub search_selected: usize,
    pub(crate) timer_block: Option<&'static str>,
    pub search: SearchInputState,
    pub search_rect: D2D_RECT_F,
    pub pending_power: Option<SessionAction>,
    pub cal_year: i32,
    pub cal_month: u32,
    pub cal_selected: (i32, u32, u32),
    pub today: (i32, u32, u32),
    pub clock_time: String,
    pub clock_date: String,
}

impl Default for BarPanelState {
    fn default() -> Self {
        Self {
            page: BarPage::Center,
            from_dock: false,
            width: 366.0,
            height: 440.0,
            hover_motion: Default::default(),
            hovered: None,
            hits: Vec::new(),
            content_anim: ContentSlideAnim::default(),
            volume_level: 50,
            volume_muted: false,
            battery: None,
            networks: Vec::new(),
            wifi_loading: false,
            tray_items: Vec::new(),
            tray_loading: false,
            tray_needs_overflow: false,
            catalog_items: Vec::new(),
            catalog_icons: HashMap::new(),
            catalog_loading: false,
            start_scroll: 0,
            search_tab: 0,
            search_selected: 0,
            timer_block: None,
            search: SearchInputState::new("搜索应用"),
            search_rect: D2D_RECT_F::default(),
            pending_power: None,
            cal_year: 2026,
            cal_month: 12,
            cal_selected: (2026, 12, 30),
            today: (2026, 12, 30),
            clock_time: "16:00".into(),
            clock_date: "12月30日 周三".into(),
        }
    }
}

fn tray_stencil(icon: &IconBitmap, ink: Rgba) -> Option<IconBitmap> {
    if !idock_win32::shell_artwork::is_stencil(icon, 0.9) {
        return None;
    }
    let mut tinted = icon.clone();
    for px in std::sync::Arc::make_mut(&mut tinted.bgra).chunks_exact_mut(4) {
        let alpha = px[3] as u16;
        for (channel, color) in px[..3].iter_mut().zip([ink.b, ink.g, ink.r]) {
            *channel = ((color as u16 * alpha + 127) / 255) as u8;
        }
    }
    Some(tinted)
}

#[test]
fn tray_ink_preserves_alpha_and_colored_art() {
    let mut icon = IconBitmap { width: 2, height: 1, bgra: vec![0,0,0,128, 0,0,0,0].into() };
    let tinted = tray_stencil(&icon, Rgba::WHITE).unwrap();
    assert_eq!(tinted.bgra.as_slice(), & [128,128,128,128, 0,0,0,0]);
    std::sync::Arc::make_mut(&mut icon.bgra)[0] = 128;
    assert!(tray_stencil(&icon, Rgba::WHITE).is_none());
}

impl BarPanelState {
    pub fn heading(&self) -> &'static str {
        match self.page {
            BarPage::Center => "控制中心",
            BarPage::Wifi => "Wi-Fi",
            BarPage::Volume => "声音",
            BarPage::Power => "电池与电源",
            BarPage::Calendar => "日历",
            BarPage::Tray => "系统托盘",
            BarPage::Folder => "文件夹",
            BarPage::Overflow => "更多应用",
            BarPage::Start => "开始",
            BarPage::Search => "搜索应用",
        }
    }

    pub fn render(
        &mut self,
        dev: &GraphicsDevice,
        rt: &ID2D1RenderTarget,
        prefs: &DesktopPreferences,
        system_light: bool,
        high_contrast: bool,
        dark_ink: Option<bool>,
        live_bmp: Option<&ID2D1Bitmap>,
    ) -> Result<()> {
        self.hits.clear();
        let sheet = D2D_RECT_F {
            left: 14.0,
            top: 9.0,
            right: self.width - 14.0,
            bottom: self.height - 17.0,
        };
        let corner = 9.0 + prefs.roundness as f32 * 0.165;
        let light_panel = prefs.is_light_panel(system_light);
        let pal = if let Some(dark) = dark_ink {
            ThemePalette::glass_ink(dark, true)
        } else if light_panel {
            ThemePalette::LIGHT
        } else {
            ThemePalette::DARK
        };

        draw_glass_panel(
            &dev.d2d_factory,
            rt,
            &GlassDrawParams {
                bounds: sheet,
                corner_radius: corner,
                shadow_radius: 20.0,
                finish: prefs.finish,
                dense: true,
                panel: true,
                flat: false,
                light_panel,
                high_contrast,
                live_bitmap: live_bmp,
                rim: None,
                glint: None,
            },
        )?;

        if self.page == BarPage::Search { return self.render_search(dev, rt, &pal); }
        let x0 = sheet.left + 13.0;
        let x1 = sheet.right - 13.0;
        let mut y = sheet.top + 12.0;

        // Top header bar
        let mut title_x = x0 + 5.0;
        if !matches!(self.page, BarPage::Center | BarPage::Start) && self.from_dock {
            let br = D2D_RECT_F { left: x0, top: y, right: x0 + 28.0, bottom: y + 28.0 };
            self.push_btn(dev, rt, BarHit::Back, br, "\u{E76B}", 12.0, FontWeight::Normal, FontFace::Symbol, &pal, None)?;
            title_x = x0 + 32.0;
        }
        draw_text_aligned(dev, rt, self.heading(), D2D_RECT_F { left: title_x, top: y, right: x1 - 62.0, bottom: y + 28.0 }, 16.0, FontWeight::SemiBold, pal.ink, DWRITE_TEXT_ALIGNMENT_LEADING)?;
        let ref_r = D2D_RECT_F { left: x1 - 58.0, top: y, right: x1 - 30.0, bottom: y + 28.0 };
        let dis_r = D2D_RECT_F { left: x1 - 28.0, top: y, right: x1, bottom: y + 28.0 };
        self.push_btn(dev, rt, BarHit::Refresh, ref_r, "\u{E72C}", 12.0, FontWeight::Normal, FontFace::Symbol, &pal, None)?;
        self.push_btn(dev, rt, BarHit::Dismiss, dis_r, "\u{E711}", 11.0, FontWeight::Normal, FontFace::Symbol, &pal, None)?;
        y += 37.0;

        let body_clip = D2D_RECT_F {
            left: sheet.left + 4.0,
            top: y - 4.0,
            right: sheet.right - 4.0,
            bottom: sheet.bottom - 4.0,
        };
        let mut bar_anim = std::mem::take(&mut self.content_anim);
        let page_res = paint_content_slide(rt, body_clip, &mut bar_anim, |rt| {
        match self.page {
            BarPage::Center => {
                // Big clock + lunar date block
                let card = D2D_RECT_F { left: x0, top: y, right: x1, bottom: y + 66.0 };
                self.hits.push((BarHit::OpenPage(BarPage::Calendar), card));
                fill_block(rt, card, &pal)?;
                let hover = self.hover_motion.amount(BarHit::OpenPage(BarPage::Calendar));
                widgets::draw_tool_button(dev, rt, card, "", 13., FontWeight::Normal, FontFace::Ui,
                    pal.ink, pal.hover, None, hover, 13.)?;
                let cdate = chinese_date_for(self.today.0, self.today.1, self.today.2);
                draw_text_aligned(dev, rt, &format!("{}  {}", self.clock_date, self.clock_time), D2D_RECT_F { left: card.left + 12.0, top: card.top + 8.0, right: card.right - 12.0, bottom: card.top + 36.0 }, 19.0, FontWeight::SemiBold, pal.ink, DWRITE_TEXT_ALIGNMENT_LEADING)?;
                let mut sub_col = pal.ink;
                sub_col.a = ((sub_col.a as f32) * 0.80).round() as u8;
                draw_text_aligned(dev, rt, &cdate.summary(), D2D_RECT_F { left: card.left + 12.0, top: card.top + 38.0, right: card.right - 12.0, bottom: card.bottom - 8.0 }, 12.0, FontWeight::Normal, sub_col, DWRITE_TEXT_ALIGNMENT_LEADING)?;
                y += 74.0;

                // Quick tiles: Wi-Fi, Tray, Battery/Power, Settings
                let wifi_label = self
                    .networks
                    .iter()
                    .find(|n| n.connected)
                    .map(|n| format!("Wi-Fi · {}", n.name))
                    .unwrap_or_else(|| "Wi-Fi".into());
                y = self.draw_nav_card(dev, rt, x0, x1, y, &wifi_label, BarHit::OpenPage(BarPage::Wifi), &pal)?;
                if let Some(bat) = self.battery {
                    let b_label = format!(
                        "电池 · {}%{}",
                        bat.percent,
                        if bat.charging { " 充电中" } else { "" }
                    );
                    y = self.draw_nav_card(dev, rt, x0, x1, y, &b_label, BarHit::OpenPage(BarPage::Power), &pal)?;
                }
                y = self.draw_nav_card(dev, rt, x0, x1, y, "系统托盘", BarHit::OpenPage(BarPage::Tray), &pal)?;

                // Inline Volume slider block
                let vcard = D2D_RECT_F { left: x0, top: y, right: x1, bottom: y + 54.0 };
                fill_block(rt, vcard, &pal)?;
                let mute_r = D2D_RECT_F { left: vcard.left + 6.0, top: vcard.top + 11.0, right: vcard.left + 38.0, bottom: vcard.bottom - 11.0 };
                self.push_btn(dev, rt, BarHit::VolumeMute, mute_r, if self.volume_muted { "\u{E74F}" } else { "\u{E767}" }, 15.0, FontWeight::Normal, FontFace::Symbol, &pal, None)?;
                let sr = D2D_RECT_F { left: vcard.left + 40.0, top: vcard.top + 14.0, right: vcard.right - 46.0, bottom: vcard.top + 40.0 };
                self.hits.push((BarHit::VolumeSlider, sr));
                widgets::draw_slider(rt, sr, self.volume_level as f32 / 100.0, &pal, 1. + 0.16 * self.hover_motion.amount(BarHit::VolumeSlider))?;
                draw_text_aligned(dev, rt, &format!("{}%", self.volume_level), D2D_RECT_F { left: vcard.right - 44.0, top: vcard.top + 14.0, right: vcard.right - 8.0, bottom: vcard.top + 40.0 }, 12.5, FontWeight::Normal, pal.ink, DWRITE_TEXT_ALIGNMENT_TRAILING)?;
                y += 62.0;

                let _ = self.draw_nav_card(dev, rt, x0, x1, y, "iDock 设置", BarHit::OpenSettings, &pal)?;
            }
            BarPage::Volume => {
                let vcard = D2D_RECT_F { left: x0, top: y, right: x1, bottom: y + 66.0 };
                fill_block(rt, vcard, &pal)?;
                let mute_r = D2D_RECT_F { left: vcard.left + 8.0, top: vcard.top + 17.0, right: vcard.left + 40.0, bottom: vcard.bottom - 17.0 };
                self.push_btn(dev, rt, BarHit::VolumeMute, mute_r, if self.volume_muted { "\u{E74F}" } else { "\u{E767}" }, 16.0, FontWeight::Normal, FontFace::Symbol, &pal, None)?;
                let sr = D2D_RECT_F { left: vcard.left + 44.0, top: vcard.top + 20.0, right: vcard.right - 48.0, bottom: vcard.top + 46.0 };
                self.hits.push((BarHit::VolumeSlider, sr));
                widgets::draw_slider(rt, sr, self.volume_level as f32 / 100.0, &pal, 1. + 0.16 * self.hover_motion.amount(BarHit::VolumeSlider))?;
                draw_text_aligned(dev, rt, &format!("{}%", self.volume_level), D2D_RECT_F { left: vcard.right - 46.0, top: vcard.top + 20.0, right: vcard.right - 8.0, bottom: vcard.top + 46.0 }, 13.0, FontWeight::Medium, pal.ink, DWRITE_TEXT_ALIGNMENT_TRAILING)?;
            }
            BarPage::Power => {
                let Some(battery) = self.battery.filter(|b| b.has_battery) else {
                    draw_text_aligned(dev, rt, "暂无电池信息", D2D_RECT_F {
                        left: x0, top: y, right: x1, bottom: y + 48.,
                    }, 13., FontWeight::Normal, pal.ink, DWRITE_TEXT_ALIGNMENT_CENTER)?;
                    return Ok(());
                };
                let pct = battery.percent;
                let status = if battery.charging { "充电中" } else if battery.plugged_in {
                    "已连接电源"
                } else if battery.saver { "节电模式" } else { "使用电池" };
                draw_text_aligned(dev, rt, status, D2D_RECT_F {
                    left: x0 + 100., top: y, right: x1 - 6., bottom: y + 38.,
                }, 13., FontWeight::Medium, pal.ink, DWRITE_TEXT_ALIGNMENT_TRAILING)?;
                draw_text_aligned(dev, rt, &format!("{pct}%"), D2D_RECT_F { left: x0 + 6.0, top: y, right: x1, bottom: y + 38.0 }, 29.0, FontWeight::SemiBold, pal.ink, DWRITE_TEXT_ALIGNMENT_LEADING)?;
                y += 44.0;
                unsafe {
                    let track = rt.CreateSolidColorBrush(&d2d_color(pal.hover), None)?;
                    let fill = rt.CreateSolidColorBrush(&d2d_color(pal.accent), None)?;
                    let bw = x1 - x0 - 12.;
                    rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: x0 + 6.0, top: y, right: x0 + 6.0 + bw, bottom: y + 4.0 }, radiusX: 2.0, radiusY: 2.0 }, &track);
                    rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: x0 + 6.0, top: y, right: x0 + 6.0 + bw * (pct as f32 / 100.0), bottom: y + 4.0 }, radiusX: 2.0, radiusY: 2.0 }, &fill);
                }
            }
            BarPage::Wifi => {
                let nets = self.networks.clone();
                if nets.is_empty() {
                    let mut muted = pal.ink;
                    muted.a = ((muted.a as f32) * 0.65).round() as u8;
                    draw_text_aligned(
                        dev,
                        rt,
                        if self.wifi_loading { "正在读取附近的 Wi-Fi 网络…" } else { "未发现可用网络，点击刷新重试" },
                        D2D_RECT_F { left: x0, top: y, right: x1, bottom: sheet.bottom - 12. },
                        13.0,
                        FontWeight::Normal,
                        muted,
                        DWRITE_TEXT_ALIGNMENT_CENTER,
                    )?;
                }
                let pitch = ((sheet.bottom - 8. - y) / 7.).min(53.);
                for (i, n) in nets.iter().take(7).enumerate() {
                    let r = D2D_RECT_F { left: x0, top: y, right: x1, bottom: y + pitch - 4. };
                    self.hits.push((BarHit::WifiNetwork(i), r));
                    fill_block(rt, r, &pal)?;
                    let hv = self.hover_motion.amount(BarHit::WifiNetwork(i));
                    widgets::draw_tool_button(
                        dev,
                        rt,
                        r,
                        "",
                        13.0,
                        FontWeight::Normal,
                        FontFace::Ui,
                        pal.ink,
                        pal.hover,
                        None,
                        hv,
                        13.0,
                    )?;

                    // Every Wi-Fi row gets a crisp 30x30 circular signal-strength icon badge!
                    let badge_r = D2D_RECT_F {
                        left: r.left + 10.0,
                        top: r.top + (pitch - 34.) * 0.5,
                        right: r.left + 40.0,
                        bottom: r.top + (pitch + 26.) * 0.5,
                    };
                    let badge_col = if n.connected {
                        Rgba::from_argb(0xFF3B_82F6)
                    } else {
                        pal.hover
                    };
                    let bb = unsafe { rt.CreateSolidColorBrush(&d2d_color(badge_col), None)? };
                    unsafe {
                        rt.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT { rect: badge_r, radiusX: 15.0, radiusY: 15.0 },
                            &bb,
                        );
                    }
                    let icon_col = if n.connected { Rgba::WHITE } else { pal.ink };
                    let bcx = (badge_r.left + badge_r.right) * 0.5;
                    let bcy = (badge_r.top + badge_r.bottom) * 0.5;
                    draw_wifi_signal_icon(&dev.d2d_factory, rt, bcx, bcy, 9.0, n.signal.min(100) as u8, icon_col)?;

                    let tx = r.left + 50.0;
                    draw_text_aligned(
                        dev,
                        rt,
                        &n.name,
                        D2D_RECT_F { left: tx, top: r.top + 3.0, right: r.right - 34.0, bottom: r.top + 22.0 },
                        13.5,
                        FontWeight::Medium,
                        pal.ink,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                    )?;
                    let mut sub = pal.ink;
                    sub.a = ((sub.a as f32) * 0.72).round() as u8;
                    draw_text_aligned(
                        dev,
                        rt,
                        &format!("{} · 信号 {}%", n.detail(), n.signal),
                        D2D_RECT_F { left: tx, top: r.top + 22.0, right: r.right - 34.0, bottom: r.bottom - 5.0 },
                        11.5,
                        FontWeight::Normal,
                        sub,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                    )?;

                    // Right-side status glyph: checkmark when connected, lock when secured, chevron otherwise
                    let right_glyph = if n.connected {
                        "\u{E73E}"
                    } else if n.secured {
                        "\u{E72E}"
                    } else {
                        "\u{E76C}"
                    };
                    let right_col = if n.connected { pal.ink } else { sub };
                    let g_fmt = dev.text_format(
                        FontFace::Symbol,
                        12.0,
                        FontWeight::Normal,
                        false,
                        DWRITE_TEXT_ALIGNMENT_CENTER,
                        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                    )?;
                    let gb = unsafe { rt.CreateSolidColorBrush(&d2d_color(right_col), None)? };
                    let gw: Vec<u16> = right_glyph.encode_utf16().collect();
                    let gr = D2D_RECT_F {
                        left: r.right - 30.0,
                        top: r.top + 10.0,
                        right: r.right - 8.0,
                        bottom: r.bottom - 10.0,
                    };
                    unsafe {
                        rt.DrawText(&gw, &g_fmt, &gr, &gb, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
                    }
                    y += pitch;
                }
            }
            BarPage::Calendar => {
                // Month navigation
                let prev_r = D2D_RECT_F { left: x0, top: y, right: x0 + 30.0, bottom: y + 26.0 };
                let next_r = D2D_RECT_F { left: x1 - 30.0, top: y, right: x1, bottom: y + 26.0 };
                self.push_btn(dev, rt, BarHit::CalendarPrevMonth, prev_r, "\u{E76B}", 11.0, FontWeight::Normal, FontFace::Symbol, &pal, None)?;
                self.push_btn(dev, rt, BarHit::CalendarNextMonth, next_r, "\u{E76C}", 11.0, FontWeight::Normal, FontFace::Symbol, &pal, None)?;
                draw_text_aligned(dev, rt, &format!("{}年{}月", self.cal_year, self.cal_month), D2D_RECT_F { left: x0 + 34.0, top: y, right: x1 - 34.0, bottom: y + 26.0 }, 14.0, FontWeight::SemiBold, pal.ink, DWRITE_TEXT_ALIGNMENT_CENTER)?;
                y += 30.0;

                // Weekday headers (日 一 二 三 四 五 六)
                let cell_w = (x1 - x0) / 7.0;
                for (i, &wd) in ["日", "一", "二", "三", "四", "五", "六"].iter().enumerate() {
                    let mut c = pal.ink;
                    c.a = ((c.a as f32) * 0.72).round() as u8;
                    draw_text_aligned(dev, rt, wd, D2D_RECT_F { left: x0 + i as f32 * cell_w, top: y, right: x0 + (i + 1) as f32 * cell_w, bottom: y + 20.0 }, 11.5, FontWeight::Medium, c, DWRITE_TEXT_ALIGNMENT_CENTER)?;
                }
                y += 22.0;

                // 7x6 grid matching BarPanel.System.cs
                let first_wd = weekday_sun0(self.cal_year, self.cal_month, 1) as i32;
                let days_in_month = days_in_gregorian_month(self.cal_year, self.cal_month) as i32;
                let (py, pm) = if self.cal_month == 1 { (self.cal_year - 1, 12) } else { (self.cal_year, self.cal_month - 1) };
                let prev_days = days_in_gregorian_month(py, pm) as i32;
                let (ny, nm) = if self.cal_month == 12 { (self.cal_year + 1, 1) } else { (self.cal_year, self.cal_month + 1) };

                for idx in 0..42i32 {
                    let col = (idx % 7) as f32;
                    let row = (idx / 7) as f32;
                    let day_off = idx - first_wd + 1;
                    let (gy, gm, gd, in_month) = if day_off <= 0 {
                        (py, pm, (prev_days + day_off) as u32, false)
                    } else if day_off > days_in_month {
                        (ny, nm, (day_off - days_in_month) as u32, false)
                    } else {
                        (self.cal_year, self.cal_month, day_off as u32, true)
                    };
                    let rect = D2D_RECT_F {
                        left: x0 + col * cell_w + 1.0,
                        top: y + row * 45.0 + 1.0,
                        right: x0 + (col + 1.0) * cell_w - 1.0,
                        bottom: y + (row + 1.0) * 45.0 - 1.0,
                    };
                    let hit = BarHit::CalendarDay(gy, gm, gd);
                    self.hits.push((hit, rect));

                    let is_today = (gy, gm, gd) == self.today;
                    let is_sel = (gy, gm, gd) == self.cal_selected;
                    let bg = if is_sel { Some(pal.selection) } else { None };
                    let hv = self.hover_motion.amount(hit);
                    widgets::draw_tool_button(dev, rt, rect, "", 13.0, FontWeight::Normal, FontFace::Ui, pal.ink, pal.hover, bg, hv, 9.0)?;
                    if is_today {
                        let ab = unsafe { rt.CreateSolidColorBrush(&d2d_color(pal.accent), None)? };
                        unsafe {
                            rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect, radiusX: 9.0, radiusY: 9.0 }, &ab, 1.5, None);
                        }
                    }

                    let mut main_col = pal.ink;
                    if !in_month {
                        main_col.a = ((main_col.a as f32) * 0.48).round() as u8;
                    }
                    let cd = chinese_date_for(gy, gm, gd);
                    draw_text_aligned(dev, rt, &gd.to_string(), D2D_RECT_F { left: rect.left, top: rect.top + 4.0, right: rect.right, bottom: rect.top + 22.0 }, 14.0, FontWeight::Medium, main_col, DWRITE_TEXT_ALIGNMENT_CENTER)?;
                    let mut sub_col = main_col;
                    let has_event = !cd.events.is_empty();
                    if !has_event {
                        sub_col.a = ((sub_col.a as f32) * 0.72).round() as u8;
                    }
                    draw_text_aligned(dev, rt, &cd.short, D2D_RECT_F { left: rect.left, top: rect.top + 23.0, right: rect.right, bottom: rect.bottom - 2.0 }, 10.5, if has_event { FontWeight::SemiBold } else { FontWeight::Normal }, sub_col, DWRITE_TEXT_ALIGNMENT_CENTER)?;
                    if !cd.shift.is_empty() {
                        let dark_text = pal.ink.r < 128;
                        let shift_col = if cd.shift == "休" {
                            if dark_text { Rgba::from_argb(0xFF1B_873F) } else { Rgba::from_argb(0xFF63_E68E) }
                        } else if dark_text {
                            Rgba::from_argb(0xFFB2_5E00)
                        } else {
                            Rgba::from_argb(0xFFFF_C15E)
                        };
                        draw_text_aligned(dev, rt, cd.shift, D2D_RECT_F { left: rect.right - 14.0, top: rect.top + 1.0, right: rect.right - 2.0, bottom: rect.top + 12.0 }, 9.0, FontWeight::Bold, shift_col, DWRITE_TEXT_ALIGNMENT_CENTER)?;
                    }
                }
                let sel_cd = chinese_date_for(self.cal_selected.0, self.cal_selected.1, self.cal_selected.2);
                draw_text_aligned(dev, rt, &sel_cd.summary(), D2D_RECT_F { left: x0 + 6.0, top: y + 274.0, right: x1 - 6.0, bottom: y + 298.0 }, 12.0, FontWeight::Normal, pal.ink, DWRITE_TEXT_ALIGNMENT_LEADING)?;
            }
            BarPage::Tray => {
                // 5-column system tray grid (`BarPanel.Tray.cs` parity: cell height 51, 24x24 icon,
                // scroll support, dynamic tooltip status bar, and optional overflow trigger)
                let col_w = (x1 - x0) / 5.0;
                let items = self.tray_items.clone();
                let footer_h = if self.tray_needs_overflow { 68.0 } else { 30.0 };
                let avail_h = (sheet.bottom - 12.0 - footer_h - y).max(51.0);
                let visible_rows = ((avail_h / 51.0).floor() as usize).max(1);
                let total_rows = items.len().div_ceil(5);
                let max_scroll = total_rows.saturating_sub(visible_rows);
                self.start_scroll = self.start_scroll.min(max_scroll);

                if !items.is_empty() {
                    let start_idx = self.start_scroll * 5;
                    let end_idx = (start_idx + visible_rows * 5).min(items.len());
                    for (slot, item) in items[start_idx..end_idx].iter().enumerate() {
                        let orig_idx = start_idx + slot;
                        let col = (slot % 5) as f32;
                        let row = (slot / 5) as f32;
                        let rect = D2D_RECT_F {
                            left: x0 + col * col_w + 2.0,
                            top: y + row * 51.0 + 1.0,
                            right: x0 + (col + 1.0) * col_w - 2.0,
                            bottom: y + (row + 1.0) * 51.0 - 1.0,
                        };
                        self.push_btn(dev, rt, BarHit::TrayItem(orig_idx), rect, "", 12.0, FontWeight::Normal, FontFace::Ui, &pal, None)?;
                        let cx = (rect.left + rect.right) * 0.5;
                        let cy = (rect.top + rect.bottom) * 0.5
                            - 1.5 * self.hover_motion.amount(BarHit::TrayItem(orig_idx));
                        let ir = D2D_RECT_F { left: cx - 12.0, top: cy - 12.0, right: cx + 12.0, bottom: cy + 12.0 };
                        if let Some(ref bmp) = item.icon {
                            let ink = dev.ink.borrow_mut().resolve(ir, pal.ink);
                            let tinted = tray_stencil(bmp, ink);
                            draw_icon_bitmap(rt, ir, tinted.as_ref().unwrap_or(bmp))?;
                        } else {
                            vector_art::draw_default_art(dev, rt, ir, &item.name)?;
                        }
                    }
                }

                // Bottom status label (`TrayStatus` parity: hovered app name / hint)
                let status_y = if items.is_empty() && !self.tray_needs_overflow {
                    (y + sheet.bottom - 22.) * 0.5
                } else {
                    sheet.bottom - 12. - footer_h + 4.
                };
                let mut status_col = pal.ink;
                status_col.a = ((status_col.a as f32) * 0.84).round() as u8;
                let status_text = if let Some(BarHit::TrayItem(hi)) = self.hovered
                    && let Some(it) = items.get(hi)
                {
                    it.name.replace(['\r', '\n'], "  ")
                } else if self.tray_loading && items.is_empty() {
                    "正在读取托盘…".into()
                } else if items.is_empty() {
                    "Windows 暂未提供托盘图标".into()
                } else {
                    "左键打开 · 右键打开应用菜单".into()
                };
                draw_text_aligned(
                    dev,
                    rt,
                    &status_text,
                    D2D_RECT_F { left: x0 + 4.0, top: status_y, right: x1 - 4.0, bottom: status_y + 22.0 },
                    12.0,
                    FontWeight::Normal,
                    status_col,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                )?;
                if self.tray_needs_overflow {
                    let ov_r = D2D_RECT_F {
                        left: x0,
                        top: status_y + 26.0,
                        right: x1,
                        bottom: status_y + 60.0,
                    };
                    self.push_icon_label_btn(
                        dev,
                        rt,
                        BarHit::OpenWindowsOverflow,
                        ov_r,
                        "\u{E70E}",
                        "显示 Windows 隐藏图标",
                        13.0,
                        12.5,
                        &pal,
                        Some(pal.hover),
                    )?;
                }
            }
            BarPage::Folder | BarPage::Overflow => {
                let col_w = (x1 - x0) / 4.0;
                let items = self.catalog_items.clone();
                for (i, item) in items.iter().take(12).enumerate() {
                    let col = (i % 4) as f32;
                    let row = (i / 4) as f32;
                    let rect = D2D_RECT_F {
                        left: x0 + col * col_w + 2.0,
                        top: y + row * 78.0 + 2.0,
                        right: x0 + (col + 1.0) * col_w - 2.0,
                        bottom: y + (row + 1.0) * 78.0 - 2.0,
                    };
                    self.push_btn(dev, rt, BarHit::CatalogItem(i), rect, "", 12.0, FontWeight::Normal, FontFace::Ui, &pal, None)?;
                    let cx = (rect.left + rect.right) * 0.5;
                    let lift = self.hover_motion.amount(BarHit::CatalogItem(i)) * 1.5;
                    let ir = D2D_RECT_F { left: cx - 20. - lift, top: rect.top + 6. - 2. * lift,
                        right: cx + 20. + lift, bottom: rect.top + 46. };
                    if item.is_folder {
                        vector_art::draw_files_art(&dev.d2d_factory, rt, ir)?;
                    } else if let Some(Some(bmp)) = self.catalog_icons.get(&item.icon_path) {
                        draw_icon_bitmap(rt, ir, bmp)?;
                    } else {
                        vector_art::draw_default_art(dev, rt, ir, &item.label)?;
                    }
                    draw_text_aligned(dev, rt, &item.label, D2D_RECT_F { left: rect.left + 2.0, top: rect.top + 50.0, right: rect.right - 2.0, bottom: rect.bottom - 2.0 }, 11.5, FontWeight::Normal, pal.ink, DWRITE_TEXT_ALIGNMENT_CENTER)?;
                }
            }
            BarPage::Start | BarPage::Search => {
                let is_start = self.page == BarPage::Start;
                // 1. Minimalist search input
                let search_r = D2D_RECT_F { left: x0, top: y, right: x1, bottom: y + 36.0 };
                self.search_rect = search_r;
                self.hits.push((BarHit::SearchBox, search_r));
                widgets::draw_search_input(dev, rt, search_r, &self.search, &pal, self.search.caret_visible)?;
                if !self.search.text.is_empty() {
                    let clr = D2D_RECT_F {
                        left: search_r.right - 30.0,
                        top: search_r.top + 4.0,
                        right: search_r.right - 4.0,
                        bottom: search_r.bottom - 4.0,
                    };
                    self.push_btn(dev, rt, BarHit::ClearSearch, clr, "\u{E711}", 10.5, FontWeight::Normal, FontFace::Symbol, &pal, None)?;
                }
                y += 44.0;

                let query = self.search.text.trim().to_lowercase();
                let items = self.catalog_items.clone();
                let filtered: Vec<(usize, &CatalogEntry)> = items
                    .iter()
                    .enumerate()
                    .filter(|(_, it)| query.is_empty() || matches_name(&it.label, &query))
                    .collect();

                let strip_top = if is_start { sheet.bottom - 58.0 } else { sheet.bottom - 12.0 };
                let mut muted_col = pal.ink;
                muted_col.a = ((muted_col.a as f32) * 0.62).round() as u8;

                if self.catalog_loading && filtered.is_empty() {
                    draw_text_aligned(
                        dev,
                        rt,
                        "正在读取应用…",
                        D2D_RECT_F { left: x0, top: y + 28.0, right: x1, bottom: y + 56.0 },
                        13.0,
                        FontWeight::Normal,
                        muted_col,
                        DWRITE_TEXT_ALIGNMENT_CENTER,
                    )?;
                } else if is_start && query.is_empty() {
                    // 2. Minimalist 3-shortcut strip (Files / Windows Settings / Desktop)
                    let q_strip = D2D_RECT_F { left: x0, top: y, right: x1, bottom: y + 34.0 };
                    fill_block(rt, q_strip, &pal)?;
                    let qw = (q_strip.right - q_strip.left - 8.0) / 3.0;
                    let quick_items = [
                        (BarHit::QuickFiles, "\u{E838}", "文件"),
                        (BarHit::QuickWinSettings, "\u{E713}", "系统设置"),
                        (BarHit::QuickDesktop, "\u{E7F4}", "桌面"),
                    ];
                    for (qi, &(qhit, glyph, label)) in quick_items.iter().enumerate() {
                        let r = D2D_RECT_F {
                            left: q_strip.left + 4.0 + qi as f32 * qw,
                            top: q_strip.top + 3.0,
                            right: q_strip.left + 4.0 + (qi + 1) as f32 * qw - 2.0,
                            bottom: q_strip.bottom - 3.0,
                        };
                        self.push_icon_label_btn(dev, rt, qhit, r, glyph, label, 13.0, 12.5, &pal, None)?;
                    }
                    y += 42.0;

                    // 3. Subtle section heading ("所有应用" + count)
                    draw_text_aligned(
                        dev,
                        rt,
                        "所有应用",
                        D2D_RECT_F { left: x0 + 4.0, top: y, right: x1 - 70.0, bottom: y + 18.0 },
                        11.5,
                        FontWeight::Medium,
                        muted_col,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                    )?;
                    draw_text_aligned(
                        dev,
                        rt,
                        &format!("{} 个应用", filtered.len()),
                        D2D_RECT_F { left: x1 - 80.0, top: y, right: x1 - 4.0, bottom: y + 18.0 },
                        11.0,
                        FontWeight::Normal,
                        muted_col,
                        DWRITE_TEXT_ALIGNMENT_TRAILING,
                    )?;
                    y += 22.0;

                    // 4. Windows-style minimalist 4-column app grid (icon + app name)
                    let cols = 4usize;
                    let avail_h = (strip_top - 8.0 - y).max(68.0);
                    let cell_h = 68.0f32;
                    let visible_rows = ((avail_h / cell_h).floor() as usize).max(1);
                    let total_rows = filtered.len().div_ceil(cols);
                    let max_scroll = total_rows.saturating_sub(visible_rows);
                    self.start_scroll = self.start_scroll.min(max_scroll);

                    let has_scroll = total_rows > visible_rows;
                    let grid_right = if has_scroll { x1 - 7.0 } else { x1 };
                    let cell_w = (grid_right - x0) / cols as f32;
                    let start_idx = self.start_scroll * cols;
                    let end_idx = (start_idx + visible_rows * cols).min(filtered.len());

                    for (slot, &(orig_idx, item)) in filtered[start_idx..end_idx].iter().enumerate() {
                        let col = (slot % cols) as f32;
                        let row = (slot / cols) as f32;
                        let rect = D2D_RECT_F {
                            left: x0 + col * cell_w + 2.0,
                            top: y + row * cell_h + 2.0,
                            right: x0 + (col + 1.0) * cell_w - 2.0,
                            bottom: y + (row + 1.0) * cell_h - 2.0,
                        };
                        self.push_btn(dev, rt, BarHit::CatalogItem(orig_idx), rect, "", 12.0, FontWeight::Normal, FontFace::Ui, &pal, None)?;
                        let cx = (rect.left + rect.right) * 0.5;
                        let icon_sz = 32.0f32;
                        let ir = D2D_RECT_F {
                            left: cx - icon_sz * 0.5,
                            top: rect.top + 6.0,
                            right: cx + icon_sz * 0.5,
                            bottom: rect.top + 6.0 + icon_sz,
                        };
                        if item.is_folder {
                            vector_art::draw_files_art(&dev.d2d_factory, rt, ir)?;
                        } else if let Some(Some(bmp)) = self.catalog_icons.get(&item.icon_path) {
                            draw_icon_bitmap(rt, ir, bmp)?;
                        } else {
                            vector_art::draw_default_art(dev, rt, ir, &item.label)?;
                        }
                        draw_text_aligned(
                            dev,
                            rt,
                            &item.label,
                            D2D_RECT_F {
                                left: rect.left + 3.0,
                                top: rect.top + 41.0,
                                right: rect.right - 3.0,
                                bottom: rect.bottom - 2.0,
                            },
                            11.5,
                            FontWeight::Normal,
                            pal.ink,
                            DWRITE_TEXT_ALIGNMENT_CENTER,
                        )?;
                    }

                    // Minimalist thin scrollbar thumb
                    if has_scroll {
                        let track_h = (visible_rows as f32) * cell_h - 8.0;
                        let thumb_h = (track_h * (visible_rows as f32 / total_rows as f32)).max(24.0);
                        let frac = if max_scroll == 0 {
                            0.0
                        } else {
                            self.start_scroll as f32 / max_scroll as f32
                        };
                        let ty = y + 4.0 + frac * (track_h - thumb_h);
                        let mut sb_col = pal.ink;
                        sb_col.a = ((sb_col.a as f32) * 0.28).round() as u8;
                        let sb_brush = unsafe { rt.CreateSolidColorBrush(&d2d_color(sb_col), None)? };
                        unsafe {
                            rt.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: D2D_RECT_F {
                                        left: x1 - 3.5,
                                        top: ty,
                                        right: x1 - 0.5,
                                        bottom: ty + thumb_h,
                                    },
                                    radiusX: 1.5,
                                    radiusY: 1.5,
                                },
                                &sb_brush,
                            );
                        }
                    }
                } else {
                    // Search mode: sleek minimalist icon + app name list rows
                    let row_h = 38.0f32;
                    let avail_h = (strip_top - 8.0 - y).max(row_h);
                    let visible_rows = ((avail_h / row_h).floor() as usize).max(1);
                    let max_scroll = filtered.len().saturating_sub(visible_rows);
                    self.start_scroll = self.start_scroll.min(max_scroll);

                    if filtered.is_empty() {
                        draw_text_aligned(
                            dev,
                            rt,
                            "未找到匹配的应用",
                            D2D_RECT_F { left: x0, top: y + 28.0, right: x1, bottom: y + 56.0 },
                            13.0,
                            FontWeight::Normal,
                            muted_col,
                            DWRITE_TEXT_ALIGNMENT_CENTER,
                        )?;
                    } else {
                        let end_idx = (self.start_scroll + visible_rows).min(filtered.len());
                        for (slot, &(orig_idx, item)) in filtered[self.start_scroll..end_idx].iter().enumerate() {
                            let ry = y + slot as f32 * row_h;
                            let row = D2D_RECT_F { left: x0, top: ry, right: x1, bottom: ry + row_h - 2.0 };
                            self.push_btn(dev, rt, BarHit::CatalogItem(orig_idx), row, "", 13.0, FontWeight::Normal, FontFace::Ui, &pal, None)?;
                            let ir = D2D_RECT_F {
                                left: row.left + 8.0,
                                top: row.top + 6.0,
                                right: row.left + 32.0,
                                bottom: row.top + 30.0,
                            };
                            if item.is_folder {
                                vector_art::draw_files_art(&dev.d2d_factory, rt, ir)?;
                            } else if let Some(Some(bmp)) = self.catalog_icons.get(&item.icon_path) {
                                draw_icon_bitmap(rt, ir, bmp)?;
                            } else {
                                vector_art::draw_default_art(dev, rt, ir, &item.label)?;
                            }
                            draw_text_aligned(
                                dev,
                                rt,
                                &item.label,
                                D2D_RECT_F { left: row.left + 42.0, top: row.top, right: row.right - 10.0, bottom: row.bottom },
                                13.0,
                                FontWeight::Normal,
                                pal.ink,
                                DWRITE_TEXT_ALIGNMENT_LEADING,
                            )?;
                        }
                    }
                }

                // 5. Fixed bottom PowerStrip (height 46, CornerRadius 13) with crisp left icons (Start only)
                if is_start {
                    let strip = D2D_RECT_F { left: x0, top: strip_top, right: x1, bottom: sheet.bottom - 12.0 };
                    fill_block(rt, strip, &pal)?;
                    if let Some(pending) = self.pending_power {
                        let confirm_label = if pending == SessionAction::Restart { "确认重启" } else { "确认关机" };
                        self.push_btn(dev, rt, BarHit::ConfirmPower, D2D_RECT_F { left: strip.left + 6.0, top: strip.top + 6.0, right: strip.left + 94.0, bottom: strip.bottom - 6.0 }, confirm_label, 12.5, FontWeight::SemiBold, FontFace::Ui, &pal, Some(pal.selection))?;
                        self.push_btn(dev, rt, BarHit::CancelPower, D2D_RECT_F { left: strip.right - 74.0, top: strip.top + 6.0, right: strip.right - 6.0, bottom: strip.bottom - 6.0 }, "取消", 12.5, FontWeight::Normal, FontFace::Ui, &pal, None)?;
                        draw_text_aligned(dev, rt, "请先保存未完成的工作", D2D_RECT_F { left: strip.left + 98.0, top: strip.top, right: strip.right - 78.0, bottom: strip.bottom }, 12.0, FontWeight::Normal, pal.ink, DWRITE_TEXT_ALIGNMENT_CENTER)?;
                    } else {
                        let actions = [
                            (SessionAction::Lock, "\u{E72E}", "锁定"),
                            (SessionAction::Sleep, "\u{E708}", "睡眠"),
                            (SessionAction::Restart, "\u{E777}", "重启"),
                            (SessionAction::ShutDown, "\u{E7E8}", "关机"),
                        ];
                        let aw = (strip.right - strip.left - 8.0) / 4.0;
                        for (i, &(act, glyph, label)) in actions.iter().enumerate() {
                            let r = D2D_RECT_F {
                                left: strip.left + 4.0 + i as f32 * aw,
                                top: strip.top + 4.0,
                                right: strip.left + 4.0 + (i + 1) as f32 * aw - 2.0,
                                bottom: strip.bottom - 4.0,
                            };
                            self.push_icon_label_btn(dev, rt, BarHit::PowerAction(act), r, glyph, label, 13.0, 12.5, &pal, None)?;
                        }
                    }
                }
            }
        }
        Ok(())
        });
        self.content_anim = bar_anim;
        page_res?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn push_btn(
        &mut self,
        dev: &GraphicsDevice,
        rt: &ID2D1RenderTarget,
        hit: BarHit,
        rect: D2D_RECT_F,
        label: &str,
        font_size: f32,
        weight: FontWeight,
        face: FontFace,
        pal: &ThemePalette,
        bg: Option<Rgba>,
    ) -> Result<()> {
        self.hits.push((hit, rect));
        let hv = self.hover_motion.amount(hit);
        widgets::draw_tool_button(dev, rt, rect, label, font_size, weight, face, pal.ink, pal.hover, bg, hv, 8.0)
    }

    /// Minimalist horizontal `[MDL2 glyph] [6px] [label]` button centered inside `rect`
    /// (used for PowerStrip Lock/Sleep/Restart/ShutDown and Start quick shortcuts).
    #[allow(clippy::too_many_arguments)]
    fn push_icon_label_btn(
        &mut self,
        dev: &GraphicsDevice,
        rt: &ID2D1RenderTarget,
        hit: BarHit,
        rect: D2D_RECT_F,
        glyph: &str,
        label: &str,
        glyph_size: f32,
        label_size: f32,
        pal: &ThemePalette,
        bg: Option<Rgba>,
    ) -> Result<()> {
        self.push_btn(dev, rt, hit, rect, "", label_size, FontWeight::Normal, FontFace::Ui, pal, bg)?;
        let sym_fmt = dev.text_format(
            FontFace::Symbol,
            glyph_size,
            FontWeight::Normal,
            false,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        )?;
        let txt_fmt = dev.ui_format(label_size, FontWeight::Normal)?;
        let (gw, _) = dev.measure_text(glyph, &sym_fmt, 28.0, 28.0);
        let (tw, _) = dev.measure_text(label, &txt_fmt, (rect.right - rect.left - 16.0).max(20.0), 28.0);
        let gap = 6.0f32;
        let total = gw + gap + tw;
        let x_start = ((rect.left + rect.right - total) * 0.5).max(rect.left + 4.0);
        let ink = dev.ink.borrow_mut().resolve(rect, pal.ink);
        let ink_brush = unsafe { rt.CreateSolidColorBrush(&d2d_color(ink), None)? };
        let g_wide: Vec<u16> = glyph.encode_utf16().collect();
        let t_wide: Vec<u16> = label.encode_utf16().collect();
        let g_rect = D2D_RECT_F {
            left: x_start,
            top: rect.top,
            right: x_start + gw + 1.0,
            bottom: rect.bottom,
        };
        let t_rect = D2D_RECT_F {
            left: x_start + gw + gap,
            top: rect.top,
            right: (rect.right - 3.0).max(x_start + gw + gap + 1.0),
            bottom: rect.bottom,
        };
        unsafe {
            rt.DrawText(&g_wide, &sym_fmt, &g_rect, &ink_brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
            rt.DrawText(&t_wide, &txt_fmt, &t_rect, &ink_brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
        }
        Ok(())
    }

    fn draw_nav_card(
        &mut self,
        dev: &GraphicsDevice,
        rt: &ID2D1RenderTarget,
        x0: f32,
        x1: f32,
        y: f32,
        label: &str,
        hit: BarHit,
        pal: &ThemePalette,
    ) -> Result<f32> {
        let card = D2D_RECT_F { left: x0, top: y, right: x1, bottom: y + 42.0 };
        self.hits.push((hit, card));
        fill_block(rt, card, pal)?;
        let hv = self.hover_motion.amount(hit);
        widgets::draw_tool_button(dev, rt, card, "", 13.0, FontWeight::Normal, FontFace::Ui, pal.ink, pal.hover, None, hv, 13.0)?;
        let glyph = match hit {
            BarHit::OpenPage(BarPage::Wifi) => "\u{E701}",
            BarHit::OpenPage(BarPage::Power) => "\u{E83F}",
            BarHit::OpenPage(BarPage::Tray) => "\u{E74A}",
            _ => "\u{E713}",
        };
        let icon = D2D_RECT_F { left: x0 + 8., top: y, right: x0 + 36., bottom: card.bottom };
        widgets::draw_tool_button(dev, rt, icon, glyph, 16., FontWeight::Normal, FontFace::Symbol,
            pal.ink, pal.hover, None, 0., 0.)?;
        draw_text_aligned(dev, rt, label, D2D_RECT_F { left: card.left + 42.0, top: card.top, right: card.right - 28.0, bottom: card.bottom }, 13.5, FontWeight::Medium, pal.ink, DWRITE_TEXT_ALIGNMENT_LEADING)?;
        draw_text_aligned(dev, rt, "›", D2D_RECT_F { left: card.right - 26.0, top: card.top, right: card.right - 10.0, bottom: card.bottom }, 16.0, FontWeight::Normal, pal.ink, DWRITE_TEXT_ALIGNMENT_CENTER)?;
        Ok(y + 48.0)
    }

    pub fn hit_test(&self, x: f32, y: f32) -> Option<(BarHit, D2D_RECT_F)> {
        self.hits
            .iter()
            .rev()
            .find(|(_, r)| x >= r.left && x <= r.right && y >= r.top && y <= r.bottom)
            .copied()
    }
}

// ============================================================================
// DesktopPicker (Full-screen 7x4 paged grid matching DockWindow.Desktop.cs & DESIGN.md)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickerHit {
    Backdrop,
    Sheet,
    SearchBox,
    ClearSearch,
    Close,
    TabDesktop,
    TabApps,
    Tile(usize),
    PrevPage,
    NextPage,
    PageDot(usize),
    RevealDesktop,
    Refresh,
}

pub fn picker_bounds(width: f32, height: f32) -> D2D_RECT_F {
    let pw = (width - 48.).clamp(360., 900.);
    let ph = (height - 48.).clamp(320., 640.);
    D2D_RECT_F { left: (width-pw)*0.5, top: (height-ph)*0.5, right:(width+pw)*0.5, bottom:(height+ph)*0.5 }
}

pub struct DesktopPickerState {
    pub desktop_tab: bool,
    pub page: usize,
    pub selected: usize,
    pub search: SearchInputState,
    pub search_rect: D2D_RECT_F,
    pub desktop_items: Vec<(CatalogEntry, Option<IconBitmap>)>,
    pub app_items: Vec<(CatalogEntry, Option<IconBitmap>)>,
    pub hover_motion: crate::motion_fx::HoverMotion<PickerHit>,
    pub hovered: Option<PickerHit>,
    pub hits: Vec<(PickerHit, D2D_RECT_F)>,
    pub content_anim: ContentSlideAnim,
}

impl Default for DesktopPickerState {
    fn default() -> Self {
        Self {
            desktop_tab: true,
            page: 0,
            selected: 0,
            search: SearchInputState::new("搜索桌面或应用"),
            search_rect: D2D_RECT_F::default(),
            desktop_items: Vec::new(),
            app_items: Vec::new(),
            hover_motion: Default::default(),
            hovered: None,
            hits: Vec::new(),
            content_anim: ContentSlideAnim::default(),
        }
    }
}

impl DesktopPickerState {
    pub const COLUMNS: usize = 7;
    pub const PAGE_SIZE: usize = 28;

    fn icon_growth(motion: &crate::motion_fx::HoverMotion<PickerHit>, page: &[usize], slot: usize, reduced: bool) -> f32 {
        if reduced { return 0.; }
        let strength = |i: usize| motion.amount(PickerHit::Tile(page[i]));
        let mut weight = strength(slot);
        for neighbor in [slot.checked_sub(1), slot.checked_add(1), slot.checked_sub(Self::COLUMNS), slot.checked_add(Self::COLUMNS)]
            .into_iter().flatten().filter(|&i| i < page.len())
        {
            if slot / Self::COLUMNS == neighbor / Self::COLUMNS || slot % Self::COLUMNS == neighbor % Self::COLUMNS {
                weight += 0.25 * strength(neighbor);
            }
        }
        6. * weight.clamp(0., 1.)
    }

    pub fn filtered_indices(&self) -> Vec<usize> {
        let source = if self.desktop_tab {
            &self.desktop_items
        } else {
            &self.app_items
        };
        let q = self.search.text.trim().to_lowercase();
        source
            .iter()
            .enumerate()
            .filter(|(_, (e, _))| {
                q.is_empty()
                    || matches_name(&e.label, &q)
                    || std::path::Path::new(&e.target_path)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .is_some_and(|stem| stem.to_lowercase().contains(&q))
            })
            .map(|(i, _)| i)
            .collect()
    }

    pub fn render(
        &mut self,
        dev: &GraphicsDevice,
        rt: &ID2D1RenderTarget,
        width: f32,
        height: f32,
        prefs: &DesktopPreferences,
        system_light: bool,
        high_contrast: bool,
        dark_ink: Option<bool>,
        live_bmp: Option<&ID2D1Bitmap>,
    ) -> Result<()> {
        self.render_cached(dev, rt, width, height, prefs, system_light, high_contrast, dark_ink, live_bmp, None, false)
    }

    pub(crate) fn render_cached(
        &mut self,
        dev: &GraphicsDevice,
        rt: &ID2D1RenderTarget,
        width: f32,
        height: f32,
        prefs: &DesktopPreferences,
        system_light: bool,
        high_contrast: bool,
        dark_ink: Option<bool>,
        live_bmp: Option<&ID2D1Bitmap>,
        mut cache: Option<&mut crate::surface::SurfaceBitmapCache>,
        reduced: bool,
    ) -> Result<()> {
        self.hits.clear();
        let light = prefs.is_light_panel(system_light);
        let shade = match prefs.finish {
            Finish::Frost => Rgba::from_argb(0x78DC_E4F0),
            Finish::Black => Rgba::from_argb(0xA409_0B11),
            Finish::Clear => Rgba::from_argb(if light { 0xD8F2_F4F8 } else { 0xD216_1820 }),
            Finish::Liquid => Rgba::from_argb(0x6410_1826),
        };
        let bg_b = unsafe { rt.CreateSolidColorBrush(&d2d_color(shade), None)? };
        unsafe {
            rt.FillRectangle(&D2D_RECT_F { left: 0.0, top: 0.0, right: width, bottom: height }, &bg_b);
        }

        let sheet = picker_bounds(width,height);
        // Record the central sheet FIRST so clicks inside blank areas/gaps NEVER close the picker!
        self.hits.push((PickerHit::Sheet, sheet));
        let pal = if let Some(dark) = dark_ink {
            ThemePalette::glass_ink(dark, true)
        } else if light {
            ThemePalette::LIGHT
        } else {
            ThemePalette::DARK
        };

        draw_glass_panel(
            &dev.d2d_factory,
            rt,
            &GlassDrawParams {
                bounds: sheet,
                corner_radius: 32.0,
                shadow_radius: if prefs.finish == Finish::Clear { 0.0 } else { 20.0 },
                finish: prefs.finish,
                dense: true,
                panel: true,
                flat: false,
                light_panel: light,
                high_contrast,
                live_bitmap: live_bmp,
                rim: None,
                glint: None,
            },
        )?;

        let x0 = sheet.left + 28.0;
        let x1 = sheet.right - 28.0;
        let mut y = sheet.top + 22.0;

        // Tabs + centered SearchBox + close button
        let tab_d = D2D_RECT_F { left: x0, top: y, right: x0 + 76.0, bottom: y + 36.0 };
        let tab_a = D2D_RECT_F { left: x0 + 80.0, top: y, right: x0 + 156.0, bottom: y + 36.0 };
        self.push_btn(dev, rt, PickerHit::TabDesktop, tab_d, "桌面", 18.0, FontWeight::SemiBold, FontFace::Ui, &pal, if self.desktop_tab { Some(pal.selection) } else { None })?;
        self.push_btn(dev, rt, PickerHit::TabApps, tab_a, "应用", 18.0, FontWeight::SemiBold, FontFace::Ui, &pal, if !self.desktop_tab { Some(pal.selection) } else { None })?;

        let sw = 340.0f32.min((x1 - x0 - 220.0).max(120.0));
        let sr = D2D_RECT_F {
            left: (sheet.left + sheet.right - sw) * 0.5,
            top: y,
            right: (sheet.left + sheet.right + sw) * 0.5,
            bottom: y + 38.0,
        };
        self.search_rect = sr;
        self.hits.push((PickerHit::SearchBox, sr));
        widgets::draw_search_input(dev, rt, sr, &self.search, &pal, self.search.caret_visible)?;
        if !self.search.text.is_empty() {
            let clr = D2D_RECT_F {
                left: sr.right - 30.0,
                top: sr.top + 5.0,
                right: sr.right - 4.0,
                bottom: sr.bottom - 5.0,
            };
            self.push_btn(dev, rt, PickerHit::ClearSearch, clr, "\u{E711}", 11.0, FontWeight::Normal, FontFace::Symbol, &pal, None)?;
        }
        let close_r = D2D_RECT_F { left: x1 - 36.0, top: y, right: x1, bottom: y + 36.0 };
        self.push_btn(dev, rt, PickerHit::Close, close_r, "\u{E711}", 14.0, FontWeight::Normal, FontFace::Symbol, &pal, None)?;
        y += 54.0;

        // 7x4 desktop grid: 102 DIP content column, 64 DIP icon, 14/18 title (DESIGN.md)
        let filtered = self.filtered_indices();
        let page_count = filtered.len().div_ceil(Self::PAGE_SIZE).max(1);
        self.page = self.page.min(page_count - 1);
        let start = self.page * Self::PAGE_SIZE;
        let page_items = &filtered[start..(start + Self::PAGE_SIZE).min(filtered.len())];
        if !page_items.is_empty() {
            self.selected = self.selected.min(page_items.len() - 1);
        } else {
            self.selected = 0;
        }

        let cols = Self::COLUMNS;
        let grid_w = x1 - x0;
        let col_w = grid_w / cols as f32;
        let row_h = 122.0f32;
        let source = if self.desktop_tab {
            &self.desktop_items
        } else {
            &self.app_items
        };

        let foot_y = sheet.bottom - 48.0;
        let grid_clip = D2D_RECT_F {
            left: sheet.left + 12.0,
            top: y - 4.0,
            right: sheet.right - 12.0,
            bottom: foot_y - 6.0,
        };
        let mut p_anim = std::mem::take(&mut self.content_anim);
        let grid_res = paint_content_slide(rt, grid_clip, &mut p_anim, |rt| {
        if page_items.is_empty() && !self.search.text.trim().is_empty() {
            let mut muted = pal.ink;
            muted.a = ((muted.a as f32) * 0.62).round() as u8;
            draw_text_aligned(
                dev,
                rt,
                "未找到匹配项",
                D2D_RECT_F { left: x0, top: y + 80.0, right: x1, bottom: y + 116.0 },
                15.0,
                FontWeight::Normal,
                muted,
                DWRITE_TEXT_ALIGNMENT_CENTER,
            )?;
        }
        for (slot, &orig_idx) in page_items.iter().enumerate() {
            let col = (slot % cols) as f32;
            let row = (slot / cols) as f32;
            let cell = D2D_RECT_F {
                left: x0 + col * col_w + (col_w - 110.0) * 0.5,
                top: y + row * row_h,
                right: x0 + col * col_w + (col_w + 110.0) * 0.5,
                bottom: y + (row + 1.0) * row_h - 4.0,
            };
            let bg = if slot == self.selected { Some(pal.selection) } else { None };
            let hit = PickerHit::Tile(orig_idx);
            self.hits.push((hit, cell));
            let hv = self.hover_motion.amount(hit);
            widgets::draw_tool_button(dev, rt, cell, "", 14.0, FontWeight::Medium, FontFace::Ui, pal.ink, pal.hover, bg, hv, 18.0)?;

            let (ref entry, ref icon) = source[orig_idx];
            let cx = (cell.left + cell.right) * 0.5;
            let lift = Self::icon_growth(&self.hover_motion, page_items, slot, reduced);
            let icon_r = D2D_RECT_F { left: cx - 32. - lift, top: cell.top + 9. - 2. * lift,
                right: cx + 32. + lift, bottom: cell.top + 73. };
            if entry.is_folder {
                vector_art::draw_files_art(&dev.d2d_factory, rt, icon_r)?;
            } else if let Some(bmp) = icon {
                let key = bmp.bgra.as_ptr() as usize as u64;
                if let Some(bitmap) = cache.as_deref_mut().and_then(|c| c.get_or_upload_icon(rt, key, bmp)) {
                    unsafe {
                        rt.DrawBitmap(&bitmap, Some(&icon_r), 1.,
                            windows::Win32::Graphics::Direct2D::D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
                    }
                } else {
                    draw_icon_bitmap(rt, icon_r, bmp)?;
                }
            } else {
                vector_art::draw_default_art(dev, rt, icon_r, &entry.label)?;
            }
            draw_text_aligned(
                dev,
                rt,
                &entry.label,
                D2D_RECT_F { left: cx - 51.0, top: cell.top + 78.0, right: cx + 51.0, bottom: cell.top + 114.0 },
                14.0,
                FontWeight::Medium,
                pal.ink,
                DWRITE_TEXT_ALIGNMENT_CENTER,
            )?;
        }
        Ok(())
        });
        self.content_anim = p_anim;
        grid_res?;

        // Footer: Reveal Desktop / Page Dots / Refresh
        self.push_btn(dev, rt, PickerHit::RevealDesktop, D2D_RECT_F { left: x0, top: foot_y, right: x0 + 132.0, bottom: foot_y + 32.0 }, "显示桌面  Win+D", 13.0, FontWeight::Normal, FontFace::Ui, &pal, None)?;
        self.push_btn(dev, rt, PickerHit::Refresh, D2D_RECT_F { left: x1 - 64.0, top: foot_y, right: x1, bottom: foot_y + 32.0 }, "刷新", 13.0, FontWeight::Normal, FontFace::Ui, &pal, None)?;
        if page_count > 1 {
            let cx = (sheet.left + sheet.right) * 0.5;
            self.push_btn(dev, rt, PickerHit::PrevPage, D2D_RECT_F { left: cx - 80.0, top: foot_y, right: cx - 52.0, bottom: foot_y + 32.0 }, "\u{E76B}", 12.0, FontWeight::Normal, FontFace::Symbol, &pal, None)?;
            draw_text_aligned(dev, rt, &format!("{} / {}", self.page + 1, page_count), D2D_RECT_F { left: cx - 48.0, top: foot_y, right: cx + 48.0, bottom: foot_y + 32.0 }, 12.5, FontWeight::Normal, pal.ink, DWRITE_TEXT_ALIGNMENT_CENTER)?;
            self.push_btn(dev, rt, PickerHit::NextPage, D2D_RECT_F { left: cx + 52.0, top: foot_y, right: cx + 80.0, bottom: foot_y + 32.0 }, "\u{E76C}", 12.0, FontWeight::Normal, FontFace::Symbol, &pal, None)?;
        }

        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn push_btn(
        &mut self,
        dev: &GraphicsDevice,
        rt: &ID2D1RenderTarget,
        hit: PickerHit,
        rect: D2D_RECT_F,
        label: &str,
        font_size: f32,
        weight: FontWeight,
        face: FontFace,
        pal: &ThemePalette,
        bg: Option<Rgba>,
    ) -> Result<()> {
        self.hits.push((hit, rect));
        let hv = self.hover_motion.amount(hit);
        widgets::draw_tool_button(dev, rt, rect, label, font_size, weight, face, pal.ink, pal.hover, bg, hv, 8.0)
    }

    pub fn hit_test(&self, x: f32, y: f32) -> PickerHit {
        self.hits
            .iter()
            .rev()
            .find(|(_, r)| x >= r.left && x <= r.right && y >= r.top && y <= r.bottom)
            .map(|(h, _)| *h)
            .unwrap_or(PickerHit::Backdrop)
    }
}

/// Crisp vector Wi-Fi signal-strength icon (bottom dot + 3 concentric 90° arcs lit by `signal` 0..100).
pub fn draw_wifi_signal_icon(
    factory: &ID2D1Factory1,
    rt: &ID2D1RenderTarget,
    cx: f32,
    cy: f32,
    radius: f32,
    signal: u8,
    color: Rgba,
) -> Result<()> {
    let base_y = cy + radius * 0.58;
    let lit_arcs = if signal >= 75 {
        3
    } else if signal >= 50 {
        2
    } else if signal >= 25 {
        1
    } else {
        0
    };
    let mut dim = color;
    dim.a = ((dim.a as f32) * 0.28).round() as u8;
    let lit_brush = unsafe { rt.CreateSolidColorBrush(&d2d_color(color), None)? };
    let dim_brush = unsafe { rt.CreateSolidColorBrush(&d2d_color(dim), None)? };
    let stroke_props = D2D1_STROKE_STYLE_PROPERTIES1 {
        startCap: D2D1_CAP_STYLE_ROUND,
        endCap: D2D1_CAP_STYLE_ROUND,
        ..Default::default()
    };
    let stroke = unsafe { factory.CreateStrokeStyle(&stroke_props, None)? };

    // Bottom signal dot
    unsafe {
        rt.FillEllipse(
            &D2D1_ELLIPSE {
                point: pt(cx, base_y),
                radiusX: 1.55,
                radiusY: 1.55,
            },
            &lit_brush,
        );
    }

    // 3 concentric arcs from -135 deg to -45 deg (45 deg half-angle)
    let half_angle = std::f32::consts::FRAC_PI_4;
    let cos45 = half_angle.cos();
    let sin45 = half_angle.sin();
    for (idx, frac) in [(1, 0.42f32), (2, 0.72f32), (3, 1.02f32)] {
        let r = radius * frac * 1.18;
        let x0 = cx - r * cos45;
        let y0 = base_y - r * sin45;
        let x1 = cx + r * cos45;
        let y1 = y0;
        let path = unsafe { factory.CreatePathGeometry()? };
        let sink = unsafe { path.Open()? };
        unsafe {
            sink.BeginFigure(pt(x0, y0), D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: pt(x1, y1),
                size: D2D_SIZE_F { width: r, height: r },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            sink.Close()?;
            let brush = if idx <= lit_arcs { &lit_brush } else { &dim_brush };
            rt.DrawGeometry(&path, brush, 1.65, &stroke);
        }
    }
    Ok(())
}

fn fill_block(rt: &ID2D1RenderTarget, rect: D2D_RECT_F, pal: &ThemePalette) -> Result<()> {
    let b = unsafe { rt.CreateSolidColorBrush(&d2d_color(pal.hover), None)? };
    unsafe {
        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect, radiusX: 13.0, radiusY: 13.0 }, &b);
    }
    Ok(())
}

pub fn draw_text_aligned(
    dev: &GraphicsDevice,
    rt: &ID2D1RenderTarget,
    text: &str,
    rect: D2D_RECT_F,
    size: f32,
    weight: FontWeight,
    color: Rgba,
    align: windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT,
) -> Result<()> {
    let fmt = dev.text_format(FontFace::Ui, size, weight, false, align, DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
    let color = dev.ink.borrow_mut().resolve(rect, color);
    let b = unsafe { rt.CreateSolidColorBrush(&d2d_color(color), None)? };
    let w: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        rt.DrawText(&w, &fmt, &rect, &b, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
    }
    Ok(())
}

pub(crate) fn days_in_gregorian_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

#[allow(dead_code)]
const _KEEP_DRAW_OPTS: Option<windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS> =
    Some(D2D1_DRAW_TEXT_OPTIONS_NONE);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picker_hit_test_distinguishes_sheet_searchbox_and_backdrop() {
        let mut picker = DesktopPickerState::default();
        picker.desktop_items = vec![
            (
                CatalogEntry {
                    id: "1".into(),
                    label: "Visual Studio Code".into(),
                    target_path: r"C:\Apps\Code.exe".into(),
                    arguments: None,
                    icon_path: String::new(),
                    is_folder: false,
                },
                None,
            ),
            (
                CatalogEntry {
                    id: "2".into(),
                    label: "记事本".into(),
                    target_path: r"C:\Windows\notepad.exe".into(),
                    arguments: None,
                    icon_path: String::new(),
                    is_folder: false,
                },
                None,
            ),
        ];
        let sheet = D2D_RECT_F { left: 510.0, top: 220.0, right: 1410.0, bottom: 860.0 };
        let search = D2D_RECT_F { left: 790.0, top: 242.0, right: 1130.0, bottom: 280.0 };
        picker.hits.push((PickerHit::Sheet, sheet));
        picker.hits.push((PickerHit::SearchBox, search));

        // Outside sheet closes via Backdrop
        assert_eq!(picker.hit_test(100.0, 100.0), PickerHit::Backdrop);
        // Blank interior of central sheet stays open
        assert_eq!(picker.hit_test(960.0, 540.0), PickerHit::Sheet);
        // Search box hits SearchBox (focuses search, never closes!)
        assert_eq!(picker.hit_test(900.0, 260.0), PickerHit::SearchBox);

        // Search filtering matches both display label and target exe stem
        picker.search.insert_str("notepad");
        assert_eq!(picker.filtered_indices(), vec![1]);
        picker.search.clear();
        picker.search.insert_str("code");
        assert_eq!(picker.filtered_indices(), vec![0]);
    }
}

#[test]
fn picker_magnification_stays_local_and_reverses() {
    let page = [31, 54, 77, 12, 48, 36, 89, 99, 81, 25, 45, 2, 9, 76];
    let mut motion = crate::motion_fx::HoverMotion::default();
    for _ in 0..80 { motion.step(Some(PickerHit::Tile(89)), 1./120., false); }
    let growth = |slot, reduced| DesktopPickerState::icon_growth(&motion, &page, slot, reduced);
    assert_eq!(growth(6, false), 6.);
    assert_eq!(growth(5, false), 1.5);
    assert_eq!(growth(13, false), 1.5);
    assert_eq!(growth(7, false), 0.);
    assert_eq!(growth(6, true), 0.);
    motion.step(None, 1./120., false);
    let amount = DesktopPickerState::icon_growth(&motion, &page, 6, false);
    assert!(amount > 0. && amount < 6.);
    for _ in 0..80 { motion.step(None, 1./120., false); }
    assert_eq!(DesktopPickerState::icon_growth(&motion, &page, 6, false), 0.);
}
