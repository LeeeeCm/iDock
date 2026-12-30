use std::ffi::c_void;
use std::thread;
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, FILETIME, GetLastError, HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowThreadProcessId, IsIconic, IsWindow, PostMessageW, SC_RESTORE,
    SW_RESTORE, SW_SHOW, SetForegroundWindow, ShowWindowAsync, WM_SYSCOMMAND,
};

pub fn process_creation_time(pid: u32) -> Option<i64> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut created = FILETIME::default();
        let mut exit = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        let ok = GetProcessTimes(handle, &mut created, &mut exit, &mut kernel, &mut user).is_ok();
        let _ = CloseHandle(handle);
        if ok {
            Some(((created.dwHighDateTime as i64) << 32) | (created.dwLowDateTime as u32 as i64))
        } else {
            None
        }
    }
}

/// `--restore-window <hwnd> <pid> <born>` matching `WindowRestore.cs`.
/// Exit codes: 0 = restored & active, 2 = invalid args, 3 = identity/minimized mismatch, 4 = failed.
pub fn restore_once(args: &[String]) -> i32 {
    if args.len() != 4 || args[0] != "--restore-window" {
        return 2;
    }
    let (Ok(hwnd_raw), Ok(pid), Ok(born)) = (
        args[1].parse::<isize>(),
        args[2].parse::<u32>(),
        args[3].parse::<i64>(),
    ) else {
        return 2;
    };
    if hwnd_raw == 0 || pid == 0 || born <= 0 {
        return 2;
    }

    let hwnd = HWND(hwnd_raw as *mut c_void);
    let mut actual_pid = 0u32;
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool()
            || GetWindowThreadProcessId(hwnd, Some(&mut actual_pid)) == 0
            || actual_pid != pid
            || process_creation_time(pid) != Some(born)
            || !IsIconic(hwnd).as_bool()
        {
            return 3;
        }
    }

    unsafe {
        let restored = ShowWindowAsync(hwnd, SW_RESTORE).as_bool();
        if !restored && GetLastError().0 == 5 {
            let _ = PostMessageW(
                Some(hwnd),
                WM_SYSCOMMAND,
                WPARAM(SC_RESTORE as usize),
                LPARAM(0),
            );
        }
        let _ = SetForegroundWindow(hwnd);
    }

    for i in 0..40 {
        thread::sleep(Duration::from_millis(10));
        unsafe {
            if !IsWindow(Some(hwnd)).as_bool() {
                return 4;
            }
            if !IsIconic(hwnd).as_bool() && GetForegroundWindow() == hwnd {
                return 0;
            }
            if i == 2 || i == 9 {
                if i == 2 {
                    let _ = ShowWindowAsync(hwnd, SW_SHOW);
                }
                let _ = SetForegroundWindow(hwnd);
            }
        }
    }
    4
}
