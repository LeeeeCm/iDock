use std::ffi::c_void;
use windows::Win32::Foundation::{HWND, LPARAM, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDIBits, GetObjectW, HBITMAP, HDC, HGDIOBJ,
    SelectObject,
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON,
    SHGetFileInfoW, SIIGBF, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, GCLP_HICON, GCLP_HICONSM, GetClassLongPtrW, GetIconInfo, GetWindowRect, HICON,
    ICONINFO, IsIconic, IsWindowVisible, SMTO_ABORTIFHUNG, SMTO_BLOCK, SendMessageTimeoutW,
    WM_GETICON,
};
use windows_core::PCWSTR;

#[test]
fn cloned_window_previews_share_the_pixel_allocation() {
    let icon = IconBitmap {
        width: 240,
        height: 176,
        bgra: vec![0; 240 * 176 * 4].into(),
    };
    let copies = vec![icon.clone(); 8];
    assert!(copies.iter().all(|copy| copy.bgra.as_ptr() == icon.bgra.as_ptr()));
}

#[link(name = "user32")]
unsafe extern "system" {
    fn PrintWindow(hwnd: HWND, hdcblt: HDC, nflags: u32) -> i32;
}

use crate::taskbar::wide;

/// Premultiplied 32bpp BGRA bitmap ready for `ID2D1Bitmap1::CreateBitmap`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IconBitmap {
    pub width: u32,
    pub height: u32,
    /// Premultiplied BGRA bytes (`width * height * 4`).
    pub bgra: std::sync::Arc<Vec<u8>>,
}

/// Loads high-DPI Shell artwork via `IShellItemImageFactory` matching `ShellArtwork.cs`
/// (with anti-padding ladder `16..128` + classic grey border removal + premultiply normalization).
pub fn load_shell_icon(parsing_name: &str, size: i32, minimum_source_size: i32) -> Option<IconBitmap> {
    let wpath = wide(parsing_name);
    unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let result = (|| -> Option<IconBitmap> {
            let factory: IShellItemImageFactory =
                SHCreateItemFromParsingName(PCWSTR(wpath.as_ptr()), None).ok()?;
            let mut best = extract_frame(&factory, size)?;
            let best_fill = ink_fill_ratio(&best);
            if best_fill <= 0.70 {
                for &candidate_size in &[16, 24, 32, 48, 64, 96, 128] {
                    if candidate_size < minimum_source_size || candidate_size >= size {
                        continue;
                    }
                    if let Some(alt) = extract_frame(&factory, candidate_size) {
                        let fill = ink_fill_ratio(&alt);
                        if fill >= 0.70 && fill >= best_fill + 0.18 {
                            best = alt;
                            break;
                        }
                    }
                }
            }
            normalize_alpha(&mut best);
            Some(best)
        })();
        if com.is_ok() {
            CoUninitialize();
        }
        result
    }
}

unsafe fn extract_frame(factory: &IShellItemImageFactory, size: i32) -> Option<IconBitmap> {
    let flags = if size >= 256 {
        SIIGBF(SIIGBF_ICONONLY.0 | SIIGBF_BIGGERSIZEOK.0)
    } else {
        SIIGBF_ICONONLY
    };
    let hbm = unsafe { factory.GetImage(SIZE { cx: size, cy: size }, flags).ok()? };
    let res = hbitmap_to_bgra(hbm);
    unsafe {
        let _ = DeleteObject(HGDIOBJ(hbm.0));
    }
    res
}

