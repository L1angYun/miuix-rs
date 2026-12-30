// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{Context, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};

struct Host {
    ctx: Context,
    display: NavDisplay<u32>,
    nav: NavController<u32>,
}

impl Host {
    fn new() -> Self {
        let mut nav = NavController::new(1);
        nav.push(2);
        Self {
            nav,
            ctx: Context::default(),
            display: NavDisplay::new("test"),
        }
    }

    fn frame(&mut self, time: f64, events: Vec<Event>) {
        self.frame_with_width(time, 400., events);
    }

    fn frame_with_width(&mut self, time: f64, width: f32, events: Vec<Event>) {
        let bounds = Rect::from_min_size(Pos2::ZERO, vec2(width, 600.0));
        let _ = self.ctx.run(
            RawInput {
                time: Some(time),
                events,
                screen_rect: Some(bounds),
                ..Default::default()
            },
            |ctx| self.display.update(ctx, &mut self.nav, bounds, true),
        );
    }
}

fn button(x: f32, pressed: bool) -> Event {
    button_at(pos2(x, 200.0), pressed)
}

fn button_at(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

fn key_down(key: Key) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn holding_a_back_key_cannot_pop_again_until_release() {
    for key in [Key::Escape, Key::BrowserBack] {
        let mut h = Host::new();
        h.nav.push(3);
        h.frame(0., vec![key_down(key)]);
        assert_eq!(h.nav.back_stack, [1, 2]);
        // egui flags subsequent key downs as repeats until it sees a key up.
        for time in [0.1, 0.8] {
            h.frame(time, vec![key_down(key)]);
            assert!(!h.ctx.input(|i| i.key_pressed(key)));
            assert_eq!(h.nav.back_stack, [1, 2]);
        }
        let mut up = key_down(key);
        if let Event::Key { pressed, .. } = &mut up {
            *pressed = false;
        }
        h.frame(1., vec![up, key_down(key)]);
        assert_eq!(h.nav.back_stack, [1]);
    }
}

#[test]
fn back_keeps_modified_shortcuts_and_accepts_a_fresh_alias_alongside_a_repeat() {
    let mut h = Host::new();
    h.nav.push(3);
    let mut modified = key_down(Key::Escape);
    if let Event::Key { modifiers, .. } = &mut modified {
        *modifiers = Modifiers::SHIFT;
    }
    h.frame(0., vec![modified]);
    assert!(h.ctx.input(|i| i.key_pressed(Key::Escape)));
    assert_eq!(h.nav.back_stack, [1, 2, 3]);
    h.frame(0.1, vec![key_down(Key::BrowserBack), key_down(Key::Escape)]);
    assert_eq!(h.nav.back_stack, [1, 2]);
    assert!(
        !h.ctx
            .input(|i| i.key_pressed(Key::Escape) || i.key_pressed(Key::BrowserBack))
    );
}

#[test]
fn discrete_back_during_swipe_pops_once_and_ignores_the_later_lift() {
    for key in [Key::Escape, Key::BrowserBack] {
        let mut h = Host::new();
        h.nav.push(3);
        h.frame(0., vec![button(10., true)]);
        h.frame(0.2, vec![Event::PointerMoved(pos2(58., 200.))]);
        assert_eq!(h.display.driver().phase(), NavPhase::Gesture);
        h.frame(0.25, vec![key_down(key)]);
        assert_eq!(h.display.driver().phase(), NavPhase::Commit);
        assert_eq!(h.nav.back_stack, [1, 2]);
        h.frame(0.26, vec![button(320., false)]);
        assert_eq!(h.nav.back_stack, [1, 2]);
        h.frame(1., vec![]);
        assert_eq!(h.display.driver().phase(), NavPhase::Idle);
        assert!(!h.display.blocks_input());
    }
}

#[test]
fn delegating_discrete_back_keeps_the_outer_swipe_available() {
    let mut h = Host::new();
    h.display.system_back_enabled = false;
    h.frame(0., vec![key_down(Key::Escape)]);
    assert_eq!(h.nav.back_stack, [1, 2]);
    assert!(h.ctx.input(|i| i.key_pressed(Key::Escape)));
    h.frame(0.1, vec![button(10., true)]);
    h.frame(0.3, vec![Event::PointerMoved(pos2(318., 200.))]);
    h.frame(0.5, vec![button(318., false)]);
    assert_eq!(h.nav.back_stack, [1]);
}

#[test]
fn a_side_button_and_its_key_aliases_are_consumed_by_one_stack_once() {
    for aliases in [false, true] {
        let ctx = Context::default();
        let mut inner = NavDisplay::new("inner");
        let mut outer = NavDisplay::new("outer");
        let mut child = NavController {
            back_stack: vec![1, 2, 3],
        };
        let mut parent = NavController {
            back_stack: vec![4, 5],
        };
        let mut events = vec![Event::PointerButton {
            pos: pos2(20., 40.),
            button: PointerButton::Extra1,
            pressed: true,
            modifiers: Modifiers::NONE,
        }];
        if aliases {
            events.extend([key_down(Key::BrowserBack), key_down(Key::Escape)]);
        }
        let _ = ctx.run(
            RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                let bounds = ctx.screen_rect();
                inner.update(ctx, &mut child, bounds, true);
                inner.update(ctx, &mut child, bounds, true);
                outer.update(ctx, &mut parent, bounds, true);
            },
        );
        assert_eq!(child.back_stack, [1, 2]);
        assert_eq!(parent.back_stack, [4, 5]);
        assert_eq!(inner.driver().phase(), NavPhase::Programmatic);
        assert_eq!(outer.driver().phase(), NavPhase::Idle);
    }
}

#[test]
fn a_recreated_display_with_the_same_salt_rejects_the_previous_hosts_callbacks() {
    let mut old = Host::new();
    let stale = old
        .display
        .begin_predictive_back_session(&old.ctx, &old.nav)
        .unwrap();
    drop(old);
    let mut h = Host::new();
    let fresh = h
        .display
        .begin_predictive_back_session(&h.ctx, &h.nav)
        .unwrap();
    assert_ne!(stale, fresh);
    let sample = CrossActivityGesture {
        progress: 0.35,
        ..Default::default()
    };
    assert!(!stale.progress(&mut h.display, &h.ctx, sample));
    assert!(!stale.finish(&mut h.display, &h.ctx, &mut h.nav, true, 2.));
    assert_eq!(h.display.driver().depth(), 1.);
    assert_eq!(h.nav.back_stack, [1, 2]);
    assert!(fresh.progress(&mut h.display, &h.ctx, sample));
    assert!(fresh.finish(&mut h.display, &h.ctx, &mut h.nav, true, 2.));
    assert_eq!(h.nav.back_stack, [1]);
}

