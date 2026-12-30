// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// GlassNavigationBar.kt / GlassPanel.kt shape, lighting and input contracts.

use super::*;
use crate::material::clip::PreparedClip;
use egui::{
    CentralPanel, Context, Event, Frame, LayerId, Mesh, PointerButton, Pos2, RawInput,
    epaint::Primitive,
};
use std::sync::Arc;

const TEXTURE: TextureId = TextureId::User(7);

fn bounds() -> Rect {
    Rect::from_min_size(pos2(32., 28.), vec2(252., 54.))
}

fn draw(
    ctx: &Context,
    shape: GlassShape,
    rtl: bool,
    texture: bool,
    color: Color32,
    shadow: Option<GlassShadow>,
) -> (Vec<Arc<Mesh>>, Arc<PreparedClip>) {
    let mut clip = None;
    let mut input = RawInput {
        screen_rect: Some(bounds().expand(24.)),
        ..Default::default()
    };
    input
        .viewports
        .entry(input.viewport_id)
        .or_default()
        .native_pixels_per_point = Some(1.75);
    let out = ctx.run(input, |ctx| {
        let mut active = 0;
        let mut bar = GlassNavigationBar::new(&mut active, &["", ""])
            .shape(shape)
            .edge_stroke(EdgeStroke::big(false))
            .shadow_style(shadow);
        if texture {
            bar = bar.backdrop_texture(TEXTURE);
        }
        clip = surface(
            &ctx.layer_painter(LayerId::background()),
            bounds(),
            color,
            false,
            &bar,
            rtl,
        );
    });
    let meshes = out
        .shapes
        .into_iter()
        .map(|entry| {
            let Shape::Mesh(mesh) = entry.shape else {
                panic!("a custom face, shadow and rim must all reuse meshes");
            };
            assert!(mesh.is_valid());
            assert!(mesh.vertices.iter().all(|v| v.pos.is_finite()));
            mesh
        })
        .collect();
    (meshes, clip.unwrap())
}

#[test]
fn body_light_and_shadow_share_the_same_physical_outline() {
    let ctx = Context::default();
    let shape = GlassShape::corners(0., 9., 40., 24.).extension(1.6);
    // The end pair is within the height and the 40 point corner caps at 27.
    for (rtl, radii) in [(false, [0., 9., 27., 24.]), (true, [9., 0., 24., 27.])] {
        let path = crate::geometry::squircle_points_with_corners(bounds(), radii, 1.6);
        let (meshes, clip) = draw(
            &ctx,
            shape,
            rtl,
            true,
            Color32::WHITE,
            Some(GlassShadow::FLOAT),
        );
        let [face, shadow, rim] = meshes.as_slice() else {
            panic!("three independent passes")
        };
        let painter = ctx.layer_painter(LayerId::background());
        let expected = crate::material::backdrop(&painter, &path, TEXTURE, 1.).unwrap();
        assert_eq!(face.texture_id, TEXTURE);
        assert_eq!(face.vertices, expected.vertices);
        assert_eq!(face.indices, expected.indices);
        assert_eq!(clip.contains(bounds().left_top()), !rtl);
        assert_eq!(clip.contains(bounds().right_top()), rtl);
        let hollow = GlassShadow::FLOAT.hollow_mesh(&path, 1.75, 1.);
        assert_eq!(shadow.vertices, hollow.vertices);
        assert_eq!(shadow.indices, hollow.indices);
        let light = crate::glass_effect::lighting(
            &path,
            bounds(),
            1.75,
            1.,
            Some(EdgeStroke::big(false)),
            None,
        );
        assert_eq!(rim.vertices, light.vertices);
        assert!(rim.vertices.iter().any(|v| v.color.r() > 0));
        let (again, same_clip) = draw(
            &ctx,
            shape,
            rtl,
            true,
            Color32::RED,
            Some(GlassShadow::FLOAT),
        );
        assert!(Arc::ptr_eq(&clip, &same_clip));
        for (a, b) in meshes.iter().zip(&again) {
            assert!(Arc::ptr_eq(a, b));
        }
    }
    let (ltr, _) = draw(&ctx, shape, false, true, Color32::WHITE, None);
    let (rtl, _) = draw(&ctx, shape.absolute(), true, true, Color32::WHITE, None);
    assert_eq!(ltr.len(), 2);
    assert!(Arc::ptr_eq(&ltr[0], &rtl[0]));
    assert!(Arc::ptr_eq(&ltr[1], &rtl[1]));
}

