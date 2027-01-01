// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::{TextField, TextObfuscationMode};

#[test]
fn reveal_last_typed_hides_paste_and_ends_when_disabled() {
    let ctx = Context::default();
    let mut value = String::new();
    let mut draw = |events, enabled| {
        let ([row], out) = frame(&ctx, events, |ui| {
            [ui.add(
                SecureTextFieldPreference::new("Password", &mut value)
                    .enabled(enabled)
                    .text_obfuscation_mode(TextObfuscationMode::RevealLastTyped)
                    .text_obfuscation_character('#'),
            )]
        });
        (row, out)
    };
    draw(vec![], true).0.request_focus();
    let (_, pasted) = draw(vec![Event::Paste("a".into())], true);
    assert!(text_rect(&pasted, "#").is_some());
    let (_, typed) = draw(vec![Event::Text("b".into())], true);
    assert!(text_rect(&typed, "#b").is_some());
    let (row, disabled) = draw(vec![Event::Text("c".into())], false);
    assert!(!row.changed() && !row.has_focus());
    assert!(text_rect(&disabled, "##").is_some());
    assert_eq!(
        PreferenceKeyboardOptions::after_run(&ctx, egui::ViewportId::ROOT),
        None
    );
    assert_eq!(value, "ab");
}

#[test]
fn hidden_preedit_and_visible_selection_share_clipboard_and_history_protection() {
    let ctx = Context::default();
    let id = Id::new("secret");
    let mut value = "A密😀Z".to_owned();
    let mut state = TextEditState::default();
    let selected = CCursorRange::two(CCursor::new(3), CCursor::new(1));
    state.cursor.set_char_range(Some(selected));
    let mut draw = |events, mode, read_only| {
        let ([row], out) = frame(&ctx, events, |ui| {
            [ui.add(
                SecureTextFieldPreference::new("Password", &mut value)
                    .id(id)
                    .state(&mut state)
                    .read_only(read_only)
                    .text_obfuscation_character('*')
                    .text_obfuscation_mode(mode),
            )]
        });
        let stored = TextEdit::load_state(&ctx, id).unwrap();
        for public in [&stored, &state] {
            assert!(
                !public
                    .undoer()
                    .has_undo(&(CCursorRange::default(), String::new()))
            );
        }
        assert!(
            !out.platform_output
                .commands
                .iter()
                .any(|c| matches!(c, OutputCommand::CopyText(_)))
        );
        assert!(out.platform_output.events.iter().all(|event| {
            let info = event.widget_info();
            [&info.current_text_value, &info.prev_text_value]
                .into_iter()
                .flatten()
                .all(|s| !s.contains(['密', '😀', '你']))
        }));
        (row, out, value.clone(), state.cursor.char_range().unwrap())
    };
    let (row, hidden, _, _) = draw(vec![], TextObfuscationMode::System, false);
    assert!(text_rect(&hidden, "****").is_some());
    row.request_focus();
    for read_only in [false, true] {
        let (row, shown, text, range) = draw(
            vec![Event::Copy, Event::Cut],
            TextObfuscationMode::Visible,
            read_only,
        );
        assert!(!row.changed() && row.has_focus());
        assert_eq!(text, "A密😀Z");
        assert_eq!(range, selected);
        assert!(text_rect(&shown, &text).is_some());
        let hint = PreferenceKeyboardOptions::after_run(&ctx, egui::ViewportId::ROOT);
        assert_eq!(
            hint,
            (!read_only).then_some(PreferenceKeyboardOptions::secure())
        );
    }
    let (row, preedit, text, range) = draw(
        vec![Event::Ime(ImeEvent::Preedit("n".into())), Event::Cut],
        TextObfuscationMode::Hidden,
        false,
    );
    assert!(!row.changed());
    assert_eq!(range, selected);
    assert_eq!(text, "A密😀Z");
    assert!(text_rect(&preedit, "***").is_some());
    assert!(text_rect(&preedit, "AnZ").is_none());
    let (row, committed, text, _) = draw(
        vec![Event::Ime(ImeEvent::Commit("你".into()))],
        TextObfuscationMode::Hidden,
        false,
    );
    assert!(row.changed());
    assert_eq!(text, "A你Z");
    assert!(text_rect(&committed, "***").is_some());
}

