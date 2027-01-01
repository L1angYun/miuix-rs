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
fn standalone_paste_separates_recent_ime_and_typing_in_both_line_modes() {
    for single in [true, false] {
        let ctx = Context::default();
        let mut text = String::new();
        let mut state = TextEditState::default();
        let mut run = |events| {
            let (response, _) = retried(&ctx, events, |ui| {
                ui.add(
                    TextField::new(&mut text)
                        .single_line(single)
                        .state(&mut state),
                )
            });
            (response, text.clone(), state.cursor.char_range())
        };
        run(vec![]).0.request_focus();
        assert_eq!(run(vec![Event::Ime(ImeEvent::Preedit("mi".into()))]).1, "");
        assert_eq!(run(vec![Event::Ime(ImeEvent::Commit("米".into()))]).1, "米");
        let pasted = if single { "米A\tB C" } else { "米A\tB\nC" };
        assert_eq!(run(vec![Event::Paste("A\tB\nC".into())]).1, pasted);
        assert_eq!(run(vec![Event::Text("!".into())]).1, format!("{pasted}!"));
        assert_eq!(run(key(Key::Z, Modifiers::COMMAND)).1, pasted);
        let (_, before, caret) = run(key(Key::Z, Modifiers::COMMAND));
        assert_eq!(before, "米");
        assert_eq!(caret.unwrap().as_sorted_char_range(), 1..1);
        assert_eq!(run(key(Key::Z, Modifiers::COMMAND)).1, "");
        assert_eq!(run(key(Key::Y, Modifiers::COMMAND)).1, "米");
        assert_eq!(run(key(Key::Y, Modifiers::COMMAND)).1, pasted);
        assert_eq!(run(key(Key::Y, Modifiers::COMMAND)).1, format!("{pasted}!"));
    }
}

#[test]
fn standalone_paste_clears_redo_only_after_an_accepted_replacement() {
    let ctx = Context::default();
    let mut text = String::new();
    let mut run = |events| {
        let (response, _) = frame(&ctx, events, |ui| {
            ui.add(
                GlassTextField::new(&mut text)
                    .single_line(true)
                    .input_transformation(|s| format!("{s}#"))
                    .accept_insertion(|s| s != "!#"),
            )
        });
        (response, text.clone())
    };
    run(vec![]).0.request_focus();
    assert_eq!(run(vec![Event::Text("a".into())]).1, "a#");
    assert_eq!(run(vec![Event::Paste("b".into())]).1, "a#b#");
    assert_eq!(run(key(Key::Z, Modifiers::COMMAND)).1, "a#");
    assert!(!run(vec![Event::Paste("!".into())]).0.changed());
    assert_eq!(run(key(Key::Y, Modifiers::COMMAND)).1, "a#b#");
    assert_eq!(run(key(Key::Z, Modifiers::COMMAND)).1, "a#");
    assert_eq!(run(vec![Event::Paste("c".into())]).1, "a#c#");
    let (response, actual) = run(key(Key::Y, Modifiers::COMMAND));
    assert!(!response.changed());
    assert_eq!(actual, "a#c#");
}

