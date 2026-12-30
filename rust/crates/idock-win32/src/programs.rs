use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use windows::Win32::Storage::FileSystem::GetDriveTypeW;
use windows_core::PCWSTR;

use crate::shell_link::{has_reparse_point, read_shortcut};
use crate::taskbar::wide;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogEntry {
    pub id: String,
    pub label: String,
    pub target_path: String,
    pub arguments: Option<String>,
    pub icon_path: String,
    pub is_folder: bool,
}

const DRIVE_FIXED: u32 = 3;

/// Safe 60-extension whitelist matching `DocumentActions.cs`.
const ALLOWED_DOC_EXTS: &[&str] = &[
    "txt", "md", "markdown", "log", "json", "xml", "yaml", "yml", "toml", "ini", "cfg", "csv",
    "tsv", "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "rtf", "odt", "ods", "odp", "png",
    "jpg", "jpeg", "gif", "bmp", "webp", "svg", "ico", "tif", "tiff", "heic", "mp3", "wav", "flac",
    "aac", "ogg", "m4a", "mp4", "mkv", "mov", "avi", "webm", "zip", "7z", "rar", "tar", "gz", "rs",
    "cs", "ts", "tsx", "js", "jsx", "py", "go", "c", "cpp", "h", "hpp", "java", "html", "css",
    "sql", "xaml",
];

const BLOCKED_SCRIPT_HOSTS: &[&str] = &[
    "cmd.exe",
    "powershell.exe",
    "pwsh.exe",
    "cscript.exe",
    "wscript.exe",
    "mshta.exe",
    "rundll32.exe",
    "regsvr32.exe",
    "msiexec.exe",
    "wsl.exe",
    "bash.exe",
];

pub fn is_fixed_drive_local_path(path: &Path) -> bool {
    let s = path.to_string_lossy();
    let bytes = s.as_bytes();
    if bytes.len() < 3 || !bytes[0].is_ascii_alphabetic() || bytes[1] != b':' || (bytes[2] != b'\\' && bytes[2] != b'/') {
        return false;
    }
    for comp in path.components() {
        if matches!(comp, std::path::Component::ParentDir | std::path::Component::CurDir) {
            return false;
        }
    }
    let root = format!("{}:\\", bytes[0] as char);
    let root_w = wide(&root);
    let kind = unsafe { GetDriveTypeW(PCWSTR(root_w.as_ptr())) };
    kind == DRIVE_FIXED && !has_reparse_point(path)
}

pub fn is_valid_aumid(aumid: &str) -> bool {
    if aumid.is_empty() || aumid.len() > 160 {
        return false;
    }
    let Some((family, app)) = aumid.split_once('!') else {
        return false;
    };
    if app.is_empty()
        || !app
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
    {
        return false;
    }
    let Some((name, pub_id)) = family.rsplit_once('_') else {
        return false;
    };
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
        && pub_id.len() == 13
        && pub_id.chars().all(|c| c.is_ascii_alphanumeric())
}

pub fn is_allowed_document(path: &Path) -> bool {
    if !path.is_file() || !is_fixed_drive_local_path(path) {
        return false;
    }
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    ALLOWED_DOC_EXTS
        .iter()
        .any(|allowed| allowed.eq_ignore_ascii_case(ext))
}

