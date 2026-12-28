// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Includes cases from LayerBackdropCaptureTest.kt (Apache-2.0).

use super::*;
use egui::{ColorImage, Pos2, RawInput, TextureId, UiBuilder, Vec2, pos2, vec2};

fn frame(ctx: &Context, density: f32, mut run: impl FnMut(&mut Ui, Rect)) {
    let screen = Rect::from_min_size(pos2(10., 20.), vec2(48., 48.));
    let mut input = RawInput {
        screen_rect: Some(screen),
        ..Default::default()
    };
    input
        .viewports
        .get_mut(&ViewportId::ROOT)
        .unwrap()
        .native_pixels_per_point = Some(density);
    let _ = ctx.run(input, |ctx| {
        let mut ui = Ui::new(
            ctx.clone(),
            Id::new("root"),
            UiBuilder::new().max_rect(screen),
        );
        run(&mut ui, screen);
    });
}

#[test]
fn invalid_captures_drop_the_previous_recording_but_still_run_content() {
    let source = LayerBackdrop::new(Id::new("invalid")).background(Color32::RED);
    frame(&Context::default(), 1., |ui, rect| {
        let effects = BackdropEffects::new();
        let sampled = |ui: &Ui| source.sample(ui, rect, &effects, |_| Some(()));
        let mut nan = rect;
        nan.min.x = f32::NAN;
        for invalid in [nan, Rect::NOTHING, rect.translate(vec2(rect.width(), 0.))] {
            source.record(ui, rect, |_| {});
            assert!(sampled(ui).is_some());
            let underlay = std::iter::once_with(|| -> Shape { panic!("invisible underlay") });
            assert_eq!(
                source.record_with_underlay(ui, invalid, underlay, |_| 42),
                42
            );
            assert!(sampled(ui).is_none());
        }
        source.record(ui, rect, |_| {});
        ui.set_opacity(0.);
        assert!(sampled(ui).is_none());
        source.record(ui, rect, |_| {});
        ui.set_opacity(1.);
        assert!(sampled(ui).is_none());
    });
}

#[test]
fn repeated_recording_guards_lazy_underlays_and_releases_resources_at_pass_end() {
    let source = LayerBackdrop::new(Id::new("reuse"));
    let effects = BackdropEffects::new();
    let resource = Arc::new(());
    let ctx = Context::default();
    for _ in 0..2 {
        frame(&ctx, 1., |ui, rect| {
            let probe = ui.new_child(UiBuilder::new());
            source.record(ui, rect, |ui| {
                ui.painter().rect_filled(rect, 0, Color32::RED);
            });
            let underlay = std::iter::once_with(|| {
                // The previous recording must be inaccessible even while
                // constructing the new sampled-only background.
                assert!(
                    source
                        .sample(&probe, rect, &effects, |_| Some(()))
                        .is_none()
                );
                Shape::rect_filled(rect, 0, Color32::BLUE)
            });
            source.record_with_underlay(ui, rect, underlay, |_| {});
            let image = source.sample(ui, rect, &effects, |s| s.image()).unwrap();
            assert_eq!(image[(24, 24)], Color32::BLUE);
            let marker = Shape::Callback(egui::PaintCallback {
                rect,
                callback: resource.clone(),
            });
            source.record_with_underlay(ui, rect, [marker], |_| {});
            assert_eq!(Arc::strong_count(&resource), 2);
            assert_eq!(
                source.sample(ui, rect, &effects, |s| Some(s.shapes.len())),
                Some(1)
            );
        });
        // The owner is still alive and there may never be another frame.
        assert_eq!(Arc::strong_count(&resource), 1);
    }
}

