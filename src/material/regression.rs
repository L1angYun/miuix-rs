// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{Context, Event, Modifiers, PointerButton, RawInput, TouchPhase, pos2, vec2};
use std::sync::Arc;

#[test]
fn glass_button_content_is_live_inherits_ink_and_keeps_the_next_id() {
    let ctx = Context::default();
    Palette::LIGHT.apply(&ctx);
    let mut ids = None;
    for (builtin, visible, enabled, side) in [
        (true, true, true, 44.),
        (false, true, true, 44.),
        (false, false, true, 44.),
        (false, true, true, 1.),
        (false, true, false, 44.),
        (false, true, true, 44.),
    ] {
        frame(&ctx, 0., vec![], |ui| {
            let clip = ui.clip_rect();
            let outer = ui.visuals().override_text_color;
            if !visible {
                ui.set_clip_rect(Rect::from_min_size(pos2(90., 90.), Vec2::splat(60.)));
            }
            let mut calls = 0;
            let mut painted = None;
            let first = if builtin {
                let original: GlassIconButton<'_> =
                    GlassIconButton::new(crate::Symbol::Add, "Upload");
                let _copy = original;
                ui.add(original)
            } else {
                ui.add_enabled(
                    enabled,
                    GlassIconButton::custom("Upload", |ui| {
                        calls += 1;
                        assert_eq!(ui.is_enabled(), enabled);
                        ui.add(crate::Icon::from_painter(None, |_, rect, tint| {
                            painted = Some((rect, tint));
                        }));
                    })
                    .size(side)
                    .icon_size(0.)
                    .content_color(Color32::GREEN)
                    .surface_alpha(0.),
                )
            };
            assert_eq!(first.rect.size(), Vec2::splat(side));
            assert_eq!(first.enabled(), enabled);
            assert_eq!(calls, usize::from(!builtin && visible && side > 1.));
            if calls > 0 {
                let ink = if enabled {
                    Color32::GREEN
                } else {
                    Palette::LIGHT.disabled_text
                };
                let icon = Rect::from_center_size(first.rect.center(), Vec2::splat(24.));
                assert_eq!(painted, Some((icon, Some(ink))));
            }
            assert_eq!(ui.visuals().override_text_color, outer);
            ui.set_clip_rect(clip);
            let next = ui.add(GlassIconButton::new("+", "Add"));
            let current = (first.id, next.id);
            assert_eq!(*ids.get_or_insert(current), current);
        });
    }
}

#[test]
fn four_corner_buttons_resolve_direction_scope_and_focus_together() {
    let custom = GlassShape::corners(18., 0., 7., 11.).extension(1.5);
    assert_eq!(
        GlassIconButton::new("", "Open")
            .shape(custom)
            .corner_radius(6.)
            .surface
            .shape,
        GlassShape::new(6.)
    );
    for (rtl, absolute, smooth) in [
        (false, false, true),
        (true, false, false),
        (true, true, true),
    ] {
        let ctx = Context::default();
        let shape = if absolute { custom.absolute() } else { custom };
        let mut bounds = Rect::NOTHING;
        let mut draw = |focus: bool| {
            frame(&ctx, 0., vec![], |ui| {
                let layout = if rtl {
                    egui::Layout::right_to_left(egui::Align::Min)
                } else {
                    egui::Layout::left_to_right(egui::Align::Min)
                };
                ui.with_layout(layout, |ui| {
                    crate::Squircle::new(smooth).scope(ui, |ui| {
                        let response = ui.add(
                            GlassIconButton::new("", "Open")
                                .corner_radius(2.)
                                .shape(shape)
                                .fill(Color32::RED)
                                .stroke(false)
                                .shadow(false),
                        );
                        bounds = response.rect;
                        if focus {
                            response.request_focus();
                        }
                    });
                });
            })
        };
        draw(true);
        let shapes = draw(false);
        let shape = if smooth { shape } else { shape.extension(1.) };
        let path = shape.contour(bounds, rtl);
        let focus = crate::geometry::squircle_points_with_corners(
            bounds.expand(2.),
            shape.radii(bounds.size(), rtl).map(|r| r + 2.),
            shape.extension,
        );
        assert!(shapes.iter().any(|s| matches!(s, Shape::Path(p)
            if p.fill == Color32::RED && p.points == path)));
        assert!(shapes.iter().any(|s| matches!(s, Shape::Path(p)
            if p.stroke.width == 1.5 && p.points == focus)));
    }
}

#[test]
fn floating_action_replaces_primary_alpha_only_on_the_unmasked_backdrop() {
    let ctx = Context::default();
    let texture = TextureId::User(73);
    let primary = Color32::from_rgba_unmultiplied(255, 0, 0, 64);
    for base in [Palette::LIGHT, Palette::DARK] {
        Palette { primary, ..base }.apply(&ctx);
        for alpha in [1., 0.5] {
            let draw = |textured| {
                frame(&ctx, 0., vec![], |ui| {
                    let mut button = GlassFloatingActionButton::custom("Add", |_| {})
                        .stroke(false)
                        .shadow(false)
                        .surface_alpha(alpha);
                    if textured {
                        button = button.backdrop_texture(texture);
                    }
                    ui.add(button);
                })
            };
            let glass = draw(true);
            let [Shape::Mesh(blur), Shape::Path(tint)] = glass.as_slice() else {
                panic!("expected the backdrop and a single primary tint");
            };
            assert_eq!(blur.texture_id, texture);
            assert_eq!(tint.fill, Color32::RED.gamma_multiply(0.92 * alpha));
            let fallback = draw(false);
            let [Shape::Path(fill)] = fallback.as_slice() else {
                panic!("expected only the primary fill");
            };
            assert_eq!(fill.fill, primary.gamma_multiply(alpha));
        }
    }
}

