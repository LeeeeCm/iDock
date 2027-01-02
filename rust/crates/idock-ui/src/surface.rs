use idock_win32::shell_artwork::IconBitmap;
use std::collections::HashMap;
use std::ffi::c_void;
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES,
    D2D1_BITMAP_PROPERTIES1, D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, ID2D1Bitmap,
    ID2D1Bitmap1, ID2D1DeviceContext, ID2D1RenderTarget,
};
use windows::Win32::Graphics::DirectComposition::{IDCompositionTarget, IDCompositionVisual};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
    DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGISurface, IDXGISwapChain1,
};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush,
    HBITMAP, HDC, HGDIOBJ, SelectObject,
};
use windows::Win32::UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow};
use windows_core::{Interface, Result};

use crate::device::GraphicsDevice;

struct HardwareTarget {
    swap_chain: IDXGISwapChain1,
    _dcomp_target: IDCompositionTarget,
    _dcomp_visual: IDCompositionVisual,
    d2d_ctx: ID2D1DeviceContext,
    target_bitmap: Option<ID2D1Bitmap1>,
}

struct SoftwareTarget {
    dc: HDC,
    bitmap: HBITMAP,
    original: HGDIOBJ,
    _bits: *mut u8,
    direct: Option<ID2D1RenderTarget>,
    section: Option<windows::Win32::Foundation::HANDLE>,
}

impl Drop for SoftwareTarget {
    fn drop(&mut self) {
        unsafe {
            if !self.original.is_invalid() && !self.dc.is_invalid() {
                let _ = SelectObject(self.dc, self.original);
            }
            if !self.bitmap.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(self.bitmap.0));
            }
            self.direct.take();
            if let Some(section) = self.section.take() {
                let _ = windows::Win32::Foundation::CloseHandle(section);
            }
            if !self.dc.is_invalid() {
                let _ = DeleteDC(self.dc);
            }
        }
    }
}

const ICON_BYTES: usize = 6 * 1024 * 1024;

struct CachedIcon<T> {
    source: std::sync::Weak<Vec<u8>>,
    size: (u32, u32),
    bytes: usize,
    used: u64,
    bitmap: T,
}

struct IconCache<T> {
    entries: HashMap<u64, CachedIcon<T>>,
    clock: u64,
    bytes: usize,
}

impl<T> Default for IconCache<T> {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
            clock: 0,
            bytes: 0,
        }
    }
}

impl<T> IconCache<T> {
    fn get(&mut self, key: u64, icon: &IconBitmap) -> Option<&T> {
        let entry = self.entries.get_mut(&key)?;
        // A pixel address may be recycled after a Shell refresh.
        if entry.size != (icon.width, icon.height)
            || entry.source.as_ptr() != std::sync::Arc::as_ptr(&icon.bgra)
        {
            return None;
        }
        self.clock += 1;
        entry.used = self.clock;
        Some(&entry.bitmap)
    }

    fn insert(&mut self, key: u64, icon: &IconBitmap, bitmap: T) {
        if let Some(old) = self.entries.remove(&key) {
            self.bytes -= old.bytes;
        }
        let bytes = icon.bgra.len();
        if bytes > ICON_BYTES {
            return;
        }
        while self.bytes + bytes > ICON_BYTES || self.entries.len() >= 256 {
            let victim = self
                .entries
                .iter()
                .min_by_key(|(_, entry)| (entry.source.strong_count() > 0, entry.used))
                .map(|(&key, _)| key)
                .unwrap();
            self.bytes -= self.entries.remove(&victim).unwrap().bytes;
        }
        self.clock += 1;
        self.bytes += bytes;
        self.entries.insert(
            key,
            CachedIcon {
                source: std::sync::Arc::downgrade(&icon.bgra),
                size: (icon.width, icon.height),
                bytes,
                used: self.clock,
                bitmap,
            },
        );
    }
}

