use super::*;
#[test]
fn picker_clicks_follow_the_visible_sheet() {
    let s = crate::panels::picker_bounds(1920., 1080.);
    let bounds = [s.left, s.top, s.right, s.bottom];
    for (x, y, inside) in [
        (960., 540., true),
        (510., 220., false),
        (530., 240., true),
        (-100., 550., false),
        (1410., 500., false),
        (840., 860., false),
    ] {
        assert_eq!(inside_panel(x, y, bounds, 32.), inside);
    }
    assert!(crate::panels::matches_name("Apple Music", "applemusic"));
}

#[test]
fn compact_menu_reserves_activity() {
    let dev = GraphicsDevice::new(true).unwrap();
    for width in [390., 640., 800., 1024., 1280., 1920.] {
        let state = MenuBarState {
            battery_percent: Some(90),
            app_headings: vec!["帮助".into(); 10],
            ..Default::default()
        };
        let hits = state.layout_hits(&dev, width);
        assert!(hits.iter().any(|h| h.0 == MenuBarHit::Tray));
        for (hit, r, _) in hits {
            assert!(
                r.right <= (width - compact_width(width)) / 2.
                    || r.left >= (width + compact_width(width)) / 2.,
                "{width} {hit:?}"
            );
        }
    }
}

#[test]
#[ignore = "opens native windows on the interactive desktop"]
fn live_island() {
    use windows::Win32::UI::HiDpi::*;
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let dev = GraphicsDevice::new(false).unwrap();
    let d = displays::Display::all()
        .into_iter()
        .find(|d| d.primary)
        .unwrap();
    // Keep unrelated desktop content out of captures and show the transparent margins.
    let background =
        create_transparent_hwnd("iDockIslandBackdrop", "渲染检查", dev.hardware, false).unwrap();
    let mut backdrop = TransparentSurface::new(background.0 as isize, 96.);
    let center = d.bounds.left + d.bounds.width() / 2;
    let side = ((WIDTH * d.scale as f32).ceil() as i32 + 64).max(940);
    displays::move_window(
        background.0 as isize,
        center - side / 2,
        d.bounds.top,
        Some(side),
        Some(688),
    );
    backdrop
        .paint(&dev, side as u32, 688, |rt| unsafe {
            rt.Clear(Some(&crate::device::d2d_color(
                idock_glass::palette::Rgba::from_argb(0xff95a9cc),
            )));
        })
        .unwrap();
    unsafe {
        let _ = ShowWindow(background, SW_SHOWNOACTIVATE);
    }
    displays::raise_overlay(background.0 as isize);
    let mut islands = Islands::default();
    let mut w = Island::new(&dev, &d, IslandStyle::Notch).unwrap();
    println!(
        "display {:?} scale {} hardware {}",
        d.bounds, w.scale, dev.hardware
    );
    let hwnd = w.hwnd;
    let registration = w
        .drop_target
        .as_ref()
        .expect("OLE drop target must be registered");
    registration.exercise(|over| assert_eq!(registration.take().0, over));
    println!("registered native file drag enter, leave and drop OK");
    let worker = Worker::new();
    worker
        .meter_visible
        .store(true, std::sync::atomic::Ordering::Relaxed);
    std::thread::sleep(Duration::from_millis(600));
    islands.model.update(&worker, None);
    println!(
        "live audio={} media={}",
        islands.model.sound.is_some(),
        islands.model.track.is_some()
    );
    islands.model.levels = *worker.levels.lock().unwrap();
    drop(worker);
    w.paint(&dev, &islands.model);
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    w.visible = true;
    displays::raise_overlay(hwnd.0 as isize);
    islands.windows.push(w);
    let (tx, commands) = std::sync::mpsc::channel();
    islands.worker = Some(Worker {
        tx,
        rx: std::sync::mpsc::channel().1,
        levels: Default::default(),
        meter_visible: Default::default(),
    });
    for i in 0..28 {
        let w = &mut islands.windows[0];
        let scale = w.scale;
        let pos = move |x: f32, y: f32| {
            LPARAM((((y * scale).round() as isize) << 16) | ((x * scale).round() as isize))
        };
        match i {
            1 => w.style = IslandStyle::Capsule,
            2 => {
                w.open = true;
                w.progress = 1.;
            }
            3 => {
                w.style = IslandStyle::Notch;
                islands.model.track = Some(Track {
                    title: "长标题排版验证 · Long title for a media session 超长标题".into(),
                    artist: "测试媒体".into(),
                    playing: true,
                    position: 900_000_000,
                    duration: 2400_000_000,
                    enabled: [true; 4],
                    ..Default::default()
                });
            }
            4 => w.tab = 1,
            5 => {
                islands.model.files = vec![
                    r"C:\测试\一份很长很长的文件名用于测试溢出和文件定位操作.docx".into(),
                    "示例文件.pdf".into(),
                ]
            }
            6 => w.tab = 2,
            7 => w.tab = 3,
            8 => {
                islands.message(hwnd, WM_LBUTTONDOWN, WPARAM(0), pos(304., 22.));
                assert_eq!(islands.model.timer.digits, [0, 25, 0]);
                let p = pos(532., 118.);
                let _ = islands.message(hwnd, WM_LBUTTONDOWN, WPARAM(0), p);
                assert!(matches!(islands.model.timer.phase, Phase::Running(_)));
            }
            9 => {
                islands.model.track = None;
                w.tab = 0;
            }
            10 => {
                w.progress = 0.;
                w.open = false;
                islands.model.timer.reset();
                islands.model.notify("亮度  65%");
            }
            11 => {
                w.style = IslandStyle::Capsule;
                islands.model.hud = None;
            }
            12 => {
                islands.model.levels = [0.45, 0.74, 0.95, 0.42, 0.66];
                islands.model.track = Some(Track {
                    title: "午夜电台 · 第 12 期".into(),
                    playing: true,
                    ..Default::default()
                });
            }
            13 => w.style = IslandStyle::Notch,
            14..=17 => {
                w.open = true;
                w.progress = [0.25, 0.53, 0.8, 1.][i - 14];
                islands.model.files.clear();
                let t = islands.model.track.as_mut().unwrap();
                t.sources = 2;
                t.artist = "播放布局测试".into();
                t.duration = 3000_000_000;
                t.position = 750_000_000;
                t.enabled = [true; 4];
            }
            18 => {
                assert_eq!(w.hit(300., 97.), Some(Action::SwitchSource));
                islands.message(hwnd, WM_LBUTTONDOWN, WPARAM(0), pos(300., 97.));
                islands.message(hwnd, WM_LBUTTONUP, WPARAM(0), pos(300., 97.));
                assert!(matches!(commands.try_recv(), Ok(Command::Switch(0))));
                let w = &mut islands.windows[0];
                w.tab = 1;
                w.drag_from = Some(0);
            }
            19 => {
                w.drag_from = None;
                w.tab = 3;
                islands.model.timer.digits = [1, 23, 45];
            }
            20 => {
                islands.message(hwnd, WM_MBUTTONDOWN, WPARAM(0), pos(190., 118.));
                islands.message(hwnd, WM_MOUSEMOVE, WPARAM(0), pos(190., 162.));
                islands.message(hwnd, WM_MBUTTONUP, WPARAM(0), pos(190., 162.));
                assert_eq!(islands.model.timer.digits, [0, 23, 45]);
                let w = &islands.windows[0];
                let sx = w.x + (415. * scale) as i32;
                let sy = w.y + (118. * scale) as i32;
                islands.message(
                    hwnd,
                    WM_MOUSEWHEEL,
                    WPARAM(120 << 16),
                    LPARAM(((sy as isize) << 16) | (sx as isize & 65535)),
                );
                assert_eq!(islands.model.timer.digits, [0, 23, 46]);
                islands.message(hwnd, WM_LBUTTONDOWN, WPARAM(0), pos(532., 118.));
                islands.windows[0].paint(&dev, &islands.model);
                islands.message(hwnd, WM_LBUTTONDOWN, WPARAM(0), pos(532., 118.));
                let Phase::Paused(left) = islands.model.timer.phase else {
                    panic!("not paused")
                };
                islands.message(hwnd, WM_LBUTTONDOWN, WPARAM(0), pos(304., 22.));
                assert_eq!(islands.model.timer.phase, Phase::Paused(left + 60_000));
                assert_eq!(islands.model.timer.digits, [0, 24, 46]);
            }
            21 => {
                islands.message(hwnd, WM_LBUTTONDOWN, WPARAM(0), pos(532., 118.));
                assert!(matches!(islands.model.timer.phase, Phase::Running(_)));
                islands.message(hwnd, WM_LBUTTONDOWN, WPARAM(0), pos(76., 118.));
                islands.model.timer.digits = [0, 0, 1];
                islands.windows[0].paint(&dev, &islands.model);
                islands.message(hwnd, WM_LBUTTONDOWN, WPARAM(0), pos(532., 118.));
                islands.windows[0].collapse();
                islands.animate(&dev, 0.01, true);
                assert!(!islands.windows[0].open);
                std::thread::sleep(Duration::from_millis(1020));
                assert!(islands.model.timer.tick(clock::tick_ms()));
                let w = &mut islands.windows[0];
                assert!(w.alert(&islands.model.timer));
                w.leave = 0;
                w.pointer(-100., -100., &islands.model);
                assert!(w.open);
                for _ in 0..75 {
                    islands.animate(&dev, 0.016, false);
                }
                assert_eq!(islands.windows[0].progress, 1.);
            }
            22 => {
                islands.message(hwnd, WM_LBUTTONDOWN, WPARAM(0), pos(76., 118.));
                assert_eq!(islands.model.timer.phase, Phase::Setting);
                let w = &mut islands.windows[0];
                w.open = true;
                w.blocked = false;
                w.tab = 0;
            }
            23 => {
                islands.message(hwnd, WM_LBUTTONDOWN, WPARAM(0), pos(100., 132.));
                islands.message(hwnd, WM_MOUSEMOVE, WPARAM(0), pos(240., 160.));
                assert!(matches!(islands.windows[0].drag, Some(Drag::Seek { .. })));
                assert_eq!(islands.model.track.as_ref().unwrap().position, 750_000_000);
            }
            24 => {
                assert!(commands.try_recv().is_err());
                islands.message(hwnd, WM_LBUTTONUP, WPARAM(0), pos(550., 160.));
                assert!(islands.windows[0].drag.is_none());
                assert!(matches!(
                    commands.try_recv(),
                    Ok(Command::Seek(_, 3000_000_000))
                ));
                assert_eq!(islands.model.track.as_ref().unwrap().position, 3000_000_000);
                islands.message(hwnd, WM_LBUTTONDOWN, WPARAM(0), pos(100., 132.));
                islands.model.track.as_mut().unwrap().revision += 1;
                islands.message(hwnd, WM_LBUTTONUP, WPARAM(0), pos(120., 132.));
                assert!(commands.try_recv().is_err());
                islands.message(hwnd, WM_LBUTTONDOWN, WPARAM(0), pos(120., 132.));
                islands.message(hwnd, WM_CAPTURECHANGED, WPARAM(0), LPARAM(0));
                islands.message(hwnd, WM_LBUTTONUP, WPARAM(0), pos(130., 132.));
                assert!(commands.try_recv().is_err());
                assert_eq!(islands.model.track.as_ref().unwrap().position, 3000_000_000);
            }
            25 => {
                islands.model.sound = Some(SoundState {
                    level: 36,
                    muted: false,
                });
                islands.model.track = None;
            }
            26 => {
                islands.message(hwnd, WM_LBUTTONDOWN, WPARAM(0), pos(159., 22.));
                assert!(matches!(commands.try_recv(), Ok(Command::Level(0))));
                std::thread::sleep(Duration::from_millis(25));
                islands.message(hwnd, WM_MOUSEMOVE, WPARAM(0), pos(197., 70.));
                assert!(matches!(commands.try_recv(), Ok(Command::Level(49..=51))));
                let w = &mut islands.windows[0];
                w.leave = 0;
                w.pointer(-88., -50., &islands.model);
                assert!(w.open);
            }
            27 => {
                islands.message(hwnd, WM_LBUTTONUP, WPARAM(0), pos(300., 75.));
                assert!(matches!(commands.try_recv(), Ok(Command::Level(100))));
                assert!(islands.windows[0].drag.is_none());
                islands.message(hwnd, WM_LBUTTONDOWN, WPARAM(0), pos(208., 22.));
                let _ = commands.try_recv();
                islands.message(hwnd, WM_CAPTURECHANGED, WPARAM(0), LPARAM(0));
                islands.message(hwnd, WM_MOUSEMOVE, WPARAM(0), pos(235., 22.));
                assert!(commands.try_recv().is_err());
                assert!(islands.windows[0].drag.is_none());
            }
            _ => {}
        }
        let w = &mut islands.windows[0];
        w.paint(&dev, &islands.model);
        assert!(!w.dirty);
        if (2..10).contains(&i) {
            assert!(!w.hits.is_empty());
        }
        let rect = w.rect(&islands.model);
        let x = w.x + (rect.left * w.scale) as i32 - 12;
        capture(
            &format!("view{i}"),
            x,
            w.y,
            ((rect.right - rect.left) * w.scale) as i32 + 24,
            (rect.bottom * w.scale) as i32 + 8,
        );
    }
    let w = &mut islands.windows[0];
    w.tab = 0;
    w.drag_from = None;
    w.open = false;
    w.progress = 0.;
    w.inside_since = Some(clock::tick_ms() - 200);
    w.pointer(CENTER, 12., &islands.model);
    assert!(w.open);
    assert!(islands.animate(&dev, 0.05, false));
    assert!(islands.windows[0].progress > 0.);
    let _ = islands.message(hwnd, WM_KEYDOWN, WPARAM(27), LPARAM(0));
    assert!(!islands.animate(&dev, 0.01, true));
    assert_eq!(islands.windows[0].progress, 0.);
    islands.windows[0].pointer(CENTER, 12., &islands.model);
    assert!(
        !islands.windows[0].open,
        "Esc must suppress hover until exit"
    );
    islands.windows[0].pointer(1., 250., &islands.model);
    assert!(!islands.windows[0].blocked);
    let _ = islands.message(
        hwnd,
        WM_LBUTTONDOWN,
        WPARAM(1),
        LPARAM(CENTER as isize + (14 << 16)),
    );
    islands.windows[0].pointer(1., 250., &islands.model);
    assert!(
        islands.windows[0].open,
        "a quick click survives immediate pointer exit"
    );
    assert!(islands.dismiss_outside(d.bounds.left - 500, d.bounds.top - 10));
    assert!(!islands.expanded());
    islands.close();
    let hwnd =
        create_transparent_hwnd("iDockIslandTest", "窗口管理测试", dev.hardware, false).unwrap();
    let mut surface = TransparentSurface::new(hwnd.0 as isize, 96.);
    let x = d.bounds.left + (d.bounds.width() - 440) / 2;
    let y = d.bounds.top + 48;
    displays::move_window(hwnd.0 as isize, x, y, Some(440), Some(608));
    let mut settings = SettingsPanelState {
        section: crate::panels::SettingsSection::Windows,
        ..Default::default()
    };
    surface
        .paint(&dev, 440, 608, |rt| {
            settings
                .render(
                    &dev,
                    rt,
                    &DesktopPreferences::default(),
                    false,
                    false,
                    Some(true),
                    None,
                )
                .unwrap()
        })
        .unwrap();
    assert!(settings.hits.iter().all(|(_, r)| r.bottom <= 592.));
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    displays::raise_overlay(hwnd.0 as isize);
    capture("settings", x, y, 440, 608);
    // Exercise every settings section on the same native surface.
    for section in [
        crate::panels::SettingsSection::Details,
        crate::panels::SettingsSection::Behavior,
        crate::panels::SettingsSection::Appearance,
    ] {
        settings.section = section;
        for _ in 0..32 {
            if !settings.step_controls(0.016, false) {
                break;
            }
        }
        surface
            .paint(&dev, 440, 608, |rt| {
                settings
                    .render(
                        &dev,
                        rt,
                        &DesktopPreferences::default(),
                        false,
                        false,
                        Some(true),
                        None,
                    )
                    .unwrap();
            })
            .unwrap();
        assert!(
            settings
                .hits
                .iter()
                .all(|(_, r)| r.top >= 16. && r.bottom <= 592.)
        );
        capture(&format!("settings-{section:?}"), x, y, 440, 608);
    }
    for (page, height) in [
        (BarPage::Center, 420),
        (BarPage::Power, 140),
        (BarPage::Volume, 150),
        (BarPage::Tray, 180),
        (BarPage::Folder, 420),
        (BarPage::Overflow, 420),
        (BarPage::Calendar, 440),
        (BarPage::Wifi, 420),
    ] {
        let mut panel = crate::panels::BarPanelState {
            page,
            width: 366.,
            height: height as f32,
            battery: Some(idock_win32::session::BatteryStatus {
                has_battery: true,
                percent: 68,
                plugged_in: true,
                charging: true,
                saver: false,
                remaining_seconds: None,
            }),
            ..Default::default()
        };
        if page == BarPage::Wifi {
            panel.networks = (0..7)
                .map(|i| idock_win32::wlan::WirelessNetwork {
                    adapter: Default::default(),
                    hex: i.to_string(),
                    name: format!("Studio Wi-Fi {i}"),
                    profile: String::new(),
                    signal: 94 - i * 12,
                    connected: i == 0,
                    secured: true,
                    auth: 7,
                    cipher: 4,
                    available: true,
                })
                .collect();
        }
        if matches!(page, BarPage::Folder | BarPage::Overflow) {
            panel.catalog_items = (0..12)
                .map(|i| idock_win32::programs::CatalogEntry {
                    id: i.to_string(),
                    label: format!("项目 {i}"),
                    target_path: String::new(),
                    icon_path: String::new(),
                    arguments: None,
                    is_folder: i % 2 == 0,
                })
                .collect();
        }
        surface
            .paint(&dev, 440, 608, |rt| {
                panel
                    .render(
                        &dev,
                        rt,
                        &DesktopPreferences::default(),
                        false,
                        false,
                        Some(true),
                        None,
                    )
                    .unwrap();
            })
            .unwrap();
        for (hit, r) in &panel.hits {
            assert!(
                r.left >= 0.
                    && r.right <= panel.width
                    && r.top >= 0.
                    && r.bottom <= panel.height - 17.,
                "{page:?} {hit:?} outside panel"
            );
        }
        capture(&format!("bar-{page:?}"), x, y, 366, height);
    }
    let mut bar = crate::panels::BarPanelState {
        page: BarPage::Search,
        width: 440.,
        height: 476.,
        ..Default::default()
    };
    let mut picker = crate::panels::DesktopPickerState::default();
    bar.search.focus_caret(0);
    for step in 0..6 {
        match step {
            1 => {
                bar.search.blink(100000);
            }
            2 => {
                bar.page = BarPage::Start;
                bar.search.insert_str("中文应用");
                bar.search.focus_caret(100010);
                crate::widgets::search_click(
                    &dev,
                    bar.search_rect,
                    &mut bar.search,
                    bar.search_rect.left + 64.,
                );
                assert_eq!(bar.search.caret, 2);
            }
            3 => {
                picker.search.focus_caret(0);
                picker.search.insert_str("桌面");
                picker.search.on_ime_start();
                picker.search.composition = "ying".into();
            }
            4 => {
                picker.search.on_ime_end();
                picker.search.insert_str(&"输入测试".repeat(20));
            }
            5 => {
                picker.search.focused = false;
                picker.search.clear();
            }
            _ => {}
        }
        let width = if step < 3 { 440 } else { 860 };
        displays::move_window(hwnd.0 as isize, x, y, Some(width), Some(608));
        surface
            .paint(&dev, width as u32, 608, |rt| {
                if step < 3 {
                    bar.render(
                        &dev,
                        rt,
                        &DesktopPreferences::default(),
                        false,
                        false,
                        Some(true),
                        None,
                    )
                    .unwrap();
                } else {
                    picker
                        .render(
                            &dev,
                            rt,
                            width as f32,
                            608.,
                            &DesktopPreferences::default(),
                            false,
                            false,
                            Some(false),
                            None,
                        )
                        .unwrap();
                }
            })
            .unwrap();
        let rect = if step < 3 {
            bar.search_rect
        } else {
            picker.search_rect
        };
        capture(
            &format!("input{step}"),
            x + rect.left as i32 - 6,
            y + rect.top as i32 - 6,
            (rect.right - rect.left) as i32 + 12,
            52,
        );
    }
    let x = center - 312;
    displays::move_window(hwnd.0 as isize, x, y, Some(624), Some(464));
    bar.width = 624.;
    bar.height = 464.;
    bar.page = BarPage::Search;
    bar.search.clear();
    bar.search.placeholder = "搜索应用、桌面、文件和设置".into();
    bar.search.focus_caret(0);
    bar.catalog_items = programs::search_catalog();
    for (index, label) in ["", "声音", "没有匹配项目的测试查询"].iter().enumerate() {
        bar.search.clear();
        bar.search.insert_str(label);
        if index == 1 {
            bar.search_tab = 4;
            assert!(!bar.search_matches().is_empty());
        }
        surface
            .paint(&dev, 624, 464, |rt| {
                bar.render(
                    &dev,
                    rt,
                    &DesktopPreferences::default(),
                    false,
                    false,
                    Some(true),
                    None,
                )
                .unwrap()
            })
            .unwrap();
        if index > 0 {
            capture(&format!("search{index}"), x, y, 624, 464);
        }
    }
    if let Ok(id) = std::env::var("IDOCK_TEST_APP_ID") {
        let target = format!(r"shell:AppsFolder\{id}");
        let app = bar
            .catalog_items
            .iter()
            .find(|a| a.target_path == target)
            .unwrap()
            .clone();
        let icon = shell_artwork::load_shell_icon(&app.icon_path, 64, 48);
        assert!(icon.is_some());
        bar.catalog_icons
            .insert(app.icon_path.clone(), icon.clone());
        bar.search_tab = 0;
        bar.search.clear();
        bar.search.insert_str(&app.label);
        for (page, name, width, height) in [
            (BarPage::Search, "appSearch", 624, 464),
            (BarPage::Start, "appStart", 412, 532),
        ] {
            if page == BarPage::Start {
                bar.catalog_items = programs::scan_installed_programs();
            }
            bar.page = page;
            bar.width = width as f32;
            bar.height = height as f32;
            displays::move_window(hwnd.0 as isize, x, y, Some(width), Some(height));
            surface
                .paint(&dev, width as u32, height as u32, |rt| {
                    bar.render(
                        &dev,
                        rt,
                        &DesktopPreferences::default(),
                        false,
                        false,
                        Some(true),
                        None,
                    )
                    .unwrap()
                })
                .unwrap();
            assert!(bar.hits.iter().any(|(h,_)|matches!(h,BarHit::CatalogItem(idx) if bar.catalog_items[*idx].target_path==target)));
            capture(name, x, y, width, 190);
        }
        picker.desktop_tab = false;
        picker.search.clear();
        picker.search.insert_str(&app.label);
        picker.app_items = bar
            .catalog_items
            .iter()
            .cloned()
            .map(|a| {
                let bmp = if a.target_path == target {
                    icon.clone()
                } else {
                    None
                };
                (a, bmp)
            })
            .collect();
        assert!(
            picker
                .filtered_indices()
                .iter()
                .any(|&idx| picker.app_items[idx].0.target_path == target)
        );
        displays::move_window(hwnd.0 as isize, center - 430, y, Some(860), Some(608));
        surface
            .paint(&dev, 860, 608, |rt| {
                picker
                    .render(
                        &dev,
                        rt,
                        860.,
                        608.,
                        &DesktopPreferences::default(),
                        false,
                        false,
                        Some(true),
                        None,
                    )
                    .unwrap()
            })
            .unwrap();
        capture("appPicker", center - 430, y, 860, 270);
        displays::move_window(hwnd.0 as isize, x, y, Some(624), Some(464));
    }
    let mut overview = crate::gallery::WindowGalleryState::default();
    overview.mode = GalleryMode::Overview;
    overview.heading = "窗口总览".into();
    let source = windows_api::window_identity(background.0 as isize).unwrap();
    let icon =
        shell_artwork::load_shell_icon(&std::env::current_exe().unwrap().to_string_lossy(), 64, 48);
    overview.cards.push(GalleryCardItem {
        window: source.clone(),
        app_name: "iDock".into(),
        icon,
        preview: None,
    });
    for step in 0..2 {
        if step == 1 {
            unsafe {
                let _ = ShowWindow(
                    background,
                    windows::Win32::UI::WindowsAndMessaging::SW_SHOWMINNOACTIVE,
                );
            }
            std::thread::sleep(Duration::from_millis(240));
            overview.cards[0].window = windows_api::window_identity(background.0 as isize).unwrap();
            assert!(overview.cards[0].window.minimized);
        }
        surface
            .paint(&dev, 624, 464, |rt| {
                overview
                    .render(
                        &dev,
                        rt,
                        624.,
                        464.,
                        624.,
                        464.,
                        &DesktopPreferences::default(),
                        false,
                        false,
                        Some(false),
                        None,
                    )
                    .unwrap()
            })
            .unwrap();
        let slot = overview.thumb_slots[0].1;
        let _thumb = WindowThumbnail::attach(
            hwnd.0 as isize,
            &source,
            overview.thumbnail_pixel_rect(slot, 1.),
            1.,
        )
        .unwrap();
        let rect = overview
            .hits
            .iter()
            .find(|(hit, _)| *hit == GalleryHit::Card(0))
            .unwrap()
            .1;
        assert!(rect.bottom - slot.bottom >= 49.);
        capture(
            &format!("overview{step}"),
            x + rect.left as i32 - 4,
            y + rect.top as i32 - 4,
            (rect.right - rect.left) as i32 + 8,
            (rect.bottom - rect.top) as i32 + 8,
        );
    }
    unsafe {
        let _ = DestroyWindow(hwnd);
        let _ = DestroyWindow(background);
    }
}
fn capture(name: &str, x: i32, y: i32, width: i32, height: i32) {
    if let Ok(views) = std::env::var("IDOCK_ISLAND_VIEWS")
        && !views.split(',').any(|v| v == name)
    {
        return;
    }
    let Ok(path) = std::env::var("IDOCK_ISLAND_CAPTURE") else {
        return;
    };
    std::thread::sleep(Duration::from_millis(140));
    let rect = idock_core::layout::PixelRect::new(x, y, x + width, y + height);
    assert!(
        idock_glass::capture::DesktopPixels::new().read(rect, |pixels| {
            let mut bmp = vec![0u8; 54];
            bmp[0..2].copy_from_slice(b"BM");
            for (offset, value) in [
                (2, 54 + width * height * 4),
                (10, 54),
                (14, 40),
                (18, width),
                (22, -height),
                (26, 1 + 32 * 65536),
            ] {
                bmp[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
            }
            for pixel in pixels {
                bmp.extend_from_slice(&pixel.to_le_bytes());
            }
            std::fs::write(std::path::Path::new(&path).join(format!("{name}.bmp")), bmp).unwrap();
        })
    );
}

#[test]
fn vector_edges_preserve_antialiasing_at_fractional_dpi() {
    use crate::device::pt;
    let dev = GraphicsDevice::new(true).unwrap();
    for scale in [1., 1.25, 1.5, 2.] {
        for style in [IslandStyle::Notch, IslandStyle::Capsule] {
            let notch = style == IslandStyle::Notch;
            let rect = Rect {
                left: 12.,
                top: if notch { 0. } else { 4. },
                right: 238.,
                bottom: if notch { 30. } else { 28. },
            };
            let contour = paint::Contour::new(&dev, rect, style).unwrap();
            assert!(contour.contains(pt(125., 15.)));
            assert!(!contour.contains(pt(12.1, rect.bottom - 0.1)));
            assert_eq!(contour.contains(pt(10., 0.5)), notch);
            let width = (250.0 * scale) as u32;
            let height = (36.0 * scale) as u32;
            let pixels =
                crate::surface::render_offscreen_bgra(&dev, width, height, 96. * scale, |rt| {
                    contour.fill(rt).unwrap()
                })
                .unwrap();
            let edges = pixels
                .chunks_exact(4)
                .filter(|p| p[3] > 0 && p[3] < 255)
                .count();
            assert!(edges >= 20, "no coverage at {scale}x for {style:?}");
        }
    }
}

#[test]
fn spring_is_frame_rate_independent_and_reversible() {
    let sample = |steps: usize| {
        let (mut x, mut v) = (0., 0.);
        for _ in 0..steps {
            advance(&mut x, &mut v, true, 0.2 / steps as f32);
        }
        (x, v)
    };
    let (mut x, mut v) = sample(12);
    assert!((x - sample(24).0).abs() < 0.0001);
    assert!((0.8..1.).contains(&x));
    let last = x;
    advance(&mut x, &mut v, false, 0.008);
    assert!(x > last && x - last < 0.04);
    for _ in 0..100 {
        advance(&mut x, &mut v, false, 0.01);
    }
    assert_eq!((x, v), (0., 0.));
    advance(&mut x, &mut v, true, 1. / 60.);
    assert!(x > 0. && x < 0.04);
}

#[test]
fn transparent_menu_and_dock_contrast_across_finishes() {
    let dev = GraphicsDevice::new(true).unwrap();
    for finish in [Finish::Black, Finish::Frost, Finish::Clear, Finish::Liquid] {
        let prefs = DesktopPreferences {
            finish,
            search: true,
            task_view: true,
            recycle_bin: true,
            ..Default::default()
        };
        let mut bar = MenuBarState {
            prefs: prefs.clone(),
            ..Default::default()
        };
        assert!(bar.refresh_contrast(&dev, 1280., &[0xffffffff, 0xff000000], 2, 1));
        assert!(!bar.refresh_contrast(&dev, 1280., &[0xffeeeeee, 0xff111111], 2, 1));
        assert!(bar.refresh_contrast(&dev, 1280., &[0xff111111, 0xffeeeeee], 2, 1));
        bar.update_local_contrast(&dev, 1280., &[0xffffffff, 0xff000000], 2, 1);
        assert_eq!(
            bar.local_dark.get(&MenuBarHit::Home),
            Some(&true),
            "{finish:?}"
        );
        assert_eq!(bar.local_dark.get(&MenuBarHit::Clock), Some(&false));
        let pixels = crate::surface::render_offscreen_bgra(&dev, 1280, 31, 96., |rt| {
            bar.render(&dev, rt, 1280., None).unwrap()
        })
        .unwrap();
        assert!(
            (0..31).all(|y| pixels[(y * 1280 + 640) * 4 + 3] == 0),
            "opaque bar: {finish:?}"
        );
        let dock = crate::dock_window::DockStripState::new(prefs);
        assert_eq!(
            dock.palette_for(Some(true)).ink == idock_glass::palette::Rgba::WHITE,
            finish == Finish::Black
        );
        assert_eq!(
            dock.palette_for(Some(false)).ink == idock_glass::palette::Rgba::WHITE,
            finish != Finish::Frost
        );
    }
}

#[test]
#[ignore = "opens native contrast fixtures on the interactive desktop"]
fn live_contrast() {
    use crate::device::d2d_color;
    use idock_glass::palette::Rgba;
    use windows::Win32::UI::HiDpi::*;
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let dev = GraphicsDevice::new(false).unwrap();
    let d = displays::Display::all()
        .into_iter()
        .find(|d| d.primary)
        .unwrap();
    let width = 1000;
    let height = 222;
    let x = d.bounds.left + (d.bounds.width() - width) / 2;
    let y = d.bounds.top + 60;
    let hwnd =
        create_transparent_hwnd("iDockContrastTest", "外观检查", dev.hardware, false).unwrap();
    displays::move_window(hwnd.0 as isize, x, y, Some(width), Some(height));
    let mut surface = TransparentSurface::new(hwnd.0 as isize, 96.);
    for (index, finish) in [Finish::Liquid, Finish::Black, Finish::Frost, Finish::Clear]
        .into_iter()
        .enumerate()
    {
        let prefs = DesktopPreferences {
            finish,
            icon_size: 48.,
            search: true,
            task_view: true,
            recycle_bin: true,
            ..Default::default()
        };
        let mut bar = MenuBarState {
            prefs: prefs.clone(),
            ..Default::default()
        };
        let mut dock = crate::dock_window::DockStripState::new(prefs);
        dock.hovered_hit = Some(crate::dock_window::DockHit::Search);
        let layout = dock.layout();
        let offset = (width as f32 - layout.total_w) * 0.5;
        let (surf, dot) = dock.glass_window_rects();
        let mut colors = [0xff242934, 0xffeeeeef];
        if index % 2 == 1 {
            colors.reverse();
        }
        let pixels = |rect: Rect| -> Vec<u32> {
            (0..(rect.right - rect.left).round() as u32)
                .map(|i| colors[usize::from(offset + rect.left + i as f32 >= 500.)])
                .collect()
        };
        let samples = std::sync::Arc::new(idock_glass::buffers::FramePixels::from(pixels(surf)));
        let single = pixels(dot);
        dock.surface_dark_ink = Some(true);
        dock.dot_dark_ink = Some(colors[1] == 0xffeeeeef);
        bar.update_local_contrast(&dev, width as f32, &colors, 2, 1);
        surface
            .paint_cached(&dev, width as u32, height as u32, |rt, cache| {
                unsafe {
                    for (i, color) in colors.iter().enumerate() {
                        let brush = rt
                            .CreateSolidColorBrush(&d2d_color(Rgba::from_argb(*color)), None)
                            .unwrap();
                        let left = i as f32 * 500.;
                        rt.FillRectangle(
                            &Rect {
                                left,
                                top: 0.,
                                right: left + 500.,
                                bottom: height as f32,
                            },
                            &brush,
                        );
                    }
                }
                bar.render(&dev, rt, width as f32, None).unwrap();
                let sb = cache.get_or_upload_glass(
                    rt,
                    1,
                    index as u64,
                    samples.len() as u32,
                    1,
                    &samples,
                );
                let db =
                    cache.get_or_upload_glass(rt, 2, index as u64, single.len() as u32, 1, &single);
                dev.ink.borrow_mut().background = Some(crate::local_ink::Background {
                    id: 1,
                    pixels: samples.clone(),
                    width: samples.len() as u32,
                    height: 1,
                    bounds: surf,
                });
                unsafe {
                    rt.SetTransform(&windows_numerics::Matrix3x2 {
                        M31: offset,
                        M32: height as f32 - layout.total_h - 14.,
                        ..windows_numerics::Matrix3x2::identity()
                    });
                }
                if matches!(finish, Finish::Black | Finish::Frost) {
                    dev.ink.borrow_mut().background = None;
                    dock.tooltip_dark_ink =
                        Some(panel_uses_dark_ink(false, (colors[0] & 255) as f64, None));
                }
                dock.render(&dev, rt, sb.as_ref(), db.as_ref(), 0).unwrap();
                unsafe {
                    rt.SetTransform(&windows_numerics::Matrix3x2::identity());
                }
                dev.ink.borrow_mut().background = None;
            })
            .unwrap();
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        displays::raise_overlay(hwnd.0 as isize);
        capture(&format!("finish{index}"), x, y, width, height);
    }
    unsafe {
        let _ = DestroyWindow(hwnd);
    }
}

#[test]
fn shelf_feedback_and_deadlines() {
    let mut m = Model::default();
    m.stash(vec![
        "idock-missing-test-78af.txt".into(),
        "B.txt".into(),
        "idock-missing-test-78af.txt".into(),
    ]);
    assert_eq!(m.files, ["idock-missing-test-78af.txt", "B.txt"]);
    assert!(m.hud.as_ref().unwrap().0.contains("重复"));
    assert!(m.available_file(0).is_none());
    assert_eq!(m.files.len(), 2);
    assert!(m.hud.unwrap().0.contains("不可用"));

    let mut timer = Countdown::default();
    timer.set_seconds(86_339);
    timer.start(100, 7);
    timer.add_minute(101);
    timer.add_minute(102);
    assert_eq!(timer.phase, Phase::Running(86_399_100));
    assert_eq!(timer.duration(), 86_399_000);
    timer.reset();
    timer.set_seconds(1);
    timer.start(100, 7);
    timer.add_minute(1100);
    assert!(timer.tick(1100));
    assert!(timer.alerts(7));
}

#[test]
fn timer_columns_pause_and_deadline() {
    let mut timer = Countdown::default();
    timer.digits = [0, 0, 0];
    timer.start(100, 1);
    assert_eq!(timer.phase, Phase::Setting);
    for column in 0..3 {
        timer.turn(column, -1);
    }
    assert_eq!(timer.digits, [23, 59, 59]);
    assert_eq!(timer.duration(), 86_399_000);
    for column in 0..3 {
        timer.turn(column, 1);
    }
    timer.turn(2, 2);
    timer.start(100, 7);
    assert_eq!(timer.display(1099).as_deref(), Some("00:02"));
    timer.tick(1100);
    timer.pause(1100);
    assert_eq!(timer.display(5000).as_deref(), Some("00:01"));
    timer.resume(5000);
    assert!(!timer.tick(5999));
    assert!(timer.tick(6000));
    assert!(timer.alerts(7));
    assert!(!timer.alerts(8));
    assert!(!timer.tick(7000));
    timer.reset();
    assert!(!timer.alerts(7));
    assert_eq!(timer.digits, [0, 0, 2]);
}
#[test]
fn seek_clamps_and_previews_without_changing_playback() {
    use super::timer::seek_position;
    let t = Track {
        duration: 900_000_000,
        position: 60_000_000,
        ..Default::default()
    };
    let rect = Rect {
        left: 80.,
        right: 268.,
        top: 120.,
        bottom: 144.,
    };
    assert_eq!(seek_position(rect, -30., t.duration), 0);
    assert_eq!(seek_position(rect, 174., t.duration), 450_000_000);
    assert_eq!(seek_position(rect, 291., t.duration), t.duration);
    assert_eq!(t.position, 60_000_000);
}

#[test]
#[ignore = "real dual-monitor DirectComposition canvas comparison"]
fn live_canvas_budget() {
    use std::time::Instant;
    use windows::Win32::System::ProcessStatus::*;
    use windows::Win32::System::Threading::GetCurrentProcess;
    use windows::Win32::UI::HiDpi::*;
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let commit = || unsafe {
        let mut mem = PROCESS_MEMORY_COUNTERS_EX::default();
        mem.cb = std::mem::size_of_val(&mem) as u32;
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            (&mut mem as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
            mem.cb,
        )
        .unwrap();
        mem.PrivateUsage as f64 / 1048576.
    };
    let small = std::env::var_os("IDOCK_TEST_SHORT_CANVAS").is_some();
    let dev = GraphicsDevice::new(false).unwrap();
    assert!(dev.hardware);
    let mut islands = Islands::default();
    for d in displays::Display::all() {
        let mut w = Island::new(&dev, &d, IslandStyle::Notch).unwrap();
        w.compact = w.compact_target(&islands.model);
        w.target = w.compact;
        w.paint(&dev, &islands.model);
        unsafe {
            let _ = ShowWindow(w.hwnd, SW_SHOWNOACTIVATE);
        }
        w.visible = true;
        islands.windows.push(w);
    }
    assert!(!islands.windows.is_empty());
    let check = |w: &Island, expanded: bool| {
        assert!(!w.dirty);
        let size = w.surface.as_ref().unwrap().size();
        let h = if small && !expanded { 36. } else { HEIGHT };
        assert_eq!(
            size,
            (
                (WIDTH * w.scale).round() as u32,
                (h * w.scale).round() as u32
            )
        );
        assert!(
            w.contour
                .as_ref()
                .unwrap()
                .contains(crate::device::pt(CENTER, 14.))
        );
        size.0 * size.1 * 8
    };
    let bytes: u32 = islands.windows.iter().map(|w| check(w, false)).sum();
    println!(
        "short={small} screens={} swap_payload={bytes} cold_commit={:.3}",
        islands.windows.len(),
        commit()
    );
    for i in 0..islands.windows.len() {
        let mut samples = Vec::new();
        for cycle in 0..12 {
            islands.windows[i].open = true;
            for frame in 0..16 {
                if frame == 8 {
                    islands.windows[i].open = false;
                }
                let start = Instant::now();
                islands.animate(&dev, 1. / 60., false);
                let ms = start.elapsed().as_secs_f64() * 1000.;
                if cycle == 0 && frame == 0 {
                    println!("display={i} first_expand_ms={ms:.3}");
                }
                samples.push(ms);
                check(&islands.windows[i], true);
                for (j, w) in islands.windows.iter().enumerate() {
                    if i != j {
                        check(w, false);
                    }
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        islands.animate(&dev, 1. / 60., true);
        check(&islands.windows[i], true);
        samples.sort_by(f64::total_cmp);
        println!(
            "display={i} frames={} min={:.3} median={:.3} p95={:.3} max={:.3} commit={:.3}",
            samples.len(),
            samples[0],
            samples[96],
            samples[182],
            samples[191],
            commit()
        );
        std::thread::sleep(Duration::from_millis(850));
        let w = &mut islands.windows[i];
        w.paint(&dev, &islands.model);
        check(w, false);
    }
    println!("closed_commit={:.3}", commit());
    islands.close();
}
