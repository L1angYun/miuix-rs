// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::{GlassSecureTextField, SecureTextField, TextObfuscationMode::*};
use egui::accesskit::{
    Action, ActionData, ActionRequest, Node, NodeId, Role, TextPosition, TextSelection, TreeUpdate,
};

fn node(tree: &TreeUpdate, id: NodeId) -> &Node {
    &tree.nodes.iter().find(|(key, _)| *key == id).unwrap().1
}

fn check_password(output: &FullOutput, id: Id, count: usize) -> (&Node, &Node) {
    let tree = output.platform_output.accesskit_update.as_ref().unwrap();
    let editor = node(tree, NodeId(id.value()));
    assert_eq!(editor.role(), Role::PasswordInput);
    let row = node(tree, editor.children()[0]);
    assert_eq!(row.role(), Role::TextRun);
    let masked = "•".repeat(count);
    assert_eq!(editor.value(), Some(masked.as_str()));
    assert_eq!(row.value(), editor.value());
    assert_eq!(row.character_lengths(), vec!['•'.len_utf8() as u8; count]);
    assert_eq!(
        row.word_lengths()
            .iter()
            .map(|&n| usize::from(n))
            .sum::<usize>(),
        count
    );
    assert!(row.bounds().is_some());
    assert!(row.character_positions().is_none() && row.character_widths().is_none());
    assert!(
        !output
            .platform_output
            .commands
            .iter()
            .any(|cmd| matches!(cmd, OutputCommand::CopyText(_)))
    );
    for event in &output.platform_output.events {
        let info = event.widget_info();
        for text in [&info.current_text_value, &info.prev_text_value]
            .into_iter()
            .flatten()
        {
            assert!(text.chars().all(|ch| ch == '•'));
        }
    }
    (editor, row)
}

#[test]
fn the_tree_never_includes_visible_preedit_or_the_last_typed_character() {
    for glass in [false, true] {
        let ctx = Context::default();
        ctx.enable_accesskit();
        let id = Id::new("secure");
        let mut text = "Wi".to_owned();
        let mut run = |events, mode, expected: &str| {
            let mut layout = None;
            let (response, output) = frame(&ctx, events, |ui| {
                let report = |result| layout = Some(result);
                if glass {
                    ui.add(
                        GlassSecureTextField::new(&mut text)
                            .id(id)
                            .text_obfuscation_mode(mode)
                            .text_obfuscation_character('*')
                            .on_text_layout(report),
                    )
                } else {
                    ui.add(
                        SecureTextField::new(&mut text)
                            .id(id)
                            .text_obfuscation_mode(mode)
                            .text_obfuscation_character('*')
                            .on_text_layout(report),
                    )
                }
            });
            let layout = layout.unwrap();
            assert_eq!(layout.galley.text(), expected);
            let (editor, _) = check_password(&output, id, expected.chars().count());
            let tree = output.platform_output.accesskit_update.as_ref().unwrap();
            for (_, node) in &tree.nodes {
                for field in [
                    node.label(),
                    node.description(),
                    node.placeholder(),
                    node.value(),
                ]
                .into_iter()
                .flatten()
                {
                    assert!(!field.contains("Wi") && !field.contains(['密', '码', '字']));
                }
            }
            if response.has_focus() {
                assert_eq!(tree.focus, NodeId(id.value()));
                let selection = editor.text_selection().unwrap();
                let range = layout.cursor_range.unwrap();
                assert_eq!(selection.anchor.character_index, range.secondary.index);
                assert_eq!(selection.focus.character_index, range.primary.index);
                assert_eq!(selection.focus.node, editor.children()[0]);
            }
            response
        };
        run(vec![], System, "**").request_focus();
        run(vec![], Visible, "Wi");
        run(
            vec![Event::Ime(ImeEvent::Preedit("密码".into()))],
            Visible,
            "Wi密码",
        );
        assert!(!run(vec![Event::Copy, Event::Cut], Hidden, "****").changed());
        run(
            vec![Event::Ime(ImeEvent::Commit("字".into()))],
            RevealLastTyped,
            "**字",
        );
        run(vec![], Visible, "Wi字");
        assert_eq!(text, "Wi字");
    }
}

