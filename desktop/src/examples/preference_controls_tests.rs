// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::{Preferences, volume_input};
use egui::{
    CentralPanel, Context, Event, Frame, FullOutput, Key, Modifiers, PointerButton, Pos2, RawInput,
    Rect, Shape, vec2,
};

fn label(output: &FullOutput, text: &str) -> Pos2 {
    output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            Shape::Text(t) if t.galley.text() == text => {
                let center = t.visual_bounding_rect().center();
                shape.clip_rect.contains(center).then_some(center)
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("Expected visible label {text:?}"))
}

#[test]
fn narrow_preference_rows_keep_their_switch_and_checkbox_values() {
    let ctx = Context::default();
    let mut preferences = Preferences {
        expanded: true,
        switch: true,
        ..Default::default()
    };
    let out = ctx.run(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(220., 900.))),
            ..Default::default()
        },
        |ctx| {
            miuix::Palette::LIGHT.apply(ctx);
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                ui.spacing_mut().item_spacing = vec2(12., 0.);
                preferences.show(ui, false);
            });
        },
    );
    let switch = label(&out, "true");
    let check = label(&out, "false");
    assert!(switch.y < check.y);
    assert!(switch.x < check.x);
}

#[test]
fn volume_filters_the_first_three_decimal_digits_before_clamping() {
    for (text, expected) in [
        ("", ""),
        ("-abc", ""),
        ("-0a５3%7", "53"),
        ("०١٢", "12"),
        ("000", "0"),
        ("101", "100"),
        ("9999", "100"),
    ] {
        assert_eq!(volume_input(text), expected);
    }
}

#[test]
fn volume_dialog_only_applies_confirmed_edits_and_handles_back() {
    for (text, action, expected) in [
        ("87", "Cancel", 0.537),
        ("87", "Back", 0.537),
        ("87", "Confirm", 0.87),
        ("", "Confirm", 0.53),
    ] {
        let ctx = Context::default();
        miuix::Palette::LIGHT.apply(&ctx);
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut preferences = Preferences {
            volume: 0.537,
            edit_volume: Some(text.to_owned()),
            ..Default::default()
        };
        let mut frame = |events| {
            ctx.run(
                RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 840.))),
                    time: Some(ctx.cumulative_pass_nr() as f64 * 0.05),
                    ..Default::default()
                },
                |ctx| preferences.volume_dialog(ctx),
            )
        };
        frame(vec![]);
        frame(vec![]);
        let out = frame(vec![]);
        assert!(label(&out, "Adjust Volume").y < label(&out, "Enter 0-100").y);
        if action == "Back" {
            frame(vec![Event::Key {
                key: Key::BrowserBack,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
        } else {
            let pos = label(&out, action);
            for pressed in [true, false] {
                frame(vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ]);
            }
        }
        assert!(preferences.edit_volume.is_none(), "{action}");
        assert_eq!(preferences.volume, expected, "{action}");
    }
}
