// SPDX-License-Identifier: GPL-3.0-only

use super::*;

fn retried(
    ctx: &Context,
    events: Vec<Event>,
    mut draw: impl FnMut(&mut Ui) -> Response,
) -> (Response, FullOutput) {
    let mut first = None;
    let (_, out) = frame(ctx, events, |ui| {
        let response = draw(ui);
        if ui.ctx().current_pass_index() == 0 {
            first = Some(response.clone());
            ui.ctx().request_discard("remeasure field");
        } else {
            assert!(!response.changed());
        }
        response
    });
    assert!(out.platform_output.num_completed_passes > 1);
    (first.unwrap(), out)
}

#[test]
fn password_cut_keeps_the_selection_and_the_mark_but_display_mapping_allows_cut() {
    for glass in [false, true] {
        let ctx = Context::default();
        let mut value = "前密钥😀后".to_owned();
        let mut state = TextEditState::default();
        let range = CCursorRange::two(CCursor::new(4), CCursor::new(1));
        state.cursor.set_char_range(Some(range));
        let mask = egui::epaint::text::PASSWORD_REPLACEMENT_CHAR;
        let mut run = |events, password| {
            let (response, out) = retried(&ctx, events, |ui| {
                if glass {
                    ui.add(
                        GlassTextField::new(&mut value)
                            .state(&mut state)
                            .password(password)
                            .output_transformation(|_| mask),
                    )
                } else {
                    ui.add(
                        TextField::new(&mut value)
                            .state(&mut state)
                            .password(password)
                            .output_transformation(|_| mask),
                    )
                }
            });
            if password {
                assert!(!response.changed());
                assert_eq!(value, "前密钥😀后");
                assert!(
                    !out.platform_output
                        .commands
                        .iter()
                        .any(|c| matches!(c, OutputCommand::CopyText(_)))
                );
            }
            (response, out, state.cursor.char_range())
        };
        run(vec![], true).0.request_focus();
        assert_eq!(run(vec![Event::Cut, Event::Copy], true).2, Some(range));
        for events in [
            vec![Event::Ime(ImeEvent::Preedit("ni".into())), Event::Cut],
            vec![Event::Cut],
        ] {
            let (_, out, selection) = run(events, true);
            assert_eq!(selection, Some(range));
            assert!(painted(&out, &mask.to_string().repeat(4)).is_some());
        }
        run(vec![Event::Ime(ImeEvent::Disabled)], true);
        let mut all = key(Key::A, Modifiers::COMMAND);
        all.push(Event::Cut);
        assert_eq!(run(all, true).2.unwrap().as_sorted_char_range(), 0..5);
        let (response, out, _) = run(vec![Event::Cut], false);
        assert!(response.changed());
        assert!(
            out.platform_output
                .commands
                .iter()
                .any(|c| matches!(c, OutputCommand::CopyText(s) if s == "前密钥😀后"))
        );
        assert!(value.is_empty());
    }
}

#[test]
fn native_undo_redo_applies_neither_the_shortcut_nor_the_transform_twice() {
    let ctx = Context::default();
    let mut value = String::new();
    let mut run = |events| {
        let (response, _) = retried(&ctx, events, |ui| {
            ui.add(
                TextField::new(&mut value)
                    .single_line(true)
                    .hint("文字")
                    .input_transformation(|s| format!("{s}！")),
            )
        });
        (response, value.clone())
    };
    run(vec![]).0.request_focus();
    assert_eq!(run(vec![Event::Paste("中文".into())]).1, "中文！");
    for (shortcut, expected) in [(Key::Z, ""), (Key::Y, "中文！")] {
        let (response, actual) = run(key(shortcut, Modifiers::COMMAND));
        assert!(response.changed());
        assert_eq!(actual, expected);
    }
}

