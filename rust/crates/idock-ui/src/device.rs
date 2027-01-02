use idock_glass::palette::Rgba;
use std::cell::RefCell;
use std::collections::HashMap;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_FACTORY_OPTIONS, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateFactory,
    ID2D1DCRenderTarget, ID2D1Device, ID2D1Factory1,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device,
};
use windows::Win32::Graphics::DirectComposition::{DCompositionCreateDevice, IDCompositionDevice};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_MEDIUM,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_METRICS, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP, DWriteCreateFactory, IDWriteFactory,
    IDWriteTextFormat, IDWriteTextLayout,
};
use windows::Win32::Graphics::Dxgi::{IDXGIDevice, IDXGIFactory2};
use windows_core::{Interface, PCWSTR, Result};

use idock_win32::taskbar::wide;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FontFace {
    Timer,
    Ui,
    Symbol,
    Badge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FontWeight {
    Light,
    Normal,
    Medium,
    SemiBold,
    Bold,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct FormatKey {
    face: FontFace,
    size_tenths: u32,
    weight: FontWeight,
    wrap: bool,
    h_align: i32,
    v_align: i32,
}

/// Process-wide shared native graphics context.
/// - DirectComposition (WARP first, --gpu for hardware first): 1 `ID3D11Device` + 1 `ID2D1Device` + 1 `IDCompositionDevice` + 1 `IDWriteFactory`
///   shared across ALL monitors & popup windows.
/// - Low-memory mode (`--low-memory`): skips D3D11/DXGI/DirectComposition completely, using pure software
///   `ID2D1Factory1` + `UpdateLayeredWindow`. Capture is managed separately.
pub struct GraphicsDevice {
    pub hardware: bool,
    pub d2d_factory: ID2D1Factory1,
    pub dwrite: IDWriteFactory,
    fonts: Option<crate::fonts::EmbeddedFonts>,
    pub d3d: Option<ID3D11Device>,
    pub dxgi_factory: Option<IDXGIFactory2>,
    pub d2d_device: Option<ID2D1Device>,
    pub dcomp: Option<IDCompositionDevice>,
    pub software_dc_rt: Option<ID2D1DCRenderTarget>,
    pub(crate) ink: RefCell<crate::local_ink::LocalInk>,
    formats: RefCell<HashMap<FormatKey, IDWriteTextFormat>>,
}

impl Drop for GraphicsDevice {
    fn drop(&mut self) {
        crate::glass_renderer::clear_geometry_caches();
        self.formats.borrow_mut().clear();
    }
}

impl GraphicsDevice {
    pub fn new(low_memory: bool) -> Result<Self> {
        let options = D2D1_FACTORY_OPTIONS::default();
        let d2d_factory: ID2D1Factory1 =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, Some(&options))? };
        let dwrite: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };

        // Older DirectWrite versions can still run with the system UI family.
        let fonts = crate::fonts::EmbeddedFonts::load(&dwrite).ok();
        let make_software_rt = || -> Result<ID2D1DCRenderTarget> {
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            };
            let rt = unsafe { d2d_factory.CreateDCRenderTarget(&props)? };
            unsafe {
                rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            }
            Ok(rt)
        };

        if low_memory {
            return Ok(Self {
                hardware: false,
                software_dc_rt: Some(make_software_rt()?),
                d2d_factory,
                dwrite,
                fonts,
                d3d: None,
                dxgi_factory: None,
                d2d_device: None,
                dcomp: None,
                ink: RefCell::default(),
                formats: RefCell::new(HashMap::new()),
            });
        }

        // Keep the compositor. WARP avoids a dedicated vendor device for these small surfaces.
        let prefer_gpu = std::env::args_os().any(|s| s == "--gpu");
        match Self::init_composition(&d2d_factory, prefer_gpu)
            .or_else(|_| Self::init_composition(&d2d_factory, !prefer_gpu))
        {
            Ok((d3d, dxgi_factory, d2d_device, dcomp)) => Ok(Self {
                hardware: true,
                d2d_factory,
                dwrite,
                fonts,
                d3d: Some(d3d),
                dxgi_factory: Some(dxgi_factory),
                d2d_device: Some(d2d_device),
                dcomp: Some(dcomp),
                software_dc_rt: None,
                ink: RefCell::default(),
                formats: RefCell::new(HashMap::new()),
            }),
            Err(_) => Ok(Self {
                hardware: false,
                software_dc_rt: Some(make_software_rt()?),
                d2d_factory,
                dwrite,
                fonts,
                d3d: None,
                dxgi_factory: None,
                d2d_device: None,
                dcomp: None,
                ink: RefCell::default(),
                formats: RefCell::new(HashMap::new()),
            }),
        }
    }

    fn init_composition(
        d2d_factory: &ID2D1Factory1,
        gpu: bool,
    ) -> Result<(ID3D11Device, IDXGIFactory2, ID2D1Device, IDCompositionDevice)> {
        let feature_levels = [D3D_FEATURE_LEVEL_11_0];
        let mut d3d_device = None;
        unsafe {
            D3D11CreateDevice(
                None,
                if gpu { D3D_DRIVER_TYPE_HARDWARE } else { windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP },
                windows::Win32::Foundation::HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&feature_levels),
                D3D11_SDK_VERSION,
                Some(&mut d3d_device),
                None,
                None,
            )?;
        }
        let d3d = d3d_device.unwrap();
        let dxgi_device: IDXGIDevice = d3d.cast()?;
        let adapter = unsafe { dxgi_device.GetAdapter()? };
        let dxgi_factory: IDXGIFactory2 = unsafe { adapter.GetParent()? };
        let d2d_device = unsafe { d2d_factory.CreateDevice(&dxgi_device)? };
        let dcomp: IDCompositionDevice = unsafe { DCompositionCreateDevice(&dxgi_device)? };
        Ok((d3d, dxgi_factory, d2d_device, dcomp))
    }

    // Release unused driver scratch only after popup targets have been detached.
    // The active Dock, bars and island keep their swap chains and bitmaps.
    pub(crate) fn release_unused_targets(&self) {
        unsafe {
            if let Some(device) = &self.d2d_device {
                device.ClearResources(0);
            }
            if let Some(d3d) = &self.d3d
                && let Ok(dxgi) = d3d.cast::<windows::Win32::Graphics::Dxgi::IDXGIDevice3>()
            {
                dxgi.Trim();
            }
        }
    }

    pub fn text_format(
        &self,
        face: FontFace,
        size: f32,
        weight: FontWeight,
        wrap: bool,
        h_align: DWRITE_TEXT_ALIGNMENT,
        v_align: DWRITE_PARAGRAPH_ALIGNMENT,
    ) -> Result<IDWriteTextFormat> {
        let key = FormatKey {
            face,
            size_tenths: (size * 10.0).round().max(10.0) as u32,
            weight,
            wrap,
            h_align: h_align.0,
            v_align: v_align.0,
        };
        if let Some(existing) = self.formats.borrow().get(&key) {
            return Ok(existing.clone());
        }
        let (family_name, collection) = match (face, self.fonts.as_ref()) {
            (FontFace::Symbol, _) => ("Segoe MDL2 Assets", None),
            (_, Some(fonts)) => (crate::fonts::FAMILY, Some(&fonts.collection)),
            (FontFace::Timer, None) => ("Segoe UI Variable Display", None),
            _ => ("Segoe UI Variable Text", None),
        };
        let dw_weight: DWRITE_FONT_WEIGHT = match weight {
            FontWeight::Light => windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT_LIGHT,
            FontWeight::Normal => DWRITE_FONT_WEIGHT_NORMAL,
            FontWeight::Medium => DWRITE_FONT_WEIGHT_MEDIUM,
            FontWeight::SemiBold => DWRITE_FONT_WEIGHT_SEMI_BOLD,
            FontWeight::Bold => DWRITE_FONT_WEIGHT_BOLD,
        };
        let family_w = wide(family_name);
        let locale_w = wide("zh-CN");
        let fmt = unsafe {
            let f = self.dwrite.CreateTextFormat(
                PCWSTR(family_w.as_ptr()),
                collection,
                dw_weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                PCWSTR(locale_w.as_ptr()),
            )?;
            if collection.is_some() {
                crate::fonts::optical_size(&f);
            }
            f.SetTextAlignment(h_align)?;
            f.SetParagraphAlignment(v_align)?;
            f.SetWordWrapping(if wrap {
                DWRITE_WORD_WRAPPING_WRAP
            } else {
                DWRITE_WORD_WRAPPING_NO_WRAP
            })?;
            let ellipsis = self.dwrite.CreateEllipsisTrimmingSign(&f)?;
            let trimming = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                delimiter: 0,
                delimiterCount: 0,
            };
            f.SetTrimming(&trimming, &ellipsis)?;
            f
        };
        self.formats.borrow_mut().insert(key, fmt.clone());
        Ok(fmt)
    }

    pub fn ui_format(&self, size: f32, weight: FontWeight) -> Result<IDWriteTextFormat> {
        self.text_format(
            FontFace::Ui,
            size,
            weight,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        )
    }

    pub fn measure_text(&self, text: &str, format: &IDWriteTextFormat, max_w: f32, max_h: f32) -> (f32, f32) {
        let wide_text: Vec<u16> = text.encode_utf16().collect();
        let Ok(layout) = (unsafe {
            self.dwrite
                .CreateTextLayout(&wide_text, format, max_w, max_h)
        }) else {
            return (0.0, 0.0);
        };
        let mut metrics = DWRITE_TEXT_METRICS::default();
        if unsafe { layout.GetMetrics(&mut metrics) }.is_ok() {
            (metrics.widthIncludingTrailingWhitespace, metrics.height)
        } else {
            (0.0, 0.0)
        }
    }

    pub fn create_text_layout(
        &self,
        text: &str,
        format: &IDWriteTextFormat,
        max_w: f32,
        max_h: f32,
    ) -> Result<IDWriteTextLayout> {
        let wide_text: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            self.dwrite
                .CreateTextLayout(&wide_text, format, max_w, max_h)
        }
    }
}

#[inline]
pub fn d2d_color(c: Rgba) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: c.r as f32 / 255.0,
        g: c.g as f32 / 255.0,
        b: c.b as f32 / 255.0,
        a: c.a as f32 / 255.0,
    }
}

#[inline]
pub const fn pt(x: f32, y: f32) -> windows_numerics::Vector2 {
    windows_numerics::Vector2 { X: x, Y: y }
}
