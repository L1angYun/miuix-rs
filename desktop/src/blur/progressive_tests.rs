// SPDX-License-Identifier: GPL-3.0-only

use super::super::{Config, LayerFilters, PROGRESSIVE, Preview};
use super::*;
use crate::gpu::Gpu;
use egui::{Color32, Pos2, Rect, pos2, vec2};

// Independent per-texel reference. Unlike the GPU it evaluates overlays on
// the entire card and sums individual integer taps using f64, without the
// paired offsets, recurrence, clipped band bounds or production level plan.
type Pixel = [f64; 4];

struct Frame {
    width: usize,
    height: usize,
    pixels: Vec<Pixel>,
}

fn smooth(t: f64) -> f64 {
    let x = t.clamp(0., 1.);
    x * x * (3. - 2. * x)
}

impl Frame {
    fn from_fn(width: usize, height: usize, mut f: impl FnMut(usize, usize) -> Pixel) -> Self {
        let pixels = (0..width * height)
            .map(|i| f(i % width, i / width).map(|v| v.round().clamp(0., 255.)))
            .collect();
        Self {
            width,
            height,
            pixels,
        }
    }

    fn sample(&self, x: f64, y: f64) -> Pixel {
        let x = (x - 0.5).clamp(0., (self.width - 1) as f64);
        let y = (y - 0.5).clamp(0., (self.height - 1) as f64);
        let mut pixel = [0.; 4];
        for (yy, wy) in [(y.floor(), 1. - y.fract()), (y.ceil(), y.fract())] {
            for (xx, wx) in [(x.floor(), 1. - x.fract()), (x.ceil(), x.fract())] {
                let sample = self.pixels[yy as usize * self.width + xx as usize];
                for (out, value) in pixel.iter_mut().zip(sample) {
                    *out += value * wx * wy;
                }
            }
        }
        pixel
    }

    fn reduce(&self, size: [usize; 2], step: f64, tap: f64) -> Self {
        Self::from_fn(size[0], size[1], |x, y| {
            let x = (x as f64 + 0.5) * step;
            let y = (y as f64 + 0.5) * step;
            let mut sum = [0.; 4];
            for dx in [-tap, tap] {
                for dy in [-tap, tap] {
                    for (out, v) in sum.iter_mut().zip(self.sample(x + dx, y + dy)) {
                        *out += v * 0.25;
                    }
                }
            }
            sum
        })
    }

    fn filter(
        &self,
        settings: &Reference,
        scale: f64,
        max_radius: f64,
        threshold: f64,
        slope: f64,
    ) -> Self {
        let pass = |source: &Self, axis: usize| {
            Self::from_fn(source.width, source.height, |x, y| {
                let phase = settings.phase(x, y, scale);
                let m = ((phase - threshold) / (1. - threshold)).clamp(0., 1.);
                let opacity = if axis == 1 && threshold > 0. {
                    smooth(m * slope)
                } else {
                    1.
                };
                if opacity <= 0.004 {
                    return [0.; 4];
                }
                let radius = max_radius * (1. - m);
                let sigma = 0.5 * (radius + 1.);
                let extent = if radius <= 0.004 {
                    0
                } else {
                    radius.ceil() as isize
                };
                let mut sum = [0.; 4];
                let mut mass = 0.;
                for delta in -extent..=extent {
                    let d = delta as f64;
                    let w = (-0.5 * (d / sigma).powi(2)).exp() * (1. + radius - d.abs()).min(1.);
                    let mut pos = [x, y];
                    let last = [source.width - 1, source.height - 1][axis];
                    pos[axis] = pos[axis].saturating_add_signed(delta).min(last);
                    let sample = source.pixels[pos[1] * source.width + pos[0]];
                    for (out, value) in sum.iter_mut().zip(sample) {
                        *out += w * value;
                    }
                    mass += w;
                }
                sum.map(|v| opacity * v / mass)
            })
        };
        pass(&pass(self, 0), 1)
    }

