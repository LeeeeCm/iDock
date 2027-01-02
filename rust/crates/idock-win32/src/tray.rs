use idock_core::layout::PixelRect;
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::GetWindowRgnBox;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::{
    SafeArrayGetElement, SafeArrayGetLBound, SafeArrayGetUBound,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, REG_BINARY, REG_SZ, REG_VALUE_TYPE, RegCloseKey,
    RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement3, IUIAutomationInvokePattern,
    TreeScope_Descendants, UIA_ClassNamePropertyId, UIA_InvokePatternId,
};
use windows::Win32::UI::Shell::{
    ExtractIconExW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW, NOTIFYICONIDENTIFIER, Shell_NotifyIconGetRect, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CopyIcon, CreateWindowExW, DefWindowProcW, DestroyIcon,
    DestroyWindow, DispatchMessageW, FindWindowExW, FindWindowW, GetMessageW, GetShellWindow,
    GetSystemMetrics, GetWindowThreadProcessId, HICON, HWND_MESSAGE, IMAGE_ICON, IsWindowVisible,
    KillTimer, LR_DEFAULTCOLOR, LR_DEFAULTSIZE, LoadImageW, MSG, PostMessageW, PostQuitMessage,
    RegisterClassW, RegisterWindowMessageW, SM_CXSMICON, SM_CYSMICON, SMTO_ABORTIFHUNG,
    SMTO_BLOCK, SendMessageTimeoutW, SendNotifyMessageW, SetTimer, TranslateMessage,
    UnregisterClassW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_COPYDATA, WM_TIMER, WNDCLASSW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows_core::{GUID, Interface, PCWSTR};

use crate::clock;
use crate::displays;
use crate::shell_artwork::{self, IconBitmap, hicon_to_bgra};
use crate::taskbar::{ExplorerTrays, Tray, TrayWindows, process_image_path, wide};

pub const APP_TRAY_ID: u32 = 0x1D0C;
pub const APP_TRAY_CALLBACK: u32 = WM_APP + 0x5D0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayTarget {
    pub owner: isize,
    pub pid: u32,
    pub thread: u32,
    pub id: u32,
    pub callback: u32,
    pub version: u32,
    pub guid: GUID,
}

impl TrayTarget {
    pub fn alive(&self) -> bool {
        if self.owner == 0 {
            return false;
        }
        let mut pid = 0u32;
        let tid = unsafe {
            GetWindowThreadProcessId(HWND(self.owner as *mut c_void), Some(&mut pid))
        };
        tid != 0 && pid == self.pid && tid == self.thread
    }

    pub fn callable(&self) -> bool {
        (0x0400..=0xFFFF).contains(&self.callback) && self.alive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiaTrayRef {
    pub root: isize,
    pub bridge: isize,
    pub runtime_id: Vec<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayItem {
    pub key: String,
    pub name: String,
    pub initial_name: String,
    pub icon: Option<IconBitmap>,
    pub hidden: bool,
    pub target: TrayTarget,
    pub panel_path: Option<String>,
    pub uia: Option<UiaTrayRef>,
    pub exe_path: Option<String>,
}

#[derive(Debug, Clone)]
struct ActiveContextRect {
    owner: isize,
    id: u32,
    guid: GUID,
    rect: PixelRect,
    expires_ms: i64,
}

struct SharedTrayState {
    shell: Tray,
    created_msg: u32,
    stopped: AtomicBool,
    handle: AtomicIsize,
    generation: AtomicU32,
    items: Mutex<HashMap<String, TrayItem>>,
    context_rect: Mutex<Option<ActiveContextRect>>,
    notified_msg_owners: Mutex<HashSet<isize>>,
    on_changed: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
}

/// Notification area `Shell_TrayWnd` proxy service matching `TrayService.cs` + `Discovery` + `Input`
/// including all uncommitted x64 zero-extension, `NIM_SETVERSION` fallback, and startup `HWND_MESSAGE` discovery fixes.
pub struct TrayService {
    shared: Arc<SharedTrayState>,
    worker: Option<JoinHandle<()>>,
}

impl TrayService {
    pub fn start(primary_shell: Tray, taskbar_created_msg: u32) -> Self {
        let shared = Arc::new(SharedTrayState {
            shell: primary_shell,
            created_msg: taskbar_created_msg,
            stopped: AtomicBool::new(false),
            handle: AtomicIsize::new(0),
            generation: AtomicU32::new(0),
            items: Mutex::new(HashMap::new()),
            context_rect: Mutex::new(None),
            notified_msg_owners: Mutex::new(HashSet::new()),
            on_changed: Mutex::new(None),
        });
        let s = Arc::clone(&shared);
        let worker = thread::Builder::new()
            .name("iDock notification area".into())
            .spawn(move || run_tray_thread(s))
            .ok();
        Self { shared, worker }
    }

    pub fn set_on_changed(&self, cb: impl Fn() + Send + Sync + 'static) {
        *self.shared.on_changed.lock().unwrap() = Some(Box::new(cb));
    }

    pub fn snapshot(&self) -> Vec<TrayItem> {
        let guard = self.shared.items.lock().unwrap();
        let mut out: Vec<TrayItem> = guard
            .values()
            .filter(|i| !i.hidden && i.target.alive())
            .cloned()
            .collect();
        out.sort_by(|a, b| a.key.cmp(&b.key));
        out
    }

    /// Registers the clicked 24-DIP screen rectangle for 1800ms so `Shell_NotifyIconGetRect`
    /// returns the exact clicked center in the iDock tray panel.
    pub fn prepare_context(&self, item: &TrayItem, click_rect: PixelRect) {
        *self.shared.context_rect.lock().unwrap() = Some(ActiveContextRect {
            owner: item.target.owner,
            id: item.target.id,
            guid: item.target.guid,
            rect: click_rect,
            expires_ms: clock::tick_ms() + 1800,
        });
    }

    /// Sends a mouse/context callback to a registered tray icon (exact v4 / v3 / legacy encoding).
    pub fn send_input(&self, target: &TrayTarget, code: u32, x: i32, y: i32) -> bool {
        if !target.callable() {
            return false;
        }
        unsafe {
            // Uncommitted upgrade: allow foreground on LBUTTONDOWN (0x201), RBUTTONDOWN (0x204), NIN_KEYSELECT (0x401).
            if matches!(code, 0x201 | 0x204 | 0x401) {
                let _ = AllowSetForegroundWindow(target.pid);
            }
            let send = |c: u32| -> bool {
                let (wparam, lparam) = if target.version == 4 {
                    let wp = ((x as u16) as usize) | (((y as u16) as usize) << 16);
                    let lp = ((target.id as u16) as usize) << 16 | ((c as u16) as usize);
                    (WPARAM(wp), LPARAM(lp as isize))
                } else {
                    (WPARAM(target.id as usize), LPARAM(c as isize))
                };
                PostMessageW(
                    Some(HWND(target.owner as *mut c_void)),
                    target.callback,
                    wparam,
                    lparam,
                )
                .is_ok()
            };
            let ok = send(code);
            if ok && target.version >= 3 {
                if code == 0x202 {
                    let _ = send(0x400); // NIN_SELECT
                } else if code == 0x205 {
                    let _ = send(0x007B); // WM_CONTEXTMENU
                }
            }
            ok
        }
    }

    pub fn discover_message_only(&self) {
        let s = Arc::clone(&self.shared);
        thread::spawn(move || check_message_only(&s));
    }
}

impl Drop for TrayService {
    fn drop(&mut self) {
        self.shared.stopped.store(true, Ordering::SeqCst);
        let h = self.shared.handle.load(Ordering::SeqCst);
        if h != 0 {
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(h as *mut c_void)),
                    windows::Win32::UI::WindowsAndMessaging::WM_CLOSE,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}

thread_local! {
    static TRAY_CTX: std::cell::RefCell<Option<Arc<SharedTrayState>>> = const { std::cell::RefCell::new(None) };
}

fn run_tray_thread(shared: Arc<SharedTrayState>) {
    let explorer = ExplorerTrays;
    for _ in 0..80 {
        if shared.stopped.load(Ordering::SeqCst)
            || !explorer.exists(shared.shell)
            || !explorer.shown(shared.shell)
        {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    let cls_w = wide("Shell_TrayWnd");
    let shell_now = unsafe { FindWindowW(PCWSTR(cls_w.as_ptr()), PCWSTR::null()) }
        .map(|h| h.0 as isize)
        .unwrap_or(0);
    if shared.stopped.load(Ordering::SeqCst)
        || !explorer.exists(shared.shell)
        || explorer.shown(shared.shell)
        || shell_now != shared.shell.handle
    {
        return;
    }

    let hinst = unsafe { GetModuleHandleW(None).unwrap_or_default() };
    let wc = WNDCLASSW {
        lpfnWndProc: Some(tray_wndproc),
        hInstance: hinst.into(),
        lpszClassName: PCWSTR(cls_w.as_ptr()),
        ..Default::default()
    };
    if unsafe { RegisterClassW(&wc) } == 0 {
        return;
    }

    TRAY_CTX.with(|c| *c.borrow_mut() = Some(Arc::clone(&shared)));
    let title_w = wide("iDock");
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0),
            PCWSTR(cls_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            WINDOW_STYLE(WS_POPUP.0),
            0,
            0,
            0,
            0,
            None,
            None,
            Some(hinst.into()),
            None,
        )
    };

    if let Ok(hwnd) = hwnd {
        shared.handle.store(hwnd.0 as isize, Ordering::SeqCst);
        let top = unsafe { FindWindowW(PCWSTR(cls_w.as_ptr()), PCWSTR::null()) }
            .map(|h| h.0 as isize)
            .unwrap_or(0);
        if top == hwnd.0 as isize && !shared.stopped.load(Ordering::SeqCst) {
            if shared.created_msg != 0 {
                unsafe {
                    let _ = SendNotifyMessageW(
                        HWND(0xFFFF as *mut c_void),
                        shared.created_msg,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
                let s2 = Arc::clone(&shared);
                thread::spawn(move || check_message_only(&s2));
            }
            unsafe {
                let _ = SetTimer(Some(hwnd), 1, 1000, None);
            }
            let mut msg = MSG::default();
            while !shared.stopped.load(Ordering::SeqCst)
                && unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0
            {
                unsafe {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            unsafe {
                let _ = KillTimer(Some(hwnd), 1);
            }
        }
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }

    shared.handle.store(0, Ordering::SeqCst);
    unsafe {
        let _ = UnregisterClassW(PCWSTR(cls_w.as_ptr()), Some(hinst.into()));
    }
    shared.items.lock().unwrap().clear();
    TRAY_CTX.with(|c| *c.borrow_mut() = None);
}

unsafe extern "system" fn tray_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == windows::Win32::UI::WindowsAndMessaging::WM_CLOSE {
        unsafe { PostQuitMessage(0) };
        return LRESULT(0);
    }
    if msg == WM_TIMER && wparam.0 == 1 {
        TRAY_CTX.with(|cell| {
            if let Some(ref shared) = *cell.borrow() {
                let explorer = ExplorerTrays;
                if shared.stopped.load(Ordering::SeqCst) || !explorer.exists(shared.shell) {
                    unsafe { PostQuitMessage(0) };
                    return;
                }
                let cls_w = wide("Shell_TrayWnd");
                let front = unsafe { FindWindowW(PCWSTR(cls_w.as_ptr()), PCWSTR::null()) }
                    .map(|h| h.0 as isize)
                    .unwrap_or(0);
                if front == shared.shell.handle {
                    let _ = displays::set_window_pos(hwnd.0 as isize, -1, 0, 0, 0, 0, 0x213);
                }
                let mut items = shared.items.lock().unwrap();
                let before = items.len();
                items.retain(|_, item| item.target.alive());
                if items.len() != before {
                    drop(items);
                    notify_changed(shared);
                }
            }
        });
        return LRESULT(0);
    }
    if msg == WM_COPYDATA && lparam.0 != 0 {
        let mut handled_result: Option<isize> = None;
        TRAY_CTX.with(|cell| {
            if let Some(ref shared) = *cell.borrow() {
                handled_result = Some(handle_copy_data(shared, wparam.0 as isize, lparam.0));
            }
        });
        if let Some(res) = handled_result {
            return LRESULT(res);
        }
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn handle_copy_data(shared: &SharedTrayState, sender: isize, lparam: isize) -> isize {
    let packet = unsafe { &*(lparam as *const COPYDATASTRUCT) };
    if packet.lpData.is_null()
        || packet.cbData == 0
        || packet.cbData > 65536
        || !ExplorerTrays.exists(shared.shell)
    {
        return 0;
    }
    if !matches!(packet.dwData, 0 | 1 | 3) {
        return 0;
    }
    let stopped = shared.stopped.load(Ordering::SeqCst);
    if packet.dwData == 3 && !stopped {
        if let Some(packed) = resolve_context_rect(shared, sender, packet) {
            return packed;
        }
    }
    let mut accepted = false;
    let mut needs_add = false;
    if packet.dwData == 1 && !stopped {
        accepted = receive_icon_packet(shared, sender, packet, &mut needs_add);
    }
    let mut mirror_res = 0usize;
    unsafe {
        let _ = SendMessageTimeoutW(
            HWND(shared.shell.handle as *mut c_void),
            WM_COPYDATA,
            WPARAM(sender as usize),
            LPARAM(lparam),
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            350,
            Some(&mut mirror_res),
        );
    }
    if needs_add {
        return 0;
    }
    if accepted && mirror_res == 0 {
        1
    } else {
        mirror_res as isize
    }
}

fn read_u32_le(base: *const u8, off: usize) -> u32 {
    unsafe { std::ptr::read_unaligned(base.add(off).cast::<u32>()) }
}

fn read_guid(base: *const u8, off: usize) -> GUID {
    unsafe { std::ptr::read_unaligned(base.add(off).cast::<GUID>()) }
}

fn guid_is_zero(g: &GUID) -> bool {
    g.data1 == 0 && g.data2 == 0 && g.data3 == 0 && g.data4 == [0u8; 8]
}

fn guid_hex(g: &GUID) -> String {
    format!(
        "{:08x}{:04x}{:04x}{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        g.data1, g.data2, g.data3, g.data4[0], g.data4[1], g.data4[2], g.data4[3], g.data4[4],
        g.data4[5], g.data4[6], g.data4[7]
    )
}

fn resolve_context_rect(
    shared: &SharedTrayState,
    sender: isize,
    packet: &COPYDATASTRUCT,
) -> Option<isize> {
    if packet.cbData != 40 {
        return None;
    }
    let data = packet.lpData.cast::<u8>();
    if read_u32_le(data, 0) != 0x3475_3423 || read_u32_le(data, 8) != 32 {
        return None;
    }
    let part = read_u32_le(data, 4);
    if part != 1 && part != 2 {
        return None;
    }
    // Uncommitted fix: zero-extend 32-bit HWND on x64 and permit owner==0 when GUID is non-empty.
    let owner = read_u32_le(data, 16) as usize as isize;
    let id = read_u32_le(data, 20);
    let guid = read_guid(data, 24);
    let bad_owner = if guid_is_zero(&guid) {
        owner == 0 || owner != sender
    } else {
        owner != 0 && owner != sender
    };
    if bad_owner {
        return None;
    }
    let ctx = shared.context_rect.lock().unwrap().clone()?;
    if clock::tick_ms() > ctx.expires_ms {
        return None;
    }
    let matched = if !guid_is_zero(&guid) {
        ctx.guid == guid
    } else {
        ctx.owner == owner && ctx.id == id
    };
    if !matched {
        return None;
    }
    let packed = if part == 1 {
        ((ctx.rect.left as u16) as u32) | (((ctx.rect.top as u16) as u32) << 16)
    } else {
        ((ctx.rect.width() as u16) as u32) | (((ctx.rect.height() as u16) as u32) << 16)
    };
    Some(packed as isize)
}

fn receive_icon_packet(
    shared: &SharedTrayState,
    sender: isize,
    packet: &COPYDATASTRUCT,
    needs_add: &mut bool,
) -> bool {
    *needs_add = false;
    if packet.cbData < 964 {
        return false;
    }
    let data = packet.lpData.cast::<u8>();
    if read_u32_le(data, 0) != 0x3475_3423 || read_u32_le(data, 8) != 956 {
        return false;
    }
    let op = read_u32_le(data, 4);
    let flags = read_u32_le(data, 20);
    // Uncommitted fix: zero-extend 32-bit HWND on x64.
    let owner = read_u32_le(data, 12) as usize as isize;
    if owner == 0 || sender != owner || op > 4 || op == 3 {
        return false;
    }
    let mut pid = 0u32;
    let tid = unsafe { GetWindowThreadProcessId(HWND(owner as *mut c_void), Some(&mut pid)) };
    if tid == 0 || pid == 0 {
        return false;
    }
    let id = read_u32_le(data, 16);
    let guid = if (flags & 32) != 0 {
        read_guid(data, 944)
    } else {
        GUID::zeroed()
    };
    let mut key = if guid_is_zero(&guid) {
        format!("{owner}:{id}")
    } else {
        guid_hex(&guid)
    };

    let mut items = shared.items.lock().unwrap();
    let mut old = items.get(&key).cloned();

    // Uncommitted NIM_SETVERSION fallback lookup (raw GUID or unique (owner, id, pid, tid)).
    if old.is_none() && op == 4 {
        let raw_guid = read_guid(data, 944);
        if !guid_is_zero(&raw_guid) {
            let gk = guid_hex(&raw_guid);
            if let Some(found) = items.get(&gk).cloned() {
                key = gk;
                old = Some(found);
            }
        }
        if old.is_none() {
            let matches: Vec<(String, TrayItem)> = items
                .iter()
                .filter(|(_, v)| {
                    v.target.owner == owner
                        && v.target.id == id
                        && v.target.pid == pid
                        && v.target.thread == tid
                })
                .take(2)
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            if matches.len() == 1 {
                key = matches[0].0.clone();
                old = Some(matches[0].1.clone());
            }
        }
    }

    if let Some(ref existing) = old
        && (existing.target.owner != owner
            || existing.target.pid != pid
            || existing.target.thread != tid)
    {
        if existing.target.alive() {
            return false;
        }
        old = None;
    }

    if op == 2 {
        let removed = items.remove(&key).is_some();
        drop(items);
        if removed {
            notify_changed(shared);
        }
        return old.is_some();
    }

    if op == 4 {
        let version = read_u32_le(data, 808);
        let Some(mut prev) = old else {
            return false;
        };
        if !matches!(version, 0 | 3 | 4) {
            return false;
        }
        prev.target.version = version;
        items.insert(key, prev);
        drop(items);
        notify_changed(shared);
        return true;
    }

    if old.is_none() && items.len() >= 1024 {
        return false;
    }
    if op == 1 && old.is_none() && (flags & 7) == 0 {
        return false;
    }

    let icon = if (flags & 2) != 0 {
        // Uncommitted fix: zero-extend 32-bit HICON on x64.
        let hicon_raw = read_u32_le(data, 28) as usize as isize;
        snapshot_hicon(hicon_raw)
    } else {
        old.as_ref().and_then(|o| o.icon.clone())
    };

    let name = if (flags & 4) != 0 {
        let tip_slice = unsafe { std::slice::from_raw_parts(data.add(32).cast::<u16>(), 128) };
        let end = tip_slice.iter().position(|&c| c == 0).unwrap_or(128);
        String::from_utf16_lossy(&tip_slice[..end]).trim().to_string()
    } else {
        old.as_ref().map(|o| o.name.clone()).unwrap_or_default()
    };

    let hidden = if (flags & 8) != 0 && (read_u32_le(data, 292) & 1) != 0 {
        (read_u32_le(data, 288) & 1) != 0
    } else {
        old.as_ref().is_some_and(|o| o.hidden)
    };

    let callback = if (flags & 1) != 0 {
        read_u32_le(data, 24)
    } else {
        old.as_ref().map_or(0, |o| o.target.callback)
    };

    let version = if op == 0 {
        0
    } else {
        old.as_ref().map_or(0, |o| o.target.version)
    };

    let target = TrayTarget {
        owner,
        pid,
        thread: tid,
        id,
        callback,
        version,
        guid,
    };
    *needs_add = op == 1 && old.is_none() && !target.callable();
    let item_key = old
        .as_ref()
        .map(|o| o.key.clone())
        .unwrap_or_else(|| {
            let n = shared.generation.fetch_add(1, Ordering::Relaxed) + 1;
            format!("live-{n}")
        });
    let initial_name = old
        .as_ref()
        .filter(|o| !o.initial_name.is_empty())
        .map(|o| o.initial_name.clone())
        .unwrap_or_else(|| name.clone());
    let panel_path = process_image_path(pid);

    let callable = target.callable();
    items.insert(
        key,
        TrayItem {
            key: item_key,
            name,
            initial_name,
            icon,
            hidden,
            target,
            panel_path: panel_path.clone(),
            uia: None,
            exe_path: panel_path,
        },
    );
    drop(items);
    notify_changed(shared);
    callable
}

fn snapshot_hicon(raw: isize) -> Option<IconBitmap> {
    if raw == 0 {
        return None;
    }
    let copied = unsafe { CopyIcon(HICON(raw as *mut c_void)).ok()? };
    let bmp = hicon_to_bgra(copied);
    unsafe {
        let _ = DestroyIcon(copied);
    }
    bmp.filter(|b| b.width <= 512 && b.height <= 512)
}

fn notify_changed(shared: &SharedTrayState) {
    if shared.stopped.load(Ordering::SeqCst) {
        return;
    }
    if let Some(ref cb) = *shared.on_changed.lock().unwrap() {
        cb();
    }
}

/// Discovers `HWND_MESSAGE` tray icon hosts via `HKCU\Control Panel\NotifyIconSettings` +
/// `Shell_NotifyIconGetRect` and sends each verified owner `TaskbarCreated` once.
fn check_message_only(shared: &SharedTrayState) {
    if shared.created_msg == 0 || shared.stopped.load(Ordering::SeqCst) {
        return;
    }
    let reg_entries = read_notify_icon_settings();
    if reg_entries.is_empty() {
        return;
    }

    let mut after = HWND::default();
    loop {
        if shared.stopped.load(Ordering::SeqCst) {
            break;
        }
        let Ok(hwnd) = (unsafe { FindWindowExW(Some(HWND_MESSAGE), Some(after), PCWSTR::null(), PCWSTR::null()) }) else {
            break;
        };
        if hwnd.is_invalid() {
            break;
        }
        after = hwnd;
        let raw = hwnd.0 as isize;
        if shared.notified_msg_owners.lock().unwrap().contains(&raw) {
            continue;
        }
        let mut pid = 0u32;
        if unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) } == 0 || pid == 0 {
            continue;
        }
        let Some(exe) = process_image_path(pid) else {
            continue;
        };
        let matching_uids: Vec<u32> = reg_entries
            .iter()
            .filter(|(path, _)| path.eq_ignore_ascii_case(&exe))
            .map(|(_, uid)| *uid)
            .collect();
        if matching_uids.is_empty() {
            continue;
        }
        for uid in matching_uids {
            let ident = NOTIFYICONIDENTIFIER {
                cbSize: std::mem::size_of::<NOTIFYICONIDENTIFIER>() as u32,
                hWnd: hwnd,
                uID: uid,
                guidItem: GUID::zeroed(),
            };
            if unsafe { Shell_NotifyIconGetRect(&ident) }.is_ok() {
                let mut set = shared.notified_msg_owners.lock().unwrap();
                if set.insert(raw) {
                    drop(set);
                    unsafe {
                        let _ = SendNotifyMessageW(hwnd, shared.created_msg, WPARAM(0), LPARAM(0));
                    }
                }
                break;
            }
        }
    }
}

fn read_notify_icon_settings() -> Vec<(String, u32)> {
    let sub = wide(r"Control Panel\NotifyIconSettings");
    let mut root = HKEY::default();
    if unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sub.as_ptr()),
            Some(0),
            KEY_READ,
            &mut root,
        )
    }
    .is_err()
    {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut idx = 0u32;
    loop {
        let mut name_buf = [0u16; 128];
        let mut name_len = name_buf.len() as u32;
        if unsafe {
            RegEnumKeyExW(
                root,
                idx,
                Some(windows_core::PWSTR(name_buf.as_mut_ptr())),
                &mut name_len,
                None,
                None,
                None,
                None,
            )
        }
        .is_err()
        {
            break;
        }
        idx += 1;
        let sub_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
        let mut child = HKEY::default();
        let child_w = wide(&sub_name);
        if unsafe {
            RegOpenKeyExW(root, PCWSTR(child_w.as_ptr()), Some(0), KEY_READ, &mut child)
        }
        .is_ok()
        {
            if let (Some(exe), Some(uid)) = (
                read_reg_sz(child, "ExecutablePath"),
                read_reg_u32(child, "UID"),
            ) {
                out.push((expand_known_folder_prefix(&exe), uid));
            }
            unsafe {
                let _ = RegCloseKey(child);
            }
        }
    }
    unsafe {
        let _ = RegCloseKey(root);
    }
    out
}

fn read_reg_sz(key: HKEY, name: &str) -> Option<String> {
    let n = wide(name);
    let mut kind = REG_VALUE_TYPE(0);
    let mut buf = [0u16; 512];
    let mut bytes = (buf.len() * 2) as u32;
    unsafe {
        RegQueryValueExW(
            key,
            PCWSTR(n.as_ptr()),
            None,
            Some(&mut kind),
            Some(buf.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
        .ok()
        .ok()?;
    }
    if kind != REG_SZ || bytes < 2 {
        return None;
    }
    let slice = &buf[..(bytes as usize / 2)];
    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    Some(String::from_utf16_lossy(&slice[..end]))
}

fn read_reg_u32(key: HKEY, name: &str) -> Option<u32> {
    let n = wide(name);
    let mut val = 0u32;
    let mut bytes = 4u32;
    unsafe {
        RegQueryValueExW(
            key,
            PCWSTR(n.as_ptr()),
            None,
            None,
            Some((&mut val as *mut u32).cast()),
            Some(&mut bytes),
        )
        .ok()
        .ok()?;
    }
    Some(val)
}

#[test]
fn tray_paths_preserve_unicode_and_expand_known_folders() {
    let path = format!(r"C:\{}\托盘.exe", "中".repeat(13));
    assert_eq!(expand_known_folder_prefix(&path), path);
    let known = r"{F1B32785-6FBA-4FCF-9D55-7B8E7F157091}\托盘.exe";
    if let Ok(base) = std::env::var("LOCALAPPDATA") {
        assert_eq!(expand_known_folder_prefix(known), format!(r"{base}\托盘.exe"));
    }
}

fn expand_known_folder_prefix(path: &str) -> String {
    const MAP: [(&str, &str); 4] = [
        ("{6D809377-6AF0-444B-8957-A3773F02200E}", "ProgramFiles"),
        ("{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}", "ProgramFiles(x86)"),
        ("{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}", "SystemRoot"),
        ("{F1B32785-6FBA-4FCF-9D55-7B8E7F157091}", "LOCALAPPDATA"),
    ];
    for (guid, env_key) in MAP {
        if let Some((prefix, suffix)) = path.split_at_checked(guid.len())
            && prefix.eq_ignore_ascii_case(guid)
        {
            if let Ok(base) = std::env::var(env_key) {
                let prefix = if env_key == "SystemRoot" {
                    format!("{base}\\System32")
                } else {
                    base
                };
                return format!("{prefix}{suffix}");
            }
        }
    }
    path.to_string()
}

/// Computes visible window bounds compensating for transparent window regions (`GetWindowRgnBox`).
pub fn visible_popup_rect(hwnd: isize) -> Option<PixelRect> {
    let outer = displays::get_window_rect(hwnd)?;
    let mut rgn = RECT::default();
    let kind = unsafe { GetWindowRgnBox(HWND(hwnd as *mut c_void), &mut rgn) };
    if kind.0 > 1 && rgn.right > rgn.left && rgn.bottom > rgn.top {
        Some(PixelRect::new(
            outer.left + rgn.left,
            outer.top + rgn.top,
            outer.left + rgn.right,
            outer.top + rgn.bottom,
        ))
    } else {
        Some(outer)
    }
}

/// Registers iDock's own notification icon matching `AppTray.cs` using the embedded
/// black-background `iDock.ico` resource (ID 1) at crisp system tray DPI.
pub struct AppTrayIcon {
    hwnd: HWND,
    hicon: HICON,
    owns_icon: bool,
    registered: bool,
}

impl AppTrayIcon {
    fn load_embedded_tray_icon() -> (HICON, bool) {
        unsafe {
            // 1. Load resource ID 1 (`src/Assets/iDock.ico`, 11 DPI sizes) at exact tray small-icon size
            if let Ok(hmod) = GetModuleHandleW(None) {
                let cx = GetSystemMetrics(SM_CXSMICON).max(16);
                let cy = GetSystemMetrics(SM_CYSMICON).max(16);
                if let Ok(h) = LoadImageW(
                    Some(hmod.into()),
                    PCWSTR(1usize as *const u16),
                    IMAGE_ICON,
                    cx,
                    cy,
                    LR_DEFAULTCOLOR,
                ) && !h.is_invalid()
                {
                    return (HICON(h.0), true);
                }
                if let Ok(h) = LoadImageW(
                    Some(hmod.into()),
                    PCWSTR(1usize as *const u16),
                    IMAGE_ICON,
                    0,
                    0,
                    LR_DEFAULTSIZE | LR_DEFAULTCOLOR,
                ) && !h.is_invalid()
                {
                    return (HICON(h.0), true);
                }
            }
            // 2. Fallback: ExtractIconExW from current exe (matches C# `AppTray.cs`)
            if let Ok(exe) = std::env::current_exe() {
                let exe_w = wide(&exe.to_string_lossy());
                let mut large = HICON::default();
                let mut small = HICON::default();
                if ExtractIconExW(PCWSTR(exe_w.as_ptr()), 0, Some(&mut large), Some(&mut small), 1) > 0 {
                    if !small.is_invalid() {
                        if !large.is_invalid() {
                            let _ = DestroyIcon(large);
                        }
                        return (small, true);
                    }
                    if !large.is_invalid() {
                        return (large, true);
                    }
                }
            }
            (
                windows::Win32::UI::WindowsAndMessaging::LoadIconW(
                    None,
                    windows::Win32::UI::WindowsAndMessaging::IDI_APPLICATION,
                )
                .unwrap_or_default(),
                false,
            )
        }
    }

    fn build_nid(&self) -> NOTIFYICONDATAW {
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: APP_TRAY_ID,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: APP_TRAY_CALLBACK,
            hIcon: self.hicon,
            ..Default::default()
        };
        let tip = wide("iDock");
        for (dst, &src) in nid.szTip.iter_mut().zip(tip.iter()) {
            *dst = src;
        }
        nid
    }

    pub fn register(hwnd: isize) -> Self {
        let h = HWND(hwnd as *mut c_void);
        let (hicon, owns_icon) = Self::load_embedded_tray_icon();
        let mut this = Self {
            hwnd: h,
            hicon,
            owns_icon,
            registered: false,
        };
        this.re_register();
        this
    }

    pub fn re_register(&mut self) {
        let nid = self.build_nid();
        let ok = unsafe {
            Shell_NotifyIconW(NIM_ADD, &nid).as_bool()
                || Shell_NotifyIconW(NIM_MODIFY, &nid).as_bool()
        };
        self.registered = ok;
    }
}

impl Drop for AppTrayIcon {
    fn drop(&mut self) {
        if self.registered {
            let nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.hwnd,
                uID: APP_TRAY_ID,
                ..Default::default()
            };
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            }
            self.registered = false;
        }
        if self.owns_icon && !self.hicon.is_invalid() {
            unsafe {
                let _ = DestroyIcon(self.hicon);
            }
            self.hicon = HICON::default();
            self.owns_icon = false;
        }
    }
}

pub fn register_taskbar_created_msg() -> u32 {
    let w = wide("TaskbarCreated");
    unsafe { RegisterWindowMessageW(PCWSTR(w.as_ptr())) }
}

// ---------------------------------------------------------------------------
// Explorer UIA Tray Discovery + NotifyIconSettings PNG Snapshot + TrayContext
// (Exact port of C# `TrayItems.cs`, `TraySnapshot.cs`, and `TrayContext.cs`)
// ---------------------------------------------------------------------------

fn shell_pid() -> u32 {
    let sh = unsafe { GetShellWindow() };
    if sh.is_invalid() {
        return 0;
    }
    let mut pid = 0u32;
    if unsafe { GetWindowThreadProcessId(sh, Some(&mut pid)) } != 0 {
        pid
    } else {
        0
    }
}

fn owned_by_shell(hwnd: HWND, spid: u32) -> bool {
    if hwnd.is_invalid() || spid == 0 {
        return false;
    }
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) != 0 && pid == spid }
}

fn tray_bridge(root: HWND) -> HWND {
    let cls = wide("Windows.UI.Composition.DesktopWindowContentBridge");
    if let Ok(child) = unsafe { FindWindowExW(Some(root), None, PCWSTR(cls.as_ptr()), PCWSTR::null()) }
        && !child.is_invalid()
    {
        child
    } else {
        root
    }
}

fn find_explorer_shell_tray(spid: u32) -> Option<HWND> {
    let cls = wide("Shell_TrayWnd");
    let mut after = HWND::default();
    loop {
        let Ok(h) = (unsafe { FindWindowExW(None, Some(after), PCWSTR(cls.as_ptr()), PCWSTR::null()) }) else {
            return None;
        };
        if h.is_invalid() {
            return None;
        }
        if owned_by_shell(h, spid) {
            return Some(h);
        }
        after = h;
    }
}

fn find_overflow_window(spid: u32) -> Option<HWND> {
    for cls_name in ["TopLevelWindowForOverflowXamlIsland", "NotifyIconOverflowWindow"] {
        let cls = wide(cls_name);
        if let Ok(h) = unsafe { FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR::null()) }
            && !h.is_invalid()
            && owned_by_shell(h, spid)
        {
            return Some(h);
        }
    }
    None
}

/// Returns `true` in preview mode when Explorer has not lazily materialized its overflow XAML island yet.
pub fn needs_explorer_overflow() -> bool {
    let spid = shell_pid();
    if spid == 0 {
        return false;
    }
    let has_overflow = find_overflow_window(spid).is_some();
    let shell_vis = find_explorer_shell_tray(spid)
        .is_some_and(|h| unsafe { IsWindowVisible(h).as_bool() });
    !has_overflow && shell_vis
}

/// Invokes Explorer's native "Show hidden icons" chevron once via UIA so Windows creates its
/// overflow XAML tree and iDock can enumerate all hidden icons (`TrayItems.OpenOverflow`).
pub fn open_explorer_overflow() -> bool {
    let spid = shell_pid();
    let Some(shell) = find_explorer_shell_tray(spid) else {
        return false;
    };
    if !unsafe { IsWindowVisible(shell).as_bool() } {
        return false;
    }
    let bridge = tray_bridge(shell);
    if !owned_by_shell(bridge, spid) {
        return false;
    }
    with_uia(|uia| {
        let root = unsafe { uia.ElementFromHandle(bridge).ok()? };
        let cond = unsafe {
            uia.CreatePropertyCondition(
                UIA_ClassNamePropertyId,
                &VARIANT::from("SystemTray.NormalButton"),
            )
            .ok()?
        };
        let all = unsafe { root.FindAll(TreeScope_Descendants, &cond).ok()? };
        let count = unsafe { all.Length().ok()? };
        for i in 0..count {
            let Ok(el) = (unsafe { all.GetElement(i) }) else { continue };
            let aid = unsafe { el.CurrentAutomationId().ok().map(|b| b.to_string()).unwrap_or_default() };
            let enabled = unsafe { el.CurrentIsEnabled().ok().is_some_and(|b| b.as_bool()) };
            let name = unsafe { el.CurrentName().ok().map(|b| b.to_string()).unwrap_or_default() };
            if aid == "SystemTrayIcon"
                && enabled
                && matches!(
                    name.as_str(),
                    "显示隐藏的图标" | "显示隐藏图标" | "Show hidden icons"
                )
                && let Ok(pat_unk) = unsafe { el.GetCurrentPattern(UIA_InvokePatternId) }
                && let Ok(inv) = pat_unk.cast::<IUIAutomationInvokePattern>()
                && unsafe { inv.Invoke() }.is_ok()
            {
                return Some(true);
            }
        }
        Some(false)
    })
    .unwrap_or(false)
}

fn with_uia<T>(f: impl FnOnce(&IUIAutomation) -> Option<T>) -> Option<T> {
    let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let need_uninit = hr.is_ok();
    let res = unsafe { CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }
        .ok()
        .and_then(|uia| f(&uia));
    if need_uninit {
        unsafe { CoUninitialize() };
    }
    res
}

fn read_runtime_id(el: &windows::Win32::UI::Accessibility::IUIAutomationElement) -> Option<Vec<i32>> {
    let psa = unsafe { el.GetRuntimeId().ok()? };
    if psa.is_null() {
        return None;
    }
    let lo = unsafe { SafeArrayGetLBound(psa, 1).ok()? };
    let hi = unsafe { SafeArrayGetUBound(psa, 1).ok()? };
    if hi < lo || (hi - lo) > 64 {
        return None;
    }
    let mut out = Vec::with_capacity((hi - lo + 1) as usize);
    for idx in lo..=hi {
        let mut val = 0i32;
        if unsafe { SafeArrayGetElement(psa, &idx, (&mut val as *mut i32).cast()) }.is_ok() {
            out.push(val);
        }
    }
    if out.is_empty() { None } else { Some(out) }
}

struct RegTrayMeta {
    tip_norm: String,
    tip_line_norm: String,
    file_norm: String,
    product_norm: String,
    exe_path: String,
    subkey: String,
}

fn norm_tray_str(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

fn match_score(name: &str, candidate: &str) -> usize {
    if candidate.chars().count() < 2 {
        return 0;
    }
    if candidate == name {
        return 10_000;
    }
    let mut common = 0usize;
    for (a, b) in name.chars().zip(candidate.chars()) {
        if a == b {
            common += 1;
        } else {
            break;
        }
    }
    let min_len = name.chars().count().min(candidate.chars().count());
    if common >= 4 || (common >= 2 && common == min_len) {
        common
    } else {
        0
    }
}

fn load_reg_tray_meta() -> Vec<RegTrayMeta> {
    let sub = wide(r"Control Panel\NotifyIconSettings");
    let mut root = HKEY::default();
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub.as_ptr()), Some(0), KEY_READ, &mut root) }.is_err() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut idx = 0u32;
    loop {
        let mut name_buf = [0u16; 128];
        let mut name_len = name_buf.len() as u32;
        if unsafe {
            RegEnumKeyExW(
                root,
                idx,
                Some(windows_core::PWSTR(name_buf.as_mut_ptr())),
                &mut name_len,
                None,
                None,
                None,
                None,
            )
        }
        .is_err()
        {
            break;
        }
        idx += 1;
        let sub_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
        let child_w = wide(&sub_name);
        let mut child = HKEY::default();
        if unsafe { RegOpenKeyExW(root, PCWSTR(child_w.as_ptr()), Some(0), KEY_READ, &mut child) }.is_ok() {
            let raw_exe = read_reg_sz(child, "ExecutablePath").unwrap_or_default();
            let exe = expand_known_folder_prefix(&raw_exe);
            let mut tip = read_reg_sz(child, "InitialTooltip").unwrap_or_default();
            if tip.trim().is_empty() && read_reg_sz(child, "IconGuid").is_some() && !exe.is_empty() {
                if let Some(folder) = std::path::Path::new(&exe)
                    .parent()
                    .and_then(|p| p.file_name())
                    .and_then(|n| n.to_str())
                    && folder.len() >= 3
                    && !folder.starts_with('{')
                {
                    tip = folder.to_string();
                }
            }
            let first_line = tip.lines().next().unwrap_or("");
            let file_stem = std::path::Path::new(&exe)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("");
            let product = std::path::Path::new(&exe)
                .parent()
                .and_then(|p| {
                    if p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.eq_ignore_ascii_case("Application")) {
                        p.parent().and_then(|pp| pp.file_name()).and_then(|n| n.to_str())
                    } else {
                        None
                    }
                })
                .unwrap_or("");
            out.push(RegTrayMeta {
                tip_norm: norm_tray_str(&tip),
                tip_line_norm: norm_tray_str(first_line),
                file_norm: norm_tray_str(file_stem),
                product_norm: norm_tray_str(product),
                exe_path: exe,
                subkey: sub_name,
            });
            unsafe { let _ = RegCloseKey(child); }
        }
    }
    unsafe { let _ = RegCloseKey(root); }
    out
}

