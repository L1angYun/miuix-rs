// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{Event, FullOutput, Key, Modifiers, PointerButton, Pos2, RawInput, Shape, pos2};

const NESTED: &str = "Nested Navigation Test";
const BACK: Pos2 = pos2(32., 30.);

struct Scene {
    ctx: Context,
    routes: Routes,
    time: f64,
    size: Vec2,
    output: FullOutput,
}

impl Scene {
    fn new(animate: bool) -> Self {
        let mut s = Self {
            ctx: Context::default(),
            routes: Routes::default(),
            time: 0.,
            size: vec2(420., 840.),
            output: FullOutput::default(),
        };
        if !animate {
            s.ctx.style_mut(|style| style.animation_time = 0.);
        }
        s.routes.open(NESTED).unwrap();
        s.settle();
        s
    }

    fn frame(&mut self, dt: f64, events: Vec<Event>) {
        self.time += dt;
        self.output = self.ctx.run(
            RawInput {
                time: Some(self.time),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
                events,
                ..Default::default()
            },
            |ctx| {
                self.routes.show(ctx, Palette::LIGHT);
                let menu = Id::new("nested-quick-menu");
                if egui::Popup::is_id_open(ctx, menu) {
                    egui::Popup::new(menu, ctx.clone(), pos2(80., 80.), LayerId::background())
                        .open_memory(None)
                        .show(|ui| ui.label("Quick menu"));
                }
            },
        );
    }

    fn settle(&mut self) {
        self.frame(0.016, vec![]);
        self.frame(0.65, vec![]);
    }

    fn label(&self, name: &str) -> Pos2 {
        self.output
            .shapes
            .iter()
            .find_map(|shape| {
                if let Shape::Text(t) = &shape.shape
                    && t.galley.text() == name
                {
                    return Some(t.visual_bounding_rect().center());
                }
                None
            })
            .unwrap_or_else(|| panic!("Missing {name:?}"))
    }