#[test]
fn duplicate_predictive_samples_need_no_redraw_but_vertical_movement_does() {
    let mut h = Host::new();
    h.frame(0., vec![]);
    let session = h
        .display
        .begin_predictive_back_session(&h.ctx, &h.nav)
        .unwrap();
    let mut sample = CrossActivityGesture {
        progress: 0.25,
        ..Default::default()
    };
    assert!(session.progress(&mut h.display, &h.ctx, sample));
    for frame in 1..=4 {
        h.frame(frame as f64 / 60., vec![]);
    }
    assert!(!h.ctx.has_requested_repaint());
    assert!(session.progress(&mut h.display, &h.ctx, sample));
    assert!(!h.ctx.has_requested_repaint());
    sample.touch_delta_y = 20.;
    assert!(session.progress(&mut h.display, &h.ctx, sample));
    assert!(h.ctx.has_requested_repaint());
}

#[test]
fn resize_preserves_the_active_swipe_extent_and_resamples_it_on_next_down() {
    let mut h = Host::new();
    h.frame(0., vec![button(10., true)]);
    h.frame_with_width(0.1, 800., vec![Event::PointerMoved(pos2(118., 200.))]);
    assert_eq!(h.display.driver().progress(), 0.25);
    h.frame_with_width(0.3, 800., vec![button(118., false)]);
    h.frame_with_width(1., 800., vec![button(10., true)]);
    h.frame_with_width(1.2, 800., vec![Event::PointerMoved(pos2(118., 200.))]);
    assert_eq!(h.display.driver().progress(), 0.125);
    h.frame_with_width(1.4, 800., vec![button(118., false)]);
    assert_eq!(h.nav.back_stack, [1, 2]);
}

#[test]
fn physical_swipe_tracks_the_requested_axis_and_freezes_the_edge_on_release() {
    use NavSwipeDirection::*;
    for (direction, start, end, edge) in [
        (
            LeftToRight,
            pos2(20., 200.),
            pos2(278., 250.),
            CrossActivityEdge::Left,
        ),
        (
            RightToLeft,
            pos2(380., 200.),
            pos2(122., 180.),
            CrossActivityEdge::Right,
        ),
        (
            TopToBottom,
            pos2(200., 20.),
            pos2(215., 403.),
            CrossActivityEdge::None,
        ),
        (
            BottomToTop,
            pos2(200., 580.),
            pos2(190., 197.),
            CrossActivityEdge::None,
        ),
    ] {
        let mut h = Host::new();
        h.display.cross_activity = true;
        h.display.swipe_direction = direction;
        h.frame(0., vec![button_at(start, true)]);
        h.frame(0.2, vec![Event::PointerMoved(end)]);
        let sample = h.display.cross_activity_sample(&h.ctx, h.ctx.screen_rect());
        assert_eq!(sample.phase, NavPhase::Gesture);
        assert_eq!(
            sample.gesture,
            Some(CrossActivityGesture {
                progress: 0.625,
                edge,
                touch_delta_y: end.y - start.y
            })
        );
        // The UP coordinate is velocity evidence only, not another drag.
        h.frame(0.4, vec![button_at(start, false)]);
        h.display.swipe_direction = LeftToRight;
        h.frame(0.45, vec![]);
        let released = h.display.cross_activity_sample(&h.ctx, h.ctx.screen_rect());
        assert_eq!(released.phase, NavPhase::Commit);
        assert_eq!(released.gesture, sample.gesture);
        assert_eq!(h.nav.back_stack, [1]);
    }
}

fn finger(id: u64, phase: egui::TouchPhase, x: f32) -> Event {
    Event::Touch {
        device_id: egui::TouchDeviceId(1),
        id: egui::TouchId(id),
        phase,
        pos: pos2(x, 200.),
        force: None,
    }
}

#[test]
fn an_echoed_touch_lift_cannot_start_or_advance_a_swipe() {
    use egui::TouchPhase::{End, Move, Start};
    for (x, phase) in [
        (None, NavPhase::Idle),
        (Some(58.), NavPhase::Cancel),
        (Some(318.), NavPhase::Commit),
    ] {
        let mut h = Host::new();
        h.frame(0., vec![finger(1, Start, 10.), button(10., true)]);
        if let Some(x) = x {
            h.frame(
                0.2,
                vec![finger(1, Move, x), Event::PointerMoved(pos2(x, 200.))],
            );
        }
        // Wait past the velocity window so only pressed travel determines
        // the outcome. Reproduce the desktop adapter's End, move, up order.
        let end = if x == Some(318.) { 10. } else { 318. };
        h.frame(
            0.4,
            vec![
                finger(1, End, end),
                Event::PointerMoved(pos2(end, 200.)),
                button(end, false),
                Event::PointerGone,
            ],
        );
        assert_eq!(h.display.driver().phase(), phase);
        assert_eq!(
            h.nav.back_stack.len(),
            if phase == NavPhase::Commit { 1 } else { 2 }
        );
    }
}

