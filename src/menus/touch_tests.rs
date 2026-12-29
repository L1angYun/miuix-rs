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
        // A row center is in layout coordinates. Wait for the directional
        // reveal before aiming at it. Adjacent taps still have no idle frame.
        for _ in 0..36 {
            self.frame(vec![]);
        }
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
fn leaving_without_a_tap_does_not_dismiss_or_select() {
    let mut scene = Scene::new(false);
    let (_, row, outside) = scene.open();
    for event in [
        Event::PointerMoved(row),
        Event::PointerMoved(outside),
        Event::PointerGone,
    ] {
        let (menu, bg) = scene.frame(vec![event]);
        assert!(menu.expanded && !bg.clicked());
        assert_eq!(menu.activated, None);
    }
    let (menu, _) = scene.tap(row);
    assert_eq!(menu.activated, Some((0, 1)));
}

#[test]
fn back_is_consumed_once_and_returns_focus_to_the_trigger() {
    for key in [Key::Escape, Key::BrowserBack] {
        let mut scene = Scene::new(false);
        scene.open();
        let (menu, _) = scene.frame(vec![Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        assert!(!menu.expanded && menu.activated.is_none());
        assert!(menu.response.has_focus());
        assert!(!scene.ctx.input(|i| i.key_pressed(key)));
    }
}

#[test]
fn keyboard_reopen_does_not_choose_the_focused_option() {
    for spinner in [false, true] {
        let mut scene = Scene::new(spinner);
        scene.open();
        let key = |key| {
            [true, false]
                .map(|pressed| Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                })
                .into()
        };
        let closed = scene.frame(key(Key::Escape)).0;
        assert!(!closed.expanded && closed.response.has_focus());
        let opened = scene.frame(key(Key::Enter)).0;
        assert!(opened.expanded);
        assert_eq!(opened.activated, None);
    }
}

#[test]
fn a_scoped_text_scale_is_preserved_when_the_panel_uses_another_ui() {
    use crate::typography::{TextStyle, TextStyles};
    let ctx = Context::default();
    let id = Id::new("scaled-popup");
    let item = DropdownItem::new("Title").summary("Summary");
    let rows = [Row {
        index: (0, 0),
        item: item.into(),
    }];
    let styles = TextStyles {
        body1: TextStyle::new(26.),
        body2: TextStyle::new(22.),
        ..Default::default()
    };
    let _ = ctx.run(RawInput::default(), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            let mut panel = ui.new_child(egui::UiBuilder::new());
            let unscaled = RowList::popup(ui, &rows, 400.).size;
            styles.scope(ui, |owner| {
                let mut list = RowList::popup(owner, &rows, 400.);
                let size = list.size;
                assert!(size.y > unscaled.y);
                panel.set_width(size.x);
                draw_options(owner, &mut panel, id, &mut list, None);
                assert_eq!(
                    ctx.read_response(id.with(rows[0].index))
                        .unwrap()
                        .rect
                        .size(),
                    size
                );
            });
            assert_eq!(TextStyles::of(&panel), TextStyles::default());
        });
    });
}

#[test]
fn grouped_menu_anchors_at_the_end_action_and_scrolls_after_eight_children() {
    for rtl in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let item = DropdownItem::new("A").icon(Symbol::Settings);
        let first = [item; 4];
        let mut next = [item; 4];
        next[3] = DropdownItem::new("This very long ninth child must wrap, not widen the popup");
        let groups = [DropdownEntry::new(&first), DropdownEntry::new(&next)];
        let draw = |events| {
            let mut anchor = None;
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(480., 800.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let layout = egui::Layout::top_down(if rtl {
                            egui::Align::Max
                        } else {
                            egui::Align::Min
                        });
                        let mut column = ui.new_child(egui::UiBuilder::new().layout(layout));
                        let menu = DropdownMenu::from_entries("Group", &groups)
                            .inside_margin(egui::Margin::symmetric(24, 16))
                            .start_action(|ui| {
                                ui.allocate_space(vec2(20., 20.));
                            })
                            .bottom_action(|ui| {
                                ui.allocate_space(vec2(80., 44.));
                            })
                            .show(&mut column);
                        anchor = Some(menu.response);
                    });
                },
            );
            anchor.unwrap()
        };
        let row = draw(vec![]);
        let id = Popup::default_response_id(&row);
        Popup::open_id(&ctx, id);
        for _ in 0..3 {
            draw(vec![]);
        }
        let panel = ctx.read_response(id).unwrap().rect;
        let ninth = || ctx.read_response(id.with((1_usize, 3_usize))).unwrap();
        assert_eq!(panel.width(), 200.);
        assert_eq!(panel.bottom(), ninth().rect.top());
        assert!(!ninth().interact_rect.is_positive());
        assert_eq!(panel.top(), row.rect.top() + 44.);
        assert!(panel.top() < row.rect.bottom());
        if rtl {
            assert_eq!(panel.left(), row.rect.left() + 24.);
        } else {
            assert_eq!(panel.right(), row.rect.right() - 24.);
        }

        draw(vec![
            Event::PointerMoved(panel.center()),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0., -160.),
                modifiers: Modifiers::NONE,
            },
        ]);
        for _ in 0..10 {
            draw(vec![]);
        }
        assert!(ninth().interact_rect.is_positive());
        assert_eq!(ctx.read_response(id).unwrap().rect, panel);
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