fn read_reg_binary(subkey: &str, value_name: &str) -> Option<Vec<u8>> {
    let full = wide(&format!(r"Control Panel\NotifyIconSettings\{subkey}"));
    let mut key = HKEY::default();
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(full.as_ptr()), Some(0), KEY_READ, &mut key) }.is_err() {
        return None;
    }
    let val_w = wide(value_name);
    let mut kind = REG_VALUE_TYPE(0);
    let mut size = 0u32;
    let ok1 = unsafe { RegQueryValueExW(key, PCWSTR(val_w.as_ptr()), None, Some(&mut kind), None, Some(&mut size)) }.is_ok();
    if !ok1 || kind != REG_BINARY || size < 24 || size > 1_048_576 {
        unsafe { let _ = RegCloseKey(key); }
        return None;
    }
    let mut buf = vec![0u8; size as usize];
    let ok2 = unsafe {
        RegQueryValueExW(key, PCWSTR(val_w.as_ptr()), None, Some(&mut kind), Some(buf.as_mut_ptr()), Some(&mut size))
    }
    .is_ok();
    unsafe { let _ = RegCloseKey(key); }
    if ok2 { Some(buf) } else { None }
}

fn decode_png_to_icon_bitmap(bytes: &[u8]) -> Option<IconBitmap> {
    if bytes.len() < 24 || !bytes.starts_with(&[137, 80, 78, 71, 13, 10, 26, 10]) {
        return None;
    }
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let info = reader.info();
    if info.width == 0 || info.height == 0 || info.width > 512 || info.height > 512 {
        return None;
    }
    let mut raw = vec![0u8; reader.output_buffer_size()];
    let frame = reader.next_frame(&mut raw).ok()?;
    let data = &raw[..frame.buffer_size()];
    let w = frame.width;
    let h = frame.height;
    let pixels = (w as usize) * (h as usize);
    let mut bgra = vec![0u8; pixels * 4];
    match frame.color_type {
        png::ColorType::Rgba => {
            for i in 0..pixels {
                let r = data[i * 4] as u32;
                let g = data[i * 4 + 1] as u32;
                let b = data[i * 4 + 2] as u32;
                let a = data[i * 4 + 3] as u32;
                bgra[i * 4] = ((b * a + 127) / 255) as u8;
                bgra[i * 4 + 1] = ((g * a + 127) / 255) as u8;
                bgra[i * 4 + 2] = ((r * a + 127) / 255) as u8;
                bgra[i * 4 + 3] = a as u8;
            }
        }
        png::ColorType::Rgb => {
            for i in 0..pixels {
                bgra[i * 4] = data[i * 3 + 2];
                bgra[i * 4 + 1] = data[i * 3 + 1];
                bgra[i * 4 + 2] = data[i * 3];
                bgra[i * 4 + 3] = 255;
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for i in 0..pixels {
                let v = data[i * 2] as u32;
                let a = data[i * 2 + 1] as u32;
                let p = ((v * a + 127) / 255) as u8;
                bgra[i * 4] = p;
                bgra[i * 4 + 1] = p;
                bgra[i * 4 + 2] = p;
                bgra[i * 4 + 3] = a as u8;
            }
        }
        png::ColorType::Grayscale => {
            for i in 0..pixels {
                let v = data[i];
                bgra[i * 4] = v;
                bgra[i * 4 + 1] = v;
                bgra[i * 4 + 2] = v;
                bgra[i * 4 + 3] = 255;
            }
        }
        _ => return None,
    }
    Some(IconBitmap { width: w, height: h, bgra: bgra.into() })
}

fn best_tray_meta<'a>(meta: &'a [RegTrayMeta], label: &str) -> Option<&'a RegTrayMeta> {
    let norm = norm_tray_str(label);
    let line_norm = norm_tray_str(label.lines().next().unwrap_or(label));
    let best = meta
        .iter()
        .map(|m| {
            let s1 = match_score(&norm, &m.tip_norm);
            let s2 = match_score(&line_norm, &m.tip_line_norm);
            let s3 = match_score(&norm, &m.file_norm);
            let s4 = match_score(&line_norm, &m.product_norm);
            // Several notification icons can share an executable. Prefer the
            // exact full tooltip, then the first line, before generic file art.
            (m, (s1.max(s2).max(s3).max(s4), s1, s2))
        })
        .max_by_key(|(_, s)| *s);

    let (m, score) = best?;
    (score.0 != 0).then_some(m)
}

