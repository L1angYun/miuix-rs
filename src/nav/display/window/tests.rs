// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from WindowNavigationEventBridgeTest.kt (Apache-2.0).

use super::*;
use crate::nav::{CrossActivityEdge, NavPhase};
use egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput};

fn frame(ctx: &Context, time: f64, focused: bool) {
    let _ = ctx.run(
        RawInput {
            time: Some(time),
            focused,
            ..Default::default()
        },
        |_| {},
    );
}

fn stack() -> (NavDisplay<u8>, NavController<u8>) {
    let mut nav = NavController::new(0);
    nav.push(1);
    (NavDisplay::new("stack"), nav)
}

fn event(progress: f32, touch_y: f32, frame_time_millis: u64) -> NavBackEvent {
    NavBackEvent {
        progress,
        touch_y,
        frame_time_millis,
        swipe_edge: CrossActivityEdge::Right,
    }
}

fn aliases() -> Vec<Event> {
    let mut events = vec![Event::PointerButton {
        pos: Pos2::ZERO,
        button: PointerButton::Extra1,
        pressed: true,
        modifiers: Modifiers::NONE,
    }];
    for key in [Key::Escape, Key::BrowserBack] {
        events.extend([true, false].map(|pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        }));
    }
    events
}

#[test]
fn absolute_component_updates_keep_the_first_touch_through_cancellation() {
    use crate::nav::{NavBackGesture, NavSwipeDirection};
    let ctx = Context::default();
    frame(&ctx, 0., true);
    let window = WindowNavigationEventScope::new(&ctx);
    let mut updates = Vec::new();
    let mut editor = window.predictive_back_handler_with_gesture(|update| updates.push(update));
    let start = event(0., 65., 10);
    assert!(editor.begin_sample(start.with_touch_x(f32::NAN)).is_none());
    let first = editor.begin_sample(start.with_touch_x(510.)).unwrap();
    let moved = event(1.1, 80., 20);
    assert!(editor.progress_sample(first, moved.with_touch_x(440.)));
    assert!(!editor.progress_sample(first, moved.with_touch_x(f32::INFINITY)));
    editor.set_enabled(false);
    assert!(!editor.finish(first, true));
    editor.set_enabled(true);
    let second = editor.begin(NavBackEvent::default()).unwrap();
    assert!(!editor.progress_sample(first, moved.with_touch_x(10.)));
    assert!(editor.finish(second, true));
    assert!(editor.back());
    drop(editor);

    assert_eq!(updates.len(), 6);
    assert_eq!(updates[0].action, NavBackAction::Progress(start));
    assert_eq!(
        updates[1].action,
        NavBackAction::Progress(event(0.999, 80., 20))
    );
    let gesture = updates[1].gesture.unwrap();
    assert_eq!(
        gesture,
        NavBackGesture {
            progress: 0.999,
            swipe_edge: CrossActivityEdge::Right,
            initial_touch_x: Some(510.),
            initial_touch_y: 65.,
            touch_x: Some(440.),
            touch_y: 80.,
        }
    );
    assert_eq!(gesture.direction(), Some(NavSwipeDirection::RightToLeft));
    assert_eq!(
        updates[2],
        NavBackUpdate {
            action: NavBackAction::Cancel,
            gesture: Some(gesture)
        }
    );
    assert_eq!(updates[3].gesture.unwrap().direction(), None);
    assert_eq!(updates[4].action, NavBackAction::Commit);
    assert_eq!(updates[4].gesture, updates[3].gesture);
    assert_eq!(
        updates[5],
        NavBackUpdate {
            action: NavBackAction::Commit,
            gesture: None
        }
    );
}