fn hbitmap_to_bgra(hbm: HBITMAP) -> Option<IconBitmap> {
    let mut bm = BITMAP::default();
    let got = unsafe {
        GetObjectW(
            HGDIOBJ(hbm.0),
            std::mem::size_of::<BITMAP>() as i32,
            Some((&mut bm as *mut BITMAP).cast()),
        )
    };
    if got == 0 || bm.bmWidth <= 0 || bm.bmHeight <= 0 || bm.bmWidth > 1024 || bm.bmHeight > 1024 {
        return None;
    }
    let w = bm.bmWidth as u32;
    let h = bm.bmHeight as u32;
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: bm.bmWidth,
            biHeight: -bm.bmHeight, // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bgra = vec![0u8; (w * h * 4) as usize];
    let dc = unsafe { CreateCompatibleDC(None) };
    if dc.is_invalid() {
        return None;
    }
    let lines = unsafe {
        GetDIBits(
            dc,
            hbm,
            0,
            h,
            Some(bgra.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        )
    };
    unsafe {
        let _ = DeleteDC(dc);
    }
    if lines == 0 {
        return None;
    }
    Some(IconBitmap {
        width: w,
        height: h,
        bgra: bgra.into(),
    })
}

pub fn hicon_to_bgra(hicon: HICON) -> Option<IconBitmap> {
    if hicon.is_invalid() {
        return None;
    }
    let mut info = ICONINFO::default();
    if unsafe { GetIconInfo(hicon, &mut info) }.is_err() {
        return None;
    }
    let res = if !info.hbmColor.is_invalid() {
        let mut bmp = hbitmap_to_bgra(info.hbmColor)?;
        // Handle legacy icons where color bitmap has all-zero alpha by consulting hbmMask.
        let any_alpha = bmp.bgra.chunks_exact(4).any(|p| p[3] != 0);
        if !any_alpha && !info.hbmMask.is_invalid() {
            if let Some(mask) = hbitmap_to_bgra(info.hbmMask)
                && mask.bgra.len() == bmp.bgra.len()
            {
                for (px, mp) in std::sync::Arc::make_mut(&mut bmp.bgra).chunks_exact_mut(4).zip(mask.bgra.chunks_exact(4)) {
                    px[3] = if mp[0] == 0 { 255 } else { 0 };
                }
            }
        }
        normalize_alpha(&mut bmp);
        Some(bmp)
    } else {
        None
    };
    unsafe {
        if !info.hbmColor.is_invalid() {
            let _ = DeleteObject(HGDIOBJ(info.hbmColor.0));
        }
        if !info.hbmMask.is_invalid() {
            let _ = DeleteObject(HGDIOBJ(info.hbmMask.0));
        }
    }
    res
}

/// Four-tier icon loader matching `RunningApps.IconFor` + UWP `shell:AppsFolder\<AUMID>`:
/// 1. `shell:AppsFolder\<aumid>` (for packaged/UWP/ApplicationFrameHost apps)
/// 2. `IShellItemImageFactory` (local executables)
/// 3. `WM_GETICON` (BIG/SMALL2/SMALL) + `GetClassLongPtrW` (`GCLP_HICON`/`GCLP_HICONSM`)
/// 4. `SHGetFileInfoW`
pub fn load_app_icon(exe_path: Option<&str>, hwnd: isize) -> Option<IconBitmap> {
    load_app_icon_with_aumid(exe_path, None, hwnd)
}

pub fn load_app_icon_with_aumid(
    exe_path: Option<&str>,
    app_id: Option<&str>,
    hwnd: isize,
) -> Option<IconBitmap> {
    let is_frame_host = exe_path.is_some_and(|p| {
        p.to_ascii_lowercase().ends_with("\\applicationframehost.exe")
    });
    if let Some(aumid) = app_id
        && !aumid.trim().is_empty()
        && (is_frame_host || exe_path.is_none())
        && let Some(bmp) = load_shell_icon(&format!("shell:AppsFolder\\{aumid}"), 64, 48)
    {
        return Some(bmp);
    }
    if let Some(path) = exe_path
        && !is_frame_host
        && idock_core::preferences::is_local_executable_path(path)
        && let Some(bmp) = load_shell_icon(path, 64, 48)
    {
        return Some(bmp);
    }
    if let Some(aumid) = app_id
        && !aumid.trim().is_empty()
        && let Some(bmp) = load_shell_icon(&format!("shell:AppsFolder\\{aumid}"), 64, 48)
    {
        return Some(bmp);
    }
    if hwnd != 0 {
        let h = HWND(hwnd as *mut c_void);
        for &icon_kind in &[1usize, 2, 0] {
            let mut hicon_raw = 0usize;
            let sent = unsafe {
                SendMessageTimeoutW(
                    h,
                    WM_GETICON,
                    WPARAM(icon_kind),
                    LPARAM(0),
                    SMTO_ABORTIFHUNG | SMTO_BLOCK,
                    45,
                    Some(&mut hicon_raw),
                )
            };
            if sent.0 != 0 && hicon_raw != 0 {
                if let Some(bmp) = hicon_to_bgra(HICON(hicon_raw as *mut c_void)) {
                    return Some(bmp);
                }
            }
        }
        for idx in [GCLP_HICON, GCLP_HICONSM] {
            let raw = unsafe { GetClassLongPtrW(h, idx) };
            if raw != 0 {
                if let Some(bmp) = hicon_to_bgra(HICON(raw as *mut c_void)) {
                    return Some(bmp);
                }
            }
        }
    }
    if let Some(path) = exe_path {
        let w = wide(path);
        let mut sfi = SHFILEINFOW::default();
        let res = unsafe {
            SHGetFileInfoW(
                PCWSTR(w.as_ptr()),
                windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(0),
                Some(&mut sfi),
                std::mem::size_of::<SHFILEINFOW>() as u32,
                SHGFI_ICON | SHGFI_LARGEICON,
            )
        };
        if res != 0 && !sfi.hIcon.is_invalid() {
            let bmp = hicon_to_bgra(sfi.hIcon);
            unsafe {
                let _ = DestroyIcon(sfi.hIcon);
            }
            if bmp.is_some() {
                return bmp;
            }
        }
    }
    None
}

/// Captures a crisp downsampled BGRA snapshot of a visible non-minimized window using
/// `PrintWindow(PW_RENDERFULLCONTENT = 2)` for macOS 3D-perspective Stage Manager thumbnails.
/// Always run on a background worker thread so slow windows never stall the UI loop.
pub fn capture_window_preview(hwnd: isize, max_w: u32, max_h: u32) -> Option<IconBitmap> {
    if hwnd == 0 || max_w == 0 || max_h == 0 {
        return None;
    }
    let h = HWND(hwnd as *mut c_void);
    unsafe {
        if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
            return None;
        }
        let mut rc = RECT::default();
        if GetWindowRect(h, &mut rc).is_err() {
            return None;
        }
        let sw = (rc.right - rc.left).max(0) as u32;
        let sh = (rc.bottom - rc.top).max(0) as u32;
        if sw < 48 || sh < 48 || sw > 7680 || sh > 4320 {
            return None;
        }

        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return None;
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: sw as i32,
                biHeight: -(sh as i32), // top-down BGRA
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let Ok(hbm) = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(dc);
            return None;
        };
        if hbm.is_invalid() || bits.is_null() {
            let _ = DeleteDC(dc);
            return None;
        }
        let old = SelectObject(dc, HGDIOBJ(hbm.0));
        // PW_RENDERFULLCONTENT (2) captures DirectComposition/Electron/Chrome/WinUI windows!
        let mut ok = PrintWindow(h, dc, 2) != 0;
        if !ok {
            ok = PrintWindow(h, dc, 0) != 0;
        }

        let result = if ok {
            let src = std::slice::from_raw_parts(bits.cast::<u8>(), (sw * sh * 4) as usize);
            // Reject completely blank/black frames (e.g. DRM or unrendered surfaces)
            let mut non_zero = 0usize;
            for gy in 1..=4 {
                for gx in 1..=4 {
                    let sx = (sw as usize * gx) / 5;
                    let sy = (sh as usize * gy) / 5;
                    let off = (sy * sw as usize + sx) * 4;
                    if src[off] != 0 || src[off + 1] != 0 || src[off + 2] != 0 {
                        non_zero += 1;
                    }
                }
            }
            if non_zero == 0 {
                None
            } else {
                // Fit aspect ratio cleanly inside (max_w, max_h) using crisp box downsampling
                let scale = (max_w as f64 / sw as f64).min(max_h as f64 / sh as f64).min(1.0);
                let dw = ((sw as f64 * scale).round() as u32).max(24);
                let dh = ((sh as f64 * scale).round() as u32).max(18);
                let mut dst = vec![0u8; (dw * dh * 4) as usize];
                let step_x = sw as f64 / dw as f64;
                let step_y = sh as f64 / dh as f64;
                for dy in 0..dh {
                    let y0 = (dy as f64 * step_y).floor() as u32;
                    let y1 = (((dy + 1) as f64 * step_y).ceil() as u32).clamp(y0 + 1, sh);
                    for dx in 0..dw {
                        let x0 = (dx as f64 * step_x).floor() as u32;
                        let x1 = (((dx + 1) as f64 * step_x).ceil() as u32).clamp(x0 + 1, sw);
                        let (mut sb, mut sg, mut sr, mut cnt) = (0u32, 0u32, 0u32, 0u32);
                        let sy_step = ((y1 - y0) / 4).max(1);
                        let sx_step = ((x1 - x0) / 4).max(1);
                        let mut sy = y0;
                        while sy < y1 {
                            let row_off = (sy * sw) as usize;
                            let mut sx = x0;
                            while sx < x1 {
                                let off = (row_off + sx as usize) * 4;
                                sb += src[off] as u32;
                                sg += src[off + 1] as u32;
                                sr += src[off + 2] as u32;
                                cnt += 1;
                                sx += sx_step;
                            }
                            sy += sy_step;
                        }
                        let di = ((dy * dw + dx) * 4) as usize;
                        if cnt > 0 {
                            dst[di] = (sb / cnt) as u8;
                            dst[di + 1] = (sg / cnt) as u8;
                            dst[di + 2] = (sr / cnt) as u8;
                            dst[di + 3] = 255;
                        }
                    }
                }
                Some(IconBitmap {
                    width: dw,
                    height: dh,
                    bgra: dst.into(),
                })
            }
        } else {
            None
        };

        let _ = SelectObject(dc, old);
        let _ = DeleteObject(HGDIOBJ(hbm.0));
        let _ = DeleteDC(dc);
        result
    }
}