#[test]
fn changing_length_and_fragment_rules_can_veto_history_without_consuming_it() {
    let ctx = Context::default();
    let mut value = "数😀米".to_owned();
    let mut state = TextEditState::default();
    state
        .cursor
        .set_char_range(Some(CCursorRange::two(CCursor::new(2), CCursor::new(1))));
    let mut run = |events, utf16, scalars, digits| {
        let (response, _) = retried(&ctx, events, |ui| {
            let mut field = GlassTextField::new(&mut value)
                .state(&mut state)
                .max_length_reject(utf16)
                .char_limit(scalars);
            if digits {
                field = field.accept_insertion(|s| s.chars().all(|c| c.is_ascii_digit()));
            }
            ui.add(field)
        });
        (response, value.clone(), state.cursor.char_range())
    };
    run(vec![], 4, 3, false).0.request_focus();
    let (_, inserted, selection) = run(vec![Event::Paste("3".into())], 4, 3, false);
    assert_eq!(inserted, "数3米");
    let undo = key(Key::Z, Modifiers::COMMAND);
    let redo = key(Key::Y, Modifiers::COMMAND);
    for (utf16, digits) in [(3, false), (4, true)] {
        let (response, text, current) = run(undo.clone(), utf16, 3, digits);
        assert!(!response.changed());
        assert_eq!(text, inserted);
        assert_eq!(current, selection);
    }
    assert_eq!(run(undo, 4, 3, false).1, "数😀米");
    assert!(!run(redo.clone(), 4, 2, false).0.changed());
    assert_eq!(run(redo, 4, 3, true).1, inserted);
}

#[test]
fn two_undos_in_one_batch_retry_the_same_vetoed_snapshot() {
    let ctx = Context::default();
    let mut value = "你".to_owned();
    let attempts = std::cell::Cell::new(0);
    let mut run = |events, check| {
        let (response, _) = retried(&ctx, events, |ui| {
            let mut field = TextField::new(&mut value);
            if check {
                field = field.accept_edit(|old, _, next, _| {
                    assert_eq!((old, next), ("你好", "你"));
                    attempts.set(attempts.get() + 1);
                    attempts.get() == 2
                });
            }
            ui.add(field)
        });
        (response, value.clone())
    };
    run(vec![], false).0.request_focus();
    assert_eq!(run(vec![Event::Text("好".into())], false).1, "你好");
    let mut events = key(Key::Z, Modifiers::COMMAND);
    events.extend(key(Key::Z, Modifiers::COMMAND));
    assert_eq!(run(events, true).1, "你");
    assert_eq!(attempts.get(), 2);
    assert_eq!(run(key(Key::Y, Modifiers::COMMAND), false).1, "你好");
}

#[test]
fn showing_a_password_keeps_both_editors_single_line_and_blocks_cut_and_copy() {
    for glass in [false, true] {
        let ctx = Context::default();
        let mut value = "A😀B".to_owned();
        let mut state = TextEditState::default();
        let selected = CCursorRange::two(CCursor::new(2), CCursor::new(1));
        state.cursor.set_char_range(Some(selected));
        let mut run = |events, visible| {
            let mut layout = None;
            let (response, output) = frame(&ctx, events, |ui| {
                let report = |result| layout = Some(result);
                if glass {
                    ui.add(
                        GlassTextField::new(&mut value)
                            .state(&mut state)
                            .password_with_visibility(visible)
                            .output_formatter(|_, _| panic!("password sent to formatter"))
                            .on_text_layout(report),
                    )
                } else {
                    ui.add(
                        TextField::new(&mut value)
                            .state(&mut state)
                            .password_with_visibility(visible)
                            .output_transformation(|_| panic!("password sent to mapper"))
                            .on_text_layout(report),
                    )
                }
            });
            let layout = layout.unwrap();
            let mask = egui::epaint::text::PASSWORD_REPLACEMENT_CHAR;
            assert!(
                !output
                    .platform_output
                    .commands
                    .iter()
                    .any(|cmd| { matches!(cmd, OutputCommand::CopyText(_)) })
            );
            for event in output.platform_output.events {
                let info = event.widget_info();
                for text in [&info.current_text_value, &info.prev_text_value]
                    .into_iter()
                    .flatten()
                {
                    assert!(text.chars().all(|ch| ch == mask));
                }
            }
            if let Some(cursor) = layout.cursor_rect {
                assert_eq!(cursor, output.platform_output.ime.unwrap().cursor_rect);
            }
            (response, layout, state.cursor.char_range())
        };
        run(vec![], false).0.request_focus();
        let (response, visible, selection) = run(vec![Event::Copy, Event::Cut], true);
        assert!(response.has_focus() && !response.changed());
        assert_eq!(visible.galley.text(), "A😀B");
        assert_eq!(selection, Some(selected));
        let (_, hidden, selection) = run(vec![], false);
        let mask = egui::epaint::text::PASSWORD_REPLACEMENT_CHAR.to_string();
        assert_eq!(hidden.galley.text(), mask.repeat(3));
        assert_eq!(selection, Some(selected));
        let (response, pasted, _) = run(vec![Event::Paste("x\ny".into())], true);
        assert!(response.changed());
        assert_eq!(pasted.galley.text(), "Ax yB");
        assert_eq!(pasted.galley.rows.len(), 1);
        assert_eq!(value, "Ax yB");
    }
}

