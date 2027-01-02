use super::*;
use crate::panels::SettingsSection;
use std::time::Instant;

thread_local! {
    static PASSIVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static COVERED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static LAB: RefCell<Option<Lab>> = const { RefCell::new(None) };
}

pub(super) fn passive() -> bool {
    PASSIVE.get()
}
pub(super) fn covered() -> bool {
    COVERED.get()
}

#[derive(Default)]
struct Interval {
    samples: usize,
    area: u64,
    draws: usize,
    uploads: usize,
    allocations: usize,
    frames: Vec<u128>,
    steps: Vec<u128>,
}

thread_local! {
    static INTERVAL: RefCell<Interval> = RefCell::default();
}

pub(crate) fn draw() {
    INTERVAL.with_borrow_mut(|s| s.draws += 1);
}
pub(crate) fn upload(new: bool) {
    INTERVAL.with_borrow_mut(|s| {
        s.uploads += 1;
        s.allocations += usize::from(new);
    });
}

pub(super) fn sampled(jobs: &[GlassJob]) {
    INTERVAL.with_borrow_mut(|s| {
        s.samples += jobs.len();
        for job in jobs {
            let rect = job.region.capture();
            s.area += rect.width().max(0) as u64 * rect.height().max(0) as u64;
        }
    });
}

pub(super) struct Frame(Instant);
impl Frame {
    pub(super) fn start(elapsed: std::time::Duration) -> Self {
        INTERVAL.with_borrow_mut(|s| s.steps.push(elapsed.as_micros()));
        Self(Instant::now())
    }
}
impl Drop for Frame {
    fn drop(&mut self) {
        INTERVAL.with_borrow_mut(|s| s.frames.push(self.0.elapsed().as_micros()));
    }
}

struct Lab {
    scene: Option<String>,
    sampled_at: std::cell::Cell<Instant>,
    start: Instant,
    phase: usize,
    cycles: usize,
    closed: usize,
    last: Instant,
    done: bool,
    warm: f64,
}

#[test]
#[ignore = "opens real preview windows on the interactive desktop"]
fn live_resource_cycle() {
    let cycles = std::env::var("IDOCK_LAB_CYCLES")
        .map(|s| s.parse::<usize>().unwrap())
        .unwrap_or(2);
    assert!((1..=100).contains(&cycles));
    PASSIVE.set(std::env::var_os("IDOCK_TEST_PASSIVE").is_some());
    COVERED.set(passive() && std::env::var_os("IDOCK_TEST_COVERED").is_some());
    println!("passive={} covered={}", passive(), covered());
    LAB.with(|lab| {
        *lab.borrow_mut() = Some(Lab {
            scene: std::env::var("IDOCK_TEST_SCENE").ok(),
            sampled_at: std::cell::Cell::new(Instant::now()),
            start: Instant::now(),
            last: Instant::now(),
            phase: 0,
            cycles,
            closed: 0,
            done: false,
            warm: 0.,
        });
    });
    assert_eq!(
        run_app(RunOptions {
            preview: true,
            probe: false,
            replace: false,
            timing: false,
            sample: None,
            reduce_motion: std::env::var_os("IDOCK_TEST_REDUCED").is_some(),
            all_monitors: std::env::var("IDOCK_TEST_SCENE").as_deref() != Ok("single"),
            low_memory: std::env::var_os("IDOCK_TEST_SOFTWARE").is_some(),
        }),
        0
    );
    LAB.with(|lab| assert!(lab.borrow_mut().take().unwrap().done));
    PASSIVE.set(false);
    assert_eq!(idock_glass::buffers::bytes_in_use(), 0);
}

pub(super) fn configure(mut prefs: DesktopPreferences) -> DesktopPreferences {
    LAB.with_borrow(|lab| {
        if let Some(scene) = lab.as_ref().and_then(|l| l.scene.as_deref()) {
            use idock_core::preferences::IslandStyle;
            match scene {
                "single" | "dual" => {
                    prefs.top_bar = false;
                    prefs.island = IslandStyle::Off;
                }
                "bar" => prefs.island = IslandStyle::Off,
                "stage" => prefs.stage_manager = true,
                "liquid" => prefs.finish = Finish::Liquid,
                "clear" => prefs.finish = Finish::Clear,
                "black" => prefs.finish = Finish::Black,
                "frost" => prefs.finish = Finish::Frost,
                "vertical" => prefs.edge = DockEdge::Left,
                other => panic!("unknown scene {other}"),
            }
        }
        prefs
    })
}

