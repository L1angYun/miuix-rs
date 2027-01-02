// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::{
    RangeSliderPreference, SecureTextFieldPreference, SliderPreference, SwitchPreference,
    TextFieldPreference, TextObfuscationMode,
};
use egui::{
    CentralPanel, Event, Frame, Pos2, RawInput, Sense, UiBuilder,
    accesskit::{ActionRequest, NodeId, TextPosition, TextSelection, TreeUpdate},
    vec2,
};

fn context() -> Context {
    let ctx = Context::default();
    ctx.enable_accesskit();
    ctx
}

fn frame<T>(
    ctx: &Context,
    events: Vec<Event>,
    mut show: impl FnMut(&mut Ui) -> T,
) -> (T, TreeUpdate) {
    let mut result = None;
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 480.))),
        events,
        ..Default::default()
    };
    let output = ctx.run(raw, |ctx| {
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            result = Some(show(ui));
        });
    });
    (
        result.unwrap(),
        output.platform_output.accesskit_update.unwrap(),
    )
}

fn node(tree: &TreeUpdate, id: NodeId) -> &Node {
    &tree.nodes.iter().find(|(key, _)| *key == id).unwrap().1
}

fn request(target: NodeId, action: Action, data: Option<ActionData>) -> Event {
    Event::AccessKitActionRequest(ActionRequest {
        target,
        action,
        data,
    })
}

fn set_number(id: NodeId, value: f64) -> Event {
    request(id, Action::SetValue, Some(ActionData::NumericValue(value)))
}

#[test]
fn preference_editor_routes_selection_and_validates_replacements() {
    let ctx = context();
    let id = Id::new("name");
    let target = NodeId::from(id.value());
    let draw = |text: &mut String, events| {
        frame(&ctx, events, |ui| {
            ui.add(
                TextFieldPreference::new("Name", text)
                    .id(id)
                    .placeholder("Required")
                    .input_transformation(str::to_uppercase)
                    .max_length_reject(3),
            )
        })
    };
    let mut text = String::from("old");
    let (row, tree) = draw(&mut text, vec![]);
    let editor = node(&tree, target);
    assert_eq!(editor.role(), Role::TextInput);
    assert_eq!(editor.label(), Some("Name"));
    assert_eq!(editor.placeholder(), Some("Required"));
    assert_eq!(
        editor.bounds().unwrap().width(),
        f64::from(row.rect.width())
    );
    for action in [
        Action::Focus,
        Action::Click,
        Action::SetTextSelection,
        Action::SetValue,
        Action::ReplaceSelectedText,
    ] {
        assert!(editor.supports_action(action));
    }
    let position = |character_index| TextPosition {
        node: editor.children()[0],
        character_index,
    };
    let selection = TextSelection {
        anchor: position(1),
        focus: position(2),
    };
    let (_, selected) = draw(
        &mut text,
        vec![request(
            target,
            Action::SetTextSelection,
            Some(ActionData::SetTextSelection(selection)),
        )],
    );
    assert_eq!(selected.focus, target);
    assert_eq!(node(&selected, target).text_selection(), Some(&selection));
    assert_eq!(node(&selected, target).label(), Some("Name"));
    let replace = |value: &str| {
        request(
            target,
            Action::SetValue,
            Some(ActionData::Value(value.into())),
        )
    };
    let (accepted, tree) = draw(&mut text, vec![replace("a\nb")]);
    assert!(accepted.changed());
    assert_eq!(text, "A B");
    assert_eq!(node(&tree, target).value(), Some("A B"));
    let (rejected, _) = draw(&mut text, vec![replace("long")]);
    assert!(!rejected.changed());
    assert_eq!(text, "A B");
}

#[test]
fn password_label_and_layer_bounds_exclude_the_trailing_action() {
    let ctx = context();
    let id = Id::new("password");
    let target = NodeId::from(id.value());
    let mut text = String::from("secret");
    for rtl in [false, true] {
        let (row, tree) = frame(&ctx, vec![request(target, Action::Click, None)], |ui| {
            ui.ctx().set_transform_layer(
                ui.layer_id(),
                egui::emath::TSTransform::new(vec2(7., 11.), 1.5),
            );
            let mut ui =
                ui.new_child(UiBuilder::new().ui_stack_info(crate::menus::direction_info(rtl)));
            ui.add(
                SecureTextFieldPreference::new("PIN", &mut text)
                    .id(id)
                    .placeholder("Required")
                    .text_obfuscation_mode(TextObfuscationMode::Visible)
                    .trailing_content(|ui| {
                        ui.allocate_exact_size(vec2(24., 24.), Sense::click());
                    }),
            )
        });
        assert_eq!(tree.focus, target);
        let editor = node(&tree, target);
        assert_eq!(editor.role(), Role::PasswordInput);
        assert_eq!(editor.label(), Some("PIN"));
        assert_eq!(editor.placeholder(), Some("Required"));
        assert!(editor.value().is_some_and(|v| !v.contains("secret")));
        assert!(editor.supports_action(Action::SetValue));
        let bounds = editor.bounds().unwrap();
        assert_eq!(
            bounds.x0,
            f64::from(row.rect.left()) + if rtl { 24. } else { 0. }
        );
        assert_eq!(
            bounds.x1,
            f64::from(row.rect.right()) - if rtl { 0. } else { 24. }
        );
        assert_eq!(
            editor.transform().unwrap().as_coeffs(),
            [1.5, 0., 0., 1.5, 7., 11.]
        );
    }
}

