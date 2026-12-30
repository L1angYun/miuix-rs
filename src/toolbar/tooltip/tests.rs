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
fn a_late_wake_samples_the_actual_timeout_and_finishes_the_exit() {
    let ctx = Context::default();
    let state = TooltipState::new("timer");
    let draw = |ui: &mut Ui| {
        TooltipBox::new("Timer")
            .state(state)
            .attach(ui, &anchor(ui, 32.));
    };
    state.show_for(&ctx, Duration::from_secs(1));
    frame(&ctx, 0., vec![], draw);
    frame(&ctx, 0.7, vec![], draw);
    frame(&ctx, 1.075, vec![], draw);
    let motion = Runtime::load(&ctx, state.key(&ctx));
    assert!(!state.is_open(&ctx) && state.is_visible(&ctx));
    assert!((motion.alpha() - (1. - crate::easing::fast_out_slow_in(0.5))).abs() < 0.001);
    frame(&ctx, 1.7, vec![], draw);
    assert!(!state.is_visible(&ctx));
    state.show(&ctx);
    frame(&ctx, 2., vec![], draw);
    frame(&ctx, 6., vec![], draw);
    assert!(!state.is_visible(&ctx));
}

#[test]
fn a_fading_custom_tooltip_leaves_input_for_the_foreground() {
    let ctx = Context::default();
    ctx.options_mut(|o| o.max_passes = 1.try_into().unwrap());
    let state = TooltipState::new("covered tooltip");
    for (time, visible) in [(0., true), (0.4, true), (0.41, false)] {
        frame(&ctx, time, vec![], |ui| {
            RichTooltipBox::new("")
                .state(state)
                .visible(visible)
                .attach_with(ui, &anchor(ui, 32.), |ui| ui.button("More"));
        });
    }
    assert!(!state.is_open(&ctx) && state.is_visible(&ctx));
    let mut events = key(Key::Escape);
    events.push(Event::Ime(egui::ImeEvent::Commit("abc".into())));
    frame(&ctx, 0.45, events, |ui| {
        let trigger = anchor(ui, 32.);
        trigger.request_focus();
        ctx.input_mut(|i| i.smooth_scroll_delta = vec2(0., -8.));
        RichTooltipBox::new("")
            .state(state)
            .visible(false)
            .attach_with(ui, &trigger, |ui| {
                assert!(!ui.is_enabled());
                assert!(!ui.input_mut(crate::nav::take_discrete_back));
                ui.input(|i| {
                    assert!(i.events.is_empty() && i.raw.events.is_empty());
                    assert_eq!(i.smooth_scroll_delta, Vec2::ZERO);
                });
                ui.button("More").request_focus();
            })
            .unwrap();
        assert_eq!(ctx.memory(|m| m.focused()), Some(trigger.id));
        assert!(ctx.input_mut(crate::nav::take_discrete_back));
        ctx.input(|i| {
            assert!(i.events.iter().any(|e| matches!(e, Event::Ime(_))));
            assert_eq!(i.smooth_scroll_delta, vec2(0., -8.));
        });
    });
}