#[test]
fn custom_multi_pop_keeps_the_swipe_pivot_only_until_its_page_exits() {
    use std::time::Duration;

    static SLIDE: NavGraphicsTransition = NavGraphicsTransition {
        motion: NavMotion {
            programmatic: NavSettleSpec::linear(Duration::from_secs(1)),
            ..NavMotion::DEFAULT
        },
        ..NavGraphicsTransition::new(|_| NavTransform::default())
    };
    let mut h = Host::new();
    h.nav.push(3);
    h.display.transition =
        Some(NavTransition::Custom(&SLIDE).with_swipe(NavSwipeDirection::LeftToRight));
    h.display.set_on_back(|nav| nav.pop_until(|key| *key == 1));
    h.display.transform_with_context = Some(|_, page| {
        let touch = page.swipe?;
        Some(NavTransform {
            translation_y: (touch.touch_y - touch.initial_touch_y) / page.scope.bounds.height(),
            ..Default::default()
        })
    });
    h.display.scrim_with_context = Some(|_, covered| Some(covered.swipe?.progress));
    h.frame(0., vec![button(10., true)]);
    let owner = h.display.current_id().unwrap();
    let point = pos2(318., 260.);
    h.frame(0.2, vec![Event::PointerMoved(point)]);
    let touch = h.display.transition_context(owner).unwrap().swipe.unwrap();
    let scrim = h.display.layers().last().unwrap().scrim;
    assert!(scrim > 0.);

    h.frame(0.4, vec![button_at(point, false)]);
    assert_eq!(h.nav.back_stack, [1]);
    let page = h.display.transition_context(owner).unwrap();
    assert_eq!(page.swipe, Some(touch));
    assert!(page.predictive.is_none());
    let top = h.display.layers().last().unwrap();
    assert_eq!((top.translation_y, top.scrim), (0.1, scrim));

    h.frame(0.9, vec![]);
    assert!(!h.display.contains(owner));
    let next = h.display.layers().last().unwrap();
    assert!(next.removing);
    assert_eq!(next.translation_y, 0.);
    assert!(
        h.display
            .transition_context(next.id)
            .unwrap()
            .swipe
            .is_none()
    );
}

#[test]
fn contextual_graphics_return_to_the_same_entry_after_touch_and_predictive_cancel() {
    use egui::TouchPhase::{Cancel, Move, Start};
    // Keep the original public descriptor and policy literals usable.
    static SLIDE: NavGraphicsTransition = NavGraphicsTransition {
        transform: |s| NavTransform {
            translation: (-s.relative_depth).clamp(0., 1.),
            ..Default::default()
        },
        scrim: None,
        motion: NavMotion::DEFAULT,
        opaque_depth: 1,
    };
    let mut h = Host::new();
    let slide = NavTransition::Custom(&SLIDE);
    h.display.transition = Some(NavTransitionSpec {
        push: slide,
        pop: slide,
        predictive_pop: slide,
        swipe_dismiss: Some(NavSwipeDirection::LeftToRight),
    });
    h.display.transform_with_context = Some(|style, page| {
        let drag = page.swipe?;
        assert!(page.predictive.is_none());
        let offset = (drag.touch_y - drag.initial_touch_y) / page.scope.bounds.height();
        Some(NavTransform {
            translation_y: (-page.scope.relative_depth).max(0.) * offset,
            ..(style.transform)(page.scope)
        })
    });
    h.display.scrim_with_context = Some(|_, covered| {
        let touch = covered.predictive?;
        assert!(covered.swipe.is_none());
        let d = covered.scope.relative_depth.clamp(0., 1.);
        Some(d * (1. - touch.progress * (1. - d)))
    });
    let touch = |phase, pos| Event::Touch {
        device_id: egui::TouchDeviceId(1),
        id: egui::TouchId(1),
        phase,
        pos,
        force: None,
    };
    let down = pos2(10., 200.);
    let moved = pos2(218., 260.);
    h.frame(0., vec![touch(Start, down), button_at(down, true)]);
    let id = h.display.current_id().unwrap();
    h.frame(0.1, vec![touch(Move, moved), Event::PointerMoved(moved)]);
    h.frame(
        0.2,
        vec![
            touch(Cancel, moved),
            button_at(moved, false),
            Event::PointerGone,
        ],
    );
    assert_eq!(h.display.driver().phase(), NavPhase::Cancel);
    assert_eq!(h.display.layers().last().unwrap().translation_y, 0.05);
    h.frame(0.25, vec![]);
    let offset = h.display.layers().last().unwrap().translation_y;
    assert!(offset > 0. && offset < 0.05);
    h.frame(1.2, vec![]);
    assert_eq!(h.display.layers().last().unwrap().translation_y, 0.);
    assert_eq!(h.display.current_id(), Some(id));

    let mut stream = h
        .display
        .begin_predictive_back_stream(&h.ctx, &h.nav)
        .unwrap();
    let sample = NavBackEvent {
        progress: 0.5,
        touch_y: 260.,
        ..Default::default()
    };
    assert!(stream.progress(&mut h.display, &h.ctx, sample));
    assert!(!stream.finish(&mut h.display, &h.ctx, &mut h.nav, false));
    assert_eq!(h.display.layers().last().unwrap().scrim, 0.1875);
    h.frame(1.25, vec![]);
    let scrim = h.display.layers().last().unwrap().scrim;
    assert!(scrim > 0.1875 && scrim < 0.5);
    h.frame(2.2, vec![]);
    let page = h.display.transition_context(id).unwrap();
    assert!(page.swipe.is_none() && page.predictive.is_none());
    assert_eq!(page.scope.phase, NavPhase::Idle);
    assert_eq!(h.display.current_id(), Some(id));
    assert_eq!(h.nav.back_stack, [1, 2]);
    assert!(!h.display.blocks_input());
}

#[test]
fn a_second_finger_that_lifts_in_the_same_packet_cancels_the_swipe() {
    use egui::TouchPhase::{End, Move, Start};
    for engaged in [false, true] {
        let mut h = Host::new();
        h.frame(0., vec![button(10., true), finger(1, Start, 10.)]);
        if engaged {
            h.frame(
                0.2,
                vec![finger(1, Move, 318.), Event::PointerMoved(pos2(318., 200.))],
            );
            assert_eq!(h.display.driver().phase(), NavPhase::Gesture);
        }
        h.frame(
            0.4,
            vec![
                finger(2, Start, 100.),
                finger(2, End, 100.),
                finger(1, Move, 318.),
                Event::PointerMoved(pos2(318., 200.)),
                finger(1, End, 318.),
                button(318., false),
                Event::PointerGone,
            ],
        );
        assert!(h.ctx.input(|i| i.multi_touch().is_none()));
        assert_eq!(h.nav.back_stack, [1, 2]);
        if engaged {
            assert_cancel_stays_paused(h);
        } else {
            assert_eq!(h.display.driver().phase(), NavPhase::Idle);
        }
    }
}

