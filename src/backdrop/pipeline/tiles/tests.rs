// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::{
    GlassShape,
    backdrop::{BlurBlendMode, ProgressiveBlur},
};
use egui::{
    Color32, Context, Id, RawInput, Shape, UiBuilder, ViewportId, epaint::ClippedShape, pos2,
};

fn frame(size: Vec2, density: f32, mut run: impl FnMut(&mut Ui, Rect)) {
    let screen = Rect::from_min_size(pos2(10., 20.), size);
    let mut input = RawInput {
        screen_rect: Some(screen),
        ..Default::default()
    };
    input
        .viewports
        .get_mut(&ViewportId::ROOT)
        .unwrap()
        .native_pixels_per_point = Some(density);
    let _ = Context::default().run(input, |ctx| {
        let mut ui = Ui::new(
            ctx.clone(),
            Id::new("tiles"),
            UiBuilder::new().max_rect(screen),
        );
        let saved = ctx.input(|i| i.max_texture_side);
        run(&mut ui, screen);
        ctx.input_mut(|i| i.max_texture_side = saved);
    });
}

fn verify_tiles(full: &BackdropRegion, tiles: &[BackdropRegion], density: f32, limit: usize) {
    let mut seen = vec![false; full.image.pixels.len()];
    for tile in tiles {
        assert!(
            tile.image
                .size
                .into_iter()
                .all(|v| (1..=limit).contains(&v))
        );
        let offset = ((tile.rect.min - full.rect.min) * density).round();
        assert!(offset.min_elem() >= 0.);
        for y in 0..tile.image.height() {
            for x in 0..tile.image.width() {
                let pos = (x + offset.x as usize, y + offset.y as usize);
                assert!(pos.0 < full.image.width() && pos.1 < full.image.height());
                let i = pos.1 * full.image.width() + pos.0;
                assert!(!std::mem::replace(&mut seen[i], true), "duplicate {pos:?}");
                assert_eq!(tile.image[(x, y)], full.image[pos], "at {pos:?}");
            }
        }
    }
    assert!(seen.into_iter().all(|seen| seen));
}

#[test]
fn borders_must_fit_only_on_axes_with_internal_seams() {
    assert_eq!(
        spans(65, 64, 31).unwrap().collect::<Vec<_>>(),
        [0..33, 33..65]
    );
    assert!(spans(65, 64, 32).is_none());
    assert!(spans(65, 64, usize::MAX).is_none());
    assert_eq!(spans(64, 64, usize::MAX).unwrap().next(), Some(0..64));
    assert!(spans(1, 0, 0).is_none());
}

#[test]
fn postprocess_taps_include_borders_but_blend_fractional_edges_once() {
    frame(vec2(80., 60.), 2., |ui, screen| {
        let source = LayerBackdrop::new(Id::new("border")).background(Color32::BLUE);
        source.record(ui, screen, |_| {});
        let panel = Rect::from_min_size(screen.min + vec2(3.125, 4.125), vec2(37.25, 23.25));
        let effects = BackdropEffects::new()
            .progressive_blur(Vec2::ZERO, ProgressiveBlur::LEFT)
            .tint(Color32::RED);
        let pipeline = BackdropPipeline::default();
        let mut clip = BackdropClip::new(GlassShape::RECTANGLE);
        let full = clip
            .render(ui, &source, panel, &effects, &pipeline, |_| None)
            .unwrap();
        assert_eq!(full.image.size, [75, 47]);
        // First visible column and row each cover 3/4 of a pixel.
        assert_eq!(full.image[(0, 0)].a(), 143);
        assert_eq!(full.image[(1, 0)].a(), 191);
        assert_ne!(full.image[(5, 5)], full.image[(65, 5)]);
        ui.ctx().input_mut(|i| i.max_texture_side = 22);
        let mut seen = vec![false; full.image.pixels.len()];
        let offset = |p: Pos2| ((p - full.rect.min) * 2.).round();
        clip.render_tiles_with_border(
            ui,
            &source,
            panel,
            &effects,
            &pipeline,
            [3, 2],
            |_| None,
            |core, tile| {
                assert_eq!(tile.rect, core.expand2(vec2(1.5, 1.)).intersect(full.rect));
                assert!(tile.image.size.into_iter().all(|v| v <= 22));
                let origin = offset(tile.rect.min);
                let lo = offset(core.min);
                let hi = offset(core.max);
                for y in lo.y as usize..hi.y as usize {
                    for x in lo.x as usize..hi.x as usize {
                        assert!(!std::mem::replace(
                            &mut seen[y * full.image.width() + x],
                            true
                        ));
                        // A subsequent clamp-to-edge shader samples the center
                        // and all four extreme taps, even at four-tile joins.
                        for (dx, dy) in [(0, 0), (-3, -2), (3, 2), (-3, 2), (3, -2)] {
                            let tx = x.saturating_add_signed(dx).min(full.image.width() - 1);
                            let ty = y.saturating_add_signed(dy).min(full.image.height() - 1);
                            let local = (tx - origin.x as usize, ty - origin.y as usize);
                            assert_eq!(tile.image[local], full.image[(tx, ty)]);
                        }
                    }
                }
            },
        )
        .unwrap();
        assert!(seen.into_iter().all(|v| v));
    });
}

