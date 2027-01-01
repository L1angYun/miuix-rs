// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Includes cases from LayerBackdropCaptureTest.kt and LayerRecorderTest.kt (Apache-2.0).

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
fn transformed_panel_uses_local_scissor_and_physical_density() {
    let source = LayerBackdrop::new(Id::new("viewport")).background(Color32::RED);
    let ctx = Context::default();
    frame(&ctx, 1., |ui, screen| {
        source.record(ui, screen, |ui| {
            let left = Rect::from_min_size(screen.min, vec2(24., 48.));
            ui.painter().rect_filled(left, 0, Color32::BLUE);
        });
        let layer = LayerId::new(egui::Order::Foreground, Id::new("zoom"));
        let mut consumer = ui.new_child(UiBuilder::new().layer_id(layer));
        let transform = TSTransform::new(vec2(-200., -200.), 2.);
        ctx.set_transform_layer(layer, transform);
        let local = transform.inverse() * screen;
        consumer.set_clip_rect(local.shrink(3.));
        let mut clip = BackdropClip::new(crate::GlassShape::RECTANGLE);
        let pipeline = BackdropPipeline {
            front: &[ClippedShape {
                clip_rect: local,
                shape: Shape::rect_filled(
                    Rect::from_center_size(local.center(), Vec2::splat(4.)),
                    0,
                    Color32::GREEN,
                ),
            }],
            ..Default::default()
        };
        let tile = clip
            .render(
                &consumer,
                &source,
                local,
                &BackdropEffects::new(),
                &pipeline,
                |_| None,
            )
            .unwrap();
        assert_eq!(tile.rect, consumer.clip_rect());
        assert_eq!(tile.image.size, [36, 36]);
        assert_eq!(tile.image[(4, 18)], Color32::BLUE);
        assert_eq!(tile.image[(18, 18)], Color32::GREEN);
        assert_eq!(tile.image[(31, 18)], Color32::RED);
        // A 1.5-point blur in the zoomed panel spans three screen pixels.
        let zoomed = clip
            .render(
                &consumer,
                &source,
                local,
                &BackdropEffects::new().blur(vec2(1.5, 0.)),
                &BackdropPipeline::default(),
                |_| None,
            )
            .unwrap();
        let physical = source
            .sample(
                ui,
                screen,
                &BackdropEffects::new().blur(vec2(3., 0.)),
                |s| s.image(),
            )
            .unwrap();
        for x in 0..36 {
            assert_eq!(zoomed.image[(x, 18)], physical[(x + 6, 24)]);
        }
    });
}

#[test]
fn discarded_layers_never_load_source_textures_or_blur_them() {
    let source = LayerBackdrop::new(Id::new("discard"));
    let effects = BackdropEffects::new().blur(Vec2::splat(30.));
    frame(&Context::default(), 1., |ui, rect| {
        source.record(ui, rect, |ui| {
            let uv = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
            ui.painter()
                .image(TextureId::User(52), rect, uv, Color32::WHITE);
        });
        let fill = [ClippedShape {
            clip_rect: rect,
            shape: Shape::rect_filled(rect, 0, Color32::RED),
        }];
        let center = |pipeline: BackdropPipeline<'_>| {
            source
                .sample(ui, rect, &effects, |sample| {
                    let region = sample.render_region(&pipeline, |_| panic!("discarded input"))?;
                    Some(region.image[(24, 24)])
                })
                .unwrap()
        };
        assert_eq!(
            center(BackdropPipeline {
                content: &fill,
                content_blend: BlurBlendMode::Src,
                ..Default::default()
            }),
            Color32::RED
        );
        assert_eq!(
            center(BackdropPipeline {
                content_blend: BlurBlendMode::DstIn,
                front: &fill,
                ..Default::default()
            }),
            Color32::RED
        );
        assert_eq!(
            center(BackdropPipeline {
                front: &fill,
                mask: Some(&[]),
                ..Default::default()
            }),
            Color32::TRANSPARENT
        );
    });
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
fn blend_modes_match_reference_values_on_translucent_inputs() {
    use BlurBlendMode::*;
    // Independent double-precision evaluation of the Miuix shader with
    // straight source (215, 63, 142, 172) and premultiplied destination.
    let backdrop = Color32::from_rgba_premultiplied(17, 70, 113, 160);
    let cases = [
        (Clear, 0, [0, 0, 0, 0]),
        (Src, 1, [145, 42, 96, 172]),
        (Dst, 2, [17, 70, 113, 160]),
        (SrcOver, 3, [151, 65, 133, 224]),
        (DstOver, 4, [71, 86, 149, 224]),
        (SrcIn, 5, [91, 27, 60, 108]),
        (DstIn, 6, [11, 47, 76, 108]),
        (SrcOut, 7, [54, 16, 36, 64]),
        (DstOut, 8, [6, 23, 37, 52]),
        (SrcAtop, 9, [97, 49, 97, 160]),
        (DstAtop, 10, [65, 63, 112, 172]),
        (Xor, 11, [60, 39, 72, 116]),
        (Plus, 12, [162, 112, 209, 255]),
        (Modulate, 13, [10, 12, 42, 108]),
        (Screen, 14, [152, 101, 166, 224]),
        (Overlay, 15, [79, 62, 152, 224]),
        (Darken, 16, [71, 65, 133, 224]),
        (Lighten, 17, [151, 86, 149, 224]),
        (ColorDodge, 18, [133, 101, 180, 224]),
        (ColorBurn, 19, [60, 39, 123, 224]),
        (HardLight, 20, [137, 62, 152, 224]),
        (SoftLight, 21, [86, 72, 150, 224]),
        (Difference, 22, [139, 59, 89, 224]),
        (Exclusion, 23, [143, 89, 124, 224]),
        (Multiply, 24, [69, 50, 115, 224]),
        (Hue, 25, [141, 55, 123, 224]),
        (Saturation, 26, [71, 86, 148, 224]),
        (Color, 27, [141, 55, 123, 224]),
        (Luminosity, 28, [81, 96, 159, 224]),
        (LinearLight, 100, [91, 23, 125, 160]),
        (LinearLightWithGreyscale, 101, [44, 53, 118, 160]),
        (MiDifference, 102, [85, 43, 53, 160]),
        (LabLightenWithGreyscale, 103, [40, 86, 130, 160]),
        (LabDarkenWithGreyscale, 105, [6, 64, 107, 160]),
        (Lab, 106, [36, 82, 126, 160]),
        (LinearLightLab, 107, [159, 32, 185, 224]),
        (MiColorDodge, 118, [79, 85, 145, 160]),
        (MiColorBurn, 119, [6, 23, 88, 160]),
        (PlusDarker, 120, [31, 0, 59, 224]),
        (PlusLighter, 121, [162, 112, 209, 224]),
        (AlphaBlend, 200, [38, 20, 38, 160]),
        (MiSaturation, 201, [47, 64, 78, 160]),
        (MiBrightness, 202, [34, 87, 130, 160]),
        (MiLuminance, 203, [17, 70, 113, 160]),
    ];
    for (mode, id, expected) in cases {
        assert_eq!(mode as u8, id);
        let colors = BlurColors::new([BlendColorEntry::from_argb(0xacd73f8e, mode)])
            .with_controls(0.25, 1., 0.);
        let mut image = ColorImage::filled([1, 1], backdrop);
        BackdropEffects::new()
            .blend_colors(colors)
            .apply(&mut image, 1.);
        let actual = image[(0, 0)].to_array();
        assert!(
            actual
                .into_iter()
                .zip(expected)
                .all(|(a, b)| a.abs_diff(b) <= 1),
            "{mode:?} produced {actual:?}, expected {expected:?}"
        );
    }
}

