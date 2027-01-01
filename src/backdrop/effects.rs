// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from BackdropEffects.kt, ProgressiveBlur.kt and internal/Shaders.kt (Apache-2.0).

use super::{
    BlurBlendMode, BlurColors, BlurDefaults, MAX_OFFSCREEN_PX, NOISE_GRAIN_THRESHOLD,
    blend::BlendPass, level::Level,
};
use egui::{Color32, ColorImage, Pos2, Rect, Vec2, pos2, vec2};

mod progressive;

/// A two-point gradient. Angles are clockwise from +X in degrees. A reversed
/// band is valid. The curve exponent is applied before the smoothstep.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProgressiveBlur {
    pub angle: f32,
    pub start_fraction: f32,
    pub end_fraction: f32,
    pub curve: f32,
}

impl Default for ProgressiveBlur {
    fn default() -> Self {
        Self::TOP
    }
}

impl ProgressiveBlur {
    pub const TOP: Self = Self {
        angle: 90.,
        start_fraction: 0.,
        end_fraction: 1.,
        curve: 1.,
    };
    pub const BOTTOM: Self = Self {
        angle: 270.,
        ..Self::TOP
    };
    pub const LEFT: Self = Self {
        angle: 0.,
        ..Self::TOP
    };
    pub const RIGHT: Self = Self {
        angle: 180.,
        ..Self::TOP
    };

    /// Strength shared by the blur radius and a terminal tint or blend.
    /// Invalid geometry or non-finite parameters yield zero strength.
    pub fn strength(self, rect: Rect, point: Pos2) -> f32 {
        if !super::valid_area(rect) || !point.is_finite() {
            return 0.;
        }
        self.checked()
            .map_or(0., |gradient| gradient.ramp(rect)(point))
    }

    fn checked(mut self) -> Option<Self> {
        if ![
            self.angle,
            self.start_fraction,
            self.end_fraction,
            self.curve,
        ]
        .into_iter()
        .all(f32::is_finite)
        {
            return None;
        }
        self.curve = self.curve.clamp(0.05, 20.);
        Some(self)
    }

    fn projection(self, rect: Rect) -> impl Fn(Pos2) -> f64 {
        // Fractions may extend outside the surface or reverse the band.
        // Project in f64 so opposing, finite f32 endpoints cannot overflow
        // the subtraction or feed NaN into a tint's alpha multiplier.
        let (sin, cos) = (self.angle as f64).to_radians().sin_cos();
        let project = move |p: Pos2| cos * p.x as f64 + sin * p.y as f64;
        let extent = cos.abs() * rect.width() as f64 + sin.abs() * rect.height() as f64;
        let center = 0.5 * (project(rect.min) + project(rect.max));
        let start = center + (self.start_fraction as f64 - 0.5) * extent;
        let span = (self.end_fraction as f64 - self.start_fraction as f64) * extent;
        let span = if span.abs() < 1e-3 { 1e-3 } else { span };
        move |point| (project(point) - start) / span
    }

    fn ramp(self, rect: Rect) -> impl Fn(Pos2) -> f32 {
        let project = self.projection(rect);
        let curve = self.curve;
        move |point| {
            let raw = project(point).clamp(0., 1.) as f32;
            let u = if curve == 1. { raw } else { raw.powf(curve) };
            1. - u * u * (3. - 2. * u)
        }
    }
}

/// Individual passes in [BackdropEffects], exposed for native renderers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BackdropEffect {
    ColorControls {
        brightness: f32,
        contrast: f32,
        saturation: f32,
    },
    Blur {
        radius: Vec2,
        gradient: Option<ProgressiveBlur>,
    },
    Tint(Color32),
    /// One ordered set of layers. As the sole pass after a progressive blur,
    /// mix the entire result with the input using that blur's strength.
    BlendColors(BlurColors),
}

/// An ordered sequence of effects. Radii are in logical points, with independent
/// axes, clamped to 0..=100 as in Miuix's texture blur modifiers.
#[derive(Clone, Debug, Default, PartialEq)]
#[must_use]
pub struct BackdropEffects {
    passes: Vec<BackdropEffect>,
    noise: f32,
}

