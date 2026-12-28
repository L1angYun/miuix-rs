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