#[test]
fn fading_tooltip_keeps_paint_without_occluding_the_parent_drag_in_either_viewport() {
    use egui::ViewportId;
    let ctx = Context::default();
    ctx.set_embed_viewports(false);
    ctx.options_mut(|o| o.max_passes = 1.try_into().unwrap());
    let child = ViewportId::from_hash_of("settings");
    let state = TooltipState::new("same anchor");
    let draw = |viewport, time, visible, events| {
        let mut raw = RawInput {
            viewport_id: viewport,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(300., 200.))),
            time: Some(time),
            events,
            ..Default::default()
        };
        raw.viewports.entry(child).or_default().parent = Some(ViewportId::ROOT);
        let mut center = Pos2::ZERO;
        let mut dragged = false;
        let output = ctx.run(raw, |ctx| {
            if viewport == ViewportId::ROOT {
                ctx.show_viewport_deferred(child, Default::default(), |_, _| {});
            }
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let mut page = ui.interact(
                    ui.max_rect(),
                    ui.id().with(("page", viewport)),
                    Sense::drag(),
                );
                if visible {
                    page.request_focus();
                } else {
                    assert!(page.has_focus());
                }
                page.mark_changed();
                page.widget_info(|| WidgetInfo::labeled(WidgetType::Other, true, "Page"));
                let announcements = ctx.output(|o| o.events.clone());
                let wheel = ctx.input(|i| (i.raw_scroll_delta, i.smooth_scroll_delta));
                let popup = RichTooltipBox::new("")
                    .state(state)
                    .visible(visible)
                    .inside_margin(Vec2::ZERO)
                    .attach_with(ui, &anchor(ui, 120.), |ui| {
                        let mut row = ui.allocate_response(vec2(100., 44.), Sense::click());
                        ui.painter().rect_filled(row.rect, 0., Color32::GREEN);
                        if !visible {
                            row.request_focus();
                            row.mark_changed();
                            row.widget_info(|| {
                                WidgetInfo::labeled(WidgetType::Button, false, "Closing")
                            });
                        }
                    })
                    .unwrap();
                center = popup.response.rect.center();
                if !visible {
                    assert_eq!(ctx.memory(|m| m.focused()), Some(page.id));
                    assert!(!announcements.is_empty());
                    assert_eq!(ctx.output(|o| o.events.clone()), announcements);
                    assert_eq!(
                        ctx.input(|i| (i.raw_scroll_delta, i.smooth_scroll_delta)),
                        wheel
                    );
                    if ctx.input(|i| i.pointer.any_pressed()) {
                        assert_eq!(wheel.0, vec2(0., -8.));
                        dragged = ctx.dragged_id() == Some(page.id);
                    }
                }
            });
        });
        if !visible {
            assert!(
                output
                    .shapes
                    .iter()
                    .any(|s| matches!(&s.shape, Shape::Rect(r)
                if r.fill.g() > 0 && r.fill.r() == 0 && r.fill.b() == 0
                    && r.rect.contains(center) && s.clip_rect.contains(center)))
            );
        }
        (center, dragged)
    };
    for time in [0., 0.4] {
        draw(ViewportId::ROOT, time, true, vec![]);
        draw(child, time, true, vec![]);
    }
    let root_pos = draw(ViewportId::ROOT, 0.41, false, vec![]).0;
    let child_pos = draw(child, 0.41, false, vec![]).0;
    for (viewport, pos) in [(ViewportId::ROOT, root_pos), (child, child_pos)] {
        let events = vec![
            Event::PointerMoved(pos),
            pointer(pos, true),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0., -8.),
                modifiers: Modifiers::NONE,
            },
        ];
        assert!(draw(viewport, 0.43, false, events).1);
    }
}

#[test]
fn a_programmatic_timer_cannot_shorten_a_mouse_hover_on_the_same_anchor() {
    let ctx = no_motion();
    let state = TooltipState::new("hover priority");
    let draw = |ui: &mut Ui| {
        TooltipBox::new("Help")
            .state(state)
            .attach(ui, &anchor(ui, 32.));
    };
    frame(&ctx, 0., vec![], draw);
    frame(&ctx, 0.1, vec![Event::PointerMoved(pos2(42., 118.))], draw);
    state.show_for(&ctx, Duration::from_millis(20));
    frame(&ctx, 0.2, vec![], draw);
    frame(&ctx, 4., vec![], draw);
    assert!(state.is_open(&ctx));
    frame(&ctx, 4.1, vec![Event::PointerGone], draw);
    assert!(!state.is_visible(&ctx));
}

#[test]
fn a_consumed_side_press_does_not_dismiss_the_tooltip_as_an_outside_click() {
    let ctx = no_motion();
    let state = TooltipState::new("side");
    let draw = |ui: &mut Ui| {
        TooltipBox::new("Help")
            .persistent(true)
            .state(state)
            .attach(ui, &anchor(ui, 32.));
    };
    let side = |pressed| Event::PointerButton {
        pos: pos2(280., 170.),
        button: PointerButton::Extra1,
        pressed,
        modifiers: Modifiers::NONE,
    };
    state.show(&ctx);
    frame(&ctx, 0., vec![], draw);
    frame(&ctx, 0.1, vec![side(true)], |ui| {
        if ui.ctx().current_pass_index() == 0 {
            assert!(ui.ctx().input_mut(crate::nav::take_discrete_back));
        }
        draw(ui);
    });
    assert!(state.is_open(&ctx));
    frame(&ctx, 0.2, vec![side(false)], draw);
    frame(&ctx, 0.3, vec![side(true)], draw);
    assert!(!state.is_open(&ctx));
    assert!(ctx.input(crate::nav::pending_discrete_back).is_none());
}

#[test]
fn pointer_exit_dismisses_only_transient_tooltips_and_allows_immediate_reentry() {
    for persistent in [false, true] {
        let ctx = no_motion();
        let state = TooltipState::new("exit");
        let draw = |ui: &mut Ui| {
            TooltipBox::new("Help")
                .persistent(persistent)
                .state(state)
                .attach(ui, &anchor(ui, 32.));
        };
        let enter = || Event::PointerMoved(pos2(42., 118.));
        frame(&ctx, 0., vec![], draw);
        frame(&ctx, 0.1, vec![enter()], draw);
        assert!(state.is_open(&ctx));
        frame(&ctx, 0.2, vec![Event::PointerGone], draw);
        assert_eq!(state.is_visible(&ctx), persistent);
        frame(&ctx, 0.3, vec![enter()], draw);
        assert!(state.is_open(&ctx));
    }
}