fn enrich_tray_item_art(meta: &[RegTrayMeta], label: &str) -> (Option<IconBitmap>, Option<String>) {
    let Some(m) = best_tray_meta(meta, label) else {
        return (None, None);
    };
    let exe = if !m.exe_path.is_empty() && std::path::Path::new(&m.exe_path).exists() {
        Some(m.exe_path.clone())
    } else {
        None
    };
    // Always show our live embedded black-background iDock icon instead of a stale cached C# PNG!
    if norm_tray_str(label) == "idock"
        && let Ok(cur) = std::env::current_exe()
    {
        let cur_str = cur.to_string_lossy().into_owned();
        if let Some(ic) = shell_artwork::load_shell_icon(&cur_str, 32, 24) {
            return (Some(ic), Some(cur_str));
        }
    }
    let icon = read_reg_binary(&m.subkey, "IconSnapshot")
        .and_then(|bytes| decode_png_to_icon_bitmap(&bytes))
        .or_else(|| exe.as_deref().and_then(|p| shell_artwork::load_shell_icon(p, 32, 24)));
    (icon, exe)
}

/// Enumerates ALL live notification icons currently present in Windows Explorer's taskbar AND
/// Windows 11 hidden tray overflow (`TopLevelWindowForOverflowXamlIsland`), enriched with their
/// real PNG icons from `NotifyIconSettings` (exact port of C# `TrayItems.Read` + `TraySnapshot`).
pub fn read_explorer_tray_items() -> Vec<TrayItem> {
    let spid = shell_pid();
    if spid == 0 {
        return Vec::new();
    }
    let shell = find_explorer_shell_tray(spid);
    let overflow = find_overflow_window(spid);
    let mut roots = Vec::new();
    if let Some(ov) = overflow {
        roots.push((ov, false));
    }
    if let Some(sh) = shell {
        roots.push((sh, true));
    }
    if roots.is_empty() {
        return Vec::new();
    }

    let raw_buttons: Vec<(String, String, isize, isize, Vec<i32>)> = with_uia(|uia| {
        let mut found = Vec::new();
        let cond = unsafe {
            uia.CreatePropertyCondition(
                UIA_ClassNamePropertyId,
                &VARIANT::from("SystemTray.NormalButton"),
            )
            .ok()?
        };
        for (root_hwnd, is_shell_bar) in roots {
            if !owned_by_shell(root_hwnd, spid) {
                continue;
            }
            let bridge = tray_bridge(root_hwnd);
            if !owned_by_shell(bridge, spid) {
                continue;
            }
            let Ok(root_el) = (unsafe { uia.ElementFromHandle(bridge) }) else {
                continue;
            };
            let Ok(all) = (unsafe { root_el.FindAll(TreeScope_Descendants, &cond) }) else {
                continue;
            };
            let Ok(count) = (unsafe { all.Length() }) else {
                continue;
            };
            for i in 0..count {
                let Ok(el) = (unsafe { all.GetElement(i) }) else {
                    continue;
                };
                if is_shell_bar {
                    let aid = unsafe {
                        el.CurrentAutomationId()
                            .ok()
                            .map(|b| b.to_string())
                            .unwrap_or_default()
                    };
                    if aid != "NotifyItemIcon" {
                        continue;
                    }
                }
                let name = unsafe {
                    el.CurrentName()
                        .ok()
                        .map(|b| b.to_string())
                        .unwrap_or_default()
                };
                if name.trim().is_empty() {
                    continue;
                }
                // A right-click-only icon may expose ShowContextMenu but no left-click Invoke.
                if unsafe { el.GetCurrentPattern(UIA_InvokePatternId) }.is_err()
                    && el.cast::<IUIAutomationElement3>().is_err()
                {
                    continue;
                }
                let Some(rid) = read_runtime_id(&el) else {
                    continue;
                };
                let rid_str: Vec<String> = rid.iter().map(|n| n.to_string()).collect();
                let key = format!("uia-{}-{}", bridge.0 as isize, rid_str.join("."));
                found.push((key, name, root_hwnd.0 as isize, bridge.0 as isize, rid));
            }
        }
        Some(found)
    })
    .unwrap_or_default();

    if raw_buttons.is_empty() {
        return Vec::new();
    }
    let meta = load_reg_tray_meta();

    let mut out = Vec::new();
    for (key, raw_name, root, bridge, runtime_id) in raw_buttons {
        let name = raw_name.trim().to_string();
        let (icon, exe_path) = enrich_tray_item_art(&meta, &name);
        out.push(TrayItem {
            key,
            initial_name: name.clone(),
            name,
            icon,
            hidden: false,
            target: TrayTarget {
                owner: 0,
                pid: 0,
                thread: 0,
                id: 0,
                callback: 0,
                version: 0,
                guid: GUID::zeroed(),
            },
            panel_path: exe_path.clone(),
            uia: Some(UiaTrayRef { root, bridge, runtime_id }),
            exe_path,
        });
    }
    deduplicate_explorer(out)
}

