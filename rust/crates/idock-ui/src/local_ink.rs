use idock_glass::contrast::{LOCAL_DARK_INK, LOCAL_LIGHT_INK, sample_local_dark};
use idock_glass::palette::Rgba;
use std::{collections::HashMap, sync::Arc};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

pub(crate) struct Background {
    pub id: u64,
    pub pixels: Arc<idock_glass::buffers::FramePixels>,
    pub width: u32,
    pub height: u32,
    pub bounds: D2D_RECT_F,
}

#[derive(Default)]
pub(crate) struct LocalInk {
    pub background: Option<Background>,
    history: HashMap<(u64, i32, i32), bool>,
}

impl LocalInk {
    pub fn resolve(&mut self, r: D2D_RECT_F, fallback: Rgba) -> Rgba {
        let Some(bg) = &self.background else {
            return fallback;
        };
        // Leave colored accents and warning text intact.
        if fallback.r.abs_diff(fallback.b) > 32 || fallback.r.abs_diff(fallback.g) > 32 {
            return fallback;
        }
        let b = bg.bounds;
        let x = (r.left + r.right) * 0.5 - b.left;
        let y = (r.top + r.bottom) * 0.5 - b.top;
        let key = (bg.id, x.round() as i32, y.round() as i32);
        let dark = sample_local_dark(
            &bg.pixels,
            bg.width as usize,
            bg.height as usize,
            (b.right - b.left) as f64,
            (b.bottom - b.top) as f64,
            x as f64,
            y as f64,
            (r.right - r.left) as f64,
            (r.bottom - r.top) as f64,
            self.history.get(&key).copied(),
        );
        if self.history.len() >= 1024 {
            self.history.clear();
        }
        self.history.insert(key, dark);
        let mut ink = if dark {
            LOCAL_DARK_INK
        } else {
            LOCAL_LIGHT_INK
        };
        ink.a = fallback.a;
        ink
    }
}

#[test]
fn popup_ink_tracks_local_changes_with_offset_and_hysteresis() {
    let mut ink = LocalInk::default();
    let bounds = D2D_RECT_F {
        left: 510.,
        top: 220.,
        right: 1410.,
        bottom: 860.,
    };
    let left = D2D_RECT_F {
        left: 550.,
        top: 240.,
        right: 650.,
        bottom: 264.,
    };
    let right = D2D_RECT_F {
        left: 1200.,
        right: 1300.,
        ..left
    };
    for (pair, expected) in [
        ([0xff000000, 0xffffffff], [LOCAL_LIGHT_INK, LOCAL_DARK_INK]),
        ([0xff797979; 2], [LOCAL_LIGHT_INK, LOCAL_DARK_INK]),
        ([0xffffffff, 0xff000000], [LOCAL_DARK_INK, LOCAL_LIGHT_INK]),
    ] {
        ink.background = Some(Background {
            id: 1004,
            pixels: Arc::new(pair.to_vec().into()),
            width: 2,
            height: 1,
            bounds,
        });
        assert_eq!([left, right].map(|r| ink.resolve(r, Rgba::WHITE)), expected);
    }
}
