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
    assert!(last_x(&retract) < last_x(&settled));
    assert!(tick_path(&retract)[0].x < tick_path(&settled)[0].x);
    let hidden = draw(1.55, false);
    assert!(
        !hidden
            .iter()
            .any(|s| matches!(s,Shape::Path(p) if !p.closed))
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

fn switch_fills(shapes: &[Shape]) -> [Color32; 2] {
    let mut fills = shapes.iter().filter_map(|s| match s {
        Shape::Path(p) if p.closed => Some(p.fill),
        Shape::Circle(c) => Some(c.fill),
        _ => None,
    });
    [fills.next().unwrap(), fills.next().unwrap()]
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
