// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use egui::{
    CentralPanel, Context, Event, Frame, FullOutput, ImeEvent, Key, Modifiers, OutputCommand, Pos2,
    RawInput, Rect, Shape, TextEdit,
    text::{CCursor, CCursorRange},
    vec2,
};

mod clipboard_history;
mod formatted;
mod ime_handoff;
mod layout;
mod obfuscation;
#[cfg(feature = "accesskit")]
mod password_accesskit;
mod transactions;

fn frame(
    ctx: &Context,
    events: Vec<Event>,
    mut draw: impl FnMut(&mut Ui) -> Response,
) -> (Response, FullOutput) {
    let mut response = None;
    let out = ctx.run(
        RawInput {
            events,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(370., 640.))),
            ..Default::default()
        },
        |ctx| {
            CentralPanel::default()
                .frame(Frame::NONE)
                .show(ctx, |ui| response = Some(draw(ui)));
        },
    );
    (response.unwrap(), out)
}

fn key(key: Key, modifiers: Modifiers) -> Vec<Event> {
    [true, false]
        .map(|pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            modifiers,
            repeat: false,
        })
        .to_vec()
}

fn enter() -> Vec<Event> {
    key(Key::Enter, Modifiers::NONE)
}

fn painted(out: &FullOutput, text: &str) -> Option<Rect> {
    out.shapes.iter().find_map(|s| match &s.shape {
        Shape::Text(t) if t.galley.text() == text => Some(t.visual_bounding_rect()),
        _ => None,
    })
}

#[test]
fn the_four_catalog_fields_accept_done_but_only_the_last_flattens_paste() {
    for n in 0..4 {
        let ctx = Context::default();
        let mut value = String::new();
        let mut run = |events| {
            let (r, _) = frame(&ctx, events, |ui| {
                let editor = TextField::new(&mut value).done(true);
                ui.add(match n {
                    1 => editor.label("With title"),
                    2 => editor.label("State-based (max 20)").max_length_reject(20),
                    3 => editor.hint("Placeholder & SingleLine").single_line(true),
                    _ => editor,
                })
            });
            (r, value.clone())
        };
        let empty = run(vec![]).0;
        empty.request_focus();
        let (edit, value) = run(vec![Event::Paste("a\nb".into())]);
        assert!(edit.has_focus() && edit.changed());
        assert_eq!(value, if n == 3 { "a b" } else { "a\nb" });
        let filled = run(vec![]).0;
        assert_eq!(filled.rect.height() > empty.rect.height(), n != 3);
        let (done, after) = run(enter());
        assert!(!done.has_focus() && !done.changed());
        assert_eq!(after, value);
    }
}

#[test]
fn multiline_enter_validates_the_result_in_utf16_units_and_preserves_rejected_selection() {
    let ctx = Context::default();
    let mut text = "😀x".to_owned();
    let mut run = |events| {
        let (r, _) = frame(&ctx, events, |ui| {
            ui.add(TextField::new(&mut text).max_length_reject(3))
        });
        (r, text.clone())
    };
    let editor = run(vec![]).0;
    editor.request_focus();
    assert!(!run(enter()).0.changed());
    let range = CCursorRange::two(CCursor::new(2), CCursor::new(1));
    let mut state = TextEdit::load_state(&ctx, editor.id).unwrap();
    state.cursor.set_char_range(Some(range));
    TextEdit::store_state(&ctx, editor.id, state);
    assert!(!run(vec![Event::Paste("\n\n".into())]).0.changed());
    assert_eq!(
        TextEdit::load_state(&ctx, editor.id)
            .unwrap()
            .cursor
            .char_range(),
        Some(range)
    );
    let mut batch = enter();
    batch.push(Event::Text("x".into()));
    let (r, value) = run(batch);
    assert!(r.has_focus() && r.changed());
    assert_eq!(value, "😀\n");
}

#[test]
fn coalesced_home_and_paste_validate_only_the_current_line_selection() {
    let ctx = Context::default();
    let mut value = "😀\nx".to_owned();
    let mut run = |events| {
        frame(&ctx, events, |ui| {
            ui.add(TextField::new(&mut value).max_length_reject(4))
        })
        .0
    };
    let r = run(vec![]);
    r.request_focus();
    let mut events = key(Key::Home, Modifiers::SHIFT);
    events.push(Event::Paste("AB".into()));
    let rejected = run(events);
    assert!(
        !rejected.changed(),
        "a line-local selection must not free the previous line"
    );
    assert_eq!(value, "😀\nx");
    let selection = TextEdit::load_state(&ctx, r.id)
        .unwrap()
        .cursor
        .char_range()
        .unwrap();
    assert_eq!(selection.as_sorted_char_range(), 2..3);
}

