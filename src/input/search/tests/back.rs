// SPDX-License-Identifier: GPL-3.0-only

use super::*;

fn side_button() -> Vec<Event> {
    [true, false]
        .map(|pressed| Event::PointerButton {
            pos: Pos2::new(12., 12.),
            button: PointerButton::Extra1,
            modifiers: Modifiers::NONE,
            pressed,
        })
        .to_vec()
}

#[test]
fn back_follows_focus_to_the_outside_action_and_suggestions_only() {
    for focus in 0..3 {
        let ctx = Context::default();
        let mut query = "x".to_owned();
        let mut show = |time, events| {
            frame(&ctx, time, events, |ui| {
                let bar = SearchBar::new(&mut query)
                    .width(340.)
                    .expanded(true)
                    .outside_end_action(80., |ui| {
                        let action = ui.button("Cancel");
                        if focus == 0 {
                            action.request_focus();
                        }
                    })
                    .content(|ui| {
                        let suggestion = ui.button("Suggestion");
                        if focus == 1 {
                            suggestion.request_focus();
                        }
                    })
                    .show(ui);
                let sibling = ui.button("Another panel");
                if focus == 2 {
                    sibling.request_focus();
                }
                bar
            })
            .0
        };
        show(0., vec![]);
        let response = show(0.1, key(Key::BrowserBack));
        assert_eq!(response.expanded_change, (focus != 2).then_some(false));
    }
}

#[test]
fn a_covering_menu_owns_enter_even_when_a_search_action_kept_focus() {
    for focus in 0..3 {
        let ctx = Context::default();
        let menu = Id::new("search-menu");
        let mut query = "Alarm".to_owned();
        let mut show = |time, covered| {
            let mut outside = None;
            let mut item = None;
            let events = if covered { key(Key::Enter) } else { vec![] };
            let (bar, _) = frame(&ctx, time, events, |ui| {
                if covered {
                    Popup::open_id(ui.ctx(), menu);
                }
                SearchBar::new(&mut query)
                    .expanded(true)
                    .width(320.)
                    .outside_end_action(72., |ui| outside = Some(ui.button("Cancel")))
                    .content(|ui| item = Some(ui.button("Suggestion")))
                    .show(ui)
            });
            [bar.clear.unwrap(), outside.unwrap(), item.unwrap()]
        };
        show(0., false)[focus].request_focus();
        for action in show(0.1, true) {
            assert!(!action.enabled() && !action.clicked());
        }
        Popup::close_id(&ctx, menu);
        assert!(show(0.2, false).iter().all(Response::enabled));
        assert_eq!(query, "Alarm");
    }
}

#[test]
fn a_menu_owns_text_enter_and_clear_during_the_delayed_search_exit() {
    for focus_clear in [false, true] {
        let ctx = Context::default();
        let menu = Id::new("exit-menu");
        let mut query = String::from("keep");
        let mut show = |time, expanded, covered, events| {
            frame(&ctx, time, events, |ui| {
                if covered {
                    Popup::open_id(ui.ctx(), menu);
                } else {
                    Popup::close_id(ui.ctx(), menu);
                }
                let bar = SearchBar::new(&mut query).expanded(expanded).show(ui);
                if covered {
                    assert!(
                        ui.input(|i| i.key_pressed(Key::Enter) && i.key_pressed(Key::BrowserBack))
                    );
                    assert!(ui.input(|i| {
                        i.events
                            .iter()
                            .any(|e| matches!(e, Event::Text(t) if t == "menu"))
                    }));
                }
                bar
            })
        };
        let (initial, _) = show(0., true, false, vec![]);
        let editor = initial.response.id;
        if focus_clear {
            initial.clear.unwrap().request_focus();
        }
        let mut events = vec![Event::Text("menu".into())];
        events.extend(key(Key::Enter));
        events.extend(key(Key::BrowserBack));
        let (exit, out) = show(0.01, false, true, events);
        assert!(!exit.submitted && !exit.response.changed());
        assert!(!exit.clear.unwrap().enabled() && out.platform_output.ime.is_none());
        // The covered, already collapsed field must not take focus back
        // merely because the menu goes away before the 100 ms delay ends.
        let owner = Id::new("another-editor");
        ctx.memory_mut(|m| m.request_focus(owner));
        let (uncovered, _) = show(0.04, false, false, vec![]);
        assert_ne!(ctx.memory(|m| m.focused()), Some(editor));
        assert_eq!(uncovered.expanded_change, None);
        assert_eq!(query, "keep");
    }
}