#[test]
fn linear_light_retains_overbright_and_negative_channels_for_the_next_layer() {
    use BlurBlendMode::*;
    // MiBrightness takes white to 2, or black to -1. The burn branch only
    // bounds the low end, the dodge branch only the high end. SrcOver then
    // brings those intermediate values back into the displayable range.
    for (pixel, brightness, linear, top, expected) in [
        (Color32::WHITE, 1., 0xff404040, 0x80000000, 191),
        (Color32::BLACK, -1., 0xffbfbfbf, 0x80ffffff, 64),
    ] {
        let colors = BlurColors::new([
            BlendColorEntry::new(Color32::WHITE, MiBrightness),
            BlendColorEntry::from_argb(linear, LinearLight),
            BlendColorEntry::from_argb(top, SrcOver),
        ])
        .with_controls(brightness, 1., 1.);
        let mut image = ColorImage::filled([1, 1], pixel);
        BackdropEffects::new()
            .blend_colors(colors)
            .apply(&mut image, 1.);
        assert_eq!(image[(0, 0)], Color32::from_gray(expected));
    }
}

#[test]
fn soft_light_guards_the_squared_destination_alpha_inside_the_layer_stack() {
    // White SoftLight on a masked black backdrop takes the second branch
    // of Shaders.kt: da²·(1-da)/(da²+1e-8). The mask must stay in float.
    for (alpha, expected) in [(1, 6), (2, 70), (3, 168)] {
        let mask = Color32::from_black_alpha(alpha);
        let colors = BlurColors::new([
            BlendColorEntry::new(mask, BlurBlendMode::DstIn),
            BlendColorEntry::new(Color32::WHITE, BlurBlendMode::SoftLight),
        ]);
        let mut image = ColorImage::filled([1, 1], mask);
        BackdropEffects::new()
            .blend_colors(colors)
            .apply(&mut image, 1.);
        assert_eq!(image[(0, 0)], Color32::from_gray(expected));
    }
}

#[test]
fn texture_colors_reuse_glass_layers_and_only_consume_eight_entries() {
    let glass = crate::GlassMaterial::pured_thin_glass(true);
    let colors = BlurColors::from(glass);
    assert!(
        colors
            .layers()
            .iter()
            .map(|l| l.srgba)
            .eq(glass.layers().map(|l| l.srgba))
    );
    assert_eq!(colors.layers()[0].mode, BlurBlendMode::PlusDarker);
    assert_eq!(colors.layers()[1].mode, BlurBlendMode::Luminosity);
    assert_eq!(colors.layers()[2].mode, BlurBlendMode::Overlay);
    let effects = BackdropEffects::new().texture_blur(
        vec2(-1., 101.),
        BlurDefaults::NOISE_COEFFICIENT,
        glass,
    );
    assert_eq!(
        effects.noise_coefficient(),
        crate::GlassMaterialRequest::DEFAULT_NOISE_COEFFICIENT
    );
    assert_eq!(
        effects.passes(),
        &[
            BackdropEffect::Blur {
                radius: vec2(0., 100.),
                gradient: None
            },
            BackdropEffect::BlendColors(colors),
        ]
    );
    let layers = (0..9).map(|i| {
        assert!(i < 8, "trailing layers must not be read");
        BlendColorEntry::from(Color32::from_gray(i))
    });
    let capped = BlurColors::new(layers);
    assert_eq!(capped.layers().len(), 8);
    let mut image = ColorImage::filled([1, 1], Color32::BLACK);
    BackdropEffects::new()
        .blend_colors(capped)
        .apply(&mut image, 1.);
    assert_eq!(image[(0, 0)], Color32::from_gray(7));
}

#[test]
fn progressive_blending_mixes_the_completed_stack_once() {
    let colors = BlurColors::new([
        BlendColorEntry::from(Color32::RED),
        BlendColorEntry::new(Color32::RED, BlurBlendMode::Difference),
    ]);
    let mut image = ColorImage::filled([3, 1], Color32::WHITE);
    BackdropEffects::new()
        .progressive_texture_blur(
            Vec2::ZERO,
            ProgressiveBlur::LEFT,
            BlurDefaults::PROGRESSIVE_NOISE_COEFFICIENT,
            colors,
        )
        .apply(&mut image, 1.);
    assert_eq!(image[(1, 0)], Color32::from_gray(128));
    assert!(image[(0, 0)].r() < image[(1, 0)].r());
    assert!(image[(1, 0)].r() < image[(2, 0)].r());

    // An empty blend is a no-op. Multiple post passes retain their order.
    let clear = BlendColorEntry::new(Color32::TRANSPARENT, BlurBlendMode::Clear);
    BackdropEffects::new()
        .progressive_blur(Vec2::ZERO, ProgressiveBlur::LEFT)
        .blend_colors(BlurColors::default())
        .blend_colors(BlurColors::new([clear]))
        .blend_colors(BlurColors::new([Color32::BLUE.into()]))
        .apply(&mut image, 1.);
    assert!(image.pixels.iter().all(|p| *p == Color32::BLUE));
}

