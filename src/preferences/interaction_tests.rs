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
fn single_dropdown_and_grouped_spinner_use_their_own_selection_rules() {
    use crate::{DropdownEntry, DropdownItem, DropdownMenu, DropdownPreference, SpinnerPreference};
    let items = [
        DropdownItem::new("First").selected(true),
        DropdownItem::new("   ").selected(true),
        DropdownItem::new("Last").selected(true),
    ];
    let entry = DropdownEntry::new(&items);
    let groups = std::slice::from_ref(&entry);
    for window in [true, false] {
        let ctx = Context::default();
        let (_, out) = frame(&ctx, vec![], |ui| {
            ui.add(DropdownPreference::from_entry("Single", &entry).window(window));
            ui.add(DropdownPreference::from_entries("Groups", groups).window(window));
            ui.add(SpinnerPreference::from_entry("Spinner", &entry).window(window));
            ui.add(DropdownMenu::from_entry("Menu", &entry).window(window));
            ui.add(DropdownPreference::from_entry("Hidden", &entry).show_value(false));
            let empty = DropdownPreference::from_entry("Empty", &DropdownEntry::new(&[])).show(ui);
            assert!(!empty.response.enabled() && !empty.expanded);
        });
        let count = |label: &str| {
            out.shapes
                .iter()
                .filter(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text() == label))
                .count()
        };
        assert_eq!(count("First"), 1);
        assert_eq!(count("First\nLast"), 2);
        assert_eq!(count("Last"), 0);
    }
}

#[test]
fn single_dropdown_keeps_the_first_selection_even_if_it_is_empty() {
    use crate::{DropdownEntry, DropdownItem, DropdownPreference};
    let entries = [
        DropdownItem::new("").selected(true),
        DropdownItem::new("Later").selected(true),
    ];
    let entry = DropdownEntry::new(&entries);
    let ctx = Context::default();
    let colors = BasicComponentColors::new(egui::Color32::RED, egui::Color32::GREEN);
    let (_, out) = frame(&ctx, vec![], |ui| {
        ui.add_enabled(
            false,
            DropdownPreference::from_entry("Mode", &entry)
                .summary("Fixed")
                .summary_color(colors),
        );
    });
    assert!(
        !out.shapes
            .iter()
            .any(|s| { matches!(&s.shape, Shape::Text(t) if t.galley.text() == "Later") })
    );
    assert!(out.shapes.iter().any(|s| {
        matches!(&s.shape, Shape::Text(t) if t.galley.text() == "Fixed"
            && t.galley.job.sections[0].format.color == colors.disabled_color)
    }));
}

