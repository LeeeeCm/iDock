use super::*;
use idock_core::preferences::IslandStyle;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F as Rect;
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, RGN_OR, SetWindowRgn,
};
use windows::Win32::System::Power::*;
use windows::Win32::System::SystemServices::GUID_VIDEO_CURRENT_MONITOR_BRIGHTNESS;
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows::Win32::UI::WindowsAndMessaging::{
    DEVICE_NOTIFY_WINDOW_HANDLE, PBT_POWERSETTINGCHANGE, SetForegroundWindow, WM_POWERBROADCAST,
};
mod drop_target;
pub(crate) use drop_target::DRAG_EVENT;
mod media;
mod paint;
mod share;
mod timer;
use media::{Command, Event, Track, Worker};
use timer::{Countdown, Drag, Phase, Wheels};
use windows::Win32::UI::WindowsAndMessaging::{WM_CANCELMODE, WM_MBUTTONDOWN, WM_MBUTTONUP};

const WIDTH: f32 = 608.;
const CENTER: f32 = WIDTH / 2.;

// Analytical damped oscillator. Preserve velocity when the pointer reverses,
// independent of the message loop cadence or the display refresh rate.
fn advance(x: &mut f32, v: &mut f32, open: bool, dt: f32) {
    let (goal, response, damping) = if open {
        (1., 0.42, 0.80)
    } else {
        (0., 0.45, 1.)
    };
    let omega = std::f32::consts::TAU / response;
    let delta = *x - goal;
    let rate = damping * omega;
    let envelope = (-rate * dt).exp();
    let freq = omega * (1.0_f32 - damping * damping).sqrt();
    let (cos, sinc) = if freq > 0. {
        ((freq * dt).cos(), (freq * dt).sin() / freq)
    } else {
        (1., dt)
    };
    *x = goal + envelope * (delta * cos + (*v + rate * delta) * sinc);
    *v = envelope * (*v * cos - (rate * *v + omega * omega * delta) * sinc);
    if (*x - goal).abs() < 0.0008 && v.abs() < 0.025 {
        *x = goal;
        *v = 0.;
    }
}