#[test]
fn progressive_blend_falls_back_to_ordered_flat_passes_when_another_effect_follows() {
    let clear = BlurColors::new([BlendColorEntry::new(
        Color32::TRANSPARENT,
        BlurBlendMode::Clear,
    )]);
    let dst = BlurColors::new([BlendColorEntry::new(Color32::WHITE, BlurBlendMode::Dst)]);
    let ramp = BackdropEffects::new()
        .progressive_blur(Vec2::splat(4.), ProgressiveBlur::LEFT)
        .blend_colors(BlurColors::default())
        .blend_colors(clear);
    let mut single = ColorImage::filled([9, 7], Color32::WHITE);
    ramp.apply(&mut single, 1.);
    assert_eq!(single[(4, 3)].to_array(), [128; 4]);
    for chain in [
        ramp.clone().blend_colors(dst),
        ramp.color_controls(0., 1., 0.),
    ] {
        let mut image = ColorImage::filled([9, 7], Color32::WHITE);
        chain.apply(&mut image, 1.);
        // Dst and desaturation both preserve alpha and expose any residual
        // coverage left by an incorrectly ramped Clear.
        assert!(image.pixels.iter().all(|p| *p == Color32::TRANSPARENT));
    }
}

#[test]
fn zero_radius_progressive_tint_recovers_translucent_backdrop_like_a_src_over_layer() {
    let ramp = BackdropEffects::new().progressive_blur(Vec2::ZERO, ProgressiveBlur::LEFT);
    for chain in [
        ramp.clone().tint(Color32::WHITE),
        ramp.blend_colors(BlurColors::new([Color32::WHITE.into()])),
    ] {
        let mut image = ColorImage::filled([1, 1], Color32::from_rgba_premultiplied(32, 0, 0, 128));
        chain.apply(&mut image, 1.);
        assert_eq!(image[(0, 0)].to_array(), [159, 128, 128, 255]);
    }
}

#[test]
fn progressive_tint_does_not_turn_faint_outer_taps_opaque() {
    // The final tap at x=9 has coverage 0.803 / 255, below Shaders.kt's
    // 0.0039 cutoff. Quantizing to 1 / 255 before the tint would recover a
    // fully opaque white pixel instead of adding the half-strength tint.
    let tint = Color32::from_black_alpha(8);
    let blur = BackdropEffects::new().progressive_blur(vec2(8., 0.), ProgressiveBlur::TOP);
    for chain in [
        blur.clone().tint(tint),
        blur.blend_colors(BlurColors::new([tint.into()])),
    ] {
        let mut image = ColorImage::filled([11, 1], Color32::TRANSPARENT);
        image[(5, 0)] = Color32::WHITE;
        chain.apply(&mut image, 1.);
        assert_eq!(image[(5, 0)], Color32::from_gray(251));
        assert_eq!(image[(9, 0)].to_array(), [1, 1, 1, 5]);
        assert_eq!(image[(1, 0)], image[(9, 0)]);
        assert_eq!(image[(10, 0)], Color32::from_black_alpha(4));
    }
}

#[test]
fn backdrop_texture_sizes_cover_fractional_extents_with_safe_tap_centers() {
    let record = |extent, scale| level::RecordingSize::new(extent, Vec2::splat(scale), Vec2::ZERO);
    for (extent, scale, size, covered) in [
        (vec2(1220., 900.), 16., [77, 57], [76, 56]),
        (vec2(1175., 420.), 16., [74, 27], [73, 26]),
        (vec2(1206., 1206.), 16., [76, 76], [75, 75]),
        (vec2(1220., 900.), 9.513657, [129, 95], [128, 94]),
        (vec2(100.25, 200.5), 1., [101, 201], [100, 200]),
        (vec2(1200.25, 1200.25), 16., [76, 76], [75, 75]),
        (vec2(1200., 1440.), 16., [75, 90], [75, 90]),
        (vec2(1280., 1080.), 16., [80, 68], [80, 67]),
        (vec2(0., 4.), 16., [1, 1], [1, 1]),
    ] {
        let layer = record(extent, scale);
        assert_eq!((layer.size, layer.covered), (size, covered));
    }
    for scale in [1., 1.6817929, 4., 8., 9.513657, 16.] {
        for width in [
            1080., 1170., 1175., 1200., 1206., 1220., 1260., 1280., 1440.,
        ] {
            let layer = record(Vec2::splat(width), scale);
            assert!(layer.size[0] as f32 * scale >= width);
            assert!((1..=layer.size[0]).contains(&layer.covered[0]));
            assert!(layer.covered[0] as f32 * scale <= width + 1e-3);
        }
    }
    assert_eq!(covered_texels(1220., 16., 64), 64);
}

#[test]
fn screen_texture_and_pending_crop_retain_the_same_fractional_edge() {
    frame(&Context::default(), 1., |ui, rect| {
        let view = Rect::from_min_size(rect.min, vec2(32.25, 24.25));
        let source = LayerBackdrop::new(Id::new("fractional-screen")).background(Color32::BLUE);
        source.record(ui, view, |_| {});
        source
            .sample(ui, view, &BackdropEffects::new(), |sample| {
                let sample = BackdropSample {
                    screen_rect: view,
                    ..sample
                };
                let screen = sample.image()?;
                assert_eq!(screen.size, [33, 25]);
                assert_ne!(screen[(32, 24)], Color32::TRANSPARENT);
                assert_eq!(screen[(32, 24)], screen[(31, 23)]);
                let pending = sample.pending_image_with(|_| None)?;
                let finished = pending.finish(|region, origin, extent| {
                    assert_eq!(origin, Pos2::ZERO);
                    assert_eq!(extent, view.size());
                    assert_eq!(region.size, [33, 25]);
                });
                assert_eq!(finished, screen);
                Some(())
            })
            .unwrap();
    });
}

