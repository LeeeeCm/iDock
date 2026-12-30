use idock_core::preferences::is_local_executable_path;
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};

use crate::restore::process_creation_time;
use crate::taskbar::process_image_path;

/// Parent-process ancestry matcher matching `LauncherLinks.cs`.
#[derive(Debug, Default)]
pub struct LauncherCache {
    cache: HashMap<(u32, i64), Option<String>>,
}

impl LauncherCache {
    pub fn find(&mut self, pid: u32, born: i64, child_exe: &str) -> Option<String> {
        if !is_local_executable_path(child_exe) {
            return None;
        }
        if let Some(hit) = self.cache.get(&(pid, born)) {
            return hit.clone();
        }
        let found = Self::probe(pid, born, child_exe);
        self.cache.insert((pid, born), found.clone());
        found
    }

    fn probe(pid: u32, child_born: i64, child_exe: &str) -> Option<String> {
        let parents = snapshot_parents();
        let mut cur_pid = pid;
        let mut cur_born = child_born;

        for _ in 0..8 {
            let parent_pid = *parents.get(&cur_pid)?;
            if parent_pid == 0 || parent_pid == cur_pid {
                break;
            }
            let parent_born = process_creation_time(parent_pid)?;
            if parent_born >= cur_born {
                break;
            }
            if let Some(parent_exe) = process_image_path(parent_pid)
                && is_local_executable_path(&parent_exe)
                && is_launcher_for(&parent_exe, child_exe)
            {
                return Some(parent_exe);
            }
            cur_pid = parent_pid;
            cur_born = parent_born;
        }
        None
    }
}

fn snapshot_parents() -> HashMap<u32, u32> {
    let mut map = HashMap::new();
    let Ok(snap) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return map;
    };
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    unsafe {
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                map.insert(entry.th32ProcessID, entry.th32ParentProcessID);
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    map
}

fn is_launcher_name(path: &Path) -> bool {
    let dir_name = path
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .unwrap_or("");
    if dir_name.eq_ignore_ascii_case("Launcher") {
        return true;
    }
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    let lower = stem.to_ascii_lowercase();
    lower.ends_with("launcher")
        || lower.ends_with("bootstrapper")
        || stem.ends_with("启动器")
        || stem.ends_with("登录器")
        || stem.ends_with("登陆器")
}

fn is_generic_root(dir: &Path) -> bool {
    let depth = dir
        .components()
        .filter(|c| matches!(c, Component::Normal(_)))
        .count();
    if depth == 0 {
        return true;
    }
    let name = dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_uppercase();
    matches!(
        name.as_str(),
        "GAMES"
            | "APPS"
            | "PROGRAM FILES"
            | "PROGRAM FILES (X86)"
            | "PROGRAMS"
            | "DESKTOP"
            | "DOWNLOADS"
            | "游戏"
    )
}

pub fn is_launcher_for(launcher_exe: &str, child_exe: &str) -> bool {
    if launcher_exe.eq_ignore_ascii_case(child_exe) {
        return false;
    }
    let lp = Path::new(launcher_exe);
    if !is_launcher_name(lp) {
        return false;
    }
    let mut root: PathBuf = lp.parent().map(Path::to_path_buf).unwrap_or_default();
    if root
        .file_name()
        .and_then(|s| s.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("Launcher"))
        && let Some(parent) = root.parent()
    {
        root = parent.to_path_buf();
    }
    if is_generic_root(&root) {
        return false;
    }
    let prefix = format!("{}\\", root.to_string_lossy().trim_end_matches('\\'));
    child_exe
        .to_ascii_lowercase()
        .starts_with(&prefix.to_ascii_lowercase())
}
