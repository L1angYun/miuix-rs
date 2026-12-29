// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{Event, FullOutput, Modifiers, PointerButton, Pos2, RawInput, Shape};

struct Scene {
    app: Demo,
    ctx: Context,
    time: f64,
    output: FullOutput,
    native: Option<crate::events::Input>,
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
            native: None,
        }
    }

    fn frame(&mut self, dt: f64, events: Vec<Event>) {
        self.time += dt;
        let mut raw = match &mut self.native {
            Some(input) => input.take([1280, 1220], 1., self.time),
            None => RawInput {
                time: Some(self.time),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280., 1220.))),
                ..Default::default()
            },
        };
        raw.events.extend(events);
        self.output = self.ctx.run(raw, |ctx| self.app.show(ctx));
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
fn native_theme_drives_the_first_frame_and_reenabling_system_keeps_monet() {
    use miuix::Colors;
    use tauri_runtime_wry::tao::{event::WindowEvent, window::Theme};
    let mut s = Scene::new(5);
    s.native = Some(crate::events::Input::for_window(Some(tauri::Theme::Dark)));
    s.app.native_launch();
    s.frame(0., vec![]);
    assert_eq!(Colors::installed_in(&s.ctx), Some(Colors::fixed(true)));
    s.settle();
    s.click("Monet Dynamic Color");
    s.settle();
    assert_eq!(
        Colors::installed_in(&s.ctx),
        Some(Colors::platform_dynamic(true))
    );
    s.click("Light Mode");
    s.settle();
    assert!(!s.app.settings.follow_system);
    assert_eq!(
        Colors::installed_in(&s.ctx),
        Some(Colors::platform_dynamic(false))
    );
    s.click("Follow System");
    s.settle();
    assert!(s.app.settings.follow_system);
    assert_eq!(
        Colors::installed_in(&s.ctx),
        Some(Colors::platform_dynamic(true))
    );
    let change = WindowEvent::ThemeChanged(Theme::Light);
    assert!(s.native.as_mut().unwrap().handle(&change, 1.));
    s.settle();
    assert_eq!(
        Colors::installed_in(&s.ctx),
        Some(Colors::platform_dynamic(false))
    );
}

#[test]
fn theme_click_paints_the_selected_preview_with_the_new_roles_on_release() {
    use miuix::Colors;

    let mut s = Scene::new(5);
    for (action, expected) in [
        ("Dark Mode", Colors::fixed(true)),
        ("Monet Dynamic Color", Colors::platform_dynamic(true)),
        ("Light Mode", Colors::platform_dynamic(false)),
    ] {
        s.settle();
        s.click(action);
        // Check the release output before a later repaint can hide stale ink.
        assert_eq!(Colors::installed_in(&s.ctx), Some(expected), "{action}");
        let selected = if expected.dark {
            "Dark Mode"
        } else {
            "Light Mode"
        };
        let ink = s.output.shapes.iter().find_map(|entry| match &entry.shape {
            Shape::Text(t) if t.galley.text() == selected => Some(t.fallback_color),
            _ => None,
        });
        assert_eq!(ink, Some(expected.primary), "{action}");
    }
}

#[test]
fn single_pass_theme_change_requests_a_follow_up_frame() {
    let mut s = Scene::new(5);
    s.ctx
        .options_mut(|options| options.max_passes = 1.try_into().unwrap());
    s.settle();
    s.click("Dark Mode");
    assert!(s.ctx.has_requested_repaint());
    s.frame(0.016, vec![]);
    assert_eq!(
        miuix::Colors::installed_in(&s.ctx),
        Some(miuix::Colors::fixed(true))
    );
}

#[test]
fn dark_start_and_fixed_mode_do_not_discard_the_native_appearance() {
    for (dark, fixed, native) in [
        (true, false, tauri::Theme::Light),
        (true, true, tauri::Theme::Light),
        (false, true, tauri::Theme::Dark),
    ] {
        let mut s = Scene::new(5);
        s.native = Some(crate::events::Input::for_window(Some(native)));
        s.app = Demo::new(5, dark, false);
        if fixed {
            s.app.fixed_theme();
        }
        s.app.native_launch();
        s.settle();
        assert_eq!(s.app.settings.dark, dark);
        if !fixed {
            s.click("Follow System");
            s.settle();
        }
        assert!(!s.app.settings.follow_system);
        s.click("Follow System");
        s.settle();
        assert!(s.app.settings.follow_system);
        assert_eq!(s.app.settings.dark, native == tauri::Theme::Dark);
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

#[test]
fn license_end_and_wheel_stop_at_the_same_last_card() {
    let mut scene = Scene::new(7);
    scene.settle();
    let first = scene.label("Miuix").unwrap();
    let events = |key| {
        [true, false].map(|pressed| Event::Key {
            key,
            pressed,
            physical_key: None,
            repeat: false,
            modifiers: Modifiers::NONE,
        })
    };
    scene.frame(0.016, events(Key::End).into());
    scene.settle();
    let last = include_str!("../settings/licenses/windows.tsv")
        .lines()
        .next_back()
        .unwrap()
        .split('\t')
        .nth(1)
        .unwrap();
    let position = scene.label(last).unwrap();
    scene.frame(
        0.016,
        vec![
            Event::PointerMoved(position),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0., -6.),
                modifiers: Modifiers::NONE,
            },
        ],
    );
    scene.settle();
    assert_eq!(scene.label(last), Some(position));

    scene.frame(0.016, events(Key::Home).into());
    scene.settle();
    assert_eq!(scene.label("Miuix"), Some(first));
}
