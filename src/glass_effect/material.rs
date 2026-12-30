// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from GlassMaterial.kt, GlassMaterials.kt, GlassUniforms.kt and GlassShader.kt (Apache-2.0).

#[cfg(test)]
mod preset_tests;

use super::GlassColorLayer;
use egui::Color32;

/// Operation on straight sRGB channels. The discriminants match the shader's
/// `in_blendMode` uniform in GlassUniforms.kt.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum GlassColorBlendMode {
    SrcOver = 0,
    PlusDarker = 1,
    PlusLighter = 2,
    SoftLight = 3,
    HardLight = 4,
    Overlay = 5,
    Luminosity = 6,
    ColorDodge = 7,
    ColorBurn = 8,
}

/// A material layer in straight sRGBA. Keeping the original bytes avoids
/// losing the hue of low-opacity layers to premultiplication.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GlassMaterialLayer {
    pub srgba: [u8; 4],
    pub mode: GlassColorBlendMode,
}

impl GlassMaterialLayer {
    pub fn new(color: Color32, mode: GlassColorBlendMode) -> Self {
        Self {
            srgba: color.to_srgba_unmultiplied(),
            mode,
        }
    }

    /// Accept the same 0xAARRGGBB constants as Compose.
    pub const fn from_argb(argb: u32, mode: GlassColorBlendMode) -> Self {
        let [a, r, g, b] = argb.to_be_bytes();
        Self {
            srgba: [r, g, b, a],
            mode,
        }
    }

    /// The two fixed-function operations available on an opaque, already
    /// blurred texture. Other modes need access to each backdrop pixel.
    pub fn egui_layer(self) -> Option<GlassColorLayer> {
        let [r, g, b, a] = self.srgba;
        let color = Color32::from_rgba_unmultiplied(r, g, b, a);
        match self.mode {
            GlassColorBlendMode::SrcOver => Some(GlassColorLayer::SrcOver(color)),
            GlassColorBlendMode::PlusLighter => Some(GlassColorLayer::PlusLighter(color)),
            _ => None,
        }
    }

    fn uniform(self, alpha: f32) -> [f32; 4] {
        let [r, g, b, a] = self.srgba.map(|v| f32::from(v) / 255.0);
        let opacity = if alpha.is_nan() {
            0.0
        } else {
            alpha.clamp(0.0, 1.0)
        };
        [r, g, b, a * opacity]
    }
}

/// Blur radius in logical points and one to three consecutive color layers.
/// Use [super::GlassEffect::material_with] to supply a material renderer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassMaterial {
    pub blur_radius: f32,
    layers: [Option<GlassMaterialLayer>; 3],
}

impl GlassMaterial {
    pub const fn new(blur_radius: f32, first: GlassMaterialLayer) -> Self {
        Self {
            blur_radius,
            layers: [Some(first), None, None],
        }
    }

    /// Replace all layers above the first. A third always requires a second.
    #[must_use]
    pub const fn with_overlays(
        mut self,
        second: GlassMaterialLayer,
        third: Option<GlassMaterialLayer>,
    ) -> Self {
        self.layers[1] = Some(second);
        self.layers[2] = third;
        self
    }

    /// Nearest the backdrop first.
    pub fn layers(self) -> impl Iterator<Item = GlassMaterialLayer> {
        self.layers.into_iter().flatten()
    }

    /// Add two blur variances for a single capture behind overlapping panels.
    /// The underlay's colors are supplied separately to the effect.
    #[must_use]
    pub fn with_underlay_blur(mut self, underlay: Self) -> Self {
        self.blur_radius = self.blur_radius.hypot(underlay.blur_radius);
        self
    }

    /// The upstream radius limit applies in points, before display scaling.
    pub fn blur_radius_px(self, pixels_per_point: f32) -> f32 {
        if self.blur_radius.is_nan() || !pixels_per_point.is_finite() {
            return 0.0;
        }
        self.blur_radius.clamp(0.0, 100.0) * pixels_per_point.max(0.0)
    }

    /// `in_blend0`, `in_blend1`, `in_blend2`, then `in_blendMode` (three
    /// mode IDs and a layer count). Unused slots are cleared on every call.
    pub fn shader_uniforms(self, alpha: f32) -> [[f32; 4]; 4] {
        let mut uniforms = [[0.0; 4]; 4];
        for (i, layer) in self.layers().enumerate() {
            uniforms[i] = layer.uniform(alpha);
            uniforms[3][i] = layer.mode as u8 as f32;
            uniforms[3][3] += 1.0;
        }
        uniforms
    }

    /// Apply just the ordered colors to one blurred pixel. The surface alpha
    /// scales each layer independently and preserves the backdrop's coverage.
    pub fn blend(self, backdrop: Color32, alpha: f32) -> Color32 {
        map_rgb(backdrop, |rgb| self.blend_rgb(rgb, alpha))
    }

