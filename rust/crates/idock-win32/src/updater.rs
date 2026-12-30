use idock_core::update::{SemVer, UpdateError, UpdatePackage};
use std::ffi::c_void;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use windows::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetTimeouts,
};
use windows_core::PCWSTR;

use crate::shell_commands;
use crate::taskbar::wide;

const MAX_JSON_BYTES: usize = 512 * 1024;

struct WinHttpHandle(*mut c_void);
impl Drop for WinHttpHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

/// Checks GitHub Releases using native Windows WinHTTP (zero bundled TLS library bloat),
/// verifies the embedded ECDSA P-256 signature & asset metadata.
pub fn check_latest_update() -> Result<Option<UpdatePackage>, UpdateError> {
    let body = http_get_bytes(
        "api.github.com",
        "/repos/LeeeeCm/iDock/releases/latest",
        18_000,
        MAX_JSON_BYTES,
    )?;
    let text = String::from_utf8(body).map_err(|_| UpdateError::InvalidMetadata("non-utf8"))?;
    let root: serde_json::Value =
        serde_json::from_str(&text).map_err(|_| UpdateError::InvalidMetadata("bad json"))?;
    if root.get("draft").and_then(|v| v.as_bool()).unwrap_or(true)
        || root.get("prerelease").and_then(|v| v.as_bool()).unwrap_or(true)
    {
        return Err(UpdateError::InvalidMetadata("not stable release"));
    }
    let notes = root.get("body").and_then(|v| v.as_str()).unwrap_or("");
    let tag = root.get("tag_name").and_then(|v| v.as_str()).unwrap_or("");
    let pkg = UpdatePackage::parse(notes, tag)?;

    let assets = root
        .get("assets")
        .and_then(|v| v.as_array())
        .ok_or(UpdateError::InvalidMetadata("missing assets"))?;
    let matched = assets.iter().any(|a| {
        a.get("browser_download_url").and_then(|v| v.as_str()) == Some(pkg.url.as_str())
            && a.get("state").and_then(|v| v.as_str()) == Some("uploaded")
            && a.get("size").and_then(|v| v.as_u64()) == Some(pkg.size)
    });
    if !matched {
        return Err(UpdateError::InvalidMetadata("release asset missing"));
    }
    if pkg.version > SemVer::CURRENT {
        Ok(Some(pkg))
    } else {
        Ok(None)
    }
}

/// Downloads, double-verifies SHA-256, attaches `:Zone.Identifier` (ZoneId=3), and launches installer.
pub fn download_and_launch_update(pkg: &UpdatePackage) -> Result<(), UpdateError> {
    if pkg.version <= SemVer::CURRENT {
        return Err(UpdateError::InvalidMetadata("not newer"));
    }
    let local = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let folder = local.join("iDock").join("Updates");
    fs::create_dir_all(&folder).map_err(|e| UpdateError::Io(e.to_string()))?;

    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let temp = folder.join(format!("{}-{stamp}.part", std::process::id()));
    let path_str = format!(
        "/LeeeeCm/iDock/releases/download/{}/iDock-{}-Setup-x64.exe",
        pkg.version, pkg.version
    );

    let res = (|| -> Result<(), UpdateError> {
        http_download_to_file("github.com", &path_str, &temp, pkg.size, 900_000)?;
        {
            let f = File::open(&temp).map_err(|e| UpdateError::Io(e.to_string()))?;
            let len = f.metadata().map(|m| m.len()).unwrap_or(0);
            pkg.verify_reader(f, len)?;
        }
        // Preserve Windows SmartScreen Mark-of-the-Web NTFS alternate data stream.
        let ads_path = format!("{}:Zone.Identifier", temp.display());
        let _ = fs::write(&ads_path, "[ZoneTransfer]\r\nZoneId=3\r\n");

        let dest = folder.join("iDock-Setup.exe");
        let _ = fs::remove_file(&dest);
        fs::rename(&temp, &dest).map_err(|e| UpdateError::Io(e.to_string()))?;
        {
            let f = File::open(&dest).map_err(|e| UpdateError::Io(e.to_string()))?;
            let len = f.metadata().map(|m| m.len()).unwrap_or(0);
            pkg.verify_reader(f, len)?;
        }
        if !shell_commands::shell_open(&dest.to_string_lossy(), None) {
            return Err(UpdateError::Io("failed launching installer".into()));
        }
        Ok(())
    })();

    if res.is_err() {
        let _ = fs::remove_file(&temp);
    }
    res
}

