// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from Glass.kt and the noise dither shader in Shaders.kt (Apache-2.0).

use super::{
    GlassMaterial, GlassShape,
    material::{ColorPass, map_rgb},
};
use crate::backdrop::{BackdropEffects, LayerBackdrop, blur_image};
use egui::{Color32, ColorImage, Rect, TextureId, Ui, Vec2};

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
        self.sample_with(ui, source, |_| None)
    }

    /// Like [Self::sample], resolving image textures used by the recorded
    /// layer from the host's CPU images. The font atlas is handled internally.
    /// An unavailable texture returns `None` so the caller can fall back.
    pub fn sample_with<'t>(
        &self,
        ui: &Ui,
        source: &LayerBackdrop,
        texture: impl FnMut(TextureId) -> Option<&'t ColorImage>,
    ) -> Option<ColorImage> {
        let effects = BackdropEffects::new().blur(Vec2::splat(self.material.blur_radius_px(1.0)));
        let mut image =
            source.sample(ui, self.rect, &effects, |sample| sample.image_with(texture))?;
        self.apply_to_blurred(&mut image);
        Some(image)
    }

    /// Apply the two ordered color passes and final dither to an already
    /// blurred full-resolution capture. For GPU rendering, use the underlay's
    /// [GlassMaterial::shader_uniforms] at 1.0 and the material's at `self.alpha`.
    pub fn apply_to_blurred(&self, image: &mut ColorImage) {
        let pass = ColorPass::new(self.underlay, self.material, self.alpha);
        let noise = self.noise_coefficient;
        let dither_enabled = noise.is_finite() && noise > 0.0;
        if pass.is_empty() && !dither_enabled {
            return;
        }
        let origin = (self.rect.min - self.screen_rect.min) * self.pixels_per_point;
        let width = image.width().max(1);
        // Adjacent samples often have the same quantized color after blur.
        // Reuse the straight result only, so noise stays local to each pixel.
        let mut previous = Color32::TRANSPARENT;
        let mut blended = [0.0; 3];
        for (y, row) in image.pixels.chunks_mut(width).enumerate() {
            let y = y as f32 + 0.5 - origin.y;
            for (x, pixel) in row.iter_mut().enumerate() {
                let color = *pixel;
                if color.a() == 0 {
                    continue;
                }
                *pixel = map_rgb(color, |rgb| {
                    if color != previous {
                        previous = color;
                        blended = pass.apply(rgb);
                    }
                    if dither_enabled {
                        dither(blended, x as f32 + 0.5 - origin.x, y, noise)
                    } else {
                        blended
                    }
                });
            }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{GlassColorBlendMode, GlassMaterialLayer};
    use egui::{CentralPanel, Context, Frame, RawInput, pos2, vec2};

    fn request(rect: Rect) -> GlassMaterialRequest {
        GlassMaterialRequest {
            material: GlassMaterial::pured_thin_glass(false),
            underlay: None,
            alpha: 1.0,
            noise_coefficient: 0.0,
            pixels_per_point: 1.0,
            rect,
            screen_rect: rect,
            shape: GlassShape::CAPSULE,
            right_to_left: false,
            shading: false,
        }
    }

    #[test]
    fn recorded_images_use_host_textures_before_the_material_pass() {
        let screen = Rect::from_min_size(pos2(12.0, 24.0), vec2(64.0, 36.0));
        let texture = TextureId::User(63);
        let color = Color32::from_rgb(48, 111, 212);
        let input = ColorImage::filled([2, 2], color);
        let _ = Context::default().run(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let layer = LayerBackdrop::new(ui.id().with("texture"));
                    layer.record(ui, screen, |ui| {
                        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                        ui.painter().image(texture, screen, uv, Color32::WHITE);
                    });
                    let mut panel = request(screen);
                    panel.alpha = 0.5;
                    assert!(panel.sample(ui, &layer).is_none());
                    let image = panel
                        .sample_with(ui, &layer, |id| (id == texture).then_some(&input))
                        .expect("the image has a CPU texture");
                    assert_eq!(image[(32, 18)], panel.material.blend(color, panel.alpha));
                });
            },
        );
    }

    #[test]
    fn identical_texels_keep_local_dither_and_ignore_nonfinite_noise() {
        let mut panel = request(Rect::from_min_size(pos2(4.0, 8.0), vec2(8.0, 6.0)));
        panel.rect = panel.rect.translate(vec2(1.25, 0.5));
        panel.pixels_per_point = 2.0;
        panel.material = GlassMaterial::new(
            0.0,
            GlassMaterialLayer::new(Color32::TRANSPARENT, GlassColorBlendMode::SrcOver),
        );
        let color = Color32::from_rgba_premultiplied(52, 68, 88, 120);
        let mut image = ColorImage::filled([8, 6], color);
        panel.noise_coefficient = f32::INFINITY;
        panel.apply_to_blurred(&mut image);
        assert!(image.pixels.iter().all(|p| *p == color));
        panel.noise_coefficient = 0.2;
        panel.apply_to_blurred(&mut image);
        for y in 0..6 {
            for x in 0..8 {
                assert_eq!(
                    image[(x, y)],
                    dither_pixel(color, x as f32 - 2.0, y as f32 - 0.5, 0.2)
                );
            }
        }
    }
}
