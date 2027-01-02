use super::super::{HOST, RunOptions, run_app};
use super::*;
use std::{cell::RefCell, time::Instant};
use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::Graphics::Gdi::UpdateWindow;
use windows_core::PCWSTR;

thread_local! {
    static TEST:RefCell<Option<(usize,Instant)>>=const{RefCell::new(None)};
}

#[test]
#[ignore = "requires the interactive Windows desktop"]
fn live_preferences() {
    TEST.with(|cell| *cell.borrow_mut() = Some((0, Instant::now())));
    assert_eq!(
        run_app(RunOptions {
            preview: true,
            probe: false,
            sample: None,
            replace: false,
            timing: false,
            reduce_motion: false,
            low_memory: false,
            all_monitors: true
        }),
        0
    );
    TEST.with(|cell| assert_eq!(cell.borrow_mut().take().unwrap().0, 12));
}

fn inspect<T>(f: impl FnOnce(&HostState, &Window) -> T) -> T {
    HOST.with(|cell| {
        let h = cell.borrow();
        let h = h.as_ref().unwrap();
        f(h, h.preferences.as_ref().unwrap())
    })
}

fn click(action: Action) {
    let (hwnd, point) = inspect(|_, win| {
        let e = win
            .view
            .elements
            .iter()
            .find(|e| e.action == Some(action) && e.enabled)
            .unwrap_or_else(|| panic!("missing {action:?}"));
        let x = ((e.area.left + e.area.right) * 0.5 * win.scale).round() as i32;
        let y = ((e.area.top + e.area.bottom) * 0.5 * win.scale).round() as i32;
        (win.hwnd, LPARAM((x | (y << 16)) as isize))
    });
    unsafe {
        SendMessageW(hwnd, WM_LBUTTONDOWN, Some(WPARAM(1)), Some(point));
        SendMessageW(hwnd, WM_LBUTTONUP, None, Some(point));
        let _ = UpdateWindow(hwnd);
    }
}

