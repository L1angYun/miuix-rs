// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::events::Input;
use crate::gpu::Gpu;
use egui::{Color32, Mesh, Pos2, pos2, vec2};

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}

#[test]
fn scratch_keeps_clamped_texels_and_their_bilinear_neighbors() {
    let layer = rect(32., 48., 192., 160.);
    let uv = |r: Rect| Rect::from_min_max(r.min / 256., r.max / 256.);
    let mut pass = LayerPass {
        index: 0,
        padding: 95,
        recorded: None,
        ink: None,
    };
    let crop = |pass: &LayerPass| pass.horizontal_scissor(uv(layer), [256, 256]);
    assert_eq!(crop(&pass), [31, 0, 194, 256]);
    pass.recorded = Some(uv(layer.shrink(0.5)));
    assert_eq!(crop(&pass), [31, 47, 194, 162]);
    pass.ink = Some(rect(60., 100., 120., 50.));
    assert_eq!(crop(&pass), [59, 47, 122, 162]);
    // A mask entirely to the right of the recorded image still reads its
    // last column, as does a single-texel recording.
    pass.recorded = Some(uv(rect(41.5, 75.5, 0., 0.)));
    assert_eq!(crop(&pass), [40, 74, 3, 3]);
}

fn strips(screen: Rect, shift: f32) -> Mesh {
    let mut mesh = Mesh::with_texture(BACKDROP);
    for (y, dy) in [(0., shift), (screen.height() - 32., 0.)] {
        let dest = rect(0., y, screen.width(), 32.);
        let source = dest.translate(vec2(0., dy));
        let uv = Rect::from_min_max(
            (source.min.to_vec2() / screen.size()).to_pos2(),
            (source.max.to_vec2() / screen.size()).to_pos2(),
        );
        mesh.add_rect_with_uv(dest, uv, Color32::WHITE);
    }
    mesh
}