#[test]
fn accesskit_focus_and_selection_keep_clipboard_and_undo_private() {
    let ctx = Context::default();
    ctx.enable_accesskit();
    let id = Id::new("visible password");
    let target = NodeId(id.value());
    let mut state = TextEditState::default();
    state
        .cursor
        .set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(2))));
    let mut text = "A😀B".to_owned();
    let mut run = |events| {
        let (field, output) = frame(&ctx, events, |ui| {
            ui.add(
                SecureTextField::new(&mut text)
                    .id(id)
                    .state(&mut state)
                    .text_obfuscation_mode(Visible),
            )
        });
        let (editor, _) = check_password(&output, id, text.chars().count());
        let public = TextEdit::load_state(&ctx, id).unwrap();
        for stored in [&state, &public] {
            assert!(
                !stored
                    .undoer()
                    .has_undo(&(CCursorRange::default(), String::new()))
            );
        }
        (
            field,
            editor.children()[0],
            text.clone(),
            state.cursor.char_range(),
        )
    };
    let row = run(vec![]).1;
    let request = |action, data| {
        Event::AccessKitActionRequest(ActionRequest {
            action,
            target,
            data,
        })
    };
    let (field, _, value, _) = run(vec![request(Action::Focus, None), Event::Copy, Event::Cut]);
    assert!(field.has_focus() && !field.changed());
    assert_eq!(value, "A😀B");
    let position = |character_index| TextPosition {
        node: row,
        character_index,
    };
    let range = TextSelection {
        anchor: position(3),
        focus: position(1),
    };
    let select = request(
        Action::SetTextSelection,
        Some(ActionData::SetTextSelection(range)),
    );
    let (field, _, value, cursor) = run(vec![select, Event::Copy, Event::Cut]);
    assert!(!field.changed());
    assert_eq!(value, "A😀B");
    assert_eq!(cursor.unwrap().as_sorted_char_range(), 1..3);
    assert_eq!(run(vec![Event::Text("X".into())]).2, "AX");
    assert_eq!(run(key(Key::Z, Modifiers::COMMAND)).2, "A😀B");
    assert_eq!(run(key(Key::Y, Modifiers::COMMAND)).2, "AX");
}

#[test]
fn equal_length_secrets_have_the_same_accessible_geometry_and_long_runs_keep_all_positions() {
    let ctx = Context::default();
    ctx.enable_accesskit();
    let id = Id::new("metrics");
    let draw = |mut value: String| {
        let mut width = 0.;
        let (_, output) = frame(&ctx, vec![], |ui| {
            ui.add(
                TextField::new(&mut value)
                    .id(id)
                    .password_with_visibility(true)
                    .on_text_layout(|layout| width = layout.galley.size().x),
            )
        });
        let (_, row) = check_password(&output, id, value.chars().count());
        (width, row.bounds().unwrap())
    };
    let narrow = draw("i".repeat(10));
    let wide = draw("W".repeat(10));
    assert!(wide.0 > narrow.0);
    assert_eq!(wide.1, narrow.1);
    draw("W".repeat(520));
}

#[test]
fn password_redaction_is_local_to_the_editor_and_accesskit_remains_opt_in() {
    let ctx = Context::default();
    let id = Id::new("mode");
    let mut value = "public".to_owned();
    let mut run = |password| {
        frame(&ctx, vec![], |ui| {
            ui.add(
                TextField::new(&mut value)
                    .id(id)
                    .single_line(true)
                    .password(password),
            )
        })
        .1
    };
    assert!(run(true).platform_output.accesskit_update.is_none());
    ctx.enable_accesskit();
    check_password(&run(true), id, 6);
    let output = run(false);
    let tree = output.platform_output.accesskit_update.unwrap();
    let field = node(&tree, NodeId(id.value()));
    assert_eq!(field.role(), Role::TextInput);
    let row = node(&tree, field.children()[0]);
    assert_eq!(row.value(), Some("public"));
    assert!(row.character_positions().is_some() && row.character_widths().is_some());
    ctx.disable_accesskit();
    assert!(run(true).platform_output.accesskit_update.is_none());
}

fn select(id: Id, anchor: (NodeId, usize), focus: (NodeId, usize)) -> Event {
    let position = |(node, character_index)| TextPosition {
        node,
        character_index,
    };
    Event::AccessKitActionRequest(ActionRequest {
        action: Action::SetTextSelection,
        target: NodeId(id.value()),
        data: Some(ActionData::SetTextSelection(TextSelection {
            anchor: position(anchor),
            focus: position(focus),
        })),
    })
}

fn replace(id: Id, action: Action, value: &str) -> Event {
    Event::AccessKitActionRequest(ActionRequest {
        action,
        target: NodeId(id.value()),
        data: Some(ActionData::Value(value.into())),
    })
}

