// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from Apache-2.0 BlurEffect.kt, BackdropEffects.kt and DrawBackdropModifier.kt.

//! Fixed Gaussian for foreground text, inset texture previews and navigation. The backdrop
//! can be reduced. Optional text coverage and the final composite stay at
//! physical resolution. Each layer holds only its current recording levels.

use super::levels::{MAX_SIDE, Step, adjusted_variance, reduction_steps};
use super::{Blur, Extra, FilterPass, Layer, Params, Recording, TextureView, blur_image};

// DrawBackdropModifier.clampBlurPaddingToBackdrop limits each halo to the
// available page. Preserve a partly translated bar's own extent even when
// its origin is outside the page. The screen sampler clamps those samples.
fn navigation_bounds(params: &mut Params, screen: [f32; 2]) {
    for i in 0..2 {
        let half = 0.5 / screen[i];
        params[20 + i] = params[4 + i].min(0.) + half;
        params[22 + i] = params[6 + i].max(1.) - half;
    }
}

// Select a single dither site. Anti-banding must not become visible
// enlarged texels. Grain gets a full-resolution layer within budget.
fn dither_sites(coeff: f32, scale: f32, longest: f32) -> (f32, f32) {
    if scale <= 1. {
        (coeff, 0.)
    } else if coeff <= super::NOISE_GRAIN_THRESHOLD {
        (0., 0.)
    } else if longest > MAX_SIDE {
        (coeff, 0.)
    } else {
        (0., coeff)
    }
}

pub(super) fn level(sigma: f32, longest: f32) -> f32 {
    let bucket = ((sigma / 2.5).clamp(1., 16.).log2() * 4.).round();
    let scale = (bucket * 0.25).exp2();
    if scale > 1. {
        scale.max(longest / (MAX_SIDE - 2. * 13.))
    } else {
        scale
    }
}

// BlurSection.kt draws the effect inside a larger LayerBackdrop. Require a
// proper subregion on the physical pixel grid, independent of any scissor.
// A first recording at half size or smaller keeps the reduced images and
// both Gaussian targets below the cost of a full-size horizontal target.
pub(super) fn inset_region(
    mesh: &egui::Mesh,
    recording: egui::Rect,
    screen: [u32; 2],
    density: f32,
    sigma: f32,
) -> Option<egui::Rect> {
    let pixels = egui::vec2(screen[0] as f32, screen[1] as f32);
    let physical = |rect: egui::Rect, scale: egui::Vec2| {
        egui::Rect::from_min_max(
            (rect.min.to_vec2() * scale).round().to_pos2(),
            (rect.max.to_vec2() * scale).round().to_pos2(),
        )
    };
    let page = physical(recording, egui::Vec2::splat(density));
    let region = super::navigation_region(mesh, screen);
    let inset = physical(region, pixels);
    (inset.is_positive()
        && page.contains_rect(inset)
        && page != inset
        && page.width() <= pixels.x
        && page.height() <= pixels.y
        && level(sigma, inset.size().max_elem()) >= 2.)
        .then_some(region)
}

// Seven (offset, weight) pairs followed by the center weight and pair count.
// Normalize the whole symmetric kernel before cutting its tail. Return the
// mass of omitted pairs to the center, exactly as createBlurEffect does.
fn folded_weights(variance: f32) -> [f32; 16] {
    let mut result = [0.; 16];
    result[14] = 1.;
    if variance <= 0.25 {
        return result;
    }
    let raw: [f64; 14] =
        std::array::from_fn(|i| (-0.5 * (i * i) as f64 / f64::from(variance)).exp());
    let total = raw[1..].iter().fold(1., |s, w| s + 2. * w);
    let mut side = 0.0_f32;
    for (n, pair) in raw[1..].chunks(2).enumerate() {
        let a = pair[0] / total;
        let b = pair.get(1).copied().unwrap_or(0.) / total;
        let weight = a + b;
        if weight < 0.002 {
            break;
        }
        result[2 * n] = ((2 * n + 1) as f64 + b / weight) as f32;
        result[2 * n + 1] = weight as f32;
        side += weight as f32;
        result[15] += 1.;
    }
    result[14] = (1. - 2. * side).max(0.);
    result
}

