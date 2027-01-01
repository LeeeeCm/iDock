use idock_core::layout::PixelRect;
use std::collections::HashSet;
use std::ffi::c_void;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DwmSetWindowAttribute,
    DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::GetWindowRgnBox;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement3, TreeScope_Descendants,
    UIA_AutomationIdPropertyId,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GWL_EXSTYLE, GWL_STYLE, GetClassNameW, GetForegroundWindow, GetWindowLongW,
    GetWindowThreadProcessId, IsWindowVisible, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOSIZE,
    SWP_NOZORDER, SetWindowPos,
};
use windows_core::{BOOL, BSTR, Interface};

use crate::clock;
use crate::displays::{self, Display};
use crate::windows_api;

/// UI Automation fallback matching `TrayContext.cs`: invokes `IUIAutomationElement3::ShowContextMenu`
/// on the exact Windows 11 `SystemTray.NormalButton` matching `expected_runtime_id`.
pub fn open_tray_context_uia(bridge_hwnd: isize, expected_runtime_id: &[i32]) -> bool {
    if bridge_hwnd == 0 || expected_runtime_id.is_empty() {
        return false;
    }
    unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let ok = (|| -> Option<bool> {
            let uia: IUIAutomation =
                CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
            let root = uia.ElementFromHandle(HWND(bridge_hwnd as *mut c_void)).ok()?;
            let val = VARIANT::from(BSTR::from("SystemTray.NormalButton"));
            let cond = uia
                .CreatePropertyCondition(UIA_AutomationIdPropertyId, &val)
                .ok()?;
            let all = root.FindAll(TreeScope_Descendants, &cond).ok()?;
            let count = all.Length().ok()?;
            for i in 0..count {
                let Ok(item) = all.GetElement(i) else {
                    continue;
                };
                let Ok(sa) = item.GetRuntimeId() else {
                    continue;
                };
                let matches = read_i32_safearray(sa)
                    .is_some_and(|ids| ids.as_slice() == expected_runtime_id);
                let _ = windows::Win32::System::Ole::SafeArrayDestroy(sa);
                if !matches {
                    continue;
                }
                if !item.CurrentIsEnabled().ok()?.as_bool() {
                    return Some(false);
                }
                let ext: IUIAutomationElement3 = item.cast().ok()?;
                return Some(ext.ShowContextMenu().is_ok());
            }
            Some(false)
        })()
        .unwrap_or(false);
        if com.is_ok() {
            CoUninitialize();
        }
        ok
    }
}

unsafe fn read_i32_safearray(
    sa: *mut windows::Win32::System::Com::SAFEARRAY,
) -> Option<Vec<i32>> {
    if sa.is_null() {
        return None;
    }
    unsafe {
        let lb = windows::Win32::System::Ole::SafeArrayGetLBound(sa, 1).ok()?;
        let ub = windows::Win32::System::Ole::SafeArrayGetUBound(sa, 1).ok()?;
        if ub < lb || (ub - lb) > 64 {
            return None;
        }
        let len = (ub - lb + 1) as usize;
        let mut ptr: *mut c_void = std::ptr::null_mut();
        windows::Win32::System::Ole::SafeArrayAccessData(sa, &mut ptr).ok()?;
        let out = std::slice::from_raw_parts(ptr.cast::<i32>(), len).to_vec();
        let _ = windows::Win32::System::Ole::SafeArrayUnaccessData(sa);
        Some(out)
    }
}

