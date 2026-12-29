// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from NavigationExpansionSection.kt (Apache-2.0).

use egui::{
    Color32, CursorIcon, Frame, Margin, Mesh, PointerButton, Pos2, Rect, Response, Sense, Shape,
    Stroke, Ui, Vec2, WidgetInfo, WidgetType, pos2, vec2,
};
use miuix::{
    ArrowPreference, Colors, SmallTitle, Text,
    nav::{NavSourceShape, NavTransitionSource},
    typography::{paint_galley, uses_platform_metrics},
};

const ROUNDED: NavSourceShape = NavSourceShape::Corners([16.; 4]);

fn star() -> NavSourceShape {
    use std::f64::consts::{FRAC_PI_2, PI};
    let points = (0..10)
        .map(|i| {
            let (sin, cos) = (-FRAC_PI_2 + f64::from(i) * PI / 5.).sin_cos();
            let r = if i % 2 == 0 { 0.5 } else { 0.25 };
            pos2(0.5 + r * cos as f32, 0.5 + r * sin as f32)
        })
        .collect();
    NavSourceShape::Polygon(points)
}

/// The full-width preference and the three sources below it are one list
/// item. Finish the row even on a click so the scroll range stays unchanged.
pub(super) fn section(ui: &mut Ui, squircle: bool) -> Option<NavTransitionSource> {
    ui.push_id("nav_expansion", |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let colors = Colors::of(ui);
        let color = colors.surface_container;
        ui.add(SmallTitle::new("Component expansion"));
        let mut selected = Frame::NONE
            .inner_margin(Margin::symmetric(12, 0))
            .show(ui, |ui| {
                let mut activated = false;
                let (_, source) = NavTransitionSource::capture_on_click(ui, ROUNDED, color, |ui| {
                    let background = ui.painter().add(Shape::Noop);
                    let response = ui.add(
                        ArrowPreference::new("Push another Navigation page")
                            .summary("Component expansion"),
                    );
                    let outline = ROUNDED.outline(response.rect, squircle);
                    activated = clicked(ui, &response, &outline);
                    ui.painter().set(
                        background,
                        Shape::convex_polygon(outline, color, Stroke::NONE),
                    );
                    response
                });
                source.filter(|_| activated)
            })
            .inner;
        ui.add_space(12.);
        let width = ui.available_width().min(360.);
        let side = ((width - 48.) / 3.).max(0.);
        let (row, _) = ui.allocate_exact_size(vec2(width, side), Sense::hover());
        if side > 0. {
            for (key, shape) in [(3, ROUNDED), (4, NavSourceShape::Circle), (5, star())] {
                let x = 12. + (key - 3) as f32 * (side + 12.);
                let rect = Rect::from_min_size(row.min + vec2(x, 0.), Vec2::splat(side));
                let outline = shape.outline(rect, squircle);
                let concave = matches!(shape, NavSourceShape::Polygon(_));
                let (response, source) =
                    NavTransitionSource::capture_on_click(ui, shape, color, |ui| {
                        let id = ui.id().with(("expansion", key));
                        let response = ui.interact(rect, id, Sense::click());
                        response.widget_info(|| {
                            WidgetInfo::labeled(WidgetType::Button, response.enabled(), "Title")
                        });
                        if ui.is_rect_visible(rect) {
                            paint_card(ui, &response, &outline, concave, &colors);
                        }
                        response
                    });
                if clicked(ui, &response, &outline) {
                    selected = source;
                }
            }
        }
        ui.add_space(12.);
        // At zero progress the source is the only visible copy. The host
        // hides the live source once the expanding surface takes over.
        selected
    })
    .inner
}

fn contains(points: &[Pos2], pos: Pos2) -> bool {
    let mut inside = false;
    for (&a, &b) in points.iter().zip(points.iter().cycle().skip(1)) {
        if (a.y > pos.y) != (b.y > pos.y) && pos.x < a.x + (b.x - a.x) * (pos.y - a.y) / (b.y - a.y)
        {
            inside = !inside;
        }
    }
    inside
}

