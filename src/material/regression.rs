// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{Context, Event, Modifiers, PointerButton, RawInput, TouchPhase, pos2};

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
    let draw = |time, events, enabled| {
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
fn feedback_and_indication_are_separate_and_keep_the_hit_rect() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    Palette::LIGHT.apply(&ctx);
    let sample = |feedback, show, held| {
        let mut hit = Rect::NOTHING;
        let commands = frame(&ctx, 0., vec![], |ui| {
            hit = GlassCard::new()
                .clickable(true)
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
    let (hit, bounds, plain) = sample(PressFeedbackType::None, false, true);
    assert_eq!(hit, bounds);
    assert_eq!(plain.len(), 1);
    let (pressed, smaller, held) = sample(PressFeedbackType::Sink, true, true);
    assert_eq!(hit, pressed);
    assert!(smaller.width() < bounds.width() && smaller.height() < bounds.height());
    assert_eq!(held, vec![plain[0], Color32::from_black_alpha(20)]);
    let (released, restored, colors) = sample(PressFeedbackType::Sink, true, false);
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