/// Anchors a spawned `#32768` or custom tray flyout window next to the clicked tray rect
/// (`TrayMenuSkin.Anchor` parity).
pub fn anchor_tray_popup(
    menu: PixelRect,
    target: PixelRect,
    work: PixelRect,
    region: Option<PixelRect>,
) -> PixelRect {
    if let Some(box_r) = region {
        let visible = PixelRect::new(
            menu.left + box_r.left,
            menu.top + box_r.top,
            menu.left + box_r.right,
            menu.top + box_r.bottom,
        );
        let placed = anchor_tray_popup(visible, target, work, None);
        let dx = placed.left - visible.left;
        let dy = placed.top - visible.top;
        return PixelRect::new(
            menu.left + dx,
            menu.top + dy,
            menu.right + dx,
            menu.bottom + dy,
        );
    }
    let x = target.left + target.width() / 2;
    let y = target.top + target.height() / 2;
    let gap = target.height();
    if menu.width() > work.width()
        || menu.height() > work.height()
        || (work.covers(menu)
            && menu.left <= x + gap
            && menu.right >= x - gap
            && ((menu.top - y).abs() <= gap || (menu.bottom - y).abs() <= gap))
    {
        return menu;
    }
    let left = (if x + menu.width() <= work.right {
        x
    } else {
        x - menu.width()
    })
    .clamp(work.left, (work.right - menu.width()).max(work.left));
    let top = (if y + menu.height() <= work.bottom {
        y
    } else {
        y - menu.height()
    })
    .clamp(work.top, (work.bottom - menu.height()).max(work.top));
    PixelRect::new(left, top, left + menu.width(), top + menu.height())
}

/// Classifies whether an independent top-level window spawned after a tray click is a tray flyout
/// (`TrayMenuSkin.PanelStyle` parity).
pub fn is_tray_panel_style(cls: &str, style: u32, extended: u32, clipped: bool) -> bool {
    const POPUP: u32 = 0x8000_0000;
    const CAPTION: u32 = 0x00C0_0000;
    const CHILD: u32 = 0x4000_0000;
    const RESIZABLE: u32 = 0x0004_0000;
    const MINIMIZED: u32 = 0x2000_0000;
    const DISABLED: u32 = 0x0800_0000;
    const MIN_MAX: u32 = 0x0003_0000;
    const TOPMOST: u32 = 0x0000_0008;
    const TOOL: u32 = 0x0000_0080;
    const DIALOG: u32 = 0x0000_0001;
    const NO_ACTIVATE: u32 = 0x0800_0000;

    if matches!(cls, "#32768" | "#32770" | "tooltips_class32")
        || (extended & (DIALOG | NO_ACTIVATE)) != 0
        || (style & (CHILD | RESIZABLE | DISABLED | MINIMIZED | MIN_MAX)) != 0
    {
        return false;
    }
    if (style & CAPTION) == CAPTION {
        return clipped && (extended & TOPMOST) != 0;
    }
    (style & POPUP) != 0 && (extended & (TOPMOST | TOOL)) != 0
}

fn native_anchor(menu: PixelRect, target: PixelRect, work: PixelRect, source_scale: f64, target_scale: f64) -> PixelRect {
    // USER32 has already measured the rows. Moving #32768 across DPI
    // boundaries changes the font without remeasuring the menu items.
    if source_scale != target_scale {
        return menu;
    }
    anchor_tray_popup(menu, target, work, None)
}

/// Tracks a right-clicked tray app's native `#32768` menu or custom top-level popup window
/// for 1800ms (with `extend(ms)`), applying DWM rounded corners + dark/light mode and clean anchoring.
#[derive(Default)]
pub struct TrayMenuTracker {
    tray_rect: PixelRect,
    work_rect: Option<PixelRect>,
    owner_pid: u32,
    owner_path: Option<String>,
    existing: HashSet<isize>,
    deadline_ms: i64,
    tracked_panel: isize,
    tracked_pid: u32,
    next_move_ms: i64,
    dark_mode: bool,
    pub observed: bool,
}