#[test]
fn odd_width_tiles_keep_prefilter_phase_and_progressive_bands() {
    frame(vec2(144., 48.), 2., |ui, screen| {
        let source = LayerBackdrop::new(Id::new("bands")).background(Color32::BLACK);
        source.record(ui, screen, |ui| {
            for x in (0..144).step_by(3) {
                let stripe = Rect::from_min_size(screen.min + vec2(x as f32, 0.), vec2(1., 48.));
                ui.painter().rect_filled(stripe, 0, Color32::WHITE);
            }
        });
        let panel = screen.shrink2(vec2(8., 12.));
        let pipeline = BackdropPipeline {
            clip_rect: panel.shrink2(vec2(1.5, 1.5)),
            ..Default::default()
        };
        let limit = ui.ctx().input(|i| i.max_texture_side);
        for effects in [
            BackdropEffects::new().blur(vec2(4., 0.)).noise_dither(0.04),
            BackdropEffects::new()
                .progressive_blur(vec2(6., 0.), ProgressiveBlur::LEFT)
                .tint(Color32::from_white_alpha(64)),
        ] {
            ui.ctx().input_mut(|i| i.max_texture_side = limit);
            source
                .sample(ui, panel, &effects, |sample| {
                    let full = sample.render_region(&pipeline, |_| None)?;
                    assert_eq!(full.image.size, [250, 42]);
                    ui.ctx().input_mut(|i| i.max_texture_side = 67);
                    let mut tiles = Vec::new();
                    sample.render_tiles(&pipeline, |_| None, |tile| tiles.push(tile))?;
                    assert_eq!(tiles.len(), 4);
                    verify_tiles(&full, &tiles, 2., 67);
                    Some(())
                })
                .unwrap();
        }
    });
}

#[test]
fn fractional_blur_and_displacement_keep_callback_coordinates_across_replays() {
    frame(vec2(540., 20.), 1.5, |ui, screen| {
        let source = LayerBackdrop::new(Id::new("shifted"));
        let id = TextureId::User(37);
        source.record(ui, screen, |ui| {
            let uv = Rect::from_min_size(Pos2::ZERO, Vec2::splat(1.));
            ui.painter().image(id, screen, uv, Color32::WHITE);
        });
        let panel = Rect::from_min_size(screen.min + vec2(0.001, 4.), vec2(502., 8.));
        let chain = BackdropEffects::new()
            .blur(vec2(5.5, 0.))
            .effect(vec2(1., 0.), |p| {
                // Alternate one-pixel stripes centered on the whole-pixel
                // panel width. A tile-dependent width flips the mask phase.
                let x = (p.position.x - 0.5 * p.size.x.floor()).floor() as i32;
                if x.rem_euclid(2) != 0 {
                    return Color32::TRANSPARENT;
                }
                p.sample(2, 0)
            });
        let mut clip = BackdropClip::new(GlassShape::RECTANGLE);
        let pipeline = BackdropPipeline::default();
        let saved = ui.ctx().input(|i| i.max_texture_side);
        for color in [Color32::BLUE, Color32::RED] {
            let image = ColorImage::filled([1, 1], color);
            ui.ctx().input_mut(|i| i.max_texture_side = saved);
            let full = clip
                .render_chain(ui, &source, panel, &chain, &pipeline, |_| Some(&image))
                .unwrap();
            assert_eq!(full.image.size, [753, 12]);
            assert_eq!(full.image[(256, 5)], color);
            assert_eq!(full.image[(257, 5)], Color32::TRANSPARENT);
            assert_eq!(full.image[(512, 5)], color);
            ui.ctx().input_mut(|i| i.max_texture_side = 256);
            let mut reads = 0;
            let mut tiles = Vec::new();
            clip.render_chain_tiles(
                ui,
                &source,
                panel,
                &chain,
                &pipeline,
                |key| {
                    assert_eq!(key, id);
                    reads += 1;
                    Some(&image)
                },
                |tile| tiles.push(tile),
            )
            .unwrap();
            assert_eq!((reads, tiles.len()), (1, 3));
            verify_tiles(&full, &tiles, 1.5, 256);
        }
    });
}

