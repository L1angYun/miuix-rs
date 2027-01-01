// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

//! Software counterpart of BackdropEffectScope.effect.

use super::{BackdropEffects, effects::valid_image};
use egui::{Color32, ColorImage, Pos2, Rect, Vec2, pos2, vec2};

/// Read-only input to one custom pass. All taps see the completed preceding
/// pass as 8-bit premultiplied sRGBA, even when reading a pixel already visited
/// in this pass.
pub struct BackdropPixel<'a> {
    input: &'a ColorImage,
    xy: [usize; 2],
    radius: [i32; 2],
    /// Pixel center relative to the full consumer, in physical pixels.
    /// Can be outside the surface when a later pass needs padding.
    pub position: Pos2,
    /// Unclipped consumer size in physical pixels.
    pub size: Vec2,
    /// Includes consumer layer zoom.
    pub pixels_per_point: f32,
}

impl BackdropPixel<'_> {
    /// Read a premultiplied sRGBA pixel at a physical pixel offset.
    /// Clamp each axis to its declared radius, then to the captured input.
    pub fn sample(&self, dx: i32, dy: i32) -> Color32 {
        let coord = |axis: usize, delta: i32| {
            let r = self.radius[axis];
            self.xy[axis]
                .saturating_add_signed(delta.clamp(-r, r) as isize)
                .min(self.input.size[axis] - 1)
        };
        self.input[(coord(0, dx), coord(1, dy))]
    }
}

/// Ordered software filters. Each built-in segment uses its own blur,
/// terminal gradient blend and dither settings. Custom passes run at full
/// resolution between segments. Use [super::BackdropClip::render_chain] to
/// compose the result with the usual layers and masks.
#[must_use]
pub struct BackdropEffectChain<'a> {
    first: BackdropEffects,
    stages: Vec<Stage<'a>>,
}

enum Stage<'a> {
    BuiltIn(BackdropEffects),
    Custom(Vec2, Box<dyn Fn(BackdropPixel<'_>) -> Color32 + 'a>),
}

impl BackdropEffects {
    /// Insert a software filter after these effects. Declare the maximum
    /// sampling distance on each axis in logical points. It is rounded up
    /// to physical pixels. Negative or non-finite axes become zero.
    /// The callback should depend only on its input and immutable parameters:
    /// padded pixels may be visited more than once when rendering tiles.
    ///
    /// ```
    /// # fn panel(ui: &egui::Ui, source: &miuix::LayerBackdrop, rect: egui::Rect) {
    /// use miuix::{BackdropClip, BackdropEffects, BackdropPipeline, GlassShape};
    /// use egui::{Color32, vec2};
    /// let chain = BackdropEffects::new()
    ///     .blur(vec2(4., 4.))
    ///     .effect(vec2(1., 0.), |p| {
    ///         let left = p.sample(-1, 0);
    ///         left.lerp_to_gamma(p.sample(1, 0), 0.5)
    ///     })
    ///     .then(BackdropEffects::new().tint(Color32::from_white_alpha(32)));
    /// let mut clip = BackdropClip::new(GlassShape::RECTANGLE);
    /// let region = clip.render_chain(ui, source, rect, &chain, &BackdropPipeline::default(), |_| None);
    /// # }
    /// ```
    pub fn effect<'a>(
        self,
        radius: Vec2,
        filter: impl Fn(BackdropPixel<'_>) -> Color32 + 'a,
    ) -> BackdropEffectChain<'a> {
        BackdropEffectChain {
            first: self,
            stages: vec![Stage::Custom(radius, Box::new(filter))],
        }
    }

    pub(super) fn plan(&self) -> Plan<'_> {
        Plan {
            first: self,
            stages: &[],
        }
    }
}

impl<'a> BackdropEffectChain<'a> {
    /// Append another neighborhood filter. See [BackdropEffects::effect].
    pub fn effect(
        mut self,
        radius: Vec2,
        filter: impl Fn(BackdropPixel<'_>) -> Color32 + 'a,
    ) -> Self {
        self.stages.push(Stage::Custom(radius, Box::new(filter)));
        self
    }

    /// Append a built-in segment.
    pub fn then(mut self, effects: BackdropEffects) -> Self {
        self.stages.push(Stage::BuiltIn(effects));
        self
    }

    /// Filter an entire image in place. Invalid images or densities are ignored.
    /// Zero-radius passes update pixels directly. If a callback panics, the
    /// image can contain partial results.
    pub fn apply(&self, image: &mut ColorImage, pixels_per_point: f32) {
        if !valid_image(image) || !pixels_per_point.is_finite() || pixels_per_point <= 0. {
            return;
        }
        let size = vec2(image.width() as f32, image.height() as f32);
        let full = Rect::from_min_size(Pos2::ZERO, size);
        self.plan()
            .apply_tile(image, pixels_per_point, full, full, Vec2::ZERO, true);
    }

    pub(super) fn plan(&self) -> Plan<'_> {
        Plan {
            first: &self.first,
            stages: &self.stages,
        }
    }
}

