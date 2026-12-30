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
fn an_open_tooltip_tracks_live_system_bars_and_cutout_without_adding_insets() {
    let ctx = context();
    let explicit = SafeInsets {
        top: 12.,
        right: 28.,
        bottom: 20.,
        ..Default::default()
    };
    for bottom in [8, 48, 0] {
        let host = crate::WindowInsets::new([6, 32, 16, bottom], [22, 4, 12, 0]);
        let _ = frame(&ctx, 500., vec![], |ui| {
            host.scope(ui, |ui| {
                let window = ctx.screen_rect();
                let bounds = SafeInsets {
                    left: 22.,
                    top: 32.,
                    right: 28.,
                    bottom: (bottom as f32).max(20.),
                }
                .apply(window);
                let rect = TooltipBox::new("Hint")
                    .visible(true)
                    .safe_insets(explicit)
                    .position_provider(&|p| {
                        assert_eq!(p.window, window);
                        assert_eq!(p.bounds, bounds);
                        window.max
                    })
                    .attach(ui, &anchor(ui))
                    .unwrap();
                assert_eq!(rect.max, bounds.max);
            });
        });
    }
}

#[test]
fn a_resized_viewport_keeps_the_last_action_interactive_on_the_first_flipped_frame() {
    let ctx = context();
    ctx.options_mut(|o| o.max_passes = 1.try_into().unwrap());
    let draw = |size| {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(20., 24.), size)),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let anchor = ui.interact(
                    Rect::from_min_size(pos2(96., 151.), vec2(30., 24.)),
                    ui.id().with("trigger"),
                    Sense::click(),
                );
                let popup = RichTooltipBox::new("")
                    .visible(true)
                    .inside_margin(Vec2::ZERO)
                    .attach_with(ui, &anchor, |ui| {
                        // A narrow layout puts the action below the other content.
                        if ui.available_width() < 240. {
                            ui.add_space(80.);
                        }
                        ui.allocate_exact_size(vec2(80., 32.), Sense::click()).1
                    })
                    .unwrap();
                if size.x < 240. {
                    assert!(popup.response.rect.bottom() < anchor.rect.top());
                    let action = popup.inner;
                    assert!(action.interact_rect.contains(action.rect.center()));
                } else {
                    assert!(popup.response.rect.top() > anchor.rect.bottom());
                }
            });
        });
    };
    draw(vec2(500., 380.));
    draw(vec2(500., 380.));
    draw(vec2(196., 230.));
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
fn focused_ime_follows_a_transformed_tooltip_anchor_in_the_same_pass() {
    let ctx = context();
    ctx.options_mut(|o| o.max_passes = 1.try_into().unwrap());
    let editor = egui::Id::new("tooltip editor");
    let mut text = String::from("test");
    let mut draw = |offset| {
        let mut bounds = Rect::NOTHING;
        let output = frame(&ctx, 500., vec![], |ui| {
            ctx.set_transform_layer(ui.layer_id(), TSTransform::new(vec2(24., offset), 1.25));
            bounds = RichTooltipBox::new("")
                .visible(true)
                .attach_with(ui, &anchor(ui), |ui| {
                    ui.add(egui::TextEdit::singleline(&mut text).id(editor));
                })
                .unwrap()
                .response
                .rect;
        });
        (bounds, output.platform_output.ime)
    };
    draw(0.);
    draw(0.);
    ctx.memory_mut(|m| m.request_focus(editor));
    let (before, original) = draw(0.);
    let (after, moved) = draw(80.);
    let delta = after.min - before.min;
    assert_eq!(delta, vec2(0., 80.));
    let original = original.unwrap();
    let moved = moved.unwrap();
    for (old, new) in [
        (original.rect, moved.rect),
        (original.cursor_rect, moved.cursor_rect),
    ] {
        assert!((old.center() + delta - new.center()).length() < 0.01);
        assert!(after.contains(new.center()));
    }
}