#[test]
fn local_stream_preserves_missing_x_and_freezes_the_reversed_gesture() {
    use crate::nav::NavSwipeDirection;
    let ctx = Context::default();
    frame(&ctx, 0., true);
    let (mut display, mut nav) = stack();
    display.swipe_direction = NavSwipeDirection::BottomToTop;
    let mut stream = display.begin_predictive_back_stream(&ctx, &nav).unwrap();
    let id = display.current_id().unwrap();
    let left = |progress, y, t| NavBackEvent {
        swipe_edge: CrossActivityEdge::Left,
        ..event(progress, y, t)
    };
    assert!(!stream.progress_sample(&mut display, &ctx, left(0., 8., 5).with_touch_x(f32::NAN)));
    assert!(stream.progress(&mut display, &ctx, left(0.6, 40., 10)));
    assert!(stream.progress_sample(&mut display, &ctx, left(0.4, 48., 20).with_touch_x(90.)));
    let gesture = display.predictive_gesture().unwrap();
    assert_eq!(gesture.direction(), Some(NavSwipeDirection::LeftToRight));
    assert_eq!(gesture.initial_touch_x, None);
    assert_eq!(gesture.initial_touch_y, 40.);
    assert_eq!(gesture.touch_x, Some(90.));
    assert_eq!(gesture.touch_y, 48.);
    assert!(!stream.finish(&mut display, &ctx, &mut nav, true));
    let page = display.transition_context(id).unwrap();
    assert_eq!(page.scope.phase, NavPhase::Cancel);
    assert_eq!(page.predictive, Some(gesture));
    assert!(page.swipe.is_none());
    assert_eq!(nav.current(), Some(&1));
    frame(&ctx, 1., true);
    display.update(&ctx, &mut nav, ctx.screen_rect(), true);
    assert!(display.predictive_gesture().is_none());
    assert!(display.transition_context(id).unwrap().predictive.is_none());
}

#[test]
fn custom_multi_pop_freezes_the_sample_until_the_original_exit_only() {
    use crate::nav::{
        NavGraphicsTransition, NavMotion, NavSettleSpec, NavTransform, NavTransition,
    };
    use std::time::Duration;

    static LINEAR: NavGraphicsTransition = NavGraphicsTransition {
        motion: NavMotion {
            programmatic: NavSettleSpec::linear(Duration::from_secs(1)),
            ..NavMotion::DEFAULT
        },
        ..NavGraphicsTransition::new(|_| NavTransform::default())
    };
    let ctx = Context::default();
    frame(&ctx, 0., true);
    let (mut display, mut nav) = stack();
    nav.push(2);
    display.transition = Some(NavTransition::Custom(&LINEAR).into());
    display.set_on_back(|nav| nav.pop_until(|key| *key == 0));
    let mut stream = display.begin_predictive_back_stream(&ctx, &nav).unwrap();
    let owner = display.current_id().unwrap();
    assert!(stream.progress_sample(&mut display, &ctx, event(0.5, 50., 10).with_touch_x(90.)));
    let sample = display.predictive_gesture().unwrap();
    assert!(stream.finish(&mut display, &ctx, &mut nav, true));
    assert_eq!(nav.back_stack, [0]);
    assert_eq!(
        display.transition_context(owner).unwrap().predictive,
        Some(sample)
    );

    frame(&ctx, 0.5, true);
    display.update(&ctx, &mut nav, ctx.screen_rect(), true);
    assert!(!display.contains(owner));
    assert!(display.layers().any(|layer| layer.removing));
    assert_eq!(display.predictive_gesture(), None);
}

#[test]
fn replacing_the_top_in_a_back_handler_drops_the_sample() {
    let ctx = Context::default();
    frame(&ctx, 0., true);
    let (mut display, mut nav) = stack();
    display.set_on_back(|nav| nav.replace(2));
    let mut stream = display.begin_predictive_back_stream(&ctx, &nav).unwrap();
    let old = display.current_id().unwrap();
    assert!(stream.progress(&mut display, &ctx, event(0.5, 50., 10)));
    assert!(!stream.finish(&mut display, &ctx, &mut nav, true));
    assert_eq!(nav.back_stack, [0, 2]);
    assert!(!display.contains(old));
    assert_eq!(display.predictive_gesture(), None);
}