#[test]
fn rounded_viewport_scissors_and_screen_textures_agree_on_partial_source_cells() {
    frame(&Context::default(), 1., |ui, rect| {
        let view = Rect::from_min_size(rect.min, vec2(47.75, 31.75));
        let source = LayerBackdrop::new(Id::new("fractional-source")).background(Color32::BLACK);
        source.record(ui, view, |ui| {
            ui.painter()
                .rect_filled(view.with_min_x(view.left() + 41.), 0, Color32::WHITE);
        });
        let full = ProgressiveBlur {
            start_fraction: 1.,
            end_fraction: 2.,
            ..ProgressiveBlur::TOP
        };
        for effects in [
            BackdropEffects::new().blur(Vec2::splat(100.)),
            BackdropEffects::new().progressive_blur(Vec2::splat(80.), full),
        ] {
            source
                .sample(ui, view, &effects, |sample| {
                    let screen = sample.image()?;
                    let region = sample.render_region(&BackdropPipeline::default(), |_| None)?;
                    assert_eq!(region.image.size, [48, 32]);
                    assert_eq!(region.image[(47, 31)], Color32::BLACK);
                    for y in 0..32 {
                        for x in 0..48 {
                            assert_eq!(screen[(x, y)], region.image[(x, y)]);
                        }
                    }
                    Some(())
                })
                .unwrap();
        }
    });
}

#[test]
fn ordinary_blur_allocates_the_tail_but_never_reads_its_partial_box() {
    for (size, extent, [width, height], expected) in [
        ([33, 17], vec2(33., 17.), [32, 16], [3, 2]),
        // Rounding the input to 48x32 first would admit a white third
        // column and a white second row into both Gaussian passes.
        ([48, 32], vec2(47.25, 31.75), [32, 16], [3, 2]),
        // Even the fallback single box must stay inside the source.
        ([15, 15], vec2(14.25, 14.25), [14, 14], [1, 1]),
    ] {
        let mut image = ColorImage::filled(size, Color32::WHITE);
        for row in image.pixels.chunks_exact_mut(size[0]).take(height) {
            row[..width].fill(Color32::BLACK);
        }
        let mut seen = false;
        blur_image_with(&mut image, Vec2::splat(100.), 0., extent, |layer, scale| {
            assert_eq!(scale, 16.);
            assert_eq!(layer.size, expected);
            assert!(layer.pixels.iter().all(|p| *p == Color32::BLACK));
            seen = true;
        });
        assert!(seen);
        assert!(image.pixels.iter().all(|p| *p == Color32::BLACK));
    }
}

#[test]
fn both_blur_axes_clamp_the_center_even_on_the_clear_end_of_a_ramp() {
    let clear = ProgressiveBlur {
        start_fraction: -1.,
        end_fraction: 0.,
        ..ProgressiveBlur::LEFT
    };
    let extent = vec2(7.75, 7.25);
    for radius in [vec2(4., 0.), vec2(0., 4.), Vec2::splat(4.)] {
        for effects in [
            BackdropEffects::new().blur(radius),
            BackdropEffects::new().progressive_blur(radius, clear),
        ] {
            let mut image = ColorImage::filled([8, 8], Color32::WHITE);
            for row in image.pixels.as_chunks_mut::<8>().0.iter_mut().take(7) {
                row[..7].fill(Color32::BLACK);
            }
            effects.apply_recording(
                &mut image,
                1.,
                Rect::from_min_size(Pos2::ZERO, extent),
                Vec2::ZERO,
                false,
                extent,
            );
            assert!(image.pixels.iter().all(|p| *p == Color32::BLACK));
        }
    }
}

#[test]
fn progressive_primary_replays_at_its_recorded_scale_after_rounding() {
    // The white box enters the 8× primary only when fully covered. The
    // vertical pass must also clamp its inactive horizontal coordinate.
    let full = ProgressiveBlur {
        start_fraction: 1.,
        end_fraction: 2.,
        ..ProgressiveBlur::TOP
    };
    let chain = BackdropEffects::new().progressive_blur(vec2(0., 80.), full);
    for width in [17, 20, 23, 24, 27, 31] {
        let mut image = ColorImage::filled([width, 8], Color32::BLACK);
        for row in image.pixels.chunks_exact_mut(width) {
            row[16..].fill(Color32::WHITE);
        }
        chain.apply(&mut image, 1.);
        if width < 24 {
            assert!(image.pixels.iter().all(|p| *p == Color32::BLACK));
            continue;
        }
        // Center x=15.5 is 7/16 of the way from x=12 to x=20.
        assert_eq!(image[(15, 4)], Color32::from_gray(112));
        assert_eq!(image[(width - 1, 4)], Color32::WHITE);
    }
}

#[test]
fn fully_clear_opaque_ramps_leave_storage_intact_but_still_honor_coverage_and_effects() {
    let clear = ProgressiveBlur {
        start_fraction: -1.,
        end_fraction: 0.,
        ..ProgressiveBlur::LEFT
    };
    let original = striped_backdrop(63, 16);
    for radius in [vec2(8., 0.), Vec2::splat(30.)] {
        let mut image = original.clone();
        let storage = image.pixels.as_ptr();
        let chain = BackdropEffects::new().progressive_blur(radius, clear);
        chain.apply(&mut image, 1.);
        assert_eq!(image.pixels.as_ptr(), storage);
        assert_eq!(image, original);
        let mut translucent =
            ColorImage::filled([63, 16], Color32::from_rgba_premultiplied(32, 0, 0, 128));
        chain.apply(&mut translucent, 1.);
        assert_eq!(translucent[(32, 8)], Color32::from_rgb(64, 0, 0));
        chain.color_controls(0.25, 1., 1.).apply(&mut image, 1.);
        assert_ne!(image, original);
    }
    // A non-SrcOver consumer composites a single layer. The clear end must
    // remain on the 4x primary, with no independent sharp-band replay.
    let mut isolated = striped_backdrop(64, 16);
    BackdropEffects::new()
        .progressive_blur(Vec2::splat(30.), clear)
        .apply_tile(
            &mut isolated,
            1.,
            Rect::from_min_size(Pos2::ZERO, vec2(64., 16.)),
            Vec2::ZERO,
            false,
        );
    assert!(
        isolated
            .pixels
            .iter()
            .all(|p| *p == Color32::from_gray(128))
    );
}

