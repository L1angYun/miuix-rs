// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from GlassShader.kt (Apache-2.0).

use super::{Sample, Shader};
use egui::{ColorImage, Vec2, vec2};
use std::ops::Range;

// The source shader's fixed Vogel disc, in units of the wide radius.
const DISC: [(f32, f32); 25] = [
    (0.141421, 0.0),
    (-0.180618, 0.165461),
    (0.027646, -0.315017),
    (0.227657, 0.296938),
    (-0.417779, -0.073899),
    (0.395756, -0.251748),
    (-0.132373, 0.49242),
    (-0.252449, -0.486076),
    (0.547714, 0.200024),
    (-0.569805, 0.235207),
    (0.274684, -0.586983),
    (0.202984, 0.647146),
    (-0.611797, -0.354549),
    (0.717707, -0.157786),
    (-0.438006, 0.623018),
    (-0.101189, -0.780872),
    (0.621204, 0.523551),
    (-0.835946, 0.034569),
    (0.609758, -0.606791),
    (-0.040795, 0.882233),
    (-0.580187, -0.695258),
    (0.91908, 0.123661),
    (-0.778735, 0.541823),
    (0.212795, -0.945895),
    (0.492184, 0.858927),
];

impl Shader {
    // Sample the child shader in premultiplied space. The center of the
    // first texel is at 0.5, even when the panel has a fractional origin.
    fn tap(&self, image: &ColorImage, local: Vec2) -> Sample {
        let max_x = image.width() - 1;
        let max_y = image.height() - 1;
        let p = (local + self.origin - Vec2::splat(0.5))
            .max(Vec2::ZERO)
            .min(vec2(max_x as f32, max_y as f32));
        let x = (p.x as usize).min(max_x);
        let y = (p.y as usize).min(max_y);
        let fx = p.x - x as f32;
        let fy = p.y - y as f32;
        let texel = |x, y| {
            let [r, g, b, a] = image[(x, y)].to_array();
            Sample {
                rgb: [r, g, b].map(|value| f32::from(value) / 255.0),
                alpha: f32::from(a) / 255.0,
            }
        };
        let row = |line| {
            let left = texel(x, line);
            if fx == 0.0 {
                left
            } else {
                left.mix(texel((x + 1).min(max_x), line), fx)
            }
        };
        let top = row(y);
        if fy == 0.0 {
            top
        } else {
            top.mix(row((y + 1).min(max_y)), fy)
        }
    }

    pub(super) fn backdrop(&self, image: &ColorImage, local: Vec2) -> Sample {
        let mut sample = self.tap(image, local);
        if sample.alpha < 0.02 {
            // A reflected ray reaching transparent padding must not leave
            // a dark ring. Retry at the nearest center on the surface.
            let inset = Vec2::splat(0.5).min(self.shape.size * 0.5);
            sample = self.tap(image, local.max(inset).min(self.shape.size - inset));
        }
        if sample.alpha > 0.004 {
            sample = Sample::opaque(sample.rgb.map(|v| v / sample.alpha));
        }
        self.darken(sample)
    }

    fn disc(&self, image: &ColorImage, origin: Vec2) -> Option<Sample> {
        if self.wide_radius.min_elem() <= 0.5 {
            return None;
        }
        let mut sum = [0.0; 3];
        let mut weight = 0.0;
        for (x, y) in DISC {
            let tap = self.tap(image, origin + vec2(x, y) * self.wide_radius);
            for (channel, value) in sum.iter_mut().zip(tap.rgb) {
                *channel += value;
            }
            weight += tap.alpha;
        }
        if weight < 0.0001 {
            return None;
        }
        Some(self.darken(Sample::opaque(sum.map(|v| v / weight))))
    }

    pub(super) fn constant_tint(&self, image: &ColorImage) -> Option<Sample> {
        if self.style.inner.tint_strength == 1.0 && self.style.inner.color_mix == 0.0 {
            // Neither the multiplier nor the mix amount depends on the disc.
            return Some(Sample {
                rgb: self.tint,
                alpha: 0.0,
            });
        }
        if self.collapse < 1.0 {
            return None;
        }
        // Many buttons sample precisely the same disc everywhere. Cache its
        // result only for this draw. An empty disc still needs a local fallback.
        self.disc(image, self.shape.size * 0.5)
            .map(|sample| self.tint_from(sample))
    }

    pub(super) fn glass_tint(&self, image: &ColorImage, local: Vec2) -> Sample {
        if self.collapse < 1.0 {
            let origin = local + (self.shape.size * 0.5 - local) * self.collapse;
            if let Some(sample) = self.disc(image, origin) {
                return self.tint_from(sample);
            }
        }
        self.tint_from(self.backdrop(image, local))
    }

    /// Whether `glass_tint` averages the wide disc instead of falling back to
    /// the local backdrop.
    pub(super) fn uses_wide_disc(&self) -> bool {
        self.collapse < 1.0 && self.wide_radius.min_elem() > 0.5
    }

    /// Sample the wide tint on a regular grid covering the patch `x`/`y` texel
    /// ranges. Node `(0, 0)` is the center of the first texel.
    pub(super) fn tint_map(
        &self,
        image: &ColorImage,
        x: Range<usize>,
        y: Range<usize>,
        step: f32,
    ) -> TintMap {
        let step = step.max(1.0);
        let cols = ((x.end - x.start - 1) as f32 / step).ceil() as usize + 1;
        let rows = ((y.end - y.start - 1) as f32 / step).ceil() as usize + 1;
        let origin = vec2(x.start as f32 + 0.5, y.start as f32 + 0.5);
        let mut values = Vec::with_capacity(cols * rows);
        for row in 0..rows {
            for col in 0..cols {
                let node = origin + vec2(col as f32 * step, row as f32 * step);
                values.push(self.glass_tint(image, node - self.origin));
            }
        }
        TintMap {
            origin,
            step,
            cols,
            rows,
            values,
        }
    }
}

/// A coarse grid of the wide-radius tint over the shaded patch.
///
/// `glass_tint` averages a 25-tap disc with a radius of roughly a hundred
/// texels, so the result changes slowly across a panel. Building that average
/// once per grid node and interpolating between nodes looks the same while
/// avoiding the disc resampling that dominates the shader's cost on wide
/// surfaces such as a dock.
pub(super) struct TintMap {
    origin: Vec2,
    step: f32,
    cols: usize,
    rows: usize,
    values: Vec<Sample>,
}

impl TintMap {
    /// Bilinearly interpolate the tint at a layer texel coordinate.
    pub(super) fn sample(&self, coord: Vec2) -> Sample {
        let fx = ((coord.x - self.origin.x) / self.step).clamp(0.0, (self.cols - 1) as f32);
        let fy = ((coord.y - self.origin.y) / self.step).clamp(0.0, (self.rows - 1) as f32);
        let x0 = fx.floor() as usize;
        let y0 = fy.floor() as usize;
        let x1 = (x0 + 1).min(self.cols - 1);
        let y1 = (y0 + 1).min(self.rows - 1);
        let tx = fx - x0 as f32;
        let ty = fy - y0 as f32;
        let at = |x: usize, y: usize| self.values[y * self.cols + x];
        let top = at(x0, y0).mix(at(x1, y0), tx);
        let bottom = at(x0, y1).mix(at(x1, y1), tx);
        top.mix(bottom, ty)
    }
}