#[test]
fn bridged_positions_use_source_pixels_and_survive_the_exiting_route() {
    let source = Context::default();
    source.set_pixels_per_point(2.);
    frame(&source, 30., true);
    let target = Context::default();
    frame(&target, 0., false);
    let mut bridge = WindowNavigationEventScope::new(&target)
        .bridge_from(&source)
        .unwrap();
    let (mut display, mut nav) = stack();
    let start = event(0., 100., 10);
    assert!(
        bridge
            .begin_sample(&mut display, &nav, start.with_touch_x(f32::NAN))
            .is_none()
    );
    assert_eq!(display.driver().phase(), NavPhase::Idle);
    let session = bridge
        .begin_sample(&mut display, &nav, start.with_touch_x(800.))
        .unwrap();
    let id = display.current_id().unwrap();
    assert!(bridge.progress_sample(
        session,
        &mut display,
        event(0.4, 130., 40).with_touch_x(720.)
    ));
    assert!(bridge.progress_sample(
        session,
        &mut display,
        event(0.4, 130., 60).with_touch_x(690.)
    ));
    assert!(bridge.finish(session, &mut display, &mut nav, true));
    let page = display.transition_context(id).unwrap();
    assert!(page.scope.removing);
    assert_eq!(page.scope.phase, NavPhase::Commit);
    assert_eq!(
        page.scope.gesture.unwrap().touch_delta_y,
        30. / source.pixels_per_point()
    );
    let absolute = page.predictive.unwrap();
    assert_eq!(
        (absolute.initial_touch_x, absolute.initial_touch_y),
        (Some(800.), 100.)
    );
    assert_eq!((absolute.touch_x, absolute.touch_y), (Some(690.), 130.));
    assert!(!bridge.progress_sample(session, &mut display, start.with_touch_x(0.)));
    assert_eq!(display.predictive_gesture(), Some(absolute));
    frame(&target, 1., true);
    display.update(&target, &mut nav, target.screen_rect(), true);
    assert!(display.predictive_gesture().is_none());
    assert!(display.transition_context(id).is_none());
}

#[test]
fn component_preview_rejects_late_callbacks_after_cancellation_and_reentry() {
    use NavBackAction::{Cancel, Commit, Progress};

    let ctx = Context::default();
    frame(&ctx, 0., true);
    let window = WindowNavigationEventScope::new(&ctx);
    let mut actions = Vec::new();
    let start = event(0., 60., 10);
    let half = event(0.5, 65., 20);
    let overshoot = event(1.4, 65., 30);
    let mut editor = window.predictive_back_handler(|action| actions.push(action));
    let first = editor.begin(start).unwrap();
    assert!(editor.progress(first, half));
    assert!(editor.finish(first, false));
    let next = editor.begin(start).unwrap();
    assert_ne!(first, next);
    assert!(!editor.progress(first, half));
    assert!(!editor.finish(first, true));
    assert!(!editor.finish(first, false));
    assert!(!editor.progress(next, event(f32::NAN, 65., 25)));
    assert!(editor.progress(next, overshoot));
    assert!(editor.finish(next, true));
    assert!(!editor.finish(next, true));
    drop(editor);
    assert_eq!(
        actions,
        [
            Progress(start),
            Progress(half),
            Cancel,
            Progress(start),
            Progress(event(0.999, 65., 30)),
            Commit,
        ]
    );
}

#[test]
fn focus_loss_disable_and_disposal_each_cancel_only_the_current_preview() {
    let ctx = Context::default();
    frame(&ctx, 0., true);
    let window = WindowNavigationEventScope::new(&ctx);
    let mut actions = Vec::new();
    let sample = event(0.4, 80., 20);
    let mut editor = window.predictive_back_handler(|action| actions.push(action));
    let first = editor.begin(sample).unwrap();
    editor.set_enabled(false);
    assert!(editor.begin(sample).is_none());
    assert!(!editor.finish(first, true));
    editor.set_enabled(true);
    let next = editor.begin(sample).unwrap();
    frame(&ctx, 0.1, false);
    assert!(!editor.handle_input());
    frame(&ctx, 0.2, true);
    assert!(!editor.finish(next, true));
    assert!(editor.begin(sample).is_some());
    drop(editor);
    assert_eq!(
        actions,
        [NavBackAction::Progress(sample), NavBackAction::Cancel].repeat(3)
    );
}

#[test]
fn component_back_consumes_aliases_or_falls_through_to_the_enclosing_stack() {
    for enabled in [true, false] {
        let ctx = Context::default();
        let window = WindowNavigationEventScope::new(&ctx);
        let (mut display, mut nav) = stack();
        let mut actions = Vec::new();
        let mut editor = window.predictive_back_handler(|action| {
            // No input lock is held across a callback.
            assert!(ctx.input(|input| input.focused));
            actions.push(action);
        });
        editor.set_enabled(enabled);
        let _ = ctx.run(
            RawInput {
                events: aliases(),
                ..Default::default()
            },
            |_| {
                assert_eq!(editor.handle_input(), enabled);
                assert_eq!(window.handle_input(&mut display, &mut nav), !enabled);
                assert!(!editor.handle_input());
            },
        );
        drop(editor);
        assert_eq!(
            actions,
            if enabled {
                vec![NavBackAction::Commit]
            } else {
                vec![]
            }
        );
        assert_eq!(nav.back_stack.len(), if enabled { 2 } else { 1 });
    }
}

