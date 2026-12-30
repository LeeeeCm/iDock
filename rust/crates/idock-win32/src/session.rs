use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use windows::Win32::Foundation::{CloseHandle, HANDLE, LUID};
use windows::Win32::Security::{
    AdjustTokenPrivileges, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED,
    TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_PRIVILEGES_ATTRIBUTES, TOKEN_QUERY,
};
use windows::Win32::System::Power::{
    GetSystemPowerStatus, SYSTEM_POWER_STATUS, SetSuspendState,
};
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows_core::PCWSTR;

use crate::taskbar::wide;

const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionAction {
    Lock,
    Sleep,
    Restart,
    ShutDown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BatteryStatus {
    pub has_battery: bool,
    pub percent: u8,
    pub charging: bool,
    pub plugged_in: bool,
    pub saver: bool,
    pub remaining_seconds: Option<u32>,
}

pub fn read_battery() -> Option<BatteryStatus> {
    let mut s = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut s) }.is_err() {
        return None;
    }
    // 128 = no system battery, 255 = unknown
    if (s.BatteryFlag & 128) != 0 || s.BatteryLifePercent == 255 {
        return None;
    }
    Some(BatteryStatus {
        has_battery: true,
        percent: s.BatteryLifePercent.min(100),
        charging: (s.BatteryFlag & 8) != 0,
        plugged_in: s.ACLineStatus == 1,
        saver: (s.SystemStatusFlag & 1) != 0,
        remaining_seconds: if s.BatteryLifeTime != u32::MAX {
            Some(s.BatteryLifeTime)
        } else {
            None
        },
    })
}

/// Safe power actions matching `SessionCommands.cs`:
/// - `Lock`: `LockWorkStation`
/// - `Sleep`: temporarily enables existing `SeShutdownPrivilege`, calls `SetSuspendState(0,0,0)`, restores privilege
/// - `Restart`/`ShutDown`: launches `%SystemRoot%\System32\shutdown.exe /r|/s /t 0` (never forces closing apps)
pub fn execute_session_action(action: SessionAction) -> bool {
    match action {
        SessionAction::Lock => unsafe { LockWorkStation().is_ok() },
        SessionAction::Sleep => execute_sleep(),
        SessionAction::Restart => run_shutdown("/r"),
        SessionAction::ShutDown => run_shutdown("/s"),
    }
}

fn run_shutdown(flag: &str) -> bool {
    let root = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let exe = root.join("System32").join("shutdown.exe");
    Command::new(exe)
        .args([flag, "/t", "0"])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .is_ok()
}

fn execute_sleep() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
            &mut token,
        )
        .is_err()
        {
            return false;
        }
        let priv_name = wide("SeShutdownPrivilege");
        let mut luid = LUID::default();
        let ok = if LookupPrivilegeValueW(PCWSTR::null(), PCWSTR(priv_name.as_ptr()), &mut luid)
            .is_ok()
        {
            let mut next = TOKEN_PRIVILEGES {
                PrivilegeCount: 1,
                Privileges: [LUID_AND_ATTRIBUTES {
                    Luid: luid,
                    Attributes: SE_PRIVILEGE_ENABLED,
                }],
            };
            let mut prev = TOKEN_PRIVILEGES::default();
            let mut prev_len = 0u32;
            let adjusted = AdjustTokenPrivileges(
                token,
                false,
                Some(&next),
                std::mem::size_of::<TOKEN_PRIVILEGES>() as u32,
                Some(&mut prev),
                Some(&mut prev_len),
            )
            .is_ok();
            let suspended = if adjusted {
                SetSuspendState(false, false, false)
            } else {
                false
            };
            if adjusted {
                next.Privileges[0].Attributes = if prev.PrivilegeCount > 0 {
                    prev.Privileges[0].Attributes
                } else {
                    TOKEN_PRIVILEGES_ATTRIBUTES(0)
                };
                let _ = AdjustTokenPrivileges(token, false, Some(&next), 0, None, None);
            }
            suspended
        } else {
            false
        };
        let _ = CloseHandle(token);
        ok
    }
}