fn radius_px(radius: Vec2, density: f32) -> [i32; 2] {
    [radius.x, radius.y].map(|v| {
        if v.is_finite() && v > 0. {
            (v * density).ceil() as i32
        } else {
            0
        }
    })
}

// Keep the built-in path borrowed and allocation-free. The recording and
// replay must agree on the footprint and phase of every segment.
#[derive(Clone, Copy)]
pub(super) struct Plan<'a> {
    pub first: &'a BackdropEffects,
    stages: &'a [Stage<'a>],
}

impl Plan<'_> {
    pub fn padding(self, density: f32) -> Vec2 {
        self.stages
            .iter()
            .fold(self.first.padding(density), |pad, stage| {
                pad + match stage {
                    Stage::BuiltIn(effects) => effects.padding(density),
                    Stage::Custom(radius, _) => {
                        let [x, y] = radius_px(*radius, density);
                        vec2(x as f32, y as f32)
                    }
                }
            })
    }

    pub fn tile_step(self, density: f32) -> Vec2 {
        self.stages
            .iter()
            .fold(self.first.tile_step(density), |step, stage| match stage {
                Stage::BuiltIn(effects) => step.max(effects.tile_step(density)),
                Stage::Custom(..) => step,
            })
    }

    pub fn apply_tile(
        self,
        image: &mut ColorImage,
        density: f32,
        surface: Rect,
        recording: Rect,
        offset: Vec2,
        source_over: bool,
    ) {
        let origin = recording.min.to_vec2();
        let extent = recording.size();
        let rect = surface.translate(-origin);
        self.first
            .apply_recording(image, density, rect, offset, source_over, extent);
        let mut scratch = Vec::new();
        for stage in self.stages {
            match stage {
                Stage::BuiltIn(effects) => {
                    effects.apply_recording(image, density, rect, offset, source_over, extent)
                }
                Stage::Custom(radius, filter) => {
                    // Reuse the unclipped recording's coordinate system. Moving
                    // fractional panel edges into each tile first can round the
                    // reported size and pixel positions differently per tile.
                    let reference = surface.translate(offset - origin);
                    let radius = radius_px(*radius, density);
                    let width = image.width();
                    let evaluate = |input: &ColorImage, i: usize| {
                        let (x, y) = (i % width, i / width);
                        filter(BackdropPixel {
                            input,
                            xy: [x, y],
                            radius,
                            position: pos2(x as f32 + 0.5, y as f32 + 0.5) + offset
                                - reference.min.to_vec2(),
                            size: reference.size(),
                            pixels_per_point: density,
                        })
                    };
                    if radius == [0, 0] {
                        // Every possible tap clamps to the current pixel.
                        // Finish its reads before overwriting it in place.
                        for i in 0..image.pixels.len() {
                            let color = evaluate(image, i);
                            image.pixels[i] = color;
                        }
                        continue;
                    }
                    scratch.clear();
                    scratch.extend((0..image.pixels.len()).map(|i| evaluate(image, i)));
                    std::mem::swap(&mut image.pixels, &mut scratch);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backdrop::{BlendColorEntry, BlurBlendMode, BlurColors};

    #[test]
    fn pointwise_filter_reuses_storage_after_a_full_precision_blend_stack() {
        // Each red contribution is < 0.5 byte. Rounding after each layer
        // would lose all eight. The ninth layer must be ignored.
        let mut layers = [BlendColorEntry::from_argb(0x01600000, BlurBlendMode::SrcOver); 9];
        layers[8] = BlendColorEntry::from_argb(0xff00ff00, BlurBlendMode::SrcOver);
        let mut image = ColorImage::filled([3, 2], Color32::BLACK);
        let storage = image.pixels.as_ptr();
        BackdropEffects::new()
            .blend_colors(BlurColors::new(layers))
            .effect(Vec2::ZERO, |pixel| {
                let src = pixel.sample(i32::MIN, i32::MAX);
                Color32::from_rgb(0, src.r(), src.g())
            })
            .apply(&mut image, 1.5);
        assert_eq!(image.pixels.as_ptr(), storage);
        assert!(
            image
                .pixels
                .iter()
                .all(|p| *p == Color32::from_rgb(0, 3, 0))
        );
    }

    #[test]
    fn mixed_passes_preserve_snapshot_reads_and_premultiplied_bytes() {
        let a = Color32::from_rgba_premultiplied(1, 2, 3, 4);
        let b = Color32::from_rgb_additive(19, 27, 44);
        let c = Color32::from_rgba_premultiplied(81, 7, 19, 39);
        let mut image = ColorImage::new([4, 1], vec![a, b, c, Color32::WHITE]);
        BackdropEffects::new()
            .effect(Vec2::ZERO, |p| p.sample(-5, 3))
            .effect(vec2(0.25, 0.), |p| p.sample(-1, 0))
            .effect(vec2(f32::NAN, -1.), |p| p.sample(4, -7))
            .effect(vec2(0.25, 0.), |p| p.sample(1, 0))
            .apply(&mut image, 2.);
        assert_eq!(image.pixels, [a, b, c, c]);
    }
}
