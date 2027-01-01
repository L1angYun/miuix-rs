// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from Glass.kt, BackdropEffectScope.kt and MaterialAgsl.kt (Apache-2.0).

use super::{
    GlassMaterial, GlassShape,
    material::{ColorPass, map_rgb},
};
use crate::{
    backdrop::{
        BackdropEffects, BackdropSample, LayerBackdrop, MAX_OFFSCREEN_PX, NOISE_GRAIN_THRESHOLD,
        blur_image_with, map_runs, screen_extent_px,
    },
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

    // A full-screen host image may already be on a reduced grid. Preserve
    // a fractional final cell only when the supplied texture matches that
    // grid. Otherwise the actual dimensions define the capture as before.
    fn screen_extent(&self, image: &ColorImage) -> Vec2 {
        let extent = screen_extent_px(self.screen_rect, self.pixels_per_point);
        let size = Vec2::new(image.width() as f32, image.height() as f32);
        if extent.ceil() == size { extent } else { size }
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
        // Adjacent samples often have the same quantized color after blur.
        if !noise.is_finite() || noise <= 0.0 {
            if !pass.is_empty() {
                map_runs(image, |pixel| map_rgb(pixel, |rgb| pass.apply(rgb)));
            }
            return;
        }
        // With inline noise only reuse the unquantized blend. The hash
        // takes the child shader's texel coordinates, including its padding.
        let width = image.width();
        let mut previous = Color32::TRANSPARENT;
        let mut blended = [0.0; 3];
        for (y, row) in image.pixels.chunks_mut(width).enumerate() {
            let y = y as f32 + 0.5;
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
                    dither(blended, x as f32 + 0.5, y, noise)
                });
            }
        }
    }

    // DrawBackdropModifier.drawUpscaledLayer uses a separate component-sized
    // noise layer. Its origin is the panel, not the cropped source texture.
    fn apply_grain(&self, image: &mut ColorImage, crop: Vec2) {
        let origin = (self.rect.min - self.screen_rect.min) * self.pixels_per_point - crop;
        let end = origin + self.rect.size() * self.pixels_per_point;
        let x = origin.x.floor() as usize..(end.x.ceil() as usize).min(image.width());
        let y = origin.y.floor() as usize..(end.y.ceil() as usize).min(image.height());
        if x.is_empty() || y.is_empty() {
            return;
        }
        let width = image.width();
        for row in y {
            let start = row * width;
            let pixels = &mut image.pixels[start + x.start..start + x.end];
            let y = row as f32 + 0.5 - origin.y;
            for (col, pixel) in x.clone().zip(pixels) {
                let x = col as f32 + 0.5 - origin.x;
                *pixel = map_rgb(*pixel, |rgb| dither(rgb, x, y, self.noise_coefficient));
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
        let extent = self.request.screen_extent(image);
        self.render_region(image, Vec2::ZERO, extent);
    }

    fn render_region(&self, image: &mut ColorImage, crop: Vec2, extent: Vec2) {
        let panel = &self.request;
        let radius = Vec2::splat(panel.blur_radius_px());
        // GlassEffect represents a style-only blur with a transparent
        // placeholder material. At 1x the blur itself can finish the stack.
        let blur_only = !panel.shading
            && panel.underlay.is_none()
            && panel.material.layers().all(|layer| layer.srgba[3] == 0);
        let noise = panel.noise_coefficient;
        let inline_noise = if blur_only { noise } else { 0.0 };
        let mut grain = false;
        blur_image_with(image, radius, inline_noise, extent, |level, scale| {
            // Fine dither would turn into blotches on upscale. Visible
            // grain stays inline only for oversized offscreen surfaces.
            let density = panel.pixels_per_point;
            let visible = noise.is_finite() && noise > NOISE_GRAIN_THRESHOLD;
            grain = scale > 1.0
                && visible
                && panel.rect.size().max_elem() * density <= MAX_OFFSCREEN_PX;
            let inline = scale <= 1.0 || (visible && !grain);
            if blur_only && (scale <= 1.0 || !inline) {
                return;
            }
            // GlassUniforms measures all lengths in the blur layer's texels.
            // Run both color blending and the optical shader on that layer,
            // so even the subpixel integration footprint follows the blur.
            let mut layer = *self;
            layer.request.noise_coefficient = if inline { noise } else { 0.0 };
            if panel.shading {
                if crop != Vec2::ZERO {
                    layer.request.screen_rect = panel.screen_rect.translate(crop / density);
                }
                layer.request.pixels_per_point /= scale;
            }
            layer.apply_layer(level, extent / scale);
        });
        if grain {
            self.request.apply_grain(image, crop);
        }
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
            self.capture_sample(sample, texture)
                .map(PendingGlass::render)
        })
    }

    fn capture_sample<'t>(
        &self,
        sample: BackdropSample<'_>,
        texture: impl FnMut(TextureId) -> Option<&'t ColorImage>,
    ) -> Option<PendingGlass> {
        let panel = &self.request;
        let effects = BackdropEffects::new().blur(Vec2::splat(panel.material.blur_radius_px(1.0)));
        // Test visibility against the panel first. Only shading needs the
        // entire recorded backdrop for reflected and wide samples.
        let rect = if panel.shading {
            sample.source_rect.intersect(sample.screen_rect)
        } else {
            sample.rect
        };
        let pending = BackdropSample {
            effects: &effects,
            rect,
            ..sample
        }
        .pending_image_with(texture)?;
        Some(PendingGlass {
            panel: *self,
            pending,
        })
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
        self.texture_with(ui, source, output, |_| None)
    }

    /// Like [Self::texture], resolving recorded image textures from the host's
    /// CPU images. Use this when the recorded layer contains album art or other
    /// non-atlas textures that the software renderer must sample. A missing
    /// texture returns `None` so the caller can fall back.
    pub fn texture_with<'t>(
        &self,
        ui: &Ui,
        source: &LayerBackdrop,
        output: &mut Option<TextureHandle>,
        texture: impl FnMut(TextureId) -> Option<&'t ColorImage>,
    ) -> Option<TextureId> {
        self.texture_with_at_density(ui, source, output, texture, 1.0)
    }

    /// Like [Self::texture_with], but renders the software backdrop at a
    /// fraction of the display density and lets bilinear sampling stretch it
    /// back over the same screen rectangle. The blur, edge widths and
    /// refraction are all expressed in the reduced density, so the silhouette
    /// and optical proportions stay the same while the CPU cost falls with the
    /// square of `scale`. `scale` outside `(0, 1]` is treated as `1`.
    pub fn texture_with_at_density<'t>(
        &self,
        ui: &Ui,
        source: &LayerBackdrop,
        output: &mut Option<TextureHandle>,
        texture: impl FnMut(TextureId) -> Option<&'t ColorImage>,
        scale: f32,
    ) -> Option<TextureId> {
        let scale = if scale.is_finite() && scale > 0.0 {
            scale.min(1.0)
        } else {
            1.0
        };
        let mut panel = *self;
        panel.request.pixels_per_point *= scale;
        // A hit still requires a visible recording in this pass. Defer even
        // constructing the blur pass list until after the comparison.
        source.sample(ui, self.request.rect, &BackdropEffects::new(), |sample| {
            let sample = BackdropSample {
                pixels_per_point: sample.pixels_per_point * scale,
                ..sample
            };
            let ctx = sample.ctx;
            let inputs = Inputs::new(panel, &sample);
            let atlas = ctx.fonts(|fonts| fonts.texture_atlas());
            let key = Id::new("miuix.glass.software");
            let old = output.as_ref().map(TextureHandle::id);
            let valid = old.filter(|&id| {
                let size = screen_extent_px(sample.screen_rect, sample.pixels_per_point).ceil();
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
                    if entry.inputs.panel != inputs.panel {
                        return false;
                    }
                    if entry.inputs.viewport != inputs.viewport {
                        return false;
                    }
                    if entry.inputs.source != inputs.source {
                        return false;
                    }
                    if entry.inputs.to_consumer != inputs.to_consumer {
                        return false;
                    }
                    if entry.inputs.source_rect != inputs.source_rect {
                        return false;
                    }
                    if entry.inputs.screen != inputs.screen {
                        return false;
                    }
                    if entry.inputs.density != inputs.density {
                        return false;
                    }
                    if entry.inputs.texture_limit != inputs.texture_limit {
                        return false;
                    }
                    if entry.inputs.tessellation != inputs.tessellation {
                        return false;
                    }
                    if entry.atlas.as_ptr() != Arc::as_ptr(&atlas) {
                        return false;
                    }
                    if entry.commands.as_ref() != sample.shapes {
                        return false;
                    }
                    // The generated image cache is bounded. Re-register this
                    // surface's CPU copy on every cache hit for the same reason
                    // as retained symbol masks: another software-sampled
                    // surface painted above it must be able to resolve it.
                    let image = entry.image.clone();
                    cache[index..].rotate_left(1);
                    crate::generated_textures::remember_arc(id, image);
                    true
                })
            {
                return Some(id);
            }
            let shapes = sample.shapes;
            let image = panel.capture_sample(sample, texture)?.render();
            // A retained copy of the old handle (e.g. an exiting menu) must
            // keep its own pixels when the source or optics have changed.
            // Keep the CPU copy too: a glass surface painted behind another
            // software-sampled surface (e.g. panels above the dock) must be
            // readable by the backdrop rasterizer, which only sees host images.
            let image = Arc::new(image);
            let handle = ctx.load_texture("miuix.glass", image.clone(), TextureOptions::LINEAR);
            crate::generated_textures::remember_arc(handle.id(), image.clone());
            let id = output.insert(handle).id();
            // `texture_with` resolves host-provided images (album art, symbol
            // masks). Those textures keep their ids and pixels. Text and symbol
            // atlases append new glyphs without moving the pixels referenced
            // here, and changed glyph references alter the recorded commands.
            if cacheable(shapes, true) {
                let entry = Rendering {
                    id,
                    image,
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

    /// Apply glass directly on an already blurred grid. The final shader
    /// adds dither before quantization and keeps it out of refraction taps.
    pub fn apply_to_blurred(&self, image: &mut ColorImage) {
        let extent = self.request.screen_extent(image);
        self.apply_layer(image, extent);
    }

    fn apply_layer(&self, image: &mut ColorImage, extent: Vec2) {
        if image.pixels.is_empty()
            || image.width().checked_mul(image.height()) != Some(image.pixels.len())
        {
            return;
        }
        let panel = &self.request;
        if panel.shading {
            panel.apply_colors(image, 0.);
            let _ = super::refraction::shade(image, panel, self.style, self.tint, extent);
        } else {
            panel.apply_colors(image, panel.noise_coefficient);
        }
    }

    /// Capture the software backdrop at a reduced density without running the
    /// blur or optics. Finish it with [PendingGlass::render] on any thread, then
    /// upload the returned image on the UI thread. This lets a surface refine
    /// to full quality without stalling its frame.
    pub fn pending_at_density<'t>(
        &self,
        ui: &Ui,
        source: &LayerBackdrop,
        texture: impl FnMut(TextureId) -> Option<&'t ColorImage>,
        scale: f32,
    ) -> Option<PendingGlass> {
        let scale = if scale.is_finite() && scale > 0.0 {
            scale.min(1.0)
        } else {
            1.0
        };
        let mut panel = *self;
        panel.request.pixels_per_point *= scale;
        source.sample(ui, self.request.rect, &BackdropEffects::new(), |sample| {
            let sample = BackdropSample {
                pixels_per_point: sample.pixels_per_point * scale,
                ..sample
            };
            panel.capture_sample(sample, texture)
        })
    }
}

/// A captured glass surface whose blur and optics have not run yet.
/// See [StyledGlassMaterialRequest::pending_at_density].
pub struct PendingGlass {
    panel: StyledGlassMaterialRequest,
    pending: crate::backdrop::PendingBackdrop,
}

impl PendingGlass {
    /// Run blur, colour blending, refraction and dithering on any thread. The
    /// result is a screen-sized image suitable for `Context::load_texture`.
    pub fn render(self) -> ColorImage {
        let panel = self.panel;
        self.pending
            .finish(|region, origin, extent| panel.render_region(region, origin.to_vec2(), extent))
    }
}

// Bound the retained command data per context. The caller owns the only
// texture handle. The cache shares the uploaded pixels and holds a weak atlas.
const MAX_RENDERINGS: usize = 8;
const COMMAND_BUDGET: usize = 128 * 1024;

#[derive(Clone)]
struct Rendering {
    id: TextureId,
    image: Arc<ColorImage>,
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
    fn new(mut panel: StyledGlassMaterialRequest, sample: &BackdropSample<'_>) -> Self {
        if panel.request.shading {
            // Directional lights belong exclusively to the front mesh.
            panel.style.light = GlassDefaults::STYLE.light;
        } else {
            // The blur radius is already resolved on the material. When
            // refraction is off the live mesh clips the cached texture.
            panel.style = GlassDefaults::STYLE;
            panel.tint = None;
            panel.request.shape = GlassShape::RECTANGLE;
            panel.request.right_to_left = false;
            // Only the primary layers use alpha. A blur and its underlay
            // alone remain constant throughout a surface fade.
            if panel
                .request
                .material
                .layers()
                .all(|layer| layer.srgba[3] == 0)
            {
                panel.request.alpha = 1.0;
            }
        }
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

fn cacheable(shapes: &[ClippedShape], resolved_textures: bool) -> bool {
    fn admit(shape: &Shape, budget: &mut usize, resolved_textures: bool) -> bool {
        // Dynamic path colors and texture UVs can change their output with
        // identical geometry. Host-provided images stay immutable while they
        // keep their id, and atlas pages only append glyphs; a changed glyph
        // reference is already part of the recorded commands.
        let bytes = match shape {
            Shape::Vec(parts) => {
                *budget = budget.saturating_sub(size_of_val(parts.as_slice()));
                return *budget > 0
                    && parts
                        .iter()
                        .all(|part| admit(part, budget, resolved_textures));
            }
            Shape::Callback(_) => return false,
            Shape::Rect(rect) => {
                if rect.brush.is_some() && !resolved_textures {
                    return false;
                }
                return true;
            }
            Shape::Path(path) if matches!(path.stroke.color, ColorMode::Solid(_)) => {
                size_of_val(path.points.as_slice())
            }
            Shape::Path(_) => return false,
            Shape::QuadraticBezier(path) => {
                if !matches!(path.stroke.color, ColorMode::Solid(_)) {
                    return false;
                }
                return true;
            }
            Shape::CubicBezier(path) => {
                if !matches!(path.stroke.color, ColorMode::Solid(_)) {
                    return false;
                }
                return true;
            }
            Shape::Text(text) => AllocInfo::from_galley(&text.galley).num_bytes(),
            Shape::Mesh(mesh) => {
                if (!resolved_textures && mesh.texture_id != TextureId::default())
                    || mesh.bytes_used() > *budget
                    || (!resolved_textures && mesh.vertices.iter().any(|v| v.uv != WHITE_UV))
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
    if budget == 0 {
        return false;
    }
    shapes
        .iter()
        .all(|entry| admit(&entry.shape, &mut budget, resolved_textures))
}

/// Shared final noise pass for host captures without a glass material.
pub(crate) fn dither_pixel(color: Color32, x: f32, y: f32, coefficient: f32) -> Color32 {
    if coefficient.is_finite() && coefficient > 0.0 {
        map_rgb(color, |rgb| dither(rgb, x, y, coefficient))
    } else {
        color
    }
}

// MaterialAgsl.HashDither adds one triangular variate to all channels, so
// neutral surfaces stay neutral. The caller clamps and premultiplies once.
pub(crate) fn dither(rgb: [f32; 3], x: f32, y: f32, coefficient: f32) -> [f32; 3] {
    let fract = |v: f32| v - v.floor();
    let [p, q, s] = [x * 0.1031, y * 0.1030, x * 0.0973].map(fract);
    let dot = p * (q + 33.33) + q * (p + 33.33) + s * (s + 33.33);
    let (p, q, s) = (p + dot, q + dot, s + dot);
    let delta = (fract((p + q) * s) + fract((p + s) * q) - 1.0) * coefficient;
    rgb.map(|v| v + delta)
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
    fn host_glass_and_cached_capture_keep_integer_screen_pixels_at_fractional_density() {
        // At 1.2 px/pt, f32 division followed by multiplication produces
        // 390.00003 and 479.99997. Both represent whole-pixel viewports.
        let density = 1.2;
        for width in [390, 480] {
            let screen = Rect::from_min_size(pos2(0., 0.), vec2(width as f32 / density, 20.));
            let mut panel = request(screen);
            panel.material.blur_radius = 0.;
            panel.pixels_per_point = density;
            let image = ColorImage::filled([width, 24], Color32::BLUE);
            assert_eq!(panel.screen_extent(&image), vec2(width as f32, 24.));
            let panel = panel.with_style(GlassDefaults::STYLE);
            let mut input = RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(density);
            let _ = Context::default().run(input, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let source = LayerBackdrop::new(ui.id()).background(Color32::BLUE);
                    source.record(ui, screen, |_| {});
                    let mut slot = None;
                    let id = panel.texture(ui, &source, &mut slot).unwrap();
                    assert_eq!(slot.as_ref().unwrap().size(), image.size);
                    assert_eq!(panel.texture(ui, &source, &mut slot), Some(id));
                });
            });
        }
    }

    #[test]
    fn glass_upload_and_retained_software_rendering_share_one_pixel_buffer() {
        let ctx = Context::default();
        let screen = Rect::from_min_size(pos2(0., 0.), vec2(64., 32.));
        let mut panel = request(screen);
        panel.material.blur_radius = 0.;
        let panel = panel.with_style(GlassDefaults::STYLE);
        let mut slot = None;
        let output = ctx.run(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let source = LayerBackdrop::new(ui.id()).background(Color32::BLUE);
                    source.record(ui, screen, |_| {});
                    panel.texture(ui, &source, &mut slot).unwrap();
                });
            },
        );
        let id = slot.as_ref().unwrap().id();
        let cache = ctx
            .data(|d| d.get_temp::<Vec<Rendering>>(Id::new("miuix.glass.software")))
            .unwrap();
        let retained = cache.iter().find(|entry| entry.id == id).unwrap();
        let (_, delta) = output
            .textures_delta
            .set
            .iter()
            .find(|(key, _)| *key == id)
            .unwrap();
        let egui::ImageData::Color(uploaded) = &delta.image;
        assert!(Arc::ptr_eq(uploaded, &retained.image));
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
    fn cached_glass_texture_registers_its_cpu_copy_again_after_cache_eviction() {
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
                // Reserve a high Managed id range so other test contexts,
                // which start at Managed(0), cannot collide with this test's
                // texture id in the process-global generated image cache.
                let _reserved = (0..8192)
                    .map(|_| {
                        ctx.load_texture(
                            "reserved",
                            ColorImage::filled([1, 1], Color32::TRANSPARENT),
                            TextureOptions::LINEAR,
                        )
                    })
                    .collect::<Vec<_>>();
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let source = LayerBackdrop::new(ui.id());
                    source.record(ui, screen, |ui| {
                        ui.painter().rect_filled(screen, 0, Color32::RED);
                    });
                    let mut slot = None;
                    let id = panel.texture(ui, &source, &mut slot).unwrap();
                    assert!(
                        crate::generated_textures::generated_texture_images().contains_key(&id)
                    );
                    for i in 0..=crate::generated_textures::CAPACITY as u64 {
                        crate::generated_textures::remember(
                            TextureId::User(2_000_000 + i),
                            ColorImage::filled([2, 2], Color32::TRANSPARENT),
                        );
                    }
                    assert!(
                        !crate::generated_textures::generated_texture_images().contains_key(&id)
                    );
                    // A cache hit reuses the existing texture and must put its
                    // CPU copy back for surfaces sampled above it.
                    assert_eq!(panel.texture(ui, &source, &mut slot), Some(id));
                    assert!(
                        crate::generated_textures::generated_texture_images().contains_key(&id)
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
    fn default_shading_follows_both_materials_and_keeps_noise_out_of_the_taps() {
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
        let mut no_noise = raw.clone();
        panel.apply_to_blurred(&mut no_noise);
        assert_ne!(flat, no_noise[(48, 24)]);
        panel.noise_coefficient = 0.1;
        let area = super::super::refraction::shade(
            &mut expected,
            &panel,
            GlassDefaults::STYLE,
            None,
            screen.size(),
        )
        .unwrap();
        let mut image = raw;
        panel.apply_to_blurred(&mut image);
        assert_ne!(image[(48, 24)], no_noise[(48, 24)]);
        for y in 0..image.height() {
            for x in 0..image.width() {
                assert_eq!(image[(x, y)], expected[(x, y)]);
                if !area.contains(pos2(x as f32 + 0.5, y as f32 + 0.5)) {
                    assert_eq!(image[(x, y)], no_noise[(x, y)]);
                }
            }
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
    fn identical_texels_keep_layer_dither_and_ignore_nonfinite_noise() {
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
                    dither_pixel(color, x as f32 + 0.5, y as f32 + 0.5, 0.2)
                );
            }
        }
    }

    #[test]
    fn six_layers_share_one_quantization_and_underlay_ignores_surface_fade() {
        let mut panel = request(Rect::from_min_size(pos2(0., 0.), vec2(8., 4.)));
        let triple = |argb| {
            let layer = GlassMaterialLayer::from_argb(argb, GlassColorBlendMode::SrcOver);
            GlassMaterial::new(0., layer).with_overlays(layer, Some(layer))
        };
        let underlay = triple(0x80ffffff);
        panel.underlay = Some(underlay);
        panel.material = triple(0x80000000);
        panel.alpha = 0.5;
        let color = Color32::from_gray(9);
        // Three white layers yield 224.6103. Rounding that to 225 before
        // the three half-strength black layers would produce 95, not 94.
        let rounded = underlay.blend(color, 1.);
        assert_eq!(panel.material.blend(rounded, panel.alpha).r(), 95);
        let mut image = ColorImage::filled([8, 4], color);
        panel.render_image(&mut image);
        assert!(image.pixels.iter().all(|p| *p == Color32::from_gray(94)));
    }

    #[test]
    fn downsampled_glass_omits_fine_noise_and_keeps_grain_on_screen_pixels() {
        let screen = Rect::from_min_size(pos2(12., 24.), vec2(64., 32.));
        let mut panel = request(screen);
        panel.rect = screen.shrink(8.);
        let color = Color32::from_gray(119);
        for radius in [11., 22.] {
            panel.material = GlassMaterial::new(
                radius,
                GlassMaterialLayer::from_argb(0, GlassColorBlendMode::SrcOver),
            );
            for noise in [0.0045, 0.005, 0.2] {
                panel.noise_coefficient = noise;
                let mut image = ColorImage::filled([64, 32], color);
                panel.render_image(&mut image);
                for y in 0..32 {
                    for x in 0..64 {
                        let expected =
                            if noise > 0.005 && (8..56).contains(&x) && (8..24).contains(&y) {
                                dither_pixel(color, x as f32 - 7.5, y as f32 - 7.5, noise)
                            } else {
                                color
                            };
                        assert_eq!(image[(x, y)], expected);
                    }
                }
            }
        }
    }

    #[test]
    fn oversized_grain_falls_back_to_the_blurred_grid() {
        let mut panel = request(Rect::from_min_size(pos2(0., 0.), vec2(4097., 4.)));
        panel.material = GlassMaterial::new(
            22.,
            GlassMaterialLayer::from_argb(0, GlassColorBlendMode::SrcOver),
        );
        let color = Color32::from_gray(120);
        panel.noise_coefficient = 0.2;
        let mut image = ColorImage::filled([4097, 4], color);
        panel.render_image(&mut image);
        // The 4x grid clamps the first two screen pixels to the first
        // dithered texel. A second noise pass would split their values.
        assert_eq!(image[(0, 0)], dither_pixel(color, 0.5, 0.5, 0.2));
        assert_eq!(image[(1, 0)], image[(0, 0)]);
    }

    #[test]
    fn blur_only_glass_folds_full_resolution_noise_exactly_once() {
        let mut panel = request(Rect::from_min_size(pos2(0., 0.), vec2(16., 8.)));
        let mut source = ColorImage::filled([16, 8], Color32::from_gray(61));
        for row in source.pixels.as_chunks_mut::<16>().0 {
            row[8..].fill(Color32::from_gray(171));
        }
        panel.noise_coefficient = 0.0045;
        for radius in [0., 4.] {
            panel.material = GlassMaterial::new(
                radius,
                GlassMaterialLayer::from_argb(0, GlassColorBlendMode::SrcOver),
            );
            let mut expected = source.clone();
            BackdropEffects::new()
                .blur(Vec2::splat(radius))
                .noise_dither(panel.noise_coefficient)
                .apply(&mut expected, 1.);
            let mut image = source.clone();
            panel.render_image(&mut image);
            assert_eq!(image.pixels, expected.pixels);
        }
    }
}
