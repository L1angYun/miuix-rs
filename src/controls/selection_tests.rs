// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use egui::{CentralPanel, Context, Event, Frame, Modifiers, RawInput, TouchPhase};
fn press(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}
fn run(
    ctx: &Context,
    time: f64,
    events: Vec<Event>,
    mut show: impl FnMut(&mut Ui) -> Response,
) -> (Response, Vec<Shape>) {
    let mut hit = None;
    let out = ctx.run(
        RawInput {
            time: Some(time),
            events,
            ..Default::default()
        },
        |ctx| {
            CentralPanel::default()
                .frame(Frame::NONE)
                .show(ctx, |ui| hit = Some(show(ui)));
        },
    );
    (
        hit.unwrap(),
        out.shapes.into_iter().map(|s| s.shape).collect(),
    )
}

#[test]
fn selection_haptics_follow_user_activation_once_across_layout_passes() {
    use crate::haptic::{
        HapticFeedbackType::{SegmentTick, ToggleOff, ToggleOn},
        take_haptic_events,
    };
    for widget in 0..4 {
        let ctx = Context::default();
        let draw = |time, events, mut selected, enabled, read_only, again| {
            let mut passes = 0;
            let (hit, _) = run(&ctx, time, events, |ui| {
                passes += 1;
                let hit = match (widget, read_only) {
                    (0, false) => ui.add_enabled(enabled, Switch::new(&mut selected)),
                    (0, true) => ui.add_enabled(enabled, Switch::read_only(selected)),
                    (1 | 2, false) => ui.add_enabled(
                        enabled,
                        Checkbox::new(&mut selected).indeterminate(widget == 2),
                    ),
                    (1 | 2, true) => ui.add_enabled(
                        enabled,
                        Checkbox::read_only(selected).indeterminate(widget == 2),
                    ),
                    (_, false) => ui.add_enabled(enabled, RadioButton::new(selected)),
                    (_, true) => ui.add_enabled(enabled, RadioButton::read_only(selected)),
                };
                if again && passes == 1 {
                    ui.ctx().request_discard("repeat selection layout");
                }
                hit
            });
            if again {
                assert_eq!(passes, 2);
            }
            let feedback = take_haptic_events(&ctx);
            assert!(feedback.iter().all(|event| event.source == hit.id));
            feedback.into_iter().map(|e| e.kind).collect::<Vec<_>>()
        };
        let at = pos2(13., 13.);
        let tap = || vec![Event::PointerMoved(at), press(at, true), press(at, false)];
        assert!(draw(0., vec![], false, true, false, false).is_empty());
        assert!(draw(0.1, vec![], true, true, false, false).is_empty());
        let on = if widget == 2 { SegmentTick } else { ToggleOn };
        let off = if widget == 2 { SegmentTick } else { ToggleOff };
        assert_eq!(draw(0.2, tap(), true, true, false, true), [off]);
        assert_eq!(draw(0.3, tap(), false, true, false, false), [on]);
        assert!(draw(0.4, tap(), true, false, false, false).is_empty());
        assert!(draw(0.5, tap(), true, true, true, false).is_empty());
    }
}

#[test]
fn switch_haptics_distinguish_edges_partial_releases_and_cancellation() {
    use crate::haptic::{
        HapticFeedbackType::{ToggleOff, ToggleOn},
        take_haptic_events,
    };
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let mut checked = false;
    let mut draw = |time, events| {
        run(&ctx, time, events, |ui| ui.add(Switch::new(&mut checked)));
        take_haptic_events(&ctx)
            .into_iter()
            .map(|e| e.kind)
            .collect::<Vec<_>>()
    };
    let left = pos2(14., 14.);
    let right = pos2(35., 14.);
    let middle = pos2(20., 14.);
    let down = |p| vec![Event::PointerMoved(p), press(p, true)];
    assert!(draw(0., vec![]).is_empty());
    assert!(draw(0.1, down(left)).is_empty());
    assert_eq!(draw(0.2, vec![Event::PointerMoved(right)]), [ToggleOn]);
    assert!(draw(0.3, vec![]).is_empty());
    assert!(draw(0.4, vec![press(right, false)]).is_empty());
    assert!(draw(0.5, down(right)).is_empty());
    assert!(draw(0.6, vec![Event::PointerMoved(middle)]).is_empty());
    assert_eq!(draw(0.7, vec![press(middle, false)]), [ToggleOff]);
    assert!(draw(0.8, down(left)).is_empty());
    let partial = pos2(29., 14.);
    assert!(draw(0.9, vec![Event::PointerMoved(partial)]).is_empty());
    assert!(draw(1., vec![Event::WindowFocused(false), press(partial, false)]).is_empty());
    assert!(!checked);
}

#[test]
fn switch_reports_each_edge_before_release_without_repeating_the_last_target() {
    use crate::haptic::{
        HapticFeedbackType::{ToggleOff, ToggleOn},
        take_haptic_events,
    };
    let ctx = Context::default();
    let mut checked = false;
    let mut draw = |time, events| {
        run(&ctx, time, events, |ui| ui.add(Switch::new(&mut checked)));
        let events = take_haptic_events(&ctx)
            .into_iter()
            .map(|e| e.kind)
            .collect::<Vec<_>>();
        (checked, events)
    };
    let left = pos2(14., 14.);
    let right = pos2(35., 14.);
    let partial = pos2(25., 14.);
    draw(0., vec![]);
    draw(0.1, vec![Event::PointerMoved(left), press(left, true)]);
    let packet = vec![
        Event::PointerMoved(right),
        Event::PointerMoved(left),
        Event::PointerMoved(right),
        Event::PointerMoved(partial),
        press(partial, false),
        Event::PointerMoved(left),
    ];
    assert_eq!(
        draw(0.2, packet),
        (true, vec![ToggleOn, ToggleOff, ToggleOn])
    );
    assert_eq!(draw(0.3, vec![]), (true, vec![]));
}

#[test]
fn switch_uses_reading_direction_instead_of_slot_alignment() {
    for (layout_rtl, reading, explicit, expected) in [
        (true, None, None, true),
        (true, Some(false), None, false),
        (false, Some(true), None, true),
        (true, Some(true), Some(false), false),
        (false, None, Some(true), true),
    ] {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let mut checked = false;
        let mut draw = |t, events| {
            run(&ctx, t, events, |ui| {
                let align = if layout_rtl {
                    egui::Align::Max
                } else {
                    egui::Align::Min
                };
                let mut slot = egui::UiBuilder::new().layout(egui::Layout::top_down(align));
                if let Some(rtl) = reading {
                    slot = slot.ui_stack_info(crate::menus::direction_info(rtl));
                }
                ui.scope_builder(slot, |ui| {
                    let mut switch = Switch::new(&mut checked);
                    if let Some(rtl) = explicit {
                        switch = switch.reverse_direction(rtl);
                    }
                    ui.add(switch)
                })
                .inner
            })
        };
        let (hit, shapes) = draw(0., vec![]);
        let start = hit.rect.left_center() + vec2(if expected { 35. } else { 14. }, 0.);
        let end = hit.rect.left_center() + vec2(if expected { 14. } else { 35. }, 0.);
        let thumb = |shapes: &[Shape], at| {
            shapes
                .iter()
                .any(|s| matches!(s, Shape::Circle(c) if c.center == at))
        };
        assert!(thumb(&shapes, start));
        draw(0.1, vec![Event::PointerMoved(start), press(start, true)]);
        assert!(!draw(0.2, vec![Event::PointerMoved(end)]).0.changed());
        let (hit, shapes) = draw(0.3, vec![press(end, false)]);
        assert!(hit.changed() && checked);
        assert!(thumb(&shapes, end));
    }
}

#[test]
fn read_only_controls_leave_taps_to_the_row_and_keep_enabled_paint() {
    for kind in 0..4 {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let draw = |t, events, passive, enabled| {
            let mut row_clicked = false;
            let (response, shapes) = run(&ctx, t, events, |ui| {
                let row = ui.scope_builder(egui::UiBuilder::new().sense(Sense::click()), |ui| {
                    let mut checked = true;
                    match (kind, passive) {
                        (0, true) => ui.add_enabled(enabled, Switch::read_only(true)),
                        (0, false) => ui.add_enabled(enabled, Switch::new(&mut checked)),
                        (1 | 2, true) => ui.add_enabled(
                            enabled,
                            Checkbox::read_only(true).indeterminate(kind == 2),
                        ),
                        (1 | 2, false) => ui.add_enabled(
                            enabled,
                            Checkbox::new(&mut checked).indeterminate(kind == 2),
                        ),
                        (_, true) => ui.add_enabled(enabled, RadioButton::read_only(true)),
                        (_, false) => ui.add_enabled(enabled, RadioButton::new(true)),
                    }
                });
                row_clicked |= row.response.clicked();
                row.inner
            });
            (response, row_clicked, shapes)
        };
        let (_, _, active) = draw(0., vec![], false, true);
        let (hit, _, passive) = draw(0.1, vec![], true, true);
        assert_eq!(active, passive, "kind {kind}");
        assert!(hit.enabled() && !hit.sense.is_focusable() && !hit.sense.senses_click());
        let p = if kind == 0 {
            pos2(35., 14.)
        } else {
            hit.rect.center()
        };
        draw(
            0.2,
            vec![Event::PointerMoved(p), press(p, true)],
            true,
            true,
        );
        let (hit, row, _) = draw(0.3, vec![press(p, false)], true, true);
        assert!(row, "kind {kind}");
        assert!(!hit.clicked() && !hit.changed() && !hit.has_focus());
        let (hit, _, _) = draw(0.4, vec![], true, false);
        assert!(!hit.enabled());
    }
}

