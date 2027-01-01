// SPDX-License-Identifier: GPL-3.0-only
// PagerGestureContractTest.kt and PagerNonTouchContractTest.kt, adapted to egui.
use super::*;

// The desktop adapter emits Touch events for every contact, but mirrors
// pointer events only for the primary finger.
fn touch(id: u64, phase: TouchPhase, x: f32, y: f32) -> Event {
    Event::Touch {
        device_id: TouchDeviceId(1),
        id: TouchId(id),
        phase,
        pos: pos2(x, y),
        force: None,
    }
}

#[test]
fn cancel_settles_to_nearest_page_without_inheriting_the_swipe_velocity() {
    for (x, expected) in [(180., 1), (60., 2)] {
        let mut s = Scene::new();
        s.frame(0., finger(TouchPhase::Start, 300.));
        s.frame(0.03, finger(TouchPhase::Move, x));
        assert_eq!(s.frame(0.04, finger(TouchPhase::Cancel, x)), expected);
        assert!(!s.pager.is_dragging());
        for i in 1..=60 {
            assert_eq!(s.frame(0.04 + i as f64 / 60., vec![]), expected);
        }
        assert_eq!(s.pager.position(), expected as f32);
    }
}

#[test]
fn fast_reverse_fling_wins_over_the_initial_motion_and_nearest_page() {
    for reversed in [false, true] {
        let mut s = Scene::new();
        s.pager.set_layout_direction(reversed, false);
        s.frame(0., finger(TouchPhase::Start, 350.));
        for (i, x) in [230., 120., 58., 108.].into_iter().enumerate() {
            s.frame((i + 1) as f64 * 0.016, finger(TouchPhase::Move, x));
        }
        assert_eq!(s.pager.position().round(), if reversed { 0. } else { 2. });
        assert_eq!(s.frame(0.08, finger(TouchPhase::End, 108.)), 1);
        assert_eq!(s.pager.velocity > 0., reversed);
    }
}

#[test]
fn a_trackpad_reversal_can_undo_a_fling_before_the_wheel_timeout() {
    let mut s = Scene::new();
    for (i, dx) in [-80., -160., -100., 70.].into_iter().enumerate() {
        s.frame(
            i as f64 * 0.016,
            wheel(vec2(dx, 0.), MouseWheelUnit::Point, Modifiers::NONE),
        );
    }
    assert!(s.pager.position() > 1.5);
    assert_eq!(s.frame(0.11, vec![]), 1);
    assert!(!s.pager.is_dragging());
}

#[test]
fn restoring_a_hidden_pager_discards_stale_contacts_wheel_and_child_bounds() {
    for touch in [false, true] {
        let mut s = Scene::new();
        if touch {
            s.frame(0., finger(TouchPhase::Start, 350.));
            s.frame(0.02, finger(TouchPhase::Move, 70.));
        } else {
            s.frame(
                0.02,
                wheel(vec2(-90., 0.), MouseWheelUnit::Point, Modifiers::NONE),
            );
        }
        assert!(s.pager.is_dragging());
        let nearest = s.pager.position().round() as usize;
        s.pager.register_horizontal_child(s.viewport);
        let _ = s.ctx.run(
            RawInput {
                time: Some(0.04),
                events: if touch {
                    finger(TouchPhase::End, 70.)
                } else {
                    vec![]
                },
                ..Default::default()
            },
            |_| {},
        );
        assert_eq!(s.frame(1., finger(TouchPhase::Start, 50.)), nearest);
        assert!(!s.pager.is_dragging());
        assert_eq!(s.pager.position(), nearest as f32);
        s.frame(1.03, finger(TouchPhase::Move, 340.));
        assert!(s.pager.is_dragging());
        assert_eq!(s.frame(1.06, finger(TouchPhase::End, 340.)), nearest - 1);
    }
}

