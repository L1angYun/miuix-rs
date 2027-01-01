// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{
    CentralPanel, Context, Event, Frame, FullOutput, Id, ImeEvent, Key, Margin, Modifiers,
    OutputCommand, PointerButton, Pos2, RawInput, Rect, Response, Shape, Ui,
    text::{CCursor, CCursorRange},
    text_edit::TextEditState,
    vec2,
};
use std::cell::Cell;

mod options;
mod secure;

// Inspect the event pass and final painting. A layout retry must not repeat edits.
fn frame<const N: usize>(
    ctx: &Context,
    events: Vec<Event>,
    mut draw: impl FnMut(&mut Ui) -> [Response; N],
) -> ([Response; N], FullOutput) {
    let mut first = None;
    let output = ctx.run(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(380., 580.))),
            events,
            ..Default::default()
        },
        |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let rows = draw(ui);
                if ctx.current_pass_index() == 0 {
                    first = Some(rows);
                    ctx.request_discard("remeasure preference rows");
                } else {
                    assert!(rows.iter().all(|row| !row.changed()));
                }
            });
        },
    );
    assert!(output.platform_output.num_completed_passes > 1);
    (first.unwrap(), output)
}

fn text_rect(output: &FullOutput, text: &str) -> Option<Rect> {
    output.shapes.iter().find_map(|shape| match &shape.shape {
        Shape::Text(t) if t.galley.text() == text => {
            Some(Rect::from_min_size(t.pos, t.galley.size()))
        }
        _ => None,
    })
}

fn pointer(pos: Pos2, pressed: bool) -> Vec<Event> {
    vec![
        Event::PointerMoved(pos),
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        },
    ]
}

fn key(key: Key, modifiers: Modifiers) -> Vec<Event> {
    [true, false]
        .map(|pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        })
        .to_vec()
}

#[test]
fn title_and_row_padding_focus_the_same_single_line_editor() {
    let ctx = Context::default();
    let id = Id::new("address");
    let margin = Margin::same(16);
    let mut value = String::new();
    let mut draw = |events| {
        let ([row], out) = frame(&ctx, events, |ui| {
            [ui.add(
                TextFieldPreference::new("IP address", &mut value)
                    .id(id)
                    .inside_margin(margin)
                    .placeholder("192.168.1.128"),
            )]
        });
        assert_eq!(row.id, id);
        (row, out)
    };
    let (_, idle) = draw(vec![]);
    let title = text_rect(&idle, "IP address").unwrap();
    assert!(text_rect(&idle, "192.168.1.128").is_some());
    let inset = title.left_center() - vec2(f32::from(margin.left) * 0.5, 0.);
    for pos in [title.center(), inset] {
        draw(pointer(pos, true));
        let (row, out) = draw(pointer(pos, false));
        assert!(row.has_focus() && !row.changed());
        let caret = out.platform_output.ime.unwrap().cursor_rect.center();
        assert!(caret.x > title.right() && row.rect.contains(caret));
        if pos == title.center() {
            row.surrender_focus();
        }
    }
    let (row, filled) = draw(vec![Event::Paste("A\nB".into())]);
    assert!(row.changed() && row.has_focus());
    assert!(text_rect(&filled, "A B").is_some());
    assert!(text_rect(&filled, "192.168.1.128").is_none());
    assert_eq!(value, "A B");
}

