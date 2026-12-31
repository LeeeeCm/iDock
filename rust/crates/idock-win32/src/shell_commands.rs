use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY, VK_CONTROL, VK_ESCAPE,
    VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT, VK_TAB,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows_core::PCWSTR;

use crate::taskbar::wide;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchTarget {
    pub file_name: String,
    pub argument: Option<String>,
}

impl LaunchTarget {
    pub fn files() -> Self {
        Self {
            file_name: crate::taskbar::explorer_exe_path()
                .to_string_lossy()
                .into_owned(),
            argument: None,
        }
    }

    pub fn notes() -> Self {
        Self {
            file_name: "notepad.exe".into(),
            argument: None,
        }
    }

    pub fn calculator() -> Self {
        Self {
            file_name: "calc.exe".into(),
            argument: None,
        }
    }
}

fn modifiers_pressed() -> bool {
    const KEYS: [i32; 5] = [
        VK_SHIFT.0 as i32,
        VK_CONTROL.0 as i32,
        VK_MENU.0 as i32,
        VK_LWIN.0 as i32,
        VK_RWIN.0 as i32,
    ];
    KEYS.iter().any(|&vk| unsafe { GetAsyncKeyState(vk) < 0 })
}

fn key_input(vk: u16, up: bool, extended: bool) -> INPUT {
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    if extended {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn send_chord(mod_vk: u16, key_vk: u16) -> bool {
    if modifiers_pressed() {
        return false;
    }
    let ext = mod_vk == VK_LWIN.0 || mod_vk == VK_RWIN.0;
    let seq = [
        key_input(mod_vk, false, ext),
        key_input(key_vk, false, false),
        key_input(key_vk, true, false),
        key_input(mod_vk, true, ext),
    ];
    let sent = unsafe { SendInput(&seq, std::mem::size_of::<INPUT>() as i32) };
    if sent != seq.len() as u32 {
        let release = [key_input(key_vk, true, false), key_input(mod_vk, true, ext)];
        unsafe {
            let _ = SendInput(&release, std::mem::size_of::<INPUT>() as i32);
        }
        return false;
    }
    true
}

pub fn open_windows_start() -> bool {
    send_chord(VK_CONTROL.0, VK_ESCAPE.0)
}

pub fn show_desktop() -> bool {
    send_chord(VK_LWIN.0, b'D' as u16)
}

pub fn open_task_view() -> bool {
    send_chord(VK_LWIN.0, VK_TAB.0)
}

pub fn open_windows_search() -> bool {
    send_chord(VK_LWIN.0, b'S' as u16)
}

pub fn open_recycle_bin() -> bool {
    shell_open("shell:RecycleBinFolder", None)
}

/// Sends unassigned VK `0xE8` to neutralize lone Alt/Win release activation.
pub fn mask_modifier() -> bool {
    let seq = [key_input(0xE8, false, false), key_input(0xE8, true, false)];
    unsafe { SendInput(&seq, std::mem::size_of::<INPUT>() as i32) == 2 }
}

pub fn release_start_key(vk: u16) -> bool {
    let seq = [
        key_input(0xE8, false, false),
        key_input(0xE8, true, false),
        key_input(vk, true, true),
    ];
    unsafe { SendInput(&seq, std::mem::size_of::<INPUT>() as i32) == 3 }
}

pub fn shell_open(target: &str, args: Option<&str>) -> bool {
    let op = wide("open");
    let file = wide(target);
    let params = args.map(wide);
    let res = unsafe {
        ShellExecuteW(
            None,
            PCWSTR(op.as_ptr()),
            PCWSTR(file.as_ptr()),
            params.as_ref().map_or(PCWSTR::null(), |p| PCWSTR(p.as_ptr())),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    (res.0 as isize) > 32
}

pub fn reveal_in_explorer(path: &str) -> bool {
    let arg = format!("/select,\"{path}\"");
    Command::new(crate::taskbar::explorer_exe_path())
        .raw_arg(&arg)
        .spawn()
        .is_ok()
}

/// Launches a local executable or shell target, automatically falling back to ShellExecute
/// when `ERROR_ELEVATION_REQUIRED (740)` occurs for UAC-manifested executables.
pub fn launch(target: &LaunchTarget) -> bool {
    if target.file_name.starts_with("shell:") || !Path::new(&target.file_name).extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
        return shell_open(&target.file_name, target.argument.as_deref());
    }
    let mut cmd = Command::new(&target.file_name);
    if let Some(ref arg) = target.argument {
        cmd.arg(arg);
    }
    match cmd.spawn() {
        Ok(_) => true,
        Err(e) if e.raw_os_error() == Some(740) => {
            shell_open(&target.file_name, target.argument.as_deref())
        }
        Err(_) => false,
    }
}

#[test]
#[ignore = "Injects real Win keys. Run on an interactive desktop with iDock stopped."]
fn win_tap_emits_once_and_releases_modifier() {
    use crate::input_hooks::{InputHookEvent, InputHookService, SWITCH_APPS, SWITCH_OVERVIEW, SWITCH_START};
    use std::time::Duration;

    let hooks = InputHookService::start();
    hooks.set_bindings(SWITCH_START | SWITCH_OVERVIEW | SWITCH_APPS);
    std::thread::sleep(Duration::from_millis(200));
    for key in [VK_LWIN, VK_RWIN] {
        assert!(!modifiers_pressed());
        let tap = [key_input(key.0, false, true), key_input(key.0, true, true)];
        assert_eq!(unsafe { SendInput(&tap, size_of::<INPUT>() as i32) }, 2);
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(hooks.try_recv(), Some(InputHookEvent::ToggleStart));
        assert_eq!(hooks.try_recv(), None);
        assert!(!modifiers_pressed());
    }
    for (modifier, key, expected) in [
        (VK_LWIN, b'S' as u16, InputHookEvent::ToggleSearch),
        (VK_RWIN, VK_TAB.0, InputHookEvent::ToggleOverview),
        (VK_MENU, VK_TAB.0, InputHookEvent::SwitchNext),
    ] {
        assert!(send_chord(modifier.0, key));
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(hooks.try_recv(), Some(expected));
        if modifier == VK_MENU {
            assert_eq!(hooks.try_recv(), Some(InputHookEvent::SwitchCommit));
        }
        assert_eq!(hooks.try_recv(), None);
        assert!(!modifiers_pressed());
    }
}