    fn blend_rgb(self, mut rgb: [f32; 3], alpha: f32) -> [f32; 3] {
        for layer in self.layers() {
            let [r, g, b, a] = layer.uniform(alpha);
            rgb = layer.mode.blend(rgb, [r, g, b], a);
        }
        rgb
    }

    pub const fn pured_thin_glass(dark: bool) -> Self {
        use GlassColorBlendMode::*;
        use GlassMaterialLayer as Layer;
        if dark {
            Self::new(20.0, Layer::from_argb(0x1a000000, PlusDarker)).with_overlays(
                Layer::from_argb(0x66565656, Luminosity),
                Some(Layer::from_argb(0x993f3f3f, Overlay)),
            )
        } else {
            Self::new(20.0, Layer::from_argb(0x05000000, PlusDarker)).with_overlays(
                Layer::from_argb(0x99ffffff, SoftLight),
                Some(Layer::from_argb(0x66ffffff, HardLight)),
            )
        }
    }

    pub const fn popup_view_glass(dark: bool) -> Self {
        use GlassColorBlendMode::*;
        use GlassMaterialLayer as Layer;
        if dark {
            Self::new(60.0, Layer::from_argb(0x1a000000, PlusDarker)).with_overlays(
                Layer::from_argb(0x996c6c6c, Luminosity),
                Some(Layer::from_argb(0x99060606, SoftLight)),
            )
        } else {
            Self::new(60.0, Layer::from_argb(0x05000000, PlusDarker)).with_overlays(
                Layer::from_argb(0x99ffffff, SoftLight),
                Some(Layer::from_argb(0x99ffffff, HardLight)),
            )
        }
    }

    pub const fn dialog_glass(dark: bool) -> Self {
        Self::popup_view_glass(dark)
    }

    pub const fn action_bar_mask(dark: bool) -> Self {
        use GlassColorBlendMode::*;
        use GlassMaterialLayer as Layer;
        if dark {
            Self::new(60.0, Layer::from_argb(0x75000000, ColorBurn))
                .with_overlays(Layer::from_argb(0x52000000, SrcOver), None)
        } else {
            Self::new(40.0, Layer::from_argb(0x33f9f9f9, Overlay))
                .with_overlays(Layer::from_argb(0xb3ffffff, HardLight), None)
        }
    }
}

// GlassColorBlend.kt specializes common stacks to limit shader branching.
// CPU replay can keep all six layers on the stack and quantize just once.
pub(super) struct ColorPass {
    layers: [(GlassColorBlendMode, [f32; 4]); 6],
    count: usize,
}

impl ColorPass {
    pub(super) fn new(
        underlay: Option<GlassMaterial>,
        material: GlassMaterial,
        alpha: f32,
    ) -> Self {
        let mut pass = Self {
            layers: [(GlassColorBlendMode::SrcOver, [0.0; 4]); 6],
            count: 0,
        };
        let mut leading_clip = false;
        for (material, opacity) in [(underlay, 1.0), (Some(material), alpha)] {
            let Some(material) = material else { continue };
            for layer in material.layers() {
                let uniform = layer.uniform(opacity);
                if uniform[3] == 0.0 {
                    // Even a transparent first layer clamps extended input
                    // before the next blend. Later layers are already bounded.
                    leading_clip = pass.count == 0;
                    continue;
                }
                if leading_clip {
                    // Keep just one zero-alpha SrcOver in the initial slot.
                    // A fully transparent placeholder still needs no pass.
                    pass.count = 1;
                    leading_clip = false;
                }
                pass.layers[pass.count] = (layer.mode, uniform);
                pass.count += 1;
            }
        }
        pass
    }

    pub(super) fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub(super) fn apply(&self, mut rgb: [f32; 3]) -> [f32; 3] {
        for &(mode, [r, g, b, amount]) in &self.layers[..self.count] {
            rgb = mode.blend(rgb, [r, g, b], amount);
        }
        rgb
    }
}

// Only quantize when returning to egui, including for translucent pixels.
pub(super) fn map_rgb(color: Color32, f: impl FnOnce([f32; 3]) -> [f32; 3]) -> Color32 {
    let [r, g, b, a] = color.to_array();
    if a == 0 {
        return color;
    }
    let rgb = [r, g, b].map(|v| f32::from(v) / f32::from(a));
    let [r, g, b] = f(rgb).map(|v| (v.clamp(0.0, 1.0) * f32::from(a)).round() as u8);
    Color32::from_rgba_premultiplied(r, g, b, a)
}

