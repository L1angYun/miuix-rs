// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::Home;
use crate::routes::Routes;
use egui::{
    CentralPanel, Context, Event, Frame, FullOutput, PointerButton, Pos2, RawInput, Rect, Shape,
    TouchDeviceId, TouchId, TouchPhase, vec2,
};

#[derive(Default)]
struct Scene {
    ctx: Context,
    home: Home,
    section: Option<String>,
    routes: Routes,
    time: f64,
    output: FullOutput,
}

impl Scene {
    fn section(name: &str) -> Self {
        let mut scene = Self {
            section: (!name.is_empty()).then(|| name.into()),
            ..Self::default()
        };
        miuix::Palette::LIGHT.apply(&scene.ctx);
        scene.ctx.style_mut(|style| style.animation_time = 0.);
        scene.settle();
        scene
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.time += 0.05;
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 840.))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        self.output = self.ctx.run(raw, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let notice = self
                    .home
                    .catalog(ui, &mut self.routes, self.section.as_deref());
                assert_eq!(notice, None, "unexpected snackbar");
            });
        });
    }

    fn settle(&mut self) {
        for _ in 0..4 {
            self.frame(vec![]);
        }
    }

    fn labels(&self, text: &str) -> Vec<Pos2> {
        self.output
            .shapes
            .iter()
            .filter_map(|shape| {
                let Shape::Text(label) = &shape.shape else {
                    return None;
                };
                let center = label.visual_bounding_rect().center();
                (label.galley.text() == text && shape.clip_rect.contains(center)).then_some(center)
            })
            .collect()
    }

    fn label(&self, text: &str) -> Pos2 {
        let labels = self.labels(text);
        assert_eq!(labels.len(), 1, "expected one visible {text:?}");
        labels[0]
    }

    fn pointer(&mut self, pos: Pos2, pressed: bool) {
        self.frame(vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            },
        ]);
    }

    fn click(&mut self, pos: Pos2) {
        self.pointer(pos, true);
        self.pointer(pos, false);
        self.settle();
    }

    fn touch(&mut self, pos: Pos2, duration: f64) {
        // Mirror the shell's primary touch and synthesized pointer pair.
        for pressed in [true, false] {
            let mut events = vec![Event::Touch {
                device_id: TouchDeviceId(1),
                id: TouchId(1),
                phase: if pressed {
                    TouchPhase::Start
                } else {
                    TouchPhase::End
                },
                pos,
                force: None,
            }];
            if pressed {
                events.push(Event::PointerMoved(pos));
            }
            events.push(Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            });
            if !pressed {
                events.push(Event::PointerGone);
            }
            self.frame(events);
            if pressed {
                self.time += duration;
                self.frame(vec![]);
            }
        }
        self.settle();
    }
}

#[test]
fn leaving_the_pager_cache_drops_search_without_resetting_other_components() {
    for (position, retained) in [(1., true), (1.5, true), (2., false), (4., false)] {
        let mut scene = Scene::section("Basic Component");
        scene.home.clicks[0] = 2;
        scene.click(scene.label("Search"));
        scene.frame(vec![Event::Text("volume".into())]);
        scene.home.retain_search(position);
        // While Home is off-screen the pager draws other pages, so the
        // editor is not registered on the previous pass when Home returns.
        let _ = scene.ctx.run(Default::default(), |_| {});
        scene.home.retain_search(0.);
        scene.settle();
        assert_eq!(scene.home.search.expanded, retained);
        assert_eq!(
            scene.home.search.query,
            if retained { "volume" } else { "" }
        );
        assert_eq!(scene.labels("Suggestion 0").len(), usize::from(retained));
        assert_eq!(scene.home.clicks[0], 2);
        if !retained {
            scene.label("Search");
            scene.frame(vec![Event::Text("orphan".into())]);
            assert!(scene.home.search.query.is_empty());
        }
    }
}

#[test]
fn button_clicks_only_update_their_own_labels() {
    let mut scene = Scene::section("Button");
    scene.click(scene.label("Cancel"));
    scene.click(scene.label("Click: 1"));
    scene.click(scene.label("Submit"));
    assert!(scene.label("Click: 2").x < scene.label("Click: 1").x);
    let disabled = scene.labels("Disabled");
    assert_eq!(disabled.len(), 2);
    for pos in disabled {
        scene.click(pos);
    }
    assert_eq!(scene.home.clicks, [2, 1]);
}