#[test]
fn innermost_enabled_stack_consumes_a_single_physical_back_action() {
    for (focused, inner_enabled, has_child) in [
        (true, true, true),
        (true, true, false),
        (true, false, true),
        (false, true, true),
    ] {
        let ctx = Context::default();
        let (mut outer, mut root) = stack();
        let mut inner = NavDisplay::new("inner");
        inner.system_back_enabled = inner_enabled;
        let mut child = NavController::new(10);
        if has_child {
            child.push(11);
        }
        let _ = ctx.run(
            RawInput {
                focused,
                events: aliases(),
                ..Default::default()
            },
            |ctx| {
                let scope = WindowNavigationEventScope::new(ctx);
                assert!(scope.bridge_from(ctx).is_none());
                assert_eq!(
                    scope.handle_input(&mut inner, &mut child),
                    focused && inner_enabled && has_child
                );
                outer.update(ctx, &mut root, ctx.screen_rect(), true);
                inner.update(ctx, &mut child, ctx.screen_rect(), true);
            },
        );
        assert_eq!(
            child.current(),
            Some(if has_child && !(focused && inner_enabled) {
                &11
            } else {
                &10
            })
        );
        assert_eq!(
            root.current(),
            Some(if focused && !(has_child && inner_enabled) {
                &0
            } else {
                &1
            })
        );
    }
}

#[test]
fn nested_show_dispatches_to_the_top_child_then_falls_through_at_its_root() {
    for child_page in [0_u8, 1] {
        let ctx = Context::default();
        let (mut outer, mut root) = stack();
        let mut inner = NavDisplay::new("child");
        let mut child = NavController {
            back_stack: vec![10, 11],
        };
        for pass in 0..=child_page {
            let _ = ctx.run(
                RawInput {
                    time: Some(f64::from(pass)),
                    events: aliases(),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        outer.show(ui, &mut root, egui::Color32::WHITE, |ui, key, _| {
                            if *key == child_page {
                                inner.show(ui, &mut child, egui::Color32::WHITE, |_, _, _| {});
                            }
                        });
                    });
                },
            );
            assert_eq!(
                child.current(),
                Some(if child_page == 1 { &10 } else { &11 })
            );
            assert_eq!(
                root.current(),
                Some(if pass == child_page { &0 } else { &1 })
            );
        }
    }
}

#[test]
fn child_lifecycle_cannot_outlive_the_covering_or_exiting_parent_page() {
    use NavEntryLifecycle::{Created, Resumed, Started};
    let mut states = crate::nav::NavLifecycle::default();
    let ctx = Context::default();
    let (mut outer, mut root) = stack();
    let mut inner = NavDisplay::new("child");
    let mut child = NavController {
        back_stack: vec![10, 11],
    };
    for (tick, expected) in [
        (0, Resumed),
        (1, Resumed),
        (10, Started),
        (11, Started),
        (20, Resumed),
        (21, Created),
    ] {
        match tick {
            1 => root.push(2),
            11 | 21 => assert!(root.pop()),
            _ => {}
        }
        let _ = ctx.run(
            RawInput {
                time: Some(f64::from(tick) / 10.),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    outer.show(ui, &mut root, egui::Color32::WHITE, |ui, key, _| {
                        if *key == 1 {
                            inner.show(ui, &mut child, egui::Color32::WHITE, |_, _, _| {});
                        }
                    });
                });
            },
        );
        let id = inner.current_id().unwrap();
        assert_eq!(inner.lifecycle(id), Some(expected));
        let top = inner.layers().next().unwrap();
        assert_eq!(top.resumed, expected.resumed());
        assert_eq!(states.update_layer(&top, inner.driver()), expected);
        if matches!(tick, 1 | 10 | 21) {
            assert!(!inner.begin_predictive_back(&ctx, &child));
        }
    }
}