#[test]
fn custom_solid_faces_cache_each_radius_and_color_and_keep_displaced_shadows_behind() {
    let ctx = Context::default();
    let shadow = GlassShadow {
        offset: vec2(6., 9.),
        ..GlassShadow::HIGH
    };
    let render = |shape, color| draw(&ctx, shape, false, false, color, Some(shadow)).0;
    let corners = [6., 11., 15., 20.];
    let make = |[a, b, c, d]: [f32; 4]| GlassShape::corners(a, b, c, d);
    let shape = make(corners);
    let first = render(shape, Color32::GREEN);
    let [shade, body, _] = first.as_slice() else {
        panic!("expected shadow, fill and rim")
    };
    let reference = shadow.mesh(&shape.contour(bounds(), false), 1.75, 1.);
    assert_eq!(shade.vertices, reference.vertices);
    assert!(body.vertices.iter().all(|v| v.uv == egui::epaint::WHITE_UV));
    assert!(body.vertices.iter().any(|v| v.color == Color32::GREEN));
    for (a, b) in first.iter().zip(render(shape, Color32::GREEN)) {
        assert!(Arc::ptr_eq(a, &b));
    }
    let blue = render(shape, Color32::BLUE);
    assert!(blue[1].vertices.iter().any(|v| v.color == Color32::BLUE));
    for i in 0..4 {
        let mut changed = corners;
        changed[i] += 1.;
        let baseline = render(shape, Color32::GREEN);
        let next = render(make(changed), Color32::GREEN);
        for (a, b) in baseline.iter().zip(next) {
            assert_ne!(a.vertices, b.vertices);
        }
    }
}

#[test]
fn explicit_corners_clip_overflow_even_when_the_material_is_invisible() {
    let ctx = Context::default();
    ctx.tessellation_options_mut(|o| o.feathering = false);
    let shape = GlassShape::corners(27., 0., 0., 0.);
    for rtl in [false, true] {
        for alpha in [0., 1.] {
            let mut rect = Rect::NOTHING;
            let out = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(320., 120.))),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        let layout = if rtl {
                            egui::Layout::right_to_left(egui::Align::Min)
                        } else {
                            egui::Layout::left_to_right(egui::Align::Min)
                        };
                        ui.with_layout(layout, |ui| {
                            let mut selected = 0;
                            let bar = GlassNavigationBar::new(&mut selected, &["", ""])
                                .horizontal_margin(0.)
                                .default_window_insets_padding(false)
                                .shape(shape)
                                .squircle_enabled(false)
                                .surface_alpha(alpha)
                                .icon_painter(|p, _, _, _, _| {
                                    p.rect_filled(p.clip_rect(), 0., Color32::RED);
                                });
                            let height = bar.height(ui);
                            rect = ui.add(bar).rect;
                            assert_eq!(rect.height(), height);
                        });
                    });
                },
            );
            let mut closest = [f32::INFINITY; 2];
            for job in ctx.tessellate(out.shapes, out.pixels_per_point) {
                let Primitive::Mesh(mesh) = job.primitive else {
                    continue;
                };
                for v in mesh.vertices.iter().filter(|v| v.color == Color32::RED) {
                    let top = v.pos.y - rect.top();
                    closest[0] = closest[0].min(top + v.pos.x - rect.left());
                    closest[1] = closest[1].min(top + rect.right() - v.pos.x);
                }
            }
            // A quarter circle's closest point to the square corner in
            // Manhattan distance is the sampled 45 degree diagonal.
            let expected = 27. * (2. - std::f32::consts::SQRT_2);
            let rounded = usize::from(rtl);
            assert!((closest[rounded] - expected).abs() < 0.001, "{closest:?}");
            assert!(closest[1 - rounded].abs() < 0.001, "{closest:?}");
        }
    }
}