#[test]
fn read_only_indicators_sink_without_consuming_the_row_press() {
    for radio in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let draw = |time, events| {
            let (hit, shapes) = run(&ctx, time, events, |ui| {
                let row = ui.scope_builder(egui::UiBuilder::new().sense(Sense::click()), |ui| {
                    if radio {
                        ui.add(RadioButton::read_only(true))
                    } else {
                        ui.add(Checkbox::read_only(true))
                    }
                });
                assert!(!row.inner.clicked() && !row.inner.has_focus());
                row.response
            });
            let path = tick_path(&shapes);
            (hit.clicked(), path[0].distance(path[1]))
        };
        let p = pos2(13., 13.);
        let down = || vec![Event::PointerMoved(p), press(p, true)];
        let (_, rest) = draw(0., vec![]);
        let (clicked, held) = draw(0.01, down());
        assert!(!clicked && (held / rest - 0.85).abs() < 0.001);
        assert_eq!(draw(0.02, vec![]), (false, held));
        assert_eq!(draw(0.03, vec![press(p, false)]), (true, rest));
        assert_eq!(draw(0.04, down()), (false, held));
        assert_eq!(draw(0.05, vec![Event::WindowFocused(false)]), (false, rest));
        assert_eq!(draw(0.06, vec![]), (false, rest));
    }
}

#[test]
fn a_control_becoming_read_only_cannot_replay_a_pending_click() {
    for kind in 0..3 {
        let ctx = Context::default();
        let mut checked = false;
        let mut draw = |time, events, interactive| {
            run(&ctx, time, events, |ui| match (kind, interactive) {
                (0, true) => ui.add(Switch::new(&mut checked)),
                (0, false) => ui.add(Switch::read_only(checked)),
                (1, true) => ui.add(Checkbox::new(&mut checked)),
                (1, false) => ui.add(Checkbox::read_only(checked)),
                (_, true) => ui.add(RadioButton::new(checked)),
                (_, false) => ui.add(RadioButton::read_only(checked)),
            })
            .0
        };
        let hit = draw(0., vec![], true);
        let p = hit.rect.center();
        hit.request_focus();
        draw(0.1, vec![Event::PointerMoved(p), press(p, true)], true);
        let passive = draw(0.2, vec![press(p, false)], false);
        assert!(!passive.clicked() && !passive.changed(), "kind {kind}");
        assert!(!passive.has_focus(), "kind {kind}");
        assert!(!checked);
    }
}

#[test]
fn only_the_twenty_point_thumb_can_begin_a_horizontal_drag() {
    for (origin, vertical) in [
        (pos2(30., 14.), false),
        (pos2(25., 14.), false),
        (pos2(14., 14.), true),
    ] {
        let ctx = Context::default();
        let mut checked = false;
        let mut draw = |t, events| run(&ctx, t, events, |ui| ui.add(Switch::new(&mut checked))).0;
        draw(0., vec![]);
        draw(0.1, vec![Event::PointerMoved(origin), press(origin, true)]);
        let end = origin + vec2(15., 0.);
        let mut moves = vec![];
        if vertical {
            moves.push(Event::PointerMoved(origin + vec2(0., 24.)));
        }
        moves.push(Event::PointerMoved(end));
        draw(0.2, moves);
        assert!(!draw(0.3, vec![press(end, false)]).changed());
        let track = pos2(32., 14.);
        assert!(
            draw(
                0.5,
                vec![
                    Event::PointerMoved(track),
                    press(track, true),
                    press(track, false)
                ]
            )
            .changed()
        );
        assert!(checked);
    }
}

#[test]
fn holding_a_switch_drag_stops_repainting_and_cancellation_returns_to_the_owner() {
    let ctx = Context::default();
    let draw = |frame: u32, events, mut checked| {
        let (hit, shapes) = run(&ctx, f64::from(frame) / 60., events, |ui| {
            ui.add(Switch::new(&mut checked))
        });
        assert!(!hit.changed());
        shapes
            .iter()
            .find_map(|s| match s {
                Shape::Circle(c) => Some(c.center),
                _ => None,
            })
            .unwrap()
    };
    let start = pos2(14., 14.);
    let held = pos2(29., 14.);
    assert_eq!(draw(0, vec![], false), start);
    draw(
        1,
        vec![Event::PointerMoved(start), press(start, true)],
        false,
    );
    assert_eq!(draw(2, vec![Event::PointerMoved(held)], false), held);
    // The spring must not retarget on each idle frame, even when the
    // controlled value changes while the pointer owns the thumb.
    for frame in 3..90 {
        assert_eq!(draw(frame, vec![], true), held);
    }
    assert!(
        !ctx.repaint_causes()
            .iter()
            .any(|cause| cause.file.ends_with("motion.rs"))
    );
    draw(90, vec![Event::WindowFocused(false)], true);
    draw(91, vec![press(held, false)], true);
    for frame in 92..150 {
        draw(frame, vec![], true);
    }
    assert_eq!(draw(150, vec![], true), pos2(35., 14.));
}

#[test]
fn cancelled_switch_does_not_commit_after_the_midpoint() {
    let start = pos2(14., 14.);
    let end = pos2(34., 14.);
    for cancel in [
        Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: egui::TouchId(8),
            phase: TouchPhase::Cancel,
            pos: end,
            force: None,
        },
        Event::WindowFocused(false),
    ] {
        let ctx = Context::default();
        let mut checked = false;
        let mut draw = |t, events| run(&ctx, t, events, |ui| ui.add(Switch::new(&mut checked))).0;
        draw(0., vec![]);
        draw(0.1, vec![Event::PointerMoved(start), press(start, true)]);
        draw(0.2, vec![Event::PointerMoved(end)]);
        assert!(!draw(0.3, vec![cancel, press(end, false)]).changed());
        assert!(!checked);
    }
}

#[test]
fn release_after_cancel_cannot_turn_a_press_into_a_click() {
    for (widget, start) in [
        (0, pos2(14., 14.)),
        (0, pos2(32., 14.)),
        (1, pos2(13., 13.)),
        (2, pos2(13., 13.)),
    ] {
        let ctx = Context::default();
        let mut checked = false;
        let mut draw = |t, events| {
            run(&ctx, t, events, |ui| match widget {
                0 => ui.add(Switch::new(&mut checked)),
                1 => ui.add(Checkbox::new(&mut checked)),
                _ => ui.add(RadioButton::new(checked)),
            })
            .0
        };
        draw(0., vec![]);
        draw(0.01, vec![Event::PointerMoved(start), press(start, true)]);
        draw(
            0.02,
            vec![Event::Touch {
                device_id: egui::TouchDeviceId(1),
                id: egui::TouchId(8),
                phase: TouchPhase::Cancel,
                pos: start,
                force: None,
            }],
        );
        let stale = draw(0.03, vec![press(start, false)]);
        assert!(!stale.clicked() && !stale.changed());
        assert!(draw(0.04, vec![press(start, true), press(start, false)]).clicked());
        assert_eq!(checked, widget != 2);
    }
}

#[test]
fn temporarily_read_only_or_disabled_controls_drop_the_original_press() {
    for widget in 0..4 {
        for disable in [false, true] {
            let ctx = Context::default();
            let mut checked = false;
            let mut draw = |time, events, interrupt| {
                run(&ctx, time, events, |ui| {
                    if disable && interrupt {
                        ui.disable();
                    }
                    let passive = !disable && interrupt;
                    match (widget, passive) {
                        (0, true) => ui.add(Switch::read_only(checked)),
                        (0, false) => ui.add(Switch::new(&mut checked)),
                        (1, true) => ui.add(Checkbox::read_only(checked)),
                        (1, false) => ui.add(Checkbox::new(&mut checked)),
                        (2, true) => ui.add(RadioButton::read_only(checked)),
                        (2, false) => ui.add(RadioButton::new(checked)),
                        _ => {
                            crate::Preference::new("Power")
                                .interactive(!passive)
                                .show(ui, |_| ())
                                .response
                        }
                    }
                })
                .0
            };
            let hit = draw(0., vec![], false);
            let at = if widget == 0 {
                pos2(14., 14.)
            } else {
                hit.rect.center()
            };
            draw(0.01, vec![Event::PointerMoved(at), press(at, true)], false);
            draw(0.02, vec![], true);
            let stale = draw(0.03, vec![press(at, false)], false);
            assert!(!stale.clicked() && !stale.changed(), "widget {widget}");
            let next = draw(0.04, vec![press(at, true), press(at, false)], false);
            assert!(next.clicked(), "widget {widget}");
        }
    }
}

#[test]
fn preference_cancel_prevents_synthetic_click_and_held_keys_activate_once() {
    for widget in 0..4 {
        let ctx = Context::default();
        let mut checked = false;
        let mut draw = |time, events| {
            run(&ctx, time, events, |ui| match widget {
                0 => ui.add(Switch::new(&mut checked)),
                1 => ui.add(Checkbox::new(&mut checked)),
                2 => ui.add(RadioButton::new(checked)),
                _ => {
                    crate::Preference::new("Power")
                        .clickable()
                        .show(ui, |_| ())
                        .response
                }
            })
            .0
        };
        let at = draw(0., vec![]).rect.center();
        draw(0.01, vec![Event::PointerMoved(at), press(at, true)]);
        draw(
            0.02,
            vec![Event::Touch {
                device_id: egui::TouchDeviceId(1),
                id: egui::TouchId(8),
                phase: TouchPhase::Cancel,
                pos: at,
                force: None,
            }],
        );
        let stale = draw(0.03, vec![press(at, false)]);
        assert!(!stale.clicked() && !stale.changed());
        stale.request_focus();
        let key = |pressed, repeat| {
            vec![Event::Key {
                key: Key::Space,
                physical_key: None,
                pressed,
                repeat,
                modifiers: Modifiers::NONE,
            }]
        };
        assert!(draw(0.04, key(true, false)).clicked());
        assert!(!draw(0.05, key(true, true)).clicked());
        assert!(!draw(0.06, key(false, false)).clicked());
        assert!(draw(0.07, key(true, false)).clicked());
        assert!(!checked);
    }
}