#[test]
fn dropdown_callbacks_include_reselection_but_ignore_repeated_layout_and_disabled_options() {
    use crate::{DropdownEntry, DropdownItem, DropdownPreference};
    let items = [
        DropdownItem::new("Current").selected(true),
        DropdownItem::new("Locked").enabled(false),
    ];
    let entry = DropdownEntry::new(&items);
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let draw = |events| {
        let mut changes = Vec::new();
        let mut clicks = Vec::new();
        let (out, _) = frame(&ctx, events, |ui| {
            let result = DropdownPreference::from_entry("Mode", &entry)
                .on_expanded_change(|open| changes.push(open))
                .on_item_click(|index| clicks.push(index))
                .show(ui);
            if result.expanded && result.response.clicked() {
                ui.ctx().request_discard("Measure newly opened menu again");
            }
            result
        });
        (out, changes, clicks)
    };
    let initial = draw(vec![]).0;
    let id = egui::Popup::default_response_id(&initial.response);
    let trigger = initial.response.rect.center();
    draw(pointer(trigger, true));
    let (open, changes, clicks) = draw(pointer(trigger, false));
    assert!(open.expanded && clicks.is_empty());
    assert_eq!(changes, [true]);
    for _ in 0..3 {
        let (_, changes, clicks) = draw(vec![]);
        assert!(changes.is_empty() && clicks.is_empty());
    }
    let center = |i: usize| {
        ctx.read_response(id.with((0usize, i)))
            .unwrap()
            .rect
            .center()
    };
    let locked = center(1);
    draw(pointer(locked, true));
    let (open, changes, clicks) = draw(pointer(locked, false));
    assert!(open.expanded && changes.is_empty() && clicks.is_empty());
    let current = center(0);
    draw(pointer(current, true));
    let (closed, changes, clicks) = draw(pointer(current, false));
    assert_eq!(changes, [false]);
    assert_eq!(clicks, [(0, 0)]);
    assert!(!closed.expanded);
    assert_eq!(closed.activated, Some((0, 0)));
    assert!(items[0].selected);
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
fn moving_a_choice_preserves_focus_on_both_auxiliary_actions() {
    use ChoiceLocation::{End, Start};

    for radio in [false, true] {
        let ctx = Context::default();
        let draw = |events, location| {
            let mut targets = [None, None];
            let mut checked = false;
            let (row, _) = frame(&ctx, events, |ui| {
                let [leading, trailing] = &mut targets;
                let button =
                    |ui: &mut Ui| Some(ui.allocate_response(Vec2::splat(18.), Sense::click()));
                let start = |ui: &mut Ui| *leading = button(ui);
                let end = |ui: &mut Ui| *trailing = button(ui);
                if radio {
                    ui.add(
                        RadioButtonPreference::new("Mode", false)
                            .location(location)
                            .start_action(start)
                            .end_actions(end),
                    )
                } else {
                    ui.add(
                        CheckboxPreference::new("Sync", &mut checked)
                            .location(location)
                            .start_action(start)
                            .end_actions(end),
                    )
                }
            });
            assert!(!row.clicked() && !row.changed() && !checked);
            targets.map(Option::unwrap)
        };
        for (index, from, to) in [(0, End, Start), (1, Start, End)] {
            let original = draw(vec![], from);
            original[index].request_focus();
            let moved = draw(vec![], to);
            assert_eq!(original[index].id, moved[index].id);
            assert!(moved[index].has_focus());
            let targets = draw(keyboard(Key::Enter, true), to);
            assert!(targets[index].clicked());
            assert!(!targets[1 - index].clicked());
            draw(keyboard(Key::Enter, false), to);
        }
    }
}

#[test]
fn optional_value_and_chevron_preserve_focus_on_custom_actions() {
    for slider in [false, true] {
        let ctx = Context::default();
        let draw = |events, decorated| {
            frame(&ctx, events, |ui| {
                let action =
                    |ui: &mut Ui| ui.allocate_exact_size(Vec2::splat(24.), Sense::click()).1;
                if slider {
                    let mut target = None;
                    let mut volume = 0.5;
                    let mut row = SliderPreference::new("Volume", &mut volume, 0.0..=1.)
                        .end_actions(|ui| target = Some(action(ui)));
                    if decorated {
                        row = row.clickable();
                    }
                    let result = row.show_with_finished(ui);
                    assert!(!result.inner.finished && !result.inner.response.changed());
                    (result.response, target.unwrap())
                } else {
                    let mut row = ArrowPreference::new("Language");
                    if decorated {
                        row = row.value_text("English");
                    }
                    let result = row.show(ui, action);
                    (result.response, result.inner)
                }
            })
            .0
        };
        let (_, original) = draw(vec![], false);
        original.request_focus();
        let (_, moved) = draw(vec![], true);
        assert_eq!(moved.id, original.id);
        assert!(moved.has_focus());
        let (row, action) = draw(keyboard(Key::Enter, true), true);
        assert!(action.clicked() && !row.clicked());
        let (_, restored) = draw(keyboard(Key::Enter, false), false);
        assert_eq!(restored.id, original.id);
        assert!(restored.has_focus());
    }
}

#[test]
fn glass_slots_share_the_row_bounds_and_only_the_label_opens_the_menu() {
    use crate::GlassDropdownPreference;
    for align in [Align::Min, Align::Max] {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut index = 0;
        let mut draw = |events| {
            let mut start = None;
            let mut bottom = None;
            let (result, _) = frame(&ctx, events, |ui| {
                ui.with_layout(Layout::top_down(align), |ui| {
                    GlassDropdownPreference::new("Mode", &mut index, &["A", "B"])
                        .inside_margin(Margin::symmetric(12, 10))
                        .start_action(30., |ui| {
                            start = Some(ui.allocate_exact_size(vec2(22., 20.), Sense::click()).1);
                        })
                        .bottom_action(|ui| {
                            bottom = Some(
                                ui.allocate_exact_size(
                                    vec2(ui.available_width(), 24.),
                                    Sense::click(),
                                )
                                .1,
                            );
                        })
                        .show(ui)
                })
                .inner
            });
            (result, [start.unwrap(), bottom.unwrap()])
        };
        let (row, targets) = draw(vec![]);
        let bounds = row.response.rect;
        let [start, bottom] = targets.each_ref().map(|target| target.rect);
        assert_eq!(
            if align == Align::Min {
                start.left() - bounds.left()
            } else {
                bounds.right() - start.right()
            },
            12.
        );
        assert_eq!(bounds.width() - bottom.width(), 24.);
        assert_eq!(bounds.bottom() - bottom.bottom(), 10.);
        assert!(bounds.contains_rect(start) && bounds.contains_rect(bottom));
        for (i, target) in targets.iter().enumerate() {
            draw(pointer(target.rect.center(), true));
            let (row, clicked) = draw(pointer(target.rect.center(), false));
            assert!(clicked[i].clicked());
            assert!(!row.expanded && !row.response.clicked());
        }
        let label = egui::pos2(bounds.center().x, start.center().y);
        draw(pointer(label, true));
        assert!(draw(pointer(label, false)).0.expanded);
        assert_eq!(index, 0);
    }
}

#[test]
fn glass_overlay_owns_outside_taps_only_inside_its_scaffold() {
    use std::cell::Cell;
    let pane = Rect::from_min_size(Pos2::ZERO, vec2(300., 260.));
    for root in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let requests = Cell::new(0);
        let draw = |events| {
            frame(&ctx, events, |ui| {
                let info =
                    egui::UiStackInfo::default().with_tag_value("miuix.scaffold.bounds", pane);
                ui.scope_builder(
                    egui::UiBuilder::new().max_rect(pane).ui_stack_info(info),
                    |ui| {
                        crate::GlassDropdownPreference::new("Mode", &mut 0, &["A", "B"])
                            .open(true)
                            .render_in_root_scaffold(root)
                            .on_dismiss_request(|| requests.set(requests.get() + 1))
                            .show(ui);
                    },
                );
            });
        };
        draw(vec![]);
        draw(vec![]);
        let tap = |pos| {
            draw(pointer(pos, true));
            draw(pointer(pos, false));
        };
        tap(egui::pos2(400., 440.));
        assert_eq!(requests.get(), i32::from(root));
        tap(egui::pos2(260., 250.));
        assert_eq!(requests.get(), i32::from(root) + 1);
    }
}

