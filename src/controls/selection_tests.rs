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
            let mut fills = shapes.iter().filter_map(|s| match s {
                Shape::Path(p) if p.closed => Some(p.fill),
                Shape::Circle(c) => Some(c.fill),
                _ => None,
            });
            [fills.next().unwrap(), fills.next().unwrap()]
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
