// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn changing_keyboard_type_does_not_change_password_semantics_or_opt_into_correction() {
    let ctx = Context::default();
    let viewport = egui::ViewportId::ROOT;
    let id = Id::new("reused-row");
    let mut value = String::new();
    use PreferenceKeyboardType::{Password, Text};
    for (secure, keyboard, correction, expected) in [
        (false, Text, None, true),
        (false, Text, Some(false), false),
        (true, Text, None, false),
        (true, Password, Some(true), true),
        (true, Password, None, false),
        (false, Password, None, false),
    ] {
        let _ = frame(&ctx, vec![], |ui| {
            ui.memory_mut(|m| m.request_focus(id));
            let row = if secure {
                let mut field = SecureTextFieldPreference::new("Secret", &mut value)
                    .text_obfuscation_mode(crate::TextObfuscationMode::Visible);
                if let Some(enabled) = correction {
                    field = field.auto_correct_enabled(enabled);
                }
                ui.add(field.keyboard_type(keyboard).id(id))
            } else {
                let mut field =
                    TextFieldPreference::new("Account", &mut value).keyboard_type(keyboard);
                if let Some(enabled) = correction {
                    field = field.auto_correct_enabled(enabled);
                }
                ui.add(field.id(id))
            };
            assert_eq!(
                PreferenceKeyboardOptions::focused_auto_correct_enabled(&ctx),
                Some(expected)
            );
            assert_eq!(
                PreferenceKeyboardOptions::focused_is_password(&ctx),
                Some(secure)
            );
            [row]
        });
        assert_eq!(
            PreferenceKeyboardOptions::after_run(&ctx, viewport)
                .unwrap()
                .keyboard_type,
            keyboard
        );
        assert_eq!(
            PreferenceKeyboardOptions::auto_correct_enabled_after_run(&ctx, viewport),
            Some(expected)
        );
        assert_eq!(
            PreferenceKeyboardOptions::is_password_after_run(&ctx, viewport),
            Some(secure)
        );
    }
}

#[test]
fn ordinary_port_limit_checks_utf16_after_removing_the_selection() {
    let ctx = Context::default();
    let mut value = "12345".to_owned();
    let mut state = TextEditState::default();
    let selected = CCursorRange::two(CCursor::new(4), CCursor::new(2));
    state.cursor.set_char_range(Some(selected));
    let mut draw = |events| {
        let ([row], _) = frame(&ctx, events, |ui| {
            [ui.add(
                TextFieldPreference::new("Port", &mut value)
                    .state(&mut state)
                    .keyboard_type(PreferenceKeyboardType::Number)
                    .max_length_reject(5),
            )]
        });
        (row, value.clone(), state.cursor.char_range().unwrap())
    };
    draw(vec![]).0.request_focus();
    for events in [
        vec![Event::Paste("😀1".into())],
        vec![Event::Ime(ImeEvent::Preedit("abc".into()))],
        vec![Event::Ime(ImeEvent::Commit("😀1".into()))],
    ] {
        let (row, model, range) = draw(events);
        assert!(!row.changed());
        assert_eq!(model, "12345");
        assert_eq!(range, selected);
    }
    let (row, model, range) = draw(vec![Event::Ime(ImeEvent::Commit("😀".into()))]);
    assert!(row.changed());
    assert_eq!(model, "12😀5");
    assert_eq!(range.single().unwrap().index, 3);
}

#[test]
fn complete_edit_checks_see_single_line_replacements_and_can_reject_deletion() {
    for secure in [false, true] {
        let ctx = Context::default();
        let mut value = "AB".to_owned();
        let mut state = TextEditState::default();
        let selected = CCursorRange::two(CCursor::new(2), CCursor::new(0));
        state.cursor.set_char_range(Some(selected));
        let checks = Cell::new(0);
        let check = |old: &str, before: CCursorRange, next: &str, after: CCursorRange| {
            checks.set(checks.get() + 1);
            if old == "AB" {
                assert_eq!(before, selected);
                assert!(matches!(next, "" | "A B"));
            } else {
                assert_eq!((old, next), ("A B", "A B!"));
            }
            assert_eq!(after.single().unwrap().index, next.chars().count());
            !next.is_empty() && !next.ends_with('!')
        };
        let mut draw = |events| {
            let ([row], _) = frame(&ctx, events, |ui| {
                [if secure {
                    ui.add(
                        SecureTextFieldPreference::new("Secret", &mut value)
                            .state(&mut state)
                            .input_transformation(str::to_uppercase)
                            .accept_edit(check),
                    )
                } else {
                    ui.add(
                        TextFieldPreference::new("Account", &mut value)
                            .state(&mut state)
                            .input_transformation(str::to_uppercase)
                            .accept_edit(check),
                    )
                }]
            });
            (row, value.clone(), state.cursor.char_range().unwrap())
        };
        draw(vec![]).0.request_focus();
        let (row, model, range) = draw(key(Key::Backspace, Modifiers::NONE));
        assert!(!row.changed());
        assert_eq!(model, "AB");
        assert_eq!(range, selected);
        let (row, model, range) = draw(vec![Event::Paste("a\nb".into()), Event::Text("!".into())]);
        assert!(row.changed());
        assert_eq!(model, "A B");
        assert_eq!(range.single().unwrap().index, 3);
        assert_eq!(checks.get(), 3);
    }
}
