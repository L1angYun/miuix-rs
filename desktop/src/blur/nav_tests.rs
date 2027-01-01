// SPDX-License-Identifier: GPL-3.0-only

use super::super::{
    Config, FOREGROUND, LayerFilters, NAV, Preview, RADIUS_TO_SIGMA, TEXTURE, navigation_region,
};
use super::*;
use crate::gpu::Gpu;
use egui::{Color32, Mesh, Pos2, Rect, pos2, vec2};

fn capture(screen: [u32; 2], bounds: Rect, density: f32) -> ([f32; 2], Plan) {
    let pixels = screen.map(|n| n as f32);
    let mut p = Params::default();
    p[2] = 25. * RADIUS_TO_SIGMA * density;
    for i in 0..2 {
        p[4 + i] = bounds.min[i] / pixels[i];
        p[6 + i] = bounds.max[i] / pixels[i];
    }
    navigation_bounds(&mut p, pixels);
    let (origin, size) = recording_bounds(&p, pixels);
    (origin, Plan::new(p[2], size))
}

#[test]
fn floating_bar_filters_only_the_padded_crop_at_the_compensated_level() {
    let bounds = Rect::from_min_max(pos2(100., 795.), pos2(491., 879.));
    let (origin, plan) = capture([613, 911], bounds, 1.75);
    // sigma = 19.6875 -> 8x. Nine level texels of halo, limited to 32
    // source pixels below the bar. Round each level from the original crop.
    assert_eq!(origin, [28., 723.]);
    assert_eq!(plan.size, [535., 188.]);
    assert_eq!(
        plan.images().collect::<Vec<_>>(),
        [[268, 94], [67, 24], [67, 24], [67, 24]]
    );
    assert_eq!(plan.steps[1].scale, 8.);
    assert_eq!(plan.weights[15], 4.);
    assert!((plan.weights[14] - 0.164_458).abs() < 1e-6);
    assert!((plan.weights[0] - 1.436_946).abs() < 1e-6);
    let top = Rect::from_min_max(Pos2::ZERO, pos2(613., 97.));
    let (origin, top) = capture([613, 911], top, 1.75);
    assert_eq!(origin, [0., 0.]);
    assert_eq!(top.size, [613., 169.]);
}

#[test]
fn fractional_halo_and_translated_bar_keep_their_recording_phase() {
    let bounds = Rect::from_min_max(pos2(83., -11.), pos2(331., 57.));
    let (origin, plan) = capture([457, 731], bounds, 1.25);
    let scale = 2.0_f32.powf(2.5);
    assert!((origin[0] - (83. - 9. * scale)).abs() < 1e-4);
    assert_eq!(origin[1], -11.);
    assert!((plan.size[0] - (248. + 18. * scale)).abs() < 1e-4);
    assert!((plan.size[1] - (68. + 9. * scale)).abs() < 1e-4);
    // Truncating the halo first makes 118 / 5.657 fit into only 21 rows.
    assert_eq!(plan.steps.last().unwrap().size, [62, 22]);
    assert!((plan.steps.last().unwrap().scale - scale).abs() < 1e-6);
}