#[test]
fn floating_action_scales_custom_texture_and_optional_corner_clip_without_relayout() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let texture = TextureId::User(92);
    let shape = GlassShape::corners(18., 0., 8., 12.);
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::splat(56.));
    let pos = rect.center();
    let draw =
        |time, events, clip, scale: f32| {
            let face = Rect::from_center_size(pos, rect.size() * scale);
            let shapes = frame(&ctx, time, events, |ui| {
                let mut calls = 0;
                let button = GlassFloatingActionButton::custom("Upload", |ui| {
                    calls += 1;
                    assert_eq!(ui.max_rect(), rect);
                    ui.painter().image(
                        texture,
                        rect,
                        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                        Color32::WHITE,
                    );
                })
                .fill(Color32::RED)
                .shape(shape)
                .clip_content(clip)
                .stroke(false)
                .shadow(false);
                assert_eq!(ui.add(button).rect, rect);
                assert_eq!(calls, 1);
            });
            let outline =
                GlassShape::corners(18. * scale, 0., 8. * scale, 12. * scale).contour(face, false);
            assert!(shapes.iter().any(
                |s| matches!(s, Shape::Path(p) if p.fill == Color32::RED && p.points == outline)
            ));
            let mesh = shapes
                .iter()
                .find_map(|s| match s {
                    Shape::Mesh(m) if m.texture_id == texture => Some(m),
                    _ => None,
                })
                .expect("live child mesh");
            assert!(mesh.is_valid() && !mesh.indices.is_empty());
            assert_eq!(
                mesh.vertices
                    .iter()
                    .any(|v| v.pos.distance(face.left_top()) < 0.001),
                !clip
            );
            assert!(
                mesh.vertices
                    .iter()
                    .any(|v| v.pos.distance(face.right_top()) < 0.001)
            );
            for v in &mesh.vertices {
                let source = face.min + v.uv.to_vec2() * face.width();
                assert!(source.distance(v.pos) < 0.001);
                if clip {
                    for (&a, &b) in outline.iter().zip(outline.iter().cycle().skip(1)) {
                        assert!((v.pos - a).dot((b - a).rot90()) < 0.001);
                    }
                }
            }
        };
    draw(0., vec![], false, 1.);
    draw(
        0.1,
        vec![Event::PointerMoved(pos), button(pos, true)],
        true,
        0.9,
    );
    draw(0.2, vec![], false, 0.9);
    draw(0.3, vec![button(pos, false)], true, 1.);
}

#[test]
fn custom_glass_button_reports_one_named_click_and_preserves_the_full_hit_area() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let pos = pos2(1., 28.);
    let draw = |events, enabled| {
        let mut clicked = false;
        let output = ctx.run(
            RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| {
                        let hit = ui.add_enabled(
                            enabled,
                            GlassFloatingActionButton::custom("Upload", |ui| {
                                let ink = ui.visuals().text_color();
                                ui.add(crate::InfiniteProgressIndicator::new().color(ink));
                            }),
                        );
                        assert!(hit.rect.contains(pos));
                        clicked |= hit.clicked();
                    });
            },
        );
        let mut clicks = 0;
        for event in output.platform_output.events {
            if let egui::output::OutputEvent::Clicked(info) = event {
                clicks += 1;
                assert_eq!(info.typ, WidgetType::Button);
                assert_eq!(info.label.as_deref(), Some("Upload"));
                assert!(info.enabled);
            }
        }
        assert_eq!(clicks, usize::from(clicked));
        clicked
    };
    let down = || vec![Event::PointerMoved(pos), button(pos, true)];
    assert!(!draw(vec![], true));
    assert!(!draw(down(), true));
    assert!(draw(vec![button(pos, false)], true));
    assert!(!draw(down(), false));
    assert!(!draw(vec![button(pos, false)], false));
}

#[test]
fn glass_button_centers_the_cached_symbol_in_physical_pixels_before_placement() {
    let ctx = Context::default();
    let density = 1.25;
    let side = 68. / density;
    let texture = TextureId::User(47);
    let draw = || {
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::splat(160.))),
            ..Default::default()
        };
        input
            .viewports
            .entry(input.viewport_id)
            .or_default()
            .native_pixels_per_point = Some(density);
        let output = ctx.run(input, |ctx| {
            egui::CentralPanel::default()
                .frame(Frame::NONE)
                .show(ctx, |ui| {
                    let slot = Rect::from_min_size(pos2(30.75, 74.) / density, Vec2::splat(side));
                    let mut child = ui.new_child(UiBuilder::new().max_rect(slot));
                    child.add(
                        GlassIconButton::new(crate::Symbol::Search, "Search")
                            .size(side)
                            .icon_size(28.)
                            .backdrop_texture(texture)
                            .shadow_style(GlassShadow::FLOAT)
                            .content_color(Color32::BLUE),
                    );
                    // The 35-pixel icon has 17 pixels before it and 16 after.
                    let expected = Rect::from_min_size(
                        (pos2(31., 74.) + Vec2::splat(17.)) / density,
                        Vec2::splat(35. / density),
                    );
                    crate::Symbol::Search.paint(ui.painter(), expected, Color32::BLUE);
                });
        });
        let commands: Vec<_> = output
            .shapes
            .into_iter()
            .map(|entry| entry.shape)
            .filter(|shape| matches!(shape, Shape::Vec(_) | Shape::Mesh(_)))
            .collect();
        let [Shape::Vec(face), Shape::Mesh(icon), Shape::Mesh(reference)] = commands.as_slice()
        else {
            panic!("expected a material below the icon and its reference");
        };
        let [Shape::Mesh(shadow), Shape::Mesh(base), Shape::Mesh(edge)] = face.as_slice() else {
            panic!("expected the shadow, texture and illuminated edge");
        };
        assert_eq!(base.texture_id, texture);
        assert_eq!(icon.texture_id, reference.texture_id);
        assert_eq!(icon.vertices, reference.vertices);
        (shadow.clone(), edge.clone(), icon.texture_id)
    };
    let first = draw();
    let next = draw();
    assert!(Arc::ptr_eq(&first.0, &next.0));
    assert!(Arc::ptr_eq(&first.1, &next.1));
    assert_eq!(first.2, next.2);
}

#[test]
fn trailing_action_uses_the_selected_stroke_and_float_shadow_independently() {
    let ctx = Context::default();
    let texture = TextureId::User(71);
    let base = GlassIconButton::new("S", "Search")
        .backdrop_texture(texture)
        .size(54.)
        .icon_size(28.);
    let render = |button: GlassIconButton<'_>| {
        let mut bounds = Rect::NOTHING;
        let shapes = frame(&ctx, 0., vec![], |ui| bounds = ui.add(button).rect);
        assert_eq!(bounds.size(), Vec2::splat(54.));
        assert!(matches!(shapes.last(), Some(Shape::Text(_))));
        let meshes = shapes
            .into_iter()
            .filter_map(|s| match s {
                Shape::Mesh(m) => Some(m),
                _ => None,
            })
            .collect::<Vec<_>>();
        (bounds, meshes)
    };
    let (rect, defaults) = render(base);
    assert_eq!(defaults.len(), 3);
    assert_eq!(defaults[0].texture_id, texture);

    let stroke = EdgeStroke::middle(false);
    let custom = base
        .edge_stroke(Some(stroke))
        .shadow_style(GlassShadow::FLOAT);
    let (bounds, meshes) = render(custom);
    assert_eq!(bounds, rect);
    let path = GlassShape::CAPSULE.contour(rect, false);
    let shadow = GlassShadow::FLOAT.mesh(&path, 1., 1.);
    let edge = crate::glass_effect::lighting(&path, rect, 1., 1., Some(stroke), None);
    assert_eq!(meshes.len(), 3);
    assert_eq!(*meshes[0], shadow);
    assert_eq!(meshes[1], defaults[0]);
    assert_eq!(*meshes[2], edge);
    assert_eq!(render(custom.edge_stroke(None)).1, meshes[..2]);
    assert_eq!(render(custom.shadow_style(None)).1, meshes[1..]);
    assert_eq!(render(custom.stroke(false).shadow(false)).1, meshes[1..2]);
    assert_eq!(render(base).1, defaults);
}

