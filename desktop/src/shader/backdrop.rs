// SPDX-License-Identifier: GPL-3.0-only

use super::{Input, RuntimeShader, ShaderBrush, ShaderError, Target, valid_image};
use egui::{
    ColorImage, Painter, Rect, TextureId, Ui, ViewportId,
    emath::{GuiRounding, TSTransform},
};
use miuix::{
    BackdropClip, BackdropEffects, BackdropPipeline, BackdropRegion, GlassShape, LayerBackdrop,
};
use std::sync::{Arc, Mutex, Weak};
use wgpu::TextureView;

#[cfg(test)]
mod tests;
mod tiles;

// An ephemeral capture is shared across all branches of this pass, even if
// it exceeds the persistent image cache budget. Retire its CPU allocation
// after the first successful upload, without evicting application assets.
struct Capture {
    size: [u32; 2],
    source: Mutex<Source>,
}

enum Source {
    Pixels(ColorImage),
    Uploaded(Weak<Target>, TextureView),
}

// Keep the renderer and its cache out of the recursive Send/Sync proof
// for RuntimeShader -> Input -> ShaderBrush -> Input in consumer crates.
pub(super) trait CapturedView: Send + Sync {
    fn max_side(&self) -> u32;
    fn view(&self, host: &Arc<Target>) -> Result<TextureView, ShaderError>;
}

impl CapturedView for Capture {
    fn max_side(&self) -> u32 {
        self.size[0].max(self.size[1])
    }

    // Called from Frame::input under the renderer's cache lock.
    fn view(&self, host: &Arc<Target>) -> Result<TextureView, ShaderError> {
        let mut source = self.source.lock().unwrap();
        match &*source {
            Source::Pixels(image) => {
                let view = host.texture(self.size, Some(image))?;
                *source = Source::Uploaded(Arc::downgrade(host), view.clone());
                Ok(view)
            }
            Source::Uploaded(owner, view) if std::ptr::eq(owner.as_ptr(), Arc::as_ptr(host)) => {
                Ok(view.clone())
            }
            Source::Uploaded(..) => Err(ShaderError::Unavailable),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Stamp {
    viewport: ViewportId,
    pass: u64,
    layer: TSTransform,
}

impl Stamp {
    fn new(painter: &Painter) -> Self {
        let ctx = painter.ctx();
        Self {
            viewport: ctx.viewport_id(),
            pass: ctx.cumulative_pass_nr(),
            layer: ctx
                .layer_transform_to_global(painter.layer_id())
                .unwrap_or_default(),
        }
    }
}

/// A cropped software backdrop ready for one or more native WGSL effects.
/// Capture after recording, before drawing foreground content. Share this
/// value across effects on the same capture. Each new capture owns fresh
/// pixels, even when a source is re-recorded under the same ID in one pass.
/// Use [Self::from_tiles] for a software output split across several regions.
///
/// `shade(uv)` receives coordinates in the **image**, top left to bottom
/// right. Sample directly with `textureSample(src, sampler_name, uv)`. For
/// gradients and shapes anchored to the full panel, use [Self::surface_uv].
///
/// ```
/// # use miuix_tauri::{RuntimeShader, ShaderError, shader::BackdropInput, egui, miuix::*};
/// # fn draw(ui: &egui::Ui, source: &LayerBackdrop, panel: egui::Rect,
/// #         lens: &RuntimeShader, tone: &RuntimeShader) -> Result<(), ShaderError> {
/// let effects = BackdropEffects::new().blur(egui::Vec2::splat(6.));
/// if let Some(input) = BackdropInput::capture(ui, source, panel, &effects, |_| None) {
///     lens.with_backdrop("src", &input)?.then("layer", tone)?.paint()?;
/// }
/// # Ok(()) }
/// ```
pub struct BackdropInput<'p> {
    painter: &'p Painter,
    stamp: Stamp,
    surface: Rect,
    rect: Rect,
    capture: Arc<Capture>,
    surface_uv: [f32; 4],
}

impl<'p> BackdropInput<'p> {
    /// Render the visible tile on the consumer's physical pixel grid. The
    /// recorder resolves the current pass, source transform, filter padding,
    /// downsample phase, font atlas and any supplied external textures.
    ///
    /// Returns `None` for a hidden or unavailable recording, a missing texture,
    /// a visible paint callback or a tile outside the recorder's limits. Keep
    /// GPU callbacks out of the recording and chain them with [BackdropBrush::then].
    pub fn capture<'tex>(
        ui: &'p Ui,
        source: &LayerBackdrop,
        surface: Rect,
        effects: &BackdropEffects,
        texture: impl FnMut(TextureId) -> Option<&'tex ColorImage>,
    ) -> Option<Self> {
        let before = Stamp::new(ui.painter());
        let region = BackdropClip::new(GlassShape::RECTANGLE).render(
            ui,
            source,
            surface,
            effects,
            &BackdropPipeline::default(),
            texture,
        )?;
        let input = Self::from_region(ui.painter(), surface, region)?;
        (before == input.stamp).then_some(input)
    }

    /// Move an existing output from e.g. [BackdropClip::render_chain] into
    /// the brush without copying its pixels. Supply this pass's region in
    /// the painter's layer coordinates and the full, unclipped destination.
    /// For neighborhood filters the region can include an extra sampling
    /// border. Only the intersection with `surface` will be drawn.
    pub fn from_region(
        painter: &'p Painter,
        surface: Rect,
        region: BackdropRegion,
    ) -> Option<Self> {
        let BackdropRegion { rect, image } = region;
        if !valid_image(&image) {
            return None;
        }
        let size = image.size.map(|n| n as u32);
        Self::new(painter, surface, rect, size, Source::Pixels(image))
    }

    fn new(
        painter: &'p Painter,
        surface: Rect,
        rect: Rect,
        size: [u32; 2],
        source: Source,
    ) -> Option<Self> {
        let valid = |r: Rect| r.is_positive() && r.is_finite() && r.size().is_finite();
        if !valid(surface)
            || !valid(rect)
            || !rect
                .intersect(surface)
                .intersect(painter.clip_rect())
                .is_positive()
        {
            return None;
        }
        let origin = (rect.min - surface.min) / surface.size();
        let scale = rect.size() / surface.size();
        if !origin.is_finite() || !scale.is_finite() {
            return None;
        }
        Some(Self {
            painter,
            stamp: Stamp::new(painter),
            surface,
            rect,
            capture: Arc::new(Capture {
                size,
                source: Mutex::new(source),
            }),
            surface_uv: [origin.x, origin.y, scale.x, scale.y],
        })
    }

    /// Input image bounds in local painter points, including the tile origin.
    pub fn rect(&self) -> Rect {
        self.rect
    }

    /// Actual texture dimensions, preserved through every intermediate pass.
    pub fn size_px(&self) -> [u32; 2] {
        self.capture.size
    }

    /// Pass this vec4f as a uniform `t`. The full panel's normalized coordinates
    /// at each fragment are `t.xy + uv * t.zw`, including fractional clipping.
    pub fn surface_uv(&self) -> [f32; 4] {
        self.surface_uv
    }
}

impl RuntimeShader {
    /// Replace the named texture for this draw only. All other inputs and
    /// uniforms are frozen as in [Self::as_brush]. The reusable program never
    /// retains the recorded pixels, including on a failed bind.
    pub fn with_backdrop<'a>(
        &self,
        name: &str,
        input: &'a BackdropInput<'a>,
    ) -> Result<BackdropBrush<'a>, ShaderError> {
        let mut shader = self.clone();
        shader.bind(name, Input::Backdrop(input.capture.clone()))?;
        Ok(BackdropBrush {
            input,
            brush: shader.into_brush()?,
        })
    }
}