#[test]
fn shared_scene_includes_the_full_gaussian_and_both_texels_at_odd_edges() {
    let size = [720_u32, 1563];
    let density = 1.75;
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(720., 1563.) / density);
    let body = Rect::from_min_max(pos2(42., 1431.) / density, pos2(678., 1526.) / density);
    let uv = egui::emath::RectTransform::from_to(screen, rect(0., 0., 1., 1.));
    let mut mesh = Mesh::with_texture(BACKDROP);
    mesh.add_rect_with_uv(body, uv.transform_rect(body), Color32::WHITE);
    let mut jobs = [ClippedPrimitive {
        clip_rect: screen,
        primitive: Primitive::Mesh(mesh),
    }];
    let mut bands = GlassBands::default();
    let id = TextureId::User(71);
    let reduced = size.map(|v| v.div_ceil(2));
    bands.prepare(&mut jobs, id, reduced, density * 0.5, false);
    let thin = GlassMaterial::Thin(false);
    let radius = (3. * SharedGlass::params(size, density, thin, 0)[2]).ceil() as u32;
    let clip = bands.scene_clip(size, density, radius).unwrap();
    let min = (clip.min.to_vec2() * density).round();
    let max = (clip.max.to_vec2() * density).round();
    assert_eq!(min, vec2(0., 1377.));
    assert_eq!(max, vec2(720., 1563.));
    for [x, y, w, h] in bands.scissors(radius) {
        let first = [x.saturating_sub(radius), y];
        let end = [x + w + radius, y + h];
        for i in 0..2 {
            assert!(min[i] <= (2 * first[i]) as f32);
            assert!(max[i] >= (2 * end[i]).min(size[i]) as f32);
        }
    }
    assert!(bands.scene_clip(size, density, size[1]).is_none());

    // UVs still form a valid tile, but the clip now excludes the whole bar.
    let Primitive::Mesh(mesh) = &mut jobs[0].primitive else {
        unreachable!()
    };
    mesh.texture_id = BACKDROP;
    jobs[0].clip_rect = rect(0., 0., 10., 10.);
    bands.prepare(&mut jobs, id, reduced, density * 0.5, false);
    assert!(bands.active().is_none());
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn final_shared_capture_matches_full_replay_with_a_halo_only_extension() -> crate::gpu::Result<()> {
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    let ctx = egui::Context::default();
    ctx.set_visuals(egui::Visuals::light());
    let size = [357, 521];
    let density = 1.75;
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(357., 521.) / density);
    let uv = egui::emath::RectTransform::from_to(screen, rect(0., 0., 1., 1.));
    let mut draw = |full, extend, halo| -> crate::gpu::Result<Vec<u8>> {
        gpu.blur
            .get_or_insert_with(|| Blur::new(&gpu.device))
            .full_region = full;
        let frame = ctx.run(Input::default().take(size, density, 0.), |ctx| {
            let p = ctx.layer_painter(egui::LayerId::background());
            p.rect_filled(screen, 0., Color32::BLACK);
            if extend {
                let header = rect(0., 0., screen.width(), 25.);
                p.image(NAV, header, uv.transform_rect(header), Color32::WHITE);
            }
            let bar = rect(54., 198., 92., 30.);
            if halo {
                p.rect_filled(rect(30., 198., 23., 30.), 0., Color32::RED);
            }
            p.image(BACKDROP, bar, uv.transform_rect(bar), Color32::WHITE);
        });
        let pixels = gpu.readback(size, &ctx, frame)?;
        let blur = gpu.blur.as_ref().unwrap();
        let mut capture = Capture {
            index: 0,
            isolated_from: None,
            direct: None,
            layer: None,
        };
        let clip = blur.scene_clip(&capture).unwrap();
        assert!(clip.width() < screen.width() && clip.height() < screen.height());
        capture.direct = Some(blur.targets.as_ref().unwrap().scene.clone());
        assert!(blur.scene_clip(&capture).is_none());
        Ok(pixels)
    };
    for extend in [false, true] {
        let plain = draw(false, extend, false)?;
        assert!(plain == draw(true, extend, false)?);
        let halo = draw(false, extend, true)?;
        assert!(halo == draw(true, extend, true)?);
        let red = 4 * (373 * 357 + 98);
        assert!(halo[red] > plain[red]);
    }
    Ok(())
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn retained_progressive_and_shared_captures_match_fresh_targets_after_resize()
-> crate::gpu::Result<()> {
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    let ctx = egui::Context::default();
    gpu.blur = Some(Blur::new(&gpu.device));
    let mut previous = None;
    // Fixed extent with new content, a DPI-only tier change, an odd resize,
    // and a return to the original extent. The last consumer reads both layers.
    for (size, density, seed) in [
        ([257, 193], 1.75, 17_u8),
        ([257, 193], 1.75, 97),
        ([257, 193], 1., 219),
        ([259, 191], 1.25, 7),
        ([257, 193], 1.75, 17),
    ] {
        let [w, h] = size;
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(w as f32, h as f32) / density);
        let uv = egui::emath::RectTransform::from_to(screen, rect(0., 0., 1., 1.));
        let draw = |gpu: &mut Gpu, fresh| -> crate::gpu::Result<_> {
            let blur = gpu.blur.as_mut().unwrap();
            if fresh {
                blur.release(&mut gpu.renderer);
            }
            blur.full_region = fresh;
            let output = ctx.run(Input::default().take(size, density, 0.), |ctx| {
                let p = ctx.layer_painter(egui::LayerId::background());
                let mut stripes = Mesh::default();
                for x in 0..w {
                    let c = (x as u8).wrapping_mul(73).wrapping_add(seed);
                    stripes.add_colored_rect(
                        rect(x as f32 / density, 0., 1. / density, screen.height()),
                        Color32::from_rgb(c, !c, c.rotate_left(3)),
                    );
                }
                p.add(stripes);
                for inset in [6., 14.] {
                    let band = screen.shrink(inset);
                    p.rect_filled(band.shrink(10.), 0., Color32::from_white_alpha(seed));
                    p.image(PROGRESSIVE, band, uv.transform_rect(band), Color32::WHITE);
                }
                let glass = Rect::from_center_size(screen.center(), vec2(38., 18.));
                p.image(BACKDROP, glass, uv.transform_rect(glass), Color32::WHITE);
            });
            let pixels = gpu.readback(size, &ctx, output)?;
            let t = gpu.blur.as_ref().unwrap().targets.as_ref().unwrap();
            assert_eq!((t.size, t.density), (size, density));
            assert_eq!(t.layers.len(), 2);
            assert_ne!(t.layers[0].output, t.layers[1].output);
            for layer in &t.layers {
                assert!(matches!(layer.passes, LayerFilters::Progressive(_)));
            }
            Ok((pixels, t.shared.as_ref().unwrap().id))
        };
        let (actual, id) = draw(&mut gpu, false)?;
        if let Some((extent, old_id)) = previous {
            assert_eq!(old_id == id, extent == size);
        }
        let (expected, cold_id) = draw(&mut gpu, true)?;
        assert!(actual == expected, "{size:?} at {density}, seed {seed}");
        previous = Some((size, cold_id));
    }
    Ok(())
}

