// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from Glass.kt and the noise dither shader in Shaders.kt (Apache-2.0).

use super::{
    GlassMaterial, GlassShape,
    material::{ColorPass, map_rgb},
};
use crate::{
    backdrop::{BackdropEffects, BackdropSample, LayerBackdrop, blur_image},
    glass_style::{GlassDefaults, GlassStyle},
};
use egui::{
    Color32, ColorImage, Id, Rect, Shape, TextureHandle, TextureId, TextureOptions, Ui, Vec2,
    ViewportId,
    emath::TSTransform,
    epaint::{
        ClippedShape, ColorMode, TessellationOptions, TextureAtlas, WHITE_UV, mutex::Mutex,
        stats::AllocInfo,
    },
};
use std::{
    mem::size_of_val,
    sync::{Arc, Weak},
};

/// One visible panel, resolved after layout. Its renderer returns a screen-space
/// texture with blur, ordered color passes, optional refraction and dithering.
/// egui still paints the silhouette, rim, content and edge.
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
    pub const DEFAULT_NOISE_COEFFICIENT: f32 = GlassDefaults::NOISE_COEFFICIENT;

    /// Override the default optics without changing the capture or material.
    pub fn with_style(self, style: GlassStyle) -> StyledGlassMaterialRequest {
        StyledGlassMaterialRequest {
            request: self,
            style,
            tint: None,
        }
    }

    pub fn blur_radius_px(&self) -> f32 {
        self.material.blur_radius_px(self.pixels_per_point)
    }

    /// Blur a full-resolution capture, apply the material, then shade with
    /// [GlassDefaults::STYLE] when enabled and dither the result.
    pub fn render_image(&self, image: &mut ColorImage) {
        self.with_style(GlassDefaults::STYLE).render_image(image);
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
        self.with_style(GlassDefaults::STYLE)
            .sample_with(ui, source, texture)
    }

    /// Apply the ordered color passes, optional shading and dither to an already
    /// blurred full-resolution capture. For GPU rendering, use the underlay's
    /// [GlassMaterial::shader_uniforms] at 1.0 and the material's at `self.alpha`.
    pub fn apply_to_blurred(&self, image: &mut ColorImage) {
        self.with_style(GlassDefaults::STYLE)
            .apply_to_blurred(image);
    }

    fn apply_colors(&self, image: &mut ColorImage, noise: f32) {
        let pass = ColorPass::new(self.underlay, self.material, self.alpha);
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

/// A material request with the optical style and optional inner tint specified
/// by the glass modifier. The original request remains usable as a struct literal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StyledGlassMaterialRequest {
    pub request: GlassMaterialRequest,
    pub style: GlassStyle,
    pub tint: Option<Color32>,
}

impl StyledGlassMaterialRequest {
    /// A specified tint replaces both the style RGB and its strength.
    #[must_use]
    pub fn tint(mut self, tint: impl Into<Option<Color32>>) -> Self {
        self.tint = tint.into();
        self
    }

    /// Apply this style to an unfiltered full-screen capture.
    pub fn render_image(&self, image: &mut ColorImage) {
        blur_image(image, Vec2::splat(self.request.blur_radius_px()));
        self.apply_to_blurred(image);
    }

    /// Render from a layer recorded this pass, including the font atlas.
    pub fn sample(&self, ui: &Ui, source: &LayerBackdrop) -> Option<ColorImage> {
        self.sample_with(ui, source, |_| None)
    }