#[test]
fn grabbing_a_moving_thumb_starts_at_the_visible_position() {
    let ctx = Context::default();
    let mut checked = false;
    let mut draw = |t, events| run(&ctx, t, events, |ui| ui.add(Switch::new(&mut checked)));
    draw(0., vec![]);
    let origin = pos2(14., 14.);
    assert!(
        draw(
            0.01,
            vec![
                Event::PointerMoved(origin),
                press(origin, true),
                press(origin, false)
            ]
        )
        .0
        .changed()
    );
    draw(0.02, vec![press(origin, true)]);
    let end = origin - vec2(9., 0.);
    draw(0.03, vec![Event::PointerMoved(end)]);
    assert!(draw(0.04, vec![press(end, false)]).0.changed());
    assert!(!checked);
}

#[test]
fn all_selection_controls_respect_keyboard_activation_and_disabled_state() {
    for widget in 0..3 {
        for enabled in [false, true] {
            for key in [Key::Enter, Key::Space] {
                let ctx = Context::default();
                let mut checked = false;
                let mut draw = |t, events| {
                    run(&ctx, t, events, |ui| match widget {
                        0 => ui.add_enabled(enabled, Switch::new(&mut checked)),
                        1 => ui.add_enabled(enabled, Checkbox::new(&mut checked)),
                        _ => ui.add_enabled(enabled, RadioButton::new(checked)),
                    })
                    .0
                };
                draw(0., vec![]).request_focus();
                let hit = draw(
                    0.1,
                    vec![Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    }],
                );
                assert_eq!(hit.clicked(), enabled);
                assert_eq!(hit.changed(), enabled && widget != 2);
                assert_eq!(checked, enabled && widget != 2);
            }
        }
    }
}

fn tick_path(shapes: &[Shape]) -> &[Pos2] {
    shapes
        .iter()
        .find_map(|s| match s {
            Shape::Path(p) if !p.closed => Some(&p.points[..]),
            _ => None,
        })
        .unwrap()
}

#[test]
fn controlled_checkbox_preserves_the_callers_state_through_activation() {
    use crate::haptic::{HapticFeedbackType::*, take_haptic_events};
    use ToggleableState::{Indeterminate, Off, On};

    for (state, selected, kind) in [
        (Indeterminate, None, SegmentTick),
        (On, Some(true), ToggleOff),
        (Off, Some(false), ToggleOn),
    ] {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let (hit, before) = run(&ctx, 0., vec![], |ui| ui.add(Checkbox::controlled(state)));
        let p = hit.rect.center();
        let mut activated = false;
        let out = ctx.run(
            RawInput {
                time: Some(0.1),
                events: vec![Event::PointerMoved(p), press(p, true), press(p, false)],
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let response = ui.add(Checkbox::controlled(state));
                    activated |= response.clicked();
                    assert!(!response.changed());
                });
            },
        );
        assert!(activated);
        let info = out
            .platform_output
            .events
            .iter()
            .map(|e| e.widget_info())
            .find(|info| info.typ == WidgetType::Checkbox)
            .unwrap();
        assert_eq!(info.selected, selected);
        let feedback = take_haptic_events(&ctx);
        assert_eq!(feedback.len(), 1);
        assert_eq!(feedback[0].kind, kind);
        if state == Indeterminate {
            let after = out.shapes.into_iter().map(|s| s.shape).collect::<Vec<_>>();
            assert_eq!(tick_path(&before), tick_path(&after));
        }
        let (disabled, _) = run(&ctx, 0.2, vec![press(p, true), press(p, false)], |ui| {
            ui.add_enabled(false, Checkbox::controlled(state))
        });
        assert!(!disabled.clicked() && !disabled.changed());
        assert!(take_haptic_events(&ctx).is_empty());
    }
}

#[test]
fn selection_color_overrides_are_local_and_keep_the_disabled_roles() {
    let ctx = Context::default();
    Colors::fixed(false).apply(&ctx);
    ctx.style_mut(|s| s.animation_time = 0.);
    for enabled in [false, true] {
        let (_, shapes) = run(&ctx, f64::from(enabled), vec![], |ui| {
            let defaults = CheckboxColors::of(ui);
            let colors = CheckboxColors {
                checked_foreground: Color32::RED,
                checked_background: Color32::GREEN,
                disabled_checked_foreground: Color32::BLUE,
                disabled_checked_background: Color32::YELLOW,
                ..defaults
            };
            ui.add_enabled(
                enabled,
                Checkbox::read_only(false)
                    .indeterminate(true)
                    .colors(colors),
            );
            assert_eq!(CheckboxColors::of(ui), defaults);
            ui.add_enabled(
                enabled,
                RadioButton::read_only(true).colors(RadioButtonColors {
                    selected: Color32::WHITE,
                    disabled_selected: Color32::BLACK,
                }),
            )
        });
        let dots: Vec<_> = shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Circle(c) => Some(c.fill),
                _ => None,
            })
            .collect();
        let [bg, tick, radio] = if enabled {
            [Color32::GREEN, Color32::RED, Color32::WHITE]
        } else {
            [Color32::YELLOW, Color32::BLUE, Color32::BLACK]
        };
        assert_eq!(dots, [bg, tick, tick, radio, radio]);
    }
}

fn checkbox_layers(shapes: &[Shape]) -> (Color32, f32, Color32) {
    let mut circles = shapes.iter().filter_map(|s| match s {
        Shape::Circle(c) => Some(c),
        _ => None,
    });
    let body = circles.next().unwrap();
    let tint = circles.find(|c| c.radius == body.radius);
    if let Some(layer) = tint {
        assert_eq!(layer.center, body.center);
        // The indication must also tint both round caps and the inner tick.
        assert!(
            matches!(shapes.iter().rev().find(|s| matches!(s, Shape::Path(_) | Shape::Circle(_) | Shape::Mesh(_))), Some(Shape::Circle(c)) if c == layer)
        );
    }
    (
        body.fill,
        body.radius,
        tint.map_or(Color32::TRANSPARENT, |c| c.fill),
    )
}

#[test]
fn checkbox_entry_paints_a_single_translucent_capsule_even_below_one_pixel() {
    let ink = Color32::from_white_alpha(128);
    for density in [1., 2., 4.] {
        for feather in [false, true] {
            let ctx = Context::default();
            ctx.set_pixels_per_point(density);
            ctx.tessellation_options_mut(|opts| opts.feathering = feather);
            for len in [0., 0.0625, 4.] {
                let a = pos2(10., 10.);
                let b = a + vec2(len, 0.);
                let (_, shapes) = run(&ctx, 0., vec![], |ui| {
                    checkbox_line(ui.painter(), vec![a, b], Stroke::new(2_f32, ink));
                    ui.allocate_response(vec2(20., 20.), Sense::hover())
                });
                let mut marks = shapes
                    .iter()
                    .filter(|s| matches!(s, Shape::Mesh(_) | Shape::Path(_) | Shape::Circle(_)));
                let mark = marks.next().unwrap();
                assert!(marks.next().is_none());
                if len == 0. {
                    assert!(
                        matches!(mark,Shape::Circle(c) if c.center == a && c.radius == 1. && c.fill == ink)
                    );
                    continue;
                }
                let Shape::Mesh(mesh) = mark else {
                    panic!("expected one capsule")
                };
                assert!(mesh.is_valid());
                let edge = 1. + if feather { 0.5 / density } else { 0. };
                let bounds = mesh.calc_bounds();
                assert!((bounds.left() - (a.x - edge)).abs() < 1e-4);
                assert!((bounds.right() - (b.x + edge)).abs() < 1e-4);
                assert!(mesh.vertices.iter().any(|v| v.color == ink));
                assert!(
                    mesh.vertices
                        .iter()
                        .all(|v| v.color == ink || (feather && v.color == Color32::TRANSPARENT))
                );
            }
        }
    }
}

#[test]
fn checkbox_activation_samples_the_new_selection_on_the_next_composition() {
    let ctx = Context::default();
    let p = Palette::LIGHT;
    p.apply(&ctx);
    let mut checked = false;
    let mut draw = |time, events| run(&ctx, time, events, |ui| ui.add(Checkbox::new(&mut checked)));
    let (idle, shapes) = draw(0., vec![]);
    let (_, radius, _) = checkbox_layers(&shapes);
    let at = idle.rect.center();
    let (_, start) = draw(0.01, vec![Event::PointerMoved(at), press(at, true)]);
    assert_eq!(checkbox_layers(&start).1, radius);
    let (_, down) = draw(0.03, vec![]);
    let (color, smaller, tint) = checkbox_layers(&down);
    assert_eq!(color, p.unchecked);
    assert!(smaller < radius && smaller > radius * 0.85);
    assert!(tint.a() > 0);
    let (release, _) = draw(0.04, vec![press(at, false)]);
    assert!(release.changed());
    let (_, first) = draw(0.07, vec![]);
    assert_eq!(checkbox_layers(&first).0, p.unchecked);
    assert!(
        !first
            .iter()
            .any(|s| matches!(s, Shape::Path(path) if !path.closed))
    );
    let (_, early) = draw(0.11, vec![]);
    assert_eq!(tick_path(&early).len(), 2);
    let (_, middle) = draw(0.21, vec![]);
    assert_eq!(tick_path(&middle).len(), 3);
    let (_, settled) = draw(0.4, vec![]);
    assert_eq!(checkbox_layers(&settled).0, p.checked);
    assert!(checked);
}

