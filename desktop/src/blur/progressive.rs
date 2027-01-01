// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from the Apache-2.0 BackdropEffects.kt, BlurEffect.kt and DrawBackdropModifier.kt.

//! The primary recording carries the broad kernel. The handoff to a sharp
//! image uses two narrow, independently filtered bands (2x then 1x). All
//! three evaluate the original screen-space gradient, including when clipped.

use super::levels::{BOX_VARIANCE, MAX_SIDE, adjusted_variance, reduction_steps};
use super::{Blur, Extra, FilterPass, Layer, Params, Recording, TextureView, blur_image};

pub(super) fn exponent(sigma: f32) -> usize {
    [4.5, 12., 32., 115.].partition_point(|&boundary| sigma >= boundary)
}

fn radius(variance: f32) -> f32 {
    (2. * variance.sqrt() - 1.).clamp(0., 24.)
}

#[derive(Clone, Copy, Debug)]
struct Kernel {
    scale: f32,
    radius: f32,
    threshold: f32,
}

impl Kernel {
    // Effective variance of this tier at a handoff, including the box filter.
    fn variance_at(self, threshold: f32, exp: usize) -> f32 {
        let r = self.radius * (1. - threshold) / (1. - self.threshold);
        let sigma = if r > 0.004 {
            (r + 1.) * 0.5 * self.scale
        } else {
            0.
        };
        sigma * sigma + BOX_VARIANCE[exp]
    }
}

fn kernels(sigma: f32) -> [Kernel; 3] {
    let exp = exponent(sigma);
    let scale = (1 << exp) as f32;
    let primary = Kernel {
        scale,
        radius: radius(adjusted_variance(sigma, scale)),
        threshold: 0.,
    };
    let mid = [0., 0., 0.60, 0.68, 0.72][exp];
    let bridge = Kernel {
        scale: 2.,
        radius: if exp >= 2 {
            let variance = primary.variance_at(mid, exp);
            radius(((variance - BOX_VARIANCE[1]) * 0.25).max(0.1))
        } else {
            0.
        },
        threshold: mid,
    };
    let sharp = [0., 0.88, 0.94, 0.97, 0.97][exp];
    let base = if exp >= 2 { bridge } else { primary };
    let fine = Kernel {
        scale: 1.,
        radius: radius(base.variance_at(sharp, 1)),
        threshold: sharp,
    };
    [primary, bridge, fine]
}

#[derive(Clone, Copy)]
struct Grid {
    origin: [f32; 2],
    size: [u32; 2],
}

impl Grid {
    fn end(self, axis: usize) -> f32 {
        self.origin[axis] + self.size[axis] as f32
    }
}

struct Gradient {
    area: Grid,
    axis: usize,
    full: f32,
    inverse: f32,
    curve: f32,
}

impl Gradient {
    fn new(params: &Params, screen: [u32; 2]) -> Self {
        let area = Grid {
            origin: std::array::from_fn(|i| (params[4 + i] * screen[i] as f32).round()),
            size: std::array::from_fn(|i| {
                (((params[6 + i] - params[4 + i]) * screen[i] as f32).round() as u32).max(1)
            }),
        };
        Self {
            area,
            axis: usize::from(params[8] == 0.),
            full: params[9],
            inverse: params[10],
            curve: params[11],
        }
    }