    /// Resolve additional CPU textures used by the recorded layer.
    pub fn sample_with<'t>(
        &self,
        ui: &Ui,
        source: &LayerBackdrop,
        texture: impl FnMut(TextureId) -> Option<&'t ColorImage>,
    ) -> Option<ColorImage> {
        source.sample(ui, self.request.rect, &BackdropEffects::new(), |sample| {
            self.render_sample(sample, texture)
        })
    }

    fn render_sample<'t>(
        &self,
        sample: BackdropSample<'_>,
        texture: impl FnMut(TextureId) -> Option<&'t ColorImage>,
    ) -> Option<ColorImage> {
        let panel = &self.request;
        let effects = BackdropEffects::new().blur(Vec2::splat(panel.material.blur_radius_px(1.0)));
        // Test visibility against the panel first. Only shading needs the
        // entire recorded backdrop for reflected and wide samples.
        let rect = if panel.shading {
            sample.source_rect.intersect(sample.screen_rect)
        } else {
            sample.rect
        };
        let mut image = BackdropSample {
            effects: &effects,
            rect,
            ..sample
        }
        .image_with(texture)?;
        self.apply_to_blurred(&mut image);
        Some(image)
    }

    /// Render into a dedicated, caller-retained texture slot. Pass the same
    /// untouched slot each frame to reuse an identical software rendering.
    /// Clear it to force a fresh capture. Custom image resolvers should use
    /// [Self::sample_with] since their texture contents can change independently.
    pub fn texture(
        &self,
        ui: &Ui,
        source: &LayerBackdrop,
        output: &mut Option<TextureHandle>,
    ) -> Option<TextureId> {
        // A hit still requires a visible recording in this pass. Defer even
        // constructing the blur pass list until after the comparison.
        source.sample(ui, self.request.rect, &BackdropEffects::new(), |sample| {
            let ctx = sample.ctx;
            let inputs = Inputs::new(*self, &sample);
            let atlas = ctx.fonts(|fonts| fonts.texture_atlas());
            let key = Id::new("miuix.glass.software");
            let old = output.as_ref().map(TextureHandle::id);
            let valid = old.filter(|&id| {
                let size = (sample.screen_rect.size() * sample.pixels_per_point).round();
                ctx.tex_manager()
                    .read()
                    .meta(id)
                    .is_some_and(|meta| meta.size == [size.x as usize, size.y as usize])
            });
            if let Some(id) = valid
                && ctx.data_mut(|data| {
                    let cache = data.get_temp_mut_or_default::<Vec<Rendering>>(key);
                    let Some(index) = cache.iter().position(|entry| entry.id == id) else {
                        return false;
                    };
                    let entry = &cache[index];
                    if entry.inputs != inputs
                        || entry.atlas.as_ptr() != Arc::as_ptr(&atlas)
                        || entry.commands.as_ref() != sample.shapes
                    {
                        return false;
                    }
                    cache[index..].rotate_left(1);
                    true
                })
            {
                return Some(id);
            }
            let shapes = sample.shapes;
            let image = self.render_sample(sample, |_| None)?;
            // A retained copy of the old handle (e.g. an exiting menu) must
            // keep its own pixels when the source or optics have changed.
            let id = output
                .insert(ctx.load_texture("miuix.glass", image, TextureOptions::LINEAR))
                .id();
            if cacheable(shapes) {
                let entry = Rendering {
                    id,
                    inputs,
                    atlas: Arc::downgrade(&atlas),
                    commands: Arc::from(shapes),
                };
                ctx.data_mut(|data| {
                    let cache = data.get_temp_mut_or_default::<Vec<Rendering>>(key);
                    cache.retain(|entry| Some(entry.id) != old);
                    if cache.len() == MAX_RENDERINGS {
                        cache.remove(0);
                    }
                    cache.push(entry);
                });
            }
            Some(id)
        })
    }

    /// Keep noise out of the refraction taps. Unshaded surfaces can combine
    /// their color and noise operations in a single pass.
    pub fn apply_to_blurred(&self, image: &mut ColorImage) {
        let panel = &self.request;
        let noise = panel.noise_coefficient;
        if !panel.shading {
            panel.apply_colors(image, noise);
            return;
        }
        if image.pixels.is_empty()
            || image.width().checked_mul(image.height()) != Some(image.pixels.len())
        {
            return;
        }
        panel.apply_colors(image, 0.);
        if let Some(area) = super::refraction::shade(image, panel, self.style, self.tint)
            && noise.is_finite()
            && noise > 0.
        {
            let origin = (panel.rect.min - panel.screen_rect.min) * panel.pixels_per_point;
            let width = image.width();
            for y in area.top() as usize..area.bottom() as usize {
                for x in area.left() as usize..area.right() as usize {
                    let pixel = &mut image.pixels[y * width + x];
                    *pixel = dither_pixel(
                        *pixel,
                        x as f32 + 0.5 - origin.x,
                        y as f32 + 0.5 - origin.y,
                        noise,
                    );
                }
            }
        }
    }
}