// BackdropEffects.kt limits the capture to the kernel's reach. Padding is
// fractional when the recording scale lies between powers of two. Clamp the
// outer boundary to real texels, without rounding the inner sample phase.
fn recording_bounds(params: &Params, screen: [f32; 2]) -> ([f32; 2], [f32; 2]) {
    let longest = ((params[6] - params[4]) * screen[0]).max((params[7] - params[5]) * screen[1]);
    let scale = level(params[2], longest);
    let reach = if adjusted_variance(params[2], scale) <= 9. {
        9.
    } else {
        13.
    };
    let mut origin = [0.; 2];
    let mut size = [0.; 2];
    for i in 0..2 {
        // Retain the phase and extent of a partly scrolled-out card. Its
        // unavailable rows use the screen sampler's clamp-to-edge behavior.
        let min = (params[20 + i] * screen[i] - 0.5).round();
        let max = (params[22 + i] * screen[i] + 0.5).round().max(min + 1.);
        let left = (params[4 + i] * screen[i]).round() - reach * scale;
        let right = (params[6 + i] * screen[i]).round() + reach * scale;
        origin[i] = left.clamp(min, max - 1.);
        let mut end = right.min(max);
        if end - origin[i] > screen[i] && params[3] == 4. {
            // For an oversized recording, spend the texture budget on visible
            // pixels before repeating any off-screen halo.
            origin[i] = origin[i].max(0.);
            end = end.min(screen[i]);
        }
        size[i] = (end - origin[i]).max(1.);
    }
    (origin, size)
}

struct Plan {
    sigma: f32,
    size: [f32; 2],
    steps: Vec<Step>,
    weights: [f32; 16],
}

impl Plan {
    fn new(sigma: f32, size: [f32; 2]) -> Self {
        let longest = size[0].max(size[1]);
        let scale = level(sigma, longest);
        let weights = folded_weights(adjusted_variance(sigma, scale));
        let steps = if weights[15] > 0. {
            reduction_steps(size, scale)
        } else {
            Vec::new()
        };
        Self {
            sigma,
            size,
            steps,
            weights,
        }
    }

    fn images(&self) -> impl Iterator<Item = [u32; 2]> + '_ {
        self.steps.iter().map(|s| s.size).chain(
            self.steps
                .last()
                .into_iter()
                .flat_map(|last| [last.size; 2]),
        )
    }
}

// The upsampler clamps to the centers of the vertical result. Work backwards
// from that output, keeping the full padded recording for every reduction.
fn glass_crop(
    last: &Step,
    params: &Params,
    screen: [f32; 2],
    origin: [f32; 2],
) -> ([u32; 4], [f32; 4]) {
    let halo = if adjusted_variance(params[2], last.scale) <= 9. {
        9.
    } else {
        13.
    };
    let mut centers = [0.; 4];
    let mut crop = [0; 4];
    for axis in 0..2 {
        let start = (screen[axis] * params[4 + axis]).round();
        let end = (screen[axis] * params[6 + axis]).round();
        // Avoid moving the origin across a texel when subtracting nearby
        // floating-point coordinates at a fractional recording scale.
        let lo = if origin[axis] == start - halo * last.scale {
            halo
        } else {
            (start - origin[axis]) / last.scale
        };
        let hi = lo + (end - start).max(1.) / last.scale;
        let extent = last.size[axis];
        let min = (lo.floor() as u32).min(extent - 1);
        let max = (hi.ceil() as u32).clamp(min + 1, extent);
        crop[axis] = min;
        crop[axis + 2] = max - min;
        centers[axis] = (min as f32 + 0.5) / extent as f32;
        centers[axis + 2] = (max as f32 - 0.5) / extent as f32;
    }
    (crop, centers)
}