#[test]
fn glass_splits_independent_quads_and_merges_overlapping_halos() {
    let clip_rect = rect(0., 0., 256., 512.);
    let id = TextureId::User(71);
    let mut jobs = [ClippedPrimitive {
        clip_rect,
        primitive: Primitive::Mesh(strips(clip_rect, 0.)),
    }];
    let bands = GlassBands::collect(&mut jobs, id, [128, 256], 0.5).unwrap();
    assert!(matches!(&jobs[0].primitive, Primitive::Mesh(mesh) if mesh.texture_id == id));
    assert_eq!(
        bands.scissors(0).collect::<Vec<_>>(),
        [[0, 0, 128, 18], [0, 238, 128, 18]]
    );
    assert_eq!(
        bands.scissors(13).collect::<Vec<_>>(),
        [[0, 0, 128, 31], [0, 225, 128, 31]]
    );
    assert_eq!(bands.scissors(115).collect::<Vec<_>>(), [[0, 0, 128, 256]]);
    // Each pass has its own default scissor. A large horizontal halo can
    // join the bands without changing the next vertical pass's two clips.
    for (padding, expected) in [
        (0, &[true, true][..]),
        (115, &[false][..]),
        (0, &[true, true][..]),
    ] {
        let changes = scissor_changes([128, 256], bands.scissors(padding));
        assert!(changes.map(|(_, set)| set).eq(expected.iter().copied()));
    }

    jobs[0].primitive = Primitive::Mesh(strips(clip_rect, 128.));
    let bands = GlassBands::collect(&mut jobs, id, [128, 256], 0.5).unwrap();
    assert_eq!(bands.scissors(0).next(), Some([0, 62, 128, 20]));

    let mut joined = strips(clip_rect, 0.);
    joined.indices[2] = 5;
    jobs[0].primitive = Primitive::Mesh(joined);
    let bands = GlassBands::collect(&mut jobs, id, [128, 256], 0.5).unwrap();
    assert_eq!(bands.scissors(0).collect::<Vec<_>>(), [[0, 0, 128, 256]]);
}

fn unknown_callback(screen: Rect) -> egui::PaintCallback {
    egui::PaintCallback {
        rect: screen,
        callback: std::sync::Arc::new(()),
    }
}

fn rail_and_action(screen: Rect, action_x: f32) -> Mesh {
    let mut mesh = Mesh::with_texture(BACKDROP);
    for dest in [
        rect(24., 32., 192., 432.),
        rect(action_x, 36., 992. - action_x, 48.),
    ] {
        let uv = Rect::from_min_max(
            (dest.min.to_vec2() / screen.size()).to_pos2(),
            (dest.max.to_vec2() / screen.size()).to_pos2(),
        );
        mesh.add_rect_with_uv(dest, uv, Color32::WHITE);
    }
    mesh
}

fn bands_for(mesh: Mesh, full: bool) -> GlassBands {
    let mut jobs = [ClippedPrimitive {
        clip_rect: rect(0., 0., 1024., 512.),
        primitive: Primitive::Mesh(mesh),
    }];
    GlassBands::for_frame(&mut jobs, TextureId::User(71), [512, 256], 0.5, full).unwrap()
}