#[test]
fn batched_cross_axis_starts_at_a_boundary_survive_discard_without_replay() {
    for (gesture, count, read_pass, expected) in [
        (PagerGesture::CrossAxis, 1, 0, 1),
        (PagerGesture::CrossAxis, 2, 1, 2),
        (PagerGesture::Horizontal, 1, 0, 0),
    ] {
        let mut s = Scene::new();
        s.pager = PagerState::new(0);
        s.ctx.style_mut(|style| style.animation_time = 0.);
        let events = (0..count)
            .flat_map(|id| {
                [
                    touch(id, TouchPhase::Start, 150., 100.),
                    touch(id, TouchPhase::Move, 250., 100.),
                    touch(id, TouchPhase::End, 250., 100.),
                ]
            })
            .collect();
        let mut delivered = 0;
        let mut child = PagerState::new(1);
        let output = s.ctx.run(
            RawInput {
                screen_rect: Some(s.viewport),
                events,
                ..Default::default()
            },
            |ctx| {
                let mode = Some(gesture);
                assert_eq!(
                    s.pager.update_selection(ctx, 0, 3, s.viewport, mode, false),
                    0
                );
                assert_eq!(s.pager.position(), 0.);
                assert!(!s.pager.is_dragging());
                child.update(ctx, 1, 3, s.viewport, Some(PagerGesture::CrossAxis), false);
                assert_eq!(child.take_cross_axis_starts(), 0);
                if ctx.current_pass_index() >= read_pass {
                    delivered += s.pager.take_cross_axis_starts();
                    assert_eq!(s.pager.take_cross_axis_starts(), 0);
                }
                if ctx.current_pass_index() == 0 {
                    ctx.request_discard("Repeat pager layout");
                }
            },
        );
        assert_eq!(output.platform_output.num_completed_passes, 2);
        assert_eq!(delivered, expected);
    }
}

#[test]
fn cross_axis_start_belongs_to_the_gesture_not_each_finger_or_frame() {
    let mut s = Scene::new();
    s.ctx.options_mut(|o| o.input_options.max_click_dist = 8.);
    s.frame(0., finger(TouchPhase::Start, 300.));
    s.frame(0.01, finger(TouchPhase::Move, 292.));
    assert_eq!(s.pager.take_cross_axis_starts(), 0);
    s.frame(0.02, finger(TouchPhase::Move, 270.));
    assert_eq!(s.pager.take_cross_axis_starts(), 1);
    s.frame(0.03, vec![touch(2, TouchPhase::Start, 160., 100.)]);
    assert_eq!(s.pager.take_cross_axis_starts(), 0);
    s.frame(0.04, finger(TouchPhase::End, 270.));
    assert_eq!(s.pager.take_cross_axis_starts(), 0);
    s.frame(0.05, vec![touch(2, TouchPhase::Move, 110., 100.)]);
    assert!(s.pager.is_dragging());
    assert_eq!(s.pager.take_cross_axis_starts(), 0);
    s.frame(0.06, vec![touch(2, TouchPhase::Cancel, 110., 100.)]);
    assert_eq!(s.pager.take_cross_axis_starts(), 0);
    s.frame(
        0.07,
        vec![
            touch(3, TouchPhase::Start, 200., 100.),
            touch(3, TouchPhase::Move, 190., 180.),
            touch(3, TouchPhase::End, 100., 180.),
        ],
    );
    assert_eq!(s.pager.take_cross_axis_starts(), 0);
    // Unread events are not replayed into a later update.
    s.frame(0.08, finger(TouchPhase::Start, 200.));
    s.frame(0.09, finger(TouchPhase::Move, 120.));
    assert!(s.pager.is_dragging());
    s.frame(0.10, finger(TouchPhase::End, 120.));
    assert_eq!(s.pager.take_cross_axis_starts(), 0);
}

#[test]
fn takeover_waits_for_horizontal_slop_and_keeps_only_the_excess() {
    let mut s = Scene::new();
    s.ctx.options_mut(|o| o.input_options.max_click_dist = 8.);
    s.frame(0., finger(TouchPhase::Start, 300.));
    for (n, x, y) in [(1, 294., 106.), (2, 292., 106.), (3, 290., 110.)] {
        s.frame(n as f64 * 0.01, vec![touch(1, TouchPhase::Move, x, y)]);
        assert!(!s.pager.is_dragging());
    }
    s.frame(0.04, vec![touch(1, TouchPhase::Move, 280., 106.)]);
    assert!(s.pager.is_dragging());
    assert!((s.pager.position() - 1.03).abs() < 1e-5);
}

#[test]
fn primary_lift_transfers_motion_and_resets_velocity() {
    for continued in [true, false] {
        let mut s = Scene::new();
        s.frame(0., finger(TouchPhase::Start, 330.));
        s.frame(0.03, finger(TouchPhase::Move, 230.));
        let before = s.pager.position();
        s.frame(0.04, vec![touch(2, TouchPhase::Start, 350., 240.)]);
        assert!(s.pager.is_dragging());
        s.frame(0.05, finger(TouchPhase::End, 230.));
        assert!(s.pager.is_dragging());
        assert_eq!(s.pager.position(), before);
        let x = if continued { 210. } else { 350. };
        s.frame(0.065, vec![touch(2, TouchPhase::Move, x, 240.)]);
        assert!((s.pager.position() - (before + (350. - x) / 400.)).abs() < 1e-5);
        let end = s.frame(0.08, vec![touch(2, TouchPhase::End, x, 240.)]);
        assert_eq!(end, if continued { 2 } else { 1 });
        assert!(!s.pager.is_dragging());
    }
}