#[test]
fn first_tap_and_desktop_caret_follow_the_end_aligned_editor() {
    const INK: Color32 = Color32::from_rgb(31, 62, 99);
    for scale in [1., 1.75, 2.5] {
        let ctx = crate::typography::test_metrics_context(true);
        ctx.set_pixels_per_point(scale);
        ctx.style_mut(|s| s.visuals.text_cursor.blink = false);
        let mut value = String::new();
        let mut draw = |events| {
            let ([row], out) = frame(&ctx, events, |ui| {
                [ui.add(
                    TextFieldPreference::new("Name", &mut value)
                        .placeholder("Enter name")
                        .cursor_color(INK),
                )]
            });
            let line = out.shapes.iter().find_map(|s| match &s.shape {
                Shape::LineSegment { points, stroke } if stroke.color == INK => {
                    Some((*points, stroke.width))
                }
                _ => None,
            });
            (row, out.platform_output.ime, line)
        };
        let rect = draw(vec![]).0.rect;
        let pos = rect.center() + vec2(rect.width() / 4., 0.);
        for events in [pointer(pos, true), vec![]] {
            let (row, ime, line) = draw(events);
            assert!(row.has_focus() && ime.is_some());
            assert!(line.is_none(), "the first tap has not finished");
        }
        for events in [
            pointer(pos, false),
            vec![Event::Ime(ImeEvent::Commit("Mi".into()))],
            key(Key::ArrowLeft, Modifiers::NONE),
            key(Key::Delete, Modifiers::NONE),
            key(Key::Backspace, Modifiers::NONE),
        ] {
            let (_, ime, line) = draw(events);
            let ime = ime.unwrap();
            let ([top, bottom], width) = line.unwrap();
            assert!((width * scale - scale.floor().max(1.)).abs() < 0.001);
            let x = ime.cursor_rect.center().x.min(ime.rect.right() - width);
            assert!((top.x - width * 0.5 - x).abs() < 0.001);
            assert!(top.y > ime.cursor_rect.top() && bottom.y < ime.cursor_rect.bottom());
        }
        assert!(draw(vec![Event::Text("AB".into())]).2.is_some());
        assert!(draw(key(Key::A, Modifiers::COMMAND)).2.is_none());
        assert_eq!(value, "AB");
    }
}

#[test]
fn delete_at_the_start_of_end_aligned_text_works_on_the_first_pointer_press() {
    for same_batch in [false, true] {
        let ctx = Context::default();
        let mut value = "X".to_owned();
        let mut draw = |events| {
            frame(&ctx, events, |ui| {
                [ui.add(TextFieldPreference::new("Name", &mut value).placeholder("Empty"))]
            })
        };
        let ([row], initial) = draw(vec![]);
        assert!(!row.has_focus());
        let start = text_rect(&initial, "X").unwrap().left_center();
        let mut events = pointer(start, true);
        if !same_batch {
            let ([row], _) = draw(std::mem::take(&mut events));
            assert!(row.has_focus() && !row.changed());
        }
        events.extend(key(Key::Delete, Modifiers::NONE));
        let ([row], out) = draw(events);
        assert!(row.has_focus() && row.changed());
        assert!(value.is_empty());
        assert!(text_rect(&out, "Empty").is_some());
    }
}

#[test]
fn preedit_and_candidate_enter_preserve_the_external_selection_until_commit() {
    let ctx = Context::default();
    let mut value = "A😀B".to_owned();
    let mut state = TextEditState::default();
    let selection = CCursorRange::two(CCursor::new(2), CCursor::new(1));
    state.cursor.set_char_range(Some(selection));
    let actions = Cell::new(0);
    let mut draw = |events| {
        let ([row], out) = frame(&ctx, events, |ui| {
            [ui.add(
                TextFieldPreference::new("Device name", &mut value)
                    .state(&mut state)
                    .keyboard_type(PreferenceKeyboardType::Text)
                    .on_keyboard_action(|| actions.set(actions.get() + 1)),
            )]
        });
        (row, out, value.clone(), state.cursor.char_range().unwrap())
    };
    draw(vec![]).0.request_focus();
    for events in [
        vec![
            Event::Ime(ImeEvent::Enabled),
            Event::Ime(ImeEvent::Preedit("ni".into())),
        ],
        key(Key::Enter, Modifiers::NONE),
    ] {
        let (row, out, model, range) = draw(events);
        assert!(row.has_focus() && !row.changed());
        assert_eq!(model, "A😀B");
        assert_eq!(range, selection);
        assert!(text_rect(&out, "AniB").is_some());
        assert!(out.platform_output.ime.is_some());
        assert_eq!(actions.get(), 0);
    }
    let mut commit = vec![Event::Ime(ImeEvent::Commit("你".into()))];
    commit.extend(key(Key::Enter, Modifiers::NONE));
    let (row, out, model, range) = draw(commit);
    assert!(row.has_focus() && row.changed());
    assert_eq!(model, "A你B");
    assert!(text_rect(&out, "A你B").is_some());
    assert_eq!(range.single().unwrap().index, 2);
    assert_eq!(actions.get(), 0);
    draw(key(Key::Enter, Modifiers::NONE));
    assert_eq!(actions.get(), 1);
}