#[test]
fn icon_budget_preserves_hot_entries_and_checks_source() {
    let mut cache = IconCache::default();
    let icon = IconBitmap {
        width: 128,
        height: 128,
        bgra: vec![0; 65536].into(),
    };
    for key in 0..96 {
        cache.insert(key, &icon, key);
    }
    assert_eq!(cache.get(0, &icon), Some(&0));
    cache.insert(96, &icon, 96);
    assert_eq!(cache.bytes, ICON_BYTES);
    assert_eq!(cache.get(0, &icon), Some(&0));
    assert_eq!(cache.get(1, &icon), None);
    let replacement = IconBitmap {
        bgra: vec![1; 65536].into(),
        ..icon.clone()
    };
    assert_eq!(cache.get(0, &replacement), None);
    cache.insert(0, &replacement, 200);
    assert_eq!(cache.bytes, ICON_BYTES);
    assert_eq!(cache.get(0, &replacement), Some(&200));
}

/// Per-surface GPU bitmap cache bound to the owning `TransparentSurface`'s D2D render target.
/// Eliminates per-frame CPU->GPU texture uploads for Dock icons and live glass backdrops.
#[derive(Default)]
pub struct SurfaceBitmapCache {
    icons: IconCache<ID2D1Bitmap>,
    glass: HashMap<u64, (u64, u32, u32, ID2D1Bitmap)>,
}

impl SurfaceBitmapCache {
    pub fn clear(&mut self) {
        self.icons = IconCache::default();
        self.glass.clear();
    }

    pub fn get_or_upload_glass(
        &mut self,
        rt: &ID2D1RenderTarget,
        surface_id: u64,
        generation: u64,
        width: u32,
        height: u32,
        pixels: &[u32],
    ) -> Option<ID2D1Bitmap> {
        let pitch = width.checked_mul(4)?;
        if width == 0
            || height == 0
            || pixels.len() < (width as usize).checked_mul(height as usize)?
        {
            return None;
        }
        if let Some((g, w, h, bmp)) = self.glass.get_mut(&surface_id)
            && *w == width
            && *h == height
        {
            if *g == generation {
                return Some(bmp.clone());
            }
            // Only update within the same surface and device domain. On failure,
            // keep the old generation until replacement succeeds.
            if unsafe { bmp.CopyFromMemory(None, pixels.as_ptr().cast(), pitch) }.is_ok() {
                *g = generation;
                #[cfg(test)]
                crate::runtime::resource_lab::upload(false);
                return Some(bmp.clone());
            }
        }
        let bmp = crate::glass_renderer::upload_glass_bitmap(rt, width, height, pixels).ok()?;
        #[cfg(test)]
        crate::runtime::resource_lab::upload(true);
        self.glass
            .insert(surface_id, (generation, width, height, bmp.clone()));
        Some(bmp)
    }

    pub fn get_or_upload_icon(
        &mut self,
        rt: &ID2D1RenderTarget,
        key: u64,
        icon: &IconBitmap,
    ) -> Option<ID2D1Bitmap> {
        if let Some(bmp) = self.icons.get(key, icon) {
            return Some(bmp.clone());
        }
        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        let bmp = unsafe {
            rt.CreateBitmap(
                D2D_SIZE_U {
                    width: icon.width,
                    height: icon.height,
                },
                Some(icon.bgra.as_ptr().cast()),
                icon.width * 4,
                &props,
            )
            .ok()?
        };
        #[cfg(test)]
        crate::runtime::resource_lab::upload(true);
        self.icons.insert(key, icon, bmp.clone());
        Some(bmp)
    }
}

/// Per-pixel transparent native render surface for any iDock HWND.
/// - Hardware mode: DirectComposition + DXGI premultiplied flip swapchain + Direct2D 1.1 context.
/// - Low-memory mode: shared WIC/DIB pixels or a fallback `ID2D1DCRenderTarget` + `UpdateLayeredWindow`.
/// - Calling `release_graphics()` frees swapchains & bitmaps immediately on hide so RAM returns to baseline.
pub struct TransparentSurface {
    hwnd: HWND,
    width: u32,
    height: u32,
    dpi: f32,
    hardware: Option<HardwareTarget>,
    software: Option<SoftwareTarget>,
    cache: SurfaceBitmapCache,
}

impl TransparentSurface {
    pub fn new(hwnd: isize, dpi: f32) -> Self {
        Self {
            hwnd: HWND(hwnd as *mut c_void),
            width: 0,
            height: 0,
            dpi: dpi.max(96.0),
            hardware: None,
            software: None,
            cache: SurfaceBitmapCache::default(),
        }
    }

