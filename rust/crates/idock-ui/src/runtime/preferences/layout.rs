use super::{Action, Window, model::*};
use crate::runtime::HostState;
use idock_core::preferences::Finish;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F as Rect;

pub(super) fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Style {
    Heading,
    Note,
    Label,
    Button,
    Nav,
    Choice,
    Toggle,
    Slider,
    Row,
    Preview,
    Result,
}

pub(super) struct Element {
    pub area: Rect,
    pub label: String,
    pub style: Style,
    pub action: Option<Action>,
    pub selected: bool,
    pub enabled: bool,
}

#[derive(Default)]
pub(super) struct Layout {
    pub elements: Vec<Element>,
    pub search: Rect,
    pub side: f32,
    pub more: bool,
    pub shown: usize,
}

impl Layout {
    fn text(&mut self, area: Rect, label: impl Into<String>, style: Style) {
        self.elements.push(Element {
            area,
            label: label.into(),
            style,
            action: None,
            selected: false,
            enabled: true,
        });
    }
    fn button(
        &mut self,
        area: Rect,
        label: impl Into<String>,
        action: Action,
        style: Style,
        selected: bool,
        enabled: bool,
    ) {
        self.elements.push(Element {
            area,
            label: label.into(),
            style,
            action: Some(action),
            selected,
            enabled,
        });
    }
}