#[test]
fn progressive_bridge_replays_only_a_single_src_over_tint() {
    let sample = |mode| {
        let mut image = ColorImage::filled([400, 32], Color32::WHITE);
        let colors = BlurColors::new([BlendColorEntry::new(Color32::BLACK, mode)]);
        BackdropEffects::new()
            .progressive_texture_blur(Vec2::splat(30.), ProgressiveBlur::LEFT, 0., colors)
            .apply(&mut image, 1.);
        assert_eq!(image[(0, 16)], Color32::BLACK);
        image[(300, 16)]
    };
    // sigma 13.5 selects the 4× primary and a 2× overlay starting at 0.60.
    // At x=300.5 smoothRaw is 0.845, so the overlay fully covers the base.
    assert_eq!(sample(BlurBlendMode::Src), Color32::WHITE);
    let inline = sample(BlurBlendMode::SrcOver);
    assert!(inline.r().abs_diff(216) <= 1);
    assert_eq!(inline, Color32::from_gray(inline.r()));
}

fn striped_backdrop(w: usize, h: usize) -> ColorImage {
    let mut image = ColorImage::filled([w, h], Color32::BLACK);
    for row in image.pixels.chunks_exact_mut(w) {
        for pixel in row.iter_mut().skip(1).step_by(2) {
            *pixel = Color32::WHITE;
        }
    }
    image
}

#[test]
fn ordinary_controls_run_on_the_recorded_level_and_tint_precedes_quantization() {
    // At 4x the black/white stripes average to 128. Brightening the
    // recording yields 169, whereas brightening before recording yields 192.
    let mut stripes = striped_backdrop(64, 8);
    BackdropEffects::new()
        .texture_blur(
            Vec2::splat(22.),
            0.,
            BlurColors::default().with_controls(0.25, 1., 1.),
        )
        .apply(&mut stripes, 1.);
    assert!(stripes.pixels.iter().all(|p| *p == Color32::from_gray(169)));

    // Sigma 1.8 gives a center weight of 56.58 / 255. Applying the black
    // tint to that sample yields 42.38, but rounding to 57 first gives 43.
    for radius in [vec2(4., 0.), vec2(0., 4.)] {
        let mut image = ColorImage::filled([17, 17], Color32::BLACK);
        image[(8, 8)] = Color32::WHITE;
        let colors = BlurColors::new([Color32::from_black_alpha(64).into()]);
        BackdropEffects::new()
            .texture_blur(radius, 0., colors)
            .apply(&mut image, 1.);
        assert_eq!(image[(8, 8)], Color32::from_gray(42));
    }
}

#[test]
fn downscaled_noise_skips_subtle_dither_and_replays_visible_grain_once() {
    let full = ProgressiveBlur {
        start_fraction: 1.,
        end_fraction: 2.,
        ..ProgressiveBlur::TOP
    };
    let source = ColorImage::filled([64, 16], Color32::from_gray(128));
    let render = |chain: &BackdropEffects, noise| {
        let mut image = source.clone();
        chain.clone().noise_dither(noise).apply(&mut image, 1.);
        image
    };
    let grain = render(&BackdropEffects::new(), 0.08);
    assert_ne!(grain, source);
    for effect in [
        BackdropEffects::new().blur(Vec2::splat(22.)),
        BackdropEffects::new().progressive_blur(Vec2::splat(22.), full),
    ] {
        assert_eq!(render(&effect, 0.005), source);
        assert_eq!(render(&effect, 0.08), grain);
    }
    for effect in [
        BackdropEffects::new().blur(Vec2::splat(4.)),
        BackdropEffects::new().progressive_blur(Vec2::splat(4.), full),
    ] {
        let subtle = render(&effect, 0.005);
        assert_ne!(subtle, source);
        assert!(
            subtle
                .pixels
                .iter()
                .all(|p| p.r() == p.g() && p.g() == p.b())
        );
    }

    // The budget is measured on the whole consumer even when only a small
    // tile is recorded. An ordinary stack falls back to level-space noise,
    // while a downscaled progressive stack skips the oversized grain layer.
    let panel = Rect::from_min_size(Pos2::ZERO, vec2(4097., 16.));
    let mut image = source.clone();
    BackdropEffects::new()
        .progressive_blur(Vec2::splat(22.), full)
        .noise_dither(0.08)
        .apply_region(&mut image, 1., panel);
    assert_eq!(image, source);
    BackdropEffects::new()
        .blur(Vec2::splat(22.))
        .noise_dither(0.08)
        .apply_region(&mut image, 1., panel);
    assert_ne!(image, grain);
    assert_ne!(image, source);
}

#[test]
fn custom_pass_reads_a_completed_blur_before_the_final_tint() {
    let blur = BackdropEffects::new().blur(vec2(3., 0.));
    let tint = BackdropEffects::new().tint(Color32::from_rgba_unmultiplied(255, 0, 0, 96));
    let mut image = striped_backdrop(16, 2);
    let mut expected = image.clone();
    blur.apply(&mut expected, 1.);
    let blurred = expected.clone();
    for y in 0..2 {
        for x in 0..16_usize {
            let value = blurred[(x.saturating_sub(1), y)].r();
            expected[(x, y)] = Color32::from_rgb(0, value, 0);
        }
    }
    tint.apply(&mut expected, 1.);
    blur.effect(vec2(1., 0.), |p| {
        Color32::from_rgb(0, p.sample(-1, 0).r(), 0)
    })
    .then(tint)
    .apply(&mut image, 1.);
    assert_eq!(image, expected);
}

#[test]
fn custom_radii_round_per_pass_then_add_and_clamp_on_both_edges() {
    let chain = BackdropEffects::new()
        .effect(vec2(1.1, f32::NAN), |p| p.sample(i32::MIN, i32::MAX))
        .effect(vec2(0.1, -2.), |p| p.sample(i32::MAX, i32::MIN));
    assert_eq!(chain.plan().padding(2.), vec2(4., 0.));
    let mut image = ColorImage::filled([8, 2], Color32::BLACK);
    for (i, c) in image.pixels.iter_mut().enumerate() {
        *c = Color32::from_gray(i as u8);
    }
    let original = image.clone();
    chain.apply(&mut image, f32::NAN);
    assert_eq!(image, original);
    chain.apply(&mut image, 2.);
    for y in 0..2 {
        for x in 0..8_usize {
            let from = (x + 1).min(7).saturating_sub(3);
            assert_eq!(image[(x, y)], original[(from, y)]);
        }
    }
}

