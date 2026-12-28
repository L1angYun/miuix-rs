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
