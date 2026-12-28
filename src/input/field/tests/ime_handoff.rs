// SPDX-License-Identifier: GPL-3.0-only

use super::*;

fn field(ui: &mut Ui, id: Id, text: &mut String, glass: bool) -> Response {
    if glass {
        ui.add(GlassTextField::new(text).id(id).single_line(true))
    } else {
        ui.add(TextField::new(text).id(id).single_line(true))
    }
}

fn mark() -> Vec<Event> {
    vec![
        Event::Ime(ImeEvent::Enabled),
        Event::Ime(ImeEvent::Preedit("ni".into())),
    ]
}

#[test]
fn switching_on_change_consumes_the_commit_and_its_correction_keys_exactly_once() {
    for glass in [false, true] {
        let ctx = Context::default();
        let (a, b) = (Id::new("first"), Id::new("second"));
        let mut first = "A".to_owned();
        let mut second = "B".to_owned();
        frame(&ctx, vec![], |ui| field(ui, a, &mut first, glass))
            .0
            .request_focus();
        frame(&ctx, mark(), |ui| field(ui, a, &mut first, glass));
        let mut events = key(Key::Backspace, Modifiers::NONE);
        events.push(Event::Ime(ImeEvent::Commit("你".into())));
        events.push(Event::Ime(ImeEvent::Disabled));
        events.push(Event::Text("!".into()));
        events.extend(enter());
        events.extend(key(Key::F2, Modifiers::NONE));
        let (next, _) = frame(&ctx, events, |ui| {
            let response = field(ui, a, &mut first, glass);
            if response.changed() {
                ui.memory_mut(|m| m.request_focus(b));
            }
            field(ui, b, &mut second, !glass)
        });
        assert!(next.has_focus() && !next.changed());
        assert_eq!(first, "A你!");
        assert_eq!(second, "B");
        assert!(ctx.input(|i| i.key_pressed(Key::F2)));
    }
}

#[test]
fn first_preedit_belongs_only_to_the_focused_editor() {
    for glass in [false, true] {
        let ctx = Context::default();
        let (a, b) = (Id::new("first"), Id::new("second"));
        let mut first = "A".to_owned();
        let mut second = "B".to_owned();
        frame(&ctx, vec![], |ui| field(ui, a, &mut first, glass))
            .0
            .request_focus();
        let (next, out) = frame(&ctx, mark(), |ui| {
            field(ui, a, &mut first, glass);
            ui.memory_mut(|m| m.request_focus(b));
            field(ui, b, &mut second, !glass)
        });
        assert!(next.has_focus() && !next.changed());
        assert!(painted(&out, "Ani").is_some());
        assert!(painted(&out, "Bni").is_none());
        // An unfocused editor earlier in the layout must not take a fresh
        // preedit from the current owner.
        let (_, out) = frame(&ctx, mark(), |ui| {
            field(ui, a, &mut first, glass);
            field(ui, b, &mut second, !glass)
        });
        assert!(painted(&out, "Bni").is_some());
        assert!(painted(&out, "Ani").is_none());
        assert_eq!((first.as_str(), second.as_str()), ("A", "B"));
    }
}

#[test]
fn a_remounted_editor_does_not_restore_the_previous_sessions_mark() {
    for glass in [false, true] {
        let ctx = Context::default();
        let id = Id::new("reused");
        let mut value = "A".to_owned();
        frame(&ctx, vec![], |ui| field(ui, id, &mut value, glass))
            .0
            .request_focus();
        let (_, marked) = frame(&ctx, mark(), |ui| field(ui, id, &mut value, glass));
        assert!(painted(&marked, "Ani").is_some());
        let _ = ctx.run(RawInput::default(), |_| {});
        ctx.memory_mut(|m| m.request_focus(id));
        let (reopened, out) = frame(&ctx, vec![], |ui| field(ui, id, &mut value, glass));
        assert!(reopened.has_focus() && !reopened.changed());
        assert!(painted(&out, "A").is_some() && painted(&out, "Ani").is_none());
        assert!(
            !frame(&ctx, enter(), |ui| field(ui, id, &mut value, glass))
                .0
                .has_focus()
        );
        assert_eq!(value, "A");
    }
}

#[test]
fn layout_retries_keep_the_mark_and_anchor_a_followup_to_the_committed_text() {
    for glass in [false, true] {
        let ctx = Context::default();
        let id = Id::new("retried");
        let mut value = "A".to_owned();
        frame(&ctx, vec![], |ui| field(ui, id, &mut value, glass))
            .0
            .request_focus();
        for (events, expected) in [
            (mark(), "Ani"),
            (
                vec![
                    Event::Ime(ImeEvent::Commit("你".into())),
                    Event::Ime(ImeEvent::Preedit("hao".into())),
                ],
                "A你hao",
            ),
        ] {
            let (_, out) = frame(&ctx, events, |ui| {
                let r = field(ui, id, &mut value, glass);
                if ui.ctx().current_pass_index() == 0 {
                    ui.ctx().request_discard("remeasure input");
                }
                r
            });
            assert!(out.platform_output.num_completed_passes > 1);
            assert!(painted(&out, expected).is_some());
        }
        assert_eq!(value, "A你");
    }
}
