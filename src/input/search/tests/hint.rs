// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::theme::Palette;

#[test]
fn an_expanded_query_keeps_its_accessible_hint_without_painting_it() {
    let ctx = Context::default();
    let mut query = String::new();
    for (time, events, expected) in [
        (0., vec![Event::Text("a".into())], "a"),
        (0.1, vec![Event::Text("b".into())], "ab"),
        (0.2, key(Key::Backspace), "a"),
        (0.3, key(Key::Backspace), ""),
    ] {
        let (_, out) = frame(&ctx, time, events, |ui| {
            SearchBar::new(&mut query)
                .expanded(true)
                .hint("Find icons")
                .show(ui)
        });
        assert_eq!(query, expected);
        assert_eq!(ink(&out, "Find icons"), None);
        assert!(out.platform_output.events.iter().any(|event| {
            let info = event.widget_info();
            info.hint_text.as_deref() == Some("Find icons")
                && info.current_text_value.as_deref() == Some(expected)
        }));
    }
}

#[test]
fn hint_has_its_own_ink_and_the_query_uses_local_content_color() {
    for palette in [Palette::LIGHT, Palette::DARK] {
        let ctx = Context::default();
        palette.apply(&ctx);
        let mut query = String::new();
        let mut draw = |time, events| {
            frame(&ctx, time, events, |ui| {
                SearchBar::new(&mut query)
                    .width(240.)
                    .hint("Search")
                    .expanded(false)
                    .show(ui)
            })
        };
        let (bar, out) = draw(0., vec![]);
        assert_eq!(ink(&out, "Search"), Some(palette.on_surface_container_high));
        bar.response.request_focus();
        let (_, out) = draw(0.1, vec![Event::Ime(ImeEvent::Preedit("ni".into()))]);
        assert!(out.platform_output.ime.is_some());
        assert_eq!(ink(&out, "Search"), None);
        assert!(ink(&out, "ni").is_some());
        let (_, out) = draw(0.2, vec![Event::Ime(ImeEvent::Disabled)]);
        assert_eq!(ink(&out, "Search"), Some(palette.on_surface_container_high));
        let (bar, out) = draw(0.3, vec![Event::Text("typed".into())]);
        assert!(bar.response.changed());
        assert_eq!(ink(&out, "Search"), None);
        assert_eq!(ink(&out, "typed"), Some(palette.on_background));
        assert!(out.platform_output.events.iter().any(|event| {
            let info = event.widget_info();
            info.hint_text.as_deref() == Some("Search")
                && info.current_text_value.as_deref() == Some("typed")
        }));
    }
}

#[test]
fn collapsed_hint_returns_in_the_clear_or_last_backspace_pass() {
    for animate in [false, true] {
        for (click_clear, custom) in [(true, false), (false, false), (false, true)] {
            let ctx = Context::default();
            ctx.style_mut(|s| s.animation_time = if animate { 0.2 } else { 0. });
            let mut query = String::from("x");
            let mut draw = |time, events| {
                frame(&ctx, time, events, |ui| {
                    let bar = SearchBar::new(&mut query)
                        .expanded(false)
                        .width(260.)
                        .hint("Find");
                    if custom {
                        bar.trailing_icon(Symbol::Close).show(ui)
                    } else {
                        bar.show(ui)
                    }
                })
            };
            let (initial, out) = draw(0., vec![]);
            assert_eq!(ink(&out, "Find"), None);
            let target = initial.clear.map(|r| r.rect.center());
            let events = if click_clear {
                click(target.unwrap())
            } else {
                initial.response.request_focus();
                key(Key::Backspace)
            };
            let (empty, out) = draw(0.1, events);
            assert!(empty.response.changed());
            assert_eq!(empty.response.has_focus(), !click_clear);
            assert_eq!(out.platform_output.ime.is_some(), !click_clear);
            assert!(ink(&out, "Find").is_some());
            assert_eq!(ink(&out, "x"), None);
            if let Some(pos) = target {
                let painted = out.shapes.iter().any(|s| {
                    matches!(&s.shape,
                    Shape::Mesh(m) if m.calc_bounds().contains(pos))
                });
                assert_eq!(painted, animate);
            }
            if click_clear {
                assert!(
                    out.platform_output
                        .events
                        .iter()
                        .any(|event| matches!(event,
                    egui::output::OutputEvent::Clicked(info) if info.enabled
                        && info.label.as_deref() == Some("Search Cleanup")))
                );
            }
            let (idle, out) = draw(0.2, vec![]);
            assert!(idle.clear.is_none() && ink(&out, "Find").is_some());
            assert!(query.is_empty());
        }
    }
}

#[test]
fn wrapped_disabled_hint_has_one_measured_galley_and_no_focus() {
    let ctx = Context::default();
    let mut query = String::new();
    let label = "a long search hint with multiple words";
    let (bar, out) = frame(&ctx, 0., vec![], |ui| {
        SearchBar::new(&mut query)
            .width(150.)
            .enabled(false)
            .hint(label)
            .show(ui)
    });
    let mut labels = out.shapes.iter().filter_map(|s| match &s.shape {
        Shape::Text(t) if t.galley.job.text == label => Some(t),
        _ => None,
    });
    let t = labels.next().unwrap();
    assert!(t.galley.rows.len() > 1 && labels.next().is_none());
    assert!((t.galley.size().y - bar.field_rect.height()).abs() < 1.);
    assert!(!bar.response.enabled() && !bar.response.has_focus());
    assert!(out.platform_output.ime.is_none());
}

#[test]
fn clear_visibility_keeps_the_outside_action_and_suggestion_ids_stable() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut query = String::new();
    let mut draw = |time, events| {
        let mut ids = [Id::NULL; 2];
        frame(&ctx, time, events, |ui| {
            let [action, body] = &mut ids;
            SearchBar::new(&mut query)
                .expanded(true)
                .outside_end_action(64., |ui| *action = ui.next_auto_id())
                .content(|ui| *body = ui.next_auto_id())
                .show(ui)
        });
        assert!(!ids.contains(&Id::NULL));
        ids
    };
    let empty = draw(0., vec![]);
    assert_eq!(empty, draw(0.1, vec![Event::Text("x".into())]));
    assert_eq!(empty, draw(0.2, key(Key::Backspace)));
}
