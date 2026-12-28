// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::{DropdownEntry, DropdownItem, IconCascadingDropdownMenu, IconDropdownMenu, Symbol};
use egui::{
    CentralPanel, Event, Frame, Key, Modifiers, PointerButton, RawInput, UiBuilder, UiStackInfo,
    vec2,
};

struct Pair {
    ctx: Context,
    anchors: [Pos2; 2],
    ids: [Id; 2],
    expanded: [bool; 2],
    actions: [usize; 2],
    window: bool,
}

impl Pair {
    fn new(window: bool) -> Self {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut scene = Self {
            ctx,
            anchors: [Pos2::ZERO; 2],
            ids: [Id::NULL; 2],
            expanded: [false; 2],
            actions: [0; 2],
            window,
        };
        scene.frame(vec![]);
        scene
    }

    fn pane(screen: Rect, index: usize) -> Rect {
        let width = screen.width() * 0.5;
        Rect::from_min_size(
            screen.min + vec2(index as f32 * width, 0.),
            vec2(width, screen.height()),
        )
    }

    fn frame(&mut self, events: Vec<Event>) {
        let ctx = self.ctx.clone();
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(680., 480.))),
                time: Some(ctx.cumulative_pass_nr() as f64 / 60.),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let items = [DropdownItem::new("First"), DropdownItem::new("Second")];
                    let entries = [DropdownEntry::new(&items)];
                    for index in 0..2 {
                        let pane = Self::pane(ctx.screen_rect(), index);
                        let mut cell = ui.new_child(
                            UiBuilder::new()
                                .id_salt(index)
                                .max_rect(pane)
                                .ui_stack_info(
                                    UiStackInfo::default()
                                        .with_tag_value("miuix.scaffold.bounds", pane),
                                ),
                        );
                        cell.shrink_clip_rect(pane);
                        let (response, expanded, chosen) = if index == 0 {
                            let out = IconDropdownMenu::new(Symbol::Settings, &entries)
                                .render_in_root_scaffold(false)
                                .show(&mut cell);
                            (out.response, out.expanded, out.activated.is_some())
                        } else {
                            let out = IconCascadingDropdownMenu::new(Symbol::Settings, &entries)
                                .render_in_root_scaffold(false)
                                .window(self.window)
                                .show(&mut cell);
                            (out.response, out.expanded, out.activated.is_some())
                        };
                        self.anchors[index] = response.rect.center();
                        self.ids[index] = Popup::default_response_id(&response);
                        self.expanded[index] = expanded;
                        self.actions[index] += usize::from(chosen);
                    }
                });
            },
        );
    }

    fn click(&mut self, pos: Pos2) {
        for pressed in [true, false] {
            self.frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    pressed,
                    button: PointerButton::Primary,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
        self.frame(vec![]);
        self.frame(vec![]);
    }

    fn row(&self, index: usize) -> Pos2 {
        let row = self
            .ctx
            .read_response(self.ids[index].with((0usize, 0usize)))
            .unwrap();
        let host = Self::pane(self.ctx.screen_rect(), index);
        assert!(row.interact_rect.is_positive() && host.contains_rect(row.interact_rect));
        row.interact_rect.center()
    }
}

#[test]
fn local_backdrop_consumes_only_wheel_events_over_its_own_pane() {
    for active in [0, 1] {
        let mut pair = Pair::new(false);
        pair.click(pair.anchors[active]);
        for index in [0, 1] {
            let pane = Pair::pane(pair.ctx.screen_rect(), index);
            pair.frame(vec![
                Event::PointerMoved(pane.center_bottom() - vec2(0., 24.)),
                Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0., -4.),
                    modifiers: Modifiers::NONE,
                },
            ]);
            let consumed = pair.ctx.input(|i| i.smooth_scroll_delta == Vec2::ZERO);
            assert_eq!(consumed, active == index);
        }
    }
}

#[test]
fn adjacent_scaffolds_keep_live_rows_and_independent_dismissal() {
    for first in [0, 1] {
        let mut pair = Pair::new(false);
        pair.click(pair.anchors[first]);
        pair.click(pair.anchors[1 - first]);
        assert_eq!(pair.expanded, [true, true]);
        pair.click(pair.row(first));
        assert!(!pair.expanded[first] && pair.expanded[1 - first]);
        assert!(Popup::is_id_open(&pair.ctx, pair.ids[1 - first]));
        pair.click(pair.row(1 - first));
        assert_eq!(pair.actions, [1, 1]);
        assert!(!Popup::is_any_open(&pair.ctx));
    }
}

#[test]
fn back_targets_the_last_opened_host_regardless_of_render_order() {
    for first in [0, 1] {
        let mut pair = Pair::new(false);
        pair.click(pair.anchors[first]);
        pair.click(pair.anchors[1 - first]);
        for (key, remaining) in [(Key::Escape, true), (Key::BrowserBack, false)] {
            pair.frame(
                [true, false]
                    .map(|pressed| Event::Key {
                        key,
                        pressed,
                        physical_key: None,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    })
                    .into(),
            );
            pair.frame(vec![]);
            assert_eq!(pair.expanded[first], remaining);
            assert!(!pair.expanded[1 - first]);
            assert_eq!(Popup::is_id_open(&pair.ctx, pair.ids[first]), remaining);
        }
    }
}

#[test]
fn window_dismissal_does_not_click_or_close_the_local_menu_underneath() {
    let mut pair = Pair::new(true);
    pair.click(pair.anchors[0]);
    let left = pair.row(0);
    pair.click(pair.anchors[1]);
    assert!(Popup::is_id_open(&pair.ctx, pair.ids[1]));
    pair.click(left);
    assert_eq!(pair.expanded, [true, false]);
    assert_eq!(pair.actions, [0, 0]);
    assert!(Popup::is_id_open(&pair.ctx, pair.ids[0]));
}
