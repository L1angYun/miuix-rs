// SPDX-License-Identifier: GPL-3.0-only

use super::super::{Config, FOREGROUND, LayerFilters, Preview, TEXTURE};
use super::*;
use crate::gpu::Gpu;
use egui::{Color32, Mesh, Pos2, Rect, TextureId, pos2, vec2};

#[test]
fn grain_and_inline_dither_never_run_twice() {
    assert_eq!(dither_sites(0.0045, 1., 8192.), (0.0045, 0.));
    assert_eq!(dither_sites(0.005, 1.189, 512.), (0., 0.));
    assert_eq!(dither_sites(0.005, 2., 4097.), (0., 0.));
    assert_eq!(dither_sites(0.04, 1., 512.), (0.04, 0.));
    assert_eq!(dither_sites(0.04, 2., 4096.), (0., 0.04));
    assert_eq!(dither_sites(0.04, 2., 4097.), (0.04, 0.));
}

#[test]
fn quarter_octaves_compensate_prefilter_variance_before_pairing() {
    for (sigma, scale, variance, pairs) in [
        (0.5, 1., 0.25, 0.),
        (9., 3.363_585_7, 6.591_3, 4.),
        (15.75, 6.727_171_4, 5.290_5, 4.),
        (31.5, 13.454_343, 4.629_2, 3.),
        (45., 16., 7.118_4, 4.),
        (78.75, 16., 23.433_1, 7.),
    ] {
        let actual = level(sigma, 640.);
        assert!((actual - scale).abs() < 0.0001);
        let v = adjusted_variance(sigma, actual);
        assert!((v - variance).abs() < 0.0001, "sigma={sigma}, variance={v}");
        let weights = folded_weights(v);
        assert_eq!(weights[15], pairs);
        let side: f32 = weights[..14].as_chunks::<2>().0.iter().map(|p| p[1]).sum();
        assert!((weights[14] + 2. * side - 1.).abs() < 1e-6);
        for (n, tap) in weights[..2 * pairs as usize]
            .as_chunks::<2>()
            .0
            .iter()
            .enumerate()
        {
            let a = (2 * n + 1) as f32;
            assert!((a..=a + 1.).contains(&tap[0]));
            assert!(tap[1] >= 0.002);
        }
    }
}

#[test]
fn cascade_rounds_from_the_original_extent_and_filters_the_remainder() {
    let plan = Plan::new(78.75, [679., 491.]);
    assert_eq!(
        plan.images().collect::<Vec<_>>(),
        [[340, 246], [85, 62], [43, 31], [43, 31], [43, 31]]
    );
    assert_eq!(
        plan.steps
            .iter()
            .map(|s| (s.scale, s.offset))
            .collect::<Vec<_>>(),
        [(2., 0.), (8., 1.), (16., 0.25)]
    );
    let fractional = Plan::new(15.75, [679., 491.]);
    assert_eq!(fractional.steps[1].scale, 4.);
    assert_eq!(fractional.steps[1].offset, 0.25);
    assert_eq!(fractional.steps[2].offset, 0.25);
    assert_eq!(fractional.steps[2].size, [101, 73]);
    assert_eq!(Plan::new(0.5, [30., 30.]).images().count(), 0);
    assert!(Plan::new(90., [1., 1.]).images().all(|size| size == [1, 1]));
}

