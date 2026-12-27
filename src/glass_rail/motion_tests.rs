// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use egui::{Context, Event, Frame, FullOutput, Modifiers, PointerButton, RawInput};

struct Scene {
    ctx: Context,
    selected: usize,
    expanded: bool,
    rtl: bool,
    animate: bool,
}

impl Scene {
    fn new(expanded: bool, rtl: bool) -> Self {
        Self {
            ctx: Context::default(),
            selected: 0,
            expanded,
            rtl,
            animate: false,
        }
    }

    fn frame(&mut self, events: Vec<Event>) -> (Response, FullOutput) {
        let mut result = None;
        let out = self.ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800., 600.))),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| {
                        ui.style_mut().animation_time = if self.animate { 0.3 } else { 0. };
                        let layout = if self.rtl {
                            egui::Layout::right_to_left(egui::Align::Min)
                        } else {
                            egui::Layout::left_to_right(egui::Align::Min)
                        };
                        ui.with_layout(layout, |ui| {
                            result = Some(
                                ui.add(
                                    GlassNavigationRail::new(
                                        &mut self.selected,
                                        &["Home", "Library", "More"],
                                        &[Symbol::HomeScreen, Symbol::Book, Symbol::Settings],
                                    )
                                    .expanded(&mut self.expanded)
                                    .secondary_start(2)
                                    .overlay(true),
                                ),
                            );
                        });
                    });
            },
        );
        (result.unwrap(), out)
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

fn indicator(out: &FullOutput) -> Option<Rect> {
    out.shapes.iter().find_map(|entry| match &entry.shape {
        Shape::Path(path)
            if path.fill == Color32::BLACK.gamma_multiply(0.06)
                || path.fill == Color32::WHITE.gamma_multiply(0.12) =>
        {
            Some(Rect::from_points(&path.points))
        }
        _ => None,
    })
}