impl BackdropEffects {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adjust brightness in approximate linear space (gamma 2), followed by
    /// contrast and saturation. The identity values are (0, 1, 1).
    pub fn color_controls(mut self, brightness: f32, contrast: f32, saturation: f32) -> Self {
        if brightness.is_finite()
            && contrast.is_finite()
            && saturation.is_finite()
            && (brightness, contrast, saturation) != (0., 1., 1.)
        {
            self.passes.push(BackdropEffect::ColorControls {
                brightness: brightness.clamp(-1., 1.),
                contrast,
                saturation,
            });
        }
        self
    }

    pub fn blur(mut self, radius: Vec2) -> Self {
        let radius = clamped_radius(radius);
        if radius != Vec2::ZERO {
            self.passes.push(BackdropEffect::Blur {
                radius,
                gradient: None,
            });
        }
        self
    }

    /// The gradient stays anchored to the full consumer, even when clipped.
    /// A zero-radius progressive pass can still drive a fading tint.
    pub fn progressive_blur(mut self, radius: Vec2, gradient: ProgressiveBlur) -> Self {
        if let Some(gradient) = gradient.checked() {
            self.passes.push(BackdropEffect::Blur {
                radius: clamped_radius(radius),
                gradient: Some(gradient),
            });
        }
        self
    }

    /// Source-over tint. As the sole pass after a progressive blur it fades with the blur.
    pub fn tint(mut self, color: Color32) -> Self {
        if color.a() != 0 {
            self.passes.push(BackdropEffect::Tint(color));
        }
        self
    }

    /// Apply one blend pass. Only the MiBrightness and MiSaturation modes
    /// read the corresponding controls here. An empty layer list is a no-op.
    pub fn blend_colors(mut self, colors: impl Into<BlurColors>) -> Self {
        let colors = colors.into();
        if !colors.layers().is_empty() {
            self.passes
                .push(BackdropEffect::BlendColors(colors.checked()));
        }
        self
    }

    /// Apply color controls before the blur, ordered layers after it and
    /// noise once at the end. See [BlurDefaults] for the default settings.
    pub fn texture_blur(
        self,
        radius: Vec2,
        noise_coefficient: f32,
        colors: impl Into<BlurColors>,
    ) -> Self {
        let colors = colors.into().checked();
        self.noise_dither(noise_coefficient)
            .color_controls(colors.brightness, colors.contrast, colors.saturation)
            .blur(radius)
            .blend_colors(colors)
    }

    /// As [Self::texture_blur], with one gradient for the radius and the
    /// complete layer stack. Even a zero radius can drive the color ramp.
    pub fn progressive_texture_blur(
        self,
        radius: Vec2,
        gradient: ProgressiveBlur,
        noise_coefficient: f32,
        colors: impl Into<BlurColors>,
    ) -> Self {
        let colors = colors.into().checked();
        self.noise_dither(noise_coefficient)
            .color_controls(colors.brightness, colors.contrast, colors.saturation)
            .progressive_blur(radius, gradient)
            .blend_colors(colors)
    }

    /// Request one dither at the end, regardless of position in the chain.
    /// Downscaled layers skip subtle noise (up to 0.005) to avoid enlarged
    /// speckles. Visible grain normally runs after upscaling.
    pub fn noise_dither(mut self, coefficient: f32) -> Self {
        if coefficient.is_finite() && coefficient > 0. {
            self.noise = coefficient;
        }
        self
    }

    pub fn noise_coefficient(&self) -> f32 {
        self.noise
    }

    pub fn passes(&self) -> &[BackdropEffect] {
        &self.passes
    }

    /// Run the chain on an existing image, using the entire image as the surface.
    pub fn apply(&self, image: &mut ColorImage, pixels_per_point: f32) {
        let size = vec2(image.width() as f32, image.height() as f32);
        self.apply_region(
            image,
            pixels_per_point,
            Rect::from_min_size(Pos2::ZERO, size),
        );
    }

    // The software renderer works on a padded crop, with the consumer rect
    // expressed in texels relative to that crop.
    pub(super) fn apply_region(&self, image: &mut ColorImage, density: f32, rect: Rect) {
        self.apply_tile(image, density, rect, Vec2::ZERO, true);
    }

