// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Real pointer and keyboard regressions for the shared Slider.kt gestures.
use super::*;
use crate::RangeSlider;
use egui::{CentralPanel, Context, Event, Frame, FullOutput, Modifiers, RawInput};

fn frame(ctx: &Context, events: Vec<Event>, mut show: impl FnMut(&mut Ui)) -> FullOutput {
    ctx.run(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::splat(320.))),
            events,
            ..Default::default()
        },
        |ctx| {
            CentralPanel::default()
                .frame(Frame::NONE)
                .show(ctx, |ui| show(ui));
        },
    )
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

fn press(pos: Pos2) -> Vec<Event> {
    vec![Event::PointerMoved(pos), button(pos, true)]
}

fn tap(pos: Pos2) -> Vec<Event> {
    let mut events = press(pos);
    events.push(button(pos, false));
    events
}

#[test]
fn rejected_cross_axis_drags_never_rearm_during_the_same_press() {
    for kind in 0..3 {
        let ctx = Context::default();
        let mut value = 25.;
        let mut range = [20., 80.];
        let mut run = |events| {
            frame(&ctx, events, |ui| {
                let response = if kind == 2 {
                    ui.add(RangeSlider::new(&mut range, 0.0..=100.).width(228.))
                } else {
                    let slider = Slider::new(&mut value, 0.0..=100.).width(228.);
                    ui.add(if kind == 1 { slider.vertical() } else { slider })
                };
                assert!(!response.changed(), "kind {kind}");
            });
        };
        let pos = |along, cross| {
            if kind == 1 {
                pos2(cross, along)
            } else {
                pos2(along, cross)
            }
        };
        run(vec![]);
        run(press(pos(114., 14.)));
        run(vec![Event::PointerMoved(pos(122., 48.))]);
        run(vec![Event::PointerMoved(pos(165., 16.))]);
        run(vec![button(pos(165., 16.), false)]);
        assert_eq!(value, 25.);
        assert_eq!(range, [20., 80.]);
    }
}

#[test]
fn coalesced_pointer_moves_keep_the_first_direction_that_exceeded_slop() {
    let ctx = Context::default();
    let mut value = 25.;
    let mut run = |events| {
        frame(&ctx, events, |ui| {
            ui.add(Slider::new(&mut value, 0.0..=100.).width(228.));
        });
        value
    };
    let down = pos2(114., 14.);
    let cross = pos2(116., 52.);
    let along = pos2(164., 14.);
    run(vec![]);
    run(press(down));
    assert_eq!(
        run(vec![Event::PointerMoved(cross), Event::PointerMoved(along)]),
        25.
    );
    assert_eq!(run(vec![button(along, false)]), 25.);
    run(press(down));
    assert_eq!(
        run(vec![Event::PointerMoved(along), Event::PointerMoved(cross)]),
        51.
    );
}

#[test]
fn a_sub_slop_tap_uses_the_down_position_and_a_cancelled_touch_stays_cancelled() {
    let ctx = Context::default();
    let mut value = 0.;
    let mut run = |events| {
        frame(&ctx, events, |ui| {
            ui.add(Slider::new(&mut value, 0.0..=100.).width(228.));
        });
        value
    };
    run(vec![]);
    let origin = pos2(114., 14.);
    run(press(origin));
    let up = origin + vec2(4., 0.);
    assert_eq!(run(vec![Event::PointerMoved(up), button(up, false)]), 50.);
    run(press(origin));
    let moved = origin + vec2(50., 0.);
    assert_eq!(run(vec![Event::PointerMoved(moved)]), 75.);
    run(vec![Event::Touch {
        device_id: egui::TouchDeviceId(1),
        id: egui::TouchId(5),
        phase: egui::TouchPhase::Cancel,
        pos: moved,
        force: None,
    }]);
    assert_eq!(
        run(vec![Event::PointerMoved(origin), button(origin, false)]),
        75.
    );
    assert_eq!(run(tap(origin)), 50.);
}

#[test]
fn range_hands_a_drag_to_the_other_thumb_without_losing_grab_offset() {
    for lower in [true, false] {
        let ctx = Context::default();
        let mut range = [2., 6.];
        let mut run = |events| {
            frame(&ctx, events, |ui| {
                ui.add(RangeSlider::new(&mut range, 0.0..=8.).width(228.).steps(7));
            });
            range
        };
        let at = |value: f32| pos2(14. + value * 25. + 5., 14.);
        let (from, to, end) = if lower { (2., 6., 7.) } else { (6., 2., 1.) };
        run(vec![]);
        run(press(at(from)));
        assert_eq!(run(vec![Event::PointerMoved(at(to))]), [to, to]);
        let expected = if lower { [to, end] } else { [end, to] };
        assert_eq!(run(vec![Event::PointerMoved(at(end))]), expected);
        assert_eq!(run(vec![button(at(end), false)]), expected);
    }
}

#[test]
fn range_overlap_preserves_last_thumb_when_the_other_center_is_closer() {
    let ctx = Context::default();
    let mut range = [44., 56.];
    let mut run = |events| {
        frame(&ctx, events, |ui| {
            ui.add(RangeSlider::new(&mut range, 0.0..=100.).width(228.));
        });
        range
    };
    let at = |v: f32| pos2(14. + v * 2., 14.);
    run(vec![]);
    run(tap(at(56.)));
    run(press(at(49.)));
    assert_eq!(run(vec![Event::PointerMoved(at(69.))]), [44., 76.]);
}