fn ink_fill_ratio(bmp: &IconBitmap) -> f64 {
    let w = bmp.width as usize;
    let h = bmp.height as usize;
    if w == 0 || h == 0 {
        return 1.0;
    }
    let margin = (w / 16).max(1);
    let mut min_x = w;
    let mut max_x = 0usize;
    let mut min_y = h;
    let mut max_y = 0usize;
    for y in 0..h {
        for x in 0..w {
            let a = bmp.bgra[(y * w + x) * 4 + 3];
            let near_edge = x < margin || x >= w - margin || y < margin || y >= h - margin;
            let thresh = if near_edge { 64 } else { 16 };
            if a > thresh {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }
    }
    if min_x > max_x || min_y > max_y {
        return 1.0;
    }
    let span_w = (max_x - min_x + 1) as f64 / w as f64;
    let span_h = (max_y - min_y + 1) as f64 / h as f64;
    span_w.max(span_h)
}

fn normalize_alpha(bmp: &mut IconBitmap) {
    let w = bmp.width as usize;
    let h = bmp.height as usize;
    if w >= 6 && h >= 6 {
        // Detect classic Shell grey border (0x33A0A0A0) on all 4 edges.
        let is_grey_frame = |x: usize, y: usize| -> bool {
            let i = (y * w + x) * 4;
            bmp.bgra[i] == 0xA0 && bmp.bgra[i + 1] == 0xA0 && bmp.bgra[i + 2] == 0xA0 && bmp.bgra[i + 3] == 0x33
        };
        if is_grey_frame(w / 2, 0)
            && is_grey_frame(w / 2, h - 1)
            && is_grey_frame(0, h / 2)
            && is_grey_frame(w - 1, h / 2)
        {
            for y in 0..h {
                for x in 0..w {
                    if x < 2 || x >= w - 2 || y < 2 || y >= h - 2 {
                        let i = (y * w + x) * 4;
                        if bmp.bgra[i + 3] <= 64 {
                            std::sync::Arc::make_mut(&mut bmp.bgra)[i..i + 4].fill(0);
                        }
                    }
                }
            }
        }
    }

    // Ensure valid premultiplied PBGRA32 (`c <= a`).
    for px in std::sync::Arc::make_mut(&mut bmp.bgra).chunks_exact_mut(4) {
        let a = px[3] as u32;
        if (px[0] as u32) > a || (px[1] as u32) > a || (px[2] as u32) > a {
            px[0] = ((px[0] as u32 * a + 127) / 255) as u8;
            px[1] = ((px[1] as u32 * a + 127) / 255) as u8;
            px[2] = ((px[2] as u32 * a + 127) / 255) as u8;
        }
    }
}

/// Monochrome silhouette detector matching `BarPanel.IsStencil(maxFill)`.
pub fn is_stencil(bmp: &IconBitmap, max_fill: f64) -> bool {
    if bmp.width == 0 || bmp.height == 0 || bmp.width > 128 || bmp.height > 128 {
        return false;
    }
    let total = (bmp.width * bmp.height) as usize;
    let mut visible = 0usize;
    let mut dark = 0usize;
    let mut light = 0usize;

    for px in bmp.bgra.chunks_exact(4) {
        let a = px[3] as u32;
        if a < 24 {
            continue;
        }
        visible += 1;
        let unpre = |c: u8| -> u32 { ((c as u32 * 255 + a / 2) / a).min(255) };
        let b = unpre(px[0]);
        let g = unpre(px[1]);
        let r = unpre(px[2]);
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        if max_c - min_c > 28 {
            return false;
        }
        let lum = (r * 54 + g * 183 + b * 19) >> 8;
        if lum < 72 {
            dark += 1;
        } else if lum > 183 {
            light += 1;
        }
    }

    if visible == 0 || (visible as f64) / (total as f64) >= max_fill {
        return false;
    }
    let mono = dark.max(light) as f64 / visible as f64;
    mono >= 0.96
}