#[test]
fn password_next_keeps_secure_defaults_and_pin_rejects_overlong_paste() {
    let ctx = Context::default();
    let mut password = String::new();
    let mut pin = String::new();
    let actions = Cell::new(0);
    let mut draw = |events| {
        let (rows, out) = frame(&ctx, events, |ui| {
            [
                ui.add(
                    SecureTextFieldPreference::new("Password", &mut password)
                        .placeholder("Required")
                        .keyboard_options(PreferenceKeyboardOptions {
                            ime_action: PreferenceImeAction::Next,
                            ..Default::default()
                        })
                        .input_transformation(str::to_uppercase),
                ),
                ui.add(
                    SecureTextFieldPreference::new("PIN", &mut pin)
                        .max_length_reject(6)
                        .keyboard_type(PreferenceKeyboardType::NumberPassword)
                        .ime_action(PreferenceImeAction::Done)
                        .on_keyboard_action(|| actions.set(actions.get() + 1)),
                ),
            ]
        });
        (
            rows,
            out,
            PreferenceKeyboardOptions::after_run(&ctx, egui::ViewportId::ROOT),
        )
    };
    let ([first, _], empty, _) = draw(vec![]);
    assert!(text_rect(&empty, "Required").is_some());
    first.request_focus();
    let (_, filled, options) = draw(vec![Event::Paste("a\nb".into())]);
    let options = options.unwrap();
    assert_eq!(options.keyboard_type, PreferenceKeyboardType::Password);
    assert_eq!(options.ime_action, PreferenceImeAction::Next);
    assert!(!options.auto_correct_enabled());
    assert!(text_rect(&filled, "Required").is_none());
    assert!(
        text_rect(
            &filled,
            &TextField::OBFUSCATION_CHARACTER.to_string().repeat(3)
        )
        .is_some()
    );
    let ([first, second], _, options) = draw(key(Key::Enter, Modifiers::NONE));
    assert!(!first.has_focus() && second.has_focus());
    let options = options.unwrap();
    assert_eq!(
        options.keyboard_type,
        PreferenceKeyboardType::NumberPassword
    );
    assert!(!options.auto_correct_enabled());
    assert!(draw(vec![Event::Text("1234".into())]).0[1].changed());
    assert!(!draw(vec![Event::Paste("😀1".into())]).0[1].changed());
    assert!(draw(vec![Event::Ime(ImeEvent::Commit("😀".into()))]).0[1].changed());
    let (_, out, hint) = draw(key(Key::Enter, Modifiers::NONE));
    assert!(hint.is_none() && out.platform_output.ime.is_none());
    assert_eq!(actions.get(), 1);
    assert_eq!(password, "A B");
    assert_eq!(pin, "1234😀");
}

#[test]
fn a_trailing_action_replaces_only_the_end_inset_and_owns_its_click() {
    for rtl in [false, true] {
        let ctx = Context::default();
        let mut value = "xy".to_owned();
        let clicks = Cell::new(0);
        let mut draw = |events, width, enabled| {
            let mut action = Rect::NOTHING;
            let mut measured = Rect::NOTHING;
            let ([row], out) = frame(&ctx, events, |parent| {
                let mut ui = parent
                    .new_child(UiBuilder::new().ui_stack_info(crate::menus::direction_info(rtl)));
                let mut field = SecureTextFieldPreference::new("Password", &mut value)
                    .inside_margin(Margin {
                        left: 11,
                        right: 23,
                        top: 7,
                        bottom: 9,
                    })
                    .text_obfuscation_character('*')
                    .enabled(enabled);
                if width > 0. {
                    field = field.trailing_content(|ui| {
                        assert_eq!(reading_rtl(ui), rtl);
                        assert_eq!(ui.is_enabled(), enabled);
                        let (rect, response) =
                            ui.allocate_exact_size(vec2(width, 70.), Sense::click());
                        action = rect;
                        if response.clicked() {
                            clicks.set(clicks.get() + 1);
                        }
                    });
                }
                let response = ui.add(field);
                measured = response.rect;
                [response]
            });
            let editor = text_rect(&out, "**").unwrap();
            let inset = if rtl {
                editor.left() - measured.left()
            } else {
                measured.right() - editor.right()
            };
            let expected = if width > 0. {
                width
            } else if rtl {
                11.
            } else {
                23.
            };
            assert!((inset - expected).abs() <= 1., "{inset} vs {expected}");
            if width > 0. {
                assert_eq!(measured.height(), 70.);
                assert_eq!(action.center().y, measured.center().y);
            } else {
                assert_eq!(measured.height(), 56.);
            }
            (row, action.center())
        };
        let (row, _) = draw(vec![], 0., true);
        let _ = draw(vec![], 42., true);
        let (resized, pos) = draw(vec![], 62., true);
        assert_eq!(row.id, resized.id);
        draw(pointer(pos, true), 62., true);
        let (released, _) = draw(pointer(pos, false), 62., true);
        assert!(!released.has_focus() && !released.clicked());
        assert_eq!(clicks.get(), 1);
        assert!(!draw(vec![], 62., false).0.enabled());
        draw(pointer(pos, true), 62., false);
        draw(pointer(pos, false), 62., false);
        assert_eq!(clicks.get(), 1);
        let _ = draw(vec![], 0., true);
    }
}