#[test]
fn local_predictive_back_loses_ownership_on_blur_or_delegation() {
    for blur in [true, false] {
        let ctx = Context::default();
        frame(&ctx, 0., true);
        let (mut display, mut nav) = stack();
        let session = display.begin_predictive_back_session(&ctx, &nav).unwrap();
        display.predict_back(&ctx, 0.65);
        display.system_back_enabled = blur;
        frame(&ctx, 0.1, !blur);
        assert!(!session.finish(&mut display, &ctx, &mut nav, true, 2.));
        assert_eq!(display.driver().phase(), NavPhase::Cancel);
        assert!(!display.begin_predictive_back(&ctx, &nav));
        display.system_back_enabled = true;
        frame(&ctx, 0.2, true);
        assert!(!session.finish(&mut display, &ctx, &mut nav, true, 2.));
        assert_eq!(nav.back_stack, [0, 1]);
    }
}

#[test]
fn blur_is_terminal_even_when_focus_returns_before_the_target_draws() {
    let target = Context::default();
    let source = Context::default();
    frame(&target, 0., false);
    frame(&source, 0., true);
    let (mut display, mut nav) = stack();
    let host = WindowNavigationEventScope::new(&target);
    let mut bridge = host.bridge_from(&source).unwrap();
    let old = bridge.begin(&mut display, &nav, event(0.4, 0., 0)).unwrap();
    frame(&source, 0.1, false);
    assert!(!bridge.progress(old, &mut display, event(0.8, 0., 1)));
    frame(&source, 0.2, true);
    assert!(!bridge.finish(old, &mut display, &mut nav, true));
    assert_eq!(display.driver().phase(), NavPhase::Cancel);
    let first = bridge.begin(&mut display, &nav, event(0., 0., 0)).unwrap();
    let anchor = display.driver().depth();
    drop(bridge);
    let mut replacement = host.bridge_from(&source).unwrap();
    let next = replacement
        .begin(&mut display, &nav, event(0., 0., 0))
        .unwrap();
    assert_eq!(display.driver().depth(), anchor);
    assert!(!first.finish(&mut display, &target, &mut nav, true, 1.));
    assert!(replacement.finish(next, &mut display, &mut nav, true));
    assert_eq!(nav.back_stack, [0]);
}

#[test]
fn separate_root_contexts_forward_cancel_and_commit_using_the_correct_clock_and_dpi() {
    let target = Context::default();
    let source = Context::default();
    source.set_pixels_per_point(2.);
    frame(&source, 300., true);
    frame(&target, 0., false);
    let host = WindowNavigationEventScope::new(&target);
    let mut bridge = host.bridge_from(&source).unwrap();
    let (mut display, mut nav) = stack();
    let old = bridge
        .begin(&mut display, &nav, event(0., 20., 10))
        .unwrap();
    assert!(bridge.progress(old, &mut display, event(0.4, 30., 20)));
    assert!(!bridge.finish(old, &mut display, &mut nav, false));
    assert_eq!(display.driver().phase(), NavPhase::Cancel);
    frame(&target, 1., false);
    display.update(&target, &mut nav, target.screen_rect(), true);
    assert_eq!(display.driver().phase(), NavPhase::Idle);
    let current = bridge
        .begin(&mut display, &nav, event(0.2, 60., 100))
        .unwrap();
    assert!(!bridge.progress(old, &mut display, event(0.9, 90., 110)));
    assert!(!bridge.finish(old, &mut display, &mut nav, true));
    assert!(bridge.progress(current, &mut display, event(0.3, 100., 150)));
    let sample = display.cross_activity_sample(&target, target.screen_rect());
    let gesture = sample.gesture.unwrap();
    assert_eq!(gesture.edge, CrossActivityEdge::Right);
    assert_eq!(gesture.touch_delta_y, 40. / source.pixels_per_point());
    assert!(bridge.finish(current, &mut display, &mut nav, true));
    assert!(!bridge.finish(current, &mut display, &mut nav, true));
    assert_eq!(nav.back_stack, [0]);
    assert!((display.driver().velocity() + 2.).abs() < 1e-5);
    frame(&target, 2., true);
    display.update(&target, &mut nav, target.screen_rect(), true);
    assert_eq!(display.driver().phase(), NavPhase::Idle);
    assert_eq!(display.layers().count(), 1);
}

