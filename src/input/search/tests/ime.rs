// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{
    TextEdit,
    text::{CCursor, CCursorRange},
};

fn show(
    ctx: &Context,
    query: &mut String,
    time: f64,
    events: Vec<Event>,
) -> (SearchBarResponse, FullOutput) {
    frame(ctx, time, events, |ui| {
        SearchBar::new(query).expanded(true).show(ui)
    })
}

fn select(ctx: &Context, id: Id, anchor: usize, active: usize) -> CCursorRange {
    let range = CCursorRange::two(CCursor::new(anchor), CCursor::new(active));
    let mut state = TextEdit::load_state(ctx, id).unwrap();
    state.cursor.set_char_range(Some(range));
    TextEdit::store_state(ctx, id, state);
    range
}

#[test]
fn cancel_and_commit_preserve_the_original_selection_and_undo_history() {
    for (anchor, active) in [(1, 3), (3, 1)] {
        let ctx = Context::default();
        let mut query = String::from("AxyB");
        let id = show(&ctx, &mut query, 0., vec![]).0.response.id;
        let selection = select(&ctx, id, anchor, active);
        for (time, events) in [
            (
                0.1,
                vec![
                    Event::Ime(ImeEvent::Enabled),
                    Event::Ime(ImeEvent::Preedit("ni".into())),
                ],
            ),
            (2., vec![]),
        ] {
            let (bar, out) = show(&ctx, &mut query, time, events);
            assert_eq!(query, "AxyB");
            assert!(!bar.response.changed() && !bar.submitted);
            assert!(ink(&out, "AniB").is_some());
            assert!(out.platform_output.ime.is_some());
            assert_eq!(
                TextEdit::load_state(&ctx, id).unwrap().cursor.char_range(),
                Some(selection)
            );
        }
        let mut cancel = key(Key::Backspace);
        cancel.extend([
            Event::Ime(ImeEvent::Preedit(String::new())),
            Event::Ime(ImeEvent::Disabled),
        ]);
        let (bar, out) = show(&ctx, &mut query, 2.1, cancel);
        assert_eq!(query, "AxyB");
        assert!(ink(&out, "AxyB").is_some());
        assert!(!bar.response.changed() && !bar.submitted);
        assert_eq!(
            TextEdit::load_state(&ctx, id).unwrap().cursor.char_range(),
            Some(selection)
        );

        show(
            &ctx,
            &mut query,
            2.2,
            vec![Event::Ime(ImeEvent::Preedit("ni".into()))],
        );
        show(&ctx, &mut query, 4., vec![]);
        let mut events = vec![Event::Ime(ImeEvent::Commit("你".into()))];
        events.extend(key(Key::Enter));
        let (bar, _) = show(&ctx, &mut query, 4.1, events);
        assert!(bar.response.changed() && !bar.submitted);
        assert_eq!(query, "A你B");
        let mut undo = key(Key::Z);
        for event in &mut undo {
            if let Event::Key { modifiers, .. } = event {
                *modifiers = Modifiers::COMMAND;
            }
        }
        assert!(show(&ctx, &mut query, 4.2, undo).0.response.changed());
        assert_eq!(query, "AxyB");
    }
}

#[test]
fn single_line_inputs_and_the_next_mark_share_the_committed_caret() {
    let ctx = Context::default();
    let mut query = String::new();
    show(&ctx, &mut query, 0., vec![]);
    let (bar, _) = show(
        &ctx,
        &mut query,
        0.1,
        vec![
            Event::Text("a\nb".into()),
            Event::Paste("\rc".into()),
            Event::Ime(ImeEvent::Commit("d\r\ne".into())),
            Event::Ime(ImeEvent::Preedit("f\ng".into())),
        ],
    );
    assert!(bar.response.changed() && !bar.submitted);
    assert_eq!(query, "a b cd  e");
    let (bar, out) = show(&ctx, &mut query, 0.2, vec![]);
    assert!(!bar.response.changed());
    assert!(ink(&out, "a b cd  ef g").is_some());
    let (bar, _) = show(&ctx, &mut query, 0.3, key(Key::Escape));
    assert_eq!(bar.expanded_change, None);
    assert_eq!(query, "a b cd  e");
    let (bar, _) = show(&ctx, &mut query, 0.4, key(Key::Escape));
    assert_eq!(bar.expanded_change, Some(false));
}

#[test]
fn a_later_focus_request_in_the_commit_frame_does_not_repeat_the_candidate() {
    let ctx = Context::default();
    let mut first = "AxyB".to_owned();
    let mut second = "other".to_owned();
    let mut both = |time, events, expand_second| {
        frame(&ctx, time, events, |ui| {
            let one = SearchBar::new(&mut first).expanded(true).show(ui);
            let two = SearchBar::new(&mut second).expanded(expand_second).show(ui);
            if expand_second { two } else { one }
        })
        .0
    };
    let first_bar = both(0., vec![], false);
    select(&ctx, first_bar.response.id, 3, 1);
    both(0.1, vec![Event::Ime(ImeEvent::Preedit("ni".into()))], false);
    let next = both(0.2, vec![Event::Ime(ImeEvent::Commit("你".into()))], true);
    assert!(next.response.has_focus() && !next.response.changed());
    assert_eq!(first, "A你B");
    assert_eq!(second, "other");
}

#[test]
fn ordinary_text_and_paste_do_not_follow_an_expansion_focus_transfer() {
    let ctx = Context::default();
    let mut first = String::new();
    let mut second = "other".to_owned();
    let mut both = |time, events, expand_second| {
        frame(&ctx, time, events, |ui| {
            SearchBar::new(&mut first).expanded(true).show(ui);
            SearchBar::new(&mut second).expanded(expand_second).show(ui)
        })
        .0
    };
    both(0., vec![], false);
    let next = both(
        0.1,
        vec![Event::Text("查".into()), Event::Paste("找".into())],
        true,
    );
    assert!(next.response.has_focus() && !next.response.changed());
    assert_eq!(first, "查找");
    assert_eq!(second, "other");
}