fn key(key: Key) -> Vec<Event> {
    [true, false]
        .map(|pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        })
        .into()
}

#[test]
fn continuous_custom_marks_are_pointer_only_and_exclude_the_boundary() {
    let ctx = Context::default();
    let mut range = [20., 80.];
    let mut run = |events| {
        frame(&ctx, events, |ui| {
            ui.add(
                RangeSlider::new(&mut range, 0.0..=100.)
                    .width(228.)
                    .key_points(&[0., 20., 40., 60., 80., 100.])
                    .show_key_points(true),
            );
        });
        range
    };
    let at = |v: f32| pos2(14. + v * 2., 14.);
    run(vec![]);
    run(tap(at(20.)));
    assert_eq!(run(key(Key::ArrowRight)), [21., 80.]);
    assert_eq!(run(tap(at(61.))), [21., 60.]);
    assert_eq!(run(tap(at(82.))), [21., 82.]);
    assert_eq!(run(tap(at(66.))), [21., 66.]);
    let marks = SliderPoints {
        values: Some(&[80., 20., 23.]),
        threshold: 0.04,
    };
    assert_eq!(marks.snap(22., 0., 100.), 23.);
    assert_eq!(marks.snap(76., 0., 100.), 76.);
    assert_eq!(marks.snap(21.5, 100., 0.), 20.);
}

#[test]
fn vertical_slider_uses_its_actual_thickness_and_continuous_marks() {
    let ctx = Context::default();
    let mut value = 50.;
    let mut run = |events| {
        let output = frame(&ctx, events, |ui| {
            let hit = ui.add(
                Slider::new(&mut value, 0.0..=100.)
                    .width(160.)
                    .thickness(25.)
                    .vertical()
                    .key_points(&[0., 25., 50., 75., 100.])
                    .show_key_points(true),
            );
            assert_eq!(hit.rect.size(), vec2(25., 160.));
        });
        (value, output)
    };
    let (_, out) = run(vec![]);
    let circles = out
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            Shape::Circle(c) => Some((c.center, c.radius)),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(circles.len(), 6);
    assert_eq!(circles[0], (pos2(12.5, 147.5), 25. / 7.5));
    assert_eq!(circles[4], (pos2(12.5, 12.5), 25. / 7.5));
    assert_eq!(circles[5], (pos2(12.5, 80.), 9.));
    let at = |v: f32| pos2(12.5, 147.5 - v * 1.35);
    assert!((run(tap(at(35.))).0 - 35.).abs() < 0.001);
    assert_eq!(run(tap(at(74.))).0, 75.);
    assert_eq!(run(key(Key::ArrowUp)).0, 76.);
}

#[test]
fn disabled_magnets_and_discrete_steps_keep_independent_visible_marks() {
    let ctx = Context::default();
    for (steps, threshold, expected) in [(0, 0., 41.), (0, 0.02, 40.), (3, 0.2, 50.)] {
        let mut value = 0.;
        let mut run = |events| {
            frame(&ctx, events, |ui| {
                ui.add(
                    Slider::new(&mut value, 0.0..=100.)
                        .width(228.)
                        .steps(steps)
                        .key_points(&[0., 40., 100.])
                        .show_key_points(true)
                        .magnet_threshold(threshold),
                );
            })
        };
        let out = run(vec![]);
        assert!(
            out.shapes
                .iter()
                .any(|s| matches!(&s.shape, Shape::Circle(c)
            if c.center == pos2(94., 14.) && c.radius < 4.))
        );
        run(tap(pos2(96., 14.)));
        assert_eq!(value, expected);
    }
}

#[test]
fn mirrored_range_hands_off_to_the_upper_value_when_dragged_left() {
    let ctx = Context::default();
    let mut range = [2., 6.];
    let mut run = |events| {
        frame(&ctx, events, |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                ui.add(RangeSlider::new(&mut range, 0.0..=8.).width(228.).steps(7));
            });
        });
        range
    };
    let at = |value: f32| pos2(320. - 14. - value * 25., 14.);
    run(vec![]);
    run(press(at(2.)));
    assert_eq!(run(vec![Event::PointerMoved(at(6.))]), [6., 6.]);
    assert_eq!(run(vec![Event::PointerMoved(at(7.))]), [6., 7.]);
    run(vec![button(at(7.), false)]);
    assert_eq!(run(key(Key::ArrowLeft)), [6., 8.]);
}

#[test]
fn range_drag_masks_the_track_and_draws_true_size_marks_under_the_thumbs() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut range = [1., 3.];
    let mut run = |events| {
        frame(&ctx, events, |ui| {
            ui.add(
                RangeSlider::new(&mut range, 0.0..=4.)
                    .width(228.)
                    .steps(3)
                    .show_key_points(true),
            );
        })
    };
    run(vec![]);
    run(press(pos2(64., 14.)));
    let out = run(vec![Event::PointerMoved(pos2(88., 14.))]);
    let dots = out
        .shapes
        .iter()
        .filter(|s| {
            matches!(&s.shape,
        Shape::Circle(c) if (c.radius - 3.855).abs() < 0.001)
        })
        .count();
    assert_eq!(dots, 5);
    let mask = |out: &FullOutput| {
        out.shapes.iter().any(|s| {
            matches!(&s.shape,
        Shape::Path(p) if p.fill == Color32::from_black_alpha(11))
        })
    };
    assert!(mask(&out));
    assert!(!mask(&run(vec![button(pos2(88., 14.), false)])));
}
