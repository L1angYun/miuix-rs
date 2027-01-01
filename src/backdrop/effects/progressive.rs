// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from BackdropEffects.kt, DrawBackdropModifier.kt and
// internal/{BlurEffect,Shaders}.kt (Apache-2.0).

//! Progressively restore fine detail over a bounded coarse Gaussian. Each
//! overlay samples the original backdrop, never the already tinted result.

use super::{
    BackdropEffect, BlendPass, BlurColors, Finish, MAX_OFFSCREEN_PX, MAX_TAP,
    NOISE_GRAIN_THRESHOLD, ProgressiveBlur, Ramp, SIGMA, apply_colors, center, dither, filter,
    inline_tint, progressive_reach,
};
use crate::backdrop::{
    BlendColorEntry, BlurBlendMode, level::RecordingSize, software::bilinear_at,
};
use egui::{Color32, ColorImage, Pos2, Rect, Vec2, pos2, vec2};

// The variance contributed by each power-of-two prefilter, in source texels.
const BOX_VARIANCE: [f32; 5] = [0., 3.0265, 7.5625, 9., 202.696];

struct Level {
    exp: usize,
    sigma: Vec2,
}

struct Band {
    scale: usize,
    threshold: f32,
    reach: Vec2,
}

impl Level {
    fn new(sigma: Vec2) -> Self {
        let finite = |s: f32| if s.is_finite() { s.max(0.) } else { 0. };
        let sigma = vec2(finite(sigma.x), finite(sigma.y));
        let exp = [4.5, 12., 32., 115.].partition_point(|&edge| sigma.max_elem() >= edge);
        let scale = (1 << exp) as f32;
        let adjusted = |s: f32| {
            if s <= 0. {
                return 0.;
            }
            ((s * s - BOX_VARIANCE[exp]) / (scale * scale))
                .max(0.1)
                .sqrt()
                .min((MAX_TAP + 1.) * 0.5)
        };
        Self {
            exp,
            sigma: vec2(adjusted(sigma.x), adjusted(sigma.y)),
        }
    }

    // Match the effective variance of the underlying level at the handoff.
    fn bands(&self) -> [Band; 2] {
        let mid = match self.exp {
            0..=2 => 0.60,
            3 => 0.68,
            _ => 0.72,
        };
        let sharp = match self.exp {
            1 => 0.88,
            2 => 0.94,
            _ => 0.97,
        };
        let radius = |sigma: f32| (2. * sigma - 1.).clamp(0., MAX_TAP);
        let variance = |reach: f32, exp: usize| {
            let sigma = if reach > 0.004 {
                (reach + 1.) * 0.5
            } else {
                0.
            };
            (sigma * (1 << exp) as f32).powi(2) + BOX_VARIANCE[exp]
        };
        let axis = |s: f32| {
            if s == 0. {
                return (0., 0.);
            }
            if self.exp == 1 {
                return (0., radius(variance(radius(s) * (1. - sharp), 1).sqrt()));
            }
            let v = variance(radius(s) * (1. - mid), self.exp);
            let bridge = radius(((v - BOX_VARIANCE[1]) * 0.25).max(0.1).sqrt());
            let remaining = bridge * (1. - sharp) / (1. - mid);
            (bridge, radius(variance(remaining, 1).sqrt()))
        };
        let (mx, sx) = axis(self.sigma.x);
        let (my, sy) = axis(self.sigma.y);
        [
            Band {
                scale: 2,
                threshold: mid,
                reach: vec2(mx, my),
            },
            Band {
                scale: 1,
                threshold: sharp,
                reach: vec2(sx, sy),
            },
        ]
    }
}

pub(super) fn padding(sigma: Vec2) -> Vec2 {
    let level = Level::new(sigma);
    let axis = |s| progressive_reach(s).ceil() * (1 << level.exp) as f32;
    vec2(axis(level.sigma.x), axis(level.sigma.y))
}

pub(super) fn scale(sigma: Vec2) -> f32 {
    (1 << Level::new(sigma).exp) as f32
}

pub(super) struct Stack<'a> {
    pub rect: Rect,
    pub density: f32,
    pub gradient: ProgressiveBlur,
    pub pre: &'a [BackdropEffect],
    // None if a subsequent blur still has to run. Only a terminal ramp can
    // be composited with sharp bands.
    pub post: Option<&'a [BackdropEffect]>,
    pub noise: f32,
    pub source_over: bool,
    pub offset: Vec2,
    pub extent: Vec2,
}

