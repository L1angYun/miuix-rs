// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from DrawBackdropModifier.kt (Apache-2.0).

use super::{
    BackdropSample, BlurBlendMode, blend::composite_content, chain::Plan, software::PixelGrid,
};
use egui::{Color32, ColorImage, Rect, TextureId, emath::TSTransform, epaint::ClippedShape};

mod tiles;

/// Commands surrounding the filtered backdrop, in consumer layer points.
/// Pass the painter's clip to [Self::clip_rect] to skip hidden parts of a
/// scrolling surface. The effect ramp still spans the entire consumer.
#[derive(Clone, Copy, Debug)]
pub struct BackdropPipeline<'a> {
    /// Rectangular scissor, applied after filtering.
    pub clip_rect: Rect,
    /// Drawn beneath the filtered backdrop. This layer stays sharp.
    pub behind: &'a [ClippedShape],
    /// Overlays between the filtered backdrop and the children.
    pub surface: &'a [ClippedShape],
    /// Children in paint order.
    pub content: &'a [ClippedShape],
    /// Standard modes from [BlurBlendMode::Clear] through [BlurBlendMode::Luminosity].
    /// Non-default modes blend the entire child layer once, including its
    /// transparent pixels. Use [BlurBlendMode::DstIn] for a text cutout.
    pub content_blend: BlurBlendMode,
    /// Drawn after the children, outside their blend group.
    pub front: &'a [ClippedShape],
    /// Optional shape clip. The combined alpha of these commands masks all
    /// layers, including the front. An empty mask clears the entire result.
    pub mask: Option<&'a [ClippedShape]>,
}

impl Default for BackdropPipeline<'_> {
    fn default() -> Self {
        Self {
            clip_rect: Rect::EVERYTHING,
            behind: &[],
            surface: &[],
            content: &[],
            content_blend: BlurBlendMode::SrcOver,
            front: &[],
            mask: None,
        }
    }
}

/// A tightly cropped panel. Draw the full image at [Self::rect] using UVs
/// from zero to one. No screen-sized backing image or blur padding is retained.
pub struct BackdropRegion {
    /// Pixel-aligned bounds in consumer layer points.
    pub rect: Rect,
    pub image: ColorImage,
}

