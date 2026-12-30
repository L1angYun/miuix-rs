// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::{
    haptic::{ScrollBoundary, set_scroll_end_haptic, take_haptic_events},
    scaffold::PullToRefresh,
};
use egui::{CentralPanel, Context, Frame, RawInput, Rect, pos2, vec2};

fn at(y: f32) -> Pos2 {
    pos2(120., y)
}

fn button(y: f32, pressed: bool) -> Event {
    Event::PointerButton {
        pos: at(y),
        pressed,
        button: PointerButton::Primary,
        modifiers: Default::default(),
    }
}

fn frame(ctx: &Context, events: Vec<Event>) -> PullToRefreshState {
    frame_at(ctx, events, None)
}

fn frame_at(ctx: &Context, events: Vec<Event>, time: Option<f64>) -> PullToRefreshState {
    let mut state = PullToRefreshState::default();
    let _ = ctx.run(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 600.))),
            events,
            time,
            ..Default::default()
        },
        |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let mut refreshing = false;
                let out = PullToRefresh::new(&mut refreshing)
                    .scroll_bar(None)
                    .show(ui, |ui| {
                        ui.set_min_height(850.);
                    });
                assert!(!out.refresh_requested);
                state = out.state;
            });
        },
    );
    state
}

fn press(ctx: &Context, y: f32) {
    frame(ctx, vec![]);
    frame(ctx, vec![Event::PointerMoved(at(y)), button(y, true)]);
}

fn touch_input(pos: Pos2, phase: egui::TouchPhase) -> Vec<Event> {
    let mut events = vec![Event::Touch {
        device_id: egui::TouchDeviceId(1),
        id: egui::TouchId(1),
        phase,
        pos,
        force: None,
    }];
    events.push(Event::PointerMoved(pos));
    if matches!(phase, egui::TouchPhase::Start | egui::TouchPhase::End) {
        events.push(Event::PointerButton {
            pos,
            pressed: phase == egui::TouchPhase::Start,
            button: PointerButton::Primary,
            modifiers: Default::default(),
        });
    }
    if phase == egui::TouchPhase::End {
        events.push(Event::PointerGone);
    }
    events
}

#[test]
fn a_small_sideways_touch_before_a_vertical_fling_cannot_lock_the_wrong_axis() {
    use egui::TouchPhase::{End, Move, Start};
    for (intervals, batch) in [
        (&[8, 16, 24][..], true),
        (&[4, 8, 12, 16, 20, 24][..], false),
        (&[2, 5, 8, 11, 17, 22, 24][..], false),
    ] {
        let ctx = Context::default();
        ctx.options_mut(|o| o.input_options.max_click_dist = 6.);
        frame_at(&ctx, vec![], Some(0.));
        frame_at(&ctx, touch_input(at(300.), Start), Some(0.01));
        // 1000 pt/s vertically, with two points of lateral noise after DOWN.
        let mut noise = touch_input(pos2(122., 299.), Move);
        if !batch {
            frame_at(&ctx, std::mem::take(&mut noise), Some(0.011));
        }
        for &ms in intervals {
            let phase = if ms == 24 { End } else { Move };
            let mut events = std::mem::take(&mut noise);
            events.extend(touch_input(at(300. - ms as f32), phase));
            let state = frame_at(&ctx, events, Some(0.01 + f64::from(ms) / 1000.));
            assert_eq!(state.offset, (ms as f32 - 6.).max(0.));
            if phase == End {
                assert!((state.velocity + 1000.).abs() < 0.1, "{state:?}");
            }
        }
    }
}

#[test]
fn sub_slop_touch_wobble_never_opens_the_refresh_header() {
    use egui::TouchPhase::{End, Move, Start};
    let ctx = Context::default();
    ctx.options_mut(|o| o.input_options.max_click_dist = 6.);
    frame(&ctx, vec![]);
    frame(&ctx, touch_input(at(300.), Start));
    for (phase, y) in [(Move, 304.), (Move, 299.), (End, 303.)] {
        let state = frame(&ctx, touch_input(at(y), phase));
        assert_eq!(state.phase, RefreshState::Idle);
        assert_eq!(state.drag_offset, 0.);
        assert_eq!(state.overscroll_offset(), 0.);
        assert_eq!(state.offset, 0.);
        assert_eq!(state.velocity, 0.);
    }
}

#[test]
fn hover_after_release_cannot_reverse_the_fling_or_arm_refresh() {
    let ctx = Context::default();
    press(&ctx, 300.);
    frame(&ctx, vec![Event::PointerMoved(at(250.))]);
    let released = frame(
        &ctx,
        vec![
            Event::PointerMoved(at(200.)),
            button(200., false),
            Event::PointerMoved(at(430.)),
        ],
    );
    assert_eq!(released.offset, 100.);
    assert_eq!(released.phase, RefreshState::Idle);
    assert!(take_haptic_events(&ctx).is_empty());
    assert!(frame(&ctx, vec![]).offset > released.offset);
}

