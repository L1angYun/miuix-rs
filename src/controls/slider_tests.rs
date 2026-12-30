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
fn custom_slider_colors_apply_to_both_tracks_and_only_the_requested_widget() {
    let ctx = Context::default();
    Colors::fixed(false).apply(&ctx);
    for range in [false, true] {
        for enabled in [false, true] {
            let custom = SliderColors {
                foreground: Color32::RED,
                disabled_foreground: Color32::YELLOW,
                background: Color32::GREEN,
                disabled_background: Color32::BLUE,
                thumb: Color32::WHITE,
                disabled_thumb: Color32::from_rgba_unmultiplied(255, 195, 0, 51),
                key_point: Color32::GRAY,
                key_point_foreground: Color32::BLACK,
            };
            let out = frame(&ctx, vec![], |ui| {
                let initial = SliderColors::of(ui);
                if range {
                    let mut values = [0., 0.25];
                    ui.add_enabled(
                        enabled,
                        RangeSlider::new(&mut values, 0.0..=1.)
                            .colors(custom)
                            .steps(1)
                            .show_key_points(true),
                    );
                } else {
                    let mut value = 0.25;
                    ui.add_enabled(
                        enabled,
                        Slider::new(&mut value, 0.0..=1.)
                            .colors(custom)
                            .steps(1)
                            .show_key_points(true),
                    );
                }
                assert_eq!(SliderColors::of(ui), initial);
            });
            let ink = out
                .shapes
                .iter()
                .filter_map(|entry| match &entry.shape {
                    Shape::Path(path) => Some(path.fill),
                    Shape::Circle(circle) => Some(circle.fill),
                    _ => None,
                })
                .collect::<Vec<_>>();
            let (bg, fg, thumb, selected, unselected) = if enabled {
                (
                    custom.background,
                    custom.foreground,
                    custom.thumb,
                    custom.key_point_foreground,
                    custom.key_point,
                )
            } else {
                (
                    custom.disabled_background,
                    custom.disabled_foreground,
                    custom.disabled_thumb,
                    Color32::from_rgba_unmultiplied(255, 195, 0, 31),
                    Color32::from_rgba_unmultiplied(255, 195, 0, 15),
                )
            };
            let mut expected = vec![bg, fg, selected, unselected, unselected, thumb];
            if range {
                expected.push(thumb);
            }
            assert_eq!(ink, expected);
        }
    }
}

#[test]
fn thin_range_tracks_clip_the_fixed_size_marks_to_both_caps() {
    for rtl in [false, true] {
        let ctx = Context::default();
        let mut rect = Rect::NOTHING;
        let output = frame(&ctx, vec![], |ui| {
            ui.scope_builder(
                egui::UiBuilder::new().ui_stack_info(crate::menus::direction_info(rtl)),
                |ui| {
                    let mut values = [0.25, 0.75];
                    rect = ui
                        .add(
                            RangeSlider::new(&mut values, 0.0..=1.)
                                .width(104.)
                                .thickness(4.)
                                .steps(1)
                                .show_key_points(true),
                        )
                        .rect;
                },
            );
        });
        let contour = crate::geometry::squircle_points(rect, 2.);
        let mut ends = [false; 2];
        for entry in &output.shapes {
            match &entry.shape {
                Shape::Circle(c) if c.radius > 2. => {
                    assert_eq!(entry.clip_rect.intersect(rect), entry.clip_rect);
                    assert_eq!(c.center.x, rect.center().x);
                }
                Shape::Vec(parts) => {
                    for part in parts {
                        let Shape::Mesh(m) = part else { continue };
                        assert!(m.is_valid());
                        for vertex in &m.vertices {
                            for (&a, &b) in contour.iter().zip(contour.iter().cycle().skip(1)) {
                                assert!((vertex.pos - a).dot((b - a).rot90()) < 0.001);
                            }
                            ends[usize::from(vertex.pos.x > rect.center().x)] = true;
                        }
                    }
                }
                _ => {}
            }
        }
        assert_eq!(ends, [true, true]);
    }
}

fn haptics(ctx: &Context) -> Vec<crate::haptic::HapticFeedbackType> {
    crate::haptic::take_haptic_events(ctx)
        .into_iter()
        .map(|event| event.kind)
        .collect()
}

#[test]
fn slider_haptics_use_pointer_proposals_and_ignore_repaints_external_and_keyboard_changes() {
    use crate::haptic::HapticFeedbackType::{GestureThresholdActivate, TextHandleMove};
    for vertical in [false, true] {
        let ctx = Context::default();
        let at = |t: f32| {
            if vertical {
                pos2(14., 214. - 200. * t)
            } else {
                pos2(14. + 200. * t, 14.)
            }
        };
        let draw = |events, mut supplied, effect, enabled| {
            frame(&ctx, events, |ui| {
                let slider = Slider::new(&mut supplied, 0.0..=1.)
                    .width(228.)
                    .steps(3)
                    .haptic_effect(effect);
                ui.add_enabled(enabled, if vertical { slider.vertical() } else { slider });
            });
            haptics(&ctx)
        };
        let edge = SliderHapticEffect::default();
        assert!(draw(vec![], 0.5, edge, true).is_empty());
        assert!(draw(vec![], 0., edge, true).is_empty());
        assert_eq!(
            draw(tap(at(1.)), 0., edge, true),
            [GestureThresholdActivate]
        );
        assert!(draw(tap(at(1.)), 1., edge, true).is_empty());
        assert!(draw(key(Key::Home), 1., edge, true).is_empty());
        assert!(draw(tap(at(1.)), 0., edge, false).is_empty());
        assert!(draw(vec![], 0.25, edge, true).is_empty());
        assert!(draw(tap(at(1.)), 0., SliderHapticEffect::None, true).is_empty());
        // Hold the controlled value fixed to reject every proposal.
        let edit = |events| draw(events, 0.25, SliderHapticEffect::Step, true);
        let move_to = |t| edit(vec![Event::PointerMoved(at(t))]);
        assert!(edit(press(at(0.25))).is_empty());
        assert!(move_to(0.5).is_empty()); // reset on drag start
        assert_eq!(move_to(0.75), [TextHandleMove]);
        assert!(move_to(0.77).is_empty());
        assert!(edit(vec![]).is_empty());
        assert_eq!(move_to(1.), [GestureThresholdActivate]);
        assert!(move_to(1.04).is_empty());
        assert!(edit(vec![button(at(1.04), false)]).is_empty());
    }
}

#[test]
fn slider_packets_keep_step_reversals_and_the_last_repeated_proposal_once() {
    use crate::haptic::HapticFeedbackType::{GestureThresholdActivate, TextHandleMove};
    for vertical in [false, true] {
        let ctx = Context::default();
        let at = |t: f32| {
            if vertical {
                pos2(14., 214. - 200. * t)
            } else {
                pos2(14. + 200. * t, 14.)
            }
        };
        // Reject the previous frame's proposal. Returning to that same
        // coordinate after other stops must still propose it again.
        let draw = |events, repeat| {
            let mut supplied = 0.25;
            let mut finishes = 0;
            let output = frame(&ctx, events, |ui| {
                let slider = Slider::new(&mut supplied, 0.0..=1.)
                    .width(228.)
                    .steps(3)
                    .haptic_effect(SliderHapticEffect::Step);
                let edit = if vertical { slider.vertical() } else { slider }.show(ui);
                finishes += usize::from(edit.finished);
                if repeat && ui.ctx().current_pass_index() == 0 {
                    ui.ctx().request_discard("repeat slider layout");
                }
            });
            if repeat {
                assert_eq!(output.platform_output.num_completed_passes, 2);
            }
            (supplied, finishes, haptics(&ctx))
        };
        draw(vec![], false);
        draw(press(at(0.25)), false);
        assert_eq!(
            draw(vec![Event::PointerMoved(at(0.5))], false),
            (0.5, 0, vec![])
        );
        let mut packet = [0.75, 0.75, 0.5, 1., 0.75, 1., 0.5]
            .into_iter()
            .map(|t| Event::PointerMoved(at(t)))
            .collect::<Vec<_>>();
        packet.extend([button(at(1.), false), Event::PointerMoved(at(0.))]);
        assert_eq!(
            draw(packet, true),
            (
                0.5,
                1,
                vec![
                    TextHandleMove,
                    TextHandleMove,
                    GestureThresholdActivate,
                    TextHandleMove,
                    GestureThresholdActivate,
                    TextHandleMove,
                ]
            )
        );
        assert_eq!(draw(vec![], false), (0.25, 0, vec![]));
    }
}