#[test]
fn popup_at_double_density_prefilters_only_within_the_half_size_budget() {
    let sigma = super::super::GlassMaterial::Popup(false).sigma() * 2.;
    let plan = Plan::new(sigma, [576., 96.]);
    assert_eq!(
        plan.images().collect::<Vec<_>>(),
        [[288, 48], [72, 12], [36, 6], [36, 6], [36, 6]]
    );
    // DrawBackdropModifier records directly at the final level if the
    // half-size recording would exceed the offscreen limit along either axis.
    for size in [[8192., 96.], [96., 8192.]] {
        let within = Plan::new(sigma, size);
        assert_eq!(within.steps[0].scale, 2.);
        let beyond = Plan::new(sigma, size.map(|n| if n == 8192. { n + 0.25 } else { n }));
        assert_eq!(beyond.steps.len(), 1);
        assert_eq!(beyond.steps[0].scale, 16.);
    }
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn dark_overlay_keeps_colored_scrim_across_the_first_half_scale_bucket() -> crate::gpu::Result<()> {
    use super::super::{Boundary, OVERLAY};
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    let ctx = egui::Context::default();
    let size = [129, 83];
    let mut reference = None;
    // Thin glass has sigma 9 * density. 0.5 and 0.51 straddle the
    // quarter-octave transition to the first half-size recording.
    for density in [0.5, 0.51, 1.75, 2.0, 0.5] {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(129., 83.) / density);
        for predimmed in [true, false] {
            let mut input = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&input.viewport_id)
                .unwrap()
                .native_pixels_per_point = Some(density);
            let out = ctx.run(input, |ctx| {
                crate::gpu::glass_preview(ctx, 2);
                let p = ctx.layer_painter(egui::LayerId::background());
                let area = screen.expand(3.);
                if predimmed {
                    // 170 * (1 - 102/255) + [64, 32, 16].
                    p.rect_filled(area, 0., Color32::from_rgb(166, 134, 118));
                } else {
                    p.rect_filled(area, 0., Color32::from_gray(170));
                    let scrim = Color32::from_rgba_premultiplied(64, 32, 16, 102);
                    p.add(crate::gpu::marker(screen, Boundary::BeforeScrim(scrim)));
                    p.rect_filled(area, 0., Color32::RED);
                }
                p.image(
                    OVERLAY,
                    screen,
                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                    Color32::WHITE,
                );
            });
            let pixels = gpu.readback(size, &ctx, out)?;
            let targets = gpu.blur.as_ref().unwrap().targets.as_ref().unwrap();
            assert_eq!(targets.layers.len(), 1);
            match &targets.layers[0].passes {
                LayerFilters::Screen(_) => assert_eq!(density, 0.5),
                LayerFilters::Foreground(f) => {
                    assert!(density > 0.5);
                    assert_eq!(f.plan.as_ref().unwrap().steps[0].scale, 2.);
                }
                LayerFilters::Progressive(_) => panic!("unexpected progressive overlay"),
            }
            let at = (41 * 129 + 64) * 4;
            let color: [u8; 4] = pixels[at..at + 4].try_into().unwrap();
            assert_eq!(color[3], 255);
            assert!(color[0] > color[1] && color[1] > color[2]);
            let expected = *reference.get_or_insert(color);
            assert!(
                color
                    .into_iter()
                    .zip(expected)
                    .all(|(a, b)| a.abs_diff(b) <= 1),
                "density={density}, predimmed={predimmed}, {color:?} vs {expected:?}"
            );
        }
    }
    Ok(())
}

#[test]
fn capture_halo_is_limited_to_the_recorded_backdrop() {
    let mut params = Params::default();
    params[2] = 78.75;
    params[4..8].copy_from_slice(&[0.25, 0.25, 0.75, 0.75]);
    params[20..24].copy_from_slice(&[16.5 / 256., 12.5 / 256., 247.5 / 256., 231.5 / 256.]);
    assert_eq!(
        recording_bounds(&params, [256.; 2]),
        ([16., 12.], [232., 220.])
    );
    let mut scrolled = params;
    for index in [5, 7, 21, 23] {
        scrolled[index] -= 32. / 256.;
    }
    assert_eq!(
        recording_bounds(&scrolled, [256.; 2]),
        ([16., -20.], [232., 220.])
    );
    params[2] = 1.;
    assert_eq!(
        recording_bounds(&params, [256.; 2]),
        ([55., 55.], [146., 146.])
    );
}

fn frame(
    gpu: &mut Gpu,
    size: [u32; 2],
    scale: f32,
    texture: TextureId,
    radius: f32,
    paint: impl Fn(&mut Mesh, Rect),
) -> crate::gpu::Result<Vec<u8>> {
    let ctx = egui::Context::default();
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(size[0] as f32, size[1] as f32) / scale);
    let mut input = egui::RawInput {
        screen_rect: Some(screen),
        ..Default::default()
    };
    input
        .viewports
        .get_mut(&egui::ViewportId::ROOT)
        .unwrap()
        .native_pixels_per_point = Some(scale);
    let output = ctx.run(input, |ctx| {
        let p = ctx.layer_painter(egui::LayerId::background());
        let area = screen.shrink(4.);
        let mut source = Mesh::default();
        source.add_colored_rect(screen, Color32::RED);
        paint(&mut source, area);
        p.add(source);
        Preview {
            config: Config {
                radius,
                ..Default::default()
            },
            texture,
            dark: false,
            blend: 0,
        }
        .begin(&p, area);
        if texture == FOREGROUND {
            let mut coverage = Mesh::default();
            coverage.add_colored_rect(area, Color32::WHITE);
            p.add(coverage);
        }
        let uv = egui::emath::RectTransform::from_to(
            screen,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
        )
        .transform_rect(area);
        p.image(texture, area, uv, Color32::WHITE);
    });
    gpu.readback(size, &ctx, output)
}