#[test]
fn numeric_hint_identifies_an_untitled_row_without_affecting_scalar_offsets() {
    for (title, expected) in [("", "١٢٣"), ("前缀", "前缀")] {
        let ctx = Context::default();
        let mut value = String::new();
        let mut state = TextEditState::default();
        let mut draw = |events| {
            let ([row], out) = frame(&ctx, events, |ui| {
                [ui.add(
                    TextFieldPreference::new(title, &mut value)
                        .state(&mut state)
                        .keyboard_type(PreferenceKeyboardType::Number)
                        .placeholder("١٢٣"),
                )]
            });
            (row, out, state.cursor.char_range())
        };
        draw(vec![]).0.request_focus();
        let (row, out, range) = draw(vec![Event::Paste("٣𝟠".into())]);
        assert!(row.changed());
        assert_eq!(range.unwrap().single().unwrap().index, 2);
        assert!(out.platform_output.events.iter().any(|event| {
            let info = event.widget_info();
            info.hint_text.as_deref() == Some(expected)
                && info.current_text_value.as_deref() == Some("٣𝟠")
        }));
        let (_, _, range) = draw(key(Key::ArrowLeft, Modifiers::SHIFT));
        assert_eq!(range.unwrap().as_sorted_char_range(), 1..2);
        assert_eq!(value, "٣𝟠");
    }
}

#[test]
fn rejected_paste_keeps_the_selection_and_an_accepted_edit_is_transformed_once() {
    let ctx = Context::default();
    let mut value = "24".to_owned();
    let mut state = TextEditState::default();
    let selected = CCursorRange::two(CCursor::new(1), CCursor::new(2));
    state.cursor.set_char_range(Some(selected));
    let calls = Cell::new(0);
    let mut draw = |events| {
        let ([row], _) = frame(&ctx, events, |ui| {
            [ui.add(
                TextFieldPreference::new("Prefix length", &mut value)
                    .state(&mut state)
                    .keyboard_type(PreferenceKeyboardType::Number)
                    .input_transformation(|s| {
                        calls.set(calls.get() + 1);
                        if s == "0" {
                            String::new()
                        } else {
                            format!("0{s}")
                        }
                    }),
            )]
        });
        (row, value.clone(), state.cursor.char_range().unwrap())
    };
    draw(vec![]).0.request_focus();
    assert_eq!(calls.get(), 0);
    let (row, model, range) = draw(vec![Event::Paste("0".into())]);
    assert!(!row.changed());
    assert_eq!(model, "24");
    assert_eq!(range, selected);
    let (row, model, range) = draw(vec![Event::Text("3".into())]);
    assert!(row.changed());
    assert_eq!(model, "203");
    assert_eq!(range.single().unwrap().index, 3);
    assert_eq!(calls.get(), 2);
}