#[test]
fn range_can_transfer_between_both_thumbs_in_a_single_packet() {
    use crate::haptic::{HapticFeedbackType::GestureThresholdActivate, take_haptic_events};
    let ctx = Context::default();
    let at = |t: f32| pos2(14. + 200. * t, 14.);
    let mut values = [0.25, 0.5];
    let mut draw = |events| {
        frame(&ctx, events, |ui| {
            ui.add(RangeSlider::new(&mut values, 0.0..=1.).width(228.));
        });
        (values, take_haptic_events(&ctx))
    };
    draw(vec![]);
    draw(press(at(0.25)));
    let packet = [0.5, 1., 0.75, 0.5, 0., 0.25, 0.5, 1.]
        .into_iter()
        .map(|t| Event::PointerMoved(at(t)))
        .collect();
    let (values, events) = draw(packet);
    assert_eq!(values, [0.5, 1.]);
    assert_eq!(events.len(), 3);
    assert!(events.iter().all(|e| e.kind == GestureThresholdActivate));
    assert_ne!(events[0].source, events[1].source);
    assert_eq!(events[0].source, events[2].source);
    assert_eq!(draw(vec![button(at(1.), false)]), (values, vec![]));
}

#[test]
fn step_feedback_uses_a_separate_key_point_threshold_and_cancels_on_effect_changes() {
    use crate::haptic::HapticFeedbackType::TextHandleMove;
    let ctx = Context::default();
    let at = |t: f32| pos2(14. + 200. * t, 14.);
    let draw = |events, effect| {
        let mut value = 0.25;
        frame(&ctx, events, |ui| {
            ui.add(
                Slider::new(&mut value, 0.0..=1.)
                    .width(228.)
                    .key_points(&[0.5])
                    .magnet_threshold(0.)
                    .show_key_points(false)
                    .haptic_effect(effect),
            );
        });
        (value, haptics(&ctx))
    };
    let step = SliderHapticEffect::Step;
    let move_to = |t| draw(vec![Event::PointerMoved(at(t))], step).1;
    assert!(draw(vec![], step).1.is_empty());
    assert_eq!(draw(tap(at(0.5)), step).1, [TextHandleMove]);
    assert!(draw(press(at(0.25)), step).1.is_empty());
    assert!(move_to(0.4).is_empty());
    assert!(move_to(0.49).is_empty());
    assert_eq!(move_to(0.4975), [TextHandleMove]);
    assert!(move_to(0.501).is_empty());
    assert!(move_to(0.51).is_empty());
    assert_eq!(move_to(0.5), [TextHandleMove]);
    assert_eq!(
        draw(vec![Event::PointerMoved(at(1.))], SliderHapticEffect::Edge),
        (0.25, vec![])
    );
    assert_eq!(draw(vec![button(at(1.), false)], step), (0.25, vec![]));
}

#[test]
fn range_feedback_tracks_outer_edges_and_inherits_the_mark_on_thumb_handoff() {
    use crate::haptic::HapticFeedbackType::{GestureThresholdActivate, TextHandleMove};
    for upper in [false, true] {
        let ctx = Context::default();
        let at = |t: f32| pos2(14. + 200. * if upper { 1. - t } else { t }, 14.);
        let mut values = if upper { [0.5, 0.75] } else { [0.25, 0.5] };
        let mut draw = |events| {
            let mut source = Id::NULL;
            frame(&ctx, events, |ui| {
                source = ui
                    .add(
                        RangeSlider::new(&mut values, 0.0..=1.)
                            .width(228.)
                            .key_points(&[0.5])
                            .haptic_effect(SliderHapticEffect::Step),
                    )
                    .id;
            });
            let events = crate::haptic::take_haptic_events(&ctx);
            assert!(events.iter().all(|event| event.source == source));
            events
                .into_iter()
                .map(|event| event.kind)
                .collect::<Vec<_>>()
        };
        assert!(draw(vec![]).is_empty());
        assert!(draw(press(at(0.25))).is_empty());
        assert!(draw(vec![Event::PointerMoved(at(0.4))]).is_empty());
        assert_eq!(draw(vec![Event::PointerMoved(at(0.5))]), [TextHandleMove]);
        assert!(draw(vec![Event::PointerMoved(at(0.51))]).is_empty());
        assert_eq!(
            draw(vec![Event::PointerMoved(at(1.))]),
            [GestureThresholdActivate]
        );
        assert!(draw(vec![button(at(1.), false)]).is_empty());
        // Unlike a single slider, a range tap resets its edge from the
        // new bound before sampling it.
        assert!(draw(tap(at(0.))).is_empty());
    }
}