impl GlassColorBlendMode {
    fn blend(self, dst: [f32; 3], src: [f32; 3], alpha: f32) -> [f32; 3] {
        use GlassColorBlendMode::*;
        let source = if self == Luminosity {
            set_luminosity(dst, luminance(src))
        } else {
            src
        };
        std::array::from_fn(|i| {
            let (d, s) = (dst[i], source[i]);
            let blended = match self {
                SrcOver | Luminosity => s,
                PlusDarker => return (d - alpha * (1.0 - s)).clamp(0.0, 1.0),
                PlusLighter => return (d + alpha * s).clamp(0.0, 1.0),
                SoftLight if s <= 0.5 => d - (1.0 - 2.0 * s) * d * (1.0 - d),
                SoftLight => {
                    let dd = if d <= 0.25 {
                        ((16.0 * d - 12.0) * d + 4.0) * d
                    } else {
                        d.sqrt()
                    };
                    d + (2.0 * s - 1.0) * (dd - d)
                }
                HardLight if s <= 0.5 => 2.0 * s * d,
                Overlay if d <= 0.5 => 2.0 * d * s,
                HardLight | Overlay => 1.0 - 2.0 * (1.0 - s) * (1.0 - d),
                ColorDodge => (d / (1.0 - s).max(0.0001)).min(1.0),
                ColorBurn => 1.0 - ((1.0 - d) / s.max(0.0001)).min(1.0),
            };
            (d + (blended - d) * alpha).clamp(0.0, 1.0)
        })
    }
}

fn luminance([r, g, b]: [f32; 3]) -> f32 {
    0.3 * r + 0.59 * g + 0.11 * b
}

// Clip toward the new neutral gray to retain luminance at the gamut boundary.
fn set_luminosity(rgb: [f32; 3], target: f32) -> [f32; 3] {
    let shift = target - luminance(rgb);
    let mut c = rgb.map(|v| v + shift);
    let l = luminance(c);
    let [r, g, b] = c;
    let low = r.min(g).min(b);
    let high = r.max(g).max(b);
    if low < 0.0 {
        c = c.map(|v| l + (v - l) * l / (l - low).max(0.0001));
    }
    if high > 1.0 {
        c = c.map(|v| l + (v - l) * (1.0 - l) / (high - l).max(0.0001));
    }
    c
}

#[test]
fn prepared_pass_matches_both_ordered_materials_during_a_fade() {
    for dark in [false, true] {
        let underlay = GlassMaterial::pured_thin_glass(dark);
        let primary = GlassMaterial::popup_view_glass(!dark);
        for alpha in [0.0, 0.25, 0.875, 1.0] {
            let pass = ColorPass::new(Some(underlay), primary, alpha);
            for rgb in [[0.0; 3], [1.0; 3], [0.12, 0.88, 0.37], [0.99, 0.01, 0.64]] {
                let base = underlay.blend_rgb(rgb, 1.0);
                assert_eq!(pass.apply(rgb), primary.blend_rgb(base, alpha));
            }
        }
    }
}

#[test]
fn only_a_leading_transparent_layer_clamps_before_the_first_visible_blend() {
    use GlassColorBlendMode::*;
    let transparent = GlassMaterialLayer::from_argb(0, SrcOver);
    let black = GlassMaterialLayer::from_argb(0x80000000, SrcOver);
    let surface = GlassMaterial::new(0., black);
    let clear = GlassMaterial::new(0., transparent);
    // An additive contribution raised red above coverage. With no preceding
    // layer it stays extended until after the black tint has been mixed.
    let input = Color32::from_rgba_premultiplied(192, 64, 32, 128);
    let render = |underlay, material| {
        let pass = ColorPass::new(underlay, material, 1.);
        map_rgb(input, |rgb| pass.apply(rgb)).to_array()
    };
    assert_eq!(render(None, surface), [96, 32, 16, 128]);
    assert_eq!(
        render(None, surface.with_overlays(transparent, None)),
        [96, 32, 16, 128]
    );
    assert_eq!(render(Some(clear), surface), [64, 32, 16, 128]);
    let prefixed = clear.with_overlays(transparent, Some(black));
    assert_eq!(render(None, prefixed), prefixed.blend(input, 1.).to_array());
    assert_eq!(render(None, prefixed), [64, 32, 16, 128]);
    assert!(ColorPass::new(None, clear, 1.).is_empty());
}

#[test]
fn prepared_six_layer_stack_clamps_once_for_any_zero_strength_prefix() {
    use GlassColorBlendMode::*;
    let layer = GlassMaterialLayer::from_argb;
    let surface = GlassMaterial::new(0., layer(0x700c0400, SoftLight)).with_overlays(
        layer(0x4a7040de, Luminosity),
        Some(layer(0xb38f0557, Overlay)),
    );
    for mode in [
        SrcOver,
        PlusDarker,
        PlusLighter,
        SoftLight,
        HardLight,
        Overlay,
        Luminosity,
        ColorDodge,
        ColorBurn,
    ] {
        let base = GlassMaterial::new(0., layer(0x00123456, mode)).with_overlays(
            layer(0x702334ef, PlusDarker),
            Some(layer(0xa0c0e0a0, HardLight)),
        );
        let pass = ColorPass::new(Some(base), surface, 0.63);
        for rgb in [[1.5, 0.5, 0.25], [0.1, 1.25, 8.], [0.9, 0.5, 0.2]] {
            let expected = surface.blend_rgb(base.blend_rgb(rgb, 1.), 0.63);
            assert_eq!(pass.apply(rgb), expected, "{mode:?}, {rgb:?}");
        }
    }
}
