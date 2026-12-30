//! App-private fonts. DirectWrite copies the bytes and handles missing scripts via
//! its locale-aware system fallback. No file extraction or system registration.
use windows::Win32::Graphics::DirectWrite::*;
use windows_core::{Interface, Result};

pub const FAMILY: &str = "Inter";
const INTER: &[u8] = include_bytes!("../fonts/inter/Inter.ttf");

struct Registration {
    factory: IDWriteFactory5,
    loader: IDWriteInMemoryFontFileLoader,
}

impl Drop for Registration {
    fn drop(&mut self) {
        unsafe {
            let _ = self.factory.UnregisterFontFileLoader(&self.loader);
        }
    }
}

pub struct EmbeddedFonts {
    pub collection: IDWriteFontCollection,
    _registration: Registration,
}

impl EmbeddedFonts {
    pub fn load(dwrite: &IDWriteFactory) -> Result<Self> {
        let factory: IDWriteFactory5 = dwrite.cast()?;
        unsafe {
            let loader = factory.CreateInMemoryFontFileLoader()?;
            factory.RegisterFontFileLoader(&loader)?;
            let registration = Registration { factory, loader };
            let file = registration.loader.CreateInMemoryFontFileReference(
                dwrite,
                INTER.as_ptr().cast(),
                INTER.len() as u32,
                None,
            )?;
            let builder = registration.factory.CreateFontSetBuilder()?;
            builder.AddFontFile(&file)?;
            let set = builder.CreateFontSet()?;
            let collection = registration
                .factory
                .CreateFontCollectionFromFontSet(&set)?
                .cast()?;
            Ok(Self {
                collection,
                _registration: registration,
            })
        }
    }
}

pub fn optical_size(format: &IDWriteTextFormat) {
    if let Ok(format) = format.cast::<IDWriteTextFormat3>() {
        unsafe {
            let _ = format.SetAutomaticFontAxes(DWRITE_AUTOMATIC_FONT_AXES_OPTICAL_SIZE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::{FontFace, FontWeight, GraphicsDevice};

    #[test]
    fn inter_is_embedded_for_every_text_role() -> Result<()> {
        let dev = GraphicsDevice::new(true)?;
        for (role, weight, expected) in [
            (FontFace::Timer, FontWeight::Light, 300),
            (FontFace::Ui, FontWeight::Normal, 400),
            (FontFace::Ui, FontWeight::Medium, 500),
            (FontFace::Badge, FontWeight::SemiBold, 600),
            (FontFace::Ui, FontWeight::Bold, 700),
        ] {
            let fmt = dev.text_format(
                role,
                14.,
                weight,
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            )?;
            unsafe {
                let mut name = [0; 64];
                fmt.GetFontFamilyName(&mut name)?;
                assert_eq!(
                    String::from_utf16_lossy(&name[..fmt.GetFontFamilyNameLength() as usize]),
                    FAMILY
                );
                let fonts = fmt.GetFontCollection()?;
                assert_eq!(fonts.GetFontFamilyCount(), 1);
                let face = fonts.GetFontFamily(0)?.GetFirstMatchingFont(
                    fmt.GetFontWeight(),
                    DWRITE_FONT_STRETCH_NORMAL,
                    DWRITE_FONT_STYLE_NORMAL,
                )?;
                assert_eq!(face.GetWeight().0, expected);
            }
        }
        Ok(())
    }
}