impl Window {
    pub(super) fn layout(&self, h: &HostState, w: f32, height: f32) -> Layout {
        let mut l = Layout::default();
        let compact = w < 700. || height < 530.;
        let sidebar = if compact { 0. } else { 206. };
        let pad = if compact { 14. } else { 28. };
        let x = sidebar + pad;
        let width = w - x - pad;
        let bottom = height - 59.;
        let page = self.page;
        let searching = !self.input.text.trim().is_empty();
        l.side = sidebar;
        let (bx, by) = if compact { (x, 14.) } else { (18., 20.) };
        l.button(
            rect(bx, by, 32., 32.),
            "后退",
            Action::Back,
            Style::Button,
            false,
            !self.back.is_empty() || searching,
        );
        l.button(
            rect(bx + 38., by, 32., 32.),
            "前进",
            Action::Forward,
            Style::Button,
            false,
            !self.forward.is_empty() && !searching,
        );
        if compact {
            l.search = rect(x + 78., by, width - 78., 34.);
        } else {
            l.text(rect(102., by, 86., 32.), "iDock", Style::Heading);
            l.search = rect(16., 69., 174., 36.);
            for (i, (title, _)) in PAGES.iter().enumerate() {
                l.button(
                    rect(12., 123. + i as f32 * 41., 182., 37.),
                    *title,
                    Action::Page(i),
                    Style::Nav,
                    !searching && page == i,
                    true,
                );
            }
            l.text(
                rect(24., height - 48., 170., 28.),
                format!("iDock  {}", env!("CARGO_PKG_VERSION")),
                Style::Note,
            );
        }
        let top = if compact { 58. } else { 23. };
        if compact && !searching {
            l.button(
                rect(x, top, width - 78., 32.),
                format!("{}   ▾", PAGES[page].0),
                Action::Menu,
                Style::Nav,
                self.menu,
                true,
            );
            l.button(
                rect(x + width - 72., top, 32., 32.),
                "上一类",
                Action::Page((page + 8) % 9),
                Style::Button,
                false,
                true,
            );
            l.button(
                rect(x + width - 34., top, 32., 32.),
                "下一类",
                Action::Page((page + 1) % 9),
                Style::Button,
                false,
                true,
            );
        } else {
            let title = if searching {
                "搜索结果"
            } else {
                PAGES[page].0
            };
            l.text(rect(x, top, width, 34.), title, Style::Heading);
        }
        let mut y = top + 42.;
        if self.menu && compact && !searching {
            for (i, (title, _)) in PAGES.iter().enumerate() {
                let cell = (width - 8.) / 2.;
                let row = (i / 2) as f32;
                let step = ((bottom - y) / 5.).clamp(25., 42.);
                l.button(
                    rect(
                        x + (i % 2) as f32 * (cell + 8.),
                        y + row * step,
                        cell,
                        step - 3.,
                    ),
                    *title,
                    Action::Page(i),
                    Style::Nav,
                    page == i,
                    true,
                );
            }
            return l;
        }
        if searching {
            if self.results.is_empty() {
                l.text(
                    rect(x, y, width, 36.),
                    "没有匹配的设置，试试“任务栏”或“Dock”。",
                    Style::Label,
                );
            }
            for (idx, &id) in self.results.iter().enumerate().skip(self.scroll) {
                if y + 44. > bottom {
                    l.more = true;
                    break;
                }
                let entry = &ENTRIES[id];
                l.button(
                    rect(x, y, width, 42.),
                    format!("{}    /    {}", PAGES[entry.page].0, entry.name),
                    Action::Jump(id),
                    Style::Result,
                    self.selected == idx,
                    true,
                );
                y += 46.;
                l.shown += 1;
            }
        } else {
            if height > 450. {
                l.text(
                    rect(x, y, width, 22.),
                    if compact && page == 0 {
                        "方案不更改固定项和快捷键。"
                    } else {
                        PAGES[page].1
                    },
                    Style::Note,
                );
                y += 34.;
            }
            if page == 0 && self.scroll == 0 && height >= 520. {
                l.text(rect(x, y, width, 68.), "", Style::Preview);
                y += 80.;
            }
            for (id, e) in ENTRIES
                .iter()
                .enumerate()
                .filter(|(_, e)| e.page == page)
                .skip(self.scroll)
            {
                let disabled = match e.kind {
                    Kind::Replace if h.opts.preview || h.opts.probe => {
                        Some("预览模式不能接管任务栏。")
                    }
                    Kind::Login if !h.settings_state.login_editable || h.opts.preview => {
                        Some("当前实例不能修改登录启动。")
                    }
                    Kind::Update if h.opts.preview || h.settings_state.update_busy => {
                        Some("预览或更新期间不可用。")
                    }
                    _ if e.name == "面板配色" && h.prefs.finish != Finish::Clear => {
                        Some("选择无界材质后可调整配色。")
                    }
                    _ if e.name == "折射强度" && h.prefs.finish != Finish::Liquid => {
                        Some("选择液态玻璃后可调整折射。")
                    }
                    _ if e.name == "放大幅度" && !h.prefs.magnify => Some("请先开启悬停放大。"),
                    _ => None,
                };
                let enabled = disabled.is_none();
                let n = e.kind.read(&h.prefs).unwrap_or(0);
                let is_low = page == 7;
                let extra = if is_low {
                    match (h.dev.hardware, h.prefs.low_memory, h.opts.low_memory) {
                        (_, _, true) => "软件合成已生效，启动参数优先。",
                        (true, true, _) => "当前硬件合成，重启后切换到软件合成。",
                        (true, false, _) => "当前硬件合成，切换需要重启。",
                        (false, true, _) => "软件合成已生效，切换需要重启。",
                        (false, false, _) => "当前软件回退，重启时再尝试硬件合成。",
                    }
                } else if matches!(e.kind, Kind::Update)
                    && !h.settings_state.update_status.is_empty()
                {
                    h.settings_state.update_status.as_str()
                } else {
                    ""
                };
                let note = disabled.unwrap_or(e.note);
                let stacked = matches!(e.kind, Kind::Presets | Kind::Choice(..) | Kind::Slider(..));
                let double = matches!(e.kind, Kind::Presets) && width < 445.;
                let row_h = if stacked {
                    if double { 120. } else { 80. }
                } else if !extra.is_empty() {
                    95.
                } else if note.is_empty() {
                    50.
                } else {
                    68.
                };
                if y + row_h > bottom && l.shown > 0 {
                    l.more = true;
                    break;
                }
                l.text(rect(x, y, width, row_h - 5.), "", Style::Row);
                l.elements.last_mut().unwrap().selected = self.highlight == Some(id);
                let left = x + 14.;
                let inner = width - 28.;
                let label_w = if stacked { inner - 54. } else { inner - 84. };
                let label_y = if row_h == 50. { y + 9. } else { y + 4. };
                l.text(rect(left, label_y, label_w, 26.), e.name, Style::Label);
                if stacked && !note.is_empty() && width > 310. {
                    let hint = if matches!(e.kind, Kind::Presets) && width < 480. {
                        "只调整外观与悬停放大。"
                    } else {
                        note
                    };
                    let right = if matches!(e.kind, Kind::Slider(..)) {
                        76.
                    } else {
                        14.
                    };
                    l.text(
                        rect(left + 84., y + 5., width - 98. - right, 24.),
                        hint,
                        Style::Note,
                    );
                }
                if !stacked && !note.is_empty() {
                    l.text(rect(left, y + 32., inner, 22.), note, Style::Note);
                }
                if !extra.is_empty() {
                    l.text(rect(left, y + 55., inner, 22.), extra, Style::Label);
                }
                let row = rect(x + width - 92., label_y - 1., 80., 30.);
                match e.kind {
                    Kind::Presets => {
                        let cols = if double { 3 } else { 6 };
                        let cell = (inner + 4.) / cols as f32;
                        for (j, preset) in PRESETS.iter().enumerate() {
                            let area = rect(
                                left + (j % cols) as f32 * cell,
                                y + 34. + (j / cols) as f32 * 36.,
                                cell - 4.,
                                32.,
                            );
                            l.button(
                                area,
                                preset.0,
                                Action::Preset(j),
                                Style::Choice,
                                preset.matches(&h.prefs),
                                true,
                            );
                        }
                    }
                    Kind::Choice(options, ..) => {
                        let cell = (inner + 4.) / options.len() as f32;
                        for (j, label) in options.iter().enumerate() {
                            l.button(
                                rect(left + j as f32 * cell, y + 34., cell - 4., 32.),
                                *label,
                                Action::Set(id, j),
                                Style::Choice,
                                j == n,
                                enabled,
                            );
                        }
                    }
                    Kind::Slider(_, _, unit, ..) => {
                        l.text(
                            rect(x + width - 76., y + 5., 68., 24.),
                            format!("{n}{unit}"),
                            Style::Note,
                        );
                        l.button(
                            rect(left, y + 32., inner, 34.),
                            e.name,
                            Action::Slider(id),
                            Style::Slider,
                            false,
                            enabled,
                        );
                    }
                    Kind::Update | Kind::Tray => {
                        let label = if matches!(e.kind, Kind::Update) {
                            "检查更新"
                        } else {
                            "打开"
                        };
                        l.button(
                            row,
                            label,
                            Action::Invoke(id),
                            Style::Button,
                            false,
                            enabled,
                        );
                    }
                    _ => {
                        let on = match e.kind {
                            Kind::Replace => h.guard.is_some(),
                            Kind::Login => h.settings_state.login_enabled,
                            _ => n != 0,
                        };
                        l.button(
                            rect(row.right - 58., row.top, 58., 32.),
                            e.name,
                            Action::Invoke(id),
                            Style::Toggle,
                            on,
                            enabled,
                        );
                    }
                }
                y += row_h;
                l.shown += 1;
            }
        }
        let footer = height - 46.;
        if !searching {
            l.button(
                rect(x, footer, 96., 32.),
                "恢复本页默认",
                Action::Reset,
                Style::Button,
                false,
                ENTRIES
                    .iter()
                    .any(|e| e.page == page && e.kind.read(&h.prefs).is_some()),
            );
            l.button(
                rect(x + 102., footer, 60., 32.),
                "撤销",
                Action::Undo,
                Style::Button,
                false,
                self.undo.is_some(),
            );
            if page == 0 && width >= 350. {
                l.button(
                    rect(x + 168., footer, 98., 32.),
                    "上一次外观",
                    Action::RestoreLook,
                    Style::Button,
                    false,
                    self.previous_look.is_some(),
                );
            }
        }
        if self.scroll > 0 || l.more {
            l.button(
                rect(x + width - 72., footer, 32., 32.),
                "上滚",
                Action::Up,
                Style::Button,
                false,
                self.scroll > 0,
            );
            l.button(
                rect(x + width - 34., footer, 32., 32.),
                "下滚",
                Action::Down,
                Style::Button,
                false,
                l.more,
            );
        }
        l
    }
}