#[test]
fn glass_held_feedback_matches_the_open_menu_and_clears_on_dismissal() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    for open in [false, true, true, false, false] {
        let (row, output) = frame(&ctx, vec![], |ui| {
            crate::GlassDropdownPreference::new("Mode", &mut 0, &["A", "B"])
                .open(open)
                .show(ui)
        });
        let background = output.shapes.iter().any(|s| {
            matches!(&s.shape, Shape::Path(path) if path.fill.a() > 0 && Rect::from_points(&path.points) == row.response.rect)
        });
        assert_eq!(background, open);
        assert_eq!(row.expanded, open);
        assert!(!row.response.clicked() && !row.response.changed());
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
fn controlled_checkbox_reports_both_targets_without_mutating_the_supplied_state() {
    for location in [ChoiceLocation::Start, ChoiceLocation::End] {
        let ctx = Context::default();
        let draw = |events, enabled| {
            frame(&ctx, events, |ui| {
                ui.add_enabled(
                    enabled,
                    CheckboxPreference::controlled("Mode", ToggleableState::Indeterminate)
                        .location(location),
                )
            })
            .0
        };
        let row = draw(vec![], true);
        let x = match location {
            ChoiceLocation::Start => row.rect.left() + 29.,
            ChoiceLocation::End => row.rect.right() - 29.,
        };
        for pos in [row.rect.center(), egui::pos2(x, row.rect.center().y)] {
            for enabled in [true, false] {
                draw(vec![], enabled);
                draw(pointer(pos, true), enabled);
                let hit = draw(pointer(pos, false), enabled);
                assert_eq!(hit.clicked(), enabled);
                assert!(!hit.changed());
                if !enabled {
                    assert!(crate::take_haptic_events(&ctx).is_empty());
                }
            }
        }
    }
}

#[test]
fn custom_content_keeps_child_clicks_separate_and_inherits_disablement() {
    let ctx = Context::default();
    let draw = |events, enabled| {
        let mut child = None;
        let (row, _) = frame(&ctx, events, |ui| {
            ui.add_enabled(
                enabled,
                ArrowPreference::new("Accessible").content(|ui| {
                    child = Some(ui.allocate_response(vec2(48., 32.), Sense::click()));
                }),
            )
        });
        (row, child.unwrap())
    };
    for enabled in [true, false] {
        let (row, child) = draw(vec![], enabled);
        assert_eq!(child.enabled(), enabled);
        for (pos, inner) in [(child.rect.center(), true), (row.rect.center(), false)] {
            draw(pointer(pos, true), enabled);
            let (row, child) = draw(pointer(pos, false), enabled);
            assert_eq!(child.clicked(), enabled && inner);
            assert_eq!(row.clicked(), enabled && !inner);
        }
    }
}

#[test]
fn radio_row_feedback_follows_the_live_selection_and_respects_passive_rows() {
    use crate::HapticFeedbackType::{ToggleOff, ToggleOn};
    let ctx = Context::default();
    let draw = |events, selected, clickable, enabled| {
        let (response, _) = frame(&ctx, events, |ui| {
            ui.add_enabled(
                enabled,
                RadioButtonPreference::new("Mode", selected).clickable(clickable),
            )
        });
        let events = crate::take_haptic_events(&ctx);
        assert!(events.iter().all(|e| e.source == response.id));
        (
            response,
            events.into_iter().map(|e| e.kind).collect::<Vec<_>>(),
        )
    };
    let (row, idle) = draw(vec![], false, true, true);
    assert!(idle.is_empty());
    for pos in [row.rect.center(), row.rect.left_center() + vec2(29., 0.)] {
        for selected in [false, true] {
            assert!(draw(pointer(pos, true), !selected, true, true).1.is_empty());
            let (hit, feedback) = draw(pointer(pos, false), selected, true, true);
            assert!(hit.clicked());
            assert_eq!(feedback, [if selected { ToggleOff } else { ToggleOn }]);
        }
    }
    for (clickable, enabled) in [(true, false), (false, true)] {
        draw(vec![], true, clickable, enabled);
        for down in [true, false] {
            let (hit, feedback) = draw(pointer(row.rect.center(), down), true, clickable, enabled);
            assert!(!hit.clicked() && feedback.is_empty());
        }
    }
}

#[test]
fn checkbox_release_uses_the_live_binding_and_drops_a_read_only_press() {
    let ctx = Context::default();
    let draw = |events, checked: &mut bool, read_only| {
        frame(&ctx, events, |ui| {
            if read_only {
                ui.add(CheckboxPreference::read_only("Sync", *checked))
            } else {
                ui.add(CheckboxPreference::new("Sync", checked))
            }
        })
        .0
    };
    let mut checked = false;
    let row = draw(vec![], &mut checked, false);
    for pos in [row.rect.center(), row.rect.left_center() + vec2(29., 0.)] {
        draw(pointer(pos, true), &mut checked, false);
        checked = true;
        let click = draw(pointer(pos, false), &mut checked, false);
        assert!(click.changed() && !checked);

        draw(pointer(pos, true), &mut checked, false);
        draw(vec![], &mut checked, true);
        let release = draw(pointer(pos, false), &mut checked, false);
        assert!(!release.clicked() && !release.changed() && !checked);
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
fn switch_row_hover_starts_at_the_pointer_frame_and_continues_through_activation() {
    for (palette, scrollable) in [
        (Palette::LIGHT, false),
        (Palette::DARK, false),
        (Palette::LIGHT, true),
        (Palette::DARK, true),
    ] {
        let ctx = Context::default();
        palette.apply(&ctx);
        let mut checked = false;
        let mut row = Rect::ZERO;
        for frame in 0_i32..=13 {
            // Press the unoccupied half of the track, outside the draggable thumb.
            let inset = if scrollable { 28. } else { 40.5 };
            let pos = row.right_center() - vec2(inset, 0.);
            let events = match frame {
                1 => vec![Event::PointerMoved(pos)],
                2 | 4 => pointer(pos, frame == 2),
                _ => vec![],
            };
            let output = ctx.run(
                RawInput {
                    events,
                    time: Some(f64::from(frame) / 60.),
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 480.))),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        if scrollable {
                            // Match ScrollArea's drag recognizer behind its clickable content.
                            let scroll =
                                ui.interact(ui.max_rect(), ui.id().with("scroll"), Sense::drag());
                            if frame == 2 || frame == 3 {
                                assert!(scroll.dragged());
                            }
                        }
                        row = ui.add(SwitchPreference::new("Power", &mut checked)).rect;
                    });
                },
            );
            assert_eq!(checked, frame >= 4);
            // Critical damping, 0.6 s response. No elapsed tick on hover enter.
            let t = (frame - 1).max(0) as f32 / 60.;
            let x = std::f32::consts::TAU * t / 0.6;
            let target = if palette.dark { 0.06 } else { 0.08 };
            let expected = palette
                .on_background
                .gamma_multiply(target * (1. - (1. + x) * (-x).exp()));
            let tint = output.shapes.iter().find_map(|s| match &s.shape {
                Shape::Path(path) if Rect::from_points(&path.points) == row => Some(path.fill),
                _ => None,
            });
            assert_eq!(
                tint.unwrap_or(egui::Color32::TRANSPARENT),
                expected,
                "frame {frame}, scrollable={scrollable}"
            );
        }
    }
}