    pub(super) fn apply_tile(
        &self,
        image: &mut ColorImage,
        density: f32,
        rect: Rect,
        offset: Vec2,
        source_over: bool,
    ) {
        let extent = vec2(image.width() as f32, image.height() as f32);
        self.apply_recording(image, density, rect, offset, source_over, extent);
    }

    pub(super) fn apply_recording(
        &self,
        image: &mut ColorImage,
        density: f32,
        rect: Rect,
        offset: Vec2,
        source_over: bool,
        extent: Vec2,
    ) {
        if !valid_image(image) || !super::valid_area(rect) || !density.is_finite() || density <= 0.
        {
            return;
        }
        let mut pending = self.passes();
        let is_blur = |pass: &BackdropEffect| matches!(pass, BackdropEffect::Blur { .. });
        while let Some(index) = pending.iter().position(is_blur) {
            let pre = &pending[..index];
            let BackdropEffect::Blur { radius, gradient } = pending[index] else {
                unreachable!()
            };
            pending = &pending[index + 1..];
            let last = !pending.iter().any(is_blur);
            let noise = if last { self.noise } else { 0. };
            if let Some(gradient) = gradient {
                // Only one terminal blend can be folded into a ramp. An
                // additional post-effect restores the ordinary ordered chain.
                progressive::Stack {
                    rect,
                    density,
                    gradient,
                    pre,
                    post: last.then_some(pending),
                    noise,
                    source_over,
                    offset,
                    extent,
                }
                .apply(image, radius);
            } else {
                let level = Level::new(radius * density * SIGMA);
                let post = if last { pending } else { &[] };
                let scale = level.scale.max_elem();
                let grain = scale > 1. && noise > NOISE_GRAIN_THRESHOLD;
                let oversized = rect.size().max_elem() > MAX_OFFSCREEN_PX;
                let local_noise = if scale == 1. || (grain && oversized) {
                    noise
                } else {
                    0.
                };
                // The entire RenderEffect chain reads the recorded level.
                // In particular nonlinear controls act on the box-filtered
                // texels, and post blends precede bilinear reconstruction.
                let origin = (-(offset / level.scale).floor()).to_pos2();
                level.apply(image, offset, extent, |image, sigma, covered| {
                    apply_colors(image, pre);
                    let tint = inline_tint(post);
                    let fold = sigma.max_elem() > 0.5 && (post.is_empty() || tint.is_some());
                    let finish = if fold {
                        Finish {
                            tint,
                            noise: local_noise,
                            origin,
                        }
                    } else {
                        Finish::default()
                    };
                    filter(
                        image,
                        covered,
                        sigma,
                        None::<Ramp<'_, fn(Pos2) -> f32>>,
                        finish,
                    );
                    if !fold {
                        apply_colors(image, post);
                        dither(image, origin, local_noise);
                    }
                });
                if grain && !oversized {
                    dither(image, rect.min, noise);
                }
            }
            if last {
                return;
            }
        }
        apply_colors(image, pending);
        dither(image, (-offset).to_pos2(), self.noise);
    }

    pub(super) fn padding(&self, density: f32) -> Vec2 {
        self.passes()
            .iter()
            .fold(Vec2::ZERO, |pad, pass| match pass {
                BackdropEffect::Blur { radius, gradient } => {
                    let sigma = *radius * density * SIGMA;
                    if gradient.is_some() {
                        pad + progressive::padding(sigma)
                    } else {
                        pad + Level::new(sigma).padding()
                    }
                }
                _ => pad,
            })
    }

    // A coarse texel can read through either side of a scissor during
    // reconstruction. Integer progressive levels must share their cell
    // boundaries with the full recording, including the 2x sharp band.
    pub(super) fn tile_step(&self, density: f32) -> Vec2 {
        let mut step = Vec2::splat(1.);
        for pass in self.passes() {
            if let BackdropEffect::Blur { radius, gradient } = pass {
                let sigma = *radius * density * SIGMA;
                let scale = if gradient.is_some() {
                    Vec2::splat(progressive::scale(sigma))
                } else {
                    Level::new(sigma).scale
                };
                step = step.max(scale);
            }
        }
        // Round up to a multiple of every participating progressive level.
        vec2(step.x.log2().ceil().exp2(), step.y.log2().ceil().exp2())
    }
}

