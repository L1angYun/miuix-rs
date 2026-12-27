// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use egui::{
    CentralPanel, Context, Event, FullOutput, Key, Modifiers, PointerButton, Pos2, RawInput, Shape,
};

fn frame<T>(
    ctx: &Context,
    events: Vec<Event>,
    mut show: impl FnMut(&mut Ui) -> T,
) -> (T, FullOutput) {
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 480.))),
        events,
        ..Default::default()
    };
    let mut result = None;
    let output = ctx.run(raw, |ctx| {
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            ui.style_mut().animation_time = 0.;
            result = Some(show(ui));
        });
    });
    (result.unwrap(), output)
}

fn pointer(pos: Pos2, pressed: bool) -> Vec<Event> {
    vec![
        Event::PointerMoved(pos),
        Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        },
    ]
}

fn keyboard(key: Key, pressed: bool) -> Vec<Event> {
    vec![Event::Key {
        key,
        pressed,
        physical_key: None,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]
}

#[test]
fn leading_slot_reserves_only_nonempty_width_and_respects_choice_order() {
    for location in [ChoiceLocation::Start, ChoiceLocation::End] {
        for width in [None, Some(0.), Some(20.)] {
            let ctx = Context::default();
            let mut checked = false;
            let mut start = Rect::NOTHING;
            let (row, out) = frame(&ctx, vec![], |ui| {
                ui.add(
                    CheckboxPreference::new("Choice", &mut checked)
                        .location(location)
                        .start_action(|ui| {
                            if let Some(width) = width {
                                start = ui.allocate_exact_size(vec2(width, 18.), Sense::hover()).0;
                            }
                        }),
                )
            });
            let label = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Text(t) if t.galley.text() == "Choice" => Some(t.pos.x),
                    _ => None,
                })
                .unwrap();
            let inner = row.rect.left() + 16.;
            let check = if location == ChoiceLocation::Start {
                26. + 5.
            } else {
                0.
            };
            let icon = if let Some(width) = width.filter(|w| *w > 0.) {
                assert_eq!(start.left(), inner + check);
                assert_eq!(start.center().y, row.rect.center().y);
                width + 5.
            } else {
                0.
            };
            let gap = if check + icon > 0. { 8. } else { 0. };
            assert_eq!(label, inner + check + icon + gap);
        }
    }
}

#[test]
fn wide_leading_action_is_clipped_without_expanding_the_row() {
    let ctx = Context::default();
    let mut clip = Rect::NOTHING;
    let (row, output) = frame(&ctx, vec![], |ui| {
        ui.add_sized(
            vec2(120., 56.),
            ArrowPreference::new("No space").start_action(|ui| {
                clip = ui.clip_rect();
                ui.allocate_exact_size(vec2(800., 20.), Sense::hover());
            }),
        )
    });
    assert_eq!(row.rect.width(), 120.);
    assert_eq!(clip.width(), 88.);
    assert!(
        !output
            .shapes
            .iter()
            .any(|s| { matches!(&s.shape, Shape::Text(t) if t.galley.text() == "No space") })
    );
}

#[test]
fn auxiliary_clicks_do_not_toggle_the_switch() {
    let ctx = Context::default();
    let mut checked = false;
    let mut draw = |events| {
        let mut targets = [None, None, None];
        let button = |ui: &mut Ui| Some(ui.allocate_exact_size(Vec2::splat(20.), Sense::click()).1);
        let (row, _) = frame(&ctx, events, |ui| {
            let [start, end, bottom] = &mut targets;
            ui.add(
                SwitchPreference::new("Backup", &mut checked)
                    .start_action(|ui| *start = button(ui))
                    .end_actions(|ui| *end = button(ui))
                    .bottom_action(|ui| *bottom = button(ui)),
            )
        });
        (row, targets.map(Option::unwrap), checked)
    };
    let (row, targets, _) = draw(vec![]);
    assert!(targets[1].rect.right() <= row.rect.right() - 16. - 49. - 8.);
    assert_eq!(targets[2].rect.top(), row.rect.top() + 48.);
    assert_eq!(row.rect.bottom(), targets[2].rect.bottom() + 16.);
    for (i, target) in targets.into_iter().enumerate() {
        draw(pointer(target.rect.center(), true));
        let (row, after, checked) = draw(pointer(target.rect.center(), false));
        assert!(after[i].clicked());
        assert!(!row.changed() && !row.clicked() && !checked);
    }
}

#[test]
fn passive_choices_ignore_pointer_and_keyboard_but_keep_enabled_ink() {
    let ctx = Context::default();
    let draw = |events| {
        frame(&ctx, events, |ui| {
            [
                ui.add(CheckboxPreference::read_only("Check", true)),
                ui.add(RadioButtonPreference::new("Radio", true).clickable(false)),
                ui.add(ArrowPreference::new("Arrow").clickable(false)),
            ]
        })
    };
    let (rows, output) = draw(vec![]);
    assert!(output.shapes.iter().any(|s| {
        matches!(&s.shape, Shape::Circle(c) if c.fill == Palette::LIGHT.checked || c.fill == Palette::DARK.checked)
    }));
    for row in rows {
        assert!(row.enabled() && !row.sense.senses_click() && !row.sense.is_focusable());
        for pos in [row.rect.left_center() + vec2(29., 0.), row.rect.center()] {
            draw(pointer(pos, true));
            let (after, _) = draw(pointer(pos, false));
            assert!(after.iter().all(|r| !r.clicked() && !r.changed()));
        }
        row.request_focus();
        let (after, _) = draw(keyboard(Key::Space, true));
        assert!(after.iter().all(|r| !r.clicked() && !r.changed()));
        draw(keyboard(Key::Space, false));
    }
}

