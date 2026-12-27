// SPDX-License-Identifier: GPL-3.0-only
// Touch sequences corresponding to OverlayListPopupTouchReleaseTest.kt.

use super::*;
use egui::{
    CentralPanel, Context, Event, PointerButton, Pos2, RawInput, TouchDeviceId, TouchId, TouchPhase,
};

struct Scene {
    ctx: Context,
    spinner: bool,
    collapse: bool,
    selected: usize,
}

impl Scene {
    fn new(spinner: bool) -> Self {
        Self {
            ctx: Context::default(),
            spinner,
            collapse: true,
            selected: 0,
        }
    }

    fn frame(&mut self, events: Vec<Event>) -> (DropdownResponse, Response) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(440.0, 600.0))),
            events,
            ..Default::default()
        };
        let mut result = None;
        let _ = self.ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let labels = ["System", "Dark"];
                let menu = if self.spinner {
                    SpinnerPreference::new("Theme", &mut self.selected, &labels)
                        .collapse_on_selection(self.collapse)
                        .show(ui)
                } else {
                    DropdownMenu::new("Theme", &mut self.selected, &labels)
                        .collapse_on_selection(self.collapse)
                        .show(ui)
                };
                let background = ui.allocate_response(ui.available_size(), Sense::click());
                result = Some((menu, background));
            });
        });
        result.unwrap()
    }

    fn tap(&mut self, pos: Pos2) -> (DropdownResponse, Response) {
        // Match the primary contact emitted by desktop/src/events.rs, including
        // PointerGone on release. No idle frame between adjacent taps.
        let contact = |phase| Event::Touch {
            device_id: TouchDeviceId(1),
            id: TouchId(1),
            phase,
            pos,
            force: None,
        };
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.frame(vec![
            contact(TouchPhase::Start),
            Event::PointerMoved(pos),
            button(true),
        ]);
        self.frame(vec![
            contact(TouchPhase::End),
            button(false),
            Event::PointerGone,
        ])
    }

    fn open(&mut self) -> (Pos2, Pos2, Pos2) {
        let (menu, background) = self.frame(vec![]);
        let anchor = menu.response.rect.center();
        let popup = Popup::default_response_id(&menu.response);
        assert!(self.tap(anchor).0.expanded);
        // Allow egui to measure and place the popup before the first row tap.
        self.frame(vec![]);
        self.frame(vec![]);
        let row = self
            .ctx
            .read_response(popup.with((0_usize, 1_usize)))
            .unwrap();
        let outside = background.rect.left_bottom() + vec2(32.0, -32.0);
        assert!(background.rect.contains(row.rect.center()));
        assert!(
            !self
                .ctx
                .read_response(popup)
                .unwrap()
                .rect
                .contains(outside)
        );
        (anchor, row.rect.center(), outside)
    }
}

#[test]
fn outside_touch_only_dismisses_and_the_next_touch_reaches_the_background() {
    for spinner in [false, true] {
        let mut scene = Scene::new(spinner);
        let (anchor, row, outside) = scene.open();
        let (dismissed, bg) = scene.tap(outside);
        assert!(!dismissed.expanded && dismissed.activated.is_none());
        assert!(!bg.clicked(), "the dismissing tap leaked through the popup");

        let (closed, bg) = scene.tap(row);
        assert!(bg.clicked(), "the closed row swallowed the next touch");
        assert!(closed.activated.is_none());
        assert_eq!(scene.selected, 0);
        assert!(scene.tap(anchor).0.expanded);
    }
}

#[test]
fn choosing_a_row_releases_its_hit_target_before_the_next_contact() {
    for spinner in [false, true] {
        let mut scene = Scene::new(spinner);
        let (_, row, _) = scene.open();
        let (chosen, bg) = scene.tap(row);
        assert_eq!(chosen.activated, Some((0, 1)));
        assert!(!chosen.expanded && chosen.response.changed() && !bg.clicked());
        let (closed, bg) = scene.tap(row);
        assert!(closed.activated.is_none() && bg.clicked());
        assert_eq!(scene.selected, 1);
    }
}

#[test]
fn persistent_list_keeps_its_touch_target_until_dismissed_then_reopens_immediately() {
    let mut scene = Scene::new(false);
    scene.collapse = false;
    let (anchor, row, outside) = scene.open();
    for _ in 0..2 {
        let (chosen, bg) = scene.tap(row);
        assert!(chosen.expanded && !bg.clicked());
        assert_eq!(chosen.activated, Some((0, 1)));
    }
    let (dismissed, bg) = scene.tap(outside);
    assert!(!dismissed.expanded && !bg.clicked());
    assert!(scene.tap(anchor).0.expanded);
}
