mod background_jobs;
mod display_activity;
mod stages;
mod pin_undo;
pub(crate) mod preferences;
#[cfg(test)]
pub(crate) mod resource_lab;
use idock_core::controls::{
    AppCycle, DockItemKind, LaunchThrottle, WindowHistory, WindowId, classify_drop_paths,
};
use idock_core::layout::{
    Activity, DockEdge, EdgeIntent, GalleryMode, PixelRect, covers_display, hide_menu,
};
use idock_core::motion::lens_overflow;
use idock_core::preferences::{DesktopPreferences, Finish, PreferencesStore, SavedPin};
use idock_glass::contrast::panel_uses_dark_ink;
use idock_glass::lens::{GlassInsets, GlassRegion};
use idock_glass::live_glass::{GlassJob, LiveGlassWorker, SurfaceId};
use idock_win32::app_menus::{self, AppMenuItem};
use idock_win32::audio::{self, SoundState};
use idock_win32::clock;
use idock_win32::displays::{self, Display};
use idock_win32::events::DesktopEvents;
use idock_win32::guard::TaskbarGuard;
use idock_win32::input_hooks::{
    InputHookEvent, InputHookService, SWITCH_APPS, SWITCH_OVERVIEW, SWITCH_START, SWITCH_VIEWING,
};
use idock_win32::login_startup::LoginStartup;
use idock_win32::programs::{self, CatalogEntry};
use idock_win32::running_apps::{
    AppTracker, CloseOutcome, RunningApp, RunningSnapshot, close_window_blocking, minimize_window,
};
use idock_win32::session::{self, SessionAction};
use idock_win32::shell_artwork::{self, IconBitmap};
use idock_win32::shell_commands::{self, LaunchTarget};
use idock_win32::shell_hook::ShellHook;
use idock_win32::taskbar::{ExplorerTrays, TrayWindows, wide};
use idock_win32::thumbnail::WindowThumbnail;
use idock_win32::tray::{self, AppTrayIcon, TrayService};
use idock_win32::tray_ui::TrayMenuTracker;
use idock_win32::updater;
use idock_win32::windows_api::{self, WindowRef};
use idock_win32::windows_pins::{self, WindowsPin};
use idock_win32::wlan::{NetworkAccess, WirelessNetwork};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, GetLastError, HANDLE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::{AttachThreadInput, CreateMutexW, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
    RegisterHotKey, ReleaseCapture, SetCapture, SetFocus, TME_LEAVE, TRACKMOUSEEVENT,
    TrackMouseEvent, UnregisterHotKey, VK_CONTROL, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_NEXT, VK_PRIOR,
    VK_RETURN, VK_RIGHT, VK_TAB, VK_UP,
};
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos,
    GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, HTCLIENT, HTTRANSPARENT,
    IDC_ARROW, IDC_SIZENS, IDC_SIZEWE, KillTimer, LoadCursorW, MSG, MWMO_INPUTAVAILABLE,
    MsgWaitForMultipleObjectsEx, PM_REMOVE, PeekMessageW, PostMessageW, PostQuitMessage,
    QS_ALLINPUT, RegisterClassW, SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE, SetCursor,
    SetForegroundWindow, SetTimer, ShowWindow, TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE,
    WM_ACTIVATE, WM_APP, WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE, WM_DISPLAYCHANGE, WM_DPICHANGED,
    WM_DROPFILES, WM_GETOBJECT, WM_HOTKEY, WM_IME_COMPOSITION, WM_IME_ENDCOMPOSITION,
    WM_IME_STARTCOMPOSITION, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCHITTEST, WM_QUIT, WM_RBUTTONUP,
    WM_SETCURSOR, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows_core::PCWSTR;

use crate::context_menu::{ContextAction, ContextMenuItem, ContextMenuState};
use crate::device::GraphicsDevice;
use crate::dock_window::{DockHit, DockIconItem, DockStripState};
use crate::flight::FlightOverlay;
use crate::gallery::{GalleryCardItem, GalleryHit, SwitchAppGroup, WindowGalleryState};
use crate::menu_bar::{MENU_BAR_HEIGHT_DIP, MenuBarHit, MenuBarState};
use crate::motion_fx::{TransitionAnim, paint_with_motion};
use crate::panels::{
    BarHit, BarPage, BarPanelState, DesktopPickerState, PickerHit, SettingsHit, SettingsPanelState,
};
use crate::surface::TransparentSurface;
use crate::uia;

const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_APP_GLASS_READY: u32 = WM_APP + 1;
const WM_APP_BG_DONE: u32 = WM_APP + 2;
const WM_APP_EVENT_SCAN: u32 = WM_APP + 3;
const WM_APP_EVENT_COVERAGE: u32 = WM_APP + 4;
const WM_APP_EVENT_SHOWN: u32 = WM_APP + 5;
const WM_APP_EVENT_MOTION: u32 = WM_APP + 6;
const WM_APP_TRAY_CHANGED: u32 = WM_APP + 7;
const WM_APP_HOOK_EVENT: u32 = WM_APP + 8;
const RESCUE_HOTKEY_ID: i32 = 0x1D0C;
const TIMER_GLASS: usize = 2;
const TIMER_TICK: usize = 3;
const TIMER_POINTER: usize = 4;
const TIMER_PROBE_EXIT: usize = 5;
const TIMER_EVENT_SCAN: usize = 6;
const TIMER_COVERAGE: usize = 7;
const TIMER_PREVIEW: usize = 8;
const TIMER_SWITCH_HOLD: usize = 9;
const TIMER_TRAY_SKIN: usize = 10;
const TIMER_PREVIEW_WATCH: usize = 11;
const TIMER_RECLAIM: usize = 12;

enum IconReq {
    ShellPath { key: String, path: String },
    App { key: String, exe_path: Option<String>, app_id: Option<String>, hwnd: isize },
}

fn overview_heading(count: usize) -> String {
    format!("窗口总览    ·    显示器 1    ·    {} 个窗口", count)
}

// Fullscreen suppression applies to edge UI, not explicit keyboard shortcuts.
fn switch_bindings(prefs: &DesktopPreferences) -> u8 {
    let mut mask = 0;
    if prefs.app_switcher {
        mask |= SWITCH_APPS;
    }
    if prefs.window_overview {
        mask |= SWITCH_OVERVIEW;
    }
    mask
}

// A timeout or a rejected request is never consent to restore the target.
fn close_in_background(win: WindowRef) -> thread::JoinHandle<CloseOutcome> {
    thread::spawn(move || close_window_blocking(&win))
}

#[test]
#[ignore = "creates an isolated minimized native window"]
fn regression_close_never_switches_to_a_game() {
    use windows::Win32::UI::WindowsAndMessaging::{IsIconic, WS_DISABLED, WS_MINIMIZE};
    use windows_core::w;
    unsafe {
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("STATIC"), w!("close regression"),
            WS_POPUP | WS_DISABLED | WS_MINIMIZE, -2000, -2000, 120, 80,
            None, None, None, None,
        ).unwrap();
        let win = windows_api::window_identity(hwnd.0 as isize).unwrap();
        assert!(IsIconic(hwnd).as_bool());
        let worker = close_in_background(win);
        let mut msg = MSG::default();
        while !worker.is_finished() {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
            thread::sleep(std::time::Duration::from_millis(5));
        }
        let outcome = worker.join().unwrap();
        let minimized = IsIconic(hwnd).as_bool();
        let _ = DestroyWindow(hwnd);
        assert_eq!(outcome, CloseOutcome::NeedsAttention);
        assert!(minimized, "close restored a minimized window");
    }
}

#[test]
fn regression_switch_shortcuts_follow_their_own_settings() {
    for (app_switcher, window_overview, expected) in [
        (true, true, SWITCH_APPS | SWITCH_OVERVIEW),
        (false, true, SWITCH_OVERVIEW),
        (true, false, SWITCH_APPS),
        (false, false, 0),
    ] {
        let prefs = DesktopPreferences {
            app_switcher, window_overview, allow_in_fullscreen: false,
            ..Default::default()
        };
        assert_eq!(switch_bindings(&prefs), expected);
        assert_eq!(switch_bindings(&DesktopPreferences {
            allow_in_fullscreen: true, ..prefs
        }), expected);
    }
}

// Remember the fullscreen source for preview capture and monitor placement.
#[derive(Default)]
struct FullscreenReturn {
    source: isize,
    destination: isize,
}

impl FullscreenReturn {
    fn observe(&mut self, active: isize, fullscreen: bool, source_valid: bool) {
        if fullscreen {
            self.source = active;
            self.destination = 0;
        } else if self.source == 0 || !source_valid
            || (self.destination != 0 && active != 0 && self.destination != active)
        {
            *self = Self::default();
        } else if active != 0 && active != self.source {
            self.destination = active;
        }
    }
}

#[test]
fn fullscreen_round_trip_tracks_source_only_until_another_app() {
    let mut state = FullscreenReturn::default();
    state.observe(1, true, false);
    state.observe(0, false, true);
    state.observe(2, false, true);
    state.observe(2, false, true);
    assert_eq!(state.source, 1);
    state.observe(3, false, true);
    assert_eq!(state.source, 0);
    state.observe(1, true, false);
    state.observe(2, false, false);
    assert_eq!(state.source, 0);
}

// HWNDs are recycled. Keep asynchronous captures tied to the source process lifetime.
type StageKey = (isize, u32, i64);

fn stage_key(w: &WindowRef) -> StageKey {
    (w.handle, w.pid, w.born)
}

enum BgCmd {
    InitDesktop,
    ScanApps,
    LoadIcons(Vec<IconReq>),
    CaptureStagePreviews(Vec<StageKey>),
    LoadCatalogIcons(std::sync::Weak<()>, Vec<String>),
    ScanStartCatalog(std::sync::Weak<()>),
    ScanSearch(std::sync::Weak<()>),
    ScanPickerCatalog(std::sync::Weak<()>),
    ScanWifi(bool),
    ScanTray,
    ReadAudio,
    Shutdown,
}

enum BgEvent {
    InitDone {
        pins: Vec<WindowsPin>,
        sound: Option<SoundState>,
        snapshot: RunningSnapshot,
    },
    AppsScanned(RunningSnapshot),
    IconsLoaded(Vec<(String, Option<IconBitmap>)>),
    StagePreviewsCaptured(Vec<(StageKey, Option<IconBitmap>)>),
    CatalogIconsLoaded(std::sync::Weak<()>, Vec<(String, Option<IconBitmap>)>),
    StartCatalogScanned(std::sync::Weak<()>, Vec<CatalogEntry>),
    SearchScanned(std::sync::Weak<()>, Vec<CatalogEntry>),
    PickerDesktopScanned(std::sync::Weak<()>, Vec<CatalogEntry>),
    PickerAppsScanned(std::sync::Weak<()>, Vec<CatalogEntry>),
    WifiScanned(Vec<WirelessNetwork>),
    TrayScanned { items: Vec<tray::TrayItem>, needs_overflow: bool },
    AudioRead(Option<SoundState>),
}

/// Single reusable background I/O worker thread so Shell/COM/audio/window enumeration
/// never stalls startup or the UI message loop and never churns transient threads.
struct BgWorker {
    jobs: std::sync::Arc<background_jobs::Jobs>,
    rx: mpsc::Receiver<BgEvent>,
    handle: Option<JoinHandle<()>>,
    scan_in_flight: bool,
    tray_scan_in_flight: bool,
}

