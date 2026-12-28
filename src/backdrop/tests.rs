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