fn tray_path(item: &TrayItem) -> &str {
    item.exe_path.as_deref().filter(|p| !p.is_empty())
        .or(item.panel_path.as_deref()).unwrap_or("").trim()
}

// Preserve punctuation and secondary lines: both can distinguish accounts.
fn tray_label(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

fn compatible_paths(a: &TrayItem, b: &TrayItem) -> bool {
    let (a, b) = (tray_path(a), tray_path(b));
    a.is_empty() || b.is_empty() || a.eq_ignore_ascii_case(b)
}

fn deduplicate_explorer(fallback: Vec<TrayItem>) -> Vec<TrayItem> {
    let mut remaining: Vec<TrayItem> = Vec::new();
    for item in fallback {
        let label = tray_label(&item.name);
        if let Some(other) = remaining.iter_mut().find(|other| {
            other.key == item.key || (!label.is_empty() && label == tray_label(&other.name)
                && compatible_paths(other, &item)
                && (!tray_path(other).is_empty() || !tray_path(&item).is_empty()))
        }) {
            if other.icon.is_none() { other.icon = item.icon; }
            if tray_path(other).is_empty() { other.exe_path = item.exe_path; }
        } else {
            remaining.push(item);
        }
    }

    remaining
}

/// Pair an Explorer action with at most one live icon. A process can own
/// several unrelated icons; neither a basename nor a tooltip prefix identifies one.
pub fn merge_tray_items(fallback: Vec<TrayItem>, live: Vec<TrayItem>) -> Vec<TrayItem> {
    let mut remaining = deduplicate_explorer(fallback);
    let mut result: Vec<TrayItem> = Vec::with_capacity(live.len() + remaining.len());
    for mut item in live {
        if !item.target.callable() { continue; }
        item.name = item.name.trim().to_owned();
        let name = tray_label(&item.name);
        let initial = tray_label(&item.initial_name);
        let mut matches = remaining.iter().enumerate().filter_map(|(index, other)| {
            if !compatible_paths(&item, other) { return None; }
            let label = tray_label(&other.name);
            let exact_path = !tray_path(&item).is_empty() && !tray_path(other).is_empty();
            let score = if !name.is_empty() && name == label { 4 }
                else if !initial.is_empty() && initial == label { 2 }
                else if exact_path && name.is_empty() && initial.is_empty() { 0 }
                else { return None };
            Some((score + i32::from(exact_path), index))
        }).collect::<Vec<_>>();
        matches.sort_unstable_by(|a, b| b.cmp(a));
        if let Some(&(score, index)) = matches.first()
            && !matches.get(1).is_some_and(|m| m.0 == score)
        {
            let other = remaining.remove(index);
            if item.name.is_empty() { item.name = other.name; }
            item.icon = item.icon.or(other.icon);
            item.uia = item.uia.or(other.uia);
            item.exe_path = item.exe_path.or(other.exe_path);
        }
        if item.name.is_empty() {
            item.name = if item.initial_name.is_empty() { "后台应用".into() } else { item.initial_name.clone() };
        }
        if !result.iter().any(|prev| prev.target == item.target
            || (prev.target.pid == item.target.pid && !name.is_empty()
                && tray_label(&prev.name) == name && prev.icon.is_some() && prev.icon == item.icon))
        {
            result.push(item);
        }
    }
    result.extend(remaining);
    result
}

/// Invokes a Windows Explorer UIA tray icon:
/// - `context_menu == false`: calls `IUIAutomationInvokePattern::Invoke()` (left-click)
/// - `context_menu == true`: calls `IUIAutomationElement3::ShowContextMenu()` (`TrayContext.Open` parity)
pub fn invoke_uia_tray_item(uia_ref: &UiaTrayRef, context_menu: bool) -> bool {
    let spid = shell_pid();
    let root = HWND(uia_ref.root as *mut c_void);
    let bridge = HWND(uia_ref.bridge as *mut c_void);
    if !owned_by_shell(root, spid) || !owned_by_shell(bridge, spid) {
        return false;
    }
    if context_menu && spid != 0 {
        unsafe { let _ = AllowSetForegroundWindow(spid); }
    }
    with_uia(|uia| {
        let root_el = unsafe { uia.ElementFromHandle(bridge).ok()? };
        let cond = unsafe {
            uia.CreatePropertyCondition(
                UIA_ClassNamePropertyId,
                &VARIANT::from("SystemTray.NormalButton"),
            )
            .ok()?
        };
        let all = unsafe { root_el.FindAll(TreeScope_Descendants, &cond).ok()? };
        let count = unsafe { all.Length().ok()? };
        for i in 0..count {
            let Ok(el) = (unsafe { all.GetElement(i) }) else { continue };
            let Some(rid) = read_runtime_id(&el) else { continue };
            if rid != uia_ref.runtime_id {
                continue;
            }
            if !unsafe { el.CurrentIsEnabled().ok().is_some_and(|b| b.as_bool()) } {
                return Some(false);
            }
            if context_menu {
                if let Ok(el3) = el.cast::<IUIAutomationElement3>() {
                    return Some(unsafe { el3.ShowContextMenu() }.is_ok());
                }
                return Some(false);
            } else if let Ok(pat_unk) = unsafe { el.GetCurrentPattern(UIA_InvokePatternId) }
                && let Ok(inv) = pat_unk.cast::<IUIAutomationInvokePattern>()
            {
                return Some(unsafe { inv.Invoke() }.is_ok());
            }
            return Some(false);
        }
        Some(false)
    })
    .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_tooltip_beats_shared_executable_name() {
        let meta = ["Agent", "Agent Pro"].map(|tip| RegTrayMeta {
            tip_norm: norm_tray_str(tip), tip_line_norm: norm_tray_str(tip),
            file_norm: "agent".into(), product_norm: String::new(),
            exe_path: "Agent.exe".into(), subkey: tip.into(),
        });
        assert_eq!(best_tray_meta(&meta, "Agent").unwrap().subkey, "Agent");
        assert_eq!(best_tray_meta(&meta, "Agent Pro").unwrap().subkey, "Agent Pro");
    }

    fn tray_fixture(key: &str, name: &str, path: &str) -> TrayItem {
        TrayItem {
            key: key.into(), name: name.into(), initial_name: name.into(),
            icon: None, hidden: false, panel_path: None, exe_path: Some(path.into()),
            target: TrayTarget { owner: 0, pid: 0, thread: 0, id: 0, callback: 0, version: 0, guid: GUID::zeroed() },
            uia: Some(UiaTrayRef { root: 1, bridge: 2, runtime_id: vec![key.len() as i32] }),
        }
    }

    #[test]
    fn tray_keeps_distinct_apps_and_secondary_icons() {
        let fallback = vec![
            tray_fixture("a", "Sync", r"C:\A\agent.exe"),
            tray_fixture("bb", "Sync Pro", r"C:\A\agent.exe"),
            tray_fixture("ccc", "Sync", r"D:\B\agent.exe"),
        ];
        assert_eq!(merge_tray_items(fallback.clone(), vec![]).len(), 3);
        // A stale live registration must not consume another icon's UIA action.
        let mut stale = tray_fixture("lost", "Sync Pro", r"C:\A\agent.exe");
        stale.uia = None;
        let merged = merge_tray_items(fallback, vec![stale]);
        assert_eq!(merged.len(), 3);
        assert_eq!(merged.iter().find(|i| i.name == "Sync Pro").unwrap().key, "bb");
    }

    #[test]
    fn tray_preserves_distinct_accounts_and_deduplicates_mirrors() {
        let a = tray_fixture("one", "Mail\nPersonal", r"C:\Mail.exe");
        let b = tray_fixture("work", "Mail\nWork", r"C:\Mail.exe");
        let merged = merge_tray_items(vec![a.clone(), b, a], vec![]);
        assert_eq!(merged.len(), 2);
    }

    #[test]
    fn merge_tray_keeps_explorer_uia_fallback_items() {
        let fb = vec![
            TrayItem {
                key: "uia-1".into(),
                name: "WeChat".into(),
                initial_name: "WeChat".into(),
                icon: None,
                hidden: false,
                target: TrayTarget { owner: 0, pid: 0, thread: 0, id: 0, callback: 0, version: 0, guid: GUID::zeroed() },
                panel_path: None,
                uia: Some(UiaTrayRef { root: 1, bridge: 2, runtime_id: vec![42, 1] }),
                exe_path: None,
            },
            TrayItem {
                key: "uia-2".into(),
                name: "OneDrive".into(),
                initial_name: "OneDrive".into(),
                icon: None,
                hidden: false,
                target: TrayTarget { owner: 0, pid: 0, thread: 0, id: 0, callback: 0, version: 0, guid: GUID::zeroed() },
                panel_path: None,
                uia: Some(UiaTrayRef { root: 1, bridge: 2, runtime_id: vec![42, 2] }),
                exe_path: None,
            },
        ];
        let merged = merge_tray_items(fb, vec![]);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].name, "WeChat");
        assert_eq!(merged[1].name, "OneDrive");
    }

    #[test]
    fn merge_tray_deduplicates_same_app_by_name_and_exe() {
        let mk = |key: &str, name: &str, exe: &str| TrayItem {
            key: key.into(),
            name: name.into(),
            initial_name: name.into(),
            icon: None,
            hidden: false,
            target: TrayTarget { owner: 0, pid: 0, thread: 0, id: 0, callback: 0, version: 0, guid: GUID::zeroed() },
            panel_path: Some(exe.into()),
            uia: Some(UiaTrayRef { root: 1, bridge: 2, runtime_id: vec![1] }),
            exe_path: Some(exe.into()),
        };
        let fb = vec![
            mk("u1", "Wallpaper Engine", r"E:\Steam\wallpaper64.exe"),
            mk("u2", "Wallpaper Engine", r"E:\Steam\wallpaper64.exe"),
            mk("u3", "Argus", r"F:\Argus\argus.exe"),
            mk("u4", " Argus ", ""),
        ];
        let mut live_argus = mk("live-1", "Argus Monitor", r"C:\Program Files\Argus\argus.exe");
        live_argus.target.owner = 10;
        live_argus.target.callback = 100;
        let merged = merge_tray_items(fb, vec![live_argus]);
        assert_eq!(merged.len(), 2);
    }
}
