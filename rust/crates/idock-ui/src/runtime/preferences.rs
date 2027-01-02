mod layout;
mod model;
pub(super) mod native;
mod paint;
#[cfg(test)]
pub(super) mod tests;

pub(crate) fn matching_settings(
    q: &str,
) -> impl Iterator<Item = (usize, &'static str, &'static str)> {
    search(q)
        .into_iter()
        .map(|i| (i, PAGES[ENTRIES[i].page].0, ENTRIES[i].name))
}

use super::{DesktopPreferences, HostState, SettingsHit, clock};
use crate::ime::SearchInputState;
use crate::picker_edit;
use layout::Layout;
use model::*;
use windows::Win32::Foundation::{HWND, WPARAM};
use windows::Win32::Graphics::Direct2D::ID2D1HwndRenderTarget;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, ReleaseCapture, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::w;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Action {
    Page(usize),
    Menu,
    Back,
    Forward,
    Jump(usize),
    Up,
    Down,
    Undo,
    Reset,
    RestoreLook,
    Preset(usize),
    Slider(usize),
    Set(usize, usize),
    Invoke(usize),
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Location {
    page: usize,
    highlight: Option<usize>,
    scroll: usize,
}

pub(super) struct Window {
    hwnd: HWND,
    edit: HWND,
    scale: f32,
    target: Option<ID2D1HwndRenderTarget>,
    controls: Vec<native::Control>,
    input: SearchInputState,
    results: Vec<usize>,
    selected: usize,
    page: usize,
    scroll: usize,
    menu: bool,
    highlight: Option<usize>,
    back: Vec<Location>,
    forward: Vec<Location>,
    focus: Option<Action>,
    hover: Option<Action>,
    dragging: Option<usize>,
    pressed: Option<Action>,
    undo: Option<(DesktopPreferences, DesktopPreferences)>,
    previous_look: Option<DesktopPreferences>,
    view: Layout,
}

impl HostState {
    pub(super) fn open_preferences(&mut self, monitor: usize, jump: Option<usize>) {
        self.begin_close_settings();
        self.finish_close_bar_panel();
        if self.preferences.is_none() {
            self.preferences = Window::create(self, monitor);
        }
        if let Some(mut win) = self.preferences.take() {
            if let Some(id) = jump {
                win.navigate(ENTRIES[id].page, Some(id));
            }
            unsafe {
                let mode = if IsIconic(win.hwnd).as_bool() {
                    SW_RESTORE
                } else {
                    SW_SHOW
                };
                let _ = ShowWindow(win.hwnd, mode);
                let _ = SetForegroundWindow(win.hwnd);
            }
            win.redraw();
            self.preferences = Some(win);
        }
    }
}

impl Window {
    fn location(&self) -> Location {
        Location {
            page: self.page,
            highlight: self.highlight,
            scroll: self.scroll,
        }
    }
    fn go(&mut self, loc: Location) {
        self.clear_search();
        self.menu = false;
        self.page = loc.page;
        self.highlight = loc.highlight;
        self.scroll = loc.scroll;
        self.focus = None;
        self.hover = None;
    }
    fn navigate(&mut self, page: usize, highlight: Option<usize>) {
        let scroll = highlight.map_or(0, |i| {
            ENTRIES[..i].iter().filter(|e| e.page == page).count()
        });
        let loc = Location {
            page,
            highlight,
            scroll,
        };
        if self.location() != loc {
            if self.back.len() >= 64 {
                self.back.remove(0);
            }
            self.back.push(self.location());
            self.forward.clear();
        }
        self.go(loc);
    }
    fn clear_search(&mut self) {
        self.input.clear();
        self.input.focused = false;
        self.results.clear();
        self.selected = 0;
        unsafe {
            let _ = KillTimer(Some(self.hwnd), 1);
            let _ = SetWindowTextW(self.edit, w!(""));
            let _ = SetFocus(Some(self.hwnd));
        }
    }
    fn focus_search(&mut self) {
        self.menu = false;
        self.focus = None;
        self.input.focus_caret(clock::tick_ms());
        let r = self.view.search;
        picker_edit::focus(
            self.edit,
            ((r.left + 30.) * self.scale) as i32,
            ((r.top + 10.) * self.scale) as i32,
            false,
        );
        unsafe {
            let ms = GetCaretBlinkTime();
            if ms > 0 && ms != u32::MAX {
                let _ = SetTimer(Some(self.hwnd), 1, ms, None);
            }
        }
    }
    fn sync_input(&mut self, msg: u32) {
        let (text, caret) = picker_edit::read(self.edit);
        if self.input.text != text {
            self.results = search(&text);
            self.input.text = text;
            self.selected = 0;
            self.scroll = 0;
        }
        self.input.caret = caret;
        self.input.focus_caret(clock::tick_ms());
        match msg {
            WM_IME_STARTCOMPOSITION => self.input.on_ime_start(),
            WM_IME_COMPOSITION => {
                use windows::Win32::UI::Input::Ime::GCS_COMPSTR;
                self.input
                    .on_ime_composition(self.edit.0 as isize, GCS_COMPSTR.0 as isize);
            }
            WM_IME_ENDCOMPOSITION => self.input.on_ime_end(),
            _ => {}
        }
    }
    fn commit(&mut self, h: &mut HostState, next: DesktopPreferences) {
        if h.prefs == next {
            return;
        }
        self.undo = Some((h.prefs.clone(), next.clone()));
        if h.prefs.low_memory != next.low_memory && self.page == 7 {
            h.prefs.low_memory = next.low_memory;
            h.save_preferences();
            return;
        }
        h.apply_preferences(next);
        h.rebuild_dock_items(true);
        h.sync_persistent_stage();
        h.update_islands();
        h.ensure_anim_timer();
    }
    fn adjust(&mut self, h: &mut HostState, i: usize, value: usize) {
        let mut next = h.prefs.clone();
        let kind = ENTRIES[i].kind;
        kind.write(&mut next, value);
        if self.dragging == Some(i) {
            if next != h.prefs {
                if let Some((_, after)) = &mut self.undo {
                    *after = next.clone();
                }
                h.apply_preferences(next);
            }
        } else {
            self.commit(h, next);
        }
    }
    fn activate(&mut self, h: &mut HostState, a: Action) {
        let mut next = h.prefs.clone();
        match a {
            Action::Page(p) => self.navigate(p, None),
            Action::Jump(i) => self.navigate(ENTRIES[i].page, Some(i)),
            Action::Menu => self.menu = !self.menu,
            Action::Back if !self.input.text.is_empty() => {
                self.clear_search();
                self.scroll = 0;
            }
            Action::Back => {
                if let Some(loc) = self.back.pop() {
                    self.forward.push(self.location());
                    self.go(loc);
                }
            }
            Action::Forward => {
                if let Some(loc) = self.forward.pop() {
                    self.back.push(self.location());
                    self.go(loc);
                }
            }
            Action::Up => self.scroll = self.scroll.saturating_sub(1),
            Action::Down => {
                if self.view.more {
                    self.scroll += 1;
                }
            }
            Action::Undo => {
                if let Some((before, after)) = self.undo.take() {
                    // Do not replace pins or unrelated preferences changed elsewhere.
                    for e in ENTRIES {
                        if let Some(old) = e.kind.read(&before)
                            && e.kind.read(&after) != Some(old)
                            && e.kind.read(&after) == e.kind.read(&next)
                        {
                            e.kind.write(&mut next, old);
                        }
                    }
                    h.apply_preferences(next);
                    h.rebuild_dock_items(true);
                    h.sync_persistent_stage();
                    h.update_islands();
                }
            }
            Action::Reset => {
                let original = DesktopPreferences::default();
                for e in ENTRIES.iter().filter(|e| e.page == self.page) {
                    if let Some(value) = e.kind.read(&original) {
                        e.kind.write(&mut next, value);
                    }
                }
                self.commit(h, next);
            }
            Action::RestoreLook => {
                if let Some(old) = self.previous_look.take() {
                    copy_appearance(&old, &mut next);
                    self.commit(h, next);
                }
            }
            Action::Preset(j) => {
                PRESETS[j].apply(&mut next);
                if h.prefs != next {
                    self.previous_look = Some(h.prefs.clone());
                    self.commit(h, next);
                }
            }
            Action::Set(i, n) => self.adjust(h, i, n),
            Action::Slider(_) => {}
            Action::Invoke(i) => {
                let kind = ENTRIES[i].kind;
                if let Some(value) = kind.read(&h.prefs) {
                    self.adjust(h, i, 1 - value);
                } else {
                    let hit = match kind {
                        Kind::Replace => SettingsHit::Toggle("replace"),
                        Kind::Login => SettingsHit::Toggle("login"),
                        Kind::Tray => SettingsHit::OpenTray,
                        Kind::Update => SettingsHit::CheckUpdates,
                        _ => return,
                    };
                    h.handle_settings_click(hit, Default::default(), 0.);
                }
            }
        }
    }
    fn hit(&self, x: f32, y: f32) -> Option<Action> {
        self.view.elements.iter().find_map(|e| {
            let r = e.area;
            if e.enabled && r.left <= x && x <= r.right && r.top <= y && y <= r.bottom {
                e.action
            } else {
                None
            }
        })
    }
    fn slide(&mut self, h: &mut HostState, i: usize, x: f32) {
        if let Kind::Slider(lo, hi, ..) = ENTRIES[i].kind
            && let Some(e) = self
                .view
                .elements
                .iter()
                .find(|e| e.action == Some(Action::Slider(i)))
        {
            let t = super::slider_frac(e.area, x);
            let n = lo as usize + (t * f64::from(hi - lo)).round() as usize;
            self.adjust(h, i, n);
        }
    }
    fn mouse(&mut self, h: &mut HostState, msg: u32, x: f32, y: f32) {
        self.hover = self.hit(x, y);
        match msg {
            WM_LBUTTONDOWN => {
                let r = self.view.search;
                if x >= r.left && x <= r.right && y >= r.top && y <= r.bottom {
                    self.focus_search();
                    crate::widgets::search_click(&h.dev, r, &mut self.input, x);
                    let pos = self
                        .input
                        .text
                        .chars()
                        .take(self.input.caret)
                        .map(char::len_utf16)
                        .sum();
                    picker_edit::place_caret(self.edit, pos);
                    return;
                }
                self.input.focused = false;
                unsafe {
                    let _ = KillTimer(Some(self.hwnd), 1);
                    let _ = SetFocus(Some(self.hwnd));
                    let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetCapture(self.hwnd);
                }
                self.pressed = self.hover;
                self.focus = self.hover;
                if let Some(Action::Slider(i)) = self.hover {
                    self.undo = Some((h.prefs.clone(), h.prefs.clone()));
                    self.dragging = Some(i);
                    self.slide(h, i, x);
                }
            }
            WM_MOUSEMOVE => {
                if let Some(i) = self.dragging {
                    self.slide(h, i, x);
                }
            }
            WM_LBUTTONUP => {
                self.dragging = None;
                unsafe {
                    let _ = ReleaseCapture();
                }
                if let Some(a) = self.pressed.take()
                    && self.hover == Some(a)
                {
                    self.activate(h, a);
                }
            }
            _ => {}
        }
    }
    fn key(&mut self, h: &mut HostState, vk: usize, ctrl: bool, alt: bool, shift: bool) -> bool {
        match vk {
            70 if ctrl => self.focus_search(),
            37 if alt => self.activate(h, Action::Back),
            39 if alt => self.activate(h, Action::Forward),
            27 if self.input.composing => return false,
            27 if self.menu => self.menu = false,
            27 if self.input.focused || !self.input.text.is_empty() => {
                self.clear_search();
                self.scroll = 0;
            }
            27 => unsafe {
                let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), Default::default());
            },
            9 => {
                let actions: Vec<_> = self
                    .view
                    .elements
                    .iter()
                    .filter(|e| e.enabled)
                    .filter_map(|e| e.action)
                    .collect();
                let index = actions
                    .iter()
                    .position(|a| Some(*a) == self.focus)
                    .map_or(0, |i| i + 1);
                let next = if shift {
                    (index + actions.len()) % (actions.len() + 1)
                } else {
                    (index + 1) % (actions.len() + 1)
                };
                if next == 0 {
                    self.focus_search();
                } else {
                    self.input.focused = false;
                    self.focus = Some(actions[next - 1]);
                    unsafe {
                        let _ = KillTimer(Some(self.hwnd), 1);
                        let _ = SetFocus(Some(self.hwnd));
                    }
                }
            }
            38 | 40 if self.input.focused && !self.input.composing => {
                if vk == 38 {
                    self.selected = self.selected.saturating_sub(1);
                } else {
                    self.selected = (self.selected + 1).min(self.results.len().saturating_sub(1));
                }
                if self.selected < self.scroll {
                    self.scroll = self.selected;
                }
                if self.selected >= self.scroll + self.view.shown.max(1) {
                    self.scroll = self.selected + 1 - self.view.shown.max(1);
                }
            }
            13 if self.input.focused && !self.input.composing => {
                if let Some(&i) = self.results.get(self.selected) {
                    self.activate(h, Action::Jump(i));
                }
            }
            33 => self.activate(h, Action::Up),
            34 => self.activate(h, Action::Down),
            37..=40 if !self.input.focused => {
                if let Some(Action::Slider(i)) = self.focus {
                    let value = ENTRIES[i].kind.read(&h.prefs).unwrap();
                    self.adjust(
                        h,
                        i,
                        if vk == 37 || vk == 40 {
                            value.saturating_sub(1)
                        } else {
                            value + 1
                        },
                    );
                } else {
                    self.activate(
                        h,
                        if vk == 38 || vk == 37 {
                            Action::Up
                        } else {
                            Action::Down
                        },
                    );
                }
            }
            13 | 32 if !self.input.focused => {
                if let Some(a) = self.focus
                    && self
                        .view
                        .elements
                        .iter()
                        .any(|e| e.enabled && e.action == Some(a))
                {
                    self.activate(h, a);
                }
            }
            _ => return false,
        }
        true
    }
}