#[test]
fn only_the_common_visible_region_of_both_transformed_layers_can_sample() {
    let source = LayerBackdrop::new(Id::new("scaled"));
    let effects = BackdropEffects::new();
    let ctx = Context::default();
    frame(&ctx, 1., |ui, rect| {
        let a = LayerId::new(egui::Order::Middle, Id::new("source"));
        let b = LayerId::new(egui::Order::Foreground, Id::new("consumer"));
        let mut producer = ui.new_child(UiBuilder::new().layer_id(a));
        let mut consumer = ui.new_child(UiBuilder::new().layer_id(b));
        let src = TSTransform::new(vec2(5., -6.), 1.5);
        let dst = TSTransform::new(vec2(-30., -40.), 2.);
        ctx.set_transform_layer(a, src);
        ctx.set_transform_layer(b, dst);
        let shape = rect.shrink(20.).translate(vec2(-14., -14.));
        source.record(&mut producer, shape, |ui| {
            ui.painter().rect_filled(shape, 0, Color32::BLUE);
        });
        let image = source
            .sample(&consumer, rect, &effects, |sample| {
                assert_eq!(sample.to_consumer, dst.inverse() * src);
                assert_eq!(sample.source_rect.center(), pos2(32.5, 39.5));
                sample.image()
            })
            .unwrap();
        assert_eq!(image[(22, 19)], Color32::BLUE);
        // Both intersect the panel but the clip excludes the whole source.
        consumer.set_clip_rect(Rect::from_min_size(rect.min, Vec2::splat(10.)));
        assert!(
            source
                .sample(&consumer, rect, &effects, |_| Some(()))
                .is_none()
        );
        consumer.set_clip_rect(rect);
        ctx.set_transform_layer(a, TSTransform::from_translation(vec2(100., 0.)));
        ctx.set_transform_layer(b, TSTransform::from_translation(vec2(100., 0.)));
        assert!(
            source
                .sample(&consumer, rect, &effects, |_| Some(()))
                .is_none()
        );
    });
}

#[test]
fn invalid_parameters_never_reach_a_shader_or_poison_the_next_tint() {
    let area = Rect::from_min_size(Pos2::ZERO, vec2(32., 32.));
    let invalid = ProgressiveBlur {
        angle: f32::NAN,
        ..ProgressiveBlur::TOP
    };
    assert_eq!(invalid.strength(area, area.center()), 0.);
    assert_eq!(
        ProgressiveBlur::TOP.strength(Rect::NOTHING, area.center()),
        0.
    );
    let chain = BackdropEffects::new()
        .progressive_blur(Vec2::splat(3.), invalid)
        .color_controls(0., f32::INFINITY, 1.)
        .noise_dither(f32::NAN)
        .blur(vec2(f32::NAN, -1.));
    assert!(chain.passes().is_empty());
    assert_eq!(chain.noise_coefficient(), 0.);

    let gradient = ProgressiveBlur {
        start_fraction: f32::MAX,
        end_fraction: -f32::MAX,
        curve: 1.,
        ..ProgressiveBlur::LEFT
    };
    assert_eq!(gradient.strength(area, area.center()), 0.5);
    let mut image = ColorImage::filled([4, 4], Color32::BLACK);
    chain
        .progressive_blur(Vec2::ZERO, gradient)
        .tint(Color32::RED)
        .apply(&mut image, 1.);
    assert!(image.pixels.iter().all(|p| p.r() == 128));
    let steep = BackdropEffects::new().progressive_blur(
        Vec2::ZERO,
        ProgressiveBlur {
            curve: 21.,
            ..ProgressiveBlur::TOP
        },
    );
    let BackdropEffect::Blur {
        gradient: Some(gradient),
        ..
    } = steep.passes()[0]
    else {
        panic!("missing gradient")
    };
    assert_eq!(gradient.curve, 20.);
}

#[test]
fn padding_tracks_active_filter_axes_and_box_prefilter() {
    let pad = |x, y| BackdropEffects::new().blur(vec2(x, y)).padding(1.);
    assert_eq!(pad(1., 0.), Vec2::ZERO);
    assert_eq!(pad(40., 0.).y, 0.);
    let prefiltered = pad(40., 2.);
    assert!(prefiltered.x > 0.);
    assert_eq!(prefiltered.y, prefiltered.x);
    let gradient = BackdropEffects::new().progressive_blur(vec2(1., 10.), ProgressiveBlur::TOP);
    assert_eq!(gradient.padding(1.), vec2(0., 8.));
}