impl BgWorker {
    fn start(notify_hwnd: isize) -> Self {
        let jobs = std::sync::Arc::new(background_jobs::Jobs::default());
        let queue = jobs.clone();
        let (ev_tx, ev_rx) = mpsc::channel::<BgEvent>();
        let handle = thread::Builder::new()
            .name("iDock background".into())
            .spawn(move || {
                let mut tracker = AppTracker::default();
                let post = || unsafe {
                    let _ = PostMessageW(
                        Some(HWND(notify_hwnd as *mut c_void)),
                        WM_APP_BG_DONE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                };
                loop {
                    match queue.recv() {
                        BgCmd::Shutdown => break,
                        BgCmd::InitDesktop => {
                            let snapshot = tracker.snapshot();
                            let pins = windows_pins::read_windows_pins();
                            let sound = audio::access_sound(None, None);
                            let _ = ev_tx.send(BgEvent::InitDone {
                                pins,
                                sound,
                                snapshot,
                            });
                            post();
                        }
                        BgCmd::ScanApps => {
                            let snapshot = tracker.snapshot();
                            let _ = ev_tx.send(BgEvent::AppsScanned(snapshot));
                            post();
                        }
                        BgCmd::LoadIcons(reqs) => {
                            let mut out = Vec::with_capacity(reqs.len());
                            for req in reqs {
                                match req {
                                    IconReq::ShellPath { key, path } => {
                                        let ic = shell_artwork::load_shell_icon(&path, 64, 48);
                                        out.push((key, ic));
                                    }
                                    IconReq::App { key, exe_path, app_id, hwnd } => {
                                        let ic = shell_artwork::load_app_icon_with_aumid(
                                            exe_path.as_deref(),
                                            app_id.as_deref(),
                                            hwnd,
                                        );
                                        out.push((key, ic));
                                    }
                                }
                            }
                            let _ = ev_tx.send(BgEvent::IconsLoaded(out));
                            post();
                        }
                        BgCmd::CaptureStagePreviews(hwnds) => {
                            let mut out = Vec::with_capacity(hwnds.len());
                            for h in hwnds {
                                let bmp = shell_artwork::capture_window_preview(h.0, 240, 176);
                                out.push((h, bmp));
                            }
                            let _ = ev_tx.send(BgEvent::StagePreviewsCaptured(out));
                            post();
                        }
                        BgCmd::LoadCatalogIcons(epoch, paths) => {
                            let mut out = Vec::with_capacity(paths.len());
                            for path in paths {
                                if epoch.strong_count() == 0 { break; }
                                let ic = shell_artwork::load_shell_icon(&path, 64, 48);
                                out.push((path, ic));
                            }
                            let _ = ev_tx.send(BgEvent::CatalogIconsLoaded(epoch, out));
                            post();
                        }
                        BgCmd::ScanSearch(epoch) => {
                            if epoch.strong_count() == 0 { continue; }
                            let _ = ev_tx.send(BgEvent::SearchScanned(epoch, programs::search_catalog()));
                            post();
                        }
                        BgCmd::ScanStartCatalog(epoch) => {
                            if epoch.strong_count() == 0 { continue; }
                            let list = programs::scan_installed_programs();
                            let _ = ev_tx.send(BgEvent::StartCatalogScanned(epoch, list));
                            post();
                        }
                        BgCmd::ScanPickerCatalog(epoch) => {
                            if epoch.strong_count() == 0 { continue; }
                            let desktop = programs::scan_desktop_items();
                            let _ = ev_tx.send(BgEvent::PickerDesktopScanned(epoch.clone(), desktop));
                            post();
                            if epoch.strong_count() == 0 { continue; }
                            let apps = programs::scan_installed_programs();
                            let _ = ev_tx.send(BgEvent::PickerAppsScanned(epoch, apps));
                            post();
                        }
                        BgCmd::ScanWifi(rescan) => {
                            let nets = NetworkAccess::open()
                                .map(|net| net.list(rescan))
                                .unwrap_or_default();
                            let _ = ev_tx.send(BgEvent::WifiScanned(nets));
                            post();
                        }
                        BgCmd::ScanTray => {
                            let items = tray::read_explorer_tray_items();
                            let needs_overflow = tray::needs_explorer_overflow();
                            let _ = ev_tx.send(BgEvent::TrayScanned { items, needs_overflow });
                            post();
                        }
                        BgCmd::ReadAudio => {
                            let sound = audio::access_sound(None, None);
                            let _ = ev_tx.send(BgEvent::AudioRead(sound));
                            post();
                        }
                    }
                }
            })
            .expect("spawn background worker");
        Self {
            jobs,
            rx: ev_rx,
            handle: Some(handle),
            scan_in_flight: false,
            tray_scan_in_flight: false,
        }
    }

    fn send(&self, cmd: BgCmd) {
        self.jobs.send(cmd);
    }

    fn request_tray_scan(&mut self) {
        if !self.tray_scan_in_flight {
            self.tray_scan_in_flight = true;
            self.send(BgCmd::ScanTray);
        }
    }

    fn request_scan(&mut self) {
        if !self.scan_in_flight {
            self.scan_in_flight = true;
            self.send(BgCmd::ScanApps);
        }
    }
}

impl Drop for BgWorker {
    fn drop(&mut self) {
        self.jobs.send(BgCmd::Shutdown);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

#[derive(Debug, Clone)]
pub struct RunOptions {
    pub preview: bool,
    pub probe: bool,
    pub sample: Option<String>,
    pub replace: bool,
    pub timing: bool,
    pub reduce_motion: bool,
    pub low_memory: bool,
    pub all_monitors: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WindowRole {
    Dock(usize),
    MenuBar(usize),
    Settings,
    BarPanel,
    Picker,
    Gallery,
    Stage(usize),
    ContextMenu,
}

#[derive(Debug, Clone, Copy)]
struct PopupAnchor {
    origin_edge: DockEdge,
    anchor_rect: PixelRect,
    strip_rect: PixelRect,
}

struct CachedFrame {
    generation: u64,
    width: u32,
    height: u32,
    luminance: f64,
    pixels: std::sync::Arc<idock_glass::buffers::FramePixels>,
}

struct MonitorHost {
    display: Display,
    dock_hwnd: HWND,
    dock_surface: TransparentSurface,
    dock_state: DockStripState,
    dock_exposed: bool,
    dock_leave_after: i64,
    dock_anim: TransitionAnim,
    wait_for_edge_exit: bool,
    covered: bool,
    maximized: bool,
    fullscreen: bool,
    edge_intent: EdgeIntent,
    bar_hwnd: Option<HWND>,
    bar_surface: Option<TransparentSurface>,
    bar_state: MenuBarState,
    bar_visible: bool,
    menu_exposed: bool,
    menu_leave_after: i64,
    menu_intent: EdgeIntent,
    bar_anim: TransitionAnim,
    bar_closing: bool,
}

fn inside_panel(x: f32, y: f32, [l,t,r,b]: [f32;4], radius: f32) -> bool {
    if x < l || x >= r || y < t || y >= b { return false; }
    let radius = radius.min((r-l)*0.5).min((b-t)*0.5);
    let dx = ((x-l).min(r-x)-radius).min(0.);
    let dy = ((y-t).min(b-y)-radius).min(0.);
    dx*dx+dy*dy <= radius*radius
}

struct PopupWindow {
    hwnd: HWND,
    surface: TransparentSurface,
    visible: bool,
    closing: bool,
    monitor_idx: usize,
    anim: TransitionAnim,
    anchor: Option<PopupAnchor>,
}

impl PopupWindow {
    fn hide_and_release(&mut self) {
        self.closing = false;
        self.anim.active = false;
        if self.visible {
            self.visible = false;
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
        // Key low-memory invariant: release DXGI SwapChain & D2D target immediately on hide!
        self.surface.release_graphics();
    }
}

fn picker_glass_rect(bounds: PixelRect, s: f64) -> PixelRect {
    let wd = bounds.width() as f64 / s;
    let hd = bounds.height() as f64 / s;
    let pw = (wd - 48.0).clamp(360.0, 900.0);
    let ph = (hd - 48.0).clamp(320.0, 640.0);
    let left = bounds.left + ((wd - pw) * 0.5 * s).round() as i32;
    let top = bounds.top + ((hd - ph) * 0.5 * s).round() as i32;
    PixelRect::new(left, top, left + (pw * s).round() as i32, top + (ph * s).round() as i32)
}

struct DockPressState {
    mon_idx: usize,
    slot_idx: usize,
    hit: DockHit,
    down_x: i32,
    down_y: i32,
    dragging: bool,
}

pub(crate) mod island;
struct HostState {
    preferences: Option<preferences::Window>,
    pin_undo: pin_undo::PinUndo,
    opts: RunOptions,
    islands: island::Islands,
    dev: GraphicsDevice,
    store: Option<PreferencesStore>,
    prefs: DesktopPreferences,
    monitors: Vec<MonitorHost>,
    hwnd_roles: HashMap<isize, WindowRole>,
    activity: display_activity::Activity,
    glass_worker: LiveGlassWorker,
    glass_frames: HashMap<SurfaceId, CachedFrame>,
    glass_gen: u64,
    retired_in_flight: HashSet<SurfaceId>,
    first_glass_logged: bool,
    startup_reclaimed: bool,
    bg_worker: BgWorker,
    desktop_events: Option<DesktopEvents>,
    icon_cache: HashMap<String, Option<IconBitmap>>,
    icon_pending: HashSet<String>,
    icon_retry_at: HashMap<String, i64>,
    stage_preview_cache: HashMap<StageKey, IconBitmap>,
    stage_preview_pending: HashSet<StageKey>,
    stage_retry_at: HashMap<StageKey, i64>,
    last_active_app_id: Option<String>,
    cached_programs: Vec<CatalogEntry>,
    cached_desktop: Vec<CatalogEntry>,
    picker_icons: HashMap<String, Option<IconBitmap>>,
    catalog_busy: bool,
    catalog_epoch: std::sync::Arc<()>,
    last_dock_signature: u64,
    last_bar_signature: u64,
    last_cursor: (i32, i32),
    pointer_timer_active: bool,
    scan_debounce_armed: bool,
    coverage_debounce_armed: bool,
    next_scan_ms: i64,
    anim_running: bool,
    last_anim: Instant,
    running_apps: Vec<RunningApp>,
    imported_pins: Vec<WindowsPin>,
    settings_win: PopupWindow,
    settings_state: SettingsPanelState,
    bar_win: PopupWindow,
    bar_state: BarPanelState,
    bar_source_menu_hit: Option<(usize, MenuBarHit)>,
    bar_source_dock_slot: Option<(usize, DockHit)>,
    picker_win: PopupWindow,
    picker_edit: Option<HWND>,
    search_edit: Option<HWND>,
    picker_state: DesktopPickerState,
    gallery_win: PopupWindow,
    gallery_state: WindowGalleryState,
    context_win: PopupWindow,
    context_state: ContextMenuState,
    context_source_menu_hit: Option<(usize, MenuBarHit)>,
    flight: Option<FlightOverlay>,
    thumbnails: Vec<WindowThumbnail>,
    window_history: WindowHistory,
    app_cycle: AppCycle,
    launch_throttle: LaunchThrottle,
    active_app_menus: Vec<AppMenuItem>,
    active_menu_window: Option<WindowRef>,
    preview_hover: Option<(usize, usize, String)>, // (mon_idx, slot_idx, item_id)
    preview_active_id: Option<String>,
    preview_icon_rect: Option<PixelRect>,
    preview_leave_at: Option<i64>,
    switch_pending_groups: Vec<SwitchAppGroup>,
    fullscreen_return: FullscreenReturn,
    switch_active: bool,
    rails: Vec<stages::Rail>,
    tray_tracker: TrayMenuTracker,
    dock_press: Option<DockPressState>,
    pressed_from_hwnd: Option<isize>,
    recent_apps: Vec<RunningApp>,
    guard: Option<TaskbarGuard>,
    tray_service: Option<TrayService>,
    app_tray: Option<AppTrayIcon>,
    input_hooks: Option<InputHookService>,
    shell_hook: Option<ShellHook>,
    login_startup: Option<LoginStartup>,
    grip_drag: Option<(usize, i32, i32, f64)>,
    slider_drag: Option<SettingsHit>,
    vol_slider_drag: bool,
    panel_buttons_down: bool,
    main_hwnd: HWND,
    last_glass_interval: u64,
    taskbar_created_msg: u32,
}

thread_local! {
    static HOST: RefCell<Option<HostState>> = const { RefCell::new(None) };
}

/// Reliably grants foreground + Win32 keyboard/IME focus to an activatable popup launched from
/// our `WS_EX_NOACTIVATE` Dock or MenuBar (`AttachThreadInput` around `SetForegroundWindow` + `SetFocus`).
fn activate_popup_for_input(hwnd: HWND) {
    #[cfg(test)]
    if resource_lab::passive() { return; }
    unsafe {
        let fg = GetForegroundWindow();
        let cur_tid = GetCurrentThreadId();
        let fg_tid = if !fg.is_invalid() {
            GetWindowThreadProcessId(fg, None)
        } else {
            0
        };
        let attached = fg_tid != 0
            && fg_tid != cur_tid
            && AttachThreadInput(cur_tid, fg_tid, true).as_bool();
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(Some(hwnd));
        if attached {
            let _ = AttachThreadInput(cur_tid, fg_tid, false);
        }
    }
}

fn show_panel(hwnd: HWND, focus_edit: bool) {
    #[cfg(test)]
    if resource_lab::passive() {
        unsafe { let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE); }
        return;
    }
    unsafe { let _ = ShowWindow(hwnd, SW_SHOW); }
    if focus_edit {
        activate_popup_for_input(hwnd);
    } else {
        unsafe { let _ = SetForegroundWindow(hwnd); }
    }
}

fn create_transparent_hwnd(
    class_name: &str,
    title: &str,
    hardware: bool,
    activatable: bool,
) -> Option<HWND> {
    let hinst = unsafe { GetModuleHandleW(None).unwrap_or_default() };
    let cls_w = wide(class_name);
    let title_w = wide(title);
    let wc = WNDCLASSW {
        style: windows::Win32::UI::WindowsAndMessaging::CS_DBLCLKS,
        lpfnWndProc: Some(host_wndproc),
        hInstance: hinst.into(),
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW).unwrap_or_default() },
        lpszClassName: PCWSTR(cls_w.as_ptr()),
        ..Default::default()
    };
    unsafe {
        let _ = RegisterClassW(&wc);
    }
    let mut ex = WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0;
    #[cfg(test)]
    if resource_lab::passive() {
        ex |= WS_EX_NOACTIVATE.0 | windows::Win32::UI::WindowsAndMessaging::WS_EX_TRANSPARENT.0;
    }
    if !activatable {
        ex |= WS_EX_NOACTIVATE.0;
    }
    if hardware {
        ex |= WS_EX_NOREDIRECTIONBITMAP.0;
    } else {
        ex |= WS_EX_LAYERED.0;
    }
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(ex),
            PCWSTR(cls_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            WINDOW_STYLE(WS_POPUP.0),
            0,
            0,
            1,
            1,
            None,
            None,
            Some(hinst.into()),
            None,
        )
        .ok()?
    };
    Some(hwnd)
}

fn run_sample_window(tag: &str) -> i32 {
    let hinst = unsafe { GetModuleHandleW(None).unwrap_or_default() };
    let cls = wide("iDockSampleWnd");
    let title = wide(&format!("iDock {tag}"));
    unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        if msg == WM_TIMER || msg == WM_CLOSE {
            unsafe {
                let _ = DestroyWindow(hwnd);
                PostQuitMessage(0);
            }
            return LRESULT(0);
        }
        unsafe { DefWindowProcW(hwnd, msg, w, l) }
    }
    let wc = WNDCLASSW {
        lpfnWndProc: Some(proc),
        hInstance: hinst.into(),
        lpszClassName: PCWSTR(cls.as_ptr()),
        ..Default::default()
    };
    unsafe {
        let _ = RegisterClassW(&wc);
        let Ok(hwnd) = CreateWindowExW(
            WINDOW_EX_STYLE(WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0),
            PCWSTR(cls.as_ptr()),
            PCWSTR(title.as_ptr()),
            WINDOW_STYLE(windows::Win32::UI::WindowsAndMessaging::WS_OVERLAPPEDWINDOW.0),
            120,
            120,
            260,
            100,
            None,
            None,
            Some(hinst.into()),
            None,
        ) else {
            return 1;
        };
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let _ = SetTimer(Some(hwnd), 1, 30_000, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    0
}

fn load_preferences(
    mut store: Option<PreferencesStore>,
    volatile: bool,
) -> (DesktopPreferences, Option<PreferencesStore>) {
    let prefs = store.as_mut().map(PreferencesStore::load).unwrap_or_default();
    (prefs, if volatile { None } else { store })
}

#[test]
fn volatile_preferences_discards_writer_after_loading() {
    let path = std::env::temp_dir().join(format!("idock-volatile-{}.json", std::process::id()));
    let fixture = DesktopPreferences { low_memory: true, ..Default::default() };
    assert!(!path.exists());
    assert!(PreferencesStore::new(&path).save(&fixture));
    let (prefs, writer) = load_preferences(Some(PreferencesStore::new(&path)), true);
    let (_, regular) = load_preferences(Some(PreferencesStore::new(&path)), false);
    std::fs::remove_file(path).unwrap();
    assert!(prefs.low_memory);
    assert!(writer.is_none());
    assert!(regular.is_some());
}

pub fn run_app(opts: RunOptions) -> i32 {
    if opts.timing {
        clock::enable_timing();
    }
    if let Some(ref sample_arg) = opts.sample {
        let code = run_sample_window(sample_arg);
        clock::close_timing();
        return code;
    }

    // Single-instance mutex in non-preview, non-probe mode
    let mut instance_mutex = HANDLE::default();
    if !opts.preview && !opts.probe {
        let name = wide(r"Local\iDock.Desktop.v1");
        unsafe {
            if let Ok(m) = CreateMutexW(None, true, PCWSTR(name.as_ptr())) {
                if GetLastError().0 == 183 {
                    // ERROR_ALREADY_EXISTS
                    let _ = CloseHandle(m);
                    clock::close_timing();
                    return 0;
                }
                instance_mutex = m;
            }
        }
        // Wait up to 10s for Explorer primary taskbar on login startup
        let deadline = Instant::now() + Duration::from_secs(10);
        let trays = ExplorerTrays;
        while Instant::now() < deadline && !trays.visible().iter().any(|t| t.primary) {
            thread::sleep(Duration::from_millis(200));
        }
    }

    let store = if opts.preview || opts.probe {
        None
    } else {
        Some(PreferencesStore::user())
    };
    // Never redirect LOCALAPPDATA: apps launched from the Dock inherit it.
    let (prefs, store) = load_preferences(
        store,
        std::env::args_os().any(|arg| arg == "--volatile-preferences"),
    );
    #[cfg(test)]
    let prefs = resource_lab::configure(prefs);
    let low_memory = opts.low_memory || prefs.low_memory;
    clock::mark("software-composition", i64::from(low_memory));

    let Ok(dev) = GraphicsDevice::new(low_memory) else {
        if !instance_mutex.is_invalid() {
            unsafe { let _ = CloseHandle(instance_mutex); }
        }
        clock::close_timing();
        return 1;
    };

    let all_displays = Display::all();
    if all_displays.is_empty() {
        if !instance_mutex.is_invalid() {
            unsafe { let _ = CloseHandle(instance_mutex); }
        }
        clock::close_timing();
        return 0;
    }
    // Match C# DesktopHost: `--preview`/`--probe` attaches to primary display unless `--all-monitors`
    // is passed; full replacement mode attaches to all connected displays.
    let displays = if (opts.preview || opts.probe) && !opts.all_monitors {
        vec![all_displays[0].clone()]
    } else {
        all_displays
    };

    let mut monitors = Vec::new();
    let mut hwnd_roles = HashMap::new();
    let system_light = read_system_light_theme();

    for (idx, disp) in displays.iter().enumerate() {
        let Some(dock_hwnd) = create_transparent_hwnd("iDockDockWnd", "iDock", dev.hardware, false) else {
            continue;
        };
        let dpi = (disp.scale * 96.0) as f32;
        let dock_surface = TransparentSurface::new(dock_hwnd.0 as isize, dpi);
        let mut dock_state = DockStripState::new(prefs.clone());
        dock_state.system_light = system_light;
        dock_state.max_strip_length = if prefs.edge.is_side() {
            disp.work.height() as f64 / disp.scale
        } else {
            disp.work.width() as f64 / disp.scale
        };
        let rect = dock_state.window_pixel_rect(disp.work, disp.bounds, disp.scale);
        displays::move_window(
            dock_hwnd.0 as isize,
            rect.left,
            rect.top,
            Some(rect.width()),
            Some(rect.height()),
        );
        let _ = idock_glass::capture::exclude_window_from_capture(dock_hwnd.0 as isize);
        unsafe { DragAcceptFiles(dock_hwnd, true); }
        hwnd_roles.insert(dock_hwnd.0 as isize, WindowRole::Dock(idx));

        let (bar_hwnd, bar_surface) = if !opts.probe {
            if let Some(bh) = create_transparent_hwnd("iDockMenuBarWnd", "iDock 菜单栏", dev.hardware, false) {
                let bh_raw = bh.0 as isize;
                displays::move_window(
                    bh_raw,
                    disp.bounds.left,
                    disp.bounds.top,
                    Some(disp.bounds.width()),
                    Some(disp.menu_height()),
                );
                let _ = idock_glass::capture::exclude_window_from_capture(bh_raw);
                hwnd_roles.insert(bh_raw, WindowRole::MenuBar(idx));
                (Some(bh), Some(TransparentSurface::new(bh_raw, dpi)))
            } else {
                (None, None)
            }
        } else {
            (None, None)
        };

        let mut bar_state = MenuBarState::default();
        bar_state.prefs = prefs.clone();
        bar_state.system_light = system_light;

        monitors.push(MonitorHost {
            display: disp.clone(),
            dock_hwnd,
            dock_surface,
            dock_state,
            dock_exposed: true,
            dock_leave_after: 0,
            dock_anim: TransitionAnim::default(),
            wait_for_edge_exit: false,
            covered: false,
            maximized: false,
            fullscreen: false,
            edge_intent: EdgeIntent::default(),
            bar_hwnd,
            bar_surface,
            bar_state,
            bar_visible: prefs.top_bar && !opts.probe,
            menu_exposed: false,
            menu_leave_after: 0,
            menu_intent: EdgeIntent::default(),
            bar_anim: TransitionAnim::default(),
            bar_closing: false,
        });
    }

    if monitors.is_empty() {
        if !instance_mutex.is_invalid() {
            unsafe { let _ = CloseHandle(instance_mutex); }
        }
        clock::close_timing();
        return 1;
    }

    let main_hwnd = monitors[0].dock_hwnd;
    let main_dpi = (monitors[0].display.scale * 96.0) as f32;

    let make_popup = |cls: &str, title: &str, role: WindowRole, roles: &mut HashMap<isize, WindowRole>| -> PopupWindow {
        let hwnd = create_transparent_hwnd(cls, title, dev.hardware, true).unwrap_or(main_hwnd);
        let raw = hwnd.0 as isize;
        let _ = idock_glass::capture::exclude_window_from_capture(raw);
        roles.insert(raw, role);
        PopupWindow {
            hwnd,
            surface: TransparentSurface::new(raw, main_dpi),
            visible: false,
            closing: false,
            monitor_idx: 0,
            anim: TransitionAnim::default(),
            anchor: None,
        }
    };

    let settings_win = make_popup("iDockSettingsWnd", "iDock 设置", WindowRole::Settings, &mut hwnd_roles);
    let bar_win = make_popup("iDockBarPanelWnd", "控制中心", WindowRole::BarPanel, &mut hwnd_roles);
    let picker_win = make_popup("iDockPickerWnd", "桌面菜单", WindowRole::Picker, &mut hwnd_roles);
    let gallery_win = make_popup("iDockGalleryWnd", "窗口总览", WindowRole::Gallery, &mut hwnd_roles);
    let context_win = make_popup("iDockContextWnd", "快捷菜单", WindowRole::ContextMenu, &mut hwnd_roles);

    let taskbar_created_msg = tray::register_taskbar_created_msg();
    let mut settings_state = SettingsPanelState::default();
    settings_state.preview_mode = opts.preview || opts.probe;
    let login_startup = if !opts.preview && !opts.probe {
        let ls = LoginStartup::for_user();
        let st = ls.read();
        settings_state.login_enabled = st.enabled;
        settings_state.login_editable = st.editable;
        Some(ls)
    } else {
        None
    };

    let main_raw = main_hwnd.0 as isize;
    let desktop_events = DesktopEvents::new(
        0,
        move || unsafe {
            let _ = PostMessageW(Some(HWND(main_raw as *mut c_void)), WM_APP_EVENT_SCAN, WPARAM(0), LPARAM(0));
        },
        move |shown_hwnd| unsafe {
            let _ = PostMessageW(Some(HWND(main_raw as *mut c_void)), WM_APP_EVENT_SHOWN, WPARAM(shown_hwnd as usize), LPARAM(0));
        },
        Some(Box::new(move || unsafe {
            let _ = PostMessageW(Some(HWND(main_raw as *mut c_void)), WM_APP_EVENT_COVERAGE, WPARAM(0), LPARAM(0));
        })),
        Some(Box::new(move || unsafe {
            let _ = PostMessageW(Some(HWND(main_raw as *mut c_void)), WM_APP_EVENT_MOTION, WPARAM(0), LPARAM(0));
        })),
    );

    let mut host = HostState {
        preferences: None,
        pin_undo: Default::default(),
        islands: island::Islands::default(),
        opts: opts.clone(),
        dev,
        store,
        prefs,
        rails: (0..monitors.len()).map(|_| stages::Rail::default()).collect(),
        monitors,
        hwnd_roles,
        activity: display_activity::Activity::register(main_hwnd),
        glass_worker: LiveGlassWorker::with_notify(None, Some((main_raw, WM_APP_GLASS_READY))),
        glass_frames: HashMap::new(),
        glass_gen: 0,
        retired_in_flight: HashSet::new(),
        first_glass_logged: false,
        startup_reclaimed: false,
        bg_worker: BgWorker::start(main_raw),
        desktop_events: Some(desktop_events),
        icon_cache: HashMap::new(),
        icon_pending: HashSet::new(),
        icon_retry_at: HashMap::new(),
        stage_preview_cache: HashMap::new(),
        stage_preview_pending: HashSet::new(),
        stage_retry_at: HashMap::new(),
        last_active_app_id: None,
        cached_programs: Vec::new(),
        cached_desktop: Vec::new(),
        picker_icons: HashMap::new(),
        catalog_busy: false,
        catalog_epoch: Default::default(),
        last_dock_signature: 0,
        last_bar_signature: 0,
        last_cursor: (i32::MIN, i32::MIN),
        pointer_timer_active: false,
        scan_debounce_armed: false,
        coverage_debounce_armed: false,
        next_scan_ms: clock::tick_ms() + 4000,
        anim_running: false,
        last_anim: Instant::now(),
        running_apps: Vec::new(),
        imported_pins: Vec::new(),
        settings_win,
        settings_state,
        search_edit: crate::picker_edit::create(bar_win.hwnd),
        bar_win,
        bar_state: BarPanelState::default(),
        bar_source_menu_hit: None,
        bar_source_dock_slot: None,
        picker_edit: crate::picker_edit::create(picker_win.hwnd),
        picker_win,
        picker_state: DesktopPickerState::default(),
        gallery_win,
        gallery_state: WindowGalleryState::default(),
        context_win,
        context_state: ContextMenuState::default(),
        context_source_menu_hit: None,
        flight: None,
        thumbnails: Vec::new(),
        window_history: WindowHistory::default(),
        app_cycle: AppCycle::default(),
        launch_throttle: LaunchThrottle::default(),
        active_app_menus: Vec::new(),
        active_menu_window: None,
        preview_hover: None,
        preview_active_id: None,
        preview_icon_rect: None,
        preview_leave_at: None,
        switch_pending_groups: Vec::new(),
        fullscreen_return: FullscreenReturn::default(),
        switch_active: false,
        tray_tracker: TrayMenuTracker::default(),
        dock_press: None,
        pressed_from_hwnd: None,
        recent_apps: Vec::new(),
        guard: None,
        tray_service: None,
        app_tray: None,
        input_hooks: None,
        shell_hook: None,
        login_startup,
        grip_drag: None,
        slider_drag: None,
        vol_slider_drag: false,
        panel_buttons_down: false,
        main_hwnd,
        last_glass_interval: 40,
        taskbar_created_msg,
    };

    // Fast path: lightweight clock/battery + default/saved pin skeletons ONLY (zero COM/Shell I/O!)
    // so Dock & MenuBar appear and capture their first live-glass frame in < 100 ms!
    host.sync_clock_and_battery();
    host.rebuild_dock_items(false);

    if opts.replace && !opts.preview && !opts.probe {
        host.enable_replacement();
    } else {
        host.sync_input_hooks();
    }
    if !opts.preview && !opts.probe {
        host.app_tray = Some(AppTrayIcon::register(main_hwnd.0 as isize));
    }

    // Show Dock and MenuBar windows and paint initial frame
    for i in 0..host.monitors.len() {
        let dh = host.monitors[i].dock_hwnd;
        unsafe { let _ = ShowWindow(dh, SW_SHOWNOACTIVATE); }
        displays::raise_overlay(dh.0 as isize);
        host.paint_dock(i);
        if host.monitors[i].bar_visible
            && let Some(bh) = host.monitors[i].bar_hwnd
        {
            unsafe { let _ = ShowWindow(bh, SW_SHOWNOACTIVATE); }
            displays::raise_overlay(bh.0 as isize);
            host.paint_menu_bar(i);
        }
    }

    // Defer Shell pins, COM audio, running app enumeration, and icon extraction to background worker!
    host.bg_worker.send(BgCmd::InitDesktop);
    host.check_coverage();
    host.update_islands();
    // Don't create a capture device for covered docks and solid maximized bars.
    host.submit_glass_sample();

    unsafe {
        let _ = SetTimer(Some(main_hwnd), TIMER_GLASS, 40, None);
        let _ = SetTimer(Some(main_hwnd), TIMER_TICK, 1000, None);
        if opts.probe {
            let _ = SetTimer(Some(main_hwnd), TIMER_PROBE_EXIT, 30_000, None);
        }
    }

    HOST.with(|cell| *cell.borrow_mut() = Some(host));

    // One-shot only while animating. A regular message timeout can round
    // 7ms up to 15.6ms when no other process requests a shorter clock tick.
    use windows::Win32::System::Threading::{
        CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW,
        SetWaitableTimer, TIMER_ALL_ACCESS,
    };
    let frame_timer = unsafe {
        CreateWaitableTimerExW(None, None, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0).ok()
    };
    // Hybrid zero-idle / high-precision 120Hz animation loop:
    // - When completely idle (`!anim_running`): blocks in `GetMessageW` (0% CPU).
    // - When ANY spring, click bounce, panel fade/scale, dock slide, or flight animation is active:
    //   drains all queued messages (coalescing high-rate WM_MOUSEMOVE so animations are NEVER
    //   starved by WM_TIMER!) and ticks at smooth ~8ms (120Hz) cadence!
    let mut msg = MSG::default();
    let mut quit = false;
    while !quit {
        #[cfg(test)]
        resource_lab::step();
        #[cfg(test)]
        preferences::tests::step();
        let animating = HOST.with(|cell| cell.borrow().as_ref().is_some_and(|h| {
            if let Some(hooks) = &h.input_hooks {
                hooks.watch_panels(h.watching_panels());
            }
            h.anim_running && !h.activity.paused()
        }));
        if !animating {
            let ret = unsafe { GetMessageW(&mut msg, None, 0, 0) };
            if ret.0 <= 0 {
                break;
            }
            unsafe {
                if preferences::native::translate(&msg) { continue; }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        } else {
            // Drain all pending input/messages first (coalescing mouse moves cleanly)
            while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
                if msg.message == WM_QUIT {
                    quit = true;
                    break;
                }
                unsafe {
                    if preferences::native::translate(&msg) { continue; }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            if quit {
                break;
            }
            let wait_ms = HOST.with(|cell| {
                let mut borrow = cell.borrow_mut();
                if let Some(h) = borrow.as_mut() {
                    h.step_all_animations()
                } else {
                    0
                }
            });
            if wait_ms > 0 {
                unsafe {
                    let due = -i64::from(wait_ms) * 10_000;
                    let armed = frame_timer.as_ref().filter(|timer| {
                        SetWaitableTimer(**timer, &due, 0, None, None, false).is_ok()
                    });
                    let _ = MsgWaitForMultipleObjectsEx(
                        armed.map(std::slice::from_ref),
                        if armed.is_some() { 32 } else { wait_ms },
                        QS_ALLINPUT,
                        MWMO_INPUTAVAILABLE,
                    );
                }
            }
        }
    }

    if let Some(timer) = frame_timer { unsafe { let _ = CloseHandle(timer); } }

    // Guaranteed clean teardown: stop timers, restore taskbar via TaskbarGuard drop, free GPU/D2D.
    HOST.with(|cell| {
        if let Some(mut h) = cell.borrow_mut().take() {
            h.teardown();
        }
    });

    if !instance_mutex.is_invalid() {
        unsafe { let _ = CloseHandle(instance_mutex); }
    }
    clock::close_timing();
    0
}

impl HostState {
    fn teardown(&mut self) {
        self.activity.unregister(self.main_hwnd);
        unsafe {
            let _ = KillTimer(Some(self.main_hwnd), TIMER_GLASS);
            let _ = KillTimer(Some(self.main_hwnd), TIMER_TICK);
            let _ = KillTimer(Some(self.main_hwnd), TIMER_POINTER);
            let _ = KillTimer(Some(self.main_hwnd), TIMER_PROBE_EXIT);
            let _ = KillTimer(Some(self.main_hwnd), TIMER_EVENT_SCAN);
            let _ = KillTimer(Some(self.main_hwnd), TIMER_COVERAGE);
            let _ = KillTimer(Some(self.main_hwnd), TIMER_PREVIEW);
            let _ = KillTimer(Some(self.main_hwnd), TIMER_SWITCH_HOLD);
            let _ = KillTimer(Some(self.main_hwnd), TIMER_TRAY_SKIN);
            let _ = KillTimer(Some(self.main_hwnd), TIMER_RECLAIM);
            let _ = KillTimer(Some(self.main_hwnd), TIMER_PREVIEW_WATCH);
            let _ = UnregisterHotKey(Some(self.main_hwnd), RESCUE_HOTKEY_ID);
        }
        self.preferences = None;
        self.desktop_events = None;
        self.rails.clear();
        self.flight = None;
        self.thumbnails.clear();
        self.input_hooks = None;
        self.shell_hook = None;
        self.tray_service = None;
        self.app_tray = None;
        if let Some(mut guard) = self.guard.take() {
            guard.stop();
        }
        self.settings_win.hide_and_release();
        self.close_bar_panel();
        self.close_picker();
        self.close_gallery();
        self.close_context_menu();
        self.islands.close();
        for m in &mut self.monitors {
            m.dock_surface.release_graphics();
            idock_glass::capture::restore_window_capture_affinity(m.dock_hwnd.0 as isize);
            unsafe { let _ = DestroyWindow(m.dock_hwnd); }
            if let Some(ref mut s) = m.bar_surface {
                s.release_graphics();
            }
            if let Some(bh) = m.bar_hwnd {
                idock_glass::capture::restore_window_capture_affinity(bh.0 as isize);
                unsafe { let _ = DestroyWindow(bh); }
            }
        }
    }

    fn enable_replacement(&mut self) {
        if self.guard.is_some() || self.opts.preview || self.opts.probe {
            return;
        }
        // Safety rule: rescue hotkey MUST register before hiding Windows taskbar!
        let hotkey_ok = unsafe {
            RegisterHotKey(
                Some(self.main_hwnd),
                RESCUE_HOTKEY_ID,
                HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_ALT.0 | MOD_SHIFT.0 | MOD_NOREPEAT.0),
                b'D' as u32,
            )
            .is_ok()
        };
        if !hotkey_ok {
            return;
        }
        let mut guard = TaskbarGuard::new();
        if guard.start(self.prefs.top_bar) {
            if let Some(&primary) = guard.bars.iter().find(|t| t.primary) {
                let ts = TrayService::start(primary, self.taskbar_created_msg);
                let notify_raw = self.main_hwnd.0 as isize;
                ts.set_on_changed(move || unsafe {
                    let _ = PostMessageW(
                        Some(HWND(notify_raw as *mut c_void)),
                        WM_APP_TRAY_CHANGED,
                        WPARAM(0),
                        LPARAM(0),
                    );
                });
                self.tray_service = Some(ts);
                self.sync_inline_tray();
            }
            self.shell_hook = Some(ShellHook::register(self.main_hwnd.0 as isize));
            self.guard = Some(guard);
            self.settings_state.replacing = true;
            self.sync_input_hooks();
        } else {
            unsafe {
                let _ = UnregisterHotKey(Some(self.main_hwnd), RESCUE_HOTKEY_ID);
            }
        }
    }

    fn disable_replacement(&mut self) {
        self.shell_hook = None;
        self.tray_service = None;
        self.sync_inline_tray();
        if let Some(mut guard) = self.guard.take() {
            guard.stop();
        }
        unsafe {
            let _ = UnregisterHotKey(Some(self.main_hwnd), RESCUE_HOTKEY_ID);
        }
        self.settings_state.replacing = false;
        self.sync_input_hooks();
    }

    /// Starts or stops `InputHookService` with direct `WM_APP_HOOK_EVENT` (<1ms) wakeup whenever
    /// Taskbar replacement OR `Alt+Tab` App Switcher OR `Win+Tab` Window Overview is enabled!
    fn sync_input_hooks(&mut self) {
        if self.opts.probe {
            self.input_hooks = None;
            return;
        }
        let need_hook = self.guard.is_some() || self.prefs.app_switcher || self.prefs.window_overview;
        if !need_hook {
            self.input_hooks = None;
            return;
        }
        if self.input_hooks.is_none() {
            let raw = self.main_hwnd.0 as isize;
            self.input_hooks = Some(InputHookService::start_with_notify(Some((
                raw,
                WM_APP_HOOK_EVENT,
            ))));
        }
        if let Some(ref hooks) = self.input_hooks {
            self.sync_hook_bindings(hooks);
        }
    }

    fn sync_hook_bindings(&self, hooks: &InputHookService) {
        let mut mask = 0u8;
        if self.guard.is_some() {
            mask |= SWITCH_START;
        }
        mask |= switch_bindings(&self.prefs);
        if self.gallery_win.visible
            && !self.gallery_win.closing
            && self.gallery_state.mode == GalleryMode::Overview
        {
            mask |= SWITCH_VIEWING;
        }
        hooks.set_bindings(mask);
    }

    fn save_preferences(&self) {
        if let Some(ref store) = self.store {
            let _ = store.save(&self.prefs);
        }
    }

    fn apply_preferences(&mut self, next: DesktopPreferences) {
        let next = next.clamped();
        self.prefs = next;
        self.save_preferences();

        self.sync_input_hooks();

        for i in 0..self.monitors.len() {
            let disp = self.monitors[i].display.clone();
            self.monitors[i].dock_state.prefs = self.prefs.clone();
            self.monitors[i].dock_state.max_strip_length = if self.prefs.edge.is_side() {
                disp.work.height() as f64 / disp.scale
            } else {
                disp.work.width() as f64 / disp.scale
            };
            let rect = self.monitors[i]
                .dock_state
                .window_pixel_rect(disp.work, disp.bounds, disp.scale);
            displays::move_window(
                self.monitors[i].dock_hwnd.0 as isize,
                rect.left,
                rect.top,
                Some(rect.width()),
                Some(rect.height()),
            );

            self.monitors[i].bar_state.prefs = self.prefs.clone();
            if !self.prefs.top_bar { self.monitors[i].menu_exposed = false; }
            if !self.prefs.top_bar && self.monitors[i].bar_visible {
                self.set_menu_visible(i, false, false);
            }
            self.paint_dock(i);
            if self.monitors[i].bar_visible {
                self.paint_menu_bar(i);
            }
        }
        self.paint_visible_popups();
        self.submit_glass_sample();
        self.check_coverage();
        self.update_pointer_timer();
    }

    fn pin_matches_app(&self, item_id: &str, app: &RunningApp) -> bool {
        if item_id == "Files" && app.display_name == "文件资源管理器" {
            return true;
        }
        if app.id.eq_ignore_ascii_case(item_id)
            || app.exe_path.as_deref().is_some_and(|e| e.eq_ignore_ascii_case(item_id))
        {
            return true;
        }
        if let Some(pin) = self
            .prefs
            .pins
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .find(|p| p.id == item_id)
        {
            if let Some(ref p) = pin.path
                && (app.id.eq_ignore_ascii_case(p)
                    || app.exe_path.as_deref().is_some_and(|e| e.eq_ignore_ascii_case(p)))
            {
                return true;
            }
            if let Some(ref l) = pin.linked_app
                && (app.id.eq_ignore_ascii_case(l)
                    || app.exe_path.as_deref().is_some_and(|e| e.eq_ignore_ascii_case(l)))
            {
                return true;
            }
        }
        if let Some(imp) = self.imported_pins.iter().find(|w| w.id == item_id)
            && (app.id.eq_ignore_ascii_case(&imp.target.file_name)
                || app
                    .exe_path
                    .as_deref()
                    .is_some_and(|e| e.eq_ignore_ascii_case(&imp.target.file_name)))
        {
            return true;
        }
        false
    }

    fn rebuild_dock_items(&mut self, queue_missing_icons: bool) -> bool {
        use std::hash::{Hash, Hasher};
        let mut items = Vec::new();
        let mut missing_reqs: Vec<IconReq> = Vec::new();
        let saved = windows_pins::merge_pins(
            self.prefs.pins.as_deref(),
            self.prefs.known_windows_pins.as_deref(),
            &self.imported_pins,
        );

        if !self.icon_cache.is_empty() {
            let now = clock::tick_ms();
            let apps: HashSet<&str> = self.running_apps.iter().chain(&self.recent_apps)
                .map(|app| app.exe_path.as_deref().unwrap_or(&app.id))
                .collect();
            let pins: HashSet<&str> = saved.iter().filter_map(|pin| pin.path.as_deref()).collect();
            self.icon_cache.retain(|key, bitmap| {
                let live = key.strip_prefix("app:").is_some_and(|path| apps.contains(path))
                    || key.strip_prefix("shell:").is_some_and(|path| pins.contains(path));
                live && (bitmap.is_some() || self.icon_retry_at.get(key).is_some_and(|t| now < *t))
            });
            self.icon_retry_at.retain(|key, _| self.icon_cache.contains_key(key));
        }

        for pin in &saved {
            let (label, icon, kind) = if pin.id == "Files" {
                ("文件资源管理器".to_string(), None, DockItemKind::Application)
            } else if let Some(imp) = self.imported_pins.iter().find(|p| p.id == pin.id) {
                (imp.name.clone(), imp.icon.clone(), DockItemKind::Application)
            } else if let Some(ref path) = pin.path {
                let lbl = std::path::Path::new(path)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or(path)
                    .to_string();
                let ic = if pin.folder {
                    None
                } else {
                    let key = format!("shell:{path}");
                    if let Some(cached) = self.icon_cache.get(&key) {
                        cached.clone()
                    } else {
                        if queue_missing_icons && self.icon_pending.insert(key.clone()) {
                            missing_reqs.push(IconReq::ShellPath {
                                key,
                                path: path.clone(),
                            });
                        }
                        None
                    }
                };
                (
                    lbl,
                    ic,
                    if pin.folder {
                        DockItemKind::Stack
                    } else {
                        DockItemKind::File
                    },
                )
            } else {
                (pin.id.clone(), None, DockItemKind::Application)
            };

            let matched = self.running_apps.iter().find(|app| {
                if pin.id == "Files" {
                    app.display_name == "文件资源管理器"
                } else if let Some(ref p) = pin.path {
                    app.id.eq_ignore_ascii_case(p)
                        || app.exe_path.as_deref().is_some_and(|e| e.eq_ignore_ascii_case(p))
                } else if let Some(imp) = self.imported_pins.iter().find(|w| w.id == pin.id) {
                    app.id.eq_ignore_ascii_case(&imp.target.file_name)
                        || app
                            .exe_path
                            .as_deref()
                            .is_some_and(|e| e.eq_ignore_ascii_case(&imp.target.file_name))
                } else {
                    false
                }
            });

            items.push(DockIconItem {
                id: pin.id.clone(),
                display_name: label,
                kind,
                is_pinned: true,
                running: matched.is_some(),
                active: matched.is_some_and(|a| a.active),
                is_recent: false,
                icon,
                activity: matched.map(app_activity).unwrap_or_default(),
            });
        }

        // Append unpinned running applications using cached icons (zero synchronous Shell/COM I/O!)
        for app in &self.running_apps {
            let already = items.iter().any(|it| {
                self.pin_matches_app(&it.id, app)
                    || saved.iter().any(|p| {
                        p.id == it.id
                            && p.path.as_deref().is_some_and(|path| {
                                app.id.eq_ignore_ascii_case(path)
                                    || app.exe_path.as_deref().is_some_and(|e| e.eq_ignore_ascii_case(path))
                            })
                    })
            });
            if already {
                continue;
            }
            let hwnd = app.windows.first().map_or(0, |w| w.handle);
            let key = format!("app:{}", app.exe_path.as_deref().unwrap_or(&app.id));
            let icon = if let Some(cached) = self.icon_cache.get(&key) {
                cached.clone()
            } else {
                if queue_missing_icons && self.icon_pending.insert(key.clone()) {
                    missing_reqs.push(IconReq::App {
                        key,
                        exe_path: app.exe_path.clone(),
                        app_id: app.app_id.clone(),
                        hwnd,
                    });
                }
                None
            };
            items.push(DockIconItem {
                id: app.id.clone(),
                display_name: app.display_name.clone(),
                kind: DockItemKind::Application,
                is_pinned: false,
                running: true,
                active: app.active,
                is_recent: false,
                icon,
                activity: app_activity(app),
            });
        }

        // Append up to 3 recently used unpinned apps (`DockWindow.Pins.cs` parity)
        if self.prefs.recent_apps {
            let mut shown = 0;
            for app in &self.recent_apps {
                if shown == 3 { break; }
                let already = items.iter().any(|it| {
                    self.pin_matches_app(&it.id, app)
                        || saved.iter().any(|p| {
                            p.id == it.id
                                && p.path.as_deref().is_some_and(|path| {
                                    app.id.eq_ignore_ascii_case(path)
                                        || app.exe_path.as_deref().is_some_and(|e| e.eq_ignore_ascii_case(path))
                                })
                        })
                });
                if already {
                    continue;
                }
                shown += 1;
                let key = format!("app:{}", app.exe_path.as_deref().unwrap_or(&app.id));
                let icon = self.icon_cache.get(&key).cloned().flatten();
                items.push(DockIconItem {
                    id: app.id.clone(),
                    display_name: format!("{} · 最近使用", app.display_name),
                    kind: DockItemKind::Application,
                    is_pinned: false,
                    running: false,
                    active: false,
                    is_recent: true,
                    icon,
                    activity: Activity::default(),
                });
            }
            // Keep active apps until they exit, plus exactly the unpinned recent entries.
            self.recent_apps.retain(|app| {
                items.iter().rev().take(shown).any(|it| it.id.eq_ignore_ascii_case(&app.id))
                    || self.running_apps.iter().any(|a| a.id.eq_ignore_ascii_case(&app.id))
            });
        } else {
            self.recent_apps.clear();
        }

        if !missing_reqs.is_empty() {
            self.bg_worker.send(BgCmd::LoadIcons(missing_reqs));
        }

        // Hash the visible dock state so we NEVER repaint or resize Dock HWNDs when idle!
        let mut h = std::collections::hash_map::DefaultHasher::new();
        items.len().hash(&mut h);
        for it in &items {
            it.id.hash(&mut h);
            it.display_name.hash(&mut h);
            it.running.hash(&mut h);
            it.is_recent.hash(&mut h);
            it.active.hash(&mut h);
            it.icon.as_ref().map(|icon| icon.bgra.as_ptr()).hash(&mut h);
            it.activity.unread.hash(&mut h);
            it.activity.percent.hash(&mut h);
        }
        let sig = h.finish();
        if sig == self.last_dock_signature {
            return false;
        }
        self.last_dock_signature = sig;

        for m in &mut self.monitors {
            let prev_len = m.dock_state.items.len();
            m.dock_state.items = items.clone();
            if prev_len != items.len() {
                let rect = m
                    .dock_state
                    .window_pixel_rect(m.display.work, m.display.bounds, m.display.scale);
                displays::move_window(
                    m.dock_hwnd.0 as isize,
                    rect.left,
                    rect.top,
                    Some(rect.width()),
                    Some(rect.height()),
                );
            }
        }
        true
    }

    /// Resolves the best available real application icon across ALL icon caches (running app cache,
    /// pinned shell path cache, Windows imported pins, and Start catalog) so Alt+Tab, Win+Tab,
    /// Stage Manager, and Hover Preview ALWAYS show authentic app icons instead of placeholder tiles!
    fn resolve_app_icon(&self, app: &RunningApp) -> Option<IconBitmap> {
        let app_key = format!("app:{}", app.exe_path.as_deref().unwrap_or(&app.id));
        if let Some(Some(ic)) = self.icon_cache.get(&app_key) {
            return Some(ic.clone());
        }
        if let Some(pins) = self.prefs.pins.as_deref() {
            for pin in pins {
                if let Some(ref p) = pin.path
                    && (app.id.eq_ignore_ascii_case(p)
                        || app.exe_path.as_deref().is_some_and(|e| e.eq_ignore_ascii_case(p)))
                {
                    let sk = format!("shell:{p}");
                    if let Some(Some(ic)) = self.icon_cache.get(&sk) {
                        return Some(ic.clone());
                    }
                }
            }
        }
        for imp in &self.imported_pins {
            if (app.id.eq_ignore_ascii_case(&imp.target.file_name)
                || app
                    .exe_path
                    .as_deref()
                    .is_some_and(|e| e.eq_ignore_ascii_case(&imp.target.file_name)))
                && let Some(ref ic) = imp.icon
            {
                return Some(ic.clone());
            }
        }
        if let Some(ref exe) = app.exe_path
            && let Some(Some(ic)) = self.bar_state.catalog_icons.get(exe)
        {
            return Some(ic.clone());
        }
        None
    }

    fn apply_running_snapshot(&mut self, snap: RunningSnapshot) -> (bool, bool) {
        self.running_apps = snap.apps;
        let live_hwnds: HashSet<StageKey> = self
            .running_apps
            .iter()
            .flat_map(|a| a.windows.iter().map(stage_key))
            .collect();
        // Wait for the window scan: games can defer or decline a close request.
        if self.gallery_win.visible && !self.gallery_win.closing
            && matches!(self.gallery_state.mode, GalleryMode::Overview | GalleryMode::Preview)
        {
            let gallery = &mut self.gallery_state;
            let before = gallery.cards.len();
            let selected = gallery.cards.get(gallery.selected).map(|c| stage_key(&c.window));
            gallery.cards.retain(|c| live_hwnds.contains(&stage_key(&c.window)));
            if gallery.cards.len() != before {
                self.thumbnails.clear();
                gallery.hovered = None;
                gallery.hits.clear();
                if gallery.cards.is_empty() {
                    self.begin_close_gallery();
                } else {
                    gallery.selected = gallery.cards.iter()
                        .position(|c| Some(stage_key(&c.window)) == selected)
                        .unwrap_or_else(|| gallery.selected.min(gallery.cards.len() - 1));
                    if gallery.mode == GalleryMode::Overview {
                        gallery.heading = overview_heading(gallery.cards.len());
                    }
                    self.paint_visible_popups();
                }
            }
        }
        self.stage_retry_at.retain(|h, _| self.prefs.stage_manager && live_hwnds.contains(h));
        self.stage_preview_cache.retain(|h, _| self.stage_retry_at.contains_key(h));

        let live_ids: Vec<WindowId> = self
            .running_apps
            .iter()
            .flat_map(|app| {
                let fg = snap.foreground;
                app.windows.iter().map(move |w| WindowId {
                    handle: w.handle,
                    pid: w.pid,
                    born: w.born,
                    monitor: w.monitor,
                    app_id: app.id.clone(),
                    title: w.title.clone(),
                    minimized: w.minimized,
                    active: w.handle == fg,
                })
            })
            .collect();
        self.window_history
            .observe(snap.foreground, &live_ids, &snap.z_order);

        // Track stable foreground app ONLY from real top-level running apps (immune to IME/tooltip popups!)
        let active_app = self.running_apps.iter().find(|a| a.active).cloned();
        if let Some(ref act) = active_app {
            self.last_active_app_id = Some(act.id.clone());
        } else if let Some(ref prev_id) = self.last_active_app_id
            && !self.running_apps.iter().any(|a| a.id.eq_ignore_ascii_case(prev_id))
        {
            self.last_active_app_id = None;
        }

        // Eagerly warm `app:<exe>` icons for EVERY running app (including pinned apps!) so Alt+Tab,
        // Win+Tab, Stage Manager, and Hover Preview ALWAYS show crisp real app icons on frame 1!
        let mut eager_icons = Vec::new();
        for app in &self.running_apps {
            if self.resolve_app_icon(app).is_none() {
                let key = format!("app:{}", app.exe_path.as_deref().unwrap_or(&app.id));
                if !self.icon_cache.contains_key(&key) && self.icon_pending.insert(key.clone()) {
                    let hwnd = app.windows.first().map_or(0, |w| w.handle);
                    eager_icons.push(IconReq::App {
                        key,
                        exe_path: app.exe_path.clone(),
                        app_id: app.app_id.clone(),
                        hwnd,
                    });
                }
            }
        }
        if !eager_icons.is_empty() {
            self.bg_worker.send(BgCmd::LoadIcons(eager_icons));
        }
        if self.prefs.recent_apps {
            if let Some(ref app) = active_app
                && !self.recent_apps.first().is_some_and(|a| a.id.eq_ignore_ascii_case(&app.id))
                && app.exe_path.as_deref().is_some_and(|p| p.to_ascii_lowercase().ends_with(".exe"))
            {
                self.recent_apps.retain(|x| !x.id.eq_ignore_ascii_case(&app.id));
                let mut rec = app.clone();
                rec.windows.clear();
                rec.active = false;
                self.recent_apps.insert(0, rec);
            }
        } else {
            self.recent_apps.clear();
        }
        let front_title = active_app
            .as_ref()
            .map(|a| a.display_name.clone())
            .unwrap_or_else(|| "桌面".into());
        let active_win = active_app
            .as_ref()
            .and_then(|a| {
                a.windows
                    .iter()
                    .find(|w| w.handle == snap.foreground)
                    .or_else(|| a.windows.first())
                    .cloned()
            });
        let next_menus = active_win
            .as_ref()
            .map(|w| app_menus::read_window_menu(w.handle))
            .unwrap_or_default();
        let next_headings: Vec<String> = next_menus
            .iter()
            .filter(|m| !m.separator && !m.label.is_empty())
            .map(|m| m.label.clone())
            .collect();
        self.active_menu_window = active_win;
        self.active_app_menus = next_menus;

        let mut bar_changed = false;
        for m in &mut self.monitors {
            if m.bar_state.front_name != front_title || m.bar_state.app_headings != next_headings {
                m.bar_state.front_name = front_title.clone();
                m.bar_state.app_headings = next_headings.clone();
                bar_changed = true;
            }
        }
        let dock_changed = self.rebuild_dock_items(true);
        (dock_changed, bar_changed)
    }

    fn drain_bg_events(&mut self) {
        let mut dock_dirty = false;
        let mut bar_dirty = false;
        let mut stage_dirty = false;
        while let Ok(ev) = self.bg_worker.rx.try_recv() {
            match ev {
                BgEvent::InitDone { pins, sound, snapshot } => {
                    self.imported_pins = pins;
                    if let Some(snd) = sound {
                        self.bar_state.volume_level = snd.level;
                        self.bar_state.volume_muted = snd.muted;
                        for m in &mut self.monitors {
                            if m.bar_state.volume_muted != snd.muted {
                                m.bar_state.volume_muted = snd.muted;
                                bar_dirty = true;
                            }
                        }
                    }
                    let (d, b) = self.apply_running_snapshot(snapshot);
                    dock_dirty |= d;
                    bar_dirty |= b;
                    stage_dirty = true;
                }
                BgEvent::AppsScanned(snapshot) => {
                    self.bg_worker.scan_in_flight = false;
                    let (d, b) = self.apply_running_snapshot(snapshot);
                    dock_dirty |= d;
                    bar_dirty |= b;
                    stage_dirty = true;
                }
                BgEvent::IconsLoaded(loaded) => {
                    let mut any_some = false;
                    for (key, ic) in loaded {
                        self.icon_pending.remove(&key);
                        if ic.is_some() {
                            any_some = true;
                        }
                        if ic.is_none() {
                            self.icon_retry_at.insert(key.clone(), clock::tick_ms() + 60_000);
                        }
                        self.icon_cache.insert(key, ic);
                    }
                    if any_some {
                        stage_dirty = true;
                        self.last_dock_signature = 0; // force refresh to draw newly loaded icons
                        dock_dirty |= self.rebuild_dock_items(false);
                        // Also refresh icons on any visible Alt+Tab / Win+Tab / Stage / Preview cards in-place!
                        if self.gallery_win.visible {
                            let card_icons: Vec<Option<IconBitmap>> = self
                                .gallery_state
                                .cards
                                .iter()
                                .map(|card| {
                                    if card.icon.is_some() {
                                        return None;
                                    }
                                    self.running_apps
                                        .iter()
                                        .find(|a| a.windows.iter().any(|w| w.handle == card.window.handle))
                                        .and_then(|app| self.resolve_app_icon(app))
                                })
                                .collect();
                            for (card, ic) in self.gallery_state.cards.iter_mut().zip(card_icons) {
                                if ic.is_some() {
                                    card.icon = ic;
                                }
                            }
                            let grp_icons: Vec<Option<IconBitmap>> = self
                                .gallery_state
                                .app_groups
                                .iter()
                                .map(|grp| {
                                    if grp.icon.is_some() {
                                        return None;
                                    }
                                    self.running_apps
                                        .iter()
                                        .find(|a| a.id.eq_ignore_ascii_case(&grp.app_id))
                                        .and_then(|app| self.resolve_app_icon(app))
                                })
                                .collect();
                            for (grp, ic) in self.gallery_state.app_groups.iter_mut().zip(grp_icons) {
                                if ic.is_some() {
                                    grp.icon = ic;
                                }
                            }
                            self.paint_visible_popups();
                        }
                    }
                }
                BgEvent::StagePreviewsCaptured(captured) => {
                    let mut updated = false;
                    for (hwnd, bmp) in captured {
                        self.stage_preview_pending.remove(&hwnd);
                        if let Some(bmp) = bmp && self.stage_retry_at.contains_key(&hwnd) {
                            updated = true;
                            self.stage_preview_cache.insert(hwnd, bmp);
                        }
                    }
                    if updated { self.invalidate_stage_images(); }
                    stage_dirty |= updated;
                }
                BgEvent::CatalogIconsLoaded(epoch, loaded) => {
                    self.catalog_busy = false;
                    if self.picker_win.visible && !self.picker_win.closing {
                        if epoch.strong_count() > 0 {
                            self.picker_icons.extend(loaded);
                            for (entry, icon) in self.picker_state.desktop_items.iter_mut()
                                .chain(&mut self.picker_state.app_items)
                            {
                                if icon.is_none() {
                                    *icon = self.picker_icons.get(&entry.icon_path).cloned().flatten();
                                }
                            }
                            self.paint_visible_popups();
                        } else {
                            self.load_visible_icons();
                        }
                    } else if self.bar_win.visible && !self.bar_win.closing {
                        if epoch.strong_count() > 0 {
                            self.bar_state.catalog_icons.extend(loaded);
                            self.paint_visible_popups();
                        } else {
                            self.load_visible_icons();
                        }
                    }
                }
                BgEvent::SearchScanned(epoch, items) => {
                    if epoch.strong_count() == 0 { continue; }
                    if self.bar_win.visible && self.bar_state.page == BarPage::Search {
                        self.bar_state.catalog_items = items;
                        self.bar_state.catalog_loading = false;
                        self.paint_visible_popups();
                    }
                }
                BgEvent::StartCatalogScanned(epoch, items) => {
                    if epoch.strong_count() == 0 { continue; }
                    self.cached_programs = items.clone();
                    if self.bar_win.visible
                        && self.bar_state.page == BarPage::Start
                    {
                        self.bar_state.catalog_items = items;
                        self.bar_state.catalog_loading = false;
                        self.paint_visible_popups();
                    }
                }
                BgEvent::PickerDesktopScanned(epoch, items) => {
                    if epoch.strong_count() == 0 { continue; }
                    if self.picker_win.visible {
                        self.cached_desktop = items.iter().take(DesktopPickerState::PAGE_SIZE).cloned().collect();
                        self.picker_state.desktop_items =
                            items.into_iter().map(|e| {
                                let icon = self.picker_icons.get(&e.icon_path).cloned().flatten();
                                (e, icon)
                            }).collect();
                        self.paint_visible_popups();
                    }
                }
                BgEvent::PickerAppsScanned(epoch, items) => {
                    if epoch.strong_count() == 0 { continue; }
                    self.cached_programs = items.clone();
                    if self.picker_win.visible {
                        self.picker_state.app_items =
                            items.into_iter().map(|e| {
                                let icon = self.picker_icons.get(&e.icon_path).cloned().flatten();
                                (e, icon)
                            }).collect();
                        self.paint_visible_popups();
                    }
                }

                BgEvent::WifiScanned(nets) => {
                    if self.bar_win.visible && self.bar_state.page == BarPage::Wifi {
                        self.bar_state.wifi_loading = false;
                        self.bar_state.networks = nets;
                        self.paint_visible_popups();
                    }
                }
                BgEvent::TrayScanned { items, needs_overflow } => {
                    self.bg_worker.tray_scan_in_flight = false;
                    if self.tray_panel_open() || self.monitors.iter().any(|m| m.bar_state.tray_expanded) {
                        let live = self
                            .tray_service
                            .as_ref()
                            .map(|ts| ts.snapshot())
                            .unwrap_or_default();
                        let merged = tray::merge_tray_items(items, live);
                        if self.monitors.iter().any(|m| m.bar_state.tray_expanded) {
                            self.set_inline_tray(merged.clone());
                        }
                        if !self.tray_panel_open() { continue; }
                        let overflow = self.tray_service.is_none() && needs_overflow;
                        if !self.bar_state.tray_loading
                            && self.bar_state.tray_needs_overflow == overflow
                            && self.bar_state.tray_items == merged
                        {
                            continue;
                        }
                        if let Some(BarHit::TrayItem(i)) = self.bar_state.hovered
                            && self.bar_state.tray_items.get(i).map(|it| &it.key)
                                != merged.get(i).map(|it| &it.key)
                        {
                            self.bar_state.hovered = None;
                        }
                        self.bar_state.tray_items = merged;
                        self.bar_state.tray_loading = false;
                        self.bar_state.tray_needs_overflow = overflow;
                        // Dynamically fit height for the number of tray icon rows (1..6 rows)
                        let rows = self.bar_state.tray_items.len().div_ceil(5).clamp(1, 6);
                        let footer_h = if self.bar_state.tray_needs_overflow { 72.0 } else { 34.0 };
                        let desired_h = (92.0 + rows as f32 * 51.0 + footer_h).clamp(196.0, 460.0);
                        if (desired_h - self.bar_state.height).abs() > 2.0 {
                            self.bar_state.height = desired_h;
                            let mon = self.bar_win.monitor_idx;
                            let disp = self.monitors[mon].display.clone();
                            let w = (self.bar_state.width as f64 * disp.scale).round() as i32;
                            let h = (self.bar_state.height as f64 * disp.scale).round() as i32;
                            if let Some(anchor) = self.bar_win.anchor {
                                let (x, y, _, _) = self.place_bar_window(mon, anchor, w, h);
                                displays::move_window(
                                    self.bar_win.hwnd.0 as isize,
                                    x,
                                    y,
                                    Some(w),
                                    Some(h),
                                );
                            }
                        }
                        self.paint_visible_popups();
                    }
                }
                BgEvent::AudioRead(sound) => {
                    if let Some(snd) = sound {
                        self.bar_state.volume_level = snd.level;
                        self.bar_state.volume_muted = snd.muted;
                        for m in &mut self.monitors {
                            if m.bar_state.volume_muted != snd.muted {
                                m.bar_state.volume_muted = snd.muted;
                                bar_dirty = true;
                            }
                        }
                        if self.bar_win.visible {
                            self.paint_visible_popups();
                        }
                    }
                }
            }
        }
        if dock_dirty {
            for i in 0..self.monitors.len() {
                if self.monitors[i].dock_exposed {
                    self.paint_dock(i);
                }
            }
        }
        if bar_dirty {
            for i in 0..self.monitors.len() {
                if self.monitors[i].bar_visible {
                    self.paint_menu_bar(i);
                }
            }
        }
        if stage_dirty {
            self.sync_persistent_stage();
        }
    }

    /// Lightweight zero-COM clock & battery sync; returns true ONLY when rendered text/icons changed.
    fn sync_clock_and_battery(&mut self) -> bool {
        use std::hash::{Hash, Hasher};
        let st = unsafe { GetLocalTime() };
        let wday = match st.wDayOfWeek {
            0 => "周日",
            1 => "周一",
            2 => "周二",
            3 => "周三",
            4 => "周四",
            5 => "周五",
            _ => "周六",
        };
        let bar_clock = format!("{}月{}日  {}    {:02}:{:02}", st.wMonth, st.wDay, wday, st.wHour, st.wMinute);
        let date_str = format!("{}月{}日 {}", st.wMonth, st.wDay, wday);
        let time_str = format!("{:02}:{:02}", st.wHour, st.wMinute);
        self.bar_state.today = (st.wYear as i32, st.wMonth as u32, st.wDay as u32);
        self.bar_state.clock_date = date_str;
        self.bar_state.clock_time = time_str;

        let bat = session::read_battery();
        self.bar_state.battery = bat;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        bar_clock.hash(&mut h);
        bat.map(|b| (b.percent, b.charging, b.saver)).hash(&mut h);
        self.bar_state.volume_muted.hash(&mut h);
        let sig = h.finish();
        if sig == self.last_bar_signature {
            return false;
        }
        self.last_bar_signature = sig;

        for m in &mut self.monitors {
            m.bar_state.clock_text = bar_clock.clone();
            m.bar_state.battery_percent = bat.map(|b| b.percent);
            m.bar_state.battery_charging = bat.is_some_and(|b| b.charging);
            m.bar_state.battery_saver = bat.is_some_and(|b| b.saver);
            m.bar_state.volume_muted = self.bar_state.volume_muted;
        }
        true
    }

    fn set_inline_tray(&mut self, mut items: Vec<tray::TrayItem>) {
        items.retain(|item| item.icon.is_some() && (item.target.callable() || item.uia.is_some()));
        let icons: std::sync::Arc<[_]> = items.into();
        for idx in 0..self.monitors.len() {
            let bar = &mut self.monitors[idx].bar_state;
            let count = icons.len();
            if bar.tray_count == count && (!bar.tray_expanded || bar.inline_tray == icons) { continue; }
            bar.tray_count = count;
            if bar.tray_expanded { bar.inline_tray = icons.clone(); }
            self.paint_menu_bar(idx);
        }
    }

    fn sync_inline_tray(&mut self) {
        self.set_inline_tray(self.tray_service.as_ref().map(|ts| ts.snapshot()).unwrap_or_default());
    }

    fn tray_panel_open(&self) -> bool {
        self.bar_win.visible && !self.bar_win.closing && self.bar_state.page == BarPage::Tray
    }

    fn ensure_anim_timer(&mut self) {
        if !self.anim_running {
            self.anim_running = true;
            self.last_anim = Instant::now();
        }
    }

    /// Unified high-precision 120Hz frame step driven directly by the message loop (never starved
    /// by `WM_MOUSEMOVE`!). Returns wait milliseconds for `MsgWaitForMultipleObjectsEx`, or 0 when idle.
    fn step_all_animations(&mut self) -> u32 {
        let elapsed = self.last_anim.elapsed();
        if elapsed < Duration::from_millis(7) {
            return (8u128.saturating_sub(elapsed.as_millis())).max(1) as u32;
        }
        #[cfg(test)]
        let _frame = resource_lab::Frame::start(elapsed);
        let dt = elapsed.as_secs_f64().min(0.05);
        self.last_anim = Instant::now();
        let now_ms = clock::tick_ms();
        let reduced = self.opts.reduce_motion;
        let mut any_active = false;

        // 1. Dock springs, click bounces, pointer glint, and Dock slide+fade overlay
        for i in 0..self.monitors.len() {
            let spring_moving = self.monitors[i].dock_state.step_animations(dt, now_ms, reduced);
            let slide_was_active = self.monitors[i].dock_anim.active;
            if spring_moving || slide_was_active {
                self.paint_dock(i);
                let pose = self.monitors[i].dock_anim.sample();
                if pose.finished_close && !self.monitors[i].dock_exposed {
                    let dh = self.monitors[i].dock_hwnd;
                    unsafe { let _ = ShowWindow(dh, SW_HIDE); }
                    self.monitors[i].dock_surface.release_graphics();
                    self.retire_glass((i as u64) * 10 + 1);
                    self.retire_glass((i as u64) * 10 + 2);
                }
                any_active |= spring_moving || self.monitors[i].dock_anim.active;
            }
            let monitor = &mut self.monitors[i];
            let menu_hover = monitor.bar_visible
                && monitor.bar_state.hover_motion.step(monitor.bar_state.hovered, dt, reduced);
            any_active |= menu_hover;
            if menu_hover || self.monitors[i].bar_anim.active || self.monitors[i].bar_closing {
                self.paint_menu_bar(i);
                let pose = self.monitors[i].bar_anim.sample();
                if pose.finished_close && !self.monitors[i].bar_visible {
                    self.monitors[i].bar_closing = false;
                    if let Some(bh) = self.monitors[i].bar_hwnd {
                        unsafe { let _ = ShowWindow(bh, SW_HIDE); }
                    }
                    if let Some(ref mut s) = self.monitors[i].bar_surface {
                        s.release_graphics();
                    }
                    self.retire_glass((i as u64) * 10 + 3);
                }
                any_active |= self.monitors[i].bar_anim.active;
            }
        }

        // 2. Popup transitions (`PanelMotion`, `PickerAnim`, `Gallery` fade / `Stage` slide,
        //    in-panel `ContentSlideAnim`, and macOS `Switch` sliding selection squircle!)
        // Advance all visible controls even when another window is already animating.
        let mut controls = false;
        if self.settings_win.visible {
            controls |= self.settings_state.step_controls(dt, reduced);
            controls |= self.settings_state.hover_motion.step(self.settings_state.hovered, dt, reduced);
        }
        if self.bar_win.visible {
            controls |= self.bar_state.hover_motion.step(self.bar_state.hovered, dt, reduced);
        }
        if self.picker_win.visible {
            controls |= self.picker_state.hover_motion.step(self.picker_state.hovered, dt, reduced);
        }
        if self.context_win.visible {
            controls |= self.context_state.hover_motion.step(self.context_state.hovered, dt, reduced);
        }
        if self.gallery_win.visible {
            controls |= self.gallery_state.hover_motion.step(self.gallery_state.hovered, dt, reduced);
        }
        any_active |= controls;
        let mut need_popup_paint = controls;
        if self.settings_win.visible
            && (self.settings_win.anim.active || self.settings_state.content_anim.active)
        {
            need_popup_paint = true;
        }
        if self.bar_win.visible
            && (self.bar_win.anim.active || self.bar_state.content_anim.active)
        {
            need_popup_paint = true;
        }
        if self.picker_win.visible
            && (self.picker_win.anim.active || self.picker_state.content_anim.active)
        {
            need_popup_paint = true;
        }
        let switch_pill_moving = self.gallery_win.visible
            && self.gallery_state.step_animations(dt, reduced);
        if self.gallery_win.visible && (self.gallery_win.anim.active || switch_pill_moving) {
            need_popup_paint = true;
        }
        if self.context_win.visible && self.context_win.anim.active {
            need_popup_paint = true;
        }
        if need_popup_paint {
            self.paint_visible_popups();
        }

        // A skipped frame must not stall a closing window.
        for win in [&mut self.settings_win, &mut self.bar_win, &mut self.picker_win,
                    &mut self.gallery_win, &mut self.context_win] {
            if win.closing && win.anim.active { win.anim.sample(); }
        }
        // Finalize any completed close animations -> hide & release GPU memory immediately!
        if self.settings_win.closing && !self.settings_win.anim.active {
            self.settings_win.hide_and_release();
            self.retire_glass(1001);
        }
        if self.bar_win.closing && !self.bar_win.anim.active {
            self.finish_close_bar_panel();
        }
        if self.picker_win.closing && !self.picker_win.anim.active {
            self.finish_close_picker();
        }
        if self.gallery_win.closing && !self.gallery_win.anim.active {
            self.finish_close_gallery();
        }
        if self.context_win.closing && !self.context_win.anim.active {
            self.finish_close_context_menu();
        }

        any_active |= (self.settings_win.visible
            && (self.settings_win.anim.active || self.settings_state.content_anim.active))
            || (self.bar_win.visible
                && (self.bar_win.anim.active || self.bar_state.content_anim.active))
            || (self.picker_win.visible
                && (self.picker_win.anim.active || self.picker_state.content_anim.active))
            || (self.gallery_win.visible
                && (self.gallery_win.anim.active || switch_pill_moving))
            || (self.context_win.visible && self.context_win.anim.active);

        // 3. FlightOverlay 205ms DWM thumbnail minimize/restore flight
        if let Some(ref mut f) = self.flight {
            if f.step() {
                any_active = true;
            } else {
                self.flight = None;
            }
        }

        any_active |= self.animate_stages(dt);
        any_active |= self.islands.animate(&self.dev, dt, reduced);
        for idx in 0..self.monitors.len() {
            let expanded = self.islands.expanded_on(idx);
            if self.monitors[idx].bar_state.island_expanded != expanded {
                self.monitors[idx].bar_state.island_expanded = expanded;
                self.paint_menu_bar(idx);
            }
        }
        self.anim_running = any_active;
        if any_active { 8u128.saturating_sub(self.last_anim.elapsed().as_millis()).max(1) as u32 } else { 0 }
    }

    fn paint_dock(&mut self, idx: usize) {
        let m = &self.monitors[idx];
        if !m.dock_exposed && !m.dock_anim.active {
            return;
        }
        let now_ms = clock::tick_ms();
        let surf_id = (idx as u64) * 10 + 1;
        let dot_id = (idx as u64) * 10 + 2;
        let textured = matches!(self.prefs.finish, Finish::Liquid | Finish::Frost);
        let samples = self.glass_frames.get(&surf_id);
        let surf_frame = samples.filter(|_| textured);
        let dot_frame = self.glass_frames.get(&dot_id).filter(|_| textured);
        let m = &mut self.monitors[idx];
        let Some(win_rect) = displays::get_window_rect(m.dock_hwnd.0 as isize) else {
            return;
        };
        let w = win_rect.width().max(1) as u32;
        let h = win_rect.height().max(1) as u32;
        let scale = m.display.scale as f32;
        let wd = w as f32 / scale;
        let hd = h as f32 / scale;
        let dev = &self.dev;
        let state = &m.dock_state;
        let anim = &mut m.dock_anim;
        dev.ink.borrow_mut().background = samples.filter(|_| matches!(state.prefs.finish, Finish::Liquid | Finish::Clear))
            .map(|f| crate::local_ink::Background {
                id: surf_id, pixels: f.pixels.clone(), width: f.width, height: f.height,
                bounds: state.glass_window_rects().0,
            });
        let _ = m.dock_surface.paint_cached(dev, w, h, |rt, cache| {
            let sb = surf_frame.and_then(|f| {
                cache.get_or_upload_glass(rt, surf_id, f.generation, f.width, f.height, &f.pixels)
            });
            let db = dot_frame.and_then(|f| {
                cache.get_or_upload_glass(rt, dot_id, f.generation, f.width, f.height, &f.pixels)
            });
            let _ = paint_with_motion(rt, wd, hd, anim, |rt| {
                state.render_cached(dev, rt, sb.as_ref(), db.as_ref(), Some(cache), now_ms)
            });
        });
        dev.ink.borrow_mut().background = None;
    }

    fn paint_menu_bar(&mut self, idx: usize) {
        self.paint_bar_if_needed(idx, false);
    }

    fn paint_bar_if_needed(&mut self, idx: usize, contrast_only: bool) {
        let frame = self.glass_frames.get(&((idx as u64) * 10 + 3));
        let m = &mut self.monitors[idx];
        if !m.bar_visible && !m.bar_closing {
            return;
        }
        let (Some(bh), Some(surf)) = (m.bar_hwnd, m.bar_surface.as_mut()) else {
            return;
        };
        let Some(win_rect) = displays::get_window_rect(bh.0 as isize) else {
            return;
        };
        let w = win_rect.width().max(1) as u32;
        let h = win_rect.height().max(1) as u32;
        let width_dip = w as f32 / m.display.scale as f32;
        let height_dip = h as f32 / m.display.scale as f32;
        let dev = &self.dev;
        let state = &mut m.bar_state;
        if let Some(frame) = frame {
            let changed = if idock_glass::capture::legacy_capture() {
                state.refresh_contrast(dev, width_dip, &frame.pixels, frame.width as usize, frame.height as usize)
            } else {
                state.refresh_visible_contrast(dev, width_dip, &frame.pixels, frame.width as usize, frame.height as usize)
            };
            if contrast_only && !changed && !m.bar_anim.active && surf.size() == (w, h) {
                return;
            }
        }
        let anim = &mut m.bar_anim;
        let split = 1. - anim.sample().opacity;
        let _ = surf.paint(dev, w, h, |rt| {
            let _ = paint_with_motion(rt, width_dip, height_dip, anim, |rt| {
                state.render_split(dev, rt, width_dip, split)
            });
        });
    }

    fn paint_visible_popups(&mut self) {
        let sys_light = read_system_light_theme();
        if self.settings_win.visible {
            let frame = self.glass_frames.get(&1001);
            let scale = self.monitors[self.settings_win.monitor_idx].display.scale;
            let wd = SettingsPanelState::WIDTH + 32.0;
            let hd = SettingsPanelState::HEIGHT + 32.0;
            let w = (wd as f64 * scale).round() as u32;
            let h = (hd as f64 * scale).round() as u32;
            let dev = &self.dev;
            let prefs = &self.prefs;
            let dark_ink = frame.map(|f| panel_uses_dark_ink(prefs.finish == Finish::Frost, f.luminance, None));
            let state = &mut self.settings_state;
            let anim = &mut self.settings_win.anim;
            let (left, top, right, bottom) = (16., 16., wd - 16., hd - 16.);
            dev.ink.borrow_mut().background = frame.filter(|_| prefs.finish == Finish::Liquid).map(|f| crate::local_ink::Background {
                id: 1001, pixels: f.pixels.clone(), width: f.width, height: f.height,
                bounds: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F { left, top, right, bottom },
            });
            let _ = self.settings_win.surface.paint_cached(dev, w, h, |rt, cache| {
                let lb = frame.and_then(|f| {
                    cache.get_or_upload_glass(rt, 1001, f.generation, f.width, f.height, &f.pixels)
                });
                let _ = paint_with_motion(rt, wd, hd, anim, |rt| {
                    state.render(dev, rt, prefs, sys_light, false, dark_ink, lb.as_ref())
                });
            });
            dev.ink.borrow_mut().background = None;
        }
        if self.bar_win.visible {
            let frame = self.glass_frames.get(&1002);
            let scale = self.monitors[self.bar_win.monitor_idx].display.scale;
            let wd = self.bar_state.width;
            let hd = self.bar_state.height;
            let w = (wd as f64 * scale).round() as u32;
            let h = (hd as f64 * scale).round() as u32;
            let dev = &self.dev;
            let prefs = &self.prefs;
            let dark_ink = frame.map(|f| panel_uses_dark_ink(prefs.finish == Finish::Frost, f.luminance, None));
            self.bar_state.timer_block=self.islands.timer_block(self.bar_win.monitor_idx);
            let state = &mut self.bar_state;
            let anim = &mut self.bar_win.anim;
            let (left, top, right, bottom) = (14., 9., wd - 14., hd - 17.);
            dev.ink.borrow_mut().background = frame.filter(|_| prefs.finish == Finish::Liquid).map(|f| crate::local_ink::Background {
                id: 1002, pixels: f.pixels.clone(), width: f.width, height: f.height,
                bounds: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F { left, top, right, bottom },
            });
            let _ = self.bar_win.surface.paint_cached(dev, w, h, |rt, cache| {
                let lb = frame.and_then(|f| {
                    cache.get_or_upload_glass(rt, 1002, f.generation, f.width, f.height, &f.pixels)
                });
                let _ = paint_with_motion(rt, wd, hd, anim, |rt| {
                    state.render(dev, rt, prefs, sys_light, false, dark_ink, lb.as_ref())
                });
            });
            dev.ink.borrow_mut().background = None;
            self.load_visible_icons();
        }
        if self.picker_win.visible {
            let frame = self.glass_frames.get(&1004);
            let disp = &self.monitors[self.picker_win.monitor_idx].display;
            let w = disp.bounds.width().max(1) as u32;
            let h = disp.bounds.height().max(1) as u32;
            let wd = w as f32 / disp.scale as f32;
            let hd = h as f32 / disp.scale as f32;
            let dev = &self.dev;
            let prefs = &self.prefs;
            let dark_ink = frame.map(|f| panel_uses_dark_ink(prefs.finish == Finish::Frost, f.luminance, None));
            let state = &mut self.picker_state;
            let anim = &mut self.picker_win.anim;
            let (left, top, right, bottom) = ((wd - 900.).max(48.) / 2., (hd - 640.).max(48.) / 2., wd - (wd - 900.).max(48.) / 2., hd - (hd - 640.).max(48.) / 2.);
            dev.ink.borrow_mut().background = frame.filter(|_| prefs.finish == Finish::Liquid).map(|f| crate::local_ink::Background {
                id: 1004, pixels: f.pixels.clone(), width: f.width, height: f.height,
                bounds: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F { left, top, right, bottom },
            });
            let _ = self.picker_win.surface.paint_cached(dev, w, h, |rt, cache| {
                let lb = frame.and_then(|f| {
                    cache.get_or_upload_glass(rt, 1004, f.generation, f.width, f.height, &f.pixels)
                });
                let _ = paint_with_motion(rt, wd, hd, anim, |rt| {
                    state.render_cached(dev, rt, wd, hd, prefs, sys_light, false, dark_ink, lb.as_ref(), Some(cache), self.opts.reduce_motion)
                });
            });
            dev.ink.borrow_mut().background = None;
            self.load_visible_icons();
        }
        if self.gallery_win.visible {
            let frame = self.glass_frames.get(&1005);
            let disp = self.monitors[self.gallery_win.monitor_idx].display.clone();
            let wr = displays::get_window_rect(self.gallery_win.hwnd.0 as isize)
                .unwrap_or(disp.bounds);
            let w = wr.width().max(1) as u32;
            let h = wr.height().max(1) as u32;
            let wd = w as f32 / disp.scale as f32;
            let hd = h as f32 / disp.scale as f32;
            let work_w = disp.work.width() as f64 / disp.scale;
            let work_h = disp.work.height() as f64 / disp.scale;
            let dev = &self.dev;
            let prefs = &self.prefs;
            let dark_ink = frame.map(|f| panel_uses_dark_ink(prefs.finish == Finish::Frost, f.luminance, None));
            let state = &mut self.gallery_state;
            let anim = &mut self.gallery_win.anim;
            let mut thumb_alpha = 1.0f32;
            let _ = self.gallery_win.surface.paint_cached(dev, w, h, |rt, cache| {
                let lb = frame.and_then(|f| {
                    cache.get_or_upload_glass(rt, 1005, f.generation, f.width, f.height, &f.pixels)
                });
                if let Ok(pose) = paint_with_motion(rt, wd, hd, anim, |rt| {
                    state.render(dev, rt, wd, hd, work_w, work_h, prefs, sys_light, false, dark_ink, lb.as_ref())
                }) {
                    thumb_alpha = pose.opacity;
                }
            });
            // Reuse a live thumbnail only while its window identity still matches the slot.
            let dest = self.gallery_win.hwnd.0 as isize;
            if self.thumbnails.len() != self.gallery_state.thumb_slots.len()
                || self.thumbnails.iter().zip(&self.gallery_state.thumb_slots).any(|(thumb, (idx, _))| {
                    self.gallery_state.cards.get(*idx).is_none_or(|c| !thumb.matches(&c.window))
                })
            {
                self.thumbnails.clear();
                for &(card_idx, slot_dip) in &self.gallery_state.thumb_slots {
                    if let Some(card) = self.gallery_state.cards.get(card_idx) {
                        let px_rect = self.gallery_state.thumbnail_pixel_rect(slot_dip, disp.scale);
                        if let Some(t) = WindowThumbnail::attach(dest, &card.window, px_rect, thumb_alpha) {
                            self.thumbnails.push(t);
                        }
                    }
                }
            } else {
                for (thumb, &(_, slot_dip)) in self.thumbnails.iter().zip(self.gallery_state.thumb_slots.iter()) {
                    let px_rect = self.gallery_state.thumbnail_pixel_rect(slot_dip, disp.scale);
                    let _ = thumb.update(px_rect, thumb_alpha);
                }
            }
        }
        if self.context_win.visible {
            let frame = self.glass_frames.get(&1003);
            let scale = self.monitors[self.context_win.monitor_idx].display.scale;
            let (cw, ch) = self.context_state.compute_size(&self.dev);
            let w = (cw as f64 * scale).round().max(1.0) as u32;
            let h = (ch as f64 * scale).round().max(1.0) as u32;
            let dev = &self.dev;
            let prefs = &self.prefs;
            let dark_ink = frame.map(|f| panel_uses_dark_ink(prefs.finish == Finish::Frost, f.luminance, None));
            let state = &mut self.context_state;
            let anim = &mut self.context_win.anim;
            let (left, top, right, bottom) = (12., 12., cw - 12., ch - 12.);
            dev.ink.borrow_mut().background = frame.filter(|_| prefs.finish == Finish::Liquid).map(|f| crate::local_ink::Background {
                id: 1003, pixels: f.pixels.clone(), width: f.width, height: f.height,
                bounds: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F { left, top, right, bottom },
            });
            let _ = self.context_win.surface.paint_cached(dev, w, h, |rt, cache| {
                let lb = frame.and_then(|f| {
                    cache.get_or_upload_glass(rt, 1003, f.generation, f.width, f.height, &f.pixels)
                });
                let _ = paint_with_motion(rt, cw, ch, anim, |rt| {
                    state.render(dev, rt, cw, ch, prefs, sys_light, false, dark_ink, lb.as_ref())
                });
            });
            dev.ink.borrow_mut().background = None;
        }
    }

    fn retire_glass(&mut self, id: SurfaceId) {
        let released = self.glass_frames.remove(&id).is_some();
        if released && id >= 1000 && !self.glass_frames.keys().any(|key| *key >= 1000) {
            // Let composition retire the detached targets before trimming driver caches.
            unsafe { let _ = SetTimer(Some(self.main_hwnd), TIMER_RECLAIM, 180, None); }
        }
        // A quick reopen can reuse this ID before the last capture returns.
        if self.glass_worker.is_busy() {
            self.retired_in_flight.insert(id);
        }
    }

    fn submit_glass_sample(&mut self) {
        if self.activity.paused() || self.glass_worker.is_busy() {
            return;
        }
        self.retired_in_flight.clear();
        let mut jobs = Vec::new();
        let finish = self.prefs.finish;
        for (idx, m) in self.monitors.iter().enumerate() {
            if finish != Finish::Black && m.dock_exposed
                && let Some(wr) = displays::get_window_rect(m.dock_hwnd.0 as isize)
            {
                let (surf_r, dot_r) = m.dock_state.glass_window_rects();
                let s = m.display.scale;
                let strip_h = (self.prefs.icon_size + 22.0) * s;
                let rad = (strip_h * self.prefs.roundness / 200.0).round() as i32;
                let blur = ((if finish == Finish::Frost { 19.0 } else { 4.0 }) * s).round() as i32;
                let strength = if finish == Finish::Liquid { self.prefs.refraction } else { 0.0 };

                for (id_off, r) in [(1u64, surf_r), (2u64, dot_r)] {
                    let bx = PixelRect::new(
                        wr.left + (r.left as f64 * s).round() as i32,
                        wr.top + (r.top as f64 * s).round() as i32,
                        wr.left + (r.right as f64 * s).round() as i32,
                        wr.top + (r.bottom as f64 * s).round() as i32,
                    );
                    if bx.width() >= 4 && bx.height() >= 4 {
                        let margin = if finish == Finish::Liquid {
                            let (l, t, ri, b) = displays::reflection_margin(bx, (5.0 * s).ceil() as i32);
                            GlassInsets { left: l, top: t, right: ri, bottom: b }
                        } else {
                            GlassInsets::default()
                        };
                        let sid = (idx as u64) * 10 + id_off;
                        jobs.push(GlassJob {
                            id: sid,
                            region: GlassRegion {
                                box_rect: bx,
                                side: finish != Finish::Clear && self.prefs.edge.is_side(),
                                radius: rad,
                                blur,
                                strength,
                                material: finish,
                                scale: s,
                                insets: margin,
                            },
                            needs_frame: !self.glass_frames.contains_key(&sid),
                            generation: 1,
                        });
                    }
                }
            }

            // Opaque finishes cannot infer the desktop behind a text-only label from the Dock surface.
            if matches!(finish, Finish::Black | Finish::Frost) && m.dock_exposed
                && m.dock_state.hovered_hit.is_some()
                && let Some(label) = m.dock_state.tooltip_bounds.get()
                && let Some(wr) = displays::get_window_rect(m.dock_hwnd.0 as isize)
            {
                let scale = m.display.scale;
                let px = |v: f32| (f64::from(v) * scale).round() as i32;
                let bounds = PixelRect::new(wr.left + px(label.left), wr.top + px(label.top),
                    wr.left + px(label.right), wr.top + px(label.bottom));
                jobs.push(GlassJob {
                    id: (idx as u64) * 10 + 4,
                    region: GlassRegion {
                        box_rect: bounds, side: false, radius: 0, blur: 0, strength: 0.,
                        material: Finish::Clear, scale, insets: GlassInsets::default(),
                    },
                    needs_frame: m.dock_state.tooltip_dark_ink.is_none(),
                    generation: 1,
                });
            }

            if m.bar_visible && !m.bar_state.solid_backing
                && let Some(bh) = m.bar_hwnd
                && let Some(br) = displays::get_window_rect(bh.0 as isize)
            {
                let s = m.display.scale;
                let sid = (idx as u64) * 10 + 3;
                jobs.push(GlassJob {
                    id: sid,
                    region: GlassRegion {
                        box_rect: br,
                        side: false,
                        radius: 0,
                        blur: 0,
                        strength: 0.,
                        material: Finish::Clear,
                        scale: s,
                        insets: GlassInsets::default(),
                    },
                    needs_frame: !self.glass_frames.contains_key(&sid),
                    generation: 1,
                });
            }
        }

        if matches!(finish, Finish::Liquid | Finish::Frost) {
            if self.settings_win.visible
                && let Some(wr) = displays::get_window_rect(self.settings_win.hwnd.0 as isize)
            {
                let s = self.monitors[self.settings_win.monitor_idx].display.scale;
                let pad = (16.0 * s).round() as i32;
                let bx = PixelRect::new(wr.left + pad, wr.top + pad, wr.right - pad, wr.bottom - pad);
                if bx.width() >= 4 && bx.height() >= 4 {
                    jobs.push(GlassJob {
                        id: 1001,
                        region: GlassRegion {
                            box_rect: bx,
                            side: false,
                            radius: ((9.0 + self.prefs.roundness * 0.165) * s).round() as i32,
                            blur: ((if finish == Finish::Frost { 19.0 } else { 10.0 }) * s).round() as i32,
                            strength: if finish == Finish::Liquid { self.prefs.refraction } else { 0.0 },
                            material: finish,
                            scale: s,
                            insets: GlassInsets::default(),
                        },
                        needs_frame: !self.glass_frames.contains_key(&1001),
                        generation: 1,
                    });
                }
            }

            if self.bar_win.visible
                && let Some(wr) = displays::get_window_rect(self.bar_win.hwnd.0 as isize)
            {
                let s = self.monitors[self.bar_win.monitor_idx].display.scale;
                let bx = PixelRect::new(
                    wr.left + (14.0 * s).round() as i32,
                    wr.top + (9.0 * s).round() as i32,
                    wr.right - (14.0 * s).round() as i32,
                    wr.bottom - (17.0 * s).round() as i32,
                );
                if bx.width() >= 4 && bx.height() >= 4 {
                    jobs.push(GlassJob {
                        id: 1002,
                        region: GlassRegion {
                            box_rect: bx,
                            side: false,
                            radius: ((9.0 + self.prefs.roundness * 0.165) * s).round() as i32,
                            blur: ((if finish == Finish::Frost { 19.0 } else { 10.0 }) * s).round() as i32,
                            strength: if finish == Finish::Liquid { self.prefs.refraction } else { 0.0 },
                            material: finish,
                            scale: s,
                            insets: GlassInsets::default(),
                        },
                        needs_frame: !self.glass_frames.contains_key(&1002),
                        generation: 1,
                    });
                }
            }

            if self.context_win.visible
                && let Some(wr) = displays::get_window_rect(self.context_win.hwnd.0 as isize)
            {
                let s = self.monitors[self.context_win.monitor_idx].display.scale;
                let pad = (12.0 * s).round() as i32;
                let bx = PixelRect::new(wr.left + pad, wr.top + pad, wr.right - pad, wr.bottom - pad);
                if bx.width() >= 4 && bx.height() >= 4 {
                    jobs.push(GlassJob {
                        id: 1003,
                        region: GlassRegion {
                            box_rect: bx,
                            side: false,
                            radius: ((8.0 + self.prefs.roundness * 0.08).min(14.0) * s).round() as i32,
                            blur: ((if finish == Finish::Frost { 19.0 } else { 10.0 }) * s).round() as i32,
                            strength: if finish == Finish::Liquid { self.prefs.refraction } else { 0.0 },
                            material: finish,
                            scale: s,
                            insets: GlassInsets::default(),
                        },
                        needs_frame: !self.glass_frames.contains_key(&1003),
                        generation: 1,
                    });
                }
            }

            if self.picker_win.visible {
                let disp = &self.monitors[self.picker_win.monitor_idx].display;
                let s = disp.scale;
                let bx = picker_glass_rect(disp.bounds,s);
                if bx.width() >= 4 && bx.height() >= 4 {
                    jobs.push(GlassJob {
                        id: 1004,
                        region: GlassRegion {
                            box_rect: bx,
                            side: false,
                            radius: (32.0 * s).round() as i32,
                            blur: ((if finish == Finish::Frost { 19.0 } else { 10.0 }) * s).round() as i32,
                            strength: if finish == Finish::Liquid { self.prefs.refraction } else { 0.0 },
                            material: finish,
                            scale: s,
                            insets: GlassInsets::default(),
                        },
                        needs_frame: !self.glass_frames.contains_key(&1004),
                        generation: 1,
                    });
                }
            }

            if self.gallery_win.visible
                && let Some(wr) = displays::get_window_rect(self.gallery_win.hwnd.0 as isize)
            {
                let s = self.monitors[self.gallery_win.monitor_idx].display.scale;
                let (bx, rad) = match self.gallery_state.mode {
                    GalleryMode::Switch => {
                        let pad = (16.0 * s).round() as i32;
                        (
                            PixelRect::new(wr.left + pad, wr.top + pad, wr.right - pad, wr.bottom - pad),
                            (28.0 * s).round() as i32,
                        )
                    }
                    GalleryMode::Overview => {
                        let wd = wr.width() as f64 / s;
                        let pill_w = (wd - 80.0).clamp(320.0, 560.0);
                        let left = wr.left + ((wd - pill_w) * 0.5 * s).round() as i32;
                        let top = wr.top + (24.0 * s).round() as i32;
                        (
                            PixelRect::new(left, top, left + (pill_w * s).round() as i32, top + (42.0 * s).round() as i32),
                            (21.0 * s).round() as i32,
                        )
                    }
                    _ => {
                        let pad = (12.0 * s).round() as i32;
                        (
                            PixelRect::new(wr.left + pad, wr.top + pad, wr.right - pad, wr.bottom - pad),
                            ((9.0 + self.prefs.roundness * 0.165) * s).round() as i32,
                        )
                    }
                };
                if bx.width() >= 4 && bx.height() >= 4 {
                    jobs.push(GlassJob {
                        id: 1005,
                        region: GlassRegion {
                            box_rect: bx,
                            side: false,
                            radius: rad,
                            blur: ((if finish == Finish::Frost { 19.0 } else { 10.0 }) * s).round() as i32,
                            strength: if finish == Finish::Liquid { self.prefs.refraction } else { 0.0 },
                            material: finish,
                            scale: s,
                            insets: GlassInsets::default(),
                        },
                        needs_frame: !self.glass_frames.contains_key(&1005),
                        generation: 1,
                    });
                }
            }
        }
        self.glass_frames.retain(|id, _| jobs.iter().any(|job| job.id == *id));
        #[cfg(test)]
        resource_lab::sampled(&jobs);
        let _ = self.glass_worker.submit(jobs);
    }

    fn poll_glass_results(&mut self) {
        let Some(batch) = self.glass_worker.try_poll() else {
            return;
        };
        let mut dirty_docks = Vec::new();
        let mut dirty_bars = Vec::new();
        let mut dirty_popups = false;

        for frame in batch.frames {
            if self.retired_in_flight.contains(&frame.id) {
                continue;
            }
            if let Some(pixels) = frame.pixels {
                if !self.first_glass_logged {
                    self.first_glass_logged = true;
                    clock::mark("live-frame", (frame.width * frame.height) as i64);
                }
                if frame.id < 1000 {
                    let mon_idx = (frame.id / 10) as usize;
                    let part = frame.id % 10;
                    if let Some(m) = self.monitors.get_mut(mon_idx) {
                        if part == 4 {
                            let previous = m.dock_state.tooltip_dark_ink;
                            let dark = panel_uses_dark_ink(false, frame.luminance, previous);
                            if m.dock_state.hovered_hit.is_some() && previous != Some(dark) {
                                m.dock_state.tooltip_dark_ink = Some(dark);
                                if !dirty_docks.contains(&mon_idx) { dirty_docks.push(mon_idx); }
                            }
                            continue;
                        }
                        let dark = panel_uses_dark_ink(
                            frame.region.material == Finish::Frost,
                            frame.luminance,
                            match part {
                                1 => m.dock_state.surface_dark_ink,
                                2 => m.dock_state.dot_dark_ink,
                                _ => m.bar_state.dark_ink,
                            },
                        );
                        match part {
                            1 => {
                                m.dock_state.surface_rim.update(&pixels, frame.width, frame.height);
                                m.dock_state.surface_dark_ink = Some(dark);
                                if !dirty_docks.contains(&mon_idx) {
                                    dirty_docks.push(mon_idx);
                                }
                            }
                            2 => {
                                m.dock_state.dot_rim.update(&pixels, frame.width, frame.height);
                                m.dock_state.dot_dark_ink = Some(dark);
                                if !dirty_docks.contains(&mon_idx) {
                                    dirty_docks.push(mon_idx);
                                }
                            }
                            _ => {
                                let same_ink = m.bar_state.dark_ink == Some(dark);
                                m.bar_state.dark_ink = Some(dark);
                                dirty_bars.push((mon_idx, same_ink));
                            }
                        }
                    }
                } else {
                    dirty_popups = true;
                }
                self.glass_gen = self.glass_gen.wrapping_add(1);
                self.glass_frames.insert(
                    frame.id,
                    CachedFrame {
                        generation: self.glass_gen,
                        width: frame.width as u32,
                        height: frame.height as u32,
                        luminance: frame.luminance,
                        pixels,
                    },
                );
            } else {
                self.glass_frames.remove(&frame.id);
            }
        }

        for idx in dirty_docks {
            self.paint_dock(idx);
        }
        for (idx, contrast_only) in dirty_bars {
            self.paint_bar_if_needed(idx, contrast_only);
        }
        if dirty_popups {
            self.paint_visible_popups();
        }

        let next_iv = self.glass_worker.recommended_interval_ms().min(100);
        if next_iv != self.last_glass_interval {
            self.last_glass_interval = next_iv;
            unsafe {
                let _ = SetTimer(Some(self.main_hwnd), TIMER_GLASS, next_iv as u32, None);
            }
        }
    }

    fn clear_menubar_active(&mut self, mon_idx: usize) {
        if let Some(m) = self.monitors.get_mut(mon_idx) {
            let changed = m.bar_state.active_hit.is_some() || m.bar_state.tray_open;
            m.bar_state.active_hit = None;
            m.bar_state.tray_open = false;
            if changed && m.bar_visible {
                self.paint_menu_bar(mon_idx);
            }
        }
    }

    fn finish_close_bar_panel(&mut self) {
        let mon = self.bar_win.monitor_idx;
        let had_menu = self.bar_source_menu_hit.take().is_some();
        self.bar_source_dock_slot = None;
        if self.bar_win.visible { self.catalog_epoch = Default::default(); }
        self.bar_win.hide_and_release();
        self.retire_glass(1002);
        self.bar_state.catalog_items.clear();
        self.bar_state.catalog_icons.clear();
        self.bar_state.catalog_loading = false;
        self.bar_state.start_scroll = 0;
        self.bar_state.networks.clear();
        self.bar_state.tray_items.clear();
        self.bar_state.pending_power = None;
        if had_menu && self.context_source_menu_hit.is_none() {
            self.clear_menubar_active(mon);
        }
    }

    fn close_bar_panel(&mut self) {
        self.finish_close_bar_panel();
    }

    fn begin_close_bar_panel(&mut self) {
        if !self.bar_win.visible || self.bar_win.closing {
            return;
        }
        let mon = self.bar_win.monitor_idx;
        if self.bar_source_menu_hit.take().is_some() && self.context_source_menu_hit.is_none() {
            self.clear_menubar_active(mon);
        }
        self.bar_source_dock_slot = None;
        if self.opts.reduce_motion {
            self.finish_close_bar_panel();
            return;
        }
        let edge = self
            .bar_win
            .anchor
            .map_or(self.prefs.edge, |a| a.origin_edge);
        let ox = self.bar_win.anim.origin_x;
        let oy = self.bar_win.anim.origin_y;
        self.bar_win.closing = true;
        self.bar_win
            .anim
            .play_panel(edge, false, true, 135, 115, 12.0, ox, oy, false);
        self.ensure_anim_timer();
    }

    fn begin_close_settings(&mut self) {
        if !self.settings_win.visible || self.settings_win.closing {
            return;
        }
        if self.opts.reduce_motion {
            self.settings_win.hide_and_release();
            self.retire_glass(1001);
            return;
        }
        let ox = self.settings_win.anim.origin_x;
        let oy = self.settings_win.anim.origin_y;
        self.settings_win.closing = true;
        self.settings_win
            .anim
            .play_panel(self.prefs.edge, false, true, 135, 115, 12.0, ox, oy, false);
        self.ensure_anim_timer();
    }

    fn finish_close_picker(&mut self) {
        let was_open = self.picker_win.visible;
        if was_open {
            self.catalog_epoch = Default::default();
            // Keep the two landing pages and the last visible tiles. GPU resources
            // still die with the surface. Failed loads are retried on next open.
            let p = &self.picker_state;
            let active = if p.desktop_tab { &p.desktop_items } else { &p.app_items };
            let mut warm = HashMap::new();
            let mut bytes = 0;
            let page = DesktopPickerState::PAGE_SIZE;
            for (entry, icon) in p.desktop_items.iter().take(page)
                .chain(p.app_items.iter().take(page))
                .chain(p.hits.iter().filter_map(|(hit, _)| match hit {
                    PickerHit::Tile(i) => active.get(*i),
                    _ => None,
                }))
            {
                if let Some(icon) = icon && !warm.contains_key(&entry.icon_path)
                    && bytes + icon.bgra.len() <= 2 * 1024 * 1024 {
                    bytes += icon.bgra.len();
                    warm.insert(entry.icon_path.clone(), Some(icon.clone()));
                }
            }
            self.picker_icons = warm;
        }
        self.picker_win.hide_and_release();
        if was_open && !self.rails.is_empty() { self.sync_persistent_stage(); }
        self.retire_glass(1004);
        self.picker_state.desktop_items.clear();
        self.picker_state.app_items.clear();
    }

    fn close_picker(&mut self) {
        self.finish_close_picker();
    }

    fn begin_close_picker(&mut self) {
        if !self.picker_win.visible || self.picker_win.closing {
            return;
        }
        if self.opts.reduce_motion {
            self.finish_close_picker();
            return;
        }
        self.picker_win.closing = true;
        self.picker_win.anim.play_picker(false, false);
        self.ensure_anim_timer();
    }

    fn finish_close_gallery(&mut self) {
        unsafe {
            let _ = KillTimer(Some(self.main_hwnd), TIMER_PREVIEW_WATCH);
        }
        self.thumbnails.clear();
        let was_open = self.gallery_win.visible;
        self.gallery_win.hide_and_release();
        if was_open && !self.rails.is_empty() { self.sync_persistent_stage(); }
        self.retire_glass(1005);
        self.gallery_state.cards.clear();
        self.gallery_state.app_groups.clear();
        self.gallery_state.show_app_windows = false;
        self.gallery_state.switch_pill_init = false;
        self.preview_active_id = None;
        self.preview_icon_rect = None;
        self.preview_leave_at = None;
        self.switch_active = false;
        self.switch_pending_groups.clear();
        for m in &mut self.monitors {
            m.dock_state.suppress_tooltip = false;
        }
        self.sync_input_hooks();
    }

    fn close_gallery(&mut self) {
        self.finish_close_gallery();
    }

    fn begin_close_gallery(&mut self) {
        if !self.gallery_win.visible || self.gallery_win.closing {
            return;
        }
        unsafe {
            let _ = KillTimer(Some(self.main_hwnd), TIMER_PREVIEW_WATCH);
        }
        self.preview_leave_at = None;
        for m in &mut self.monitors {
            m.dock_state.suppress_tooltip = false;
        }
        if self.opts.reduce_motion {
            self.finish_close_gallery();
            return;
        }
        self.gallery_win.closing = true;
        self.sync_input_hooks();
        match self.gallery_state.mode {
            GalleryMode::Preview => {
                let ox = self.gallery_win.anim.origin_x;
                let oy = self.gallery_win.anim.origin_y;
                self.gallery_win.anim.play_panel(
                    self.prefs.edge,
                    false,
                    true,
                    115,
                    105,
                    6.0,
                    ox,
                    oy,
                    false,
                );
            }
            GalleryMode::Stage | GalleryMode::Switch | GalleryMode::Overview => {
                self.gallery_win.anim.play_fade(false, 1.0, 95.0, false);
            }
        }
        self.ensure_anim_timer();
    }

    fn finish_close_context_menu(&mut self) {
        let mon = self.context_win.monitor_idx;
        let had_menu = self.context_source_menu_hit.take().is_some();
        self.context_win.hide_and_release();
        self.retire_glass(1003);
        self.context_state.items.clear();
        self.context_state.hovered = None;
        if had_menu && self.bar_source_menu_hit.is_none() {
            self.clear_menubar_active(mon);
        }
    }

    fn close_context_menu(&mut self) {
        self.finish_close_context_menu();
    }

    fn begin_close_context_menu(&mut self) {
        if !self.context_win.visible || self.context_win.closing {
            return;
        }
        let mon = self.context_win.monitor_idx;
        if self.context_source_menu_hit.take().is_some() && self.bar_source_menu_hit.is_none() {
            self.clear_menubar_active(mon);
        }
        if self.opts.reduce_motion {
            self.finish_close_context_menu();
            return;
        }
        let edge = self
            .context_win
            .anchor
            .map_or(self.prefs.edge, |a| a.origin_edge);
        let ox = self.context_win.anim.origin_x;
        let oy = self.context_win.anim.origin_y;
        self.context_win.closing = true;
        self.context_win
            .anim
            .play_panel(edge, false, true, 110, 100, 6.0, ox, oy, false);
        self.ensure_anim_timer();
    }

    fn begin_close_all_popups(&mut self) {
        self.begin_close_settings();
        self.begin_close_bar_panel();
        self.begin_close_picker();
        self.begin_close_gallery();
        self.begin_close_context_menu();
    }

    fn close_all_popups(&mut self) {
        self.settings_win.hide_and_release();
        self.retire_glass(1001);
        self.finish_close_bar_panel();
        self.finish_close_picker();
        self.finish_close_gallery();
        self.finish_close_context_menu();
    }

    /// Exact port of `BarPanel.PanelArea.Locate`.
    fn locate_panel_area(box_rect: PixelRect, edge: DockEdge, center: i32, w: i32, h: i32) -> (i32, i32) {
        let x = match edge {
            DockEdge::Left => box_rect.left,
            DockEdge::Right => box_rect.right - w,
            _ => center - w / 2,
        };
        let y = match edge {
            DockEdge::Top => box_rect.top,
            DockEdge::Bottom => box_rect.bottom - h,
            _ => center - h / 2,
        };
        (
            x.clamp(box_rect.left, (box_rect.right - w).max(box_rect.left)),
            y.clamp(box_rect.top, (box_rect.bottom - h).max(box_rect.top)),
        )
    }

    fn dock_slot_anchor(&self, mon_idx: usize, slot_idx: usize) -> PopupAnchor {
        let m = &self.monitors[mon_idx];
        let wr = displays::get_window_rect(m.dock_hwnd.0 as isize).unwrap_or(m.display.work);
        let strip = m.dock_state.strip_screen_rect(wr, m.display.scale);
        let anchor_rect = m
            .dock_state
            .slot_screen_rect(slot_idx, wr, m.display.scale)
            .unwrap_or(strip);
        PopupAnchor {
            origin_edge: self.prefs.edge,
            anchor_rect,
            strip_rect: strip,
        }
    }

    fn dock_hit_anchor(&self, mon_idx: usize, target: DockHit) -> PopupAnchor {
        let layout = self.monitors[mon_idx].dock_state.layout();
        let slot_idx = layout
            .slots
            .iter()
            .position(|(h, _)| *h == target)
            .unwrap_or(0);
        self.dock_slot_anchor(mon_idx, slot_idx)
    }

    fn menubar_hit_anchor(&self, mon_idx: usize, target: MenuBarHit) -> PopupAnchor {
        let m = &self.monitors[mon_idx];
        let disp = &m.display;
        let width_dip = disp.bounds.width() as f32 / disp.scale as f32;
        let hits = m.bar_state.layout_hits(&self.dev, width_dip);
        let bar_rect = PixelRect::new(
            disp.bounds.left,
            disp.bounds.top,
            disp.bounds.right,
            disp.bounds.top + disp.menu_height(),
        );
        let anchor_rect = hits
            .iter()
            .find(|(h, _, _)| *h == target)
            .map(|(_, r, _)| {
                PixelRect::new(
                    disp.bounds.left + (r.left as f64 * disp.scale).round() as i32,
                    disp.bounds.top + (r.top as f64 * disp.scale).round() as i32,
                    disp.bounds.left + (r.right as f64 * disp.scale).round() as i32,
                    disp.bounds.top + (r.bottom as f64 * disp.scale).round() as i32,
                )
            })
            .unwrap_or_else(|| PixelRect::new(bar_rect.left, bar_rect.top,
                bar_rect.left + disp.px(58.), bar_rect.bottom));
        PopupAnchor {
            origin_edge: DockEdge::Top,
            anchor_rect,
            strip_rect: bar_rect,
        }
    }

    /// Exact port of `BarPanel.Placement.cs:Position()` (`4 DIP` display margin, flush against Dock or
    /// MenuBar, horizontally/vertically centered directly on the trigger button, with `origin_x/y`
    /// aimed at the button!).
    fn place_bar_window(&self, mon_idx: usize, anchor: PopupAnchor, w: i32, h: i32) -> (i32, i32, f32, f32) {
        let disp = &self.monitors[mon_idx].display;
        let area = disp.bounds;
        let margin = disp.px(4.0);
        let mut left = area.left + margin;
        let mut right = area.right - margin;
        let mut bottom = area.bottom - margin;
        let mut top = area.top
            + if anchor.origin_edge != DockEdge::Top && self.prefs.top_bar {
                disp.menu_height() + margin
            } else {
                margin
            };
        match anchor.origin_edge {
            DockEdge::Bottom => bottom = anchor.strip_rect.top,
            DockEdge::Top => top = anchor.strip_rect.bottom,
            DockEdge::Left => left = anchor.strip_rect.right,
            DockEdge::Right => right = anchor.strip_rect.left,
        }
        let box_rect = PixelRect::new(
            left,
            top,
            right.max(left + 1),
            bottom.max(top + 1),
        );
        let px = (anchor.anchor_rect.left + anchor.anchor_rect.right) / 2;
        let py = (anchor.anchor_rect.top + anchor.anchor_rect.bottom) / 2;
        let center = if anchor.origin_edge.is_side() { py } else { px };
        let (x, mut y) = Self::locate_panel_area(box_rect, anchor.origin_edge, center, w, h);
        if anchor.origin_edge == DockEdge::Top && self.islands.expanded_on(mon_idx) {
            let mid = area.left + area.width() / 2;
            if x < mid + disp.px(304.) && x + w > mid - disp.px(304.) {
                y = y.max(area.top + disp.px(224.)).min(bottom - h);
            }
        }
        let ox = ((px - x) as f32 / w.max(1) as f32).clamp(0.05, 0.95);
        let oy = ((py - y) as f32 / h.max(1) as f32).clamp(0.0, 1.0);
        (x, y, ox, oy)
    }

    /// Exact port of `DockWindow.Settings.cs:PositionSettings()` — anchors Settings right adjacent
    /// to the Dock strip (`inset = (3 + 9 + 22 + icon_size - 18) * scale`), NEVER screen center!
    fn place_settings_window(&self, mon_idx: usize, w: i32, h: i32) -> (i32, i32, f32, f32) {
        let disp = &self.monitors[mon_idx].display;
        let menu_h = if self.prefs.top_bar { disp.menu_height() } else { 0 };
        let mut area = PixelRect::new(
            disp.work.left,
            disp.work.top + menu_h,
            disp.work.right,
            disp.work.bottom,
        );
        let edge = self.prefs.edge;
        let outer = edge.boundary(disp.bounds);
        let inset = ((3.0 + 9.0 + 22.0 + self.prefs.icon_size - 18.0) * disp.scale).round() as i32;
        match edge {
            DockEdge::Bottom => area.bottom = (outer - inset).max(area.top + 1),
            DockEdge::Top => area.top = (outer + menu_h + inset).min(area.bottom - 1),
            DockEdge::Left => area.left = (outer + inset).min(area.right - 1),
            DockEdge::Right => area.right = (outer - inset).max(area.left + 1),
        }
        let center = if edge.is_side() {
            (disp.work.top + disp.work.bottom) / 2
        } else {
            (area.left + area.right) / 2
        };
        let (x, y) = Self::locate_panel_area(area, edge, center, w, h);
        let (dx, dy) = edge.direction();
        let ox = if dx == 0 { 0.5 } else { (dx as f32 + 1.0) * 0.5 };
        let oy = if dy == 0 { 0.5 } else { (dy as f32 + 1.0) * 0.5 };
        (x, y, ox, oy)
    }

    fn open_context_menu_anchored(
        &mut self,
        mon_idx: usize,
        anchor: PopupAnchor,
        items: Vec<ContextMenuItem>,
        menu_hit: Option<MenuBarHit>,
    ) {
        if items.is_empty() {
            self.begin_close_context_menu();
            return;
        }
        // Toggle if clicking the exact same MenuBar dropdown again!
        if menu_hit.is_some()
            && self.context_win.visible
            && !self.context_win.closing
            && self.context_source_menu_hit == menu_hit.map(|h| (mon_idx, h))
        {
            self.begin_close_context_menu();
            return;
        }
        self.finish_close_bar_panel();
        self.finish_close_context_menu();
        let mut items = items;
        if menu_hit.is_none() && self.pin_undo.available(clock::tick_ms()) {
            items.insert(0, ContextMenuItem::command("撤销取消固定", ContextAction::UndoUnpin));
        }
        self.context_state.items = items;
        self.context_state.hovered = None;
        self.context_source_menu_hit = menu_hit.map(|h| (mon_idx, h));
        if let Some(hit) = menu_hit
            && let Some(m) = self.monitors.get_mut(mon_idx)
        {
            m.bar_state.active_hit = Some(hit);
            if m.bar_visible {
                self.paint_menu_bar(mon_idx);
            }
        }
        let disp = self.monitors[mon_idx].display.clone();
        let (cw, ch) = self.context_state.compute_size(&self.dev);
        let w = (cw as f64 * disp.scale).round().max(1.0) as i32;
        let h = (ch as f64 * disp.scale).round().max(1.0) as i32;
        let (x, y, ox, oy) = if anchor.origin_edge == DockEdge::Top && menu_hit.is_some() {
            // Left-aligned directly below the clicked MenuBar button (`MenuBar.xaml.cs:PlacementMode.Bottom`)
            let margin = disp.px(4.0);
            let x = anchor
                .anchor_rect
                .left
                .clamp(disp.bounds.left + margin, (disp.bounds.right - w - margin).max(disp.bounds.left + margin));
            let y = (anchor.strip_rect.bottom - disp.px(8.0)).max(disp.bounds.top);
            (x, y, 0.15, 0.0)
        } else {
            self.place_bar_window(mon_idx, anchor, w, h)
        };
        self.context_win.monitor_idx = mon_idx;
        self.context_win.anchor = Some(anchor);
        self.context_win.closing = false;
        self.context_win.surface.set_dpi((disp.scale * 96.0) as f32);
        displays::move_window(self.context_win.hwnd.0 as isize, x, y, Some(w), Some(h));
        if !self.context_win.visible {
            self.context_state.hovered = None;
            self.context_state.hover_motion = Default::default();
        }
        if !self.context_win.visible && matches!(self.prefs.finish, Finish::Liquid | Finish::Frost) {
            self.glass_worker.seed_popup(1003, PixelRect::new(
                x + disp.px(12.), y + disp.px(12.), x + w - disp.px(12.), y + h - disp.px(12.),
            ));
        }
        self.context_win.visible = true;
        self.context_win.anim.play_panel(
            anchor.origin_edge,
            true,
            false,
            185,
            125,
            12.0,
            ox,
            oy,
            self.opts.reduce_motion,
        );
        show_panel(self.context_win.hwnd, false);
        displays::raise_overlay(self.context_win.hwnd.0 as isize);
        self.paint_visible_popups();
        self.submit_glass_sample();
        self.ensure_anim_timer();
    }

    fn commit_pins(&mut self, pins: Vec<SavedPin>) {
        let mut next = self.prefs.clone();
        let mut known: Vec<String> = next.known_windows_pins.clone().unwrap_or_default();
        for imp in &self.imported_pins {
            if !known.iter().any(|k| k == &imp.id) {
                known.push(imp.id.clone());
            }
        }
        next.pins = Some(pins);
        next.known_windows_pins = Some(known);
        self.apply_preferences(next);
        self.last_dock_signature = 0;
        self.rebuild_dock_items(true);
        for i in 0..self.monitors.len() {
            if self.monitors[i].dock_exposed {
                self.paint_dock(i);
            }
        }
    }

    fn open_dock_item_menu(&mut self, mon_idx: usize, slot_idx: usize, item_idx: usize) {
        let Some(item) = self.monitors[mon_idx].dock_state.items.get(item_idx).cloned() else {
            return;
        };
        let anchor = self.dock_slot_anchor(mon_idx, slot_idx);
        let mut menu_items = Vec::new();
        let matched = self.running_apps.iter().find(|a| self.pin_matches_app(&item.id, a));

        if let Some(app) = matched {
            for w in &app.windows {
                let title = if w.title.is_empty() {
                    app.display_name.clone()
                } else {
                    w.title.clone()
                };
                let mut entry = ContextMenuItem::command(title, ContextAction::ActivateWindow(w.handle));
                entry.checked = w.handle == windows_api::foreground_handle();
                menu_items.push(entry);
            }
            if !app.windows.is_empty() {
                menu_items.push(ContextMenuItem::separator());
                if let Some(first) = app.windows.first() {
                    menu_items.push(ContextMenuItem::command(
                        "最小化窗口",
                        ContextAction::MinimizeWindow(first.handle),
                    ));
                }
            }
        }

        menu_items.push(ContextMenuItem::command(
            if matched.is_some() { "打开新窗口" } else { "打开" },
            ContextAction::LaunchItem(item.id.clone()),
        ));
        menu_items.push(ContextMenuItem::command(
            if item.is_pinned { "从 Dock 移除" } else { "固定到 Dock" },
            ContextAction::TogglePin(item.id.clone()),
        ));
        if let Some(path) = self.resolve_item_path(&item.id) {
            menu_items.push(ContextMenuItem::command(
                "在文件夹中显示",
                ContextAction::RevealInExplorer(path),
            ));
        }
        if matched.is_some() {
            menu_items.push(ContextMenuItem::separator());
            menu_items.push(ContextMenuItem::command(
                "关闭全部窗口",
                ContextAction::CloseAllWindows(item.id.clone()),
            ));
        }
        menu_items.push(ContextMenuItem::separator());
        menu_items.push(ContextMenuItem::command("iDock 设置", ContextAction::OpenSettings));
        self.open_context_menu_anchored(mon_idx, anchor, menu_items, None);
    }

    fn resolve_item_path(&self, id: &str) -> Option<String> {
        if let Some(pin) = self.prefs.pins.as_deref().unwrap_or(&[]).iter().find(|p| p.id == id)
            && let Some(ref p) = pin.path
        {
            return Some(p.clone());
        }
        if let Some(imp) = self.imported_pins.iter().find(|w| w.id == id)
            && std::path::Path::new(&imp.target.file_name).exists()
        {
            return Some(imp.target.file_name.clone());
        }
        self.running_apps
            .iter()
            .chain(&self.recent_apps)
            .find(|a| a.id.eq_ignore_ascii_case(id))
            .and_then(|a| a.exe_path.clone())
    }

    fn open_menubar_app_menu(&mut self, mon_idx: usize, heading_idx: usize) {
        let Some(target_win) = self.active_menu_window.clone() else {
            return;
        };
        let Some(top_item) = self
            .active_app_menus
            .iter()
            .filter(|m| !m.separator && !m.label.is_empty())
            .nth(heading_idx)
        else {
            return;
        };
        let items: Vec<ContextMenuItem> = top_item
            .children
            .iter()
            .map(|c| {
                if c.separator {
                    ContextMenuItem::separator()
                } else {
                    let mut parts = c.label.splitn(2, '\t');
                    let label = parts.next().unwrap_or("").to_string();
                    let shortcut = parts.next().map(|s| s.to_string());
                    ContextMenuItem {
                        label,
                        shortcut,
                        checked: c.checked,
                        enabled: c.enabled && c.command_id != 0,
                        separator: false,
                        action: Some(ContextAction::NativeMenuCommand {
                            target_hwnd: target_win.handle,
                            command_id: c.command_id,
                        }),
                    }
                }
            })
            .collect();
        let anchor = self.menubar_hit_anchor(mon_idx, MenuBarHit::AppHeading(heading_idx));
        self.open_context_menu_anchored(mon_idx, anchor, items, Some(MenuBarHit::AppHeading(heading_idx)));
    }

    /// Exact 1:1 port of `src/MenuBar.xaml.cs` click handlers!
    fn handle_menubar_click(&mut self, mon_idx: usize, hit: MenuBarHit) {
        let anchor = self.menubar_hit_anchor(mon_idx, hit);
        match hit {
            MenuBarHit::TrayExpand => {
                let bar = &mut self.monitors[mon_idx].bar_state;
                bar.tray_expanded = !bar.tray_expanded;
                bar.inline_tray = Default::default();
                if bar.tray_expanded {
                    self.sync_inline_tray();
                    self.bg_worker.request_tray_scan();
                }
                self.paint_menu_bar(mon_idx);
            }
            MenuBarHit::TrayIcon(i) => {
                if let Some(item) = self.monitors[mon_idx].bar_state.inline_tray.get(i).cloned() {
                    let r = anchor.anchor_rect;
                    let (x,y) = ((r.left+r.right)/2, (r.top+r.bottom)/2);
                    if let Some(ts) = &self.tray_service && item.target.callable() {
                        ts.prepare_context(&item,r);
                        ts.send_input(&item.target, 0x201, x, y);
                        ts.send_input(&item.target, 0x202, x, y);
                    } else if let Some(reference) = item.uia {
                        thread::spawn(move || { let _ = tray::invoke_uia_tray_item(&reference, false); });
                    }
                }
            }
            MenuBarHit::Home => {
                let mut items = vec![
                    ContextMenuItem::command("Windows 开始菜单", ContextAction::OpenStartFromMenu),
                    ContextMenuItem::command("系统设置", ContextAction::OpenWindowsSettings),
                    ContextMenuItem::command("任务管理器", ContextAction::OpenTaskManager),
                    ContextMenuItem::separator(),
                    ContextMenuItem::command("iDock 控制中心", ContextAction::OpenSettings),
                ];
                let m = &self.monitors[mon_idx];
                let visible = m.bar_state.layout_hits(&self.dev, m.display.bounds.width() as f32 / m.display.scale as f32);
                let mut extra = Vec::new();
                for (key, title) in [(MenuBarHit::Files,"文件"), (MenuBarHit::View,"显示"),
                    (MenuBarHit::Windows,"窗口"), (MenuBarHit::Desktop,"桌面"),
                    (MenuBarHit::Clock,"日历"), (MenuBarHit::Volume,"音量"), (MenuBarHit::Network,"网络"),
                    (MenuBarHit::Search,"搜索"), (MenuBarHit::Tray,"系统托盘")] {
                    if !visible.iter().any(|h| h.0 == key) {
                        extra.push(ContextMenuItem::command(title, ContextAction::HiddenMenu(key)));
                    }
                }
                for (i, title) in m.bar_state.app_headings.iter().enumerate() {
                    let key = MenuBarHit::AppHeading(i);
                    if !visible.iter().any(|h| h.0 == key) {
                        extra.push(ContextMenuItem::command(title, ContextAction::HiddenMenu(key)));
                    }
                }
                if !extra.is_empty() {
                    items.push(ContextMenuItem::separator());
                    items.extend(extra);
                    items.push(ContextMenuItem::separator());
                }
                if !self.opts.preview && !self.opts.probe {
                    items.push(ContextMenuItem::command(
                        if self.guard.is_some() {
                            "恢复 Windows 任务栏"
                        } else {
                            "替换 Windows 任务栏"
                        },
                        ContextAction::ToggleReplacement,
                    ));
                }
                items.push(ContextMenuItem::command("退出 iDock", ContextAction::Quit));
                self.open_context_menu_anchored(mon_idx, anchor, items, Some(MenuBarHit::Home));
            }
            MenuBarHit::CurrentApp => {
                let mut items = Vec::new();
                if let Some(app) = self.running_apps.iter().find(|a| a.active).cloned() {
                    let fg = windows_api::foreground_handle();
                    let cur_win = app
                        .windows
                        .iter()
                        .find(|w| w.handle == fg)
                        .or_else(|| app.windows.first())
                        .cloned();
                    for w in &app.windows {
                        let title = if w.title.is_empty() {
                            app.display_name.clone()
                        } else {
                            w.title.clone()
                        };
                        let mut entry = ContextMenuItem::command(title, ContextAction::ActivateWindow(w.handle));
                        entry.checked = cur_win.as_ref().is_some_and(|cw| cw.handle == w.handle);
                        items.push(entry);
                    }
                    items.push(ContextMenuItem::separator());
                    if let Some(ref exe) = app.exe_path {
                        items.push(ContextMenuItem::command(
                            "在资源管理器中显示",
                            ContextAction::RevealInExplorer(exe.clone()),
                        ));
                    }
                    if let Some(cw) = cur_win {
                        items.push(ContextMenuItem::command(
                            "最小化",
                            ContextAction::MinimizeWindow(cw.handle),
                        ));
                        items.push(ContextMenuItem::command(
                            "关闭窗口",
                            ContextAction::CloseWindow(cw.handle),
                        ));
                    }
                } else {
                    items.push(ContextMenuItem::command("打开桌面菜单", ContextAction::OpenPicker));
                }
                self.open_context_menu_anchored(mon_idx, anchor, items, Some(MenuBarHit::CurrentApp));
            }
            MenuBarHit::Files => {
                let desktop_dir = std::env::var("USERPROFILE")
                    .map(|u| format!("{u}\\Desktop"))
                    .unwrap_or_else(|_| "C:\\".into());
                let docs_dir = std::env::var("USERPROFILE")
                    .map(|u| format!("{u}\\Documents"))
                    .unwrap_or_else(|_| "C:\\".into());
                let items = vec![
                    ContextMenuItem::command("文件资源管理器", ContextAction::LaunchItem("Files".into())),
                    ContextMenuItem::command("桌面文件夹", ContextAction::OpenFolderPath(desktop_dir)),
                    ContextMenuItem::command("文档", ContextAction::OpenFolderPath(docs_dir)),
                    ContextMenuItem::command("回收站", ContextAction::OpenRecycleBin),
                ];
                self.open_context_menu_anchored(mon_idx, anchor, items, Some(MenuBarHit::Files));
            }
            MenuBarHit::View => {
                let mut items = Vec::new();
                for (fin, label) in [
                    (Finish::Liquid, "液态玻璃"),
                    (Finish::Frost, "磨砂玻璃"),
                    (Finish::Black, "曜石黑"),
                    (Finish::Clear, "无界"),
                ] {
                    let mut it = ContextMenuItem::command(label, ContextAction::SetFinish(fin));
                    it.checked = self.prefs.finish == fin;
                    items.push(it);
                }
                items.push(ContextMenuItem::separator());
                items.push(ContextMenuItem::command("显示桌面", ContextAction::ShowDesktop));
                items.push(ContextMenuItem::command("隐藏顶部菜单栏", ContextAction::HideTopBar));
                self.open_context_menu_anchored(mon_idx, anchor, items, Some(MenuBarHit::View));
            }
            MenuBarHit::Windows => {
                let mut items = vec![ContextMenuItem::command("任务视图", ContextAction::OpenTaskView)];
                let fg = windows_api::foreground_handle();
                if !self.running_apps.is_empty() {
                    items.push(ContextMenuItem::separator());
                    for app in &self.running_apps {
                        for w in &app.windows {
                            let title = if w.title.is_empty() {
                                app.display_name.clone()
                            } else {
                                w.title.clone()
                            };
                            let mut it = ContextMenuItem::command(title, ContextAction::ActivateWindow(w.handle));
                            it.checked = w.handle == fg;
                            items.push(it);
                        }
                    }
                }
                self.open_context_menu_anchored(mon_idx, anchor, items, Some(MenuBarHit::Windows));
            }
            MenuBarHit::AppHeading(h_idx) => self.open_menubar_app_menu(mon_idx, h_idx),
            MenuBarHit::Desktop => {
                self.begin_close_bar_panel();
                self.begin_close_context_menu();
                self.open_picker(mon_idx, true);
            }
            MenuBarHit::Search => {
                self.open_bar_panel_anchored(
                    mon_idx,
                    BarPage::Search,
                    anchor,
                    false,
                    Some(MenuBarHit::Search),
                    None,
                );
            }
            MenuBarHit::ControlCenter => {
                self.open_bar_panel_anchored(
                    mon_idx,
                    BarPage::Center,
                    anchor,
                    false,
                    Some(MenuBarHit::ControlCenter),
                    None,
                );
            }
            MenuBarHit::Clock => {
                self.open_bar_panel_anchored(
                    mon_idx,
                    BarPage::Calendar,
                    anchor,
                    false,
                    Some(MenuBarHit::Clock),
                    None,
                );
            }
            MenuBarHit::Volume => {
                self.open_bar_panel_anchored(
                    mon_idx,
                    BarPage::Volume,
                    anchor,
                    false,
                    Some(MenuBarHit::Volume),
                    None,
                );
            }
            MenuBarHit::Network => {
                self.open_bar_panel_anchored(
                    mon_idx,
                    BarPage::Wifi,
                    anchor,
                    false,
                    Some(MenuBarHit::Network),
                    None,
                );
            }
            MenuBarHit::Battery => {
                self.open_bar_panel_anchored(
                    mon_idx,
                    BarPage::Power,
                    anchor,
                    false,
                    Some(MenuBarHit::Battery),
                    None,
                );
            }
            MenuBarHit::Tray => {
                self.open_bar_panel_anchored(
                    mon_idx,
                    BarPage::Tray,
                    anchor,
                    false,
                    Some(MenuBarHit::Tray),
                    None,
                );
            }
        }
    }

    fn execute_context_action(&mut self, mon_idx: usize, action: ContextAction) {
        self.finish_close_context_menu();
        match action {
            ContextAction::ActivateWindow(hwnd) => {
                if let Some(win) = self.find_window_ref(hwnd) {
                    if win.minimized {
                        self.trigger_flight(mon_idx, &win, true);
                    }
                    self.return_to_application(mon_idx);
                    thread::spawn(move || { let _ = windows_api::activate_window(&win); });
                }
            }
            ContextAction::MinimizeWindow(hwnd) => {
                if let Some(win) = self.find_window_ref(hwnd) {
                    self.trigger_flight(mon_idx, &win, false);
                    thread::spawn(move || { let _ = minimize_window(&win); });
                }
            }
            ContextAction::CloseWindow(hwnd) => {
                if let Some(win) = self.find_window_ref(hwnd) {
                    close_in_background(win);
                }
            }
            ContextAction::LaunchItem(id) => {
                let target = if id == "Files" {
                    LaunchTarget::files()
                } else if let Some(imp) = self.imported_pins.iter().find(|w| w.id == id) {
                    imp.target.clone()
                } else if let Some(path) = self.resolve_item_path(&id) {
                    LaunchTarget { file_name: path, argument: None }
                } else {
                    LaunchTarget { file_name: id, argument: None }
                };
                let _ = shell_commands::launch(&target);
            }
            ContextAction::UndoUnpin => {
                let mut pins = windows_pins::merge_pins(
                    self.prefs.pins.as_deref(),
                    self.prefs.known_windows_pins.as_deref(),
                    &self.imported_pins,
                );
                if self.pin_undo.restore(&mut pins, clock::tick_ms()) {
                    self.commit_pins(pins);
                }
            }
            ContextAction::TogglePin(id) => {
                let mut pins = windows_pins::merge_pins(
                    self.prefs.pins.as_deref(),
                    self.prefs.known_windows_pins.as_deref(),
                    &self.imported_pins,
                );
                let is_explorer_id = id == "Files"
                    || id.to_ascii_lowercase().ends_with("\\explorer.exe")
                    || self
                        .running_apps
                        .iter()
                        .any(|a| a.id.eq_ignore_ascii_case(&id) && a.display_name == "文件资源管理器");
                if let Some(pos) = pins.iter().position(|p| {
                    p.id.eq_ignore_ascii_case(&id)
                        || (is_explorer_id && p.id == "Files")
                        || p.path.as_deref().is_some_and(|path| path.eq_ignore_ascii_case(&id))
                }) {
                    self.pin_undo.remove(&mut pins, pos, clock::tick_ms());
                } else if is_explorer_id {
                    pins.push(SavedPin {
                        id: "Files".into(),
                        path: None,
                        folder: false,
                        linked_app: None,
                        package_id: None,
                        separate: false,
                    });
                } else if let Some(path) = self.resolve_item_path(&id) {
                    let folder = std::path::Path::new(&path).is_dir();
                    let pin_id = idock_core::preferences::pin_guid_for_path(&path);
                    if !pins.iter().any(|p| p.id == pin_id) {
                        pins.push(SavedPin {
                            id: pin_id,
                            path: Some(path),
                            folder,
                            linked_app: None,
                            package_id: None,
                            separate: false,
                        });
                    }
                } else if id.starts_with("Win-") || matches!(id.as_str(), "Notes" | "Calculator") {
                    pins.push(SavedPin {
                        id,
                        path: None,
                        folder: false,
                        linked_app: None,
                        package_id: None,
                        separate: false,
                    });
                }
                self.commit_pins(pins);
            }
            ContextAction::RevealInExplorer(path) => {
                let _ = shell_commands::reveal_in_explorer(&path);
            }
            ContextAction::CloseAllWindows(id) => {
                let wins: Vec<WindowRef> = self
                    .running_apps
                    .iter()
                    .filter(|a| self.pin_matches_app(&id, a))
                    .flat_map(|a| a.windows.clone())
                    .collect();
                for w in wins {
                    close_in_background(w);
                }
            }
            ContextAction::OpenSettings => self.open_settings(mon_idx),
            ContextAction::OpenStartFromMenu => {
                let anchor = self.menubar_hit_anchor(mon_idx, MenuBarHit::Home);
                self.open_bar_panel_anchored(
                    mon_idx,
                    BarPage::Start,
                    anchor,
                    false,
                    Some(MenuBarHit::Home),
                    None,
                );
            }
            ContextAction::OpenWindowsSettings => {
                let _ = shell_commands::shell_open("ms-settings:", None);
            }
            ContextAction::OpenTaskManager => {
                let _ = shell_commands::shell_open("taskmgr.exe", None);
            }
            ContextAction::ToggleReplacement => {
                if self.guard.is_some() {
                    self.disable_replacement();
                } else {
                    self.enable_replacement();
                }
            }
            ContextAction::OpenFolderPath(path) => {
                let _ = shell_commands::shell_open(&path, None);
            }
            ContextAction::OpenRecycleBin => {
                let _ = shell_commands::open_recycle_bin();
            }
            ContextAction::SetFinish(fin) => {
                let mut next = self.prefs.clone();
                next.finish = fin;
                self.apply_preferences(next);
            }
            ContextAction::ShowDesktop => {
                let _ = shell_commands::show_desktop();
            }
            ContextAction::HideTopBar => {
                let mut next = self.prefs.clone();
                next.top_bar = false;
                self.apply_preferences(next);
            }
            ContextAction::OpenTaskView => {
                let _ = shell_commands::open_task_view();
            }
            ContextAction::HiddenMenu(hit) => self.handle_menubar_click(mon_idx, hit),
            ContextAction::OpenCenter => {
                let anchor = self.dock_hit_anchor(mon_idx, DockHit::ControlCenter);
                self.open_bar_panel_anchored(
                    mon_idx,
                    BarPage::Center,
                    anchor,
                    true,
                    None,
                    Some(DockHit::ControlCenter),
                );
            }
            ContextAction::OpenPicker => self.open_picker(mon_idx, true),
            ContextAction::ReloadDesktop => self.bg_worker.request_scan(),
            ContextAction::Quit => unsafe { PostQuitMessage(0) },
            ContextAction::NativeMenuCommand { target_hwnd, command_id } => {
                if let Some(win) = self.find_window_ref(target_hwnd) {
                    thread::spawn(move || { let _ = app_menus::invoke_menu_command(&win, command_id); });
                }
            }
        }
    }

    fn find_window_ref(&self, hwnd: isize) -> Option<WindowRef> {
        self.running_apps
            .iter()
            .flat_map(|a| a.windows.iter())
            .find(|w| w.handle == hwnd)
            .cloned()
    }

    fn trigger_flight(&mut self, mon_idx: usize, win: &WindowRef, restore: bool) {
        // Avoid a live DWM thumbnail during a fullscreen mode change.
        if self.opts.reduce_motion || self.monitors.iter().any(|m|
            m.display.handle == win.monitor && windows_api::fullscreen_or_minimized(win.handle, &m.display)
        ) {
            return;
        }
        let m = &self.monitors[mon_idx];
        let Some(wr) = displays::get_window_rect(m.dock_hwnd.0 as isize) else {
            return;
        };
        let slot_idx = m
            .dock_state
            .layout()
            .slots
            .iter()
            .position(|(h, _)| {
                if let DockHit::Item(i) = *h
                    && let Some(it) = m.dock_state.items.get(i)
                {
                    self.running_apps.iter().any(|a| {
                        a.windows.iter().any(|w| w.handle == win.handle)
                            && ((it.id == "Files" && a.display_name == "文件资源管理器")
                                || it.id.eq_ignore_ascii_case(&a.id))
                    })
                } else {
                    false
                }
            })
            .unwrap_or(0);
        if let Some(anchor) = m.dock_state.slot_center_px(slot_idx, wr, m.display.scale) {
            self.flight = FlightOverlay::start(win, &m.display, self.prefs.edge, anchor, restore);
            if self.flight.is_some() {
                self.ensure_anim_timer();
            }
        }
    }

    fn arm_preview_timer(&self, ms: u32) {
        unsafe {
            let _ = SetTimer(Some(self.main_hwnd), TIMER_PREVIEW, ms, None);
        }
    }

    fn on_preview_timer(&mut self) {
        unsafe {
            let _ = KillTimer(Some(self.main_hwnd), TIMER_PREVIEW);
        }
        if !self.prefs.window_previews || self.switch_active {
            return;
        }
        // Never pop hover preview while a modal panel or drag is active (`DockWindow.Previews.cs:CanPreview`)
        if self.settings_win.visible
            || self.bar_win.visible
            || self.picker_win.visible
            || self.context_win.visible
            || self.dock_press.is_some()
            || self.grip_drag.is_some()
        {
            return;
        }
        let pressed = unsafe { GetAsyncKeyState(1) < 0 || GetAsyncKeyState(2) < 0 };
        if pressed {
            return;
        }
        if let Some((mon_idx, slot_idx, item_id)) = self.preview_hover.clone() {
            let cards = self.cards_for_dock_item(&item_id);
            if !cards.is_empty() {
                let heading = self.monitors[mon_idx]
                    .dock_state
                    .items
                    .iter()
                    .find(|i| i.id == item_id)
                    .map(|i| i.display_name.clone())
                    .unwrap_or_else(|| item_id.clone());
                // Compute exact icon anchor including magnification `rise` (`DockWindow.Previews.cs:ShowPreview`)
                let m = &self.monitors[mon_idx];
                let disp = &m.display;
                let wr = displays::get_window_rect(m.dock_hwnd.0 as isize).unwrap_or(disp.work);
                let strip = m.dock_state.strip_screen_rect(wr, disp.scale);
                let slot_r = m
                    .dock_state
                    .slot_screen_rect(slot_idx, wr, disp.scale)
                    .unwrap_or(strip);
                let overflow = if self.opts.reduce_motion || !self.prefs.magnify {
                    0.0
                } else {
                    lens_overflow(self.prefs.icon_size, self.prefs.zoom / 100.0, 0.0)
                };
                let rise = disp.px(6.0).max((overflow * disp.scale).ceil() as i32);
                let cx = (slot_r.left + slot_r.right) / 2;
                let cy = (slot_r.top + slot_r.bottom) / 2;
                let anchor_rect = if self.prefs.edge.is_side() {
                    PixelRect::new(strip.left - rise, cy, strip.right + rise, cy)
                } else {
                    PixelRect::new(cx, strip.top - rise, cx, strip.bottom + rise)
                };
                self.preview_active_id = Some(item_id);
                self.preview_icon_rect = Some(slot_r);
                self.preview_leave_at = None;
                self.monitors[mon_idx].dock_state.suppress_tooltip = true;
                self.open_gallery_anchored(
                    mon_idx,
                    GalleryMode::Preview,
                    heading,
                    cards,
                    anchor_rect,
                    self.prefs.edge,
                );
            }
        } else if self.gallery_win.visible && self.gallery_state.mode == GalleryMode::Preview {
            let mut pt = POINT::default();
            let over_gallery = unsafe { GetCursorPos(&mut pt) }.is_ok()
                && displays::get_window_rect(self.gallery_win.hwnd.0 as isize)
                    .is_some_and(|r| pt.x >= r.left && pt.x < r.right && pt.y >= r.top && pt.y < r.bottom);
            if !over_gallery {
                self.begin_close_gallery();
            }
        }
    }

    /// 50ms hover-preview keep-alive watcher:
    /// Keeps the compact hover preview open while the cursor is over the hovered Dock icon, over
    /// the Preview card itself, or moving through the narrow bridge between them — and smoothly
    /// shrinks + closes it 160ms after the cursor leaves BOTH!
    fn poll_preview_watch(&mut self) {
        if !self.gallery_win.visible || self.gallery_state.mode != GalleryMode::Preview {
            unsafe { let _ = KillTimer(Some(self.main_hwnd), TIMER_PREVIEW_WATCH); }
            return;
        }
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt) }.is_err() {
            return;
        }
        let over_gallery = displays::get_window_rect(self.gallery_win.hwnd.0 as isize)
            .is_some_and(|r| pt.x >= r.left - 4 && pt.x <= r.right + 4 && pt.y >= r.top - 4 && pt.y <= r.bottom + 4);
        let over_icon_or_bridge = if let Some(ir) = self.preview_icon_rect {
            let over_icon = pt.x >= ir.left - 8 && pt.x <= ir.right + 8 && pt.y >= ir.top - 18 && pt.y <= ir.bottom + 8;
            let over_bridge = if let Some(gr) = displays::get_window_rect(self.gallery_win.hwnd.0 as isize) {
                match self.prefs.edge {
                    DockEdge::Bottom => {
                        pt.x >= ir.left.min(gr.left) - 4
                            && pt.x <= ir.right.max(gr.right) + 4
                            && pt.y >= gr.bottom - 4
                            && pt.y <= ir.top + 8
                    }
                    DockEdge::Top => {
                        pt.x >= ir.left.min(gr.left) - 4
                            && pt.x <= ir.right.max(gr.right) + 4
                            && pt.y >= ir.bottom - 8
                            && pt.y <= gr.top + 4
                    }
                    DockEdge::Left => {
                        pt.y >= ir.top.min(gr.top) - 4
                            && pt.y <= ir.bottom.max(gr.bottom) + 4
                            && pt.x >= ir.right - 8
                            && pt.x <= gr.left + 4
                    }
                    DockEdge::Right => {
                        pt.y >= ir.top.min(gr.top) - 4
                            && pt.y <= ir.bottom.max(gr.bottom) + 4
                            && pt.x >= gr.right - 4
                            && pt.x <= ir.left + 8
                    }
                }
            } else {
                false
            };
            over_icon || over_bridge
        } else {
            false
        };

        if over_gallery || over_icon_or_bridge {
            self.preview_leave_at = None;
            // Reverse mid-flight close if cursor re-entered before hide finished!
            if self.gallery_win.closing {
                self.gallery_win.closing = false;
                let ox = self.gallery_win.anim.origin_x;
                let oy = self.gallery_win.anim.origin_y;
                self.gallery_win.anim.play_panel(
                    self.prefs.edge,
                    true,
                    true,
                    115,
                    100,
                    6.0,
                    ox,
                    oy,
                    self.opts.reduce_motion,
                );
                self.ensure_anim_timer();
            }
        } else {
            let now = clock::tick_ms();
            let left_since = *self.preview_leave_at.get_or_insert(now);
            if now - left_since >= 160 {
                self.begin_close_gallery();
            }
        }
    }

    fn cards_for_dock_item(&self, item_id: &str) -> Vec<GalleryCardItem> {
        self.running_apps
            .iter()
            .filter(|a| self.pin_matches_app(item_id, a))
            .flat_map(|app| {
                let cached = self.resolve_app_icon(app);
                app.windows.iter().map(move |w| GalleryCardItem {
                    window: w.clone(),
                    app_name: app.display_name.clone(),
                    icon: cached.clone(),
                    preview: self.stage_preview_cache.get(&stage_key(w)).cloned(),
                })
            })
            .collect()
    }

    fn build_app_groups(&self, monitor: Option<isize>) -> Vec<SwitchAppGroup> {
        let mut out = Vec::new();
        for g in self.window_history.groups(monitor) {
            let mut wins = Vec::new();
            let mut app_name = String::new();
            let mut app_id = String::new();
            let mut icon = None;
            for wid in g {
                if let Some(app) = self
                    .running_apps
                    .iter()
                    .find(|a| a.windows.iter().any(|w| w.handle == wid.handle))
                    && let Some(w) = app.windows.iter().find(|w| w.handle == wid.handle)
                {
                    if app_name.is_empty() {
                        app_name = app.display_name.clone();
                        app_id = app.id.clone();
                        icon = self.resolve_app_icon(app);
                    }
                    wins.push(GalleryCardItem {
                        window: w.clone(),
                        app_name: app.display_name.clone(),
                        icon: icon.clone(),
                        preview: self.stage_preview_cache.get(&stage_key(w)).cloned(),
                    });
                }
            }
            if !wins.is_empty() {
                out.push(SwitchAppGroup {
                    app_id,
                    app_name,
                    icon,
                    windows: wins,
                });
            }
        }
        out
    }

    fn queue_stage_preview_captures(&mut self, i: usize) {
        let groups = &self.rails[i].state.app_groups;
        let mut reqs = Vec::new();
        for grp in groups.iter().take(5) {
            for w in grp.windows.iter().take(2) {
                let h = stage_key(&w.window);
                if !w.window.minimized
                    && w.window.handle != self.fullscreen_return.source
                    && self.stage_retry_at.get(&h).is_none_or(|t| clock::tick_ms() >= *t)
                    && self.stage_preview_pending.insert(h)
                {
                    self.stage_retry_at.insert(h, clock::tick_ms() + 12_000);
                    reqs.push(h);
                }
            }
        }
        if !reqs.is_empty() {
            self.bg_worker.send(BgCmd::CaptureStagePreviews(reqs));
        }
    }

    fn handle_switch_step(&mut self, backward: bool) {
        if !self.switch_active {
            let groups = self.build_app_groups(None);
            if groups.is_empty() {
                return;
            }
            let sizes: Vec<usize> = groups.iter().map(|g| g.windows.len()).collect();
            self.switch_pending_groups = groups;
            self.switch_active = true;
            self.app_cycle = AppCycle::default();
            self.app_cycle.step(&sizes, if backward { -1 } else { 1 });
            // 105ms tap-vs-hold: releasing Alt quickly switches immediately without flashing HUD!
            unsafe {
                let _ = SetTimer(Some(self.main_hwnd), TIMER_SWITCH_HOLD, 105, None);
            }
        } else {
            let groups = if self.gallery_win.visible && self.gallery_state.mode == GalleryMode::Switch {
                &self.gallery_state.app_groups
            } else {
                &self.switch_pending_groups
            };
            if groups.is_empty() {
                return;
            }
            let sizes: Vec<usize> = groups.iter().map(|g| g.windows.len()).collect();
            self.app_cycle.step(&sizes, if backward { -1 } else { 1 });
            if self.gallery_win.visible && self.gallery_state.mode == GalleryMode::Switch {
                let sel = self.app_cycle.app_index.min(self.gallery_state.app_groups.len() - 1);
                self.gallery_state.selected_app = sel;
                self.gallery_state.selected = 0;
                if let Some(grp) = self.gallery_state.app_groups.get(sel) {
                    self.gallery_state.cards = grp.windows.clone();
                }
                self.thumbnails.clear();
                self.paint_visible_popups();
                self.ensure_anim_timer();
            } else {
                self.show_switch_gallery();
            }
        }
    }

    fn handle_switch_window_step(&mut self, delta: isize) {
        if !self.switch_active {
            return;
        }
        if !self.gallery_win.visible || self.gallery_state.mode != GalleryMode::Switch {
            self.show_switch_gallery();
        }
        let sizes: Vec<usize> = self
            .gallery_state
            .app_groups
            .iter()
            .map(|g| g.windows.len())
            .collect();
        if !self.gallery_state.show_app_windows {
            self.gallery_state.show_app_windows = true;
            // Resize HUD vertically to reveal the live App Exposé window thumbnail strip!
            let mon = self.gallery_win.monitor_idx;
            let disp = self.monitors[mon].display.clone();
            let area = disp.work;
            let (sw, sh) = self
                .gallery_state
                .compute_sheet_size(area.width() as f64 / disp.scale, area.height() as f64 / disp.scale);
            let w_px = (sw as f64 * disp.scale).round() as i32;
            let h_px = (sh as f64 * disp.scale).round() as i32;
            let fx = area.left + (area.width() - w_px) / 2;
            let fy = area.top + (area.height() - h_px) / 2;
            displays::move_window(self.gallery_win.hwnd.0 as isize, fx, fy, Some(w_px), Some(h_px));
        } else {
            self.app_cycle.step_window(&sizes, delta);
        }
        let cur_len = self.gallery_state.cards.len().max(1);
        self.gallery_state.selected = self.app_cycle.window_index.min(cur_len - 1);
        self.thumbnails.clear();
        self.paint_visible_popups();
        self.ensure_anim_timer();
    }

    fn show_switch_gallery(&mut self) {
        unsafe { let _ = KillTimer(Some(self.main_hwnd), TIMER_SWITCH_HOLD); }
        if !self.switch_active || self.switch_pending_groups.is_empty() {
            return;
        }
        let groups = std::mem::take(&mut self.switch_pending_groups);
        let sel_app = self.app_cycle.app_index.min(groups.len().saturating_sub(1));
        let cards = groups
            .get(sel_app)
            .map(|g| g.windows.clone())
            .unwrap_or_default();
        self.gallery_state.app_groups = groups;
        self.gallery_state.selected_app = sel_app;
        self.gallery_state.show_app_windows = false;
        self.gallery_state.switch_pill_init = false;
        self.open_gallery(0, GalleryMode::Switch, "切换应用".into(), cards);
        self.gallery_state.selected = 0;
        self.paint_visible_popups();
        self.ensure_anim_timer();
    }

    fn handle_overview_nav(&mut self, delta: isize) {
        if !self.gallery_win.visible || self.gallery_state.mode != GalleryMode::Overview {
            return;
        }
        let len = self.gallery_state.cards.len();
        if len == 0 {
            return;
        }
        let next = (self.gallery_state.selected as isize + delta).rem_euclid(len as isize) as usize;
        self.gallery_state.selected = next;
        self.paint_visible_popups();
    }

    fn handle_dock_drop(&mut self, hdrop: HDROP) {
        let paths = Self::dropped_paths(hdrop);
        self.pin_paths(paths);
    }

    fn dropped_paths(hdrop: HDROP) -> Vec<String> {
        let paths = Self::read_drop_paths(hdrop);
        unsafe { DragFinish(hdrop); }
        paths
    }

    fn read_drop_paths(hdrop: HDROP) -> Vec<String> {
        let count = unsafe { DragQueryFileW(hdrop, u32::MAX, None) };
        let mut paths = Vec::new();
        for i in 0..count {
            let len = unsafe { DragQueryFileW(hdrop, i, None) } as usize;
            if len == 0 || len > 32_768 {
                continue;
            }
            let mut buf = vec![0u16; len + 1];
            let got = unsafe { DragQueryFileW(hdrop, i, Some(&mut buf)) } as usize;
            if got > 0 {
                paths.push(String::from_utf16_lossy(&buf[..got]));
            }
        }
        paths
    }

    fn pin_paths(&mut self, paths: Vec<String>) {
        if paths.is_empty() {
            return;
        }
        let mut pins = windows_pins::merge_pins(
            self.prefs.pins.as_deref(),
            self.prefs.known_windows_pins.as_deref(),
            &self.imported_pins,
        );
        let intents = classify_drop_paths(&paths, pins.len());
        let mut changed = false;
        for path in intents.pin_paths {
            let pin_id = idock_core::preferences::pin_guid_for_path(&path);
            if !pins.iter().any(|p| {
                p.id == pin_id
                    || p.path.as_deref().is_some_and(|x| x.eq_ignore_ascii_case(&path))
            }) {
                pins.push(SavedPin {
                    id: pin_id,
                    path: Some(path),
                    folder: false,
                    linked_app: None,
                    package_id: None,
                    separate: false,
                });
                changed = true;
            }
        }
        for folder_path in intents.stack_folder_paths {
            let pin_id = idock_core::preferences::pin_guid_for_path(&folder_path);
            if !pins.iter().any(|p| {
                p.id == pin_id
                    || p.path.as_deref().is_some_and(|x| x.eq_ignore_ascii_case(&folder_path))
            }) {
                pins.push(SavedPin {
                    id: pin_id,
                    path: Some(folder_path),
                    folder: true,
                    linked_app: None,
                    package_id: None,
                    separate: false,
                });
                changed = true;
            }
        }
        if changed {
            self.commit_pins(pins);
        }
    }

    fn open_settings(&mut self, mon_idx: usize) {
        if self.settings_win.visible && !self.settings_win.closing && self.settings_win.monitor_idx == mon_idx {
            self.begin_close_settings();
            return;
        }
        let reversing = self.settings_win.visible && self.settings_win.closing;
        self.finish_close_bar_panel();
        self.finish_close_picker();
        self.finish_close_context_menu();
        self.finish_close_gallery();
        let disp = self.monitors[mon_idx].display.clone();
        let w = ((SettingsPanelState::WIDTH + 32.0) as f64 * disp.scale).round() as i32;
        let h = ((SettingsPanelState::HEIGHT + 32.0) as f64 * disp.scale).round() as i32;
        let (x, y, ox, oy) = self.place_settings_window(mon_idx, w, h);
        self.settings_win.monitor_idx = mon_idx;
        self.settings_win.closing = false;
        self.settings_win.surface.set_dpi((disp.scale * 96.0) as f32);
        displays::move_window(self.settings_win.hwnd.0 as isize, x, y, Some(w), Some(h));
        if !reversing {
            self.settings_state.switches.clear();
            self.settings_state.tab_position = None;
        }
        if !self.settings_win.visible {
            self.settings_state.hovered = None;
            self.settings_state.hover_motion = Default::default();
        }
        if !self.settings_win.visible && matches!(self.prefs.finish, Finish::Liquid | Finish::Frost) {
            self.glass_worker.seed_popup(1001, PixelRect::new(
                x + disp.px(16.), y + disp.px(16.), x + w - disp.px(16.), y + h - disp.px(16.),
            ));
        }
        self.settings_win.visible = true;
        self.settings_win.anim.play_panel(
            self.prefs.edge,
            true,
            reversing,
            215,
            135,
            16.0,
            ox,
            oy,
            self.opts.reduce_motion,
        );
        show_panel(self.settings_win.hwnd, false);
        displays::raise_overlay(self.settings_win.hwnd.0 as isize);
        self.paint_visible_popups();
        self.submit_glass_sample();
        self.ensure_anim_timer();
        self.update_pointer_timer();
    }

    fn open_bar_panel(&mut self, mon_idx: usize, page: BarPage, from_dock: bool) {
        let dock_hit = match page {
            BarPage::Start => DockHit::Start,
            BarPage::Overflow => DockHit::Overflow,
            _ => DockHit::ControlCenter,
        };
        let anchor = if from_dock {
            self.dock_hit_anchor(mon_idx, dock_hit)
        } else {
            let mh = match page {
                BarPage::Calendar => MenuBarHit::Clock,
                BarPage::Volume => MenuBarHit::Volume,
                BarPage::Wifi => MenuBarHit::Network,
                BarPage::Power => MenuBarHit::Battery,
                BarPage::Tray => MenuBarHit::Tray,
                BarPage::Search => MenuBarHit::Search,
                BarPage::Start => MenuBarHit::Home,
                _ => MenuBarHit::ControlCenter,
            };
            self.menubar_hit_anchor(mon_idx, mh)
        };
        self.open_bar_panel_anchored(
            mon_idx,
            page,
            anchor,
            from_dock,
            None,
            if from_dock { Some(dock_hit) } else { None },
        );
    }

    fn open_bar_panel_anchored(
        &mut self,
        mon_idx: usize,
        page: BarPage,
        anchor: PopupAnchor,
        from_dock: bool,
        menu_hit: Option<MenuBarHit>,
        dock_hit: Option<DockHit>,
    ) {
        // Clicking the same button while open smoothly toggles it closed!
        let same_menu = menu_hit.is_some() && self.bar_source_menu_hit == menu_hit.map(|h| (mon_idx, h));
        let same_dock = dock_hit.is_some() && self.bar_source_dock_slot == dock_hit.map(|h| (mon_idx, h));
        if self.bar_win.visible
            && !self.bar_win.closing
            && self.bar_win.monitor_idx == mon_idx
            && self.bar_state.page == page
            && (same_menu || same_dock || (menu_hit.is_none() && dock_hit.is_none()))
        {
            self.begin_close_bar_panel();
            return;
        }

        let retargeting = self.bar_win.visible && !self.bar_win.closing;
        let reversing = self.bar_win.visible && self.bar_win.closing;
        // Clear previous MenuBar highlight if switching triggers
        if let Some((prev_mon, _)) = self.bar_source_menu_hit.take() {
            self.clear_menubar_active(prev_mon);
        }
        self.settings_win.hide_and_release();
        self.retire_glass(1001);
        self.finish_close_picker();
        self.finish_close_context_menu();
        self.finish_close_gallery();

        self.bar_source_menu_hit = menu_hit.map(|h| (mon_idx, h));
        self.bar_source_dock_slot = dock_hit.map(|h| (mon_idx, h));
        if let Some(mh) = menu_hit
            && let Some(m) = self.monitors.get_mut(mon_idx)
        {
            m.bar_state.active_hit = Some(mh);
            m.bar_state.tray_open = mh == MenuBarHit::Tray;
            if m.bar_visible {
                self.paint_menu_bar(mon_idx);
            }
        }

        if self.bar_state.page != page {
            self.bar_state.hovered = None;
            self.bar_state.hover_motion = Default::default();
        }
        if page == BarPage::Search {
            self.bar_state.content_anim.active = false;
        }
        self.catalog_epoch = Default::default();
        self.bar_state.catalog_icons.clear();
        self.bar_state.page = page;
        self.bar_state.from_dock = from_dock;
        self.bar_state.pending_power = None;
        self.bar_state.start_scroll = 0;
        let display = &self.monitors[mon_idx].display;
        self.bar_state.width = if page == BarPage::Search {
            (display.bounds.width() as f32 / display.scale as f32 - 24.).clamp(360., 624.)
        } else if page == BarPage::Start {
            412.0
        } else {
            366.0
        };
        self.bar_state.height = match page {
            BarPage::Volume => 150.0,
            BarPage::Power => 140.0,
            BarPage::Calendar => 440.0,
            BarPage::Start => 532.0,
            BarPage::Search => (display.bounds.height() as f32 / display.scale as f32 - 70.).clamp(215., 464.),
            BarPage::Tray => 280.0,
            BarPage::Wifi => 420.0,
            _ => 420.0,
        };

        // ZERO synchronous disk/COM/WLAN calls on the UI thread!
        if page == BarPage::Center || page == BarPage::Volume {
            self.bg_worker.send(BgCmd::ReadAudio);
        }
        if matches!(page, BarPage::Start | BarPage::Search) {
            self.bar_state.search.clear();
            self.bar_state.search.focus_caret(clock::tick_ms());
            self.bar_state.search.placeholder = if page == BarPage::Search { "搜索应用、桌面、文件和设置" } else { "搜索应用" }.into();
            if page == BarPage::Search {
                self.bar_state.search_tab = 0;
                self.bar_state.search_selected = 0;
                self.bar_state.catalog_items = self.cached_programs.clone();
                self.bar_state.catalog_loading = true;
                self.bg_worker.send(BgCmd::ScanSearch(std::sync::Arc::downgrade(&self.catalog_epoch)));
            } else if !self.cached_programs.is_empty() {
                self.bar_state.catalog_items = self.cached_programs.clone();
                self.bar_state.catalog_loading = false;
            } else {
                self.bar_state.catalog_items.clear();
                self.bar_state.catalog_loading = true;
                self.bg_worker.send(BgCmd::ScanStartCatalog(std::sync::Arc::downgrade(&self.catalog_epoch)));
            }
        } else if matches!(page, BarPage::Folder | BarPage::Overflow) {
            self.bar_state.catalog_loading = false;
        } else if page == BarPage::Wifi {
            self.bar_state.wifi_loading = true;
            self.bg_worker.send(BgCmd::ScanWifi(false));
        } else if page == BarPage::Tray {
            self.bar_state.tray_loading = true;
            self.bar_state.tray_needs_overflow = false;
            if let Some(ref ts) = self.tray_service {
                self.bar_state.tray_items = ts.snapshot();
                ts.discover_message_only();
            } else {
                self.bar_state.tray_items.clear();
            }
            // Always scan Explorer UIA + NotifyIconSettings so ALL Windows tray apps appear!
            self.bg_worker.request_tray_scan();
        }

        let disp = self.monitors[mon_idx].display.clone();
        let w = (self.bar_state.width as f64 * disp.scale).round() as i32;
        let h = (self.bar_state.height as f64 * disp.scale).round() as i32;
        let (x, y, ox, oy) = if page == BarPage::Search {
            (disp.bounds.left + (disp.bounds.width() - w) / 2, disp.bounds.top + (disp.bounds.height() - h) * 2 / 5, 0.5, 0.5)
        } else { self.place_bar_window(mon_idx, anchor, w, h) };
        self.bar_win.monitor_idx = mon_idx;
        self.bar_win.anchor = Some(anchor);
        self.bar_win.closing = false;
        self.bar_win.surface.set_dpi((disp.scale * 96.0) as f32);
        displays::move_window(self.bar_win.hwnd.0 as isize, x, y, Some(w), Some(h));
        if !self.bar_win.visible {
            self.bar_state.hovered = None;
            self.bar_state.hover_motion = Default::default();
        }
        if !self.bar_win.visible && matches!(self.prefs.finish, Finish::Liquid | Finish::Frost) {
            self.glass_worker.seed_popup(1002, PixelRect::new(
                x + disp.px(14.), y + disp.px(9.), x + w - disp.px(14.), y + h - disp.px(17.),
            ));
        }
        self.bar_win.visible = true;
        if !retargeting || reversing {
            self.bar_win.anim.play_panel(
                anchor.origin_edge,
                true,
                reversing,
                210,
                130,
                16.0,
                ox,
                oy,
                self.opts.reduce_motion,
            );
        } else {
            self.bar_win.anim.origin_x = ox;
            self.bar_win.anim.origin_y = oy;
        }
        show_panel(self.bar_win.hwnd, true);
        displays::raise_overlay(self.bar_win.hwnd.0 as isize);
        self.paint_visible_popups();
        if matches!(page, BarPage::Start | BarPage::Search) { self.focus_search_edit(true); }
        self.submit_glass_sample();
        self.ensure_anim_timer();
        self.update_pointer_timer();
    }

    fn open_picker(&mut self, mon_idx: usize, desktop_tab: bool) {
        if self.picker_win.visible && !self.picker_win.closing {
            self.begin_close_picker();
            return;
        }
        self.settings_win.hide_and_release();
        self.retire_glass(1001);
        self.finish_close_bar_panel();
        self.finish_close_context_menu();
        self.finish_close_gallery();
        self.picker_state.desktop_tab = desktop_tab;
        self.picker_state.page = 0;
        self.picker_state.selected = 0;
        self.picker_state.search.clear();
        self.picker_state.search.focus_caret(clock::tick_ms());
        let restore = |entry: &CatalogEntry| {
            (entry.clone(), self.picker_icons.get(&entry.icon_path).cloned().flatten())
        };
        if self.picker_state.desktop_items.is_empty() {
            self.picker_state.desktop_items = self.cached_desktop.iter().map(restore).collect();
        }
        if self.picker_state.app_items.is_empty() {
            self.picker_state.app_items = self.cached_programs.iter().map(restore).collect();
        }
        // Reconcile with the shell asynchronously, without blanking warm icons.
        self.scan_picker();

        let disp = self.monitors[mon_idx].display.clone();
        self.picker_win.monitor_idx = mon_idx;
        self.picker_win.closing = false;
        self.picker_win.surface.set_dpi((disp.scale * 96.0) as f32);
        displays::move_window(
            self.picker_win.hwnd.0 as isize,
            disp.bounds.left,
            disp.bounds.top,
            Some(disp.bounds.width()),
            Some(disp.bounds.height()),
        );
        self.rails[mon_idx].hide();
        if !self.picker_win.visible {
            self.picker_state.hovered = None;
            self.picker_state.hover_motion = Default::default();
        }
        if !self.picker_win.visible && matches!(self.prefs.finish, Finish::Liquid | Finish::Frost) {
            self.glass_worker.seed_popup(1004, picker_glass_rect(disp.bounds, disp.scale));
        }
        self.picker_win.visible = true;
        self.picker_win.anim.play_picker(true, self.opts.reduce_motion);
        show_panel(self.picker_win.hwnd, true);
        displays::raise_overlay(self.picker_win.hwnd.0 as isize);
        self.paint_visible_popups();
        self.focus_picker_search(true);
        self.submit_glass_sample();
        self.ensure_anim_timer();
        self.sync_input_hooks();
    }

    fn focus_search_edit(&self, clear: bool) {
        #[cfg(test)]
        if resource_lab::passive() { return; }
        if matches!(self.bar_state.page, BarPage::Start | BarPage::Search) && let Some(edit) = self.search_edit {
            let scale = self.monitors[self.bar_win.monitor_idx].display.scale as f32;
            let sr = self.bar_state.search_rect;
            let x = crate::widgets::search_caret_x(&self.dev, sr, &self.bar_state.search);
            crate::picker_edit::focus(edit, (x * scale).round() as i32,
                ((sr.bottom - 3.) * scale).round() as i32, clear);
            let search = &self.bar_state.search;
            if !search.composing {
                crate::picker_edit::place_caret(edit, search.text.chars().take(search.caret).map(char::len_utf16).sum());
            }
        }
    }

    fn focus_picker_search(&self, clear: bool) {
        #[cfg(test)]
        if resource_lab::passive() { return; }
        if let Some(edit) = self.picker_edit {
            let scale = self.monitors[self.picker_win.monitor_idx].display.scale as f32;
            let sr = self.picker_state.search_rect;
            crate::picker_edit::focus(edit, (crate::widgets::search_caret_x(&self.dev, sr, &self.picker_state.search) * scale).round() as i32,
                ((sr.bottom - 3.0) * scale).round() as i32, clear);
        }
    }

    fn open_gallery(&mut self, mon_idx: usize, mode: GalleryMode, heading: String, cards: Vec<GalleryCardItem>) {
        self.open_gallery_anchored(mon_idx, mode, heading, cards, PixelRect::default(), self.prefs.edge);
    }

    /// Exact port of `WindowGallery.xaml.cs:Present()` + `Render()`:
    /// - `Overview` is full-screen;
    /// - `Preview` and `Switch` use compact popup HWNDs tightly fitted to their glass sheet!
    /// - `Preview` anchors `6px` above/below/beside the hovered Dock icon, NEVER steals focus
    ///   (`SW_SHOWNOACTIVATE` + `MA_NOACTIVATE`), and arms `TIMER_PREVIEW_WATCH` (`50ms`)!
    fn open_gallery_anchored(
        &mut self,
        mon_idx: usize,
        mode: GalleryMode,
        heading: String,
        cards: Vec<GalleryCardItem>,
        anchor: PixelRect,
        edge: DockEdge,
    ) {
        self.thumbnails.clear();
        if cards.is_empty() {
            self.finish_close_gallery();
            return;
        }
        let was_open_same_mode = self.gallery_win.visible && !self.gallery_win.closing && self.gallery_state.mode == mode;
        self.gallery_state.mode = mode;
        self.gallery_state.heading = heading;
        self.gallery_state.cards = cards;
        self.gallery_state.selected = 0;
        self.gallery_state.page = 0;

        let disp = self.monitors[mon_idx].display.clone();
        let area = disp.work;
        let work_w = area.width() as f64 / disp.scale;
        let work_h = area.height() as f64 / disp.scale;
        let full = mode == GalleryMode::Overview;
        let (w_px, h_px) = if full {
            (disp.bounds.width(), disp.bounds.height())
        } else {
            let (sw, sh) = self.gallery_state.compute_sheet_size(work_w, work_h);
            (
                (sw as f64 * disp.scale).round().max(120.0) as i32,
                (sh as f64 * disp.scale).round().max(80.0) as i32,
            )
        };
        let mut x = area.left + (area.width() - w_px) / 2;
        let mut y = area.top + (area.height() - h_px) / 2;
        if mode == GalleryMode::Preview {
            let gap = disp.px(6.0);
            x = match edge {
                DockEdge::Left => anchor.right + gap,
                DockEdge::Right => anchor.left - w_px - gap,
                _ => (anchor.left + anchor.right - w_px) / 2,
            };
            y = match edge {
                DockEdge::Top => anchor.bottom + gap,
                DockEdge::Bottom => anchor.top - h_px - gap,
                _ => (anchor.top + anchor.bottom - h_px) / 2,
            };
        }
        let (fx, fy) = if full {
            (disp.bounds.left, disp.bounds.top)
        } else {
            (
                x.clamp(area.left, (area.right - w_px).max(area.left)),
                y.clamp(area.top, (area.bottom - h_px).max(area.top)),
            )
        };

        self.gallery_win.monitor_idx = mon_idx;
        self.gallery_win.closing = false;
        self.gallery_win.surface.set_dpi((disp.scale * 96.0) as f32);
        displays::move_window(self.gallery_win.hwnd.0 as isize, fx, fy, Some(w_px), Some(h_px));
        self.rails[mon_idx].hide();
        if !self.gallery_win.visible {
            self.gallery_state.hovered = None;
            self.gallery_state.hover_motion = Default::default();
        }
        self.gallery_win.visible = true;

        if !was_open_same_mode {
            match mode {
                GalleryMode::Preview => {
                    let ox = (((anchor.left + anchor.right) / 2 - fx) as f32 / w_px.max(1) as f32).clamp(0.1, 0.9);
                    let oy = match edge {
                        DockEdge::Bottom => 1.0,
                        DockEdge::Top => 0.0,
                        _ => 0.5,
                    };
                    self.gallery_win.anim.play_panel(
                        edge,
                        true,
                        false,
                        175,
                        110,
                        12.0,
                        ox,
                        oy,
                        self.opts.reduce_motion,
                    );
                }
                GalleryMode::Stage | GalleryMode::Switch | GalleryMode::Overview => {
                    self.gallery_win
                        .anim
                        .play_fade(true, 0.65, 85.0, self.opts.reduce_motion);
                }
            }
        }

        let activate = mode == GalleryMode::Overview;
        unsafe {
            let _ = ShowWindow(
                self.gallery_win.hwnd,
                if activate { SW_SHOW } else { SW_SHOWNOACTIVATE },
            );
            if activate {
                let _ = SetForegroundWindow(self.gallery_win.hwnd);
            }
        }
        displays::raise_overlay(self.gallery_win.hwnd.0 as isize);
        self.paint_visible_popups();
        self.submit_glass_sample();
        self.ensure_anim_timer();
        self.sync_input_hooks();

        if mode == GalleryMode::Preview {
            unsafe {
                let _ = SetTimer(Some(self.main_hwnd), TIMER_PREVIEW_WATCH, 50, None);
            }
        } else {
            unsafe {
                let _ = KillTimer(Some(self.main_hwnd), TIMER_PREVIEW_WATCH);
            }
        }
    }

    fn scan_picker(&mut self) {
        self.catalog_epoch = Default::default();
        self.bg_worker.send(BgCmd::ScanPickerCatalog(std::sync::Arc::downgrade(&self.catalog_epoch)));
    }

    fn load_visible_icons(&mut self) {
        if self.catalog_busy {
            return;
        }
        let mut missing = Vec::new();
        let mut request = |entry: &CatalogEntry, cached: bool| {
            if !cached && !entry.is_folder && !entry.icon_path.is_empty()
                && !missing.contains(&entry.icon_path)
            {
                missing.push(entry.icon_path.clone());
            }
            missing.len() == 16
        };
        if self.picker_win.visible && !self.picker_win.closing {
            let picker = &self.picker_state;
            let items = if picker.desktop_tab { &picker.desktop_items } else { &picker.app_items };
            for (hit, _) in &picker.hits {
                if let PickerHit::Tile(i) = hit
                    && let Some((entry, icon)) = items.get(*i)
                    && request(entry, icon.is_some() || self.picker_icons.contains_key(&entry.icon_path))
                {
                    break;
                }
            }
        } else if self.bar_win.visible && !self.bar_win.closing {
            for (hit, _) in &self.bar_state.hits {
                if let BarHit::CatalogItem(i) = hit
                    && let Some(entry) = self.bar_state.catalog_items.get(*i)
                    && request(entry, self.bar_state.catalog_icons.contains_key(&entry.icon_path))
                {
                    break;
                }
            }
        }
        if !missing.is_empty() {
            self.catalog_busy = true;
            self.bg_worker.send(BgCmd::LoadCatalogIcons(
                std::sync::Arc::downgrade(&self.catalog_epoch), missing,
            ));
        }
    }

    fn handle_dock_click(&mut self, mon_idx: usize, slot_idx: usize, hit: DockHit) {
        let now_ms = clock::tick_ms();
        self.monitors[mon_idx].dock_state.trigger_bounce(slot_idx, now_ms);
        self.ensure_anim_timer();
        let anchor = self.dock_slot_anchor(mon_idx, slot_idx);

        match hit {
            DockHit::Start => {
                let shift = unsafe { GetAsyncKeyState(0x10) < 0 };
                if shift {
                    self.begin_close_all_popups();
                    let _ = shell_commands::open_windows_start();
                } else {
                    self.open_bar_panel_anchored(
                        mon_idx,
                        BarPage::Start,
                        anchor,
                        true,
                        None,
                        Some(DockHit::Start),
                    );
                }
            }
            DockHit::Launchpad => self.open_picker(mon_idx, true),
            DockHit::Search => self.open_bar_panel_anchored(
                mon_idx, BarPage::Search, anchor, true, None, Some(DockHit::Search),
            ),
            DockHit::TaskView => {
                self.begin_close_all_popups();
                let _ = shell_commands::open_task_view();
            }
            DockHit::RecycleBin => {
                self.begin_close_all_popups();
                let _ = shell_commands::open_recycle_bin();
            }
            DockHit::Clock | DockHit::ControlCenter => {
                self.open_bar_panel_anchored(
                    mon_idx,
                    if hit == DockHit::Clock { BarPage::Calendar } else { BarPage::Tray },
                    anchor,
                    true,
                    None,
                    Some(hit),
                );
            }
            DockHit::Overflow => {
                let layout = self.monitors[mon_idx].dock_state.layout();
                self.bar_state.catalog_items = self.monitors[mon_idx].dock_state.items[layout.visible_items..]
                    .iter()
                    .map(|it| programs::CatalogEntry {
                        id: it.id.clone(),
                        label: it.display_name.clone(),
                        target_path: it.id.clone(),
                        arguments: None,
                        icon_path: it.id.clone(),
                        is_folder: it.kind == DockItemKind::Stack,
                    })
                    .collect();
                self.open_bar_panel_anchored(
                    mon_idx,
                    BarPage::Overflow,
                    anchor,
                    true,
                    None,
                    Some(DockHit::Overflow),
                );
            }
            DockHit::Item(i) => {
                if let Some(item) = self.monitors[mon_idx].dock_state.items.get(i).cloned() {
                    self.activate_or_launch_item(mon_idx, slot_idx, &item);
                }
            }
            DockHit::SizeGrip => {}
        }
    }

    /// Exact port of `DockWindow.Pins.cs:ActivatePin()`!
    /// Handles: Ctrl+Click reveal, Alt+Click minimize with `FlightOverlay`, multi-window chooser
    /// glass menu right above the icon, `windows_click` active-window minimize toggle, minimized
    /// restore with `FlightOverlay`, folder stack popup anchored above icon, and `ReturnToApplication`!
    fn activate_or_launch_item(&mut self, mon_idx: usize, slot_idx: usize, item: &DockIconItem) {
        let anchor = self.dock_slot_anchor(mon_idx, slot_idx);
        let ctrl = unsafe { GetAsyncKeyState(0x11) < 0 };
        let alt = unsafe { GetAsyncKeyState(0x12) < 0 };
        if ctrl
            && let Some(path) = self.resolve_item_path(&item.id)
        {
            self.begin_close_all_popups();
            let _ = shell_commands::reveal_in_explorer(&path);
            return;
        }
        if item.kind == DockItemKind::Stack {
            if let Some(pin) = self.prefs.pins.as_deref().unwrap_or(&[]).iter().find(|p| p.id == item.id)
                && let Some(ref path) = pin.path
            {
                self.bar_state.catalog_items = programs::list_folder_items(std::path::Path::new(path), false);
                self.open_bar_panel_anchored(
                    mon_idx,
                    BarPage::Folder,
                    anchor,
                    true,
                    None,
                    Some(DockHit::Item(slot_idx)),
                );
            }
            return;
        }

        self.begin_close_all_popups();

        // Check running app first
        if let Some(app) = self
            .running_apps
            .iter()
            .find(|a| self.pin_matches_app(&item.id, a))
            .cloned()
        {
            if !app.windows.is_empty() {
                let from = self.pressed_from_hwnd.take().unwrap_or_else(windows_api::foreground_handle);
                let mon_handle = self.monitors[mon_idx].display.handle;
                let selected = app
                    .windows
                    .iter()
                    .find(|w| w.handle == from)
                    .or_else(|| app.windows.iter().find(|w| w.monitor == mon_handle && !w.minimized))
                    .or_else(|| app.windows.first())
                    .cloned()
                    .unwrap();

                if alt && !selected.minimized {
                    self.trigger_flight(mon_idx, &selected, false);
                    thread::spawn(move || { let _ = minimize_window(&selected); });
                    return;
                }
                if app.windows.len() > 1 && (self.prefs.windows_click || selected.handle == from) {
                    let mut choices: Vec<ContextMenuItem> = app
                        .windows
                        .iter()
                        .map(|w| {
                            let title = if w.title.is_empty() {
                                app.display_name.clone()
                            } else {
                                w.title.clone()
                            };
                            let mut it = ContextMenuItem::command(title, ContextAction::ActivateWindow(w.handle));
                            it.checked = w.handle == from;
                            it
                        })
                        .collect();
                    choices.push(ContextMenuItem::separator());
                    choices.push(ContextMenuItem::command("打开新窗口", ContextAction::LaunchItem(item.id.clone())));
                    self.open_context_menu_anchored(mon_idx, anchor, choices, None);
                    return;
                }
                if self.prefs.windows_click
                    && !selected.minimized
                    && selected.handle == from
                    && selected.monitor == mon_handle
                {
                    self.trigger_flight(mon_idx, &selected, false);
                    thread::spawn(move || { let _ = minimize_window(&selected); });
                    return;
                }
                if selected.minimized {
                    self.trigger_flight(mon_idx, &selected, true);
                }
                self.return_to_application(mon_idx);
                let returning_fullscreen = self.fullscreen_return.source == selected.handle;
                let target_disp = self.monitors[mon_idx].display.clone();
                let all_disps: Vec<Display> = self.monitors.iter().map(|m| m.display.clone()).collect();
                thread::spawn(move || {
                    if !returning_fullscreen && selected.monitor != target_disp.handle {
                        let _ = windows_api::place_window_on_display(&selected, &target_disp, &all_disps);
                    }
                    let _ = windows_api::activate_window(&selected);
                });
                return;
            }
        }
        // Launch fresh with 5000ms anti-double-click throttle (`WindowRouter.cs` parity)
        let now_ms = clock::tick_ms();
        if !self.launch_throttle.begin(&item.id, now_ms) {
            return;
        }
        let target = if item.id == "Files" {
            LaunchTarget::files()
        } else if let Some(imp) = self.imported_pins.iter().find(|w| w.id == item.id) {
            imp.target.clone()
        } else if let Some(path) = self.resolve_item_path(&item.id) {
            LaunchTarget {
                file_name: path,
                argument: None,
            }
        } else {
            LaunchTarget {
                file_name: item.id.clone(),
                argument: None,
            }
        };
        let started = shell_commands::launch(&target);
        self.launch_throttle.finish(&item.id, clock::tick_ms(), started);
    }

    fn handle_settings_click(&mut self, hit: SettingsHit, rect: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F, x_dip: f32) {
        let mut next = self.prefs.clone();
        match hit {
            SettingsHit::Close => {
                self.begin_close_settings();
                return;
            }
            SettingsHit::Tab(sec) => {
                if self.settings_state.section != sec {
                    let dir = sec.order() - self.settings_state.section.order();
                    self.settings_state.section = sec;
                    self.settings_state
                        .content_anim
                        .trigger(dir, 28.0, self.opts.reduce_motion);
                    self.paint_visible_popups();
                    self.ensure_anim_timer();
                }
                return;
            }
            SettingsHit::Finish(f) => next.finish = f,
            SettingsHit::Edge(e) => next.edge = e,
            SettingsHit::Tone(t) => next.tone = t,
            SettingsHit::Island(style) => next.island = style,
            SettingsHit::MenuHide(m) => next.menu_hide = m,
            SettingsHit::SliderIconSize => {
                let frac = slider_frac(rect, x_dip);
                next.icon_size = ((24.0 + frac * 72.0) / 2.0).round() * 2.0;
            }
            SettingsHit::SliderRoundness => {
                next.roundness = (slider_frac(rect, x_dip) * 100.0).round();
            }
            SettingsHit::SliderRefraction => {
                next.refraction = (slider_frac(rect, x_dip) * 100.0).round();
            }
            SettingsHit::SliderSpacing => {
                let frac = slider_frac(rect, x_dip);
                next.spacing = ((6.0 + frac * 18.0) / 2.0).round() * 2.0;
            }
            SettingsHit::SliderZoom => {
                let frac = slider_frac(rect, x_dip);
                next.zoom = ((10.0 + frac * 90.0) / 2.0).round() * 2.0;
            }
            SettingsHit::SliderResponse => {
                let frac = slider_frac(rect, x_dip);
                next.response = ((38.0 + frac * 62.0) / 2.0).round() * 2.0;
            }
            SettingsHit::Toggle(key) => match key {
                "magnify" => next.magnify = !next.magnify,
                "top_bar" => next.top_bar = !next.top_bar,
                "replace" => {
                    self.ensure_anim_timer();
                    if self.guard.is_some() {
                        self.disable_replacement();
                    } else {
                        self.enable_replacement();
                    }
                    self.paint_visible_popups();
                    return;
                }
                "login" => {
                    self.ensure_anim_timer();
                    if let Some(ref ls) = self.login_startup {
                        let st = ls.set(!self.settings_state.login_enabled);
                        self.settings_state.login_enabled = st.enabled;
                        self.settings_state.login_editable = st.editable;
                    }
                    self.paint_visible_popups();
                    return;
                }
                "window_previews" => next.window_previews = !next.window_previews,
                "app_switcher" => next.app_switcher = !next.app_switcher,
                "window_overview" => next.window_overview = !next.window_overview,
                "stage_manager" => next.stage_manager = !next.stage_manager,
                "auto_hide_dock" => next.auto_hide_dock = !next.auto_hide_dock,
                "hide_menu_on_maximize" => next.hide_menu_on_maximize = !next.hide_menu_on_maximize,
                "allow_in_fullscreen" => next.allow_in_fullscreen = !next.allow_in_fullscreen,
                "indicators" => next.indicators = !next.indicators,
                "recent_apps" => next.recent_apps = !next.recent_apps,
                "windows_click" => next.windows_click = !next.windows_click,
                "search" => next.search = !next.search,
                "task_view" => next.task_view = !next.task_view,
                "recycle_bin" => next.recycle_bin = !next.recycle_bin,
                "low_memory" => {
                    // The composition device is selected only at startup.
                    self.prefs.low_memory = !self.prefs.low_memory;
                    self.save_preferences();
                    self.paint_visible_popups();
                    self.ensure_anim_timer();
                    return;
                }
                _ => {}
            },
            SettingsHit::CheckUpdates => {
                if !self.settings_state.preview_mode && !self.settings_state.update_busy {
                    self.settings_state.update_busy = true;
                    self.settings_state.update_status = "正在检查更新…".into();
                    self.paint_visible_popups();
                    match updater::check_latest_update() {
                        Ok(Some(pkg)) => {
                            self.settings_state.update_status = format!("{} 可用 · 正在下载并验证…", pkg.version);
                            if updater::download_and_launch_update(&pkg).is_ok() {
                                unsafe { PostQuitMessage(0) };
                                return;
                            }
                            self.settings_state.update_status = "未能完成更新，请重试".into();
                        }
                        Ok(None) => {
                            self.settings_state.update_status = format!("已是最新版本 · {}", idock_core::update::SemVer::CURRENT);
                        }
                        Err(_) => {
                            self.settings_state.update_status = "更新验证失败或网络不可用".into();
                        }
                    }
                    self.settings_state.update_busy = false;
                    self.paint_visible_popups();
                }
                return;
            }
            SettingsHit::RestoreDefaults => {
                let pins = self.prefs.pins.clone();
                let known = self.prefs.known_windows_pins.clone();
                next = DesktopPreferences {
                    pins,
                    known_windows_pins: known,
                    ..DesktopPreferences::default()
                };
            }
            SettingsHit::Preferences => {
                self.open_preferences(self.settings_win.monitor_idx, None);
                return;
            }
            SettingsHit::OpenTray => {
                let mon = self.settings_win.monitor_idx;
                let anchor = self.dock_hit_anchor(mon, DockHit::ControlCenter);
                self.open_bar_panel_anchored(
                    mon,
                    BarPage::Tray,
                    anchor,
                    true,
                    None,
                    Some(DockHit::ControlCenter),
                );
                return;
            }
            SettingsHit::Quit => {
                unsafe { PostQuitMessage(0) };
                return;
            }
        }
        self.apply_preferences(next);
        self.ensure_anim_timer();
        // Re-anchor Settings panel smoothly if icon_size or Dock edge changed!
        if self.settings_win.visible && !self.settings_win.closing {
            let mon = self.settings_win.monitor_idx;
            let scale = self.monitors[mon].display.scale;
            let w = ((SettingsPanelState::WIDTH + 32.0) as f64 * scale).round() as i32;
            let h = ((SettingsPanelState::HEIGHT + 32.0) as f64 * scale).round() as i32;
            let (x, y, _, _) = self.place_settings_window(mon, w, h);
            displays::move_window(self.settings_win.hwnd.0 as isize, x, y, Some(w), Some(h));
        }
    }

    fn handle_bar_click(&mut self, hit: BarHit, rect: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F, x_dip: f32) {
        let mon = self.bar_win.monitor_idx;
        let cur_anchor = self
            .bar_win
            .anchor
            .unwrap_or_else(|| self.dock_hit_anchor(mon, DockHit::ControlCenter));
        let cur_menu = self.bar_source_menu_hit.map(|(_, h)| h);
        let cur_dock = self.bar_source_dock_slot.map(|(_, h)| h);
        match hit {
            BarHit::Dismiss => self.begin_close_bar_panel(),
            BarHit::Back => {
                self.bar_state
                    .content_anim
                    .trigger(-1, 30.0, self.opts.reduce_motion);
                self.open_bar_panel_anchored(
                    mon,
                    BarPage::Center,
                    cur_anchor,
                    self.bar_state.from_dock,
                    cur_menu,
                    cur_dock,
                );
            }
            BarHit::Refresh => {
                self.sync_clock_and_battery();
                self.bg_worker.send(BgCmd::ReadAudio);
                if self.bar_state.page == BarPage::Wifi {
                    self.bar_state.wifi_loading = true;
                    self.bg_worker.send(BgCmd::ScanWifi(true));
                } else if self.bar_state.page == BarPage::Tray {
                    self.bar_state.tray_loading = true;
                    if let Some(ref ts) = self.tray_service {
                        ts.discover_message_only();
                    }
                    self.bg_worker.request_tray_scan();
                } else if matches!(self.bar_state.page, BarPage::Start | BarPage::Search) {
                    self.bar_state.catalog_loading = true;
                    self.catalog_epoch = Default::default();
                    self.bar_state.catalog_icons.clear();
                    self.bg_worker.send(if self.bar_state.page == BarPage::Search {
                        BgCmd::ScanSearch(std::sync::Arc::downgrade(&self.catalog_epoch))
                    } else {
                        BgCmd::ScanStartCatalog(std::sync::Arc::downgrade(&self.catalog_epoch))
                    });
                }
                self.paint_visible_popups();
            }
            BarHit::OpenPage(p) => {
                self.bar_state
                    .content_anim
                    .trigger(1, 30.0, self.opts.reduce_motion);
                self.open_bar_panel_anchored(
                    mon,
                    p,
                    cur_anchor,
                    self.bar_state.from_dock,
                    cur_menu,
                    cur_dock,
                );
            }
            BarHit::OpenSettings => self.open_settings(mon),
            BarHit::VolumeMute => {
                if let Some(st) = audio::access_sound(None, Some(!self.bar_state.volume_muted)) {
                    self.bar_state.volume_muted = st.muted;
                    self.bar_state.volume_level = st.level;
                    self.paint_visible_popups();
                }
            }
            BarHit::VolumeSlider => {
                let lvl = (slider_frac(rect, x_dip) * 100.0).round() as u8;
                if let Some(st) = audio::access_sound(Some(lvl), None) {
                    self.bar_state.volume_level = st.level;
                    self.bar_state.volume_muted = st.muted;
                    self.paint_visible_popups();
                }
            }
            BarHit::WifiNetwork(i) => {
                if let Some(n) = self.bar_state.networks.get(i).cloned()
                    && !n.needs_password()
                {
                    thread::spawn(move || {
                        if let Some(access) = NetworkAccess::open() {
                            let _ = access.toggle_connection(&n, "");
                        }
                    });
                }
            }
            BarHit::CalendarPrevMonth => {
                if self.bar_state.cal_month == 1 {
                    self.bar_state.cal_year -= 1;
                    self.bar_state.cal_month = 12;
                } else {
                    self.bar_state.cal_month -= 1;
                }
                self.bar_state
                    .content_anim
                    .trigger(-1, 24.0, self.opts.reduce_motion);
                self.paint_visible_popups();
                self.ensure_anim_timer();
            }
            BarHit::CalendarNextMonth => {
                if self.bar_state.cal_month == 12 {
                    self.bar_state.cal_year += 1;
                    self.bar_state.cal_month = 1;
                } else {
                    self.bar_state.cal_month += 1;
                }
                self.bar_state
                    .content_anim
                    .trigger(1, 24.0, self.opts.reduce_motion);
                self.paint_visible_popups();
                self.ensure_anim_timer();
            }
            BarHit::CalendarDay(y, m, d) => {
                self.bar_state.cal_selected = (y, m, d);
                self.paint_visible_popups();
            }
            BarHit::TrayItem(i) => {
                if let Some(item) = self.bar_state.tray_items.get(i).cloned() {
                    if item.target.callable()
                        && let Some(ref ts) = self.tray_service
                    {
                        let mut pt = POINT::default();
                        let _ = unsafe { GetCursorPos(&mut pt) };
                        let half = self.monitors[mon].display.px(12.0);
                        ts.prepare_context(&item, PixelRect::new(pt.x - half, pt.y - half, pt.x + half, pt.y + half));
                        let _ = ts.send_input(&item.target, 0x201, pt.x, pt.y);
                        let _ = ts.send_input(&item.target, 0x202, pt.x, pt.y);
                    } else if let Some(uia_ref) = item.uia.clone() {
                        thread::spawn(move || {
                            let _ = tray::invoke_uia_tray_item(&uia_ref, false);
                        });
                    }
                    self.begin_close_bar_panel();
                }
            }
            BarHit::OpenWindowsOverflow => {
                self.begin_close_bar_panel();
                thread::spawn(|| {
                    let _ = tray::open_explorer_overflow();
                });
            }
            BarHit::SearchTab(tab) => {
                self.bar_state.search_tab = tab;
                self.bar_state.search_selected = 0;
                self.bar_state.start_scroll = 0;
                self.focus_search_edit(false);
                self.paint_visible_popups();
            }
            BarHit::Command(action) => {
                use crate::panels::SearchAction;
                if self.bar_state.page!=BarPage::Search || self.bar_state.search.composing
                    || !self.bar_state.valid_command(action) {return;}
                match action {
                    SearchAction::Preferences(id)=>self.open_preferences(mon,id),
                    SearchAction::Answer=>{
                        if let Some(value)=self.bar_state.calculated_value()
                            && let Some(edit)=self.search_edit {
                            let text=wide(&value);
                            unsafe{ let _=windows::Win32::UI::WindowsAndMessaging::SetWindowTextW(edit,PCWSTR(text.as_ptr())); }
                            self.bar_state.search.caret=value.chars().count();
                            self.bar_state.search.text=value;
                            self.bar_state.search_selected=0;
                            self.bar_state.start_scroll=0;
                            self.focus_search_edit(false);
                            self.paint_visible_popups();
                        }
                    }
                    SearchAction::Timer(seconds)=>{
                        if self.islands.start_from_search(mon,seconds){
                            self.begin_close_bar_panel();
                            self.update_islands();
                        }else{self.paint_visible_popups();}
                    }
                    SearchAction::Volume(percent)=>{
                        if let Some(st)=audio::access_sound(Some(percent),None){
                            self.bar_state.volume_level=st.level;
                            self.bar_state.volume_muted=st.muted;
                            self.begin_close_bar_panel();
                        }
                    }
                    SearchAction::Open(page)=>self.open_bar_panel(mon,page,true),
                    SearchAction::Desktop=>{
                        self.begin_close_bar_panel();
                        let _=shell_commands::show_desktop();
                    }
                    SearchAction::Unavailable=>{}
                }
            }
            BarHit::CatalogItem(i) => {
                if let Some(entry) = self.bar_state.catalog_items.get(i).cloned() {
                    self.begin_close_bar_panel();
                    let _ = shell_commands::launch(&LaunchTarget {
                        file_name: entry.target_path,
                        argument: entry.arguments,
                    });
                }
            }
            BarHit::QuickFiles => {
                self.begin_close_bar_panel();
                let _ = shell_commands::launch(&LaunchTarget::files());
            }
            BarHit::QuickWinSettings => {
                self.begin_close_bar_panel();
                let _ = shell_commands::shell_open("ms-settings:", None);
            }
            BarHit::QuickDesktop => {
                self.begin_close_bar_panel();
                let _ = shell_commands::show_desktop();
            }
            BarHit::SearchBox => {
                crate::widgets::search_click(&self.dev, self.bar_state.search_rect, &mut self.bar_state.search, x_dip);
                self.bar_state.search.focus_caret(clock::tick_ms());
                activate_popup_for_input(self.bar_win.hwnd);
                let scale = self.monitors[self.bar_win.monitor_idx].display.scale;
                let sr = self.bar_state.search_rect;
                self.focus_search_edit(false);
                self.bar_state.search.anchor_ime_window(
                    self.bar_win.hwnd.0 as isize,
                    (f64::from(crate::widgets::search_caret_x(&self.dev, sr, &self.bar_state.search)) * scale).round() as i32,
                    ((sr.bottom + 2.0) as f64 * scale).round() as i32,
                );
                self.paint_visible_popups();
            }
            BarHit::ClearSearch => {
                self.bar_state.search.clear();
                self.bar_state.search.focus_caret(clock::tick_ms());
                self.bar_state.start_scroll = 0;
                activate_popup_for_input(self.bar_win.hwnd);
                self.bar_state.search_selected = 0;
                self.focus_search_edit(true);
                self.paint_visible_popups();
            }
            BarHit::PowerAction(act) => match act {
                SessionAction::Lock | SessionAction::Sleep => {
                    self.finish_close_bar_panel();
                    let _ = session::execute_session_action(act);
                }
                SessionAction::Restart | SessionAction::ShutDown => {
                    self.bar_state.pending_power = Some(act);
                    self.paint_visible_popups();
                }
            },
            BarHit::ConfirmPower => {
                if let Some(act) = self.bar_state.pending_power.take() {
                    self.finish_close_bar_panel();
                    let _ = session::execute_session_action(act);
                }
            }
            BarHit::CancelPower => {
                self.bar_state.pending_power = None;
                self.paint_visible_popups();
            }
        }
    }

    fn hide_menu_for(&self, mon_idx: usize) -> bool {
        if !self.prefs.top_bar || self.opts.probe {
            return true;
        }
        let m = &self.monitors[mon_idx];
        let suppress = m.fullscreen && !self.prefs.allow_in_fullscreen;
        suppress
            || hide_menu(self.prefs.menu_hide, m.fullscreen)
            || (self.prefs.hide_menu_on_maximize && m.maximized)
    }

    fn hide_dock_for(&self, mon_idx: usize) -> bool {
        let m = &self.monitors[mon_idx];
        let suppress = m.fullscreen && !self.prefs.allow_in_fullscreen;
        suppress || self.prefs.auto_hide_dock || m.covered
    }

    /// Exact port of `DockWindow.Interacting` + cursor-over-strip keep-alive!
    fn dock_interacting_on(&self, mon_idx: usize, pt: POINT) -> bool {
        let m = &self.monitors[mon_idx];
        if m.dock_state.drag.is_active() || m.dock_state.grip_active {
            return true;
        }
        if self.dock_press.as_ref().is_some_and(|p| p.mon_idx == mon_idx)
            || self.grip_drag.is_some_and(|(g, _, _, _)| g == mon_idx)
        {
            return true;
        }
        if (self.settings_win.visible && self.settings_win.monitor_idx == mon_idx)
            || (self.bar_win.visible && self.bar_win.monitor_idx == mon_idx && self.bar_state.from_dock)
            || (self.picker_win.visible && self.picker_win.monitor_idx == mon_idx)
            || (self.context_win.visible && self.context_win.monitor_idx == mon_idx && self.context_source_menu_hit.is_none())
            || (self.gallery_win.visible
                && self.gallery_win.monitor_idx == mon_idx
                && self.gallery_state.mode == GalleryMode::Preview)
        {
            return true;
        }
        if let Some(wr) = displays::get_window_rect(m.dock_hwnd.0 as isize) {
            let strip = m.dock_state.strip_screen_rect(wr, m.display.scale);
            let pad = m.display.px(14.0);
            let in_strip = pt.x >= strip.left - pad
                && pt.x <= strip.right + pad
                && pt.y >= strip.top - pad
                && pt.y <= strip.bottom + pad;
            if in_strip {
                return true;
            }
        }
        false
    }

    fn menu_interacting_on(&self, mon_idx: usize, pt: POINT) -> bool {
        let m = &self.monitors[mon_idx];
        if self.tray_tracker.is_active() {
            return true;
        }
        if self.bar_win.visible
            && self.bar_win.monitor_idx == mon_idx
            && self.bar_source_menu_hit.is_some()
        {
            return true;
        }
        if self.context_win.visible
            && self.context_win.monitor_idx == mon_idx
            && self.context_source_menu_hit.is_some()
        {
            return true;
        }
        if let Some(bh) = m.bar_hwnd
            && let Some(br) = displays::get_window_rect(bh.0 as isize)
            && pt.x >= br.left
            && pt.x <= br.right
            && pt.y >= br.top
            && pt.y <= br.bottom + m.display.px(4.0)
        {
            return true;
        }
        false
    }

    /// Exact port of `DockWindow.Overlay(visible, top, animate)` (`EdgeBehavior.cs:195-248`)!
    fn set_dock_exposed(&mut self, idx: usize, visible: bool, animate: bool) {
        if self.monitors[idx].dock_exposed == visible && !self.monitors[idx].dock_anim.active {
            return;
        }
        if !visible {
            if self.gallery_win.visible && self.gallery_state.mode == GalleryMode::Preview {
                self.finish_close_gallery();
            }
            self.monitors[idx].dock_state.pointer_in_strip = false;
            self.monitors[idx].dock_state.pointer_x = None;
            self.monitors[idx].dock_state.hovered_hit = None;
        }
        self.monitors[idx].dock_exposed = visible;
        let dh = self.monitors[idx].dock_hwnd;
        let (dx, dy) = self.prefs.edge.direction();
        let dist = self.prefs.icon_size + 44.0;
        if visible {
            unsafe { let _ = ShowWindow(dh, SW_SHOWNOACTIVATE); }
            displays::raise_overlay(dh.0 as isize);
            self.islands.raise_on(idx);
            if animate && !self.opts.reduce_motion {
                self.monitors[idx]
                    .dock_anim
                    .play_slide(dx, dy, dist, true, 175, 145, false, false);
                self.ensure_anim_timer();
            } else {
                self.monitors[idx].dock_anim.active = false;
                self.monitors[idx]
                    .dock_anim
                    .play_slide(dx, dy, dist, true, 175, 145, false, true);
            }
            self.paint_dock(idx);
            self.submit_glass_sample();
        } else if animate && !self.opts.reduce_motion {
            self.monitors[idx]
                .dock_anim
                .play_slide(dx, dy, dist, false, 175, 145, false, false);
            self.ensure_anim_timer();
        } else {
            self.monitors[idx].dock_anim.active = false;
            unsafe { let _ = ShowWindow(dh, SW_HIDE); }
            self.monitors[idx].dock_surface.release_graphics();
            self.retire_glass((idx as u64) * 10 + 1);
            self.retire_glass((idx as u64) * 10 + 2);
        }
        clock::mark(
            if visible { "dock-visible" } else { "dock-hidden" },
            dh.0 as i64,
        );
    }

    fn set_menu_visible(&mut self, idx: usize, visible: bool, animate: bool) {
        let Some(bh) = self.monitors[idx].bar_hwnd else {
            return;
        };
        if self.monitors[idx].bar_visible == visible && !self.monitors[idx].bar_anim.active {
            return;
        }
        self.monitors[idx].bar_visible = visible;
        self.monitors[idx].bar_closing = !visible && animate && !self.opts.reduce_motion;
        // Use the reversible opacity curve as the two groups’ horizontal travel.
        if visible {
            if animate && !self.opts.reduce_motion {
                self.monitors[idx]
                    .bar_anim
                    .play_slide(0, 0, 1., true, 230, 215, true, false);
                self.ensure_anim_timer();
            } else {
                self.monitors[idx]
                    .bar_anim
                    .play_slide(0, 0, 1., true, 230, 215, true, true);
            }
            self.paint_menu_bar(idx);
            unsafe { let _ = ShowWindow(bh, SW_SHOWNOACTIVATE); }
            displays::raise_overlay(bh.0 as isize);
            self.islands.raise_on(idx);
            self.submit_glass_sample();
        } else if animate && !self.opts.reduce_motion {
            self.monitors[idx]
                .bar_anim
                .play_slide(0, 0, 1., false, 230, 215, true, false);
            self.ensure_anim_timer();
        } else {
            self.monitors[idx].bar_anim.active = false;
            unsafe { let _ = ShowWindow(bh, SW_HIDE); }
            if let Some(ref mut s) = self.monitors[idx].bar_surface {
                s.release_graphics();
            }
            self.retire_glass((idx as u64) * 10 + 3);
        }
    }

    /// Exact port of `DesktopHost.cs:ScreenDock.ReturnToApplication()`.
    fn return_to_application(&mut self, mon_idx: usize) {
        if !self.hide_dock_for(mon_idx) || !self.monitors[mon_idx].dock_exposed {
            return;
        }
        let mut pt = POINT::default();
        let near_edge = unsafe { GetCursorPos(&mut pt) }.is_ok() && {
            let d = &self.monitors[mon_idx].display;
            let band = d.px(6.0);
            self.prefs.edge.near(d.work, pt.x, pt.y, band)
                || self.prefs.edge.near(d.bounds, pt.x, pt.y, band)
        };
        self.monitors[mon_idx].dock_leave_after = 0;
        self.monitors[mon_idx].wait_for_edge_exit = near_edge;
        self.set_dock_exposed(mon_idx, false, true);
    }

    fn update_pointer_timer(&mut self) {
        let needs_pointer = !self.activity.paused() && (0..self.monitors.len()).any(|i| {
            let m = &self.monitors[i];
            let suppress = m.fullscreen && !self.prefs.allow_in_fullscreen;
            let watch_dock = !suppress && self.hide_dock_for(i);
            let watch_menu = !suppress && self.prefs.top_bar && !self.opts.probe && self.hide_menu_for(i);
            let watch_stage_edge = self.watch_stage(i);
            watch_dock || watch_menu || watch_stage_edge
        });
        if needs_pointer && !self.pointer_timer_active {
            self.pointer_timer_active = true;
            unsafe {
                let _ = SetTimer(Some(self.main_hwnd), TIMER_POINTER, 22, None);
            }
        } else if !needs_pointer && self.pointer_timer_active {
            self.pointer_timer_active = false;
            unsafe {
                let _ = KillTimer(Some(self.main_hwnd), TIMER_POINTER);
            }
        }
    }

    /// Event-driven window coverage check (exact port of `DesktopHost.cs:ScreenDock.Coverage`).
    fn check_coverage(&mut self) {
        let geoms: Vec<idock_core::layout::DisplayGeom> =
            self.monitors.iter().map(|m| m.display.geom()).collect();
        let disps: Vec<Display> = self.monitors.iter().map(|m| m.display.clone()).collect();
        let (fronts, obstacles, maximized) = windows_api::local_fronts(&disps);
        #[cfg(test)]
        let maximized = if resource_lab::covered() { vec![true; disps.len()] } else { maximized };
        let active = windows_api::front_window();
        let handle = if active.transient || active.own { 0 } else { active.handle };
        let full = geoms.iter().any(|g| covers_display(active, g, false));
        let source = self.fullscreen_return.source;
        let valid = source != 0 && !full
            && disps.iter().any(|d| windows_api::fullscreen_or_minimized(source, d));
        self.fullscreen_return.observe(handle, full && handle != 0, valid);
        if let Some(guard) = &mut self.guard {
            let overlays = disps.iter().zip(&maximized)
                .filter(|(_, zoomed)| self.prefs.top_bar && self.prefs.hide_menu_on_maximize && **zoomed)
                .map(|(d, _)| d.device.clone()).collect();
            guard.sync_menu(self.prefs.top_bar, overlays);
        }
        self.stage_coverage(obstacles);

        for i in 0..self.monitors.len() {
            let full = covers_display(fronts[i], &geoms[i], false);
            let max_cov = covers_display(fronts[i], &geoms[i], true);
            #[cfg(test)]
            let max_cov = max_cov || resource_lab::covered();
            let changed = full != self.monitors[i].fullscreen || max_cov != self.monitors[i].covered;
            let menu_changed = maximized[i] != self.monitors[i].maximized || full != self.monitors[i].fullscreen;
            self.monitors[i].maximized = maximized[i];
            self.monitors[i].bar_state.solid_backing = maximized[i];
            self.monitors[i].fullscreen = full;
            self.monitors[i].covered = max_cov;

            let suppress = full && !self.prefs.allow_in_fullscreen;
            if changed {
                self.monitors[i].edge_intent = EdgeIntent::default();
                self.monitors[i].menu_intent = EdgeIntent::default();
                let mut cursor = POINT::default();
                let disp = &self.monitors[i].display;
                self.monitors[i].wait_for_edge_exit = max_cov
                    && unsafe { GetCursorPos(&mut cursor) }.is_ok()
                    && self.prefs.edge.near(disp.bounds, cursor.x, cursor.y, disp.px(6.0));
                self.monitors[i].dock_leave_after = 0;
                if suppress {
                    self.monitors[i].menu_leave_after = 0;
                    self.monitors[i].menu_exposed = false;
                    self.close_all_popups();
                } else if max_cov {
                    // Collapse panels on the affected display only.
                    if self.settings_win.monitor_idx == i { self.begin_close_settings(); }
                    if self.picker_win.monitor_idx == i { self.begin_close_picker(); }
                }
            }

            let hide_dock = self.hide_dock_for(i);
            let want_dock = if !hide_dock {
                true
            } else if suppress {
                false
            } else if changed {
                false
            } else {
                self.monitors[i].dock_exposed
            };
            if want_dock != self.monitors[i].dock_exposed {
                self.set_dock_exposed(i, want_dock, !suppress);
            }

            if self.prefs.top_bar && !self.opts.probe {
                let hide_m = self.hide_menu_for(i);
                if menu_changed {
                    self.monitors[i].menu_exposed = false;
                    self.monitors[i].menu_intent = EdgeIntent::default();
                    self.monitors[i].menu_leave_after = 0;
                }
                let want_menu = if !hide_m {
                    true
                } else if suppress {
                    false
                } else if menu_changed {
                    false
                } else {
                    self.monitors[i].menu_exposed
                };
                if want_menu != self.monitors[i].bar_visible {
                    self.monitors[i].menu_exposed = want_menu && hide_m;
                    self.set_menu_visible(i, want_menu, !suppress);
                } else if want_menu && menu_changed {
                    self.paint_menu_bar(i);
                }
            }
        }
        self.sync_persistent_stage();
        self.sync_input_hooks();
    }

    fn watching_panels(&self) -> bool {
        self.islands.expanded() || [&self.bar_win, &self.settings_win, &self.picker_win,
            &self.gallery_win, &self.context_win].iter().any(|w| w.visible && !w.closing)
    }

    fn dismiss_outside(&mut self, x: i32, y: i32) {
        #[cfg(test)]
        if resource_lab::passive() { return; }
        if !self.watching_panels() { return; }
        // A new button press is independent of stale slider / Dock drag flags.
        // Native tray popups have their own lifetime, not a global dismissal veto.
        if self.islands.dismiss_outside(x, y) { self.ensure_anim_timer(); }

        let local = |win: &PopupWindow| {
            if !win.visible || win.closing { return None; }
            let bounds = displays::get_window_rect(win.hwnd.0 as isize)?;
            if !bounds.contains(x, y) { return None; }
            let scale = self.monitors[win.monitor_idx].display.scale as f32;
            Some(((x-bounds.left) as f32/scale, (y-bounds.top) as f32/scale,
                bounds.width() as f32/scale, bounds.height() as f32/scale))
        };
        let inside = |win: &PopupWindow, inset: [f32; 4], radius: f32| {
            local(win).is_some_and(|(x,y,w,h)| {
                inside_panel(x,y,[inset[0],inset[1],w-inset[2],h-inset[3]],radius)
            })
        };
        // The original trigger handles its own toggle on release.
        let trigger = |win: &PopupWindow| win.anchor.is_some_and(|a| a.anchor_rect.contains(x, y));
        let context = inside(&self.context_win, [12.; 4], 12.);
        let bar = inside(&self.bar_win, [14., 9., 14., 17.], 9. + self.prefs.roundness as f32 * 0.165);
        let settings = inside(&self.settings_win, [16.; 4], 18.);
        let picker = local(&self.picker_win).is_some_and(|(px,py,w,h)| {
            let sheet = crate::panels::picker_bounds(w,h);
            inside_panel(px,py,[sheet.left,sheet.top,sheet.right,sheet.bottom],32.)
        });
        let gallery = local(&self.gallery_win).is_some_and(|(px,py,w,h)| {
            match self.gallery_state.mode {
                GalleryMode::Overview => self.gallery_state.hit_test(px,py) != GalleryHit::Backdrop,
                GalleryMode::Preview => inside_panel(px,py,[12.,12.,w-12.,h-12.],14.),
                _ => true,
            }
        });
        let keep_bar = bar || trigger(&self.bar_win);
        let keep_context = context || trigger(&self.context_win);
        if !keep_context { self.begin_close_context_menu(); }
        if !keep_bar && !context { self.begin_close_bar_panel(); }
        if !settings && !context { self.begin_close_settings(); }
        if !picker { self.begin_close_picker(); }
        if !gallery && !self.switch_active { self.begin_close_gallery(); }
    }

    fn drain_hook_events(&mut self) {
        let mut events = Vec::new();
        if let Some(ref hooks) = self.input_hooks {
            while let Some(ev) = hooks.try_recv() {
                events.push(ev);
            }
        }
        for ev in events {
            match ev {
                InputHookEvent::PointerDown(x, y) => self.dismiss_outside(x, y),
                InputHookEvent::ToggleSearch => {
                    let mut pt = POINT::default();
                    unsafe { let _ = GetCursorPos(&mut pt); }
                    let idx = self.monitors.iter().position(|m| m.display.bounds.contains(pt.x,pt.y)).unwrap_or(0);
                    if self.bar_win.visible && !self.bar_win.closing && self.bar_state.page == BarPage::Search {
                        self.begin_close_bar_panel();
                    } else {
                        let anchor = self.menubar_hit_anchor(idx, MenuBarHit::Search);
                        self.open_bar_panel_anchored(idx, BarPage::Search, anchor, false, None, None);
                    }
                }
                InputHookEvent::ToggleStart => {
                    let anchor = self.dock_hit_anchor(0, DockHit::Start);
                    self.open_bar_panel_anchored(
                        0,
                        BarPage::Start,
                        anchor,
                        true,
                        None,
                        Some(DockHit::Start),
                    );
                }
                InputHookEvent::ToggleOverview => {
                    if self.gallery_win.visible
                        && !self.gallery_win.closing
                        && self.gallery_state.mode == GalleryMode::Overview
                    {
                        self.begin_close_gallery();
                    } else {
                        let cards: Vec<GalleryCardItem> = self
                            .window_history
                            .items()
                            .iter()
                            .filter_map(|wid| {
                                let app = self
                                    .running_apps
                                    .iter()
                                    .find(|a| a.windows.iter().any(|w| w.handle == wid.handle))?;
                                let w = app.windows.iter().find(|w| w.handle == wid.handle)?;
                                Some(GalleryCardItem {
                                    window: w.clone(),
                                    app_name: app.display_name.clone(),
                                    icon: self.resolve_app_icon(app),
                                    preview: self.stage_preview_cache.get(&stage_key(w)).cloned(),
                                })
                            })
                            .collect();
                        let title = overview_heading(cards.len());
                        self.open_gallery(0, GalleryMode::Overview, title, cards);
                    }
                }
                InputHookEvent::SwitchNext => self.handle_switch_step(false),
                InputHookEvent::SwitchPrev => self.handle_switch_step(true),
                InputHookEvent::SwitchRight => {
                    if self.switch_active {
                        self.handle_switch_step(false);
                    } else {
                        self.handle_overview_nav(1);
                    }
                }
                InputHookEvent::SwitchLeft => {
                    if self.switch_active {
                        self.handle_switch_step(true);
                    } else {
                        self.handle_overview_nav(-1);
                    }
                }
                InputHookEvent::SwitchDown => {
                    if self.switch_active {
                        self.handle_switch_window_step(1);
                    } else {
                        self.handle_overview_nav(3);
                    }
                }
                InputHookEvent::SwitchUp => {
                    if self.switch_active {
                        self.handle_switch_window_step(-1);
                    } else {
                        self.handle_overview_nav(-3);
                    }
                }
                InputHookEvent::SwitchCancel => {
                    unsafe { let _ = KillTimer(Some(self.main_hwnd), TIMER_SWITCH_HOLD); }
                    self.begin_close_gallery();
                }
                InputHookEvent::SwitchCommit => {
                    unsafe { let _ = KillTimer(Some(self.main_hwnd), TIMER_SWITCH_HOLD); }
                    let chosen = if self.gallery_win.visible
                        && self.gallery_state.mode == GalleryMode::Overview
                    {
                        self.gallery_state.cards.get(self.gallery_state.selected).cloned()
                    } else if self.gallery_win.visible
                        && self.gallery_state.mode == GalleryMode::Switch
                    {
                        if self.gallery_state.show_app_windows {
                            self.gallery_state.cards.get(self.gallery_state.selected).cloned()
                        } else {
                            self.gallery_state
                                .app_groups
                                .get(self.gallery_state.selected_app)
                                .and_then(|g| g.windows.first())
                                .cloned()
                        }
                    } else if self.switch_active {
                        self.switch_pending_groups
                            .get(self.app_cycle.app_index)
                            .and_then(|g| g.windows.get(self.app_cycle.window_index).or_else(|| g.windows.first()))
                            .cloned()
                    } else {
                        None
                    };
                    self.finish_close_gallery();
                    if let Some(card) = chosen {
                        thread::spawn(move || { let _ = windows_api::activate_window(&card.window); });
                    }
                }
            }
        }
    }

    fn poll_pointer_and_hooks(&mut self) {
        self.drain_hook_events();

        // Exact port of `DesktopHost.cs:ScreenDock.Pointer`!
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt) }.is_err() {
            return;
        }
        let now = clock::tick_ms();
        let pressed = unsafe { GetAsyncKeyState(1) < 0 || GetAsyncKeyState(2) < 0 };
        if self.prefs.stage_manager && !self.switch_active {
            self.step_stage_manager(pt, now, pressed);
        }

