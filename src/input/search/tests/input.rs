// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn altgr_fallback_letters_insert_without_triggering_query_shortcuts() {
    use egui::{
        TextEdit,
        text::{CCursor, CCursorRange},
    };

    let altgr = Modifiers {
        ctrl: true,
        command: true,
        alt: true,
        ..Modifiers::NONE
    };
    for (code, ch) in [
        (Key::A, "ą"),
        (Key::H, "ħ"),
        (Key::K, "ķ"),
        (Key::U, "ū"),
        (Key::W, "ŵ"),
    ] {
        let ctx = Context::default();
        let mut query = String::from("abCD");
        let mut run = |time, events| {
            frame(&ctx, time, events, |ui| {
                SearchBar::new(&mut query).expanded(true).show(ui)
            })
            .0
        };
        let id = run(0., vec![]).response.id;
        let mut state = TextEdit::load_state(&ctx, id).unwrap();
        state
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(2))));
        TextEdit::store_state(&ctx, id, state);
        let mut events = key(code);
        for event in &mut events {
            if let Event::Key { modifiers, .. } = event {
                *modifiers = altgr;
            }
        }
        events.insert(1, Event::Text(ch.into()));
        assert!(run(0.1, events).response.changed());
        assert_eq!(query, format!("ab{ch}CD"));
    }
}

#[test]
fn altgr_query_letters_cannot_trigger_undo_or_redo() {
    let chord = |code, alt| Event::Key {
        key: code,
        physical_key: Some(code),
        pressed: true,
        repeat: false,
        modifiers: Modifiers {
            ctrl: true,
            command: true,
            alt,
            ..Modifiers::NONE
        },
    };
    for (code, glyph, expected) in [(Key::Z, "ż", "Xż"), (Key::Y, "ý", "ý")] {
        let ctx = Context::default();
        let mut query = String::new();
        let mut run = |time, events| {
            frame(&ctx, time, events, |ui| {
                SearchBar::new(&mut query).expanded(true).show(ui)
            });
            query.clone()
        };
        assert_eq!(run(0., vec![]), "");
        assert_eq!(run(0.1, vec![Event::Text("X".into())]), "X");
        if code == Key::Y {
            assert_eq!(run(0.2, vec![chord(Key::Z, false)]), "");
        }
        assert_eq!(
            run(0.3, vec![chord(code, true), Event::Text(glyph.into())]),
            expected
        );
    }
}

#[test]
fn a_custom_editor_replaces_the_whole_capsule_and_measures_once_per_pass() {
    for rtl in [false, true] {
        let ctx = Context::default();
        let mut query = String::from("preserve");
        let mut calls = 0;
        let mut action = Rect::NOTHING;
        let mut results = Rect::NOTHING;
        let (bar, _) = frame(&ctx, 0., vec![], |ui| {
            let layout = Layout::top_down(if rtl { Align::Max } else { Align::Min });
            ui.with_layout(layout, |ui| {
                SearchBar::new(&mut query)
                    .width(350.)
                    .inside_margin(vec2(8., 5.))
                    .expanded(true)
                    .leading_content(|_| panic!("unexpected leading icon"))
                    .trailing_content(|_| panic!("unexpected trailing icon"))
                    .input_field(|ui, input| {
                        calls += 1;
                        assert!(input.expanded);
                        assert_eq!(input.query.as_str(), "preserve");
                        let size = vec2(ui.available_width(), 67.);
                        let (_, rect) = ui.allocate_space(size);
                        (ui.interact(rect, input.id, Sense::click()), false)
                    })
                    .outside_end_action(70., |ui| action = ui.max_rect())
                    .content(|ui| results = ui.allocate_space(vec2(ui.available_width(), 32.)).1)
                    .show(ui)
            })
            .inner
        });
        assert_eq!(calls, 1);
        assert!(bar.clear.is_none() && bar.response.has_focus());
        assert_eq!(bar.field_rect, bar.response.rect);
        assert_eq!(bar.field_rect.size(), vec2(264., 67.));
        assert_eq!(action.center().y, bar.field_rect.center().y);
        assert_eq!(results.top(), bar.field_rect.bottom() + 5.);
        assert_eq!(results.width(), 350.);
        if rtl {
            assert_eq!(bar.field_rect.left() - action.right(), 8.);
        } else {
            assert_eq!(action.left() - bar.field_rect.right(), 8.);
        }
    }
}

#[test]
fn the_custom_text_field_owns_validation_submission_composition_and_cleanup() {
    let ctx = Context::default();
    let mut query = String::new();
    let mut show = |time, events, expanded| {
        let (bar, _) = frame(&ctx, time, events, |ui| {
            SearchBar::new(&mut query)
                .expanded(expanded)
                .input_field(|ui, field| {
                    let mut submitted = false;
                    let editor = crate::TextField::new(field.query)
                        .id(field.id)
                        .label("Filter")
                        .single_line(true)
                        .max_length_reject(3)
                        .on_keyboard_action(|| submitted = true);
                    (ui.add(editor), submitted)
                })
                .show(ui)
        });
        (bar, query.clone())
    };
    let (first, value) = show(0., vec![Event::Text("ab".into())], true);
    assert_eq!(value, "ab");
    assert!(first.response.has_focus() && first.response.changed());
    let (rejected, value) = show(0.1, vec![Event::Text("cd".into())], true);
    assert_eq!(value, "ab");
    assert!(!rejected.response.changed());
    show(0.2, vec![Event::Ime(ImeEvent::Preedit("ni".into()))], true);
    let (cancelled, value) = show(0.3, key(Key::Escape), true);
    assert!(cancelled.response.has_focus());
    assert_eq!(cancelled.expanded_change, None);
    assert_eq!(value, "ab");
    let (submitted, _) = show(0.4, key(Key::Enter), true);
    assert!(submitted.submitted && submitted.expanded);
    let (close, _) = show(0.5, key(Key::Escape), true);
    assert_eq!(close.expanded_change, Some(false));
    assert!(!close.submitted);
    assert!(!show(0.6, vec![], false).0.response.has_focus());
    assert_eq!(show(1., vec![], false).1, "ab");
}

