// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::examples::Examples;
use egui::{
    CentralPanel, Context, Event, Frame, FullOutput, Key, Modifiers, PointerButton, Pos2, RawInput,
    Rect, Shape, pos2, vec2,
};

fn frame(ctx: &Context, examples: &mut Examples, events: Vec<Event>) -> FullOutput {
    frame_with(ctx, examples, events, |_| ()).0
}

fn frame_with<T>(
    ctx: &Context,
    examples: &mut Examples,
    events: Vec<Event>,
    mut inspect: impl FnMut(&Examples) -> T,
) -> (FullOutput, T) {
    let mut observed = None;
    let output = ctx.run(
        RawInput {
            time: Some(ctx.cumulative_pass_nr() as f64 * 0.05),
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 840.))),
            events,
            ..Default::default()
        },
        |ctx| {
            miuix::Palette::LIGHT.apply(ctx);
            ctx.style_mut(|s| s.animation_time = 0.);
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                ui.add_space(60.);
                examples.show(ui, "Preferences");
            });
            // egui swaps its widget maps at end_pass. Read hit boxes from
            // the pass that painted the labels, including after a scroll.
            observed = Some(inspect(examples));
        },
    );
    (output, observed.unwrap())
}

fn key(key: Key) -> Vec<Event> {
    [true, false]
        .map(|pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        })
        .into()
}

fn label(output: &FullOutput, value: &str) -> Option<Pos2> {
    output.shapes.iter().find_map(|s| match &s.shape {
        Shape::Text(t) if t.galley.text() == value => {
            let p = t.visual_bounding_rect().center();
            s.clip_rect.contains(p).then_some(p)
        }
        _ => None,
    })
}

