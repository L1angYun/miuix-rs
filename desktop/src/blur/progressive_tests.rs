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

    fn reduce(&self, size: [usize; 2], step: f64, tap: f64, covered: [usize; 2]) -> Self {
        let [right, bottom] = covered.map(|n| n.max(1) as f64 - 0.5);
        Self::from_fn(size[0], size[1], |x, y| {
            let x = (x as f64 + 0.5) * step;
            let y = (y as f64 + 0.5) * step;
            let mut sum = [0.; 4];
            for dx in [-tap, tap] {
                for dy in [-tap, tap] {
                    let pixel = self.sample((x + dx).min(right), (y + dy).min(bottom));
                    for (out, v) in sum.iter_mut().zip(pixel) {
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
        // Only the primary tier has a partial trailing texel. Sharp bands
        // are independent recordings with their own integer bounds.
        let last = if threshold == 0. {
            [settings.width, settings.height].map(|n| (n / scale as usize).max(1) - 1)
        } else {
            [self.width - 1, self.height - 1]
        };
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
                    let mut pos = [x.min(last[0]), y.min(last[1])];
                    pos[axis] = pos[axis].saturating_add_signed(delta).min(last[axis]);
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
    let extent = |step: usize| [width, height].map(|v| v.div_ceil(step));
    let covered = |step: usize| [width, height].map(|v| v / step);
    let half = original.reduce(extent(2), 2., 0., covered(1));
    let mut coarse = &half;
    let quarter;
    let eighth;
    let sixteenth;
    if scale == 4. {
        quarter = half.reduce(extent(4), 2., 0.25, covered(2));
        coarse = &quarter;
    } else if scale >= 8. {
        eighth = half.reduce(extent(8), 4., 1., covered(2));
        coarse = &eighth;
        if scale == 16. {
            sixteenth = eighth.reduce(extent(16), 2., 0.25, covered(8));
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
fn only_transparent_handoff_outputs_can_be_scissored() {
    for sigma in [4.5, 9., 12., 15.75, 32., 115.] {
        for density in [1., 1.75, 4.] {
            for reverse in [false, true] {
                for axis in 0..2 {
                    let mut p = Params::default();
                    let mut screen = [719, 719];
                    screen[axis] = 145;
                    p[2] = sigma;
                    p[4..8].copy_from_slice(&[0., 0., 1., 1.]);
                    p[8] = f32::from(axis == 0);
                    p[9] = if reverse { 145. } else { 0. };
                    p[10] = if reverse { -1. / 145. } else { 1. / 145. };
                    p[11] = 1.;
                    p[13..15].fill(1.);
                    let plan = Plan::new(p, screen, density);
                    for stage in &plan.stages {
                        let q = stage.params;
                        let area = stage.output_scissor();
                        let [w, h] = stage.size;
                        if !matches!(q[3], 3. | 4.) || q[7] == 0. {
                            assert_eq!(area, [0, 0, w, h]);
                            continue;
                        }
                        assert_eq!(area[1 - axis], 0);
                        assert_eq!(area[3 - axis], stage.size[1 - axis]);
                        assert!(area[2 + axis] > 0);
                        let kept = area[axis]..area[axis] + area[axis + 2];
                        for i in 0..stage.size[axis] {
                            if kept.contains(&i) {
                                continue;
                            }
                            let center =
                                f64::from(q[4 + axis]) + (f64::from(i) + 0.5) * f64::from(q[6]);
                            let raw = if reverse {
                                1. - center / 145.
                            } else {
                                center / 145.
                            };
                            let threshold = f64::from(q[7]);
                            let phase = (smooth(raw) - threshold) / (1. - threshold);
                            let slope = if q[3] == 4. {
                                1.
                            } else if q[6] == 2. {
                                1. / 0.55
                            } else {
                                1. / 0.65
                            };
                            assert!(smooth(phase * slope) <= 0.004);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn vertical_passes_reuse_only_finished_recordings() {
    for ([w, h], drawn, saved) in [([720, 144], 232_560, 20_880), ([678, 490], 703_440, 59_895)] {
        let mut p = Params::default();
        p[2] = 15.75;
        p[4..8].copy_from_slice(&[0., 0., 1., 1.]);
        p[8..12].copy_from_slice(&[0., 0., 1. / h as f32, 1.]);
        p[13..15].fill(1.);
        let mut plan = Plan::new(p, [w, h], 1.75);
        let mut pixels = w * h;
        let mut reused = 0;
        for (i, stage) in plan.stages.iter().enumerate() {
            let area = stage.size[0] * stage.size[1];
            pixels += area;
            if plan.reusable_recording(i).is_some() {
                reused += area;
            }
        }
        assert_eq!((pixels, reused), (drawn, saved));
        let [main, bridge, fine] = plan.layers;
        let primary = plan.reusable_recording(main).unwrap();
        let copy = plan.reusable_recording(bridge).unwrap();
        assert_ne!(primary, 0); // level zero still feeds the 2x bridge
        assert_eq!(plan.stages[copy].input, Some(0));
        assert!(plan.reusable_recording(fine).is_none());
        // A new consumer must prevent reuse even with unchanged dimensions.
        plan.layers[2] = primary;
        assert!(plan.reusable_recording(main).is_none());
        plan.add(Some(copy), [w, h], p);
        assert!(plan.reusable_recording(bridge).is_none());
    }

    // A 1x desktop header only has the half-size primary recording.
    let mut p = Params::default();
    p[2] = 9.;
    p[4..8].copy_from_slice(&[0., 0., 1., 1.]);
    p[8..12].copy_from_slice(&[0., 0., 1. / 82., 1.]);
    p[13..15].fill(1.);
    let plan = Plan::new(p, [1018, 82], 1.);
    assert_eq!(plan.reusable_recording(plan.layers[0]), Some(0));
    assert_eq!(plan.stages[0].size, [509, 41]);
}

#[test]
fn top_bar_skips_transparent_rows_without_shrinking_the_kernel_inputs() {
    let mut p = Params::default();
    p[2] = 15.75;
    p[4..8].copy_from_slice(&[0., 0., 1., 144. / 1563.]);
    p[8..12].copy_from_slice(&[0., 0., 1. / 144., 1.]);
    p[13..15].fill(1.);
    let plan = Plan::new(p, [720, 1563], 1.75);
    let mut full = 720 * 144;
    let mut clipped = full;
    let mut sets = 0;
    for s in &plan.stages {
        full += s.size[0] * s.size[1];
        let mut commands = super::super::scissor_changes(s.size, [s.output_scissor()]);
        let ([_, _, w, h], changed) = commands.next().unwrap();
        sets += usize::from(changed);
        clipped += w * h;
    }
    // The final resolve also starts on its full 720 x 144 attachment.
    assert_eq!((plan.stages.len() + 1, sets), (10, 2));
    assert_eq!(full, 232560);
    assert_eq!(clipped, 224280);
    p[11] = 0.5;
    for stage in Plan::new(p, [720, 1563], 1.75).stages {
        let [w, h] = stage.size;
        assert_eq!(stage.output_scissor(), [0, 0, w, h]);
    }
}

#[test]
fn partial_rows_and_columns_are_excluded_from_reduction_and_both_blur_axes() {
    let mut p = Params::default();
    p[2] = 54.;
    p[4..8].copy_from_slice(&[0., 0., 1., 1.]);
    p[8..12].copy_from_slice(&[0., 0., 1. / 421., 1.]);
    p[13..15].fill(1.);
    // BackdropInputBoundsTest uses a 1221 x 421 unpadded backdrop at 8x.
    let plan = Plan::new(p, [1221, 421], 3.);
    let first = &plan.stages[0];
    assert_eq!(first.size, [611, 211]);
    let half_bounds = [0.5 / 611., 0.5 / 211., 609.5 / 611., 209.5 / 211.];
    assert_eq!(plan.stages[1].params[20..24], half_bounds);
    for stage in &plan.stages[2..=plan.layers[0]] {
        assert_eq!(stage.size, [153, 53]);
        assert_eq!(
            stage.params[20..24],
            [0.5 / 153., 0.5 / 53., 151.5 / 153., 51.5 / 53.]
        );
    }
    // The exact integer 2x2 path needs the same input clamp as the 4x box.
    p[2] = 13.5;
    let quarter = Plan::new(p, [1221, 421], 3.);
    assert_eq!(quarter.stages[1].params[26], 2.);
    assert_eq!(quarter.stages[1].params[20..24], half_bounds);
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
    let half = image.reduce([2, 2], 2., 0., [3, 3]);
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
#[ignore = "requires a wgpu adapter"]
fn transparent_handoffs_preserve_nonzero_origins_across_surface_formats() -> crate::gpu::Result<()>
{
    use wgpu::TextureFormat;

    // An aligned row permits comparing both copies without any padding.
    let [width, height] = [256u32, 193];
    let row = 4 * width;
    let bytes = u64::from(row * height);
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    let mut pixels = Vec::new();
    for y in 0..height {
        for x in 0..width {
            let rgba = match (x / 5 + y / 3) % 4 {
                0 => [0, 0, 0, 0],
                1 => [255; 4],
                2 => [0, 0, 0, 255],
                _ => [255, 0, 0, 119],
            };
            pixels.extend_from_slice(&rgba);
        }
    }
    for format in [
        TextureFormat::Rgba8Unorm,
        TextureFormat::Bgra8Unorm,
        TextureFormat::Rgba8UnormSrgb,
        TextureFormat::Bgra8UnormSrgb,
    ] {
        gpu.blur = Some(Blur::new(&gpu.device));
        gpu.renderer = egui_wgpu::Renderer::new(&gpu.device, format, None, 1, false);
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Progressive output"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let read = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Full and scissored output"),
            size: 2 * bytes,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let ctx = egui::Context::default();
        let source = ctx.load_texture(
            "alpha stripes",
            egui::ColorImage::from_rgba_unmultiplied([width as usize, height as usize], &pixels),
            egui::TextureOptions::NEAREST,
        );
        let uv = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
        let mut cropped = false;
        for (density, direction, radius, start, end) in [
            (1.25, 0, 10., 0., 1.),
            (1.75, 1, 35., 0.83, 0.12),
            (1.75, 2, 35., 0., 1.),
            (1.75, 2, 35., 1., 0.),
            (1.75, 2, 35., 0.5, 0.5),
            (2.5, 3, 75., 0.08, 0.81),
            (3., 3, 100., 0., 1.),
        ] {
            let screen =
                Rect::from_min_size(Pos2::ZERO, vec2(width as f32, height as f32) / density);
            let card =
                Rect::from_min_max(pos2(21.25, 19.5) / density, pos2(227.75, 160.75) / density);
            for full in [true, false] {
                gpu.blur.as_mut().unwrap().full_region = full;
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
                    p.rect_filled(screen, 0., Color32::BLUE);
                    // A marked wallpaper is captured on transparent black.
                    Preview {
                        config: Config {
                            direction,
                            radius,
                            start,
                            end,
                            noise: 0.02,
                            ..Default::default()
                        },
                        blend: 0,
                        dark: false,
                        texture: PROGRESSIVE,
                    }
                    .begin(&p, card);
                    p.image(source.id(), card, uv, Color32::WHITE);
                    p.image(PROGRESSIVE, card, uv, Color32::WHITE);
                });
                gpu.paint(&target, [width, height], &ctx, output);
                let targets = gpu.blur.as_ref().unwrap().targets.as_ref().unwrap();
                let LayerFilters::Progressive(levels) = &targets.layers[0].passes else {
                    panic!("missing progressive tier");
                };
                cropped |= levels.images.iter().any(|im| im.scissor[2..] != im.size);
                let mut encoder = gpu.device.create_command_encoder(&Default::default());
                encoder.copy_texture_to_buffer(
                    target.as_image_copy(),
                    wgpu::TexelCopyBufferInfo {
                        buffer: &read,
                        layout: wgpu::TexelCopyBufferLayout {
                            offset: if full { 0 } else { bytes },
                            bytes_per_row: Some(row),
                            rows_per_image: None,
                        },
                    },
                    target.size(),
                );
                gpu.queue.submit([encoder.finish()]);
            }
            let (tx, rx) = std::sync::mpsc::channel();
            let slice = read.slice(..);
            slice.map_async(wgpu::MapMode::Read, move |result| {
                let _ = tx.send(result);
            });
            gpu.device.poll(wgpu::PollType::Wait)?;
            rx.recv()??;
            {
                let values = slice.get_mapped_range();
                let (full, clipped) = values.split_at(bytes as usize);
                if let Some(i) = full.iter().zip(clipped).position(|(a, b)| a != b) {
                    panic!(
                        "{format:?} density={density} direction={direction} radius={radius} start={start} end={end} byte {i} full={} clipped={}",
                        full[i], clipped[i]
                    );
                }
            }
            read.unmap();
        }
        assert!(cropped, "{format:?} must exercise a real scissor");
    }
    Ok(())
}

#[test]
fn reduced_ramps_keep_only_full_resolution_grain_within_budget() {
    let mut params = Params::default();
    params[2] = 15.75;
    params[4..8].copy_from_slice(&[0., 0., 1., 1.]);
    params[8..12].copy_from_slice(&[1., 0., 1. / 512., 1.]);
    params[13..15].fill(1.);
    for (width, noise, full) in [
        (512, 0., 0.),
        (512, 0.003, 0.),
        (512, 0.005, 0.),
        (512, 0.006, 0.006),
        (4096, 0.04, 0.04),
        (4097, 0.04, 0.),
    ] {
        params[15] = noise;
        let plan = Plan::new(params, [width, 256], 1.75);
        for stage in &plan.stages {
            assert_eq!(stage.params[15], 0.);
        }
        assert_eq!(plan.resolve[15], full);
    }
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn inactive_progressive_kernel_preserves_wallpaper_alpha() -> crate::gpu::Result<()> {
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    let ctx = egui::Context::default();
    let density = 1.25;
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(17., 9.) / density);
    let uv = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
    let red = Color32::from_rgba_premultiplied(128, 0, 0, 128);
    let handle = ctx.load_texture(
        "half red",
        egui::ColorImage::filled([1, 1], red),
        egui::TextureOptions::NEAREST,
    );
    // At this density 1.25dp and 1.5dp straddle the 0.5px kernel cutoff.
    // A ramp blend also recovers alpha, even with both axes disabled.
    for (radius, blend, expected) in [
        (0., 0, [128_u8, 0, 127, 255]),
        (1.25, 0, [128, 0, 127, 255]),
        (1.5, 0, [255, 0, 0, 255]),
        (0., 1, [255, 15, 15, 255]),
        (0., 0, [128, 0, 127, 255]),
    ] {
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
            p.rect_filled(screen, 0., Color32::BLUE);
            Preview {
                config: Config {
                    radius,
                    direction: 2,
                    start: 0.75,
                    end: 1.,
                    ..Default::default()
                },
                blend,
                dark: false,
                texture: PROGRESSIVE,
            }
            .begin(&p, screen);
            p.image(handle.id(), screen, uv, Color32::WHITE);
            p.image(PROGRESSIVE, screen, uv, Color32::WHITE);
        });
        let pixels = gpu.readback([17, 9], &ctx, output)?;
        let center = 4 * (4 * 17 + 8);
        let pixel = &pixels[center..center + 4];
        assert!(
            pixel.iter().zip(expected).all(|(&a, b)| a.abs_diff(b) <= 1),
            "radius={radius} blend={blend} pixel={pixel:?} expected={expected:?}"
        );
    }
    Ok(())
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
                    let mut live = 0;
                    for (i, image) in p.images.iter().enumerate() {
                        if let Some(input) = image.input {
                            assert_ne!(p.images[input].output, image.output);
                        }
                        let owner = p.images[..i].iter().position(|v| v.output == image.output);
                        assert_eq!(owner, image.reused);
                        if owner.is_none() {
                            live += super::super::work::pixels(image.size);
                        }
                    }
                    assert!(p.images.iter().any(|im| im.reused.is_some()));
                    assert_eq!(p.image_pixels(), live);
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

#[test]
#[ignore = "requires a wgpu adapter"]
fn handoff_scissors_match_full_passes_when_reversing_a_live_ramp() -> crate::gpu::Result<()> {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    // Deliberately leave a tiny viewport and scissor in the egui pass.
    // This is a real renderer callback, not an ignored backdrop marker.
    struct PinClip(Arc<AtomicUsize>);
    impl egui_wgpu::CallbackTrait for PinClip {
        fn paint(
            &self,
            _: egui::PaintCallbackInfo,
            pass: &mut wgpu::RenderPass<'static>,
            _: &egui_wgpu::CallbackResources,
        ) {
            self.0.fetch_add(1, Ordering::Relaxed);
            pass.set_viewport(0., 0., 1., 1., 0., 1.);
            pass.set_scissor_rect(0, 0, 1, 1);
        }
    }

    let calls = Arc::new(AtomicUsize::new(0));
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    let ctx = egui::Context::default();
    let [w, h] = [259, 145];
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(w as f32, h as f32));
    let uv = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
    let mut draw = |full, direction, radius, start, end, callback| {
        gpu.blur
            .get_or_insert_with(|| Blur::new(&gpu.device))
            .full_region = full;
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                let p = ctx.layer_painter(egui::LayerId::background());
                p.rect_filled(screen, 0., Color32::BLUE);
                for x in (0..w).step_by(7) {
                    p.rect_filled(
                        Rect::from_min_size(pos2(x as f32, 0.), vec2(3., h as f32)),
                        0.,
                        Color32::RED,
                    );
                }
                for y in (0..h).step_by(11) {
                    p.rect_filled(
                        Rect::from_min_size(pos2(0., y as f32), vec2(w as f32, 2.)),
                        0.,
                        Color32::GREEN,
                    );
                }
                if callback {
                    p.add(egui::Shape::Callback(
                        egui_wgpu::Callback::new_paint_callback(screen, PinClip(calls.clone())),
                    ));
                }
                Preview {
                    texture: PROGRESSIVE,
                    config: Config {
                        radius,
                        direction,
                        start,
                        end,
                        noise: 0.02,
                        ..Default::default()
                    },
                    blend: 0,
                    dark: false,
                }
                .begin(&p, screen);
                p.image(PROGRESSIVE, screen, uv, Color32::WHITE);
            },
        );
        gpu.readback([w, h], &ctx, output)
    };
    for (direction, radius, start, end) in [
        (0, 35., 0., 1.),
        (1, 35., 0., 1.),
        (2, 35., 0., 1.),
        (3, 35., 0., 1.),
        (0, 10., 0.83, 0.12),
        (1, 75., 0.08, 0.81),
    ] {
        let expected = draw(true, direction, radius, start, end, false)?;
        assert!(expected == draw(false, direction, radius, start, end, false)?);
        let before = calls.load(Ordering::Relaxed);
        assert!(expected == draw(false, direction, radius, start, end, true)?);
        // Verify that both the prefix and final presentation replayed it.
        assert_eq!(calls.load(Ordering::Relaxed) - before, 2);
    }
    Ok(())
}