#[test]
fn incomplete_host_image_is_ignored_by_direct_blur_and_chained_effects() {
    let mut image = ColorImage::filled([2, 2], Color32::RED);
    image.pixels.pop();
    let initial = image.clone();
    blur_image(&mut image, Vec2::splat(20.));
    BackdropEffects::new()
        .tint(Color32::GREEN)
        .blur(Vec2::splat(3.))
        .apply(&mut image, 1.);
    assert_eq!(image, initial);
}

#[test]
fn underlay_and_background_are_sampled_without_repainting_content() {
    let source = LayerBackdrop::new(Id::new("content")).background(Color32::GREEN);
    let effects = BackdropEffects::new();
    frame(&Context::default(), 1., |ui, rect| {
        ui.painter().rect_filled(rect, 0, Color32::WHITE);
        let strip = Rect::from_min_size(rect.min, vec2(12., 48.));
        let content = Rect::from_center_size(rect.center(), Vec2::splat(16.));
        let first = ui
            .ctx()
            .graphics_mut(|g| g.entry(ui.layer_id()).next_idx().0);
        let result = source.record_with_underlay(
            ui,
            rect,
            [Shape::rect_filled(strip, 0, Color32::BLUE)],
            |ui| {
                ui.painter().rect_filled(content, 0, Color32::RED);
                42
            },
        );
        assert_eq!(result, 42);
        let end = ui
            .ctx()
            .graphics_mut(|g| g.entry(ui.layer_id()).next_idx().0);
        assert_eq!(end - first, 1);
        let image = source.sample(ui, rect, &effects, |s| s.image()).unwrap();
        assert_eq!(image[(6, 24)], Color32::BLUE);
        assert_eq!(image[(42, 24)], Color32::GREEN);
        assert_eq!(image[(24, 24)], Color32::RED);
    });
}

#[test]
fn independent_sources_can_be_sampled_inside_another_recording_but_never_themselves() {
    let a = LayerBackdrop::new(Id::new("a")).background(Color32::RED);
    let b = LayerBackdrop::new(Id::new("b")).background(Color32::GREEN);
    let nested = LayerBackdrop::new(Id::new("nested"));
    let effects = BackdropEffects::new();
    let ctx = Context::default();
    frame(&ctx, 1., |ui, rect| {
        let read =
            |ui: &Ui, source: &LayerBackdrop| source.sample(ui, rect, &effects, |s| s.image());
        assert!(read(ui, &a).is_none());
        a.record(ui, rect, |_| {});
        b.record(ui, rect, |_| {});
        a.record(ui, rect, |ui| {
            nested.record(ui, rect, |ui| {
                assert!(read(ui, &a).is_none());
                assert!(read(ui, &nested).is_none());
                assert_eq!(read(ui, &b).unwrap()[(8, 8)], Color32::GREEN);
                ui.painter().rect_filled(rect.shrink(16.), 0, Color32::BLUE);
            });
        });
        let image = read(ui, &a).unwrap();
        assert_eq!(image[(8, 8)], Color32::RED);
        assert_eq!(image[(24, 24)], Color32::BLUE);
        assert_eq!(read(ui, &b).unwrap()[(8, 8)], Color32::GREEN);
        assert!(
            a.sample(ui, rect, &effects, |_| None::<TextureId>)
                .is_none()
        );
        assert!(
            a.sample(ui, rect, &effects, |s| {
                assert_eq!(s.source_id, Id::new("a"));
                assert!(read(ui, &a).is_none());
                s.texture()
            })
            .is_some()
        );
    });
    for context in [&ctx, &Context::default()] {
        frame(context, 1., |ui, rect| {
            assert!(a.sample(ui, rect, &effects, |_| Some(())).is_none());
        });
    }
}