    fn click(&mut self, pos: Pos2) {
        for pressed in [true, false] {
            self.frame(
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

    fn key(&mut self, key: Key) {
        self.frame(
            0.016,
            [true, false]
                .map(|pressed| Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                })
                .into(),
        );
    }

    fn escape(&mut self) {
        self.key(Key::Escape);
    }

    fn push_inner(&mut self) -> Id {
        let id = self.routes.display.current_id().unwrap();
        self.click(self.label("Push inner level"));
        self.settle();
        assert_eq!(self.routes.pages[&id].inner.back_stack, [1, 2]);
        id
    }
}

#[test]
fn a_second_callback_from_the_same_inner_level_does_not_push_a_duplicate() {
    let mut stack = NavController::new(1);
    assert!(nested::push_inner(&mut stack, 1));
    assert!(!nested::push_inner(&mut stack, 1));
    assert_eq!(stack.back_stack, [1, 2]);
    assert!(stack.pop());
    assert!(!stack.pop());
    assert!(nested::push_inner(&mut stack, 1));
}

#[test]
fn fast_second_tap_during_inner_push_cannot_duplicate_the_departing_level() {
    let mut s = Scene::new(true);
    let id = s.routes.display.current_id().unwrap();
    let pos = s.label("Push inner level");
    s.click(pos);
    s.click(pos);
    s.settle();
    assert_eq!(s.routes.pages[&id].inner.back_stack, [1, 2]);
    s.click(s.label("Pop inner level"));
    s.settle();
    assert_eq!(s.routes.pages[&id].inner.back_stack, [1]);
}

#[test]
fn keyboard_focus_exposes_the_back_button_and_enter_exits_the_page() {
    let mut s = Scene::new(false);
    s.key(Key::Tab);
    assert!(
        s.output
            .platform_output
            .events
            .iter()
            .any(|event| matches!(event,
                egui::output::OutputEvent::FocusGained(info)
                if info.typ == egui::WidgetType::Button && info.label.as_deref() == Some("Back")
            ))
    );
    s.key(Key::Enter);
    assert_eq!(s.routes.nav.back_stack, ["Home"]);
}

#[test]
fn header_back_exits_the_whole_nested_page() {
    let mut s = Scene::new(false);
    s.push_inner();
    s.click(BACK);
    assert_eq!(s.routes.nav.back_stack, ["Home"]);
    assert!(
        s.output
            .platform_output
            .events
            .iter()
            .any(|event| matches!(event,
                egui::output::OutputEvent::Clicked(info)
                if info.typ == egui::WidgetType::Button && info.label.as_deref() == Some("Back")
            ))
    );
}

#[test]
fn immediately_after_dismissing_the_cover_escape_belongs_to_the_revealed_stack() {
    for animated in [false, true] {
        let mut s = Scene::new(animated);
        let id = s.push_inner();
        s.click(s.label("Push an outer page on top"));
        s.settle();
        assert_eq!(s.routes.nav.current(), Some(&"Navigation test"));
        s.click(BACK);
        assert_eq!(s.routes.nav.current(), Some(&NESTED));
        s.escape();
        assert_eq!(s.routes.nav.current(), Some(&NESTED), "animated={animated}");
        assert_eq!(s.routes.display.current_id(), Some(id));
        assert_eq!(s.routes.pages[&id].inner.back_stack, [1]);
        s.settle();
        s.escape();
        assert_eq!(s.routes.nav.current(), Some(&"Home"));
    }
}

#[test]
fn popup_handling_precedes_both_back_stacks() {
    let mut s = Scene::new(false);
    let id = s.push_inner();
    let popup = Id::new("nested-quick-menu");
    egui::Popup::open_id(&s.ctx, popup);
    s.settle();
    s.label("Quick menu");
    s.escape();
    assert_eq!(s.routes.nav.current(), Some(&NESTED));
    assert_eq!(s.routes.pages[&id].inner.back_stack, [1, 2]);
    assert!(!egui::Popup::is_id_open(&s.ctx, popup));
    s.escape();
    assert_eq!(s.routes.pages[&id].inner.back_stack, [1]);
}

#[test]
fn one_mouse_back_press_cannot_pop_both_layers_when_animation_is_off() {
    let mut s = Scene::new(false);
    let id = s.push_inner();
    s.click(s.label("Push an outer page on top"));
    s.settle();
    s.frame(
        0.016,
        vec![Event::PointerButton {
            pos: pos2(80., 90.),
            button: PointerButton::Extra1,
            pressed: true,
            modifiers: Modifiers::NONE,
        }],
    );
    assert_eq!(s.routes.nav.current(), Some(&NESTED));
    assert_eq!(s.routes.pages[&id].inner.back_stack, [1, 2]);
}

#[test]
fn transition_pointer_shield_does_not_swallow_inner_system_back() {
    let mut s = Scene::new(true);
    s.routes.block_input = true;
    let id = s.push_inner();
    s.click(s.label("Push an outer page on top"));
    s.settle();
    s.escape();
    assert_eq!(s.routes.nav.current(), Some(&NESTED));
    assert_eq!(s.routes.pages[&id].inner.back_stack, [1, 2]);
    s.frame(0.065, vec![]);
    s.escape();
    assert_eq!(s.routes.display.driver().phase(), NavPhase::Programmatic);
    assert_eq!(s.routes.pages[&id].inner.back_stack, [1]);
}

#[test]
fn system_back_hint_wraps_instead_of_hiding_the_covered_page_rule() {
    let mut s = Scene::new(false);
    s.size = vec2(320., 840.);
    s.settle();
    for expected in [
        "System back pops the inner stack below first. At inner level 1 it falls through and pops this page. While another page covers this one, back never touches the inner stack.",
        "Back then pops the outer page, not this stack",
    ] {
        assert!(
            s.output.shapes.iter().any(|shape| matches!(&shape.shape,
                Shape::Text(label) if label.galley.text() == expected
                    && !label.galley.elided && label.galley.rows.len() > 1
            )),
            "Expected wrapped text {expected:?}"
        );
    }
}

#[test]
fn nested_header_can_be_hidden_and_the_fixed_height_card_scrolls() {
    let mut s = Scene::new(false);
    s.routes.show_top_app_bar = false;
    s.size = vec2(420., 320.);
    s.settle();
    assert!(
        !s.output
            .shapes
            .iter()
            .any(|shape| matches!(&shape.shape, Shape::Text(t)
        if t.galley.text() == "Nested Navigation"))
    );
    let before = s.label("Inner stack");
    s.frame(
        0.016,
        vec![
            Event::PointerMoved(pos2(200., 130.)),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0., -220.),
                modifiers: Modifiers::NONE,
            },
        ],
    );
    for _ in 0..12 {
        s.frame(0.016, vec![]);
    }
    let pos = s.label("Push an outer page on top");
    assert!(pos.y < s.size.y && pos.y > 0. && pos.y < before.y + 100.);
    s.click(pos);
    assert_eq!(s.routes.nav.current(), Some(&"Navigation test"));
}

#[test]
fn browser_back_key_goes_to_the_inner_stack_before_the_parent() {
    let mut s = Scene::new(false);
    let id = s.push_inner();
    s.key(Key::BrowserBack);
    assert_eq!(s.routes.nav.current(), Some(&NESTED));
    assert_eq!(s.routes.pages[&id].inner.back_stack, [1]);
    s.key(Key::BrowserBack);
    assert_eq!(s.routes.nav.current(), Some(&"Home"));
}
