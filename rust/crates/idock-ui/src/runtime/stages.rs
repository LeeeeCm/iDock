use super::*;
use crate::stage::StageBackdrop;

#[derive(Default)]
pub(super) struct Rail {
    popup: Option<PopupWindow>,
    back: Option<StageBackdrop>,
    pub(super) state: WindowGalleryState,
    last_layout: Option<(PixelRect, bool, Finish, Vec<(StageKey, bool, bool, usize)>)>,
    area: PixelRect,
    intent: EdgeIntent,
    occupied: bool,
    wait_exit: bool,
    leave_at: i64,
    focus_moving: bool,
    obstacles: Vec<PixelRect>,
}

fn overlaps(rail: PixelRect, window: PixelRect) -> bool {
    rail.left < window.right
        && rail.right > window.left
        && rail.top < window.bottom
        && rail.bottom > window.top
}

impl Rail {
    fn visible(&self) -> bool {
        self.popup.as_ref().is_some_and(|p| p.visible)
    }

    pub(super) fn hide(&mut self) {
        if let Some(win) = &mut self.popup
            && win.visible
        {
            win.hide_and_release();
        }
        self.back = None;
        self.state.stage_live.clear();
        self.state.stage_backs = Default::default();
        self.state.stage_frames = Default::default();
        self.state.hovered = None;
        self.state.stage_focus = Default::default();
        self.focus_moving = false;
        self.leave_at = 0;
        self.last_layout = None;
    }

    fn paint(&mut self, dev: &GraphicsDevice, prefs: &DesktopPreferences, scale: f64, light: bool) {
        let Some(win) = &mut self.popup else { return };
        if !win.visible {
            return;
        }
        let (w, h) = (self.area.width() as u32, self.area.height() as u32);
        let (wd, hd) = (w as f32 / scale as f32, h as f32 / scale as f32);
        let mut pose = crate::motion_fx::MotionPose::IDENTITY;
        let state = &mut self.state;
        let _ = win.surface.paint(dev, w, h, |rt| {
            if let Ok(current) = paint_with_motion(rt, wd, hd, &mut win.anim, |rt| {
                state.render(
                    dev, rt, wd, hd, wd as f64, hd as f64, prefs, light, false, None, None,
                )
            }) {
                pose = current;
            }
        });
        if let Some(back) = &self.back {
            back.update(state, scale, pose, (wd, hd));
        }
    }
}

impl Drop for Rail {
    fn drop(&mut self) {
        self.hide();
        if let Some(win) = self.popup.take() {
            unsafe {
                let _ = DestroyWindow(win.hwnd);
            }
        }
    }
}

impl HostState {
    pub(super) fn invalidate_stage_images(&mut self) {
        for rail in &mut self.rails {
            rail.last_layout = None;
        }
    }

    pub(super) fn stage_coverage(&mut self, obstacles: Vec<Vec<PixelRect>>) {
        for (rail, boxes) in self.rails.iter_mut().zip(obstacles) {
            rail.obstacles = boxes;
        }
    }

    pub(super) fn watch_stage(&self, i: usize) -> bool {
        self.prefs.stage_manager
            && self.rails.get(i).is_some_and(|r| r.occupied)
            && !self.monitors[i].fullscreen
    }