#[test]
fn scrolling_transforms_clips_and_density_follow_each_recording() {
    let source = LayerBackdrop::new(Id::new("pane"));
    let ctx = Context::default();
    let effects = BackdropEffects::new();
    for (density, scroll) in [(1., 0.), (1.5, 8.), (2., 16.)] {
        frame(&ctx, density, |ui, rect| {
            let layer = LayerId::new(egui::Order::Middle, Id::new("other"));
            let mut other = ui.new_child(UiBuilder::new().layer_id(layer));
            let transform = TSTransform::from_translation(vec2(1.25, -scroll));
            ctx.set_transform_layer(layer, transform);
            let clip = Rect::from_min_size(rect.min + vec2(4., 24.), vec2(8., 8.));
            source.record(&mut other, rect, |ui| {
                ui.painter_at(clip).rect_filled(rect, 0, Color32::RED);
            });
            let panel = transform * clip;
            let image = source
                .sample(ui, panel, &effects, |s| {
                    assert_eq!(s.to_consumer, transform);
                    assert_eq!(s.pixels_per_point, density);
                    assert_eq!(s.screen_rect, rect);
                    s.image()
                })
                .unwrap();
            assert_eq!(image.size, [(48. * density) as usize; 2]);
            let y = ((28. - scroll) * density) as usize;
            assert_eq!(image[((9. * density) as usize, y)], Color32::RED);
            assert_eq!(image[((4. * density) as usize, y)], Color32::TRANSPARENT);
            let second = rect.shrink(16.);
            let other = source.sample(ui, second, &effects, |s| s.image()).unwrap();
            assert_eq!(
                other[((24. * density) as usize, (24. * density) as usize)],
                Color32::TRANSPARENT
            );
        });
    }
}

#[test]
fn software_renderer_requires_matching_image_resources() {
    let source = LayerBackdrop::new(Id::new("photo"));
    let effects = BackdropEffects::new();
    frame(&Context::default(), 1., |ui, rect| {
        let id = TextureId::User(79);
        let tint = Color32::from_white_alpha(128);
        source.record(ui, rect, |ui| {
            ui.painter()
                .image(id, rect, Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)), tint);
        });
        assert!(source.sample(ui, rect, &effects, |s| s.texture()).is_none());
        let bitmap = ColorImage::filled([2, 2], Color32::WHITE);
        let image = source
            .sample(ui, rect, &effects, |s| {
                s.image_with(|tx| (tx == id).then_some(&bitmap))
            })
            .unwrap();
        assert!(image.pixels.iter().all(|&pixel| pixel == tint));
    });
}

#[test]
fn independent_blur_axes_use_physical_radii_and_clamp_edges() {
    let mut src = ColorImage::filled([31, 31], Color32::BLACK);
    src[(15, 15)] = Color32::WHITE;
    let mut filtered = src.clone();
    blur_image(&mut filtered, vec2(f32::NAN, -1.));
    assert_eq!(filtered, src);
    blur_image(&mut filtered, vec2(6., 0.));
    assert_eq!(filtered[(15, 14)], Color32::BLACK);
    assert!(filtered[(14, 15)].r() > 0);
    assert_eq!(filtered[(14, 15)], filtered[(16, 15)]);
    let mut dense = src.clone();
    BackdropEffects::new()
        .blur(vec2(3., 0.))
        .apply(&mut dense, 2.);
    assert_eq!(filtered, dense);
    blur_image(&mut src, vec2(0., 6.));
    assert_eq!(src[(14, 15)], Color32::BLACK);
    assert_eq!(src[(15, 14)], filtered[(14, 15)]);
    let mut solid = ColorImage::filled([8, 8], Color32::from_rgb(10, 60, 190));
    let before = solid.clone();
    blur_image(&mut solid, Vec2::splat(20.));
    assert_eq!(solid, before);
}