// The DstIn resolve reads only the scissored ink, using the nominal
// reduction scale. Round the screen scissor out first and keep a texel
// on both sides for bilinear interpolation, including clamp-to-edge.
fn mask_crop(last: &Step, origin: [f32; 2], ink: egui::Rect) -> [u32; 4] {
    let mut crop = [0; 4];
    for i in 0..2 {
        let extent = last.size[i];
        let lo = ((ink.min[i].floor() - origin[i]) / last.scale).floor() as u32;
        let hi = ((ink.max[i].ceil() - origin[i]) / last.scale).ceil() as u32;
        let start = lo.saturating_sub(1).min(extent - 1);
        let end = hi.saturating_add(1).clamp(start + 1, extent);
        crop[i] = start;
        crop[i + 2] = end - start;
    }
    crop
}

// The vertical shader never offsets X. Keep one neighbour on either side
// for normalized-coordinate rounding. Pair k samples between Y offsets
// 2k-1 and 2k, so 2 * pairs includes both endpoints of every bilinear read.
// Preserve the texture size and origin: only fragment invocation is culled.
fn horizontal_scissor([x, y, width, height]: [u32; 4], [w, h]: [u32; 2], pairs: u32) -> [u32; 4] {
    let reach = 2 * pairs;
    let left = x.saturating_sub(1);
    // If the crop is only the last row, the vertical shader can start
    // one row earlier to avoid a partial cell before subtracting reach.
    let top = y.min(h.saturating_sub(2)).saturating_sub(reach);
    let right = (x + width + 1).min(w);
    let bottom = (y + height + reach).min(h);
    [left, top, right - left, bottom - top]
}

pub(super) struct Foreground {
    plan: Option<Plan>,
    weights: wgpu::Buffer,
    images: Vec<(TextureView, [u32; 2])>,
    passes: Vec<FilterPass>,
    // Store the vertical bounds once. Derive horizontal reach from the active kernel.
    output_crop: Option<([u32; 4], bool)>,
}

impl Foreground {
    pub fn new(device: &wgpu::Device) -> Self {
        Self {
            plan: None,
            weights: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Foreground Gaussian pairs"),
                size: size_of::<[f32; 16]>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            images: Vec::new(),
            passes: Vec::new(),
            output_crop: None,
        }
    }

    fn configure(&mut self, rec: &Recording<'_>, sigma: f32, size: [f32; 2]) {
        if self
            .plan
            .as_ref()
            .is_some_and(|p| p.sigma == sigma && p.size == size)
        {
            return;
        }
        let plan = Plan::new(sigma, size);
        if self.plan.as_ref().is_none_or(|p| p.weights != plan.weights) {
            rec.queue.write_buffer(
                &self.weights,
                0,
                plan.weights.map(f32::to_ne_bytes).as_flattened(),
            );
        }
        // Across a radius sweep the large half-size recording often stays
        // unchanged. Keep that prefix and drop all obsolete views immediately.
        let keep = self
            .images
            .iter()
            .map(|(_, size)| *size)
            .zip(plan.images())
            .take_while(|(old, new)| old == new)
            .count();
        self.images.truncate(keep);
        self.passes.truncate(keep + 1);
        let bind = |source: &TextureView| {
            FilterPass::new(
                rec.device,
                rec.pipeline,
                rec.sampler,
                source,
                rec.mask,
                Some(Extra::Weights(&self.weights)),
            )
        };
        if self.passes.is_empty() {
            self.passes.push(bind(rec.source));
        }
        for size in plan.images().skip(keep) {
            let view = blur_image(rec.device, "Foreground recording", size);
            self.passes.push(bind(&view));
            self.images.push((view, size));
        }
        self.plan = Some(plan);
    }