#[test]
fn checkbox_keeps_mouse_hover_during_a_press_inside_a_scroll_owner() {
    for palette in [Palette::LIGHT, Palette::DARK] {
        let sample = |scroll: bool| {
            let ctx = Context::default();
            palette.apply(&ctx);
            let mut checked = false;
            let mut draw = |time, events| {
                let (hit, shapes) = run(&ctx, time, events, |ui| {
                    if scroll {
                        // OverscrollArea installs this drag target before its children.
                        ui.interact(ui.max_rect(), ui.id().with("scroll"), Sense::drag());
                    }
                    ui.add(Checkbox::new(&mut checked))
                });
                (hit, checkbox_layers(&shapes).2)
            };
            let at = draw(0., vec![]).0.rect.center();
            draw(0.01, vec![Event::PointerMoved(at)]);
            draw(0.03, vec![press(at, true)]);
            let (hit, pressed) = draw(0.05, vec![]);
            assert!(hit.is_pointer_button_down_on() && hit.contains_pointer());
            assert_ne!(pressed, Color32::TRANSPARENT);
            assert!(draw(0.07, vec![press(at, false)]).0.changed());
            [pressed, draw(0.12, vec![]).1, draw(0.22, vec![]).1]
        };
        assert_eq!(sample(true), sample(false));
    }
}

#[test]
fn checkbox_indication_follows_the_sink_release_hover_and_enabled_roles() {
    for p in [Palette::LIGHT, Palette::DARK] {
        let ctx = Context::default();
        p.apply(&ctx);
        ctx.style_mut(|s| s.animation_time = 0.);
        let draw = |time, events, enabled, passive| {
            let (hit, shapes) = run(&ctx, time, events, |ui| {
                let check = if passive {
                    Checkbox::read_only(true)
                } else {
                    Checkbox::controlled(ToggleableState::On)
                };
                ui.add_enabled(enabled, check)
            });
            (hit, checkbox_layers(&shapes))
        };
        let (idle, (_, radius, clear)) = draw(0., vec![], true, false);
        assert_eq!(clear, Color32::TRANSPARENT);
        let pos = idle.rect.center();
        let enter = || vec![Event::PointerMoved(pos)];
        let leave = || vec![Event::PointerMoved(idle.rect.max + Vec2::splat(20.))];
        let hover = if p.dark { 0.06 } else { 0.08 };
        let press_alpha = if p.dark { 36. / 255. } else { 20. / 255. };
        let tint = |alpha| p.on_background.gamma_multiply(alpha);
        assert_eq!(
            draw(0.01, enter(), true, false).1,
            (p.checked, radius, tint(hover))
        );
        let (_, (_, smaller, down)) = draw(0.02, vec![press(pos, true)], true, false);
        assert_eq!(smaller, radius * 0.85);
        assert_eq!(down, tint(hover + press_alpha));
        let (released, (_, restored, hold)) = draw(0.03, vec![press(pos, false)], true, false);
        assert!(released.clicked());
        assert_eq!((restored, hold), (radius, down));
        assert_eq!(
            draw(0.12, leave(), true, false).1,
            (p.checked, radius, tint(press_alpha))
        );
        assert_eq!(
            draw(0.24, vec![], true, false).1,
            (p.checked, radius, clear)
        );
        draw(0.25, enter(), true, false);
        let (disabled, layers) = draw(
            0.26,
            vec![press(pos, true), press(pos, false)],
            false,
            false,
        );
        assert!(!disabled.clicked());
        assert_eq!(layers, (p.disabled_primary, radius, clear));
        assert_eq!(draw(0.27, vec![], true, true).1, (p.checked, radius, clear));
    }
}

#[test]
fn interrupted_checkbox_sink_retargets_from_the_last_visible_sample() {
    let ctx = Context::default();
    let mut checked = false;
    let mut draw = |time, events| {
        let (hit, shapes) = run(&ctx, time, events, |ui| ui.add(Checkbox::new(&mut checked)));
        (hit.rect.center(), checkbox_layers(&shapes).1)
    };
    let (at, radius) = draw(0., vec![]);
    let dt = 1. / 60.;
    assert_eq!(
        draw(dt, vec![Event::PointerMoved(at), press(at, true)]).1,
        radius
    );
    let held = draw(2. * dt, vec![]).1;
    draw(3. * dt, vec![press(at, false)]);
    let released = draw(4. * dt, vec![]).1;
    // One interval towards 0.85, then two towards 1.0, without another
    // interval towards the pressed target on the release frame.
    let step = |t: f64| {
        let decay = 0.99 * 986.96_f64.sqrt();
        let w = (986.96 - decay * decay).sqrt();
        1. - (-decay * t).exp() * ((w * t).cos() + decay / w * (w * t).sin())
    };
    assert!((held / radius - (1. - 0.15 * step(dt) as f32)).abs() < 1e-5);
    let expected = 1. - 0.15 * (step(3. * dt) - step(2. * dt)) as f32;
    assert!((released / radius - expected).abs() < 1e-5);
}

fn single_checkbox_mesh(shapes: &[Shape]) -> &egui::Mesh {
    let mut marks = shapes
        .iter()
        .filter(|s| matches!(s, Shape::Mesh(_) | Shape::Path(_) | Shape::Circle(_)));
    assert!(matches!(marks.next(), Some(Shape::Circle(_)))); // background
    let Some(Shape::Mesh(mesh)) = marks.next() else {
        panic!("missing checkmark")
    };
    assert!(marks.next().is_none() && mesh.is_valid());
    for tri in mesh.triangles() {
        let [a, b, c] = tri.map(|i| mesh.vertices[i as usize].pos);
        assert!(
            (b - a).dot((c - a).rot90()) >= -1e-4,
            "folded triangle {tri:?}"
        );
    }
    mesh
}

#[test]
fn checkbox_exit_has_one_ink_layer_and_no_internal_feather() {
    for density in [1., 1.25, 2., 4.] {
        for feather in [false, true] {
            let ctx = Context::default();
            ctx.set_pixels_per_point(density);
            ctx.tessellation_options_mut(|o| o.feathering = feather);
            let draw = |time, on| {
                run(&ctx, time, vec![], |ui| {
                    let colors = CheckboxColors {
                        checked_foreground: Color32::WHITE,
                        unchecked_foreground: Color32::WHITE,
                        ..CheckboxColors::of(ui)
                    };
                    ui.add(Checkbox::read_only(on).colors(colors))
                })
            };
            let (_, initial) = draw(0., true);
            assert_eq!(tick_path(&initial).len(), 3);
            draw(1., false);
            let (hit, exit) = draw(1.05, false);
            let mesh = single_checkbox_mesh(&exit);
            // 50 ms into the 150 ms exit. Trim is linear over 300 ms.
            let ink = Color32::from_white_alpha(138);
            assert!(
                mesh.vertices
                    .iter()
                    .all(|v| v.color == ink || (feather && v.color == Color32::TRANSPARENT))
            );
            let size = 2. * checkbox_layers(&exit).1;
            let b = hit.rect.center() + vec2(-1.2, 3.4) * (size / 23.);
            let u = vec2(5.3, 5.5) * (size / 23.);
            let v = vec2(7.6, -9.8) * (size / 23.);
            let length = u.length() + v.length();
            let aa = if feather { 0.5 / density } else { 0. };
            let r = size * 0.045;
            let left = u.length() - length * (0.186 - 0.086 / 6.);
            let right = length * (0.803 - 0.703 / 6.) - u.length();
            // Every transparent vertex must be on the outside contour,
            // including the two arcs, the inside corner and the round join.
            for vertex in mesh
                .vertices
                .iter()
                .filter(|p| p.color == Color32::TRANSPARENT)
            {
                let offset = vertex.pos - b;
                let distance = |axis: Vec2, extent: f32| {
                    (offset - axis * offset.dot(axis).clamp(0., extent)).length()
                };
                let d = distance(-u.normalized(), left).min(distance(v.normalized(), right));
                assert!((d - r - aa).abs() < 1e-4);
            }
            for (axis, extent) in [
                (-u.normalized(), left),
                (v.normalized(), right),
                (-(u.normalized() + v.normalized()).rot90().normalized(), 0.),
            ] {
                let support = |solid: bool| {
                    mesh.vertices
                        .iter()
                        .filter(|p| !solid || p.color == ink)
                        .map(|p| (p.pos - b).dot(axis))
                        .fold(f32::NEG_INFINITY, f32::max)
                };
                assert!((support(true) - extent - (r - aa)).abs() < 1e-4);
                assert!((support(false) - extent - (r + aa)).abs() < 1e-4);
            }
            assert!(
                single_checkbox_mesh(&draw(1.125, false).1)
                    .vertices
                    .iter()
                    .any(|v| v.color.a() == 4)
            );
        }
    }
}

#[test]
fn checkbox_trim_roundoff_cannot_extrude_a_reversed_arm() {
    let ctx = Context::default();
    ctx.set_pixels_per_point(2.);
    let a = pos2(749.9803, 117.54205);
    let b = pos2(753.6435, 121.343475);
    // One x ulp back and three y ulps up at the 74.973 ms trim.
    let c = pos2(b.x.next_down(), b.y.next_down().next_down().next_down());
    let (_, shapes) = run(&ctx, 0., vec![], |ui| {
        let ink = Color32::from_white_alpha(254);
        checkbox_line(ui.painter(), vec![a, b, c], Stroke::new(2.34_f32, ink));
        ui.allocate_response(vec2(800., 140.), Sense::hover())
    });
    let bounds = shapes
        .iter()
        .find_map(|shape| match shape {
            Shape::Mesh(mesh) => Some(mesh.calc_bounds()),
            _ => None,
        })
        .unwrap();
    let margin = 1.17 + 0.25 + 1e-4;
    assert!(bounds.right() <= b.x + margin && bounds.bottom() <= b.y + margin);
}