#[test]
fn transparent_header_button_keeps_ink_and_press_feedback_without_a_backdrop_draw() {
    let ctx = Context::default();
    Palette::LIGHT.apply(&ctx);
    ctx.style_mut(|style| style.animation_time = 0.);
    let draw = |events| {
        frame(&ctx, 0., events, |ui| {
            ui.add(
                GlassIconButton::new("X", "Close")
                    .backdrop_texture(TextureId::User(42))
                    .surface_alpha(0.),
            );
        })
    };
    let idle = draw(vec![]);
    let pos = pos2(22., 22.);
    let down = draw(vec![Event::PointerMoved(pos), button(pos, true)]);
    assert!(fills(&idle).is_empty());
    assert_eq!(fills(&down), vec![Color32::from_black_alpha(26)]);
    for shapes in [idle, down] {
        assert!(shapes.iter().any(|s| matches!(s, Shape::Text(_))));
        assert!(!shapes.iter().any(|s| matches!(s, Shape::Mesh(_))));
    }
}

#[test]
fn standalone_edges_share_the_cached_geometry_and_keep_blend_modes_separate() {
    use crate::EdgeBlendMode::{Plus, SrcOver};
    let ctx = Context::default();
    let rect = Rect::from_min_size(pos2(20., 16.), vec2(160., 48.));
    let shape = GlassShape::corners(8., 12., 18., 4.).extension(1.4);
    let stroke = EdgeStroke::middle(false);
    let draw = |blend, alpha| {
        let mut shapes = frame(&ctx, 0., vec![], |ui| {
            shape.draw_edge_stroke(ui, rect, stroke, alpha, blend);
        });
        assert_eq!(shapes.len(), 1);
        let Shape::Mesh(mesh) = shapes.pop().unwrap() else {
            panic!("expected only the illuminated edge");
        };
        mesh
    };
    let plus = draw(Plus, 1.);
    assert!(Arc::ptr_eq(&plus, &draw(Plus, 1.)));
    assert!(plus.vertices.iter().any(|v| v.color.r() > 0));
    assert!(plus.vertices.iter().all(|v| v.color.a() == 0));
    let over = draw(SrcOver, 1.);
    assert_eq!(plus.indices, over.indices);
    for (a, b) in plus.vertices.iter().zip(&over.vertices) {
        let [r, g, b0, _] = a.color.to_array();
        assert_eq!(a.pos, b.pos);
        assert_eq!(b.color.to_array(), [r, g, b0, r.max(g).max(b0)]);
    }
    let faded = draw(SrcOver, 0.5);
    for (full, half) in over.vertices.iter().zip(&faded.vertices) {
        assert_eq!(half.color, full.color.gamma_multiply(0.5));
    }
    assert!(Arc::ptr_eq(&over, &draw(SrcOver, 1.)));
    let empty = frame(&ctx, 0., vec![], |ui| {
        shape.draw_edge_stroke(ui, rect, stroke, 0., Plus);
        shape.draw_edge_stroke(
            ui,
            rect,
            EdgeStroke {
                width: 0.,
                ..stroke
            },
            1.,
            Plus,
        );
        shape.draw_edge_stroke(ui, rect.translate(vec2(600., 0.)), stroke, 1., Plus);
    });
    assert!(empty.is_empty());
}

#[test]
fn square_glass_joins_keep_standalone_and_fused_light_on_the_correct_side() {
    use crate::{
        BackdropClip, EdgeBlendMode, EdgeLightSource, EdgePeak, GlassDefaults, GlassLight,
    };
    let ctx = Context::default();
    let rect = Rect::from_min_size(pos2(8., 12.), vec2(200., 48.));
    // Both directional lights point along X. A straight top sees only
    // GlassShaderCore's ambient rim, with no projected Dual stroke.
    let mut stroke = EdgeStroke::middle(true);
    stroke.peak = EdgePeak::Dual;
    stroke.primary = EdgeLightSource::new(1., 0.7, 0., 1.);
    stroke.secondary.intensity = 0.;
    stroke.color = Color32::TRANSPARENT;
    let mut style = GlassDefaults::STYLE;
    style.background.un_shade = 0.;
    style.light = GlassLight {
        direction_x: 1.,
        direction_y: 0.,
        direction_z: 0.,
        intensity: 1.,
        opposite_intensity: 1.,
        angle_range: 1.,
    };
    for shape in [GlassShape::RECTANGLE, GlassShape::corners(0., 12., 12., 0.)] {
        for rtl in [false, true] {
            let field = shape.silhouette(rect.size(), rtl, 1.).unwrap();
            let x = if rtl { 160 } else { 39 };
            let mut mask = egui::ColorImage::filled([200, 48], Color32::WHITE);
            BackdropClip::new(shape).mask_image(&mut mask, 1., rtl);
            assert_eq!(mask[(x, 0)], Color32::WHITE);
            assert_eq!(field.gradient(vec2(x as f32 + 0.5, 0.5)), -Vec2::Y);

            let commands = frame(&ctx, 0., vec![], |ui| {
                let info = crate::menus::direction_info(rtl);
                let ui = ui.new_child(UiBuilder::new().ui_stack_info(info));
                shape.draw_edge_stroke(&ui, rect, stroke, 1., EdgeBlendMode::Plus);
                shape.draw_glass_edge(&ui, rect, None, style, Color32::BLACK, 1.);
                shape.draw_glass_edge(&ui, rect, stroke, style, Color32::BLACK, 1.);
            });
            assert_eq!(commands.len(), 3);
            // At d=0 the 0.24 ambient term, capped slope of 1.7 and
            // half coverage give 8/255 on black. A diagonal gives 28/255.
            for (command, expected) in commands.iter().zip([0, 8, 8]) {
                let Shape::Mesh(mesh) = command else {
                    panic!("expected only edge light")
                };
                assert!(mesh.is_valid());
                let flat = mesh
                    .vertices
                    .iter()
                    .find(|v| {
                        let dx = if rtl {
                            rect.right() - v.pos.x
                        } else {
                            v.pos.x - rect.left()
                        };
                        v.pos.y == rect.top() && (1.0..39.5).contains(&dx)
                    })
                    .expect("straight top anchor next to the square corner");
                assert_eq!(
                    flat.color,
                    Color32::from_rgb_additive(expected, expected, expected)
                );
                assert!(mesh.vertices.iter().any(|v| v.color.r() > expected));
            }
        }
    }
}

