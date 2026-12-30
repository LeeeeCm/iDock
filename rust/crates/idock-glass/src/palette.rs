use idock_core::preferences::Finish;

/// Unpremultiplied 8-bit sRGB color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const TRANSPARENT: Self = Self::new(0, 0, 0, 0);
    pub const WHITE: Self = Self::new(255, 255, 255, 255);
    pub const BLACK: Self = Self::new(0, 0, 0, 255);

    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub const fn from_argb(argb: u32) -> Self {
        Self {
            a: ((argb >> 24) & 0xFF) as u8,
            r: ((argb >> 16) & 0xFF) as u8,
            g: ((argb >> 8) & 0xFF) as u8,
            b: (argb & 0xFF) as u8,
        }
    }

    pub fn to_f32_rgba(self) -> [f32; 4] {
        [
            self.r as f32 / 255.0,
            self.g as f32 / 255.0,
            self.b as f32 / 255.0,
            self.a as f32 / 255.0,
        ]
    }

    pub fn lerp(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let m = |a: u8, b: u8| -> u8 { (a as f32 + (b as f32 - a as f32) * t).round() as u8 };
        Self {
            r: m(self.r, other.r),
            g: m(self.g, other.g),
            b: m(self.b, other.b),
            a: m(self.a, other.a),
        }
    }
}

/// Window-level palette matching `DockWindow.Palette`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemePalette {
    pub ink: Rgba,
    pub cutout: Rgba,
    pub accent: Rgba,
    pub hover: Rgba,
    pub selection: Rgba,
}

impl ThemePalette {
    pub const LIGHT: Self = Self {
        ink: Rgba::from_argb(0xFF25_2831),
        cutout: Rgba::from_argb(0xFFFA_FCFF),
        accent: Rgba::from_argb(0xFF68_89AD),
        hover: Rgba::from_argb(0x1022_3448),
        selection: Rgba::from_argb(0x2676_9BC3),
    };

    pub const DARK: Self = Self {
        ink: Rgba::from_argb(0xFFF6_F7F9),
        cutout: Rgba::from_argb(0xFF18_2337),
        accent: Rgba::from_argb(0xFF8D_AFD2),
        hover: Rgba::from_argb(0x14FF_FFFF),
        selection: Rgba::from_argb(0x3D9A_B8D5),
    };

    pub fn glass_ink(dark: bool, adaptive: bool) -> Self {
        if dark {
            Self {
                ink: Rgba::from_argb(if adaptive { 0xFF12_1419 } else { 0xFF25_2831 }),
                cutout: Rgba::WHITE,
                accent: Self::LIGHT.accent,
                hover: Rgba::from_argb(0x1712_1620),
                selection: Rgba::from_argb(0x2412_1620),
            }
        } else {
            Self {
                ink: Rgba::WHITE,
                cutout: Rgba::from_argb(0xFF14_151A),
                accent: Self::DARK.accent,
                hover: Rgba::from_argb(0x20FF_FFFF),
                selection: Rgba::from_argb(0x34FF_FFFF),
            }
        }
    }
}

/// Base surface fill color matching `GlassPanel.Apply`.
pub fn material_fill(finish: Finish, dense: bool, panel: bool, light_panel: bool) -> Rgba {
    match finish {
        Finish::Frost => Rgba::from_argb(if dense { 0xD5EF_F3F6 } else { 0xBFE6_EBF4 }),
        Finish::Black => Rgba::from_argb(if dense { 0xFC1B_1C1F } else { 0xFC10_1113 }),
        Finish::Clear if panel => {
            Rgba::from_argb(if light_panel { 0xF7F6_F7F9 } else { 0xF72B_2C30 })
        }
        Finish::Liquid | Finish::Clear => Rgba::TRANSPARENT,
    }
}

/// Blur radius in logical DIP matching `GlassPanel.Region`.
pub fn material_blur_dip(finish: Finish, panel: bool, flat: bool) -> f64 {
    if finish == Finish::Frost {
        19.0
    } else if panel {
        10.0
    } else if flat {
        6.0
    } else {
        4.0
    }
}

pub const FROST_TINT: Rgba = Rgba::from_argb(0xA6FF_FFFF);
pub const FROST_BORDER: Rgba = Rgba::from_argb(0xD8FF_FFFF);
pub const BLACK_BORDER: Rgba = Rgba::from_argb(0x4BFF_FFFF);
pub const GLINT_CENTER: Rgba = Rgba::new(240, 252, 255, 62);
pub const GLINT_EDGE: Rgba = Rgba::new(240, 252, 255, 0);

pub const MILK_GRADIENT: [(f32, Rgba); 3] = [
    (0.00, Rgba::from_argb(0x87FF_FFFF)),
    (0.48, Rgba::from_argb(0x1FFF_FFFF)),
    (1.00, Rgba::from_argb(0x30C4_D9F2)),
];

pub const INK_GRADIENT: [(f32, Rgba); 3] = [
    (0.00, Rgba::from_argb(0x1DFF_FFFF)),
    (0.42, Rgba::from_argb(0x08FF_FFFF)),
    (1.00, Rgba::from_argb(0x0400_0000)),
];

/// 12 concentric EvenOdd ring colors matching `GlassPanel.Shadow.cs`.
pub const SHADOW_RINGS: [Rgba; 12] = [
    Rgba::from_argb(0x080B_1120),
    Rgba::from_argb(0x070B_1120),
    Rgba::from_argb(0x070B_1120),
    Rgba::from_argb(0x060B_1120),
    Rgba::from_argb(0x050B_1120),
    Rgba::from_argb(0x050B_1120),
    Rgba::from_argb(0x040B_1120),
    Rgba::from_argb(0x030B_1120),
    Rgba::from_argb(0x020B_1120),
    Rgba::from_argb(0x020B_1120),
    Rgba::from_argb(0x010B_1120),
    Rgba::from_argb(0x010B_1120),
];