#[test]
fn rail_and_header_skip_the_horizontal_gap_and_keep_neighbors_outside_the_crop() {
    let screen = rect(0., 0., 1024., 512.);
    let mesh = rail_and_action(screen, 896.);
    let reference = bands_for(mesh.clone(), true);
    assert_eq!(
        reference.scissors(0).collect::<Vec<_>>(),
        [[11, 15, 486, 218]]
    );
    assert_eq!(
        reference.scissors(13).collect::<Vec<_>>(),
        [[11, 2, 486, 244]]
    );
    let bands = bands_for(mesh, false);
    assert_eq!(
        bands.scissors(0).collect::<Vec<_>>(),
        [[11, 15, 99, 218], [446, 16, 51, 28]]
    );
    assert_eq!(
        bands.scissors(13).collect::<Vec<_>>(),
        [[11, 2, 99, 244], [446, 3, 51, 54]]
    );

    // Overlap in x must only widen the rows actually shared with the rail.
    let bands = bands_for(rail_and_action(screen, 160.), false);
    assert_eq!(
        bands.scissors(0).collect::<Vec<_>>(),
        [[11, 15, 99, 1], [11, 16, 486, 28], [11, 44, 99, 189]]
    );
}

#[test]
fn refraction_follows_vertex_uvs_and_a_late_triangle_can_join_two_contours() {
    let screen = rect(0., 0., 1024., 512.);
    let mut mesh = rail_and_action(screen, 896.);
    mesh.vertices[4].uv.x = 0.5;
    let bands = bands_for(mesh.clone(), false);
    assert_eq!(
        bands.scissors(0).collect::<Vec<_>>(),
        [[11, 15, 99, 218], [254, 16, 243, 28]]
    );
    mesh.indices.extend_from_slice(&[7, 0, 3]);
    let joined = bands_for(mesh.clone(), false);
    assert_eq!(joined.scissors(0).collect::<Vec<_>>(), [[11, 15, 486, 218]]);
    mesh.indices.truncate(12);
    mesh.vertices[4].uv.x = f32::NAN;
    let invalid = bands_for(mesh, false);
    assert_eq!(
        invalid.scissors(13).collect::<Vec<_>>(),
        [[11, 2, 486, 244]]
    );
}

#[test]
fn a_long_batch_keeps_the_original_merged_row_path() {
    let mut mesh = Mesh::with_texture(BACKDROP);
    for x in (0..1024).step_by(16) {
        let dst = rect(x as f32, 64., 8., 32.);
        let uv = rect(x as f32 / 1024., 0.125, 8. / 1024., 0.0625);
        mesh.add_rect_with_uv(dst, uv, Color32::WHITE);
    }
    let bands = bands_for(mesh, false);
    assert_eq!(bands.scissors(0).collect::<Vec<_>>(), [[0, 31, 509, 18]]);
    assert_eq!(bands.scissors(13).collect::<Vec<_>>(), [[0, 18, 509, 44]]);
}

#[test]
fn a_sweep_that_would_need_too_many_draws_falls_back_without_losing_rows() {
    let mut mesh = Mesh::with_texture(BACKDROP);
    let mut add = |dst: Rect| {
        let screen = vec2(1024., 512.);
        let uv = Rect::from_min_max(
            (dst.min.to_vec2() / screen).to_pos2(),
            (dst.max.to_vec2() / screen).to_pos2(),
        );
        mesh.add_rect_with_uv(dst, uv, Color32::WHITE);
    };
    add(rect(24., 32., 192., 432.));
    for y in [64., 144., 224., 304.] {
        add(rect(160., y, 832., 24.));
    }
    // Four short overlapping arms divide the tall rail into nine slabs.
    let bands = bands_for(mesh, false);
    assert_eq!(bands.scissors(0).collect::<Vec<_>>(), [[11, 15, 486, 218]]);
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn two_dimensional_scissors_match_full_glass_at_fractional_scale_and_odd_extents()
-> crate::gpu::Result<()> {
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    gpu.blur = Some(Blur::new(&gpu.device));
    for ([w, h], density) in [([512, 256], 1.), ([513, 257], 1.75), ([777, 399], 1.25)] {
        let points = vec2(w as f32, h as f32) / density;
        let screen = Rect::from_min_size(Pos2::ZERO, points);
        let mut render = |full, action_x| {
            let ctx = egui::Context::default();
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
                let mut pattern = Mesh::default();
                for x in 0..w {
                    let c = (x * 79) as u8;
                    pattern.add_colored_rect(
                        rect(x as f32 / density, 0., 1. / density, points.y),
                        Color32::from_rgb(c, !c, c.rotate_left(3)),
                    );
                }
                for y in 0..h {
                    let c = (y * 73) as u8;
                    pattern.add_colored_rect(
                        rect(0., y as f32 / density, points.x, 1. / density),
                        Color32::from_rgba_unmultiplied(!c, c.rotate_left(5), c, 143),
                    );
                }
                p.add(pattern);
                let source = rect(0., 0., 1024., 512.);
                let mut glass = rail_and_action(source, action_x);
                for v in &mut glass.vertices {
                    v.pos = (v.pos.to_vec2() / source.size() * points).to_pos2();
                }
                // Only one corner samples the otherwise empty gap.
                glass.vertices[4].uv = pos2(0.52, 0.045);
                p.with_clip_rect(screen.shrink(3.)).add(glass);
            });
            gpu.blur.as_mut().unwrap().full_region = full;
            gpu.readback([w, h], &ctx, output)
        };
        for action_x in [896., 160.] {
            let reference = render(true, action_x)?;
            let cropped = render(false, action_x)?;
            let delta = reference.iter().zip(&cropped).position(|(a, b)| a != b);
            assert!(
                delta.is_none(),
                "size={w}x{h} density={density} action_x={action_x} first changed byte {delta:?}"
            );
        }
    }
    Ok(())
}

