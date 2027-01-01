// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::TextObfuscationMode::{Hidden, RevealLastTyped, System, Visible};

#[test]
fn desktop_default_and_custom_glyphs_are_single_line_password_editors() {
    assert_eq!(TextObfuscationMode::default(), System);
    assert_eq!(TextField::OBFUSCATION_CHARACTER, '\u{2022}');
    for glass in [false, true] {
        let ctx = Context::default();
        let mut text = "你😀".to_owned();
        let mut run = |events, custom| {
            let mut layout = None;
            let (response, output) = frame(&ctx, events, |ui| {
                let report = |result| layout = Some(result);
                if glass {
                    let field = GlassTextField::new(&mut text)
                        .output_formatter(|_, _| panic!("secret reached formatter"))
                        .on_text_layout(report);
                    ui.add(if custom {
                        field.text_obfuscation_character('*')
                    } else {
                        field.text_obfuscation_mode(System)
                    })
                } else {
                    let field = TextField::new(&mut text)
                        .output_transformation(|_| panic!("secret reached mapper"))
                        .on_text_layout(report);
                    ui.add(if custom {
                        field.text_obfuscation_character('*')
                    } else {
                        field.text_obfuscation_mode(System)
                    })
                }
            });
            let layout = layout.unwrap();
            assert_eq!(layout.galley.rows.len(), 1);
            assert!(
                !output
                    .platform_output
                    .commands
                    .iter()
                    .any(|cmd| { matches!(cmd, OutputCommand::CopyText(_)) })
            );
            (response, layout.galley.text().to_owned())
        };
        let (response, masked) = run(vec![], false);
        assert_eq!(masked, "••");
        response.request_focus();
        assert_eq!(run(vec![Event::Text("x".into())], false).1, "•••");
        assert_eq!(run(vec![Event::Paste("a\nb".into())], true).1, "******");
        let mut all = key(Key::A, Modifiers::COMMAND);
        all.extend([Event::Copy, Event::Cut]);
        assert!(!run(all, true).0.changed());
        assert_eq!(text, "你😀xa b");
    }
}

#[test]
fn last_typed_follows_the_caret_and_resets_the_timeout() {
    let ctx = Context::default();
    let mut text = "AB".to_owned();
    let mut state = TextEditState::default();
    state
        .cursor
        .set_char_range(Some(CCursorRange::one(CCursor::new(1))));
    let mut run = |time, events| {
        let mut layout = None;
        let (response, output) = frame(&ctx, events, |ui| {
            ui.input_mut(|i| i.time = time);
            ui.add(
                TextField::new(&mut text)
                    .state(&mut state)
                    .text_obfuscation_mode(RevealLastTyped)
                    .text_obfuscation_character('*')
                    .on_text_layout(|result| layout = Some(result)),
            )
        });
        let layout = layout.unwrap();
        if response.has_focus() {
            assert_eq!(
                layout.cursor_rect,
                Some(output.platform_output.ime.unwrap().cursor_rect)
            );
        }
        (response, layout.galley.text().to_owned())
    };
    run(0., vec![]).0.request_focus();
    assert_eq!(run(1., vec![Event::Text("中".into())]).1, "*中*");
    assert_eq!(run(2., vec![Event::Text("😀".into())]).1, "**😀*");
    assert_eq!(run(3.49, vec![]).1, "**😀*");
    assert_eq!(run(3.5, vec![]).1, "****");
    assert_eq!(text, "A中😀B");
}

#[test]
fn reveal_tracks_accepted_single_insertions_not_preedit_or_replacement() {
    let ctx = Context::default();
    let mut text = String::new();
    let mut run = |events| {
        let mut result = String::new();
        let (response, _) = frame(&ctx, events, |ui| {
            ui.add(
                GlassTextField::new(&mut text)
                    .text_obfuscation_mode(RevealLastTyped)
                    .input_transformation(str::to_uppercase)
                    .accept_insertion(|s| s != "!")
                    .on_text_layout(|layout| result = layout.galley.text().to_owned()),
            )
        });
        (response, result)
    };
    run(vec![]).0.request_focus();
    assert_eq!(run(vec![Event::Text("a".into())]).1, "A");
    assert_eq!(run(vec![Event::Text("!".into())]).1, "•");
    assert_eq!(run(vec![Event::Text("ß".into())]).1, "•••");
    assert_eq!(run(vec![Event::Paste("x".into())]).1, "••••");
    assert_eq!(
        run(vec![Event::Ime(ImeEvent::Preedit("ni".into()))]).1,
        "••••••"
    );
    assert_eq!(
        run(vec![
            Event::Ime(ImeEvent::Preedit(String::new())),
            Event::Ime(ImeEvent::Commit("你".into())),
        ])
        .1,
        "••••你"
    );
    run(key(Key::A, Modifiers::COMMAND));
    assert_eq!(run(vec![Event::Text("y".into())]).1, "•");
    assert_eq!(text, "Y");
}