    pub fn prepare(
        &mut self,
        rec: Recording<'_>,
        mut params: Params,
        ink: Option<egui::Rect>,
        full_region: bool,
    ) {
        let screen = rec.screen.map(|n| n as f32);
        // A dialog's SrcAtop color occupies the recording bounds slots.
        // Save it before navigation_bounds replaces them with texel centers.
        let scrim = if matches!(params[3], 5. | 6.) && params[9] == 1. {
            [params[20], params[21], params[22], params[23]]
        } else {
            [0.; 4]
        };
        // The texture preview has no coverage mask, but its marker still
        // supplies the only valid sampling bounds (demo.w = 1).
        if rec.mask.is_none() && params[19] == 0. {
            navigation_bounds(&mut params, screen);
        }
        // A foreground preview supplies its own recording rectangle. The
        // final glyph or bar clip must never become the input sampling clamp.
        let (origin, size) = recording_bounds(&params, screen);
        self.configure(&rec, params[2], size);
        let plan = self.plan.as_ref().expect("foreground plan");
        self.output_crop = None;
        let clipped_material = params[3] >= 5.;
        let mut passes = self.passes.iter_mut();
        let mut previous = rec.screen;
        let mut covered = 1.;
        for (index, step) in plan.steps.iter().enumerate() {
            let mut p = Params::default();
            for i in 0..2 {
                p[i] = step.scale / covered / previous[i] as f32;
                if index == 0 {
                    p[8 + i] = origin[i] / screen[i];
                    p[20 + i] = (origin[i] + 0.5) / screen[i];
                    p[22 + i] = (origin[i] + size[i] - 0.5) / screen[i];
                }
            }
            if index > 0 {
                p[20..24].copy_from_slice(&plan.steps[index - 1].bounds);
            }
            p[2] = step.offset;
            // A translated half-size glass recording spans three source
            // texels along a fractional axis. Aligned axes need one tap.
            if index == 0 && step.scale == 2. && matches!(params[3], 5. | 6.) {
                p[2] = f32::from(origin[0].fract() != 0.) + 2. * f32::from(origin[1].fract() != 0.);
            }
            p[3] = f32::from(index > 0);
            if index + 1 == plan.steps.len() {
                p[12..15].copy_from_slice(&params[12..15]);
            } else {
                p[13..15].fill(1.);
            }
            passes.next().unwrap().update(rec.queue, p);
            previous = step.size;
            covered = step.scale;
        }
        let mut resolve = params;
        if let Some(last) = plan.steps.last() {
            let longest = ((params[6] - params[4]) * screen[0])
                .max((params[7] - params[5]) * screen[1])
                .round();
            let (inline, grain) = dither_sites(params[15], last.scale, longest);
            resolve[15] = grain;
            for axis in 0..2 {
                let mut p = Params::default();
                p[axis] = 1. / last.size[axis] as f32;
                p[3] = 2. + axis as f32;
                p[20..24].copy_from_slice(&last.bounds);
                if axis == 0 {
                    p[24..].copy_from_slice(&scrim);
                } else {
                    p[15] = inline;
                    p[16..18].copy_from_slice(&params[16..18]);
                    if clipped_material {
                        p[19] = params[3]; // reserve kernel.w for the vertical stage
                        p[8] = params[8];
                        p[24..].copy_from_slice(&params[24..]);
                    }
                }
                passes.next().unwrap().update(rec.queue, p);
                resolve[8 + axis] = origin[axis] / screen[axis];
                resolve[10 + axis] = screen[axis] / (last.size[axis] as f32 * last.scale);
            }
            resolve[2] = 0.;
            // The inset texture and glass both upscale a clipped consumer.
            // Keep the halo for convolution, then sample only its output texels.
            let inset = params[3] == 2. && params[19] == 1.;
            resolve[3] = if clipped_material || inset {
                let (crop, centers) = glass_crop(last, &params, screen, origin);
                // Both resolves clamp to these same texel centers. Keep both
                // inset axes unscissored in the benchmark reference path.
                if clipped_material || !full_region {
                    self.output_crop = Some((crop, full_region));
                }
                resolve[20..24].copy_from_slice(&centers);
                6.
            } else {
                if let Some(ink) = ink.filter(|_| rec.mask.is_some() && !full_region) {
                    self.output_crop = Some((mask_crop(last, origin, ink), false));
                }
                4.
            };
            resolve[12..15].copy_from_slice(&[0., 1., 1.]);
            resolve[16..18].fill(0.); // The vertical shader already applied the blend.
        } else {
            resolve[3] = 5.; // No Gaussian. Color controls and DstIn still apply.
        }
        passes.next().unwrap().update(rec.queue, resolve);
    }