#[test]
fn an_unknown_callback_disables_mask_culling_and_band_splitting() {
    let clip_rect = rect(0., 0., 256., 512.);
    let mut jobs = [
        ClippedPrimitive {
            clip_rect,
            primitive: Primitive::Callback(unknown_callback(clip_rect)),
        },
        ClippedPrimitive {
            clip_rect,
            primitive: Primitive::Mesh(strips(clip_rect, 0.)),
        },
    ];
    assert!(coverage_bounds(&jobs, 1, 1.75).is_none());
    assert!(coverage_bounds(&jobs, 0, 1.75).is_none());
    assert_eq!(
        coverage_bounds(&jobs[1..], 0, 1.75),
        Some(rect(-2., -2., 452., 900.))
    );
    let bands = GlassBands::collect(&mut jobs, TextureId::User(71), [128, 256], 0.5).unwrap();
    assert_eq!(bands.scissors(0).collect::<Vec<_>>(), [[0, 0, 128, 256]]);
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn reduced_scissors_match_the_full_capture_byte_for_byte() -> crate::gpu::Result<()> {
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(257., 513.));
    let mut render = |masked: bool, fallback: bool| {
        let ctx = egui::Context::default();
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                let p = ctx.layer_painter(egui::LayerId::background());
                let mut stripes = Mesh::default();
                for y in 0..513 {
                    let c = (y * 73) as u8;
                    stripes.add_colored_rect(
                        rect(0., y as f32, 257., 1.),
                        Color32::from_rgb(c, !c, c.rotate_left(3)),
                    );
                }
                p.add(stripes);
                if !masked {
                    p.add(strips(screen, 127.25));
                } else {
                    Preview {
                        config: Config {
                            radius: 100.,
                            noise: 0.0045,
                            ..Default::default()
                        },
                        blend: 10,
                        dark: false,
                        texture: FOREGROUND,
                    }
                    .begin(&p, screen.shrink(12.25));
                    for (x, alpha) in [(19.5, 1), (90.25, 137), (211., 255)] {
                        p.rect_filled(
                            rect(x, 171.25, 24.75, 87.5),
                            6.,
                            Color32::from_white_alpha(alpha),
                        );
                    }
                }
                // An unrecognized callback draws nothing in egui-wgpu. It
                // selects the uncropped path without changing the picture.
                if fallback {
                    p.add(egui::Shape::Callback(unknown_callback(screen)));
                }
                if masked {
                    p.image(
                        FOREGROUND,
                        screen.shrink(12.25),
                        rect(0., 0., 1., 1.),
                        Color32::WHITE,
                    );
                }
            },
        );
        gpu.readback([257, 513], &ctx, output)
    };
    for masked in [false, true] {
        let full = render(masked, true)?;
        let cropped = render(masked, false)?;
        let first = full.iter().zip(&cropped).position(|(a, b)| a != b);
        assert!(
            first.is_none(),
            "masked={masked}, first changed byte {first:?}"
        );
    }
    Ok(())
}
