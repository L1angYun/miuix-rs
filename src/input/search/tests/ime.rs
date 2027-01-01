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
fn holding_enter_after_accepting_a_candidate_does_not_submit_search() {
    let ctx = Context::default();
    let mut query = String::new();
    show(&ctx, &mut query, 0., vec![]);
    let mut enter = key(Key::Enter);
    let up = enter.pop().unwrap();
    let down = enter.pop().unwrap();
    let (committed, _) = show(
        &ctx,
        &mut query,
        0.1,
        vec![Event::Ime(ImeEvent::Commit("米".into())), down.clone()],
    );
    assert!(committed.response.changed() && !committed.submitted);
    let (held, _) = show(&ctx, &mut query, 0.2, vec![down, up]);
    assert!(held.response.has_focus() && !held.submitted);
    assert!(!ctx.input(|i| i.key_pressed(Key::Enter)));
    let (fresh, _) = show(&ctx, &mut query, 0.3, key(Key::Enter));
    assert!(fresh.submitted && !fresh.response.changed());
    assert_eq!(query, "米");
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

#[test]
fn clearing_and_returning_through_the_lens_accepts_the_release_batch() {
    let value = "Long search query ".repeat(6);
    for event in [
        Event::Text(value.clone()),
        Event::Paste(value.clone()),
        Event::Ime(ImeEvent::Commit(value.clone())),
    ] {
        let ctx = Context::default();
        ctx.set_pixels_per_point(1.25);
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut query = String::from("old");
        let mut draw = |time, events| {
            frame(&ctx, time, events, |ui| {
                SearchBar::new(&mut query)
                    .width(244.)
                    .expanded(true)
                    .show(ui)
            })
        };
        let (initial, _) = draw(0., vec![]);
        let (empty, cleared) = draw(0.1, click(initial.clear.unwrap().rect.center()));
        assert!(empty.response.changed() && !empty.response.has_focus());
        assert!(ink(&cleared, "old").is_none());
        let mut press = click(empty.field_rect.left_center() + vec2(26., 0.));
        let release = press.pop().unwrap();
        draw(0.2, press);
        let (typed, out) = draw(0.3, vec![release, event]);
        assert!(typed.response.has_focus() && typed.response.changed());
        let button = typed.clear.unwrap().rect;
        let clip = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text() == value => Some(s.clip_rect),
                _ => None,
            })
            .unwrap();
        let ime = out.platform_output.ime.unwrap();
        assert!(!clip.intersects(button) && !ime.rect.intersects(button));
        let (_, settled) = draw(0.4, vec![]);
        assert_eq!(
            settled.platform_output.ime.unwrap().cursor_rect,
            ime.cursor_rect
        );
        assert_eq!(query, value);
    }
}

#[test]
fn a_narrow_query_scrolls_and_reports_ime_bounds_between_the_two_icons() {
    for rtl in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut query = String::new();
        let value = "Search ".repeat(20);
        let mut draw = |time, width, events| {
            frame(&ctx, time, events, |ui| {
                let align = if rtl { Align::Max } else { Align::Min };
                ui.with_layout(Layout::top_down(align), |ui| {
                    SearchBar::new(&mut query)
                        .inside_margin(Vec2::ZERO)
                        .width(width)
                        .expanded(true)
                        .show(ui)
                })
                .inner
            })
        };
        draw(0., 100., vec![]);
        let (bar, out) = draw(0.1, 100., vec![Event::Ime(ImeEvent::Commit(value.clone()))]);
        let ime = out.platform_output.ime.unwrap();
        // Each 20 dp icon consumes another 16 + 8 dp of padding.
        assert!(bar.response.has_focus() && bar.response.changed());
        assert_eq!(ime.rect.left(), bar.field_rect.left() + 44.);
        assert_eq!(ime.rect.width(), 12.);
        assert!(ime.rect.contains(ime.cursor_rect.center()));
        assert!(!ime.rect.intersects(bar.clear.unwrap().rect));
        let (compressed, _) = draw(0.2, 88., vec![]);
        assert!(compressed.response.has_focus() && compressed.clear.is_some());
        let registered = ctx.viewport(|v| v.prev_pass.widgets.get(bar.response.id).unwrap().rect);
        assert_eq!(registered.width(), 0.);
        let (_, out) = draw(0.3, 100., vec![]);
        assert_eq!(
            out.platform_output.ime.unwrap().cursor_rect,
            ime.cursor_rect
        );
        assert_eq!(query, value);
    }
}

#[test]
fn window_focus_hides_and_restores_the_search_cursor() {
    let ctx = Context::default();
    let mut query = String::from("keep");
    let id = show(&ctx, &mut query, 0., vec![]).0.response.id;
    for focused in [false, true] {
        let input = RawInput {
            focused,
            events: vec![Event::WindowFocused(focused)],
            ..Default::default()
        };
        let out = ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                SearchBar::new(&mut query).expanded(true).show(ui);
            });
        });
        assert!(ctx.memory(|m| m.has_focus(id)));
        assert_eq!(out.platform_output.ime.is_some(), focused);
        assert_eq!(query, "keep");
    }
}
