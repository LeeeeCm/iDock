use idock_win32::shell_artwork::IconBitmap;
use std::collections::HashMap;
use std::ffi::c_void;
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_SIZE_U,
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
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, HBITMAP,
    HDC, HGDIOBJ, SelectObject,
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
            if !self.dc.is_invalid() {
                let _ = DeleteDC(self.dc);
            }
        }
    }
}

/// Per-surface GPU bitmap cache bound to the owning `TransparentSurface`'s D2D render target.
/// Eliminates per-frame CPU->GPU texture uploads for Dock icons and live glass backdrops.
#[derive(Default)]
pub struct SurfaceBitmapCache {
    icons: HashMap<u64, ID2D1Bitmap>,
    glass: HashMap<u64, (u64, u32, u32, ID2D1Bitmap)>,
}

impl SurfaceBitmapCache {
    pub fn clear(&mut self) {
        self.icons.clear();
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
        if let Some((g, w, h, bmp)) = self.glass.get(&surface_id)
            && *g == generation
            && *w == width
            && *h == height
        {
            return Some(bmp.clone());
        }
        let bmp = crate::glass_renderer::upload_glass_bitmap(rt, width, height, pixels).ok()?;
        self.glass.insert(surface_id, (generation, width, height, bmp.clone()));
        Some(bmp)
    }

    pub fn get_or_upload_icon(
        &mut self,
        rt: &ID2D1RenderTarget,
        key: u64,
        icon: &IconBitmap,
    ) -> Option<ID2D1Bitmap> {
        if let Some(bmp) = self.icons.get(&key) {
            return Some(bmp.clone());
        }
        if self.icons.len() >= 96 {
            self.icons.clear();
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
        self.icons.insert(key, bmp.clone());
        Some(bmp)
    }
}

/// Per-pixel transparent native render surface for any iDock HWND.
/// - Hardware mode: DirectComposition + DXGI premultiplied flip swapchain + Direct2D 1.1 context.
/// - Low-memory mode: 32bpp DIB + shared `ID2D1DCRenderTarget` + `UpdateLayeredWindow`.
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
        self.width = width;
        self.height = height;

        if dev.hardware {
            self.ensure_hardware(dev, width, height)
        } else {
            self.ensure_software(dev, width, height)
        }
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
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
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

    fn ensure_software(&mut self, _dev: &GraphicsDevice, width: u32, height: u32) -> Result<()> {
        self.software = None;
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
        let bitmap = unsafe {
            CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut raw_bits, None, 0)?
        };
        let original = unsafe { SelectObject(dc, HGDIOBJ(bitmap.0)) };

        self.software = Some(SoftwareTarget {
            dc,
            bitmap,
            original,
            _bits: raw_bits.cast::<u8>(),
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
    pub fn paint_cached<F>(&mut self, dev: &GraphicsDevice, width: u32, height: u32, draw: F) -> Result<()>
    where
        F: FnOnce(&ID2D1RenderTarget, &mut SurfaceBitmapCache),
    {
        self.ensure_size(dev, width, height)?;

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
                let _ = hw.swap_chain.Present(0, windows::Win32::Graphics::Dxgi::DXGI_PRESENT(0));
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
                shared_rt.BindDC(sw.dc, &rect)?;
                shared_rt.SetDpi(self.dpi, self.dpi);
                let rt: ID2D1RenderTarget = shared_rt.cast()?;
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
                let _ = UpdateLayeredWindow(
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
    let bitmap = unsafe {
        CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut raw_bits, None, 0)?
    };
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
            let slice = std::slice::from_raw_parts(raw_bits.cast::<u8>(), (width * height * 4) as usize);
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