    pub fn set_dpi(&mut self, dpi: f32) {
        self.dpi = dpi.max(96.0);
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    #[cfg(test)]
    pub(crate) fn resources(&self) -> [usize; 3] {
        let glass_bytes: usize = self
            .cache
            .glass
            .values()
            .map(|(_, w, h, _)| *w as usize * *h as usize * 4)
            .sum();
        [
            usize::from(self.hardware.is_some()),
            self.cache.icons.entries.len() + self.cache.glass.len(),
            self.cache.icons.bytes + glass_bytes,
        ]
    }

    #[cfg(test)]
    pub(crate) fn released(&self) -> bool {
        self.hardware.is_none()
            && self.software.is_none()
            && self.cache.icons.entries.is_empty()
            && self.cache.glass.is_empty()
    }

    /// Immediately releases swap chain / D2D bitmap / DIB allocations when a window or panel hides.
    pub fn release_graphics(&mut self) {
        self.cache.clear();
        self.hardware = None;
        self.software = None;
        self.width = 0;
        self.height = 0;
    }

    pub fn ensure_size(&mut self, dev: &GraphicsDevice, width: u32, height: u32) -> Result<()> {
        let width = width.max(1);
        let height = height.max(1);
        if self.width == width
            && self.height == height
            && (self.hardware.is_some() || self.software.is_some())
        {
            return Ok(());
        }
        let result = if dev.hardware {
            self.ensure_hardware(dev, width, height)
        } else {
            self.ensure_software(dev, width, height)
        };
        if result.is_err() {
            self.release_graphics();
        } else {
            self.width = width;
            self.height = height;
        }
        result
    }

    fn ensure_hardware(&mut self, dev: &GraphicsDevice, width: u32, height: u32) -> Result<()> {
        if let Some(ref mut hw) = self.hardware {
            unsafe {
                hw.d2d_ctx.SetTarget(None);
                hw.target_bitmap = None;
                hw.swap_chain.ResizeBuffers(
                    2,
                    width,
                    height,
                    DXGI_FORMAT_B8G8R8A8_UNORM,
                    windows::Win32::Graphics::Dxgi::DXGI_SWAP_CHAIN_FLAG(0),
                )?;
                let surface: IDXGISurface = hw.swap_chain.GetBuffer(0)?;
                let bmp = create_target_bitmap(&hw.d2d_ctx, &surface, self.dpi)?;
                hw.d2d_ctx.SetTarget(&bmp);
                hw.d2d_ctx.SetDpi(self.dpi, self.dpi);
                hw.target_bitmap = Some(bmp);
            }
            return Ok(());
        }

        let d3d = dev.d3d.as_ref().unwrap();
        let dxgi_factory = dev.dxgi_factory.as_ref().unwrap();
        let d2d_device = dev.d2d_device.as_ref().unwrap();
        let dcomp = dev.dcomp.as_ref().unwrap();

        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: width,
            Height: height,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            Stereo: false.into(),
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            Flags: 0,
        };

        unsafe {
            let swap_chain = dxgi_factory.CreateSwapChainForComposition(d3d, &desc, None)?;
            let d2d_ctx = d2d_device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            d2d_ctx.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let surface: IDXGISurface = swap_chain.GetBuffer(0)?;
            let bmp = create_target_bitmap(&d2d_ctx, &surface, self.dpi)?;
            d2d_ctx.SetTarget(&bmp);
            d2d_ctx.SetDpi(self.dpi, self.dpi);

            let dcomp_target = dcomp.CreateTargetForHwnd(self.hwnd, true)?;
            let dcomp_visual = dcomp.CreateVisual()?;
            dcomp_visual.SetContent(&swap_chain)?;
            dcomp_target.SetRoot(&dcomp_visual)?;
            dcomp.Commit()?;

            self.hardware = Some(HardwareTarget {
                swap_chain,
                _dcomp_target: dcomp_target,
                _dcomp_visual: dcomp_visual,
                d2d_ctx,
                target_bitmap: Some(bmp),
            });
        }
        Ok(())
    }