fn library(out: &FullOutput) -> Pos2 {
    out.shapes
        .iter()
        .find_map(|entry| match &entry.shape {
            Shape::Text(text) if text.galley.text() == "Library" => {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        })
        .unwrap()
}

#[test]
fn invalid_selection_stays_unset_until_a_user_selects_a_destination() {
    for expanded in [false, true] {
        let mut scene = Scene::new(expanded, false);
        scene.selected = usize::MAX;
        let (hit, out) = scene.frame(vec![]);
        assert_eq!(scene.selected, usize::MAX);
        assert!(!hit.changed());
        assert!(indicator(&out).is_none());
        let label = library(&out);
        scene.frame(vec![Event::PointerMoved(label), button(label, true)]);
        assert_eq!(scene.selected, usize::MAX);
        let (hit, out) = scene.frame(vec![button(label, false)]);
        assert!(hit.changed());
        assert_eq!(scene.selected, 1);
        assert!(indicator(&out).is_some());
        scene.selected = 3;
        let (hit, out) = scene.frame(vec![]);
        assert!(!hit.changed());
        assert_eq!(scene.selected, 3);
        assert!(indicator(&out).is_none());
    }
}

#[test]
fn interrupted_rebounds_restart_at_the_visible_panel_edge_in_both_directions() {
    for rtl in [false, true] {
        let mut scene = Scene::new(true, rtl);
        scene.animate = true;
        let edge = |scene: &mut Scene| {
            let rect = scene.frame(vec![]).0.rect;
            if rtl {
                800. - rect.right()
            } else {
                rect.left()
            }
        };
        assert_eq!(edge(&mut scene), MARGIN);
        for target in [false, true, false, true] {
            let before = edge(&mut scene);
            scene.expanded = target;
            let after = edge(&mut scene);
            assert!((before - after).abs() < 0.01, "{before} -> {after}");
            for _ in 0..5 {
                edge(&mut scene);
            }
        }
        for _ in 0..45 {
            edge(&mut scene);
        }
        assert_eq!(edge(&mut scene), MARGIN);
    }
}

#[test]
fn collapsed_toggle_dims_its_glyph_without_painting_a_press_background() {
    let mut scene = Scene::new(false, false);
    let (hit, out) = scene.frame(vec![]);
    let center = hit.rect.left_center() + vec2(28., 0.);
    let alpha = |out: &FullOutput| {
        out.shapes
            .iter()
            .find_map(|entry| match &entry.shape {
                Shape::Mesh(mesh) if mesh.calc_bounds().contains(center) => {
                    Some(mesh.vertices[0].color.a())
                }
                _ => None,
            })
            .unwrap()
    };
    let initial = alpha(&out);
    let (_, pressed) = scene.frame(vec![Event::PointerMoved(center), button(center, true)]);
    assert!(!scene.expanded);
    assert_eq!(alpha(&pressed), (initial as f32 * 0.6).round() as u8);
    assert!(
        !pressed
            .shapes
            .iter()
            .any(|entry| matches!(&entry.shape, Shape::Path(p)
        if (Rect::from_points(&p.points).size() - Vec2::splat(38.)).length() < 0.01))
    );
    let (_, released) = scene.frame(vec![button(center, false)]);
    assert_eq!(alpha(&released), initial);
    assert!(scene.expanded);
}

#[test]
fn halfway_labels_icons_and_badges_fly_from_the_unexpanded_slot() {
    let row = Rect::from_min_size(pos2(50., 20.), vec2(160., 40.));
    let (lead, _) = label_geometry(94., 60., 226., 0.5, true);
    for rtl in [false, true] {
        let x = |x| if rtl { row.right() - x } else { x - row.left() };
        for (badge, alpha, start, badge_x, badge_y) in [
            (0., 0., 32.5, 0., 0.),
            (6., 1., 30., 56.25, 11.5),
            (16., 1., 27.5, 52., 8.),
            (16., 0.5, 30., 50.25, 8.),
        ] {
            let (at, icon, bounds) = row_content(
                row,
                lead,
                0.5,
                vec2(60., 18.),
                Vec2::splat(badge),
                alpha,
                rtl,
            );
            assert_eq!(x(at.x + if rtl { 60. } else { 0. }), start);
            assert_eq!(x(icon.x), 10.5);
            if badge > 0. {
                assert_eq!(x(if rtl { bounds.right() } else { bounds.left() }), badge_x);
                assert_eq!(bounds.top() - row.top(), badge_y);
            }
        }
    }
    assert_eq!(label_geometry(34., 70., 226., 0.5, true), (0., 100.));
    assert_eq!(label_geometry(94., 60., 226., 0.5, false), (48., 166.));
}

#[test]
fn divider_flies_from_the_last_slot_and_compensates_for_scroll() {
    let panel = Rect::from_min_size(pos2(30., 10.), vec2(250., 500.));
    let slots = [52., 146., 226.];
    for rtl in [false, true] {
        for (t, x, y, width) in [
            (0., 158., 22., 56.),
            (0.5, 91., 83.125, 129.),
            (1., 24., 144.25, 202.),
        ] {
            let rect = divider_bounds(panel, &slots, 226., 20., t, rtl);
            let start = if rtl {
                panel.right() - rect.right()
            } else {
                rect.left() - panel.left()
            };
            assert_eq!(
                (start, rect.top() - panel.top(), rect.width()),
                (x, y, width)
            );
        }
    }
}

#[test]
fn secondary_icon_and_label_share_one_fade_after_the_divider_spring() {
    for rtl in [false, true] {
        let mut scene = Scene::new(false, rtl);
        scene.animate = true;
        scene.selected = 2;
        scene.frame(vec![]);
        scene.expanded = true;
        for _ in 0..4 {
            scene.frame(vec![]);
        }
        let (hit, out) = scene.frame(vec![]);
        let (row, text) = out
            .shapes
            .iter()
            .find_map(|entry| match &entry.shape {
                Shape::Text(text) if text.galley.text() == "More" => Some((entry.clip_rect, text)),
                _ => None,
            })
            .unwrap();
        let icon = out
            .shapes
            .iter()
            .find_map(|entry| match &entry.shape {
                Shape::Mesh(mesh) if entry.clip_rect == row => Some(mesh),
                _ => None,
            })
            .unwrap();
        let label_alpha = text.galley.job.sections[0].format.color.a();
        assert!((1..255).contains(&label_alpha));
        assert_eq!(icon.vertices[0].color.a(), label_alpha);
        let offset = if rtl {
            row.right() - text.pos.x - text.galley.size().x
        } else {
            text.pos.x - row.left()
        };
        assert!((offset - 48.).abs() < 0.01);
        let divider_y = out
            .shapes
            .iter()
            .find_map(|entry| match &entry.shape {
                Shape::LineSegment { points, stroke } if stroke.width == 0.5 => Some(points[0].y),
                _ => None,
            })
            .unwrap();
        let divider_t = (divider_y - hit.rect.top() - 22.25) / (164.25 - 22.);
        let row_t = (row.top() - hit.rect.top() - 3.) / (173. - 3.);
        assert!(divider_t > row_t && divider_t < 1., "{divider_t} {row_t}");
        let chip = indicator(&out).unwrap();
        assert!((chip.top() - row.top()).abs() < 0.01);
    }
}

#[test]
fn secondary_selection_uses_the_last_primary_only_while_collapsed() {
    let mut scene = Scene::new(false, false);
    scene.selected = 1;
    let primary = indicator(&scene.frame(vec![]).1).unwrap();
    scene.selected = 2;
    let (hit, out) = scene.frame(vec![]);
    assert!(!hit.changed());
    assert_eq!(indicator(&out), Some(primary));
    scene.expanded = true;
    let (hit, out) = scene.frame(vec![]);
    assert!(!hit.changed());
    assert_eq!(scene.selected, 2);
    assert_eq!(indicator(&out).unwrap().top(), hit.rect.top() + 173.);
}

#[test]
fn a_caller_can_reject_a_click_without_another_writeback() {
    for rtl in [false, true] {
        let mut scene = Scene::new(false, rtl);
        let (_, out) = scene.frame(vec![]);
        let original = indicator(&out).unwrap();
        let pos = library(&out);
        scene.frame(vec![Event::PointerMoved(pos), button(pos, true)]);
        let (response, _) = scene.frame(vec![button(pos, false)]);
        assert!(response.changed());
        assert_eq!(scene.selected, 1);
        scene.selected = 0;
        let (response, out) = scene.frame(vec![]);
        assert!(!response.changed());
        assert_eq!(scene.selected, 0);
        assert_eq!(indicator(&out), Some(original));
    }
}

#[test]
fn holding_through_reversible_motion_can_cancel_without_committing() {
    for rtl in [false, true] {
        let mut scene = Scene::new(false, rtl);
        scene.animate = true;
        let (_, out) = scene.frame(vec![]);
        let original = indicator(&out).unwrap();
        let pos = library(&out);
        scene.frame(vec![Event::PointerMoved(pos), button(pos, true)]);
        for expanded in [true, false] {
            scene.expanded = expanded;
            for _ in 0..50 {
                assert!(!scene.frame(vec![]).0.changed());
            }
        }
        let (_, out) = scene.frame(vec![]);
        assert!(
            out.shapes
                .iter()
                .any(|entry| matches!(&entry.shape, Shape::Path(path)
            if (path.fill == Color32::BLACK.gamma_multiply(0.16)
                || path.fill == Color32::WHITE.gamma_multiply(0.26))
                && Rect::from_points(&path.points).contains(pos)))
        );
        scene.frame(vec![Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: egui::TouchId(2),
            phase: egui::TouchPhase::Cancel,
            pos,
            force: None,
        }]);
        assert!(!scene.frame(vec![button(pos, false)]).0.changed());
        // The trailing edge has a 0.5 s period and settles later than the tint.
        for _ in 0..90 {
            scene.frame(vec![]);
        }
        assert_eq!(scene.selected, 0);
        assert_eq!(indicator(&scene.frame(vec![]).1), Some(original));
    }
}