#[cfg(feature = "demo")]
#[test]
fn clipped_mask_keeps_faint_texels_and_fractional_resolve_neighbours() {
    let mut mask = egui::ColorImage::filled([41, 31], Color32::TRANSPARENT);
    mask[(4, 7)] = Color32::from_white_alpha(1);
    mask[(37, 26)] = Color32::WHITE;
    assert_eq!(
        crate::effects::foreground_mask_clip(&mask),
        Rect::from_min_max(pos2(3., 6.), pos2(39., 28.))
    );
    let step = Step {
        scale: 3.5,
        offset: 0.25,
        size: [40, 30],
        bounds: [0.5 / 40., 0.5 / 30., 39.5 / 40., 29.5 / 30.],
    };
    let ink = Rect::from_min_max(pos2(23.7, 36.2), pos2(52.8, 64.4));
    // Screen bounds [23,36]..[53,65] map to texels [4,6]..[13,15)
    // before including both bilinear neighbours.
    assert_eq!(mask_crop(&step, [8., 13.], ink), [3, 5, 11, 11]);
    assert_eq!(mask_crop(&step, [-300., 200.], ink), [39, 0, 1, 1]);
}

#[cfg(feature = "demo")]
#[test]
#[ignore = "requires a wgpu adapter"]
fn masked_gaussian_scissors_match_full_replay_and_reduce_work() -> crate::gpu::Result<()> {
    use super::super::{target_texture, work::Counts};
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    gpu.blur = Some(Blur::new(&gpu.device));
    let size = [351, 257];
    let target = target_texture(
        &gpu.device,
        "Mask pixel counts",
        size,
        wgpu::TextureFormat::Rgba8Unorm,
    );
    let ctx = egui::Context::default();
    let mut pixels = egui::ColorImage::filled([143, 85], Color32::TRANSPARENT);
    for y in 11..71 {
        for x in 14..128 {
            let alpha = ((x * 71 + y * 17) % 255 + 1) as u8;
            pixels[(x, y)] = Color32::from_white_alpha(alpha);
        }
    }
    let clip = crate::effects::foreground_mask_clip(&pixels);
    let mask = ctx.load_texture("Mask with padding", pixels, egui::TextureOptions::LINEAR);
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(351., 257.));
    let uv = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
    let mut draw = |full, origin: Pos2, zoom: f32, radius| -> crate::gpu::Result<(Vec<u8>, u64)> {
        let frame = || {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    let p = ctx.layer_painter(egui::LayerId::background());
                    let mut stripes = Mesh::default();
                    for y in 0..257 {
                        let t = (y * 73) as u8;
                        stripes.add_colored_rect(
                            Rect::from_min_size(pos2(0., y as f32), vec2(351., 1.)),
                            Color32::from_rgb(t, !t, t.rotate_left(3)),
                        );
                    }
                    p.add(stripes);
                    Preview {
                        config: Config {
                            radius,
                            noise: 0.04,
                            ..Default::default()
                        },
                        texture: FOREGROUND,
                        dark: true,
                        blend: 10,
                    }
                    .begin(&p, screen);
                    let bounds = Rect::from_min_size(origin, mask.size_vec2() * zoom);
                    let scissor = if full {
                        screen
                    } else {
                        Rect::from_min_max(
                            origin + clip.min.to_vec2() * zoom,
                            origin + clip.max.to_vec2() * zoom,
                        )
                    };
                    p.with_clip_rect(scissor)
                        .image(mask.id(), bounds, uv, Color32::WHITE);
                    p.image(FOREGROUND, screen, uv, Color32::WHITE);
                },
            )
        };
        gpu.blur.as_mut().unwrap().full_region = full;
        let mut counts = Counts::default();
        gpu.paint_with(&target, size, &ctx, frame(), &mut counts);
        let image = gpu.readback(size, &ctx, frame())?;
        let (_, work) = counts
            .fields()
            .into_iter()
            .find(|(key, _)| *key == "fixed_pixels")
            .unwrap();
        Ok((image, work))
    };
    for (origin, zoom, radius) in [
        (pos2(89., 73.), 1., 100.),
        (pos2(-22.25, 4.5), 0.875, 40.),
        (pos2(215.2, 184.75), 1.25, 32.),
    ] {
        let (reference, before) = draw(true, origin, zoom, radius)?;
        let (cropped, after) = draw(false, origin, zoom, radius)?;
        assert!(reference == cropped, "origin={origin:?} zoom={zoom}");
        assert!(after < before);
    }
    Ok(())
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn variance_threshold_preserves_single_pixels() -> crate::gpu::Result<()> {
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    let impulse = |mesh: &mut Mesh, area| {
        mesh.add_colored_rect(area, Color32::BLACK);
        mesh.add_colored_rect(
            Rect::from_min_size(pos2(48., 40.), vec2(1., 1.)),
            Color32::WHITE,
        );
    };
    for texture in [FOREGROUND, TEXTURE] {
        let sharp = frame(&mut gpu, [96, 80], 1., texture, 1., impulse)?;
        let softened = frame(&mut gpu, [96, 80], 1., texture, 1.25, impulse)?;
        let center = (40 * 96 + 48) * 4;
        assert_eq!(sharp[center], 255);
        assert_eq!(sharp[center - 4], 0);
        assert!(softened[center] < 200 && softened[center - 4] > 0);
    }
    Ok(())
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn wide_foreground_rejects_five_pixel_aliases_without_bleeding() -> crate::gpu::Result<()> {
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    // sigma=90, 3*sigma/54=5. A sparse full-size kernel would reproduce
    // every white stripe. The correct interior has 1/5 white coverage.
    let pixels = frame(&mut gpu, [769, 127], 2., FOREGROUND, 100., |mesh, area| {
        mesh.add_colored_rect(area, Color32::BLACK);
        for x in (8..761).step_by(5) {
            mesh.add_colored_rect(
                Rect::from_min_size(pos2(x as f32 / 2., area.top()), vec2(0.5, area.height())),
                Color32::WHITE,
            );
        }
    })?;
    for y in [8, 63, 118] {
        for x in 240..529 {
            let i = (769 * y + x) * 4;
            let rgb = &pixels[i..i + 3];
            assert!(rgb.iter().all(|c| c.abs_diff(51) <= 2), "{x},{y}: {rgb:?}");
        }
    }
    assert_eq!(&pixels[..4], &Color32::RED.to_array());
    Ok(())
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn partial_trailing_texels_do_not_tint_fixed_or_progressive_blur() -> crate::gpu::Result<()> {
    use super::super::PROGRESSIVE;
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    // 123 x 67 after the 4px frame. Only the incomplete 2x cells touch
    // red. The progressive ramp is at full strength along the bottom.
    for (texture, radius) in [
        (FOREGROUND, 11.),
        (FOREGROUND, 22.),
        (PROGRESSIVE, 12.),
        (PROGRESSIVE, 30.),
    ] {
        let pixels = frame(&mut gpu, [131, 75], 1., texture, radius, |mesh, area| {
            let blue = Rect::from_min_max(area.min, area.max - vec2(1., 1.));
            mesh.add_colored_rect(blue, Color32::BLUE);
        })?;
        for (x, y) in [(126, 55), (65, 70), (126, 70)] {
            let i = 4 * (y * 131 + x);
            let rgba = &pixels[i..i + 4];
            assert!(
                rgba[0] <= 1 && rgba[2] >= 254 && rgba[3] == 255,
                "{texture:?} radius={radius} ({x}, {y}) {rgba:?}"
            );
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn static_uniforms_still_render_fresh_scenes_and_release_old_levels() -> crate::gpu::Result<()> {
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    for texture in [FOREGROUND, TEXTURE, FOREGROUND] {
        for value in [37, 128] {
            let pixels = frame(&mut gpu, [101, 79], 1., texture, 40., |mesh, area| {
                mesh.add_colored_rect(area, Color32::from_gray(value));
            })?;
            assert!(pixels[4 * (40 * 101 + 50)].abs_diff(value) <= 1);
            let targets = gpu.blur.as_ref().unwrap().targets.as_ref().unwrap();
            assert_eq!(targets.scratch.is_some(), texture == TEXTURE);
            match &targets.layers[0].passes {
                LayerFilters::Screen(p) => assert!(p.iter().all(|s| s.uploads == 1)),
                LayerFilters::Foreground(f) => assert!(f.passes.iter().all(|s| s.uploads == 1)),
                LayerFilters::Progressive(_) => unreachable!(),
            }
        }
    }
    Ok(())
}