#[test]
fn deferred_edges_run_after_the_widget_without_clipping_or_consuming_an_id() {
    use std::cell::Cell;
    let ctx = Context::default();
    for enabled in [true, false] {
        let bounds = Cell::new(Rect::NOTHING);
        let shapes = frame(&ctx, 0., vec![], |ui| {
            let stage = Cell::new(0);
            let after = Cell::new(ui.next_auto_id());
            let response = GlassShape::CAPSULE.edge_stroke_with(
                ui,
                |ui: &mut Ui| {
                    let hit = ui.allocate_response(vec2(90., 40.), Sense::click());
                    bounds.set(hit.rect);
                    ui.painter()
                        .rect_filled(hit.rect.expand(3.), 0., Color32::RED);
                    after.set(ui.next_auto_id());
                    stage.set(1);
                    hit
                },
                crate::EdgeBlendMode::Plus,
                |hit| {
                    assert_eq!(stage.replace(2), 1);
                    assert_eq!(hit.rect, bounds.get());
                    enabled.then_some(EdgeStroke::small(false))
                },
                |_| {
                    assert!(enabled);
                    assert_eq!(stage.replace(3), 2);
                    0.5
                },
            );
            assert!(response.sense.senses_click());
            assert_eq!(stage.get(), if enabled { 3 } else { 2 });
            assert_eq!(ui.next_auto_id(), after.get());
        });
        let [Shape::Rect(body), tail @ ..] = shapes.as_slice() else {
            panic!("the original widget should be first");
        };
        assert_eq!(body.rect, bounds.get().expand(3.));
        assert_eq!(body.fill, Color32::RED);
        if enabled {
            assert!(matches!(tail, [Shape::Mesh(_)]));
        } else {
            assert!(tail.is_empty());
        }
    }
}