#[test]
fn smooth_wheel_applies_six_points_then_animates_the_remainder() {
    let mut s = Scene::new();
    s.ctx.set_os(egui::os::OperatingSystem::Windows);
    s.frame(
        0.,
        wheel(vec2(-3., 0.), MouseWheelUnit::Line, Modifiers::NONE),
    );
    assert!((s.pager.position() - 1.015).abs() < 1e-5);
    s.frame(0.025, vec![]);
    assert!(s.pager.position() > 1.015);
    assert!(s.pager.is_dragging());
    assert_eq!(s.frame(0.15, vec![]), 2);
    assert!(!s.pager.is_dragging());
}

#[test]
fn pager_wheel_tail_cannot_scroll_a_child_under_the_pointer() {
    for (delta, unit, modifiers) in [
        (vec2(-120., 0.), MouseWheelUnit::Point, Modifiers::NONE),
        (vec2(0., -3.), MouseWheelUnit::Line, Modifiers::SHIFT),
    ] {
        let mut s = Scene::new();
        s.frame(0., vec![]);
        let mut passes = 0;
        let _ = s.ctx.run(
            RawInput {
                screen_rect: Some(s.viewport),
                time: Some(0.01),
                events: wheel(delta, unit, modifiers),
                ..Default::default()
            },
            |ctx| {
                s.pager
                    .update(ctx, 1, 5, s.viewport, Some(PagerGesture::CrossAxis), false);
                assert_eq!(ctx.input(|i| i.smooth_scroll_delta.x), 0.);
                if passes == 0 {
                    ctx.request_discard("pager child moved");
                }
                passes += 1;
            },
        );
        assert_eq!(passes, 2);
        assert!(s.pager.is_dragging());
        let child = Rect::from_min_max(pos2(0., 40.), pos2(400., 180.));
        // egui's decay outlives the pager timeout. A newly visible tab row
        // must not receive an impulse already used to turn the page.
        for frame in 2..=24 {
            s.pager.register_horizontal_child(child);
            let events = if frame == 3 {
                wheel(vec2(0., -2.), MouseWheelUnit::Point, Modifiers::NONE)
            } else {
                vec![]
            };
            s.frame(f64::from(frame) / 100., events);
            assert_eq!(s.ctx.input(|i| i.smooth_scroll_delta.x), 0.);
            if frame == 3 {
                assert_eq!(s.ctx.input(|i| i.smooth_scroll_delta.y), -2.);
            }
        }
        assert!(!s.pager.is_dragging());
    }
}

#[test]
fn a_new_horizontal_wheel_in_a_child_keeps_its_own_tail() {
    let mut s = Scene::new();
    s.frame(0., vec![]);
    let mut previous = 0.;
    for frame in 1..=4 {
        // The row first appears under the pointer after the pager has
        // consumed the initial wheel. Only the later event belongs to it.
        let events = match frame {
            1 => wheel(vec2(-40., 0.), MouseWheelUnit::Point, Modifiers::NONE),
            3 => wheel(vec2(-80., 0.), MouseWheelUnit::Point, Modifiers::NONE),
            _ => vec![],
        };
        let mut offset = 0.;
        let _ = s.ctx.run(
            RawInput {
                screen_rect: Some(s.viewport),
                time: Some(f64::from(frame) / 100.),
                events,
                ..Default::default()
            },
            |ctx| {
                s.pager
                    .update(ctx, 1, 5, s.viewport, Some(PagerGesture::CrossAxis), false);
                egui::CentralPanel::default().show(ctx, |ui| {
                    let row = egui::ScrollArea::horizontal()
                        .auto_shrink([false, false])
                        .show(ui, |ui| ui.allocate_space(vec2(1200., 160.)));
                    s.pager.register_horizontal_child(row.inner_rect);
                    offset = row.state.offset.x;
                });
            },
        );
        if frame <= 2 {
            assert_eq!(offset, 0.);
        } else {
            assert!(offset > previous);
        }
        previous = offset;
    }
}