#[test]
fn soft_wrapped_selection_has_the_same_limit_in_one_or_two_frames() {
    let edit = |same_frame: bool| {
        let ctx = Context::default();
        let mut text = "the quick brown fox".to_string();
        let limit = text.len();
        let mut run = |events| {
            frame(&ctx, events, |ui| {
                ui.add(
                    TextField::new(&mut text)
                        .width(112.)
                        .font(FontId::monospace(18.))
                        .inside_margin(20, 14)
                        .max_length_reject(limit),
                )
            })
            .0
        };
        let r = run(vec![]);
        r.request_focus();
        let mut events = key(Key::Home, Modifiers::SHIFT);
        if !same_frame {
            run(std::mem::take(&mut events));
        }
        events.push(Event::Paste("longer than fox".into()));
        assert!(!run(events).changed());
        let state = TextEdit::load_state(&ctx, r.id).unwrap();
        (text, state.cursor.char_range().unwrap())
    };
    assert_eq!(edit(true), edit(false));
}

#[test]
fn a_rejecting_transform_handles_newline_and_paste_without_leaking_enter() {
    let ctx = Context::default();
    let mut text = "Start".to_owned();
    let mut run = |events| {
        frame(&ctx, events, |ui| {
            let response = ui.add(
                TextField::new(&mut text)
                    .input_transformation(|s| s.trim().to_uppercase())
                    .max_length_reject(7),
            );
            assert!(!ui.input(|i| i.key_pressed(Key::Enter)));
            response
        })
        .0
    };
    run(vec![]).request_focus();
    run(key(Key::A, Modifiers::COMMAND));
    assert!(!run(enter()).changed());
    assert!(!run(vec![Event::Paste(" 12345678 ".into())]).changed());
    assert!(run(vec![Event::Paste(" hello ".into())]).changed());
    assert_eq!(text, "HELLO");
}

#[test]
fn ime_confirmation_does_not_submit_or_insert_a_second_line() {
    for done in [false, true] {
        let ctx = Context::default();
        let mut value = String::new();
        let mut run = |events| {
            let (r, _) = frame(&ctx, events, |ui| {
                ui.add(TextField::new(&mut value).done(done).max_length_reject(10))
            });
            (r, value.clone())
        };
        run(vec![]).0.request_focus();
        run(vec![
            Event::Ime(ImeEvent::Enabled),
            Event::Ime(ImeEvent::Preedit("ni".into())),
        ]);
        let mut events = vec![
            Event::Ime(ImeEvent::Commit("你".into())),
            Event::Ime(ImeEvent::Disabled),
        ];
        events.extend(enter());
        let (r, text) = run(events);
        assert_eq!(text, "你");
        assert!(r.has_focus());
        let (r, text) = run(enter());
        assert_eq!(text, if done { "你" } else { "你\n" });
        assert_eq!(r.has_focus(), !done);
    }
}

#[test]
fn rejected_ime_commit_and_enter_do_not_trigger_done_without_a_preedit() {
    let ctx = Context::default();
    let mut text = String::new();
    let mut run = |events| {
        frame(&ctx, events, |ui| {
            ui.add(
                TextField::new(&mut text)
                    .done(true)
                    .input_transformation(|_| String::new()),
            )
        })
        .0
    };
    run(vec![]).request_focus();
    let mut events = vec![
        Event::Ime(ImeEvent::Enabled),
        Event::Ime(ImeEvent::Commit("字".into())),
    ];
    events.extend(enter());
    let response = run(events);
    assert!(response.has_focus());
    assert!(!response.changed());
    assert!(!run(enter()).has_focus());
    assert!(text.is_empty());
}

#[test]
fn only_an_enabled_mutable_field_dispatches_keyboard_actions() {
    let ctx = Context::default();
    let mut value = String::new();
    let mut actions = 0;
    let mut run = |events, enabled, read_only| {
        let (r, _) = frame(&ctx, events, |ui| {
            ui.add(
                TextField::new(&mut value)
                    .enabled(enabled)
                    .read_only(read_only)
                    .on_keyboard_action(|| actions += 1),
            )
        });
        (r, actions, value.clone())
    };
    run(vec![], true, false).0.request_focus();
    let (r, count, text) = run(key(Key::Enter, Modifiers::SHIFT), true, false);
    assert!(r.changed());
    assert_eq!((count, text.as_str()), (0, "\n"));
    let (r, count, _) = run(enter(), true, false);
    assert!(r.has_focus());
    assert_eq!(count, 1);
    assert_eq!(run(enter(), true, true).1, 1);
    let (r, count, text) = run(enter(), false, false);
    assert_eq!((count, text.as_str()), (1, "\n"));
    assert!(!r.enabled() && !r.has_focus());
}