// Bound the retained command data per context. The caller owns the only
// texture handle. No screen image, paint callback or strong atlas is retained.
const MAX_RENDERINGS: usize = 8;
const COMMAND_BUDGET: usize = 128 * 1024;

#[derive(Clone)]
struct Rendering {
    id: TextureId,
    inputs: Inputs,
    atlas: Weak<Mutex<TextureAtlas>>,
    commands: Arc<[ClippedShape]>,
}

// GlassPipeline.hasSameBackdropEffects excludes the independently animated
// stroke. The recorded source and tessellation parameters must also agree.
#[derive(Clone, PartialEq)]
struct Inputs {
    panel: StyledGlassMaterialRequest,
    viewport: ViewportId,
    source: Id,
    to_consumer: TSTransform,
    source_rect: Rect,
    screen: Rect,
    density: f32,
    texture_limit: usize,
    tessellation: TessellationOptions,
}

impl Inputs {
    fn new(panel: StyledGlassMaterialRequest, sample: &BackdropSample<'_>) -> Self {
        Self {
            panel,
            viewport: sample.ctx.viewport_id(),
            source: sample.source_id,
            to_consumer: sample.to_consumer,
            source_rect: sample.source_rect,
            screen: sample.screen_rect,
            density: sample.pixels_per_point,
            texture_limit: sample.ctx.input(|i| i.max_texture_side),
            tessellation: sample.ctx.tessellation_options(|t| *t),
        }
    }
}