#[test]
fn losing_window_focus_delivers_the_same_zero_velocity_cancellation() {
    let mut s = Scene::new();
    s.frame(0., finger(TouchPhase::Start, 310.));
    s.frame(0.03, finger(TouchPhase::Move, 50.));
    let _ = s.ctx.run(
        RawInput {
            focused: false,
            time: Some(0.04),
            screen_rect: Some(s.viewport),
            events: vec![
                Event::WindowFocused(false),
                touch(1, TouchPhase::Cancel, 0., 0.),
            ],
            ..Default::default()
        },
        |ctx| {
            let page = s
                .pager
                .update(ctx, 1, 5, s.viewport, Some(PagerGesture::CrossAxis), false);
            assert_eq!(page, 2);
        },
    );
    assert!(!s.pager.is_dragging());
}

#[test]
fn a_coalesced_focus_loss_cancels_only_the_previous_finger() {
    for restart in [false, true] {
        let mut s = Scene::new();
        s.frame(0., finger(TouchPhase::Start, 320.));
        s.frame(0.025, finger(TouchPhase::Move, 60.));
        assert!(s.pager.position() > 1.5);
        let mut events = vec![Event::WindowFocused(false), Event::WindowFocused(true)];
        if restart {
            events.push(touch(2, TouchPhase::Start, 40., 100.));
        }
        // A synthetic up from the old stream must not reverse the page.
        events.extend(finger(TouchPhase::End, 350.));
        assert_eq!(s.frame(0.03, events), 2);
        if restart {
            s.frame(0.05, vec![touch(2, TouchPhase::Move, 240., 100.)]);
            assert!(s.pager.is_dragging());
            assert_eq!(
                s.frame(0.06, vec![touch(2, TouchPhase::End, 240., 100.)]),
                1
            );
        } else {
            assert!(!s.pager.is_dragging());
            assert_eq!(s.frame(0.2, vec![]), 2);
        }
    }
}

#[test]
fn tapping_during_the_trackpad_timeout_settles_without_replaying_the_fling() {
    for (travel, expected) in [(120., 1), (270., 2)] {
        let mut s = Scene::new();
        s.frame(
            0.,
            wheel(vec2(-travel, 0.), MouseWheelUnit::Point, Modifiers::NONE),
        );
        assert!(s.pager.is_dragging());
        assert_eq!(s.frame(0.02, finger(TouchPhase::Start, 160.)), expected);
        assert_eq!(s.frame(0.03, finger(TouchPhase::End, 160.)), expected);
        assert_eq!(s.frame(0.1, vec![]), expected);
        assert!(!s.pager.is_dragging());
    }
}

#[test]
fn losing_input_ownership_settles_touch_and_trackpad_at_the_nearest_page() {
    for touch in [false, true] {
        for across in [false, true] {
            let mut s = Scene::new();
            let travel = if across { 270. } else { 130. };
            if touch {
                s.frame(0., finger(TouchPhase::Start, 320.));
                s.frame(0.02, finger(TouchPhase::Move, 320. - travel));
            } else {
                s.frame(
                    0.02,
                    wheel(vec2(-travel, 0.), MouseWheelUnit::Point, Modifiers::NONE),
                );
            }
            assert!(s.pager.is_dragging());
            let expected = if across { 2 } else { 1 };
            let _ = s.ctx.run(
                RawInput {
                    time: Some(0.03),
                    screen_rect: Some(s.viewport),
                    ..Default::default()
                },
                |ctx| {
                    assert_eq!(s.pager.update(ctx, 1, 5, s.viewport, None, false), expected);
                },
            );
            assert!(!s.pager.is_dragging());
            for tick in 1..=60 {
                assert_eq!(s.frame(0.03 + f64::from(tick) / 60., vec![]), expected);
            }
            assert_eq!(s.pager.position(), expected as f32);
        }
    }
}