    // Padding follows the gradient and can end between physical pixels.
    // Return the full extent until each recording scale is known.
    fn primary(&self, kernel: Kernel, params: &Params, screen: [u32; 2]) -> ([f32; 2], [f32; 2]) {
        let reach = (kernel.radius.ceil() + 1.) * kernel.scale;
        let mut leading = [reach; 2];
        let mut trailing = leading;
        // computeProgressiveEdgePadding uses a 9x9 grid. The four supported
        // directions depend on only one of its axes.
        if params[12..15] == [0., 1., 1.] {
            let axis = self.axis;
            let len = self.area.size[axis] as f32;
            leading = [0.; 2];
            trailing = leading;
            for n in 0..=8 {
                let at = n as f32 * len / 8.;
                let raw = ((self.area.origin[axis] + at - self.full) * self.inverse).clamp(0., 1.);
                let t = raw.powf(self.curve);
                let halo = reach * (1. - t * t * (3. - 2. * t));
                leading[axis] = leading[axis].max(halo - at);
                trailing[axis] = trailing[axis].max(at + halo - len);
                leading[1 - axis] = leading[1 - axis].max(halo);
                trailing[1 - axis] = leading[1 - axis];
            }
        }
        let mut origin = self.area.origin;
        let mut size = [0.; 2];
        for i in 0..2 {
            let side = screen[i] as f32;
            let (min, max) = if params[19] != 0. {
                (
                    (params[20 + i] * side - 0.5).round().max(0.),
                    (params[22 + i] * side + 0.5).round().min(side),
                )
            } else {
                (0., side)
            };
            let before = leading[i].min((self.area.origin[i] - min).max(0.));
            let after = trailing[i].min((max - self.area.end(i)).max(0.));
            origin[i] -= before;
            size[i] = self.area.size[i] as f32 + before + after;
        }
        (origin, size)
    }

    fn band(&self, kernel: Kernel, mask_only: bool) -> Option<Grid> {
        if kernel.radius < 0.5 {
            return None;
        }
        // Invert smoothstep(raw^curve) before cropping. The signed span
        // handles a reversed range and a reversed axis independently.
        let threshold = f64::from(kernel.threshold);
        let u = 0.5 - ((1. - 2. * threshold).asin() / 3.).sin();
        let raw = u.powf(1. / f64::from(self.curve)) as f32;
        let split = self.full + raw / self.inverse;
        let axis = self.axis;
        let a = self.area.origin[axis];
        let b = self.area.end(axis);
        let margin = if mask_only {
            1.
        } else {
            (kernel.radius.ceil() + 1.) * kernel.scale
        };
        let (lo, hi) = if self.inverse > 0. {
            if split > b {
                return None;
            }
            ((split - margin).max(a), b)
        } else {
            if split < a {
                return None;
            }
            (a, (split + margin).min(b))
        };
        if hi - lo < 1. {
            return None;
        }
        let mut grid = self.area;
        grid.origin[axis] += ((lo - a) / kernel.scale).floor() * kernel.scale;
        grid.size = std::array::from_fn(|i| {
            let end = if i == axis { hi } else { self.area.end(i) };
            ((end - grid.origin[i]) / kernel.scale).ceil() as u32
        });
        Some(grid)
    }
}

struct Stage {
    input: Option<usize>, // None reads the original scene.
    size: [u32; 2],
    params: Params,
}

impl Stage {
    // The 2x and 1x bands include a margin for their horizontal pass. The
    // final vertical/mask shader returns transparent before the handoff.
    // Keep the margin in the input and skip only those zero output pixels:
    // draw_pass clears the attachment to transparent on every invocation.
    fn output_scissor(&self) -> [u32; 4] {
        let p = &self.params;
        let [w, h] = self.size;
        let mut area = [0, 0, w, h];
        // Only mirror the identity exponent. Leave the GPU's pow/sqrt paths
        // untouched, and never crop a primary tier or an intermediate image.
        if !matches!(p[3], 3. | 4.) || p[7] <= 0. || p[11] != 1. {
            return area;
        }
        let axis = usize::from(p[8] == 0.);
        let reverse = p[10] < 0.;
        let len = self.size[axis];
        let mut skip = 0;
        // The band already starts within one kernel margin of the handoff.
        // Stop at zero phase, well before the shader's opacity <= 0.004
        // cutoff, so tiny CPU/GPU rounding differences remain transparent.
        while skip + 1 < len {
            let i = if reverse { len - 1 - skip } else { skip };
            let xy = p[4 + axis] + (i as f32 + 0.5) * p[6];
            let raw = ((xy - p[9]) * p[10]).clamp(0., 1.);
            let phase = raw * raw * (3. - 2. * raw);
            if !phase.is_finite() || phase > p[7] {
                break;
            }
            skip += 1;
        }
        if !reverse {
            area[axis] = skip;
        }
        area[axis + 2] = len - skip;
        area
    }
}

