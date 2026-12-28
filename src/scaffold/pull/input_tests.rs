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
    let mut state = PullToRefreshState::default();
    let _ = ctx.run(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 600.))),
            events,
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