#[test]
fn two_nested_pagers_cannot_drag_the_same_finger() {
    for (claim_later, no_move) in [(false, false), (true, false), (false, true)] {
        let mut outer = Scene::new();
        let mut inner = PagerState::new(1);
        outer
            .ctx
            .options_mut(|o| o.input_options.max_click_dist = 8.);
        let mut frame = |time, event| {
            let _ = outer.ctx.run(
                RawInput {
                    time: Some(time),
                    screen_rect: Some(outer.viewport),
                    events: vec![event],
                    ..Default::default()
                },
                |ctx| {
                    let mode = if claim_later {
                        PagerGesture::Horizontal
                    } else {
                        PagerGesture::CrossAxis
                    };
                    outer.pager.update(
                        ctx,
                        outer.pager.target,
                        5,
                        outer.viewport,
                        Some(mode),
                        false,
                    );
                    inner.update(
                        ctx,
                        inner.target,
                        5,
                        outer.viewport,
                        Some(PagerGesture::CrossAxis),
                        false,
                    );
                },
            );
            (outer.pager.is_dragging(), inner.is_dragging())
        };
        frame(0., touch(1, TouchPhase::Start, 300., 100.));
        if no_move {
            frame(0.05, touch(1, TouchPhase::End, 60., 106.));
            assert_eq!((outer.pager.target, inner.target), (2, 1));
            continue;
        }
        let acquired = frame(0.01, touch(1, TouchPhase::Move, 290., 106.));
        assert_eq!(acquired, (!claim_later, claim_later));
        assert_eq!(
            frame(0.03, touch(1, TouchPhase::Move, 60., 106.)),
            (true, false)
        );
        frame(0.05, touch(1, TouchPhase::End, 60., 106.));
        assert_eq!((outer.pager.target, inner.target), (2, 1));
    }
}

#[test]
fn an_incoming_pager_keeps_its_contact_as_the_parent_slides_into_place() {
    for reversed in [false, true] {
        let ctx = Context::default();
        let mut pager = PagerState::new(1);
        pager.set_layout_direction(reversed, false);
        let mut frame = |time, origin, events| {
            let viewport = Rect::from_min_size(pos2(origin, 40.), vec2(400., 300.));
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 800.))),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    pager.update(
                        ctx,
                        pager.target,
                        5,
                        viewport,
                        Some(PagerGesture::CrossAxis),
                        false,
                    );
                },
            );
            (pager.is_dragging(), pager.position(), pager.target)
        };
        frame(0., 120., finger(TouchPhase::Start, 350.));
        let (held, first, _) = frame(0.016, 80., finger(TouchPhase::Move, 300.));
        assert!(held);
        let (held, still, _) = frame(0.032, 40., vec![]);
        assert!(held);
        assert_eq!(first, still);
        let (held, moved, _) = frame(0.048, 0., finger(TouchPhase::Move, 60.));
        assert!(held);
        assert!(((moved - first).abs() - 240. / 400.).abs() < 1e-6);
        let (held, _, target) = frame(0.064, 0., finger(TouchPhase::Cancel, 60.));
        assert!(!held);
        assert_eq!(target, if reversed { 0 } else { 2 });
    }
}

#[test]
fn translating_a_parent_preserves_pending_trackpad_release() {
    let mut s = Scene::new();
    s.frame(
        0.,
        wheel(vec2(-260., 0.), MouseWheelUnit::Point, Modifiers::NONE),
    );
    let position = s.pager.position();
    s.viewport = s.viewport.translate(vec2(20., 10.));
    s.frame(0.02, vec![]);
    assert!(s.pager.is_dragging());
    assert_eq!(s.pager.position(), position);
    assert_eq!(s.frame(0.08, vec![]), 2);
    assert!(!s.pager.is_dragging());
}

#[test]
fn shrinking_the_page_count_stops_a_wheel_animation_at_the_new_boundary() {
    let mut s = Scene::new();
    s.frame(
        0.,
        wheel(vec2(-9., 0.), MouseWheelUnit::Line, Modifiers::NONE),
    );
    let _ = s.ctx.run(
        RawInput {
            time: Some(0.2),
            ..Default::default()
        },
        |ctx| {
            let n = s
                .pager
                .update(ctx, 1, 2, s.viewport, Some(PagerGesture::CrossAxis), false);
            assert_eq!(n, 1);
            assert_eq!(s.pager.position(), 1.);
        },
    );
}

#[test]
fn explicit_request_cancels_wheel_even_when_selection_has_not_changed() {
    for unit in [MouseWheelUnit::Point, MouseWheelUnit::Line] {
        let mut s = Scene::new();
        let x = if unit == MouseWheelUnit::Point {
            -240.
        } else {
            -6.
        };
        s.frame(0., wheel(vec2(x, 0.), unit, Modifiers::NONE));
        assert!(s.pager.is_dragging());
        s.pager.request_page(1);
        assert_eq!(s.frame(0.01, vec![]), 1);
        assert!(!s.pager.is_dragging());
        for i in 1..=50 {
            assert_eq!(s.frame(0.01 + i as f64 / 60., vec![]), 1);
        }
        assert_eq!(s.pager.position(), 1.);
        s.frame(
            1.,
            wheel(vec2(0., 140.), MouseWheelUnit::Point, Modifiers::NONE),
        );
        assert_eq!(s.ctx.input(|i| i.raw_scroll_delta.y), 140.);
    }
}

