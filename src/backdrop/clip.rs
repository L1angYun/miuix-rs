// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from DrawBackdropModifier.kt and internal/ShapeProvider.kt (Apache-2.0).

use super::{
    BackdropEffectChain, BackdropEffects, BackdropPipeline, BackdropRegion, BackdropSample,
    LayerBackdrop, chain::Plan,
};
use crate::GlassShape;
use egui::{Color32, ColorImage, Pos2, Rect, TextureId, Ui, Vec2};

/// A reusable, antialiased Miuix silhouette for one software backdrop.
/// Retain it between frames. Only the last outline's partially covered and
/// transparent spans are stored, never the captured colors or a mask image.
///
/// ```
/// # fn panel(ui: &egui::Ui, source: &miuix::LayerBackdrop, panel: egui::Rect) {
/// use miuix::{BackdropClip, BackdropEffects, BackdropPipeline, GlassShape};
/// let mut clip = BackdropClip::new(GlassShape::CAPSULE);
/// let effects = BackdropEffects::new().blur(egui::Vec2::splat(20.));
/// let region = clip.render(ui, source, panel, &effects, &BackdropPipeline::default(), |_| None);
/// # }
/// ```
#[derive(Default)]
pub struct BackdropClip {
    /// Read on each draw so animated corners invalidate the cached coverage.
    pub shape: GlassShape,
    key: Option<Key>,
    spans: Vec<Span>,
}

#[derive(Clone, Copy, PartialEq)]
struct Key {
    shape: GlassShape,
    rtl: bool,
    points: Vec2,
    density: f32,
    // Pixel offset of the full silhouette relative to the clipped tile.
    offset: Vec2,
    size: [usize; 2],
}

struct Span {
    start: usize,
    end: usize,
    alpha: u8,
}

impl BackdropClip {
    pub fn new(shape: GlassShape) -> Self {
        Self {
            shape,
            ..Default::default()
        }
    }

    /// Render the visible part of `rect` at the consumer layer's physical
    /// resolution. Shape corners use the UI's reading direction. The outline
    /// clips the whole group, including front drawing and any pipeline mask.
    /// A translated or scaled consumer still samples the same screen pixels.
    pub fn render<'a>(
        &mut self,
        ui: &Ui,
        source: &LayerBackdrop,
        rect: Rect,
        effects: &BackdropEffects,
        pipeline: &BackdropPipeline<'_>,
        texture: impl FnMut(TextureId) -> Option<&'a ColorImage>,
    ) -> Option<BackdropRegion> {
        self.render_plan(ui, source, rect, effects.plan(), pipeline, texture)
    }

    /// As [Self::render], with custom software filters interleaved with
    /// built-in passes. Filter the padded input before clipping the result.
    pub fn render_chain<'a>(
        &mut self,
        ui: &Ui,
        source: &LayerBackdrop,
        rect: Rect,
        chain: &BackdropEffectChain<'_>,
        pipeline: &BackdropPipeline<'_>,
        texture: impl FnMut(TextureId) -> Option<&'a ColorImage>,
    ) -> Option<BackdropRegion> {
        self.render_plan(ui, source, rect, chain.plan(), pipeline, texture)
    }

    fn render_plan<'a>(
        &mut self,
        ui: &Ui,
        source: &LayerBackdrop,
        rect: Rect,
        plan: Plan<'_>,
        pipeline: &BackdropPipeline<'_>,
        texture: impl FnMut(TextureId) -> Option<&'a ColorImage>,
    ) -> Option<BackdropRegion> {
        if !pipeline.clip_rect.is_positive() {
            return None;
        }
        let pipeline = BackdropPipeline {
            clip_rect: pipeline.clip_rect.intersect(ui.clip_rect()),
            ..*pipeline
        };
        source.sample_with_transform(ui, rect, plan.first, |sample, consumer| {
            // Tessellate exactly as egui does, in viewport points, so zoom
            // cannot select a different font atlas or snap in the wrong grid.
            let density = sample.pixels_per_point;
            let view = sample.screen_rect;
            let sample = BackdropSample {
                to_consumer: consumer * sample.to_consumer,
                source_rect: consumer * sample.source_rect,
                rect: consumer * rect,
                ..sample
            };
            let mut region = sample.render_layers(&pipeline, consumer, plan, texture)?;
            let origin = ((region.rect.min - view.min) * density).round();
            let key = Key {
                shape: self.shape,
                rtl: crate::controls::reading_rtl(ui),
                points: rect.size(),
                density: density * consumer.scaling,
                offset: (sample.rect.min - view.min) * density - origin,
                size: region.image.size,
            };
            self.apply(key, &mut region.image);
            region.rect = consumer.inverse() * region.rect;
            Some(region)
        })
    }

    /// Mask an isolated image in place, like GlassOverlays.drawGlassMask.
    /// The image spans the whole shape at the supplied physical pixels per
    /// logical point. Only edge coverage is cached, so each call should
    /// receive a fresh, unmasked image. Invalid dimensions are ignored.
    pub fn mask_image(&mut self, image: &mut ColorImage, pixels_per_point: f32, rtl: bool) {
        let [width, height] = image.size;
        if width == 0
            || height == 0
            || width.checked_mul(height) != Some(image.pixels.len())
            || !pixels_per_point.is_finite()
            || pixels_per_point <= 0.
        {
            return;
        }
        let points = Vec2::new(width as f32, height as f32) / pixels_per_point;
        if !points.is_finite() {
            return;
        }
        let key = Key {
            shape: self.shape,
            rtl,
            points,
            density: pixels_per_point,
            offset: Vec2::ZERO,
            size: image.size,
        };
        self.apply(key, image);
    }

    fn apply(&mut self, key: Key, image: &mut ColorImage) {
        if self.key != Some(key) {
            self.spans.clear();
            key.coverage(&mut self.spans);
            self.key = Some(key);
        }
        for span in &self.spans {
            let pixels = &mut image.pixels[span.start..span.end];
            if span.alpha == 0 {
                pixels.fill(Color32::TRANSPARENT);
            } else {
                for pixel in pixels {
                    *pixel = pixel.gamma_multiply_u8(span.alpha);
                }
            }
        }
    }
}