    fn ensure_software(&mut self, dev: &GraphicsDevice, width: u32, height: u32) -> Result<()> {
        self.software = None;
        self.cache.clear();
        use windows::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows::Win32::Graphics::Imaging::*;
        use windows::Win32::System::Memory::{CreateFileMappingW, PAGE_READWRITE};
        let dc = unsafe { CreateCompatibleDC(None) };
        if dc.is_invalid() {
            return Err(windows_core::Error::from_win32());
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut raw_bits: *mut c_void = std::ptr::null_mut();
        // Share a single pagefile-backed pixel plane between Direct2D and
        // UpdateLayeredWindow. BindDC remains available on older systems.
        let section = width
            .checked_mul(4)
            .and_then(|n| n.checked_mul(height))
            .and_then(|bytes| unsafe {
                CreateFileMappingW(INVALID_HANDLE_VALUE, None, PAGE_READWRITE, 0, bytes, None).ok()
            });
        let bitmap =
            unsafe { CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut raw_bits, section, 0) };
        let direct = section.and_then(|handle| unsafe {
            let wic = WICCreateBitmapFromSectionEx(
                width,
                height,
                &GUID_WICPixelFormat32bppPBGRA,
                handle,
                width * 4,
                0,
                WICSectionAccessLevelReadWrite,
            );

            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: self.dpi,
                dpiY: self.dpi,
                ..Default::default()
            };
            let rt = dev
                .d2d_factory
                .CreateWicBitmapRenderTarget(&wic.ok()?, &props)
                .ok()?;
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            Some(rt)
        });
        let bitmap = bitmap.inspect_err(|_| unsafe {
            if let Some(handle) = section {
                let _ = CloseHandle(handle);
            }
            let _ = DeleteDC(dc);
        })?;
        let original = unsafe { SelectObject(dc, HGDIOBJ(bitmap.0)) };

        self.software = Some(SoftwareTarget {
            dc,
            bitmap,
            original,
            _bits: raw_bits.cast::<u8>(),
            direct,
            section,
        });
        Ok(())
    }

    /// Executes a D2D paint closure on the transparent surface and presents it cleanly.
    pub fn paint<F>(&mut self, dev: &GraphicsDevice, width: u32, height: u32, draw: F) -> Result<()>
    where
        F: FnOnce(&ID2D1RenderTarget),
    {
        self.paint_cached(dev, width, height, |rt, _| draw(rt))
    }

    /// Executes a D2D paint closure with access to this surface's GPU bitmap cache.
    pub fn paint_cached<F>(
        &mut self,
        dev: &GraphicsDevice,
        width: u32,
        height: u32,
        draw: F,
    ) -> Result<()>
    where
        F: FnOnce(&ID2D1RenderTarget, &mut SurfaceBitmapCache),
    {
        self.ensure_size(dev, width, height)?;
        #[cfg(test)]
        crate::runtime::resource_lab::draw();

        if let Some(ref hw) = self.hardware {
            let rt: ID2D1RenderTarget = hw.d2d_ctx.cast()?;
            unsafe {
                rt.BeginDraw();
                rt.Clear(Some(&D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.0,
                }));
                draw(&rt, &mut self.cache);
                rt.EndDraw(None, None)?;
                // DirectComposition flip-sequential swap chains are DWM-composited (tear-free
                // at SyncInterval=0) and avoid blocking the UI thread for 16.7ms per window.
                hw.swap_chain
                    .Present(0, windows::Win32::Graphics::Dxgi::DXGI_PRESENT(0))
                    .ok()?;
            }
            return Ok(());
        }

        if let Some(ref sw) = self.software
            && let Some(ref shared_rt) = dev.software_dc_rt
        {
            let rect = RECT {
                left: 0,
                top: 0,
                right: width as i32,
                bottom: height as i32,
            };
            unsafe {
                let rt: ID2D1RenderTarget = if let Some(target) = &sw.direct {
                    target.clone()
                } else {
                    shared_rt.BindDC(sw.dc, &rect)?;
                    shared_rt.cast()?
                };
                rt.SetDpi(self.dpi, self.dpi);
                rt.BeginDraw();
                rt.Clear(Some(&D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.0,
                }));
                draw(&rt, &mut self.cache);
                rt.EndDraw(None, None)?;
                let _ = GdiFlush();

                let src_pt = POINT { x: 0, y: 0 };
                let size = SIZE {
                    cx: width as i32,
                    cy: height as i32,
                };
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                let presented = UpdateLayeredWindow(
                    self.hwnd,
                    None,
                    None,
                    Some(&size),
                    Some(sw.dc),
                    Some(&src_pt),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                );
                presented?;
            }
        }
        Ok(())
    }
}

