// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::{GlassSecureTextField, SecureTextField};
use egui::{
    CentralPanel, Context, Event, Frame, Key, Modifiers, OutputCommand, Pos2, RawInput,
    accesskit::{
        Action, ActionData, ActionRequest, Node, NodeId, Role, TextPosition, TextSelection,
        TreeUpdate,
    },
    text::CCursor,
};

fn request(id: Id, action: Action, data: Option<ActionData>) -> Event {
    Event::AccessKitActionRequest(ActionRequest {
        action,
        target: id.value().into(),
        data,
    })
}

fn set_value(id: Id, text: &str) -> Event {
    request(id, Action::SetValue, Some(ActionData::Value(text.into())))
}

fn frame(
    ctx: &Context,
    events: Vec<Event>,
    mut add: impl FnMut(&mut Ui) -> Response,
) -> (Response, TreeUpdate) {
    let mut response = None;
    let output = ctx.run(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(360., 540.))),
            events,
            ..Default::default()
        },
        |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                response = Some(add(ui));
            });
        },
    );
    assert!(
        !output
            .platform_output
            .commands
            .iter()
            .any(|cmd| matches!(cmd, OutputCommand::CopyText(_)))
    );
    (
        response.unwrap(),
        output.platform_output.accesskit_update.unwrap(),
    )
}

fn field(tree: &TreeUpdate, id: Id) -> &Node {
    &tree
        .nodes
        .iter()
        .find(|(node_id, _)| *node_id == NodeId::from(id.value()))
        .unwrap()
        .1
}

#[test]
fn floating_name_suffix_focus_and_selection_survive_a_selection_only_pass() {
    let ctx = Context::default();
    ctx.enable_accesskit();
    let id = Id::new("measurement");
    let mut text = "260".to_owned();
    let mut draw = |events, read_only| {
        frame(&ctx, events, |ui| {
            ui.add(
                TextField::new(&mut text)
                    .id(id)
                    .single_line(true)
                    .read_only(read_only)
                    .label("Weight")
                    .suffix("kg"),
            )
        })
    };
    let (response, first) = draw(vec![], false);
    let node = field(&first, id);
    assert_eq!(node.role(), Role::TextInput);
    assert_eq!(node.label(), Some("Weight"));
    assert_eq!(node.placeholder(), None);
    assert_eq!(node.description(), Some("kg"));
    assert_eq!(
        node.bounds().unwrap().x1,
        f64::from(response.interact_rect.right())
    );
    assert!(node.supports_action(Action::Focus) && node.supports_action(Action::Click));
    assert!(node.supports_action(Action::SetValue));
    let row = node.children()[0];
    let range = TextSelection {
        anchor: TextPosition {
            node: row,
            character_index: 0,
        },
        focus: TextPosition {
            node: row,
            character_index: 2,
        },
    };
    let select = request(
        id,
        Action::SetTextSelection,
        Some(ActionData::SetTextSelection(range)),
    );
    let (response, tree) = draw(vec![select], true);
    assert!(response.has_focus() && !response.changed());
    assert_eq!(tree.focus, NodeId::from(id.value()));
    let node = field(&tree, id);
    assert_eq!(node.label(), Some("Weight"));
    assert_eq!(node.text_selection(), Some(&range));
    assert!(node.is_read_only() && !node.is_disabled());
    assert!(node.supports_action(Action::SetTextSelection));
    assert!(!node.supports_action(Action::SetValue));
    assert!(!draw(vec![set_value(id, "7")], true).0.changed());
    assert_eq!(text, "260");
}