#[test]
fn glass_bars_block_hover_on_the_dropdown_row_beneath_them() {
    use crate::{GlassActionBar, GlassDropdownPreference, GlassNavigationBar};

    for palette in [Palette::LIGHT, Palette::DARK] {
        for actions in [true, false] {
            let ctx = Context::default();
            palette.apply(&ctx);
            let mut selected = 0;
            let mut material = 0;
            let mut callbacks = Vec::new();
            let mut draw = |events| {
                let (row, output) = frame(&ctx, events, |ui| {
                    let row = GlassDropdownPreference::new(
                        "Material",
                        &mut material,
                        &["Glass", "Solid"],
                    )
                    .show(ui);
                    let mut overlay =
                        ui.new_child(UiBuilder::new().id_salt("bar").max_rect(row.response.rect));
                    if actions {
                        GlassActionBar::new(&["Share", "Move"])
                            .default_window_insets_padding(false)
                            .on_action(|index| callbacks.push(index))
                            .show(&mut overlay);
                    } else {
                        overlay.add(
                            GlassNavigationBar::new(&mut selected, &["Home", "Add"])
                                .horizontal_margin(24.)
                                .default_window_insets_padding(false)
                                .on_select(|index| callbacks.push(index)),
                        );
                    }
                    row
                });
                let tint = row_tint(&output, row.response.rect);
                (row, tint)
            };
            let bounds = draw(vec![]).0.response.rect;
            let item = bounds.center() + vec2(41., 0.);
            let margin = bounds.left_center() + vec2(6., 0.);
            let hover =
                palette
                    .on_background
                    .gamma_multiply(if palette.dark { 0.06 } else { 0.08 });
            assert_eq!(draw(vec![Event::PointerMoved(margin)]).1, Some(hover));
            for events in [
                vec![Event::PointerMoved(item)],
                pointer(item, true),
                pointer(item, false),
                vec![],
            ] {
                let (row, tint) = draw(events);
                assert!(row.response.contains_pointer());
                assert!(!row.response.clicked() && !row.expanded);
                assert_eq!(tint, None);
            }
            assert_eq!(draw(vec![Event::PointerMoved(margin)]).1, Some(hover));
            assert_eq!(callbacks, [1]);
            assert_eq!(selected, usize::from(!actions));
            assert_eq!(material, 0);
        }
    }
}

