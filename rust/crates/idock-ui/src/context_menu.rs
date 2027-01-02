use idock_core::preferences::{DesktopPreferences, Finish};
use idock_glass::palette::ThemePalette;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{ID2D1Bitmap, ID2D1RenderTarget};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
};
use windows_core::Result;

use crate::device::{FontFace, FontWeight, GraphicsDevice, d2d_color};
use crate::glass_renderer::{GlassDrawParams, draw_glass_panel};
use crate::panels::draw_text_aligned;
use crate::widgets;

#[derive(Debug, Clone)]
pub enum ContextAction {
    ActivateWindow(isize),
    CloseWindow(isize),
    MinimizeWindow(isize),
    LaunchItem(String),
    TogglePin(String),
    UndoUnpin,
    RevealInExplorer(String),
    CloseAllWindows(String),
    OpenSettings,
    OpenStartFromMenu,
    OpenWindowsSettings,
    OpenTaskManager,
    ToggleReplacement,
    OpenFolderPath(String),
    OpenRecycleBin,
    SetFinish(Finish),
    ShowDesktop,
    HideTopBar,
    OpenTaskView,
    OpenCenter,
    HiddenMenu(crate::menu_bar::MenuBarHit),
    OpenPicker,
    ReloadDesktop,
    Quit,
    NativeMenuCommand { target_hwnd: isize, command_id: u32 },
}

#[derive(Debug, Clone)]
pub struct ContextMenuItem {
    pub label: String,
    pub shortcut: Option<String>,
    pub checked: bool,
    pub enabled: bool,
    pub separator: bool,
    pub action: Option<ContextAction>,
}

impl ContextMenuItem {
    pub fn separator() -> Self {
        Self {
            label: String::new(),
            shortcut: None,
            checked: false,
            enabled: false,
            separator: true,
            action: None,
        }
    }

    pub fn command(label: impl Into<String>, action: ContextAction) -> Self {
        Self {
            label: label.into(),
            shortcut: None,
            checked: false,
            enabled: true,
            separator: false,
            action: Some(action),
        }
    }
}

/// Reusable glass popup context menu (`PanelMenu` parity) for Dock items,
/// Dock ControlCenter, and MenuBar `AppMenus` dropdown mirrors.
#[derive(Default)]
pub struct ContextMenuState {
    pub items: Vec<ContextMenuItem>,
    pub hover_motion: crate::motion_fx::HoverMotion<usize>,
    pub hovered: Option<usize>,
    pub hits: Vec<(usize, D2D_RECT_F)>,
}

impl ContextMenuState {
    const PAD: f32 = 12.0;
    const ROW_H: f32 = 30.0;
    const SEP_H: f32 = 9.0;