impl TrayMenuTracker {
    pub fn follow(&mut self, rect: PixelRect, pid: u32, path: Option<String>, dark_mode: bool) {
        self.tray_rect = rect;
        self.owner_pid = pid;
        self.owner_path = path;
        self.dark_mode = dark_mode;
        self.tracked_panel = 0;
        self.tracked_pid = 0;
        self.observed = false;
        self.next_move_ms = 0;
        let cx = rect.left + rect.width() / 2;
        let cy = rect.top + rect.height() / 2;
        let pt = PixelRect::new(cx, cy, cx + 1, cy + 1);
        self.work_rect = Display::all()
            .into_iter()
            .find(|d| d.bounds.covers(pt))
            .map(|d| d.work);
        self.existing.clear();
        if pid == 0 && self.owner_path.is_none() {
            self.deadline_ms = 0;
            return;
        }
        unsafe extern "system" fn collect(hwnd: HWND, lparam: windows::Win32::Foundation::LPARAM) -> BOOL {
            let set = unsafe { &mut *(lparam.0 as *mut HashSet<isize>) };
            if unsafe { IsWindowVisible(hwnd).as_bool() } {
                set.insert(hwnd.0 as isize);
            }
            BOOL(1)
        }
        unsafe {
            let _ = EnumWindows(
                Some(collect),
                windows::Win32::Foundation::LPARAM((&mut self.existing as *mut HashSet<isize>) as isize),
            );
        }
        self.deadline_ms = clock::tick_ms() + 1800;
    }

    pub fn extend(&mut self, ms: i64) {
        if self.owner_pid == 0 && self.owner_path.is_none() {
            return;
        }
        self.deadline_ms = self.deadline_ms.max(clock::tick_ms() + ms);
    }

    pub fn is_active(&self) -> bool {
        clock::tick_ms() < self.deadline_ms
    }

    pub fn poll(&mut self, shown_hint: isize) {
        let now = clock::tick_ms();
        if now >= self.deadline_ms || now < self.next_move_ms {
            return;
        }
        let h = if self.tracked_panel != 0 {
            self.tracked_panel
        } else if shown_hint != 0 {
            shown_hint
        } else {
            unsafe { GetForegroundWindow().0 as isize }
        };
        if h == 0 || self.existing.contains(&h) {
            return;
        }
        let hwnd = HWND(h as *mut c_void);
        if !unsafe { IsWindowVisible(hwnd).as_bool() } {
            return;
        }
        let mut pid = 0u32;
        if unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) } == 0
            || pid == std::process::id()
            || (self.tracked_panel != 0 && self.tracked_pid != pid)
            || (self.owner_pid != 0 && self.owner_pid != pid)
        {
            return;
        }
        let Some(bounds) = displays::get_window_rect(h) else {
            return;
        };
        if bounds.width() < 48 || bounds.height() < 24 {
            return;
        }

        let mut cls_buf = [0u16; 64];
        let cls_len = unsafe { GetClassNameW(hwnd, &mut cls_buf) } as usize;
        let cls = String::from_utf16_lossy(&cls_buf[..cls_len]);

        if self.owner_pid == 0 && self.tracked_panel == 0
            && !self.owner_path.as_ref().is_some_and(|want| {
                windows_api::executable_for_pid(pid).is_some_and(|p| p.eq_ignore_ascii_case(want))
            })
        {
            return;
        }

        // Skin standard #32768 Win32 context menus with Win11 rounded corners & theme
        if cls == "#32768" {
            self.observed = true;
            self.deadline_ms = 0;
            apply_dwm_menu_skin(hwnd, self.dark_mode);
            if let Some(work) = self.work_rect {
                let displays = Display::all();
                let Some(source) = displays.iter().find(|d| d.bounds.covers(bounds)) else {
                    return;
                };
                let Some(target) = displays.iter().find(|d| d.work == work) else {
                    return;
                };
                let dest = native_anchor(bounds, self.tray_rect, work, source.scale, target.scale);
                if dest != bounds {
                    unsafe {
                        let _ = SetWindowPos(
                            hwnd,
                            None,
                            dest.left,
                            dest.top,
                            0,
                            0,
                            SWP_ASYNCWINDOWPOS | SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
                        );
                    }
                }
            }
            return;
        }

        // Handle custom top-level tray popups (e.g. Electron / Qt / WPF tray apps)
        let mut rgn_rect = windows::Win32::Foundation::RECT::default();
        let region = if unsafe { GetWindowRgnBox(hwnd, &mut rgn_rect) }.0 > 1 {
            let r = PixelRect::new(rgn_rect.left, rgn_rect.top, rgn_rect.right, rgn_rect.bottom);
            if r.width() >= 48
                && r.height() >= 24
                && r.left >= 0
                && r.top >= 0
                && r.right <= bounds.width()
                && r.bottom <= bounds.height()
            {
                Some(r)
            } else {
                None
            }
        } else {
            None
        };

        if self.tracked_panel == 0 {
            let clipped = region.is_some_and(|b| {
                bounds.width() - b.width() > 16 || bounds.height() - b.height() > 16
            });
            let style = unsafe { GetWindowLongW(hwnd, GWL_STYLE) } as u32;
            let ex = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32;
            if !is_tray_panel_style(&cls, style, ex, clipped) {
                return;
            }
            self.tracked_panel = h;
            self.tracked_pid = pid;
            self.observed = true;
            self.deadline_ms = now + 650;
        }

        if let Some(work) = self.work_rect {
            let dest = anchor_tray_popup(bounds, self.tray_rect, work, region);
            if dest != bounds {
                unsafe {
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        dest.left,
                        dest.top,
                        0,
                        0,
                        SWP_ASYNCWINDOWPOS | SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
                    );
                }
                self.next_move_ms = now + 60;
            }
        }
    }
}