    pub(super) fn sync_persistent_stage(&mut self) {
        for i in 0..self.monitors.len() {
            if !self.prefs.stage_manager
                || self.opts.probe
                || self.monitors[i].fullscreen
                || (self.picker_win.visible && self.picker_win.monitor_idx == i)
                || (self.gallery_win.visible && self.gallery_win.monitor_idx == i)
            {
                self.rails[i].hide();
                self.rails[i].state.cards.clear();
                self.rails[i].state.app_groups.clear();
                continue;
            }
            let d = self.monitors[i].display.clone();
            let mut groups = self.build_app_groups(Some(d.handle));
            if groups.len() > 1
                && let Some(active) = &self.last_active_app_id
            {
                groups.retain(|g| !g.app_id.eq_ignore_ascii_case(active));
            }
            let work_h = d.work.height() as f64 / d.scale;
            groups.truncate(((work_h - 120.) / 130.).floor().clamp(1., 5.) as usize);
            if groups.is_empty() {
                self.rails[i].hide();
                self.rails[i].state.cards.clear();
                self.rails[i].state.app_groups.clear();
                self.rails[i].occupied = false;
                continue;
            }
            let rail = &mut self.rails[i];
            let previous = rail
                .state
                .cards
                .iter()
                .map(|c| stage_key(&c.window))
                .collect::<Vec<_>>();
            rail.state.mode = GalleryMode::Stage;
            rail.state.stage_right_side = self.prefs.edge == DockEdge::Left;
            rail.state.cards = groups
                .iter()
                .filter_map(|g| g.windows.first().cloned())
                .collect();
            rail.state.app_groups = groups;
            if !previous
                .iter()
                .copied()
                .eq(rail.state.cards.iter().map(|c| stage_key(&c.window)))
            {
                rail.state.hovered = None;
                rail.state.stage_focus = Default::default();
                rail.focus_moving = false;
            }
            let (wd, hd) = rail
                .state
                .compute_sheet_size(d.work.width() as f64 / d.scale, work_h);
            let (w, h) = (d.px(wd as f64), d.px(hd as f64));
            let x = if rail.state.stage_right_side {
                d.work.right - d.px(5.) - w
            } else {
                d.work.left + d.px(5.)
            };
            let y = d.work.top + (d.work.height() - h) / 2;
            rail.area = PixelRect::new(x, y, x + w, y + h);
            let card_area = PixelRect::new(
                x + d.px(12.),
                y + d.px(20.),
                x + w - d.px(12.),
                y + h - d.px(20.),
            );
            let occupied =
                self.monitors[i].covered || rail.obstacles.iter().any(|&r| overlaps(card_area, r));
            if occupied != rail.occupied {
                rail.occupied = occupied;
                rail.intent = EdgeIntent::default();
                rail.leave_at = 0;
                let mut pt = POINT::default();
                let side = if rail.state.stage_right_side {
                    DockEdge::Right
                } else {
                    DockEdge::Left
                };
                rail.wait_exit = occupied
                    && unsafe { GetCursorPos(&mut pt) }.is_ok()
                    && side.near(d.bounds, pt.x, pt.y, d.px(6.));
            }
            if occupied && rail.leave_at == 0 {
                rail.hide();
                continue;
            }
            let layout = (
                rail.area,
                rail.state.stage_right_side,
                self.prefs.finish,
                rail.state
                    .app_groups
                    .iter()
                    .map(|group| {
                        let c = &group.windows[0];
                        (
                            stage_key(&c.window),
                            c.window.minimized,
                            c.icon.is_some(),
                            group.windows.len(),
                        )
                    })
                    .collect(),
            );
            if rail.visible() && rail.last_layout.as_ref() == Some(&layout) {
                self.queue_stage_preview_captures(i);
                continue;
            }
            rail.last_layout = Some(layout);
            self.present_stage(i);
        }
        self.update_pointer_timer();
    }

    fn present_stage(&mut self, i: usize) {
        let d = &self.monitors[i].display;
        let rail = &mut self.rails[i];
        if rail.popup.is_none() {
            let Some(hwnd) =
                create_transparent_hwnd("iDockStageWnd", "台前调度", self.dev.hardware, false)
            else {
                return;
            };
            let raw = hwnd.0 as isize;
            let _ = idock_glass::capture::exclude_window_from_capture(raw);
            self.hwnd_roles.insert(raw, WindowRole::Stage(i));
            rail.popup = Some(PopupWindow {
                hwnd,
                surface: TransparentSurface::new(raw, (d.scale * 96.) as f32),
                visible: false,
                closing: false,
                monitor_idx: i,
                anim: TransitionAnim::default(),
                anchor: None,
            });
        }
        let win = rail.popup.as_mut().unwrap();
        rail.state.stage_backs = Default::default();
        rail.state.stage_frames = Default::default();
        let area = rail.area;
        let opening = !win.visible;
        if opening || displays::get_window_rect(win.hwnd.0 as isize) != Some(area) {
            displays::move_window(
                win.hwnd.0 as isize,
                area.left,
                area.top,
                Some(area.width()),
                Some(area.height()),
            );
        }
        if opening {
            win.visible = true;
            win.anim.play_panel(
                if rail.state.stage_right_side {
                    DockEdge::Right
                } else {
                    DockEdge::Left
                },
                true,
                false,
                180,
                140,
                22.,
                0.5,
                0.5,
                self.opts.reduce_motion,
            );
            unsafe {
                let _ = ShowWindow(win.hwnd, SW_SHOWNOACTIVATE);
            }
            displays::raise_overlay(win.hwnd.0 as isize);
        }
        if rail
            .state
            .cards
            .iter()
            .any(|c| c.preview.is_none() || c.window.minimized)
        {
            rail.state.stage_live.clear();
            if rail.back.is_none() {
                rail.back = StageBackdrop::create(true);
            }
            if let Some(back) = &mut rail.back {
                back.bind(&mut rail.state);
                back.place(win.hwnd, area);
            }
        } else {
            rail.back = None;
            rail.state.stage_live.clear();
        }
        rail.paint(&self.dev, &self.prefs, d.scale, read_system_light_theme());
        if opening {
            self.ensure_anim_timer();
        }
        self.queue_stage_preview_captures(i);
    }