#[test]
fn read_only_allows_copy_while_disabled_drops_and_refuses_focus() {
    let ctx = Context::default();
    let mut value = "Read-only".to_owned();
    let mut draw = |events, enabled| {
        let ([row], out) = frame(&ctx, events, |ui| {
            // Exercise each restriction independently. Disabled rows must
            // reject edits even when their read-only flag is off.
            [ui.add(
                TextFieldPreference::new("Device", &mut value)
                    .read_only(enabled)
                    .enabled(enabled)
                    .input_transformation(|_| panic!("protected row transformed input")),
            )]
        });
        assert_eq!(value, "Read-only");
        assert!(!row.changed() && out.platform_output.ime.is_none());
        (row, out)
    };
    draw(vec![], true).0.request_focus();
    let mut copy = key(Key::A, Modifiers::COMMAND);
    copy.push(Event::Copy);
    let (row, out) = draw(copy, true);
    assert!(row.has_focus());
    assert!(
        out.platform_output
            .commands
            .iter()
            .any(|command| matches!(command, OutputCommand::CopyText(s) if s == "Read-only"))
    );
    let edits = vec![
        Event::Cut,
        Event::Paste("x".into()),
        Event::Ime(ImeEvent::Commit("字".into())),
    ];
    assert!(draw(edits.clone(), true).0.has_focus());
    let (disabled, out) = draw(edits, false);
    assert!(!disabled.has_focus());
    let pos = text_rect(&out, "Device").unwrap().center();
    for events in [
        pointer(pos, true),
        pointer(pos, false),
        vec![Event::Text("y".into())],
    ] {
        assert!(!draw(events, false).0.has_focus());
    }
}

#[test]
fn keyboard_hints_follow_reverse_next_and_only_the_final_pass_reaches_the_host() {
    let ctx = Context::default();
    let prefix = Id::new("prefix");
    let router = Id::new("router");
    let options = PreferenceKeyboardOptions {
        keyboard_type: PreferenceKeyboardType::Number,
        ime_action: PreferenceImeAction::Done,
    };
    let mut value = String::new();
    let mut address = String::new();
    let host = || PreferenceKeyboardOptions::after_run(&ctx, egui::ViewportId::ROOT);
    assert_eq!(host(), None);
    let (_, out) = frame(&ctx, key(Key::Enter, Modifiers::NONE), |ui| {
        if ui.ctx().current_pass_index() == 0 {
            ui.memory_mut(|m| m.request_focus(router));
        }
        let first = ui.add(
            TextFieldPreference::new("Prefix", &mut value)
                .id(prefix)
                .auto_correct_enabled(true)
                .keyboard_options(options),
        );
        let second = ui.add(
            TextFieldPreference::new("Router", &mut address)
                .id(router)
                .ime_action(PreferenceImeAction::Next)
                .next_focus(prefix),
        );
        assert!(first.has_focus() && !second.has_focus());
        assert_eq!(PreferenceKeyboardOptions::focused(ui.ctx()), Some(options));
        assert_eq!(
            PreferenceKeyboardOptions::focused_auto_correct_enabled(ui.ctx()),
            Some(true)
        );
        assert_eq!(
            PreferenceKeyboardOptions::focused_is_password(ui.ctx()),
            Some(false)
        );
        [first, second]
    });
    assert!(out.platform_output.ime.is_some());
    assert_eq!(host(), Some(options));
    let viewport = egui::ViewportId::ROOT;
    assert_eq!(
        PreferenceKeyboardOptions::auto_correct_enabled_after_run(&ctx, viewport),
        Some(true)
    );
    assert_eq!(
        PreferenceKeyboardOptions::is_password_after_run(&ctx, viewport),
        Some(false)
    );

    // A retry may replace an editable field with selectable, read-only text.
    // The first pass's keyboard request must not escape with the final layout.
    let _ = frame(&ctx, vec![Event::Paste("2a".into())], |ui| {
        let read_only = ui.ctx().current_pass_index() != 0;
        let row = ui.add(
            TextFieldPreference::new("Prefix", &mut value)
                .id(prefix)
                .keyboard_options(options)
                .read_only(read_only),
        );
        assert_eq!(
            PreferenceKeyboardOptions::focused(ui.ctx()),
            (!read_only).then_some(options)
        );
        [row]
    });
    assert_eq!(value, "2a");
    assert_eq!(ctx.memory(|m| m.focused()), Some(prefix));
    assert_eq!(host(), None);
    assert_eq!(
        PreferenceKeyboardOptions::auto_correct_enabled_after_run(&ctx, viewport),
        None
    );
    assert_eq!(
        PreferenceKeyboardOptions::is_password_after_run(&ctx, viewport),
        None
    );
}