pub fn is_blocked_script_host(exe_path: &str) -> bool {
    let name = Path::new(exe_path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    BLOCKED_SCRIPT_HOSTS
        .iter()
        .any(|h| h.eq_ignore_ascii_case(name))
}

/// Scans Start Menu Programs + CommonPrograms `.lnk` safely (read-only, fixed drive, no reparse points).
pub fn scan_installed_programs() -> Vec<CatalogEntry> {
    let mut dirs = Vec::new();
    if let Some(appdata) = std::env::var_os("APPDATA").map(PathBuf::from) {
        dirs.push(appdata.join("Microsoft").join("Windows").join("Start Menu").join("Programs"));
    }
    if let Some(progdata) = std::env::var_os("PROGRAMDATA").map(PathBuf::from) {
        dirs.push(progdata.join("Microsoft").join("Windows").join("Start Menu").join("Programs"));
    }

    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for dir in dirs {
        walk_shortcuts(&dir, 0, &mut seen, &mut out);
    }
    out.sort_by(|a, b| a.label.to_lowercase().cmp(&b.label.to_lowercase()));
    out
}

fn walk_shortcuts(dir: &Path, depth: usize, seen: &mut HashSet<String>, out: &mut Vec<CatalogEntry>) {
    if depth > 4 || !dir.is_dir() || has_reparse_point(dir) {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            walk_shortcuts(&p, depth + 1, seen, out);
            continue;
        }
        if !p
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
        {
            continue;
        }
        if has_reparse_point(&p) {
            continue;
        }
        let Some(sc) = read_shortcut(&p) else {
            continue;
        };
        let target = PathBuf::from(&sc.path);
        if !target.is_file()
            || !sc.path.to_ascii_lowercase().ends_with(".exe")
            || !is_fixed_drive_local_path(&target)
        {
            continue;
        }
        let label = p
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("App")
            .to_string();
        let dedup_key = format!("{}|{}", label.to_lowercase(), sc.path.to_lowercase());
        if !seen.insert(dedup_key) {
            continue;
        }
        out.push(CatalogEntry {
            id: format!("prog-{}", out.len()),
            label,
            target_path: sc.path,
            arguments: if sc.arguments.is_empty() {
                None
            } else {
                Some(sc.arguments)
            },
            icon_path: p.to_string_lossy().into_owned(),
            is_folder: false,
        });
    }
}

/// Scans User Desktop & Public Desktop items (filtering hidden/system files like `desktop.ini`).
pub fn scan_desktop_items() -> Vec<CatalogEntry> {
    let mut dirs = Vec::new();
    if let Some(profile) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        dirs.push(profile.join("Desktop"));
    }
    if let Some(public) = std::env::var_os("PUBLIC").map(PathBuf::from) {
        dirs.push(public.join("Desktop"));
    }

    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for dir in dirs {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if is_hidden_or_system(&p) {
                continue;
            }
            let raw_name = p
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_string();
            if raw_name.is_empty() {
                continue;
            }
            let label = if raw_name.to_ascii_lowercase().ends_with(".lnk") {
                p.file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or(&raw_name)
                    .to_string()
            } else {
                raw_name
            };
            let full = p.to_string_lossy().into_owned();
            if !seen.insert(full.to_ascii_lowercase()) {
                continue;
            }
            out.push(CatalogEntry {
                id: format!("desk-{}", out.len()),
                label,
                target_path: full.clone(),
                arguments: None,
                icon_path: full,
                is_folder: p.is_dir(),
            });
        }
    }
    out.sort_by(|a, b| a.label.to_lowercase().cmp(&b.label.to_lowercase()));
    out
}

/// Lists non-hidden, non-system files/folders inside a pinned Dock folder stack.
pub fn list_folder_items(folder: &Path, sort_by_name: bool) -> Vec<CatalogEntry> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut rows: Vec<(CatalogEntry, u64)> = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if is_hidden_or_system(&p) {
            continue;
        }
        let label = p
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        if label.is_empty() {
            continue;
        }
        let mtime = entry
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let full = p.to_string_lossy().into_owned();
        rows.push((
            CatalogEntry {
                id: format!("fld-{}", rows.len()),
                label,
                target_path: full.clone(),
                arguments: None,
                icon_path: full,
                is_folder: p.is_dir(),
            },
            mtime,
        ));
    }
    if sort_by_name {
        rows.sort_by(|a, b| a.0.label.to_lowercase().cmp(&b.0.label.to_lowercase()));
    } else {
        rows.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| a.0.label.to_lowercase().cmp(&b.0.label.to_lowercase()))
        });
    }
    rows.into_iter().map(|(e, _)| e).collect()
}

fn is_hidden_or_system(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
    const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;
    fs::symlink_metadata(path)
        .map(|m| (m.file_attributes() & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM)) != 0)
        .unwrap_or(true)
}