struct Plan {
    stages: Vec<Stage>,
    layers: [usize; 3],
    resolve: Params,
}

impl Plan {
    // The vertical pass reads the horizontal result. Its earlier reduction
    // can be cleared and reused once no other band or final resolve needs it.
    // A sharp band starting directly from the scene has no owned reduction.
    fn reusable_recording(&self, index: usize) -> Option<usize> {
        let stage = &self.stages[index];
        if stage.params[3] != 3. {
            return None;
        }
        let horizontal = &self.stages[stage.input?];
        let id = horizontal.input?;
        let recording = &self.stages[id];
        (horizontal.params[3] == 2.
            && recording.params[3] < 2.
            && recording.size == stage.size
            && !self.layers.contains(&id)
            && !self.stages[index + 1..]
                .iter()
                .any(|later| later.input == Some(id)))
        .then_some(id)
    }

    fn add(&mut self, input: Option<usize>, size: [u32; 2], params: Params) -> usize {
        let index = self.stages.len();
        self.stages.push(Stage {
            input,
            size,
            params,
        });
        index
    }

    fn new(params: Params, screen: [u32; 2], density: f32) -> Self {
        let gradient = Gradient::new(&params, screen);
        let [primary, bridge, fine] = kernels(params[2]);
        let (origin, full) = gradient.primary(primary, &params, screen);
        let mut plan = Self {
            stages: Vec::with_capacity(10),
            layers: [0; 3],
            resolve: Params::default(),
        };
        let steps = reduction_steps(full, primary.scale);
        let mut previous = screen;
        let mut covered = 1.;
        let mut input = None;
        for (n, step) in steps.iter().enumerate() {
            let mut p = Params::default();
            p[2] = step.offset;
            p[3] = f32::from(n > 0);
            for i in 0..2 {
                let side = previous[i] as f32;
                p[i] = step.scale / covered / side;
                if n == 0 {
                    p[8 + i] = origin[i] / side;
                    p[20 + i] = (origin[i] + 0.5) / side;
                    p[22 + i] = (origin[i] + full[i] - 0.5) / side;
                    if params[19] != 0. {
                        p[20 + i] = p[20 + i].clamp(params[20 + i], params[22 + i]);
                        p[22 + i] = p[22 + i].clamp(params[20 + i], params[22 + i]);
                    }
                }
            }
            if n > 0 {
                p[20..24].copy_from_slice(&steps[n - 1].bounds);
            }
            // On the integer 2x grid the first bilinear recording and the
            // ±0.25 tent both reduce to four equally weighted source bytes.
            // Leave fractional padding and the shared-band copy untouched.
            if step.scale == covered * 2. && (n != 0 || origin.iter().all(|v| v.fract() == 0.)) {
                if n == 0 {
                    p[24..26].copy_from_slice(&origin);
                }
                p[26] = 2.;
            }
            if n + 1 == steps.len() {
                p[12..15].copy_from_slice(&params[12..15]);
            } else {
                p[13..15].fill(1.);
            }
            input = Some(plan.add(input, step.size, p));
            previous = step.size;
            covered = step.scale;
        }
        let reduced = Grid {
            origin,
            size: previous,
        };
        let recording = input.map(|id| (id, steps.last().unwrap().bounds));
        let main = plan.blur(&params, screen, reduced, primary, recording, false);
        plan.layers.fill(main);
        plan.resolve[3] = 5.;
        plan.resolve[4..6].copy_from_slice(&gradient.area.origin);
        plan.resolve[8..10].copy_from_slice(&origin);
        plan.resolve[10] = primary.scale;
        // A reduced progressive stack never stretches dither across pixels.
        // DrawBackdropModifier only allocates a fine grain layer within budget.
        let [width, height] = gradient.area.size;
        if params[15] > super::NOISE_GRAIN_THRESHOLD && width.max(height) as f32 <= MAX_SIDE {
            plan.resolve[15] = params[15];
        }
        plan.resolve[19] = 1.;
        for (slot, kernel) in [(1, bridge), (2, fine)] {
            let mask_only = slot == 2 && kernel.radius < 1.2 * density;
            let Some(band) = gradient.band(kernel, mask_only) else {
                continue;
            };
            let input = if slot == 1 {
                // Copy only the active 2x band from the first cascade image.
                // If the initial level was recorded directly, use the scene.
                let shared = steps[0].scale == 2.;
                let mut p = Params::default();
                for i in 0..2 {
                    let (start, pixels, scale) = if shared {
                        (origin[i], steps[0].size[i], 2.)
                    } else {
                        (0., screen[i], 1.)
                    };
                    let side = pixels as f32 * scale;
                    p[i] = 2. / side;
                    p[8 + i] = (band.origin[i] - start) / side;
                    p[20 + i] = 0.5 / pixels as f32;
                    p[22 + i] = 1. - p[20 + i];
                    if !shared && params[19] != 0. {
                        p[20 + i] = params[20 + i];
                        p[22 + i] = params[22 + i];
                    }
                }
                p[12..15].copy_from_slice(&params[12..15]);
                // The handoff has its own integer band extent.
                let id = plan.add(shared.then_some(0), band.size, p);
                Some((id, [0., 0., 1., 1.]))
            } else {
                None
            };
            let result = plan.blur(&params, screen, band, kernel, input, mask_only);
            plan.layers[slot] = result;
            let offset = 18 + 2 * slot;
            plan.resolve[offset..offset + 2].copy_from_slice(&band.origin);
            plan.resolve[23 + slot] = kernel.scale;
        }
        plan
    }