#[test]
fn padded_input_splits_even_when_a_single_output_fits() {
    frame(vec2(144., 96.), 2., |ui, rect| {
        let source = LayerBackdrop::new(Id::new("halo")).background(Color32::BLACK);
        source.record(ui, rect, |ui| {
            ui.painter()
                .rect_filled(rect.with_max_x(rect.center().x), 0, Color32::WHITE);
        });
        let panel = Rect::from_center_size(rect.center(), vec2(30., 12.));
        let limit = ui.ctx().input(|i| i.max_texture_side);
        // Both the full-resolution filter and the 2x recording must keep
        // their original tap positions across internal splits.
        for radius in [2., 5.5] {
            let effects = BackdropEffects::new()
                .blur(vec2(radius, 0.))
                .noise_dither(0.04);
            ui.ctx().input_mut(|i| i.max_texture_side = limit);
            source
                .sample(ui, panel, &effects, |sample| {
                    let pipeline = BackdropPipeline::default();
                    let full = sample.render_region(&pipeline, |_| None)?;
                    ui.ctx().input_mut(|i| i.max_texture_side = 64);
                    let split = sample.render_region(&pipeline, |_| None)?;
                    assert_eq!(split.image.size, [60, 24]);
                    assert_eq!(full.image, split.image);
                    assert!(split.image[(30, 5)].r() > 0);
                    Some(())
                })
                .unwrap();
        }
    });
}

#[test]
fn rounded_zoomed_scissor_preserves_global_filter_and_mask_coordinates() {
    frame(vec2(144., 96.), 2., |ui, screen| {
        ui.ctx()
            .set_transform_layer(ui.layer_id(), TSTransform::new(vec2(-5., -10.), 1.5));
        let panel = Rect::from_min_size(screen.min + vec2(6., 4.), vec2(80., 56.));
        let source = LayerBackdrop::new(Id::new("zoom")).background(Color32::WHITE);
        source.record(ui, screen, |_| {});
        let mut clip = BackdropClip::new(GlassShape::new(9.));
        let chain = BackdropEffects::new()
            .effect(Vec2::ZERO, |p| {
                assert_eq!(p.pixels_per_point, 3.);
                assert_eq!(p.size, vec2(240., 168.));
                Color32::from_rgb(
                    (p.position.x as i32).rem_euclid(7) as u8 * 30,
                    p.position.y as u8,
                    50,
                )
            })
            .then(BackdropEffects::new().blur(vec2(1., 0.)))
            .effect(vec2(2., 1.), |p| p.sample(-6, 3))
            .then(
                BackdropEffects::new()
                    .progressive_blur(Vec2::ZERO, ProgressiveBlur::LEFT)
                    .tint(Color32::from_white_alpha(90))
                    .noise_dither(0.02),
            );
        let content = [ClippedShape {
            clip_rect: panel,
            shape: Shape::rect_filled(panel, 0, Color32::from_black_alpha(160)),
        }];
        let pipeline = BackdropPipeline {
            clip_rect: panel.with_max_x(panel.max.x - 5.25),
            content: &content,
            content_blend: BlurBlendMode::DstIn,
            ..Default::default()
        };
        let full = clip
            .render_chain(ui, &source, panel, &chain, &pipeline, |_| None)
            .unwrap();
        ui.ctx().input_mut(|i| i.max_texture_side = 64);
        let mut tiles = Vec::new();
        clip.render_chain_tiles(
            ui,
            &source,
            panel,
            &chain,
            &pipeline,
            |_| None,
            |tile| tiles.push(tile),
        )
        .unwrap();
        assert_eq!(tiles.len(), 12);
        verify_tiles(&full, &tiles, 3., 64);
    });
}