#[test]
fn changing_the_swipe_direction_cancels_the_old_pointer_sequence() {
    let mut h = Host::new();
    h.frame(0., vec![button(10., true)]);
    h.frame(0.2, vec![Event::PointerMoved(pos2(330., 200.))]);
    h.display.swipe_direction = NavSwipeDirection::RightToLeft;
    h.frame(0.3, vec![button(330., false)]);
    assert_cancel_stays_paused(h);
}

#[test]
fn predictive_callbacks_publish_lifecycle_changes_before_the_next_frame() {
    use NavEntryLifecycle::*;
    let mut h = Host::new();
    h.frame(0., vec![]);
    let top = h.display.current_id().unwrap();
    assert_eq!(h.display.lifecycle(top), Some(Resumed));
    assert!(h.display.begin_predictive_back(&h.ctx, &h.nav));
    assert_eq!(h.display.lifecycle(top), Some(Started));
    h.display.predict_back(&h.ctx, 0.8);
    let lower = h.display.layers().next().unwrap().id;
    assert_eq!(h.display.lifecycle(lower), Some(Started));
    assert!(h.display.end_predictive_back(&h.ctx, &mut h.nav, true, 0.));
    assert_eq!(h.display.lifecycle(top), Some(Created));
    assert_eq!(h.display.lifecycle(lower), Some(Resumed));
    h.frame(1., vec![]);
    assert_eq!(h.display.lifecycle(top), None);
}

#[test]
fn cancelled_platform_gesture_does_not_fling_the_top_offscreen() {
    let mut h = Host::new();
    h.frame(0., vec![]);
    assert!(h.display.begin_predictive_back(&h.ctx, &h.nav));
    h.display.predict_back(&h.ctx, 0.95);
    let released = h.display.driver().depth();
    assert!(
        !h.display
            .end_predictive_back(&h.ctx, &mut h.nav, false, 12.)
    );
    h.frame(0.016, vec![]);
    assert!(h.display.driver().depth() > released);
    assert_eq!(h.display.layers().count(), 2);
    assert_cancel_stays_paused(h);
}

#[test]
fn stale_platform_callbacks_cannot_move_cancel_or_commit_the_new_stream() {
    let mut h = Host::new();
    h.frame(0., vec![]);
    let first = h
        .display
        .begin_predictive_back_session(&h.ctx, &h.nav)
        .unwrap();
    assert!(!first.finish(&mut h.display, &h.ctx, &mut h.nav, false, 0.));
    let second = h
        .display
        .begin_predictive_back_session(&h.ctx, &h.nav)
        .unwrap();
    let gesture = CrossActivityGesture {
        progress: 0.25,
        edge: CrossActivityEdge::Right,
        touch_delta_y: 24.,
    };
    assert!(second.progress(&mut h.display, &h.ctx, gesture));
    assert!(!first.progress(&mut h.display, &h.ctx, CrossActivityGesture::default()));
    assert!(!first.finish(&mut h.display, &h.ctx, &mut h.nav, false, 0.));
    assert!(!first.finish(&mut h.display, &h.ctx, &mut h.nav, true, 2.));
    assert_eq!(h.nav.current(), Some(&2));
    assert_eq!(h.display.driver().phase(), NavPhase::Gesture);
    assert_eq!(h.display.driver().progress(), 0.25);
    assert!(second.finish(&mut h.display, &h.ctx, &mut h.nav, true, 0.));
    assert!(!second.finish(&mut h.display, &h.ctx, &mut h.nav, true, 0.));
    let released = h.display.cross_activity_sample(&h.ctx, h.ctx.screen_rect());
    assert_eq!(released.phase, NavPhase::Commit);
    assert_eq!(released.gesture, Some(gesture));
}

#[test]
fn platform_stream_uses_the_event_clock_and_coalesces_equal_timestamps() {
    let mut h = Host::new();
    h.ctx.set_pixels_per_point(2.);
    h.frame(0., vec![]);
    let mut stream = h
        .display
        .begin_predictive_back_stream(&h.ctx, &h.nav)
        .unwrap();
    for (progress, frame_time_millis, touch_y) in [
        (0.10, 100, 20.),
        (0.20, 120, 25.),
        (0.25, 120, 30.),
        (0.90, 0, 35.),
        (0.27, 130, 50.),
    ] {
        assert!(stream.progress(
            &mut h.display,
            &h.ctx,
            NavBackEvent {
                progress,
                swipe_edge: CrossActivityEdge::Right,
                touch_y,
                frame_time_millis,
            }
        ));
    }
    assert!(stream.finish(&mut h.display, &h.ctx, &mut h.nav, true));
    assert_eq!(h.nav.back_stack, [1]);
    let sample = h.display.cross_activity_sample(&h.ctx, h.ctx.screen_rect());
    let gesture = sample.gesture.unwrap();
    assert_eq!(gesture.edge, CrossActivityEdge::Right);
    assert_eq!(gesture.touch_delta_y, 30. / h.ctx.pixels_per_point());
    assert_eq!(gesture.progress, 0.27);
    assert!((sample.release_velocity - 2.).abs() < 1e-5);
    assert!((h.display.driver().velocity() + 2.).abs() < 1e-5);
}

#[test]
fn platform_reversal_or_cancel_returns_without_forward_momentum() {
    for (completed, last) in [(true, 0.70), (false, 0.90)] {
        let mut h = Host::new();
        h.frame(0., vec![]);
        let mut stream = h
            .display
            .begin_predictive_back_stream(&h.ctx, &h.nav)
            .unwrap();
        for (frame_time_millis, progress) in [(12, 0.80), (16, last)] {
            assert!(stream.progress(
                &mut h.display,
                &h.ctx,
                NavBackEvent {
                    progress,
                    frame_time_millis,
                    ..Default::default()
                }
            ));
        }
        assert!(!stream.finish(&mut h.display, &h.ctx, &mut h.nav, completed));
        assert_eq!(h.display.driver().velocity(), 0.);
        assert_cancel_stays_paused(h);
    }
}