fn capture(name: &str) {
    inspect(|h, win| {
        assert!(win.target.is_some() && !win.controls.is_empty());
        let mut r = RECT::default();
        unsafe {
            GetClientRect(win.hwnd, &mut r).unwrap();
        }
        for e in &win.view.elements {
            assert!(
                e.area.left >= 0.
                    && e.area.right * win.scale <= r.right as f32 + 1.
                    && e.area.top >= 0.
                    && e.area.bottom * win.scale <= r.bottom as f32 + 1.,
                "out of bounds {} {:?}",
                e.label,
                e.area
            );
        }
        let Some(dir) = std::env::var_os("IDOCK_PREFS_CAPTURE") else {
            return;
        };
        let path = std::path::PathBuf::from(dir);
        assert!(path.is_dir());
        let pixels = crate::surface::render_offscreen_bgra(
            &h.dev,
            r.right as u32,
            r.bottom as u32,
            win.scale * 96.,
            |rt| {
                win.draw(h, rt, &win.view, r.bottom as f32 / win.scale)
                    .unwrap()
            },
        )
        .unwrap();
        let mut file = vec![0u8; 54];
        file[0..2].copy_from_slice(b"BM");
        for (offset, value) in [
            (2, pixels.len() as i32 + 54),
            (10, 54),
            (14, 40),
            (18, r.right),
            (22, -r.bottom),
            (26, 1 + 32 * 65536),
        ] {
            file[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        }
        file.extend_from_slice(&pixels);
        if name == "appearance" {
            use windows::Win32::Foundation::POINT;
            use windows::Win32::Graphics::Gdi::ClientToScreen;
            let mut origin = POINT::default();
            assert!(unsafe { ClientToScreen(win.hwnd, &mut origin) }.as_bool());
            let region = idock_core::layout::PixelRect::new(
                origin.x,
                origin.y,
                origin.x + r.right,
                origin.y + r.bottom,
            );
            if unsafe { GetForegroundWindow() } == win.hwnd {
                assert!(
                    idock_glass::capture::DesktopPixels::new().read(region, |argb| {
                        let mut native = file[..54].to_vec();
                        for pixel in argb {
                            native.extend_from_slice(&pixel.to_le_bytes());
                        }
                        std::fs::write(path.join("native.bmp"), native).unwrap();
                    })
                );
            }
        }
        std::fs::write(path.join(format!("{name}.bmp")), file).unwrap();
    });
}

fn advance(step: usize) {
    if step == 0 {
        HOST.with(|cell| {
            let mut b = cell.borrow_mut();
            let h = b.as_mut().unwrap();
            assert!(h.store.is_none() && h.guard.is_none());
            h.open_settings(0);
            let (hit, r) = *h
                .settings_state
                .hits
                .iter()
                .find(|(a, _)| *a == SettingsHit::Preferences)
                .unwrap();
            h.handle_settings_click(hit, r, r.left);
        });
        return;
    }
    if step >= 6 {
        use crate::panels::{BarHit, BarPage, SearchAction};
        let open = || {
            HOST.with(|c| {
                let mut b = c.borrow_mut();
                let h = b.as_mut().unwrap();
                assert!(h.preferences.is_none());
                let idx = h.monitors.iter().position(|m| !m.fullscreen).unwrap_or(0);
                h.open_bar_panel(idx, BarPage::Search, true);
            })
        };
        let edit = || HOST.with(|c| c.borrow().as_ref().unwrap().search_edit.unwrap());
        let enter = || unsafe {
            SendMessageW(edit(), WM_KEYDOWN, Some(WPARAM(13)), None);
        };
        let query = |q: &str| unsafe {
            SetWindowTextW(edit(), PCWSTR(crate::runtime::wide(q).as_ptr())).unwrap();
        };
        match step {
            6 => {
                use crate::menu_bar::MenuBarHit;
                for (hit, page) in [(MenuBarHit::Clock, BarPage::Calendar), (MenuBarHit::Tray, BarPage::Tray)] {
                    let (hwnd, point) = HOST.with(|cell| {
                        let b = cell.borrow();
                        let h = b.as_ref().unwrap();
                        let m = &h.monitors[0];
                        let scale = m.display.scale as f32;
                        let width = m.display.bounds.width() as f32 / scale;
                        let (_, r, _) = m.bar_state.layout_hits(&h.dev, width)
                            .into_iter().find(|item| item.0 == hit).unwrap();
                        let x = ((r.left + r.right) * scale * 0.5) as i32;
                        let y = ((r.top + r.bottom) * scale * 0.5) as i32;
                        (m.bar_hwnd.unwrap(), LPARAM((x | (y << 16)) as isize))
                    });
                    unsafe {
                        SendMessageW(hwnd, WM_LBUTTONDOWN, Some(WPARAM(1)), Some(point));
                        SendMessageW(hwnd, WM_LBUTTONUP, None, Some(point));
                    }
                    HOST.with(|cell| {
                        let b = cell.borrow();
                        let h = b.as_ref().unwrap();
                        assert!(h.bar_win.visible && h.bar_state.page == page);
                        assert_eq!(h.bar_win.monitor_idx, 0);
                    });
                }
                let (dock, point) = HOST.with(|cell| {
                    let b = cell.borrow();
                    let m = &b.as_ref().unwrap().monitors[0];
                    let state = &m.dock_state;
                    let (_, dot) = state.live_surface_and_dot(&state.layout());
                    let r = state.strip_to_window_rect(dot);
                    let scale = m.display.scale as f32;
                    let x = ((r.left + 4.) * scale) as i32;
                    let y = ((r.top + r.bottom) * 0.5 * scale) as i32;
                    (m.dock_hwnd, LPARAM((x | (y << 16)) as isize))
                });
                unsafe {
                    SendMessageW(dock, WM_LBUTTONDOWN, Some(WPARAM(1)), Some(point));
                    SendMessageW(dock, WM_LBUTTONUP, None, Some(point));
                }
                HOST.with(|cell| {
                    let b = cell.borrow();
                    let h = b.as_ref().unwrap();
                    assert!(h.tray_panel_open() && h.bar_source_dock_slot.is_some());
                });
                open();
            }
            7 => {
                query("idock-unmatched-87295+xyz");
                HOST.with(|c| {
                    assert!(
                        c.borrow()
                            .as_ref()
                            .unwrap()
                            .bar_state
                            .selected_result()
                            .is_none()
                    )
                });
                for (q, want) in [("（２＋３）×４", "20"), ("1 GiB to MiB", "1024 MiB")] {
                    query(q);
                    enter();
                    assert_eq!(crate::picker_edit::read(edit()).0, want);
                }
                query("任务栏");
                enter();
            }
            8 => {
                let hwnd = inspect(|_, w| {
                    assert!(matches!(ENTRIES[w.highlight.unwrap()].kind, Kind::Replace));
                    w.hwnd
                });
                unsafe {
                    SendMessageW(hwnd, WM_CLOSE, None, None);
                }
            }
            9 => open(),
            10 => {
                query("倒计时 25 分钟");
                unsafe {
                    SendMessageW(edit(), WM_IME_STARTCOMPOSITION, None, None);
                }
                HOST.with(|c| assert!(c.borrow().as_ref().unwrap().bar_state.search.composing));
                enter();
                unsafe {
                    SendMessageW(edit(), WM_IME_ENDCOMPOSITION, None, None);
                }
                HOST.with(|c| {
                    let mut b = c.borrow_mut();
                    let h = b.as_mut().unwrap();
                    assert!(matches!(
                        h.bar_state.selected_result(),
                        Some(BarHit::Command(SearchAction::Timer(1500)))
                    ));
                    h.handle_bar_click(
                        BarHit::Command(SearchAction::Timer(60)),
                        Default::default(),
                        0.,
                    );
                    assert_eq!(h.islands.timer_block(h.bar_win.monitor_idx), None);
                });
                HOST.with(|c| assert!(!c.borrow().as_ref().unwrap().bar_state.search.composing));
                enter();
                HOST.with(|c| {
                    let b = c.borrow();
                    let h = b.as_ref().unwrap();
                    let idx = h.bar_win.monitor_idx;
                    h.islands
                        .check_search_timer(idx, h.monitors[idx].fullscreen);
                });
            }
            11 => {
                HOST.with(|c| {
                    let mut b = c.borrow_mut();
                    let h = b.as_mut().unwrap();
                    let idx = h.bar_win.monitor_idx;
                    h.islands
                        .check_search_timer(idx, h.monitors[idx].fullscreen);
                    assert!(!h.islands.start_from_search(idx, 60));
                });
                unsafe {
                    PostQuitMessage(0);
                }
            }
            _ => unreachable!(),
        }
        return;
    }
    let (hwnd, edit) = inspect(|_, w| (w.hwnd, w.edit));
    unsafe {
        let _ = UpdateWindow(hwnd);
    }
    match step {
        1 => {
            capture("appearance");
            inspect(|h, win| {
                let buttons = win
                    .view
                    .elements
                    .iter()
                    .filter(|e| e.action.is_some())
                    .count();
                assert_eq!(
                    win.controls.len(),
                    buttons,
                    "missing native automation control"
                );
                for &(width, height) in &[
                    (364., 301.),
                    (520., 380.),
                    (683., 480.),
                    (760., 535.),
                    (880., 630.),
                ] {
                    let l = win.layout(h, width, height);
                    assert!(l.shown > 0);
                    for a in l.elements.iter().filter(|a| a.action.is_some()) {
                        assert!(
                            a.area.bottom <= height && a.area.right <= width,
                            "overflow at {width} {}",
                            a.label
                        );
                    }
                }
            });
            let before = inspect(|h, _| h.prefs.clone());
            click(Action::Preset(2));
            assert_eq!(
                inspect(|h, _| h.prefs.finish),
                idock_core::preferences::Finish::Black
            );
            click(Action::RestoreLook);
            assert_eq!(inspect(|h, _| h.prefs.clone()), before);
            click(Action::Preset(1));
            click(Action::Undo);
            assert_eq!(inspect(|h, _| h.prefs.clone()), before);
            HOST.with(|cell| {
                let mut b = cell.borrow_mut();
                let h = b.as_mut().unwrap();
                let mut win = h.preferences.take().unwrap();
                assert!(win.key(h, 70, true, false, false));
                h.preferences = Some(win);
            });
            unsafe {
                for ch in "任务栏".encode_utf16() {
                    SendMessageW(edit, WM_CHAR, Some(WPARAM(ch as usize)), None);
                }
            }
        }
        2 => {
            capture("taskbar-search");
            inspect(|_, w| assert!(w.results.len() >= 2));
            unsafe {
                for key in [40, 38, 13] {
                    SendMessageW(edit, WM_KEYDOWN, Some(WPARAM(key)), None);
                }
            }
        }
        3 => {
            capture("taskbar-jump");
            inspect(|_, w| {
                assert_eq!(w.page, 3);
                assert!(matches!(ENTRIES[w.highlight.unwrap()].kind, Kind::Replace));
            });
            unsafe {
                SendMessageW(hwnd, WM_SYSKEYDOWN, Some(WPARAM(37)), None);
                assert_eq!(inspect(|_, w| w.page), 0);
                SendMessageW(hwnd, WM_SYSKEYDOWN, Some(WPARAM(39)), None);
                assert_eq!(inspect(|_, w| w.page), 3);
            }
            for page in 0..PAGES.len() {
                click(Action::Page(page));
                assert_eq!(inspect(|_, w| w.page), page);
                if page == 1 {
                    let id = ENTRIES.iter().position(|e| e.name == "横向程序坞显示日期和时间").unwrap();
                    for expected in [false, true] {
                        click(Action::Invoke(id));
                        inspect(|h, _| assert_eq!(h.prefs.dock_clock, expected));
                    }
                }
                if page == 3 {
                    let id = ENTRIES.iter().position(|e| e.name == "将时间和状态图标移到左侧").unwrap();
                    click(Action::Invoke(id));
                    inspect(|h, _| assert!(h.monitors.iter().all(|m| m.bar_state.prefs.status_on_left)));
                }
                capture(&format!("section-{page}"));
            }
            click(Action::Page(0));
            unsafe {
                SetWindowPos(hwnd, None, 0, 0, 480, 490, SWP_NOMOVE | SWP_NOZORDER).unwrap();
            }
        }
        4 => {
            capture("narrow");
            click(Action::Down);
            click(Action::Menu);
            click(Action::Page(7));
            capture("resources");
        }
        5 => unsafe {
            SendMessageW(hwnd, WM_CLOSE, None, None);
        },
        _ => unreachable!(),
    }
}

pub(in crate::runtime) fn step() {
    TEST.with(|cell| {
        let mut b = cell.borrow_mut();
        let Some((phase, last)) = b.as_mut() else {
            return;
        };
        if last.elapsed().as_millis() < 300 {
            return;
        }
        let result = std::panic::catch_unwind(|| advance(*phase));
        if result.is_err() {
            unsafe {
                PostQuitMessage(1);
            }
            return;
        }
        *phase += 1;
        *last = Instant::now();
    });
}