#[test]
fn changes_to_model_focus_or_visibility_discard_a_pending_reveal() {
    let ctx = Context::default();
    let run = |text: &mut String, events, mode| {
        let mut result = String::new();
        let (response, _) = frame(&ctx, events, |ui| {
            ui.add(
                TextField::new(text)
                    .text_obfuscation_mode(mode)
                    .on_text_layout(|layout| result = layout.galley.text().to_owned()),
            )
        });
        (response, result)
    };
    let mut text = "a".to_owned();
    let typed = || vec![Event::Text("b".into())];
    run(&mut text, vec![], RevealLastTyped).0.request_focus();
    assert_eq!(run(&mut text, typed(), RevealLastTyped).1, "•b");
    text.replace_range(.., "cd");
    assert_eq!(run(&mut text, vec![], RevealLastTyped).1, "••");
    assert_eq!(run(&mut text, typed(), RevealLastTyped).1, "••b");
    assert_eq!(run(&mut text, vec![], Hidden).1, "•••");
    assert_eq!(run(&mut text, vec![], RevealLastTyped).1, "•••");
    let (response, value) = run(&mut text, typed(), RevealLastTyped);
    assert_eq!(value, "•••b");
    response.surrender_focus();
    let (field, hidden) = run(&mut text, vec![], RevealLastTyped);
    assert_eq!(hidden, "••••");
    field.request_focus();
    assert_eq!(run(&mut text, typed(), RevealLastTyped).1, "••••b");
    let blur = vec![Event::WindowFocused(false), Event::WindowFocused(true)];
    assert_eq!(run(&mut text, blur, RevealLastTyped).1, "•••••");
}

#[test]
fn a_layout_retry_keeps_the_reveal_but_a_read_only_pass_cancels_it() {
    let ctx = Context::default();
    let mut text = String::new();
    let mut run = |events, read_only| {
        let mut result = String::new();
        let (response, _) = frame(&ctx, events, |ui| {
            if ui.ctx().current_pass_index() == 0 {
                ui.ctx().request_discard("retry password layout");
            }
            ui.add(
                TextField::new(&mut text)
                    .text_obfuscation_mode(RevealLastTyped)
                    .read_only(read_only)
                    .on_text_layout(|layout| result = layout.galley.text().to_owned()),
            )
        });
        (response, result)
    };
    run(vec![], false).0.request_focus();
    assert_eq!(run(vec![Event::Text("x".into())], false).1, "x");
    assert_eq!(run(vec![Event::Text("y".into())], true).1, "•");
    assert_eq!(run(vec![], false).1, "•");
    assert_eq!(text, "x");
}

#[test]
fn visible_and_partial_passwords_mask_accessibility_and_isolate_undo() {
    let ctx = Context::default();
    let mut state = TextEditState::default();
    let mut text = "ab".to_string();
    let mut run = |events, mode| {
        let mut result = String::new();
        let (response, output) = frame(&ctx, events, |ui| {
            ui.add(
                TextField::new(&mut text)
                    .label("Password")
                    .state(&mut state)
                    .text_obfuscation_character('*')
                    .text_obfuscation_mode(mode)
                    .on_text_layout(|layout| result = layout.galley.text().to_owned()),
            )
        });
        for event in &output.platform_output.events {
            let info = event.widget_info();
            for value in [&info.current_text_value, &info.prev_text_value]
                .into_iter()
                .flatten()
            {
                assert!(value.chars().all(|ch| ch == '•'));
            }
        }
        // AccessKit builds text runs from row glyphs, separately from
        // WidgetInfo events and the application-supplied layout callback.
        let painted = output
            .shapes
            .iter()
            .find_map(|entry| match &entry.shape {
                Shape::Text(t) if t.galley.text() == result => Some(&t.galley),
                _ => None,
            })
            .unwrap();
        assert!(painted.rows[0].glyphs.iter().all(|g| g.chr == '*'));
        assert!(
            !output
                .platform_output
                .commands
                .iter()
                .any(|cmd| matches!(cmd, OutputCommand::CopyText(_)))
        );
        let public = TextEdit::load_state(&ctx, response.id).unwrap();
        for view in [&state, &public] {
            assert!(
                !view
                    .undoer()
                    .has_undo(&(CCursorRange::default(), String::new()))
            );
        }
        (response, result)
    };
    run(vec![], RevealLastTyped).0.request_focus();
    assert_eq!(run(vec![Event::Text("x".into())], RevealLastTyped).1, "**x");
    assert_eq!(run(key(Key::Z, Modifiers::COMMAND), Visible).1, "ab");
    assert_eq!(
        run(key(Key::Y, Modifiers::COMMAND), RevealLastTyped).1,
        "***"
    );
    let mut cut = key(Key::A, Modifiers::COMMAND);
    cut.extend([Event::Copy, Event::Cut]);
    let (response, shown) = run(cut, Visible);
    assert!(!response.changed());
    assert_eq!(shown, "abx");
    assert_eq!(text, "abx");
}