#[test]
fn feathered_contours_use_the_same_screen_texels_as_image_quads() {
    let size = [257, 129];
    let pixels = vec2(257., 129.);
    let rect = Rect::from_min_max(pos2(12., 31.), pos2(235., 94.));
    let mut path = egui::epaint::tessellator::Path::default();
    path.add_line_loop(&[
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
    ]);
    let mut contour = Mesh::with_texture(NAV);
    let screen_uv = |p: Pos2| (p.to_vec2() / pixels).to_pos2();
    path.fill_with_uv(1., Color32::WHITE, NAV, screen_uv, &mut contour);
    let mut image = Mesh::with_texture(NAV);
    let uv = Rect::from_min_max(screen_uv(rect.min), screen_uv(rect.max));
    image.add_rect_with_uv(rect, uv, Color32::WHITE);
    assert_eq!(navigation_region(&contour, size), uv);
    assert_eq!(navigation_region(&image, size), uv);
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn unmasked_navigation_matches_an_opaque_foreground_over_a_sharp_edge() -> crate::gpu::Result<()> {
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    let ctx = egui::Context::default();
    let size = [257, 129];
    let density = 1.75;
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(257., 129.) / density);
    let unit = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
    let mut draw = |texture| {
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
            let p = ctx.layer_painter(egui::LayerId::background());
            let mut scene = Mesh::default();
            scene.add_colored_rect(screen, Color32::WHITE);
            scene.add_colored_rect(
                Rect::from_min_max(Pos2::ZERO, pos2(128. / density, screen.bottom())),
                Color32::BLACK,
            );
            p.add(scene);
            if texture == FOREGROUND {
                Preview {
                    config: Config {
                        radius: 25.,
                        ..Default::default()
                    },
                    texture,
                    dark: false,
                    blend: 0,
                }
                .begin(&p, screen);
                let mut mask = Mesh::default();
                mask.add_colored_rect(screen, Color32::WHITE);
                p.add(mask);
            }
            p.image(texture, screen, unit, Color32::WHITE);
        });
        gpu.readback(size, &ctx, out)
    };
    let masked = draw(FOREGROUND)?;
    let plain = draw(NAV)?;
    assert!(masked == plain);
    let sample = |x: usize| plain[4 * (64 * 257 + x)];
    assert!(sample(108) > 0 && sample(108) < sample(128));
    assert!(sample(148) < 255 && sample(148) > sample(128));
    Ok(())
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn ordinary_bars_recapture_their_own_prefix_and_release_screen_scratch() -> crate::gpu::Result<()> {
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    let ctx = egui::Context::default();
    let size = [193, 239];
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(193., 239.));
    let unit = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
    let uv = egui::emath::RectTransform::from_to(screen, unit);
    for texture in [TEXTURE, NAV, TEXTURE, NAV] {
        for (a, b) in [
            (Color32::RED, Color32::GREEN),
            (Color32::GREEN, Color32::RED),
        ] {
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    let p = ctx.layer_painter(egui::LayerId::background());
                    let upper = Rect::from_min_max(screen.min, pos2(193., 50.));
                    let lower = Rect::from_min_max(pos2(0., 189.), screen.max);
                    p.rect_filled(screen, 0., a);
                    p.image(texture, upper, uv.transform_rect(upper), Color32::WHITE);
                    p.rect_filled(Rect::from_min_max(pos2(0., 120.), screen.max), 0., b);
                    p.image(texture, lower, uv.transform_rect(lower), Color32::WHITE);
                },
            );
            let pixels = gpu.readback(size, &ctx, out)?;
            for (y, color) in [(24, a), (215, b)] {
                let i = 4 * (y * 193 + 96);
                assert_eq!(&pixels[i..i + 4], &color.to_array());
            }
            let targets = gpu.blur.as_ref().unwrap().targets.as_ref().unwrap();
            assert_eq!(targets.layers.len(), 2);
            assert_eq!(targets.scratch.is_some(), texture == TEXTURE);
            for layer in &targets.layers {
                assert!(layer.mask.is_none());
                if texture == NAV {
                    let LayerFilters::Foreground(filter) = &layer.passes else {
                        panic!("navigation should use the reduced fixed Gaussian");
                    };
                    assert!(filter.passes.iter().all(|p| p.uploads == 1));
                    assert!(
                        filter
                            .images
                            .iter()
                            .all(|(_, [w, h])| *w < size[0] && *h < size[1])
                    );
                } else {
                    assert!(matches!(layer.passes, LayerFilters::Screen(_)));
                }
            }
        }
    }
    Ok(())
}

#[test]
fn skiko_preserves_the_padded_recording_and_limits_the_final_output() {
    // Exposed via the runtime shader cache in Compose Desktop. The largest
    // permitted halo is exactly 9 * 2^2.75, the other edges hit the screen.
    let screen = [720., 1563.];
    let mut p = Params::default();
    p[2] = 20. * RADIUS_TO_SIGMA * 1.75;
    p[3] = 5.;
    p[4..8].copy_from_slice(&[42. / 720., 1431. / 1563., 678. / 720., 1526. / 1563.]);
    navigation_bounds(&mut p, screen);
    let (origin, size) = recording_bounds(&p, screen);
    let plan = Plan::new(p[2], size);
    let last = plan.steps.last().unwrap();
    assert_eq!(last.size, [108, 29]);
    let (crop, bounds) = glass_crop(last, &p, screen, origin);
    assert_eq!(crop, [6, 9, 95, 15]);
    assert_eq!(plan.weights[15], 4.);
    let horizontal = horizontal_scissor(crop, last.size, plan.weights[15] as u32);
    assert_eq!(horizontal, [5, 1, 97, 28]);
    assert_eq!(bounds, [6.5 / 108., 9.5 / 29., 100.5 / 108., 23.5 / 29.]);
}