#[test]
fn queued_ranges_and_replacements_share_the_native_editor_and_utf16_limit() {
    for password in [false, true] {
        let ctx = Context::default();
        ctx.enable_accesskit();
        let id = Id::new("queued edits");
        let mut value = "A😀B".to_owned();
        let mut draw = |events| {
            let (response, out) = frame(&ctx, events, |ui| {
                let response = ui.add(
                    TextField::new(&mut value)
                        .id(id)
                        .single_line(true)
                        .password(password)
                        .max_length_reject(4)
                        .input_transformation(str::to_uppercase),
                );
                assert!(ui.input(|i| i.events.is_empty()));
                if password {
                    assert!(ui.input(|i| i.raw.events.iter().all(|e| !matches!(
                        e,
                        Event::AccessKitActionRequest(ActionRequest {
                            data: Some(ActionData::Value(_)),
                            ..
                        })
                    ))));
                }
                response
            });
            let tree = out.platform_output.accesskit_update.as_ref().unwrap();
            let editor = node(tree, NodeId(id.value()));
            assert!(editor.supports_action(Action::ReplaceSelectedText));
            if password && !value.is_empty() {
                check_password(&out, id, value.chars().count());
            }
            (
                response.changed(),
                value.clone(),
                editor.children().first().copied(),
            )
        };
        let row = draw(vec![]).2.unwrap();
        let range = |a, b| select(id, (row, a), (row, b));
        let set = |s: &str| replace(id, Action::SetValue, s);
        let insert = |s: &str| replace(id, Action::ReplaceSelectedText, s);

        // A stale select-all must not allow a fifth UTF-16 unit at the end.
        draw(vec![range(3, 0)]);
        let (changed, text, _) = draw(vec![range(3, 3), Event::Text("z".into())]);
        assert!(!changed);
        assert_eq!(text, "A😀B");
        assert_eq!(draw(vec![range(2, 1), Event::Paste("xy".into())]).1, "AXYB");

        // A SetValue followed by a selection must keep that order. The
        // reverse range addresses one scalar, even when it uses two UTF-16 units.
        assert_eq!(draw(vec![set("z😀b"), range(2, 1), insert("q")]).1, "ZQB");
        assert_eq!(
            draw(vec![range(1, 2), set("rejected"), insert("r")]).1,
            "ZRB"
        );
        assert!(!draw(vec![insert("")]).0);
        assert_eq!(draw(vec![range(2, 1), insert("")]).1, "ZB");
        assert_eq!(draw(vec![Event::Ime(ImeEvent::Disabled), set("")]).1, "");
    }
}

#[test]
fn cross_row_replacement_accounts_for_newlines_and_rejects_outdated_ranges() {
    let ctx = Context::default();
    ctx.enable_accesskit();
    let id = Id::new("paragraphs");
    let mut value = "ab\ncd".to_owned();
    let mut draw = |events| {
        let (response, out) = frame(&ctx, events, |ui| {
            ui.add(TextField::new(&mut value).id(id).max_lines(3))
        });
        let tree = out.platform_output.accesskit_update.unwrap();
        let rows = node(&tree, NodeId(id.value())).children().to_vec();
        (response.changed(), value.clone(), rows)
    };
    let rows = draw(vec![]).2;
    let range = select(id, (rows[0], 1), (rows[1], 1));
    let insert = replace(id, Action::ReplaceSelectedText, "X");
    assert_eq!(draw(vec![range.clone(), insert.clone()]).1, "aXd");
    // The original second line no longer exists. A selection that runs
    // past the end of the remaining line is stale as well.
    for stale in [range, select(id, (rows[0], 1), (rows[0], 4))] {
        let (changed, text, _) = draw(vec![stale, insert.clone()]);
        assert!(!changed);
        assert_eq!(text, "aXd");
    }
}

#[test]
fn disabled_and_read_only_passwords_consume_only_their_own_value_requests() {
    for enabled in [false, true] {
        let ctx = Context::default();
        ctx.enable_accesskit();
        let id = Id::new("locked password");
        let other = Id::new("other");
        let mut value = "abc".to_owned();
        let mut sibling = String::new();
        let events = vec![
            replace(id, Action::SetValue, "blocked"),
            replace(id, Action::ReplaceSelectedText, "private"),
            replace(other, Action::SetValue, "public"),
        ];
        let (response, out) = frame(&ctx, events, |ui| {
            let response = ui.add_enabled(
                enabled,
                SecureTextField::new(&mut value).id(id).read_only(enabled),
            );
            assert_eq!(ui.input(|i| i.events.len()), 1);
            ui.input(|i| {
                let values = i.raw.events.iter().filter_map(|event| match event {
                    Event::AccessKitActionRequest(ActionRequest {
                        target,
                        data: Some(ActionData::Value(value)),
                        ..
                    }) => Some((*target, value.as_ref())),
                    _ => None,
                });
                assert!(values.eq([(NodeId(other.value()), "public")]));
            });
            ui.add(TextField::new(&mut sibling).id(other));
            assert!(ui.input(|i| i.events.is_empty()));
            response
        });
        let tree = out.platform_output.accesskit_update.unwrap();
        let field = node(&tree, NodeId(id.value()));
        assert_eq!(field.value(), Some("•••"));
        assert!(!field.supports_action(Action::ReplaceSelectedText));
        assert!(!response.changed());
        assert_eq!(value, "abc");
        assert_eq!(sibling, "public");
    }
}