#[test]
fn misreported_platform_progress_is_clamped_before_adding_an_interrupted_pop_anchor() {
    let mut h = Host::new();
    h.nav.push(3);
    h.frame(0., vec![]);
    h.nav.pop();
    h.frame(0.1, vec![]);
    h.frame(0.2, vec![]);
    let previous = h.display.driver().depth();
    assert!((1.0..2.0).contains(&previous));
    assert!(h.display.begin_predictive_back(&h.ctx, &h.nav));
    h.display.predict_back(&h.ctx, 1.5);
    let sample = h.display.cross_activity_sample(&h.ctx, h.ctx.screen_rect());
    assert_eq!(sample.gesture.unwrap().progress, driver::MAX_PROGRESS);
    assert!((h.display.driver().depth() - (previous - driver::MAX_PROGRESS)).abs() < 1e-6);
}

#[test]
fn predictive_stream_interrupting_a_push_keeps_raw_progress_separate_from_the_anchor() {
    let mut h = Host::new();
    h.nav.pop();
    h.frame(0., vec![]);
    h.nav.push(2);
    h.frame(0.1, vec![]);
    h.frame(0.2, vec![]);
    let before = h.display.driver().depth();
    assert!(h.display.begin_predictive_back(&h.ctx, &h.nav));
    h.display.predict_back(&h.ctx, 0.125);
    assert!((h.display.driver().depth() - (before - 0.125)).abs() < 1e-6);
    assert!(h.display.end_predictive_back(&h.ctx, &mut h.nav, true, 0.));
    let sample = h.display.cross_activity_sample(&h.ctx, h.ctx.screen_rect());
    assert_eq!(sample.gesture.unwrap().progress, 0.125);
}

#[test]
fn a_same_depth_replacement_does_not_inherit_a_cancelled_or_committed_gesture() {
    for commit in [false, true] {
        let mut h = Host::new();
        h.nav.push(3);
        h.frame(0., vec![]);
        assert!(h.display.begin_predictive_back(&h.ctx, &h.nav));
        h.display.predict_back(&h.ctx, 0.8);
        assert_eq!(
            h.display
                .end_predictive_back(&h.ctx, &mut h.nav, commit, 0.),
            commit
        );
        let replaced = h.display.current_id().unwrap();
        h.nav.replace(4);
        h.frame(0.02, vec![]);
        assert_eq!(h.display.driver().phase(), NavPhase::Programmatic);
        assert!(!h.display.contains(replaced));
        assert!(
            h.display
                .cross_activity_sample(&h.ctx, h.ctx.screen_rect())
                .gesture
                .is_none()
        );
        h.frame(1., vec![]);
        assert_eq!(h.display.driver().phase(), NavPhase::Idle);
        assert_eq!(h.display.driver().depth(), if commit { 1. } else { 2. });
        assert!(h.display.layers().last().unwrap().resumed);
    }
}

#[test]
fn an_exposed_strip_under_an_incoming_page_blocks_unrelated_sibling_clicks() {
    let mut h = Host::new();
    h.nav.pop();
    let mut sibling_clicks = 0;
    for (time, push, events) in [
        (0., false, vec![]),
        (0.1, true, vec![]),
        (0.15, false, vec![]),
        (0.16, false, vec![button(30., true), button(30., false)]),
    ] {
        if push {
            h.nav.push(2);
        }
        let _ = h.ctx.run(
            RawInput {
                time: Some(time),
                events,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 600.))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        if ui
                            .interact(ui.max_rect(), ui.id().with("sibling"), egui::Sense::click())
                            .clicked()
                        {
                            sibling_clicks += 1;
                        }
                        h.display
                            .show(ui, &mut h.nav, egui::Color32::WHITE, |_, _, _| {});
                    });
            },
        );
    }
    assert_eq!(sibling_clicks, 0);
}

fn assert_cancel_stays_paused(mut h: Host) {
    assert_eq!(h.display.driver().phase(), NavPhase::Cancel);
    assert!(h.display.driver().depth() < 0.5);
    let start = h.ctx.input(|input| input.time);
    for frame in 0..=60 {
        if h.display.driver().phase() == NavPhase::Idle {
            break;
        }
        assert!(h.display.blocks_input());
        assert!(h.display.layers().all(|l| !l.resumed && !l.interactive));
        h.frame(start + (frame + 1) as f64 / 60.0, vec![]);
    }
    assert_eq!(h.display.driver().phase(), NavPhase::Idle);
    assert_eq!(h.nav.back_stack, [1, 2]);
    let top = h.display.layers().next().unwrap();
    assert_eq!(*top.key, 2);
    assert!(top.resumed && top.interactive);
}

#[test]
fn reversing_a_swipe_beyond_halfway_never_resumes_the_covered_entry() {
    let mut h = Host::new();
    h.frame(0.0, vec![button(10.0, true)]);
    h.frame(0.20, vec![Event::PointerMoved(pos2(318.0, 200.0))]);
    assert_eq!(h.display.driver().progress(), 0.75);
    assert!(h.display.layers().all(|l| !l.resumed));
    h.frame(0.22, vec![Event::PointerMoved(pos2(278.0, 200.0))]);
    h.frame(0.23, vec![button(278.0, false)]);
    assert_cancel_stays_paused(h);
}

#[test]
fn quick_reversal_inside_the_velocity_window_cancels_in_either_direction() {
    for direction in [
        NavSwipeDirection::LeftToRight,
        NavSwipeDirection::RightToLeft,
    ] {
        let mut h = Host::new();
        h.display.swipe_direction = direction;
        let x = |p| {
            if direction == NavSwipeDirection::LeftToRight {
                p
            } else {
                400. - p
            }
        };
        h.frame(0., vec![button(x(10.), true)]);
        for (i, p) in [110., 220., 310., 268.].into_iter().enumerate() {
            h.frame(
                (i + 1) as f64 * 0.016,
                vec![Event::PointerMoved(pos2(x(p), 200.))],
            );
        }
        // The down and all moves are still in the same 100 ms window.
        // Total displacement is strongly forward, but release is backward.
        assert_eq!(h.display.driver().progress(), 0.625);
        h.frame(0.080, vec![button(x(268.), false)]);
        assert_cancel_stays_paused(h);
    }
}

