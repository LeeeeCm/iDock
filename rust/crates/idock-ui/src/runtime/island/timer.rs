use super::*;

pub(super) const ROW: f32 = 44.;
pub(super) const MID: f32 = 118.;
pub(super) const LIMITS: [i32; 3] = [24, 60, 60];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Phase {
    Setting,
    Running(i64),
    Paused(i64),
    Finished,
}

pub(super) struct Countdown {
    pub digits: [i32; 3],
    pub phase: Phase,
    pub(super) owner: isize,
    last_second: i64,
}
impl Default for Countdown {
    fn default() -> Self {
        Self {
            digits: [0, 5, 0],
            phase: Phase::Setting,
            owner: 0,
            last_second: -1,
        }
    }
}
impl Countdown {
    pub fn set_seconds(&mut self,n:u32){
        let n=n.min(86399) as i32;
        self.digits=[n/3600,n/60%60,n%60];
    }

    pub fn can_extend(&self) -> bool {
        matches!(self.phase, Phase::Running(_) | Phase::Paused(_))
            && self.duration() + 60_000 < 86_400_000
    }

    pub fn add_minute(&mut self, now: i64) {
        if !self.can_extend() {
            return;
        }
        self.phase = match self.phase {
            Phase::Running(end) if end > now => Phase::Running(end + 60_000),
            Phase::Paused(left) => Phase::Paused(left + 60_000),
            _ => return,
        };
        self.set_seconds(self.duration() as u32 / 1000 + 60);
    }