#[test]
fn accesskit_replacement_uses_editor_rules_and_rejection_preserves_selection() {
    for password in [false, true] {
        let ctx = Context::default();
        ctx.enable_accesskit();
        let id = Id::new("account");
        let mut value = "old".to_owned();
        let mut state = TextEditState::default();
        state
            .cursor
            .set_char_range(Some(CCursorRange::two(CCursor::new(1), CCursor::new(2))));
        let mut draw = |events| {
            let (response, tree) = frame(&ctx, events, |ui| {
                let response = if password {
                    ui.add(
                        SecureTextField::new(&mut value)
                            .id(id)
                            .state(&mut state)
                            .label("Account")
                            .text_obfuscation_mode(TextObfuscationMode::Visible)
                            .input_transformation(str::to_uppercase)
                            .max_length_reject(4),
                    )
                } else {
                    ui.add(
                        GlassTextField::new(&mut value)
                            .id(id)
                            .state(&mut state)
                            .label("Account")
                            .single_line(true)
                            .input_transformation(str::to_uppercase)
                            .max_length_reject(4),
                    )
                };
                assert!(ui.input(|input| input.events.is_empty()));
                response
            });
            let node = field(&tree, id);
            assert_eq!(
                node.role(),
                if password {
                    Role::PasswordInput
                } else {
                    Role::TextInput
                }
            );
            assert_eq!(node.label(), Some("Account"));
            assert!(node.supports_action(Action::SetValue));
            assert!(response.has_focus());
            if password && !value.is_empty() {
                assert_ne!(node.value(), Some(value.as_str()));
            }
            (
                response,
                value.clone(),
                state.cursor.char_range().unwrap().as_sorted_char_range(),
            )
        };
        let (rejected, text, selection) = draw(vec![set_value(id, "longer")]);
        assert!(!rejected.changed());
        assert_eq!(text, "old");
        assert_eq!(selection, 1..2);
        let (edited, text, selection) = draw(vec![set_value(id, "a\nb")]);
        assert!(edited.changed());
        assert_eq!(text, "A B");
        assert_eq!(selection, 3..3);
        let (cleared, text, selection) = draw(vec![set_value(id, "")]);
        assert!(cleared.changed());
        assert!(text.is_empty());
        assert_eq!(selection, 0..0);
    }
}

#[test]
fn glass_password_hint_and_actions_follow_activation_submission_and_disable() {
    let ctx = Context::default();
    ctx.enable_accesskit();
    let id = Id::new("pin");
    let mut value = String::from("123");
    let mut draw = |events, enabled| {
        frame(&ctx, events, |ui| {
            ui.add_enabled(
                enabled,
                GlassSecureTextField::new(&mut value).id(id).hint("PIN"),
            )
        })
    };
    let (focused, tree) = draw(vec![request(id, Action::Click, None)], true);
    assert!(focused.has_focus());
    let node = field(&tree, id);
    assert_eq!(node.role(), Role::PasswordInput);
    assert_eq!(node.label(), Some("PIN"));
    assert_eq!(node.placeholder(), Some("PIN"));
    assert!(node.text_selection().is_some());
    let enter = Event::Key {
        key: Key::Enter,
        pressed: true,
        physical_key: None,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let (done, tree) = draw(vec![enter], true);
    assert!(!done.has_focus());
    assert_ne!(tree.focus, NodeId::from(id.value()));
    assert!(field(&tree, id).text_selection().is_none());
    let (response, tree) = draw(
        vec![request(id, Action::Focus, None), set_value(id, "abc")],
        false,
    );
    let node = field(&tree, id);
    assert!(node.is_disabled());
    assert!(!response.has_focus() && !response.changed());
    for action in [
        Action::Focus,
        Action::Click,
        Action::SetValue,
        Action::SetTextSelection,
    ] {
        assert!(!node.supports_action(action));
    }
    assert_eq!(value, "123");
}

#[test]
fn multiline_bounds_are_limited_to_the_visible_editor_and_tree_creation_is_opt_in() {
    let ctx = Context::default();
    let mut value = "one\ntwo\nthree\nfour\nfive".to_owned();
    let mut draw = |ui: &mut Ui| {
        ui.add(
            TextField::new(&mut value)
                .label("Address")
                .max_lines(2)
                .leading_icon(Symbol::Search),
        )
    };
    let output = ctx.run(Default::default(), |ctx| {
        CentralPanel::default().show(ctx, &mut draw);
    });
    assert!(output.platform_output.accesskit_update.is_none());
    ctx.enable_accesskit();
    let (response, tree) = frame(&ctx, vec![], draw);
    let node = field(&tree, response.id);
    assert_eq!(node.role(), Role::MultilineTextInput);
    assert_eq!(node.label(), Some("Address"));
    let bounds = node.bounds().unwrap();
    assert!(bounds.x0 > f64::from(response.rect.left()));
    assert_eq!(bounds.y0, f64::from(response.interact_rect.top()));
    assert_eq!(bounds.y1, f64::from(response.interact_rect.bottom()));
}