#[test]
fn pointwise_custom_passes_visit_only_the_scissored_pixels_once_per_pass() {
    let source = LayerBackdrop::new(Id::new("custom-pointwise")).background(Color32::BLACK);
    let mut clip = BackdropClip::new(crate::GlassShape::RECTANGLE);
    frame(&Context::default(), 2., |ui, rect| {
        source.record(ui, rect, |_| {});
        let first = std::cell::Cell::new(0_usize);
        let second = std::cell::Cell::new(0_usize);
        let chain = BackdropEffects::new()
            .effect(Vec2::ZERO, |p| {
                first.set(first.get() + 1);
                Color32::from_rgb(p.position.x as u8, p.position.y as u8, 0)
            })
            .effect(Vec2::ZERO, |p| {
                second.set(second.get() + 1);
                p.sample(i32::MIN, i32::MAX)
            });
        let pipeline = BackdropPipeline {
            clip_rect: Rect::from_min_size(rect.min + vec2(3., 4.), vec2(4., 3.)),
            ..Default::default()
        };
        let tile = clip
            .render_chain(ui, &source, rect, &chain, &pipeline, |_| None)
            .unwrap();
        assert_eq!(tile.image.size, [8, 6]);
        assert_eq!((first.get(), second.get()), (48, 48));
        assert_eq!(tile.image[(0, 0)], Color32::from_rgb(6, 8, 0));
        assert_eq!(tile.image[(7, 5)], Color32::from_rgb(13, 13, 0));
    });
}

#[test]
fn custom_chain_uses_the_source_outside_the_scissor_and_clamps_at_the_recording() {
    let source = LayerBackdrop::new(Id::new("custom-source")).background(Color32::BLACK);
    let mut clip = BackdropClip::new(crate::GlassShape::RECTANGLE);
    frame(&Context::default(), 2., |ui, rect| {
        let recording = rect.shrink(4.);
        source.record(ui, recording, |ui| {
            let edge = Rect::from_min_size(recording.min, vec2(2., recording.height()));
            ui.painter().rect_filled(edge, 0, Color32::RED);
        });
        let chain = BackdropEffects::new()
            .effect(vec2(2., 0.), |p| p.sample(-4, 0))
            .effect(vec2(3., 0.), |p| p.sample(-6, 0));
        let pipeline = BackdropPipeline {
            clip_rect: Rect::from_min_size(rect.min + vec2(3., 20.), vec2(12., 4.)),
            ..Default::default()
        };
        let tile = clip
            .render_chain(ui, &source, rect, &chain, &pipeline, |_| None)
            .unwrap();
        assert_eq!(tile.image.size, [24, 8]);
        assert_eq!(tile.image[(0, 4)], Color32::TRANSPARENT);
        assert_eq!(tile.image[(2, 4)], Color32::RED);
        assert_eq!(tile.image[(14, 4)], Color32::RED);
        assert_eq!(tile.image[(19, 4)], Color32::BLACK);
        // The red strip is entirely outside this scissor. Both custom
        // passes must contribute to the requested left padding.
        let narrow = BackdropPipeline {
            clip_rect: Rect::from_min_size(rect.min + vec2(10., 20.), vec2(3., 4.)),
            ..pipeline
        };
        let crop = clip
            .render_chain(ui, &source, rect, &chain, &narrow, |_| None)
            .unwrap();
        assert_eq!(crop.image[(0, 4)], Color32::RED);
        assert_eq!(crop.image[(5, 4)], Color32::BLACK);
        let hidden = BackdropPipeline {
            mask: Some(&[]),
            ..pipeline
        };
        let skip = BackdropEffects::new().effect(Vec2::ZERO, |_| panic!("masked"));
        let image = clip
            .render_chain(ui, &source, rect, &skip, &hidden, |_| None)
            .unwrap()
            .image;
        assert!(image.pixels.iter().all(|c| *c == Color32::TRANSPARENT));
    });
}

#[test]
fn custom_tiles_keep_the_full_coordinates_and_the_later_blur_phase() {
    let source = LayerBackdrop::new(Id::new("custom-tile")).background(Color32::BLACK);
    let mut clip = BackdropClip::new(crate::GlassShape::RECTANGLE);
    frame(&Context::default(), 4., |ui, rect| {
        source.record(ui, rect, |ui| {
            for x in (0..48).step_by(3) {
                let stripe = Rect::from_min_size(rect.min + vec2(x as f32, 0.), vec2(1., 48.));
                ui.painter().rect_filled(stripe, 0, Color32::WHITE);
            }
        });
        let panel = rect.shrink2(vec2(0., 22.));
        let chain = BackdropEffects::new()
            .effect(vec2(2., 0.), |p| p.sample(-8, 0))
            .then(BackdropEffects::new().blur(vec2(2., 0.)))
            .effect(vec2(0., 1.), |p| {
                assert_eq!(p.pixels_per_point, 4.);
                assert_eq!(p.size, vec2(192., 16.));
                Color32::from_rgb(p.sample(0, -4).r(), p.position.x as u8, p.position.y as u8)
            });
        let mut render = |clip_rect| {
            let pipeline = BackdropPipeline {
                clip_rect,
                ..Default::default()
            };
            clip.render_chain(ui, &source, panel, &chain, &pipeline, |_| None)
                .unwrap()
                .image
        };
        let full = render(panel);
        for start in [73, 89] {
            let tile = render(Rect::from_min_size(
                panel.min + vec2(start as f32 / 4., 1.),
                vec2(4., 2.),
            ));
            assert_eq!(tile.size, [16, 8]);
            for y in 0..8 {
                for x in 0..16 {
                    assert_eq!(tile[(x, y)], full[(start + x, 4 + y)]);
                    assert_eq!(tile[(x, y)].g(), (start + x) as u8);
                }
            }
        }
    });
}