#[test]
fn last_row_only_crop_keeps_the_first_inward_sample_after_clamping() {
    // A 3px consumer with a 72px halo at 8x covers only the partial tenth
    // row. Its fourth Gaussian pair can still read the very first row.
    let area = horizontal_scissor([0, 9, 50, 1], [50, 10], 4);
    assert_eq!(area, [0, 0, 50, 10]);
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn cropped_horizontal_pass_matches_full_recording_at_both_edges() -> crate::gpu::Result<()> {
    use super::super::{DOCKED_NAV, FLOATING_NAV, GLASS_NAV};
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    let ctx = egui::Context::default();
    gpu.blur = Some(super::super::Blur::new(&gpu.device));
    for density in [1., 1.25, 1.75, 2.] {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(397., 273.) / density);
        let uv = egui::emath::RectTransform::from_to(
            screen,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
        );
        let mut draw = |full, texture, x, y| {
            let mut input = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&input.viewport_id)
                .unwrap()
                .native_pixels_per_point = Some(density);
            let frame = ctx.run(input, |ctx| {
                let p = ctx.layer_painter(egui::LayerId::background());
                let mut stripes = Mesh::default();
                for i in 0..397 {
                    let value = (i * 79) as u8;
                    stripes.add_colored_rect(
                        Rect::from_min_size(
                            pos2(i as f32 / density, 0.),
                            vec2(1. / density, screen.height()),
                        ),
                        Color32::from_rgb(value, !value, value.rotate_left(3)),
                    );
                }
                p.add(stripes);
                let bar = Rect::from_min_size(pos2(x, y) / density, vec2(205., 63.) / density);
                p.rect_filled(bar.expand(7. / density), 0., Color32::from_white_alpha(101));
                p.image(texture, bar, uv.transform_rect(bar), Color32::WHITE);
            });
            gpu.blur.as_mut().unwrap().full_region = full;
            gpu.readback([397, 273], &ctx, frame)
        };
        for (texture, x, y) in [
            (GLASS_NAV, 96., 105.),
            (FLOATING_NAV, 0., 0.),
            (DOCKED_NAV, 192., 210.),
            (GLASS_NAV, 96., 105.),
        ] {
            let reference = draw(true, texture, x, y)?;
            let cropped = draw(false, texture, x, y)?;
            assert!(
                reference == cropped,
                "{texture:?} density={density} x={x} y={y}"
            );
        }
    }
    Ok(())
}

#[test]
fn translated_navigation_can_reach_outside_the_frame_without_losing_phase() {
    let moved = Rect::from_min_max(pos2(-3., 780.), pos2(610., 860.));
    let (origin, plan) = capture([613, 911], moved, 1.75);
    assert_eq!(origin[0], -3.);
    assert_eq!(plan.size[0], 616.);
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn glass_reads_nearby_color_but_never_stale_or_distant_pixels() -> crate::gpu::Result<()> {
    use super::super::GLASS_NAV;
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    let ctx = egui::Context::default();
    let size = [319, 263];
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(319., 263.));
    let uv =
        egui::emath::RectTransform::from_to(screen, Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)));
    let bar = Rect::from_min_max(pos2(51., 88.), pos2(268., 155.));
    // Change the origin without changing the backing image dimensions, and
    // alternate with ordinary navigation so that slots are really reused.
    for dark in [false, true] {
        ctx.set_visuals(if dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        });
        let mut paint = |id, rect: Rect, outside| -> crate::gpu::Result<_> {
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    let p = ctx.layer_painter(egui::LayerId::background());
                    p.rect_filled(screen, 0., outside);
                    p.rect_filled(rect.expand(8.), 0., Color32::from_gray(128));
                    p.image(id, rect, uv.transform_rect(rect), Color32::WHITE);
                },
            );
            gpu.readback(size, &ctx, out)
        };
        let a = paint(GLASS_NAV, bar, Color32::BLACK)?;
        let other = bar.translate(vec2(4., 3.));
        let ordinary = paint(NAV, other, Color32::WHITE)?;
        let b = paint(GLASS_NAV, bar, Color32::WHITE)?;
        let again = paint(GLASS_NAV, bar, Color32::BLACK)?;
        let edge = (89 * 319 + 160) * 4;
        assert!(a[edge] < b[edge]);
        for y in 88..155 {
            for x in 51..268 {
                let i = (y * 319 + x) * 4;
                assert_eq!(&a[i..i + 4], &again[i..i + 4], "bar at {x},{y}");
                assert_eq!(a[i + 3], 255);
            }
        }
        let center = (120 * 319 + 160) * 4;
        assert_eq!(ordinary[center], 128);
        assert_eq!(a[center..center + 4], b[center..center + 4]);
        assert_ne!(a[center], ordinary[center]);
        let targets = gpu.blur.as_ref().unwrap().targets.as_ref().unwrap();
        assert!(targets.scratch.is_none() && targets.shared.is_none());
    }
    Ok(())
}