#[test]
fn translucent_checkbox_clips_the_short_arm_when_the_trim_crosses_the_elbow() {
    let ctx = Context::default();
    let ink = Color32::from_white_alpha(128);
    let draw = |time, on| {
        run(&ctx, time, vec![], |ui| {
            let colors = CheckboxColors {
                checked_foreground: ink,
                unchecked_foreground: ink,
                ..CheckboxColors::of(ui)
            };
            ui.add(Checkbox::read_only(on).colors(colors))
        })
        .1
    };
    draw(0., false);
    draw(1., true);
    for time in [1.076, 1.09, 1.1, 1.3] {
        let shapes = draw(time, true);
        let mesh = single_checkbox_mesh(&shapes);
        assert!(mesh.vertices.iter().any(|v| v.color == ink));
    }
}

#[test]
fn independent_trims_extend_once_then_retract_without_a_second_overshoot() {
    let ctx = Context::default();
    let draw = |time, mut on| run(&ctx, time, vec![], |ui| ui.add(Checkbox::new(&mut on))).1;
    draw(0., false);
    draw(1., true);
    let peak = draw(1.2, true);
    let settled = draw(1.3, true);
    let leaving = draw(1.4, false);
    let retract = draw(1.45, false);
    let last_x = |shape: &[Shape]| tick_path(shape).last().unwrap().x;
    assert!(last_x(&peak) > last_x(&settled));
    assert_eq!(tick_path(&peak)[0], tick_path(&settled)[0]);
    assert_eq!(tick_path(&settled), tick_path(&leaving));
    let bounds = single_checkbox_mesh(&retract).calc_bounds();
    let mut caps = settled.iter().filter_map(|s| match s {
        Shape::Circle(c) if c.radius < 3. => Some(c),
        _ => None,
    });
    let first = caps.next().unwrap();
    let last = caps.next().unwrap();
    assert!(bounds.left() + first.radius + 0.5 < first.center.x);
    assert!(bounds.right() - last.radius - 0.5 < last.center.x);
    let hidden = draw(1.55, false);
    assert!(
        !hidden
            .iter()
            .any(|s| matches!(s, Shape::Mesh(_)) || matches!(s,Shape::Path(p) if !p.closed))
    );
}

#[test]
fn mixed_checkbox_enters_in_200_ms_and_leaves_in_150_ms() {
    let ctx = Context::default();
    let draw = |time, mixed| {
        let mut checked = true;
        run(&ctx, time, vec![], |ui| {
            ui.add(Checkbox::new(&mut checked).indeterminate(mixed))
        })
        .1
    };
    let normal = draw(0., false);
    draw(1., true);
    let partial = draw(1.15, true);
    assert!(tick_path(&partial).iter().any(|p| p.y != 13.));
    let mixed = draw(1.2, true);
    assert!(tick_path(&mixed).iter().all(|p| p.y == 13.));
    draw(1.3, false);
    assert_eq!(tick_path(&normal), tick_path(&draw(1.45, false)));
}

#[test]
fn switch_colors_are_local_and_follow_commit_instead_of_drag_position() {
    let ctx = Context::default();
    Palette::LIGHT.apply(&ctx);
    ctx.style_mut(|s| s.animation_time = 0.);
    let colors = SwitchColors {
        checked_track: Color32::RED,
        unchecked_track: Color32::BLUE,
        disabled_checked_track: Color32::GREEN,
        disabled_unchecked_track: Color32::YELLOW,
        checked_thumb: Color32::WHITE,
        unchecked_thumb: Color32::BLACK,
        disabled_checked_thumb: Color32::from_gray(128),
        disabled_unchecked_thumb: Color32::from_gray(64),
    };
    let mut frame = 0;
    let mut draw = |events, enabled, passive, mut checked| {
        frame += 1;
        let (hit, shapes) = run(&ctx, f64::from(frame) / 60., events, |ui| {
            let switch = if passive {
                Switch::read_only(checked)
            } else {
                Switch::new(&mut checked)
            };
            let hit = ui.add_enabled(enabled, switch.colors(colors));
            assert_eq!(
                SwitchColors::of(ui),
                SwitchColors::from_palette(Palette::LIGHT)
            );
            hit
        });
        (hit.changed(), switch_fills(&shapes))
    };
    for passive in [true, false] {
        for (enabled, checked, expected) in [
            (false, false, [Color32::YELLOW, Color32::from_gray(64)]),
            (false, true, [Color32::GREEN, Color32::from_gray(128)]),
            (true, true, [Color32::RED, Color32::WHITE]),
            (true, false, [Color32::BLUE, Color32::BLACK]),
        ] {
            assert_eq!(draw(vec![], enabled, passive, checked), (false, expected));
        }
    }
    let start = pos2(14., 14.);
    let end = pos2(35., 14.);
    draw(
        vec![Event::PointerMoved(start), press(start, true)],
        true,
        false,
        false,
    );
    assert_eq!(
        draw(vec![Event::PointerMoved(end)], true, false, false),
        (false, [Color32::BLUE, Color32::BLACK])
    );
    assert_eq!(
        draw(vec![press(end, false)], true, false, false),
        (true, [Color32::RED, Color32::WHITE])
    );
}

fn switch_mesh(shapes: &[Shape]) -> Option<&egui::Mesh> {
    shapes.iter().find_map(|shape| match shape {
        Shape::Mesh(mesh) => Some(mesh.as_ref()),
        _ => None,
    })
}

// Read the two actual edge passes, independent of vertex placement.
fn switch_edge_colors(mesh: &egui::Mesh) -> (Color32, Color32) {
    let mut fringe = mesh.indices.as_chunks::<3>().0.iter().filter_map(|t| {
        let colors = t.map(|i| mesh.vertices[i as usize].color);
        if !colors.contains(&Color32::TRANSPARENT) {
            return None;
        }
        colors.into_iter().find(|c| *c != Color32::TRANSPARENT)
    });
    let base = fringe.next().unwrap();
    let tint = fringe.find(|c| *c != base).unwrap();
    (base, tint)
}

fn switch_fills(shapes: &[Shape]) -> [Color32; 2] {
    // The indication, if present, sits between the track and the thumb.
    let mut layers = shapes.iter();
    let bg = layers
        .find_map(|s| match s {
            Shape::Path(p) if p.closed => Some(p.fill),
            Shape::Mesh(m) => Some(switch_edge_colors(m).0),
            Shape::Circle(c) => Some(c.fill),
            _ => None,
        })
        .unwrap();
    let fg = layers
        .find_map(|s| match s {
            Shape::Circle(c) => Some(c.fill),
            _ => None,
        })
        .unwrap();
    [bg, fg]
}

fn switch_paint(shapes: &[Shape]) -> (Color32, Color32, f32, f32) {
    let mut layers = shapes.iter().filter_map(|s| match s {
        Shape::Path(path) if path.closed => Some(path),
        _ => None,
    });
    let (track, tint) = if let Some(mesh) = switch_mesh(shapes) {
        switch_edge_colors(mesh)
    } else {
        let track = layers.next().unwrap();
        let tint = layers.next().map_or(Color32::TRANSPARENT, |overlay| {
            assert_eq!(overlay.points, track.points);
            overlay.fill
        });
        (track.fill, tint)
    };
    assert!(layers.next().is_none());
    let thumb = shapes
        .iter()
        .find_map(|s| match s {
            Shape::Circle(c) => Some(c),
            _ => None,
        })
        .unwrap();
    (track, tint, thumb.center.x, thumb.radius)
}

// Compare ordered triangles, including transparent endpoints, against
// tessellating the two original layers independently.
fn assert_switch_fringe(
    mesh: &egui::Mesh,
    points: &[Pos2],
    feather: f32,
    base: Color32,
    tint: Color32,
) {
    let mut path = egui::epaint::tessellator::Path::default();
    path.add_line_loop(points);
    let mut reference = egui::Mesh::default();
    path.fill(feather, base, &mut reference);
    path.fill(feather, tint, &mut reference);
    let fringe = |m: &egui::Mesh| {
        m.indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| t.map(|i| m.vertices[i as usize]))
            .filter(|tri| tri.iter().any(|v| v.color == Color32::TRANSPARENT))
            .collect::<Vec<_>>()
    };
    assert!(mesh.is_valid());
    assert_eq!(fringe(mesh), fringe(&reference));
    assert_eq!(mesh.vertices.len(), reference.vertices.len());
    assert_eq!(
        reference.indices.len() - mesh.indices.len(),
        3 * (points.len() - 2)
    );
}