    fn over(&mut self, overlay: &Self, scale: f64) {
        for (i, pixel) in self.pixels.iter_mut().enumerate() {
            let x = (i % self.width) as f64 + 0.5;
            let y = (i / self.width) as f64 + 0.5;
            let layer = overlay.sample(x / scale, y / scale);
            *pixel = std::array::from_fn(|i| layer[i] + pixel[i] * (1. - layer[3] / 255.));
        }
    }
}

struct Reference {
    config: Config,
    width: usize,
    height: usize,
}

impl Reference {
    fn phase(&self, x: usize, y: usize, scale: f64) -> f64 {
        let xc = (x as f64 + 0.5) * scale / self.width as f64;
        let yc = (y as f64 + 0.5) * scale / self.height as f64;
        let t = [yc, 1. - yc, xc, 1. - xc][self.config.direction];
        let start = f64::from(self.config.start);
        let end = f64::from(self.config.end);
        let raw = ((t - start) / (end - start)).clamp(0., 1.);
        smooth(raw.powf(f64::from(self.config.curve)))
    }
}

pub(crate) fn tier_reference(
    source: &[[u8; 3]],
    width: usize,
    config: Config,
    density: f32,
) -> Vec<[u8; 3]> {
    let height = source.len() / width;
    let args = Reference {
        config,
        width,
        height,
    };
    let sigma = f64::from(config.radius * 0.45 * density);
    let (scale, variance, mid, sharp) = if sigma < 12. {
        (2., 3.0265, 0., 0.88)
    } else if sigma < 32. {
        (4., 7.5625, 0.60, 0.94)
    } else if sigma < 115. {
        (8., 9., 0.68, 0.97)
    } else {
        (16., 202.696, 0.72, 0.97)
    };
    let original = Frame::from_fn(width, height, |x, y| {
        let [r, g, b] = source[y * width + x].map(f64::from);
        [r, g, b, 255.]
    });
    let extent = |step: f64| [width, height].map(|v| ((v as f64 / step).round() as usize).max(1));
    let half = original.reduce(extent(2.), 2., 0.);
    let mut coarse = &half;
    let quarter;
    let eighth;
    let sixteenth;
    if scale == 4. {
        quarter = half.reduce(extent(4.), 2., 0.25);
        coarse = &quarter;
    } else if scale >= 8. {
        eighth = half.reduce(extent(8.), 4., 1.);
        coarse = &eighth;
        if scale == 16. {
            sixteenth = eighth.reduce(extent(16.), 2., 0.25);
            coarse = &sixteenth;
        }
    }
    let max = (2. * (sigma * sigma - variance).sqrt() / scale - 1.).clamp(0., 24.);
    let blurred = coarse.filter(&args, scale, max, 0., 1.);
    let mut result = Frame {
        width,
        height,
        pixels: (0..width * height)
            .map(|i| {
                blurred.sample(
                    ((i % width) as f64 + 0.5) / scale,
                    ((i / width) as f64 + 0.5) / scale,
                )
            })
            .collect(),
    };
    let mut bridge_radius = max;
    if mid > 0. {
        let effective = (max * (1. - mid) + 1.) * 0.5 * scale;
        bridge_radius = ((effective * effective + variance - 3.0265).sqrt() - 1.).clamp(0., 24.);
        result.over(&half.filter(&args, 2., bridge_radius, mid, 1. / 0.55), 2.);
    }
    let at_sharp = bridge_radius * (1. - sharp) / (1. - mid);
    let mut sharp_radius = 2. * ((at_sharp + 1.).powi(2) + 3.0265).sqrt() - 1.;
    let slope = if sharp_radius < 1.2 * f64::from(density) {
        sharp_radius = 0.;
        1.
    } else {
        1. / 0.65
    };
    result.over(&original.filter(&args, 1., sharp_radius, sharp, slope), 1.);
    result
        .pixels
        .iter()
        .map(|p| std::array::from_fn(|i| p[i].round() as u8))
        .collect()
}

