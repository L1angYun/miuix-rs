// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{
    TextEdit,
    text::{CCursor, CCursorRange},
};

#[test]
fn results_see_only_commits_and_cancelling_restores_a_backward_selection() {
    let mut scene = Scene::new();
    scene.query = "AxyB".into();
    let id = scene.frame(vec![]).unwrap().field.id;
    let mut state = TextEdit::load_state(&scene.ctx, id).unwrap();
    let range = CCursorRange::two(CCursor::new(3), CCursor::new(1));
    state.cursor.set_char_range(Some(range));
    TextEdit::store_state(&scene.ctx, id, state);
    for events in [
        vec![
            Event::Ime(ImeEvent::Enabled),
            Event::Ime(ImeEvent::Preedit("ni".into())),
        ],
        vec![Event::Ime(ImeEvent::Preedit("nin".into()))],
        vec![key(Key::Enter), key_up(Key::Enter)],
        vec![
            Event::Ime(ImeEvent::Preedit(String::new())),
            Event::Ime(ImeEvent::Disabled),
        ],
    ] {
        let r = scene.frame(events).unwrap();
        assert!(!r.submitted && !r.field.changed());
        assert!(scene.ime && r.field.has_focus());
        assert_eq!(r.inner, "AxyB");
        assert_eq!(
            TextEdit::load_state(&scene.ctx, id)
                .unwrap()
                .cursor
                .char_range(),
            Some(range)
        );
    }
    scene.frame(vec![Event::Ime(ImeEvent::Preedit("ni".into()))]);
    let r = scene
        .frame(vec![
            Event::Ime(ImeEvent::Commit("你".into())),
            Event::Ime(ImeEvent::Disabled),
            key(Key::Enter),
            key_up(Key::Enter),
        ])
        .unwrap();
    assert_eq!(r.inner, "A你B");
    assert!(r.field.changed() && !r.submitted && scene.ime);
    let r = scene.frame(vec![key(Key::Enter)]).unwrap();
    assert!(r.submitted && !scene.ime && scene.open);
}

#[test]
fn a_mark_does_not_cross_escape_focus_loss_or_reopening() {
    let mut scene = Scene::new();
    let mark = || vec![Event::Ime(ImeEvent::Preedit("ni".into()))];
    scene.frame(mark());
    scene.frame(vec![key(Key::Escape)]);
    scene.frame(vec![escape_up()]);
    assert!(scene.open && scene.query.is_empty());
    scene.frame(mark()).unwrap().field.surrender_focus();
    let blurred = scene.frame(vec![]).unwrap();
    assert!(!blurred.field.has_focus() && blurred.inner.is_empty());
    blurred.field.request_focus();
    assert!(
        scene
            .frame(vec![key(Key::Enter), key_up(Key::Enter)])
            .unwrap()
            .submitted
    );
    scene.frame(mark());
    scene.open = false;
    assert!(scene.frame(vec![]).is_none());
    scene.open = true;
    scene.frame(vec![]);
    let fresh = scene.frame(vec![key(Key::Enter)]).unwrap();
    assert!(fresh.submitted && fresh.inner.is_empty());
}

#[test]
fn direct_text_paste_and_ime_commit_keep_one_line_and_whole_graphemes() {
    let mut scene = Scene::new();
    let result = scene
        .frame(vec![
            Event::Text("a\nb".into()),
            Event::Paste("\rc".into()),
            Event::Ime(ImeEvent::Commit("d\ne".into())),
        ])
        .unwrap();
    assert_eq!(result.inner, "a b cd e");
    scene.frame(vec![Event::Text("👩‍💻e\u{301}".into())]);
    assert_eq!(
        scene.frame(vec![key(Key::Backspace)]).unwrap().inner,
        "a b cd e👩‍💻"
    );
    scene.frame(vec![key(Key::ArrowLeft)]);
    assert_eq!(
        scene.frame(vec![key(Key::Delete)]).unwrap().inner,
        "a b cd e"
    );
    let ignored = scene
        .frame(vec![Event::Ime(ImeEvent::Commit("\n".into()))])
        .unwrap();
    assert_eq!(ignored.inner, "a b cd e");
    assert!(!ignored.submitted && !ignored.field.changed());
}
