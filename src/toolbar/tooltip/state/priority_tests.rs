// SPDX-License-Identifier: GPL-3.0-only

use super::super::TooltipBox;
use super::{TooltipPriority, TooltipState};
use egui::{
    CentralPanel, Context, Event, Frame, FullOutput, Pos2, RawInput, Rect, Sense, Shape,
    ViewportId, pos2, vec2,
};
use std::time::Duration;

fn context() -> Context {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    ctx.options_mut(|o| o.max_passes = 1.try_into().unwrap());
    ctx
}

fn anchors(ctx: &Context, states: &[TooltipState]) {
    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
        for (i, state) in states.iter().enumerate() {
            let rect = Rect::from_min_size(pos2(10. + i as f32 * 90., 110.), vec2(40., 24.));
            let anchor = ui.interact(rect, ui.id().with(i), Sense::click());
            TooltipBox::new(["One", "Two", "Three", "Four"][i])
                .state(*state)
                .attach(ui, &anchor);
        }
    });
}

fn draw(ctx: &Context, states: &[TooltipState], time: f64, events: Vec<Event>) -> FullOutput {
    ctx.run(
        RawInput {
            time: Some(time),
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 240.))),
            events,
            ..Default::default()
        },
        |ctx| anchors(ctx, states),
    )
}

fn painted(out: &FullOutput, name: &str) -> bool {
    out.shapes
        .iter()
        .any(|item| matches!(&item.shape, Shape::Text(label) if label.galley.text() == name))
}

#[test]
fn replacing_an_already_painted_peer_preserves_other_groups_with_the_same_key() {
    let ctx = context();
    let base = TooltipState::new("help");
    let left = base.group("left");
    let right = base.group("right");
    let alert = TooltipState::new("alert").group("left");
    let states = [left, right, base, alert];
    left.show_with_priority(&ctx, TooltipPriority::UserInput);
    right.show(&ctx);
    base.show(&ctx);
    draw(&ctx, &states, 0., vec![]);
    let out = draw(&ctx, &states, 0.1, vec![]);
    assert!(["One", "Two", "Three"].iter().all(|s| painted(&out, s)));

    alert.show_with_priority(&ctx, TooltipPriority::PreventUserInput);
    alert.show(&ctx); // Cannot erase a pending higher priority on the same handle.
    let out = draw(&ctx, &states, 0.2, vec![]);
    assert!(!painted(&out, "One") && painted(&out, "Two") && painted(&out, "Three"));
    assert!(!left.is_visible(&ctx) && alert.is_open(&ctx));
    left.show_with_priority(&ctx, TooltipPriority::UserInput);
    let out = draw(&ctx, &states, 0.3, vec![]);
    assert!(painted(&out, "Four") && !left.is_visible(&ctx));
    alert.dismiss(&ctx);
    draw(&ctx, &states, 0.4, vec![]);
    assert!(!alert.is_visible(&ctx) && right.is_open(&ctx) && base.is_open(&ctx));
}

#[test]
fn simultaneous_high_priority_wins_in_either_order_and_dismissal_frees_its_group() {
    for high_first in [true, false] {
        let ctx = context();
        let plain = TooltipState::new("plain").group("status");
        let alert = TooltipState::new("alert").group("status");
        let states = if high_first {
            [alert, plain]
        } else {
            [plain, alert]
        };
        alert.show_with_priority(&ctx, TooltipPriority::PreventUserInput);
        plain.show(&ctx);
        draw(&ctx, &states, 0., vec![]);
        assert!(alert.is_open(&ctx) && !plain.is_visible(&ctx));
        alert.dismiss(&ctx);
        plain.show(&ctx);
        draw(&ctx, &states, 0.1, vec![]);
        assert!(plain.is_open(&ctx) && !alert.is_visible(&ctx));
    }
}

#[test]
fn an_explicit_deadline_releases_priority_before_the_owner_is_laid_out() {
    let ctx = context();
    let plain = TooltipState::new("help").group(9);
    let alert = TooltipState::new("alert").group(9);
    let states = [plain, alert];
    alert.show_for_with_priority(
        &ctx,
        Duration::from_millis(500),
        TooltipPriority::PreventUserInput,
    );
    draw(&ctx, &states, 0., vec![]);
    draw(
        &ctx,
        &states,
        0.1,
        vec![Event::PointerMoved(pos2(20., 120.))],
    );
    assert!(alert.is_open(&ctx) && !plain.is_visible(&ctx));
    plain.show(&ctx);
    draw(&ctx, &states, 0.5, vec![]);
    assert!(plain.is_open(&ctx) && !alert.is_visible(&ctx));
}

#[test]
fn implicit_timeouts_and_later_equal_requests_follow_the_priority() {
    let ctx = context();
    let first = TooltipState::new("first");
    let second = TooltipState::new("second");
    let states = [first, second];
    first.show_with_priority(&ctx, TooltipPriority::PreventUserInput);
    draw(&ctx, &states, 0., vec![]);
    draw(&ctx, &states, 2., vec![]);
    assert!(first.is_open(&ctx));
    second.show_with_priority(&ctx, TooltipPriority::UserInput);
    draw(&ctx, &states, 2.1, vec![]);
    first.show(&ctx);
    draw(&ctx, &states, 5., vec![]);
    assert!(!first.is_visible(&ctx) && second.is_open(&ctx));
    first.show_with_priority(&ctx, TooltipPriority::UserInput);
    draw(&ctx, &states, 5.1, vec![]);
    assert!(first.is_open(&ctx) && !second.is_visible(&ctx));
}

#[test]
fn identical_groups_in_two_viewports_have_independent_owners_and_requests() {
    let ctx = context();
    ctx.set_embed_viewports(false);
    let root = ViewportId::ROOT;
    let child = ViewportId::from_hash_of("secondary");
    let first = TooltipState::new("first").group("status");
    let second = TooltipState::new("second").group("status");
    let pass = |viewport, request: Option<(TooltipState, TooltipPriority)>| {
        let mut input = RawInput {
            viewport_id: viewport,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 240.))),
            ..Default::default()
        };
        input.viewports.entry(child).or_default().parent = Some(root);
        let mut open = [false; 2];
        let _ = ctx.run(input, |ctx| {
            if viewport == root {
                ctx.show_viewport_deferred(child, Default::default(), |_, _| {});
            }
            if let Some((state, priority)) = request {
                state.show_with_priority(ctx, priority);
            }
            anchors(ctx, &[first, second]);
            open = [first.is_open(ctx), second.is_open(ctx)];
        });
        open
    };
    assert_eq!(
        pass(root, Some((first, TooltipPriority::PreventUserInput))),
        [true, false]
    );
    assert_eq!(
        pass(child, Some((second, TooltipPriority::Default))),
        [false, true]
    );
    assert_eq!(
        pass(root, Some((second, TooltipPriority::Default))),
        [true, false]
    );
    assert_eq!(pass(child, None), [false, true]);
}
