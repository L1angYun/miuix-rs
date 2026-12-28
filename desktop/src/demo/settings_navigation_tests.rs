// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{Event, FullOutput, Modifiers, PointerButton, Pos2, RawInput, Shape};

struct Scene {
    app: Demo,
    ctx: Context,
    time: f64,
    output: FullOutput,
}

impl Scene {
    fn new(page: usize) -> Self {
        let mut app = Demo::new(page, false, false);
        app.settings.swipe_back = true;
        Self {
            app,
            ctx: Context::default(),
            time: 0.,
            output: FullOutput::default(),
        }
    }

    fn frame(&mut self, dt: f64, events: Vec<Event>) {
        self.time += dt;
        self.output = self.ctx.run(
            RawInput {
                time: Some(self.time),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280., 1220.))),
                events,
                ..Default::default()
            },
            |ctx| self.app.show(ctx),
        );
    }

    fn settle(&mut self) {
        self.frame(0.016, vec![]);
        self.frame(0.8, vec![]);
        self.frame(0.016, vec![]);
    }

    fn label(&self, text: &str) -> Option<Pos2> {
        self.output
            .shapes
            .iter()
            .find_map(|entry| match &entry.shape {
                Shape::Text(t) if t.galley.text() == text => {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            })
    }

    fn press(&mut self, pos: Pos2, pressed: bool) {
        self.frame(
            if pressed { 0.016 } else { 0.2 },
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

    fn click(&mut self, text: &str) {
        let pos = self.label(text).unwrap_or_else(|| panic!("missing {text}"));
        self.press(pos, true);
        self.press(pos, false);
    }

    fn drag(&mut self, start: Pos2, end: Pos2) {
        self.press(start, true);
        self.frame(0.2, vec![Event::PointerMoved(end)]);
        self.press(end, false);
        self.settle();
    }
}

#[test]
fn expanded_rail_is_excluded_and_swipe_back_follows_the_content_viewport() {
    for glass in [false, true] {
        let mut s = Scene::new(7);
        s.app.settings.glass_rail = glass;
        s.settle();
        let first = s.label("Miuix").unwrap();
        assert!(first.x > 100.);
        let from = pos2(first.x, 605.);
        let to = pos2(1150., 605.);
        s.drag(pos2(10., from.y), to);
        assert_eq!(s.app.settings.sub, 3);
        s.drag(from, from + vec2(5., 100.));
        assert_eq!(s.app.settings.sub, 3);
        let short = from + vec2(200., 0.);
        s.press(from, true);
        s.frame(0.2, vec![Event::PointerMoved(short)]);
        let during = s.label("Miuix").unwrap();
        assert!(
            (during.x - first.x - 192.).abs() < 2.,
            "glass={glass}: {during:?}"
        );
        s.press(short, false);
        s.settle();
        assert_eq!(s.app.settings.sub, 3);
        assert!((s.label("Miuix").unwrap().x - first.x).abs() < 1.);
        s.drag(from, to);
        assert_eq!(s.app.settings.sub, 2);
        s.drag(from, to);
        assert_eq!(s.app.settings.sub, 0);
        assert_eq!(s.app.page, 4);
    }
}

#[test]
fn settings_links_open_with_the_selected_transition_and_return_in_order() {
    for style in [1, 2] {
        let mut s = Scene::new(4);
        s.app.settings.transition_style = style;
        s.app.settings.blur = false;
        s.settle();
        for (name, target) in [("About", 2), ("Third Party Licenses", 3)] {
            s.click(name);
            assert_eq!(s.app.settings.sub, target);
            s.frame(0.016, vec![]);
            s.frame(0.09, vec![]);
            assert!(
                s.output
                    .shapes
                    .iter()
                    .any(|e| matches!(e.shape, Shape::Callback(_)))
            );
            s.settle();
        }
        for target in [2, 0] {
            s.drag(pos2(340., 600.), pos2(1150., 600.));
            assert_eq!(s.app.settings.sub, target);
        }
    }
}

#[test]
fn changing_transition_style_in_theme_settings_changes_its_own_return_motion() {
    let mut s = Scene::new(4);
    s.app.settings.transition_style = 2;
    s.settle();
    s.click("Theme Settings");
    s.settle();
    assert_eq!(s.app.settings.sub, 1);
    s.app.settings.transition_style = 0;
    let before = s.label("Follow System").unwrap();
    let end = before + vec2(200., 0.);
    s.press(before, true);
    s.frame(0.2, vec![Event::PointerMoved(end)]);
    let during = s.label("Follow System").unwrap();
    assert!((during.x - before.x - 192.).abs() < 2.);
    s.press(end, false);
    s.settle();
    assert_eq!(s.app.settings.sub, 1);
    s.drag(before, pos2(1150., before.y));
    assert_eq!(s.app.settings.sub, 0);
}

#[test]
fn a_drag_started_while_the_about_license_dialog_is_open_cannot_dismiss_about() {
    let mut s = Scene::new(6);
    s.settle();
    s.click("License");
    s.settle();
    assert!(s.label("GNU GPL v3.0").is_some());
    s.drag(pos2(340., 220.), pos2(1140., 220.));
    assert_eq!(s.app.settings.sub, 2);
}

#[test]
fn theme_and_license_respect_hidden_bars_and_disabled_swipe() {
    for (page, title) in [(5, "Theme Settings"), (7, "Third Party Licenses")] {
        let mut s = Scene::new(page);
        s.app.settings.top = false;
        s.app.settings.swipe_back = false;
        s.settle();
        assert!(s.label(title).is_none());
        s.drag(pos2(340., 230.), pos2(1140., 230.));
        assert_eq!(s.app.settings.sub, page - 4);
        s.app.settings.top = true;
        s.settle();
        assert!(s.label(title).is_some());
    }
}