fn apply_dwm_menu_skin(hwnd: HWND, dark: bool) {
    let pref: i32 = DWMWCP_ROUND.0;
    let dark_val: i32 = if dark { 1 } else { 0 };
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&pref as *const i32).cast(),
            std::mem::size_of::<i32>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&dark_val as *const i32).cast(),
            std::mem::size_of::<i32>() as u32,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_menu_preserves_measured_dpi() {
        let menu = PixelRect::new(120, 220, 238, 266);
        let target = PixelRect::new(-1000, 637, -970, 667);
        let work = PixelRect::new(-1920, -41, 0, 1000);
        assert_eq!(native_anchor(menu, target, work, 1.0, 1.25), menu);
        assert_eq!(native_anchor(menu, target, work, 1.25, 1.0), menu);
        assert_eq!(native_anchor(menu, target, work, 1.25, 1.25).left, -985);
    }

    #[test]
    fn tray_anchor_keeps_visible_region_on_negative_origin_monitor() {
        let work = PixelRect::new(-1920, -49, -384, 784);
        let menu = PixelRect::new(800, 600, 1060, 800);
        let region = PixelRect::new(12, 8, 248, 188);
        for (x, y) in [(-1918, -47), (-386, -47), (-1918, 782), (-386, 782)] {
            let click = PixelRect::new(x - 15, y - 15, x + 15, y + 15);
            let placed = anchor_tray_popup(menu, click, work, Some(region));
            let visible = PixelRect::new(
                placed.left + region.left, placed.top + region.top,
                placed.left + region.right, placed.top + region.bottom,
            );
            assert!(work.covers(visible));
            assert!(visible.left == x || visible.right == x);
            assert!(visible.top == y || visible.bottom == y);
            assert_eq!(anchor_tray_popup(placed, click, work, Some(region)), placed);
        }
    }

    #[test]
    fn tray_anchor_clamps_into_work_area() {
        let work = PixelRect::new(0, 31, 1920, 1080);
        let target = PixelRect::new(1860, 0, 1900, 31);
        let menu = PixelRect::new(100, 900, 320, 1080); // far away -> relocate near target
        let placed = anchor_tray_popup(menu, target, work, None);
        assert!(placed.right <= work.right);
        assert!(placed.top >= work.top);
        assert_eq!(placed.width(), menu.width());
        assert_eq!(placed.height(), menu.height());
    }

    #[test]
    fn panel_style_rejects_standard_windows_and_accepts_topmost_popup() {
        assert!(!is_tray_panel_style("#32768", 0x8000_0000, 0x0008, false));
        assert!(!is_tray_panel_style("MyApp", 0x00CF_0000, 0x0000, false));
        assert!(is_tray_panel_style("TrayFlyout", 0x8000_0000, 0x0088, false));
        assert!(is_tray_panel_style("ClippedFlyout", 0x00C0_0000, 0x0008, true));
    }
}