fn cacheable(shapes: &[ClippedShape]) -> bool {
    fn admit(shape: &Shape, budget: &mut usize) -> bool {
        // Dynamic path colors and texture UVs can change their output with
        // identical geometry. Ordinary glyphs have immutable atlas texels
        // until egui replaces the atlas, which is checked separately.
        let bytes = match shape {
            Shape::Vec(parts) => {
                *budget = budget.saturating_sub(size_of_val(parts.as_slice()));
                return *budget > 0 && parts.iter().all(|part| admit(part, budget));
            }
            Shape::Callback(_) => return false,
            Shape::Rect(rect) => return rect.brush.is_none(),
            Shape::Path(path) if matches!(path.stroke.color, ColorMode::Solid(_)) => {
                size_of_val(path.points.as_slice())
            }
            Shape::Path(_) => return false,
            Shape::QuadraticBezier(path) => {
                return matches!(path.stroke.color, ColorMode::Solid(_));
            }
            Shape::CubicBezier(path) => return matches!(path.stroke.color, ColorMode::Solid(_)),
            Shape::Text(text) => AllocInfo::from_galley(&text.galley).num_bytes(),
            Shape::Mesh(mesh) => {
                if mesh.texture_id != TextureId::default()
                    || mesh.bytes_used() > *budget
                    || mesh.vertices.iter().any(|v| v.uv != WHITE_UV)
                {
                    return false;
                }
                mesh.bytes_used()
            }
            Shape::Circle(_) | Shape::Noop | Shape::LineSegment { .. } | Shape::Ellipse(_) => 0,
        };
        *budget = budget.saturating_sub(bytes);
        *budget > 0
    }
    let mut budget = COMMAND_BUDGET.saturating_sub(size_of_val(shapes));
    budget > 0 && shapes.iter().all(|entry| admit(&entry.shape, &mut budget))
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
    fn software_cache_is_bounded_and_rechecks_replaced_recordings_in_one_pass() {
        let screen = Rect::from_min_size(pos2(0., 0.), vec2(32., 16.));
        let mut panel = request(screen);
        panel.material.blur_radius = 0.;
        let panel = panel.with_style(GlassDefaults::STYLE);
        let _ = Context::default().run(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let source = LayerBackdrop::new(ui.id());
                    let mut slots = vec![None; MAX_RENDERINGS + 1];
                    source.record(ui, screen, |ui| {
                        ui.painter().rect_filled(screen, 0, Color32::RED);
                    });
                    for slot in &mut slots {
                        panel.texture(ui, &source, slot).unwrap();
                    }
                    let first = slots[0].as_ref().unwrap().id();
                    let recent = slots[MAX_RENDERINGS].as_ref().unwrap().id();
                    assert_eq!(
                        panel.texture(ui, &source, &mut slots[MAX_RENDERINGS]),
                        Some(recent)
                    );
                    assert_ne!(panel.texture(ui, &source, &mut slots[0]).unwrap(), first);
                    source.record(ui, screen, |ui| {
                        ui.painter().rect_filled(screen, 0, Color32::BLUE);
                    });
                    assert_ne!(
                        panel
                            .texture(ui, &source, &mut slots[MAX_RENDERINGS])
                            .unwrap(),
                        recent
                    );
                });
            },
        );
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
    fn default_shading_follows_both_material_passes_and_precedes_local_dither() {
        let screen = Rect::from_min_size(pos2(10., 20.), vec2(96., 48.));
        let mut panel = request(screen);
        panel.rect = screen.shrink(12.);
        panel.underlay = Some(GlassMaterial::pured_thin_glass(true));
        panel.alpha = 0.5;
        let raw = ColorImage::filled([96, 48], Color32::from_rgb(55, 80, 104));
        let mut expected = raw.clone();
        panel.apply_to_blurred(&mut expected);
        let flat = expected[(48, 24)];
        panel.shading = true;
        let area =
            super::super::refraction::shade(&mut expected, &panel, GlassDefaults::STYLE, None)
                .unwrap();
        assert_ne!(flat, expected[(48, 24)]);
        let mut image = raw;
        panel.noise_coefficient = 0.1;
        panel.apply_to_blurred(&mut image);
        for (x, y) in [(0, 0), (48, 24), (25, 20), (90, 45)] {
            let texel = expected[(x, y)];
            let center = pos2(x as f32 + 0.5, y as f32 + 0.5);
            let want = if area.contains(center) {
                dither_pixel(
                    texel,
                    center.x - 12.,
                    center.y - 12.,
                    panel.noise_coefficient,
                )
            } else {
                texel
            };
            assert_eq!(image[(x, y)], want);
        }
    }

    #[test]
    fn only_shaded_samples_capture_the_entire_visible_layer() {
        let screen = Rect::from_min_size(pos2(10., 20.), vec2(96., 48.));
        let _ = Context::default().run(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let source = LayerBackdrop::new(ui.id()).background(Color32::RED);
                    source.record(ui, screen, |_| {});
                    let mut panel = request(screen);
                    panel.rect = screen.shrink(14.);
                    panel.material = GlassMaterial::new(
                        0.,
                        GlassMaterialLayer::from_argb(0, GlassColorBlendMode::SrcOver),
                    );
                    let plain = panel.sample(ui, &source).unwrap();
                    assert_eq!(plain[(2, 2)], Color32::TRANSPARENT);
                    panel.shading = true;
                    let shaded = panel.sample(ui, &source).unwrap();
                    assert_eq!(shaded[(2, 2)], Color32::RED);
                    let mut raw = ColorImage::filled([96, 48], Color32::RED);
                    panel.render_image(&mut raw);
                    assert_eq!(shaded[(48, 24)], raw[(48, 24)]);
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