#[test]
fn a_scroll_parent_preserves_the_label_press_but_not_a_sibling_press() {
    let ctx = Context::default();
    let palette = Palette::LIGHT;
    palette.apply(&ctx);
    let mut checked = false;
    let mut draw = |events| {
        let ((row, front), output) = frame(&ctx, events, |ui| {
            let _ = ui.interact(ui.max_rect(), ui.id().with("scroll"), Sense::drag());
            let row = ui.add(SwitchPreference::new("Power", &mut checked));
            // A later sibling covers part of the switch's click-only track.
            let edge = row.rect.right_center() - vec2(28., 0.);
            let cover = Rect::from_center_size(edge - vec2(5., 0.), vec2(10., 20.));
            (
                row,
                ui.interact(cover, ui.id().with("front"), Sense::click()),
            )
        });
        let tint = row_tint(&output, row.rect);
        (row, front, tint)
    };
    let (row, front, _) = draw(vec![]);
    let edge = front.rect.right_center();
    draw(pointer(edge - vec2(2., 0.), true));
    let (under, owner, tint) = draw(vec![Event::PointerMoved(edge + vec2(2., 0.))]);
    assert!(under.contains_pointer() && owner.is_pointer_button_down_on());
    assert_eq!(tint, None);
    let (under, owner, _) = draw(pointer(edge + vec2(2., 0.), false));
    assert!(owner.clicked() && !under.changed());
    let at = row.rect.center();
    let (pressed, _, tint) = draw(pointer(at, true));
    assert!(pressed.is_pointer_button_down_on() && !pressed.changed());
    assert_eq!(
        tint,
        Some(palette.on_background.gamma_multiply(0.08 + 20. / 255.))
    );
    assert!(draw(pointer(at, false)).0.changed());
}

#[test]
fn a_scroll_drag_does_not_hover_the_row_it_crosses() {
    let ctx = Context::default();
    let draw = |events| {
        let ((drag, row), output) = frame(&ctx, events, |ui| {
            let drag = ui.interact(ui.max_rect(), ui.id().with("scroll"), Sense::drag());
            let row = Preference::new("Label")
                .clickable()
                .show(ui, |_| ())
                .response;
            (drag, row)
        });
        let tint = row_tint(&output, row.rect);
        (drag, row, tint)
    };
    let bounds = draw(vec![]).1.rect;
    let center = bounds.center();
    assert!(draw(vec![Event::PointerMoved(center)]).2.is_some());
    let start = bounds.center_bottom() + vec2(0., 48.);
    draw(pointer(start, true));
    let (scroll, row, tint) = draw(vec![Event::PointerMoved(center)]);
    assert!(scroll.dragged() && row.contains_pointer());
    assert_eq!(tint, None);
    draw(pointer(center, false));
    assert!(draw(vec![]).2.is_some());
}

fn row_tint(output: &FullOutput, rect: Rect) -> Option<egui::Color32> {
    output.shapes.iter().find_map(|s| match &s.shape {
        Shape::Path(path) if path.points.len() == 4 && Rect::from_points(&path.points) == rect => {
            Some(path.fill)
        }
        _ => None,
    })
}

