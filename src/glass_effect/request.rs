// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from Glass.kt and the noise dither shader in Shaders.kt (Apache-2.0).

use super::{GlassMaterial, GlassShape, material::map_rgb};
use crate::backdrop::{BackdropEffects, LayerBackdrop, blur_image};
use egui::{Color32, ColorImage, Rect, Ui, Vec2};

/// One visible panel, resolved after layout. Its renderer returns a screen-space
/// texture with blur, ordered color passes, optional refraction and dithering.
/// egui still paints the silhouette, tint, rim, content and edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassMaterialRequest {
    pub material: GlassMaterial,
    /// Applied first at full strength. The primary material sets the blur.
    pub underlay: Option<GlassMaterial>,
    pub alpha: f32,
    pub noise_coefficient: f32,
    pub pixels_per_point: f32,
    /// Both rectangles are in logical points.
    pub rect: Rect,
    pub screen_rect: Rect,
    pub shape: GlassShape,
    pub right_to_left: bool,
    pub shading: bool,
}

impl GlassMaterialRequest {
    pub const DEFAULT_NOISE_COEFFICIENT: f32 = 0.0045;

    pub fn blur_radius_px(&self) -> f32 {
        self.material.blur_radius_px(self.pixels_per_point)
    }

    /// Blur a full-resolution screen capture and apply the color passes and
    /// noise in place. Refraction, if needed, requires a host shader.
    pub fn render_image(&self, image: &mut ColorImage) {
        blur_image(image, Vec2::splat(self.blur_radius_px()));
        self.apply_to_blurred(image);
    }

    /// Render this panel from a recorded layer. The software renderer keeps
    /// enough neighboring source pixels for the blur and maps the result to
    /// screen UVs. A missing or unsupported capture returns `None`.
    pub fn sample(&self, ui: &Ui, source: &LayerBackdrop) -> Option<ColorImage> {
        let effects = BackdropEffects::new().blur(Vec2::splat(self.material.blur_radius_px(1.0)));
        let mut image = source.sample(ui, self.rect, &effects, |sample| sample.image())?;
        self.apply_to_blurred(&mut image);
        Some(image)
    }

    /// Apply the two ordered color passes and final dither to an already
    /// blurred full-resolution capture. For GPU rendering, use the underlay's
    /// [GlassMaterial::shader_uniforms] at 1.0 and the material's at `self.alpha`.
    pub fn apply_to_blurred(&self, image: &mut ColorImage) {
        let origin = (self.rect.min - self.screen_rect.min) * self.pixels_per_point;
        let width = image.width().max(1);
        for (i, pixel) in image.pixels.iter_mut().enumerate() {
            *pixel = map_rgb(*pixel, |mut rgb| {
                if let Some(underlay) = self.underlay {
                    rgb = underlay.blend_rgb(rgb, 1.0);
                }
                rgb = self.material.blend_rgb(rgb, self.alpha);
                if self.noise_coefficient > 0.0 {
                    let x = (i % width) as f32 + 0.5 - origin.x;
                    let y = (i / width) as f32 + 0.5 - origin.y;
                    rgb = dither(rgb, x, y, self.noise_coefficient);
                }
                rgb
            });
        }
    }
}

/// Shared final noise pass for host captures without a glass material.
pub(crate) fn dither_pixel(color: Color32, x: f32, y: f32, coefficient: f32) -> Color32 {
    if coefficient.is_finite() && coefficient > 0.0 {
        map_rgb(color, |rgb| dither(rgb, x, y, coefficient))
    } else {
        color
    }
}

// NOISE_DITHER_SHADER. Work in straight channels so map_rgb multiplies the
// noise by coverage along with the color. Shader fract also wraps negatives.
fn dither([r, g, b]: [f32; 3], x: f32, y: f32, coefficient: f32) -> [f32; 3] {
    let fract = |v: f32| v - v.floor();
    let [p, q, s] = [x * 0.1031, y * 0.1030, x * 0.0973].map(fract);
    let dot = p * (q + 33.33) + q * (p + 33.33) + s * (s + 33.33);
    let (p, q, s) = (p + dot, q + dot, s + dot);
    let [a, b1, c] =
        [(p + q) * s, (p + s) * q, (q + s) * p].map(|v| (fract(v) - 0.5) * coefficient);
    [r + a + b1, g + a + c, b + b1 + c]
}