#[test]
fn clearing_the_stack_in_a_child_window_retires_the_preview_before_restore() {
    let target = Context::default();
    let source = Context::default();
    frame(&target, 0., false);
    frame(&source, 0., true);
    let mut bridge = WindowNavigationEventScope::new(&target)
        .bridge_from(&source)
        .unwrap();
    let (mut display, mut nav) = stack();
    let old = bridge
        .begin(&mut display, &nav, event(0.5, 80., 10))
        .unwrap();
    let previous = display.current_id().unwrap();

    // No owner redraw between clearing and reopening the same detail.
    nav.back_stack.clear();
    assert!(!bridge.forward_input(&mut display, &mut nav));
    assert!(!old.is_active(&display));
    assert!(!display.contains(previous));
    nav.try_restore_state_with("0,1", |text| {
        text.split(',').map(str::parse::<u8>).collect()
    })
    .unwrap();
    assert!(!bridge.finish(old, &mut display, &mut nav, true));
    assert_eq!(nav.back_stack, [0, 1]);
    let next = bridge
        .begin(&mut display, &nav, event(0.25, 40., 20))
        .unwrap();
    assert_ne!(display.current_id(), Some(previous));
    assert!(bridge.finish(next, &mut display, &mut nav, true));
    assert_eq!(nav.back_stack, [0]);
}

#[test]
fn native_back_at_the_root_cannot_finish_an_old_preview_after_a_push() {
    let target = Context::default();
    let source = Context::default();
    frame(&target, 0., false);
    frame(&source, 0., true);
    let mut bridge = WindowNavigationEventScope::new(&target)
        .bridge_from(&source)
        .unwrap();
    let (mut display, mut nav) = stack();
    let old = bridge
        .begin(&mut display, &nav, event(0.5, 80., 10))
        .unwrap();
    assert!(nav.pop());
    assert!(!bridge.back(&mut display, &mut nav));
    nav.push(1);
    assert!(!bridge.finish(old, &mut display, &mut nav, true));
    assert_eq!(nav.back_stack, [0, 1]);
}

#[test]
fn dropped_or_unfocused_window_cancels_an_incomplete_gesture() {
    for closed in [false, true] {
        let target = Context::default();
        let source = Context::default();
        frame(&target, 0., false);
        frame(&source, 0., true);
        let (mut display, mut nav) = stack();
        let mut bridge = WindowNavigationEventScope::new(&target)
            .bridge_from(&source)
            .unwrap();
        let session = bridge.begin(&mut display, &nav, event(0.8, 0., 0)).unwrap();
        if closed {
            drop(bridge);
            assert!(!session.is_active(&display));
        } else {
            frame(&source, 0.1, false);
            assert!(!bridge.progress(session, &mut display, event(0.9, 0., 0)));
        }
        frame(&target, 0.2, true);
        display.update(&target, &mut nav, target.screen_rect(), true);
        assert_eq!(display.driver().phase(), NavPhase::Cancel);
        assert!(!session.finish(&mut display, &target, &mut nav, true, 3.));
        frame(&target, 1., true);
        display.update(&target, &mut nav, target.screen_rect(), true);
        assert_eq!(nav.back_stack, [0, 1]);
        assert!(!display.blocks_input());
    }
}

#[test]
fn separate_viewport_uses_its_own_input_and_the_parent_stack() {
    let ctx = Context::default();
    frame(&ctx, 0., false);
    let host = WindowNavigationEventScope::new(&ctx);
    let child = ViewportId::from_hash_of("dialog");
    let mut input = RawInput {
        viewport_id: child,
        events: aliases(),
        ..Default::default()
    };
    input.viewports.entry(child).or_default().parent = Some(ViewportId::ROOT);
    let (mut display, mut nav) = stack();
    let _ = ctx.run(input, |ctx| {
        let mut bridge = host.bridge_from(ctx).unwrap();
        assert!(bridge.forward_input(&mut display, &mut nav));
        assert!(!bridge.forward_input(&mut display, &mut nav));
        assert!(!bridge.back(&mut display, &mut nav));
    });
    assert_eq!(nav.back_stack, [0]);
}

