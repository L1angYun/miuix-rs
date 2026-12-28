// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from Apache-2.0 BlurEffect.kt, BackdropEffects.kt and DrawBackdropModifier.kt.

//! The backdrop and its Gaussian can be reduced. The text coverage, noise and
//! final compositing always use physical pixels. A layer owns only the images
//! of its current level, never a cache of every radius it has displayed.

use super::{Blur, FilterPass, Layer, Params, TextureView, blur_image};

const BOX_VARIANCE: [f32; 5] = [0., 3.0265, 7.5625, 9., 202.696];
const MAX_SIDE: f32 = 4096.;

fn level(sigma: f32, longest: f32) -> f32 {
    let bucket = ((sigma / 2.5).clamp(1., 16.).log2() * 4.).round();
    let scale = (bucket * 0.25).exp2();
    if scale > 1. {
        scale.max(longest / (MAX_SIDE - 2. * 13.))
    } else {
        scale
    }
}

fn adjusted_variance(sigma: f32, scale: f32) -> f32 {
    let pos = scale.clamp(1., 16.).log2();
    let i = (pos as usize).min(3);
    let implied = egui::lerp(BOX_VARIANCE[i]..=BOX_VARIANCE[i + 1], pos - i as f32);
    ((sigma * sigma - implied) / (scale * scale)).max(0.1)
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

#[derive(Clone, Copy, Debug)]
struct Step {
    scale: f32,
    offset: f32,
    size: [u32; 2],
}

// BackdropEffects.kt limits the capture to the kernel's reach. Padding is
// fractional when the recording scale lies between powers of two. Clamp the
// outer boundary to real texels, without rounding the inner sample phase.
fn recording_bounds(params: &Params, screen: [f32; 2]) -> ([f32; 2], [u32; 2]) {
    let longest = ((params[6] - params[4]) * screen[0]).max((params[7] - params[5]) * screen[1]);
    let scale = level(params[2], longest);
    let reach = if adjusted_variance(params[2], scale) <= 9. {
        9.
    } else {
        13.
    };
    let mut origin = [0.; 2];
    let mut size = [0; 2];
    for i in 0..2 {
        // Retain the phase and extent of a partly scrolled-out card. Its
        // unavailable rows use the screen sampler's clamp-to-edge behavior.
        let min = (params[20 + i] * screen[i] - 0.5).round();
        let max = (params[22 + i] * screen[i] + 0.5).round().max(min + 1.);
        let left = (params[4 + i] * screen[i]).round() - reach * scale;
        let right = (params[6 + i] * screen[i]).round() + reach * scale;
        origin[i] = left.clamp(min, max - 1.);
        let mut end = right.min(max);
        if end - origin[i] > screen[i] {
            // For an oversized recording, spend the texture budget on visible
            // pixels before repeating any off-screen halo.
            origin[i] = origin[i].max(0.);
            end = end.min(screen[i]);
        }
        size[i] = (end - origin[i]).max(1.) as u32;
    }
    (origin, size)
}

struct Plan {
    sigma: f32,
    size: [u32; 2],
    steps: Vec<Step>,
    weights: [f32; 16],
}

impl Plan {
    fn new(sigma: f32, size: [u32; 2]) -> Self {
        let longest = size[0].max(size[1]) as f32;
        let scale = level(sigma, longest);
        let weights = folded_weights(adjusted_variance(sigma, scale));
        let mut steps = Vec::new();
        if weights[15] > 0. {
            let mut push = |scale, offset| {
                steps.push(Step {
                    scale,
                    offset,
                    // LayerRecorder.kt rounds each level from the original
                    // extent. Recursive rounding would shift odd edges.
                    size: size.map(|n| ((n as f32 / scale).round() as u32).max(1)),
                });
            };
            if scale <= 2.001 || longest > 2. * MAX_SIDE {
                push(scale, 0.);
            } else {
                // First record at half size. Use one 4x4 box whenever it
                // fits, then a 2x tent and the same tent for a fractional step.
                push(2., 0.);
                let mut covered = 2.;
                for (factor, offset) in [(4., 1.), (2., 0.25)] {
                    if covered * factor <= scale + 0.001 {
                        covered *= factor;
                        if (covered - scale).abs() <= 0.001 {
                            covered = scale;
                        }
                        push(covered, offset);
                    }
                }
                if scale - covered > 0.001 {
                    push(scale, 0.25);
                }
            }
        }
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

pub(super) struct Recording<'a> {
    pub device: &'a wgpu::Device,
    pub queue: &'a wgpu::Queue,
    pub pipeline: &'a wgpu::RenderPipeline,
    pub sampler: &'a wgpu::Sampler,
    pub source: &'a TextureView,
    pub mask: &'a TextureView,
    pub screen: [u32; 2],
}

pub(super) struct Foreground {
    plan: Option<Plan>,
    weights: wgpu::Buffer,
    images: Vec<(TextureView, [u32; 2])>,
    passes: Vec<FilterPass>,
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
        }
    }

    fn configure(&mut self, rec: &Recording<'_>, sigma: f32, size: [u32; 2]) {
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
                Some(rec.mask),
                Some(&self.weights),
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

    pub fn prepare(&mut self, rec: Recording<'_>, params: Params) {
        let screen = rec.screen.map(|n| n as f32);
        // The preview marker records the backdrop, while the output rectangle
        // may be only a few glyphs. Anchor the level grid to the recording.
        let (origin, size) = recording_bounds(&params, screen);
        self.configure(&rec, params[2], size);
        let plan = self.plan.as_ref().expect("foreground plan");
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
                    p[22 + i] = (origin[i] + size[i] as f32 - 0.5) / screen[i];
                }
            }
            p[2] = step.offset;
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
            for axis in 0..2 {
                let mut p = Params::default();
                p[axis] = 1. / last.size[axis] as f32;
                p[3] = 2. + axis as f32;
                if axis == 1 {
                    p[16..18].copy_from_slice(&params[16..18]);
                }
                passes.next().unwrap().update(rec.queue, p);
                resolve[8 + axis] = origin[axis] / screen[axis];
                resolve[10 + axis] = screen[axis] / (last.size[axis] as f32 * last.scale);
            }
            resolve[2] = 0.;
            resolve[3] = 4.;
            resolve[12..15].copy_from_slice(&[0., 1., 1.]);
            resolve[16..18].fill(0.); // The vertical shader already applied the blend.
        } else {
            resolve[3] = 5.; // No Gaussian. Color controls and DstIn still apply.
        }
        passes.next().unwrap().update(rec.queue, resolve);
    }

    pub fn draw(
        &self,
        pipeline: &wgpu::RenderPipeline,
        encoder: &mut wgpu::CommandEncoder,
        layer: &Layer,
        ink: Option<egui::Rect>,
        screen: [u32; 2],
    ) {
        for (pass, (view, [w, h])) in self.passes.iter().zip(&self.images) {
            Blur::draw_pass(pipeline, encoder, &pass.bind, view, [[0, 0, *w, *h]]);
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
        Blur::draw_pass(pipeline, encoder, &resolve.bind, &layer.output, [crop]);
    }
}

#[cfg(test)]
#[path = "foreground_tests.rs"]
mod tests;