fn inline_tint(post: &[BackdropEffect]) -> Option<[f32; 4]> {
    match post {
        [BackdropEffect::Tint(color)] => Some(color.to_array().map(|v| v as f32 / 255.)),
        [BackdropEffect::BlendColors(colors)] => match colors.layers() {
            [entry] if entry.mode == BlurBlendMode::SrcOver => Some(entry.premultiplied_srgba()),
            _ => None,
        },
        _ => None,
    }
}

// A one-entry cache is enough to avoid repeating nonlinear color conversions
// across flat runs. It never retains a sampled pixel across layers or frames.
pub(crate) fn map_runs(image: &mut ColorImage, transform: impl Fn(Color32) -> Color32) {
    let mut previous = None;
    let mut result = Color32::TRANSPARENT;
    for pixel in &mut image.pixels {
        if previous != Some(*pixel) {
            previous = Some(*pixel);
            result = transform(*pixel);
        }
        *pixel = result;
    }
}

fn apply_colors(image: &mut ColorImage, passes: &[BackdropEffect]) {
    for pass in passes {
        match *pass {
            BackdropEffect::ColorControls {
                brightness,
                contrast,
                saturation,
            } => {
                map_runs(image, |pixel| {
                    adjust(pixel, brightness, contrast, saturation)
                });
            }
            BackdropEffect::Tint(color) => {
                for pixel in &mut image.pixels {
                    *pixel = pixel.blend(color);
                }
            }
            BackdropEffect::BlendColors(colors) => {
                let blend = BlendPass::new(&colors);
                map_runs(image, |pixel| blend.apply(pixel, None));
            }
            BackdropEffect::Blur { .. } => unreachable!(),
        }
    }
}

fn dither(image: &mut ColorImage, origin: Pos2, coefficient: f32) {
    if coefficient > 0. {
        let width = image.width();
        for (i, pixel) in image.pixels.iter_mut().enumerate() {
            let p = center(i, width) - origin;
            *pixel = crate::glass_effect::dither_pixel(*pixel, p.x, p.y, coefficient);
        }
    }
}

fn clamped_radius(mut radius: Vec2) -> Vec2 {
    for axis in 0..2 {
        let r = radius[axis];
        radius[axis] = if r.is_finite() {
            r.clamp(0., BlurDefaults::MAX_BLUR_RADIUS)
        } else {
            0.
        };
    }
    radius
}

pub(super) fn valid_image(image: &ColorImage) -> bool {
    !image.pixels.is_empty()
        && image.width().checked_mul(image.height()) == Some(image.pixels.len())
}

fn adjust(pixel: Color32, brightness: f32, contrast: f32, saturation: f32) -> Color32 {
    let alpha = pixel.a() as f32;
    if alpha == 0. {
        return pixel;
    }
    let rgb = [pixel.r(), pixel.g(), pixel.b()].map(|channel| {
        let v = channel as f32 / alpha;
        let bright = (v * v * (1. - brightness.abs()) + brightness.max(0.)).sqrt();
        (bright - 0.5) * contrast + 0.5
    });
    let luma = rgb[0] * 0.2126 + rgb[1] * 0.7152 + rgb[2] * 0.0722;
    let [r, g, b] =
        rgb.map(|v| ((luma + (v - luma) * saturation).clamp(0., 1.) * alpha).round() as u8);
    Color32::from_rgba_premultiplied(r, g, b, pixel.a())
}

fn center(index: usize, width: usize) -> Pos2 {
    pos2((index % width) as f32 + 0.5, (index / width) as f32 + 0.5)
}

const SIGMA: f32 = 0.45;
const MAX_TAP: f32 = 24.;

// A 24-texel loop at each progressive level bounds support. Use exactly
// the same threshold for allocating the crop and running the filter.
fn progressive_reach(sigma: f32) -> f32 {
    let radius = 2. * sigma - 1.;
    if sigma.is_finite() && radius >= 0.5 {
        radius.min(MAX_TAP)
    } else {
        0.
    }
}

/// Apply a separable Miuix backdrop blur in physical pixels. Non-positive
/// radii disable their axis. Taps clamp at the image boundary. As in Miuix,
/// the last pass recovers opaque RGB where the blurred source is translucent.
pub fn blur_image(image: &mut ColorImage, radius_px: Vec2) {
    let extent = vec2(image.width() as f32, image.height() as f32);
    blur_image_with(image, radius_px, 0., extent, |_, _| {});
}