#[test]
fn popup_tooltip_flips_with_live_window_edges_and_moves_the_focused_ime_in_one_pass() {
    let ctx = context();
    ctx.options_mut(|o| o.max_passes = 1.try_into().unwrap());
    let layer = LayerId::new(Order::Foreground, egui::Id::new("host layer"));
    let editor = egui::Id::new("menu editor");
    let mut text = String::from("abc");
    let mut open = true;
    let mut draw = |right| {
        let mut rect = Rect::NOTHING;
        let output = frame(&ctx, 500., vec![], |ui| {
            let mut owner =
                ui.new_child(UiBuilder::new().ui_stack_info(crate::menus::direction_info(true)));
            crate::WindowInsets::new([0; 4], [0, 0, right, 0]).scope(&mut owner, |owner| {
                crate::PopupLayout::new("host")
                    .enable_back_handler(false)
                    .show(owner, &mut open, |ui| {
                        // Forward the safe area without padding the overlay itself.
                        assert_eq!(ui.max_rect(), ctx.screen_rect());
                        let child = ui.new_child(
                            UiBuilder::new()
                                .layer_id(layer)
                                .layout(Layout::left_to_right(Align::Center)),
                        );
                        ctx.set_transform_layer(layer, TSTransform::new(vec2(20., 20.), 1.25));
                        let local = Rect::from_min_size(pos2(208., 80.), vec2(32., 24.));
                        let anchor =
                            child.interact(local, child.id().with("trigger"), Sense::click());
                        rect = RichTooltipBox::new("")
                            .visible(true)
                            .inside_margin(Vec2::ZERO)
                            .max_width(100.)
                            .positioning(TooltipAnchorPosition::Start)
                            .attach_with(&child, &anchor, |ui| {
                                ui.set_min_width(100.);
                                ui.add(egui::TextEdit::singleline(&mut text).id(editor));
                            })
                            .unwrap()
                            .response
                            .rect;
                    })
                    .unwrap();
            });
        });
        (rect, output.platform_output.ime)
    };
    draw(0);
    draw(0);
    ctx.memory_mut(|m| m.request_focus(editor));
    let (before, original) = draw(0);
    let (after, flipped) = draw(148);
    // The anchor spans x=280..320. RTL Start prefers the right, but the
    // current safe right edge at x=372 cannot accommodate the 100-point body.
    assert_eq!(before.left(), 328.);
    assert_eq!(after.right(), 272.);
    let original = original.unwrap();
    let flipped = flipped.unwrap();
    let delta = after.min - before.min;
    for (old, new) in [
        (original.rect, flipped.rect),
        (original.cursor_rect, flipped.cursor_rect),
    ] {
        assert!((old.center() + delta - new.center()).length() < 0.01);
        assert!(after.contains(new.center()));
    }
    assert_eq!(draw(0).0, before);
}