#[test]
fn late_cancel_cannot_override_a_requested_page_or_a_newer_drag() {
    let mut s = Scene::new();
    s.frame(0., finger(TouchPhase::Start, 300.));
    s.frame(0.03, finger(TouchPhase::Move, 170.));
    s.pager.request_page(3);
    assert_eq!(s.frame(0.035, finger(TouchPhase::Cancel, 150.)), 3);
    assert_eq!(s.frame(0.20, vec![]), 3);

    let mut s = Scene::new();
    s.frame(0., finger(TouchPhase::Start, 300.));
    s.frame(0.03, finger(TouchPhase::Move, 200.));
    let mut events = finger(TouchPhase::Cancel, 200.);
    events.extend(finger(TouchPhase::Start, 40.));
    s.frame(0.04, events);
    s.frame(0.07, finger(TouchPhase::Move, 330.));
    assert_eq!(s.frame(0.09, finger(TouchPhase::End, 330.)), 0);
}

#[test]
fn horizontal_children_keep_their_touch_and_wheel_only_inside_registered_bounds() {
    let child = Rect::from_min_max(pos2(0., 40.), pos2(400., 180.));
    for inside in [false, true] {
        let mut s = Scene::new();
        s.child = Some(Sense::drag());
        s.frame(0., vec![]);
        s.pager.register_horizontal_child(child);
        let y = if inside { 100. } else { 280. };
        s.frame(0.01, vec![touch(1, TouchPhase::Start, 300., y)]);
        s.frame(0.025, vec![touch(1, TouchPhase::Move, 60., y)]);
        assert_eq!(s.pager.is_dragging(), !inside);
        let page = s.frame(0.04, vec![touch(1, TouchPhase::End, 60., y)]);
        assert_eq!(page, if inside { 1 } else { 2 });
    }
    let mut s = Scene::new();
    s.pager.register_horizontal_child(child);
    s.frame(
        0.,
        wheel(vec2(-120., 0.), MouseWheelUnit::Point, Modifiers::NONE),
    );
    assert_eq!(s.ctx.input(|i| i.raw_scroll_delta.x), -120.);
    assert_eq!(s.pager.position(), 1.);
    // Regions must not outlive their child when a page stops painting.
    s.frame(
        0.02,
        wheel(vec2(-120., 0.), MouseWheelUnit::Point, Modifiers::NONE),
    );
    assert!(s.pager.is_dragging());
}

#[test]
fn layout_direction_and_reverse_layout_apply_to_touch_wheel_offsets_and_actions() {
    for rtl in [false, true] {
        for reverse in [false, true] {
            let mirrored = rtl ^ reverse;
            let expected = if mirrored { 0 } else { 2 };
            let mut s = Scene::new();
            s.pager.set_layout_direction(rtl, reverse);
            s.frame(0., finger(TouchPhase::Start, 320.));
            s.frame(0.04, finger(TouchPhase::Move, 90.));
            assert_eq!(s.pager.take_cross_axis_starts(), 1);
            let visible: Vec<_> = s.pager.visible_pages(5).collect();
            assert_eq!(visible.len(), 2);
            assert!(visible.iter().any(|&(p, x)| p == 1 && x < -0.5));
            assert_eq!(s.frame(0.06, finger(TouchPhase::End, 90.)), expected);
            let mut s = Scene::new();
            s.pager.set_layout_direction(rtl, reverse);
            s.frame(
                0.,
                wheel(vec2(-240., 0.), MouseWheelUnit::Point, Modifiers::NONE),
            );
            assert_eq!(s.pager.take_cross_axis_starts(), 0);
            assert_eq!(s.frame(0.08, vec![]), expected);
            let mut s = Scene::new();
            s.ctx.style_mut(|style| style.animation_time = 0.);
            s.pager.set_layout_direction(rtl, reverse);
            assert!(s.pager.page_right(3));
            assert_eq!(s.frame(0., vec![]), expected);
            assert!(!s.pager.page_right(3));
            assert!(s.pager.page_left(3));
            assert_eq!(s.frame(0.02, vec![]), 1);
            s.pager.set_layout_direction(!rtl, reverse);
            assert!(s.pager.page_left(3));
            assert_eq!(s.frame(0.04, vec![]), expected);
        }
    }
}
