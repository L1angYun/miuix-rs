// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{CentralPanel, Context, Event, Frame, Modifiers, PointerButton, RawInput, Shape};

#[test]
fn native_horizontal_row_grows_for_the_icon_but_tiny_faces_are_inert() {
    let _ = Context::default().run(Default::default(), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            ui.spacing_mut().interact_size.y = 18.;
            ui.horizontal(|ui| {
                let r = ui.add(IconButton::symbol(Symbol::Edit, "Edit"));
                assert_eq!(r.interact_rect.size(), Vec2::splat(40.));
            });
            for size in [0., 3., -1.] {
                let icon = ui.add(IconButton::symbol(Symbol::Edit, "Edit").size(size));
                let fab = ui.add(FloatingActionButton::new("+", "Add").size(size));
                for button in [icon, fab] {
                    assert_eq!(button.sense, Sense::hover());
                }
            }
            let small = ui.add(IconButton::new("+", "Add").min_height(3.).min_width(42.));
            assert_eq!(small.rect.size(), vec2(42., 3.));
            assert_eq!(small.sense, Sense::hover());
        });
    });
}

#[test]
fn fab_uses_a_blurred_shadow_and_honors_custom_geometry_and_transparency() {
    for (elevation, blur) in [(None, 10.), (Some(0.), 0.), (Some(8.), 20.)] {
        let out = Context::default().run(Default::default(), |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let mut fab = FloatingActionButton::symbol(Symbol::Link, "Link")
                    .min_width(84.)
                    .min_height(48.)
                    .corner_radius(12.)
                    .container_color(Color32::TRANSPARENT);
                if let Some(elevation) = elevation {
                    fab = fab.shadow_elevation(elevation);
                }
                let r = ui.add(fab);
                assert_eq!(r.interact_rect.size(), vec2(84., 48.));
            });
        });
        let shadows: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|entry| match &entry.shape {
                Shape::Rect(r) if r.blur_width > 0. => Some(r),
                Shape::Circle(_) => panic!("transparent face painted a solid circle"),
                _ => None,
            })
            .collect();
        if blur == 0. {
            assert!(shadows.is_empty());
        } else {
            assert_eq!(shadows.len(), 1);
            assert_eq!(shadows[0].blur_width, blur);
            assert_eq!(shadows[0].corner_radius.nw, 12);
            assert_eq!(shadows[0].rect.size(), vec2(84., 48.));
        }
    }
}

#[test]
fn held_indication_uses_theme_ink_without_scaling_the_face_or_triggering_a_click() {
    for palette in [Palette::LIGHT, Palette::DARK] {
        let ctx = Context::default();
        palette.apply(&ctx);
        ctx.style_mut(|s| s.animation_time = 0.);
        for (held, enabled) in [(false, true), (true, true), (true, false), (false, true)] {
            let out = ctx.run(Default::default(), |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let r = ui.add_enabled(
                        enabled,
                        IconButton::new("+", "Add")
                            .content_color(Color32::GREEN)
                            .hold_down(held),
                    );
                    assert!(!r.clicked());
                });
            });
            let faces: Vec<_> = out
                .shapes
                .iter()
                .filter_map(|entry| match &entry.shape {
                    Shape::Circle(c) => Some((c.radius, c.fill)),
                    _ => None,
                })
                .collect();
            if held && enabled {
                assert_eq!(
                    faces,
                    [(20., palette.on_background.gamma_multiply(20. / 255.))]
                );
            } else {
                assert!(faces.is_empty());
            }
        }
    }
}

#[test]
fn press_survives_release_for_200_ms_but_external_hold_takes_precedence() {
    let ctx = Context::default();
    Palette::DARK.apply(&ctx);
    ctx.style_mut(|s| s.animation_time = 0.);
    let pos = pos2(20., 20.);
    let click = |pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let frame = |time, events, held| {
        let mut result = None;
        let _ = ctx.run(
            RawInput {
                time: Some(time),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let r = ui.add(IconButton::symbol(Symbol::Edit, "Edit").hold_down(held));
                    let state = ui
                        .data(|d| d.get_temp::<Indication>(r.id.with("icon.indication")))
                        .unwrap();
                    result = Some((r.clicked(), state.motion.position.x));
                });
            },
        );
        result.unwrap()
    };
    frame(0., vec![], false);
    frame(0.1, vec![Event::PointerMoved(pos), click(true)], false);
    assert!(frame(0.2, vec![click(false)], false).0);
    assert_eq!(
        frame(0.3, vec![Event::PointerMoved(pos2(80., 80.))], false),
        (false, 36. / 255.)
    );
    assert_eq!(frame(0.35, vec![], true), (false, 20. / 255.));
    assert_eq!(frame(0.39, vec![], false), (false, 36. / 255.));
    assert_eq!(frame(0.41, vec![], false), (false, 0.));
}

#[test]
fn hover_spring_settles_and_a_canceled_drag_has_no_release_hold() {
    let ctx = Context::default();
    Palette::LIGHT.apply(&ctx);
    let pos = pos2(20., 20.);
    let outside = pos2(80., 80.);
    let frame = |events| {
        let mut result = None;
        let _ = ctx.run(
            RawInput {
                time: Some(ctx.cumulative_frame_nr() as f64 / 60.),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let r = ui.add(IconButton::symbol(Symbol::Edit, "Edit"));
                    assert!(!r.clicked());
                    result = ui.data(|d| d.get_temp::<Indication>(r.id.with("icon.indication")));
                });
            },
        );
        let state = result.unwrap();
        assert!(state.motion.position.is_finite() && state.motion.velocity.is_finite());
        state
    };
    frame(vec![]);
    let first = frame(vec![Event::PointerMoved(pos)]).motion.position.x;
    assert!(first > 0. && first < 0.08);
    for _ in 0..50 {
        frame(vec![]);
    }
    assert_eq!(frame(vec![]).motion.position.x, 0.08);
    let event = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    assert!(frame(vec![event(pos, true)]).active[0]);
    frame(vec![Event::PointerMoved(outside)]);
    let released = frame(vec![event(outside, false)]);
    assert!(!released.active[0] && released.release.is_none());
}