impl Stack<'_> {
    pub fn apply(&self, image: &mut ColorImage, radius: Vec2) {
        let ramp = self.gradient.ramp(self.rect);
        let level = Level::new(radius * self.density * SIGMA);
        let scale = 1 << level.exp;
        // The progressive stack omits subtle downscaled noise altogether.
        // Visible grain belongs to the full-resolution replay, before the
        // two sharp bands, and only when that layer fits on the device.
        let grain =
            self.noise > NOISE_GRAIN_THRESHOLD && self.rect.size().max_elem() <= MAX_OFFSCREEN_PX;
        let noise = if scale == 1 || grain { self.noise } else { 0. };
        if self.source_over && self.pre.is_empty() && matches!(self.post, Some([])) && noise == 0. {
            // A linear projection followed by a monotone curve reaches both
            // extrema at corners. Check the actual crop's texel centers,
            // including any padding. Translucent samples need alpha recovery.
            let first = center(0, image.width());
            let last = center(image.pixels.len() - 1, image.width());
            let corners = [first, pos2(last.x, first.y), last, pos2(first.x, last.y)];
            if corners.into_iter().all(|p| ramp(p) == 0.)
                && image.pixels.iter().all(|pixel| pixel.a() == 255)
            {
                return;
            }
        }
        let colors = match self.post {
            Some([BackdropEffect::Tint(tint)]) => Some(BlurColors::new([(*tint).into()])),
            Some([BackdropEffect::BlendColors(colors)]) => Some(*colors),
            _ => None,
        };
        let tint = self.post.and_then(inline_tint);
        let fold = progressive_reach(level.sigma.max_elem()) > 0.
            && (matches!(self.post, Some([])) || tint.is_some());
        let primary = |layer: &mut ColorImage, covered| {
            let weight = |p: Pos2| ramp((p.to_vec2() * scale as f32).to_pos2());
            apply_colors(layer, self.pre);
            let blend = colors.as_ref().filter(|_| !fold).map(BlendPass::new);
            let finish = if fold {
                Finish {
                    tint,
                    noise: if scale == 1 { noise } else { 0. },
                    origin: (-self.offset).to_pos2(),
                }
            } else {
                Finish::default()
            };
            filter(
                layer,
                covered,
                level.sigma,
                Some(Ramp {
                    weight,
                    span: 1.,
                    blend: blend.as_ref(),
                }),
                finish,
            );
            if colors.is_none()
                && let Some(post) = self.post
            {
                apply_colors(layer, post);
            }
        };
        if scale == 1 {
            let recording = RecordingSize::new(self.extent, Vec2::splat(1.), Vec2::ZERO);
            primary(image, recording.covered);
            if !fold {
                dither(image, (-self.offset).to_pos2(), noise);
            }
            return;
        }

        let mut coarse = Patch::capture(image, [0, 0], self.extent, scale);
        primary(&mut coarse.image, coarse.covered);
        // A single SrcOver travels with the overlay. Other blend stacks
        // stay on the coarse layer. An arbitrary post chain disables overlays.
        let overlays = self
            .post
            .filter(|p| self.source_over && (p.is_empty() || colors.is_some()))
            .map(|_| {
                let tint = colors.as_ref().and_then(|colors| match colors.layers() {
                    [entry] if entry.mode == BlurBlendMode::SrcOver => Some(*entry),
                    _ => None,
                });
                level.bands().map(|band| self.overlay(image, band, tint))
            });
        coarse.draw(image, false);
        dither(image, self.rect.min, noise);
        if let Some(bands) = overlays {
            for layer in bands.into_iter().flatten() {
                layer.draw(image, true);
            }
        }
    }

    fn overlay(
        &self,
        image: &ColorImage,
        band: Band,
        tint: Option<BlendColorEntry>,
    ) -> Option<Patch> {
        let reach = band.reach.max_elem();
        if reach < 0.5 {
            return None;
        }
        let scale = band.scale;
        let mask_only = scale == 1 && reach < 1.2 * self.density;
        let margin = if mask_only {
            1.
        } else {
            (reach.ceil() + 1.) * scale as f32
        };
        let bounds = self.band_bounds(image, band.threshold, margin)?;
        let left = bounds.left() as usize / scale * scale;
        let top = bounds.top() as usize / scale * scale;
        let extent = bounds.max.to_vec2() - vec2(left as f32, top as f32);
        let mut patch = Patch::capture(image, [left, top], extent, scale);
        apply_colors(&mut patch.image, self.pre);
        let ramp = self.gradient.ramp(self.rect);
        let origin = pos2(left as f32, top as f32);
        let weight = |p: Pos2| ramp(origin + p.to_vec2() * scale as f32);
        let span = 1. - band.threshold;
        let tint = tint.filter(|entry| span * f32::from(entry.srgba[3]) / 255. >= 0.002);
        let blend = (tint.is_some() || mask_only).then(|| BlendPass::new(&BlurColors::new(tint)));
        if !mask_only {
            let sigma = (band.reach + Vec2::splat(1.)) * 0.5;
            filter(
                &mut patch.image,
                patch.covered,
                sigma,
                Some(Ramp {
                    weight: &weight,
                    span,
                    blend: blend.as_ref(),
                }),
                Finish::default(),
            );
        }
        let slope = if mask_only {
            1.
        } else if scale == 2 {
            1.8181818
        } else {
            1.5384615
        };
        let width = patch.image.width();
        for (i, pixel) in patch.image.pixels.iter_mut().enumerate() {
            let w = weight(center(i, width));
            let t = ((1. - w / span) * slope).clamp(0., 1.);
            let mask = t * t * (3. - 2. * t);
            if mask <= 0.004 {
                *pixel = Color32::TRANSPARENT;
            } else {
                // The one-tap mask has no filter pass to finish the sample.
                if mask_only && let Some(blend) = &blend {
                    *pixel = blend.apply(*pixel, Some(w));
                }
                *pixel = pixel.gamma_multiply(mask);
            }
        }
        Some(patch)
    }

    // Intersect the four component edges with the onset of this smoothstep
    // band. Only allocate the visible portion, expanded by the kernel reach.
    fn band_bounds(&self, image: &ColorImage, threshold: f32, margin: f32) -> Option<Rect> {
        let size = vec2(image.width() as f32, image.height() as f32);
        let area = self
            .rect
            .intersect(Rect::from_min_size(Pos2::ZERO, self.extent.min(size)));
        if !area.is_positive() {
            return None;
        }
        let u = 0.5 - ((1. - 2. * f64::from(threshold)).asin() / 3.).sin();
        let onset = u.powf(1. / f64::from(self.gradient.curve));
        let project = self.gradient.projection(self.rect);
        let corners = [area.min, area.right_top(), area.max, area.left_bottom()];
        let mut bounds = Rect::NOTHING;
        for i in 0..4 {
            let (a, b) = (corners[i], corners[(i + 1) % 4]);
            let da = project(a) - onset;
            let db = project(b) - onset;
            if da >= 0. {
                bounds.extend_with(a);
            }
            if (da < 0.) != (db < 0.) {
                bounds.extend_with(a + (b - a) * (da / (da - db)) as f32);
            }
        }
        let expanded = bounds.expand(margin).intersect(area);
        expanded.is_positive().then_some(expanded)
    }
}