// A material's pointwise passes run on the blurred recording, before its
// original scale is restored. Keep the public blur-only entry point cheap.
pub(crate) fn blur_image_with(
    image: &mut ColorImage,
    radius_px: Vec2,
    inline_noise: f32,
    full_extent: Vec2,
    finish: impl FnOnce(&mut ColorImage, f32),
) {
    if !valid_image(image) {
        return;
    }
    let level = Level::new(radius_px * SIGMA);
    level.apply(image, Vec2::ZERO, full_extent, |image, sigma, covered| {
        let scale = level.scale.max_elem();
        let noise = if scale == 1. && inline_noise.is_finite() {
            inline_noise
        } else {
            0.
        };
        if sigma.max_elem() > 0.5 {
            filter(
                image,
                covered,
                sigma,
                None::<Ramp<'_, fn(Pos2) -> f32>>,
                Finish {
                    noise,
                    ..Default::default()
                },
            );
        } else {
            dither(image, Pos2::ZERO, noise);
        }
        finish(image, scale);
    });
}

// Shaders.kt finishes the last active axis in floating point. Rounding before
// the tint or dither would throw away precisely the sub-byte coverage the
// anti-banding pass is meant to preserve.
#[derive(Default)]
struct Finish {
    tint: Option<[f32; 4]>,
    noise: f32,
    origin: Pos2,
}

impl Finish {
    fn sample(&self, mut rgba: [f32; 4], strength: f32, index: usize, width: usize) -> Color32 {
        if rgba[3] > 0.0039 * 255. && rgba[3] < 0.996 * 255. {
            let scale = 255. / rgba[3];
            for value in &mut rgba[..3] {
                *value *= scale;
            }
            rgba[3] = 255.;
        }
        if let Some(tint) = self.tint {
            let remaining = 1. - strength * tint[3];
            for i in 0..4 {
                rgba[i] = rgba[i] * remaining + tint[i] * (255. * strength);
            }
        }
        if self.noise > 0. && rgba[3] > 0.001 * 255. {
            let p = center(index, width) - self.origin;
            let noise = crate::glass_effect::dither([0.; 3], p.x, p.y, self.noise);
            for i in 0..3 {
                rgba[i] = (rgba[i] + noise[i] * rgba[3]).clamp(0., rgba[3]);
            }
        }
        quantize(rgba)
    }
}

fn quantize(rgba: [f32; 4]) -> Color32 {
    let [r, g, b, a] = rgba.map(|v| v.round() as u8);
    Color32::from_rgba_premultiplied(r, g, b, a)
}

struct Ramp<'a, F> {
    weight: F,
    // The sharp bands rescale only the kernel radius. An inline tint always
    // uses the unscaled gradient strength, including at the band edges.
    span: f32,
    blend: Option<&'a BlendPass>,
}