impl BackdropSample<'_> {
    /// Composite a visible panel or tile, loading external textures on demand
    /// as in [Self::image_with]. Returns `None` for an empty clip, unsupported
    /// content blend, missing visible texture, visible paint callback or oversized
    /// output. Padded inputs are tiled automatically. A single pixel must still
    /// fit with its entire filter footprint. For output exceeding the texture
    /// limit use [Self::render_tiles]. The screen itself can exceed the limit.
    /// A layer discarded by the blend mode needs no texture or drawing commands.
    /// For a reusable Miuix outline or transformed UI, see [super::BackdropClip].
    ///
    /// ```
    /// # fn panel(ui: &egui::Ui, source: &miuix::LayerBackdrop, rect: egui::Rect) {
    /// use egui::{Color32, Shape, Vec2, epaint::ClippedShape};
    /// use miuix::{BackdropEffects, BackdropPipeline};
    /// let mask = [ClippedShape {
    ///     clip_rect: rect,
    ///     shape: Shape::rect_filled(rect, 12, Color32::WHITE),
    /// }];
    /// let pipeline = BackdropPipeline {
    ///     clip_rect: ui.clip_rect(),
    ///     mask: Some(&mask),
    ///     ..Default::default()
    /// };
    /// let effects = BackdropEffects::new().blur(Vec2::splat(20.));
    /// let region = source.sample(ui, rect, &effects, |s| s.render_region(&pipeline, |_| None));
    /// # }
    /// ```
    pub fn render_region<'a>(
        &self,
        pipeline: &BackdropPipeline<'_>,
        texture: impl FnMut(TextureId) -> Option<&'a ColorImage>,
    ) -> Option<BackdropRegion> {
        self.render_layers(
            pipeline,
            TSTransform::IDENTITY,
            self.effects.plan(),
            texture,
        )
    }

    pub(super) fn render_layers<'a>(
        &self,
        pipeline: &BackdropPipeline<'_>,
        consumer: TSTransform,
        plan: Plan<'_>,
        mut texture: impl FnMut(TextureId) -> Option<&'a ColorImage>,
    ) -> Option<BackdropRegion> {
        if !pipeline.clip_rect.is_positive()
            || pipeline.content_blend as u8 > BlurBlendMode::Luminosity as u8
        {
            return None;
        }
        let grid = PixelGrid::new(self, consumer.scaling)?;
        let visible = (grid.to_pixels * (consumer * pipeline.clip_rect))
            .intersect(grid.surface)
            .intersect(grid.screen);
        let bounds = Rect::from_min_max(visible.min.round(), visible.max.round());
        if !bounds.is_positive() || bounds.size().max_elem() > grid.limit {
            return None;
        }
        let size = [bounds.width() as usize, bounds.height() as usize];
        let transform = grid.local(bounds);
        let clear = || ColorImage::filled(size, Color32::TRANSPARENT);
        let region = |image| {
            Some(BackdropRegion {
                rect: grid.to_pixels.inverse() * bounds,
                image,
            })
        };
        if matches!(pipeline.mask, Some([])) {
            return region(clear());
        }
        let paint = |target: &mut ColorImage, commands: &[ClippedShape], textures: &mut _| {
            if commands.is_empty() {
                return Some(());
            }
            // Only the captured backdrop originates in the source layer.
            BackdropSample {
                shapes: commands,
                to_consumer: consumer,
                ..*self
            }
            .draw_into(target, transform, textures)
        };

        // These Porter-Duff operators discard one or both isolated layers.
        // In particular an empty DstIn mask should not render a blurred page.
        use BlurBlendMode::{Clear, Dst, DstAtop, DstIn, Modulate, Src, SrcIn, SrcOut, SrcOver};
        let mode = match pipeline.content_blend {
            SrcIn | DstIn | SrcOut | DstAtop | Modulate if pipeline.content.is_empty() => Clear,
            mode => mode,
        };
        let discard_surface = matches!(mode, Clear | Src);
        let input = if discard_surface {
            None
        } else {
            self.filter_bounds(&grid, visible, plan)
        };
        let mut image = if discard_surface {
            clear()
        } else if let Some(input) = input
            && pipeline.behind.is_empty()
            && input.0 == bounds
        {
            // Reuse the filtered allocation when no padding needs trimming.
            self.filtered(&grid, input, plan, mode == SrcOver, &mut texture)?
        } else {
            let mut image = clear();
            paint(&mut image, pipeline.behind, &mut texture)?;
            if let Some(input) = input {
                self.filter_tiles(&grid, plan, bounds, input, |core, input| {
                    let source =
                        self.filtered(&grid, input, plan, mode == SrcOver, &mut texture)?;
                    overlay(
                        &mut image,
                        bounds,
                        &source,
                        input.0,
                        core,
                        pipeline.behind.is_empty(),
                    );
                    Some(())
                })?;
            }
            image
        };
        if !discard_surface {
            paint(&mut image, pipeline.surface, &mut texture)?;
        }
        let mut scratch = None;
        if matches!(mode, SrcOver | Src) {
            paint(&mut image, pipeline.content, &mut texture)?;
        } else if !matches!(mode, Clear | Dst) {
            let mut layer = clear();
            paint(&mut layer, pipeline.content, &mut texture)?;
            composite_content(&mut image.pixels, &layer.pixels, mode);
            scratch = Some(layer);
        }
        paint(&mut image, pipeline.front, &mut texture)?;
        if let Some(mask) = pipeline.mask {
            let mut layer = if let Some(mut layer) = scratch {
                layer.pixels.fill(Color32::TRANSPARENT);
                layer
            } else {
                clear()
            };
            paint(&mut layer, mask, &mut texture)?;
            composite_content(&mut image.pixels, &layer.pixels, BlurBlendMode::DstIn);
        }
        region(image)
    }
}

// Destination and padded input can each extend beyond the other. Copy just
// the visible part, retaining the behind layer wherever the source is clear.
fn overlay(
    dst: &mut ColorImage,
    bounds: Rect,
    src: &ColorImage,
    input: Rect,
    core: Rect,
    clear: bool,
) {
    // Neighboring inputs may overlap. Only the disjoint cores paint.
    let overlap = core.intersect(input);
    if !overlap.is_positive() {
        return;
    }
    let d = overlap.min - bounds.min;
    let s = overlap.min - input.min;
    let width = overlap.width() as usize;
    for row in 0..overlap.height() as usize {
        let to = (d.y as usize + row) * dst.width() + d.x as usize;
        let from = (s.y as usize + row) * src.width() + s.x as usize;
        let dst = &mut dst.pixels[to..to + width];
        let src = &src.pixels[from..from + width];
        if clear {
            dst.copy_from_slice(src);
        } else {
            for (pixel, &top) in dst.iter_mut().zip(src) {
                *pixel = pixel.blend(top);
            }
        }
    }
}