#[test]
fn restoring_a_nested_display_after_a_missed_lift_keeps_its_stack_and_state() {
    let mut h = Host::new();
    h.frame(0., vec![button(10., true)]);
    let top = h.display.current_id();
    h.frame(0.05, vec![Event::PointerMoved(pos2(318., 200.))]);
    assert!(h.display.blocks_input());
    // The enclosing page is the only one being rendered on release.
    let _ = h.ctx.run(
        RawInput {
            time: Some(0.08),
            events: vec![button(318., false)],
            ..Default::default()
        },
        |_| {},
    );
    h.frame(1., vec![Event::PointerMoved(pos2(360., 200.))]);
    assert_eq!(h.nav.back_stack, [1, 2]);
    assert_eq!(h.display.current_id(), top);
    assert_eq!(h.display.driver().phase(), NavPhase::Idle);
    assert_eq!(h.display.driver().depth(), 1.);
    assert!(!h.display.blocks_input());
    h.frame(1.1, vec![key_down(Key::Escape)]);
    assert_eq!(h.nav.back_stack, [1]);
}

#[test]
fn denied_predictive_back_keeps_the_pointer_release_path() {
    for (x, phase) in [(118., NavPhase::Cancel), (318., NavPhase::Commit)] {
        let mut h = Host::new();
        h.frame(0., vec![button(10., true)]);
        h.frame(0.2, vec![Event::PointerMoved(pos2(x, 200.))]);
        let progress = h.display.driver().progress();
        assert_eq!(h.display.driver().phase(), NavPhase::Gesture);
        assert!(!h.display.begin_predictive_back(&h.ctx, &h.nav));

        // Late callbacks from the rejected stream cannot move or release
        // the active pointer gesture.
        h.display.predict_back(&h.ctx, 0.95);
        assert_eq!(h.display.driver().progress(), progress);
        assert!(!h.display.end_predictive_back(&h.ctx, &mut h.nav, true, 2.));
        assert_eq!(h.display.driver().phase(), NavPhase::Gesture);
        h.frame(0.4, vec![button(x, false)]);
        assert_eq!(h.display.driver().phase(), phase);
        h.frame(1.4, vec![]);
        assert_eq!(h.display.driver().phase(), NavPhase::Idle);
        assert!(!h.display.blocks_input());
        assert_eq!(
            h.nav.current().copied(),
            Some(if phase == NavPhase::Commit { 1 } else { 2 })
        );
    }
}

#[test]
fn predictive_back_can_take_over_before_pointer_engagement() {
    let mut h = Host::new();
    h.frame(0., vec![button(10., true)]);
    assert!(h.display.begin_predictive_back(&h.ctx, &h.nav));
    h.display.predict_back(&h.ctx, 0.25);
    h.frame(
        0.2,
        vec![Event::PointerMoved(pos2(330., 200.)), button(330., false)],
    );
    assert_eq!(h.display.driver().phase(), NavPhase::Gesture);
    assert_eq!(h.display.driver().progress(), 0.25);
    assert!(h.display.end_predictive_back(&h.ctx, &mut h.nav, true, 0.));
    assert_eq!(h.nav.back_stack, [1]);
}

#[test]
fn cancelled_predictive_back_stays_paused_through_the_return_spring() {
    let mut h = Host::new();
    h.frame(0.0, vec![]);
    assert!(h.display.begin_predictive_back(&h.ctx, &h.nav));
    for progress in [0.25, 0.75, 0.45, 0.80] {
        h.display.predict_back(&h.ctx, progress);
        assert!(h.display.layers().all(|l| !l.resumed));
    }
    assert!(
        !h.display
            .end_predictive_back(&h.ctx, &mut h.nav, false, 0.0)
    );
    assert_cancel_stays_paused(h);
}

#[test]
fn commit_hands_input_to_the_top_and_resumes_it_at_the_midpoint() {
    let mut h = Host::new();
    h.frame(0.0, vec![]);
    assert!(h.display.begin_predictive_back(&h.ctx, &h.nav));
    h.display.predict_back(&h.ctx, 0.5);
    assert!(h.display.end_predictive_back(&h.ctx, &mut h.nav, true, 0.0));
    assert!(!h.display.blocks_input());
    assert!(h.display.layers().next().unwrap().interactive);
    assert!(h.display.layers().all(|l| !l.resumed));
    h.frame(0.048, vec![]);
    assert_eq!(h.display.driver().phase(), NavPhase::Commit);
    let layers: Vec<_> = h.display.layers().collect();
    assert_eq!(layers.len(), 2);
    assert!(layers[0].resumed && layers[0].interactive);
    assert!(layers[1].removing && !layers[1].resumed && !layers[1].interactive);
}

#[test]
fn blank_leaving_layer_passes_clicks_to_the_new_top() {
    let mut h = Host::new();
    let mut frame = |time: f64, events, pop: bool| {
        if pop {
            assert!(h.nav.pop());
        }
        let mut hits = [false; 2];
        let _ = h.ctx.run(
            RawInput {
                time: Some(time),
                events,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 600.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        hits[0] |= ui
                            .interact(ui.max_rect(), ui.id().with("outside"), egui::Sense::click())
                            .clicked();
                        h.display
                            .show(ui, &mut h.nav, egui::Color32::WHITE, |ui, key, _| {
                                if *key == 1 {
                                    hits[1] |= ui
                                        .interact(
                                            ui.max_rect(),
                                            ui.id().with("root"),
                                            egui::Sense::click(),
                                        )
                                        .clicked();
                                }
                            });
                    });
            },
        );
        hits
    };
    frame(0.0, vec![], false);
    let click = || vec![button(200.0, true), button(200.0, false)];
    assert_eq!(frame(0.1, click(), false), [false, false]);
    frame(0.9, vec![], true);
    frame(0.98, vec![], false);
    assert_eq!(frame(0.99, click(), false), [false, true]);
}

#[test]
fn swipe_cancel_reveals_live_root_then_returns_to_the_same_entry() {
    let mut h = Host::new();
    h.frame(0.0, vec![button(10.0, true)]);
    let id = h.display.current_id();
    h.frame(0.2, vec![Event::PointerMoved(pos2(118.0, 200.0))]);
    {
        let layers: Vec<_> = h.display.layers().collect();
        assert_eq!(layers.len(), 2);
        assert_eq!(layers[0].translation, -0.1875);
        assert_eq!(layers[1].translation, 0.25);
        assert_eq!(layers[1].scrim, 0.375);
        assert!(layers.iter().all(|layer| !layer.interactive));
    }
    h.frame(0.4, vec![button(118.0, false)]);
    assert_eq!(h.display.driver().phase(), NavPhase::Cancel);
    assert_eq!(h.display.driver().depth(), 0.75);
    h.frame(1.4, vec![]);
    assert_eq!(h.nav.back_stack, [1, 2]);
    assert_eq!(h.display.current_id(), id);
    assert!(h.display.layers().next().unwrap().interactive);
}