#[test]
fn overlay_launcher_starts_press_and_hold_at_zero_play_time() {
    for palette in [Palette::LIGHT, Palette::DARK] {
        let ctx = Context::default();
        palette.apply(&ctx);
        let draw = |events, held| {
            let (row, output) = frame(&ctx, events, |ui| {
                ui.style_mut().animation_time = 0.2;
                ui.add(
                    ArrowPreference::new("BottomSheet")
                        .summary("Standard overlay sheet")
                        .hold_down_state(held),
                )
            });
            let tint = row_tint(&output, row.rect);
            (row, tint)
        };
        let pos = draw(vec![], false).0.rect.center();
        assert_eq!(draw(vec![Event::PointerMoved(pos)], false).1, None);
        assert_eq!(draw(pointer(pos, true), false).1, None);

        // controls.py captures the frame after DOWN. A 0.99/0.15 spring
        // advances 15.57% at 60 Hz, with hover and press both contributing.
        let pressed = draw(vec![], false).1.unwrap();
        let target = if palette.dark {
            36. / 255. + 0.06
        } else {
            20. / 255. + 0.08
        };
        assert_eq!(
            pressed,
            palette.on_background.gamma_multiply(target * 0.15572)
        );
        let (row, released) = draw(pointer(pos, false), false);
        assert!(row.clicked());
        assert!(released.unwrap().a() > pressed.a());
        assert_eq!(draw(vec![], true).1, released);
    }
}

#[test]
fn hovering_the_switch_tints_the_whole_row_without_stealing_its_press() {
    for palette in [Palette::LIGHT, Palette::DARK] {
        let ctx = Context::default();
        palette.apply(&ctx);
        let mut checked = false;
        let mut draw = |events, enabled| {
            let (row, output) = frame(&ctx, events, |ui| {
                ui.add_enabled(enabled, SwitchPreference::new("Power", &mut checked))
            });
            let overlay = row_tint(&output, row.rect);
            (row, overlay, checked)
        };
        let (row, idle, _) = draw(vec![], true);
        assert!(idle.is_none());
        let center = row.rect.right_center() - vec2(40.5, 0.);
        let hover = palette
            .on_background
            .gamma_multiply(if palette.dark { 0.06 } else { 0.08 });
        for events in [vec![Event::PointerMoved(center)], pointer(center, true)] {
            let (hit, tint, value) = draw(events, true);
            assert_eq!(tint, Some(hover));
            assert!(!hit.changed() && !value);
        }
        let (hit, tint, value) = draw(pointer(center, false), true);
        assert_eq!(tint, Some(hover));
        assert!(hit.changed() && value);
        let (hit, tint, value) = draw(vec![], true);
        assert_eq!(tint, Some(hover));
        assert!(!hit.changed() && value);
        assert_eq!(draw(vec![], false).1, None);
        assert_eq!(draw(vec![Event::PointerGone], true).1, None);
    }
}