fn http_get_bytes(host: &str, path: &str, timeout_ms: i32, max_bytes: usize) -> Result<Vec<u8>, UpdateError> {
    let mut out = Vec::new();
    winhttp_stream(host, path, timeout_ms, max_bytes as u64, |chunk| {
        out.extend_from_slice(chunk);
        Ok(())
    })?;
    Ok(out)
}

fn http_download_to_file(
    host: &str,
    path: &str,
    dest: &Path,
    expected_size: u64,
    timeout_ms: i32,
) -> Result<(), UpdateError> {
    let mut file = File::create(dest).map_err(|e| UpdateError::Io(e.to_string()))?;
    let mut written = 0u64;
    winhttp_stream(host, path, timeout_ms, expected_size, |chunk| {
        written += chunk.len() as u64;
        file.write_all(chunk).map_err(|e| UpdateError::Io(e.to_string()))
    })?;
    if written != expected_size {
        return Err(UpdateError::InvalidFile("truncated download"));
    }
    Ok(())
}

fn winhttp_stream(
    host: &str,
    path: &str,
    timeout_ms: i32,
    max_bytes: u64,
    mut on_chunk: impl FnMut(&[u8]) -> Result<(), UpdateError>,
) -> Result<(), UpdateError> {
    let ua = wide(&format!("iDock/{}", SemVer::CURRENT));
    let host_w = wide(host);
    let path_w = wide(path);
    let verb_w = wide("GET");

    unsafe {
        let session = WinHttpHandle(WinHttpOpen(
            PCWSTR(ua.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ));
        if session.0.is_null() {
            return Err(UpdateError::Io("WinHttpOpen failed".into()));
        }
        let _ = WinHttpSetTimeouts(session.0, timeout_ms, timeout_ms, timeout_ms, timeout_ms);
        let conn = WinHttpHandle(WinHttpConnect(session.0, PCWSTR(host_w.as_ptr()), 443, 0));
        if conn.0.is_null() {
            return Err(UpdateError::Io("WinHttpConnect failed".into()));
        }
        let req = WinHttpHandle(WinHttpOpenRequest(
            conn.0,
            PCWSTR(verb_w.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ));
        if req.0.is_null() {
            return Err(UpdateError::Io("WinHttpOpenRequest failed".into()));
        }
        WinHttpSendRequest(req.0, None, None, 0, 0, 0)
            .map_err(|e| UpdateError::Io(e.to_string()))?;
        WinHttpReceiveResponse(req.0, std::ptr::null_mut())
            .map_err(|e| UpdateError::Io(e.to_string()))?;

        let mut status = 0u32;
        let mut status_len = 4u32;
        WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut status as *mut u32).cast()),
            &mut status_len,
            std::ptr::null_mut(),
        )
        .map_err(|e| UpdateError::Io(e.to_string()))?;
        if status != 200 {
            return Err(UpdateError::Io(format!("HTTP {status}")));
        }

        let mut buf = [0u8; 65536];
        let mut total = 0u64;
        loop {
            let mut read = 0u32;
            WinHttpReadData(req.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut read)
                .map_err(|e| UpdateError::Io(e.to_string()))?;
            if read == 0 {
                break;
            }
            total += read as u64;
            if total > max_bytes {
                return Err(UpdateError::InvalidFile("oversized response"));
            }
            on_chunk(&buf[..read as usize])?;
        }
    }
    Ok(())
}