#[test]
fn switch_track_rounds_only_the_opaque_interior() {
    let ctx = Context::default();
    for density in [1., 1.25, 1.75, 2.] {
        ctx.set_pixels_per_point(density);
        for (base, tint, center) in [
            (
                Color32::from_gray(80),
                Color32::from_white_alpha(11),
                Color32::from_gray(87),
            ),
            (
                Color32::from_rgb(55, 114, 208),
                Color32::from_white_alpha(14),
                Color32::from_rgb(65, 121, 210),
            ),
            (
                Color32::from_rgb(52, 130, 255),
                Color32::from_black_alpha(20),
                Color32::from_rgb(47, 119, 235),
            ),
        ] {
            let (hit, shapes) = run(&ctx, 0., vec![], |ui| {
                let (rect, hit) = ui.allocate_exact_size(vec2(49., 28.), Sense::hover());
                selection::paint_switch_track(ui, rect, base, tint, true);
                hit
            });
            let mesh = switch_mesh(&shapes).unwrap();
            let points = Squircle::default().points(hit.rect, 14.);
            assert_switch_fringe(mesh, &points, 1. / ctx.pixels_per_point(), base, tint);
            let mut count = 0;
            for tri in mesh.indices.as_chunks::<3>().0 {
                let colors = tri.map(|i| mesh.vertices[i as usize].color);
                if !colors.contains(&Color32::TRANSPARENT) {
                    assert_eq!(colors, [center; 3]);
                    count += 1;
                }
            }
            assert_eq!(count, points.len() - 2);
        }
    }
}

#[test]
fn switch_track_reuses_storage_without_recoloring_retained_shapes() {
    let ctx = Context::default();
    let draw = |ctx: &Context, time, base, tint| {
        run(ctx, time, vec![], |ui| {
            let (rect, hit) = ui.allocate_exact_size(vec2(49., 28.), Sense::hover());
            selection::paint_switch_track(ui, rect, base, tint, true);
            hit
        })
        .1
    };
    let off = Color32::from_gray(80);
    let on = Color32::from_rgb(39, 122, 247);
    let hover = Color32::from_white_alpha(14);
    let press = Color32::from_black_alpha(20);
    let first = draw(&ctx, 0., off, hover);
    let held = draw(&ctx, 0.1, off, hover);
    let retained = switch_mesh(&first).unwrap();
    assert!(std::ptr::eq(retained, switch_mesh(&held).unwrap()));

    // An outstanding snapshot forces a copy. Compare the complete retinted
    // mesh (including all transparent endpoints) with a cold construction.
    let changed = draw(&ctx, 0.2, on, press);
    let mesh = switch_mesh(&changed).unwrap();
    assert_eq!(switch_edge_colors(retained), (off, hover));
    assert!(!std::ptr::eq(retained, mesh));
    assert_eq!(
        mesh,
        switch_mesh(&draw(&Context::default(), 0., on, press)).unwrap()
    );
    let buffers = (mesh.vertices.as_ptr(), mesh.indices.as_ptr());
    drop(changed);

    // Once submitted shapes are released, an animated tint reuses both buffers.
    let next = draw(&ctx, 0.3, on, hover);
    let mesh = switch_mesh(&next).unwrap();
    assert_eq!(buffers, (mesh.vertices.as_ptr(), mesh.indices.as_ptr()));
    assert_eq!(
        mesh,
        switch_mesh(&draw(&Context::default(), 0., on, hover)).unwrap()
    );
}

#[test]
fn switch_track_skips_empty_clips_and_expires_after_an_unused_frame() {
    let ctx = Context::default();
    let draw = |time, clip, rect| {
        run(&ctx, time, vec![], |ui| {
            let (_, hit) = ui.allocate_exact_size(vec2(49., 28.), Sense::hover());
            ui.set_clip_rect(clip);
            selection::paint_switch_track(
                ui,
                rect,
                Color32::from_gray(80),
                Color32::from_white_alpha(14),
                true,
            );
            hit
        })
        .1
    };
    let rect = Rect::from_min_size(pos2(20., 20.), vec2(49., 28.));
    let full = Rect::from_min_size(Pos2::ZERO, Vec2::splat(100.));
    let first = draw(0., full, rect);
    let empty = Rect::from_min_size(pos2(30., 25.), vec2(0., 10.));
    assert!(switch_mesh(&draw(0.1, empty, rect)).is_none());
    let again = draw(0.2, full, rect);
    let old = switch_mesh(&first).unwrap();
    let new = switch_mesh(&again).unwrap();
    assert_eq!(old, new);
    assert!(!std::ptr::eq(old, new));
    let moved = rect.translate(vec2(0.25, 1.5));
    let partial = draw(0.3, full.shrink(30.), moved);
    assert_switch_fringe(
        switch_mesh(&partial).unwrap(),
        &Squircle::default().points(moved, 14.),
        1.,
        Color32::from_gray(80),
        Color32::from_white_alpha(14),
    );
    assert!(switch_mesh(&draw(0.4, full.translate(vec2(100., 0.)), rect)).is_none());
}

#[test]
fn switch_edge_colors_survive_reordered_vertices_and_varying_indication_alpha() {
    let rect = Rect::from_min_size(pos2(3.5, 1.75), vec2(49., 28.));
    let points = Squircle::default().points(rect, 14.);
    let mut path = egui::epaint::tessellator::Path::default();
    path.add_line_loop(&points);
    let mut mesh = egui::Mesh::default();
    let feather = 1. / 1.75;
    path.fill(feather, Color32::WHITE, &mut mesh);

    // Renumber the same geometry so an index's parity conveys no coverage.
    let n = mesh.vertices.len() as u32;
    mesh.vertices.swap(0, 1);
    for index in &mut mesh.indices {
        if *index < 2 {
            *index = 1 - *index;
        }
    }
    for tint in [
        Color32::from_white_alpha(1),
        Color32::from_white_alpha(14),
        Color32::from_black_alpha(20),
    ] {
        let base = Color32::from_rgb(55, 114, 208);
        let split = selection::split_switch_fringe(mesh.clone(), base, tint).unwrap();
        assert_eq!(switch_edge_colors(&split), (base, tint));
        assert_switch_fringe(&split, &points, feather, base, tint);
    }

    let unsupported =
        |mesh| selection::split_switch_fringe(mesh, Color32::BLACK, Color32::WHITE).is_none();
    assert!(unsupported(egui::Mesh::default()));
    let mut oversized = mesh.clone();
    oversized.vertices.resize(129, mesh.vertices[0]);
    assert!(unsupported(oversized));
    let mut corrupt = mesh.clone();
    corrupt.indices[0] = n;
    assert!(unsupported(corrupt));
    mesh.vertices[0].color = Color32::from_white_alpha(128);
    assert!(unsupported(mesh));
}

