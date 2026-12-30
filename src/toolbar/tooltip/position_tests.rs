// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{CentralPanel, Context, Event, Frame, FullOutput, Modifiers, PointerButton, RawInput};
use std::cell::Cell;

fn context() -> Context {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    ctx
}

fn frame(
    ctx: &Context,
    width: f32,
    events: Vec<Event>,
    mut draw: impl FnMut(&mut Ui),
) -> FullOutput {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(20., 24.), vec2(width, 380.))),
        events,
        ..Default::default()
    };
    ctx.run(input, |ctx| {
        CentralPanel::default()
            .frame(Frame::NONE)
            .show(ctx, &mut draw);
    })
}

fn anchor(ui: &Ui) -> Response {
    let rect = Rect::from_min_size(pos2(80., 70.), vec2(32., 24.));
    ui.interact(rect, ui.id().with("anchor"), Sense::click())
}

#[test]
fn provider_sees_the_transformed_anchor_and_only_the_measured_size() {
    let ctx = context();
    let transform = TSTransform::new(vec2(20., 10.), 1.5);
    let mut bounds = Rect::NOTHING;
    let mut draw = |ui: &mut Ui| {
        ctx.set_transform_layer(ui.layer_id(), transform);
        let builder = UiBuilder::new().ui_stack_info(crate::menus::direction_info(true));
        ui.scope_builder(builder, |ui| {
            let anchor = anchor(ui);
            let seen = Cell::new(None);
            bounds = TooltipBox::new("")
                .visible(true)
                .caret(true)
                .spacing(7.)
                .position_provider(&|p| {
                    assert!(seen.replace(Some(p)).is_none());
                    p.anchor.right_bottom() + Vec2::splat(p.gap)
                })
                .attach_with(ui, &anchor, |ui| ui.allocate_space(vec2(100., 26.)))
                .unwrap()
                .response
                .rect;
            let p = seen.get().unwrap();
            assert_eq!(p.anchor, transform * anchor.rect);
            assert_eq!(p.window, ctx.screen_rect());
            assert!(p.rtl);
            assert_eq!(p.size, bounds.size());
            assert_eq!(bounds.min, p.anchor.right_bottom() + Vec2::splat(7.));
        });
    };
    let _ = frame(&ctx, 500., vec![], &mut draw);
    let output = frame(&ctx, 500., vec![], draw);
    let tip = output.shapes.iter().find_map(|entry| match &entry.shape {
        Shape::Vec(shapes) => match shapes.last()? {
            Shape::Path(p) if p.points.len() == 3 => Some(p.points[0]),
            _ => None,
        },
        _ => None,
    });
    // The anchor is to the left. Clamp the tip by the radius plus half its base.
    assert_eq!(tip, Some(bounds.min + vec2(20., 0.)));
}

#[test]
fn a_wrapped_tooltip_clamps_to_the_intersection_of_the_frame_and_explicit_insets() {
    let ctx = context();
    let client = crate::WindowComponentFrame {
        insets: SafeInsets {
            left: 42.,
            top: 20.,
            ..Default::default()
        },
        ..Default::default()
    };
    let safe = SafeInsets {
        left: 10.,
        top: 36.,
        right: 48.,
        bottom: 20.,
    };
    let draw = |width| {
        let mut rect = Rect::NOTHING;
        let _ = frame(&ctx, width, vec![], |ui| {
            client.scope(ui, |ui| {
                let seen = Cell::new(None);
                rect = RichTooltipBox::new(
                    "This description needs several lines inside a narrow window.",
                )
                .visible(true)
                .safe_insets(safe)
                .position_provider(&|p| {
                    seen.set(Some(p));
                    p.window.right_bottom()
                })
                .attach(ui, &anchor(ui))
                .unwrap();
                let p = seen.get().unwrap();
                let window = ctx.screen_rect();
                assert_eq!(p.window, window);
                assert_eq!(
                    p.bounds,
                    safe.apply(window).intersect(client.bounds(window))
                );
                assert_eq!(p.size, rect.size());
                assert_eq!(rect.right_bottom(), p.bounds.right_bottom());
            });
        });
        rect
    };
    let _ = draw(500.);
    let wide = draw(500.);
    let narrow = draw(238.);
    assert!(narrow.width() < wide.width() && narrow.height() > wide.height());
}

#[test]
fn unconstrained_positions_pass_through_and_nonfinite_positions_use_the_requested_side() {
    let ctx = context();
    for invalid in [false, true] {
        let _ = frame(&ctx, 500., vec![], |ui| {
            let requested = ctx.screen_rect().min - vec2(4., 6.);
            let expected = Cell::new(requested);
            let rect = TooltipBox::new("Help")
                .visible(true)
                .positioning(TooltipAnchorPosition::Right)
                .position_provider(&|p| {
                    if invalid {
                        expected.set(p.default_position());
                        pos2(f32::NAN, 0.)
                    } else {
                        requested
                    }
                })
                .attach(ui, &anchor(ui))
                .unwrap();
            assert_eq!(rect.min, expected.get());
        });
    }
}

#[test]
fn the_action_receives_clicks_at_the_provider_position() {
    let ctx = context();
    let state = TooltipState::new("custom action");
    let count = Cell::new(0);
    state.show(&ctx);
    let draw = |events| {
        frame(&ctx, 500., events, |ui| {
            RichTooltipBox::new("Details")
                .state(state)
                .action_text("Continue")
                .position_provider(&|p| p.window.right_bottom() - p.size - vec2(28., 32.))
                .attach_with_action(ui, &anchor(ui), || count.set(count.get() + 1));
        })
    };
    let _ = draw(vec![]);
    let output = draw(vec![]);
    let pos = output
        .shapes
        .iter()
        .find_map(|entry| match &entry.shape {
            Shape::Text(t) if t.galley.text() == "Continue" => {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        })
        .unwrap();
    assert!(pos.x > 300. && pos.y > 250.);
    for pressed in [true, false] {
        let _ = draw(vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                pressed,
                button: PointerButton::Primary,
                modifiers: Modifiers::NONE,
            },
        ]);
    }
    assert_eq!(count.get(), 1);
    assert!(!state.is_visible(&ctx));
}