#[test]
fn thresholds_match_the_primary_and_clear_end_handoffs() {
    for (index, boundary) in [4.5_f32, 12., 32., 115.].into_iter().enumerate() {
        assert_eq!(exponent(boundary - 0.0001), index);
        assert_eq!(exponent(boundary), index + 1);
        let [primary, bridge, sharp] = kernels(boundary);
        assert_eq!(primary.scale, [2., 4., 8., 16.][index]);
        assert_eq!(bridge.threshold, [0., 0.60, 0.68, 0.72][index]);
        assert_eq!(sharp.threshold, [0.88, 0.94, 0.97, 0.97][index]);
        assert_eq!(bridge.radius > 0., index > 0);
        assert!(sharp.radius >= 0.5);
    }
    for (actual, expected) in kernels(15.75).iter().zip([6.7540, 6.7035, 4.3098]) {
        assert!((actual.radius - expected).abs() < 0.0001);
    }
    assert_eq!(kernels(114.)[0].radius, 24.);
}

#[test]
fn reversed_and_clipped_bands_preserve_the_original_ramp() {
    let mut params = Params::default();
    params[2] = 15.75;
    params[4..8].copy_from_slice(&[0., 0., 1., 1.]);
    params[8..12].copy_from_slice(&[0., 0., 1. / 512., 1.]);
    params[13..15].fill(1.);
    let [_, bridge, fine] = kernels(params[2]);
    let grad = Gradient::new(&params, [256, 512]);
    let low = grad.band(bridge, false).unwrap();
    let high = grad.band(fine, false).unwrap();
    assert!(high.origin[1] > low.origin[1]);
    assert_eq!(low.origin[1] % 2., 0.);
    assert_eq!(high.end(1), 512.);
    params[7] = 0.5;
    let clipped = Gradient::new(&params, [256, 512]);
    assert!(clipped.band(fine, false).is_none());
    params[7] = 1.;
    params[9] = 512.;
    params[10] = -1. / 512.;
    let reverse = Gradient::new(&params, [256, 512])
        .band(fine, false)
        .unwrap();
    assert_eq!(reverse.origin[1], 0.);
    assert_eq!(reverse.size, high.size);

    let regular = Plan::new(params, [256, 512], 1.75);
    let mask = Plan::new(params, [256, 512], 4.);
    assert_eq!(regular.stages.len(), mask.stages.len() + 1);
    assert_eq!(mask.stages.last().unwrap().params[3], 4.);
}

#[test]
fn aligned_half_recordings_round_once_and_duplicate_the_odd_edge() {
    // The first 2x2 mean is exactly 127.5. On the last row and column the
    // out-of-bounds neighbors must repeat the final visible source texel.
    let image = Frame::from_fn(3, 3, |x, y| {
        [
            if (x + y) % 2 == 0 { 0. } else { 255. },
            3. * y as f64,
            x as f64,
            255.,
        ]
    });
    let half = image.reduce([2, 2], 2., 0.);
    assert_eq!(
        half.pixels,
        [
            [128., 2., 1., 255.],
            [128., 2., 2., 255.],
            [128., 6., 1., 255.],
            [0., 6., 2., 255.]
        ]
    );
    let mut params = Params::default();
    params[2] = 12.;
    params[4..8].copy_from_slice(&[0., 0., 1., 1.]);
    params[8..12].copy_from_slice(&[0., 0., 1. / 64., 1.]);
    params[13..15].fill(1.);
    let grid = Plan::new(params, [64, 64], 1.);
    assert_eq!(grid.stages[0].params[26], 2.);
    assert_eq!(grid.stages[1].params[26], 2.);
    // A shifted subpixel halo is not an integer 2x2 box. It must continue
    // to use bilinear filtering before the aligned local reduction.
    params[5] = 0.25;
    params[9] = -40.;
    params[10] = 1. / 96.;
    let shifted = Plan::new(params, [64, 64], 1.);
    assert_eq!(shifted.stages[0].params[26], 0.);
    assert_eq!(shifted.stages[1].params[26], 2.);
}