    pub fn turn(&mut self, col: usize, steps: i32) {
        if self.phase == Phase::Setting {
            self.digits[col] = (self.digits[col] + steps).rem_euclid(LIMITS[col]);
        }
    }
    pub fn duration(&self) -> i64 {
        let [h, m, s] = self.digits;
        i64::from(h * 3600 + m * 60 + s) * 1000
    }
    pub fn start(&mut self, now: i64, owner: isize) {
        if self.duration() > 0 {
            self.owner = owner;
            self.phase = Phase::Running(now + self.duration());
            self.last_second = self.duration() / 1000;
        }
    }
    pub fn pause(&mut self, now: i64) {
        if let Phase::Running(end) = self.phase {
            self.phase = if end > now {
                Phase::Paused(end - now)
            } else {
                Phase::Finished
            };
        }
    }
    pub fn resume(&mut self, now: i64) {
        if let Phase::Paused(left) = self.phase {
            self.phase = Phase::Running(now + left);
        }
    }
    pub fn reset(&mut self) {
        self.phase = Phase::Setting;
        self.owner = 0;
    }
    pub fn alerts(&self, id: isize) -> bool {
        self.phase == Phase::Finished && self.owner == id
    }
    pub fn tick(&mut self, now: i64) -> bool {
        if let Phase::Running(end) = self.phase {
            if end <= now {
                self.phase = Phase::Finished;
                return true;
            }
            let second = (end - now + 999) / 1000;
            if second != self.last_second {
                self.last_second = second;
                return true;
            }
        }
        false
    }
    pub fn left(&self, now: i64) -> Option<i64> {
        match self.phase {
            Phase::Running(end) => Some((end - now).max(0)),
            Phase::Paused(left) => Some(left),
            Phase::Finished => Some(0),
            Phase::Setting => None,
        }
    }
    pub fn display(&self, now: i64) -> Option<String> {
        self.left(now)
            .map(|ms| Self::format(ms, self.digits[0] > 0))
    }
    pub fn format(ms: i64, hours: bool) -> String {
        let s = (ms + 999) / 1000;
        if hours {
            format!("{:02}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
        } else {
            format!("{:02}:{:02}", s / 60, s % 60)
        }
    }
}

#[derive(Default)]
pub(super) struct Wheels {
    pub offset: [f32; 3],
    remainder: [i32; 3],
}
impl Wheels {
    pub fn turn(&mut self, t: &mut Countdown, col: usize, steps: i32, reduced: bool) {
        if t.phase != Phase::Setting {
            return;
        }
        t.turn(col, steps);
        self.offset[col] = if reduced {
            0.
        } else {
            (self.offset[col] + steps as f32 * ROW).clamp(-ROW * 2., ROW * 2.)
        };
    }
    pub fn scroll(&mut self, t: &mut Countdown, col: usize, delta: i32, reduced: bool) {
        self.remainder[col] += delta;
        let steps = self.remainder[col] / 120;
        self.remainder[col] %= 120;
        self.turn(t, col, steps, reduced);
    }
    pub fn settle(&mut self, dt: f32, reduced: bool) {
        for offset in &mut self.offset {
            *offset = if reduced || offset.abs() < 0.15 {
                0.
            } else {
                *offset * (-dt * 27.).exp()
            };
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Drag {
    Wheel {
        col: usize,
        from: f32,
        initial: i32,
        middle: bool,
    },
    Volume {
        bounds: Rect,
        level: u8,
        sent: Option<(u8, i64)>,
    },
    Seek {
        bounds: Rect,
        revision: u64,
        position: i64,
    },
}

pub(super) fn seek_position(rect: Rect, x: f32, duration: i64) -> i64 {
    let ratio = ((x - rect.left) / (rect.right - rect.left).max(1.)).clamp(0., 1.);
    (ratio as f64 * duration as f64).round() as i64
}
impl Island {
    pub fn alert(&mut self, t: &Countdown) -> bool {
        if !t.alerts(self.hwnd.0 as isize) || self.drag_from.is_some() || self.pressed.is_some() {
            return false;
        }
        if !self.open || self.tab != 3 {
            self.end_drag();
            self.open = true;
            self.blocked = false;
            self.tab = 3;
            self.focus = None;
            self.dirty = true;
            if self.visible {
                displays::raise_overlay(self.hwnd.0 as isize);
            }
        }
        true
    }
    pub fn end_drag(&mut self) {
        if self.drag.take().is_some() {
            unsafe {
                if windows::Win32::UI::Input::KeyboardAndMouse::GetCapture() == self.hwnd {
                    let _ = ReleaseCapture();
                }
            }
            self.dirty = true;
        }
    }
    pub fn begin_drag(&mut self, m: &Model, x: f32, y: f32, middle: bool) -> bool {
        let Some((rect, action)) = self.hits.iter().copied().find(|(r, _)| contains(*r, x, y))
        else {
            return false;
        };
        let drag = match action {
            Action::Wheel(col) if m.timer.phase == Phase::Setting => {
                self.wheels.offset[col] = 0.;
                Drag::Wheel {
                    col,
                    from: y,
                    initial: m.timer.digits[col],
                    middle,
                }
            }
            Action::Volume if !middle && m.sound.is_some() => Drag::Volume {
                bounds: rect,
                level: 0,
                sent: None,
            },
            Action::Seek if !middle => {
                let Some(track) = m.track.as_ref().filter(|t| t.enabled[3] && t.duration > 0)
                else {
                    return false;
                };
                Drag::Seek {
                    bounds: rect,
                    revision: track.revision,
                    position: seek_position(rect, x, track.duration),
                }
            }
            _ => return false,
        };
        self.drag = Some(drag);
        self.focus = None;
        unsafe {
            let _ = SetCapture(self.hwnd);
        }
        true
    }
    pub fn move_drag(&mut self, m: &mut Model, x: f32, y: f32, finish: bool) -> Option<Command> {
        match self.drag? {
            Drag::Volume { bounds, sent, .. } => {
                let level = seek_position(bounds, x, 100) as u8;
                let now = clock::tick_ms();
                let send =
                    sent.is_none_or(|(last, at)| last != level && (finish || now - at >= 16));
                self.drag = Some(Drag::Volume {
                    bounds,
                    level,
                    sent: if send { Some((level, now)) } else { sent },
                });
                send.then_some(Command::Level(level))
            }
            Drag::Wheel {
                col,
                from,
                initial,
                middle,
            } => {
                if m.timer.phase != Phase::Setting {
                    return None;
                }
                let distance = from - y;
                let mut steps = (distance / ROW).round() as i32;
                if finish && !middle && distance.abs() < 4. {
                    steps = if from < MID - ROW / 2. {
                        -1
                    } else if from > MID + ROW / 2. {
                        1
                    } else {
                        0
                    };
                }
                m.timer.digits[col] = (initial + steps).rem_euclid(LIMITS[col]);
                self.wheels.offset[col] = if self.reduced {
                    0.
                } else {
                    steps as f32 * ROW - distance
                };
                None
            }
            Drag::Seek {
                bounds, revision, ..
            } => {
                let track = m
                    .track
                    .as_mut()
                    .filter(|t| t.revision == revision && t.enabled[3])?;
                let position = seek_position(bounds, x, track.duration);
                self.drag = Some(Drag::Seek {
                    bounds,
                    revision,
                    position,
                });
                if finish {
                    track.position = position;
                    Some(Command::Seek(revision,position))
                } else {
                    None
                }
            }
        }
    }
}