impl Key {
    fn coverage(self, spans: &mut Vec<Span>) {
        let [width, height] = self.size;
        if self.shape == GlassShape::RECTANGLE
            && self.offset.max_elem() <= 0.
            && (self.offset + self.points * self.density - Vec2::new(width as f32, height as f32))
                .min_elem()
                >= 0.
        {
            return;
        }
        let rect = Rect::from_min_size(Pos2::ZERO, self.points);
        let contour = self.shape.contour(rect, self.rtl);
        let local = |p: Pos2| p.to_vec2() * self.density + self.offset;
        // Integrate each directed edge through the rows it crosses. The
        // changes in coverage live at the boundary, so a wide opaque center
        // costs no storage or per-pixel work. Each closed row sums to zero.
        let mut changes = Vec::new();
        for (&a, &b) in contour.iter().zip(contour.iter().cycle().skip(1)) {
            let (a, b) = (local(a), local(b));
            if a.y == b.y {
                continue;
            }
            let (lo, hi, sign) = if a.y < b.y { (a, b, -1.) } else { (b, a, 1.) };
            let (bottom, top) = (f64::from(hi.y), f64::from(lo.y));
            let slope = (f64::from(hi.x) - f64::from(lo.x)) / (bottom - top);
            let x = |y: f64| f64::from(lo.x) + (y - top) * slope;
            for row in top as usize..(bottom.ceil() as usize).min(height) {
                let start = top.max(row as f64);
                let end = bottom.min((row + 1) as f64);
                distribute(
                    &mut changes,
                    row * width,
                    width,
                    x(start),
                    x(end),
                    sign * (end - start),
                );
            }
        }
        changes.sort_unstable_by_key(|&(index, _)| index);
        let mut start = 0;
        let mut coverage = 0.0_f64;
        for (end, delta) in changes.into_iter().chain([(width * height, 0.)]) {
            if start < end {
                let alpha = (coverage * 255.).round() as u8;
                if alpha < 255 {
                    spans.push(Span { start, end, alpha });
                }
                start = end;
            }
            coverage += delta;
        }
    }
}