#[test]
fn progressive_radius_and_tint_share_one_eased_ramp() {
    let rect = Rect::from_min_size(pos2(20., 10.), vec2(40., 80.));
    let p = pos2(30., 30.);
    let reverse = ProgressiveBlur {
        start_fraction: 1.,
        end_fraction: 0.,
        ..ProgressiveBlur::LEFT
    };
    let curve = ProgressiveBlur {
        curve: 0.5,
        ..ProgressiveBlur::TOP
    };
    assert_eq!(ProgressiveBlur::LEFT.strength(rect, p), 0.84375);
    assert_eq!(ProgressiveBlur::BOTTOM.strength(rect, p), 0.15625);
    assert_eq!(
        reverse.strength(rect, p),
        ProgressiveBlur::RIGHT.strength(rect, p)
    );
    assert_eq!(curve.strength(rect, p), 0.5);
    let mut image = ColorImage::filled([16, 16], Color32::BLACK);
    for y in 0..16 {
        image[(8, y)] = Color32::WHITE;
    }
    let band = ProgressiveBlur {
        start_fraction: 0.25,
        end_fraction: 0.75,
        ..ProgressiveBlur::TOP
    };
    BackdropEffects::new()
        .progressive_blur(vec2(6., 0.), band)
        .apply(&mut image, 1.);
    assert!(image[(8, 1)].r() < image[(8, 8)].r());
    assert_eq!(image[(8, 15)], Color32::WHITE);
    assert_eq!(image[(7, 15)], Color32::BLACK);
    let mut tint = ColorImage::filled([2, 1], Color32::BLACK);
    BackdropEffects::new()
        .progressive_blur(Vec2::ZERO, ProgressiveBlur::LEFT)
        .tint(Color32::RED)
        .apply(&mut tint, 1.);
    assert_eq!(tint[(0, 0)].r(), 215);
    assert_eq!(tint[(1, 0)].r(), 40);
}

#[test]
fn controls_are_ordered_and_dither_is_deferred() {
    let mut pixels = ColorImage::filled([8, 8], Color32::BLACK);
    let controls = BackdropEffects::new().color_controls(0.25, 1., 1.);
    controls.apply(&mut pixels, 1.);
    assert_eq!(pixels[(0, 0)], Color32::from_gray(128));
    BackdropEffects::new()
        .tint(Color32::RED)
        .color_controls(0., 1., 0.)
        .apply(&mut pixels, 1.);
    assert_eq!(pixels[(0, 0)], Color32::from_gray(54));
    let mut other = pixels.clone();
    controls
        .clone()
        .noise_dither(0.1)
        .tint(Color32::GRAY)
        .apply(&mut pixels, 1.);
    controls
        .tint(Color32::GRAY)
        .noise_dither(0.1)
        .apply(&mut other, 1.);
    assert_eq!(pixels, other);
    assert!(pixels.pixels.iter().any(|&p| p != Color32::GRAY));
}

#[test]
fn a_consumer_reads_past_its_own_edge_but_not_past_the_source() {
    let source = LayerBackdrop::new(Id::new("edge")).background(Color32::BLACK);
    let effects = BackdropEffects::new().blur(vec2(8., 0.));
    frame(&Context::default(), 1., |ui, rect| {
        let left = Rect::from_min_size(rect.min, vec2(24., 48.));
        source.record(ui, rect, |ui| {
            ui.painter().rect_filled(left, 0, Color32::WHITE);
        });
        let panel = left.translate(vec2(24., 0.));
        let image = source.sample(ui, panel, &effects, |s| s.image()).unwrap();
        assert!(image[(24, 24)].r() > 60);
        assert_eq!(image[(46, 24)], Color32::BLACK);
        source.record(ui, panel, |ui| {
            ui.painter().rect_filled(left, 0, Color32::WHITE);
        });
        let bounded = source.sample(ui, panel, &effects, |s| s.image()).unwrap();
        assert_eq!(bounded[(24, 24)], Color32::BLACK);
        assert!(source.sample(ui, left, &effects, |s| s.image()).is_none());
    });
}