#[test]
fn docked_bar_replays_the_partial_bottom_row_from_the_last_complete_convolution() {
    // Compact 720 x 1563 at 1.75x. The bottom edge clips the lower halo.
    let bounds = Rect::from_min_max(pos2(0., 1460.), pos2(720., 1563.));
    let (origin, plan) = capture([720, 1563], bounds, 1.75);
    assert_eq!(origin, [0., 1388.]);
    assert_eq!(plan.size, [720., 175.]);
    let [half, last] = plan.steps.as_slice() else {
        panic!("expected 2x and 8x recordings");
    };
    assert_eq!(half.size, [360, 88]);
    assert_eq!(half.bounds[3], 86.5 / 88.);
    assert_eq!(last.size, [90, 22]);
    assert_eq!(last.bounds[3], 20.5 / 22.);
    let mut p = Params::default();
    p[2] = plan.sigma;
    p[4..8].copy_from_slice(&[0., 1460. / 1563., 1., 1.]);
    let (crop, centers) = glass_crop(last, &p, [720., 1563.], origin);
    assert_eq!(crop, [0, 9, 90, 13]);
    assert_eq!(centers[3], 21.5 / 22.);
}

#[test]
fn ordinary_consumer_keeps_the_four_to_one_sampling_phase() {
    // The remaining screen clips the lower 72px halo to 37px.
    let screen = [720., 1563.];
    let mut p = Params::default();
    p[2] = 25. * RADIUS_TO_SIGMA * 1.75;
    p[3] = 7.;
    p[4..8].copy_from_slice(&[85. / 720., 1435. / 1563., 636. / 720., 1526. / 1563.]);
    navigation_bounds(&mut p, screen);
    let (origin, size) = recording_bounds(&p, screen);
    assert_eq!(origin, [13., 1363.]);
    assert_eq!(size, [695., 200.]);
    let plan = Plan::new(p[2], size);
    let last = plan.steps.last().unwrap();
    assert_eq!(last.size, [87, 25]);
    assert_eq!(last.bounds[3], 24.5 / 25.);
    let (crop, _) = glass_crop(last, &p, screen, origin);
    assert_eq!(crop, [9, 9, 69, 12]);
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn ordinary_bars_fold_tint_without_stretching_default_dither() -> crate::gpu::Result<()> {
    use super::super::{DOCKED_NAV, FLOATING_NAV};
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    let ctx = egui::Context::default();
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(283., 215.));
    let bar = Rect::from_min_max(pos2(42., 57.), pos2(237., 149.));
    let uv =
        egui::emath::RectTransform::from_to(screen, Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)))
            .transform_rect(bar);
    for dark in [false, true] {
        let mut colors = miuix::Colors::fixed(dark);
        colors.surface_container = Color32::from_rgb(36, 65, 251);
        colors.surface = Color32::from_rgb(120, 45, 0);
        colors.apply(&ctx);
        for (id, tint, opacity) in [
            (FLOATING_NAV, colors.surface_container, 0.6_f32),
            (DOCKED_NAV, colors.surface, 0.8_f32),
            (NAV, Color32::WHITE, 0.0_f32),
        ] {
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    let p = ctx.layer_painter(egui::LayerId::background());
                    p.rect_filled(screen, 0., Color32::from_gray(100));
                    p.image(id, bar, uv, Color32::WHITE);
                },
            );
            let image = gpu.readback([283, 215], &ctx, out)?;
            let expected = tint
                .to_array()
                .map(|c| (100. + opacity * (c as f32 - 100.)).round() as u8);
            for y in 92..111 {
                for x in 110..165 {
                    let start = (y * 283 + x) * 4;
                    let rgb = &image[start..start + 3];
                    assert_eq!(image[start + 3], 255);
                    // The downscaled stack omits anti-banding dither.
                    // No variation is expected across a constant backdrop.
                    assert_eq!(rgb, &expected[..3], "{id:?} at {x},{y}");
                }
            }
        }
    }
    Ok(())
}
