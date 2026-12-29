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

    fn drag(&mut self, from: Pos2, to: Pos2) -> NavPhase {
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.frame(0.016, vec![Event::PointerMoved(from), button(from, true)]);
        self.frame(0.2, vec![Event::PointerMoved(to)]);
        let phase = self.routes.display.driver().phase();
        // Hold at the destination so the distance decides the release.
        self.frame(0.2, vec![button(to, false)]);
        phase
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
fn swipe_dismisses_the_outer_entry_even_when_the_inner_stack_owns_system_back() {
    for (width, inset) in [(420., 0.), (1280., 262.)] {
        let mut s = Scene::new(true);
        s.size.x = width;
        s.routes.start_inset = inset;
        s.settle();
        let id = s.push_inner();
        let extent = width - inset;
        let row = s.label("Push inner level");
        let start = pos2(inset + 32., row.y);
        if inset > 0. {
            // Starts over the rail are outside the navigation viewport.
            assert_eq!(
                s.drag(pos2(12., row.y), row + vec2(500., 0.)),
                NavPhase::Idle
            );
        }
        assert_eq!(
            s.drag(start, start + vec2(extent * 0.25, 0.)),
            NavPhase::Gesture
        );
        assert_eq!(s.routes.display.driver().phase(), NavPhase::Cancel);
        s.settle();
        assert_eq!(s.routes.display.current_id(), Some(id));
        assert_eq!(s.routes.pages[&id].inner.back_stack, [1, 2]);
        assert_eq!(
            s.drag(start, start + vec2(extent * 0.75, 0.)),
            NavPhase::Gesture
        );
        assert_eq!(s.routes.display.driver().phase(), NavPhase::Commit);
        assert_eq!(s.routes.nav.back_stack, ["Home"]);
        assert_eq!(s.routes.pages[&id].inner.back_stack, [1, 2]);
        s.settle();
        assert!(!s.routes.pages.contains_key(&id));
    }
}

#[test]
fn disabling_swipe_keeps_both_stacks_and_preserves_inner_system_back() {
    let mut s = Scene::new(false);
    let id = s.push_inner();
    s.routes.swipe_back = false;
    let y = s.label("Pop inner level").y;
    assert_eq!(s.drag(pos2(30., y), pos2(380., y)), NavPhase::Idle);
    assert_eq!(s.routes.display.current_id(), Some(id));
    assert_eq!(s.routes.pages[&id].inner.back_stack, [1, 2]);
    s.escape();
    assert_eq!(s.routes.display.current_id(), Some(id));
    assert_eq!(s.routes.pages[&id].inner.back_stack, [1]);
}

#[test]
fn navigation_numbers_ignore_the_nested_host_and_pop_all_restores_its_inner_level() {
    for animate in [false, true] {
        let mut s = Scene::new(animate);
        let id = s.push_inner();
        s.click(s.label("Push an outer page on top"));
        s.settle();
        s.label("Navigate Test 1");
        s.click(s.label("Push another Navigation page"));
        s.settle();
        s.label("Navigate Test 2");
        s.click(s.label("Push three pages at once"));
        s.settle();
        s.label("Navigate Test 5");
        s.click(s.label("Pop all Navigation pages"));
        s.settle();
        assert_eq!(s.routes.display.current_id(), Some(id));
        assert_eq!(s.routes.pages[&id].inner.back_stack, [1, 2]);
        s.click(s.label("Push an outer page on top"));
        s.settle();
        s.label("Navigate Test 1");
    }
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
fn a_key_during_a_multi_pop_reaches_the_inner_owner_before_it_is_drawn() {
    let mut s = Scene::new(true);
    let id = s.push_inner();
    s.click(s.label("Push an outer page on top"));
    s.settle();
    s.click(s.label("Push three pages at once"));
    s.settle();
    s.click(s.label("Pop all Navigation pages"));
    assert_eq!(s.routes.display.current_id(), Some(id));
    assert!(s.routes.display.layers().all(|layer| layer.id != id));
    s.key(Key::BrowserBack);
    assert!(s.routes.display.layers().all(|layer| layer.id != id));
    assert_eq!(s.routes.pages[&id].inner.back_stack, [1]);
    assert_eq!(s.routes.nav.back_stack, ["Home", NESTED]);
    s.settle();
    s.label("Level 1");
    s.escape();
    assert!(s.routes.home_active());
}

#[test]
fn changing_window_and_rail_mid_slide_keeps_the_same_inner_stack() {
    let mut s = Scene::new(true);
    let id = s.push_inner();
    s.click(s.label("Push inner level"));
    s.frame(0.016, vec![]);
    s.size = vec2(1280., 680.);
    s.routes.start_inset = 262.;
    s.frame(0.08, vec![]);
    assert_eq!(s.routes.pages[&id].inner.back_stack, [1, 2, 3]);
    s.settle();
    assert!(s.label("Level 1 / 2 / 3").x > s.routes.start_inset);
    s.escape();
    s.size = vec2(420., 840.);
    s.routes.start_inset = 0.;
    s.settle();
    assert_eq!(s.routes.display.current_id(), Some(id));
    assert!(s.label("Level 1 / 2").x < 262.);
    s.click(s.label("Pop inner level"));
    s.settle();
    assert_eq!(s.routes.pages[&id].inner.back_stack, [1]);
}

#[test]
fn stacked_navigation_allocates_only_its_own_demo_state() {
    let mut s = Scene::new(false);
    let nested = s.push_inner();
    for depth in 1..=4 {
        s.click(s.label(if depth == 1 {
            "Push an outer page on top"
        } else {
            "Push another Navigation page"
        }));
        s.settle();
        s.label(&format!("Navigate Test {depth}"));
        let page = &s.routes.pages[&s.routes.display.current_id().unwrap()];
        assert!(page.examples.is_none() && page.glass.is_none());
        assert!(page.effects.is_none() && page.load_more.is_none());
        assert!(page.nested.is_none() && page.inner.back_stack.is_empty());
    }
    assert_eq!(s.routes.pages.len(), 5);
    s.click(s.label("Pop all Navigation pages"));
    // With animation disabled the mid-paint reconciliation releases the
    // retired pages immediately, even if the host never gets another frame.
    assert_eq!(s.routes.pages.len(), 1);
    s.settle();
    assert_eq!(s.routes.pages.len(), 1);
    assert_eq!(s.routes.pages[&nested].inner.back_stack, [1, 2]);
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