#[test]
fn next_and_custom_focus_handoffs_consume_the_batch_before_done_clears_focus() {
    for custom in [false, true] {
        let ctx = Context::default();
        let (first_id, next_id) = (Id::new("address"), Id::new("router"));
        let mut address = "old".to_owned();
        let mut router = "R".to_owned();
        let mut receiver = TextEditState::default();
        receiver
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(1))));
        let actions = Cell::new(0_usize);
        let mut draw = |events| {
            frame(&ctx, events, |ui| {
                let first = TextFieldPreference::new("IP address", &mut address).id(first_id);
                let first = if custom {
                    first
                        .ime_action(PreferenceImeAction::Default)
                        .on_keyboard_action(|| {
                            actions.set(actions.get() + 1);
                            ctx.memory_mut(|m| m.request_focus(next_id));
                        })
                } else {
                    first.ime_action(PreferenceImeAction::Next)
                };
                [
                    ui.add(first),
                    ui.add(
                        TextFieldPreference::new("Router", &mut router)
                            .id(next_id)
                            .state(&mut receiver)
                            .ime_action(PreferenceImeAction::Done),
                    ),
                ]
            })
        };
        draw(vec![]).0[0].request_focus();
        let mut batch = key(Key::A, Modifiers::COMMAND);
        batch.push(Event::Paste("192.168.1.128".into()));
        batch.extend(key(Key::Enter, Modifiers::NONE));
        let ([first, second], _) = draw(batch);
        assert!(first.changed() && !second.changed());
        let ([first, second], focused) = draw(vec![]);
        assert!(!first.has_focus() && second.has_focus());
        assert!(
            second
                .rect
                .contains(focused.platform_output.ime.unwrap().cursor_rect.center())
        );
        let ([first, second], _) = draw(vec![Event::Text("1".into())]);
        assert!(!first.changed() && second.changed());
        let ([first, second], done) = draw(key(Key::Enter, Modifiers::NONE));
        assert!(!first.has_focus() && !second.has_focus());
        assert!(done.platform_output.ime.is_none());
        assert_eq!(actions.get(), usize::from(custom));
        assert_eq!(address, "192.168.1.128");
        assert_eq!(router, "R1");
    }
}

#[test]
fn a_focus_shortcut_after_select_all_or_copy_does_not_repeat_them_in_the_next_row() {
    for (read_only, copy) in [(false, false), (false, true), (true, true)] {
        let ctx = Context::default();
        let target = Id::new("target");
        let mut source = "192.168.1.128".to_owned();
        let mut router = "192.168.1.1".to_owned();
        let mut receiver = TextEditState::default();
        receiver
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(1))));
        let mut draw = |events| {
            frame(&ctx, events, |ui| {
                let first =
                    ui.add(TextFieldPreference::new("Address", &mut source).read_only(read_only));
                // An application shortcut can hand off focus after the first
                // editor has already handled the user's selection and copy.
                if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F2)) {
                    ui.memory_mut(|m| m.request_focus(target));
                }
                let second = ui.add(
                    TextFieldPreference::new("Router", &mut router)
                        .id(target)
                        .state(&mut receiver),
                );
                [first, second]
            })
        };
        draw(vec![]).0[0].request_focus();
        let mut events = key(Key::A, Modifiers::COMMAND);
        if copy {
            events.push(Event::Copy);
        }
        events.extend(key(Key::F2, Modifiers::NONE));
        let ([first, second], out) = draw(events);
        assert!(second.has_focus() && !first.changed() && !second.changed());
        let mut copied = out
            .platform_output
            .commands
            .iter()
            .filter_map(|cmd| match cmd {
                OutputCommand::CopyText(s) => Some(s.as_str()),
                _ => None,
            });
        assert_eq!(copied.next(), copy.then_some(source.as_str()));
        assert_eq!(copied.next(), None);
        assert_eq!(
            receiver.cursor.char_range().unwrap().as_sorted_char_range(),
            1..1
        );
    }
}