#[test]
fn native_callbacks_between_child_passes_keep_the_childs_focus_and_density() {
    let ctx = Context::default();
    frame(&ctx, 0., false);
    let owner = WindowNavigationEventScope::new(&ctx);
    let child = ViewportId::from_hash_of("dialog");
    let mut input = RawInput {
        viewport_id: child,
        ..Default::default()
    };
    let viewport = input.viewports.entry(child).or_default();
    viewport.parent = Some(ViewportId::ROOT);
    viewport.native_pixels_per_point = Some(2.);
    let mut bridge = None;
    let _ = ctx.run(input, |ctx| bridge = owner.bridge_from(ctx));
    let mut bridge = bridge.unwrap();
    let (mut display, mut nav) = stack();
    let session = bridge.begin(&mut display, &nav, event(0., 10., 0)).unwrap();
    assert!(bridge.progress(session, &mut display, event(0.4, 30., 0)));
    let sample = display.cross_activity_sample(&ctx, ctx.screen_rect());
    assert_eq!(sample.gesture.unwrap().touch_delta_y, 10.);
    assert!(bridge.finish(session, &mut display, &mut nav, true));
    assert_eq!(nav.back_stack, [0]);
}

#[test]
fn window_lifecycle_caps_a_live_entry_and_never_revives_an_unloaded_one() {
    let ctx = Context::default();
    let scope = WindowNavigationEventScope::new(&ctx);
    let (mut display, mut nav) = stack();
    frame(&ctx, 0., true);
    display.update(&ctx, &mut nav, ctx.screen_rect(), true);
    let top = display.current_id().unwrap();
    assert_eq!(
        scope.lifecycle(&display, top),
        Some(NavEntryLifecycle::Resumed)
    );
    frame(&ctx, 0.1, false);
    assert_eq!(
        scope.lifecycle(&display, top),
        Some(NavEntryLifecycle::Started)
    );
    let mut input = RawInput {
        time: Some(0.2),
        ..Default::default()
    };
    input
        .viewports
        .get_mut(&ViewportId::ROOT)
        .unwrap()
        .minimized = Some(true);
    let _ = ctx.run(input, |_| {});
    assert_eq!(
        scope.lifecycle(&display, top),
        Some(NavEntryLifecycle::Created)
    );
    nav.pop();
    display.update(&ctx, &mut nav, ctx.screen_rect(), true);
    frame(&ctx, 1., true);
    assert_eq!(
        scope.lifecycle(&display, top),
        Some(NavEntryLifecycle::Created)
    );
    display.update(&ctx, &mut nav, ctx.screen_rect(), true);
    assert_eq!(scope.lifecycle(&display, top), None);
}

fn refocus_and_back() -> RawInput {
    let mut events = vec![Event::WindowFocused(false), Event::WindowFocused(true)];
    events.extend(aliases());
    RawInput {
        events,
        ..Default::default()
    }
}

#[test]
fn a_fresh_back_after_refocus_stays_with_the_component_that_lost_its_preview() {
    use NavBackAction::{Cancel, Commit, Progress};

    let ctx = Context::default();
    frame(&ctx, 0., true);
    let scope = WindowNavigationEventScope::new(&ctx);
    let (mut display, mut nav) = stack();
    let mut actions = Vec::new();
    let mut editor = scope.predictive_back_handler(|action| actions.push(action));
    let half = event(0.5, 80., 10);
    let first = editor.begin(half).unwrap();
    let _ = ctx.run(refocus_and_back(), |_| {
        assert!(editor.handle_input());
        assert!(!scope.handle_input(&mut display, &mut nav));
        assert!(!editor.handle_input());
    });
    assert!(!editor.finish(first, true));
    drop(editor);
    assert_eq!(actions, [Progress(half), Cancel, Commit]);
    assert_eq!(nav.back_stack, [0, 1]);
}

#[test]
fn forwarded_back_after_refocus_cancels_the_old_session_then_consumes_only_one_press() {
    let target = Context::default();
    let source = Context::default();
    frame(&target, 0., false);
    frame(&source, 0., true);
    let mut bridge = WindowNavigationEventScope::new(&target)
        .bridge_from(&source)
        .unwrap();
    let (mut display, mut nav) = stack();
    nav.push(2);
    let old = bridge
        .begin(&mut display, &nav, event(0.5, 80., 10))
        .unwrap();
    let _ = source.run(refocus_and_back(), |_| {
        assert!(bridge.forward_input(&mut display, &mut nav));
        assert!(!bridge.forward_input(&mut display, &mut nav));
    });
    assert!(!bridge.finish(old, &mut display, &mut nav, true));
    assert_eq!(nav.back_stack, [0, 1]);
    assert_eq!(display.driver().phase(), NavPhase::Programmatic);
}