#[test]
fn downsampled_tiles_keep_the_full_recording_phase_and_neighbouring_texels() {
    let source = LayerBackdrop::new(Id::new("tile-phase")).background(Color32::BLACK);
    frame(&Context::default(), 4., |ui, rect| {
        source.record(ui, rect, |ui| {
            for x in (0..48).step_by(3) {
                let stripe = Rect::from_min_size(rect.min + vec2(x as f32, 0.), vec2(1., 48.));
                ui.painter().rect_filled(stripe, 0, Color32::WHITE);
            }
        });
        let panel = rect.shrink2(vec2(0., 22.));
        let pipeline = BackdropPipeline {
            clip_rect: Rect::from_min_size(panel.min + vec2(22.25, 1.), vec2(4., 2.)),
            ..Default::default()
        };
        for effects in [
            BackdropEffects::new().blur(vec2(2., 0.)),
            BackdropEffects::new().progressive_blur(vec2(4., 0.), ProgressiveBlur::LEFT),
            BackdropEffects::new().blur(vec2(1., 0.)).noise_dither(0.08),
        ] {
            source
                .sample(ui, panel, &effects, |sample| {
                    let full = sample.render_region(&BackdropPipeline::default(), |_| None)?;
                    let tile = sample.render_region(&pipeline, |_| None)?;
                    assert_eq!(tile.image.size, [16, 8]);
                    for y in 0..8 {
                        for x in 0..16 {
                            assert_eq!(tile.image[(x, y)], full.image[(89 + x, 4 + y)]);
                        }
                    }
                    Some(())
                })
                .unwrap();
        }
    });
}

#[test]
fn progressive_pre_controls_operate_on_each_level_and_use_the_unclipped_ramp() {
    let chain = BackdropEffects::new()
        .color_controls(0.25, 1., 1.)
        .progressive_blur(
            Vec2::splat(30.),
            ProgressiveBlur {
                end_fraction: 0.7,
                ..ProgressiveBlur::LEFT
            },
        );
    let mut image = striped_backdrop(96, 24);
    chain.apply(&mut image, 1.);
    // The coarse box filter averages to 128 before the nonlinear brightness
    // operation. Brightening the full-resolution stripes first would give 192.
    assert_eq!(image[(2, 12)], Color32::from_gray(169));
    assert_eq!(image[(86, 12)], Color32::from_gray(128));
    assert_eq!(image[(87, 12)], Color32::WHITE);

    // A small odd-sized crop covering only the clear end must not restart
    // the gradient from zero at the first visible column.
    let mut crop = striped_backdrop(31, 11);
    let rect = Rect::from_min_size(pos2(-105., -4.), vec2(136., 16.));
    chain.apply_region(&mut crop, 1., rect);
    for row in crop.pixels.as_chunks::<31>().0 {
        for (i, &color) in row.iter().enumerate() {
            let expected = if i % 2 == 0 {
                Color32::from_gray(128)
            } else {
                Color32::WHITE
            };
            assert_eq!(color, expected);
        }
    }
}

#[test]
fn progressive_levels_recover_pixel_detail_at_the_clear_end_in_both_directions() {
    let stripes = striped_backdrop(96, 16);
    // Include the dense, small-radius path where a mask replaces the 1× loop.
    for (density, radius) in [(1., 10.), (4., 3.), (1., 30.), (1., 80.), (3., 100.)] {
        for (direction, clear, blurred) in [
            (ProgressiveBlur::LEFT, 86, 2),
            (ProgressiveBlur::RIGHT, 2, 86),
        ] {
            let mut image = stripes.clone();
            let band = ProgressiveBlur {
                start_fraction: 0.2,
                end_fraction: 0.8,
                ..direction
            };
            BackdropEffects::new()
                .progressive_blur(Vec2::splat(radius), band)
                .apply(&mut image, density);
            assert_eq!(image[(blurred, 8)], Color32::from_gray(128));
            assert_eq!(image[(clear, 8)], Color32::BLACK);
            assert_eq!(image[(clear + 1, 8)], Color32::WHITE);
        }
    }
}

#[test]
fn texture_controls_precede_blur_and_empty_layers_leave_the_controls_active() {
    let mut colors = BlurColors::default().with_controls(0.25, 1., 1.);
    colors.contrast = f32::NAN;
    let effects = BackdropEffects::new().texture_blur(Vec2::splat(4.), 0., colors);
    assert!(matches!(
        effects.passes(),
        [
            BackdropEffect::ColorControls {
                brightness: 0.25,
                contrast: 1.,
                saturation: 1.
            },
            BackdropEffect::Blur { .. }
        ]
    ));
    let mut image = ColorImage::filled([2, 2], Color32::BLACK);
    effects.apply(&mut image, 1.);
    assert!(image.pixels.iter().all(|p| *p == Color32::from_gray(128)));
}

#[test]
fn foreground_logo_uses_the_full_ordered_blend_before_quantization() {
    use BlurBlendMode::*;
    // BlurSection.kt uses different three-layer foreground palettes per theme.
    for (argb, mode, expected) in [
        (
            [0xcc4a4a4a, 0xff4f4f4f, 0xff1af200],
            ColorBurn,
            [28, 28, 28],
        ),
        (
            [0xe6a1a1a1, 0x4de6e6e6, 0xff1af500],
            ColorDodge,
            [182, 238, 242],
        ),
    ] {
        let colors = BlurColors::new([
            BlendColorEntry::from_argb(argb[0], mode),
            BlendColorEntry::from_argb(argb[1], LinearLight),
            BlendColorEntry::from_argb(argb[2], Lab),
        ]);
        let mut image = ColorImage::filled([1, 1], Color32::from_rgb(64, 128, 192));
        BackdropEffects::new()
            .blend_colors(colors)
            .apply(&mut image, 1.);
        let actual = image[(0, 0)].to_array();
        assert!(
            actual
                .into_iter()
                .zip(expected)
                .all(|(a, b)| a.abs_diff(b) <= 1)
        );
    }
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
        // The scissor cannot remove the white source texels that contribute
        // to the first dark column of this tile.
        let pipeline = BackdropPipeline {
            clip_rect: Rect::from_min_size(panel.min, vec2(3., 48.)),
            ..Default::default()
        };
        let tile = source
            .sample(ui, rect, &effects, |s| s.render_region(&pipeline, |_| None))
            .unwrap();
        assert_eq!(tile.image.size, [3, 48]);
        assert!(tile.image[(0, 24)].r() > 0);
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
fn font_atlas_is_rendered_and_recordings_omit_gpu_callbacks() {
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
        let right_image = source.sample(ui, right, &effects, |s| s.image()).unwrap();
        assert!(
            right_image
                .pixels
                .iter()
                .all(|pixel| *pixel == Color32::TRANSPARENT)
        );
        let adjacent = Rect::from_min_max(rect.min, right.left_bottom());
        let tint = BackdropEffects::new()
            .progressive_blur(Vec2::ZERO, ProgressiveBlur::LEFT)
            .tint(Color32::BLUE);
        assert!(source.sample(ui, adjacent, &tint, |s| s.image()).is_some());
        let spatial = BackdropEffects::new().blur(vec2(2., 0.));
        assert!(
            source
                .sample(ui, adjacent, &spatial, |s| s.image())
                .is_some()
        );
        let host = source
            .sample(ui, right, &effects, |s| Some(s.primitives()))
            .unwrap();
        assert!(
            host.iter()
                .all(|p| !matches!(p.primitive, egui::epaint::Primitive::Callback(_)))
        );
        assert!(
            host.iter()
                .any(|p| matches!(p.primitive, egui::epaint::Primitive::Mesh(_)))
        );
    });
}