// The ordinary and progressive levels share a separable Gaussian. Each
// progressive level supplies its own local, position-dependent support.
fn filter(
    image: &mut ColorImage,
    covered: [usize; 2],
    sigma: Vec2,
    ramp: Option<Ramp<'_, impl Fn(Pos2) -> f32>>,
    finish: Finish,
) {
    if image.pixels.is_empty() {
        return;
    }
    let active = |axis: usize| {
        sigma[axis].is_finite()
            && if ramp.is_some() {
                progressive_reach(sigma[axis]) > 0.
            } else {
                sigma[axis] > 0.5
            }
    };
    let width = image.width();
    let blend = ramp.as_ref().and_then(|pass| pass.blend);
    if !active(0) && !active(1) {
        // A zero-radius pass can still tint.
        if let (Some(pass), Some(blend)) = (&ramp, blend) {
            for (i, pixel) in image.pixels.iter_mut().enumerate() {
                *pixel = blend.apply(*pixel, Some((pass.weight)(center(i, width))));
            }
        }
        return;
    }

    let mut buffer = vec![Color32::TRANSPARENT; image.pixels.len()];
    // A single bounded scratch array covers every kernel. Equal horizontal
    // and vertical variances reuse the ordinary weights unchanged.
    let mut weights = [0.; MAX_TAP as usize + 1];
    let mut len = 0;
    let mut previous_sigma = 0.;
    for axis in 0..2 {
        if !active(axis) {
            continue;
        }
        let length = covered[axis];
        let stride = if axis == 0 { 1 } else { width };
        let last = axis == 1 || !active(1);
        let sigma = sigma[axis];
        if ramp.is_none() && previous_sigma != sigma {
            // The ordinary shader drops opposing pairs below 0.002 and
            // assigns their residual weight to the center sample.
            previous_sigma = sigma;
            len = kernel(&mut weights, sigma, 13.);
            let count = weights[1..len]
                .chunks(2)
                .take_while(|pair| pair.iter().sum::<f32>() >= 0.002)
                .count();
            len = len.min(1 + count * 2);
            weights[0] = 1. - 2. * weights[1..len].iter().sum::<f32>();
        }
        // Horizontal rows in the common top/bottom ramps share the same
        // kernel. Reuse it exactly, without quantizing diagonal gradients.
        let mut previous_reach = -1.;
        let max_reach = progressive_reach(sigma);
        for (index, pixel) in buffer.iter_mut().enumerate() {
            // Shaders.kt clamps both coordinates before adding tap offsets,
            // including the early return on the sharp end of a ramp. Keep
            // gradient and dither coordinates in the original output space.
            let sample = if covered == image.size {
                index
            } else {
                (index / width).min(covered[1] - 1) * width + (index % width).min(covered[0] - 1)
            };
            let mut strength = 1.;
            if let Some(pass) = &ramp {
                strength = (pass.weight)(center(index, width));
                let reach = max_reach * (strength / pass.span).min(1.);
                if reach <= 0.004 {
                    let source = image.pixels[sample];
                    // The clear end still needs final alpha recovery and any
                    // inline tint or noise, even though it reads no neighbours.
                    if !last {
                        *pixel = source;
                        continue;
                    }
                    if let Some(blend) = blend {
                        *pixel = blend.apply(source, Some(strength));
                        continue;
                    }
                    *pixel =
                        finish.sample(source.to_array().map(f32::from), strength, index, width);
                    continue;
                }
                if reach != previous_reach {
                    len = kernel(&mut weights, 0.5 * (reach + 1.), reach);
                    previous_reach = reach;
                }
            }
            let position = if axis == 0 {
                sample % width
            } else {
                sample / width
            };
            let mut rgba = image.pixels[sample].to_array().map(f32::from);
            for value in &mut rgba {
                *value *= weights[0];
            }
            for (offset, &weight) in weights[..len].iter().enumerate().skip(1) {
                let a = image.pixels[sample - offset.min(position) * stride];
                let b = image.pixels[sample + offset.min(length - 1 - position) * stride];
                for c in 0..4 {
                    rgba[c] += (a[c] as f32 + b[c] as f32) * weight;
                }
            }
            if last && let Some(blend) = blend {
                // Shaders.kt finishes the last axis and its tint before
                // quantization. Rounding a sub-byte alpha to one first can
                // turn a faint outer tap into a fully opaque fringe.
                *pixel = blend.apply_sample(rgba, Some(strength));
                continue;
            }
            *pixel = if last {
                finish.sample(rgba, strength, index, width)
            } else {
                quantize(rgba)
            };
        }
        std::mem::swap(&mut image.pixels, &mut buffer);
    }
}

// The fractional outer tap changes continuously with the progressive radius.
// Generate successive Gaussian weights by recurrence, as in the loop shader.
fn kernel(weights: &mut [f32], sigma: f32, reach: f32) -> usize {
    let len = reach.ceil() as usize + 1;
    let weights = &mut weights[..len];
    weights[0] = 1.;
    let mut step = (-0.5 / (sigma * sigma)).exp();
    let ratio = step * step;
    let mut weight = 1.;
    let mut sum = 1.;
    for (i, tap) in weights.iter_mut().enumerate().skip(1) {
        weight *= step;
        step *= ratio;
        *tap = weight * (reach + 1. - i as f32).min(1.);
        sum += 2. * *tap;
    }
    for weight in weights {
        *weight /= sum;
    }
    len
}