#[test]
fn card_long_press_uses_the_glass_backdrop_and_both_actions_release_it() {
    let mut scene = Scene::section("Card");
    let hint = "Long press to show dialog";
    scene.click(scene.label(hint));
    assert!(!scene.home.long_dialog);
    for action in ["Cancel", "Confirm"] {
        let pos = scene.label(hint);
        scene.pointer(pos, true);
        scene.time += 0.6;
        scene.frame(vec![]);
        assert!(scene.home.long_dialog);
        scene.pointer(pos, false);
        scene.settle();
        let title = scene.label("Long Press Action");
        let summary = scene.label("Triggered by long pressing the card.");
        let target = scene.label(action);
        assert!(title.y < summary.y && summary.y < target.y);
        let meshes = scene
            .ctx
            .tessellate(scene.output.shapes.clone(), scene.output.pixels_per_point);
        assert!(meshes.iter().any(|item| matches!(
            &item.primitive,
            egui::epaint::Primitive::Mesh(mesh) if mesh.texture_id == crate::gpu::OVERLAY_GLASS
        )));
        scene.click(target);
        assert!(!scene.home.long_dialog);
        assert!(scene.labels("Long Press Action").is_empty());
    }
}

#[test]
fn card_indications_and_cancelled_presses_do_not_open_a_dialog() {
    let mut scene = Scene::section("Card");
    scene.click(scene.label("ShowIndication: true"));
    scene.click(scene.label("PressFeedback\nType: Sink"));
    scene.click(scene.label("PressFeedback\nType: Tilt"));
    let pos = scene.label("Long press to show dialog");
    scene.pointer(pos, true);
    scene.frame(vec![Event::PointerMoved(pos + vec2(0., 120.))]);
    scene.time += 0.6;
    scene.frame(vec![Event::PointerMoved(pos)]);
    scene.pointer(pos, false);
    scene.settle();
    assert!(!scene.home.long_dialog);
}

fn tooltip_anchors(scene: &Scene) -> [Pos2; 2] {
    // The two evenly distributed icons sit immediately under the section
    // caption. The other copy of "Tooltip" is in the search field.
    let caption = scene
        .labels("Tooltip")
        .into_iter()
        .max_by(|a, b| a.y.total_cmp(&b.y))
        .unwrap();
    let screen = scene.ctx.screen_rect();
    [1., 2.].map(|n| egui::pos2(screen.left() + screen.width() * n / 3., caption.y + 49.))
}

#[test]
fn rich_tooltip_stays_interactive_and_dismisses_by_action_or_outside_click() {
    let mut scene = Scene::section("Tooltip");
    let [edit, info] = tooltip_anchors(&scene);
    for outside in [false, true] {
        scene.frame(vec![Event::PointerMoved(info)]);
        scene.settle();
        let title = scene.label("Rich tooltip");
        let body = scene.label(
            "Rich tooltips show a title, supporting text, and an optional action. \
            Move onto the tooltip to use the action, or tap outside to dismiss.",
        );
        let action = scene.label("Got it");
        assert!(info.y < title.y && title.y < body.y && body.y < action.y);
        assert!(title.x < body.x && body.x < action.x);
        assert!(action.y - title.y < 200., "popup stretched to {action:?}");
        scene.frame(vec![Event::PointerMoved(title)]);
        scene.settle();
        scene.label("Got it");
        scene.click(if outside {
            egui::pos2(10., 620.)
        } else {
            action
        });
        assert!(scene.labels("Rich tooltip").is_empty());
    }
    scene.click(edit);
    scene.label("Edit");
    scene.frame(vec![Event::PointerMoved(info)]);
    scene.settle();
    scene.label("Rich tooltip");
    assert!(scene.labels("Edit").is_empty());
}

#[test]
fn escape_closes_rich_tooltip_until_the_next_pointer_entry() {
    let mut scene = Scene::section("Tooltip");
    let [edit, info] = tooltip_anchors(&scene);
    scene.frame(vec![Event::PointerMoved(info)]);
    scene.settle();
    scene.label("Got it");
    scene.frame(
        [true, false]
            .map(|pressed| Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Default::default(),
            })
            .to_vec(),
    );
    scene.settle();
    assert!(scene.labels("Got it").is_empty());
    scene.frame(vec![Event::PointerMoved(edit)]);
    scene.frame(vec![Event::PointerMoved(info)]);
    scene.settle();
    scene.label("Got it");
    scene.frame(vec![Event::PointerMoved(edit)]);
    scene.settle();
    assert!(scene.labels("Got it").is_empty());
    scene.label("Edit");
}

#[test]
fn touch_tap_and_hold_are_distinct_for_rich_tooltip_and_card() {
    let mut scene = Scene::section("Tooltip");
    let [_, info] = tooltip_anchors(&scene);
    scene.touch(info, 0.);
    assert!(scene.labels("Got it").is_empty());
    scene.touch(info, 0.9);
    scene.touch(scene.label("Got it"), 0.);
    assert!(scene.labels("Got it").is_empty());

    scene.section = Some("Card".into());
    scene.settle();
    let pos = scene.label("Long press to show dialog");
    scene.touch(pos, 0.);
    assert!(!scene.home.long_dialog);
    scene.touch(pos, 0.9);
    assert!(scene.home.long_dialog);
    scene.touch(scene.label("Cancel"), 0.);
    assert!(!scene.home.long_dialog);
}