#[test]
fn stationary_up_keeps_the_same_fling_with_hover_or_touch_departure() {
    let run = |after| {
        let ctx = Context::default();
        press(&ctx, 300.);
        frame(&ctx, vec![Event::PointerMoved(at(260.))]);
        frame(&ctx, vec![Event::PointerMoved(at(220.))]);
        let mut events = vec![button(220., false)];
        events.extend(after);
        let release = frame(&ctx, events);
        assert_eq!(release.offset, 80.);
        assert!(release.velocity < 0.);
        (release.velocity, frame(&ctx, vec![]).offset)
    };
    let clean = run(Vec::<Event>::new());
    assert_eq!(run(vec![Event::PointerMoved(at(510.))]), clean);
    assert_eq!(run(vec![Event::PointerGone]), clean);
}

#[test]
fn unrelated_redraws_are_not_stationary_finger_samples() {
    let trace = |redraw| {
        let ctx = Context::default();
        frame_at(&ctx, vec![], Some(0.));
        frame_at(
            &ctx,
            vec![Event::PointerMoved(at(300.)), button(300., true)],
            Some(0.01),
        );
        frame_at(&ctx, vec![Event::PointerMoved(at(270.))], Some(0.025));
        if redraw {
            frame_at(&ctx, vec![], Some(0.035));
        }
        let released = frame_at(
            &ctx,
            vec![Event::PointerMoved(at(230.)), button(230., false)],
            Some(0.045),
        );
        let next = frame_at(&ctx, vec![], Some(0.055));
        (released.velocity, next.offset)
    };
    let clean = trace(false);
    assert!((clean.0 + 2000.).abs() < 0.01);
    assert_eq!(trace(true), clean);
}

#[test]
fn an_unrelated_scroll_or_press_cannot_cancel_the_lists_fling() {
    let trace = |events| {
        let ctx = Context::default();
        press(&ctx, 300.);
        let released = frame(
            &ctx,
            vec![Event::PointerMoved(at(280.)), button(280., false)],
        );
        assert!(released.velocity < 0.);
        let next = frame(&ctx, events);
        (next.velocity, next.offset)
    };
    let uninterrupted = trace(vec![]);
    assert!(uninterrupted.0 < 0.);
    assert_eq!(
        trace(vec![Event::PointerMoved(at(620.)), button(620., true)]),
        uninterrupted
    );
    assert_eq!(
        trace(vec![
            Event::PointerMoved(at(620.)),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0., 4.),
                modifiers: Default::default(),
            }
        ]),
        uninterrupted
    );
    assert_eq!(
        trace(vec![Event::PointerMoved(at(200.)), button(200., true)]).0,
        0.
    );
}

#[test]
fn an_armed_refresh_cannot_fire_after_the_list_misses_release() {
    let ctx = Context::default();
    press(&ctx, 200.);
    let held = frame(&ctx, vec![Event::PointerMoved(at(290.))]);
    assert_eq!(held.phase, RefreshState::ThresholdReached);
    let _ = ctx.run(
        RawInput {
            events: vec![button(290., false)],
            ..Default::default()
        },
        |_| {},
    );
    let returned = frame(&ctx, vec![]);
    assert_eq!(returned.phase, RefreshState::Idle);
    assert_eq!(returned.drag_offset, 0.);
    assert!(returned.gesture.is_none());
}

#[test]
fn a_two_sample_touch_fling_includes_the_last_move_before_pointer_gone() {
    let ctx = Context::default();
    press(&ctx, 300.);
    let state = frame(
        &ctx,
        vec![
            Event::PointerMoved(at(260.)),
            button(260., false),
            Event::PointerGone,
        ],
    );
    assert_eq!(state.offset, 40.);
    assert!((state.velocity + 2400.).abs() < 0.01);
    assert!(frame(&ctx, vec![]).offset > state.offset);
}

#[test]
fn upward_fling_survives_a_header_reversal_on_the_release_frame() {
    let ctx = Context::default();
    press(&ctx, 200.);
    let armed = frame(&ctx, vec![Event::PointerMoved(at(280.))]);
    assert_eq!(armed.phase, RefreshState::ThresholdReached);
    let released = frame(
        &ctx,
        vec![Event::PointerMoved(at(180.)), button(180., false)],
    );
    assert_eq!(released.phase, RefreshState::Idle);
    assert_eq!(released.offset, 0.);
    assert!(released.velocity < 0.);
    assert!(frame(&ctx, vec![]).offset > 0.);
}