        self.last_cursor = (pt.x, pt.y);
        let geoms: Vec<idock_core::layout::DisplayGeom> =
            self.monitors.iter().map(|m| m.display.geom()).collect();

        for i in 0..self.monitors.len() {
            let suppress = self.monitors[i].fullscreen && !self.prefs.allow_in_fullscreen;
            if suppress {
                continue;
            }
            let max_cov = self.monitors[i].covered && !self.monitors[i].fullscreen;
            let area = self.monitors[i].display.work;
            let dock_interacting = self.dock_interacting_on(i, pt);

            // 1. Auto-hidden MenuBar reveal + 360ms grace (`DesktopHost.cs:718-729`)
            if self.prefs.top_bar && !self.opts.probe && self.hide_menu_for(i) {
                let menu_exp = self.monitors[i].menu_exposed;
                let at_top = self.monitors[i].menu_intent.reveal(
                    DockEdge::Top,
                    &geoms[i],
                    area,
                    &geoms,
                    pt.x,
                    pt.y,
                    now,
                    max_cov,
                    pressed,
                    menu_exp,
                );
                let together = self.prefs.edge == DockEdge::Top && self.monitors[i].dock_exposed && dock_interacting;
                let menu_inter = self.menu_interacting_on(i, pt);
                if at_top || together || (menu_exp && menu_inter) {
                    self.monitors[i].menu_leave_after = now + 360;
                }
                let reveal = at_top || together || (menu_exp && now < self.monitors[i].menu_leave_after);
                if reveal != menu_exp {
                    self.monitors[i].menu_exposed = reveal;
                    self.set_menu_visible(i, reveal, true);
                }
            }

            // 2. Auto-hidden / Maximized-covered Dock reveal + 480ms keep-alive (`DesktopHost.cs:730-742`)
            #[cfg(test)]
            if resource_lab::covered() { continue; }
            if !self.hide_dock_for(i) {
                continue;
            }
            let exposed = self.monitors[i].dock_exposed;
            let wait_exit = self.monitors[i].wait_for_edge_exit;
            let near = self.monitors[i].edge_intent.reveal(
                self.prefs.edge,
                &geoms[i],
                area,
                &geoms,
                pt.x,
                pt.y,
                now,
                max_cov,
                pressed,
                exposed || wait_exit,
            );
            if wait_exit {
                if near {
                    continue;
                }
                self.monitors[i].wait_for_edge_exit = false;
            }
            if near || (exposed && dock_interacting) {
                self.monitors[i].dock_leave_after = now + 480;
            }
            let visible = near || (exposed && now < self.monitors[i].dock_leave_after);
            if visible != exposed {
                self.set_dock_exposed(i, visible, true);
            }
        }
    }
}