#[test]
fn a_short_fast_swipe_held_past_the_stop_gap_does_not_pop() {
    let mut h = Host::new();
    h.frame(0., vec![button(10., true)]);
    h.frame(0.02, vec![Event::PointerMoved(pos2(118., 200.))]);
    h.frame(0.08, vec![button(118., false)]);
    assert_eq!(h.display.driver().phase(), NavPhase::Cancel);
    assert_eq!(h.display.driver().velocity(), 0.);
    assert_eq!(h.display.driver().depth(), 0.75);
    assert!(h.display.blocks_input());
    h.frame(0.8, vec![]);
    assert_eq!(h.display.driver().phase(), NavPhase::Idle);
    assert_eq!(h.nav.back_stack, [1, 2]);
}

#[test]
fn short_fling_commits_but_keeps_the_outgoing_entry_until_settled() {
    let mut h = Host::new();
    h.frame(0.0, vec![button(10.0, true)]);
    let id = h.display.current_id().unwrap();
    h.frame(0.04, vec![Event::PointerMoved(pos2(58.0, 200.0))]);
    h.frame(0.06, vec![button(58.0, false)]);
    assert_eq!(h.nav.back_stack, [1]);
    assert_eq!(h.display.driver().phase(), NavPhase::Commit);
    assert!((h.display.driver().velocity() + 2.0).abs() < 1e-4);
    assert!(h.display.layers().last().unwrap().removing);
    assert!(h.display.contains(id));
    h.frame(1.0, vec![]);
    assert!(!h.display.contains(id));
    assert_eq!(h.display.layers().count(), 1);
}

#[test]
fn vertical_drag_locks_out_navigation_and_pointer_loss_cancels() {
    let mut h = Host::new();
    h.frame(0.0, vec![button(10.0, true)]);
    h.frame(0.1, vec![Event::PointerMoved(pos2(12.0, 220.0))]);
    h.frame(
        0.2,
        vec![
            Event::PointerMoved(pos2(350.0, 200.0)),
            button(350.0, false),
        ],
    );
    assert_eq!(h.display.driver().phase(), NavPhase::Idle);
    h.frame(0.3, vec![button(10.0, true)]);
    h.frame(0.4, vec![Event::PointerMoved(pos2(350.0, 200.0))]);
    h.frame(0.5, vec![Event::PointerGone]);
    assert_eq!(h.display.driver().phase(), NavPhase::Cancel);
    assert_eq!(h.nav.current(), Some(&2));
}

#[test]
fn shorter_replacement_keeps_unsuperseded_pages_until_each_exits() {
    let mut h = Host::new();
    h.frame(0., vec![]);
    let old_second = h.display.current_id().unwrap();
    h.nav.back_stack.extend([3, 4]);
    h.frame(0.1, vec![]);
    h.frame(0.7, vec![]);
    let fourth = h.display.current_id().unwrap();

    h.nav.back_stack = vec![1, 9];
    h.frame(0.8, vec![]);
    let replacement = h.display.current_id().unwrap();
    assert!(!h.display.contains(old_second));
    assert_ne!(replacement, old_second);
    let top = h.display.layers().last().unwrap();
    assert_eq!(top.id, fourth);
    assert!(top.removing && !top.interactive);

    h.frame(0.85, vec![]);
    let third = h.display.layers().next().unwrap();
    assert_eq!(*third.key, 3);
    assert!(third.removing && !third.interactive);
    let third = third.id;
    assert!(h.display.contains(fourth));
    assert!(h.display.blocks_input());

    h.frame(1., vec![]);
    assert!(!h.display.contains(fourth));
    let layers = h.display.layers().collect::<Vec<_>>();
    assert_eq!(layers.len(), 2);
    assert_eq!(layers[0].id, replacement);
    assert!(layers[0].interactive && !layers[0].removing);
    assert_eq!(layers[1].id, third);
    assert!(layers[1].removing && !layers[1].interactive);

    h.frame(1.5, vec![]);
    assert!(!h.display.contains(third));
    assert_eq!(h.display.current_id(), Some(replacement));
    assert_eq!(h.display.layers().count(), 1);
}

#[test]
fn repeated_routes_have_distinct_ids_and_multi_pop_sweeps_the_stack() {
    let mut h = Host::new();
    h.nav.pop();
    h.frame(0.0, vec![]);
    let root = h.display.current_id().unwrap();
    h.nav.back_stack.extend([2, 2, 2]);
    h.frame(0.1, vec![]);
    h.frame(0.2, vec![]);
    let ids = h.display.layers().map(|layer| layer.id).collect::<Vec<_>>();
    assert_eq!(ids.len(), 2);
    assert_ne!(ids[0], ids[1]);
    h.frame(0.7, vec![]);
    h.nav.pop_until(|key| *key == 1);
    h.frame(0.8, vec![]);
    h.frame(0.9, vec![]);
    assert!(
        h.display
            .layers()
            .all(|layer| layer.removing && !layer.interactive)
    );
    h.frame(1.4, vec![]);
    assert_eq!(h.display.current_id(), Some(root));
    assert!(ids.iter().all(|&id| !h.display.contains(id)));
}

#[test]
fn predictive_completion_honors_reverse_fling_and_reduced_motion() {
    let mut h = Host::new();
    h.ctx.style_mut(|style| style.animation_time = 0.0);
    h.frame(0.0, vec![]);
    assert!(h.display.begin_predictive_back(&h.ctx, &h.nav));
    h.display.predict_back(&h.ctx, 0.8);
    assert!(
        !h.display
            .end_predictive_back(&h.ctx, &mut h.nav, true, -1.0)
    );
    h.frame(0.1, vec![]);
    assert_eq!(h.display.driver().depth(), 1.0);
    assert!(h.display.begin_predictive_back(&h.ctx, &h.nav));
    h.display.predict_back(&h.ctx, 0.1);
    assert!(h.display.end_predictive_back(&h.ctx, &mut h.nav, true, 0.0));
    h.frame(0.2, vec![]);
    assert_eq!(h.display.driver().depth(), 0.0);
    assert_eq!(h.nav.back_stack, [1]);
}