#[test]
fn isolated_children_blend_once_before_the_front_and_the_final_shape_clip() {
    let red = Color32::from_rgba_unmultiplied(255, 0, 0, 128);
    let half = Color32::from_white_alpha(128);
    let source = LayerBackdrop::new(Id::new("layers")).background(red);
    frame(&Context::default(), 1., |ui, rect| {
        let band = |x, w| Rect::from_min_size(rect.min + vec2(x, 0.), vec2(w, 48.));
        let fill = |bounds, color| ClippedShape {
            clip_rect: rect,
            shape: Shape::rect_filled(bounds, 0, color),
        };
        source.record(ui, band(0., 28.), |_| {});
        let mask = [fill(
            Rect::from_min_size(rect.min, vec2(48., 30.)),
            Color32::WHITE,
        )];
        let pipeline = BackdropPipeline {
            behind: &[fill(rect, Color32::BLUE)],
            surface: &[fill(band(8., 12.), Color32::GREEN)],
            content: &[fill(band(0., 24.), half), fill(band(12., 24.), half)],
            content_blend: BlurBlendMode::DstIn,
            front: &[fill(band(40., 8.), Color32::YELLOW)],
            mask: Some(&mask),
            ..Default::default()
        };
        let result = source
            .sample(ui, rect, &BackdropEffects::new(), |sample| {
                assert_eq!(sample.source_id, source.id());
                sample.render_region(&pipeline, |_| None)
            })
            .unwrap();
        assert_eq!(result.rect, rect);
        let image = result.image;
        assert_eq!(
            image[(4, 16)],
            Color32::BLUE.blend(red).gamma_multiply_u8(128)
        );
        assert_eq!(
            image[(16, 16)],
            Color32::GREEN.gamma_multiply_u8(half.blend(half).a())
        );
        assert_eq!(image[(32, 16)], Color32::BLUE.gamma_multiply_u8(128));
        assert_eq!(image[(38, 16)], Color32::TRANSPARENT);
        assert_eq!(image[(44, 16)], Color32::YELLOW);
        assert_eq!(image[(44, 40)], Color32::TRANSPARENT);
    });
}

#[test]
fn a_clipped_region_preserves_the_full_ramp_and_snaps_to_physical_pixels() {
    let source = LayerBackdrop::new(Id::new("gradient")).background(Color32::BLACK);
    let effects = BackdropEffects::new()
        .progressive_blur(Vec2::ZERO, ProgressiveBlur::LEFT)
        .tint(Color32::RED);
    frame(&Context::default(), 2., |ui, rect| {
        source.record(ui, rect, |_| {});
        let pipeline = BackdropPipeline {
            clip_rect: Rect::from_min_size(rect.min + vec2(8.15, 9.35), vec2(10., 8.)),
            ..Default::default()
        };
        let (screen, tile) = source
            .sample(ui, rect, &effects, |sample| {
                Some((sample.image()?, sample.render_region(&pipeline, |_| None)?))
            })
            .unwrap();
        assert_eq!(tile.rect.min, rect.min + vec2(8., 9.5));
        assert_eq!(tile.image.size, [20, 16]);
        assert_ne!(screen[(16, 19)], screen[(35, 19)]);
        for y in 0..16 {
            for x in 0..20 {
                assert_eq!(tile.image[(x, y)], screen[(x + 16, y + 19)]);
            }
        }
    });
}

#[test]
fn small_tiles_ignore_offscreen_resources_and_support_oversized_screens() {
    let source = LayerBackdrop::new(Id::new("tile")).background(Color32::BLUE);
    frame(&Context::default(), 1., |ui, rect| {
        source.record(ui, rect, |_| {});
        let left = Rect::from_min_size(rect.min, vec2(16., 48.));
        let right = left.translate(vec2(32., 0.));
        let content = [
            ClippedShape {
                clip_rect: left.shrink(4.),
                shape: Shape::rect_filled(rect, 0, Color32::RED),
            },
            ClippedShape {
                clip_rect: right,
                shape: Shape::Callback(egui::PaintCallback {
                    rect: right,
                    callback: Arc::new(()),
                }),
            },
        ];
        let mut pipeline = BackdropPipeline {
            clip_rect: left,
            content: &content,
            content_blend: BlurBlendMode::Src,
            ..Default::default()
        };
        source
            .sample(ui, rect, &BackdropEffects::new(), |sample| {
                let limit = sample.ctx.input(|i| i.max_texture_side) as f32;
                let sample = BackdropSample {
                    screen_rect: Rect::from_min_size(rect.min, Vec2::splat(limit + 1.)),
                    ..sample
                };
                assert!(sample.image().is_none());
                let tile = sample.render_region(&pipeline, |_| None)?;
                assert_eq!(tile.image.size, [16, 48]);
                assert_eq!(tile.image[(8, 24)], Color32::RED);
                assert_eq!(tile.image[(1, 24)], Color32::TRANSPARENT);
                pipeline.content_blend = BlurBlendMode::DstOut;
                let cutout = sample.render_region(&pipeline, |_| None)?;
                assert_eq!(cutout.image[(8, 24)], Color32::TRANSPARENT);
                assert_eq!(cutout.image[(1, 24)], Color32::BLUE);
                pipeline.clip_rect = right;
                assert!(sample.render_region(&pipeline, |_| None).is_none());
                pipeline.clip_rect = left;
                pipeline.clip_rect.min.x = f32::NAN;
                assert!(sample.render_region(&pipeline, |_| None).is_none());
                pipeline.clip_rect = left;
                pipeline.content_blend = BlurBlendMode::MiBrightness;
                assert!(sample.render_region(&pipeline, |_| None).is_none());
                Some(())
            })
            .unwrap();
    });
}
