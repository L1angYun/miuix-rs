// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{Area, LayerId, MouseWheelUnit, Order, RawInput, emath::TSTransform, pos2};

fn screen() -> Rect {
    Rect::from_min_size(Pos2::ZERO, vec2(400., 240.))
}

fn frame(ctx: &Context, time: f64, events: Vec<Event>, mut draw: impl FnMut(&Context)) {
    let _ = ctx.run(
        RawInput {
            time: Some(time),
            screen_rect: Some(screen()),
            events,
            ..Default::default()
        },
        |ctx| {
            draw(ctx);
            // A non-modal area, with no drag recognizer of its own.
            Area::new(Id::new("overlay"))
                .order(Order::Foreground)
                .movable(false)
                .fixed_pos(pos2(120., 40.))
                .default_size(vec2(100., 140.))
                .fade_in(false)
                .show(ctx, |ui| ui.set_min_size(vec2(100., 140.)));
        },
    );
}

fn button(x: f32, pressed: bool) -> Event {
    Event::PointerButton {
        pos: pos2(x, 80.),
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn overlay_owns_a_batched_down_but_cannot_steal_a_swipe_started_beside_it() {
    for (standalone, floating) in [(false, false), (false, true), (true, true)] {
        let ctx = Context::default();
        let mut nav = NavController {
            back_stack: vec![1, 2],
        };
        let mut display = NavDisplay::new("display");
        let mut swipe = NavSwipeDismiss::new("card");
        let mut run = |time, events| {
            let mut committed = false;
            frame(&ctx, time, events, |ctx| {
                if floating {
                    let layer = LayerId::new(Order::Middle, Id::new("raw-host"));
                    ctx.move_to_top(layer);
                    let ui = Ui::new(ctx.clone(), layer.id, UiBuilder::new().layer_id(layer));
                    if standalone {
                        committed |= swipe
                            .update(&ui, screen(), Some(NavSwipeDirection::LeftToRight))
                            .committed;
                    } else {
                        display.update_in(&ui, &mut nav, screen(), true);
                    }
                } else {
                    display.update(ctx, &mut nav, screen(), true);
                }
            });
            committed || nav.back_stack.len() == 1
        };
        run(0., vec![]);
        run(0.01, vec![]);
        assert_eq!(
            ctx.layer_id_at(pos2(156., 80.)),
            Some(LayerId::new(Order::Foreground, Id::new("overlay")))
        );
        assert!(!run(
            0.1,
            vec![
                button(156., true),
                Event::PointerMoved(pos2(394., 80.)),
                button(394., false),
            ]
        ));
        assert!(!run(0.2, vec![button(40., true)]));
        assert!(!run(0.3, vec![Event::PointerMoved(pos2(180., 80.))]));
        assert!(run(
            0.4,
            vec![Event::PointerMoved(pos2(386., 80.)), button(386., false),]
        ));
    }
}

#[test]
fn blocked_transition_consumes_wheel_only_inside_the_exposed_transformed_clip() {
    let ctx = Context::default();
    let mut nav = NavController::new(1);
    let mut display = NavDisplay::new("blocked");
    display.effects.block_input_during_transition = true;
    display.reconcile(&[1, 2], 0.);
    let delta = vec2(-2., -3.);
    let mut wheel = |time, x| {
        let mut result = None;
        frame(
            &ctx,
            time,
            vec![
                Event::PointerMoved(pos2(x, 80.)),
                Event::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta,
                    modifiers: Modifiers::NONE,
                },
            ],
            |ctx| {
                let layer = LayerId::new(Order::Middle, Id::new("shifted"));
                ctx.move_to_top(layer);
                ctx.set_transform_layer(layer, TSTransform::from_translation(vec2(40., 20.)));
                let mut ui = Ui::new(ctx.clone(), layer.id, UiBuilder::new().layer_id(layer));
                ui.set_clip_rect(screen().shrink(20.));
                display.update_in(&ui, &mut nav, screen(), true);
                if ctx.current_pass_index() == 0 {
                    result = Some(ctx.input(|i| {
                        assert!(i.events.iter().any(|e| matches!(e, Event::PointerMoved(_))));
                        (
                            i.raw_scroll_delta,
                            i.smooth_scroll_delta,
                            i.events
                                .iter()
                                .any(|e| matches!(e, Event::MouseWheel { .. })),
                        )
                    }));
                }
            },
        );
        result.unwrap()
    };
    let untouched = (delta, delta, true);
    wheel(0., 50.);
    wheel(0.01, 50.);
    assert_eq!(wheel(0.1, 55.), untouched);
    assert_eq!(wheel(0.12, 156.), untouched);
    assert_eq!(wheel(0.14, 270.), (Vec2::ZERO, Vec2::ZERO, false));
    assert_eq!(wheel(1., 270.), untouched);
}