#[test]
fn a_passive_anchor_supports_long_press_but_rejects_a_scroll_gesture() {
    for drag in [false, true] {
        let ctx = no_motion();
        let state = TooltipState::new("image");
        let rect = Rect::from_min_size(pos2(20., 110.), vec2(100., 35.));
        let pos = rect.center();
        let touch = |phase, pos| Event::Touch {
            device_id: TouchDeviceId(1),
            id: TouchId(7),
            phase,
            pos,
            force: None,
        };
        let draw = |ui: &mut Ui| {
            let anchor = ui.interact(rect, ui.id().with("image"), Sense::hover());
            TooltipBox::new("Image").state(state).attach(ui, &anchor);
        };
        frame(&ctx, 0., vec![], draw);
        frame(
            &ctx,
            0.1,
            vec![
                touch(TouchPhase::Start, pos),
                Event::PointerMoved(pos),
                pointer(pos, true),
            ],
            draw,
        );
        assert!(!state.is_visible(&ctx));
        if drag {
            let moved = pos + vec2(35., 0.);
            frame(
                &ctx,
                0.2,
                vec![touch(TouchPhase::Move, moved), Event::PointerMoved(moved)],
                draw,
            );
        }
        frame(&ctx, 1.2, vec![], draw);
        assert_eq!(state.is_open(&ctx), !drag);
        frame(
            &ctx,
            1.3,
            vec![
                touch(TouchPhase::End, pos),
                pointer(pos, false),
                Event::PointerGone,
            ],
            draw,
        );
        assert_eq!(state.is_open(&ctx), !drag);
    }
}

#[test]
fn rich_scroll_is_local_and_removed_on_dismissal_or_unmount() {
    use egui::scroll_area::State as Scroll;
    for unmount in [false, true] {
        let ctx = no_motion();
        let state = TooltipState::new("scroll");
        let draw = |ui: &mut Ui| {
            RichTooltipBox::new("")
                .state(state)
                .attach_with(ui, &anchor(ui, 120.), |ui| {
                    ui.allocate_space(vec2(140., 520.));
                });
        };
        state.show(&ctx);
        frame(&ctx, 0., vec![], draw);
        frame(&ctx, 0.1, vec![], draw);
        let id = state.key(&ctx);
        let runtime = Runtime::load(&ctx, id);
        let scroll = runtime.scroll.unwrap();
        let center = runtime.bounds.unwrap().center();
        frame(
            &ctx,
            0.2,
            vec![
                Event::PointerMoved(center),
                Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0., -40.),
                    modifiers: Modifiers::NONE,
                },
            ],
            draw,
        );
        assert!(Scroll::load(&ctx, scroll).unwrap().offset.y > 0.);
        if unmount {
            frame(&ctx, 0.3, vec![], |_| {});
        } else {
            state.dismiss(&ctx);
            frame(&ctx, 0.3, vec![], draw);
        }
        assert!(!state.is_visible(&ctx));
        assert!(ctx.data(|d| d.get_temp::<Runtime>(id)).is_none());
        assert!(Scroll::load(&ctx, scroll).is_none());
    }
}

#[test]
fn manual_passes_release_an_unmounted_owner_and_expire_unclaimed_requests() {
    let ctx = no_motion();
    let first = TooltipState::new("removed");
    let second = TooltipState::new("replacement");
    let pass = |show: Option<TooltipState>| {
        ctx.begin_pass(RawInput::default());
        CentralPanel::default().show(&ctx, |ui| {
            if let Some(state) = show {
                TooltipBox::new("Help")
                    .state(state)
                    .attach(ui, &anchor(ui, 32.));
            }
        });
        let _ = ctx.end_pass();
    };
    first.show(&ctx);
    pass(Some(first));
    assert!(first.is_open(&ctx));
    second.show(&ctx);
    pass(None);
    assert!(!first.is_visible(&ctx));
    pass(None);
    pass(Some(second));
    assert!(!second.is_visible(&ctx));
    second.show(&ctx);
    pass(Some(second));
    assert!(second.is_open(&ctx));
}