// A downsampled level or a cropped overlay. Restrict the box prefilter to
// this patch and sample the premultiplied channels before color controls.
struct Patch {
    origin: [usize; 2],
    scale: usize,
    covered: [usize; 2],
    image: ColorImage,
}

impl Patch {
    fn capture(source: &ColorImage, origin: [usize; 2], extent: Vec2, scale: usize) -> Self {
        let recording = RecordingSize::new(extent, Vec2::splat(scale as f32), Vec2::ZERO);
        let [width, height] = recording.size;
        let mut pixels = Vec::with_capacity(width * height);
        let [left, top] = origin;
        for y in 0..height {
            let start = top + y * scale;
            if scale == 1 {
                let row = start * source.width() + left;
                pixels.extend_from_slice(&source.pixels[row..row + width]);
                continue;
            }
            let bottom = (start + scale).min(source.height());
            for x in 0..width {
                let first = left + x * scale;
                let right = (first + scale).min(source.width());
                let mut sum = [0_u32; 4];
                for row in start..bottom {
                    let offset = row * source.width();
                    for pixel in &source.pixels[offset + first..offset + right] {
                        for i in 0..4 {
                            sum[i] += u32::from(pixel[i]);
                        }
                    }
                }
                let area = ((right - first) * (bottom - start)) as u32;
                let [r, g, b, a] = sum.map(|v| ((v + area / 2) / area) as u8);
                pixels.push(Color32::from_rgba_premultiplied(r, g, b, a));
            }
        }
        Self {
            origin,
            scale,
            covered: recording.covered,
            image: ColorImage::new([width, height], pixels),
        }
    }

    fn draw(&self, output: &mut ColorImage, overlay: bool) {
        let [left, top] = self.origin;
        // drawShiftedLayer replays each texel at the recorded integer scale.
        // The rounded level size only limits the texture, not that scale.
        let extent = self.image.size.map(|v| v * self.scale);
        let [w, h] = if overlay { extent } else { output.size };
        let inv = 1. / self.scale as f32;
        for y in 0..h.min(output.height() - top) {
            let row = (top + y) * output.width() + left;
            for x in 0..w.min(output.width() - left) {
                let color = if self.scale == 1 {
                    self.image[(x, y)]
                } else {
                    bilinear_at(
                        &self.image,
                        vec2((x as f32 + 0.5) * inv, (y as f32 + 0.5) * inv),
                    )
                };
                let dst = &mut output.pixels[row + x];
                if !overlay || color.a() == 255 {
                    *dst = color;
                } else if color != Color32::TRANSPARENT {
                    *dst = dst.blend(color);
                }
            }
        }
    }
}