fn slider_frac(rect: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F, x_dip: f32) -> f64 {
    let left = rect.left + 10.0;
    let right = (rect.right - 10.0).max(left + 1.0);
    (((x_dip - left) / (right - left)).clamp(0.0, 1.0)) as f64
}

fn app_activity(app: &RunningApp) -> Activity {
    let mut act = Activity::default();
    for w in &app.windows {
        act = act.add(&w.title);
    }
    act
}

fn read_system_light_theme() -> bool {
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD, REG_VALUE_TYPE, RegCloseKey, RegOpenKeyExW,
        RegQueryValueExW,
    };
    let sub = wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let val = wide("AppsUseLightTheme");
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub.as_ptr()), Some(0), KEY_READ, &mut key).is_err() {
            return false;
        }
        let mut kind = REG_VALUE_TYPE(0);
        let mut data = 1u32;
        let mut size = 4u32;
        let ok = RegQueryValueExW(
            key,
            PCWSTR(val.as_ptr()),
            None,
            Some(&mut kind),
            Some((&mut data as *mut u32).cast()),
            Some(&mut size),
        )
        .is_ok()
            && kind == REG_DWORD;
        let _ = RegCloseKey(key);
        !ok || data != 0
    }
}

fn lparam_xy(lparam: LPARAM) -> (i32, i32) {
    let x = (lparam.0 & 0xFFFF) as i16 as i32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    (x, y)
}

