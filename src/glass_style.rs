// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from GlassStyle.kt and GlassDefaults.kt (Apache-2.0).

//! Optical parameters for glass shading. Pixel distances use the source
//! density of the presets. Multiply them by pixels per point divided by
//! [GlassDefaults::SOURCE_DENSITY] when supplying physical shader coordinates.
//!
//! ```
//! use miuix::glass_style::{GlassDefaults, GlassStyles};
//!
//! let mut style = GlassDefaults::style(true);
//! style.inner.tint = GlassStyles::TINT_BLUE.inner.tint;
//! style.inner.tint_strength = 0.25;
//! ```

use egui::Color32;

mod presets;
#[cfg(test)]
mod tests;

/// The optical properties of a glass surface, including both blur radii.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassStyle {
    pub blend: GlassBlend,
    pub inner: GlassInner,
    pub edge: GlassEdge,
    pub reflect: GlassReflect,
    pub light: GlassLight,
    pub refract: GlassRefract,
    pub background: GlassBackground,
    pub blur: GlassBlur,
}

impl Default for GlassStyle {
    fn default() -> Self {
        GlassDefaults::STYLE
    }
}

/// Luminance curve and color adjustment of the refracted backdrop.
/// Evaluate the curve as `((curve_a * l + curve_b) * l + curve_c) * l + curve_d`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassBlend {
    pub curve_a: f32,
    pub curve_b: f32,
    pub curve_c: f32,
    pub curve_d: f32,
    /// Zero leaves the original luminance intact.
    pub amount: f32,
    pub saturation: f32,
    pub brightness: f32,
    /// Strength of shadow compression toward near-black violet.
    pub darker: f32,
    pub darker_start: f32,
    pub darker_end: f32,
}

/// Tint, glow and opacity of the glass body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassInner {
    /// Additive glow along the lower edge.
    pub bottom: f32,
    /// The shader reads RGB and uses [Self::tint_strength] for the amount.
    pub tint: Color32,
    /// Values above one are valid.
    pub tint_strength: f32,
    /// Amount of white mixed into the wide blur before tinting.
    pub color_white: f32,
    /// Amount of the finished glass color mixed into the refracted backdrop.
    pub color_mix: f32,
    /// Final gamma exponent.
    pub color_pow: f32,
    pub alpha: f32,
}

/// Rim geometry. All distances are in source pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassEdge {
    pub width: f32,
    /// Larger exponents keep the surface flat farther into the rim.
    pub pow: f32,
    pub thickness: f32,
    pub reflect_offset: f32,
}

/// Contribution of the reflected ray at the silhouette.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassReflect {
    pub lighten: f32,
    pub strength: f32,
}

/// Directional lights. The second light reverses the main light's X and Y.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassLight {
    pub direction_x: f32,
    pub direction_y: f32,
    pub direction_z: f32,
    pub intensity: f32,
    pub opposite_intensity: f32,
    /// Angular falloff as a multiple of π.
    pub angle_range: f32,
}

/// Index of refraction. A value of one leaves the ray straight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassRefract {
    pub ior: f32,
}

/// Color adjustments for the wide blur.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassBackground {
    pub saturation: f32,
    pub brightness: f32,
    /// The shader applies a minimum exponent of 0.5.
    pub burn: f32,
    /// At one, the surface uses a flat tint without shading.
    pub un_shade: f32,
}

/// Blur radii in source pixels. The smaller blur feeds refraction and the
/// wider blur contributes the ambient color.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassBlur {
    pub small: f32,
    pub big: f32,
}

/// Built-in common, bionic and tinted glass presets.
pub struct GlassStyles;

impl GlassStyles {
    pub const fn for_theme(is_dark: bool, light: GlassStyle, dark: GlassStyle) -> GlassStyle {
        if is_dark { dark } else { light }
    }
}

/// Default geometry, noise and style for glass surfaces.
pub struct GlassDefaults;

impl GlassDefaults {
    /// Corner radius in logical points.
    pub const CORNER_RADIUS: f32 = 24.0;
    pub const EXTENSION: f32 = crate::geometry::DEFAULT_EXTENSION;
    /// Pixels per logical point at which Miuix specifies glass distances.
    pub const SOURCE_DENSITY: f32 = 3.0;
    pub const NOISE_COEFFICIENT: f32 = 0.0045;
    /// Extra coverage beyond the final clip, in logical points.
    pub const OVERSPILL: f32 = 3.0;
    pub const STYLE: GlassStyle = GlassStyles::COMMON_MEDIUM_REGULAR_LOW_LIGHT;

    pub const fn style(is_dark: bool) -> GlassStyle {
        GlassStyles::for_theme(
            is_dark,
            Self::STYLE,
            GlassStyles::COMMON_MEDIUM_REGULAR_DARK,
        )
    }
}