// A vertical strip at x contributes linearly to two adjacent boundaries.
// Over each crossed column the midpoint integrates those weights exactly.
// Clamping at both ends keeps work bounded even for a tiny visible tile.
fn distribute(
    changes: &mut Vec<(usize, f64)>,
    row: usize,
    width: usize,
    a: f64,
    b: f64,
    weight: f64,
) {
    let (left, right) = (a.min(b), a.max(b));
    let limit = width as f64;
    if right <= 0. || left >= limit {
        changes.push((row + if right <= 0. { 0 } else { width }, weight));
        return;
    }
    let mut split = |column: usize, fraction: f64, area: f64| {
        changes.push((row + column, area * (1. - fraction)));
        if fraction > 0. {
            changes.push((row + column + 1, area * fraction));
        }
    };
    if left == right {
        split(left as usize, left.fract(), weight);
        return;
    }
    let scale = weight / (right - left);
    for column in left as usize..(right.min(limit).ceil() as usize) {
        let lo = left.max(column as f64);
        let hi = right.min((column + 1) as f64);
        split(column, (lo + hi) * 0.5 - column as f64, (hi - lo) * scale);
    }
    if left < 0. {
        changes.push((row, -left * scale));
    }
    if right > limit {
        changes.push((row + width, (right - limit) * scale));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::vec2;

    #[test]
    fn isolated_glass_mask_tracks_density_direction_and_fresh_premultiplied_colors() {
        let mut clip = BackdropClip::new(GlassShape::corners(6., 0., 0., 0.).extension(1.));
        let mut white = ColorImage::filled([32, 24], Color32::WHITE);
        clip.mask_image(&mut white, 2., false);
        assert_eq!(white[(2, 2)], Color32::TRANSPARENT);
        assert_eq!(white[(31, 0)], Color32::WHITE);
        assert!(white.pixels.iter().any(|p| (1..255).contains(&p.a())));

        let tint = Color32::from_rgba_unmultiplied(90, 157, 220, 129);
        let mut image = ColorImage::filled(white.size, tint);
        clip.mask_image(&mut image, 2., false);
        for (actual, mask) in image.pixels.iter().zip(white.pixels) {
            assert_eq!(*actual, tint.gamma_multiply_u8(mask.a()));
        }
        image.pixels.fill(tint);
        clip.mask_image(&mut image, 1., false);
        assert_eq!(image[(2, 2)], tint);
        assert_eq!(image[(0, 0)], Color32::TRANSPARENT);
        image.pixels.fill(tint);
        clip.mask_image(&mut image, 1., true);
        assert_eq!(image[(0, 0)], tint);
        assert_eq!(image[(31, 0)], Color32::TRANSPARENT);
        image.pixels.fill(tint);
        clip.mask_image(&mut image, 0., true);
        assert!(image.pixels.iter().all(|c| *c == tint));
    }

    #[test]
    fn subpixel_coverage_integrates_clipped_rows_and_modulates_all_channels() {
        let mut clip = BackdropClip::new(GlassShape::RECTANGLE);
        let key = Key {
            shape: clip.shape,
            rtl: false,
            points: vec2(3.25, 2.25),
            density: 1.,
            offset: vec2(0.25, -0.5),
            size: [4, 2],
        };
        for color in [
            Color32::WHITE,
            Color32::from_rgba_unmultiplied(12, 99, 210, 135),
        ] {
            let mut image = ColorImage::filled(key.size, color);
            clip.apply(key, &mut image);
            let coverage = [191, 255, 255, 128, 143, 191, 191, 96];
            assert_eq!(image.pixels, coverage.map(|a| color.gamma_multiply_u8(a)));
        }
    }

    #[test]
    fn shape_and_direction_invalidate_coverage_and_tiles_share_the_full_outline() {
        let mut clip = BackdropClip::new(GlassShape::CAPSULE);
        let mut key = Key {
            shape: clip.shape,
            rtl: false,
            points: vec2(360., 64.),
            density: 2.,
            offset: Vec2::ZERO,
            size: [720, 128],
        };
        let mut panel = ColorImage::filled(key.size, Color32::WHITE);
        clip.apply(key, &mut panel);
        assert_eq!(panel[(0, 0)], Color32::TRANSPARENT);
        assert_eq!(panel[(360, 0)], Color32::WHITE);
        assert!(panel.pixels.iter().any(|c| (1..255).contains(&c.a())));
        // Even the bounding boxes of both tips occupy just 142 columns.
        let touched = clip.spans.iter().map(|s| s.end - s.start).sum::<usize>();
        assert!(touched <= 142 * panel.height());
        let mut tile = ColorImage::filled([40, 26], Color32::WHITE);
        clip.apply(
            Key {
                offset: vec2(-8., -3.),
                size: tile.size,
                ..key
            },
            &mut tile,
        );
        for y in 0..tile.height() {
            for x in 0..tile.width() {
                assert_eq!(tile[(x, y)], panel[(x + 8, y + 3)]);
            }
        }
        key.shape = GlassShape::corners(16., 0., 0., 0.);
        panel.pixels.fill(Color32::WHITE);
        clip.apply(key, &mut panel);
        assert_eq!(panel[(0, 0)], Color32::TRANSPARENT);
        assert_eq!(panel[(719, 0)], Color32::WHITE);
        key.rtl = true;
        panel.pixels.fill(Color32::WHITE);
        clip.apply(key, &mut panel);
        assert_eq!(panel[(0, 0)], Color32::WHITE);
        assert_eq!(panel[(719, 0)], Color32::TRANSPARENT);
    }
}
