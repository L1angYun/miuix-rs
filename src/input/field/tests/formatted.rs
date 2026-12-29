// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use std::{cell::Cell, sync::Arc};

fn grouped(source: &str, output: &mut TextFieldOutput) {
    for i in (4..source.chars().count()).step_by(4) {
        output.insert(i, " ");
    }
}

#[test]
fn replacement_prefix_and_suffix_map_scalar_boundaries_in_the_original_string() {
    let ctx = Context::default();
    let mut value = "A😀BC".to_owned();
    let mut layout = None;
    frame(&ctx, vec![], |ui| {
        ui.add(
            TextField::new(&mut value)
                .output_transformation(|_| panic!("superseded"))
                .output_formatter(|_, out| {
                    out.insert(4, ")");
                    out.replace(1..2, "😀😀");
                    out.replace(1..3, "overlap");
                    out.replace(2..3, "");
                    out.insert(0, "(");
                    out.insert(9, "outside");
                })
                .on_text_layout(|result| layout = Some(result)),
        )
    });
    let layout = layout.unwrap();
    assert_eq!(layout.galley.text(), "(A😀😀C)");
    assert_eq!(
        [0, 1, 2, 3, 4].map(|i| layout.original_to_display(i)),
        [1, 2, 4, 4, 6]
    );
    assert_eq!(
        [0, 1, 2, 3, 4, 5, 6].map(|i| layout.display_to_original(i)),
        [0, 0, 1, 2, 3, 4, 4]
    );
    assert_eq!(value, "A😀BC");
}

#[test]
fn undo_and_redo_restore_the_source_and_recompute_the_format() {
    let ctx = Context::default();
    let mut value = String::new();
    let mut run = |events| {
        let mut layout = None;
        let (response, _) = frame(&ctx, events, |ui| {
            ui.add(
                GlassTextField::new(&mut value)
                    .output_formatter(grouped)
                    .on_text_layout(|result| layout = Some(result)),
            )
        });
        (response, layout.unwrap(), value.clone())
    };
    run(vec![]).0.request_focus();
    let (_, inserted, text) = run(vec![Event::Paste("12345678".into())]);
    assert_eq!(text, "12345678");
    assert_eq!(inserted.galley.text(), "1234 5678");
    let (_, undo, text) = run(key(Key::Z, Modifiers::COMMAND));
    assert!(text.is_empty() && undo.galley.text().is_empty());
    let (_, redo, text) = run(key(Key::Y, Modifiers::COMMAND));
    assert_eq!(text, "12345678");
    assert_eq!(redo.galley.text(), "1234 5678");
}

#[test]
fn grouped_selection_copies_and_cuts_only_source_scalars_on_both_surfaces() {
    for glass in [false, true] {
        let ctx = Context::default();
        let mut value = "1234😀678".to_owned();
        let mut state = TextEditState::default();
        let reverse = CCursorRange::two(CCursor::new(6), CCursor::new(2));
        state.cursor.set_char_range(Some(reverse));
        let mut run = |events| {
            let mut layout = None;
            let (response, output) = frame(&ctx, events, |ui| {
                let report = |result| layout = Some(result);
                if glass {
                    ui.add(
                        GlassTextField::new(&mut value)
                            .state(&mut state)
                            .output_formatter(grouped)
                            .on_text_layout(report),
                    )
                } else {
                    ui.add(
                        TextField::new(&mut value)
                            .state(&mut state)
                            .single_line(true)
                            .output_formatter(grouped)
                            .on_text_layout(report),
                    )
                }
            });
            let layout = layout.unwrap();
            assert!(output.shapes.iter().any(|s| {
                matches!(&s.shape, Shape::Text(t) if Arc::ptr_eq(&t.galley, &layout.galley))
            }));
            if let Some(cursor) = layout.cursor_rect {
                assert_eq!(cursor, output.platform_output.ime.unwrap().cursor_rect);
            }
            let copied = output
                .platform_output
                .commands
                .iter()
                .any(|cmd| matches!(cmd, OutputCommand::CopyText(text) if text == "34😀6"));
            (response, layout, state.cursor.char_range(), copied)
        };
        run(vec![]).0.request_focus();
        let (_, layout, original, copied) = run(vec![Event::Copy]);
        assert!(copied);
        assert_eq!(original, Some(reverse));
        assert_eq!(layout.galley.text(), "1234 😀678");
        let selection = layout.cursor_range.unwrap();
        assert_eq!(selection.primary.index, 2);
        assert_eq!(selection.secondary.index, 7);
        for i in 0..=8 {
            assert_eq!(layout.display_to_original(layout.original_to_display(i)), i);
        }
        assert_eq!(layout.display_to_original(4), 4);
        assert_eq!(layout.display_to_original(5), 4);
        let (response, cut, _, copied) = run(vec![Event::Cut]);
        assert!(response.changed() && copied);
        assert_eq!(cut.galley.text(), "1278");
        assert_eq!(value, "1278");
    }
}

#[test]
fn movement_and_backspace_skip_separators_and_erase_an_entire_grapheme() {
    let ctx = Context::default();
    let mut value = "123😀5678".to_owned();
    let mut state = TextEditState::default();
    state
        .cursor
        .set_char_range(Some(CCursorRange::one(CCursor::new(5))));
    let mut run = |events| {
        let mut layout = None;
        let (response, _) = frame(&ctx, events, |ui| {
            ui.add(
                TextField::new(&mut value)
                    .state(&mut state)
                    .output_formatter(grouped)
                    .on_text_layout(|result| layout = Some(result)),
            )
        });
        (
            response,
            layout.unwrap(),
            state.cursor.char_range().unwrap(),
        )
    };
    run(vec![]).0.request_focus();
    let (_, layout, original) = run(key(Key::ArrowLeft, Modifiers::NONE));
    assert_eq!(original.primary.index, 4);
    assert_eq!(layout.cursor_range.unwrap().primary.index, 5);
    let (response, layout, original) = run(key(Key::Backspace, Modifiers::NONE));
    assert!(response.changed());
    assert_eq!(original.primary.index, 3);
    assert_eq!(layout.galley.text(), "1235 678");
    assert_eq!(value, "1235678");
}