#[test]
fn soft_wrap_and_bounded_scroll_preserve_a_stable_viewport() {
    let ctx = Context::default();
    let run = |input: &str, mut offset: f32, max| {
        let mut value = input.to_owned();
        let (r, _) = frame(&ctx, vec![], |ui| {
            ui.add(
                TextField::new(&mut value)
                    .width(144.)
                    .max_lines(max)
                    .min_lines(2)
                    .scroll_offset(&mut offset),
            )
        });
        (r.rect.size(), offset)
    };
    let (short, _) = run("", 0., 2);
    let prose = "multiple lines of text are expected at this width";
    let (wrapped, _) = run(prose, 0., usize::MAX);
    let (bounded, offset) = run(prose, 12., 2);
    assert!(wrapped.y > short.y);
    assert_eq!(bounded, short);
    assert!(offset > 0.);
    let (one, _) = run(prose, 0., 0);
    assert!(one.y < short.y);
}

#[test]
fn placeholder_vanishes_while_title_moves_above_the_live_text_and_ime_anchor() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    for placeholder in [false, true] {
        let mut value = String::new();
        let mut run = |events| {
            frame(&ctx, events, |ui| {
                ui.add(
                    TextField::new(&mut value)
                        .id(Id::new(placeholder))
                        .label("Name")
                        .use_label_as_placeholder(placeholder),
                )
            })
        };
        let (r, initial) = run(vec![]);
        assert!(painted(&initial, "Name").is_some());
        r.request_focus();
        let origin = run(vec![]).1.platform_output.ime.unwrap().cursor_rect;
        let (_, out) = run(vec![Event::Text("Alex".into())]);
        let title = painted(&out, "Name");
        assert_eq!(title.is_none(), placeholder);
        let actual = painted(&out, "Alex").unwrap();
        if let Some(t) = title {
            assert!(t.bottom() <= actual.top());
        }
        let shift = out.platform_output.ime.unwrap().cursor_rect.top() - origin.top();
        assert_eq!(shift, if placeholder { 0. } else { 8. });
    }
}

#[test]
fn password_and_single_line_input_protect_the_underlying_editor() {
    let ctx = Context::default();
    let mut value = String::new();
    let mut run = |events| {
        frame(&ctx, events, |ui| {
            ui.add(
                TextField::new(&mut value)
                    .password(true)
                    .output_transformation(|_| panic!("password mapped")),
            )
        })
    };
    run(vec![]).0.request_focus();
    let (_, out) = run(vec![
        Event::Text("a\nb".into()),
        Event::Paste("c\rd".into()),
    ]);
    assert!(painted(&out, "a bc d").is_none());
    run(key(Key::A, Modifiers::COMMAND));
    let (_, out) = run(vec![Event::Copy]);
    assert!(
        !out.platform_output
            .commands
            .iter()
            .any(|c| matches!(c, OutputCommand::CopyText(_)))
    );
    assert!(!run(enter()).0.has_focus());
    assert_eq!(value, "a bc d");
}

#[test]
fn normal_surface_uses_the_three_theme_roles_and_no_idle_border() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut colors = Colors::fixed(false);
    colors.secondary_container = Color32::BLUE;
    colors.on_secondary_container = Color32::YELLOW;
    colors.primary = Color32::GREEN;
    colors.apply(&ctx);
    let mut value = String::new();
    let mut run = || {
        frame(&ctx, vec![], |ui| {
            ui.add(TextField::new(&mut value).label("Label"))
        })
    };
    let (r, out) = run();
    assert!(out.shapes.iter().any(|s| matches!(&s.shape,
        Shape::Path(p) if p.fill == Color32::BLUE && p.stroke.width == 0.)));
    assert!(out.shapes.iter().any(|s| matches!(&s.shape,
        Shape::Text(t) if t.galley.job.sections[0].format.color == Color32::YELLOW)));
    r.request_focus();
    let (_, out) = run();
    assert!(out.shapes.iter().any(|s| matches!(&s.shape,
        Shape::Path(p) if p.closed && p.stroke.width == 2.)));
}
