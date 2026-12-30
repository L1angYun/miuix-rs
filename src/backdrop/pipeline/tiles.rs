// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from DrawBackdropModifier.kt (Apache-2.0).

use super::{BackdropPipeline, BackdropRegion, BackdropSample, PixelGrid, Plan};
use crate::backdrop::{
    BackdropClip, BackdropEffectChain, BackdropEffects, LayerBackdrop, MAX_OFFSCREEN_PX,
    valid_area, valid_transform,
};
#[cfg(test)]
use egui::Pos2;
use egui::{ColorImage, Rect, TextureId, Ui, Vec2, emath::TSTransform, vec2};

#[cfg(test)]
mod tests;

type Input = (Rect, Vec2);

// An external texture can be shared by several tiles and their halos.
// Keep borrowed views only for the duration of a single stream.
fn resolve_once<'a>(
    mut texture: impl FnMut(TextureId) -> Option<&'a ColorImage>,
) -> impl FnMut(TextureId) -> Option<&'a ColorImage> {
    let mut resolved = std::collections::HashMap::new();
    move |id| *resolved.entry(id).or_insert_with(|| texture(id))
}

impl BackdropSample<'_> {
    /// Stream the visible panel in non-overlapping, pixel-aligned rectangles,
    /// in row order. Each output is at most 4096 pixels per axis and respects
    /// the host's smaller texture limit. Upload or consume each region at its
    /// own rect using the full UV range. Each external texture ID is resolved
    /// at most once per call. The output tiles do not overlap. For a later
    /// neighborhood pass, first assemble them on a common pixel grid or use
    /// [BackdropClip::render_tiles_with_border].
    ///
    /// Returns `None` on the same failures as [Self::render_region] except
    /// for oversized output. A later failure does not revoke earlier calls
    /// to `emit`. Buffer the results until success if atomic delivery matters.
    ///
    /// ```
    /// # fn stream(s: &miuix::BackdropSample<'_>, upload: impl FnMut(miuix::BackdropRegion)) {
    /// let result = s.render_tiles(&miuix::BackdropPipeline::default(), |_| None, upload);
    /// # }
    /// ```
    pub fn render_tiles<'a>(
        &self,
        pipeline: &BackdropPipeline<'_>,
        texture: impl FnMut(TextureId) -> Option<&'a ColorImage>,
        emit: impl FnMut(BackdropRegion),
    ) -> Option<()> {
        let mut texture = resolve_once(texture);
        Target {
            screen: self.screen_rect,
            density: self.pixels_per_point,
            consumer: TSTransform::IDENTITY,
            limit: self.ctx.input(|i| i.max_texture_side),
            clip: Rect::EVERYTHING,
        }
        .stream(
            self.rect,
            pipeline,
            |p| self.render_region(p, &mut texture),
            emit,
        )
    }

    // A single output can fit while its padded input exceeds the cap.
    // Split only offending axes, using the actual aligned footprint rather
    // than a fixed halo. Each split halves an integer extent. Refuse a
    // footprint too large even for one pixel instead of truncating taps.
    pub(super) fn filter_tiles(
        &self,
        grid: &PixelGrid,
        plan: Plan<'_>,
        bounds: Rect,
        input: Input,
        mut draw: impl FnMut(Rect, Input) -> Option<()>,
    ) -> Option<()> {
        let limit = grid.limit.min(MAX_OFFSCREEN_PX);
        if input.0.size().max_elem() <= limit {
            return draw(bounds, input);
        }
        let mut stack = vec![(bounds, input)];
        while let Some((core, input)) = stack.pop() {
            let size = input.0.size();
            if size.max_elem() <= limit {
                draw(core, input)?;
                continue;
            }
            let axis = usize::from(size.y > size.x);
            let cut = core.min[axis] + (core.size()[axis] * 0.5).floor();
            if cut <= core.min[axis] || cut >= core.max[axis] {
                return None;
            }
            let (mut left, mut right) = (core, core);
            left.max[axis] = cut;
            right.min[axis] = cut;
            for part in [right, left] {
                // Reuse the full recording's origin for the blur grid and
                // the dither phase. Only the output scissor changes.
                if let Some(input) = self.filter_bounds(grid, part, plan)
                    && part.intersect(input.0).is_positive()
                {
                    stack.push((part, input));
                }
            }
        }
        Some(())
    }
}