#[test]
fn read_only_and_disabled_preference_fields_reject_set_value() {
    for enabled in [true, false] {
        let ctx = context();
        let id = Id::new("locked");
        let target = NodeId::from(id.value());
        let mut text = String::from("unchanged");
        let events = vec![
            request(target, Action::Click, None),
            request(
                target,
                Action::SetValue,
                Some(ActionData::Value("new".into())),
            ),
        ];
        let (_, tree) = frame(&ctx, events, |ui| {
            ui.add(
                TextFieldPreference::new("", &mut text)
                    .id(id)
                    .placeholder("Code")
                    .enabled(enabled)
                    .read_only(enabled),
            )
        });
        let field = node(&tree, target);
        assert_eq!(field.label(), Some("Code"));
        assert_eq!(field.placeholder(), None);
        assert_eq!(field.is_disabled(), !enabled);
        assert_eq!(field.is_read_only(), enabled);
        assert_eq!(field.supports_action(Action::Focus), enabled);
        assert_eq!(field.supports_action(Action::SetTextSelection), enabled);
        assert!(!field.supports_action(Action::SetValue));
        assert!(!field.supports_action(Action::ReplaceSelectedText));
        assert_eq!(tree.focus == target, enabled);
        assert_eq!(text, "unchanged");
    }
}

#[test]
fn submitting_a_preference_retires_its_selection_in_the_same_pass() {
    use crate::{PreferenceImeAction, PreferenceKeyboardOptions};

    let ctx = context();
    let account = Id::new("account");
    let pin = Id::new("pin");
    let from = NodeId::from(account.value());
    let to = NodeId::from(pin.value());
    let mut name = String::from("user");
    let mut secret = String::from("123");
    let mut draw = |events| {
        frame(&ctx, events, |ui| {
            ui.add(
                TextFieldPreference::new("Account", &mut name)
                    .id(account)
                    .ime_action(PreferenceImeAction::Next),
            );
            ui.add(
                SecureTextFieldPreference::new("PIN", &mut secret)
                    .id(pin)
                    .ime_action(PreferenceImeAction::Done),
            );
        })
        .1
    };
    let enter = || {
        [true, false]
            .map(|pressed| Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            })
            .to_vec()
    };
    let focused = draw(vec![request(from, Action::Focus, None)]);
    assert_eq!(focused.focus, from);
    assert!(node(&focused, from).text_selection().is_some());

    let next = draw(enter());
    assert_eq!(next.focus, to);
    assert!(node(&next, from).text_selection().is_none());
    assert!(node(&next, to).text_selection().is_some());
    assert_eq!(
        PreferenceKeyboardOptions::is_password_after_run(&ctx, egui::ViewportId::ROOT),
        Some(true)
    );

    let done = draw(enter());
    assert_ne!(done.focus, to);
    assert!(node(&done, to).text_selection().is_none());
    assert_eq!(
        PreferenceKeyboardOptions::after_run(&ctx, egui::ViewportId::ROOT),
        None
    );
}

#[test]
fn selection_and_replacement_in_one_request_batch_use_the_new_range() {
    for secure in [false, true] {
        let ctx = context();
        let id = Id::new("row");
        let target = NodeId::from(id.value());
        let draw = |value: &mut String, events| {
            frame(&ctx, events, |ui| {
                if secure {
                    ui.add(
                        SecureTextFieldPreference::new("PIN", value)
                            .id(id)
                            .input_transformation(str::to_uppercase)
                            .max_length_reject(4),
                    )
                } else {
                    ui.add(
                        TextFieldPreference::new("Name", value)
                            .id(id)
                            .input_transformation(str::to_uppercase)
                            .max_length_reject(4),
                    )
                }
            })
        };
        let mut value = String::from("A😀Z");
        let (_, initial) = draw(&mut value, vec![]);
        let editor = node(&initial, target);
        assert!(editor.supports_action(Action::ReplaceSelectedText));
        let position = |character_index| TextPosition {
            node: editor.children()[0],
            character_index,
        };
        let select = request(
            target,
            Action::SetTextSelection,
            Some(ActionData::SetTextSelection(TextSelection {
                anchor: position(1),
                focus: position(2),
            })),
        );
        let replace = request(
            target,
            Action::ReplaceSelectedText,
            Some(ActionData::Value("xy".into())),
        );
        let (row, edited) = draw(&mut value, vec![select, replace]);
        assert!(row.changed());
        assert_eq!(edited.focus, target);
        assert_eq!(value, "AXYZ");
        let editor = node(&edited, target);
        assert_eq!(editor.text_selection().unwrap().focus.character_index, 3);
        if secure {
            assert_eq!(editor.role(), Role::PasswordInput);
            assert!(!editor.value().unwrap().contains("XY"));
        }
    }
}