#[test]
fn altgr_text_does_not_select_all_or_delete_the_surrounding_value() {
    let altgr = Modifiers {
        ctrl: true,
        alt: true,
        command: true,
        ..Modifiers::NONE
    };
    for (code, text) in [
        (Key::A, "ą"),
        (Key::H, "ħ"),
        (Key::K, "ķ"),
        (Key::U, "ū"),
        (Key::W, "ŵ"),
    ] {
        let ctx = Context::default();
        let mut value = "abCD".to_owned();
        let mut state = TextEditState::default();
        state
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(2))));
        let mut draw = |events| {
            frame(&ctx, events, |ui| {
                [ui.add(TextFieldPreference::new("Name", &mut value).state(&mut state))]
            })
        };
        draw(vec![]).0[0].request_focus();
        // The desktop host sends the printable text immediately after
        // the key press, before releasing the same key.
        let mut events = key(code, altgr);
        events.insert(1, Event::Text(text.into()));
        let ([row], _) = draw(events);
        assert!(row.changed() && row.has_focus());
        assert_eq!(value, format!("ab{text}CD"));
        assert_eq!(
            state.cursor.char_range().unwrap().single().unwrap().index,
            3
        );
    }
}

#[test]
fn bound_newline_displays_as_a_space_across_read_only_copy_and_ime_cancel() {
    let ctx = Context::default();
    let mut value = "A😀\nB".to_owned();
    let mut state = TextEditState::default();
    let selection = CCursorRange::two(CCursor::new(3), CCursor::new(2));
    state.cursor.set_char_range(Some(selection));
    let mut draw = |events, read_only| {
        let ([row], out) = frame(&ctx, events, |ui| {
            [ui.add(
                TextFieldPreference::new("Device", &mut value)
                    .read_only(read_only)
                    .state(&mut state),
            )]
        });
        (row, out, value.clone(), state.cursor.char_range().unwrap())
    };

    draw(vec![], true).0.request_focus();
    let (row, copied, model, range) = draw(vec![Event::Copy], true);
    assert!(row.has_focus() && !row.changed());
    assert_eq!(model, "A😀\nB");
    assert_eq!(range, selection);
    assert!(text_rect(&copied, "A😀 B").is_some());
    assert!(
        copied
            .platform_output
            .commands
            .iter()
            .any(|command| matches!(command, OutputCommand::CopyText(s) if s == "\n"))
    );

    let (row, marked, _, _) = draw(
        vec![
            Event::Ime(ImeEvent::Enabled),
            Event::Ime(ImeEvent::Preedit("mi".into())),
        ],
        false,
    );
    assert!(!row.changed());
    assert!(text_rect(&marked, "A😀miB").is_some());
    let (row, cancelled, model, range) = draw(vec![Event::Ime(ImeEvent::Disabled)], false);
    assert!(row.has_focus() && !row.changed());
    assert_eq!(model, "A😀\nB");
    assert_eq!(range, selection);
    assert!(text_rect(&cancelled, "A😀 B").is_some());

    let (row, _, model, range) = draw(vec![Event::Text("米".into())], false);
    assert!(row.changed());
    assert_eq!(model, "A😀米B");
    assert_eq!(range.single().unwrap().index, 3);
}