#[test]
fn search_shows_four_suggestions_and_leaves_the_component_list_in_place() {
    let mut scene = Scene::section("");
    let activate = scene.label("Search");
    scene.click(activate);
    assert!(scene.home.search.expanded);
    scene.frame(vec![Event::Text("nonsense".into())]);
    assert_eq!(scene.home.search.query, "nonsense");
    for n in 0..4 {
        scene.label(&format!("Suggestion {n}"));
    }
    scene.label("Basic Component");
    let cancel = scene
        .labels("Cancel")
        .into_iter()
        .find(|pos| pos.y < 100.)
        .expect("SearchBar outside action");
    scene.click(cancel);
    assert!(!scene.home.search.expanded);
    assert!(scene.home.search.query.is_empty());
    assert!(scene.labels("Suggestion 0").is_empty());
    scene.click(activate);
    let hit = scene.label("Suggestion 2");
    scene.pointer(hit, true);
    scene.pointer(hit, false);
    assert_eq!(scene.home.search.query, "Suggestion 2");
    assert!(!scene.home.search.expanded);
}

#[test]
fn search_suggestions_are_clickable_to_both_page_edges() {
    for (index, edge) in [(0, 1.), (3, -1.)] {
        let mut scene = Scene::section("Basic Component");
        scene.click(scene.label("Search"));
        let item = format!("Suggestion {index}");
        let mut target = scene.label(&item);
        let screen = scene.ctx.screen_rect();
        target.x = if edge > 0. {
            screen.left()
        } else {
            screen.right()
        } + edge;
        scene.pointer(target, true);
        scene.pointer(target, false);
        assert!(!scene.home.search.expanded);
        assert_eq!(scene.home.search.query, item);
    }
}

fn search_key(key: egui::Key) -> Vec<Event> {
    [true, false]
        .map(|pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Default::default(),
        })
        .to_vec()
}

#[test]
fn keyboard_selection_uses_the_full_suggestion_and_keeps_the_selected_value() {
    let mut scene = Scene::section("Basic Component");
    scene.click(scene.label("Search"));
    scene.frame(search_key(egui::Key::Tab)); // Cancel
    for index in 0..=2 {
        scene.frame(search_key(egui::Key::Tab));
        let focus = scene.ctx.memory(|m| m.focused()).unwrap();
        let target = scene.ctx.read_response(focus).unwrap().interact_rect;
        assert!(target.contains(scene.label(&format!("Suggestion {index}"))));
        assert_eq!(target.x_range(), scene.ctx.screen_rect().x_range());
    }
    scene.frame(search_key(egui::Key::Enter));
    scene.settle();
    assert!(!scene.home.search.expanded);
    assert_eq!(scene.home.search.query, "Suggestion 2");
    assert!(scene.labels("Suggestion 0").is_empty());
    scene.label("Basic Component");
}

#[test]
fn home_system_back_after_focus_leaves_the_search_defers_to_an_open_menu() {
    let ctx = Context::default();
    let mut home = Home::default();
    home.search.expanded = true;
    let menu = egui::Id::new("home.menu");
    let mut draw = |events, covered| {
        let _ = ctx.run(
            RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                if covered {
                    egui::Popup::open_id(ctx, menu);
                } else {
                    egui::Popup::close_id(ctx, menu);
                }
                CentralPanel::default().show(ctx, |ui| {
                    home.search.show(ui);
                    ui.button("Next component").request_focus();
                });
            },
        );
        (
            home.search.expanded,
            ctx.input(|i| i.key_pressed(egui::Key::BrowserBack)),
        )
    };
    draw(vec![], false);
    assert_eq!(draw(search_key(egui::Key::BrowserBack), true), (true, true));
    assert_eq!(
        draw(search_key(egui::Key::BrowserBack), false),
        (false, false)
    );
}

#[test]
fn search_can_submit_or_go_back_without_activating_a_component() {
    for key in [egui::Key::Enter, egui::Key::Escape, egui::Key::BrowserBack] {
        let mut scene = Scene::section("");
        scene.click(scene.label("Search"));
        scene.frame(vec![Event::Text("volume".into())]);
        for pressed in [true, false] {
            scene.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Default::default(),
            }]);
        }
        scene.settle();
        assert!(!scene.home.search.expanded, "{key:?}");
        assert!(scene.labels("Suggestion 0").is_empty());
        assert_eq!(scene.home.clicks, [0, 0]);
    }
}

mod components;