#[test]
fn a_modal_keeps_the_background_preference_from_consuming_foreground_text() {
    let ctx = context();
    let id = Id::new("background password");
    let target = NodeId::from(id.value());
    let modal = egui::LayerId::new(egui::Order::Foreground, Id::new("modal"));
    let mut secret = String::from("old");
    let mut draw = |events| {
        frame(&ctx, events, |ui| {
            ui.memory_mut(|m| m.set_modal_layer(modal));
            ui.add(SecureTextFieldPreference::new("PIN", &mut secret).id(id));
            ui.input(|i| {
                i.events
                    .iter()
                    .any(|e| matches!(e, Event::Text(s) if s == "foreground"))
            })
        })
    };
    // egui enforces a registered modal from the following pass.
    let (_, first) = draw(vec![request(target, Action::Focus, None)]);
    assert_eq!(first.focus, target);
    let (retained, blocked) = draw(vec![
        Event::Text("foreground".into()),
        request(
            target,
            Action::SetValue,
            Some(ActionData::Value("blocked".into())),
        ),
    ]);
    assert!(retained);
    assert_eq!(secret, "old");
    assert_ne!(blocked.focus, target);
    let editor = node(&blocked, target);
    assert!(editor.is_disabled());
    assert!(editor.text_selection().is_none());
    for action in [
        Action::Click,
        Action::Focus,
        Action::SetValue,
        Action::SetTextSelection,
        Action::ReplaceSelectedText,
    ] {
        assert!(!editor.supports_action(action));
    }
}

#[test]
fn either_switch_target_toggles_once_and_updates_both_nodes() {
    let ctx = context();
    let mut checked = false;
    let draw = |checked: &mut bool, enabled, events| {
        frame(&ctx, events, |ui| {
            ui.add(
                SwitchPreference::new("Wi-Fi", checked)
                    .summary("Network")
                    .enabled(enabled),
            )
        })
    };
    let (row, tree) = draw(&mut checked, true, vec![]);
    let row = NodeId::from(row.id.value());
    let child = tree
        .nodes
        .iter()
        .find(|(id, n)| *id != row && n.role() == Role::Switch)
        .unwrap()
        .0;
    for (target, expected) in [(row, true), (child, false)] {
        let (response, tree) = draw(
            &mut checked,
            true,
            vec![request(target, Action::Click, None)],
        );
        assert!(response.changed());
        assert_eq!(checked, expected);
        for id in [row, child] {
            let switch = node(&tree, id);
            assert_eq!(switch.role(), Role::Switch);
            assert_eq!(switch.label(), Some("Wi-Fi"));
            assert_eq!(switch.description(), Some("Network"));
            assert!(switch.supports_action(Action::Focus));
            assert!(switch.supports_action(Action::Click));
            assert_eq!(
                switch.toggled(),
                Some(if expected {
                    Toggled::True
                } else {
                    Toggled::False
                })
            );
        }
    }
    let (_, tree) = draw(
        &mut checked,
        false,
        vec![request(child, Action::Click, None)],
    );
    assert!(!checked);
    for id in [row, child] {
        let switch = node(&tree, id);
        assert!(switch.is_disabled());
        assert!(!switch.supports_action(Action::Click));
        assert!(!switch.supports_action(Action::Focus));
    }
}