unsafe extern "system" fn host_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    #[cfg(test)]
    if msg == WM_NCHITTEST && resource_lab::passive() {
        return LRESULT(HTTRANSPARENT as isize);
    }
    let mut handled: Option<LRESULT> = None;
    let mut island_drag = None;

    HOST.with(|cell| {
        let Ok(mut borrow) = cell.try_borrow_mut() else {
            return;
        };
        let Some(host) = borrow.as_mut() else {
            return;
        };
        let raw = hwnd.0 as isize;
        let role = host.hwnd_roles.get(&raw).copied();
        if hwnd == host.main_hwnd {
            host.activity_event(msg, wparam, lparam);
            if host.activity.paused() && (msg == WM_APP_EVENT_MOTION
                || (msg == WM_TIMER && matches!(wparam.0, TIMER_GLASS | TIMER_POINTER))) {
                handled = Some(LRESULT(0));
                return;
            }
        }

        // No-activate windows and forwarded clicks need no focus change to dismiss.
        if matches!(msg, WM_LBUTTONDOWN | windows::Win32::UI::WindowsAndMessaging::WM_RBUTTONDOWN
            | windows::Win32::UI::WindowsAndMessaging::WM_MBUTTONDOWN)
        {
            host.panel_buttons_down = true;
            if host.watching_panels() && let Some(bounds) = displays::get_window_rect(raw) {
                let (px, py) = lparam_xy(lparam);
                host.dismiss_outside(bounds.left + px, bounds.top + py);
            }
        }
        if let Some(result) = host.islands.message(hwnd, msg, wparam, lparam) {
            use windows::Win32::UI::WindowsAndMessaging::{WM_MBUTTONDOWN, WM_MBUTTONUP};
            island_drag = host.islands.take_drag();
            if msg == WM_MOUSEMOVE {
                host.ensure_anim_timer();
            } else if matches!(msg, WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSEWHEEL
                | WM_CAPTURECHANGED | WM_MBUTTONUP | WM_MBUTTONDOWN | WM_KEYDOWN
                | WM_DROPFILES | WM_CLOSE | island::DRAG_EVENT) {
                host.update_islands();
            }
            handled = Some(result);
            return;
        }

        if matches!(msg, WM_CHAR | WM_KEYDOWN | WM_IME_COMPOSITION | WM_IME_ENDCOMPOSITION | crate::picker_edit::SYNC | WM_ACTIVATE) {
            let search = match role {
                Some(WindowRole::Picker) if host.picker_win.visible && !host.picker_win.closing => Some(&mut host.picker_state.search),
                Some(WindowRole::BarPanel) if host.bar_win.visible && !host.bar_win.closing
                    && matches!(host.bar_state.page, BarPage::Start | BarPage::Search) => Some(&mut host.bar_state.search),
                _ => None,
            };
            if let Some(search) = search {
                if msg == WM_ACTIVATE && wparam.0 & 0xffff == 0 {
                    search.focused = false;
                    search.caret_visible = false;
                } else {
                    search.focus_caret(clock::tick_ms());
                }
                if msg == WM_ACTIVATE { host.paint_visible_popups(); }
            }
        }

        // Check SHELLHOOK HSHELL_GETMINRECT
        if let Some(ref sh) = host.shell_hook
            && msg == sh.message
        {
            if let Some(res) = sh.handle_get_min_rect(wparam.0, lparam.0, |_| {
                displays::get_window_rect(host.main_hwnd.0 as isize)
            }) {
                handled = Some(LRESULT(res));
                return;
            }
        }

        // Re-register own tray icon if Explorer restarted (`TaskbarCreated`)
        if host.taskbar_created_msg != 0 && msg == host.taskbar_created_msg {
            if let Some(ref mut at) = host.app_tray {
                at.re_register();
            }
        }

        // Check own AppTray callback
        if msg == tray::APP_TRAY_CALLBACK {
            let code = (lparam.0 & 0xFFFF) as u32;
            if code == 0x202 || code == 0x205 {
                host.open_bar_panel(0, BarPage::Center, true);
                handled = Some(LRESULT(0));
                return;
            }
        }

        match msg {
            WM_GETOBJECT => {
                if let Some(r) = role {
                    let (aid, name) = match r {
                        WindowRole::Dock(_) => ("iDockDock", "iDock"),
                        WindowRole::MenuBar(_) => ("iDockMenuBar", "iDock 菜单栏"),
                        WindowRole::Settings => ("Settings", "iDock 设置"),
                        WindowRole::BarPanel => ("ControlCenter", "控制中心"),
                        WindowRole::Picker => ("DesktopPicker", "桌面菜单"),
                        WindowRole::Stage(_) => ("StageManager", "台前调度"),
                        WindowRole::Gallery => ("WindowGallery", "窗口总览"),
                        WindowRole::ContextMenu => ("ContextMenu", "快捷菜单"),
                    };
                    if let Some(res) = uia::handle_wm_getobject(raw, wparam, lparam, aid, name) {
                        handled = Some(res);
                    }
                }
            }
            WM_DROPFILES => {
                if matches!(role, Some(WindowRole::Dock(_))) {
                    host.handle_dock_drop(HDROP(wparam.0 as *mut c_void));
                    handled = Some(LRESULT(0));
                }
            }
            WM_NCHITTEST => {
                let (sx, sy) = lparam_xy(lparam);
                match role {
                    Some(WindowRole::MenuBar(i)) if !host.monitors[i].bar_visible || host.monitors[i].bar_anim.active => {
                        handled = Some(LRESULT(HTTRANSPARENT as isize));
                    }
                    Some(WindowRole::Stage(i)) => {
                        let mut pt = POINT { x: sx, y: sy };
                        if unsafe { ScreenToClient(hwnd, &mut pt) }.as_bool() {
                            let scale = host.monitors[i].display.scale as f32;
                            let hit = host.rails[i].state.hit_test(pt.x as f32 / scale, pt.y as f32 / scale);
                            handled = Some(LRESULT(if hit == GalleryHit::Backdrop { HTTRANSPARENT as isize } else { HTCLIENT as isize }));
                        }
                    }
                    Some(WindowRole::Dock(idx)) => {
                        let mut pt = POINT { x: sx, y: sy };
                        if unsafe { ScreenToClient(hwnd, &mut pt) }.as_bool() {
                            let scale = host.monitors[idx].display.scale as f32;
                            let wx = pt.x as f32 / scale;
                            let wy = pt.y as f32 / scale;
                            if host.monitors[idx].dock_state.is_point_interactive(wx, wy) {
                                handled = Some(LRESULT(HTCLIENT as isize));
                            } else {
                                handled = Some(LRESULT(HTTRANSPARENT as isize));
                            }
                        }
                    }
                    Some(WindowRole::Settings) => {
                        let mut pt = POINT { x: sx, y: sy };
                        if unsafe { ScreenToClient(hwnd, &mut pt) }.as_bool() {
                            let scale = host.monitors[host.settings_win.monitor_idx].display.scale as f32;
                            let x = pt.x as f32 / scale;
                            let y = pt.y as f32 / scale;
                            let inside = x >= 12.0
                                && x <= SettingsPanelState::WIDTH + 20.0
                                && y >= 12.0
                                && y <= SettingsPanelState::HEIGHT + 20.0;
                            handled = Some(LRESULT(if inside { HTCLIENT as isize } else { HTTRANSPARENT as isize }));
                        }
                    }
                    Some(WindowRole::BarPanel) => {
                        let mut pt = POINT { x: sx, y: sy };
                        if unsafe { ScreenToClient(hwnd, &mut pt) }.as_bool() {
                            let scale = host.monitors[host.bar_win.monitor_idx].display.scale as f32;
                            let x = pt.x as f32 / scale;
                            let y = pt.y as f32 / scale;
                            let inside = x >= 10.0
                                && x <= host.bar_state.width - 10.0
                                && y >= 5.0
                                && y <= host.bar_state.height - 13.0;
                            handled = Some(LRESULT(if inside { HTCLIENT as isize } else { HTTRANSPARENT as isize }));
                        }
                    }
                    Some(WindowRole::ContextMenu) => {
                        let mut pt = POINT { x: sx, y: sy };
                        if unsafe { ScreenToClient(hwnd, &mut pt) }.as_bool() {
                            let scale = host.monitors[host.context_win.monitor_idx].display.scale as f32;
                            let (cw, ch) = host.context_state.compute_size(&host.dev);
                            let x = pt.x as f32 / scale;
                            let y = pt.y as f32 / scale;
                            let inside = x >= 8.0 && x <= cw - 8.0 && y >= 8.0 && y <= ch - 8.0;
                            handled = Some(LRESULT(if inside { HTCLIENT as isize } else { HTTRANSPARENT as isize }));
                        }
                    }
                    _ => {}
                }
            }
            WM_SETCURSOR => {
                if let Some(WindowRole::Dock(idx)) = role
                    && (lparam.0 & 0xFFFF) as u32 == HTCLIENT
                {
                    let on_grip = host.monitors[idx].dock_state.grip_hovered
                        || host.monitors[idx].dock_state.grip_active;
                    let cur_id = if on_grip {
                        if host.prefs.edge.is_side() { IDC_SIZEWE } else { IDC_SIZENS }
                    } else {
                        IDC_ARROW
                    };
                    unsafe {
                        if let Ok(c) = LoadCursorW(None, cur_id) {
                            let _ = SetCursor(Some(c));
                        }
                    }
                    handled = Some(LRESULT(1));
                }
            }
            WM_MOUSEACTIVATE => {
                let no_act = match role {
                    Some(WindowRole::Dock(_) | WindowRole::MenuBar(_) | WindowRole::Stage(_)) => true,
                    Some(WindowRole::Gallery) => {
                        matches!(host.gallery_state.mode, GalleryMode::Preview | GalleryMode::Stage | GalleryMode::Switch)
                    }
                    _ => false,
                };
                if no_act {
                    handled = Some(LRESULT(3)); // MA_NOACTIVATE
                }
            }
            WM_ACTIVATE => {
                let active_state = (wparam.0 & 0xFFFF) as u32;
                let other_hwnd = lparam.0 as isize;
                if active_state == 0
                    && matches!(
                        role,
                        Some(
                            WindowRole::Settings
                                | WindowRole::BarPanel
                                | WindowRole::Picker
                                | WindowRole::ContextMenu
                        )
                    )
                    && !host.hwnd_roles.contains_key(&other_hwnd)
                    && !(host.tray_tracker.is_active() && role == Some(WindowRole::BarPanel) && host.bar_state.page == BarPage::Tray)
                {
                    // Click-outside dismissal (`BarPanel` / `Settings` / `Picker` / `ContextMenu`):
                    // Panels stay open while moving mouse, and smoothly close when clicking outside!
                    match role {
                        Some(WindowRole::Settings) => host.begin_close_settings(),
                        Some(WindowRole::BarPanel) => host.begin_close_bar_panel(),
                        Some(WindowRole::Picker) => host.begin_close_picker(),
                        Some(WindowRole::ContextMenu) => host.begin_close_context_menu(),
                        _ => {}
                    }
                }
            }
            WM_CAPTURECHANGED => {
                if let Some(press) = host.dock_press.take() {
                    let m = &mut host.monitors[press.mon_idx];
                    if m.dock_state.drag.is_active() {
                        m.dock_state.drag.cancel();
                        m.dock_state.drag_visual = None;
                        host.paint_dock(press.mon_idx);
                    }
                }
                if let Some((g_idx, _, _, _)) = host.grip_drag.take() {
                    host.monitors[g_idx].dock_state.grip_active = false;
                    host.paint_dock(g_idx);
                }
                host.slider_drag = None;
                host.vol_slider_drag = false;
                handled = Some(LRESULT(0));
            }
            WM_HOTKEY if wparam.0 as i32 == RESCUE_HOTKEY_ID => {
                host.disable_replacement();
                handled = Some(LRESULT(0));
            }
            WM_CLOSE => {
                if hwnd == host.main_hwnd {
                    unsafe { PostQuitMessage(0) };
                } else {
                    match role {
                        Some(WindowRole::Settings) => host.begin_close_settings(),
                        Some(WindowRole::BarPanel) => host.begin_close_bar_panel(),
                        Some(WindowRole::Picker) => host.begin_close_picker(),
                        Some(WindowRole::Gallery) => host.begin_close_gallery(),
                        Some(WindowRole::ContextMenu) => host.begin_close_context_menu(),
                        _ => {}
                    }
                }
                handled = Some(LRESULT(0));
            }
            WM_APP_GLASS_READY if hwnd == host.main_hwnd => {
                host.poll_glass_results();
                handled = Some(LRESULT(0));
            }
            WM_APP_BG_DONE if hwnd == host.main_hwnd => {
                host.drain_bg_events();
                handled = Some(LRESULT(0));
            }
            WM_APP_TRAY_CHANGED if hwnd == host.main_hwnd => {
                if host.tray_panel_open() || host.monitors.iter().any(|m| m.bar_state.tray_expanded) {
                    host.bg_worker.request_tray_scan();
                } else {
                    host.sync_inline_tray();
                }
                handled = Some(LRESULT(0));
            }
            WM_APP_HOOK_EVENT if hwnd == host.main_hwnd => {
                host.drain_hook_events();
                handled = Some(LRESULT(0));
            }
            WM_APP_EVENT_SCAN if hwnd == host.main_hwnd => {
                if !host.scan_debounce_armed {
                    host.scan_debounce_armed = true;
                    unsafe {
                        let _ = SetTimer(Some(host.main_hwnd), TIMER_EVENT_SCAN, 16, None);
                    }
                }
                handled = Some(LRESULT(0));
            }
            WM_APP_EVENT_COVERAGE if hwnd == host.main_hwnd => {
                if !host.coverage_debounce_armed {
                    host.coverage_debounce_armed = true;
                    unsafe {
                        let _ = SetTimer(Some(host.main_hwnd), TIMER_COVERAGE, 65, None);
                    }
                }
                handled = Some(LRESULT(0));
            }
            WM_APP_EVENT_SHOWN if hwnd == host.main_hwnd => {
                let shown = wparam.0 as isize;
                if let Some(ref mut g) = host.guard {
                    g.on_show(shown);
                }
                if host.tray_tracker.is_active() {
                    host.tray_tracker.poll(shown);
                }
                handled = Some(LRESULT(0));
            }
            WM_APP_EVENT_MOTION if hwnd == host.main_hwnd => {
                if (host.prefs.stage_manager || host.prefs.hide_menu_on_maximize) && !host.coverage_debounce_armed {
                    host.coverage_debounce_armed = true;
                    unsafe { let _ = SetTimer(Some(host.main_hwnd), TIMER_COVERAGE, 65, None); }
                }
                host.glass_worker.wake();
                if host.last_glass_interval != 40 {
                    host.last_glass_interval = 40;
                    unsafe {
                        let _ = SetTimer(Some(host.main_hwnd), TIMER_GLASS, 40, None);
                    }
                }
                host.submit_glass_sample();
                handled = Some(LRESULT(0));
            }
            WM_TIMER if hwnd == host.main_hwnd => {
                match wparam.0 {
                    TIMER_RECLAIM => {
                        unsafe { let _ = KillTimer(Some(host.main_hwnd), TIMER_RECLAIM); }
                        if !host.watching_panels() && !host.anim_running {
                            host.dev.release_unused_targets();
                            host.glass_worker.reclaim_idle_scratch();
                        }
                    }
                    TIMER_GLASS => {
                        let now = clock::tick_ms();
                        // Backup for hardware clicks when a hook isn't available or loses its registration.
                        let down = host.watching_panels() && unsafe { GetAsyncKeyState(1)<0 || GetAsyncKeyState(2)<0 || GetAsyncKeyState(4)<0 };
                        if down && !host.panel_buttons_down
                            && unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetCapture() }.is_invalid()
                        {
                            let mut pt = POINT::default();
                            if unsafe { GetCursorPos(&mut pt) }.is_ok() { host.dismiss_outside(pt.x,pt.y); }
                        }
                        host.panel_buttons_down = down;
                        let picker_blink = host.picker_win.visible && !host.picker_win.closing
                            && host.picker_state.search.blink(now);
                        let bar_blink = host.bar_win.visible && !host.bar_win.closing
                            && matches!(host.bar_state.page, BarPage::Search | BarPage::Start)
                            && host.bar_state.search.blink(now);
                        if picker_blink || bar_blink { host.paint_visible_popups(); }
                        host.update_islands();
                        host.poll_glass_results();
                        host.submit_glass_sample();
                    }
                    TIMER_EVENT_SCAN => {
                        host.scan_debounce_armed = false;
                        unsafe { let _ = KillTimer(Some(host.main_hwnd), TIMER_EVENT_SCAN); }
                        host.check_coverage();
                        host.next_scan_ms = clock::tick_ms() + 4000;
                        host.bg_worker.request_scan();
                    }
                    TIMER_COVERAGE => {
                        host.coverage_debounce_armed = false;
                        unsafe { let _ = KillTimer(Some(host.main_hwnd), TIMER_COVERAGE); }
                        host.check_coverage();
                    }
                    TIMER_TICK => {
                        if !host.startup_reclaimed && !host.anim_running && !host.activity.paused()
                            && !host.watching_panels() && !host.catalog_busy
                        {
                            host.startup_reclaimed = true;
                            host.dev.release_unused_targets();
                            host.glass_worker.reclaim_idle_scratch();
                        }
                        if !host.pin_undo.available(clock::tick_ms()) && host.context_win.visible
                            && let Some(item) = host.context_state.items.first_mut()
                            && matches!(item.action, Some(ContextAction::UndoUnpin)) && item.enabled
                        {
                            item.enabled = false;
                            item.label = "撤销已过期".into();
                            host.paint_visible_popups();
                        }
                        // Explorer-only icons can disappear without a live tray notification.
                        if !host.activity.paused() && host.tray_panel_open() {
                            host.bg_worker.request_tray_scan();
                        }
                        let bar_changed = host.sync_clock_and_battery();
                        if bar_changed && !host.activity.paused() {
                            for i in 0..host.monitors.len() {
                                if host.prefs.dock_clock && host.monitors[i].dock_exposed {
                                    host.paint_dock(i);
                                }
                                if host.monitors[i].bar_visible {
                                    host.paint_menu_bar(i);
                                }
                            }
                        }
                        if let Some(ref mut g) = host.guard
                            && !g.pulse(None)
                        {
                            host.disable_replacement();
                        }
                        let now_ms = clock::tick_ms();
                        if !host.activity.paused() && now_ms >= host.next_scan_ms {
                            host.next_scan_ms = now_ms + 4000;
                            host.check_coverage();
                            host.bg_worker.request_scan();
                        }
                    }
                    TIMER_POINTER => {
                        host.poll_pointer_and_hooks();
                    }
                    TIMER_PREVIEW => {
                        host.on_preview_timer();
                    }
                    TIMER_PREVIEW_WATCH => {
                        host.poll_preview_watch();
                    }
                    TIMER_SWITCH_HOLD => {
                        host.show_switch_gallery();
                    }
                    TIMER_TRAY_SKIN => {
                        if host.tray_tracker.is_active() {
                            host.tray_tracker.poll(0);
                        } else {
                            unsafe { let _ = KillTimer(Some(host.main_hwnd), TIMER_TRAY_SKIN); }
                        }
                    }
                    TIMER_PROBE_EXIT => {
                        unsafe { PostQuitMessage(0) };
                    }
                    _ => {}
                }
                handled = Some(LRESULT(0));
            }
            WM_MOUSEMOVE => {
                let (px, py) = lparam_xy(lparam);
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                unsafe { let _ = TrackMouseEvent(&mut tme); }

                match role {
                    Some(WindowRole::Dock(idx)) => {
                        let scale = host.monitors[idx].display.scale as f32;
                        let x_dip = px as f32 / scale;
                        let y_dip = py as f32 / scale;
                        if let Some((g_idx, sx, sy, initial)) = host.grip_drag
                            && g_idx == idx
                        {
                            let mut cur = POINT::default();
                            if unsafe { GetCursorPos(&mut cur) }.is_ok() {
                                let new_sz = idock_core::layout::grip_icon_size(
                                    initial,
                                    (cur.x - sx) as f64,
                                    (cur.y - sy) as f64,
                                    host.prefs.edge,
                                    host.monitors[idx].display.scale,
                                );
                                if (new_sz - host.prefs.icon_size).abs() >= 1.0 {
                                    let mut next = host.prefs.clone();
                                    next.icon_size = new_sz;
                                    host.apply_preferences(next);
                                }
                            }
                        } else if let Some(ref mut press) = host.dock_press
                            && press.mon_idx == idx
                        {
                            // Drag-reorder vs Click threshold (`>= 4 DIP`, exact `DockControl.xaml.cs` parity!)
                            let (along, across) = host.monitors[idx].dock_state.window_to_strip(x_dip, y_dip);
                            if !press.dragging {
                                let dx = (px - press.down_x).abs() as f32 / scale;
                                let dy = (py - press.down_y).abs() as f32 / scale;
                                if dx >= 4.0 || dy >= 4.0 {
                                    if let DockHit::Item(item_idx) = press.hit {
                                        let (d_along, d_across) = host.monitors[idx]
                                            .dock_state
                                            .window_to_strip(press.down_x as f32 / scale, press.down_y as f32 / scale);
                                        if host.monitors[idx].dock_state.begin_drag_visual(
                                            item_idx,
                                            d_along as f64,
                                            d_across as f64,
                                        ) {
                                            press.dragging = true;
                                            host.monitors[idx].dock_state.hovered_hit = None;
                                        }
                                    }
                                }
                            }
                            if press.dragging {
                                let now = clock::tick_ms();
                                host.monitors[idx]
                                    .dock_state
                                    .update_drag_visual(along as f64, across as f64, now);
                                host.paint_dock(idx);
                                host.ensure_anim_timer();
                            }
                        } else {
                            let (along, _across) = host.monitors[idx].dock_state.window_to_strip(x_dip, y_dip);
                            let hovered_slot = host.monitors[idx].dock_state.hit_test(x_dip, y_dip);
                            let new_hit = hovered_slot.map(|(_, h)| h);
                            let on_grip = new_hit == Some(DockHit::SizeGrip);
                            let grip_changed = host.monitors[idx].dock_state.grip_hovered != on_grip;
                            let tip_changed = host.monitors[idx].dock_state.hovered_hit != new_hit;
                            host.monitors[idx].dock_state.grip_hovered = on_grip;
                            if tip_changed { host.monitors[idx].dock_state.tooltip_dark_ink = None; }
                            host.monitors[idx].dock_state.hovered_hit = new_hit;

                            if on_grip {
                                // `DockWindow.Grip.cs:GripEnter` resets magnification lens!
                                host.monitors[idx].dock_state.pointer_in_strip = false;
                                host.monitors[idx].dock_state.pointer_x = None;
                            } else {
                                let suppress_lens = host.settings_win.visible
                                    || host.picker_win.visible
                                    || host.context_win.visible;
                                if suppress_lens {
                                    host.monitors[idx].dock_state.pointer_in_strip = false;
                                    host.monitors[idx].dock_state.pointer_x = None;
                                } else {
                                    host.monitors[idx].dock_state.pointer_x = Some(along);
                                    host.monitors[idx].dock_state.pointer_in_strip = true;
                                }
                            }

                            if host.prefs.window_previews {
                                let next_hover = match hovered_slot {
                                    Some((slot_idx, DockHit::Item(i))) => host.monitors[idx]
                                        .dock_state
                                        .items
                                        .get(i)
                                        .filter(|it| it.running)
                                        .map(|it| (idx, slot_idx, it.id.clone())),
                                    _ => None,
                                };
                                if next_hover != host.preview_hover {
                                    host.preview_hover = next_hover;
                                    if host.preview_hover.is_some() {
                                        let delay = if host.preview_active_id.is_some() { 65 } else { 165 };
                                        host.arm_preview_timer(delay);
                                    } else if host.gallery_win.visible
                                        && host.gallery_state.mode == GalleryMode::Preview
                                    {
                                        host.arm_preview_timer(160);
                                    }
                                }
                            }
                            if grip_changed || tip_changed {
                                host.paint_dock(idx);
                            }
                            host.ensure_anim_timer();
                        }
                    }
                    Some(WindowRole::MenuBar(idx)) => {
                        let scale = host.monitors[idx].display.scale as f32;
                        let x_dip = px as f32 / scale;
                        let y_dip = py as f32 / scale;
                        let width_dip = host.monitors[idx].display.bounds.width() as f32 / scale;
                        let hits = host.monitors[idx].bar_state.layout_hits(&host.dev, width_dip);
                        let found = hits
                            .iter()
                            .find(|(_, r, _)| x_dip >= r.left && x_dip <= r.right && y_dip >= r.top && y_dip <= r.bottom)
                            .map(|(h, _, _)| *h);
                        if host.monitors[idx].bar_state.hovered != found {
                            host.monitors[idx].bar_state.hovered = found;
                            host.ensure_anim_timer();
                        }
                    }
                    Some(WindowRole::Settings) => {
                        let scale = host.monitors[host.settings_win.monitor_idx].display.scale as f32;
                        let x_dip = px as f32 / scale;
                        let y_dip = py as f32 / scale;
                        if let Some(drag_hit) = host.slider_drag {
                            if let Some((_, r)) = host.settings_state.hits.iter().find(|(h, _)| *h == drag_hit).copied() {
                                host.handle_settings_click(drag_hit, r, x_dip);
                            }
                        } else {
                            let found = host.settings_state.hit_test(x_dip, y_dip).map(|(h, _)| h);
                            if host.settings_state.hovered != found {
                                host.settings_state.hovered = found;
                                host.ensure_anim_timer();
                            }
                        }
                    }
                    Some(WindowRole::BarPanel) => {
                        let scale = host.monitors[host.bar_win.monitor_idx].display.scale as f32;
                        let x_dip = px as f32 / scale;
                        let y_dip = py as f32 / scale;
                        if host.vol_slider_drag {
                            if let Some((_, r)) = host.bar_state.hits.iter().find(|(h, _)| *h == BarHit::VolumeSlider).copied() {
                                host.handle_bar_click(BarHit::VolumeSlider, r, x_dip);
                            }
                        } else {
                            let found = host.bar_state.hit_test(x_dip, y_dip).map(|(h, _)| h);
                            if host.bar_state.hovered != found {
                                host.bar_state.hovered = found;
                                host.ensure_anim_timer();
                            }
                        }
                    }
                    Some(WindowRole::Picker) => {
                        let scale = host.monitors[host.picker_win.monitor_idx].display.scale as f32;
                        let hit = host.picker_state.hit_test(px as f32 / scale, py as f32 / scale);
                        if host.picker_state.hovered != Some(hit) {
                            host.picker_state.hovered = Some(hit);
                            host.ensure_anim_timer();
                        }
                    }
                    Some(WindowRole::Stage(i)) => host.hover_stage(i, Some((px, py))),
                    Some(WindowRole::Gallery) => {
                        let scale = host.monitors[host.gallery_win.monitor_idx].display.scale as f32;
                        let hit = host.gallery_state.hit_test(px as f32 / scale, py as f32 / scale);
                        if host.gallery_state.hovered != Some(hit) {
                            host.gallery_state.hovered = Some(hit);
                            host.ensure_anim_timer();
                        }
                    }
                    Some(WindowRole::ContextMenu) => {
                        let scale = host.monitors[host.context_win.monitor_idx].display.scale as f32;
                        let hit = host.context_state.hit_test(px as f32 / scale, py as f32 / scale);
                        if host.context_state.hovered != hit {
                            host.context_state.hovered = hit;
                            host.ensure_anim_timer();
                        }
                    }
                    None => {}
                }
                handled = Some(LRESULT(0));
            }
            WM_MOUSELEAVE => {
                match role {
                    Some(WindowRole::Dock(idx)) => {
                        if host.dock_press.is_none() && host.grip_drag.is_none() {
                            host.monitors[idx].dock_state.pointer_in_strip = false;
                            host.monitors[idx].dock_state.pointer_x = None;
                            host.monitors[idx].dock_state.hovered_hit = None;
                            host.monitors[idx].dock_state.grip_hovered = false;
                            if host.preview_hover.is_some() {
                                host.preview_hover = None;
                                host.arm_preview_timer(160);
                            }
                            host.paint_dock(idx);
                            host.ensure_anim_timer();
                        }
                    }
                    Some(WindowRole::MenuBar(idx)) => {
                        host.monitors[idx].bar_state.hovered = None;
                        host.ensure_anim_timer();
                    }
                    Some(WindowRole::Settings) => {
                        host.settings_state.hovered = None;
                        host.ensure_anim_timer();
                    }
                    Some(WindowRole::BarPanel) => {
                        host.bar_state.hovered = None;
                        host.ensure_anim_timer();
                    }
                    Some(WindowRole::Picker) => {
                        host.picker_state.hovered = None;
                        host.ensure_anim_timer();
                    }
                    Some(WindowRole::Stage(i)) => host.hover_stage(i, None),
                    Some(WindowRole::Gallery) => {
                        host.gallery_state.hovered = None;
                        host.ensure_anim_timer();
                    }
                    Some(WindowRole::ContextMenu) => {
                        host.context_state.hovered = None;
                        host.ensure_anim_timer();
                    }
                    _ => {}
                }
                handled = Some(LRESULT(0));
            }
            WM_LBUTTONDBLCLK => {
                if let Some(WindowRole::Dock(idx)) = role {
                    let (px, py) = lparam_xy(lparam);
                    let scale = host.monitors[idx].display.scale as f32;
                    if let Some((_, DockHit::SizeGrip)) = host.monitors[idx].dock_state.hit_test(px as f32 / scale, py as f32 / scale) {
                        let mut next = host.prefs.clone();
                        next.icon_size = 48.0;
                        host.apply_preferences(next);
                    }
                }
                handled = Some(LRESULT(0));
            }
            WM_LBUTTONDOWN => {
                let (px, py) = lparam_xy(lparam);
                match role {
                    Some(WindowRole::Dock(idx)) => {
                        // Capture foreground window BEFORE click actions (for WindowsClick minimize parity!)
                        host.pressed_from_hwnd = Some(windows_api::foreground_handle());
                        if host.gallery_win.visible && host.gallery_state.mode == GalleryMode::Preview {
                            host.finish_close_gallery();
                        }
                        host.finish_close_context_menu();
                        let scale = host.monitors[idx].display.scale as f32;
                        if let Some((slot_idx, hit)) = host.monitors[idx].dock_state.hit_test(px as f32 / scale, py as f32 / scale) {
                            unsafe { let _ = SetCapture(hwnd); }
                            if hit == DockHit::SizeGrip {
                                let mut cur = POINT::default();
                                if unsafe { GetCursorPos(&mut cur) }.is_ok() {
                                    host.grip_drag = Some((idx, cur.x, cur.y, host.prefs.icon_size));
                                    host.monitors[idx].dock_state.grip_active = true;
                                    host.monitors[idx].dock_state.pointer_in_strip = false;
                                    host.monitors[idx].dock_state.pointer_x = None;
                                    host.paint_dock(idx);
                                }
                            } else {
                                // Do NOT fire click on mouse-down! Record press so moving >=4 DIP starts
                                // smooth drag-reordering, and releasing without drag fires the click on mouse-up!
                                host.dock_press = Some(DockPressState {
                                    mon_idx: idx,
                                    slot_idx,
                                    hit,
                                    down_x: px,
                                    down_y: py,
                                    dragging: false,
                                });
                            }
                        } else {
                            // Clicking empty space on the Dock strip cleanly dismisses open panels
                            host.begin_close_settings();
                            host.begin_close_bar_panel();
                        }
                    }
                    Some(WindowRole::MenuBar(idx)) => {
                        let scale = host.monitors[idx].display.scale as f32;
                        let x_dip = px as f32 / scale;
                        let y_dip = py as f32 / scale;
                        let width_dip = host.monitors[idx].display.bounds.width() as f32 / scale;
                        let hits = host.monitors[idx].bar_state.layout_hits(&host.dev, width_dip);
                        if let Some((hit, _, _)) = hits.iter().find(|(_, r, _)| x_dip >= r.left && x_dip <= r.right && y_dip >= r.top && y_dip <= r.bottom) {
                            host.handle_menubar_click(idx, *hit);
                        }
                    }
                    Some(WindowRole::Settings) => {
                        let scale = host.monitors[host.settings_win.monitor_idx].display.scale as f32;
                        let x_dip = px as f32 / scale;
                        let y_dip = py as f32 / scale;
                        if let Some((hit, r)) = host.settings_state.hit_test(x_dip, y_dip) {
                            if matches!(
                                hit,
                                SettingsHit::SliderIconSize
                                    | SettingsHit::SliderRoundness
                                    | SettingsHit::SliderRefraction
                                    | SettingsHit::SliderSpacing
                                    | SettingsHit::SliderZoom
                                    | SettingsHit::SliderResponse
                            ) {
                                unsafe { let _ = SetCapture(hwnd); }
                                host.slider_drag = Some(hit);
                            }
                            host.handle_settings_click(hit, r, x_dip);
                        }
                    }
                    Some(WindowRole::BarPanel) => {
                        let scale = host.monitors[host.bar_win.monitor_idx].display.scale as f32;
                        let x_dip = px as f32 / scale;
                        let y_dip = py as f32 / scale;
                        if let Some((hit, r)) = host.bar_state.hit_test(x_dip, y_dip) {
                            if hit == BarHit::VolumeSlider {
                                unsafe { let _ = SetCapture(hwnd); }
                                host.vol_slider_drag = true;
                            }
                            host.handle_bar_click(hit, r, x_dip);
                        }
                    }
                    Some(WindowRole::Picker) => {
                        let scale = host.monitors[host.picker_win.monitor_idx].display.scale as f32;
                        match host.picker_state.hit_test(px as f32 / scale, py as f32 / scale) {
                            PickerHit::Backdrop | PickerHit::Close => host.begin_close_picker(),
                            PickerHit::Sheet => {
                                // Clicking blank space inside the central panel keeps it open!
                                activate_popup_for_input(hwnd);
                                host.focus_picker_search(false);
                            }
                            PickerHit::SearchBox => {
                                crate::widgets::search_click(&host.dev, host.picker_state.search_rect,
                                    &mut host.picker_state.search, px as f32 / scale);
                                host.picker_state.search.focus_caret(clock::tick_ms());
                                activate_popup_for_input(hwnd);
                                host.focus_picker_search(false);
                                let sr = host.picker_state.search_rect;
                                let search = &host.picker_state.search;
                                if let Some(edit) = host.picker_edit.filter(|_| !search.composing) {
                                    let units = search.text.chars().take(search.caret).map(char::len_utf16).sum();
                                    crate::picker_edit::place_caret(edit, units);
                                }
                                host.picker_state.search.anchor_ime_window(
                                    raw,
                                    (crate::widgets::search_caret_x(&host.dev, sr, &host.picker_state.search) * scale).round() as i32,
                                    ((sr.bottom + 2.0) * scale).round() as i32,
                                );
                                host.paint_visible_popups();
                            }
                            PickerHit::ClearSearch => {
                                host.picker_state.search.clear();
                                host.picker_state.search.focus_caret(clock::tick_ms());
                                host.picker_state.page = 0;
                                host.picker_state.selected = 0;
                                activate_popup_for_input(hwnd);
                                host.focus_picker_search(true);
                                host.paint_visible_popups();
                            }
                            PickerHit::TabDesktop => {
                                if !host.picker_state.desktop_tab {
                                    host.picker_state.desktop_tab = true;
                                    host.picker_state.page = 0;
                                    host.picker_state.selected = 0;
                                    host.picker_state
                                        .content_anim
                                        .trigger(-1, 36.0, host.opts.reduce_motion);
                                    host.paint_visible_popups();
                                    host.ensure_anim_timer();
                                }
                            }
                            PickerHit::TabApps => {
                                if host.picker_state.desktop_tab {
                                    host.picker_state.desktop_tab = false;
                                    host.picker_state.page = 0;
                                    host.picker_state.selected = 0;
                                    host.picker_state
                                        .content_anim
                                        .trigger(1, 36.0, host.opts.reduce_motion);
                                    host.paint_visible_popups();
                                    host.ensure_anim_timer();
                                }
                            }
                            PickerHit::PrevPage => {
                                if host.picker_state.page > 0 {
                                    host.picker_state.page -= 1;
                                    host.picker_state.selected = 0;
                                    host.picker_state
                                        .content_anim
                                        .trigger(-1, 42.0, host.opts.reduce_motion);
                                    host.paint_visible_popups();
                                    host.ensure_anim_timer();
                                }
                            }
                            PickerHit::NextPage => {
                                let max_p = host
                                    .picker_state
                                    .filtered_indices()
                                    .len()
                                    .div_ceil(DesktopPickerState::PAGE_SIZE)
                                    .saturating_sub(1);
                                if host.picker_state.page < max_p {
                                    host.picker_state.page += 1;
                                    host.picker_state.selected = 0;
                                    host.picker_state
                                        .content_anim
                                        .trigger(1, 42.0, host.opts.reduce_motion);
                                    host.paint_visible_popups();
                                    host.ensure_anim_timer();
                                }
                            }
                            PickerHit::RevealDesktop => {
                                host.begin_close_picker();
                                let _ = shell_commands::show_desktop();
                            }
                            PickerHit::Refresh => {
                                host.picker_icons.clear();
                                host.scan_picker();
                            }
                            PickerHit::Tile(orig) => {
                                let source = if host.picker_state.desktop_tab {
                                    &host.picker_state.desktop_items
                                } else {
                                    &host.picker_state.app_items
                                };
                                if let Some((entry, _)) = source.get(orig).cloned() {
                                    host.begin_close_picker();
                                    let _ = shell_commands::launch(&LaunchTarget {
                                        file_name: entry.target_path,
                                        argument: entry.arguments,
                                    });
                                }
                            }
                            PickerHit::PageDot(p) => {
                                host.picker_state.page = p;
                                host.picker_state.selected = 0;
                                host.paint_visible_popups();
                            }
                        }
                    }
                    Some(WindowRole::Stage(i)) => host.click_stage(i, px, py),
                    Some(WindowRole::Gallery) => {
                        let mon = host.gallery_win.monitor_idx;
                        let scale = host.monitors[mon].display.scale as f32;
                        match host.gallery_state.hit_test(px as f32 / scale, py as f32 / scale) {
                            GalleryHit::Backdrop | GalleryHit::Dismiss => {
                                host.begin_close_gallery();
                            }
                            GalleryHit::AppGroup(g_idx) => {
                                if let Some(card) = host
                                    .gallery_state
                                    .app_groups
                                    .get(g_idx)
                                    .and_then(|g| g.windows.first())
                                    .cloned()
                                {
                                    if card.window.minimized {
                                        host.trigger_flight(mon, &card.window, true);
                                    }
                                    host.finish_close_gallery();
                                    host.return_to_application(mon);
                                    thread::spawn(move || { let _ = windows_api::activate_window(&card.window); });
                                }
                            }
                            GalleryHit::Card(idx) => {
                                if let Some(card) = host.gallery_state.cards.get(idx).cloned() {
                                    if card.window.minimized {
                                        host.trigger_flight(mon, &card.window, true);
                                    }
                                    host.finish_close_gallery();
                                    host.return_to_application(mon);
                                    thread::spawn(move || { let _ = windows_api::activate_window(&card.window); });
                                }
                            }
                            hit @ (GalleryHit::CloseCard(_) | GalleryHit::CloseAppWindow(_)) => {
                                if let Some(win) = host.gallery_state.close_target(hit) {
                                    if host.gallery_state.mode == GalleryMode::Switch {
                                        // Disarm the pending Alt-up commit before requesting close.
                                        host.finish_close_gallery();
                                    }
                                    close_in_background(win);
                                }
                            }
                            GalleryHit::PrevPage => {
                                host.gallery_state.page = host.gallery_state.page.saturating_sub(1);
                                host.thumbnails.clear();
                                host.paint_visible_popups();
                            }
                            GalleryHit::NextPage => {
                                host.gallery_state.page += 1;
                                host.thumbnails.clear();
                                host.paint_visible_popups();
                            }
                            _ => {}
                        }
                    }
                    Some(WindowRole::ContextMenu) => {
                        let mon = host.context_win.monitor_idx;
                        let scale = host.monitors[mon].display.scale as f32;
                        if let Some(item_idx) = host.context_state.hit_test(px as f32 / scale, py as f32 / scale)
                            && let Some(action) = host.context_state.items.get(item_idx).and_then(|it| it.action.clone())
                        {
                            host.execute_context_action(mon, action);
                        } else {
                            host.begin_close_context_menu();
                        }
                    }
                    None => {}
                }
                handled = Some(LRESULT(0));
            }
            WM_LBUTTONUP => {
                unsafe { let _ = ReleaseCapture(); }
                if let Some(press) = host.dock_press.take() {
                    if press.dragging {
                        let mon_idx = press.mon_idx;
                        let before = host.monitors[mon_idx].dock_state.snapshot_before_reorder();
                        let completion = host.monitors[mon_idx].dock_state.drag.complete();
                        host.monitors[mon_idx].dock_state.drag_visual = None;
                        if let Some(res) = completion {
                            let mut pins = windows_pins::merge_pins(
                                host.prefs.pins.as_deref(),
                                host.prefs.known_windows_pins.as_deref(),
                                &host.imported_pins,
                            );
                            if res.requests_unpin && res.start_index < pins.len() {
                                host.pin_undo.remove(&mut pins, res.start_index, clock::tick_ms());
                                host.commit_pins(pins);
                            } else if res.requests_reorder
                                && res.start_index < pins.len()
                                && res.target_index < pins.len()
                                && res.start_index != res.target_index
                            {
                                let moved_pin = pins.remove(res.start_index);
                                pins.insert(res.target_index, moved_pin);
                                host.commit_pins(pins);
                            }
                        }
                        // Smooth 155ms CubicOut settle slide (`DockControl.Reorder.cs:SettlePositions`)
                        host.monitors[mon_idx].dock_state.apply_settle_from(&before);
                        host.paint_dock(mon_idx);
                        host.ensure_anim_timer();
                    } else {
                        host.handle_dock_click(press.mon_idx, press.slot_idx, press.hit);
                    }
                }
                if let Some((g_idx, _, _, _)) = host.grip_drag.take() {
                    host.monitors[g_idx].dock_state.grip_active = false;
                    host.paint_dock(g_idx);
                }
                host.slider_drag = None;
                host.vol_slider_drag = false;
                handled = Some(LRESULT(0));
            }
            WM_RBUTTONUP => {
                let (px, py) = lparam_xy(lparam);
                if let Some(WindowRole::Dock(idx)) = role {
                    if host.gallery_win.visible && host.gallery_state.mode == GalleryMode::Preview {
                        host.finish_close_gallery();
                    }
                    let scale = host.monitors[idx].display.scale as f32;
                    match host.monitors[idx].dock_state.hit_test(px as f32 / scale, py as f32 / scale) {
                        Some((slot_idx, DockHit::Item(i))) => {
                            host.open_dock_item_menu(idx, slot_idx, i);
                        }
                        Some((slot_idx, DockHit::ControlCenter)) => {
                            let anchor = host.dock_slot_anchor(idx, slot_idx);
                            host.open_context_menu_anchored(
                                idx,
                                anchor,
                                vec![
                                    ContextMenuItem::command("iDock 设置", ContextAction::OpenSettings),
                                    ContextMenuItem::command("控制中心", ContextAction::OpenCenter),
                                    ContextMenuItem::command("桌面菜单", ContextAction::OpenPicker),
                                    ContextMenuItem::separator(),
                                    ContextMenuItem::command("退出 iDock", ContextAction::Quit),
                                ],
                                None,
                            );
                        }
                        _ => {}
                    }
                } else if matches!(role, Some(WindowRole::BarPanel | WindowRole::MenuBar(_))) {
                    let mon = match role {
                        Some(WindowRole::MenuBar(idx)) => idx,
                        _ => host.bar_win.monitor_idx,
                    };
                    let m = &host.monitors[mon];
                    let scale = m.display.scale as f32;
                    let (x, y) = (px as f32 / scale, py as f32 / scale);
                    let item = if matches!(role, Some(WindowRole::MenuBar(_))) {
                        m.bar_state.layout_hits(&host.dev, m.display.bounds.width() as f32 / scale)
                            .into_iter().find_map(|(hit, r, _)| match hit {
                                MenuBarHit::TrayIcon(i) if x >= r.left && x < r.right && y >= r.top && y < r.bottom =>
                                    m.bar_state.inline_tray.get(i).cloned(),
                                _ => None,
                            })
                    } else if host.tray_panel_open() {
                        host.bar_state.hit_test(x, y).and_then(|(hit, _)| match hit {
                            BarHit::TrayItem(i) => host.bar_state.tray_items.get(i).cloned(),
                            _ => None,
                        })
                    } else { None };
                    if let Some(item) = item {
                        // Anchor to the event, even when the cursor has since crossed monitors.
                        let mut screen_pt = POINT { x: px, y: py };
                        if !unsafe { windows::Win32::Graphics::Gdi::ClientToScreen(hwnd, &mut screen_pt) }.as_bool() {
                            return;
                        }
                        let half = host.monitors[mon].display.px(12.0);
                        let rect = PixelRect::new(
                            screen_pt.x - half,
                            screen_pt.y - half,
                            screen_pt.x + half,
                            screen_pt.y + half,
                        );
                        let dark = !host.prefs.is_light_panel(read_system_light_theme());
                        let sent = if item.target.callable()
                            && let Some(ref ts) = host.tray_service
                        {
                            let owner_path = windows_api::executable_for_pid(item.target.pid);
                            host.tray_tracker.follow(rect, item.target.pid, owner_path, dark);
                            unsafe { let _ = SetTimer(Some(host.main_hwnd), TIMER_TRAY_SKIN, 32, None); }
                            ts.prepare_context(&item, rect);
                            ts.send_input(&item.target, 0x204, screen_pt.x, screen_pt.y)
                                && ts.send_input(&item.target, 0x205, screen_pt.x, screen_pt.y)
                        } else { false };
                        if !sent && let Some(uia_ref) = item.uia.clone() {
                            host.tray_tracker.follow(rect, 0, item.panel_path.clone(), dark);
                            unsafe { let _ = SetTimer(Some(host.main_hwnd), TIMER_TRAY_SKIN, 32, None); }
                            thread::spawn(move || {
                                let _ = tray::invoke_uia_tray_item(&uia_ref, true);
                            });
                        }
                    }
                }
                handled = Some(LRESULT(0));
            }
            WM_MOUSEWHEEL => {
                let delta = ((wparam.0 >> 16) as i16) as i32;
                if role == Some(WindowRole::Picker) {
                    let max_p = host
                        .picker_state
                        .filtered_indices()
                        .len()
                        .div_ceil(DesktopPickerState::PAGE_SIZE)
                        .saturating_sub(1);
                    let prev = host.picker_state.page;
                    if delta < 0 && prev < max_p {
                        host.picker_state.page = prev + 1;
                        host.picker_state.selected = 0;
                        host.picker_state
                            .content_anim
                            .trigger(1, 42.0, host.opts.reduce_motion);
                        host.paint_visible_popups();
                        host.ensure_anim_timer();
                    } else if delta > 0 && prev > 0 {
                        host.picker_state.page = prev - 1;
                        host.picker_state.selected = 0;
                        host.picker_state
                            .content_anim
                            .trigger(-1, 42.0, host.opts.reduce_motion);
                        host.paint_visible_popups();
                        host.ensure_anim_timer();
                    }
                    handled = Some(LRESULT(0));
                } else if role == Some(WindowRole::BarPanel)
                    && matches!(host.bar_state.page, BarPage::Start | BarPage::Search | BarPage::Tray)
                {
                    if host.bar_state.page == BarPage::Search {
                        host.bar_state.move_result(if delta < 0 { 1 } else { -1 });
                    } else if delta < 0 {
                        host.bar_state.start_scroll = host.bar_state.start_scroll.saturating_add(1);
                    } else if delta > 0 {
                        host.bar_state.start_scroll = host.bar_state.start_scroll.saturating_sub(1);
                    }
                    host.paint_visible_popups();
                    handled = Some(LRESULT(0));
                }
            }
            crate::picker_edit::SYNC if role == Some(WindowRole::BarPanel) && matches!(host.bar_state.page, BarPage::Start | BarPage::Search) => {
                if let Some(edit) = host.search_edit.filter(|edit| edit.0 as isize == lparam.0) {
                    let (text, caret) = crate::picker_edit::read(edit);
                    let bar = &mut host.bar_state;
                    if bar.search.text != text {
                        bar.start_scroll = 0;
                        bar.search_selected = 0;
                        bar.search.text = text;
                    }
                    bar.search.caret = caret;
                    match wparam.0 as u32 {
                        WM_IME_STARTCOMPOSITION => bar.search.on_ime_start(),
                        WM_IME_COMPOSITION => {
                            use windows::Win32::UI::Input::Ime::GCS_COMPSTR;
                            bar.search.on_ime_composition(lparam.0, GCS_COMPSTR.0 as isize);
                        }
                        WM_IME_ENDCOMPOSITION => bar.search.on_ime_end(),
                        _ => {}
                    }
                    host.paint_visible_popups();
                }
                handled = Some(LRESULT(0));
            }
            crate::picker_edit::SYNC if role == Some(WindowRole::Picker) => {
                if let Some(edit) = host.picker_edit.filter(|e| e.0 as isize == lparam.0) {
                    let (text, caret) = crate::picker_edit::read(edit);
                    let picker = &mut host.picker_state;
                    if picker.search.text != text {
                        picker.page = 0;
                        picker.selected = 0;
                        picker.search.text = text;
                    }
                    picker.search.caret = caret;
                    match wparam.0 as u32 {
                        WM_IME_STARTCOMPOSITION => picker.search.on_ime_start(),
                        WM_IME_COMPOSITION => {
                            // Native EDIT commits the result. Mirror only pending composition.
                            use windows::Win32::UI::Input::Ime::GCS_COMPSTR;
                            picker.search.on_ime_composition(lparam.0, GCS_COMPSTR.0 as isize);
                        }
                        WM_IME_ENDCOMPOSITION => picker.search.on_ime_end(),
                        _ => {}
                    }
                    host.paint_visible_popups();
                }
                handled = Some(LRESULT(0));
            }
            WM_IME_STARTCOMPOSITION => {
                if role == Some(WindowRole::Picker) {
                    let scale = host.monitors[host.picker_win.monitor_idx].display.scale as f32;
                    let sr = host.picker_state.search_rect;
                    host.picker_state.search.on_ime_start();
                    host.picker_state.search.anchor_ime_window(
                        raw,
                        (crate::widgets::search_caret_x(&host.dev, sr, &host.picker_state.search) * scale).round() as i32,
                        ((sr.bottom + 2.0) * scale).round() as i32,
                    );
                } else if role == Some(WindowRole::BarPanel) {
                    let scale = host.monitors[host.bar_win.monitor_idx].display.scale as f32;
                    let sr = host.bar_state.search_rect;
                    host.bar_state.search.on_ime_start();
                    host.bar_state.search.anchor_ime_window(
                        raw,
                        (crate::widgets::search_caret_x(&host.dev, sr, &host.bar_state.search) * scale).round() as i32,
                        ((sr.bottom + 2.0) * scale).round() as i32,
                    );
                }
            }
            WM_IME_COMPOSITION => {
                if role == Some(WindowRole::Picker) {
                    let committed = host.picker_state.search.on_ime_composition(raw, lparam.0);
                    if committed {
                        host.picker_state.page = 0;
                        host.picker_state.selected = 0;
                        // Prevent DefWindowProcW from re-emitting committed CJK chars via WM_CHAR!
                        handled = Some(LRESULT(0));
                    }
                    host.paint_visible_popups();
                } else if role == Some(WindowRole::BarPanel) {
                    let committed = host.bar_state.search.on_ime_composition(raw, lparam.0);
                    if committed {
                        host.bar_state.start_scroll = 0;
                        handled = Some(LRESULT(0));
                    }
                    host.paint_visible_popups();
                }
            }
            WM_IME_ENDCOMPOSITION => {
                if role == Some(WindowRole::Picker) {
                    host.picker_state.search.on_ime_end();
                    host.paint_visible_popups();
                } else if role == Some(WindowRole::BarPanel) {
                    host.bar_state.search.on_ime_end();
                    host.paint_visible_popups();
                }
            }
            WM_CHAR => {
                if let Some(ch) = char::from_u32(wparam.0 as u32) {
                    if role == Some(WindowRole::Picker) && host.picker_state.search.on_char(ch) {
                        host.picker_state.page = 0;
                        host.picker_state.selected = 0;
                        host.paint_visible_popups();
                        handled = Some(LRESULT(0));
                    } else if role == Some(WindowRole::BarPanel)
                        && matches!(host.bar_state.page, BarPage::Start | BarPage::Search)
                        && host.bar_state.search.on_char(ch)
                    {
                        host.bar_state.start_scroll = 0;
                        host.paint_visible_popups();
                        handled = Some(LRESULT(0));
                    }
                }
            }
            WM_KEYDOWN => {
                let vk = wparam.0 as u16;
                if vk == VK_ESCAPE.0 {
                    if let Some(press) = host.dock_press.take() {
                        unsafe { let _ = ReleaseCapture(); }
                        let m = &mut host.monitors[press.mon_idx];
                        m.dock_state.drag.cancel();
                        m.dock_state.drag_visual = None;
                        host.paint_dock(press.mon_idx);
                    } else if let Some((g_idx, _, _, initial)) = host.grip_drag.take() {
                        unsafe { let _ = ReleaseCapture(); }
                        host.monitors[g_idx].dock_state.grip_active = false;
                        let mut next = host.prefs.clone();
                        next.icon_size = initial;
                        host.apply_preferences(next);
                    } else if (role == Some(WindowRole::Picker) && host.picker_state.search.composing)
                        || (role == Some(WindowRole::BarPanel) && host.bar_state.search.composing) {
                        // Let Windows IME cancel active composition cleanly first
                    } else {
                        host.begin_close_all_popups();
                    }
                    handled = Some(LRESULT(0));
                } else if role == Some(WindowRole::ContextMenu) {
                    if vk == VK_UP.0 {
                        host.context_state.move_selection(-1);
                        host.ensure_anim_timer();
                        host.paint_visible_popups();
                        handled = Some(LRESULT(0));
                    } else if vk == VK_DOWN.0 {
                        host.context_state.move_selection(1);
                        host.ensure_anim_timer();
                        host.paint_visible_popups();
                        handled = Some(LRESULT(0));
                    } else if vk == VK_RETURN.0 {
                        let mon = host.context_win.monitor_idx;
                        if let Some(i) = host.context_state.hovered
                            && let Some(act) = host.context_state.items.get(i).and_then(|it| it.action.clone())
                        {
                            host.execute_context_action(mon, act);
                        }
                        handled = Some(LRESULT(0));
                    }
                } else if role == Some(WindowRole::Picker) {
                    let ctrl = unsafe { GetAsyncKeyState(VK_CONTROL.0 as i32) < 0 };
                    if vk == VK_TAB.0 && ctrl {
                        let next_desktop = !host.picker_state.desktop_tab;
                        host.picker_state.desktop_tab = next_desktop;
                        host.picker_state.page = 0;
                        host.picker_state.selected = 0;
                        host.picker_state.content_anim.trigger(
                            if next_desktop { -1 } else { 1 },
                            36.0,
                            host.opts.reduce_motion,
                        );
                        host.paint_visible_popups();
                        host.ensure_anim_timer();
                        handled = Some(LRESULT(0));
                    } else if vk == VK_RETURN.0 && !host.picker_state.search.composing {
                        let filtered = host.picker_state.filtered_indices();
                        let abs_idx = host.picker_state.page * DesktopPickerState::PAGE_SIZE
                            + host.picker_state.selected;
                        if let Some(&orig) = filtered.get(abs_idx) {
                            let source = if host.picker_state.desktop_tab {
                                &host.picker_state.desktop_items
                            } else {
                                &host.picker_state.app_items
                            };
                            if let Some((entry, _)) = source.get(orig).cloned() {
                                host.begin_close_picker();
                                let _ = shell_commands::launch(&LaunchTarget {
                                    file_name: entry.target_path,
                                    argument: entry.arguments,
                                });
                            }
                        }
                        handled = Some(LRESULT(0));
                    } else if vk == VK_PRIOR.0 || vk == VK_NEXT.0 {
                        let max_p = host
                            .picker_state
                            .filtered_indices()
                            .len()
                            .div_ceil(DesktopPickerState::PAGE_SIZE)
                            .saturating_sub(1);
                        let prev = host.picker_state.page;
                        let next = if vk == VK_NEXT.0 {
                            (prev + 1).min(max_p)
                        } else {
                            prev.saturating_sub(1)
                        };
                        if next != prev {
                            host.picker_state.page = next;
                            host.picker_state.selected = 0;
                            host.picker_state.content_anim.trigger(
                                if next > prev { 1 } else { -1 },
                                42.0,
                                host.opts.reduce_motion,
                            );
                            host.paint_visible_popups();
                            host.ensure_anim_timer();
                        }
                        handled = Some(LRESULT(0));
                    } else if (vk == VK_UP.0 || vk == VK_DOWN.0)
                        || ((vk == VK_LEFT.0 || vk == VK_RIGHT.0) && host.picker_state.search.text.is_empty())
                    {
                        let total = host.picker_state.filtered_indices().len();
                        if total > 0 {
                            let cur = (host.picker_state.page * DesktopPickerState::PAGE_SIZE
                                + host.picker_state.selected) as isize;
                            let delta: isize = match vk {
                                v if v == VK_LEFT.0 => -1,
                                v if v == VK_RIGHT.0 => 1,
                                v if v == VK_UP.0 => -(DesktopPickerState::COLUMNS as isize),
                                _ => DesktopPickerState::COLUMNS as isize,
                            };
                            let next = (cur + delta).clamp(0, (total - 1) as isize) as usize;
                            let next_page = next / DesktopPickerState::PAGE_SIZE;
                            if next_page != host.picker_state.page {
                                let dir = if next_page > host.picker_state.page { 1 } else { -1 };
                                host.picker_state.page = next_page;
                                host.picker_state
                                    .content_anim
                                    .trigger(dir, 42.0, host.opts.reduce_motion);
                                host.ensure_anim_timer();
                            }
                            host.picker_state.selected = next % DesktopPickerState::PAGE_SIZE;
                            host.paint_visible_popups();
                        }
                        handled = Some(LRESULT(0));
                    } else if host.picker_state.search.on_key_nav(vk) {
                        host.paint_visible_popups();
                        handled = Some(LRESULT(0));
                    }
                } else if role == Some(WindowRole::BarPanel)
                    && matches!(host.bar_state.page, BarPage::Start | BarPage::Search)
                {
                    if host.bar_state.page == BarPage::Search && !host.bar_state.search.composing
                        && matches!(vk, 13 | 38 | 40 | 33 | 34)
                    {
                        let bar = &mut host.bar_state;
                        if vk == VK_RETURN.0 {
                            if let Some(hit) = bar.selected_result() {
                                host.handle_bar_click(hit, Default::default(), 0.);
                            }
                        } else {
                            bar.move_result(match vk { 38 => -1, 40 => 1, 33 => -6, _ => 6 });
                            host.paint_visible_popups();
                        }
                        handled = Some(LRESULT(0));
                    } else if vk == VK_RETURN.0 && !host.bar_state.search.composing {
                        let q = host.bar_state.search.text.trim().to_lowercase();
                        if let Some(entry) = host
                            .bar_state
                            .catalog_items
                            .iter()
                            .find(|it| q.is_empty() || crate::panels::matches_name(&it.label, &q))
                            .cloned()
                        {
                            host.begin_close_bar_panel();
                            let _ = shell_commands::launch(&LaunchTarget {
                                file_name: entry.target_path,
                                argument: entry.arguments,
                            });
                        }
                        handled = Some(LRESULT(0));
                    } else if host.bar_state.search.on_key_nav(vk) {
                        host.paint_visible_popups();
                        handled = Some(LRESULT(0));
                    }
                }
            }
            WM_DPICHANGED | WM_DISPLAYCHANGE => {
                host.glass_worker.refresh_display();
                host.submit_glass_sample();
                handled = Some(LRESULT(0));
            }
            _ => {}
        }
    });

    if let Some(path) = island_drag { island::drag_file(hwnd, &path); }
    if let Some(res) = handled {
        res
    } else {
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }
}

#[allow(dead_code)]
const _KEEP_MENU_BAR_H: f32 = MENU_BAR_HEIGHT_DIP;
