// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{
    CentralPanel, Context, Event, FullOutput, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape,
};

#[derive(Default)]
struct Page {
    demo: Examples,
    ctx: Context,
    out: FullOutput,
    now: f64,
}

impl Page {
    fn ready() -> Self {
        let mut page = Self::default();
        page.step(0., vec![]);
        page.step(0.02, vec![]);
        page
    }

    fn step(&mut self, dt: f64, events: Vec<Event>) {
        self.now += dt;
        self.out = self.ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(430., 880.))),
                time: Some(self.now),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    self.demo.show(ui, "Snackbar");
                });
            },
        );
    }

    fn text(&self, label: &str) -> Pos2 {
        self.out
            .shapes
            .iter()
            .find_map(|s| {
                let Shape::Text(t) = &s.shape else {
                    return None;
                };
                (t.galley.text() == label).then(|| t.visual_bounding_rect().center())
            })
            .unwrap_or_else(|| panic!("missing {label:?} at {}", self.now))
    }

    fn click(&mut self, pos: Pos2) {
        for pressed in [true, false] {
            self.step(
                0.016,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
    }

    fn choose(&mut self, label: &str) -> Id {
        self.click(self.text(label));
        let id = self.demo.snacks.host.newest().unwrap();
        self.step(0.4, vec![]);
        self.step(0.016, vec![]);
        id
    }
}

#[test]
fn custom_expires_while_indefinite_remains_and_queue_actions_skip_exiting_entries() {
    let mut p = Page::ready();
    let persistent = p.choose("Indefinite");
    let custom = p.choose("Custom (2s)");
    assert_ne!(persistent, custom);
    let old = p.text("This message stays until you dismiss it manually.");
    let new = p.text("This message uses a custom 2-second duration.");
    assert!(old.y < new.y);
    p.step(2., vec![]);
    assert_eq!(p.demo.snacks.host.newest(), Some(persistent));
    p.step(0.4, vec![]);
    assert!(
        p.text("This message stays until you dismiss it manually.")
            .y
            > old.y
    );
    let long = p.choose("Long (10s)");
    p.click(p.text("Dismiss Oldest"));
    assert_eq!(p.demo.snacks.host.oldest(), Some(long));
    p.click(p.text("Dismiss Newest"));
    assert_eq!(p.demo.snacks.host.newest(), None);
    p.step(0.4, vec![]);
    assert_eq!(p.demo.snacks.host.oldest(), None);
}

#[test]
fn queued_snackbar_timeout_cannot_inherit_an_earlier_undo() {
    let mut p = Page::ready();
    let first = p.choose("Action");
    let last = p.choose("Action: Alive");
    let button = p.ctx.read_response(first.with("action")).unwrap();
    p.click(button.rect.center());
    assert_eq!(p.demo.snacks.action, Some("Action: Undo"));
    assert_eq!(p.demo.snacks.host.oldest(), Some(last));
    p.step(3.6, vec![]);
    assert_eq!(p.demo.snacks.action, Some("Action: Expired"));
    assert!(p.demo.snacks.actions.is_empty());
}

#[test]
fn snackbar_manual_dismissal_and_action_plus_close_keep_independent_results() {
    let mut p = Page::ready();
    p.choose("Action");
    p.click(p.text("Dismiss Newest"));
    assert_eq!(p.demo.snacks.action, Some("Action: Expired"));
    for control in ["action", "close"] {
        let id = p.choose("Action + Close");
        let at = p.ctx.read_response(id.with(control)).unwrap().rect.center();
        p.click(at);
        assert_eq!(p.demo.snacks.host.newest(), None);
        assert_eq!(p.demo.snacks.action, Some("Action: Expired"));
    }
}

#[test]
fn an_old_exit_never_overwrites_a_new_action() {
    let mut p = Page::ready();
    p.choose("Action");
    p.step(3.6, vec![]);
    assert_eq!(p.demo.snacks.action, Some("Action: Expired"));
    p.step(0.01, vec![]);
    p.choose("Action: Expired");
    assert_eq!(p.demo.snacks.action, Some("Action: Alive"));
    assert_eq!(p.demo.snacks.actions.len(), 1);
}

#[test]
fn snackbar_action_title_follows_each_completion_including_an_earlier_timeout() {
    let mut p = Page::ready();
    let first = p.choose("Action");
    p.step(1.55, vec![]);
    let second = p.choose("Action: Alive");
    p.step(1.7, vec![]);
    assert_eq!(p.demo.snacks.action, Some("Action: Expired"));
    assert!(!p.demo.snacks.actions.contains(&first));
    assert_eq!(p.demo.snacks.host.newest(), Some(second));
    let button = p.ctx.read_response(second.with("action")).unwrap();
    p.click(button.rect.center());
    assert_eq!(p.demo.snacks.action, Some("Action: Undo"));
    assert!(p.demo.snacks.actions.is_empty());
    p.step(5., vec![]);
    assert_eq!(p.demo.snacks.action, Some("Action: Undo"));
}