#[test]
fn two_consumers_track_the_same_egui_scroll_area() {
    let ctx = Context::default();
    let source = LayerBackdrop::new(Id::new("rows"));
    let effects = BackdropEffects::new();
    let colors = [Color32::RED, Color32::GREEN, Color32::BLUE, Color32::YELLOW];
    for offset in [0, 1, 2, 0] {
        frame(&ctx, 1., |ui, rect| {
            source.record(ui, rect, |ui| {
                egui::ScrollArea::vertical()
                    .vertical_scroll_offset(offset as f32 * 24.)
                    .show(ui, |ui| {
                        let (all, _) = ui.allocate_exact_size(vec2(32., 96.), egui::Sense::hover());
                        for (row, &color) in colors.iter().enumerate() {
                            let band = Rect::from_min_size(
                                all.min + vec2(0., row as f32 * 24.),
                                vec2(32., 24.),
                            );
                            ui.painter().rect_filled(band, 0, color);
                        }
                    });
            });
            for (row, y) in [12, 36].into_iter().enumerate() {
                let panel = Rect::from_center_size(rect.min + vec2(12., y as f32), Vec2::splat(8.));
                let image = source.sample(ui, panel, &effects, |s| s.image()).unwrap();
                assert_eq!(image[(12, y)], colors[offset + row]);
            }
        });
    }
}

#[test]
fn large_radii_preserve_the_inactive_axis_and_blur_more_than_small_radii() {
    let mut stripe = ColorImage::filled([121, 21], Color32::BLACK);
    for x in 60..121 {
        stripe[(x, 10)] = Color32::WHITE;
    }
    let mut small = stripe.clone();
    blur_image(&mut small, vec2(8., 0.));
    blur_image(&mut stripe, vec2(40., 0.));
    assert!(stripe[(48, 10)].r() > small[(48, 10)].r() + 20);
    assert!(stripe[(72, 10)].r() < small[(72, 10)].r() - 20);
    assert_eq!(stripe[(72, 9)], Color32::BLACK);
    assert_eq!(stripe[(72, 11)], Color32::BLACK);
    let a = stripe.clone();
    let mut b = a.clone();
    let mut c = a;
    BackdropEffects::new()
        .blur(Vec2::splat(110.))
        .apply(&mut b, 1.);
    BackdropEffects::new()
        .blur(Vec2::splat(100.))
        .apply(&mut c, 1.);
    assert_eq!(b, c);
}

#[test]
fn font_atlas_is_rendered_and_only_overlapping_callbacks_need_a_host() {
    let source = LayerBackdrop::new(Id::new("glyphs"));
    frame(&Context::default(), 2., |ui, rect| {
        let left = Rect::from_min_size(rect.min, vec2(20., 48.));
        let right = left.translate(vec2(28., 0.));
        source.record(ui, rect, |ui| {
            ui.painter().text(
                left.center(),
                egui::Align2::CENTER_CENTER,
                "A",
                egui::FontId::proportional(16.),
                Color32::RED,
            );
            ui.painter().add(Shape::Callback(egui::PaintCallback {
                rect: right,
                callback: std::sync::Arc::new(()),
            }));
        });
        let effects = BackdropEffects::new();
        let letters = source.sample(ui, left, &effects, |s| s.image()).unwrap();
        assert!(letters.pixels.iter().any(|c| c.r() > 200 && c.g() == 0));
        assert!(letters.pixels.iter().any(|c| c.a() > 0 && c.a() < 255));
        assert!(source.sample(ui, right, &effects, |s| s.image()).is_none());
        let host = source
            .sample(ui, right, &effects, |s| Some(s.primitives()))
            .unwrap();
        assert!(
            host.iter()
                .any(|p| matches!(p.primitive, egui::epaint::Primitive::Callback(_)))
        );
    });
}