// egui tests the bounding box. A press starting in a transparent notch must
// not activate a card even if it ends a couple of points inside its shape.
fn clicked(ui: &Ui, response: &Response, outline: &[Pos2]) -> bool {
    if !response.clicked() && !response.is_pointer_button_down_on() {
        return false;
    }
    let id = response.id.with("inside_source");
    let pressed = ui.input(|i| {
        i.events.iter().rev().find_map(|event| match event {
            egui::Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: true,
                ..
            } => Some(*pos),
            _ => None,
        })
    });
    if let Some(pos) = pressed {
        let local = ui
            .ctx()
            .layer_transform_from_global(ui.layer_id())
            .unwrap_or_default()
            * pos;
        ui.data_mut(|d| d.insert_temp(id, contains(outline, local)));
    }
    response.clicked()
        && (!response.clicked_by(PointerButton::Primary)
            || (response
                .interact_pointer_pos()
                .is_some_and(|p| contains(outline, p))
                && ui.data(|d| d.get_temp::<bool>(id).unwrap_or(true))))
}

fn centered_title(rect: Rect, size: Vec2, density: f32) -> Pos2 {
    // Compose's Box centers the measured child, with half pixels toward
    // the end. Quantize each dimension before subtracting egui's 1/32pt sizes.
    let spare = (rect.size() * density).round() - (size * density).round();
    rect.min + ((spare + Vec2::splat(1.)) * 0.5).floor() / density
}

