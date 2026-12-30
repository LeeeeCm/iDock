use idock_core::preferences::SavedPin;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, REG_BINARY, REG_VALUE_TYPE, RegCloseKey, RegOpenKeyExW,
    RegQueryValueExW,
};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    SHGetNameFromIDList, SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_NORMALDISPLAY,
};
use windows_core::PCWSTR;

use crate::shell_artwork::{self, IconBitmap};
use crate::shell_commands::LaunchTarget;
use crate::shell_link;
use crate::taskbar::wide;

#[derive(Debug, Clone)]
pub struct WindowsPin {
    pub id: String,
    pub name: String,
    pub target: LaunchTarget,
    pub icon: Option<IconBitmap>,
}

const MAX_FAVORITES_BYTES: usize = 4 * 1024 * 1024;

/// Reads Windows taskbar pinned apps from `Taskband\Favorites` (or QuickLaunch fallback),
/// matching `WindowsPins.cs`.
pub fn read_windows_pins() -> Vec<WindowsPin> {
    let mut out = read_from_registry();
    if out.is_empty() {
        out = read_from_quick_launch();
    }
    out
}

fn pin_id_for(parsing_path: &str) -> String {
    let upper = parsing_path.to_uppercase();
    let digest = Sha256::digest(upper.as_bytes());
    let hex: String = digest.iter().take(16).map(|b| format!("{b:02x}")).collect();
    format!("Win-{hex}")
}

fn read_from_registry() -> Vec<WindowsPin> {
    let sub = wide(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Taskband");
    let val = wide("Favorites");
    let blob = unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sub.as_ptr()),
            Some(0),
            KEY_READ,
            &mut key,
        )
        .is_err()
        {
            return Vec::new();
        }
        let mut kind = REG_VALUE_TYPE(0);
        let mut size = 0u32;
        let ok = RegQueryValueExW(
            key,
            PCWSTR(val.as_ptr()),
            None,
            Some(&mut kind),
            None,
            Some(&mut size),
        )
        .is_ok()
            && kind == REG_BINARY
            && size > 0
            && (size as usize) <= MAX_FAVORITES_BYTES;
        let data = if ok {
            let mut buf = vec![0u8; size as usize];
            let ok2 = RegQueryValueExW(
                key,
                PCWSTR(val.as_ptr()),
                None,
                Some(&mut kind),
                Some(buf.as_mut_ptr()),
                Some(&mut size),
            )
            .is_ok();
            if ok2 { Some(buf) } else { None }
        } else {
            None
        };
        let _ = RegCloseKey(key);
        data
    };
    let Some(bytes) = blob else {
        return Vec::new();
    };

    let mut result = Vec::new();
    let mut seen = HashSet::new();
    for idlist in parse_favorites_idlists(&bytes) {
        let (parsing, display) = unsafe {
            let pidl = idlist.as_ptr().cast::<ITEMIDLIST>();
            let p1 = SHGetNameFromIDList(pidl, SIGDN_DESKTOPABSOLUTEPARSING)
                .ok()
                .map(|pw| {
                    let s = pw.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(pw.0.cast()));
                    s
                });
            let p2 = SHGetNameFromIDList(pidl, SIGDN_NORMALDISPLAY)
                .ok()
                .map(|pw| {
                    let s = pw.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(pw.0.cast()));
                    s
                });
            (p1, p2)
        };
        let Some(path) = parsing else {
            continue;
        };
        if should_skip_pin(&path) {
            continue;
        }
        let id = pin_id_for(&path);
        if !seen.insert(id.clone()) {
            continue;
        }
        let name = display.filter(|s| !s.is_empty()).unwrap_or_else(|| {
            Path::new(&path)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(&path)
                .to_string()
        });
        let target = if path.to_ascii_lowercase().ends_with(".lnk") {
            if let Some(sc) = shell_link::read_shortcut(Path::new(&path)) {
                if should_skip_pin(&sc.path) && sc.arguments.is_empty() {
                    continue;
                }
                LaunchTarget {
                    file_name: sc.path,
                    argument: if sc.arguments.is_empty() {
                        None
                    } else {
                        Some(sc.arguments)
                    },
                }
            } else {
                LaunchTarget {
                    file_name: path.clone(),
                    argument: None,
                }
            }
        } else {
            LaunchTarget {
                file_name: path.clone(),
                argument: None,
            }
        };
        let icon = shell_artwork::load_shell_icon(&path, 64, 48);
        result.push(WindowsPin {
            id,
            name,
            target,
            icon,
        });
    }
    result
}