#[test]
fn toggling_password_visibility_keeps_the_preedit_separate_from_the_selection() {
    let ctx = Context::default();
    let mut value = "A😀B".to_owned();
    let mut state = TextEditState::default();
    let selected = CCursorRange::two(CCursor::new(2), CCursor::new(1));
    state.cursor.set_char_range(Some(selected));
    let mut run = |events, visible| {
        let mut layout = None;
        let (response, _) = frame(&ctx, events, |ui| {
            ui.add(
                TextField::new(&mut value)
                    .state(&mut state)
                    .password_with_visibility(visible)
                    .text_style(TextStyle::new(18.).line_height(2.))
                    .on_text_layout(|result| layout = Some(result)),
            )
        });
        (response, layout.unwrap(), state.cursor.char_range())
    };
    run(vec![], false).0.request_focus();
    let (_, hidden, _) = run(vec![Event::Ime(ImeEvent::Preedit("ni".into()))], false);
    let mask = egui::epaint::text::PASSWORD_REPLACEMENT_CHAR.to_string();
    assert_eq!(hidden.galley.text(), mask.repeat(4));
    let (response, shown, selection) = run(vec![], true);
    assert!(shown.composing && !response.changed());
    assert_eq!(shown.galley.text(), "AniB");
    assert_eq!(shown.cursor_range.unwrap().as_sorted_char_range(), 1..3);
    assert_eq!(selection, Some(selected));
    let (response, committed, _) = run(vec![Event::Ime(ImeEvent::Commit("你".into()))], false);
    assert!(response.changed() && !committed.composing);
    assert_eq!(committed.galley.text(), mask.repeat(3));
    assert_eq!(value, "A你B");
}

#[test]
fn single_line_preedit_matches_commit_and_preserves_the_original_selection() {
    for password in [false, true] {
        let ctx = Context::default();
        let mut value = "AXB".to_owned();
        let mut state = TextEditState::default();
        let selected = CCursorRange::two(CCursor::new(2), CCursor::new(1));
        state.cursor.set_char_range(Some(selected));
        let mut run = |events, single, visible| {
            let mut layout = None;
            let (response, _) = frame(&ctx, events, |ui| {
                let field = TextField::new(&mut value).state(&mut state);
                let field = if password {
                    field.password_with_visibility(visible)
                } else {
                    field.single_line(single)
                };
                ui.add(field.on_text_layout(|result| layout = Some(result)))
            });
            if !response.changed() {
                assert_eq!(value, "AXB");
                assert_eq!(state.cursor.char_range(), Some(selected));
            }
            (response, layout.unwrap())
        };
        run(vec![], false, true).0.request_focus();
        let marked = || vec![Event::Ime(ImeEvent::Preedit("x\r\ny".into()))];
        let (_, initial) = run(marked(), false, true);
        if password {
            assert_eq!(initial.galley.text(), "Ax  yB");
            let (_, hidden) = run(vec![], true, false);
            let mask = egui::epaint::text::PASSWORD_REPLACEMENT_CHAR.to_string();
            assert_eq!(hidden.galley.text(), mask.repeat(6));
        } else {
            assert_eq!(initial.galley.text(), "Ax\r\nyB");
        }
        let (_, candidate) = run(vec![], true, true);
        assert!(candidate.composing);
        assert_eq!(candidate.galley.text(), "Ax  yB");
        assert_eq!(candidate.cursor_range.unwrap().as_sorted_char_range(), 1..5);
        let (_, cancelled) = run(vec![Event::Ime(ImeEvent::Preedit("\n".into()))], true, true);
        assert!(!cancelled.composing);
        assert_eq!(cancelled.galley.text(), "AXB");
        let (_, candidate) = run(marked(), true, true);
        let (response, committed) = run(
            vec![Event::Ime(ImeEvent::Commit("x\r\ny".into()))],
            true,
            true,
        );
        assert!(response.changed() && !committed.composing);
        assert_eq!(candidate.galley.text(), committed.galley.text());
        assert_eq!(value, "Ax  yB");
    }
}

