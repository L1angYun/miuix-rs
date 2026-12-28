// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use HapticFeedbackType::*;

#[test]
fn requests_survive_discard_but_are_delivered_only_once() {
    let ctx = Context::default();
    let a = Id::new("a");
    let b = Id::new("b");
    let mut pass = 0;
    let _ = ctx.run(Default::default(), |ctx| {
        perform_haptic_feedback(ctx, a, ToggleOn);
        if pass == 0 {
            perform_haptic_feedback(ctx, b, ToggleOn);
            ctx.request_discard("second layout");
        } else {
            perform_haptic_feedback(ctx, a, Confirm);
        }
        pass += 1;
    });
    assert_eq!(pass, 2);
    let events = take_haptic_events(&ctx);
    assert_eq!(
        events
            .iter()
            .map(|e| (e.source, e.kind))
            .collect::<Vec<_>>(),
        [(a, ToggleOn), (b, ToggleOn), (a, Confirm)]
    );
    assert!(events.iter().all(|e| e.boundary.is_none()));
    assert!(take_haptic_events(&ctx).is_empty());
}

#[test]
fn an_ignoring_host_cannot_accumulate_a_backlog() {
    let ctx = Context::default();
    let other = Context::default();
    let many = |ctx: &Context| {
        for id in 0..MAX_EVENTS * 2 {
            perform_haptic_feedback(ctx, Id::new(id), SegmentTick);
        }
    };
    let _ = ctx.run(Default::default(), many);
    assert!(take_haptic_events(&other).is_empty());
    assert_eq!(take_haptic_events(&ctx).len(), MAX_EVENTS);
    let _ = ctx.run(Default::default(), many);
    let _ = ctx.run(Default::default(), |_| {});
    assert!(take_haptic_events(&ctx).is_empty());
    let _ = ctx.run(Default::default(), many);
    let _ = ctx.run(Default::default(), |ctx| {
        perform_haptic_feedback(ctx, Id::new("new"), Confirm)
    });
    let events = take_haptic_events(&ctx);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].kind, Confirm);
}

#[test]
fn post_fling_thresholds_are_physical_signed_and_strictly_rearmed() {
    let ctx = Context::default();
    let mut h = ScrollEndHaptic::default();
    let id = Id::new("test-list");
    let mut sample = |pre, used, remaining| {
        let _ = ctx.run(Default::default(), |ctx| {
            if h.begin_frame(ctx) {
                h.on_pre_scroll(pre);
                h.on_post_fling(ctx, id, used, remaining);
            }
        });
        take_haptic_events(&ctx).first().copied()
    };
    assert_eq!(sample(0., 24.99, 2.), None);
    assert_eq!(sample(0., 25., 1.), None);
    assert_eq!(sample(0., 25., -1.), None);
    assert_eq!(sample(0., f32::NAN, 5.), None);
    let top = sample(0., 25., 1.01).unwrap();
    assert_eq!(top.kind, TextHandleMove);
    assert_eq!(top.boundary, Some(ScrollBoundary::Top));
    assert_eq!(sample(-1., 100., 30.), None);
    assert_eq!(sample(-1.01, 100., 30.), Some(top));
    let bottom = sample(0., -25., -1.01).unwrap();
    assert_eq!(bottom.boundary, Some(ScrollBoundary::Bottom));
    assert_eq!(sample(1., -100., -30.), None);
    assert_eq!(sample(1.01, -100., -30.), Some(bottom));
}

#[test]
fn preference_removes_only_scroll_feedback_and_reattaches_unlatched() {
    let ctx = Context::default();
    let id = Id::new("list");
    let mut h = ScrollEndHaptic::default().feedback_type(Confirm);
    let mut draw = |enabled| {
        let _ = ctx.run(Default::default(), |ctx| {
            set_scroll_end_haptic(ctx, enabled);
            h.begin_frame(ctx);
            h.on_post_fling(ctx, id, -80., -20.);
            perform_haptic_feedback(ctx, id, GestureThresholdActivate);
        });
        take_haptic_events(&ctx)
    };
    let first = draw(true);
    assert_eq!(first.len(), 2);
    assert_eq!(first[0].kind, Confirm);
    assert_eq!(draw(true), [first[1]]);
    assert_eq!(draw(false), [first[1]]);
    assert_eq!(draw(true), first);
    let _ = ctx.run(Default::default(), |_| {});
    assert_eq!(draw(true), first);
}

#[test]
fn the_inner_spring_takes_its_share_before_the_boundary_observer() {
    let ctx = Context::default();
    let source = Id::new("list");
    let mut h = ScrollEndHaptic::default();
    let _ = ctx.run(Default::default(), |ctx| {
        h.begin_fling(100.);
        h.finish_overscroll(ctx, source, 2.);
        h.finish_overscroll(ctx, source, 50.);
    });
    assert!(take_haptic_events(&ctx).is_empty());
    let _ = ctx.run(Default::default(), |ctx| {
        h.begin_fling(100.);
        h.finish_overscroll(ctx, source, 4.);
    });
    let events = take_haptic_events(&ctx);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].boundary, Some(ScrollBoundary::Top));
}

#[test]
fn multiple_crossings_in_one_input_batch_are_distinct_even_after_a_discard() {
    let ctx = Context::default();
    let id = Id::new("range thumb");
    let mut pass = 0;
    let _ = ctx.run(Default::default(), |ctx| {
        for (i, step) in [(5, ToggleOn), (6, ToggleOff), (8, ToggleOn)] {
            perform_haptic_feedback_at(ctx, id, step, i);
        }
        if pass == 0 {
            ctx.request_discard("second layout");
        }
        pass += 1;
    });
    assert_eq!(pass, 2);
    let reported = take_haptic_events(&ctx);
    assert!(reported.iter().all(|e| e.source == id));
    assert_eq!(
        reported.iter().map(|e| e.kind).collect::<Vec<_>>(),
        [ToggleOn, ToggleOff, ToggleOn],
    );
}