/// Strictly validates the binary `Favorites` SHITEMID stream matching `WindowsPins.Entries`.
pub fn parse_favorites_idlists(data: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos + 5 <= data.len() {
        if data[pos] != 0x00 {
            break;
        }
        let len = i32::from_le_bytes(data[pos + 1..pos + 5].try_into().unwrap());
        if !(4..=65536).contains(&len) {
            break;
        }
        let len = len as usize;
        let start = pos + 5;
        let Some(end) = start.checked_add(len) else {
            break;
        };
        if end > data.len() {
            break;
        }
        let slice = &data[start..end];
        if !validate_shitemid_chain(slice) {
            break;
        }
        out.push(slice);
        pos = end;
    }
    out
}

fn validate_shitemid_chain(slice: &[u8]) -> bool {
    let mut off = 0usize;
    while off + 2 <= slice.len() {
        let cb = u16::from_le_bytes([slice[off], slice[off + 1]]) as usize;
        if cb == 0 {
            return off + 2 == slice.len();
        }
        if cb < 3 || off + cb > slice.len() {
            return false;
        }
        off += cb;
    }
    false
}

fn should_skip_pin(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with("file explorer.lnk") || lower.ends_with("\\explorer.exe")
}

fn read_from_quick_launch() -> Vec<WindowsPin> {
    let Some(appdata) = std::env::var_os("APPDATA").map(PathBuf::from) else {
        return Vec::new();
    };
    let dir = appdata
        .join("Microsoft")
        .join("Internet Explorer")
        .join("Quick Launch")
        .join("User Pinned")
        .join("TaskBar");
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut result = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
        {
            continue;
        }
        let path_str = path.to_string_lossy().into_owned();
        if should_skip_pin(&path_str) {
            continue;
        }
        let Some(sc) = shell_link::read_shortcut(&path) else {
            continue;
        };
        if should_skip_pin(&sc.path) && sc.arguments.is_empty() {
            continue;
        }
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("App")
            .to_string();
        let icon = shell_artwork::load_shell_icon(&path_str, 64, 48);
        result.push(WindowsPin {
            id: pin_id_for(&path_str),
            name,
            target: LaunchTarget {
                file_name: sc.path,
                argument: if sc.arguments.is_empty() {
                    None
                } else {
                    Some(sc.arguments)
                },
            },
            icon,
        });
    }
    result
}

/// Merges imported Windows taskbar pins respecting `KnownWindowsPins` opt-out history.
pub fn merge_pins(
    saved: Option<&[SavedPin]>,
    known: Option<&[String]>,
    imported: &[WindowsPin],
) -> Vec<SavedPin> {
    let mut pins: Vec<SavedPin> = match saved {
        Some(list) => list.to_vec(),
        None => vec![SavedPin {
            id: "Files".into(),
            path: None,
            folder: false,
            linked_app: None,
            separate: false,
            package_id: None,
        }],
    };
    let known_set: HashSet<&str> = known
        .unwrap_or(&[])
        .iter()
        .map(String::as_str)
        .collect();
    let existing_ids: HashSet<String> = pins.iter().map(|p| p.id.clone()).collect();
    for win in imported {
        if existing_ids.contains(&win.id) || known_set.contains(win.id.as_str()) {
            continue;
        }
        pins.push(SavedPin {
            id: win.id.clone(),
            path: None,
            folder: false,
            linked_app: None,
            separate: false,
            package_id: None,
        });
    }
    pins
}