fn click(ctx: &Context, examples: &mut Examples, pos: Pos2) -> FullOutput {
    for pressed in [true, false] {
        frame(
            ctx,
            examples,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    pressed,
                    button: PointerButton::Primary,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
    }
    frame(ctx, examples, vec![]);
    frame(ctx, examples, vec![])
}

#[test]
fn end_on_first_frame_reaches_menu_buttons_and_home_returns_to_switches() {
    let ctx = Context::default();
    let mut examples = Examples::default();
    frame(&ctx, &mut examples, key(Key::End));
    frame(&ctx, &mut examples, vec![]);
    let end = frame(&ctx, &mut examples, vec![]);
    for name in [
        "Overlay Icon Menu",
        "Window Icon Menu",
        "Overlay Cascading Menu",
        "Window Cascading Menu",
    ] {
        assert!(label(&end, name).is_some(), "missing {name}");
    }
    assert!(label(&end, "SwitchPreference").is_none());
    frame(&ctx, &mut examples, key(Key::Home));
    frame(&ctx, &mut examples, vec![]);
    let top = frame(&ctx, &mut examples, vec![]);
    assert!(label(&top, "SwitchPreference").is_some());
    assert!(label(&top, "Icon Menus").is_none());
}

#[test]
fn network_fields_keep_section_padding_and_edit_independently_before_the_menus() {
    let ctx = Context::default();
    let mut examples = Examples::default();
    let top = frame(&ctx, &mut examples, vec![]);
    let first = label(&top, "SwitchPreference").unwrap();
    examples.preferences_fields = true;
    frame(&ctx, &mut examples, vec![]);
    frame(&ctx, &mut examples, vec![]);
    let titles = [
        "IP address",
        "Router",
        "Prefix length",
        "DNS 1 (unless overridden by Private DNS)",
        "Disabled",
    ];
    let (fields, editors) = frame_with(&ctx, &mut examples, vec![], |page| {
        titles.map(|title| ctx.read_response(page.preference_field_id(title)).unwrap())
    });
    assert!(!examples.preferences_fields);
    let heading = label(&fields, "TextFieldPreference").unwrap();
    assert!((heading.y - first.y).abs() <= 1.);
    let mut last = heading.y;
    for (title, editor) in titles.into_iter().zip(&editors) {
        assert!(editor.interact_rect.is_positive(), "{title}");
        assert_eq!(editor.enabled(), title != "Disabled");
        assert!(editor.rect.center().y > last);
        last = editor.rect.center().y;
    }
    let secure = label(&fields, "SecureTextFieldPreference").unwrap();
    assert!(secure.y > last && label(&fields, "Dropdown").unwrap().y > secure.y);

    let router = examples.preference_field_id("Router");
    let at = editors
        .iter()
        .find(|e| e.id == router)
        .unwrap()
        .interact_rect
        .center();
    click(&ctx, &mut examples, at);
    assert!(ctx.memory(|m| m.has_focus(router)));
    frame(&ctx, &mut examples, vec![Event::Text("10.0.0.1".into())]);
    assert_eq!(examples.preferences.fields, ["", "10.0.0.1", "", ""]);
    assert_eq!(examples.preferences.disabled_field, "Text");
    let mut home = key(Key::Home);
    for event in &mut home {
        if let Event::Key { modifiers, .. } = event {
            *modifiers = Modifiers::CTRL;
        }
    }
    frame(&ctx, &mut examples, home);
    frame(&ctx, &mut examples, vec![]);
    let after = frame(&ctx, &mut examples, vec![]);
    assert!(label(&after, "TextFieldPreference").is_some());

    examples.preferences_end = true;
    frame(&ctx, &mut examples, vec![]);
    frame(&ctx, &mut examples, vec![]);
    let menus = frame(&ctx, &mut examples, vec![]);
    assert!(label(&menus, "Window Cascading Menu").is_some());
    assert_eq!(examples.preferences.fields[1], "10.0.0.1");
}

#[test]
fn secure_preferences_toggle_advance_to_pin_and_reject_an_oversize_paste() {
    use miuix::{PreferenceImeAction, PreferenceKeyboardOptions, PreferenceKeyboardType};
    let ctx = Context::default();
    let mut examples = Examples {
        preferences_fields: true,
        ..Examples::default()
    };
    for _ in 0..3 {
        frame(&ctx, &mut examples, vec![]);
    }
    let (out, [password, pin, disabled]) = frame_with(&ctx, &mut examples, vec![], |page| {
        ["Password", "PIN (max 6)", "Disabled password"]
            .map(|title| ctx.read_response(page.preference_field_id(title)).unwrap())
    });
    let required = label(&out, "Required").unwrap();
    assert!(required.y < label(&out, "Optional").unwrap().y);
    assert!(!disabled.enabled());
    assert_ne!(disabled.id, examples.preference_field_id("Disabled"));
    let hints = || PreferenceKeyboardOptions::after_run(&ctx, egui::ViewportId::ROOT).unwrap();
    click(&ctx, &mut examples, required);
    assert!(ctx.memory(|m| m.has_focus(password.id)));
    assert_eq!(hints().keyboard_type, PreferenceKeyboardType::Password);
    assert_eq!(hints().ime_action, PreferenceImeAction::Next);
    let masked = frame(&ctx, &mut examples, vec![Event::Text("example".into())]);
    assert!(label(&masked, "example").is_none());
    let toggle = pos2(420. - 12. - 8. - 20., required.y);
    // The preference paints its trailing action after the editor.
    // Check the release output without any settling frames.
    let button = |pressed| {
        vec![
            Event::PointerMoved(toggle),
            Event::PointerButton {
                pos: toggle,
                pressed,
                button: PointerButton::Primary,
                modifiers: Modifiers::NONE,
            },
        ]
    };
    frame(&ctx, &mut examples, button(true));
    let shown = frame(&ctx, &mut examples, button(false));
    assert!(examples.preferences.password.visible);
    click(&ctx, &mut examples, label(&shown, "example").unwrap());
    frame(&ctx, &mut examples, key(Key::Enter));
    assert!(ctx.memory(|m| m.has_focus(pin.id)));
    assert_eq!(
        hints().keyboard_type,
        PreferenceKeyboardType::NumberPassword
    );
    assert_eq!(hints().ime_action, PreferenceImeAction::Done);
    frame(&ctx, &mut examples, vec![Event::Paste("1234567".into())]);
    assert!(examples.preferences.pin.is_empty());
    frame(&ctx, &mut examples, vec![Event::Paste("123456".into())]);
    let done = frame(&ctx, &mut examples, key(Key::Enter));
    assert!(ctx.memory(|m| m.focused().is_none()));
    assert!(label(&done, "123456").is_none());
    click(&ctx, &mut examples, disabled.interact_rect.center());
    frame(&ctx, &mut examples, vec![Event::Text("ignored".into())]);
    assert_eq!(examples.preferences.pin, "123456");
    assert_eq!(examples.preferences.password.text, "example");
    assert_eq!(examples.preferences.disabled_password, "Password");
}

#[test]
fn more_icons_open_the_right_surface_and_keep_independent_selections() {
    for (i, title) in ["Overlay Icon Menu", "Window Icon Menu"]
        .into_iter()
        .enumerate()
    {
        let ctx = Context::default();
        let mut examples = Examples {
            preferences_end: true,
            ..Examples::default()
        };
        frame(&ctx, &mut examples, vec![]);
        frame(&ctx, &mut examples, vec![]);
        let end = frame(&ctx, &mut examples, vec![]);
        assert!(!examples.preferences_end);
        let title = label(&end, title).unwrap();
        click(&ctx, &mut examples, title);
        assert!(
            !egui::Popup::is_any_open(&ctx),
            "only More opens an icon menu"
        );
        let output = click(&ctx, &mut examples, pos2(372., title.y + 10.));
        assert_eq!(miuix::menus::take_window_popup(&ctx), i == 1);
        let disabled = label(&output, "Size (disabled)").expect("disabled item");
        let open = click(&ctx, &mut examples, disabled);
        assert_eq!(examples.preferences.menus.icons, [0; 2]);
        let newest = label(&open, "Newest").expect("disabled item left the menu open");
        click(&ctx, &mut examples, newest);
        assert_eq!(examples.preferences.menus.icons[i], 1);
        assert_eq!(examples.preferences.menus.icons[1 - i], 0);
        assert!(!egui::Popup::is_any_open(&ctx));
    }
}

#[test]
fn window_cascade_reports_both_submenu_and_primary_selections() {
    let ctx = Context::default();
    let mut examples = Examples {
        preferences_end: true,
        ..Examples::default()
    };
    frame(&ctx, &mut examples, vec![]);
    frame(&ctx, &mut examples, vec![]);
    let end = frame(&ctx, &mut examples, vec![]);
    let more = pos2(372., label(&end, "Window Cascading Menu").unwrap().y + 10.);
    let menu = click(&ctx, &mut examples, more);
    assert!(miuix::menus::take_window_popup(&ctx));
    let submenu = click(&ctx, &mut examples, label(&menu, "Sort by").unwrap());
    let newest = label(&submenu, "Newest").expect("sort submenu");
    click(&ctx, &mut examples, newest);
    assert_eq!(examples.preferences.menus.cascades, [0, 1]);
    let menu = click(&ctx, &mut examples, more);
    click(&ctx, &mut examples, label(&menu, "Favorites").unwrap());
    assert_eq!(examples.preferences.menus.cascades, [0, 2]);
}

#[test]
fn grouped_window_dialog_updates_both_choices_before_done() {
    let ctx = Context::default();
    let mut examples = Examples {
        preferences_end: true,
        ..Examples::default()
    };
    frame(&ctx, &mut examples, vec![]);
    frame(&ctx, &mut examples, vec![]);
    let end = frame(&ctx, &mut examples, vec![]);
    let title = label(&end, "WindowDropdownDialog").unwrap();
    let out = click(&ctx, &mut examples, title);
    assert!(miuix::menus::take_window_popup(&ctx));
    let out = click(&ctx, &mut examples, label(&out, "Date").unwrap());
    let out = click(&ctx, &mut examples, label(&out, "Descending").unwrap());
    assert_eq!(examples.preferences.menus.dialog, [0, 1]);
    assert_eq!(examples.preferences.menus.order, 1);
    let out = click(&ctx, &mut examples, label(&out, "Done").unwrap());
    assert!(label(&out, "Sort and order").is_none());
    assert!(!miuix::menus::take_window_popup(&ctx));
}

#[test]
fn dropdown_preferences_show_current_values_for_both_hosts_and_disabled_rows() {
    let ctx = Context::default();
    let mut menus = Menus::new();
    let render = |menus: &mut Menus| {
        ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(480., 900.))),
                ..Default::default()
            },
            |ctx| {
                miuix::Palette::LIGHT.apply(ctx);
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    ui.spacing_mut().item_spacing = vec2(12., 0.);
                    menus.dropdowns(ui);
                });
            },
        )
    };
    let count = |out: &FullOutput, value: &str| {
        out.shapes
            .iter()
            .filter(|s| matches!(&s.shape, Shape::Text(t)
                if t.galley.text() == value && s.clip_rect.contains(t.visual_bounding_rect().center())))
            .count()
    };
    let grouped = "Option A-1\nOption B-1\nOption C-1";
    let initial = render(&mut menus);
    assert_eq!(count(&initial, "Option 1"), 4);
    assert_eq!(count(&initial, grouped), 2);

    menus.dropdown = [3, 1];
    menus.dropdown_groups[1].selected = [1, 2, 2];
    let changed = render(&mut menus);
    assert_eq!(count(&changed, "Option 1"), 2);
    assert_eq!(count(&changed, "Option 4"), 1);
    assert_eq!(count(&changed, "Long Option 2"), 1);
    assert_eq!(count(&changed, grouped), 1);
    assert_eq!(count(&changed, "Option A-2\nOption B-3\nOption C-3"), 1);
}

#[test]
fn spinner_swatches_and_group_selection_match_the_examples() {
    let menus = Menus::new();
    assert_eq!(menus.spinner, [0, 1, 2, 3]);
    let items = grouped_items(spinner_items(), 2, true);
    assert_eq!(items.map(|item| item.enabled), [true, false, true, false]);
    assert_eq!(items.map(|item| item.selected), [false, false, true, false]);
    assert_eq!(items[2].swatch, Some(C::from_rgb(52, 130, 255)));
    assert_eq!(items[2].summary, Some("Blue"));
    assert_eq!(spinner_summary(3, true), "As Dialog (W) (Expanded)");
}