#[test]
fn dither_and_grain_run_at_only_one_resolution() {
    let mut params = Params::default();
    params[2] = 15.75;
    params[4..8].copy_from_slice(&[0., 0., 1., 1.]);
    params[8..12].copy_from_slice(&[1., 0., 1. / 512., 1.]);
    params[13..15].fill(1.);
    for (noise, coarse, full) in [
        (0., 0., 0.),
        (0.003, 0.006, 0.),
        (0.005, 0.009, 0.),
        (0.006, 0., 0.006),
    ] {
        params[15] = noise;
        let plan = Plan::new(params, [512, 256], 1.75);
        for (index, stage) in plan.stages.iter().enumerate() {
            assert_eq!(
                stage.params[15],
                if index == plan.layers[0] { coarse } else { 0. }
            );
        }
        assert_eq!(plan.resolve[15], full);
    }
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn impulse_and_gradient_follow_level_changes_without_stale_uniforms() -> crate::gpu::Result<()> {
    const W: usize = 113;
    const H: usize = 79;
    let source: Vec<_> = (0..W * H)
        .map(|i| {
            let (x, y) = (i % W, i / W);
            [
                255 * u8::from(x == 13),
                (255 * y / (H - 1)) as u8,
                255 * (i % 2) as u8,
            ]
        })
        .collect();
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    let mut id = None;
    for (radius, density) in [
        (10., 1.),
        (26.7, 1.),
        (71.2, 1.),
        (85.3, 3.),
        (9., 1.),
        (10., 1.),
    ] {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(W as f32, H as f32) / density);
        let config = Config {
            direction: 2,
            radius,
            ..Default::default()
        };
        let image = egui::ColorImage::from_rgb([W, H], source.as_flattened());
        let handle = ctx.load_texture("impulse", image, egui::TextureOptions::NEAREST);
        let mut render = || -> crate::gpu::Result<(Vec<u8>, usize)> {
            let mut input = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(density);
            let output = ctx.run(input, |ctx| {
                let p = ctx.layer_painter(egui::LayerId::background());
                let uv = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
                p.image(handle.id(), screen, uv, Color32::WHITE);
                Preview {
                    config,
                    blend: 0,
                    dark: false,
                    texture: PROGRESSIVE,
                }
                .begin(&p, screen);
                p.image(PROGRESSIVE, screen, uv, Color32::WHITE);
            });
            let pixels = gpu.readback([W as u32, H as u32], &ctx, output)?;
            let targets = gpu.blur.as_ref().unwrap().targets.as_ref().unwrap();
            let layer = &targets.layers[0];
            assert_eq!(*id.get_or_insert(layer.id), layer.id);
            let uploads = match &layer.passes {
                LayerFilters::Progressive(p) => {
                    assert!(targets.scratch.is_none());
                    p.images.iter().map(|i| i.pass.uploads).sum::<usize>()
                        + p.resolve.as_ref().unwrap().1.uploads
                }
                LayerFilters::Screen(p) => {
                    assert!(targets.scratch.is_some());
                    p.iter().map(|s| s.uploads).sum()
                }
                LayerFilters::Foreground(_) => unreachable!(),
            };
            Ok((pixels, uploads))
        };
        let (actual, count) = render()?;
        let (repeated, next) = render()?;
        assert_eq!(count, next);
        assert!(actual == repeated);
        if radius * 0.45 * density < 4.5 {
            continue;
        }
        let expected = tier_reference(&source, W, config, density);
        let mut error = [0usize; 3];
        for (i, (pixel, rgb)) in actual.as_chunks::<4>().0.iter().zip(expected).enumerate() {
            for (channel, (a, b)) in pixel.iter().zip(rgb).enumerate() {
                let delta = a.abs_diff(b);
                assert!(
                    delta <= 2,
                    "radius {radius}, density {density}, pixel {i}: {pixel:?} vs {rgb:?}"
                );
                error[channel] += usize::from(delta);
            }
        }
        let mean = error.iter().sum::<usize>() as f32 / (3 * W * H) as f32;
        assert!(
            mean < 0.5,
            "radius={radius} density={density} mean={mean}, RGB absolute errors={error:?}"
        );
    }
    Ok(())
}