#[test]
fn host_above_4096_still_streams_bounded_tiles_and_resolves_textures_once() {
    frame(vec2(4101., 3.), 1., |ui, screen| {
        let source = LayerBackdrop::new(Id::new("wide"));
        let id = TextureId::User(7);
        let uv = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
        source.record(ui, screen, |ui| {
            ui.painter().image(id, screen, uv, Color32::WHITE);
        });
        let texture = ColorImage::filled([1, 1], Color32::BLUE);
        let pipeline = BackdropPipeline::default();
        ui.ctx().input_mut(|i| i.max_texture_side = 8192);
        source
            .sample(ui, screen, &BackdropEffects::new(), |sample| {
                let mut reads = 0;
                let mut sizes = Vec::new();
                sample.render_tiles(
                    &pipeline,
                    |key| {
                        assert_eq!(key, id);
                        reads += 1;
                        Some(&texture)
                    },
                    |tile| {
                        assert!(tile.image.pixels.iter().all(|c| *c == Color32::BLUE));
                        sizes.push(tile.image.size);
                    },
                )?;
                assert_eq!(sizes, [[4096, 3], [5, 3]]);
                assert_eq!(reads, 1);
                Some(())
            })
            .unwrap();
    });
}

#[test]
fn impossible_halo_fails_before_sampling_but_an_empty_mask_skips_it() {
    frame(vec2(144., 96.), 1., |ui, rect| {
        let source = LayerBackdrop::new(Id::new("huge")).background(Color32::WHITE);
        source.record(ui, rect, |_| {});
        let chain = BackdropEffects::new().effect(Vec2::splat(80.), |_| panic!("impossible tap"));
        let mut clip = BackdropClip::new(GlassShape::RECTANGLE);
        ui.ctx().input_mut(|i| i.max_texture_side = 32);
        let panel = Rect::from_center_size(rect.center(), vec2(50., 24.));
        let pipeline = BackdropPipeline::default();
        assert!(
            clip.render_chain_tiles(
                ui,
                &source,
                panel,
                &chain,
                &pipeline,
                |_| None,
                |_| panic!("invalid tile")
            )
            .is_none()
        );
        let mut count = 0;
        let hidden = BackdropPipeline {
            mask: Some(&[]),
            ..pipeline
        };
        clip.render_chain_tiles(
            ui,
            &source,
            panel,
            &chain,
            &hidden,
            |_| None,
            |tile| {
                count += 1;
                assert!(tile.image.pixels.iter().all(|c| *c == Color32::TRANSPARENT));
            },
        )
        .unwrap();
        assert_eq!(count, 2);
    });
}