/// A pass-local brush. All its custom stages run on the native GPU. No
/// intermediate image goes back through the software backdrop recorder.
#[must_use]
pub struct BackdropBrush<'a> {
    input: &'a BackdropInput<'a>,
    brush: ShaderBrush,
}

impl<'a> BackdropBrush<'a> {
    /// Feed this result into a named texture on a post-processing shader.
    /// Child renders use premultiplied RGBA8, at the input's exact pixel size.
    /// The usual [RuntimeShader::set_input_shader] nesting limit applies.
    pub fn then(&self, name: &str, shader: &RuntimeShader) -> Result<Self, ShaderError> {
        let mut next = shader.clone();
        next.set_input_shader(name, &self.brush, self.input.size_px())?;
        Ok(Self {
            input: self.input,
            brush: next.into_brush()?,
        })
    }

    /// Draw on the original painter in this pass, respecting its opacity
    /// and clip. Only the final stage blends into the foreground. Keep the
    /// layer transform fixed until the pass ends, when egui applies it.
    pub fn paint(&self) -> Result<(), ShaderError> {
        let input = self.input;
        let painter = input.painter;
        if Stamp::new(painter) != input.stamp {
            return Err(ShaderError::Input("expired backdrop capture".into()));
        }
        // Capture already snapped the image to the device grid. Cropping
        // its UVs at a fractional screen edge would shift the sample centers
        // even though egui rounds the callback viewport to the same pixels.
        let screen = painter
            .ctx()
            .screen_rect()
            .round_to_pixels(painter.pixels_per_point());
        self.brush
            .paint_in(&painter.with_clip_rect(input.surface), input.rect, screen)
    }
}
