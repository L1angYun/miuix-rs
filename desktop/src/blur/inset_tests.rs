// SPDX-License-Identifier: GPL-3.0-only

use super::super::{Config, GLASS_NAV, LayerFilters, Preview, TEXTURE};
use super::*;
use crate::gpu::Gpu;
use egui::{Color32, Context, Mesh, RawInput, Rect, pos2, vec2};

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}

#[test]
fn reduction_requires_a_smaller_contained_physical_region_and_a_half_size_level() {
    let screen = [301, 231];
    let pixels = vec2(301., 231.);
    let density = 1.25;
    let check = |recording: Rect, overlay: Rect, sigma| {
        let page = Rect::from_min_max(recording.min / density, recording.max / density);
        let uv = Rect::from_min_max(
            (overlay.min.to_vec2() / pixels).to_pos2(),
            (overlay.max.to_vec2() / pixels).to_pos2(),
        );
        let mut mesh = Mesh::with_texture(TEXTURE);
        mesh.add_rect_with_uv(overlay, uv, Color32::WHITE);
        inset_region(&mesh, page, screen, density, sigma)
    };
    let page = rect(13., 17., 260., 204.);
    let area = rect(26., 46., 207., 135.);
    // Quarter-octave bucket just below the first 2x recording.
    for sigma in [0., 0.5, 2.5, 4.5] {
        assert!(check(page, area, sigma).is_none());
    }
    assert!(check(page, area, 5.).is_some());
    assert!(check(page, page, 18.).is_none());
    assert!(check(page, page.shrink(0.1), 18.).is_none());
    assert!(check(page, area.translate(vec2(-14., 0.)), 18.).is_none());
    assert!(check(page, Rect::ZERO, 18.).is_none());
    assert!(check(page.expand(32.), area, 18.).is_none());
    assert!(check(page, rect(13., 17., 260., 99.), 18.).is_some());
    let shift = vec2(0., -71.);
    assert!(check(page.translate(shift), area.translate(shift), 18.).is_some());
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn inset_preview_clamps_to_the_recording_and_keeps_full_resolution_noise_phase()
-> crate::gpu::Result<()> {
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    let ctx = Context::default();
    let screen = rect(0., 0., 241., 177.);
    let page = rect(20., 22., 201., 133.);
    let inset = rect(31., 45., 179., 87.);
    let uv =
        egui::emath::RectTransform::from_to(screen, rect(0., 0., 1., 1.)).transform_rect(inset);
    let mut draw = |clip: Rect, blend, noise| {
        let output = ctx.run(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                let p = ctx.layer_painter(egui::LayerId::background());
                let mut scene = Mesh::default();
                scene.add_colored_rect(screen, Color32::RED);
                scene.add_colored_rect(page, Color32::from_gray(80));
                p.add(scene);
                Preview {
                    config: Config {
                        radius: 40.,
                        brightness: 0.25,
                        noise,
                        ..Default::default()
                    },
                    texture: TEXTURE,
                    dark: true,
                    blend,
                }
                .begin(&p, page);
                p.with_clip_rect(clip)
                    .image(TEXTURE, inset, uv, Color32::WHITE);
            },
        );
        gpu.readback([241, 177], &ctx, output)
    };
    let plain = draw(screen, 0, 0.)?;
    let expected = ((0.75 * (80.0_f32 / 255.).powi(2) + 0.25).sqrt() * 255.).round() as u8;
    // Even the very first and last output texels must exclude the red surround.
    for y in [45, 88, 131] {
        for x in [31, 119, 209] {
            let i = 4 * (y * 241 + x);
            assert!(plain[i..i + 3].iter().all(|c| c.abs_diff(expected) <= 1));
        }
    }
    let full = draw(screen, 5, 0.1)?;
    let clipped = draw(rect(83., 65., 100., 44.), 5, 0.1)?;
    for y in 65..109 {
        let start = 4 * (y * 241 + 83);
        assert_eq!(&full[start..start + 400], &clipped[start..start + 400]);
    }
    let row = (84..180).map(|x| full[4 * (83 * 241 + x)]);
    assert!(row.clone().max().unwrap() - row.min().unwrap() > 10);
    let targets = gpu.blur.as_ref().unwrap().targets.as_ref().unwrap();
    assert!(targets.scratch.is_none());
    assert!(targets.layers[0].mask.is_none());
    let LayerFilters::Foreground(f) = &targets.layers[0].passes else {
        panic!("expected the fixed Gaussian");
    };
    assert_eq!(f.output_crop, Some(([1, 3, 28, 14], false)));
    assert_eq!(f.plan.as_ref().unwrap().size, [201., 133.]);
    let n = f.plan.as_ref().unwrap().steps.len();
    // Exactly one color adjustment, blend on the vertical axis, then
    // unmasked upsampling with noise at the original output resolution.
    assert_eq!(&f.passes[0].uploaded.unwrap()[12..15], &[0., 1., 1.]);
    assert_eq!(&f.passes[n - 1].uploaded.unwrap()[12..15], &[0.25, 1., 1.]);
    assert_eq!(&f.passes[n + 1].uploaded.unwrap()[16..18], &[5., 1.]);
    let resolve = f.passes[n + 2].uploaded.unwrap();
    assert_eq!(resolve[3], 6.);
    // 201x133 reduces to 30x20. Relative bounds [11,23]..[190,110]
    // cover texels [1,3]..[28,16], including both ends.
    assert_eq!(
        &resolve[20..24],
        &[1.5 / 30., 3.5 / 20., 28.5 / 30., 16.5 / 20.]
    );
    assert_eq!(&resolve[15..20], &[0.1, 0., 0., 0., 1.]);
    Ok(())
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn inset_upsampling_stops_at_the_first_visible_texel() -> crate::gpu::Result<()> {
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    let ctx = Context::default();
    let screen = rect(0., 0., 241., 320.);
    let inset = rect(25., 130., 191., 60.);
    let uv =
        egui::emath::RectTransform::from_to(screen, rect(0., 0., 1., 1.)).transform_rect(inset);
    let output = ctx.run(
        RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ctx| {
            let p = ctx.layer_painter(egui::LayerId::background());
            let mut scene = Mesh::default();
            scene.add_colored_rect(screen, Color32::BLACK);
            scene.add_colored_rect(rect(0., 130., 241., 190.), Color32::WHITE);
            p.add(scene);
            Preview {
                config: Config {
                    radius: 70.,
                    ..Default::default()
                },
                texture: TEXTURE,
                dark: false,
                blend: 0,
            }
            .begin(&p, screen);
            p.image(TEXTURE, inset, uv, Color32::WHITE);
        },
    );
    let pixels = gpu.readback([241, 320], &ctx, output)?;
    let red = |y: usize| pixels[4 * (241 * y + 120)];
    // The 9-texel top halo leaves the first visible center at
    // 130 + 0.5 * 2^3.75. Only the Gaussian sees the black surround.
    let first = red(130);
    assert!(first > 0 && first < red(146));
    for y in 131..=136 {
        assert_eq!(red(y), first, "y={y}");
    }
    Ok(())
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn inset_scissors_reduce_filter_work_without_changing_pixels() -> crate::gpu::Result<()> {
    use super::super::{target_texture, work::Counts};

    let mut gpu = pollster::block_on(Gpu::new(None))?;
    gpu.blur = Some(Blur::new(&gpu.device));
    let size = [661, 321];
    let target = target_texture(
        &gpu.device,
        "Inset filter counts",
        size,
        wgpu::TextureFormat::Rgba8Unorm,
    );
    let ctx = Context::default();
    let screen = rect(0., 0., 661., 321.);
    let page = rect(12., 20., 636., 280.);
    let uv = egui::emath::RectTransform::from_to(screen, rect(0., 0., 1., 1.));
    let mut draw = |full, inset: Rect, radius| -> crate::gpu::Result<(Vec<u8>, u64)> {
        let frame = || {
            ctx.run(
                RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    let p = ctx.layer_painter(egui::LayerId::background());
                    let mut stripes = Mesh::default();
                    for i in 0..280 {
                        let v = (i * 73) as u8;
                        stripes.add_colored_rect(
                            rect(page.left(), page.top() + i as f32, page.width(), 1.),
                            Color32::from_rgb(v, !v, v.rotate_left(3)),
                        );
                    }
                    stripes.add_colored_rect(inset.shrink(8.), Color32::from_white_alpha(129));
                    p.add(stripes);
                    Preview {
                        config: Config {
                            radius,
                            noise: 0.04,
                            ..Default::default()
                        },
                        texture: TEXTURE,
                        dark: true,
                        blend: 5,
                    }
                    .begin(&p, page);
                    p.image(TEXTURE, inset, uv.transform_rect(inset), Color32::WHITE);
                },
            )
        };
        gpu.blur.as_mut().unwrap().full_region = full;
        let mut counts = Counts::default();
        gpu.paint_with(&target, size, &ctx, frame(), &mut counts);
        let pixels = gpu.readback(size, &ctx, frame())?;
        let (_, work) = counts
            .fields()
            .into_iter()
            .find(|(key, _)| *key == "fixed_pixels")
            .unwrap();
        Ok((pixels, work))
    };
    for (inset, radius) in [
        (rect(76., 90., 509., 140.), 40.),
        (rect(12., 20., 509., 140.), 20.),
        (rect(139., 160., 509., 140.), 100.),
    ] {
        let (expected, before) = draw(true, inset, radius)?;
        let (actual, after) = draw(false, inset, radius)?;
        assert!(expected == actual, "radius={radius}");
        assert!(
            after < before,
            "radius={radius} before={before} after={after}"
        );
        if radius == 40. {
            // The fractional 2^2.75 level is 94x39 with four paired taps.
            // The vertical pass uses 76x21. The horizontal pass retains a
            // one-texel X guard and eight neighbours above and below.
            assert_eq!(before - after, 2 * 94 * 39 - 78 * 37 - 76 * 21);
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn inset_slot_releases_scratch_and_never_inherits_glass_scissors() -> crate::gpu::Result<()> {
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    let ctx = Context::default();
    let screen = rect(0., 0., 241., 177.);
    let page = screen.shrink(8.);
    let inset = page.shrink(24.);
    let uv =
        egui::emath::RectTransform::from_to(screen, rect(0., 0., 1., 1.)).transform_rect(inset);
    let mut id = None;
    for (texture, recording, radius, reduced) in [
        (TEXTURE, None, 40., false),
        (GLASS_NAV, None, 40., true),
        (TEXTURE, Some(page), 40., true),
        (TEXTURE, Some(inset), 40., false),
        (TEXTURE, Some(page), 40., true),
        (TEXTURE, Some(page), 1., false),
        (TEXTURE, Some(page), 40., true),
        (GLASS_NAV, None, 40., true),
    ] {
        let output = ctx.run(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                let p = ctx.layer_painter(egui::LayerId::background());
                if let Some(recording) = recording {
                    Preview {
                        config: Config {
                            radius,
                            ..Default::default()
                        },
                        texture,
                        dark: false,
                        blend: 0,
                    }
                    .begin(&p, recording);
                }
                p.image(texture, inset, uv, Color32::WHITE);
            },
        );
        let _ = gpu.readback([241, 177], &ctx, output)?;
        let targets = gpu.blur.as_ref().unwrap().targets.as_ref().unwrap();
        assert_eq!(targets.layers.len(), 1);
        assert_eq!(targets.scratch.is_none(), reduced);
        let layer = &targets.layers[0];
        assert_eq!(*id.get_or_insert(layer.id), layer.id);
        assert!(layer.mask.is_none());
        match &layer.passes {
            LayerFilters::Foreground(f) => {
                assert!(reduced);
                let (crop, full) = f.output_crop.unwrap();
                assert!(!full);
                // Relative bounds [24,24]..[201,137] at 2^2.75.
                assert_eq!(crop == [3, 3, 27, 18], texture == TEXTURE);
                let image_pixels: u32 = f.images.iter().map(|(_, [w, h])| w * h).sum();
                assert!(image_pixels < 241 * 177);
            }
            LayerFilters::Screen(_) => assert!(!reduced),
            LayerFilters::Progressive(_) => unreachable!(),
        }
    }
    Ok(())
}