#[test]
fn tall_panel_limits_apply_to_visible_pixels_and_unbounded_taps_do_not_shrink() {
    frame(vec2(4., 4096.5), 2., |ui, screen| {
        let source = LayerBackdrop::new(Id::new("scroll")).background(Color32::BLUE);
        source.record(ui, screen, |_| {});
        let panel = screen.expand2(vec2(0., 32_000.));
        let mut clip = BackdropClip::new(GlassShape::RECTANGLE);
        let effects = BackdropEffects::new();
        ui.ctx().input_mut(|i| i.max_texture_side = 8192);
        for h in [4096, 4097, 8192, 8193] {
            let pipeline = BackdropPipeline {
                clip_rect: screen.with_max_y(screen.min.y + h as f32 / 2.),
                ..Default::default()
            };
            let single = clip.render(ui, &source, panel, &effects, &pipeline, |_| None);
            assert_eq!(single.map(|t| t.image.size), (h <= 8192).then_some([8, h]));

            // A shader reading the entire column cannot be fed independent
            // tiles once even a single scanline crosses the software cap.
            let mut calls = 0;
            let result = clip.render_tiles_with_border(
                ui,
                &source,
                panel,
                &effects,
                &pipeline,
                [0, usize::MAX],
                |_| None,
                |core, tile| {
                    calls += 1;
                    assert_eq!(core, pipeline.clip_rect);
                    assert_eq!(tile.image.size, [8, h]);
                },
            );
            assert_eq!(result.is_some(), h <= 4096);
            assert_eq!(calls, usize::from(h <= 4096));

            // A downstream assembler can still request ordinary disjoint rows.
            let mut next = 0;
            clip.render_tiles(
                ui,
                &source,
                panel,
                &effects,
                &pipeline,
                |_| None,
                |tile| {
                    assert_eq!(tile.rect.min, screen.min + vec2(0., next as f32 / 2.));
                    assert_eq!(tile.image.size, [8, (h - next).min(4096)]);
                    assert_eq!(tile.image[(4, 0)], Color32::BLUE);
                    next += tile.image.height();
                },
            )
            .unwrap();
            assert_eq!(next, h);
        }
    });
}

#[test]
fn tall_panel_missing_last_scanline_texture_aborts_after_a_successful_prefix() {
    frame(vec2(8., 4097.), 1., |ui, screen| {
        let source = LayerBackdrop::new(Id::new("last row")).background(Color32::BLUE);
        let last = screen.with_min_y(screen.max.y - 1.);
        let id = TextureId::User(491);
        source.record(ui, screen, |ui| {
            let uv = Rect::from_min_size(Pos2::ZERO, Vec2::splat(1.));
            ui.painter()
                .with_clip_rect(last)
                .image(id, last, uv, Color32::WHITE);
        });
        ui.ctx().input_mut(|i| i.max_texture_side = 4096);
        let mut clip = BackdropClip::new(GlassShape::RECTANGLE);
        let red = ColorImage::filled([1, 1], Color32::RED);
        for ready in [false, true] {
            let mut reads = 0;
            let mut heights = Vec::new();
            let result = clip.render_tiles(
                ui,
                &source,
                screen,
                &BackdropEffects::new(),
                &BackdropPipeline::default(),
                |key| {
                    assert_eq!(key, id);
                    reads += 1;
                    ready.then_some(&red)
                },
                |tile| {
                    let expected = if heights.is_empty() {
                        Color32::BLUE
                    } else {
                        Color32::RED
                    };
                    assert_eq!(tile.image[(4, 0)], expected);
                    heights.push(tile.image.height());
                },
            );
            assert_eq!(result.is_some(), ready);
            assert_eq!(reads, 1);
            assert_eq!(heights, if ready { vec![4096, 1] } else { vec![4096] });
        }
    });
}

#[test]
fn tall_rotated_panel_is_limited_by_local_height_plus_halo_even_in_a_tiny_clip() {
    frame(vec2(24., 24.), 1., |ui, screen| {
        let source = LayerBackdrop::new(Id::new("rotated scroll")).background(Color32::WHITE);
        source.record(ui, screen, |_| {});
        ui.ctx().input_mut(|i| i.max_texture_side = 8192);
        let transform = crate::backdrop::BackdropTransform::new(Vec2::splat(1.), 90.).unwrap();
        // Only 20 x 4 pixels are visible after rotation. The unrotated
        // texture still needs the full local height and two 10 px halos.
        for (effects, max_h) in [
            (BackdropEffects::new(), 4096),
            (BackdropEffects::new().blur(vec2(0., 2.)), 4076),
        ] {
            for h in [max_h, max_h + 1] {
                let panel = Rect::from_min_size(screen.min + vec2(20., 4.), vec2(4., h as f32));
                let quad = transform.render(ui, &source, panel, &effects, |_| None);
                if h == max_h {
                    let image = quad.unwrap().image;
                    assert_eq!(image.size, [4, h]);
                    assert!(image[(1, 5)].a() > 0);
                } else {
                    assert!(quad.is_none());
                }
            }
        }
    });
}