    pub(super) fn animate_stages(&mut self, dt: f64) -> bool {
        let mut running = false;
        for (rail, m) in self.rails.iter_mut().zip(&self.monitors) {
            if rail
                .popup
                .as_ref()
                .is_some_and(|p| p.visible && (p.anim.active || rail.focus_moving))
            {
                if rail.focus_moving {
                    rail.focus_moving = rail.state.step_stage_focus(dt, self.opts.reduce_motion);
                    running |= rail.focus_moving;
                }
                rail.paint(
                    &self.dev,
                    &self.prefs,
                    m.display.scale,
                    m.bar_state.system_light,
                );
                running |= rail.popup.as_ref().is_some_and(|p| p.anim.active);
            }
        }
        running
    }

    pub(super) fn step_stage_manager(&mut self, pt: POINT, now: i64, pressed: bool) {
        let geoms: Vec<_> = self.monitors.iter().map(|m| m.display.geom()).collect();
        for i in 0..self.rails.len() {
            let rail = &mut self.rails[i];
            if !rail.occupied
                || self.monitors[i].fullscreen
                || rail.state.cards.is_empty()
                || (self.gallery_win.visible && self.gallery_win.monitor_idx == i)
                || (self.picker_win.visible && self.picker_win.monitor_idx == i)
            {
                continue;
            }
            let d = &geoms[i];
            let edge = if rail.state.stage_right_side {
                DockEdge::Right
            } else {
                DockEdge::Left
            };
            let on_edge = edge.near(d.bounds, pt.x, pt.y, d.px(6.));
            if !on_edge {
                rail.wait_exit = false;
            }
            let visible = rail.visible();
            let near = rail.intent.reveal(
                edge, d, d.bounds, &geoms, pt.x, pt.y, now, true, pressed, visible,
            ) && pt.y >= d.work.top + d.px(48.)
                && pt.y < d.work.bottom - d.px(48.);
            if visible {
                if near || rail.area.contains(pt.x, pt.y) {
                    rail.leave_at = now + 260;
                } else if now >= rail.leave_at {
                    rail.hide();
                }
            } else if near && !pressed && !rail.wait_exit {
                rail.leave_at = now + 320;
                self.present_stage(i);
            }
        }
    }

    pub(super) fn hover_stage(&mut self, i: usize, point: Option<(i32, i32)>) {
        let scale = self.monitors[i].display.scale;
        let rail = &mut self.rails[i];
        let hit = point.map(|(x, y)| {
            rail.state
                .hit_test(x as f32 / scale as f32, y as f32 / scale as f32)
        });
        if hit != rail.state.hovered {
            rail.state.hovered = hit;
            if rail.visible() {
                rail.focus_moving = rail.state.step_stage_focus(0., self.opts.reduce_motion);
                rail.paint(
                    &self.dev,
                    &self.prefs,
                    scale,
                    self.monitors[i].bar_state.system_light,
                );
                if rail.focus_moving {
                    self.ensure_anim_timer();
                }
            }
        }
    }

    pub(super) fn click_stage(&mut self, i: usize, x: i32, y: i32) {
        let scale = self.monitors[i].display.scale as f32;
        let rail = &mut self.rails[i];
        let hit = rail.state.hit_test(x as f32 / scale, y as f32 / scale);
        let (GalleryHit::Card(idx) | GalleryHit::CloseCard(idx)) = hit else {
            return;
        };
        let Some(card) = rail.state.cards.get(idx) else {
            return;
        };
        let window = card.window.clone();
        if matches!(hit, GalleryHit::CloseCard(_)) {
            close_in_background(window);
        } else {
            rail.wait_exit = true;
            if rail.occupied {
                rail.hide();
            }
            if window.minimized {
                self.trigger_flight(i, &window, true);
            }
            self.return_to_application(i);
            thread::spawn(move || {
                let _ = windows_api::activate_window(&window);
            });
        }
    }
}

#[test]
fn only_overlap_on_the_same_display_hides_the_rail() {
    let rail = PixelRect::new(-1900, 100, -1740, 800);
    assert!(!overlaps(rail, PixelRect::new(-8, 23, 1928, 1088)));
    assert!(overlaps(rail, PixelRect::new(-1920, -41, 0, 1000)));
    assert!(!overlaps(rail, PixelRect::new(-1700, 0, -80, 960)));
}

#[cfg(test)]
impl Rail {
    pub(super) fn surface(&self) -> Option<&TransparentSurface> {
        self.popup.as_ref().map(|win| &win.surface)
    }
}