    // First reduction clamps all samples to these texel centers. Keep a one-pixel
    // bilinear guard and retain the edge texel for translated, offscreen inputs.
    pub(super) fn scene_clip(&self, screen: [u32; 2], density: f32) -> Option<egui::Rect> {
        let p = self.passes.first()?.uploaded.as_ref()?;
        if p[3] != 0. {
            return None; // direct resolve
        }
        let side = egui::vec2(screen[0] as f32, screen[1] as f32);
        let one = egui::Vec2::splat(1.);
        let lo = (egui::vec2(p[20], p[21]) * side).floor() - one;
        let hi = (egui::vec2(p[22], p[23]) * side).ceil() + one;
        let lo = lo.max(egui::Vec2::ZERO).min(side - one);
        let hi = hi.min(side).max(lo + one);
        Some(egui::Rect::from_min_max(
            (lo / density).to_pos2(),
            (hi / density).to_pos2(),
        ))
    }

    #[cfg(any(feature = "demo", test))]
    pub(super) fn image_pixels(&self) -> u64 {
        self.images
            .iter()
            .map(|(_, size)| super::work::pixels(*size))
            .sum()
    }

    pub fn draw(
        &self,
        pipeline: &wgpu::RenderPipeline,
        encoder: &mut wgpu::CommandEncoder,
        layer: &Layer,
        ink: Option<egui::Rect>,
        screen: [u32; 2],
        recorder: &mut impl super::work::Recorder,
    ) {
        for (n, (pass, (view, [w, h]))) in self.passes.iter().zip(&self.images).enumerate() {
            let area = match (self.output_crop, self.images.len() - n) {
                (Some((crop, false)), 2) => {
                    let plan = self.plan.as_ref().expect("fixed blur plan");
                    horizontal_scissor(crop, [*w, *h], plan.weights[15] as u32)
                }
                (Some((crop, _)), 1) => crop,
                _ => [0, 0, *w, *h],
            };
            Blur::draw_pass(
                pipeline,
                encoder,
                &pass.bind,
                (view, [*w, *h]),
                [area],
                super::work::Filter::Fixed,
                recorder,
            );
        }
        let [w, h] = layer.size;
        let mut crop = [0, 0, w, h];
        if let Some(ink) = ink {
            let origin =
                layer.region.min.to_vec2() * egui::vec2(screen[0] as f32, screen[1] as f32);
            let rect = ink.translate(-origin.round());
            let x = rect.left().floor() as u32;
            let y = rect.top().floor() as u32;
            let end_x = (rect.right().ceil() as u32).min(w);
            let end_y = (rect.bottom().ceil() as u32).min(h);
            if x < end_x && y < end_y {
                crop = [x, y, end_x - x, end_y - y];
            }
        }
        let resolve = self.passes.last().expect("foreground resolve");
        Blur::draw_pass(
            pipeline,
            encoder,
            &resolve.bind,
            (&layer.output, layer.size),
            [crop],
            super::work::Filter::Fixed,
            recorder,
        );
    }
}

#[cfg(test)]
#[path = "foreground_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "nav_tests.rs"]
mod nav_tests;

#[cfg(test)]
#[path = "inset_tests.rs"]
mod inset_tests;