#[test]
fn a_recreated_window_accepts_show_after_closing_over_a_hovered_anchor() {
    use egui::ViewportId;
    let ctx = no_motion();
    ctx.set_embed_viewports(false);
    ctx.options_mut(|o| o.max_passes = 1.try_into().unwrap());
    let child = ViewportId::from_hash_of("settings");
    let state = TooltipState::new("help");
    let create = || {
        let _ = ctx.run(RawInput::default(), |ctx| {
            ctx.show_viewport_deferred(child, Default::default(), |_, _| {});
        });
    };
    let draw = |events, show: bool| {
        let mut raw = RawInput {
            viewport_id: child,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(300., 200.))),
            events,
            ..Default::default()
        };
        raw.viewports.entry(child).or_default().parent = Some(ViewportId::ROOT);
        ctx.run(raw, |ctx| {
            if show {
                state.show(ctx);
            }
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                TooltipBox::new("Help")
                    .state(state)
                    .attach(ui, &anchor(ui, 32.));
            });
        })
    };
    create();
    draw(vec![], false);
    draw(vec![Event::PointerMoved(pos2(42., 118.))], false);
    assert!(label(&draw(vec![], false), "Help").is_some());
    // No PointerGone or dismissal pass in the closing window.
    let _ = ctx.run(RawInput::default(), |_| {});
    assert_eq!(ctx.cumulative_pass_nr_for(child), 0);

    create();
    draw(vec![], false);
    assert!(label(&draw(vec![], false), "Help").is_none());
    // The new request lands on the same pass number as the old hover.
    draw(vec![], true);
    assert!(label(&draw(vec![], false), "Help").is_some());
}

#[test]
fn dismissing_a_focused_rich_tooltip_hands_tab_focus_back_to_the_anchor() {
    let ctx = no_motion();
    let state = TooltipState::new("keyboard dismissal");
    let draw = |ui: &mut Ui| {
        let r = anchor(ui, 120.);
        if ui.ctx().cumulative_frame_nr() == 0 {
            r.request_focus();
        }
        RichTooltipBox::new("Help")
            .state(state)
            .action_text("Continue")
            .attach(ui, &r);
    };
    frame(&ctx, 0., vec![], draw);
    frame(&ctx, 0.1, vec![], draw);
    frame(&ctx, 0.2, key(Key::Tab), draw);
    assert!(state.is_open(&ctx));
    state.dismiss(&ctx);
    frame(&ctx, 0.3, vec![], draw);
    frame(&ctx, 0.4, vec![], |ui| {
        assert!(anchor(ui, 120.).has_focus());
    });
    assert!(!state.is_visible(&ctx));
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
fn replacing_a_rich_tooltip_releases_the_first_press_over_its_old_body() {
    let ctx = no_motion();
    ctx.options_mut(|options| options.max_passes = 1.try_into().unwrap());
    let a = TooltipState::new("rich");
    let b = TooltipState::new("replacement");
    let draw = |time, replace, events| {
        let mut clicked = false;
        let out = frame(&ctx, time, events, |ui| {
            clicked |= ui
                .interact(ui.max_rect(), ui.id().with("page"), Sense::click())
                .clicked();
            RichTooltipBox::new("First")
                .state(a)
                .visible(true)
                .attach(ui, &anchor(ui, 10.));
            TooltipBox::new("Next")
                .state(b)
                .visible(replace)
                .attach(ui, &anchor(ui, 240.));
        });
        (out, clicked)
    };
    draw(0., false, vec![]);
    let pos = label(&draw(0.1, false, vec![]).0, "First").unwrap();
    let replaced = draw(0.2, true, vec![]).0;
    assert!(b.is_open(&ctx) && !a.is_visible(&ctx));
    assert!(label(&replaced, "First").is_none());
    draw(
        0.3,
        true,
        vec![Event::PointerMoved(pos), pointer(pos, true)],
    );
    assert!(draw(0.4, true, vec![pointer(pos, false)]).1);
    assert!(
        ctx.layer_transform_to_global(LayerId::new(Order::Tooltip, a.key(&ctx)))
            .is_none()
    );
}

#[test]
fn unmounting_during_entry_releases_the_tooltip_transform() {
    let ctx = Context::default();
    let state = TooltipState::new("animated");
    let layer = LayerId::new(Order::Tooltip, state.key(&ctx));
    state.show(&ctx);
    for time in [0., 0.05] {
        frame(&ctx, time, vec![], |ui| {
            RichTooltipBox::new("Help")
                .state(state)
                .attach(ui, &anchor(ui, 120.));
        });
    }
    assert!(ctx.layer_transform_to_global(layer).is_some());
    frame(&ctx, 0.1, vec![], |_| {});
    assert!(ctx.layer_transform_to_global(layer).is_none());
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
