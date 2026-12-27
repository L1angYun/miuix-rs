// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{
    CentralPanel, Context, Event, Frame, FullOutput, Key, Modifiers, PointerButton, Pos2, RawInput,
    TouchDeviceId, TouchId, TouchPhase,
};
use std::time::Duration;

fn frame(
    ctx: &Context,
    time: f64,
    events: Vec<Event>,
    mut draw: impl FnMut(&mut Ui),
) -> FullOutput {
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(300., 200.))),
        events,
        time: Some(time),
        ..Default::default()
    };
    ctx.run(raw, |ctx| {
        CentralPanel::default()
            .frame(Frame::NONE)
            .show(ctx, |ui| draw(ui));
    })
}

fn no_motion() -> Context {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    ctx
}

fn anchor(ui: &Ui, x: f32) -> Response {
    let r = Rect::from_min_size(pos2(x, 110.), vec2(30., 20.));
    ui.interact(r, ui.id().with(x as u32), Sense::click())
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
        .to_vec()
}

fn pointer(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

fn label(out: &FullOutput, text: &str) -> Option<Pos2> {
    out.shapes.iter().find_map(|s| match &s.shape {
        Shape::Text(label) if label.galley.text() == text => {
            Some(label.visual_bounding_rect().center())
        }
        _ => None,
    })
}

#[test]
fn competing_visible_overrides_have_one_owner_and_hidden_input_cannot_steal_it() {
    let ctx = no_motion();
    let a = TooltipState::new("a");
    let b = TooltipState::new("b");
    let mut draw = |ui: &mut Ui| {
        let first = TooltipBox::new("First")
            .state(a)
            .visible(true)
            .attach(ui, &anchor(ui, 10.));
        let second = TooltipBox::new("Second")
            .state(b)
            .visible(true)
            .attach(ui, &anchor(ui, 130.));
        assert_ne!(first.is_some(), second.is_some());
    };
    frame(&ctx, 0., vec![], &mut draw);
    let out = frame(&ctx, 0.1, vec![], &mut draw);
    assert!(a.is_visible(&ctx) && !b.is_visible(&ctx));
    assert!(label(&out, "First").is_some() && label(&out, "Second").is_none());
    frame(
        &ctx,
        0.2,
        vec![Event::PointerMoved(pos2(140., 120.))],
        |ui| {
            TooltipBox::new("First")
                .state(a)
                .visible(true)
                .attach(ui, &anchor(ui, 10.));
            assert!(
                TooltipBox::new("Second")
                    .state(b)
                    .visible(false)
                    .attach(ui, &anchor(ui, 130.))
                    .is_none()
            );
        },
    );
    assert!(a.is_open(&ctx) && !b.is_open(&ctx));
}

#[test]
fn hovering_another_anchor_replaces_an_already_rendered_popup_in_the_same_pass() {
    let ctx = no_motion();
    let a = TooltipState::new("owning persistent");
    let b = TooltipState::new("other hover");
    let draw = |ui: &mut Ui| {
        RichTooltipBox::new("First")
            .state(a)
            .attach(ui, &anchor(ui, 10.));
        TooltipBox::new("Second")
            .state(b)
            .attach(ui, &anchor(ui, 130.));
    };
    frame(&ctx, 0., vec![], draw);
    frame(&ctx, 0.1, vec![Event::PointerMoved(pos2(20., 120.))], draw);
    assert!(label(&frame(&ctx, 0.2, vec![], draw), "First").is_some());
    b.show(&ctx);
    frame(&ctx, 0.3, vec![], draw);
    assert!(
        a.is_open(&ctx),
        "a lower-priority show cannot steal a user gesture"
    );
    let out = frame(&ctx, 0.4, vec![Event::PointerMoved(pos2(140., 120.))], draw);
    assert!(!a.is_visible(&ctx) && b.is_open(&ctx));
    assert!(label(&out, "First").is_none());
    assert!(label(&frame(&ctx, 0.5, vec![], draw), "Second").is_some());
    frame(&ctx, 0.6, vec![], |_| {});
    assert!(!b.is_visible(&ctx));
    frame(&ctx, 0.7, vec![Event::PointerGone], draw);
    assert!(!b.is_visible(&ctx));
}

#[test]
fn explicit_timeout_restarts_and_persistent_show_survives_until_dismissed() {
    let ctx = no_motion();
    let state = TooltipState::new(12);
    let draw = |ui: &mut Ui| {
        TooltipBox::new("Timed")
            .enabled(false)
            .state(state)
            .attach(ui, &anchor(ui, 10.));
    };
    state.show(&ctx);
    frame(&ctx, 0., vec![], draw);
    frame(&ctx, 1.49, vec![], draw);
    assert!(state.is_open(&ctx));
    state.show_for(&ctx, Duration::from_millis(400));
    frame(&ctx, 1.49, vec![], draw);
    frame(&ctx, 1.7, vec![], draw);
    assert!(state.is_open(&ctx));
    frame(&ctx, 1.91, vec![], draw);
    assert!(!state.is_visible(&ctx));
    let rich = |ui: &mut Ui| {
        RichTooltipBox::new("Held")
            .state(state)
            .attach(ui, &anchor(ui, 10.));
    };
    state.show(&ctx);
    frame(&ctx, 2., vec![], rich);
    frame(&ctx, 20., vec![], rich);
    assert!(state.is_visible(&ctx));
    state.dismiss(&ctx);
    frame(&ctx, 20.1, vec![], rich);
    assert!(!state.is_visible(&ctx));
}

#[test]
fn exit_remains_mounted_after_an_interrupted_enter_and_uses_independent_scale() {
    let ctx = Context::default();
    let state = TooltipState::new("motion");
    let draw = |ui: &mut Ui| {
        TooltipBox::new("Animated")
            .state(state)
            .attach(ui, &anchor(ui, 120.));
    };
    state.show(&ctx);
    frame(&ctx, 0., vec![], draw);
    frame(&ctx, 0.05, vec![], draw);
    let sample = || Runtime::load(&ctx, state.key(&ctx));
    let before = sample();
    assert!((before.alpha() - crate::easing::fast_out_slow_in(0.25)).abs() < 0.001);
    assert!((before.scale() - (0.9 + 0.1 * before.alpha())).abs() > 0.002);
    state.dismiss(&ctx);
    frame(&ctx, 0.05, vec![], draw);
    assert!(!state.is_open(&ctx) && state.is_visible(&ctx));
    frame(&ctx, 0.051, vec![], draw);
    assert!(
        sample().scale() > before.scale(),
        "inbound velocity was lost"
    );
    frame(&ctx, 0.20, vec![], draw);
    assert_eq!(sample().alpha(), 0.);
    frame(&ctx, 0.55, vec![], draw);
    assert!(!state.is_visible(&ctx));
}

#[test]
fn safe_bounds_drive_flipping_and_constrain_oversized_contents() {
    let ctx = no_motion();
    let safe = SafeInsets {
        left: 22.,
        top: 16.,
        right: 27.,
        bottom: 24.,
    };
    for side in [40., 520.] {
        for _ in 0..3 {
            frame(&ctx, 0., vec![], |ui| {
                let rect = TooltipBox::new("")
                    .safe_insets(safe)
                    .visible(true)
                    .inside_margin(Vec2::ZERO)
                    .attach_with(ui, &anchor(ui, 120.), |ui| {
                        ui.allocate_space(Vec2::splat(side));
                    })
                    .unwrap()
                    .response
                    .rect;
                assert!(safe.apply(ui.ctx().screen_rect()).contains_rect(rect));
                if side == 40. {
                    assert_eq!(rect.y_range(), egui::Rangef::new(62., 102.));
                }
            });
        }
    }
}

#[test]
fn pointer_exit_closes_a_nonpersistent_focused_anchor_until_a_new_trigger() {
    let ctx = no_motion();
    let state = TooltipState::new("focus");
    let draw = |ui: &mut Ui| {
        let r = anchor(ui, 32.);
        r.request_focus();
        TooltipBox::new("Help").state(state).attach(ui, &r);
    };
    frame(&ctx, 0., vec![], draw);
    frame(&ctx, 0.1, vec![Event::PointerMoved(pos2(40., 120.))], draw);
    frame(&ctx, 4., vec![], draw);
    assert!(state.is_open(&ctx));
    frame(&ctx, 4.1, vec![Event::PointerMoved(pos2(260., 20.))], draw);
    frame(&ctx, 4.2, vec![], draw);
    assert!(!state.is_visible(&ctx));
    frame(&ctx, 4.3, key(Key::F1), draw);
    assert!(state.is_visible(&ctx));
    frame(&ctx, 4.4, key(Key::BrowserBack), draw);
    assert!(!state.is_visible(&ctx));
}

#[test]
fn rich_action_runs_once_and_the_popup_keeps_inside_presses() {
    let ctx = no_motion();
    let state = TooltipState::new("interactive");
    let mut count = 0;
    let mut draw = |ui: &mut Ui| {
        RichTooltipBox::new("Supporting text")
            .title("Title")
            .action_text("Done")
            .state(state)
            .attach_with_action(ui, &anchor(ui, 120.), || count += 1);
    };
    state.show(&ctx);
    frame(&ctx, 0., vec![], &mut draw);
    let out = frame(&ctx, 0.1, vec![], &mut draw);
    let title = label(&out, "Title").unwrap();
    let done = label(&out, "Done").unwrap();
    for (i, pos) in [title, done].into_iter().enumerate() {
        let t = 0.2 + i as f64;
        frame(
            &ctx,
            t,
            vec![Event::PointerMoved(pos), pointer(pos, true)],
            &mut draw,
        );
        assert!(state.is_open(&ctx));
        frame(&ctx, t + 0.1, vec![pointer(pos, false)], &mut draw);
    }
    assert_eq!(count, 1);
    assert!(!state.is_visible(&ctx));
}

#[test]
fn a_long_touch_never_clicks_the_original_anchor_on_release() {
    let ctx = no_motion();
    let state = TooltipState::new("long");
    let pos = pos2(45., 120.);
    let touch = |phase| Event::Touch {
        device_id: TouchDeviceId(1),
        id: TouchId(9),
        phase,
        pos,
        force: None,
    };
    let draw = |ui: &mut Ui| {
        let r = TooltipBox::new("Touch")
            .state(state)
            .show(ui, |ui| anchor(ui, 32.));
        assert!(!r.clicked());
    };
    frame(&ctx, 0., vec![], draw);
    frame(
        &ctx,
        0.1,
        vec![
            touch(TouchPhase::Start),
            Event::PointerMoved(pos),
            pointer(pos, true),
        ],
        draw,
    );
    frame(&ctx, 1., vec![], draw);
    assert!(state.is_open(&ctx));
    frame(
        &ctx,
        1.1,
        vec![
            touch(TouchPhase::End),
            pointer(pos, false),
            Event::PointerGone,
        ],
        draw,
    );
    assert!(state.is_open(&ctx));
}

#[test]
fn keyboard_can_reach_custom_tooltip_controls_and_close_the_popup() {
    let ctx = no_motion();
    let state = TooltipState::new("custom keyboard action");
    let mut clicked = false;
    let mut focused = false;
    let mut draw = |ui: &mut Ui| {
        let r = anchor(ui, 120.);
        if ui.ctx().cumulative_frame_nr() == 0 {
            r.request_focus();
        }
        RichTooltipBox::new("")
            .state(state)
            .attach_with(ui, &r, |ui| {
                let action = ui.button("Continue");
                focused |= action.has_focus();
                if action.clicked() {
                    clicked = true;
                    ui.close();
                }
            });
    };
    frame(&ctx, 0., vec![], &mut draw);
    frame(&ctx, 0.1, vec![], &mut draw);
    frame(&ctx, 0.2, key(Key::Tab), &mut draw);
    frame(&ctx, 0.3, key(Key::Enter), &mut draw);
    frame(&ctx, 0.4, vec![], &mut draw);
    assert!(focused && clicked);
    assert!(!state.is_visible(&ctx));
    frame(&ctx, 0.5, vec![], |ui| {
        assert!(anchor(ui, 120.).has_focus())
    });
}

#[test]
fn a_short_plain_tooltip_shrinks_and_long_labels_ellipsize_at_two_lines() {
    for (text, lines) in [
        ("Short", 1),
        (
            "This much longer tooltip is wrapped and cut at two lines",
            2,
        ),
    ] {
        let ctx = no_motion();
        let draw = |ui: &mut Ui| {
            let rect = TooltipBox::new(text)
                .max_width(110.)
                .visible(true)
                .attach(ui, &anchor(ui, 120.))
                .unwrap();
            if lines == 1 {
                assert!(rect.width() < 110.);
            }
        };
        frame(&ctx, 0., vec![], draw);
        let out = frame(&ctx, 0.1, vec![], draw);
        let label = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text() == text => Some(&t.galley),
                _ => None,
            })
            .unwrap();
        assert_eq!(label.rows.len(), lines);
        assert_eq!(label.elided, lines == 2);
    }
}