#[test]
fn slider_actions_snap_in_value_space_and_finish_only_real_changes() {
    let ctx = context();
    let mut value = 3.;
    let draw = |value: &mut f32, events| {
        frame(&ctx, events, |ui| {
            SliderPreference::new("Gain", value, 0.0..=10.0)
                .steps(4)
                .reverse_direction(true)
                .show_with_finished(ui)
                .inner
        })
    };
    let (out, tree) = draw(&mut value, vec![]);
    let id = NodeId::from(out.response.id.value());
    let slider = node(&tree, id);
    assert_eq!(slider.role(), Role::Slider);
    assert_eq!(slider.label(), Some("Gain"));
    assert_eq!(slider.orientation(), Some(Orientation::Horizontal));
    assert_eq!(slider.numeric_value(), Some(3.));
    assert_eq!(slider.min_numeric_value(), Some(0.));
    assert_eq!(slider.max_numeric_value(), Some(10.));
    assert_eq!(slider.numeric_value_step(), Some(2.));
    assert!(slider.supports_action(Action::SetValue));
    assert!(!slider.supports_action(Action::Click));
    let (out, _) = draw(&mut value, vec![request(id, Action::Increment, None)]);
    assert!(out.finished && out.response.changed());
    assert_eq!(value, 4.);
    let (_, tree) = draw(&mut value, vec![set_number(id, 7.)]);
    assert_eq!(value, 8.);
    assert_eq!(node(&tree, id).numeric_value(), Some(8.));
    let (_, tree) = draw(&mut value, vec![set_number(id, 99.)]);
    assert_eq!(value, 10.);
    assert!(!node(&tree, id).supports_action(Action::Increment));
    let (out, _) = draw(
        &mut value,
        vec![
            set_number(id, f64::NAN),
            request(id, Action::Increment, None),
        ],
    );
    assert!(!out.finished && !out.response.changed());
    let (out, tree) = frame(&ctx, vec![set_number(id, 0.)], |ui| {
        ui.disable();
        SliderPreference::new("Gain", &mut value, 0.0..=10.0)
            .show_with_finished(ui)
            .inner
    });
    assert!(!out.finished && !out.response.changed());
    assert_eq!(value, 10.);
    assert!(node(&tree, id).is_disabled());
    assert!(!node(&tree, id).supports_action(Action::SetValue));
}

#[test]
fn range_slider_actions_follow_independent_thumb_limits() {
    let ctx = context();
    let mut values = [2., 6.5];
    let draw = |values: &mut [f32; 2], events| {
        frame(&ctx, events, |ui| {
            RangeSliderPreference::untitled(values, 0.0..=10.0)
                .summary("Price")
                .steps(4)
                .show_with_finished(ui)
                .inner
        })
    };
    let (_, tree) = draw(&mut values, vec![]);
    let thumb = |label: &str| {
        tree.nodes
            .iter()
            .find(|(_, n)| n.label() == Some(label))
            .unwrap()
            .0
    };
    let lower = thumb("Price, Lower bound");
    let upper = thumb("Price, Upper bound");
    assert_eq!(node(&tree, lower).max_numeric_value(), Some(6.5));
    assert_eq!(node(&tree, upper).min_numeric_value(), Some(2.));
    let (out, tree) = draw(&mut values, vec![set_number(lower, 10.)]);
    assert!(out.finished && out.response.changed());
    assert_eq!(values, [6.5, 6.5]);
    assert_eq!(node(&tree, upper).min_numeric_value(), Some(6.5));
    assert!(!node(&tree, lower).supports_action(Action::Increment));
    assert!(!node(&tree, upper).supports_action(Action::Decrement));
    let (_, tree) = draw(&mut values, vec![request(upper, Action::Increment, None)]);
    assert_eq!(values, [6.5, 8.]);
    assert_eq!(node(&tree, lower).max_numeric_value(), Some(8.));
}

#[test]
fn slider_focus_routes_physical_keys_and_an_idle_context_builds_no_tree() {
    let ctx = context();
    let mut value = 3.;
    let draw = |value: &mut f32, events| {
        frame(&ctx, events, |ui| {
            SliderPreference::new("Gain", value, 0.0..=10.0)
                .steps(4)
                .reverse_direction(true)
                .show_with_finished(ui)
                .inner
        })
    };
    let (initial, _) = draw(&mut value, vec![]);
    let target = NodeId::from(initial.response.id.value());
    let (_, focused) = draw(&mut value, vec![request(target, Action::Focus, None)]);
    assert_eq!(focused.focus, target);
    let (moved, tree) = draw(
        &mut value,
        vec![Event::Key {
            key: egui::Key::ArrowRight,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert!(moved.finished && moved.response.changed());
    assert_eq!(value, 2.);
    assert_eq!(node(&tree, target).numeric_value(), Some(2.));

    ctx.disable_accesskit();
    let raw = RawInput {
        events: vec![set_number(target, 10.)],
        ..Default::default()
    };
    let out = ctx.run(raw, |ctx| {
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            ui.add(SliderPreference::new("Gain", &mut value, 0.0..=10.0).steps(4));
        });
    });
    assert!(out.platform_output.accesskit_update.is_none());
    assert_eq!(value, 2.);
}