#[test]
fn switch_drag_commits_once_on_release_in_both_directions() {
    for (rtl, direction) in [
        (false, None),
        (true, None),
        (true, Some(false)),
        (false, Some(true)),
    ] {
        let ctx = Context::default();
        let mut value = false;
        let mut draw = |events| {
            let (row, _) = frame(&ctx, events, |ui| {
                let align = if rtl { Align::Max } else { Align::Min };
                ui.with_layout(Layout::top_down(align), |ui| {
                    let mut switch = SwitchPreference::new("Power", &mut value);
                    if let Some(reverse) = direction {
                        switch = switch.reverse_direction(reverse);
                    }
                    ui.add(switch)
                })
                .inner
            });
            (row, value)
        };
        let rect = draw(vec![]).0.rect;
        let center = if rtl {
            rect.left_center() + vec2(40.5, 0.)
        } else {
            rect.right_center() - vec2(40.5, 0.)
        };
        let reverse = direction.unwrap_or(rtl);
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
fn preference_rows_announce_one_role_on_focus_and_activation() {
    use egui::output::OutputEvent;

    fn announcement(output: &FullOutput) -> &OutputEvent {
        let mut events = output
            .platform_output
            .events
            .iter()
            .filter(|e| e.widget_info().label.as_deref() == Some("Setting"));
        let event = events.next().expect("missing row announcement");
        assert!(
            events.next().is_none(),
            "{:?}",
            output.platform_output.events
        );
        event
    }

    for (kind, role, before, after) in [
        ("switch", WidgetType::Checkbox, Some(false), Some(true)),
        ("check", WidgetType::Checkbox, Some(false), Some(true)),
        ("mixed", WidgetType::Checkbox, None, None),
        ("radio", WidgetType::RadioButton, Some(true), Some(true)),
        ("arrow", WidgetType::Button, None, None),
        ("dropdown", WidgetType::ComboBox, None, None),
        ("spinner", WidgetType::ComboBox, None, None),
        ("glass", WidgetType::ComboBox, None, None),
    ] {
        let ctx = Context::default();
        let mut checked = false;
        let mut selected = 0;
        let mut draw = |events, focus: Option<egui::Id>, enabled: bool| {
            frame(&ctx, events, |ui| {
                if let Some(id) = focus {
                    ui.memory_mut(|m| m.request_focus(id));
                }
                if !enabled {
                    ui.disable();
                }
                let name = "Setting";
                let labels = ["A", "B"];
                match kind {
                    "switch" => ui.add(SwitchPreference::new(name, &mut checked)),
                    "check" => ui.add(CheckboxPreference::new(name, &mut checked)),
                    "mixed" => ui.add(CheckboxPreference::controlled(
                        name,
                        ToggleableState::Indeterminate,
                    )),
                    "radio" => ui.add(RadioButtonPreference::new(name, true)),
                    "arrow" => ui.add(ArrowPreference::new(name)),
                    "dropdown" => {
                        ui.add(crate::DropdownPreference::new(name, &mut selected, &labels))
                    }
                    "spinner" => {
                        ui.add(crate::SpinnerPreference::new(name, &mut selected, &labels))
                    }
                    "glass" => ui.add(crate::GlassDropdownPreference::new(
                        name,
                        &mut selected,
                        &labels,
                    )),
                    _ => unreachable!(),
                }
            })
        };
        let id = draw(vec![], None, true).0.id;
        let (row, out) = draw(keyboard(Key::Enter, true), Some(id), false);
        assert!(!row.enabled() && !row.clicked() && !row.changed());
        assert!(
            !out.platform_output
                .events
                .iter()
                .any(|e| matches!(e, OutputEvent::Clicked(_)))
        );
        row.surrender_focus();
        draw(keyboard(Key::Enter, false), None, true);
        let (row, out) = draw(vec![], Some(id), true);
        assert!(row.has_focus(), "{kind}");
        let OutputEvent::FocusGained(info) = announcement(&out) else {
            panic!("missing focus for {kind}")
        };
        assert_eq!(
            (info.typ, info.enabled, info.selected),
            (role, true, before)
        );
        // Opening a popup can discard the activation pass to measure its rows.
        if role == WidgetType::ComboBox {
            continue;
        }
        let (row, out) = draw(keyboard(Key::Space, true), None, true);
        assert!(row.clicked(), "{kind}");
        let OutputEvent::Clicked(info) = announcement(&out) else {
            panic!("missing activation for {kind}")
        };
        assert_eq!((info.typ, info.enabled, info.selected), (role, true, after));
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
    assert_eq!(action.rect.bottom(), row.inner.rect.top());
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

#[test]
fn untitled_slider_rows_omit_the_title_and_center_short_tracks_in_the_minimum_height() {
    for platform in [false, true] {
        for range in [false, true] {
            for (margin, top, height) in [(16, 24., 68.), (0, 18., 56.)] {
                let ctx = Context::default();
                crate::typography::set_platform_metrics(&ctx, platform);
                let (row, output) = frame(&ctx, vec![], |ui| {
                    ui.scope(|ui| {
                        if range {
                            RangeSliderPreference::untitled(&mut [0., 1.], 0.0..=1.)
                                .inside_margin(Margin::same(margin))
                                .show(ui)
                        } else {
                            SliderPreference::untitled(&mut 0.5, 0.0..=1.)
                                .inside_margin(Margin::same(margin))
                                .show(ui)
                        }
                    })
                });
                let track = row.inner.inner.rect;
                assert_eq!(track.top() - row.response.rect.top(), top);
                assert_eq!(track.height(), 28.);
                assert_eq!(row.response.rect.height(), height);
                assert!(
                    !output
                        .shapes
                        .iter()
                        .any(|s| matches!(s.shape, Shape::Text(_)))
                );
            }
        }
    }
}

#[test]
fn untitled_slider_keeps_summary_and_uses_the_tallest_action_above_the_track() {
    for action in [false, true] {
        let ctx = Context::default();
        let (row, output) = frame(&ctx, vec![], |ui| {
            let mut value = 0.5;
            let mut row = SliderPreference::untitled(&mut value, 0.0..=1.).summary("Gain");
            if action {
                row = row.start_action(|ui| {
                    ui.allocate_space(vec2(12., 36.));
                });
            }
            row.show(ui)
        });
        let header = if action { 36. } else { 20. };
        assert_eq!(
            row.inner.rect.top() - row.response.rect.top(),
            16. + header + 8.
        );
        assert!(
            output
                .shapes
                .iter()
                .any(|s| { matches!(&s.shape, Shape::Text(t) if t.galley.text() == "Gain") })
        );
    }
}

#[test]
fn narrow_slider_insets_allow_the_configured_track_and_preserve_asymmetry() {
    let asymmetric = Margin {
        left: 30,
        right: 4,
        ..Margin::same(16)
    };
    for align in [Align::Min, Align::Max] {
        for range in [false, true] {
            for (margin, thickness, left, right) in
                [(Margin::same(16), 48., 9., 9.), (asymmetric, 28., 30., 4.)]
            {
                let (row, _) = frame(&Context::default(), vec![], |ui| {
                    let mut narrow = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(Rect::from_min_size(Pos2::ZERO, vec2(68., 180.)))
                            .layout(Layout::top_down(align)),
                    );
                    if range {
                        RangeSliderPreference::new("A", &mut [0., 1.], 0.0..=1.)
                            .inside_margin(margin)
                            .thickness(thickness)
                            .thickness(f32::NAN)
                            .show(&mut narrow)
                    } else {
                        SliderPreference::new("A", &mut 0.5, 0.0..=1.)
                            .inside_margin(margin)
                            .thickness(thickness)
                            .thickness(0.)
                            .show(&mut narrow)
                    }
                });
                let track = row.inner.rect;
                assert_eq!(track.height(), thickness);
                assert!(track.width() > thickness);
                assert_eq!(track.left(), left);
                assert_eq!(track.right(), 68. - right);
            }
        }
    }
}

#[test]
fn slider_preferences_forward_track_haptics_and_keep_headers_silent() {
    use crate::HapticFeedbackType::{GestureThresholdActivate, TextHandleMove};
    for range in [false, true] {
        for effect in [
            None,
            Some(SliderHapticEffect::None),
            Some(SliderHapticEffect::Step),
        ] {
            let ctx = Context::default();
            let mut value = 0.25;
            let mut values = [0.25, 0.75];
            let mut draw = |events| {
                let (row, _) = frame(&ctx, events, |ui| {
                    if range {
                        let mut row = RangeSliderPreference::new("Bounds", &mut values, 0.0..=1.)
                            .clickable()
                            .key_points(&[0.5]);
                        if let Some(mode) = effect {
                            row = row.haptic_effect(mode);
                        }
                        row.show_with_finished(ui)
                    } else {
                        let mut row = SliderPreference::new("Level", &mut value, 0.0..=1.)
                            .clickable()
                            .key_points(&[0.5]);
                        if let Some(mode) = effect {
                            row = row.haptic_effect(mode);
                        }
                        row.show_with_finished(ui)
                    }
                });
                let events = crate::take_haptic_events(&ctx);
                assert!(events.iter().all(|e| e.source == row.inner.response.id));
                (row, events.into_iter().map(|e| e.kind).collect::<Vec<_>>())
            };
            let (initial, idle) = draw(vec![]);
            assert!(idle.is_empty());
            let title = initial.response.rect.center();
            assert!(draw(pointer(title, true)).1.is_empty());
            let (header, events) = draw(pointer(title, false));
            assert!(header.response.clicked() && events.is_empty());
            let track = initial.inner.response.rect;
            let at = |t: f32| {
                let x = track.height() * 0.5 + t * (track.width() - track.height());
                track.left_center() + vec2(x, 0.)
            };
            assert!(draw(pointer(at(0.25), true)).1.is_empty());
            assert!(draw(vec![Event::PointerMoved(at(0.4))]).1.is_empty());
            let (_, mark) = draw(vec![Event::PointerMoved(at(0.5))]);
            if effect == Some(SliderHapticEffect::Step) {
                assert_eq!(mark, [TextHandleMove]);
            } else {
                assert!(mark.is_empty());
            }
            let (_, edge) = draw(vec![Event::PointerMoved(at(0.))]);
            if effect == Some(SliderHapticEffect::None) {
                assert!(edge.is_empty());
            } else {
                assert_eq!(edge, [GestureThresholdActivate]);
            }
            let (release, events) = draw(pointer(at(0.), false));
            assert!(release.inner.finished && events.is_empty());
        }
    }
}

#[test]
fn slider_and_range_report_completion_on_unchanged_taps_but_not_header_clicks() {
    for range in [false, true] {
        let ctx = Context::default();
        let mut value = 0.;
        let mut values = [0., 1.];
        let mut draw = |events| {
            frame(&ctx, events, |ui| {
                if range {
                    RangeSliderPreference::new("Gain", &mut values, 0.0..=1.)
                        .thickness(36.)
                        .clickable()
                        .show_with_finished(ui)
                } else {
                    SliderPreference::new("Gain", &mut value, 0.0..=1.)
                        .thickness(36.)
                        .clickable()
                        .show_with_finished(ui)
                }
            })
            .0
        };
        let initial = draw(vec![]);
        let track = initial.inner.response.rect;
        assert_eq!(track.height(), 36.);
        let title = initial.response.rect.center();
        draw(pointer(title, true));
        let header = draw(pointer(title, false));
        assert!(header.response.clicked() && !header.inner.finished);
        let knob = track.left_center() + vec2(18., 0.);
        assert!(!draw(pointer(knob, true)).inner.finished);
        let edit = draw(pointer(knob, false));
        assert!(edit.inner.finished && !edit.inner.response.changed());
        assert!(!edit.response.clicked());
        edit.inner.response.request_focus();
        assert!(!draw(vec![]).inner.finished);
        let key = draw(keyboard(Key::ArrowRight, true));
        assert!(key.inner.response.changed() && key.inner.finished);
        assert!(!key.response.clicked());
        assert!(!draw(keyboard(Key::ArrowRight, false)).inner.finished);
        key.response.request_focus();
        let heading = draw(keyboard(Key::Enter, true));
        assert!(heading.response.clicked());
        assert!(!heading.inner.response.changed() && !heading.inner.finished);
    }
}