    pub fn compute_size(&self, dev: &GraphicsDevice) -> (f32, f32) {
        let mut max_w = 156.0f32;
        let mut h = 12.0f32;
        if let Ok(fmt) = dev.ui_format(13.0, FontWeight::Normal) {
            for item in &self.items {
                if item.separator {
                    h += Self::SEP_H;
                } else {
                    h += Self::ROW_H;
                    let (lw, _) = dev.measure_text(&item.label, &fmt, 340.0, 24.0);
                    let sw = item
                        .shortcut
                        .as_deref()
                        .map(|s| dev.measure_text(s, &fmt, 120.0, 24.0).0 + 18.0)
                        .unwrap_or(0.0);
                    max_w = max_w.max((lw + sw + 46.0).min(340.0));
                }
            }
        }
        (max_w + Self::PAD * 2.0, h + Self::PAD * 2.0)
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
        self.hits.clear();
        let sheet = D2D_RECT_F {
            left: Self::PAD,
            top: Self::PAD,
            right: (width - Self::PAD).max(Self::PAD + 64.0),
            bottom: (height - Self::PAD).max(Self::PAD + 32.0),
        };
        let light_panel = prefs.is_light_panel(system_light);
        let pal = if let Some(dark) = dark_ink {
            ThemePalette::glass_ink(dark, true)
        } else if light_panel {
            ThemePalette::LIGHT
        } else {
            ThemePalette::DARK
        };
        let corner = (8.0 + prefs.roundness as f32 * 0.08).min(14.0);

        draw_glass_panel(
            &dev.d2d_factory,
            rt,
            &GlassDrawParams {
                bounds: sheet,
                corner_radius: corner,
                shadow_radius: 12.0,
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

        let mut y = sheet.top + 6.0;
        let x0 = sheet.left + 6.0;
        let x1 = sheet.right - 6.0;
        let mut sep_col = pal.ink;
        sep_col.a = ((sep_col.a as f32) * 0.20).round() as u8;
        let sep_brush = unsafe { rt.CreateSolidColorBrush(&d2d_color(sep_col), None)? };
        let mut muted_col = pal.ink;
        muted_col.a = ((muted_col.a as f32) * 0.56).round() as u8;

        for (i, item) in self.items.iter().enumerate() {
            if item.separator {
                let ry = y + Self::SEP_H * 0.5;
                unsafe {
                    rt.FillRectangle(
                        &D2D_RECT_F {
                            left: x0 + 8.0,
                            top: ry,
                            right: x1 - 8.0,
                            bottom: ry + 1.0,
                        },
                        &sep_brush,
                    );
                }
                y += Self::SEP_H;
                continue;
            }
            let r = D2D_RECT_F {
                left: x0,
                top: y,
                right: x1,
                bottom: y + Self::ROW_H,
            };
            if item.enabled {
                self.hits.push((i, r));
            }
            let hv = if item.enabled { self.hover_motion.amount(i) } else { 0. };
            if hv > 0.0 {
                widgets::draw_tool_button(
                    dev,
                    rt,
                    r,
                    "",
                    13.0,
                    FontWeight::Normal,
                    FontFace::Ui,
                    pal.ink,
                    pal.selection,
                    None,
                    hv,
                    7.0,
                )?;
            }
            let ink = if item.enabled { pal.ink } else { muted_col };
            if item.checked {
                draw_text_aligned(
                    dev,
                    rt,
                    "✓",
                    D2D_RECT_F {
                        left: r.left + 8.0,
                        top: r.top,
                        right: r.left + 24.0,
                        bottom: r.bottom,
                    },
                    12.0,
                    FontWeight::SemiBold,
                    ink,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                )?;
            }
            let text_left = r.left + 22.0;
            let text_right = if item.shortcut.is_some() {
                r.right - 68.0
            } else {
                r.right - 10.0
            };
            draw_text_aligned(
                dev,
                rt,
                &item.label,
                D2D_RECT_F {
                    left: text_left,
                    top: r.top,
                    right: text_right,
                    bottom: r.bottom,
                },
                13.0,
                FontWeight::Normal,
                ink,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            )?;
            if let Some(ref sc) = item.shortcut {
                draw_text_aligned(
                    dev,
                    rt,
                    sc,
                    D2D_RECT_F {
                        left: r.right - 66.0,
                        top: r.top,
                        right: r.right - 10.0,
                        bottom: r.bottom,
                    },
                    12.0,
                    FontWeight::Normal,
                    muted_col,
                    DWRITE_TEXT_ALIGNMENT_TRAILING,
                )?;
            }
            y += Self::ROW_H;
        }
        Ok(())
    }

    pub fn hit_test(&self, x: f32, y: f32) -> Option<usize> {
        self.hits
            .iter()
            .find(|(_, r)| x >= r.left && x <= r.right && y >= r.top && y <= r.bottom)
            .map(|(i, _)| *i)
    }

    pub fn move_selection(&mut self, delta: i32) {
        let enabled_indices: Vec<usize> = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, it)| !it.separator && it.enabled)
            .map(|(i, _)| i)
            .collect();
        if enabled_indices.is_empty() {
            self.hovered = None;
            return;
        }
        let cur_pos = self
            .hovered
            .and_then(|h| enabled_indices.iter().position(|&i| i == h));
        let next_pos = match cur_pos {
            Some(p) => (p as i32 + delta).rem_euclid(enabled_indices.len() as i32) as usize,
            None => {
                if delta >= 0 {
                    0
                } else {
                    enabled_indices.len() - 1
                }
            }
        };
        self.hovered = Some(enabled_indices[next_pos]);
    }
}