fn drawn_thumbs(output: FullOutput) -> Vec<(Pos2, f32)> {
    output
        .shapes
        .into_iter()
        .filter_map(|s| match s.shape {
            Shape::Circle(c)
                if c.fill != Color32::TRANSPARENT && (9.0..12.0).contains(&c.radius) =>
            {
                Some((c.center, c.radius))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn themed_sliders_sample_before_applying_each_new_target() {
    let response = |ms: f32, damping: f32, stiffness: f32| {
        let t = ms * 0.001;
        let decay = damping * stiffness.sqrt();
        let w = (stiffness - decay * decay).sqrt();
        1. - (-decay * t).exp() * ((w * t).cos() + decay * (w * t).sin() / w)
    };
    for range in [false, true] {
        let ctx = Context::default();
        Colors::fixed(false).apply(&ctx);
        let mut values = [0.25, 0.875];
        let mut draw = |events| {
            let out = frame(&ctx, events, |ui| {
                if range {
                    ui.add(RangeSlider::new(&mut values, 0.0..=1.).width(228.));
                } else {
                    ui.add(Slider::new(&mut values[0], 0.0..=1.).width(228.));
                }
            });
            let (center, radius) = drawn_thumbs(out)
                .into_iter()
                .min_by(|a, b| a.0.x.total_cmp(&b.0.x))
                .unwrap();
            (center.x, radius, values[0])
        };
        let start = pos2(64., 14.);
        let target = pos2(139., 14.);
        let initial = draw(vec![]);
        assert_eq!(draw(vec![Event::PointerMoved(start)]), initial);
        assert_eq!(draw(press(start)), initial);
        let (_, radius, _) = draw(vec![]);
        assert!((radius / initial.1 - 1. - 0.127 * response(16., 0.6, 987.)).abs() < 1e-5);

        // The edit is immediate. The first clock tick has play time zero.
        let (origin, _, value) = draw(vec![Event::PointerMoved(target)]);
        assert_eq!((origin, value), (start.x, 0.625));
        assert_eq!(draw(vec![button(target, false)]).0, origin);
        draw(vec![]);
        draw(vec![]);
        let x = draw(vec![]).0;
        // Release at the same position retains the dragging spring.
        let progress = (x - origin) / (target.x - origin);
        assert!((progress - response(50., 0.9, 1755.)).abs() < 1e-5);
        ctx.style_mut(|s| s.animation_time = 0.);
        assert_eq!(draw(vec![]).0, target.x);
    }
}

#[test]
fn settling_knob_reenters_the_mouse_after_release_but_not_a_touch() {
    for range in [false, true] {
        // No header, a header that settles before release, and a live header.
        for (initial, active, touch) in [
            (false, false, false),
            (true, false, false),
            (true, true, false),
            (false, false, true),
            (true, true, true),
        ] {
            let refresh = std::cell::Cell::new(initial);
            let ctx = Context::default();
            Colors::fixed(false).apply(&ctx);
            let mut values = [0.25, 0.875];
            let mut draw = |events| {
                let output = frame(&ctx, events, |ui| {
                    if refresh.get() {
                        schedule_pointer_refresh(ui);
                    }
                    if range {
                        ui.add(RangeSlider::new(&mut values, 0.0..=1.).width(228.));
                    } else {
                        ui.add(Slider::new(&mut values[0], 0.0..=1.).width(228.));
                    }
                });
                drawn_thumbs(output)
                    .into_iter()
                    .min_by(|a, b| a.0.x.total_cmp(&b.0.x))
                    .unwrap()
            };
            let (start, rest) = draw(vec![]);
            refresh.set(active);
            let end = pos2(139., start.y);
            let with_touch = |mut events: Vec<Event>, pos, phase| {
                if touch {
                    events.push(Event::Touch {
                        device_id: egui::TouchDeviceId(1),
                        id: egui::TouchId(1),
                        pos,
                        phase,
                        force: None,
                    });
                }
                events
            };
            draw(with_touch(press(start), start, egui::TouchPhase::Start));
            draw(with_touch(
                vec![Event::PointerMoved(end)],
                end,
                egui::TouchPhase::Move,
            ));
            let (released, _) = draw(with_touch(
                vec![button(end, false)],
                end,
                egui::TouchPhase::End,
            ));
            assert!(end.x - released.x > 14. * 1.22);
            for _ in 0..45 {
                draw(vec![]);
            }
            let (center, radius) = draw(vec![]);
            assert_eq!(center, end);
            let expected = if active && !touch { 1.127 } else { 1. };
            assert!((radius / rest - expected).abs() < 1e-4);

            if touch {
                // A stationary touch over the settled thumb is not a mouse.
                draw(with_touch(press(end), end, egui::TouchPhase::Start));
                draw(vec![]);
                draw(with_touch(
                    vec![button(end, false)],
                    end,
                    egui::TouchPhase::End,
                ));
                for _ in 0..45 {
                    draw(vec![]);
                }
                assert_eq!(draw(vec![]).1, rest);
            }
            // A real mouse sample can reuse the exact last touch location.
            draw(vec![Event::PointerMoved(end)]);
            for _ in 0..45 {
                draw(vec![]);
            }
            assert!((draw(vec![]).1 / rest - 1.127).abs() < 1e-4);
            // A layout Move after release may already hit the settled thumb.
            if active {
                draw(press(end));
                draw(vec![button(end, false)]);
                for _ in 0..45 {
                    draw(vec![]);
                }
                assert!((draw(vec![]).1 / rest - 1.127).abs() < 1e-4);
            }
            // The same release must clear hover once layout is idle.
            refresh.set(false);
            draw(press(end));
            draw(vec![button(end, false)]);
            for _ in 0..45 {
                draw(vec![]);
            }
            assert_eq!(draw(vec![]).1, rest);
        }
    }
}

#[test]
fn layout_hover_retargets_on_the_next_frame_but_real_moves_retarget_now() {
    for kind in 0..3 {
        for (layout, repeat) in [(false, false), (true, false), (true, true)] {
            let ctx = Context::default();
            Colors::fixed(false).apply(&ctx);
            let mut values = [0.25, 0.875];
            let mut draw = |events, settling: bool| {
                let output = frame(&ctx, events, |ui| {
                    if layout && settling {
                        schedule_pointer_refresh(ui);
                        if repeat && ui.ctx().current_pass_index() == 0 {
                            ui.ctx().request_discard("repeat slider layout");
                        }
                    }
                    if kind == 2 {
                        ui.add(RangeSlider::new(&mut values, 0.0..=1.).width(228.));
                    } else {
                        let slider = Slider::new(&mut values[0], 0.0..=1.).width(228.);
                        ui.add(if kind == 1 { slider.vertical() } else { slider });
                    }
                });
                drawn_thumbs(output)
                    .into_iter()
                    .min_by(|a, b| a.0.x.total_cmp(&b.0.x))
                    .unwrap()
            };
            let start = draw(vec![], false).0;
            let axis = if kind == 1 {
                vec2(0., -1.)
            } else {
                vec2(1., 0.)
            };
            let end = start + axis * 55.;
            draw(vec![Event::PointerMoved(start)], false);
            draw(press(start), false);
            draw(vec![], false);
            for distance in [20., 38., 55.] {
                draw(vec![Event::PointerMoved(start + axis * distance)], false);
            }
            draw(vec![button(end, false)], false);
            let samples: Vec<_> = (0..10)
                .map(|_| {
                    let events = if layout {
                        vec![]
                    } else {
                        vec![Event::PointerMoved(end)]
                    };
                    draw(events, true)
                })
                .collect();
            let first_hit = samples
                .iter()
                .position(|(center, _)| end.distance(*center) <= 14. * 1.22)
                .unwrap();
            let retarget = first_hit + usize::from(layout);
            // The old spring samples through retarget. The new spring has
            // zero play time on its first tick, then starts expanding.
            assert!(samples[retarget - 1].1 > samples[retarget].1);
            assert_eq!(samples[retarget].1, samples[retarget + 1].1);
            assert!(samples[retarget + 1].1 < samples[retarget + 2].1);
        }
    }
}

#[test]
fn last_post_release_mouse_sample_controls_settling_hover() {
    for kind in 0..3 {
        for early_only in [true, false] {
            let ctx = Context::default();
            Colors::fixed(false).apply(&ctx);
            let mut values = [0.25, 0.875];
            let mut draw = |events| {
                let output = frame(&ctx, events, |ui| {
                    if kind == 2 {
                        ui.add(RangeSlider::new(&mut values, 0.0..=1.).width(228.));
                    } else {
                        let slider = Slider::new(&mut values[0], 0.0..=1.).width(228.);
                        ui.add(if kind == 1 { slider.vertical() } else { slider });
                    }
                });
                drawn_thumbs(output)
                    .into_iter()
                    .min_by(|a, b| a.0.x.total_cmp(&b.0.x))
                    .unwrap()
            };
            let (start, rest) = draw(vec![]);
            let end = start
                + if kind == 1 {
                    vec2(0., -75.)
                } else {
                    vec2(75., 0.)
                };
            draw(press(start));
            draw(vec![Event::PointerMoved(end)]);
            let up = draw(vec![button(end, false), Event::PointerMoved(end)]);
            assert!(end.distance(up.0) > 14. * 1.22);
            for step in 1..=45 {
                let refresh = step <= 2 || (!early_only && step < 18);
                let (pos, _) = draw(if refresh {
                    vec![Event::PointerMoved(end)]
                } else {
                    vec![]
                });
                if step == 2 {
                    assert!(end.distance(pos) > 14. * 1.22);
                }
            }
            let (center, radius) = draw(vec![]);
            assert_eq!(center, end);
            assert!((radius / rest - if early_only { 1. } else { 1.127 }).abs() < 1e-4);
            // A later refresh can hit the stationary knob at exactly the same point.
            draw(vec![Event::PointerMoved(end)]);
            for _ in 0..45 {
                draw(vec![]);
            }
            assert!((draw(vec![]).1 / rest - 1.127).abs() < 1e-4);
        }
    }
}

#[test]
fn release_and_stationary_mouse_refresh_preserve_event_order() {
    let ctx = Context::default();
    Colors::fixed(false).apply(&ctx);
    ctx.style_mut(|style| style.animation_time = 0.);
    let draw = |events| {
        let mut value = 0.25;
        let output = frame(&ctx, events, |ui| {
            ui.add(Slider::new(&mut value, 0.0..=1.).width(228.));
        });
        drawn_thumbs(output)[0]
    };
    let (point, rest) = draw(vec![]);
    draw(press(point));
    assert_eq!(
        draw(vec![Event::PointerMoved(point), button(point, false)]).1,
        rest
    );
    draw(press(point));
    assert!(draw(vec![button(point, false), Event::PointerMoved(point)]).1 > rest);
}

#[test]
fn track_tween_reverses_from_its_current_alpha() {
    let ctx = Context::default();
    let sample = |dragging| {
        let mut alpha = 0;
        frame(&ctx, vec![], |ui| {
            alpha = slider_overlay(ui, Id::new("alpha"), dragging);
        });
        alpha
    };
    assert_eq!(sample(false), 0);
    for _ in 0..3 {
        assert_eq!(sample(true), 0);
    }
    assert_eq!(sample(false), 2);
    for _ in 0..3 {
        assert_eq!(sample(false), 2);
    }
    for _ in 0..10 {
        sample(false);
    }
    assert_eq!(sample(false), 0);
    ctx.style_mut(|s| s.animation_time = 0.);
    assert_eq!(sample(true), 11);
}

#[test]
fn themed_sliders_restart_on_each_new_target_from_the_last_sample() {
    // Replay an uninterrupted sweep, a pause, then a reversal. Input values
    // update on every move even when the display clock has not advanced.
    for range in [false, true] {
        let ctx = Context::default();
        Colors::fixed(false).apply(&ctx);
        let mut values = [0.25, 0.875];
        let at = |t: f32| pos2(14. + 200. * t, 14.);
        let mut draw = |events| {
            let output = frame(&ctx, events, |ui| {
                if range {
                    ui.add(RangeSlider::new(&mut values, 0.0..=1.).width(228.));
                } else {
                    ui.add(Slider::new(&mut values[0], 0.0..=1.).width(228.));
                }
            });
            let (center, _) = drawn_thumbs(output)
                .into_iter()
                .min_by(|a, b| a.0.x.total_cmp(&b.0.x))
                .unwrap();
            (values[0], center.x)
        };
        let start = at(0.25);
        let end = at(0.75);
        assert_eq!(draw(vec![]), (0.25, start.x));
        draw(press(start));
        for target in [0.375, 0.5, 0.625, 0.75] {
            assert_eq!(
                draw(vec![Event::PointerMoved(at(target))]),
                (target, start.x)
            );
        }
        // An unchanged target gets its first frame-clock sample at t = 0.
        assert_eq!(draw(vec![]), (0.75, start.x));
        let (_, forward) = draw(vec![]);
        assert!(forward > start.x && forward < end.x);
        // Finish the previous interval before interrupting the spring.
        let (value, turn) = draw(vec![Event::PointerMoved(at(0.625))]);
        assert_eq!(value, 0.625);
        assert!(turn > forward && turn < end.x);
        for target in [0.5, 0.375, 0.25] {
            assert_eq!(draw(vec![Event::PointerMoved(at(target))]), (target, turn));
        }
        assert_eq!(draw(vec![button(start, false)]), (0.25, turn));
        let (_, back) = draw(vec![]);
        // The new spring starts at rest: its normalized first step in
        // reverse matches that of the original forward spring.
        let advance = (forward - start.x) / (end.x - start.x);
        let retreat = (back - turn) / (start.x - turn);
        assert!((advance - retreat).abs() < 1e-5);
        for _ in 0..60 {
            draw(vec![]);
        }
        assert_eq!(draw(vec![]), (0.25, start.x));
    }
}

#[test]
fn a_held_thumb_stays_pressed_across_external_updates_until_cancellation() {
    for kind in 0..3 {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let at = |v: f32| {
            if kind == 1 {
                pos2(14., 214. - v * 200.)
            } else {
                pos2(14. + v * 200., 14.)
            }
        };
        let draw = |events, supplied| {
            let mut values = [supplied, 0.9];
            let output = frame(&ctx, events, |ui| {
                let out = if kind == 2 {
                    RangeSlider::new(&mut values, 0.0..=1.).width(228.).show(ui)
                } else {
                    let slider = Slider::new(&mut values[0], 0.0..=1.).width(228.);
                    if kind == 1 { slider.vertical() } else { slider }.show(ui)
                };
                assert!(!out.response.changed() && !out.finished && !out.response.clicked());
            });
            assert_eq!(values, [supplied, 0.9]);
            let thumbs = drawn_thumbs(output);
            let radius = thumbs
                .iter()
                .find(|(c, _)| c.distance(at(supplied)) < 0.01)
                .unwrap()
                .1;
            radius > 11.
        };
        let p = at(0.25);
        assert!(!draw(vec![], 0.25));
        assert!(draw(press(p), 0.25));
        // No hover at the new center. The down event still owns this thumb.
        assert!(draw(vec![], 0.5));
        assert!(!draw(
            vec![Event::Touch {
                device_id: egui::TouchDeviceId(1),
                id: egui::TouchId(1),
                phase: egui::TouchPhase::Cancel,
                pos: p,
                force: None,
            }],
            0.25
        ));
        assert!(!draw(vec![button(p, false)], 0.25));
        assert!(!draw(vec![], 0.25));
        assert!(draw(vec![Event::PointerMoved(p + vec2(1., 1.))], 0.25));
    }
}

#[test]
fn overlapping_range_thumbs_share_mouse_hover_but_only_one_owns_a_touch() {
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let p = pos2(114., 14.);
    let draw = |events| {
        let mut values = [0.45, 0.55];
        let output = frame(&ctx, events, |ui| {
            ui.add(RangeSlider::new(&mut values, 0.0..=1.).width(228.));
        });
        let mut thumbs = drawn_thumbs(output);
        thumbs.sort_by(|a, b| a.0.x.total_cmp(&b.0.x));
        assert_eq!(thumbs.len(), 2);
        [thumbs[0].1 > 11., thumbs[1].1 > 11.]
    };
    assert_eq!(draw(vec![]), [false, false]);
    assert_eq!(draw(vec![Event::PointerMoved(p)]), [true, true]);
    let mut down = press(p);
    down.push(Event::Touch {
        device_id: egui::TouchDeviceId(1),
        id: egui::TouchId(1),
        phase: egui::TouchPhase::Start,
        pos: p,
        force: None,
    });
    assert_eq!(draw(down), [true, false]);
    assert_eq!(draw(vec![]), [true, false]);
}

#[test]
fn controlled_drag_keeps_the_original_grab_and_dispatches_each_stop_once() {
    for kind in 0..3 {
        let ctx = Context::default();
        let run = |events, supplied| {
            let mut values = [supplied, 1.];
            let mut result = (false, false);
            frame(&ctx, events, |ui| {
                let out = if kind == 2 {
                    RangeSlider::new(&mut values, 0.0..=1.)
                        .steps(9)
                        .width(228.)
                        .show(ui)
                } else {
                    let slider = Slider::new(&mut values[0], 0.0..=1.).steps(9).width(228.);
                    if kind == 1 { slider.vertical() } else { slider }.show(ui)
                };
                result.0 |= out.response.changed();
                result.1 |= out.finished;
            });
            assert_eq!(values[1], 1.);
            (values[0], result.0, result.1)
        };
        let at = |v: f32| {
            // Offset the finger by 14 points, enough to cross a step midpoint.
            let along = 28. + v * 200.;
            if kind == 1 {
                pos2(14., 228. - along)
            } else {
                pos2(along, 14.)
            }
        };
        run(vec![], 0.2);
        run(press(at(0.2)), 0.2);
        // The owner changes the value before slop and rejects our proposed updates.
        let idle = (0.1, false, false);
        assert_eq!(run(vec![], 0.1), idle);
        assert_eq!(
            run(vec![Event::PointerMoved(at(0.5))], 0.1),
            (0.5, true, false)
        );
        assert_eq!(run(vec![], 0.1), idle);
        assert_eq!(run(vec![Event::PointerMoved(at(0.52))], 0.1), idle);
        assert_eq!(
            run(vec![Event::PointerMoved(at(0.6))], 0.1),
            (0.6, true, false)
        );
        assert_eq!(run(vec![button(at(0.8), false)], 0.1), (0.1, false, true));
        assert_eq!(run(vec![], 0.1), idle);
        run(press(at(0.2)), 0.2);
        assert_eq!(run(vec![button(at(0.2), false)], 0.1), (0.2, true, true));
    }
}

#[test]
fn slider_resize_keeps_the_down_offset_before_and_after_drag_acceptance() {
    for kind in 0..3 {
        for reverse in [false, true] {
            let ctx = Context::default();
            let mut values = if reverse { [0., 0.75] } else { [0.25, 1.] };
            let selected = usize::from(reverse);
            let at = |px| {
                if kind == 1 {
                    pos2(14., px)
                } else {
                    pos2(px, 14.)
                }
            };
            let mut draw = |events, length| {
                let mut finished = false;
                frame(&ctx, events, |ui| {
                    let inset = if length == 308. { 4. } else { 0. };
                    ui.scope_builder(
                        egui::UiBuilder::new()
                            .max_rect(ui.max_rect().shrink(inset))
                            .ui_stack_info(crate::menus::direction_info(reverse)),
                        |ui| {
                            let out = if kind == 2 {
                                RangeSlider::new(&mut values, 0.0..=1.)
                                    .width(length)
                                    .show(ui)
                            } else {
                                let slider =
                                    Slider::new(&mut values[selected], 0.0..=1.).width(length);
                                if kind == 1 {
                                    slider.vertical().reverse_direction(!reverse).show(ui)
                                } else {
                                    slider.show(ui)
                                }
                            };
                            finished |= out.finished;
                        },
                    );
                });
                (values[selected], finished)
            };
            draw(vec![], 228.);
            // All tracks start with the chosen center at 64. Keep the
            // 12-point grab while the track grows and its parent adds padding.
            draw(press(at(76.)), 228.);
            for length in [268., 308.] {
                let finger = at(length / 2. + 12.);
                assert_eq!(
                    draw(vec![Event::PointerMoved(finger)], length),
                    (0.5, false),
                    "kind {kind}, reverse {reverse}, length {length}"
                );
            }
            assert_eq!(draw(vec![button(at(166.), false)], 308.), (0.5, true));
        }
    }
}

#[test]
fn collapsed_range_keeps_the_pressed_thumb_until_the_next_delta() {
    let ctx = Context::default();
    let mut values = [0.5; 2];
    let mut draw = |events| {
        let mut finished = false;
        frame(&ctx, events, |ui| {
            finished |= RangeSlider::new(&mut values, 0.0..=1.)
                .width(228.)
                .show(ui)
                .finished;
        });
        (values, finished)
    };
    draw(vec![]);
    draw(press(pos2(114., 14.)));
    // The lower thumb owns the first drag sample and cannot cross the upper.
    assert_eq!(
        draw(vec![Event::PointerMoved(pos2(164., 14.))]),
        ([0.5; 2], false)
    );
    let end = pos2(174., 14.);
    assert_eq!(draw(vec![Event::PointerMoved(end)]), ([0.5, 0.8], false));
    assert_eq!(draw(vec![button(end, false)]), ([0.5, 0.8], true));
}

#[test]
fn overlapping_thumbs_remember_who_received_the_last_delta_before_release() {
    for rtl in [false, true] {
        for upper in [false, true] {
            for continued in [false, true] {
                let ctx = Context::default();
                let mut values = if upper { [0.5, 0.75] } else { [0.25, 0.5] };
                let at = |t: f32| pos2(14. + 200. * if upper != rtl { 1. - t } else { t }, 14.);
                let mut draw = |events| {
                    let mut finished = false;
                    frame(&ctx, events, |ui| {
                        let row =
                            egui::UiBuilder::new().ui_stack_info(crate::menus::direction_info(rtl));
                        ui.scope_builder(row, |ui| {
                            finished |= RangeSlider::new(&mut values, 0.0..=1.)
                                .width(228.)
                                .steps(3)
                                .show(ui)
                                .finished;
                        });
                    });
                    (values, finished)
                };
                draw(vec![]);
                draw(press(at(0.25)));
                assert_eq!(draw(vec![Event::PointerMoved(at(0.4))]), ([0.5; 2], false));

                // Both moves resolve to the same stop. The first hands off
                // the drag. Only a further delta belongs to the other thumb.
                let mut packet = vec![Event::PointerMoved(at(0.42))];
                if continued {
                    packet.push(Event::PointerMoved(at(0.44)));
                }
                packet.push(button(at(if continued { 0.44 } else { 0.42 }), false));
                assert_eq!(draw(packet), ([0.5; 2], true));

                // Reopen with just one move, before a second handoff can
                // hide a wrong choice at the overlapping centers.
                draw(press(at(0.5)));
                let end = at(if continued { 0.75 } else { 0.25 });
                let expected = if upper != continued {
                    [0.5, 0.75]
                } else {
                    [0.25, 0.5]
                };
                assert_eq!(
                    draw(vec![Event::PointerMoved(end), button(end, false)]),
                    (expected, true),
                    "rtl={rtl}, upper={upper}, continued={continued}"
                );
            }
        }
    }
}

#[test]
fn range_handoff_uses_the_snapped_bound_before_the_pointer_reaches_its_center() {
    for upper in [false, true] {
        let ctx = Context::default();
        let mut values = if upper { [0.5, 0.75] } else { [0.25, 0.5] };
        let at = |t: f32| pos2(14. + 200. * if upper { 1. - t } else { t }, 14.);
        let mut draw = |events| {
            frame(&ctx, events, |ui| {
                ui.add(
                    RangeSlider::new(&mut values, 0.0..=1.)
                        .width(228.)
                        .steps(3)
                        .haptic_effect(SliderHapticEffect::Step),
                );
            });
            (values, haptics(&ctx))
        };
        draw(vec![]);
        draw(press(at(0.25)));
        // The first move collapses the interval. At 42% the next move
        // still resolves to 50%, so the new thumb starts on its own step.
        let packet = vec![Event::PointerMoved(at(0.4)), Event::PointerMoved(at(0.42))];
        assert_eq!(draw(packet), ([0.5; 2], vec![]));
        draw(vec![button(at(0.42), false)]);
        let (arrow, expected) = if upper {
            (Key::ArrowLeft, [0.25, 0.5])
        } else {
            (Key::ArrowRight, [0.5, 0.75])
        };
        assert_eq!(draw(key(arrow)), (expected, vec![]));
    }
}

#[test]
fn changing_slider_input_keys_cancels_only_an_accepted_drag() {
    for range in [false, true] {
        for accepted in [false, true] {
            for change in 1..=5 {
                let ctx = Context::default();
                let mut values = [0.25, 0.9];
                let mut run = |events, config| {
                    let mut finished = false;
                    frame(&ctx, events, |ui| {
                        let range_end = if config == 1 { 2. } else { 1. };
                        let steps = if config == 2 { 1 } else { 0 };
                        let marks = if config == 3 { [0.1] } else { [0.3] };
                        let threshold = if config == 4 { 0.1 } else { 0.02 };
                        ui.scope_builder(
                            egui::UiBuilder::new()
                                .ui_stack_info(crate::menus::direction_info(config == 5)),
                            |ui| {
                                let out = if range {
                                    RangeSlider::new(&mut values, 0.0..=range_end)
                                        .width(228.)
                                        .steps(steps)
                                        .key_points(&marks)
                                        .magnet_threshold(threshold)
                                        .show(ui)
                                } else {
                                    Slider::new(&mut values[0], 0.0..=range_end)
                                        .width(228.)
                                        .steps(steps)
                                        .key_points(&marks)
                                        .magnet_threshold(threshold)
                                        .show(ui)
                                };
                                finished |= out.finished;
                            },
                        );
                    });
                    (values[0], finished)
                };
                let origin = pos2(64., 14.);
                let mid = pos2(114., 14.);
                let end = pos2(154., 14.);
                run(vec![], 0);
                assert_eq!(run(press(origin), 0), (0.25, false));
                if accepted {
                    assert_eq!(run(vec![Event::PointerMoved(mid)], 0), (0.5, false));
                }
                let before = if accepted { 0.5 } else { 0.25 };
                assert_eq!(
                    run(vec![Event::PointerMoved(end)], change),
                    (before, accepted)
                );
                assert_eq!(run(vec![button(end, false)], 0), (before, false));
                assert_eq!(run(vec![], 0), (before, false));
            }
        }
    }
}

#[test]
fn the_first_move_may_be_batched_with_release_but_vertical_scroll_is_ignored() {
    for cross in [false, true] {
        let ctx = Context::default();
        let mut value = 0.25;
        let mut run = |events| {
            let mut finished = false;
            frame(&ctx, events, |ui| {
                finished |= Slider::new(&mut value, 0.0..=1.)
                    .width(228.)
                    .show(ui)
                    .finished;
            });
            (value, finished)
        };
        let down = pos2(64., 14.);
        let up = pos2(114., if cross { 100. } else { 14. });
        run(vec![]);
        run(press(down));
        let result = run(vec![
            Event::PointerMoved(up),
            button(up, false),
            Event::PointerMoved(down),
        ]);
        assert_eq!(result, if cross { (0.25, false) } else { (0.5, true) });
        assert_eq!(run(vec![]), (result.0, false));
    }
}

#[test]
fn controlled_slider_compares_edits_to_the_displayed_value_at_each_limit() {
    for upper in [false, true] {
        let ctx = Context::default();
        let mut value = if upper { 120. } else { -20. };
        let mut run = |events| {
            let mut result = (false, false);
            frame(&ctx, events, |ui| {
                let edit = Slider::new(&mut value, 0.0..=100.).width(228.).show(ui);
                result.0 |= edit.response.changed();
                result.1 |= edit.finished;
            });
            (value, result.0, result.1)
        };
        let outside = run(vec![]).0;
        let limit = pos2(if upper { 214. } else { 14. }, 14.);
        let key_at_limit = if upper { Key::End } else { Key::Home };
        assert_eq!(run(tap(limit)), (outside, false, true));
        assert_eq!(run(key(key_at_limit)), (outside, false, false));
        assert_eq!(run(tap(pos2(114., 14.))), (50., true, true));
    }
}

#[test]
fn tapping_a_thumb_resolves_its_grabbed_value_against_steps_and_magnets() {
    for kind in 0..3 {
        for (steps, initial, expected) in [(3, 0.37, 0.25), (0, 0.49, 0.5), (0, 0.5, 0.5)] {
            let ctx = Context::default();
            let mut value = initial;
            let mut range = [initial, 0.84];
            let mut run = |events| {
                let mut changed = false;
                frame(&ctx, events, |ui| {
                    let r = if kind == 2 {
                        ui.add(
                            RangeSlider::new(&mut range, 0.0..=1.)
                                .width(228.)
                                .steps(steps)
                                .key_points(&[0.5]),
                        )
                    } else {
                        let slider = Slider::new(&mut value, 0.0..=1.)
                            .width(228.)
                            .steps(steps)
                            .key_points(&[0.5]);
                        ui.add(if kind == 1 { slider.vertical() } else { slider })
                    };
                    changed |= r.changed();
                });
                (if kind == 2 { range[0] } else { value }, changed)
            };
            assert_eq!(run(vec![]), (initial, false));
            // The fingertip is 10pt off the center, past both the magnet and
            // the rounding midpoint. The stored grab offset must still apply.
            let along = 14. + initial * 200. + 10.;
            let p = if kind == 1 {
                pos2(14., 228. - along)
            } else {
                pos2(along, 14.)
            };
            assert_eq!(run(tap(p)), (expected, initial != expected), "kind {kind}");
            assert_eq!(range[1], 0.84);
        }
    }
}

#[test]
fn slider_completion_distinguishes_taps_drags_scroll_cancellation_and_keyboard() {
    for kind in 0..3 {
        let ctx = Context::default();
        let mut value = 0.25;
        let mut range = [0.25, 0.9];
        let mut run = |events| {
            let mut result = (false, false);
            frame(&ctx, events, |ui| {
                let output = if kind == 2 {
                    RangeSlider::new(&mut range, 0.0..=1.).width(228.).show(ui)
                } else {
                    let slider = Slider::new(&mut value, 0.0..=1.).width(228.);
                    if kind == 1 { slider.vertical() } else { slider }.show(ui)
                };
                result.0 |= output.response.changed();
                result.1 |= output.finished;
            });
            result
        };
        let at = |x: f32, cross: f32| {
            if kind == 1 {
                pos2(cross, 228. - x)
            } else {
                pos2(x, cross)
            }
        };
        let start = at(64., 14.);
        let mid = at(90., 14.);
        let end = at(114., 14.);
        let idle = (false, false);
        assert_eq!(run(vec![]), idle);
        assert_eq!(run(tap(start)), (false, true), "unmoved tap, kind {kind}");
        assert_eq!(run(press(start)), idle);
        assert_eq!(run(vec![Event::PointerMoved(at(66., 50.))]), idle);
        assert_eq!(run(vec![button(end, false)]), idle);
        assert_eq!(run(press(start)), idle);
        assert_eq!(run(vec![Event::PointerMoved(mid)]), (true, false));
        assert_eq!(run(vec![Event::PointerMoved(end)]), (true, false));
        assert_eq!(run(vec![button(end, false)]), (false, true));
        assert_eq!(run(vec![]), idle);
        assert_eq!(run(key(Key::Home)), (true, true));
        assert_eq!(run(key(Key::Home)), idle);
        assert_eq!(run(tap(start)), (true, true));
    }
}

#[test]
fn accepted_drag_finishes_once_on_interrupt_without_applying_a_stale_release() {
    for is_range in [false, true] {
        for accepted in [false, true] {
            for interruption in 0..3 {
                let ctx = Context::default();
                let mut value = 0.25;
                let mut range = [value, 0.8];
                let mut run = |events: Vec<Event>, enabled: bool| {
                    let mut finished = false;
                    frame(&ctx, events, |ui| {
                        if !enabled {
                            ui.disable();
                        }
                        let edit = if is_range {
                            RangeSlider::new(&mut range, 0.0..=1.).width(228.).show(ui)
                        } else {
                            Slider::new(&mut value, 0.0..=1.).width(228.).show(ui)
                        };
                        finished |= edit.finished;
                    });
                    (if is_range { range[0] } else { value }, finished)
                };
                let origin = pos2(64., 14.);
                let moved = pos2(114., 14.);
                run(vec![], true);
                assert_eq!(run(press(origin), true), (0.25, false));
                if accepted {
                    assert_eq!(run(vec![Event::PointerMoved(moved)], true), (0.5, false));
                }
                let events = match interruption {
                    0 => vec![Event::Touch {
                        device_id: egui::TouchDeviceId(1),
                        id: egui::TouchId(7),
                        phase: egui::TouchPhase::Cancel,
                        pos: moved,
                        force: None,
                    }],
                    1 => vec![Event::WindowFocused(false)],
                    _ => vec![],
                };
                let expected = if accepted { 0.5 } else { 0.25 };
                assert_eq!(run(events, interruption != 2), (expected, accepted));
                assert_eq!(
                    run(
                        vec![Event::PointerMoved(origin), button(origin, false)],
                        true
                    ),
                    (expected, false)
                );
                assert_eq!(run(vec![], true), (expected, false));
            }
        }
    }
}

#[test]
fn range_fill_spans_both_animated_thumbs_during_a_crossing() {
    for rtl in [false, true] {
        let ctx = Context::default();
        let mut values = [0.125, 0.25];
        let mut draw = |events| {
            let output = frame(&ctx, events, |ui| {
                let row = egui::UiBuilder::new().ui_stack_info(crate::menus::direction_info(rtl));
                ui.scope_builder(row, |ui| {
                    let colors = SliderColors {
                        foreground: Color32::RED,
                        ..SliderColors::of(ui)
                    };
                    ui.add(
                        RangeSlider::new(&mut values, 0.0..=1.)
                            .width(228.)
                            .colors(colors),
                    );
                });
            });
            let fill = output.shapes.iter().find_map(|entry| match &entry.shape {
                Shape::Path(p) if p.fill == Color32::RED => Some(Rect::from_points(&p.points)),
                _ => None,
            });
            let thumbs = drawn_thumbs(output);
            assert_eq!(thumbs.len(), 2);
            let span = Rect::from_two_pos(thumbs[0].0, thumbs[1].0).expand(14.);
            assert_eq!(fill, Some(span));
            values
        };
        // Tap to move the upper bound, then catch it with a faster drag
        // of the lower bound while the upper spring is still settling.
        let at = |t: f32| pos2(14. + 200. * if rtl { 1. - t } else { t }, 14.);
        draw(vec![]);
        let end = at(0.875);
        assert_eq!(draw(tap(end)), [0.125, 0.875]);
        draw(press(at(0.125)));
        assert_eq!(draw(vec![Event::PointerMoved(end)]), [0.875; 2]);
        for _ in 0..10 {
            assert_eq!(draw(vec![]), [0.875; 2]);
        }
        assert_eq!(draw(vec![button(end, false)]), [0.875; 2]);
    }
}

#[test]
fn range_animates_external_values_and_never_repairs_the_input_on_its_own() {
    for rtl in [false, true] {
        let ctx = Context::default();
        let draw = |mut range: [f32; 2]| {
            let original = range;
            let out = frame(&ctx, vec![], |ui| {
                let align = if rtl {
                    egui::Align::Max
                } else {
                    egui::Align::Min
                };
                ui.with_layout(egui::Layout::top_down(align), |ui| {
                    let result = RangeSlider::new(&mut range, 0.0..=1.).width(228.).show(ui);
                    assert!(!result.response.changed() && !result.finished);
                });
            });
            assert_eq!(range, original);
            let mut centers: Vec<_> = out
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    Shape::Circle(c) if c.radius > 8. => {
                        Some(if rtl { 320. - c.center.x } else { c.center.x })
                    }
                    _ => None,
                })
                .collect();
            centers.sort_by(f32::total_cmp);
            assert_eq!(centers.len(), 2);
            [centers[0], centers[1]]
        };
        assert_eq!(draw([0.1, 0.3]), [34., 74.]);
        let first = draw([0.5, 0.9]);
        assert!((34.0..114.).contains(&first[0]) && (74.0..194.).contains(&first[1]));
        let next = draw([0.5, 0.9]);
        assert!(next[0] > first[0] && next[1] > first[1]);
        for _ in 0..60 {
            draw([0.5, 0.9]);
        }
        assert_eq!(draw([0.5, 0.9]), [114., 194.]);
        ctx.style_mut(|style| style.animation_time = 0.);
        assert_eq!(draw([0.8, 0.2]), [174., 174.]);
        assert_eq!(draw([0., 1.]), [14., 214.]);
    }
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
            let mut finished = false;
            frame(&ctx, events, |ui| {
                finished |= RangeSlider::new(&mut range, 0.0..=8.)
                    .width(228.)
                    .steps(7)
                    .show(ui)
                    .finished;
            });
            (range, finished)
        };
        let at = |value: f32| pos2(14. + value * 25. + 5., 14.);
        let (from, to, end) = if lower { (2., 6., 7.) } else { (6., 2., 1.) };
        run(vec![]);
        run(press(at(from)));
        assert_eq!(run(vec![Event::PointerMoved(at(to))]), ([to, to], false));
        let expected = if lower { [to, end] } else { [end, to] };
        assert_eq!(run(vec![Event::PointerMoved(at(end))]), (expected, false));
        assert_eq!(run(vec![button(at(end), false)]), (expected, true));
        assert_eq!(run(vec![]), (expected, false));
    }
}

