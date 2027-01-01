// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from internal/{BlurEffect,LayerRecorder}.kt and DrawBackdropModifier.kt (Apache-2.0).

use super::software::bilinear_at;
use egui::{Color32, ColorImage, Vec2, vec2};

/// Number of texels safe to sample, including one fallback for a sub-texel input.
/// In shader coordinates the last safe center is this count minus 0.5.
pub(crate) fn covered_texels(full_extent: f32, scale: f32, texture_extent: usize) -> usize {
    ((full_extent / scale).floor() as usize).clamp(1, texture_extent.max(1))
}

/// The allocation covers the entire layer. Filter taps stop at the last
/// complete texel, even when the last partial cell would round up anyway.
#[derive(Clone, Copy)]
pub(super) struct RecordingSize {
    pub size: [usize; 2],
    pub covered: [usize; 2],
}

impl RecordingSize {
    pub fn new(full_extent: Vec2, scale: Vec2, first: Vec2) -> Self {
        // Round in the full recording's coordinates before subtracting the
        // tile origin. Fractional levels must keep their phase across tiles.
        let end = (full_extent / scale).ceil().max(Vec2::splat(1.));
        let size = (end - first).max(Vec2::splat(1.));
        let covered = [0, 1].map(|i| {
            covered_texels(full_extent[i], scale[i], end[i] as usize)
                .saturating_sub(first[i] as usize)
                .max(1)
        });
        Self {
            size: [size.x as usize, size.y as usize],
            covered,
        }
    }
}

/// The ordinary shader uses a quarter-octave grid. The box prefilter
/// contributes part of the requested variance, leaving a bounded Gaussian.
pub(super) struct Level {
    pub scale: Vec2,
    sigma: Vec2,
}

impl Level {
    pub fn new(sigma: Vec2) -> Self {
        const BOX_VARIANCE: [f32; 5] = [0., 3.0265, 7.5625, 9., 202.696];
        let sigma = [sigma.x, sigma.y].map(|s| if s.is_finite() { s.max(0.) } else { 0. });
        let level = (sigma[0].max(sigma[1]) / 2.5).clamp(1., 16.).log2();
        let snapped = (level * 4.).round() / 4.;
        let index = (snapped as usize).min(3);
        let implied = BOX_VARIANCE[index]
            + (BOX_VARIANCE[index + 1] - BOX_VARIANCE[index]) * (snapped - index as f32);
        // Preserve the unfiltered axis on directional blurs.
        let [sx, sy] = sigma.map(|s| if s > 0.5 { snapped.exp2() } else { 1. });
        // The pixel-space API also accepts radii whose square exceeds f32.
        let [x, y] = sigma.map(|s| {
            let s = f64::from(s);
            (s * s - f64::from(implied)).max(0.).sqrt() as f32
        });
        let scale = vec2(sx, sy);
        Self {
            scale,
            sigma: vec2(x, y) / scale,
        }
    }

    pub fn padding(&self) -> Vec2 {
        // Both downsampled axes need room for the box prefilter even when
        // its variance completely absorbs the smaller Gaussian. Conversely
        // a full-resolution axis below the filter threshold reads no taps.
        let reach = if self.sigma.max_elem() <= 3. { 9. } else { 13. };
        let padding = |axis: usize| {
            if self.scale[axis] > 1. || self.sigma[axis] > 0.5 {
                reach * self.scale[axis]
            } else {
                0.
            }
        };
        vec2(padding(0), padding(1)).ceil()
    }

    pub fn apply(
        &self,
        image: &mut ColorImage,
        offset: Vec2,
        full_extent: Vec2,
        filter: impl FnOnce(&mut ColorImage, Vec2, [usize; 2]),
    ) {
        let full_size = vec2(image.width() as f32, image.height() as f32);
        let step = self.scale;
        let first = (offset / step).floor();
        let recording = RecordingSize::new(offset + full_extent.min(full_size), step, first);
        if step.max_elem() <= 1. || image.pixels.is_empty() {
            filter(image, self.sigma, recording.covered);
            return;
        }
        let mut level = ColorImage::filled(recording.size, Color32::TRANSPARENT);
        // The direct CPU box pass bypasses the GPU cascade. Its source can
        // itself have a partial edge, especially for a one-cell output.
        let last_col = covered_texels(full_extent.x, 1., image.width()) - 1;
        let last_row = covered_texels(full_extent.y, 1., image.height()) - 1;
        // Average every covered texel once for integral scales. Fractional
        // edge weights give the same footprint for intermediate levels.
        // Both the recording and the replay use the selected scale, even
        // if the texture dimensions round up. Stretching the level
        // to the target would move its sampling phase with each resize.
        for y in 0..level.height() {
            for x in 0..level.width() {
                let cell = first
                    + vec2(
                        x.min(recording.covered[0] - 1) as f32,
                        y.min(recording.covered[1] - 1) as f32,
                    );
                let lo = (cell * step - offset).max(Vec2::ZERO);
                let hi = ((cell + Vec2::splat(1.)) * step - offset).min(full_size);
                let mut sum = [0.; 4];
                for row in lo.y as usize..hi.y.ceil() as usize {
                    let h = hi.y.min(row as f32 + 1.) - lo.y.max(row as f32);
                    for col in lo.x as usize..hi.x.ceil() as usize {
                        let w = hi.x.min(col as f32 + 1.) - lo.x.max(col as f32);
                        let src = image[(col.min(last_col), row.min(last_row))];
                        for i in 0..4 {
                            sum[i] += src[i] as f32 * (h * w);
                        }
                    }
                }
                let area = (hi.x - lo.x) * (hi.y - lo.y);
                let [r, g, b, a] = sum.map(|v| (v / area).round() as u8);
                level[(x, y)] = Color32::from_rgba_premultiplied(r, g, b, a);
            }
        }
        filter(&mut level, self.sigma, recording.covered);
        for y in 0..image.height() {
            for x in 0..image.width() {
                let p = (offset + vec2(x as f32 + 0.5, y as f32 + 0.5)) / step - first;
                image[(x, y)] = bilinear_at(&level, p);
            }
        }
    }
}