impl BackdropClip {
    /// Stream [Self::render] in bounded tiles. Pass the original full panel
    /// rectangle, including portions outside the UI clip. Corners and effect
    /// coordinates remain relative to that panel. As in
    /// [BackdropSample::render_tiles], earlier tiles can precede a failure.
    /// Keep the source recording and UI transform fixed while consuming tiles.
    /// This path handles egui layer translation and uniform zoom. A rotated
    /// or nonuniformly scaled quad requires its own inverse sampling grid.
    #[allow(clippy::too_many_arguments)]
    pub fn render_tiles<'a>(
        &mut self,
        ui: &Ui,
        source: &LayerBackdrop,
        rect: Rect,
        effects: &BackdropEffects,
        pipeline: &BackdropPipeline<'_>,
        texture: impl FnMut(TextureId) -> Option<&'a ColorImage>,
        mut emit: impl FnMut(BackdropRegion),
    ) -> Option<()> {
        self.render_tiles_with_border(
            ui,
            source,
            rect,
            effects,
            pipeline,
            [0, 0],
            texture,
            |_, tile| emit(tile),
        )
    }

    /// Include neighboring output pixels for a subsequent tiled filter.
    /// `border_px` is its horizontal and vertical sampling reach in physical
    /// pixels, **in addition** to the internal CPU filter padding. Include
    /// any linear interpolation taps. The border stops at the visible clip.
    ///
    /// `emit(core, region)` receives the non-overlapping destination and the
    /// complete image including its border, both in consumer layer points.
    /// Draw the image at `region.rect` using a painter clipped to `core`.
    /// Keep the original panel as the origin of any gradient or mask.
    /// Never blend the border twice. Returns `None` if the sampling span
    /// cannot fit across an internal seam. For unbounded effects, use one
    /// assembled texture instead. As with [Self::render_tiles], a later
    /// failure can follow earlier calls to `emit`.
    #[allow(clippy::too_many_arguments)]
    pub fn render_tiles_with_border<'a>(
        &mut self,
        ui: &Ui,
        source: &LayerBackdrop,
        rect: Rect,
        effects: &BackdropEffects,
        pipeline: &BackdropPipeline<'_>,
        border_px: [usize; 2],
        texture: impl FnMut(TextureId) -> Option<&'a ColorImage>,
        emit: impl FnMut(Rect, BackdropRegion),
    ) -> Option<()> {
        let mut texture = resolve_once(texture);
        Target::for_ui(ui).stream_with_border(
            rect,
            pipeline,
            border_px,
            |p| self.render(ui, source, rect, effects, p, &mut texture),
            emit,
        )
    }

    /// As [Self::render_tiles] with custom software effects. Each tile reads
    /// all required neighboring pixels before clipping its output.
    #[allow(clippy::too_many_arguments)]
    pub fn render_chain_tiles<'a>(
        &mut self,
        ui: &Ui,
        source: &LayerBackdrop,
        rect: Rect,
        effects: &BackdropEffectChain<'_>,
        pipeline: &BackdropPipeline<'_>,
        texture: impl FnMut(TextureId) -> Option<&'a ColorImage>,
        emit: impl FnMut(BackdropRegion),
    ) -> Option<()> {
        let mut texture = resolve_once(texture);
        Target::for_ui(ui).stream(
            rect,
            pipeline,
            |p| self.render_chain(ui, source, rect, effects, p, &mut texture),
            emit,
        )
    }
}

struct Target {
    screen: Rect,
    density: f32,
    consumer: TSTransform,
    limit: usize,
    clip: Rect,
}