    fn blur(
        &mut self,
        params: &Params,
        screen: [u32; 2],
        grid: Grid,
        kernel: Kernel,
        recording: Option<(usize, [f32; 4])>,
        mask_only: bool,
    ) -> usize {
        let mut input = recording.map(|(id, _)| id);
        let bounds = recording.map_or([0., 0., 1., 1.], |(_, bounds)| bounds);
        for axis in 0..if mask_only { 1 } else { 2 } {
            let mut p = Params::default();
            let dimensions = if input.is_none() { screen } else { grid.size };
            p[axis] = 1. / dimensions[axis] as f32;
            p[2] = kernel.radius;
            p[3] = if mask_only { 4. } else { 2. + axis as f32 };
            p[4..6].copy_from_slice(&grid.origin);
            p[6] = kernel.scale;
            p[7] = kernel.threshold;
            p[8..12].copy_from_slice(&params[8..12]);
            p[13..15].fill(1.);
            p[19] = 1.;
            p[20..24].copy_from_slice(&bounds);
            if input.is_none() {
                // Full-resolution band: sample the original scene in place.
                p[12..15].copy_from_slice(&params[12..15]);
                p[24..26].copy_from_slice(&grid.origin);
                for i in 0..2 {
                    p[20 + i] = (grid.origin[i] + 0.5) / screen[i] as f32;
                    p[22 + i] = (grid.end(i) - 0.5) / screen[i] as f32;
                    if params[19] != 0. {
                        p[20 + i] = p[20 + i].clamp(params[20 + i], params[22 + i]);
                        p[22 + i] = p[22 + i].clamp(params[20 + i], params[22 + i]);
                    }
                }
            }
            if axis == 1 && kernel.threshold == 0. {
                p[16..18].copy_from_slice(&params[16..18]);
            }
            input = Some(self.add(input, grid.size, p));
        }
        input.expect("at least one progressive pass")
    }
}