#[test]
fn opening_behind_a_popup_defers_focus_until_it_leaves() {
    let ctx = Context::default();
    let menu = Id::new("menu");
    let mut query = String::new();
    let mut show = |time, covered| {
        frame(&ctx, time, vec![], |ui| {
            if covered {
                Popup::open_id(ui.ctx(), menu);
            } else {
                Popup::close_id(ui.ctx(), menu);
            }
            SearchBar::new(&mut query).expanded(true).show(ui)
        })
        .0
    };
    assert!(!show(0., true).response.has_focus());
    assert!(show(0.1, false).response.has_focus());
}

fn pair(ctx: &Context, time: f64, events: Vec<Event>) -> [SearchBarResponse; 2] {
    let mut first = None;
    let mut a = "甲".to_owned();
    let mut b = "乙".to_owned();
    let (second, _) = frame(ctx, time, events, |ui| {
        first = Some(SearchBar::new(&mut a).expanded(true).show(ui));
        SearchBar::new(&mut b).expanded(true).show(ui)
    });
    [first.unwrap(), second]
}

#[test]
fn only_the_focused_expanded_search_handles_each_back_source() {
    for events in [key(Key::Escape), key(Key::BrowserBack), side_button()] {
        for focus in [0, 1] {
            let ctx = Context::default();
            let initial = pair(&ctx, 0., vec![]);
            assert!(initial[1].response.has_focus());
            if focus == 0 {
                initial[0].response.request_focus();
                pair(&ctx, 0.1, vec![]);
            }
            let bars = pair(&ctx, 0.2, events.clone());
            assert_eq!(bars[focus].expanded_change, Some(false));
            assert_eq!(bars[1 - focus].expanded_change, None);
        }
    }
}

#[test]
fn a_side_click_without_focus_is_consumed_once() {
    let ctx = Context::default();
    pair(&ctx, 0., vec![])[1].response.surrender_focus();
    pair(&ctx, 0.1, vec![]);
    let bars = pair(&ctx, 0.2, side_button());
    assert_eq!(
        bars.iter()
            .filter(|b| b.expanded_change == Some(false))
            .count(),
        1
    );
}

#[test]
fn the_focused_editor_cancels_composition_before_a_second_escape_closes_it() {
    let ctx = Context::default();
    pair(&ctx, 0., vec![]);
    pair(&ctx, 0.1, vec![Event::Ime(ImeEvent::Preedit("ni".into()))]);
    let cancelled = pair(&ctx, 0.2, key(Key::Escape));
    assert!(cancelled.iter().all(|b| b.expanded_change.is_none()));
    assert!(cancelled[1].response.has_focus());
    let mut events = key(Key::Escape);
    let release = events.pop().unwrap();
    let pressed = pair(&ctx, 0.3, events);
    assert!(pressed.iter().all(|b| b.expanded_change.is_none()));
    let closed = pair(&ctx, 0.4, vec![release]);
    assert_eq!(closed[0].expanded_change, None);
    assert_eq!(closed[1].expanded_change, Some(false));
}

#[test]
fn escape_after_the_first_focused_frame_cancels_the_candidate_only() {
    let ctx = Context::default();
    let mut query = String::new();
    let mut show = |time, events| {
        frame(&ctx, time, events, |ui| {
            SearchBar::new(&mut query).expanded(true).show(ui)
        })
    };
    let (_, out) = show(0., vec![Event::Ime(ImeEvent::Preedit("ni".into()))]);
    assert!(ink(&out, "ni").is_some());
    let (bar, out) = show(0.1, key(Key::Escape));
    assert!(bar.response.has_focus() && !bar.response.changed());
    assert_eq!(bar.expanded_change, None);
    assert!(ink(&out, "ni").is_none());
    assert!(query.is_empty());
}
