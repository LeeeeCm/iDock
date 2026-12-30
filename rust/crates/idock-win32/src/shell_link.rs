use std::path::Path;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize, IPersistFile, STGM,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows_core::{Interface, PCWSTR};

use crate::taskbar::wide;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortcutTarget {
    pub path: String,
    pub arguments: String,
}

/// Read-only `.lnk` inspection via `IShellLinkW` + `IPersistFile::Load(STGM_READ=0)`.
/// Never invokes `Resolve`, `Save`, or `ShellExecute`.
pub fn read_shortcut(link_path: &Path) -> Option<ShortcutTarget> {
    let link_str = link_path.to_str()?;
    let link_w = wide(link_str);
    unsafe {
        let com_init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let res = (|| -> Option<ShortcutTarget> {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            let persist: IPersistFile = link.cast().ok()?;
            persist.Load(PCWSTR(link_w.as_ptr()), STGM(0)).ok()?;

            let mut target_buf = [0u16; 1024];
            link.GetPath(&mut target_buf, std::ptr::null_mut(), 0).ok()?;
            let target_end = target_buf
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(target_buf.len());
            let target = String::from_utf16_lossy(&target_buf[..target_end]);
            if target.is_empty() {
                return None;
            }

            let mut args_buf = [0u16; 1024];
            let args = if link.GetArguments(&mut args_buf).is_ok() {
                let end = args_buf
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(args_buf.len());
                String::from_utf16_lossy(&args_buf[..end])
            } else {
                String::new()
            };
            Some(ShortcutTarget {
                path: target,
                arguments: args,
            })
        })();
        if com_init.is_ok() {
            CoUninitialize();
        }
        res
    }
}

/// Checks whether a file or any ancestor directory is a reparse point (symlink/junction).
pub fn has_reparse_point(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
    let mut current = Some(path);
    while let Some(p) = current {
        if let Ok(meta) = std::fs::symlink_metadata(p)
            && (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
        {
            return true;
        }
        current = p.parent();
    }
    false
}