struct Image {
    input: Option<usize>,
    reused: Option<usize>,
    size: [u32; 2],
    output: TextureView,
    scissor: [u32; 4],
    pass: FilterPass,
}

#[derive(Default)]
pub(super) struct Progressive {
    // Reuse only the current recording. A changed source frame still redraws
    // every pass, but the unchanged plan needs no CPU work or buffer writes.
    last: Option<(Params, f32)>,
    images: Vec<Image>,
    resolve: Option<([usize; 3], FilterPass)>,
}

impl Progressive {
    pub fn prepare(&mut self, rec: Recording<'_>, params: Params, density: f32) {
        if self.last == Some((params, density)) {
            return;
        }
        let plan = Plan::new(params, rec.screen, density);
        let bind = |source: &TextureView, mid: &TextureView, sharp: &TextureView| {
            FilterPass::new(
                rec.device,
                rec.pipeline,
                rec.sampler,
                source,
                Some(mid),
                Some(Extra::Sharp(sharp)),
            )
        };
        self.images.truncate(plan.stages.len());
        for (i, stage) in plan.stages.iter().enumerate() {
            let scissor = stage.output_scissor();
            let reused = plan.reusable_recording(i);
            if self.images.get(i).is_none_or(|im| {
                im.size != stage.size || im.input != stage.input || im.reused != reused
            }) {
                self.images.truncate(i);
                self.resolve = None;
                let source = stage.input.map_or(rec.source, |j| &self.images[j].output);
                let pass = bind(source, source, source);
                let output = match reused {
                    Some(j) => self.images[j].output.clone(),
                    None => blur_image(rec.device, "Progressive level", stage.size),
                };
                self.images.push(Image {
                    input: stage.input,
                    reused,
                    size: stage.size,
                    output,
                    scissor,
                    pass,
                });
            } else {
                // A reversed ramp can reuse the same resources and dimensions.
                self.images[i].scissor = scissor;
            }
            self.images[i].pass.update(rec.queue, stage.params);
        }
        if self
            .resolve
            .as_ref()
            .is_none_or(|(ids, _)| *ids != plan.layers)
        {
            let [base, mid, sharp] = plan.layers.map(|i| &self.images[i].output);
            self.resolve = Some((plan.layers, bind(base, mid, sharp)));
        }
        self.resolve
            .as_mut()
            .unwrap()
            .1
            .update(rec.queue, plan.resolve);
        self.last = Some((params, density));
    }

    #[cfg(any(feature = "demo", test))]
    pub(super) fn image_pixels(&self) -> u64 {
        self.images
            .iter()
            .filter(|image| image.reused.is_none())
            .map(|image| super::work::pixels(image.size))
            .sum()
    }

    pub fn draw(
        &self,
        pipeline: &wgpu::RenderPipeline,
        encoder: &mut wgpu::CommandEncoder,
        layer: &Layer,
        full_region: bool,
        recorder: &mut impl super::work::Recorder,
    ) {
        for image in &self.images {
            let [w, h] = image.size;
            Blur::draw_pass(
                pipeline,
                encoder,
                &image.pass.bind,
                (&image.output, image.size),
                [if full_region {
                    [0, 0, w, h]
                } else {
                    image.scissor
                }],
                super::work::Filter::Progressive,
                recorder,
            );
        }
        let [w, h] = layer.size;
        let resolve = &self.resolve.as_ref().unwrap().1;
        Blur::draw_pass(
            pipeline,
            encoder,
            &resolve.bind,
            (&layer.output, layer.size),
            [[0, 0, w, h]],
            super::work::Filter::Progressive,
            recorder,
        );
    }
}

#[cfg(test)]
#[path = "progressive_tests.rs"]
pub(super) mod tests;