#[test]
fn uniform_icon_overflow_tracks_the_current_radius_even_on_a_transparent_face() {
    let ctx = Context::default();
    ctx.tessellation_options_mut(|o| o.feathering = false);
    for (radius, alpha, width) in [
        (None, 1., 320.),
        (Some(0.), 0., 320.),
        (Some(9.), 0., 320.),
        (Some(27.), 1., 46.),
    ] {
        let mut bounds = Rect::NOTHING;
        let out = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 120.))),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let mut selected = 0;
                    let mut bar = GlassNavigationBar::new(&mut selected, &["", ""])
                        .horizontal_margin(0.)
                        .default_window_insets_padding(false)
                        .surface_alpha(alpha)
                        .icon_painter(|p, _, _, _, _| {
                            p.rect_filled(p.clip_rect(), 0., Color32::RED);
                        });
                    if let Some(r) = radius {
                        bar = bar.corner_radius(r);
                    }
                    bounds = ui.add(bar).rect;
                });
            },
        );
        let mut nearest = f32::INFINITY;
        for job in ctx.tessellate(out.shapes, out.pixels_per_point) {
            if let Primitive::Mesh(mesh) = job.primitive {
                for v in mesh.vertices.iter().filter(|v| v.color == Color32::RED) {
                    let p = v.pos - bounds.left_top();
                    nearest = nearest.min(p.x + p.y);
                }
            }
        }
        let r = radius.unwrap_or(bounds.height() * 0.5);
        let expected = squircle_points_with_extension(bounds, r, DEFAULT_EXTENSION)
            .into_iter()
            .map(|p| p - bounds.left_top())
            .map(|p| p.x + p.y)
            .fold(f32::INFINITY, f32::min);
        assert!((nearest - expected).abs() < 0.001, "{radius:?}: {nearest}");
    }
}

#[test]
fn narrow_end_indicators_clip_only_when_their_contour_protrudes() {
    for (width, density, expect_native) in [
        (96., 1.75, false),
        (96., 3., false),
        (180., 1.75, true),
        (320., 3., true),
    ] {
        for selected in [0, 4] {
            let ctx = Context::default();
            ctx.tessellation_options_mut(|o| o.feathering = false);
            let mut raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 120.))),
                ..Default::default()
            };
            raw.viewports
                .entry(raw.viewport_id)
                .or_default()
                .native_pixels_per_point = Some(density);
            let mut bounds = Rect::NOTHING;
            let out = ctx.run(raw, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let mut active = selected;
                    let bar = GlassNavigationBar::new(&mut active, &[""; 5])
                        .horizontal_margin(0.)
                        .default_window_insets_padding(false)
                        .indicator_color(Color32::RED)
                        .indicator_pressed_color(Color32::RED);
                    bounds = ui.add(bar).rect;
                });
            });
            let native = out
                .shapes
                .iter()
                .any(|entry| matches!(&entry.shape,Shape::Path(p) if p.fill==Color32::RED));
            assert_eq!(native, expect_native, "{width} {density} {selected}");
            let outline =
                squircle_points_with_extension(bounds, bounds.height() * 0.5, DEFAULT_EXTENSION);
            let mut seen = false;
            for job in ctx.tessellate(out.shapes, out.pixels_per_point) {
                if let Primitive::Mesh(mesh) = job.primitive {
                    for v in mesh.vertices.iter().filter(|v| v.color == Color32::RED) {
                        seen = true;
                        for (&a, &b) in outline.iter().zip(outline.iter().cycle().skip(1)) {
                            let edge = b - a;
                            let point = v.pos - a;
                            assert!(
                                edge.x * point.y - edge.y * point.x >= -0.001 * edge.length(),
                                "{width} {density} {selected} {:?}",
                                v.pos
                            );
                        }
                    }
                }
            }
            assert!(seen);
        }
    }
}

#[test]
fn a_cut_corner_rejects_down_but_does_not_cancel_an_inside_drag() {
    let ctx = Context::default();
    let mut selected = 0;
    let mut frame = |events| {
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(320., 120.))),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    ui.add(
                        GlassNavigationBar::new(&mut selected, &["A", "B"])
                            .horizontal_margin(0.)
                            .default_window_insets_padding(false)
                            .shape(GlassShape::corners(0., 27., 0., 0.)),
                    );
                });
            },
        );
        selected
    };
    let pointer = |pos, pressed| Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: egui::Modifiers::NONE,
    };
    let outside = pos2(319., 1.);
    let inside = pos2(230., 21.);
    frame(Vec::new());
    frame(vec![pointer(outside, true)]);
    assert_eq!(frame(vec![pointer(outside, false)]), 0);
    frame(vec![pointer(inside, true)]);
    assert_eq!(
        frame(vec![Event::PointerMoved(outside), pointer(outside, false)]),
        1
    );
}