pub(super) fn step() {
    LAB.with(|lab| {
        if let Some(lab) = lab.borrow_mut().as_mut() {
            if lab.done || lab.phase == usize::MAX {
                return;
            }
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                HOST.with(|cell| lab.advance(cell.borrow_mut().as_mut().unwrap()));
            }));
            if result.is_err() {
                lab.phase = usize::MAX;
                lab.done = false;
                unsafe {
                    PostQuitMessage(1);
                }
            }
        }
    });
}

impl Lab {
    fn sample(&self, h: &HostState) -> f64 {
        if covered() {
            assert!(h.monitors.iter().all(|m| m.covered && !m.dock_exposed && m.dock_surface.released()));
        }
        use windows::Win32::System::ProcessStatus::{
            GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX,
        };
        use windows::Win32::System::Threading::{
            GR_GDIOBJECTS, GR_USEROBJECTS, GetCurrentProcess, GetGuiResources,
            GetProcessHandleCount,
        };
        let mut mem = PROCESS_MEMORY_COUNTERS_EX::default();
        mem.cb = std::mem::size_of_val(&mem) as u32;
        let mut handles = 0;
        let (gdi, user) = unsafe {
            let process = GetCurrentProcess();
            GetProcessMemoryInfo(
                process,
                (&mut mem as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
                mem.cb,
            )
            .unwrap();
            GetProcessHandleCount(process, &mut handles).unwrap();
            (
                GetGuiResources(process, GR_GDIOBJECTS),
                GetGuiResources(process, GR_USEROBJECTS),
            )
        };
        // Include a transient compatibility renderer in all resource budgets.
        let mut commit = mem.PrivateUsage as f64 / 1048576.;
        let (mut gdi,mut user)=(gdi,user);
        let sampler = h.glass_worker.compat_pid();
        if sampler!=0 {
            use windows::Win32::System::Threading::{OpenProcess,PROCESS_QUERY_INFORMATION,PROCESS_VM_READ};
            unsafe {
                if let Ok(child)=OpenProcess(PROCESS_QUERY_INFORMATION|PROCESS_VM_READ,false,sampler) {
                    let mut count=0;
                    if GetProcessMemoryInfo(child,(&mut mem as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),mem.cb).is_ok() {
                        commit+=mem.PrivateUsage as f64/1048576.;
                        let _=GetProcessHandleCount(child,&mut count);
                        handles+=count;
                        gdi+=GetGuiResources(child,GR_GDIOBJECTS);
                        user+=GetGuiResources(child,GR_USEROBJECTS);
                    }
                    let _=windows::Win32::Foundation::CloseHandle(child);
                }
            }
        }
        let mut surfaces = Vec::new();
        for monitor in &h.monitors {
            surfaces.push(&monitor.dock_surface);
            surfaces.extend(monitor.bar_surface.iter());
        }
        surfaces.extend([
            &h.bar_win.surface,
            &h.settings_win.surface,
            &h.context_win.surface,
            &h.picker_win.surface,
            &h.gallery_win.surface,
        ]);
        surfaces.extend(h.islands.surfaces());
        surfaces.extend(h.rails.iter().filter_map(stages::Rail::surface));
        let mut resources = [0usize; 3];
        for surface in surfaces {
            for (total, value) in resources.iter_mut().zip(surface.resources()) {
                *total += value;
            }
        }
        let secs = self
            .sampled_at
            .replace(Instant::now())
            .elapsed()
            .as_secs_f64()
            .max(1e-6);
        let mut interval = INTERVAL.take();
        interval.frames.sort_unstable();
        interval.steps.sort_unstable();
        let n = interval.frames.len();
        let gap = interval.steps.get((n * 95).div_ceil(100).saturating_sub(1)).copied();
        let p95 = interval
            .frames
            .get((n * 95).div_ceil(100).saturating_sub(1))
            .copied();
        println!(
            "seconds={secs:.3} sample_regions_s={:.1} capture_pixels={} paints_s={:.1} uploads_s={:.1} bitmap_allocs={} anim_steps={n} step_p95_us={p95:?} gap_p95_us={gap:?} sampler={sampler} queued_batches={} pending_icons={} pending_previews={} catalog_busy={} catalog_bytes={}",
            interval.samples as f64 / secs,
            interval.area,
            interval.draws as f64 / secs,
            interval.uploads as f64 / secs,
            interval.allocations,
            h.bg_worker.jobs.len(),
            h.icon_pending.len(),
            h.stage_preview_pending.len(),
            h.catalog_busy,
            h.bar_state
                .catalog_icons
                .values()
                .flatten()
                .map(|ic| ic.bgra.len())
                .sum::<usize>()
        );
        let icon_bytes: usize = h
            .icon_cache
            .values()
            .flatten()
            .map(|ic| ic.bgra.len())
            .sum();
        let preview_bytes: usize = h.stage_preview_cache.values().map(|ic| ic.bgra.len()).sum();
        println!(
            "cycle={} elapsed_ms={} commit={commit:.3} handles={handles} gdi={gdi} user={user} glass_bytes={} frames={} icons={} icon_bytes={icon_bytes} previews={} preview_bytes={preview_bytes} surface_chains={} bitmaps={} bitmap_bytes={} sampler={sampler}",
            self.closed,
            self.start.elapsed().as_millis(),
            idock_glass::buffers::bytes_in_use(),
            h.glass_frames.len(),
            h.icon_cache.len(),
            h.stage_preview_cache.len(),
            resources[0],
            resources[1],
            resources[2]
        );
        commit
    }

    fn advance(&mut self, h: &mut HostState) {
        assert!(h.store.is_none() && h.guard.is_none());
        let ms = self.last.elapsed().as_millis();
        assert!(
            ms < if matches!(self.phase, 7..=9) {
                70000
            } else {
                15000
            },
            "phase {} timed out",
            self.phase
        );
        let monitor = self.closed % h.monitors.len();
        if let Some(scene) = &self.scene {
            match self.phase {
                0 if ms >= 1500 => {
                    assert_eq!(h.dev.hardware, !h.opts.low_memory);
                    let n = h.monitors.len();
                    assert!(n > 0);
                    assert_eq!(
                        h.islands.surfaces().count(),
                        if matches!(scene.as_str(), "single" | "dual" | "bar") {
                            0
                        } else {
                            n
                        }
                    );
                    for i in 0..n {
                        assert!(!h.monitors[i].fullscreen, "fullscreen suppresses scene");
                        h.set_dock_exposed(i, true, false);
                        h.monitors[i].dock_leave_after = clock::tick_ms() + 5000;
                    }
                    h.submit_glass_sample();
                    self.phase = 1;
                    self.last = Instant::now();
                }
                1 if ms >= 1600 => {
                    println!(
                        "scene={scene} displays={} hardware={} bar={} stage={} reduced={} visible_rails={} exposed={}",
                        h.monitors.len(),
                        h.dev.hardware,
                        h.prefs.top_bar,
                        h.prefs.stage_manager,
                        h.opts.reduce_motion,
                        h.rails
                            .iter()
                            .filter_map(stages::Rail::surface)
                            .filter(|s| !s.released())
                            .count(),
                        h.monitors.iter().filter(|m| m.dock_exposed).count()
                    );
                    self.sample(h);
                    for i in 0..h.monitors.len() {
                        assert!(
                            h.monitors[i].dock_exposed && !h.monitors[i].dock_surface.released()
                        );
                        if matches!(h.prefs.finish, Finish::Liquid | Finish::Frost) {
                            assert!(h.glass_frames.contains_key(&(i as u64 * 10 + 1)));
                        }
                        h.set_dock_exposed(i, false, false);
                    }
                    let mut hidden = h.prefs.clone();
                    hidden.auto_hide_dock = true;
                    h.apply_preferences(hidden);
                    for m in &h.monitors {
                        if !m.dock_exposed {
                            assert!(
                                m.dock_surface.released(),
                                "settings resurrected hidden dock graphics"
                            );
                        }
                    }
                    self.done = true;
                    unsafe {
                        PostQuitMessage(0);
                    }
                }
                _ => {}
            }
            return;
        }
        match self.phase {
            0 if ms >= 1200 && h.glass_frames.is_empty() && !h.monitors[0].dock_exposed => {
                // Maximized screens can legitimately start with no glass jobs.
                assert!(!h.monitors[0].fullscreen);
                h.set_dock_exposed(0, true, false);
                h.monitors[0].dock_leave_after = clock::tick_ms() + 1000;
                return;
            }
            0 if ms >= 1200 && !h.glass_frames.is_empty() => {
                // Exercise the real suspend/resume path without locking the desktop.
                if covered() {
                    for idx in 0..h.monitors.len() {
                        h.set_dock_exposed(idx, false, false);
                    }
                }
                use windows::Win32::UI::WindowsAndMessaging::{
                    WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK, WTS_SESSION_UNLOCK,
                };
                for event in [WTS_SESSION_LOCK, WTS_SESSION_LOCK, WTS_SESSION_UNLOCK] {
                    h.activity_event(WM_WTSSESSION_CHANGE, WPARAM(event as usize), LPARAM(0));
                    assert_eq!(h.activity.paused(), event == WTS_SESSION_LOCK);
                    if h.activity.paused() {
                        assert!(!h.pointer_timer_active);
                        let before = INTERVAL.with_borrow(|s| s.samples);
                        h.submit_glass_sample();
                        assert_eq!(before, INTERVAL.with_borrow(|s| s.samples));
                    }
                }
                let pin = SavedPin {
                    id: "Files".into(),
                    path: None,
                    folder: false,
                    linked_app: None,
                    package_id: None,
                    separate: false,
                };
                h.commit_pins(vec![pin.clone()]);
                h.execute_context_action(0, ContextAction::TogglePin(pin.id.clone()));
                assert!(h.prefs.pins.as_ref().unwrap().is_empty());
                let anchor = h.dock_hit_anchor(0, DockHit::ControlCenter);
                h.open_context_menu_anchored(
                    0,
                    anchor,
                    vec![ContextMenuItem::command(
                        "iDock 设置",
                        ContextAction::OpenSettings,
                    )],
                    None,
                );
            }
            1 if ms >= 300 => {
                assert!(h.context_win.visible);
                let (idx, r) = h.context_state.hits[0];
                assert_eq!(
                    h.context_state
                        .hit_test((r.left + r.right) / 2., (r.top + r.bottom) / 2.),
                    Some(0)
                );
                let action = h.context_state.items[idx].action.clone().unwrap();
                assert!(matches!(action, ContextAction::UndoUnpin));
                h.execute_context_action(0, action);
                assert_eq!(h.prefs.pins.as_ref().unwrap()[0].id, "Files");
            }
            2 if ms >= 100 => {
                h.settings_state.section = SettingsSection::Details;
                h.open_settings(monitor);
            }
            3 if ms >= 350 && h.glass_frames.contains_key(&1001) => {
                assert!(h.settings_win.visible && !h.settings_win.closing);
                if self.closed == 0 && let Some(path)=std::env::var_os("IDOCK_DETAILS_CAPTURE") {
                    let r=displays::get_window_rect(h.settings_win.hwnd.0 as isize).unwrap();
                    let inset=h.monitors[monitor].display.px(16.);
                    let crop=PixelRect::new(r.left+inset,r.top+inset,r.right-inset,r.bottom-inset);
                    let (w,h)=(crop.width(),crop.height());
                    assert!(idock_glass::capture::DesktopPixels::new().read(crop, |pixels|{
                        let mut bmp=vec![0u8;54];
                        bmp[..2].copy_from_slice(b"BM");
                        for (offset,value) in [(2,54+w*h*4),(10,54),(14,40),(18,w),(22,-h),(26,1+32*65536)]{
                            bmp[offset..offset+4].copy_from_slice(&value.to_le_bytes());
                        }
                        for p in pixels {bmp.extend_from_slice(&p.to_le_bytes());}
                        std::fs::write(&path,bmp).unwrap();
                    }));
                }
                let (_, r) = h
                    .settings_state
                    .hits
                    .iter()
                    .find(|(hit, _)| *hit == SettingsHit::Toggle("low_memory"))
                    .unwrap();
                let (hit, r) = h
                    .settings_state
                    .hit_test((r.left + r.right) / 2., (r.top + r.bottom) / 2.)
                    .unwrap();
                assert_eq!(hit, SettingsHit::Toggle("low_memory"));
                let old = h.prefs.low_memory;
                h.handle_settings_click(hit, r, r.left);
                assert_ne!(old, h.prefs.low_memory);
                h.handle_settings_click(hit, r, r.left);
                assert_eq!(old, h.prefs.low_memory);
                h.begin_close_settings();
            }
            4 if !h.settings_win.visible => {
                assert!(h.settings_win.surface.released());
                h.open_bar_panel(monitor, BarPage::Center, true);
            }
            5 if ms >= 350 && h.glass_frames.contains_key(&1002) => {
                assert!(h.bar_win.visible && !h.bar_state.hits.is_empty());
                h.begin_close_bar_panel();
            }
            6 if !h.bar_win.visible && !h.glass_frames.keys().any(|id| *id >= 1000) => {
                assert!(h.bar_win.surface.released());
                if self.closed == 0 {
                    self.warm = self.sample(h);
                } else {
                    self.sample(h);
                }
                self.closed += 1;
                if self.closed <= self.cycles {
                    self.phase = 2;
                    self.last = Instant::now();
                    return;
                }
            }
            7 if ms >= 500 => {
                self.closed -= 1;
                let delta = self.sample(h) - self.warm;
                println!("post_500ms_delta={delta:.3} MiB");
                if self.cycles == 2 {
                    h.open_bar_panel(0, BarPage::Start, true);
                    self.phase = 10;
                    self.last = Instant::now();
                    return;
                }
                if self.cycles < 12 {
                    self.done = true;
                    unsafe {
                        PostQuitMessage(0);
                    }
                }
                self.phase = 8;
                return;
            }
            8 if ms >= 15000 => {
                let delta = self.sample(h) - self.warm;
                println!("post_15s_delta={delta:.3} MiB");
                self.phase = 9;
                return;
            }
            9 if ms >= 60000 => {
                let delta = self.sample(h) - self.warm;
                println!(
                    "post_60s_delta={delta:.3} MiB monitors={}",
                    h.monitors.len()
                );
                self.done = true;
                unsafe {
                    PostQuitMessage(0);
                }
            }
            10 if !h.bar_state.catalog_loading && !h.catalog_busy => {
                assert!(h.bar_win.visible && h.bar_state.page == BarPage::Start);
                assert!(h.bar_state.catalog_icons.values().any(Option::is_some));
                assert!(h.bar_state.catalog_icons.len() <= h.bar_state.hits.len());
                h.open_bar_panel(0, BarPage::Search, true);
                h.handle_bar_click(BarHit::Refresh, Default::default(), 0.);
            }
            11 if !h.bar_state.catalog_loading && !h.catalog_busy => {
                assert!(h.bar_win.visible && h.bar_state.page == BarPage::Search);
                h.open_picker(0, false);
                h.finish_close_picker();
                h.open_picker(0, false);
            }
            12 if ms > 1200 && !h.catalog_busy => {
                let picker = &h.picker_state;
                assert!(h.picker_win.visible);
                let loaded = picker
                    .app_items
                    .iter()
                    .filter(|(_, icon)| icon.is_some())
                    .count();
                println!(
                    "picker loaded={loaded} total={} hits={}",
                    picker.app_items.len(),
                    picker.hits.len()
                );
                assert!(loaded > 0 && loaded <= picker.hits.len());
                let warm: Vec<_> = picker.app_items.iter().take(DesktopPickerState::PAGE_SIZE)
                    .filter_map(|(e, icon)| Some((e.icon_path.clone(), icon.as_ref()?.bgra.clone())))
                    .collect();
                h.finish_close_picker();
                assert!(h.picker_state.app_items.is_empty());
                h.open_picker(0, false);
                let reused = h.picker_state.app_items.iter().take(DesktopPickerState::PAGE_SIZE)
                    .filter(|(e, icon)| warm.iter().any(|(path, pixels)| *path == e.icon_path
                        && icon.as_ref().is_some_and(|i| std::sync::Arc::ptr_eq(pixels, &i.bgra))))
                    .count();
                println!("picker first_frame_reused={reused}/{} load_pending={}", warm.len(), h.catalog_busy);
                assert_eq!(reused, warm.len());
                assert!(!warm.is_empty());
                h.finish_close_picker();
                self.done = true;
                unsafe {
                    PostQuitMessage(0);
                }
            }
            _ => return,
        }
        self.phase += 1;
        self.last = Instant::now();
    }
}