#[test]
fn releasing_an_unchanged_drag_target_preserves_the_active_spring() {
    let ctx = Context::default();
    let sample = |target, dragging| {
        let mut pair = [0.; 2];
        frame(&ctx, vec![], |ui| {
            pair[0] = slider_fraction(ui, Id::new("released"), target, dragging);
            pair[1] = slider_fraction(ui, Id::new("held"), target, true);
        });
        pair
    };
    assert_eq!(sample(0.125, false), [0.125; 2]);
    for _ in 0..3 {
        sample(0.75, true);
    }
    for _ in 0..8 {
        let [released, held] = sample(0.75, false);
        assert_eq!(released, held);
    }
    // Only the next edit outside a drag should take the softer spring.
    let [released, held] = sample(0.125, false);
    assert!(released > held);
}

#[test]
fn accepted_drag_uses_the_faster_spring_and_retargets_after_release() {
    let draw = |range: bool, drag: bool| {
        let ctx = Context::default();
        let mut values = [0.25, 0.9];
        let mut run = |events| {
            let mut finished = false;
            let out = frame(&ctx, events, |ui| {
                let edit = if range {
                    RangeSlider::new(&mut values, 0.0..=1.).width(228.).show(ui)
                } else {
                    Slider::new(&mut values[0], 0.0..=1.).width(228.).show(ui)
                };
                finished |= edit.finished;
            });
            let x = out
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    Shape::Circle(c) if c.radius > 8. && c.fill != Color32::TRANSPARENT => {
                        Some(c.center.x)
                    }
                    _ => None,
                })
                .min_by(f32::total_cmp)
                .unwrap();
            (x, values[0], finished)
        };
        let start = pos2(64., 14.);
        let end = pos2(114., 14.);
        assert_eq!(run(vec![]), (64., 0.25, false));
        if drag {
            run(press(start));
        }
        let (x, value, finished) = run(if drag {
            vec![Event::PointerMoved(end)]
        } else {
            tap(end)
        });
        assert_eq!((value, finished), (0.5, !drag));
        assert!(x > start.x && x < end.x, "{x}");
        if drag {
            let (next, value, finished) = run(vec![button(end, false)]);
            assert!(finished && next > x && value == 0.5);
        }
        x
    };
    for range in [false, true] {
        assert!(draw(range, true) > draw(range, false));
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
fn slider_focus_reports_the_clamped_value_without_editing_or_snapping_it() {
    use egui::output::OutputEvent;

    for vertical in [false, true] {
        for (initial, expected) in [(-2., 0.), (12., 10.), (3.5, 3.5), (f32::NAN, 0.)] {
            let ctx = Context::default();
            let mut value = initial;
            let mut focus = None;
            let mut draw = || {
                frame(&ctx, vec![], |ui| {
                    if let Some(id) = focus {
                        ui.memory_mut(|m| m.request_focus(id));
                    }
                    let slider = Slider::new(&mut value, 0.0..=10.).steps(4);
                    let out = if vertical { slider.vertical() } else { slider }.show(ui);
                    assert!(!out.finished && !out.response.changed());
                    focus = Some(out.response.id);
                })
            };
            draw();
            let out = draw();
            assert_eq!(value.to_bits(), initial.to_bits());
            assert!(out.platform_output.events.iter().any(|e| matches!(e,
                OutputEvent::FocusGained(info)
                    if info.typ == WidgetType::Slider && info.value == Some(expected))));
        }
    }
}

#[test]
fn pointer_focus_keeps_keyboard_control_without_painting_a_focus_ring() {
    for kind in 0..3 {
        let ctx = Context::default();
        let mut values = [0.25, 0.875];
        let mut draw = |events| {
            let mut focused = false;
            let output = frame(&ctx, events, |ui| {
                let response = if kind == 2 {
                    ui.add(RangeSlider::new(&mut values, 0.0..=1.).width(228.))
                } else {
                    let slider = Slider::new(&mut values[0], 0.0..=1.).width(228.);
                    ui.add(if kind == 1 { slider.vertical() } else { slider })
                };
                focused = response.has_focus();
            });
            let rings = output
                .shapes
                .iter()
                .filter(|entry| match &entry.shape {
                    Shape::Rect(r) => r.stroke.width > 0.,
                    Shape::Circle(c) => c.stroke.width > 0.,
                    _ => false,
                })
                .count();
            (values[0], focused, rings)
        };
        let at = |v: f32| {
            if kind == 1 {
                pos2(14., 214. - v * 200.)
            } else {
                pos2(14. + v * 200., 14.)
            }
        };
        draw(vec![]);
        draw(press(at(0.25)));
        assert_eq!(draw(vec![Event::PointerMoved(at(0.5))]), (0.5, true, 0));
        assert_eq!(draw(vec![button(at(0.5), false)]), (0.5, true, 0));
        assert_eq!(draw(vec![Event::PointerGone]), (0.5, true, 0));
        assert_eq!(draw(key(Key::Home)), (0., true, 1));
        assert_eq!(draw(vec![]), (0., true, 1));
        assert_eq!(draw(tap(at(0.25))), (0.25, true, 0));
        assert_eq!(draw(vec![]), (0.25, true, 0));
    }
}

#[test]
fn keyboard_moves_to_the_adjacent_tick_and_leaves_command_shortcuts_alone() {
    for vertical in [false, true] {
        for reverse in [false, true] {
            let ctx = Context::default();
            let draw = |events, mut value| {
                let mut finished = false;
                let mut unconsumed = false;
                frame(&ctx, events, |ui| {
                    let slider = Slider::new(&mut value, 0.0..=10.)
                        .width(228.)
                        .steps(4)
                        .reverse_direction(reverse);
                    let out = if vertical { slider.vertical() } else { slider }.show(ui);
                    finished |= out.finished;
                    out.response.request_focus();
                    unconsumed = ui.input(|i| {
                        i.events
                            .iter()
                            .any(|e| matches!(e, Event::Key { pressed: true, .. }))
                    });
                });
                (value, finished, unconsumed)
            };
            let (mut inc, mut dec) = if vertical {
                (Key::ArrowUp, Key::ArrowDown)
            } else {
                (Key::ArrowRight, Key::ArrowLeft)
            };
            if reverse {
                std::mem::swap(&mut inc, &mut dec);
            }
            draw(vec![], 3.5);
            assert_eq!(draw(key(inc), 3.5), (4., true, false));
            assert_eq!(draw(key(dec), 2.5), (2., true, false));
            assert_eq!(draw(key(dec), 0.), (0., false, false));
            let batch = [inc, dec, Key::Home, Key::End, dec]
                .into_iter()
                .flat_map(key)
                .collect();
            assert_eq!(draw(batch, 3.5), (8., true, false));
            let mut shortcut = key(inc);
            for event in &mut shortcut {
                if let Event::Key { modifiers, .. } = event {
                    *modifiers = Modifiers::COMMAND;
                }
            }
            assert_eq!(draw(shortcut, 3.5), (3.5, false, true));
        }
    }
}

#[test]
fn arrows_immediately_after_drag_handoff_stay_with_the_final_thumb() {
    for rtl in [false, true] {
        for from_upper in [false, true] {
            let ctx = Context::default();
            let mut values = if from_upper { [0.5, 0.75] } else { [0.25, 0.5] };
            let mut draw = |events| {
                frame(&ctx, events, |ui| {
                    let row =
                        egui::UiBuilder::new().ui_stack_info(crate::menus::direction_info(rtl));
                    ui.scope_builder(row, |ui| {
                        ui.add(RangeSlider::new(&mut values, 0.0..=1.).width(228.).steps(7));
                    });
                });
                values
            };
            let mirrored = from_upper != rtl;
            let at = |t: f32| pos2(14. + 200. * if mirrored { 1. - t } else { t }, 14.);
            let inward = if mirrored {
                Key::ArrowRight
            } else {
                Key::ArrowLeft
            };
            draw(vec![]);
            draw(press(at(0.25)));
            assert_eq!(draw(vec![Event::PointerMoved(at(0.5))]), [0.5; 2]);
            let end = at(0.625);
            let expected = if from_upper {
                [0.375, 0.5]
            } else {
                [0.5, 0.625]
            };
            assert_eq!(draw(vec![Event::PointerMoved(end)]), expected);
            draw(vec![button(end, false)]);
            // No intervening idle frame. The second key must hit the same
            // bound even though its neighbor is in the arrow's direction.
            assert_eq!(draw(key(inward)), [0.5; 2]);
            assert_eq!(draw(key(inward)), [0.5; 2]);
        }
    }
}

#[test]
fn range_keyboard_reverses_from_the_other_bound_inside_one_input_packet() {
    let ctx = Context::default();
    let mut values = [2., 6.];
    let mut draw = |events| {
        let mut finished = false;
        frame(&ctx, events, |ui| {
            let output = RangeSlider::new(&mut values, 0.0..=10.).steps(4).show(ui);
            output.response.request_focus();
            finished |= output.finished;
        });
        (values, finished)
    };
    assert_eq!(draw(vec![]), ([2., 6.], false));
    let events = [Key::PageUp, Key::ArrowLeft]
        .into_iter()
        .flat_map(key)
        .collect();
    assert_eq!(draw(events), ([4., 6.], true));
    assert_eq!(draw(vec![]), ([4., 6.], false));
}

#[test]
fn step_midpoints_round_up_before_widening_and_range_height_scales_grabs() {
    let scale = SliderScale {
        min: 0.,
        max: 10.,
        steps: 4,
    };
    assert_eq!(scale.pointer_value(0.7), 8.);
    assert_eq!(scale.pointer_value(0.699), 6.);
    let zero = SliderScale {
        min: -1.,
        max: 2.,
        steps: 2,
    };
    assert_eq!(zero.pointer_value(1. / 3.), 0.);
    assert_eq!(zero.shifted(-1., 1), 0.);
    for (requested, height) in [(12., 12.), (40., 40.), (0., 28.), (f32::NAN, 28.)] {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut range = [0.25, 0.9];
        let mut draw = |events| {
            let out = frame(&ctx, events, |ui| {
                let hit = ui.add(
                    RangeSlider::new(&mut range, 0.0..=1.)
                        .width(height + 200.)
                        .thickness(requested)
                        .key_points(&[0.5])
                        .show_key_points(true),
                );
                assert_eq!(hit.rect.height(), height);
            });
            (range, out.shapes)
        };
        let (_, shapes) = draw(vec![]);
        let center = pos2(height * 0.5 + 50., height * 0.5);
        assert!(shapes.iter().any(|s| matches!(&s.shape, Shape::Circle(c)
            if c.center == center && (c.radius - height * 0.36).abs() < 0.001)));
        assert!(shapes.iter().any(|s| matches!(&s.shape, Shape::Circle(c)
            if c.center == center + vec2(50., 0.) && c.radius == 3.855)));
        let down = center + vec2(height * 0.6, 0.);
        assert_eq!(draw(tap(down)).0, [0.25, 0.9]);
        draw(press(down));
        let moved = down + vec2(50., 0.);
        assert_eq!(draw(vec![Event::PointerMoved(moved)]).0, [0.5, 0.9]);
        draw(vec![button(moved, false)]);
        let outside = moved + vec2(height * 0.05, 0.);
        assert!(draw(tap(outside)).0[0] > 0.5);
    }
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
    // In Float, 0.82 - 0.80 is just inside the default 0.02 threshold.
    assert_eq!(run(tap(at(82.))), [21., 80.]);
    assert_eq!(run(tap(at(66.))), [21., 66.]);
    let marks = SliderPoints {
        values: Some(&[80., 20., 23.]),
        threshold: 0.04,
    };
    let scale = |min, max| SliderScale { min, max, steps: 0 };
    assert_eq!(marks.snap(scale(0., 100.), 0.22), Some(23.));
    assert_eq!(marks.snap(scale(0., 100.), 0.76), None);
    assert_eq!(marks.snap(scale(100., 0.), 0.785), Some(20.));
    // An exactly representable boundary remains excluded.
    let exact = SliderPoints {
        values: Some(&[50.]),
        threshold: 0.125,
    };
    assert_eq!(exact.snap(scale(0., 100.), 0.625), None);
    assert_eq!(exact.snap(scale(-f32::MAX, f32::MAX), 0.5), Some(50.));
}

#[test]
fn custom_mark_distances_use_float_fractions_before_value_interpolation() {
    for vertical in [false, true] {
        let ctx = Context::default();
        let mut value = 0.;
        let mut run = |events| {
            frame(&ctx, events, |ui| {
                let slider = Slider::new(&mut value, 0.0..=100.)
                    .width(228.)
                    .key_points(&[60., 40.])
                    .magnet_threshold(0.2);
                ui.add(if vertical { slider.vertical() } else { slider });
            });
            value
        };
        run(vec![]);
        let mid = if vertical {
            pos2(14., 114.)
        } else {
            pos2(114., 14.)
        };
        // Equal value distances would pick 60. The fraction 0.4 is closer
        // to 0.5 than 0.6 is, even when the marks are not drawn.
        assert_eq!(run(tap(mid)), 40.);
    }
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
fn thumb_taps_use_the_physical_center_for_step_and_magnet_boundaries() {
    // The 1/6 knob sits on a step midpoint. Interpolating the absolute
    // endpoints instead of adding the cap after scaling rounds it down.
    for (vertical, reverse, max, initial, steps, mark, p, expected) in [
        (false, false, 1., 1. / 6., 2, 0., 35., 1. / 3.),
        (true, false, 1., 1. / 6., 2, 0., 100., 1. / 3.),
        // 1 - 88/100 falls outside the 2% magnet. 1 - 73/100 falls inside.
        (false, true, 100., 12., 0, 10., 102., 12.),
        (false, true, 100., 27., 0, 25., 87., 25.),
    ] {
        let ctx = Context::default();
        let mut value = initial;
        let pos = if vertical { pos2(14., p) } else { pos2(p, 14.) };
        let marks = [mark];
        for events in [vec![], tap(pos)] {
            frame(&ctx, events, |ui| {
                let slider = Slider::new(&mut value, 0.0..=max)
                    .width(128.)
                    .reverse_direction(reverse)
                    .steps(steps)
                    .key_points(&marks);
                ui.add(if vertical { slider.vertical() } else { slider });
            });
        }
        assert_eq!(value, expected);
    }

    // Normalizing the lower thumb in Double before converting to Float
    // changes both the grab center and the decision on nonzero ranges.
    for (rtl, initial, steps, mark, x, expected) in [
        (false, 0.236, 0, 0.22, 31., 0.236),
        // SliderBoundaryProbe.kt records a one-ULP edit after missing the magnet.
        (true, 0.252, 0, 0.236, 95., f32::from_bits(0x3e81_0626)),
        (true, 0.53999996, 9, 0.5, 59., 0.58),
    ] {
        let ctx = Context::default();
        let mut values = [initial, 0.85];
        for events in [vec![], tap(pos2(x, 14.))] {
            frame(&ctx, events, |ui| {
                let row = egui::UiBuilder::new().ui_stack_info(crate::menus::direction_info(rtl));
                ui.scope_builder(row, |ui| {
                    ui.add(
                        RangeSlider::new(&mut values, 0.1..=0.9)
                            .width(128.)
                            .steps(steps)
                            .key_points(&[mark]),
                    );
                });
            });
        }
        assert_eq!(values, [expected, 0.85]);
    }
}

#[test]
fn thumb_taps_report_the_same_float_roundtrip_as_compose() {
    // SliderBoundaryProbe.kt compares raw Float bits. A tap can miss
    // the magnet by one ULP and still change the interpolated value.
    for (vertical, rtl, range, point, bits) in [
        (false, true, false, pos2(41., 14.), 0x41d8_0001),
        (true, false, false, pos2(14., 41.), 0x41d8_0001),
        (false, true, true, pos2(95., 14.), 0x3e81_0626),
    ] {
        let ctx = Context::default();
        let mut single = 27.;
        let mut values = [0.252, 0.85];
        let mut draw = |events| {
            let mut response = (false, false);
            frame(&ctx, events, |ui| {
                ui.scope_builder(
                    egui::UiBuilder::new().ui_stack_info(crate::menus::direction_info(rtl)),
                    |ui| {
                        if range {
                            let out = RangeSlider::new(&mut values, 0.1..=0.9)
                                .width(128.)
                                .key_points(&[0.236])
                                .show(ui);
                            response = (out.response.changed(), out.finished);
                        } else {
                            let slider = Slider::new(&mut single, 0.0..=100.)
                                .width(128.)
                                .reverse_direction(true)
                                .key_points(&[25.]);
                            let out = if vertical { slider.vertical() } else { slider }.show(ui);
                            response = (out.response.changed(), out.finished);
                        }
                    },
                );
            });
            response
        };
        assert_eq!(draw(vec![]), (false, false));
        assert_eq!(draw(press(point)), (false, false));
        assert_eq!(draw(vec![button(point, false)]), (true, true));
        assert_eq!(if range { values[0] } else { single }.to_bits(), bits);
        assert_eq!(values[1], 0.85);
    }
}

#[test]
fn single_slider_steps_mirror_the_visual_fraction_before_rounding() {
    for vertical in [false, true] {
        for rtl in [false, true] {
            for reverse in [false, true] {
                let ctx = Context::default();
                let draw = |events, mut value| {
                    let mut finished = false;
                    frame(&ctx, events, |ui| {
                        let row =
                            egui::UiBuilder::new().ui_stack_info(crate::menus::direction_info(rtl));
                        ui.scope_builder(row, |ui| {
                            let slider = Slider::new(&mut value, 0.0..=10.)
                                .width(228.)
                                .steps(9)
                                .reverse_direction(reverse);
                            let out = if vertical { slider.vertical() } else { slider }.show(ui);
                            finished |= out.finished;
                        });
                    });
                    (value, finished)
                };
                let at = |p| if vertical { pos2(14., p) } else { pos2(p, 14.) };
                // 170 / 200 gives tick 9. The mirrored fraction times ten
                // is just below 1.5. RTL only changes the horizontal axis.
                let mirrored = if vertical { !reverse } else { rtl ^ reverse };
                let (start, offset, off_grid, expected) = if mirrored {
                    (214., -5., 1.5, 1.)
                } else {
                    (14., 5., 8.5, 9.)
                };
                draw(vec![], 0.);
                assert_eq!(draw(tap(at(184.)), 0.), (expected, true));
                assert_eq!(draw(tap(at(184. + offset)), off_grid), (expected, true));
                assert_eq!(draw(press(at(start + offset)), 0.), (0., false));
                let end = at(184. + offset);
                assert_eq!(draw(vec![Event::PointerMoved(end)], 0.), (expected, false));
                assert_eq!(draw(vec![button(end, false)], expected), (expected, true));
            }
        }
    }
}

#[test]
fn range_rtl_steps_mirror_the_visual_fraction_before_rounding() {
    let ctx = Context::default();
    let draw = |range: &mut [f32; 2], events| {
        frame(&ctx, events, |ui| {
            let row = egui::UiBuilder::new().ui_stack_info(crate::menus::direction_info(true));
            ui.scope_builder(row, |ui| {
                ui.add(RangeSlider::new(range, 0.0..=10.).width(228.).steps(9));
            });
        });
    };
    // Track centers span x=14..214. Kotlin evaluates 1f - 170f / 200f
    // before multiplying by ten; that product is just below 1.5.
    for (mut range, expected) in [
        ([0., 10.], [1., 10.]),  // nearest lower bound
        ([0., 3.], [0., 1.]),    // equidistant, upper bound
        ([1.5, 10.], [1., 10.]), // on an externally supplied off-grid thumb
    ] {
        draw(&mut range, vec![]);
        draw(&mut range, tap(pos2(184., 14.)));
        assert_eq!(range, expected);
    }

    // A touch 17 points from the lower center is also within range of
    // the upper knob. The grab offset must survive a handoff at the midpoint.
    let mut range = [0., 1.];
    draw(&mut range, vec![]);
    let touch = |x, phase, button_state: Option<bool>| {
        let pos = pos2(x, 14.);
        let mut events = vec![Event::PointerMoved(pos)];
        if let Some(pressed) = button_state {
            events.push(button(pos, pressed));
        }
        events.push(Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: egui::TouchId(1),
            pos,
            phase,
            force: None,
        });
        events
    };
    draw(&mut range, touch(197., egui::TouchPhase::Start, Some(true)));
    draw(&mut range, touch(177., egui::TouchPhase::Move, None));
    assert_eq!(range, [1., 1.]);
    draw(&mut range, touch(167., egui::TouchPhase::Move, None));
    assert_eq!(range, [1., 1.]);
    draw(&mut range, touch(166.5, egui::TouchPhase::Move, None));
    assert_eq!(range, [1., 2.]);
    draw(&mut range, touch(166.5, egui::TouchPhase::End, Some(false)));
    assert_eq!(range, [1., 2.]);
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