#[test]
fn held_feedback_is_independent_of_activation_and_suppressed_when_disabled() {
    let ctx = Context::default();
    let draw = |held, enabled| {
        let (row, output) = frame(&ctx, vec![], |ui| {
            ui.add_enabled(
                enabled,
                ArrowPreference::new("Preview")
                    .clickable(false)
                    .hold_down_state(held),
            )
        });
        assert!(!row.clicked() && !row.changed());
        output
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, Shape::Path(path) if path.fill.a() > 0))
    };
    assert!(!draw(false, true));
    assert!(draw(true, true));
    assert!(!draw(true, false));
    assert!(!draw(false, true));
}

#[test]
fn touch_tap_and_cancel_follow_the_desktop_primary_pointer() {
    use egui::{TouchDeviceId, TouchId, TouchPhase, pos2};
    let ctx = Context::default();
    let mut value = false;
    let mut draw = |events| {
        let (row, _) = frame(&ctx, events, |ui| {
            ui.add(CheckboxPreference::new("Sync", &mut value).location(ChoiceLocation::End))
        });
        (row, value)
    };
    let rect = draw(vec![]).0.rect;
    let tap = rect.right_center() - vec2(29., 0.);
    let touch = |phase| {
        let mut events = vec![Event::Touch {
            device_id: TouchDeviceId(1),
            id: TouchId(3),
            phase,
            pos: tap,
            force: None,
        }];
        match phase {
            TouchPhase::Start => events.extend(pointer(tap, true)),
            TouchPhase::End => events.extend(pointer(tap, false)),
            TouchPhase::Cancel => events.extend(pointer(pos2(-100., -100.), false)),
            TouchPhase::Move => unreachable!(),
        }
        if phase != TouchPhase::Start {
            events.push(Event::PointerGone);
        }
        events
    };
    draw(touch(TouchPhase::Start));
    let (cancel, state) = draw(touch(TouchPhase::Cancel));
    assert!(!cancel.changed() && !state);
    draw(touch(TouchPhase::Start));
    let (tap, state) = draw(touch(TouchPhase::End));
    assert!(tap.changed() && state);
}

#[test]
fn switch_drag_commits_once_on_release_in_both_directions() {
    for reverse in [false, true] {
        let ctx = Context::default();
        let mut value = false;
        let mut draw = |events| {
            let (row, _) = frame(&ctx, events, |ui| {
                ui.add(SwitchPreference::new("Power", &mut value).reverse_direction(reverse))
            });
            (row, value)
        };
        let center = draw(vec![]).0.rect.right_center() - vec2(40.5, 0.);
        let dx = vec2(if reverse { -10.5 } else { 10.5 }, 0.);
        draw(pointer(center - dx, true));
        let (drag, before) = draw(vec![Event::PointerMoved(center + dx)]);
        assert!(drag.dragged() && !drag.changed() && !before);
        let (released, after) = draw(pointer(center + dx, false));
        assert!(released.changed() && after);
        let (idle, after) = draw(vec![]);
        assert!(!idle.changed() && after);
    }
}

#[test]
fn focused_rows_toggle_once_and_ignore_keys_when_disabled() {
    let ctx = Context::default();
    let mut switch = false;
    let mut check = false;
    let mut draw = |events, enabled| {
        let (rows, _) = frame(&ctx, events, |ui| {
            [
                ui.add_enabled(enabled, SwitchPreference::new("Switch", &mut switch)),
                ui.add_enabled(enabled, CheckboxPreference::new("Check", &mut check)),
            ]
        });
        (rows, [switch, check])
    };
    for (i, key) in [Key::Space, Key::Enter].into_iter().enumerate() {
        draw(vec![], true).0[i].request_focus();
        let (rows, state) = draw(keyboard(key, true), true);
        assert!(rows[i].changed() && state[i]);
        let (rows, state) = draw(keyboard(key, false), true);
        assert!(!rows[i].changed() && state[i]);
        rows[i].request_focus();
        let (rows, state) = draw(keyboard(key, true), false);
        assert!(!rows[i].changed() && state[i]);
        draw(keyboard(key, false), false);
    }
}

#[test]
fn custom_bottom_control_and_slider_drag_leave_the_heading_idle() {
    let ctx = Context::default();
    let mut value = 0.;
    let mut draw = |events| {
        let mut target = None;
        let (row, _) = frame(&ctx, events, |ui| {
            SliderPreference::new("Gain", &mut value, 0.0..=1.0)
                .clickable()
                .bottom_action(|ui| {
                    target = Some(ui.allocate_exact_size(vec2(90., 24.), Sense::click()).1);
                })
                .show(ui)
        });
        (row, target.unwrap(), value)
    };
    let (row, action, _) = draw(vec![]);
    let pos = action.rect.center();
    assert!(action.rect.bottom() <= row.inner.rect.top());
    draw(pointer(pos, true));
    let (row, action, value) = draw(pointer(pos, false));
    assert!(action.clicked() && !row.response.clicked() && !row.inner.changed());
    assert_eq!(value, 0.);
    let track = row.inner.rect;
    let a = track.left_center() + vec2(16., 0.);
    let b = track.center();
    draw(pointer(a, true));
    let (row, _, value) = draw(vec![Event::PointerMoved(b)]);
    assert!(row.inner.changed() && !row.response.clicked());
    assert!((value - 0.5).abs() < 0.02);
    let (row, _, _) = draw(pointer(b, false));
    assert!(row.inner.drag_stopped() && !row.response.clicked());
}
