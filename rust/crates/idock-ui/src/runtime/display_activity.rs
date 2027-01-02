//! Suspend visual work only. The taskbar guard still needs its heartbeat.
use super::{HostState, TIMER_GLASS};
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::System::Power::*;
use windows::Win32::System::RemoteDesktop::*;
use windows::Win32::System::SystemServices::GUID_SESSION_DISPLAY_STATUS;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Default)]
pub(super) struct Activity {
    locked: bool,
    dark: bool,
    notification: Option<HPOWERNOTIFY>,
    session: bool,
}

impl Activity {
    pub(super) fn register(hwnd: HWND) -> Self {
        unsafe {
            Self {
                session: WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION).is_ok(),
                notification: RegisterPowerSettingNotification(
                    HANDLE(hwnd.0),
                    &GUID_SESSION_DISPLAY_STATUS,
                    DEVICE_NOTIFY_WINDOW_HANDLE,
                )
                .ok(),
                ..Default::default()
            }
        }
    }

    pub(super) fn unregister(&mut self, hwnd: HWND) {
        unsafe {
            if self.session {
                let _ = WTSUnRegisterSessionNotification(hwnd);
                self.session = false;
            }
            if let Some(handle) = self.notification.take() {
                let _ = UnregisterPowerSettingNotification(handle);
            }
        }
    }

    pub(super) fn paused(&self) -> bool {
        self.locked || self.dark
    }

    fn update(&mut self, lock: Option<bool>, dark: Option<bool>) -> bool {
        let before = self.paused();
        if let Some(value) = lock {
            self.locked = value;
        }
        if let Some(value) = dark {
            self.dark = value;
        }
        before != self.paused()
    }
}

impl HostState {
    pub(super) fn activity_event(&mut self, msg: u32, wp: WPARAM, lp: LPARAM) {
        let changed = match (msg, wp.0 as u32) {
            (WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK) => self.activity.update(Some(true), None),
            (WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK) => self.activity.update(Some(false), None),
            (WM_POWERBROADCAST, PBT_POWERSETTINGCHANGE) if lp.0 != 0 => {
                // Windows appends a DWORD after the variable-length header.
                let setting = unsafe { &*(lp.0 as *const POWERBROADCAST_SETTING) };
                if setting.PowerSetting != GUID_SESSION_DISPLAY_STATUS || setting.DataLength != 4 {
                    return;
                }
                let state = unsafe { setting.Data.as_ptr().cast::<u32>().read_unaligned() };
                self.activity.update(None, Some(state == 0))
            }
            _ => return,
        };
        if !changed {
            return;
        }
        self.islands.pause_polling(self.activity.paused());
        self.glass_worker.refresh_display();
        if self.activity.paused() {
            unsafe {
                let _ = KillTimer(Some(self.main_hwnd), TIMER_GLASS);
            }
        } else {
            self.glass_worker.wake();
            self.last_glass_interval = 40;
            unsafe {
                let _ = SetTimer(Some(self.main_hwnd), TIMER_GLASS, 40, None);
            }
            self.check_coverage();
            self.bg_worker.request_scan();
            self.update_islands();
            self.submit_glass_sample();
        }
        self.update_pointer_timer();
    }
}

#[test]
fn display_wake_and_unlock_are_independent() {
    let mut a = Activity::default();
    assert!(a.update(Some(true), None));
    assert!(!a.update(None, Some(true)));
    assert!(!a.update(Some(false), None));
    assert!(a.paused());
    assert!(a.update(None, Some(false)));
    assert!(!a.update(None, Some(false)));
    assert!(a.update(None, Some(true)));
    assert!(!a.update(Some(true), None));
    assert!(!a.update(None, Some(false)));
    assert!(a.paused());
    assert!(a.update(Some(false), None));
    assert!(!a.paused());
}