#[test]
fn back_aliases_and_a_native_press_each_reach_the_host_once() {
    let mut h = Host::new();
    let mut presses = 0;
    h.display.set_on_back(move |nav| {
        presses += 1;
        if presses == 2 {
            nav.pop();
        }
    });
    h.frame(
        0.,
        vec![
            key_down(Key::Escape),
            key_down(Key::BrowserBack),
            Event::PointerButton {
                pos: Pos2::ZERO,
                button: PointerButton::Extra1,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
        ],
    );
    assert_eq!(h.nav.back_stack, [1, 2]);
    assert!(
        !h.ctx
            .input(|i| i.key_pressed(Key::Escape) || i.key_pressed(Key::BrowserBack))
    );
    let source = Context::default();
    let _ = source.run(Default::default(), |_| {});
    let mut bridge = WindowNavigationEventScope::new(&h.ctx)
        .bridge_from(&source)
        .unwrap();
    assert!(bridge.back(&mut h.display, &mut h.nav));
    assert_eq!(h.nav.back_stack, [1]);
    assert!(!bridge.back(&mut h.display, &mut h.nav));
}

#[test]
fn a_native_back_kept_by_the_host_is_consumed_and_clearing_the_handler_restores_pop() {
    let mut h = Host::new();
    h.frame(0., vec![]);
    let source = Context::default();
    let _ = source.run(Default::default(), |_| {});
    let mut bridge = WindowNavigationEventScope::new(&h.ctx)
        .bridge_from(&source)
        .unwrap();
    h.display.set_on_back(|_| {});
    assert!(bridge.back(&mut h.display, &mut h.nav));
    assert_eq!(h.nav.back_stack, [1, 2]);
    h.display.clear_on_back();
    assert!(bridge.back(&mut h.display, &mut h.nav));
    assert_eq!(h.nav.back_stack, [1]);
}

#[test]
fn only_a_live_predictive_completion_can_request_confirmation() {
    for (completed, velocity, expected) in [(false, 8., 0), (true, -1., 0), (true, 8., 1)] {
        let mut h = Host::new();
        h.frame(0., vec![]);
        let top = h.display.current_id();
        h.display.set_on_back(|_| panic!("stale handler"));
        let session = h
            .display
            .begin_predictive_back_session(&h.ctx, &h.nav)
            .unwrap();
        h.display.predict_back(&h.ctx, 0.8);
        let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = calls.clone();
        h.display.set_on_back(move |_| {
            count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        });
        let released = h.display.driver().depth();
        assert!(!session.finish(&mut h.display, &h.ctx, &mut h.nav, completed, velocity));
        assert!(!session.finish(&mut h.display, &h.ctx, &mut h.nav, true, 0.));
        assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), expected);
        assert_eq!(h.display.current_id(), top);
        h.frame(0.016, vec![]);
        assert!(h.display.driver().depth() > released);
        assert_cancel_stays_paused(h);
    }
}

#[test]
fn predictive_back_follows_the_actual_number_of_popped_entries() {
    for destination in [1, 2] {
        let mut h = Host::new();
        h.nav.push(3);
        h.frame(0., vec![]);
        let leaving = h.display.current_id().unwrap();
        h.display
            .set_on_back(move |nav| nav.pop_until(|key| *key == destination));
        assert!(h.display.begin_predictive_back(&h.ctx, &h.nav));
        h.display.predict_back(&h.ctx, 0.25);
        assert!(h.display.end_predictive_back(&h.ctx, &mut h.nav, true, 1.));
        let target = h.display.current_id().unwrap();
        assert_ne!(target, leaving);
        assert_eq!(h.nav.current(), Some(&destination));
        if destination == 2 {
            assert_eq!(h.display.driver().phase(), NavPhase::Commit);
            assert_eq!(h.display.driver().velocity(), -1.);
        }
        h.frame(1., vec![]);
        assert_eq!(h.display.driver().depth(), (destination - 1) as f32);
        assert_eq!(h.display.current_id(), Some(target));
        assert!(!h.display.contains(leaving));
        assert!(!h.display.blocks_input());
    }
}

#[test]
fn swipe_handler_can_open_confirmation_in_the_same_context() {
    let mut h = Host::new();
    let ctx = h.ctx.clone();
    let id = egui::Id::new("confirm");
    h.display.set_on_back(move |nav| {
        ctx.data_mut(|data| data.insert_temp(id, nav.current().copied().unwrap()));
    });
    h.frame(0., vec![button(10., true)]);
    h.frame(0.2, vec![Event::PointerMoved(pos2(318., 200.))]);
    assert_eq!(h.ctx.data(|data| data.get_temp::<u32>(id)), None);
    h.frame(0.4, vec![button(318., false)]);
    assert_eq!(h.ctx.data(|data| data.get_temp::<u32>(id)), Some(2));
    assert_cancel_stays_paused(h);
}

#[test]
fn a_focus_round_trip_cancels_before_the_hosts_synthetic_release() {
    let mut h = Host::new();
    h.display.swipe_direction = NavSwipeDirection::RightToLeft;
    h.frame(0., vec![button(380., true)]);
    h.frame(0.02, vec![Event::PointerMoved(pos2(260., 200.))]);
    assert_eq!(h.display.driver().phase(), NavPhase::Gesture);
    // On focus loss the desktop host releases pressed buttons outside
    // the client area. For a leftward swipe that position implies a pop.
    let outside = pos2(-100., -100.);
    h.frame(
        0.04,
        vec![
            Event::WindowFocused(false),
            Event::PointerMoved(outside),
            button_at(outside, false),
            Event::PointerGone,
            Event::WindowFocused(true),
        ],
    );
    assert_eq!(h.nav.back_stack, [1, 2]);
    assert_eq!(h.display.driver().phase(), NavPhase::Cancel);
}