const HEIGHT: f32 = 224.;
pub(crate) fn compact_width(screen: f32) -> f32 {
    (screen - 336.).clamp(124., 226.)
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Action {
    Tab(usize),
    Close,
    SwitchSource,
    Playback(usize),
    Seek,
    Skip(i64),
    Volume,
    Mute,
    Month(i32),
    Reveal(usize),
    Remove(usize),
    Copy(usize),
    Share(usize),
    Page(i32),
    Wheel(usize),
    Preset(u32),
    AddMinute,
    Start,
    Pause,
    Resume,
    Restart,
    Done,
    Cancel,
}
#[derive(Default)]
struct Model {
    track: Option<Track>,
    levels: [f32; 5],
    sound: Option<SoundState>,
    battery: Option<(u8, bool)>,
    hud: Option<(String, i64)>,
    track_hint: i64,
    files: Vec<String>,
    timer: Countdown,
    second: i64,
    minute: u16,
}
impl Model {
    fn stash(&mut self, paths: Vec<String>) {
        if paths.is_empty() {
            return;
        }
        let total = self.files.len() + paths.len();
        let mut seen = std::collections::HashSet::with_capacity(paths.len());
        let mut newest = paths.iter().rev().filter(|p| seen.insert(p.as_str()))
            .cloned().collect::<Vec<_>>();
        self.files.retain(|p| !seen.contains(p.as_str()));
        newest.append(&mut self.files);
        self.files = newest;
        let repeated = total - self.files.len();
        let count = self.files.len();
        self.notify(if repeated == 0 {
            format!("已暂存 {count} 项")
        } else {
            format!("共 {count} 项 · 重复 {repeated} 项已置顶")
        });
    }

    fn available_file(&mut self, index: usize) -> Option<&str> {
        if !std::path::Path::new(self.files.get(index)?).exists() {
            self.notify("文件不可用，可移出暂存");
            return None;
        }
        Some(&self.files[index])
    }

    fn notify(&mut self, text: impl Into<String>) {
        self.hud = Some((text.into(), clock::tick_ms() + 1900));
    }
    fn update(&mut self, worker: &Worker, bat: Option<(u8, bool)>) -> bool {
        let now = clock::tick_ms();
        let mut dirty = self.timer.tick(now);
        if self.track_hint != 0 && now >= self.track_hint {
            self.track_hint = 0;
            dirty = true;
        }
        if self.hud.as_ref().is_some_and(|h| now >= h.1) {
            self.hud = None;
            dirty = true;
        }
        if self.second != now / 1000 {
            let st = unsafe { GetLocalTime() };
            let minute = st.wHour * 60 + st.wMinute;
            dirty |= minute != self.minute;
            self.minute = minute;
            self.second = now / 1000;
        }
        if bat != self.battery {
            if let (Some((_, old)), Some((pct, ac))) = (self.battery, bat) {
                if old != ac || (!ac && matches!(pct, 10 | 20)) {
                    self.notify(format!(
                        "{}  {pct}%",
                        if ac { "接通电源" } else { "电池供电" }
                    ));
                }
            }
            self.battery = bat;
            dirty = true;
        }
        while let Ok(event) = worker.rx.try_recv() {
            if matches!(event, Event::Track(None)) && self.track.is_none() {
                continue;
            }
            dirty = true;
            match event {
                Event::Sound(s) => {
                    if self.sound.is_some() {
                        self.notify(if s.muted {
                            "已静音".into()
                        } else {
                            format!("音量  {}%", s.level)
                        });
                    }
                    self.sound = Some(s);
                }
                Event::Track(mut t) => {
                    if let (Some(old), Some(next)) = (&mut self.track, &mut t) {
                        if old.revision != next.revision {
                            self.track_hint = now + 2400;
                        }
                        if old.revision == next.revision && old.title == next.title
                            && old.artist == next.artist
                            && next.cover.is_none()
                        {
                            next.cover = old.cover.take();
                        }
                    }
                    self.track = t;
                }
                Event::Error => self.notify("操作不可用"),
            }
        }
        dirty
    }
    fn remaining(&self) -> Option<String> {
        self.timer.display(clock::tick_ms())
    }
}
#[derive(Default)]
pub(super) struct Islands {
    drag: Option<String>,
    brightness: Option<u8>,
    power: Option<HPOWERNOTIFY>,
    windows: Vec<Island>,
    model: Model,
    worker: Option<Worker>,
}
struct Island {
    reduced: bool,
    drop_target: Option<drop_target::Registration>,
    drag: Option<Drag>,
    wheels: Wheels,
    drag_from: Option<usize>,
    share: Option<share::Share>,
    pressed: Option<(usize, f32, f32)>,
    previous: HWND,
    hwnd: HWND,
    surface: Option<TransparentSurface>,
    x: i32,
    y: i32,
    scale: f32,
    screen: f32,
    style: IslandStyle,
    visible: bool,
    open: bool,
    blocked: bool,
    inside_since: Option<i64>,
    leave: i64,
    #[cfg(test)]
    short_canvas: bool,
    #[cfg(test)]
    full_until: i64,
    compact: f32,
    target: f32,
    velocity: f32,
    progress: f32,
    dirty: bool,
    tab: usize,
    page: usize,
    month: i32,
    hits: Vec<(Rect, Action)>,
    hover: Option<Action>,
    hover_motion: crate::motion_fx::HoverMotion<Action>,
    hover_moving: bool,
    focus: Option<usize>,
    contour: Option<paint::Contour>,
    mask: Option<(i32, i32, i32)>,
}
impl HostState {
    pub(super) fn update_islands(&mut self) {
        let style = self.prefs.island;
        if self.opts.probe || style == IslandStyle::Off {
            if self.islands.worker.is_some() {
                self.islands.close();
            }
            return;
        }
        let islands = &mut self.islands;
        let worker = islands.worker.get_or_insert_with(Worker::new);
        let bat = self
            .bar_state
            .battery
            .filter(|b| b.has_battery)
            .map(|b| (b.percent, b.plugged_in));
        let dirty = islands.model.update(worker, bat);
        let mut pt = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        let mut moving = false;
        let mut meter_visible = false;
        let mut meter_changed = false;
        if let Ok(peaks) = worker.levels.try_lock() {
            meter_changed = islands.model.levels != *peaks;
            islands.model.levels = *peaks;
        }
        for (idx, m) in self.monitors.iter().enumerate() {
            if islands.windows.len() <= idx {
                let Some(w) = Island::new(&self.dev, &m.display, style) else {
                    break;
                };
                if idx == 0 {
                    islands.power = unsafe {
                        RegisterPowerSettingNotification(
                            HANDLE(w.hwnd.0),
                            &GUID_VIDEO_CURRENT_MONITOR_BRIGHTNESS,
                            DEVICE_NOTIFY_WINDOW_HANDLE,
                        )
                    }
                    .ok();
                }
                islands.windows.push(w);
            }
            let w = &mut islands.windows[idx];
            // The island remains reachable when a maximized window hides the menu.
            if m.fullscreen {
                w.hide();
                continue;
            }
            w.alert(&islands.model.timer);
            if let Some(Drag::Seek { revision, .. }) = w.drag
                && islands
                    .model
                    .track
                    .as_ref()
                    .is_none_or(|t| t.revision != revision || !t.enabled[3])
            {
                w.end_drag();
            }
            #[cfg(test)]
            if w.short_canvas && w.full_until > 0 && clock::tick_ms() >= w.full_until {
                w.dirty = true;
            }
            w.dirty |= dirty || style != w.style || !w.visible;
            w.reduced = self.opts.reduce_motion;
            if !w.reduced
                && !w.open
                && islands.model.track.as_ref().is_some_and(|t| t.playing)
                && islands.model.hud.is_none()
                && islands.model.timer.phase == Phase::Setting
            {
                meter_visible = !islands.model.sound.is_some_and(|s| s.muted);
                w.dirty |= meter_visible && meter_changed;
            }
            w.style = style;
            w.target = w.compact_target(&islands.model);
            if !w.visible || w.reduced {
                w.compact = w.target;
            }
            w.pointer(
                (pt.x - w.x) as f32 / w.scale,
                (pt.y - w.y) as f32 / w.scale,
                &islands.model,
            );
            if w.open && unsafe { GetAsyncKeyState(27) } < 0 {
                if islands.model.timer.alerts(w.hwnd.0 as isize) {
                    islands.model.timer.reset();
                }
                w.collapse();
            }
            if w.dirty && !w.moving() {
                w.paint(&self.dev, &islands.model);
            }
            if !w.visible {
                unsafe {
                    let _ = ShowWindow(w.hwnd, SW_SHOWNOACTIVATE);
                }
                displays::raise_overlay(w.hwnd.0 as isize);
                w.visible = true;
            }
            moving |= w.moving();
        }
        worker
            .meter_visible
            .store(meter_visible, std::sync::atomic::Ordering::Relaxed);
        if moving {
            self.ensure_anim_timer();
        }
    }
}
impl Island {
    fn new(dev: &GraphicsDevice, d: &displays::Display, style: IslandStyle) -> Option<Self> {
        let hwnd = create_transparent_hwnd("iDockIslandWnd", "iDock 灵动岛", dev.hardware, true)?;
        let scale = (d.scale as f32)
            .min((d.bounds.width() - 12) as f32 / WIDTH)
            .min(d.bounds.height() as f32 / HEIGHT);
        let x = d.bounds.left + (d.bounds.width() - (WIDTH * scale).round() as i32) / 2;
        let y = d.bounds.top;
        displays::move_window(
            hwnd.0 as isize,
            x,
            y,
            Some((WIDTH * scale).round() as i32),
            Some((HEIGHT * scale).round() as i32),
        );
        let drop_target = drop_target::Registration::new(hwnd);
        if drop_target.is_none() {
            unsafe {
                DragAcceptFiles(hwnd, true);
            }
        }
        Some(Self {
            drop_target,
            drag: None,
            wheels: Wheels::default(),
            drag_from: None,
            reduced: false,
            share: None,
            pressed: None,
            previous: HWND::default(),
            hwnd,
            surface: Some(TransparentSurface::new(hwnd.0 as isize, scale * 96.)),
            x,
            y,
            scale,
            screen: d.bounds.width() as f32 / d.scale as f32,
            style,
            visible: false,
            open: false,
            blocked: false,
            inside_since: None,
            leave: 0,
            #[cfg(test)]
            short_canvas: dev.hardware && std::env::var_os("IDOCK_TEST_SHORT_CANVAS").is_some(),
            #[cfg(test)]
            full_until: 0,
            compact: 0.,
            target: 0.,
            velocity: 0.,
            progress: 0.,
            dirty: true,
            tab: 0,
            page: 0,
            month: 0,
            hits: vec![],
            hover: None,
            hover_motion: Default::default(),
            hover_moving: false,
            focus: None,
            contour: None,
            mask: None,
        })
    }
    fn restore_focus(&mut self) {
        let prev = std::mem::take(&mut self.previous);
        unsafe {
            if !prev.is_invalid() && GetForegroundWindow() == self.hwnd {
                let _ = SetForegroundWindow(prev);
            }
        }
    }
    fn hide(&mut self) {
        self.end_drag();
        self.wheels = Wheels::default();
        if self.visible {
            self.restore_focus();
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            self.visible = false;
            self.open = false;
            self.progress = 0.;
            self.velocity = 0.;
            self.inside_since = None;
            self.focus = None;
            self.hits.clear();
            if let Some(surface) = &mut self.surface {
                surface.release_graphics();
            }
        }
    }
    fn collapse(&mut self) {
        self.end_drag();
        self.wheels = Wheels::default();
        self.restore_focus();
        self.open = false;
        self.blocked = true;
        self.focus = None;
        self.dirty = true;
    }
    fn moving(&self) -> bool {
        (!matches!(self.drag, Some(Drag::Wheel { .. })) && self.wheels.offset != [0.; 3])
            || self.hover_moving
            || self.compact != self.target
            || self.velocity != 0.
            || self.progress != if self.open { 1. } else { 0. }
    }
    fn compact_target(&self, model: &Model) -> f32 {
        compact_width(self.screen).min(
            if model.track.is_some() || model.hud.is_some() || model.timer.phase != Phase::Setting {
                226.
            } else if self.style == IslandStyle::Capsule {
                126.
            } else {
                164.
            },
        )
    }
    fn rect(&self, model: &Model) -> Rect {
        let p = self.progress.clamp(0., 1.02);
        let capsule = self.style == IslandStyle::Capsule;
        let top = if capsule { 4. } else { 0. };
        let compact = if self.compact == 0. {
            self.compact_target(model)
        } else {
            self.compact
        };
        let left = (WIDTH - compact) * 0.5 * (1. - p) + 14. * p;
        let h = if capsule { 24. } else { 30. };
        Rect {
            left,
            top,
            right: WIDTH - left,
            bottom: top + h + (208. - h) * p,
        }
    }
    fn hit(&self, x: f32, y: f32) -> Option<Action> {
        self.hits
            .iter()
            .find(|(r, _)| contains(*r, x, y))
            .map(|h| h.1)
    }
    fn pointer(&mut self, x: f32, y: f32, m: &Model) {
        let now = clock::tick_ms();
        let inside = self.contour.as_ref().map_or_else(
            || contains(self.rect(m), x, y),
            |c| c.contains(crate::device::pt(x, y)),
        );
        if inside {
            self.leave = self.leave.max(now + 170);
            if !self.blocked && now - *self.inside_since.get_or_insert(now) >= 115 {
                self.open = true;
            }
        } else {
            self.inside_since = None;
            self.blocked = false;
            if now > self.leave
                && self.drag.is_none()
                && !m.timer.alerts(self.hwnd.0 as isize)
                && self.drag_from.is_none()
                && self.focus.is_none()
                && self.pressed.is_none()
            {
                if self.open {
                    self.restore_focus();
                }
                self.open = false;
            }
        }
        let hit = self.hit(x, y);
        if hit != self.hover {
            self.hover = hit;
            self.hover_moving = true;
            self.dirty = true;
        }
    }
    fn paint(&mut self, dev: &GraphicsDevice, m: &Model) {
        let rect = self.rect(m);
        let px = |v: f32| (v * self.scale).round() as i32;
        if self.contour.as_ref().is_none_or(|c| c.rect != rect) {
            let Ok(path) = paint::Contour::new(dev, rect, self.style) else {
                self.dirty = true;
                return;
            };
            self.contour = Some(path);
        }
        // The integer HRGN only bounds the transparent HWND. Keep a physical
        // pixel outside the curve so D2D's fractional alpha survives composition.
        let key = (px(rect.left), px(rect.top), px(rect.bottom));
        if self.mask != Some(key) {
            let radius = if self.style == IslandStyle::Capsule {
                (rect.bottom - rect.top).min(48.)
            } else {
                28.
            };
            unsafe {
                let mask = CreateRoundRectRgn(
                    key.0 - 2,
                    if key.1 == 0 { -px(radius) } else { key.1 - 2 },
                    px(rect.right) + 3,
                    key.2 + 3,
                    px(radius),
                    px(radius),
                );
                if !mask.is_invalid() {
                    if key.1 == 0 {
                        let wings = CreateRectRgn(
                            key.0 - px(7.) - 1,
                            0,
                            px(rect.right + 7.) + 1,
                            px(7.) + 1,
                        );
                        if !wings.is_invalid() {
                            let _ = CombineRgn(Some(mask), Some(mask), Some(wings), RGN_OR);
                            let _ = DeleteObject(wings.into());
                        }
                    }
                    if SetWindowRgn(self.hwnd, Some(mask), false) == 0 {
                        let _ = DeleteObject(mask.into());
                    } else {
                        self.mask = Some(key);
                    }
                }
            }
        }
        let mut hits = vec![];
        let mut surface = self.surface.take().expect("island paint is not reentrant");
        let mut drawn = false;
        let height = HEIGHT;
        // Keep the HWND, local x origin, HRGN and hit coordinates fixed. Only
        // the transparent lower rows of the composition buffer are omitted.
        #[cfg(test)]
        let height = if self.short_canvas {
            let now=clock::tick_ms();
            if self.open || self.progress!=0. || self.velocity!=0. {
                self.full_until=now+750;
            }
            if now>=self.full_until { self.full_until=0; 36. } else { HEIGHT }
        } else { height };
        let result = surface.paint_cached(dev, px(WIDTH) as u32, px(height) as u32, |rt, cache| {
            if self.scale < 1. {
                unsafe {
                    rt.SetDpi(self.scale * 96., self.scale * 96.);
                }
            }
            drawn = paint::draw(self, m, dev, rt, cache, &mut hits).is_ok();
            if self.scale < 1. {
                unsafe {
                    rt.SetDpi(96., 96.);
                }
            }
        });
        self.surface = Some(surface);
        self.hits = hits;
        self.dirty = !drawn || result.is_err();
    }
}
fn contains(r: Rect, x: f32, y: f32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}
impl Islands {
    pub(super) fn timer_block(&self,idx:usize)->Option<&'static str>{
        if self.windows.get(idx).is_none(){
            Some("请先在偏好设置中开启灵动岛")
        }else if self.model.timer.phase!=Phase::Setting{
            Some("请先在灵动岛结束当前倒计时")
        }else{None}
    }

    pub(super) fn start_from_search(&mut self,idx:usize,seconds:u32)->bool{
        if self.timer_block(idx).is_some() || !(1..86400).contains(&seconds) {return false;}
        let w=&mut self.windows[idx];
        self.model.timer.set_seconds(seconds);
        self.model.timer.start(clock::tick_ms(),w.hwnd.0 as isize);
        w.tab=3;
        w.wheels=Wheels::default();
        w.open=true;
        w.leave=clock::tick_ms()+1800;
        w.focus=None;
        for win in &mut self.windows {win.dirty=true;}
        true
    }
    #[cfg(test)]
    pub(super) fn check_search_timer(&self, idx: usize, fullscreen: bool) {
        let w = &self.windows[idx];
        assert!(matches!(self.model.timer.phase, Phase::Running(_)));
        assert_eq!(self.model.timer.duration(), 1_500_000);
        assert_eq!(self.model.timer.owner, w.hwnd.0 as isize);
        assert_eq!(w.tab, 3);
        assert_eq!(w.visible && w.open, !fullscreen);
        eprintln!("timer monitor={idx} fullscreen={fullscreen} visible={} open={}", w.visible, w.open);
    }

    pub(super) fn expanded(&self) -> bool {
        self.windows.iter().any(|w| w.visible && w.open)
    }

    pub(super) fn expanded_on(&self, idx: usize) -> bool {
        self.windows.get(idx).is_some_and(|w| w.visible && (w.open || w.progress > 0.))
    }

    pub(super) fn dismiss_outside(&mut self, x: i32, y: i32) -> bool {
        let mut changed = false;
        for w in &mut self.windows {
            if !w.open
                || !w.visible
                || w.drag.is_some()
                || w.drag_from.is_some()
                || w.pressed.is_some()
            {
                continue;
            }
            let point = crate::device::pt((x - w.x) as f32 / w.scale, (y - w.y) as f32 / w.scale);
            if w.contour.as_ref().is_some_and(|c| c.contains(point)) {
                continue;
            }
            if self.model.timer.alerts(w.hwnd.0 as isize) {
                self.model.timer.reset();
            }
            w.collapse();
            changed = true;
        }
        changed
    }
    pub(super) fn raise_on(&self, idx: usize) {
        if let Some(w) = self.windows.get(idx).filter(|w| w.visible) {
            displays::raise_overlay(w.hwnd.0 as isize);
        }
    }
    pub(super) fn take_drag(&mut self) -> Option<String> {
        self.drag.take()
    }
    pub(super) fn pause_polling(&self, paused: bool) {
        if let Some(worker)=&self.worker {
            let _=worker.tx.send(Command::PausePolling(paused));
        }
    }
    pub(super) fn close(&mut self) {
        if let Some(power) = self.power.take() {
            unsafe {
                let _ = UnregisterPowerSettingNotification(power);
            }
        }
        self.brightness = None;
        self.model.timer.reset();
        self.model.hud = None;
        self.worker = None;
        for mut w in self.windows.drain(..) {
            w.drop_target = None;
            w.share = None;
            w.restore_focus();
            drop(w.surface.take());
            unsafe {
                let _ = DestroyWindow(w.hwnd);
            }
        }
        self.model.track = None;
        self.model.sound = None;
    }
    pub(super) fn animate(&mut self, dev: &GraphicsDevice, dt: f64, reduced: bool) -> bool {
        let mut active = false;
        for w in &mut self.windows {
            if w.visible && (w.moving() || w.dirty) {
                w.hover_moving = w.hover_motion.step(w.hover, dt, reduced);
                if !matches!(w.drag, Some(Drag::Wheel { .. })) {
                    w.wheels.settle(dt as f32, reduced);
                }
                let dx = w.target - w.compact;
                w.compact = if reduced || dx.abs() < 0.5 {
                    w.target
                } else {
                    w.compact + dx * (1. - (-dt as f32 * 26.).exp())
                };
                if reduced {
                    w.progress = if w.open { 1. } else { 0. };
                    w.velocity = 0.;
                } else {
                    advance(&mut w.progress, &mut w.velocity, w.open, dt as f32);
                }
                if !w.open && w.progress == 0. {
                    w.tab = if self.model.timer.phase == Phase::Setting {
                        0
                    } else {
                        3
                    };
                    w.page = 0;
                }
                w.paint(dev, &self.model);
                active |= w.moving();
            }
        }
        active
    }
    pub(super) fn message(
        &mut self,
        hwnd: HWND,
        msg: u32,
        wp: WPARAM,
        lp: LPARAM,
    ) -> Option<LRESULT> {
        let w = self.windows.iter_mut().find(|w| w.hwnd == hwnd)?;
        let m = &mut self.model;
        let (x, y) = lparam_xy(lp);
        let (x, y) = (x as f32 / w.scale, y as f32 / w.scale);
        let dispatch = |cmd: Option<Command>| {
            if let (Some(worker), Some(command)) = (&self.worker, cmd) {
                let _ = worker.tx.send(command);
            }
        };
        let action = match msg {
            WM_POWERBROADCAST if wp.0 == PBT_POWERSETTINGCHANGE as usize && lp.0 != 0 => {
                // The OS supplies a variable-size POWERBROADCAST_SETTING for this message.
                let setting = unsafe { &*(lp.0 as *const POWERBROADCAST_SETTING) };
                if setting.PowerSetting == GUID_VIDEO_CURRENT_MONITOR_BRIGHTNESS
                    && setting.DataLength == 4
                {
                    let pct =
                        unsafe { std::ptr::read_unaligned(setting.Data.as_ptr().cast::<u32>()) };
                    if pct <= 100
                        && self
                            .brightness
                            .replace(pct as u8)
                            .is_some_and(|v| v != pct as u8)
                    {
                        m.notify(format!("亮度  {pct}%"));
                        for i in &mut self.windows {
                            i.dirty = true;
                        }
                    }
                }
                return Some(LRESULT(1));
            }
            WM_MOUSEACTIVATE => {
                let fg = unsafe { GetForegroundWindow() };
                if fg != hwnd {
                    w.previous = fg;
                }
                return Some(LRESULT(1));
            }
            WM_NCHITTEST => {
                let (sx, sy) = lparam_xy(lp);
                let point = crate::device::pt(
                    ((sx - w.x) as f32 + 0.5) / w.scale,
                    ((sy - w.y) as f32 + 0.5) / w.scale,
                );
                let hit = w.contour.as_ref().is_some_and(|c| c.contains(point));
                return Some(LRESULT(if hit {
                    HTCLIENT as isize
                } else {
                    HTTRANSPARENT as isize
                }));
            }
            WM_CLOSE => Some(Action::Close),
            WM_GETOBJECT => {
                return uia::handle_wm_getobject(hwnd.0 as isize, wp, lp, "Island", "灵动岛");
            }
            WM_DROPFILES | DRAG_EVENT => {
                let (over, paths) = if msg == WM_DROPFILES {
                    (false, HostState::dropped_paths(HDROP(wp.0 as *mut c_void)))
                } else {
                    w.drop_target.as_ref()?.take()
                };
                if over {
                    w.drag_from.get_or_insert(w.tab);
                } else if paths.is_empty() {
                    if let Some(old) = w.drag_from.take() {
                        w.tab = old;
                        w.leave = clock::tick_ms() + 120;
                        w.dirty = true;
                    }
                    return Some(LRESULT(0));
                } else {
                    w.drag_from = None;
                }
                m.stash(paths);
                w.tab = 1;
                w.open = true;
                w.page = 0;
                w.leave = clock::tick_ms() + if over { 200 } else { 1500 };
                None
            }
            WM_LBUTTONDOWN | WM_MBUTTONDOWN => {
                if w.drag.is_some() {
                    return Some(LRESULT(0));
                }
                if w.open && w.progress >= 0.85 && w.begin_drag(m, x, y, msg == WM_MBUTTONDOWN) {
                    dispatch(w.move_drag(m, x, y, false));
                    None
                } else if msg == WM_MBUTTONDOWN {
                    None
                } else if !w.open || w.progress < 0.85 {
                    w.leave = clock::tick_ms() + 550;
                    w.open = true;
                    w.blocked = false;
                    None
                } else if let Some(Action::Reveal(i)) = w.hit(x, y) {
                    w.pressed = Some((i, x, y));
                    unsafe {
                        let _ = SetCapture(hwnd);
                    }
                    None
                } else {
                    w.hit(x, y)
                }
            }
            WM_MOUSEMOVE if w.drag.is_some() => {
                dispatch(w.move_drag(m, x, y, false));
                None
            }
            WM_LBUTTONUP | WM_MBUTTONUP if w.drag.is_some() => {
                if (msg == WM_MBUTTONUP) == matches!(w.drag, Some(Drag::Wheel { middle: true, .. }))
                {
                    dispatch(w.move_drag(m, x, y, true));
                    w.end_drag();
                    w.leave = clock::tick_ms() + 220;
                }
                None
            }
            WM_MOUSEMOVE if w.pressed.is_some() => {
                let (i, sx, sy) = w.pressed?;
                if (sx - x).hypot(sy - y) > 5. {
                    w.pressed = None;
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                    self.drag = m.available_file(i).map(str::to_owned);
                }
                None
            }
            WM_LBUTTONUP if w.pressed.is_some() => {
                let (i, _, _) = w.pressed.take()?;
                unsafe {
                    let _ = ReleaseCapture();
                }
                w.hit(x, y).filter(|a| *a == Action::Reveal(i))
            }
            WM_CANCELMODE | WM_CAPTURECHANGED => {
                w.end_drag();
                w.pressed = None;
                None
            }
            WM_MOUSEWHEEL => {
                if w.drag.is_some() {
                    return Some(LRESULT(0));
                }
                if w.open && w.tab == 3 {
                    let (sx, sy) = lparam_xy(lp);
                    if let Some(Action::Wheel(col)) =
                        w.hit((sx - w.x) as f32 / w.scale, (sy - w.y) as f32 / w.scale)
                    {
                        w.wheels
                            .scroll(&mut m.timer, col, (wp.0 >> 16) as i16 as i32, w.reduced);
                    }
                } else if let Some(s) = m.sound {
                    let delta = if (wp.0 >> 16) as i16 > 0 { 4 } else { -4 };
                    if let Some(worker) = &self.worker {
                        let _ = worker
                            .tx
                            .send(Command::Level((s.level as i32 + delta).clamp(0, 100) as u8));
                    }
                }
                None
            }
            WM_KEYDOWN => match wp.0 {
                27 => Some(Action::Close),
                38 | 40 => {
                    if let Some(Action::Wheel(col)) =
                        w.focus.and_then(|i| w.hits.get(i).map(|h| h.1))
                    {
                        w.wheels.turn(
                            &mut m.timer,
                            col,
                            if wp.0 == 38 { 1 } else { -1 },
                            w.reduced,
                        );
                    }
                    None
                }
                9 | 37 | 39 if !w.hits.is_empty() => {
                    let n = w.hits.len();
                    let rev = wp.0 == 37 || (wp.0 == 9 && unsafe { GetAsyncKeyState(16) } < 0);
                    w.focus = Some(w.focus.map_or(if rev { n - 1 } else { 0 }, |i| {
                        (i + if rev { n - 1 } else { 1 }) % n
                    }));
                    None
                }
                13 | 32 => w.focus.and_then(|i| w.hits.get(i).map(|h| h.1)),
                _ => return None,
            },
            WM_ACTIVATE if wp.0 & 65535 == 0 => {
                w.focus = None;
                None
            }
            _ => return None,
        };
        if let Some(a) = action {
            let send = |cmd| dispatch(Some(cmd));
            match a {
                Action::Close => {
                    if m.timer.alerts(hwnd.0 as isize) {
                        m.timer.reset();
                    }
                    w.collapse()
                }
                Action::Tab(t) => {
                    if t != 3 && m.timer.alerts(hwnd.0 as isize) {
                        m.timer.reset();
                    }
                    w.end_drag();
                    w.tab = t;
                    w.page = 0;
                }
                Action::SwitchSource => {
                    if let Some(t)=&m.track && t.sources>1 {
                        w.end_drag();
                        send(Command::Switch(t.revision));
                    }
                }
                Action::Playback(i) => {
                    if let Some(t)=&m.track {send(Command::Playback(t.revision,i));}
                }
                Action::Skip(seconds) => {
                    if let Some(t) = &m.track {
                        send(Command::Seek(t.revision,
                            (t.position + seconds * 10_000_000).clamp(0, t.duration),
                        ));
                    }
                }
                Action::Seek => {
                    if msg == WM_KEYDOWN
                        && let Some(t) = &m.track
                    {
                        send(Command::Seek(t.revision,(t.position + 100_000_000).min(t.duration)));
                    }
                }
                Action::Mute => {
                    if let Some(s) = m.sound {
                        send(Command::Mute(!s.muted));
                    }
                }
                Action::Volume => {
                    if msg == WM_KEYDOWN
                        && let Some(s) = m.sound
                    {
                        send(Command::Level((s.level + 5).min(100)));
                    }
                }
                Action::Month(i) => {
                    w.month = if i == 0 {
                        0
                    } else {
                        (w.month + i).clamp(-1200, 1200)
                    }
                }
                Action::Page(i) => w.page = w.page.saturating_add_signed(i as isize),
                Action::Reveal(i) => {
                    if let Some(path) = m.available_file(i) {
                        shell_commands::reveal_in_explorer(path);
                    }
                }
                Action::Share(i) => {
                    if let Some(path) = m.available_file(i) {
                        w.share = None;
                        match share::Share::show(hwnd, path.to_owned()) {
                            Ok(share) => w.share = Some(share),
                            Err(_) => m.notify("无法打开系统共享"),
                        }
                    }
                }
                Action::Copy(i) => {
                    if let Some(path) = m.available_file(i) {
                        let ok = copy_file(hwnd, path);
                        m.notify(if ok {
                            "已复制文件"
                        } else {
                            "剪贴板不可用"
                        });
                    }
                }
                Action::Remove(i) => {
                    if i < m.files.len() {
                        m.files.remove(i);
                        w.page = w.page.min(m.files.len().saturating_sub(1) / 3);
                    }
                }
                Action::Wheel(col) => w.wheels.turn(&mut m.timer, col, 1, w.reduced),
                Action::Preset(minutes) => {
                    if m.timer.phase == Phase::Setting {
                        m.timer.set_seconds(minutes * 60);
                        w.wheels = Wheels::default();
                    }
                }
                Action::AddMinute => m.timer.add_minute(clock::tick_ms()),
                Action::Start | Action::Restart => {
                    m.timer.start(clock::tick_ms(), hwnd.0 as isize);
                    w.wheels = Wheels::default();
                    w.focus = None;
                }
                Action::Pause => m.timer.pause(clock::tick_ms()),
                Action::Resume => m.timer.resume(clock::tick_ms()),
                Action::Cancel => {
                    if m.timer.phase == Phase::Setting {
                        w.tab = 0;
                    }
                    m.timer.reset();
                    w.focus = None;
                }
                Action::Done => {
                    m.timer.reset();
                    w.collapse();
                }
            }
        }
        for win in &mut self.windows {
            win.dirty = true;
        }
        Some(LRESULT(0))
    }
}
// Run the modal Shell drag loop only after releasing the thread-local HostState borrow.
pub(super) fn drag_file(hwnd: HWND, path: &str) {
    use windows::Win32::System::{Com::IDataObject, Ole::*};
    use windows::Win32::UI::Shell::{
        BHID_DataObject, IShellItem, SHCreateItemFromParsingName, SHDoDragDrop,
    };
    unsafe {
        if OleInitialize(None).is_err() {
            return;
        }
        if let Ok(item) =
            SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(wide(path).as_ptr()), None)
            && let Ok(data) = item.BindToHandler::<_, IDataObject>(None, &BHID_DataObject)
        {
            let _ = SHDoDragDrop(Some(hwnd), &data, None, DROPEFFECT_COPY);
        }
        OleUninitialize();
    }
}
fn copy_file(hwnd: HWND, path: &str) -> bool {
    use windows::Win32::Foundation::GlobalFree;
    use windows::Win32::System::{DataExchange::*, Memory::*};
    // CF_HDROP contains a DROPFILES header and a doubly terminated UTF-16 list.
    let data: Vec<u16> = [20, 0, 0, 0, 0, 0, 0, 0, 1, 0]
        .into_iter()
        .chain(path.encode_utf16())
        .chain([0, 0])
        .collect();
    unsafe {
        let Ok(h) = GlobalAlloc(GMEM_MOVEABLE, data.len() * 2) else {
            return false;
        };
        let ptr = GlobalLock(h);
        if ptr.is_null() {
            let _ = GlobalFree(Some(h));
            return false;
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), ptr.cast(), data.len());
        let _ = GlobalUnlock(h);
        if OpenClipboard(Some(hwnd)).is_err() {
            let _ = GlobalFree(Some(h));
            return false;
        }
        let ok = EmptyClipboard().is_ok() && SetClipboardData(15, Some(HANDLE(h.0))).is_ok();
        let _ = CloseClipboard();
        if !ok {
            let _ = GlobalFree(Some(h));
        }
        ok
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
impl Islands {
    pub(super) fn surfaces(&self) -> impl Iterator<Item=&TransparentSurface> {
        self.windows.iter().filter_map(|w|w.surface.as_ref())
    }
}