#[test]
fn password_undo_survives_reveal_but_does_not_follow_the_public_state() {
    for glass in [false, true] {
        let ctx = Context::default();
        let mut state = TextEditState::default();
        let mut run = |events, value: &mut String, visible: Option<bool>| {
            let (response, _) = retried(&ctx, events, |ui| {
                if glass {
                    let mut field = GlassTextField::new(value).state(&mut state);
                    if let Some(visible) = visible {
                        field = field.password_with_visibility(visible);
                    }
                    ui.add(field)
                } else {
                    let mut field = TextField::new(value);
                    if let Some(visible) = visible {
                        field = field.password_with_visibility(visible);
                    }
                    ui.add(field)
                }
            });
            if visible.is_some() {
                let stored = TextEdit::load_state(&ctx, response.id).unwrap();
                let probe = (CCursorRange::default(), String::new());
                for public in [&stored, &state] {
                    assert!(!public.undoer().has_undo(&probe));
                }
            }
            response
        };
        let mut value = "ab".to_owned();
        let undo = || key(Key::Z, Modifiers::COMMAND);
        run(vec![], &mut value, Some(false)).request_focus();
        run(vec![Event::Paste("c".into())], &mut value, Some(false));
        assert_eq!(value, "abc");
        assert!(run(undo(), &mut value, Some(true)).changed());
        assert_eq!(value, "ab");
        assert!(run(key(Key::Y, Modifiers::COMMAND), &mut value, Some(false)).changed());
        assert_eq!(value, "abc");
        // Hand the same id and (for glass) the same state to an empty field.
        value.clear();
        assert!(!run(undo(), &mut value, None).changed());
        assert!(value.is_empty());
    }
}

#[test]
fn clearing_a_password_from_the_model_ends_undo_but_user_deletion_does_not() {
    let ctx = Context::default();
    let mut value = "x".to_owned();
    let run = |events, value: &mut String| {
        frame(&ctx, events, |ui| {
            ui.add(TextField::new(value).password(true))
        })
        .0
    };
    run(vec![], &mut value).request_focus();
    run(key(Key::Backspace, Modifiers::NONE), &mut value);
    assert!(value.is_empty());
    let undo = || key(Key::Z, Modifiers::COMMAND);
    assert!(run(undo(), &mut value).changed());
    assert_eq!(value, "x");
    value.clear();
    assert!(!run(undo(), &mut value).changed());
    assert!(value.is_empty());
}

#[test]
fn reusing_a_password_id_cannot_display_the_previous_preedit_as_plain_text() {
    let ctx = Context::default();
    let mut value = String::new();
    let mut run = |events, password| {
        let mut layout = None;
        let (response, _) = retried(&ctx, events, |ui| {
            ui.add(
                TextField::new(&mut value)
                    .password(password)
                    .on_text_layout(|result| layout = Some(result)),
            )
        });
        assert!(value.is_empty() && !response.changed());
        (response, layout.unwrap())
    };
    run(vec![], true).0.request_focus();
    let (_, marked) = run(vec![Event::Ime(ImeEvent::Preedit("ni".into()))], true);
    assert!(marked.composing);
    assert_eq!(
        marked.galley.text(),
        egui::epaint::text::PASSWORD_REPLACEMENT_CHAR
            .to_string()
            .repeat(2)
    );
    let (response, plain) = run(vec![], false);
    assert!(response.has_focus() && !plain.composing);
    assert!(plain.galley.text().is_empty());
}