#[test]
fn standalone_paste_also_has_its_own_undo_in_queries_and_preferences() {
    for query in [false, true] {
        let ctx = Context::default();
        let mut text = String::new();
        let id = Id::new("paste");
        let mut run = |events| {
            let (response, _) = frame(&ctx, events, |ui| {
                if query {
                    crate::input::query::edit_query(
                        ui,
                        id,
                        &mut text,
                        true,
                        egui::Margin::ZERO,
                        FontId::proportional(17.),
                        |editor| editor,
                    )
                    .0
                } else {
                    ui.add(crate::TextFieldPreference::new("Name", &mut text).id(id))
                }
            });
            (response, text.clone())
        };
        run(vec![]).0.request_focus();
        assert_eq!(run(vec![Event::Text("A".into())]).1, "A");
        assert_eq!(run(vec![Event::Paste("B".into())]).1, "AB");
        assert_eq!(run(vec![Event::Text("C".into())]).1, "ABC");
        assert_eq!(run(key(Key::Z, Modifiers::COMMAND)).1, "AB");
        assert_eq!(run(key(Key::Z, Modifiers::COMMAND)).1, "A");
        assert_eq!(run(key(Key::Y, Modifiers::COMMAND)).1, "AB");
        assert_eq!(run(key(Key::Y, Modifiers::COMMAND)).1, "ABC");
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
fn truncation_cannot_commit_a_prefix_the_same_filter_would_reject_on_redo() {
    for password in [false, true] {
        let ctx = Context::default();
        let mut value = "A旧".to_owned();
        let mut state = TextEditState::default();
        let selected = CCursorRange::two(CCursor::new(2), CCursor::new(1));
        state.cursor.set_char_range(Some(selected));
        let mut run = |events| {
            let (response, _) = frame(&ctx, events, |ui| {
                ui.add(
                    TextField::new(&mut value)
                        .password(password)
                        .state(&mut state)
                        .input_transformation(|s| format!("{s}！"))
                        .accept_insertion(|s| !s.ends_with('米'))
                        .char_limit(3),
                )
            });
            (response, value.clone(), state.cursor.char_range())
        };
        run(vec![]).0.request_focus();
        // "小米！" passes the predicate, but only "小米" fits after "A".
        for events in [
            vec![Event::Paste("小米".into())],
            vec![Event::Ime(ImeEvent::Preedit("xiaomi".into()))],
            vec![Event::Ime(ImeEvent::Commit("小米".into()))],
        ] {
            let (response, text, range) = run(events);
            assert!(!response.changed());
            assert_eq!(text, "A旧");
            assert_eq!(range, Some(selected));
        }
        assert_eq!(run(vec![Event::Paste("中文".into())]).1, "A中文");
        assert_eq!(run(key(Key::Z, Modifiers::COMMAND)).1, "A旧");
        assert_eq!(run(key(Key::Y, Modifiers::COMMAND)).1, "A中文");
    }
}

#[test]
fn history_validates_the_whole_selected_replacement_even_when_its_prefix_matches() {
    for password in [false, true] {
        let ctx = Context::default();
        let mut value = "A中旧B".to_owned();
        let mut state = TextEditState::default();
        let selected = CCursorRange::two(CCursor::new(3), CCursor::new(1));
        state.cursor.set_char_range(Some(selected));
        let mut run = |events| {
            let (response, out) = frame(&ctx, events, |ui| {
                ui.add(
                    TextField::new(&mut value)
                        .password(password)
                        .state(&mut state)
                        .input_transformation(|s| format!("{s}！"))
                        .accept_insertion(|s| s.starts_with('中'))
                        .char_limit(4),
                )
            });
            (
                response,
                value.clone(),
                state.cursor.char_range(),
                out.platform_output.commands,
            )
        };
        run(vec![]).0.request_focus();
        let (_, original, range, _) = run(vec![Event::Ime(ImeEvent::Preedit("zhongwen".into()))]);
        assert_eq!(original, "A中旧B");
        assert_eq!(range, Some(selected));
        let (_, text, end, _) = run(vec![Event::Ime(ImeEvent::Commit("中文".into()))]);
        assert_eq!(text, "A中文B");
        assert_eq!(end.unwrap().as_sorted_char_range(), 3..3);
        // A minimal diff would ask the predicate about "旧" and "文".
        let (undo, old, range, _) = run(key(Key::Z, Modifiers::COMMAND));
        assert!(undo.changed());
        assert_eq!(old, original);
        assert_eq!(range, Some(selected));
        let commands = run(vec![Event::Copy]).3;
        assert_eq!(
            commands
                .iter()
                .any(|c| matches!(c, OutputCommand::CopyText(s) if s == "中旧")),
            !password
        );
        let (redo, restored, range, _) = run(key(Key::Y, Modifiers::COMMAND));
        assert!(redo.changed());
        assert_eq!(restored, text);
        assert_eq!(range, end);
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
fn floating_password_label_identifies_edits_without_exposing_the_value() {
    for glass in [false, true] {
        let ctx = Context::default();
        let mut value = String::new();
        let mut run = |events, visible| {
            frame(&ctx, events, |ui| {
                if glass {
                    ui.add(
                        GlassTextField::new(&mut value)
                            .label("密码")
                            .password_with_visibility(visible),
                    )
                } else {
                    ui.add(
                        TextField::new(&mut value)
                            .label("密码")
                            .password_with_visibility(visible),
                    )
                }
            })
        };
        let (field, empty) = run(vec![], false);
        let labels = empty.shapes.iter().filter(|entry| {
            matches!(&entry.shape, Shape::Text(t) if t.galley.text() == "密码" && !t.galley.rows.is_empty())
        });
        assert_eq!(labels.count(), 1);
        field.request_focus();
        for (visible, count) in [(false, 1), (true, 2)] {
            let (field, output) = run(vec![Event::Text("😀".into())], visible);
            assert!(field.changed());
            let masked = egui::epaint::text::PASSWORD_REPLACEMENT_CHAR
                .to_string()
                .repeat(count);
            assert!(output.platform_output.events.iter().any(|event| {
                let info = event.widget_info();
                info.hint_text.as_deref() == Some("密码")
                    && info.current_text_value.as_deref() == Some(masked.as_str())
            }));
        }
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
fn replacing_a_nonempty_password_starts_new_history_even_at_the_same_length() {
    for glass in [false, true] {
        let ctx = Context::default();
        let mut state = TextEditState::default();
        let mut run = |value: &mut String, events, visible| {
            retried(&ctx, events, |ui| {
                if glass {
                    ui.add(
                        GlassTextField::new(value)
                            .state(&mut state)
                            .password_with_visibility(visible),
                    )
                } else {
                    ui.add(TextField::new(value).password_with_visibility(visible))
                }
            })
            .0
        };
        let mut value = "甲a".to_owned();
        run(&mut value, vec![], false).request_focus();
        run(&mut value, vec![Event::Text("b".into())], false);
        assert_eq!(value, "甲ab");
        // Keep the same allocation and byte count when replacing the model.
        value.replace_range(.., "乙cd");
        let undo = || key(Key::Z, Modifiers::COMMAND);
        assert!(!run(&mut value, undo(), true).changed());
        assert_eq!(value, "乙cd");
        let commit = Event::Ime(ImeEvent::Commit("字".into()));
        assert!(run(&mut value, vec![commit], false).changed());
        assert_eq!(value, "乙cd字");
        assert!(run(&mut value, undo(), true).changed());
        assert_eq!(value, "乙cd");
        assert!(!run(&mut value, undo(), true).changed());
    }
}

#[test]
fn password_undo_ends_on_done_or_a_coalesced_window_blur_and_refocus() {
    for done in [false, true] {
        let ctx = Context::default();
        let mut value = "a".to_owned();
        let mut run = |events| {
            frame(&ctx, events, |ui| {
                ui.add(TextField::new(&mut value).password(true))
            })
            .0
        };
        run(vec![]).request_focus();
        assert!(run(vec![Event::Text("b".into())]).changed());
        let mut events = Vec::new();
        if done {
            let submitted = run(enter());
            assert!(!submitted.has_focus());
            submitted.request_focus();
        } else {
            events.extend([Event::WindowFocused(false), Event::WindowFocused(true)]);
        }
        events.extend(key(Key::Z, Modifiers::COMMAND));
        let response = run(events);
        assert!(response.has_focus() && !response.changed());
        assert_eq!(value, "ab");
    }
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

#[test]
fn switching_a_password_id_discards_late_ime_updates_and_commit_only() {
    for glass in [false, true] {
        let ctx = Context::default();
        let id = Id::new("reused password");
        let run = |text: &mut String, events, password| {
            let mut layout = None;
            let (response, out) = retried(&ctx, events, |ui| {
                let report = |result| layout = Some(result);
                if glass {
                    ui.add(
                        GlassTextField::new(text)
                            .id(id)
                            .password(password)
                            .on_text_layout(report),
                    )
                } else {
                    ui.add(
                        TextField::new(text)
                            .id(id)
                            .password(password)
                            .on_text_layout(report),
                    )
                }
            });
            assert!(out.platform_output.commands.iter().all(|cmd| {
                !matches!(cmd, OutputCommand::CopyText(value) if value.contains('密'))
            }));
            (response, layout.unwrap())
        };
        let mut secret = "A".to_owned();
        let mut plain = String::new();
        run(&mut secret, vec![], true).0.request_focus();
        let mark = |text: &str| Event::Ime(ImeEvent::Preedit(text.into()));
        assert!(run(&mut secret, vec![mark("m")], true).1.composing);
        let (field, layout) = run(&mut plain, vec![mark("mi")], false);
        assert!(!field.changed() && !layout.composing);
        assert_eq!(layout.galley.text(), "");
        run(&mut plain, vec![], false);
        run(&mut plain, vec![Event::Text("x".into())], false);
        assert_eq!(plain, "x");
        // The Win32 bridge emits Enabled even for an existing candidate.
        let mut events = vec![
            Event::Ime(ImeEvent::Enabled),
            Event::Ime(ImeEvent::Commit("密".into())),
        ];
        events.extend(key(Key::A, Modifiers::COMMAND));
        events.push(Event::Copy);
        events.extend(key(Key::End, Modifiers::NONE));
        events.push(Event::Text("ok".into()));
        let (field, _) = run(&mut plain, events, false);
        assert!(field.changed());
        assert_eq!(plain, "xok");
        assert_eq!(secret, "A");
        assert!(run(&mut plain, vec![mark("xin")], false).1.composing);
        run(
            &mut plain,
            vec![Event::Ime(ImeEvent::Commit("新".into()))],
            false,
        );
        assert_eq!(plain, "xok新");
    }
}

#[test]
fn password_handoff_drops_plain_history_without_clearing_other_clones() {
    for external in [false, true] {
        let ctx = Context::default();
        let id = Id::new("private history");
        let mut state = TextEditState::default();
        let run = |state: &mut TextEditState, text: &mut String, events, password| {
            frame(&ctx, events, |ui| {
                let field = TextField::new(text).id(id).password(password);
                ui.add(if external { field.state(state) } else { field })
            })
            .0
        };
        let mut text = "previous".to_owned();
        run(&mut state, &mut text, vec![], false).request_focus();
        run(&mut state, &mut text, vec![], false);
        let old = TextEdit::load_state(&ctx, id).unwrap();
        let probe = (CCursorRange::default(), String::new());
        assert!(old.undoer().has_undo(&probe));
        run(&mut state, &mut text, vec![Event::Text("!".into())], true);
        assert_eq!(text, "previous!");
        let public = TextEdit::load_state(&ctx, id).unwrap();
        assert!(!public.undoer().has_undo(&probe));
        assert!(!state.undoer().has_undo(&probe));
        assert!(old.undoer().has_undo(&probe));
        text.clear();
        let undo = key(Key::Z, Modifiers::COMMAND);
        assert!(!run(&mut state, &mut text, undo, false).changed());
        assert!(text.is_empty());
    }
}

#[test]
fn password_shortcut_and_typing_in_one_batch_cannot_reveal_the_old_suffix() {
    let ctx = Context::default();
    ctx.set_os(egui::os::OperatingSystem::Mac);
    let mut text = "AB".to_owned();
    let mut run = |events| {
        let mut shown = String::new();
        let (response, _) = frame(&ctx, events, |ui| {
            ui.add(
                TextField::new(&mut text)
                    .text_obfuscation_mode(TextObfuscationMode::RevealLastTyped)
                    .on_text_layout(|layout| shown = layout.galley.text().to_owned()),
            )
        });
        (response, shown)
    };
    run(vec![]).0.request_focus();
    let mut events = key(Key::B, Modifiers::CTRL);
    events.push(Event::Text("x".into()));
    // Ctrl+B moves the native caret left before insertion. Using the
    // old caret here would show B even though it was not typed.
    assert_eq!(run(events).1, "•••");
    assert_eq!(run(vec![Event::Text("y".into())]).1, "••y•");
    assert_eq!(text, "AxyB");
}