#[test]
fn switch_hover_without_feathering_paints_one_opaque_track() {
    let ctx = Context::default();
    Palette::DARK.apply(&ctx);
    ctx.style_mut(|style| style.animation_time = 0.);
    ctx.tessellation_options_mut(|opts| opts.feathering = false);
    let mut checked = false;
    let mut draw = |time, events| run(&ctx, time, events, |ui| ui.add(Switch::new(&mut checked)));
    let point = draw(0., vec![]).0.rect.center();
    let (_, shapes) = draw(0.1, vec![Event::PointerMoved(point)]);
    let tracks = shapes
        .iter()
        .filter_map(|shape| match shape {
            Shape::Path(path) if path.closed => Some(path.fill),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(tracks, [Color32::from_gray(89)]);
}

#[test]
fn switch_track_preserves_translucency_and_explicit_colors() {
    let ctx = Context::default();
    let off = Color32::from_gray(80);
    let hover = Color32::from_white_alpha(14);
    for (base, tint, default_track, opacity) in [
        (Color32::TRANSPARENT, Color32::TRANSPARENT, true, 1.),
        (Color32::TRANSPARENT, hover, true, 1.),
        (off, Color32::TRANSPARENT, true, 1.),
        (
            off,
            Color32::from_rgba_premultiplied(12, 12, 12, 0),
            true,
            1.,
        ),
        (Color32::from_white_alpha(125), hover, true, 1.),
        (off, hover, true, 0.5),
        (off, hover, false, 1.),
        (
            off,
            Color32::from_rgba_premultiplied(3, 6, 12, 15),
            true,
            1.,
        ),
    ] {
        let draw = |old| {
            run(&ctx, 0., vec![], |ui| {
                ui.set_opacity(opacity);
                let (rect, hit) = ui.allocate_exact_size(vec2(49., 28.), Sense::hover());
                if old {
                    Squircle::of(ui).fill_with_overlay(ui.painter(), rect, 14., base, tint);
                } else {
                    selection::paint_switch_track(ui, rect, base, tint, default_track);
                }
                hit
            })
            .1
        };
        let shapes = draw(false);
        assert!(switch_mesh(&shapes).is_none());
        assert_eq!(shapes, draw(true));
    }
}

#[test]
fn changing_corners_mid_press_keeps_the_switch_tint_thumb_and_click_timeline() {
    let sequence = |animated: bool, change: bool| {
        let ctx = Context::default();
        Palette::LIGHT.apply(&ctx);
        if !animated {
            ctx.style_mut(|style| style.animation_time = 0.);
        }
        let mut checked = false;
        let mut point = Pos2::ZERO;
        let mut samples = Vec::new();
        for frame in 0..9 {
            let events = match frame {
                1 => vec![Event::PointerMoved(point)],
                2 => vec![press(point, true)],
                4 => vec![press(point, false)],
                _ => vec![],
            };
            let smooth = !change || !(3..=5).contains(&frame);
            let (hit, shapes) = run(&ctx, f64::from(frame) / 60., events, |ui| {
                Squircle::new(smooth)
                    .scope(ui, |ui| ui.add(Switch::new(&mut checked)))
                    .inner
            });
            point = hit.rect.center();
            let expected = crate::geometry::squircle_points_with_extension(
                hit.rect,
                14.,
                if smooth {
                    crate::geometry::DEFAULT_EXTENSION
                } else {
                    1.
                },
            );
            let paint = switch_paint(&shapes);
            if let Some(mesh) = switch_mesh(&shapes) {
                assert_switch_fringe(mesh, &expected, 1., paint.0, paint.1);
            } else {
                assert!(
                    shapes
                        .iter()
                        .any(|s| matches!(s, Shape::Path(p) if p.points == expected))
                );
            }
            if frame == 3 {
                assert!(paint.1.a() > 0);
            }
            assert_eq!(hit.changed(), frame == 4);
            samples.push((hit.id, checked, paint));
        }
        samples
    };
    for animated in [true, false] {
        assert_eq!(sequence(animated, false), sequence(animated, true));
    }
}

#[test]
fn switch_interactions_and_committed_selection_start_at_zero_play_time() {
    for p in [Palette::LIGHT, Palette::DARK] {
        let ctx = Context::default();
        p.apply(&ctx);
        let mut checked = false;
        let mut draw = |frame: u32, events| {
            let (hit, shapes) = run(&ctx, f64::from(frame) / 60., events, |ui| {
                ui.add(Switch::new(&mut checked))
            });
            (hit, switch_paint(&shapes))
        };
        let (idle, (_, _, left, radius)) = draw(0, vec![]);
        let pos = idle.rect.center();
        draw(1, vec![Event::PointerMoved(pos)]);
        let (_, (_, _, _, first)) = draw(2, vec![press(pos, true)]);
        assert_eq!(first, radius);
        let (_, (track, tint, _, expanded)) = draw(3, vec![]);
        assert_eq!(track, p.unchecked);
        assert!(expanded > radius && expanded < radius * 1.127);
        assert!(tint.a() > 0);
        let (release, (_, _, x, _)) = draw(4, vec![press(pos, false)]);
        assert!(release.changed());
        assert_eq!(x, left);
        let (_, (track, _, x, _)) = draw(5, vec![]);
        assert_eq!((track, x), (p.unchecked, left));
        let (_, (track, _, x, _)) = draw(6, vec![]);
        assert!(x > left && x < left + 21.);
        assert_ne!(track, p.unchecked);
        assert_ne!(track, p.checked);
        for frame in 7..70 {
            draw(frame, vec![]);
        }
        let (_, (track, tint, x, _)) = draw(70, vec![]);
        assert_eq!(track, p.checked);
        assert_eq!(x, left + 21.);
        assert_eq!(
            tint,
            p.on_background
                .gamma_multiply(if p.dark { 0.06 } else { 0.08 })
        );
        draw(71, vec![Event::PointerGone]);
        for frame in 72..130 {
            draw(frame, vec![]);
        }
        let (_, (track, tint, _, rest)) = draw(130, vec![]);
        assert_eq!(
            (track, tint, rest),
            (p.checked, Color32::TRANSPARENT, radius)
        );
    }
}

#[test]
fn switch_track_press_in_a_scroll_parent_keeps_the_same_hover_and_release_spring() {
    for palette in [Palette::LIGHT, Palette::DARK] {
        let sequence = |scroll_parent: bool| {
            let ctx = Context::default();
            palette.apply(&ctx);
            let mut checked = false;
            let mut draw = |frame: u32, events| {
                let (hit, shapes) = run(&ctx, f64::from(frame) / 60., events, |ui| {
                    if scroll_parent {
                        // ScrollArea registers a drag-only region behind the controls.
                        let _ = ui.interact(ui.max_rect(), ui.id().with("scroll"), Sense::drag());
                    }
                    ui.add(Switch::new(&mut checked))
                });
                (hit, switch_paint(&shapes))
            };
            // Click the exposed track, well outside the draggable thumb.
            let pos = draw(0, vec![]).0.rect.right_center() - vec2(10., 0.);
            draw(1, vec![Event::PointerMoved(pos)]);
            let (down, _) = draw(2, vec![press(pos, true)]);
            assert!(down.is_pointer_button_down_on() && down.contains_pointer());
            let (_, pressed) = draw(3, vec![]);
            assert!(pressed.1.a() > 0);
            assert!(draw(4, vec![press(pos, false)]).0.changed());
            let mut samples = vec![pressed];
            for frame in 5..=14 {
                samples.push(draw(frame, vec![]).1);
            }
            samples
        };
        assert_eq!(sequence(true), sequence(false));
    }
}

#[test]
fn switch_drag_cancels_press_velocity_and_animates_the_committed_track() {
    for palette in [Palette::LIGHT, Palette::DARK] {
        let ctx = Context::default();
        palette.apply(&ctx);
        let mut checked = false;
        let mut frame = 0;
        let mut draw = |events| {
            frame += 1;
            let (hit, shapes) = run(&ctx, f64::from(frame) / 60., events, |ui| {
                ui.add(Switch::new(&mut checked))
            });
            let (track, tint, _, _) = switch_paint(&shapes);
            (hit.changed(), track, tint)
        };
        let start = pos2(14., 14.);
        let end = start + vec2(14., 0.);
        let hover = palette
            .on_background
            .gamma_multiply(crate::MiuixIndication::from_palette(palette).hover_alpha);
        draw(vec![]);
        draw(vec![Event::PointerMoved(start)]);
        draw(vec![press(start, true)]);
        let pressed = draw(vec![]).2;
        assert!((1..hover.a()).contains(&pressed.a()));

        // A small mouse movement takes ownership before the press reaches
        // the hover level. Its exit spring must approach hover from below.
        let moved = Event::PointerMoved(start + vec2(2., 0.));
        assert_eq!(draw(vec![moved]), (false, palette.unchecked, pressed));
        let mut last = pressed.a();
        for _ in 0..16 {
            let (changed, track, tint) = draw(vec![]);
            assert!(!changed && track == palette.unchecked);
            assert!((last..=hover.a()).contains(&tint.a()));
            last = tint.a();
        }
        assert_eq!(last, hover.a());
        assert_eq!(
            draw(vec![Event::PointerMoved(end)]),
            (false, palette.unchecked, hover)
        );
        assert_eq!(
            draw(vec![press(end, false)]),
            (true, palette.unchecked, hover)
        );
        // The newly composed color starts at zero play time, just like a tap.
        assert_eq!(draw(vec![]), (false, palette.unchecked, hover));
        let track = draw(vec![]).1;
        assert_ne!(track, palette.unchecked);
        assert_ne!(track, palette.checked);
    }
}

#[test]
fn switch_drag_starts_custom_thumb_and_track_colors_on_the_same_frame() {
    let ctx = Context::default();
    let mut checked = false;
    let colors = SwitchColors {
        unchecked_thumb: Color32::WHITE,
        checked_thumb: Color32::BLACK,
        ..SwitchColors::from_palette(Palette::LIGHT)
    };
    let mut draw = |frame: u32, events| {
        let (_, shapes) = run(&ctx, f64::from(frame) / 60., events, |ui| {
            ui.add(Switch::new(&mut checked).colors(colors))
        });
        switch_fills(&shapes)
    };
    let start = pos2(14., 14.);
    let end = pos2(28., 14.);
    let idle = draw(0, vec![]);
    draw(1, vec![Event::PointerMoved(start)]);
    draw(2, vec![press(start, true)]);
    assert_eq!(draw(3, vec![Event::PointerMoved(end)]), idle);
    assert_eq!(draw(4, vec![press(end, false)]), idle);
    assert_eq!(draw(5, vec![]), idle);
    let next = draw(6, vec![]);
    assert_ne!(next[0], idle[0]);
    assert_ne!(next[1], idle[1]);
}

#[test]
fn switch_mouse_overdrag_returns_to_either_side_of_the_midpoint() {
    // controls.py --boundary: physical offsets from the idle thumb center.
    // The two drags differ only at the last move and release, one pixel apart.
    const SCALE: f32 = 1.75;
    for (stop, early, middle, settled) in [(18., 15., 1., 0.), (19., 21., 35., 37.)] {
        let ctx = Context::default();
        ctx.set_pixels_per_point(SCALE);
        let mut checked = false;
        let point = |dx: f32| pos2((24. + dx) / SCALE, 14.);
        for frame in 0..=72 {
            let events = match frame {
                6 => vec![Event::PointerMoved(point(0.))],
                7 => vec![press(point(0.), true)],
                9 => vec![Event::PointerMoved(point(4.))],
                12 => vec![Event::PointerMoved(point(16.))],
                15 => vec![Event::PointerMoved(point(53.))],
                18 => vec![Event::PointerMoved(point(46.))],
                21 => vec![Event::PointerMoved(point(stop))],
                24 => vec![press(point(stop), false)],
                _ => vec![],
            };
            let (hit, shapes) = run(&ctx, f64::from(frame) / 60., events, |ui| {
                ui.add(Switch::new(&mut checked))
            });
            assert_eq!(hit.changed(), frame == 24 && stop == 19.);
            assert_eq!(checked, frame >= 24 && stop == 19.);
            let expected = match frame {
                5 | 8 => 0.,
                11 => 4.,
                14 => 16.,
                17 | 20 => 37.,
                23..=25 => stop,
                27 => early,
                33 => middle,
                72 => settled,
                _ => continue,
            };
            let dx = (switch_paint(&shapes).2 - hit.rect.left()) * SCALE - 24.5;
            assert!(
                (dx - expected).abs() < 0.01,
                "stop={stop} frame={frame} dx={dx}"
            );
        }
    }
}

#[test]
fn switch_small_mouse_drag_is_not_a_track_click() {
    let ctx = Context::default();
    let mut checked = false;
    let mut draw = |frame, events| {
        run(&ctx, f64::from(frame) / 60., events, |ui| {
            ui.add(Switch::new(&mut checked))
        })
    };
    let start = pos2(14., 14.);
    let end = pos2(16., 14.);
    draw(0, vec![]);
    draw(1, vec![Event::PointerMoved(start), press(start, true)]);
    assert_eq!(
        switch_paint(&draw(2, vec![Event::PointerMoved(end)]).1).2,
        end.x
    );
    let (up, _) = draw(3, vec![press(end, false)]);
    assert!(!up.clicked() && !up.changed() && !checked);
}

#[test]
fn switch_drag_release_never_springs_back_toward_the_old_binding() {
    let ctx = Context::default();
    let mut checked = false;
    let mut draw = |frame: u32, events| {
        let (hit, shapes) = run(&ctx, f64::from(frame) / 60., events, |ui| {
            ui.add(Switch::new(&mut checked))
        });
        let (_, _, x, _) = switch_paint(&shapes);
        (hit.changed(), x)
    };
    let (_, left) = draw(0, vec![]);
    let start = pos2(left, 14.);
    let end = start + vec2(21., 0.);
    draw(1, vec![Event::PointerMoved(start), press(start, true)]);
    assert_eq!(draw(2, vec![Event::PointerMoved(end)]), (false, end.x));
    assert_eq!(draw(3, vec![press(end, false)]), (true, end.x));
    assert_eq!(draw(4, vec![]), (false, end.x));
}

#[test]
fn switch_holds_only_a_completed_press_and_never_tints_a_disabled_or_passive_track() {
    let ctx = Context::default();
    let p = Palette::LIGHT;
    p.apply(&ctx);
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut checked = false;
    let mut draw = |t, events, enabled, passive| {
        let (hit, shapes) = run(&ctx, t, events, |ui| {
            let switch = if passive {
                Switch::read_only(checked)
            } else {
                Switch::new(&mut checked)
            };
            ui.add_enabled(enabled, switch)
        });
        if !enabled || passive {
            assert!(switch_mesh(&shapes).is_none());
        }
        (hit, switch_paint(&shapes))
    };
    let (hit, (_, _, left, radius)) = draw(0., vec![], true, false);
    let pos = hit.rect.center();
    draw(
        0.01,
        vec![Event::PointerMoved(pos), press(pos, true)],
        true,
        false,
    );
    let (hit, (track, _, x, _)) = draw(0.02, vec![press(pos, false)], true, false);
    assert!(hit.changed());
    assert_eq!((track, x), (p.checked, left + 21.));
    let (_, (_, held, _, rest)) = draw(0.2, vec![Event::PointerGone], true, false);
    assert_eq!(held, Color32::from_black_alpha(20));
    assert_eq!(rest, radius);
    let (_, (_, tint, _, _)) = draw(0.23, vec![], true, false);
    assert_eq!(tint, Color32::TRANSPARENT);
    draw(
        0.24,
        vec![Event::PointerMoved(pos), press(pos, true)],
        true,
        false,
    );
    let (disabled, (track, tint, _, rest)) = draw(0.25, vec![press(pos, false)], false, false);
    assert!(!disabled.changed());
    assert_eq!(
        (track, tint, rest),
        (p.disabled_primary, Color32::TRANSPARENT, radius)
    );
    let (_, (_, tint, _, _)) = draw(0.26, vec![Event::PointerMoved(pos)], true, true);
    assert_eq!(tint, Color32::TRANSPARENT);
}

#[test]
fn consecutive_theme_targets_keep_moving_both_switch_colors_then_settle() {
    let ctx = Context::default();
    let draw = |frame: u32, level| {
        Palette {
            checked: Color32::from_gray(level),
            on_primary: Color32::from_white_alpha(level),
            ..Palette::DARK
        }
        .apply(&ctx);
        let (response, shapes) = run(&ctx, f64::from(frame) / 60., vec![], |ui| {
            ui.add(Switch::read_only(true))
        });
        assert!(!response.changed());
        assert!(crate::haptic::take_haptic_events(&ctx).is_empty());
        switch_fills(&shapes)
    };
    let initial = draw(0, 40);
    assert_eq!(
        initial,
        [Color32::from_gray(40), Color32::from_white_alpha(40)]
    );
    assert_eq!(draw(1, 60), initial);
    for frame in 2..9 {
        let level = 40 + frame as u8 * 20;
        let [track, thumb] = draw(frame, level);
        assert!((41..level).contains(&track.r()));
        assert!((41..level).contains(&thumb.a()));
    }
    for frame in 9..90 {
        draw(frame, 80);
    }
    assert_eq!(
        draw(90, 80),
        [Color32::from_gray(80), Color32::from_white_alpha(80)]
    );
    assert!(
        !ctx.repaint_causes()
            .iter()
            .any(|cause| cause.file.ends_with("motion.rs"))
    );
}

#[test]
fn covering_a_page_keeps_switch_colors_but_blocks_input() {
    for palette in [Palette::LIGHT, Palette::DARK] {
        for selected in [false, true] {
            for (parent, local) in [(true, true), (true, false), (false, true)] {
                let ctx = Context::default();
                palette.apply(&ctx);
                let enabled = parent && local;
                let (track, thumb) = SwitchColors::from_palette(palette).pair(enabled, selected);
                let mut checked = selected;
                let mut draw = |time, covered: bool, events| {
                    let (hit, shapes) = run(&ctx, time, events, |ui| {
                        if !parent {
                            ui.disable();
                            ui.set_opacity(1.);
                        }
                        let mut page = ui.new_child(
                            egui::UiBuilder::new()
                                .id_salt("page")
                                .ui_stack_info(crate::nav::page_stack_info(ui, !covered)),
                        );
                        if covered {
                            page.disable();
                            page.set_opacity(ui.opacity());
                        }
                        page.add_enabled(local, Switch::new(&mut checked))
                    });
                    assert_eq!(switch_fills(&shapes), [track, thumb]);
                    assert_eq!(hit.enabled(), enabled && !covered);
                    assert!(!hit.clicked() && !hit.changed());
                    assert_eq!(checked, selected);
                    assert!(crate::haptic::take_haptic_events(&ctx).is_empty());
                    hit.rect.center()
                };
                let pos = draw(0., false, vec![]);
                draw(0.1, true, vec![Event::PointerMoved(pos), press(pos, true)]);
                // Include a second covered frame so a retargeted color spring
                // cannot pass by displaying its initial color at play time zero.
                draw(0.3, true, vec![press(pos, false)]);
                draw(0.4, false, vec![]);
            }
        }
    }
}

#[test]
fn an_explicit_switch_can_change_state_while_covered() {
    let ctx = Context::default();
    let palette = Palette::DARK;
    palette.apply(&ctx);
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut checked = true;
    for (time, covered, local) in [(0., true, false), (0.1, true, true), (0.2, false, false)] {
        let (hit, shapes) = run(&ctx, time, vec![], |ui| {
            let mut page = ui.new_child(
                egui::UiBuilder::new().ui_stack_info(crate::nav::page_stack_info(ui, !covered)),
            );
            if covered {
                page.disable();
                page.set_opacity(ui.opacity());
            }
            page.add(Switch::new(&mut checked).enabled(local))
        });
        let (track, thumb) = SwitchColors::from_palette(palette).pair(local, true);
        assert_eq!(switch_fills(&shapes), [track, thumb]);
        assert!(!hit.enabled() && !hit.changed() && checked);
    }
}

#[test]
fn switch_and_checkbox_animate_when_only_the_enabled_state_changes() {
    for switch in [false, true] {
        let ctx = Context::default();
        let colors = Palette::DARK;
        colors.apply(&ctx);
        let mut checked = true;
        let mut draw = |time, enabled| {
            let (_, shapes) = run(&ctx, time, vec![], |ui| {
                if switch {
                    ui.add_enabled(enabled, Switch::new(&mut checked))
                } else {
                    ui.add_enabled(enabled, Checkbox::new(&mut checked))
                }
            });
            switch_fills(&shapes)
        };
        let before = draw(0., true);
        assert_eq!(before, [colors.checked, colors.on_primary]);
        assert_eq!(before, draw(0.01, false));
        let during = draw(0.05, false);
        let after = draw(0.6, false);
        assert_eq!(after, [colors.disabled_primary, colors.disabled_on_primary]);
        for i in 0..2 {
            assert_ne!(during[i], before[i]);
            assert_ne!(during[i], after[i]);
        }
    }
}

#[test]
fn radio_and_checkbox_share_the_default_curve_only_on_eased_segments() {
    let ctx = Context::default();
    for (time, on) in [(0., false), (1., true), (1.15, true), (1.25, true)] {
        run(&ctx, time, vec![], |ui| {
            let radio = selection::radio_trim(ui, ui.id(), on);
            let (start, end) = selection::check_trim(ui, ui.id(), on);
            let halfway = crate::fast_out_slow_in(0.5);
            if time == 1.15 {
                assert_eq!(radio, halfway);
                assert_eq!(
                    start,
                    egui::lerp(0.1..=0.186, crate::fast_out_slow_in(0.75))
                );
                assert_eq!(end, egui::lerp(0.1..=0.85, 0.75));
            } else if time == 1.25 {
                assert_eq!(end, egui::lerp(0.85..=0.803, halfway));
            }
            ui.label("")
        });
    }
}

#[test]
fn radio_and_checkbox_respect_reduced_motion_on_every_transition() {
    for radio in [false, true] {
        let ctx = Context::default();
        let draw = |t, mut value| {
            run(&ctx, t, vec![], |ui| {
                ui.style_mut().animation_time = 0.;
                if radio {
                    ui.add(RadioButton::new(value))
                } else {
                    ui.add(Checkbox::new(&mut value))
                }
            })
            .1
        };
        draw(0., false);
        let on = draw(0.001, true);
        assert_eq!(tick_path(&on).len(), 3);
        let off = draw(0.002, false);
        assert!(!off.iter().any(|s| matches!(s,Shape::Path(p) if !p.closed)));
    }
}
