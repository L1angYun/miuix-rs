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
    let plan = Plan::new(78.75, [679, 491]);
    assert_eq!(
        plan.images().collect::<Vec<_>>(),
        [[340, 246], [85, 61], [42, 31], [42, 31], [42, 31]]
    );
    assert_eq!(
        plan.steps
            .iter()
            .map(|s| (s.scale, s.offset))
            .collect::<Vec<_>>(),
        [(2., 0.), (8., 1.), (16., 0.25)]
    );
    let fractional = Plan::new(15.75, [679, 491]);
    assert_eq!(fractional.steps[1].scale, 4.);
    assert_eq!(fractional.steps[1].offset, 0.25);
    assert_eq!(fractional.steps[2].offset, 0.25);
    assert_eq!(fractional.steps[2].size, [101, 73]);
    assert_eq!(Plan::new(0.5, [30, 30]).images().count(), 0);
    assert!(Plan::new(90., [1, 1]).images().all(|size| size == [1, 1]));
}

#[test]
fn capture_halo_is_limited_to_the_recorded_backdrop() {
    let mut params = Params::default();
    params[2] = 78.75;
    params[4..8].copy_from_slice(&[0.25, 0.25, 0.75, 0.75]);
    params[20..24].copy_from_slice(&[16.5 / 256., 12.5 / 256., 247.5 / 256., 231.5 / 256.]);
    assert_eq!(
        recording_bounds(&params, [256.; 2]),
        ([16., 12.], [232, 220])
    );
    let mut scrolled = params;
    for index in [5, 7, 21, 23] {
        scrolled[index] -= 32. / 256.;
    }
    assert_eq!(
        recording_bounds(&scrolled, [256.; 2]),
        ([16., -20.], [232, 220])
    );
    params[2] = 1.;
    assert_eq!(
        recording_bounds(&params, [256.; 2]),
        ([55., 55.], [146, 146])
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