#[test]
fn only_the_returned_custom_widget_activates_the_bar() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut query = String::new();
    let mut show = |time, events, enabled| {
        let mut other = None;
        let (bar, _) = frame(&ctx, time, events, |ui| {
            SearchBar::new(&mut query)
                .width(300.)
                .enabled(enabled)
                .input_field(|ui, _| {
                    other = Some(ui.button("Scope"));
                    (ui.button("Open search"), false)
                })
                .show(ui)
        });
        (bar, other.unwrap())
    };
    let (closed, scope) = show(0., vec![], true);
    let (still_closed, tapped) = show(0.1, click(scope.rect.center()), true);
    assert!(tapped.clicked() && !still_closed.expanded);
    let (opened, _) = show(0.2, click(closed.response.rect.center()), true);
    assert!(opened.expanded && opened.response.has_focus());
    let (back, _) = show(0.3, key(Key::BrowserBack), true);
    assert!(!back.expanded && !back.response.has_focus());
    let (disabled, other) = show(0.4, click(closed.response.rect.center()), false);
    assert!(!disabled.expanded && !disabled.response.enabled() && !other.enabled());
}

#[test]
fn custom_slot_replaces_a_closing_editor_without_inheriting_its_cleanup() {
    let ctx = Context::default();
    let mut query = "old".to_owned();
    let mut render = |time, custom: bool, expanded| {
        frame(&ctx, time, vec![], |ui| {
            let bar = SearchBar::new(&mut query).expanded(expanded);
            if custom {
                bar.input_field(|ui, field| (ui.text_edit_singleline(field.query), false))
                    .show(ui)
            } else {
                bar.show(ui)
            }
        })
        .0
    };
    let old = render(0., false, true).response.id;
    render(0.1, false, false);
    let new = render(0.15, true, false);
    assert_ne!(old, new.response.id);
    assert!(!new.response.has_focus() && !ctx.memory(|m| m.has_focus(old)));
    assert!(!render(0.5, true, false).response.changed());
    assert!(render(0.6, true, true).response.has_focus());
    assert!(render(0.7, false, true).response.has_focus());
    assert_eq!(query, "old");
}

#[test]
fn animated_actions_and_results_follow_the_measured_custom_row_and_disable_on_exit() {
    let ctx = Context::default();
    let mut query = String::new();
    let mut render = |time, expanded| {
        let mut action = None;
        let mut body = None;
        let (bar, _) = frame(&ctx, time, vec![], |ui| {
            SearchBar::new(&mut query)
                .width(300.)
                .inside_margin(Vec2::ZERO)
                .expanded(expanded)
                .input_field(|ui, input| {
                    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 54.));
                    (ui.interact(rect, input.id, Sense::click()), false)
                })
                .outside_end_action(80., |ui| action = Some((ui.clip_rect(), ui.is_enabled())))
                .content(|ui| {
                    body = Some((ui.clip_rect(), ui.is_enabled()));
                    ui.allocate_space(vec2(ui.available_width(), 100.));
                })
                .show(ui)
        });
        (bar.field_rect, action, body)
    };
    let (rest, _, _) = render(0., false);
    render(0.1, true);
    let (opening, action, body) = render(0.2, true);
    let (clip, enabled) = action.unwrap();
    let (content, interactive) = body.unwrap();
    let progress = 1. - 3. * (-2_f32).exp();
    assert!(enabled && interactive);
    assert!((rest.width() - opening.width() - 80. * progress).abs() <= egui::emath::GUI_ROUNDING);
    assert!((clip.left() - opening.right()).abs() <= egui::emath::GUI_ROUNDING);
    assert_eq!(clip.right(), rest.right());
    assert_eq!(content.top(), opening.bottom());
    assert!((content.height() - 100. * progress).abs() <= egui::emath::GUI_ROUNDING);
    let (closing, action, body) = render(0.2, false);
    assert_eq!(opening, closing);
    assert!(!action.unwrap().1 && !body.unwrap().1);
    let (finished, action, body) = render(1., false);
    assert_eq!(rest, finished);
    assert!(action.is_none() && body.is_none());
}

#[test]
fn tapping_an_empty_field_waits_for_release_and_cancelling_a_drag_does_not_expand() {
    for drag in [false, true] {
        let ctx = Context::default();
        let mut query = String::new();
        let mut show = |time, events| {
            frame(&ctx, time, events, |ui| {
                SearchBar::new(&mut query)
                    .width(300.)
                    .hint("Search")
                    .show(ui)
            })
        };
        let start = show(0., vec![]).0.field_rect.center();
        let mut events = click(start);
        let release = events.pop().unwrap();
        let (pressed, out) = show(0.02, events);
        assert!(ink(&out, "Search").is_some());
        assert!(!pressed.response.has_focus() && !pressed.expanded);
        assert!(out.platform_output.ime.is_none());
        if drag {
            let end = start + vec2(0., 80.);
            assert!(!show(0.04, vec![Event::PointerMoved(end)]).0.expanded);
            let released = show(
                0.06,
                vec![Event::PointerButton {
                    pos: end,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                }],
            )
            .0;
            assert!(!released.expanded && !released.response.has_focus());
        } else {
            let tapped = show(0.04, vec![release]).0;
            assert!(tapped.expanded && tapped.response.has_focus());
        }
    }
}