#[test]
fn a_batched_reversal_spends_one_move_on_the_header_then_scrolls() {
    let ctx = Context::default();
    set_scroll_end_haptic(&ctx, false);
    press(&ctx, 200.);
    let pull = frame(&ctx, vec![Event::PointerMoved(at(280.))]);
    assert_eq!(pull.phase, RefreshState::ThresholdReached);
    let requests = take_haptic_events(&ctx);
    assert_eq!(requests.len(), 1);
    assert_eq!(
        requests[0].kind,
        HapticFeedbackType::GestureThresholdActivate
    );
    frame(&ctx, vec![Event::PointerMoved(at(290.))]);
    assert!(take_haptic_events(&ctx).is_empty());
    let reversed = frame(
        &ctx,
        vec![Event::PointerMoved(at(180.)), Event::PointerMoved(at(120.))],
    );
    assert_eq!(reversed.offset, 60.);
    assert_eq!(reversed.phase, RefreshState::Idle);
    assert!(take_haptic_events(&ctx).is_empty());
    frame(&ctx, vec![Event::PointerMoved(at(280.))]);
    assert_eq!(take_haptic_events(&ctx), requests);
}

#[test]
fn a_near_miss_does_not_bounce_or_emit_a_haptic_on_slower_displays() {
    for hz in [60, 240] {
        let ctx = Context::default();
        let draw = |time, events| frame_at(&ctx, events, Some(time));
        draw(0., vec![]);
        draw(
            0.01,
            vec![Event::PointerMoved(at(300.)), button(300., true)],
        );
        draw(0.05, vec![Event::PointerMoved(at(252.))]);
        let mut state = draw(
            0.09,
            vec![Event::PointerMoved(at(204.)), button(204., false)],
        );
        assert_eq!(state.offset, 96.);
        assert!((state.velocity + 1200.).abs() < 0.01);
        for tick in 1..=hz {
            state = draw(0.09 + f64::from(tick) / f64::from(hz), vec![]);
            assert!(take_haptic_events(&ctx).is_empty());
            assert_eq!(state.overscroll_offset(), 0.);
        }
        assert_eq!(state.velocity, 0.);
        assert!((state.offset - 245.625).abs() < 0.002);
    }
}

#[test]
fn refresh_spring_and_completion_share_one_sample_across_layout_passes() {
    let ctx = Context::default();
    for active in [true, true, false, false] {
        let mut samples = Vec::new();
        let _ = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let mut refreshing = active;
                let out = PullToRefresh::new(&mut refreshing).show(ui, |_| ());
                samples.push((out.state.phase, out.state.drag_offset));
                if samples.len() == 1 {
                    ctx.request_discard("repeat refresh layout");
                }
            });
        });
        assert_eq!(samples.len(), 2);
        assert_eq!(samples[0], samples[1]);
    }
}

#[test]
fn a_fling_into_the_bottom_emits_once_and_rebound_frames_are_silent() {
    for enabled in [true, false] {
        let ctx = Context::default();
        set_scroll_end_haptic(&ctx, enabled);
        press(&ctx, 300.);
        frame(&ctx, vec![Event::PointerMoved(at(240.))]);
        frame(&ctx, vec![Event::PointerMoved(at(180.))]);
        frame(&ctx, vec![button(180., false)]);
        let mut events = Vec::new();
        for _ in 0..80 {
            frame(&ctx, vec![]);
            events.extend(take_haptic_events(&ctx));
        }
        assert_eq!(events.len(), usize::from(enabled));
        if enabled {
            assert_eq!(events[0].boundary, Some(ScrollBoundary::Bottom));
        }
    }
}

#[test]
fn catching_a_touch_fling_and_lifting_without_motion_keeps_it_stopped() {
    use egui::TouchPhase::{End, Move, Start};
    let ctx = Context::default();
    frame_at(&ctx, vec![], Some(0.));
    frame_at(&ctx, touch_input(at(320.), Start), Some(0.01));
    frame_at(&ctx, touch_input(at(300.), Move), Some(0.03));
    let up = frame_at(&ctx, touch_input(at(280.), End), Some(0.05));
    assert!(up.velocity < 0. && up.spline.is_some());
    let moving = frame_at(&ctx, vec![], Some(0.066));
    assert!(moving.offset > up.offset);
    let held = frame_at(&ctx, touch_input(at(240.), Start), Some(0.082));
    assert_eq!(held.offset, moving.offset);
    assert_eq!(held.velocity, 0.);
    let lifted = frame_at(&ctx, touch_input(at(240.), End), Some(0.098));
    assert_eq!(lifted.velocity, 0.);
    assert_eq!(frame_at(&ctx, vec![], Some(0.3)).offset, held.offset);
    assert!(take_haptic_events(&ctx).is_empty());
}