#[test]
fn both_edges_of_an_inserted_fragment_target_the_same_validated_paste() {
    for edge in [4, 5, 6] {
        let ctx = Context::default();
        let mut value = "12345678".to_owned();
        let mut run = |events| {
            let mut layout = None;
            let (response, _) = frame(&ctx, events, |ui| {
                ui.add(
                    GlassTextField::new(&mut value)
                        .single_line(true)
                        .output_formatter(|_, out| out.insert(4, "——"))
                        .accept_edit(|_, old, next, selection| {
                            old.primary.index == 4
                                && selection.primary.index == 5
                                && next == "1234X5678"
                        })
                        .on_text_layout(|result| layout = Some(result)),
                )
            });
            (response, layout.unwrap())
        };
        let (_, layout) = run(vec![]);
        let pos = layout.galley.pos_from_cursor(CCursor::new(edge)).center()
            + layout.galley_pos.to_vec2();
        let (response, layout) = run(vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
            Event::Paste("X".into()),
        ]);
        assert!(response.changed());
        assert_eq!(layout.galley.text(), "1234——X5678");
        assert_eq!(value, "1234X5678");
    }
}

#[test]
fn ime_preedit_and_commit_use_display_positions_but_keep_native_state_in_source_positions() {
    let ctx = Context::default();
    let mut value = "1234😀6".to_owned();
    let mut state = TextEditState::default();
    let selection = CCursorRange::two(CCursor::new(5), CCursor::new(4));
    state.cursor.set_char_range(Some(selection));
    let mut run = |events| {
        let mut layout = None;
        let (response, output) = frame(&ctx, events, |ui| {
            ui.add(
                TextField::new(&mut value)
                    .state(&mut state)
                    .text_style(TextStyle::new(18.).line_height(2.))
                    .output_formatter(grouped)
                    .on_text_layout(|result| layout = Some(result)),
            )
        });
        let layout = layout.unwrap();
        if let Some(cursor) = layout.cursor_rect {
            assert_eq!(cursor, output.platform_output.ime.unwrap().cursor_rect);
        }
        (response, layout, state.cursor.char_range())
    };
    run(vec![]).0.request_focus();
    let (r, preview, original) = run(vec![Event::Ime(ImeEvent::Preedit("ni".into()))]);
    assert!(!r.changed() && preview.composing);
    assert_eq!(original, Some(selection));
    assert_eq!(preview.galley.text(), "1234 ni6");
    assert_eq!(preview.cursor_range.unwrap().as_sorted_char_range(), 5..7);
    let (r, committed, original) = run(vec![Event::Ime(ImeEvent::Commit("你".into()))]);
    assert!(r.changed() && !committed.composing);
    assert_eq!(committed.galley.text(), "1234 你6");
    assert_eq!(original.unwrap().primary.index, 5);
    assert_eq!(committed.cursor_range.unwrap().primary.index, 6);
    assert_eq!(value, "1234你6");
}

#[test]
fn password_mode_bypasses_formatters_for_both_the_model_and_preedit() {
    let ctx = Context::default();
    let mut value = "a😀".to_owned();
    let mut run = |events| {
        let mut layout = None;
        let (response, output) = frame(&ctx, events, |ui| {
            ui.add(
                GlassTextField::new(&mut value)
                    .password(true)
                    .output_formatter(|_, _| panic!("formatter received a secret"))
                    .on_text_layout(|result| layout = Some(result)),
            )
        });
        assert!(
            !output
                .platform_output
                .commands
                .iter()
                .any(|cmd| matches!(cmd, OutputCommand::CopyText(_)))
        );
        (response, layout.unwrap())
    };
    run(vec![]).0.request_focus();
    let mut events = key(Key::A, Modifiers::COMMAND);
    events.extend([Event::Copy, Event::Cut]);
    assert!(!run(events).0.changed());
    let (_, preview) = run(vec![Event::Ime(ImeEvent::Preedit("ni".into()))]);
    assert!(preview.composing);
    assert!(
        preview
            .galley
            .text()
            .chars()
            .all(|c| c == egui::epaint::text::PASSWORD_REPLACEMENT_CHAR)
    );
    assert_eq!(value, "a😀");
}

#[test]
fn wrapped_formatting_reuses_the_measurement_and_keeps_source_line_boundaries() {
    let ctx = Context::default();
    let mut value = "abcde\nfghij\n".repeat(64);
    let count = value.chars().count();
    let calls = Cell::new(0);
    let mut run = |events| {
        calls.set(0);
        let mut layout = None;
        let (response, output) = frame(&ctx, events, |ui| {
            ui.add(
                GlassTextField::new(&mut value)
                    .width(110.1)
                    .max_lines(3)
                    .output_formatter(|source, out| {
                        calls.set(calls.get() + 1);
                        grouped(source, out);
                    })
                    .on_text_layout(|result| layout = Some(result)),
            )
        });
        assert_eq!(calls.get(), output.platform_output.num_completed_passes);
        (response, layout.unwrap())
    };
    run(vec![]).0.request_focus();
    let (_, layout) = run(key(Key::ArrowLeft, Modifiers::NONE));
    assert_eq!(
        layout.display_to_original(layout.cursor_range.unwrap().primary.index),
        count - 1
    );
}
