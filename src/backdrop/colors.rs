// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from BlurDefaults.kt and BackdropEffects.kt (Apache-2.0).

use crate::{GlassColorBlendMode, GlassMaterial, GlassMaterialLayer, GlassMaterialRequest};
use egui::Color32;

/// Miuix texture blur defaults. Radius values are in logical points.
pub struct BlurDefaults;

impl BlurDefaults {
    pub const BLUR_RADIUS: f32 = 20.;
    pub const MAX_BLUR_RADIUS: f32 = 100.;
    pub const NOISE_COEFFICIENT: f32 = GlassMaterialRequest::DEFAULT_NOISE_COEFFICIENT;
    pub const PROGRESSIVE_NOISE_COEFFICIENT: f32 = 0.;
}

/// Miuix blur shader IDs. Standard modes operate on premultiplied sRGB.
/// Extended modes (100 and above) use straight color internally.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BlurBlendMode {
    Clear = 0,
    Src = 1,
    Dst = 2,
    #[default]
    SrcOver = 3,
    DstOver = 4,
    SrcIn = 5,
    DstIn = 6,
    SrcOut = 7,
    DstOut = 8,
    SrcAtop = 9,
    DstAtop = 10,
    Xor = 11,
    Plus = 12,
    Modulate = 13,
    Screen = 14,
    Overlay = 15,
    Darken = 16,
    Lighten = 17,
    ColorDodge = 18,
    ColorBurn = 19,
    HardLight = 20,
    SoftLight = 21,
    Difference = 22,
    Exclusion = 23,
    Multiply = 24,
    Hue = 25,
    Saturation = 26,
    Color = 27,
    Luminosity = 28,
    LinearLight = 100,
    LinearLightWithGreyscale = 101,
    MiDifference = 102,
    LabLightenWithGreyscale = 103,
    LabDarkenWithGreyscale = 105,
    /// Red and green set the low and high endpoints of the Lab lightness curve.
    Lab = 106,
    LinearLightLab = 107,
    MiColorDodge = 118,
    MiColorBurn = 119,
    PlusDarker = 120,
    PlusLighter = 121,
    /// The backdrop's red channel modulates the mask.
    AlphaBlend = 200,
    /// Uses [BlurColors::saturation] at this point in the layer sequence.
    MiSaturation = 201,
    /// Uses [BlurColors::brightness] at this point in the layer sequence.
    MiBrightness = 202,
    /// Miuix sets the luminance curve amount to zero, leaving the input unchanged.
    MiLuminance = 203,
}

/// One blend layer, stored as straight sRGBA bytes to preserve low-alpha hues.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct BlendColorEntry {
    pub srgba: [u8; 4],
    pub mode: BlurBlendMode,
}

impl BlendColorEntry {
    pub fn new(color: Color32, mode: BlurBlendMode) -> Self {
        Self {
            srgba: color.to_srgba_unmultiplied(),
            mode,
        }
    }

    /// Read a Compose 0xAARRGGBB color without a round trip through Color32.
    pub const fn from_argb(argb: u32, mode: BlurBlendMode) -> Self {
        let [a, r, g, b] = argb.to_be_bytes();
        Self {
            srgba: [r, g, b, a],
            mode,
        }
    }

    /// The layerColors uniform, normalized and premultiplied as in Miuix.
    pub fn premultiplied_srgba(self) -> [f32; 4] {
        let [r, g, b, a] = self.srgba.map(|v| f32::from(v) / 255.);
        [r * a, g * a, b * a, a]
    }
}

impl From<Color32> for BlendColorEntry {
    fn from(color: Color32) -> Self {
        Self::new(color, BlurBlendMode::SrcOver)
    }
}

impl From<GlassMaterialLayer> for BlendColorEntry {
    fn from(layer: GlassMaterialLayer) -> Self {
        use GlassColorBlendMode as Glass;
        let mode = match layer.mode {
            Glass::SrcOver => BlurBlendMode::SrcOver,
            Glass::PlusDarker => BlurBlendMode::PlusDarker,
            Glass::PlusLighter => BlurBlendMode::PlusLighter,
            Glass::SoftLight => BlurBlendMode::SoftLight,
            Glass::HardLight => BlurBlendMode::HardLight,
            Glass::Overlay => BlurBlendMode::Overlay,
            Glass::Luminosity => BlurBlendMode::Luminosity,
            Glass::ColorDodge => BlurBlendMode::ColorDodge,
            Glass::ColorBurn => BlurBlendMode::ColorBurn,
        };
        Self {
            srgba: layer.srgba,
            mode,
        }
    }
}

/// An ordered snapshot of the layers for one shader pass, plus its color controls.
/// The first eight entries fit inline. Extra entries are ignored, as in Miuix.
/// Use [super::BackdropEffects::blend_colors] for just the blend pass, or
/// [super::BackdropEffects::texture_blur] for controls, blur, layers and dither.
///
/// ```
/// use miuix::{BackdropEffects, BlendColorEntry, BlurBlendMode, BlurColors, BlurDefaults};
/// let colors = BlurColors::new([
///     BlendColorEntry::from_argb(0x991c1c1c, BlurBlendMode::Overlay),
///     BlendColorEntry::from_argb(0x802b2b2b, BlurBlendMode::SoftLight),
/// ]).with_controls(0.1, 1.0, 1.2);
/// let effects = BackdropEffects::new().texture_blur(
///     egui::Vec2::splat(BlurDefaults::BLUR_RADIUS),
///     BlurDefaults::NOISE_COEFFICIENT,
///     colors,
/// );
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlurColors {
    layers: [BlendColorEntry; Self::MAX_LAYERS],
    count: u8,
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
}

impl Default for BlurColors {
    fn default() -> Self {
        Self {
            layers: [BlendColorEntry::default(); Self::MAX_LAYERS],
            count: 0,
            brightness: 0.,
            contrast: 1.,
            saturation: 1.,
        }
    }
}

impl BlurColors {
    pub const MAX_LAYERS: usize = 8;

    pub fn new(layers: impl IntoIterator<Item = BlendColorEntry>) -> Self {
        let mut colors = Self::default();
        for (slot, entry) in colors.layers.iter_mut().zip(layers) {
            *slot = entry;
            colors.count += 1;
        }
        colors
    }

    /// Closest to the backdrop first.
    pub fn layers(&self) -> &[BlendColorEntry] {
        &self.layers[..self.count as usize]
    }

    #[must_use]
    pub fn with_controls(mut self, brightness: f32, contrast: f32, saturation: f32) -> Self {
        self.brightness = brightness;
        self.contrast = contrast;
        self.saturation = saturation;
        self.checked()
    }

    pub(super) fn checked(mut self) -> Self {
        self.brightness = if self.brightness.is_finite() {
            self.brightness.clamp(-1., 1.)
        } else {
            0.
        };
        if !self.contrast.is_finite() {
            self.contrast = 1.;
        }
        if !self.saturation.is_finite() {
            self.saturation = 1.;
        }
        self
    }
}

/// Reuse glass palette bytes and ordering with the blur shader's alpha rules.
/// The material radius remains independent of the palette.
impl From<GlassMaterial> for BlurColors {
    fn from(material: GlassMaterial) -> Self {
        Self::new(material.layers().map(BlendColorEntry::from))
    }
}