#[test]
fn uniform_hit_test_tracks_the_painted_contour_in_all_quadrants() {
    let rect = bounds();
    for radius in [0., 9., 27., 54.] {
        for extension in [1., DEFAULT_EXTENSION, 2.] {
            let points = squircle_points_with_extension(rect, radius, extension);
            let clip = PreparedClip::new(&points);
            for x in 0..=54 {
                for y in 0..=27 {
                    let offset = vec2(x as f32 + 0.5, y as f32 + 0.5);
                    for p in [
                        rect.left_top() + offset,
                        rect.right_bottom() - offset,
                        rect.right_top() + vec2(-offset.x, offset.y),
                        rect.left_bottom() + vec2(offset.x, -offset.y),
                    ] {
                        assert_eq!(
                            crate::geometry::contains_uniform(rect, p, radius, extension),
                            clip.contains(p),
                            "radius={radius}, extension={extension}, p={p:?}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn uniform_navigation_corners_reject_new_presses_but_preserve_drag_ownership() {
    for (radius, alpha, squircle) in [
        (None, 1., true),
        (Some(18.), 0., false),
        (Some(0.), 1., true),
    ] {
        let ctx = Context::default();
        let mut selected = 0;
        let mut frame = |events| {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(320., 120.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        let mut bar = GlassNavigationBar::new(&mut selected, &["A", "B"])
                            .horizontal_margin(0.)
                            .default_window_insets_padding(false)
                            .squircle_enabled(squircle)
                            .surface_alpha(alpha);
                        if let Some(r) = radius {
                            bar = bar.corner_radius(r);
                        }
                        ui.add(bar);
                    });
                },
            );
            selected
        };
        let pointer = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        let corner = pos2(319., 1.);
        let first = pos2(80., 27.);
        frame(Vec::new());
        frame(vec![pointer(corner, true)]);
        assert_eq!(
            frame(vec![pointer(corner, false)]),
            usize::from(radius == Some(0.))
        );
        frame(vec![pointer(first, true)]);
        assert_eq!(
            frame(vec![Event::PointerMoved(corner), pointer(corner, false)]),
            1
        );
    }
}

#[test]
fn radius_and_extension_builders_follow_call_order() {
    let ctx = Context::default();
    let shape = GlassShape::corners(3., 11., 7., 20.).extension(1.25);
    let render = |extension: Option<f32>, uniform: bool| {
        let out = ctx.run(Default::default(), |ctx| {
            let mut selected = 0;
            let mut bar = GlassNavigationBar::new(&mut selected, &["A"])
                .corner_radius(0.)
                .shape(shape)
                .backdrop_texture(TEXTURE)
                .edge_stroke(None)
                .shadow_style(None);
            if let Some(value) = extension {
                bar = bar.corner_extension(value);
            }
            if uniform {
                bar = bar.corner_radius(11.);
            }
            let clip = surface(
                &ctx.layer_painter(LayerId::background()),
                bounds(),
                Color32::BLACK,
                false,
                &bar,
                false,
            );
            assert_eq!(clip.is_none(), uniform);
        });
        let [entry] = out.shapes.as_slice() else {
            panic!("face only")
        };
        let Shape::Mesh(face) = &entry.shape else {
            panic!("texture")
        };
        face.clone()
    };
    for (extension, uniform, resolved) in [
        (None, false, shape),
        (Some(1.), false, shape.extension(1.)),
        (Some(1.7), true, GlassShape::new(11.).extension(1.7)),
    ] {
        let mesh = render(extension, uniform);
        let expected = crate::material::backdrop(
            &ctx.layer_painter(LayerId::background()),
            &resolved.contour(bounds(), false),
            TEXTURE,
            1.,
        )
        .unwrap();
        assert_eq!(mesh.vertices, expected.vertices);
    }
}