#[test]
fn page_menu_consuming_escape_preempts_the_deferred_back_aliases() {
    let ctx = Context::default();
    let (mut display, mut nav) = stack();
    let mut menu_open = true;
    let _ = ctx.run(
        RawInput {
            events: aliases(),
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                display.show(ui, &mut nav, egui::Color32::WHITE, |ui, key, _| {
                    if *key == 1 && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                        menu_open = false;
                    }
                });
            });
        },
    );
    assert!(!menu_open);
    assert_eq!(nav.back_stack, [0, 1]);
    assert!(ctx.input(crate::nav::pending_discrete_back).is_none());
}

#[test]
fn child_menu_preempts_the_bridge_but_the_next_press_reaches_the_parent() {
    let owner = Context::default();
    let source = Context::default();
    let mut bridge = WindowNavigationEventScope::new(&owner)
        .bridge_from(&source)
        .unwrap();
    let (mut display, mut nav) = stack();
    let mut child = NavDisplay::new("child");
    let mut root = NavController::new(0_u8);
    for menu_open in [true, false] {
        let _ = source.run(
            RawInput {
                events: aliases(),
                ..Default::default()
            },
            |ctx| {
                if ctx.current_pass_index() != 0 {
                    return;
                }
                if menu_open {
                    assert!(ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)));
                }
                let scope = WindowNavigationEventScope::new(ctx);
                assert!(!scope.handle_input(&mut child, &mut root));
                assert_eq!(bridge.forward_input(&mut display, &mut nav), !menu_open);
                assert!(ctx.input(|i| i.key_released(Key::Escape)));
            },
        );
        assert_eq!(nav.back_stack.len(), if menu_open { 2 } else { 1 });
    }
}

#[test]
fn opening_a_popup_while_rendering_preempts_a_deferred_parent_back() {
    for handled in [false, true] {
        let ctx = Context::default();
        let (mut display, mut nav) = stack();
        let popup = Id::new("page menu");
        let _ = ctx.run(
            RawInput {
                events: aliases(),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    display.show(ui, &mut nav, egui::Color32::WHITE, |ui, key, nav| {
                        if *key == 1 {
                            if handled {
                                nav.replace(2);
                            }
                            egui::Popup::open_id(ui.ctx(), popup);
                        }
                    });
                });
                assert!(egui::Popup::is_id_open(ctx, popup));
                assert_eq!(ctx.input_mut(take_discrete_back), !handled);
                assert!(!ctx.input_mut(take_discrete_back));
                egui::Popup::close_id(ctx, popup);
            },
        );
        assert_eq!(nav.back_stack, [0, if handled { 2 } else { 1 }]);
        assert_eq!(display.driver().phase(), NavPhase::Idle);
    }
}

#[test]
fn batched_focus_loss_invalidates_both_local_and_forwarded_predictions() {
    let source = Context::default();
    let target = Context::default();
    frame(&source, 0., true);
    let (mut local, mut local_nav) = stack();
    let local_session = local
        .begin_predictive_back_session(&source, &local_nav)
        .unwrap();
    local.predict_back(&source, 0.6);
    let (mut remote, mut remote_nav) = stack();
    let mut bridge = WindowNavigationEventScope::new(&target)
        .bridge_from(&source)
        .unwrap();
    let forwarded = bridge
        .begin(&mut remote, &remote_nav, event(0.6, 0., 0))
        .unwrap();

    let _ = source.run(
        RawInput {
            time: Some(0.1),
            events: vec![Event::WindowFocused(false), Event::WindowFocused(true)],
            ..Default::default()
        },
        |_| {},
    );
    assert!(!local_session.finish(&mut local, &source, &mut local_nav, true, 2.));
    assert!(!bridge.finish(forwarded, &mut remote, &mut remote_nav, true));
    for (d, nav) in [(local, local_nav), (remote, remote_nav)] {
        assert_eq!(d.driver().phase(), NavPhase::Cancel);
        assert_eq!(nav.back_stack, [0, 1]);
    }
}
