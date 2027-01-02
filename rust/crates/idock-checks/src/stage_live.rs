//! Explicit live diagnostic. Never activates, restores or closes source windows.
//! Only save the small composited rail if an output directory was requested.
use super::*;
use idock_win32::{running_apps::AppTracker, shell_artwork};
use windows::Win32::UI::WindowsAndMessaging::WS_EX_TOPMOST;
use windows_core::w;

pub fn run(dir: Option<&Path>) -> Result<(), Box<dyn std::error::Error>> {
    unsafe {
        use windows::Win32::UI::HiDpi::*;
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let dev = GraphicsDevice::new(false)?;
    let snap = AppTracker::default().snapshot();
    let mut cards = Vec::new();
    for app in snap.apps {
        for win in app.windows {
            let icon = shell_artwork::load_app_icon_with_aumid(
                app.exe_path.as_deref(),
                app.app_id.as_deref(),
                win.handle,
            );
            let preview = shell_artwork::capture_window_preview(win.handle, 240, 176);
            println!(
                "{} hwnd={} monitor={} minimized={} capture={}",
                app.display_name,
                win.handle,
                win.monitor,
                win.minimized,
                preview.is_some()
            );
            cards.push(GalleryCardItem {
                window: win,
                app_name: app.display_name.clone(),
                icon,
                preview,
            });
        }
    }
    if cards.is_empty() {
        return Err("No app windows".into());
    }
    let mut placeholders = 0;
    for (page, chunk) in cards.chunks(5).enumerate() {
        let mut state = WindowGalleryState::default();
        state.mode = GalleryMode::Stage;
        state.cards = chunk.to_vec();
        let (width, height) = state.compute_sheet_size(1920., 1040.);
        let (x, y) = (220, 96);
        let ex = WS_EX_TOOLWINDOW
            | WS_EX_NOACTIVATE
            | WS_EX_TOPMOST
            | if dev.hardware {
                WS_EX_NOREDIRECTIONBITMAP
            } else {
                WS_EX_LAYERED
            };
        let hwnd = unsafe {
            CreateWindowExW(
                ex,
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                x,
                y,
                width as i32,
                height as i32,
                None,
                None,
                None,
                None,
            )?
        };
        let raw = hwnd.0 as isize;
        let mut surf = TransparentSurface::new(raw, 96.);
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        let mut back = idock_ui::stage::StageBackdrop::create(false).unwrap();
        back.bind(&mut state);
        back.place(
            hwnd,
            PixelRect::new(x, y, x + width as i32, y + height as i32),
        );
        state.hovered = state
            .cards
            .iter()
            .rposition(|c| c.window.minimized)
            .or(Some(0))
            .map(GalleryHit::Card);
        for _ in 0..30 {
            if !state.step_stage_focus(0.016, false) {
                break;
            }
        }
        surf.paint(&dev, width as u32, height as u32, |rt| {
            state
                .render(
                    &dev,
                    rt,
                    width,
                    height,
                    1920.,
                    1040.,
                    &DesktopPreferences::default(),
                    true,
                    false,
                    None,
                    None,
                )
                .unwrap();
        })?;
        back.update(
            &state,
            1.,
            idock_ui::motion_fx::MotionPose::IDENTITY,
            (width, height),
        );
        for (card, live) in state.cards.iter().zip(&state.stage_live) {
            let source = if live.is_some() {
                "DWM"
            } else if card.preview.is_some() {
                "bitmap"
            } else {
                placeholders += 1;
                "placeholder"
            };
            println!("hwnd={} source={}", card.window.handle, source);
        }
        std::thread::sleep(std::time::Duration::from_millis(280));
        if let Some(dir) = dir {
            let mut data = Vec::new();
            idock_glass::capture::DesktopPixels::new().read(
                PixelRect::new(x, y, x + width as i32, y + height as i32),
                |pixels| {
                    for px in pixels {
                        data.extend_from_slice(&(px | 0xff000000).to_le_bytes());
                    }
                },
            );
            bgra_to_rgba_png(
                &dir.join(format!("stage-live-{page}.png")),
                width as u32,
                height as u32,
                &data,
            )?;
        }
        drop(back);
        if idock_win32::thumbnail::live_thumbnail_count() != 0 {
            return Err("Stage thumbnail leak".into());
        }
        drop(surf);
        unsafe {
            DestroyWindow(hwnd)?;
        }
    }
    println!("windows={} placeholders={placeholders}", cards.len());
    if placeholders > 0 {
        return Err("Missing window previews".into());
    }
    Ok(())
}