// Reserve one border at outer edges and two in the interior. A fixed
// limit - 2 * border stride would waste most of the first and last tile.
fn spans(
    length: usize,
    limit: usize,
    border: usize,
) -> Option<impl Iterator<Item = std::ops::Range<usize>> + Clone> {
    if limit == 0 || (length > limit && border > (limit - 1) / 2) {
        return None;
    }
    let mut start = 0_usize;
    Some(std::iter::from_fn(move || {
        if start == length {
            return None;
        }
        let end = start.saturating_sub(border).saturating_add(limit);
        let next = if end >= length { length } else { end - border };
        let span = start..next;
        start = next;
        Some(span)
    }))
}

impl Target {
    fn for_ui(ui: &Ui) -> Self {
        Self {
            screen: ui.ctx().screen_rect(),
            density: ui.pixels_per_point(),
            consumer: ui
                .ctx()
                .layer_transform_to_global(ui.layer_id())
                .unwrap_or_default(),
            limit: ui.ctx().input(|i| i.max_texture_side),
            clip: ui.clip_rect(),
        }
    }

    fn stream(
        self,
        rect: Rect,
        pipeline: &BackdropPipeline<'_>,
        render: impl FnMut(&BackdropPipeline<'_>) -> Option<BackdropRegion>,
        mut emit: impl FnMut(BackdropRegion),
    ) -> Option<()> {
        self.stream_with_border(rect, pipeline, [0, 0], render, |_, tile| emit(tile))
    }

    fn stream_with_border(
        self,
        rect: Rect,
        pipeline: &BackdropPipeline<'_>,
        border_px: [usize; 2],
        mut render: impl FnMut(&BackdropPipeline<'_>) -> Option<BackdropRegion>,
        mut emit: impl FnMut(Rect, BackdropRegion),
    ) -> Option<()> {
        let limit = self.limit.min(MAX_OFFSCREEN_PX as usize);
        if limit == 0
            || !valid_area(self.screen)
            || !valid_area(rect)
            || !valid_transform(self.consumer)
            || !self.density.is_finite()
            || self.density <= 0.
            || !self.clip.is_positive()
            || !pipeline.clip_rect.is_positive()
        {
            return None;
        }
        let pixels = TSTransform::from_scaling(self.density);
        let viewport = pixels * self.screen;
        let clip = pipeline.clip_rect.intersect(self.clip);
        let visible = (pixels * (self.consumer * clip))
            .intersect(pixels * (self.consumer * rect))
            .intersect(viewport);
        let bounds = Rect::from_min_max(visible.min.round(), visible.max.round());
        // Larger physical coordinates lose the half-pixel centers used for
        // tessellation and an exact round trip to the caller's coordinates.
        let limit_px = (1 << 23) as f32;
        if !valid_area(bounds)
            || bounds.min.to_vec2().min_elem() < -limit_px
            || bounds.max.to_vec2().max_elem() > limit_px
        {
            return None;
        }
        if bounds.size().max_elem() <= limit as f32 {
            let tile = render(pipeline)?;
            emit(tile.rect, tile);
            return Some(());
        }
        let (width, height) = (bounds.width() as usize, bounds.height() as usize);
        let columns = spans(width, limit, border_px[0])?;
        let rows = spans(height, limit, border_px[1])?;
        let border = vec2(
            border_px[0].min(limit) as f32,
            border_px[1].min(limit) as f32,
        );
        let to_local = |r: Rect| self.consumer.inverse() * (pixels.inverse() * r);
        // Use integer steps, even for translated or zoomed layers. Only the
        // scissor is tiled. The full panel defines the mask and gradient.
        for y in rows {
            for x in columns.clone() {
                let core = Rect::from_min_max(
                    bounds.min + vec2(x.start as f32, y.start as f32),
                    bounds.min + vec2(x.end as f32, y.end as f32),
                );
                let input = core.expand2(border).intersect(bounds);
                let tile = render(&BackdropPipeline {
                    clip_rect: clip.intersect(to_local(input)),
                    ..*pipeline
                })?;
                let actual = pixels * (self.consumer * tile.rect);
                if tile.image.size != [input.width() as usize, input.height() as usize]
                    || actual.min.round() != input.min
                    || actual.max.round() != input.max
                {
                    return None;
                }
                emit(to_local(core), tile);
            }
        }
        Some(())
    }
}