#[test]
fn nested_tooltip_retains_rtl_and_window_edges_inside_a_left_to_right_action_slot() {
    let ctx = context();
    let client = crate::WindowComponentFrame {
        insets: SafeInsets {
            left: 40.,
            bottom: 24.,
            ..Default::default()
        },
        ..Default::default()
    };
    let host = crate::WindowInsets::new([0, 16, 0, 0], [0, 0, 152, 0]);
    let seen = Cell::new(None);
    for _ in 0..3 {
        let _ = frame(&ctx, 500., vec![], |ui| {
            seen.set(None);
            let mut owner =
                ui.new_child(UiBuilder::new().ui_stack_info(crate::menus::direction_info(true)));
            host.scope(&mut owner, |ui| {
                client.scope(ui, |ui| {
                    RichTooltipBox::new("")
                        .visible(true)
                        .inside_margin(Vec2::ZERO)
                        .position_provider(&|_| pos2(180., 160.))
                        .attach_with(ui, &anchor(ui), |ui| {
                            let (_, body) = ui.allocate_space(vec2(120., 40.));
                            let slot = ui.new_child(
                                UiBuilder::new()
                                    .max_rect(body)
                                    .layout(Layout::left_to_right(Align::Center)),
                            );
                            let rect =
                                Rect::from_min_size(body.min + vec2(16., 8.), vec2(32., 24.));
                            let action =
                                slot.interact(rect, slot.id().with("action"), Sense::click());
                            TooltipBox::new("")
                                .state(TooltipState::new("child").group("nested"))
                                .visible(true)
                                .inside_margin(Vec2::ZERO)
                                .positioning(TooltipAnchorPosition::Start)
                                .position_provider(&|p| {
                                    seen.set(Some(p));
                                    p.default_position()
                                })
                                .attach_with(&slot, &action, |ui| {
                                    ui.allocate_space(vec2(60., 24.))
                                });
                        });
                })
            });
        });
    }
    let p = seen.get().unwrap();
    assert_eq!(p.anchor.min, pos2(196., 168.));
    assert_eq!(p.default_position(), pos2(236., 168.));
    assert_eq!(
        p.bounds,
        Rect::from_min_max(pos2(60., 40.), pos2(368., 380.))
    );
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

#[test]
fn closing_one_group_cannot_cover_a_sibling_at_the_measurement_origin() {
    let ctx = context();
    ctx.options_mut(|o| o.max_passes = 1.try_into().unwrap());
    let base = TooltipState::new("shared anchor");
    let states = [base.group("first"), base.group("second")];
    states[0].show(&ctx);
    states[1].show_with_priority(&ctx, TooltipPriority::PreventUserInput);
    let colors = [Color32::RED, Color32::BLUE];
    let clicked = Cell::new(None);
    let window = Rect::from_min_size(pos2(20., 24.), vec2(136., 56.));
    let draw = |rtl, events| {
        let input = RawInput {
            screen_rect: Some(window),
            events,
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let builder = UiBuilder::new().ui_stack_info(crate::menus::direction_info(rtl));
                ui.scope_builder(builder, |ui| {
                    // Both actions are inside the same anchor, so neither
                    // press should dismiss the other group as an outside tap.
                    let anchor = ui.interact(window, ui.id().with("trigger"), Sense::click());
                    for (i, state) in states.into_iter().enumerate() {
                        RichTooltipBox::new("")
                            .state(state)
                            .visible(true)
                            .inside_margin(Vec2::ZERO)
                            .position_provider(&|p| {
                                if p.rtl == (i == 0) {
                                    p.window.right_top() - vec2(p.size.x, 0.)
                                } else {
                                    p.window.min
                                }
                            })
                            .attach_with(ui, &anchor, |ui| {
                                let (rect, hit) =
                                    ui.allocate_exact_size(vec2(50., 36.), Sense::click());
                                ui.painter().rect_filled(rect, 0., colors[i]);
                                if hit.clicked() {
                                    clicked.set(Some(i));
                                    ui.close();
                                }
                            });
                    }
                });
            });
        });
        colors.map(|color| {
            output.shapes.iter().find_map(|entry| match &entry.shape {
                Shape::Rect(r) if r.fill == color => Some(r.rect.intersect(entry.clip_rect)),
                _ => None,
            })
        })
    };
    let _ = draw(true, vec![]);
    let rtl = draw(true, vec![]).map(Option::unwrap);
    let ltr = draw(false, vec![]).map(Option::unwrap);
    assert_eq!(rtl, [ltr[1], ltr[0]]);
    assert!(ltr[0].right() < ltr[1].left());
    let click = |i: usize| {
        let pos = ltr[i].center();
        let button = |pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        let _ = draw(false, vec![Event::PointerMoved(pos), button(true)]);
        let painted = draw(false, vec![button(false)]);
        assert_eq!(clicked.take(), Some(i));
        painted
    };
    assert_eq!(click(1), [Some(ltr[0]), None]);
    assert!(states[0].is_open(&ctx) && !states[1].is_visible(&ctx));
    // No idle pass before the next press over the old local measurement area.
    assert_eq!(click(0), [None, None]);
    let _ = draw(false, vec![]);
    for state in states {
        let layer = LayerId::new(Order::Tooltip, state.key(&ctx));
        assert!(ctx.layer_transform_to_global(layer).is_none());
    }
}