#[test]
fn overlays_reuse_full_strength_meshes_across_fades_and_evict_idle_styles() {
    let ctx = Context::default();
    Palette::LIGHT.apply(&ctx);
    let rect = Rect::from_min_size(pos2(40.37, 30.63), vec2(180., 110.));
    let render = |surface: GlassSurface| {
        frame(&ctx, 0., vec![], |ui| surface.paint(ui, rect))
            .into_iter()
            .filter_map(|s| match s {
                Shape::Mesh(m) if m.texture_id == TextureId::default() => Some(m),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let shape = GlassShape::corners(20., 24., 0., 10.);
    let surface = GlassSurface::new().shape(shape);
    let path = shape.contour(rect, false);
    let edge =
        crate::glass_effect::lighting(&path, rect, 1., 1., Some(EdgeStroke::small(false)), None);
    for explicit in [false, true] {
        let surface = if explicit {
            surface.shadow_style(GlassShadow::LOW)
        } else {
            surface
        };
        let original = render(surface);
        assert_eq!(original.len(), 2);
        assert_eq!(original[1].vertices, edge.vertices);
        if !explicit {
            // The shadow has no stroke samples, and the lit edge has no
            // distant shadow samples or solid interior.
            assert_eq!(original[0].vertices.len(), path.len() * 7);
            assert!(
                original[1]
                    .vertices
                    .iter()
                    .all(|v| rect.expand(0.5).contains(v.pos))
            );
        }
        for alpha in [0.25, 0.6, 1.] {
            let faded = render(
                surface
                    .surface_alpha(alpha)
                    .backdrop_texture(TextureId::User(7)),
            );
            assert_eq!(faded.len(), 2);
            let reference = crate::glass_effect::lighting(
                &path,
                rect,
                1.,
                alpha,
                Some(EdgeStroke::small(false)),
                None,
            );
            let check = |cached: &Mesh, direct: &Mesh| {
                assert_eq!(cached.indices, direct.indices);
                assert_eq!(cached.vertices.len(), direct.vertices.len());
                for (a, b) in cached.vertices.iter().zip(&direct.vertices) {
                    assert_eq!(a.pos, b.pos);
                    assert!((0..4).all(|i| a.color[i].abs_diff(b.color[i]) <= 1));
                }
            };
            check(&faded[1], &reference);
            if explicit {
                check(&faded[0], &GlassShadow::LOW.mesh(&path, 1., alpha));
            }
            for (base, actual) in original.iter().zip(faded) {
                assert_eq!(Arc::ptr_eq(base, &actual), alpha == 1.);
                assert_eq!(base.indices, actual.indices);
                for (a, b) in base.vertices.iter().zip(&actual.vertices) {
                    assert_eq!(a.pos, b.pos);
                    assert_eq!(a.color.gamma_multiply(alpha), b.color);
                }
            }
        }
        let mirrored = render(surface.right_to_left(true));
        for (a, b) in original.iter().zip(&mirrored) {
            assert_ne!(a.vertices, b.vertices);
        }
        let weak = Arc::downgrade(&mirrored[1]);
        drop(mirrored);
        assert!(weak.upgrade().is_some());
        let _ = ctx.run(Default::default(), |_| {});
        assert!(weak.upgrade().is_none());
    }
}

#[test]
fn partial_overlay_opacity_reuses_buffers_without_recoloring_previous_frames() {
    let ctx = Context::default();
    let rect = Rect::from_min_size(pos2(10., 14.), Vec2::splat(54.));
    let surface = GlassSurface::new()
        .shape(GlassShape::CAPSULE)
        .shadow_style(GlassShadow::FLOAT)
        .edge_stroke(EdgeStroke::middle(false));
    let render = |alpha| {
        frame(&ctx, 0., vec![], |ui| {
            surface.surface_alpha(alpha).paint(ui, rect)
        })
        .into_iter()
        .filter_map(|shape| match shape {
            Shape::Mesh(mesh) => Some(mesh),
            _ => None,
        })
        .collect::<Vec<_>>()
    };
    let base = render(1.);
    assert_eq!(base.len(), 2);
    let held = render(0.25);
    for (a, b) in held.iter().zip(render(0.25)) {
        assert!(Arc::ptr_eq(a, &b));
    }

    let check = |meshes: &[Arc<Mesh>], alpha| {
        assert_eq!(meshes.len(), base.len());
        for (original, actual) in base.iter().zip(meshes) {
            assert_eq!(original.indices, actual.indices);
            assert_eq!(original.vertices.len(), actual.vertices.len());
            for (a, b) in original.vertices.iter().zip(&actual.vertices) {
                assert_eq!(a.pos, b.pos);
                assert_eq!(a.color.gamma_multiply(alpha), b.color);
            }
        }
    };
    let current = render(0.75);
    check(&held, 0.25);
    check(&current, 0.75);
    let buffers = current
        .iter()
        .map(|m| (m.vertices.as_ptr(), m.indices.as_ptr()))
        .collect::<Vec<_>>();
    drop(current);
    let next = render(0.5);
    check(&next, 0.5);
    for (mesh, pointers) in next.iter().zip(buffers) {
        assert_eq!((mesh.vertices.as_ptr(), mesh.indices.as_ptr()), pointers);
    }
    let faded = Arc::downgrade(&next[0]);
    drop(next);
    for (a, b) in base.iter().zip(render(1.)) {
        assert!(Arc::ptr_eq(a, &b));
    }
    assert!(faded.upgrade().is_none());
}

#[test]
fn overbright_strokes_fade_before_saturation() {
    let ctx = Context::default();
    let rect = Rect::from_min_size(pos2(12., 20.), vec2(151., 77.));
    let stroke = EdgeStroke {
        color: Color32::RED,
        primary: crate::EdgeLightSource::new(0.5, 0., 0., 12.),
        ..EdgeStroke::middle(false)
    };
    let path = GlassShape::default().contour(rect, false);
    for alpha in [1., 0.5, 0.25] {
        let shapes = frame(&ctx, 0., vec![], |ui| {
            GlassSurface::new()
                .shadow(false)
                .edge_stroke(stroke)
                .surface_alpha(alpha)
                .paint(ui, rect);
        });
        let Some(Shape::Mesh(actual)) = shapes.last() else {
            panic!("missing edge");
        };
        let expected = crate::glass_effect::lighting(&path, rect, 1., alpha, Some(stroke), None);
        assert_eq!(actual.vertices, expected.vertices);
    }
}

#[test]
fn background_threshold_is_linear_srgb() {
    assert!(light_background(Color32::from_gray(188)));
    assert!(!light_background(Color32::from_gray(187)));
}

#[test]
fn invalid_outline_uses_the_rounded_edge_as_well_as_the_rounded_fill() {
    let ctx = Context::default();
    for decorated in [false, true] {
        let mut surface = GlassSurface::new().shadow(false);
        if decorated {
            surface = surface.edge_stroke(EdgeStroke::big(false));
        }
        let render = |s: GlassSurface| {
            frame(&ctx, 0., vec![], |ui| {
                let rect = Rect::from_min_size(pos2(24., 130.), vec2(140., 85.));
                s.paint(ui, rect);
                s.show(ui, |ui| ui.set_min_size(rect.size()));
                ui.painter()
                    .add(s.popup_face(ui.painter(), Palette::of(ui), rect));
            })
        };
        let expected = render(surface);
        let actual = render(surface.fallback_shape(|_, _| vec![]));
        assert_eq!(expected.len(), actual.len());
        assert!(actual == expected);
    }
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

fn touch(pos: Pos2, phase: TouchPhase) -> Event {
    Event::Touch {
        device_id: egui::TouchDeviceId(0),
        id: egui::TouchId(1),
        phase,
        pos,
        force: None,
    }
}

#[test]
fn click_long_touch_and_nested_button_do_not_compete() {
    let ctx = Context::default();
    let draw = |time: f64, events: Vec<Event>, enabled: bool| {
        let mut result = None;
        frame(&ctx, time, events, |ui| {
            if !enabled {
                ui.disable();
            }
            let card = GlassCard::new().clickable(true).padding(8).show(ui, |ui| {
                let button = ui.button("More");
                ui.label("Open group");
                button
            });
            result = Some((card.response, card.inner));
        });
        result.unwrap()
    };
    let (card, child) = draw(0., vec![], true);
    let pos = card.rect.center();
    let button_pos = child.rect.center();
    assert!(!child.rect.contains(pos));
    let press = |pos| vec![Event::PointerMoved(pos), button(pos, true)];
    assert!(!draw(0.1, press(pos), true).0.clicked());
    let (card, child) = draw(0.15, vec![button(pos, false)], true);
    assert!(card.clicked() && !child.clicked());
    draw(0.3, press(button_pos), true);
    let (card, child) = draw(0.35, vec![button(button_pos, false)], true);
    assert!(!card.clicked() && child.clicked());
    let mut events = press(pos);
    events.push(touch(pos, TouchPhase::Start));
    draw(0.5, events, true);
    let (card, _) = draw(1.4, vec![], true);
    assert!(card.long_touched() && !card.clicked());
    let (released, _) = draw(
        1.45,
        vec![button(pos, false), touch(pos, TouchPhase::End)],
        true,
    );
    assert!(!released.clicked() && !released.long_touched());
    draw(1.6, vec![], false);
    draw(1.7, press(pos), false);
    assert!(!draw(1.75, vec![button(pos, false)], false).0.clicked());
}

#[test]
fn a_passive_glass_card_cannot_gain_a_click_action_from_feedback() {
    let effect = crate::PressFeedback::sink(0.9).spring(1., 400.);
    for card in [
        GlassCard::new()
            .clickable(false)
            .press_feedback_with(effect),
        GlassCard::new()
            .press_feedback_with(effect)
            .clickable(false),
    ] {
        let ctx = Context::default();
        let draw = |time, events| {
            let mut result = None;
            frame(&ctx, time, events, |ui| {
                result = Some(card.show(ui, |ui| ui.set_min_height(72.)).response);
            });
            result.unwrap()
        };
        let hit = draw(0., vec![]);
        assert!(!hit.sense.senses_click() && !hit.sense.is_focusable());
        hit.request_focus();
        let enter = Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        assert!(!draw(0.01, vec![enter]).clicked());
        let p = hit.rect.center();
        draw(0.1, vec![Event::PointerMoved(p), button(p, true)]);
        assert!(!draw(0.15, vec![button(p, false)]).clicked());
    }
}

#[test]
fn glass_card_mouse_and_touch_holds_are_once_and_short_keyboard_actions_are_independent() {
    for (card, short, hold) in [
        (GlassCard::new().clickable(true), true, true),
        (
            GlassCard::new()
                .clickable(false)
                .long_press(true)
                .press_feedback(PressFeedbackType::Tilt),
            false,
            true,
        ),
        (
            GlassCard::new()
                .long_press(true)
                .press_feedback(PressFeedbackType::Sink),
            false,
            true,
        ),
        (
            GlassCard::new().clickable(true).long_press(false),
            true,
            false,
        ),
    ] {
        let ctx = Context::default();
        ctx.options_mut(|o| o.input_options.max_click_duration = 0.6);
        let draw = |time, events| {
            let mut result = None;
            frame(&ctx, time, events, |ui| {
                result = Some(card.show(ui, |ui| ui.set_min_height(72.)).response);
            });
            result.unwrap()
        };
        let first = draw(0., vec![]);
        let p = first.rect.center();
        first.request_focus();
        let enter = Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        assert_eq!(draw(0.05, vec![enter]).clicked(), short);
        let press = || vec![Event::PointerMoved(p), button(p, true)];
        draw(0.1, press());
        assert_eq!(draw(0.15, vec![button(p, false)]).clicked(), short);
        draw(0.2, press());
        assert!(!draw(0.7, vec![]).long_touched());
        let held = draw(0.9, vec![]);
        assert_eq!(held.long_touched(), hold);
        assert!(!held.clicked());
        assert!(!draw(1., vec![]).long_touched());
        let released = draw(1.1, vec![button(p, false)]);
        assert!(!released.clicked() && !released.long_touched());

        let mut touch_down = press();
        touch_down.push(touch(p, TouchPhase::Start));
        draw(1.3, touch_down);
        assert_eq!(draw(2., vec![]).long_touched(), hold);
        let up = draw(2.1, vec![button(p, false), touch(p, TouchPhase::End)]);
        assert!(!up.clicked() && !up.long_touched());
    }
}

#[test]
fn glass_card_yields_to_scroll_and_cancels_a_hold_even_after_returning() {
    let ctx = Context::default();
    let draw = |time, events| {
        let mut result = None;
        frame(&ctx, time, events, |ui| {
            let scroll = egui::ScrollArea::vertical()
                .max_height(120.)
                .show(ui, |ui| {
                    let card = GlassCard::new()
                        .clickable(true)
                        .long_press(true)
                        .show(ui, |ui| ui.set_min_height(96.));
                    ui.allocate_space(vec2(1., 480.));
                    card.response
                });
            result = Some((scroll.inner, scroll.state.offset.y));
        });
        result.unwrap()
    };
    // Let the scroll area register the measured content as a drag target.
    draw(0., vec![]);
    let p = draw(0.05, vec![]).0.rect.center();
    draw(0.1, vec![Event::PointerMoved(p), button(p, true)]);
    let (_, offset) = draw(0.15, vec![Event::PointerMoved(p - vec2(0., 32.))]);
    assert!(offset > 0.);
    draw(0.2, vec![Event::PointerMoved(p)]);
    assert!(!draw(1., vec![]).0.long_touched());
    let (release, _) = draw(1.1, vec![button(p, false)]);
    assert!(!release.clicked() && !release.long_touched());
}

#[test]
fn feedback_and_indication_are_separate_and_keep_the_hit_rect() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    Palette::LIGHT.apply(&ctx);
    let sample = |feedback, show, held, clickable| {
        let mut hit = Rect::NOTHING;
        let commands = frame(&ctx, 0., vec![], |ui| {
            hit = GlassCard::new()
                .clickable(clickable)
                .press_feedback(feedback)
                .show_indication(show)
                .hold_down(held)
                .show(ui, |ui| {
                    ui.set_min_height(64.);
                })
                .response
                .rect;
        });
        let bounds = commands
            .iter()
            .find(|s| matches!(s, Shape::Path(_)))
            .unwrap()
            .visual_bounding_rect();
        (hit, bounds, fills(&commands))
    };
    let (hit, bounds, plain) = sample(PressFeedbackType::None, false, true, true);
    assert_eq!(hit, bounds);
    assert_eq!(plain.len(), 1);
    let (pressed, smaller, held) = sample(PressFeedbackType::Sink, true, true, true);
    assert_eq!(hit, pressed);
    assert!(smaller.width() < bounds.width() && smaller.height() < bounds.height());
    assert_eq!(held, vec![plain[0], Color32::from_black_alpha(20)]);
    let (passive, held_bounds, untinted) = sample(PressFeedbackType::Sink, true, true, false);
    assert_eq!((passive, held_bounds), (hit, smaller));
    assert_eq!(untinted, plain);
    let (released, restored, colors) = sample(PressFeedbackType::Sink, true, false, true);
    assert_eq!((released, restored, colors), (hit, bounds, plain));
}

#[test]
fn alpha_hides_fallback_text_but_not_children_above_a_backdrop() {
    let ctx = Context::default();
    let sample = |alpha, textured| {
        let mut size = Vec2::ZERO;
        let shapes = frame(&ctx, 0., vec![], |ui| {
            let mut surface = GlassSurface::new().surface_alpha(alpha).padding(24);
            if textured {
                surface = surface.backdrop_texture(TextureId::User(7));
            }
            let panel = surface.show(ui, |ui| {
                ui.label("Content");
                ui.painter().rect_filled(
                    Rect::from_min_size(ui.min_rect().min, Vec2::splat(5.)),
                    0,
                    Color32::RED,
                );
            });
            size = panel.response.rect.size();
        });
        (size, shapes)
    };
    let (base, visible) = sample(1., false);
    let (hidden_size, hidden) = sample(0., false);
    assert_eq!(base, hidden_size);
    assert!(hidden.is_empty());
    let (textured_size, textured) = sample(0., true);
    assert_eq!(base, textured_size);
    for shapes in [visible, textured] {
        assert!(shapes.iter().any(|s| matches!(s, Shape::Text(_))));
        assert!(
            shapes
                .iter()
                .any(|s| matches!(s,Shape::Rect(r) if r.fill==Color32::RED))
        );
    }
    assert!(
        sample(0.5, false)
            .1
            .iter()
            .any(|s| matches!(s,Shape::Rect(r) if r.fill.a()==128))
    );
}

#[test]
fn shape_resolves_logical_corners_and_absolute_corners_in_host_direction() {
    let ctx = Context::default();
    let rect = Rect::from_min_size(pos2(16., 16.), vec2(160., 80.));
    let shape = GlassShape::corners(3., 8., 15., 24.);
    let detached = GlassSurface::new().shape(shape).right_to_left(true);
    assert_eq!(detached.resolve(rect, false).1, shape.contour(rect, true));
    for rtl in [true, false] {
        let shapes = frame(&ctx, 0., vec![], |ui| {
            let info = crate::menus::direction_info(rtl);
            ui.scope_builder(UiBuilder::new().ui_stack_info(info), |ui| {
                for shape in [shape, shape.absolute()] {
                    GlassSurface::new()
                        .shape(shape)
                        .shadow(false)
                        .stroke(false)
                        .paint(ui, rect);
                }
            });
        });
        let paths: Vec<_> = shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Path(path) => Some(path.points.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(paths.len(), 2);
        assert_eq!(paths[0], shape.contour(rect, rtl));
        assert_eq!(paths[1], shape.contour(rect, false));
        assert_eq!(paths[0] != paths[1], rtl);
    }
}

#[test]
fn only_finished_textures_fade_with_the_material() {
    let ctx = Context::default();
    let texture = TextureId::User(38);
    let rect = Rect::from_min_size(pos2(12., 14.), vec2(128., 48.));
    let layers = [GlassColorLayer::SrcOver(Color32::RED)];
    let finished = GlassSurface::new()
        .backdrop_texture(texture)
        .surface_alpha(0.5)
        .stroke(false)
        .shadow(false);
    let layered = finished.material(layers);
    let draw = |surface: GlassSurface, transition| {
        frame(&ctx, 0., vec![], |ui| {
            if transition {
                ui.painter().add(surface.transform_popup_face(
                    ui.painter(),
                    Palette::of(ui),
                    rect,
                    0.5,
                ));
            } else {
                surface.paint(ui, rect);
            }
        })
    };
    let check = |shapes: &[Shape], base, color: Option<f32>| {
        let [Shape::Mesh(blur), rest @ ..] = shapes else {
            panic!("missing input texture");
        };
        assert_eq!(blur.texture_id, texture);
        assert_eq!(
            blur.vertices.iter().map(|v| v.color.a()).max(),
            Some(Color32::WHITE.gamma_multiply(base).a())
        );
        if let Some(alpha) = color {
            assert!(
                matches!(rest, [Shape::Path(layer)] if layer.fill == Color32::RED.gamma_multiply(alpha))
            );
        } else {
            assert!(rest.is_empty());
        }
    };
    check(&draw(finished, false), 0.5, None);
    check(&draw(layered, false), 1., Some(0.5));
    check(&draw(layered.material([]), false), 0.5, None);
    check(&draw(finished, true), 0.25, None);
    check(&draw(layered, true), 0.5, Some(0.25));
    let clear = |surface: GlassSurface| surface.fade_from_transparent_anchor(0.5);
    check(&draw(clear(finished), false), 0.25, None);
    check(&draw(clear(layered), false), 0.5, Some(0.25));
    let anchored = finished.shadow_style(GlassShadow::HIGH);
    let fading = clear(anchored);
    assert_eq!(fading.shadow_style, Some(GlassShadow::HIGH));
    assert_eq!(fading.alpha, 0.25);
    assert!(draw(anchored.fade_from_transparent_anchor(0.), false).is_empty());
    check(&draw(layered.surface_alpha(0.), false), 1., None);
    assert!(draw(finished.surface_alpha(0.), false).is_empty());

    // The measured toolbar also skips its shadow and edge at zero alpha.
    let toolbar = frame(&ctx, 0., vec![], |ui| {
        crate::GlassFloatingToolbar::new()
            .material(layers)
            .surface_alpha(0.)
            .backdrop_texture(texture)
            .shadow_style(GlassShadow::HIGH)
            .show(ui, |ui| ui.set_min_size(rect.size()));
    });
    check(&toolbar, 1., None);
}

#[test]
fn explicit_material_and_shadow_precede_children_and_stroke_follows_them() {
    let ctx = Context::default();
    let texture = TextureId::User(8);
    let sample = |width| {
        frame(&ctx, 0., vec![], |ui| {
            GlassSurface::new()
                .backdrop_texture(texture)
                .material([
                    GlassColorLayer::SrcOver(Color32::GREEN),
                    GlassColorLayer::PlusLighter(Color32::BLUE),
                ])
                .shadow_style(GlassShadow {
                    color: Color32::RED,
                    ..GlassShadow::LOW
                })
                .edge_stroke(EdgeStroke {
                    width,
                    ..EdgeStroke::small(false)
                })
                .padding(24)
                .show(ui, |ui| {
                    ui.label("Child");
                });
        })
    };
    let shapes = sample(1.);
    assert_eq!(
        fills(&shapes),
        vec![Color32::GREEN, Color32::BLUE.additive()]
    );
    assert!(
        matches!(&shapes[0], Shape::Mesh(m) if m.vertices.iter().any(|v| v.color==Color32::RED))
    );
    assert!(matches!(&shapes[1], Shape::Mesh(m) if m.texture_id==texture));
    assert!(matches!(&shapes[4], Shape::Text(_)));
    assert!(matches!(&shapes[5], Shape::Mesh(m) if !m.vertices.is_empty()));
    assert_eq!(sample(0.).len(), 5);
    assert_eq!(sample(-1.).len(), 5);
}

#[test]
fn fallback_outline_keeps_inner_stroke_over_content() {
    let ctx = Context::default();
    let shapes = frame(&ctx, 0., vec![], |ui| {
        GlassSurface::new()
            .fallback_shape(triangle)
            .shadow(false)
            .surface_alpha(0.5)
            .edge_stroke(EdgeStroke {
                width: 3.,
                color: Color32::RED,
                ..EdgeStroke::small(false)
            })
            .show(ui, |ui| {
                let rect = ui.allocate_exact_size(Vec2::splat(100.), Sense::hover()).0;
                ui.painter().rect_filled(
                    Rect::from_min_size(rect.min + Vec2::splat(8.), Vec2::splat(10.)),
                    0.,
                    Color32::GREEN,
                );
            });
    });
    assert!(matches!(&shapes[1], Shape::Rect(r) if r.fill == Color32::GREEN.gamma_multiply(0.5)));
    let Shape::Path(line) = &shapes[2] else {
        panic!("missing outline")
    };
    assert_eq!(line.stroke.kind, egui::StrokeKind::Inside);
    assert_eq!(line.stroke.width, 3.);
    assert_eq!(
        line.stroke.color,
        egui::epaint::ColorMode::Solid(Color32::RED.gamma_multiply(0.5))
    );
}

#[test]
fn rounded_card_clips_corner_pixels_without_remapping_the_image() {
    let ctx = Context::default();
    let tex = TextureId::User(12);
    let mut bounds = Rect::NOTHING;
    let shapes = frame(&ctx, 0., vec![], |ui| {
        bounds = GlassCard::new()
            .show(ui, |ui| {
                let rect = ui
                    .allocate_exact_size(vec2(ui.available_width(), 60.), Sense::hover())
                    .0;
                ui.painter().image(
                    tex,
                    rect,
                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                    Color32::WHITE,
                );
            })
            .response
            .rect;
    });
    let mesh = shapes
        .iter()
        .find_map(|s| match s {
            Shape::Mesh(mesh) if mesh.texture_id == tex => Some(mesh),
            _ => None,
        })
        .unwrap();
    assert!(mesh.is_valid() && !mesh.indices.is_empty());
    let contour = GlassShape::new(20.).contour(bounds, false);
    for v in &mesh.vertices {
        assert!((v.pos - (bounds.min + v.uv.to_vec2() * bounds.size())).length() < 0.001);
        for (a, b) in contour.iter().zip(contour.iter().cycle().skip(1)) {
            let normal = (*b - *a).rot90().normalized();
            assert!((v.pos - *a).dot(normal) < 0.001);
        }
    }
}

fn frame(
    ctx: &Context,
    time: f64,
    events: Vec<Event>,
    mut draw: impl FnMut(&mut Ui),
) -> Vec<Shape> {
    let output = ctx.run(
        RawInput {
            time: Some(time),
            events,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(320., 480.))),
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default()
                .frame(Frame::NONE)
                .show(ctx, &mut draw);
        },
    );
    fn flatten(shape: Shape, shapes: &mut Vec<Shape>) {
        match shape {
            Shape::Vec(children) => {
                for child in children {
                    flatten(child, shapes);
                }
            }
            Shape::Noop => {}
            // Frame::NONE paints a transparent rectangle for the root panel.
            Shape::Rect(r)
                if r.fill == Color32::TRANSPARENT && r.stroke.is_empty() && r.brush.is_none() => {}
            shape => shapes.push(shape),
        }
    }
    let mut shapes = Vec::new();
    for entry in output.shapes {
        flatten(entry.shape, &mut shapes);
    }
    shapes
}

fn fills(shapes: &[Shape]) -> Vec<Color32> {
    shapes
        .iter()
        .filter_map(|s| match s {
            Shape::Path(p) if p.fill != Color32::TRANSPARENT => Some(p.fill),
            _ => None,
        })
        .collect()
}

#[test]
fn card_colors_follow_scheme_and_nearest_sheet_without_leaking() {
    for dark in [true, false] {
        for dynamic in [true, false] {
            let ctx = Context::default();
            let mut c = if dynamic {
                Colors::platform_dynamic(dark)
            } else {
                Colors::fixed(dark)
            };
            c.secondary_container = Color32::from_rgb(18, 210, 222);
            c.surface_container = Color32::from_rgb(126, 53, 105);
            c.apply(&ctx);
            let expected = match (dynamic, dark) {
                (true, true) => {
                    crate::nav::mix_oklab(c.on_surface_container, c.secondary_container, 0.30)
                        .to_opaque()
                        .gamma_multiply_u8(31)
                }
                (true, false) => crate::nav::mix_oklab(c.background, c.secondary_container, 0.32)
                    .to_opaque()
                    .gamma_multiply_u8(158),
                (false, true) => c.on_surface_container.to_opaque().gamma_multiply_u8(20),
                (false, false) => c.surface_container.gamma_multiply_u8(140),
            };
            let opaque = if dynamic || !dark {
                c.surface_container
            } else {
                expected
            };
            let shapes = frame(&ctx, 0., vec![], |ui| {
                let body = |ui: &mut Ui| {
                    assert_eq!(
                        ui.visuals().override_text_color,
                        Some(c.on_surface_container)
                    );
                    ui.set_min_height(36.);
                };
                GlassCard::new().show(ui, body);
                GlassCard::sheet_content(ui, false, |ui| {
                    GlassCard::new().show(ui, body);
                    GlassCard::sheet_content(ui, true, |ui| {
                        GlassCard::new().show(ui, body);
                    });
                    GlassCard::new()
                        .color(Color32::GREEN)
                        .content_color(Color32::RED)
                        .show(ui, |ui| {
                            assert_eq!(ui.visuals().override_text_color, Some(Color32::RED));
                            ui.set_min_height(36.);
                        });
                    assert_eq!(GlassCard::default_color(ui), opaque);
                });
                assert_eq!(GlassCard::default_color(ui), expected);
            });
            assert_eq!(
                fills(&shapes),
                vec![expected, opaque, expected, Color32::GREEN]
            );
        }
    }
}

#[test]
fn card_darkness_follows_linear_background_not_appearance_flag() {
    let ctx = Context::default();
    let mut c = Colors::fixed(false);
    c.background = Color32::from_gray(187);
    c.on_surface_container = Color32::RED;
    c.apply(&ctx);
    frame(&ctx, 0., vec![], |ui| {
        assert!(!ui.visuals().dark_mode);
        assert_eq!(
            GlassCard::default_color(ui),
            Color32::RED.gamma_multiply_u8(20)
        );
    });
}

#[test]
fn asymmetric_margins_leave_nested_card_untextured() {
    let ctx = Context::default();
    let texture = TextureId::User(4);
    let shapes = frame(&ctx, 0., vec![], |ui| {
        let outer = GlassSurface::new()
            .backdrop_texture(texture)
            .padding(24)
            .show(ui, |ui| {
                let margin = Margin {
                    left: 3,
                    top: 7,
                    right: 11,
                    bottom: 19,
                };
                let inner = GlassCard::new().inside_margin(margin).show(ui, |ui| {
                    ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::hover())
                        .0
                });
                assert_eq!(inner.inner.min - inner.response.rect.min, vec2(3., 7.));
                assert_eq!(inner.response.rect.max - inner.inner.max, vec2(11., 19.));
                inner.response.rect
            });
        assert_eq!(outer.inner.min - outer.response.rect.min, Vec2::splat(24.));
        assert_eq!(outer.response.rect.max - outer.inner.max, Vec2::splat(24.));
    });
    assert_eq!(
        shapes
            .iter()
            .filter(|s| matches!(s,Shape::Mesh(m) if m.texture_id==texture))
            .count(),
        1
    );
    assert_eq!(fills(&shapes).len(), 1);
}

fn triangle(rect: Rect, rtl: bool) -> Vec<Pos2> {
    let mut path = vec![rect.left_top(), rect.right_top(), rect.left_bottom()];
    if rtl {
        path.reverse();
    }
    path
}

#[test]
fn custom_fallback_clips_child_texture_and_preserves_interpolated_uvs() {
    let ctx = Context::default();
    let texture = TextureId::User(6);
    let shapes = frame(&ctx, 0., vec![], |ui| {
        GlassSurface::new()
            .fallback_shape(triangle)
            .stroke(false)
            .shadow(false)
            .show(ui, |ui| {
                let rect = ui.allocate_exact_size(Vec2::splat(100.), Sense::hover()).0;
                let expanded = rect.expand(10.);
                ui.painter().image(
                    texture,
                    expanded,
                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                    Color32::WHITE,
                );
            });
    });
    let child = shapes
        .iter()
        .find_map(|s| match s {
            Shape::Mesh(mesh) if mesh.texture_id == texture => Some(mesh),
            _ => None,
        })
        .unwrap();
    assert!(child.is_valid() && !child.indices.is_empty());
    for v in &child.vertices {
        assert!(v.pos.x >= -0.001 && v.pos.y >= -0.001 && v.pos.x + v.pos.y <= 100.001);
        assert!((v.pos - (pos2(-10., -10.) + v.uv.to_vec2() * 120.)).length() < 0.001);
    }
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::splat(100.));
    let surface = GlassSurface::new().fallback_shape(triangle);
    assert_eq!(surface.resolve(rect, true).1, triangle(rect, false));
    assert_eq!(
        surface.backdrop_texture(texture).resolve(rect, false).1,
        GlassShape::default().contour(rect, false)
    );
    assert!(
        clip::convex_path(
            vec![
                rect.left_top(),
                rect.right_top(),
                rect.center(),
                rect.right_bottom(),
                rect.left_bottom()
            ],
            rect
        )
        .is_none()
    );
}