fn paint_card(ui: &Ui, response: &Response, outline: &[Pos2], concave: bool, colors: &Colors) {
    let rect = response.rect;
    let ink = colors.on_surface_container;
    let hover = response.hover_pos().is_some_and(|p| contains(outline, p));
    if hover {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    // NavigationExpansionSection uses Card(onClick) with showIndication
    // disabled. Keep its recorded surface the same color as the expansion.
    let fill = colors.surface_container;
    if concave {
        ui.painter()
            .add(star_mesh(rect, outline, fill, ui.pixels_per_point()));
    } else {
        ui.painter()
            .add(Shape::convex_polygon(outline.to_vec(), fill, Stroke::NONE));
    }
    if response.has_focus() {
        ui.painter().add(Shape::closed_line(
            outline.to_vec(),
            ui.visuals().selection.stroke,
        ));
    }
    let clip = if concave {
        Rect::from_center_size(rect.center(), rect.size() * vec2(0.42, 0.25))
    } else {
        rect
    };
    let text = Text::new("Title")
        .color(ink)
        .max_lines(1)
        .layout(ui, clip.size());
    let origin = if uses_platform_metrics(ui) {
        centered_title(rect, text.size, ui.pixels_per_point())
    } else {
        rect.center() - text.size * 0.5
    };
    paint_galley(&ui.painter_at(clip), origin + text.offset, text.galley, ink);
}

// Store an ordinary mesh in the captured source. Convex fills bridge the
// five notches, and a GPU callback would tie the snapshot to its first frame.
fn star_mesh(rect: Rect, points: &[Pos2], color: Color32, density: f32) -> Mesh {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.center(), color);
    let feather = (0.5 / density).min(rect.width() * 0.04);
    let count = points.len();
    for (i, &point) in points.iter().enumerate() {
        let next = (i + 1) % count;
        let a = (point - points[(i + count - 1) % count])
            .normalized()
            .rot90();
        let b = (points[next] - point).normalized().rot90();
        let offset = (a + b) * (feather / (1. + a.dot(b)).max(0.25));
        mesh.colored_vertex(point - offset, color);
        mesh.colored_vertex(point + offset, Color32::TRANSPARENT);
        let j = (2 * i + 1) as u32;
        let k = (2 * next + 1) as u32;
        mesh.add_triangle(0, j, k);
        mesh.add_triangle(j, j + 1, k);
        mesh.add_triangle(k, j + 1, k + 1);
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{CentralPanel, Context, Event, FullOutput, Modifiers, RawInput};

    fn frame(ctx: &Context, events: Vec<Event>) -> (Option<NavTransitionSource>, FullOutput) {
        let mut selected = None;
        let output = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 360.))),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    selected = section(ui, true);
                });
            },
        );
        (selected, output)
    }

    fn click(ctx: &Context, down: Pos2, up: Pos2) -> (Option<NavTransitionSource>, FullOutput) {
        let events = |pos, pressed| {
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]
        };
        assert!(frame(ctx, events(down, true)).0.is_none());
        frame(ctx, events(up, false))
    }

    fn titles(output: &FullOutput) -> usize {
        output
            .shapes
            .iter()
            .filter(|s| matches!(&s.shape, Shape::Text(text) if text.galley.text() == "Title"))
            .count()
    }

    #[test]
    fn each_source_has_a_distinct_anchor_and_remains_visible_on_click() {
        let ctx = Context::default();
        let mut anchors = std::collections::HashSet::new();
        // The preference uses all 420 points. Only the row has a 360-point cap.
        for pos in [
            pos2(392., 71.),
            pos2(64., 173.),
            pos2(180., 173.),
            pos2(296., 173.),
        ] {
            assert_eq!(titles(&frame(&ctx, vec![]).1), 3);
            let (selected, output) = click(&ctx, pos, pos);
            assert!(anchors.insert(selected.expect("missing expansion source").anchor));
            assert_eq!(titles(&output), 3);
            assert!(output.shapes.iter().any(|s| {
                matches!(&s.shape, Shape::Text(t) if t.galley.text() == "Push another Navigation page")
            }));
        }
        let pos = pos2(296., 173.);
        assert!(anchors.contains(&click(&ctx, pos, pos).0.unwrap().anchor));
    }

    #[test]
    fn shape_cards_keep_their_source_color_through_press_and_keyboard_activation() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let idle = frame(&ctx, vec![]).1;
        let cards: Vec<_> = idle
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text() == "Title" => {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            })
            .collect();
        assert_eq!(cards.len(), 3);
        for pos in cards {
            let fill = |output: &FullOutput| {
                output
                    .shapes
                    .iter()
                    .find_map(|s| {
                        if !s.shape.visual_bounding_rect().contains(pos) {
                            return None;
                        }
                        match &s.shape {
                            Shape::Path(path) => Some(path.fill),
                            Shape::Mesh(mesh) => Some(mesh.vertices[0].color),
                            _ => None,
                        }
                    })
                    .expect("missing card")
            };
            let hover = frame(&ctx, vec![Event::PointerMoved(pos)]).1;
            let pointer = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            let down = frame(&ctx, vec![pointer(true)]).1;
            let (source, up) = frame(&ctx, vec![pointer(false)]);
            let source = source.unwrap();
            for output in [&idle, &hover, &down, &up] {
                assert_eq!(fill(output), source.color);
            }
            ctx.memory_mut(|m| m.request_focus(source.anchor));
            let enter = |pressed| Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            };
            let (focused, keyboard) = frame(&ctx, vec![enter(true), enter(false)]);
            assert_eq!(focused.unwrap().anchor, source.anchor);
            assert_eq!(fill(&keyboard), source.color);
        }
    }

    #[test]
    fn rounded_corners_gaps_and_the_star_notch_are_not_clickable() {
        let ctx = Context::default();
        frame(&ctx, vec![]);
        for point in [
            pos2(13., 122.),
            pos2(122., 173.),
            pos2(132., 125.),
            pos2(296., 208.),
        ] {
            let (selected, output) = click(&ctx, point, point);
            assert!(selected.is_none(), "transparent at {point:?}");
            assert_eq!(titles(&output), 3);
        }
        // The lower notch starts 26 points below the center.
        let outside = pos2(296., 201.);
        let inside = pos2(296., 198.);
        assert!(click(&ctx, outside, inside).0.is_none());
        assert!(click(&ctx, inside, outside).0.is_none());
        assert!(click(&ctx, inside, inside).0.is_some());
    }

    #[test]
    fn centered_title_rounds_the_child_and_box_before_sharing_odd_pixels() {
        for scale in [1.25, 1.5, 1.75, 2.] {
            let min = pos2(9., 15.);
            let rect = Rect::from_min_size(min, vec2(100.98, 100.98) / scale);
            let text = vec2(60.02, 31.02) / scale;
            let offset = (centered_title(rect, text, scale) - min) * scale;
            // 101 - 60 = 41 leaves the extra pixel at the leading edge.
            // 101 - 31 = 70 leaves exactly equal space above and below.
            assert_eq!(offset.round(), vec2(21., 35.));
            assert!((offset - offset.round()).length() < 0.001);
        }
    }

    #[test]
    fn star_uses_a_regular_mesh_with_transparent_physical_pixel_edges() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::splat(104.));
        let points = star().outline(rect, true);
        assert_eq!(points.len(), 10);
        for density in [1., 1.5, 2.] {
            let mesh = star_mesh(rect, &points, Color32::WHITE, density);
            assert!(mesh.is_valid());
            assert_eq!(mesh.indices.len(), 90);
            let edge = (points[1] - points[0]).normalized().rot90();
            let (inner, outer) = (mesh.vertices[1], mesh.vertices[2]);
            assert_eq!(outer.color.a(), 0);
            assert_eq!(inner.color.a(), 255);
            assert!(((outer.pos - inner.pos).dot(edge) * density - 1.).abs() < 0.001);
        }
    }
}