unsafe fn create_target_bitmap(
    ctx: &ID2D1DeviceContext,
    surface: &IDXGISurface,
    dpi: f32,
) -> Result<ID2D1Bitmap1> {
    let props = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: dpi,
        dpiY: dpi,
        bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
        colorContext: std::mem::ManuallyDrop::new(None),
    };
    unsafe { ctx.CreateBitmapFromDxgiSurface(surface, Some(&props)) }
}

/// Offscreen software Direct2D renderer returning premultiplied BGRA bytes (width * height * 4)
/// for automated pixel-accurate visual verification in `idock-checks`.
pub fn render_offscreen_bgra<F>(
    dev: &GraphicsDevice,
    width: u32,
    height: u32,
    dpi: f32,
    draw: F,
) -> Result<Vec<u8>>
where
    F: FnOnce(&ID2D1RenderTarget),
{
    let dc = unsafe { CreateCompatibleDC(None) };
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut raw_bits: *mut c_void = std::ptr::null_mut();
    let bitmap =
        unsafe { CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut raw_bits, None, 0)? };
    let original = unsafe { SelectObject(dc, HGDIOBJ(bitmap.0)) };

    let props = D2D1_RENDER_TARGET_PROPERTIES {
        r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: dpi,
        dpiY: dpi,
        ..Default::default()
    };
    let rt = unsafe { dev.d2d_factory.CreateDCRenderTarget(&props)? };
    let rect = RECT {
        left: 0,
        top: 0,
        right: width as i32,
        bottom: height as i32,
    };
    let result = (|| -> Result<Vec<u8>> {
        unsafe {
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            rt.BindDC(dc, &rect)?;
            let base: ID2D1RenderTarget = rt.cast()?;
            base.BeginDraw();
            base.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));
            draw(&base);
            base.EndDraw(None, None)?;
            let _ = GdiFlush();
            let slice =
                std::slice::from_raw_parts(raw_bits.cast::<u8>(), (width * height * 4) as usize);
            Ok(slice.to_vec())
        }
    })();

    unsafe {
        let _ = SelectObject(dc, original);
        let _ = DeleteObject(HGDIOBJ(bitmap.0));
        let _ = DeleteDC(dc);
    }
    result
}

#[test]
fn glass_generation_reuses_only_compatible_storage() {
    let dev = GraphicsDevice::new(true).unwrap();
    let mut cache = SurfaceBitmapCache::default();
    render_offscreen_bgra(&dev, 16, 16, 96., |rt| {
        let mut upload = |generation, width| {
            cache
                .get_or_upload_glass(
                    rt,
                    1,
                    generation,
                    width,
                    1,
                    &[0xff000000 | generation as u32; 2],
                )
                .unwrap()
        };
        let first = upload(1, 1);
        let second = upload(2, 1);
        assert_eq!(first.as_raw(), second.as_raw());
        assert_ne!(second.as_raw(), upload(3, 2).as_raw());
        assert!(cache.get_or_upload_glass(rt, 1, 4, 3, 1, &[0]).is_none());
    })
    .unwrap();
}

#[test]
fn software_section_shares_premultiplied_pixels_and_releases_on_hide() {
    let dev = GraphicsDevice::new(true).unwrap();
    let mut surface = TransparentSurface::new(0, 120.);
    for width in [140, 97, 140] {
        surface.ensure_size(&dev, width, 80).unwrap();
        let target = surface.software.as_ref().unwrap();
        let rt = target.direct.as_ref().expect("WIC target");
        unsafe {
            rt.BeginDraw();
            rt.Clear(Some(&D2D1_COLOR_F {
                r: 1.,
                g: 0.,
                b: 0.,
                a: 0.5,
            }));
            rt.EndDraw(None, None).unwrap();
            let pixels =
                std::slice::from_raw_parts(target._bits.cast::<u32>(), (width * 80) as usize);
            assert!(
                pixels
                    .iter()
                    .all(|&pixel| matches!(pixel, 0x80800000 | 0x7f7f0000))
            );
        }
    }
    surface.release_graphics();
    assert!(surface.released());
}
