// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use TouchPhase::{Cancel, End, Move, Start};
use egui::{
    Align, CentralPanel, Context, Event, Frame, PointerButton, Pos2, RawInput, TouchDeviceId,
    TouchId,
};

const PRIMARY: Contact = (TouchDeviceId(1), TouchId(7));

#[test]
fn a_second_finger_in_the_transparent_corner_does_not_block_the_next_drag() {
    let mut scene = Scene::default();
    scene.frame(vec![]);
    scene.frame(vec![touch(PRIMARY, Start, 40.)]);
    let corner = Event::Touch {
        device_id: PRIMARY.0,
        id: TouchId(8),
        phase: Start,
        pos: pos2(255., 1.),
        force: None,
    };
    scene.frame(vec![corner]);
    scene.frame(vec![touch(PRIMARY, End, 120.)]);
    assert_eq!(scene.activations, [1]);
    scene.frame(vec![touch(PRIMARY, Start, 40.)]);
    scene.frame(vec![touch(PRIMARY, Move, 200.)]);
    scene.frame(vec![touch(PRIMARY, End, 200.)]);
    assert_eq!(scene.activations, [1, 2]);
}

#[test]
fn native_touch_without_pointer_echo_owns_one_ordered_gesture() {
    let mut s = Scene::default();
    s.frame(vec![]);
    s.frame(vec![touch(PRIMARY, Start, 40.)]);
    s.frame(vec![]);
    s.frame(vec![touch(PRIMARY, Move, 200.)]);
    s.frame(vec![touch(PRIMARY, End, 200.)]);
    assert_eq!(s.activations, [2]);
    s.frame(vec![
        touch(PRIMARY, Start, 120.),
        touch(PRIMARY, Cancel, 120.),
    ]);
    assert_eq!(s.activations, [2]);
    s.frame(vec![touch(PRIMARY, Start, 120.), touch(PRIMARY, End, 120.)]);
    assert_eq!(s.activations, [2, 1]);
    assert_eq!(s.selected, 1);
}

fn touch((device_id, id): Contact, phase: TouchPhase, x: f32) -> Event {
    Event::Touch {
        device_id,
        id,
        phase,
        pos: pos2(x, 24.),
        force: None,
    }
}

// Mirrors desktop/src/events.rs, including the synthetic off-screen button
// release used to clear egui's button state when the primary touch is lost.
fn primary(phase: TouchPhase, x: f32) -> Vec<Event> {
    let mut events = vec![touch(PRIMARY, phase, x)];
    let pos = if phase == Cancel {
        pos2(-100., -100.)
    } else {
        pos2(x, 24.)
    };
    if phase != End {
        events.push(Event::PointerMoved(pos));
    }
    if phase != Move {
        events.push(Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: phase == Start,
            modifiers: egui::Modifiers::NONE,
        });
    }
    if matches!(phase, End | Cancel) {
        events.push(Event::PointerGone);
    }
    events
}

#[derive(Default)]
struct Scene {
    ctx: Context,
    controlled: bool,
    translation: f32,
    selected: usize,
    activations: Vec<usize>,
    id: Option<egui::Id>,
    clicked: bool,
    changed: bool,
    blurred: bool,
    rtl: bool,
    count: Option<usize>,
    width: Option<f32>,
    density: Option<f32>,
    delay: f64,
    events: Vec<egui::output::OutputEvent>,
}

impl Scene {
    fn focus(&self, index: usize) {
        self.ctx
            .memory_mut(|m| m.request_focus(self.id.unwrap().with(index)));
    }

    fn focused(&self, index: usize) -> bool {
        self.ctx
            .memory(|m| m.has_focus(self.id.unwrap().with(index)))
    }

    fn frame(&mut self, events: Vec<Event>) -> Motion {
        self.render(events, false)
    }

    fn render(&mut self, events: Vec<Event>, repeat: bool) -> Motion {
        let mut state = None;
        let time = self.ctx.input(|i| i.time) + 1. / 60. + std::mem::take(&mut self.delay);
        let mut input = RawInput {
            events,
            time: Some(time),
            focused: !self.blurred,
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                vec2(self.width.unwrap_or(256.), 180.),
            )),
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&input.viewport_id)
            .unwrap()
            .native_pixels_per_point = self.density;
        let mut passes = 0;
        let output = self.ctx.run(input, |ctx| {
            passes += 1;
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                ctx.set_transform_layer(
                    ui.layer_id(),
                    egui::emath::TSTransform::from_translation(vec2(self.translation, 0.)),
                );
                let count = self.count.unwrap_or(3);
                let labels = ["A", "B", "C"];
                let bar = GlassNavigationBar::new(&mut self.selected, &labels[..count])
                    .horizontal_margin(0.)
                    .controlled(self.controlled)
                    .on_select(|index| self.activations.push(index));
                let response = if self.rtl {
                    ui.with_layout(egui::Layout::right_to_left(Align::Min), |ui| ui.add(bar))
                        .inner
                } else {
                    ui.add(bar)
                };
                let id = response.id.with(("glass", count, false, self.rtl));
                self.id = Some(id);
                self.changed = response.changed();
                self.clicked = response.clicked();
                state = session::Session::motion(ctx, response.id.with("glass_motion"));
            });
            if repeat && ctx.current_pass_index() == 0 {
                ctx.request_discard("Repeat navigation layout");
            }
        });
        self.events = output.platform_output.events;
        if repeat {
            assert_eq!(passes, 2);
        }
        state.unwrap()
    }

    fn absent_frame(&mut self, empty: bool) {
        let _ = self.ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                if empty {
                    ui.add(GlassNavigationBar::new(&mut self.selected, &[]).horizontal_margin(0.));
                }
            });
        });
    }
}

#[test]
fn controlled_selection_waits_for_parent_and_emits_rejected_request_once() {
    let mut scene = Scene {
        controlled: true,
        ..Default::default()
    };
    scene.frame(vec![]);
    scene.frame(mouse(Start, 120.));
    let rejected = scene.render(mouse(End, 120.), true);
    assert_eq!(scene.activations, [1]);
    assert!(!scene.changed);
    assert_eq!(scene.selected, 0);
    assert_eq!(rejected.target, at_slot(0, 80.));
    scene.selected = 1;
    let accepted = scene.frame(vec![]);
    assert_eq!(accepted.target, at_slot(1, 80.));
    assert_eq!(scene.activations, [1]);
}

#[test]
fn changing_the_measured_slot_keeps_this_frames_spring_sample() {
    for rtl in [false, true] {
        let mut steady = Scene {
            rtl,
            ..Default::default()
        };
        let mut wider = Scene {
            rtl,
            ..Default::default()
        };
        for scene in [&mut steady, &mut wider] {
            scene.frame(vec![]);
            scene.frame(mouse(Start, 128.));
            scene.frame(mouse(End, 128.));
            scene.frame(vec![]);
            assert_eq!(scene.selected, 1);
        }
        wider.width = Some(316.);
        let before = steady.frame(vec![]);
        let measured = wider.render(vec![], true);
        assert_eq!(before.target, at_slot(1, 80.));
        assert_eq!(measured.target, at_slot(1, 100.));
        for (a, b) in before.edges.iter().zip(measured.edges) {
            close(a.value, b.value);
            close(a.velocity, b.velocity);
        }

        let reference = steady.frame(vec![]);
        let next = wider.frame(vec![]);
        assert!(next.edges[0].value > reference.edges[0].value);
        assert!(next.edges[1].value > reference.edges[1].value);
        assert_eq!(wider.activations, [1]);
    }
}

#[test]
fn moving_parent_changes_preview_without_consuming_pointer_motion() {
    for sign in [-1., 1.] {
        let mut scene = Scene {
            selected: 1,
            ..Default::default()
        };
        scene.frame(vec![]);
        scene.frame(mouse(Start, 128.));
        scene.translation = sign * 24.;
        let drag = scene.frame(vec![Event::PointerMoved(pos2(
            128. + scene.translation,
            24.,
        ))]);
        assert!(drag.gesture.unwrap().following);
        assert_eq!(
            drag.target,
            if sign > 0. { [23., 173.] } else { [83., 233.] }
        );
        scene.translation = sign * 60.;
        scene.frame(mouse(End, 128. + scene.translation));
        assert_eq!(scene.activations, [if sign > 0. { 2 } else { 0 }]);
    }
}

fn mouse(phase: TouchPhase, x: f32) -> Vec<Event> {
    let pos = pos2(x, 24.);
    if phase == Move {
        return vec![Event::PointerMoved(pos)];
    }
    vec![
        Event::PointerMoved(pos),
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: phase == Start,
            modifiers: Default::default(),
        },
    ]
}

fn key(key: Key, pressed: bool) -> Event {
    Event::Key {
        key,
        pressed,
        physical_key: None,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }
}

#[test]
fn activating_keys_commit_only_on_matched_release_and_report_one_accessible_click() {
    use egui::output::OutputEvent;
    for activation in [Key::Space, Key::Enter] {
        let mut s = Scene::default();
        s.frame(vec![]);
        s.focus(1);
        s.frame(vec![]);
        s.frame(vec![key(activation, false)]);
        assert!(s.activations.is_empty(), "orphan key up");
        for _ in 0..3 {
            s.frame(vec![key(activation, true)]);
            assert!(s.activations.is_empty());
            assert!(!s.clicked);
            assert!(s.events.is_empty());
        }
        s.frame(vec![key(activation, false)]);
        assert_eq!(s.activations, [1]);
        assert!(s.clicked && s.changed);
        assert!(matches!(&s.events[..], [OutputEvent::Clicked(info)]
            if info.label.as_deref() == Some("B") && info.selected == Some(true)));
        s.render(vec![key(activation, true), key(activation, false)], true);
        assert_eq!(s.activations, [1, 1]);
    }
}

#[test]
fn reordered_destinations_keep_focus_held_keys_and_tint_but_replaced_labels_do_not() {
    use std::cell::Cell;
    for duplicate_labels in [false, true] {
        let ctx = Context::default();
        let draw = |labels: [&str; 3], mut selected: usize, events: Vec<Event>| {
            let mut id = None;
            let mut activated = Vec::new();
            let tint = Cell::new(None);
            let _ = ctx.run(
                RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(256., 180.))),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        ui.style_mut().animation_time = 0.15;
                        let titles = if duplicate_labels {
                            ["Page"; 3]
                        } else {
                            labels
                        };
                        let mut bar = GlassNavigationBar::new(&mut selected, &titles)
                            .selected_color(Color32::BLUE)
                            .unselected_color(Color32::GRAY)
                            .controlled(true)
                            .on_select(|i| activated.push(i))
                            .icon_painter(|_, _, _, color, active| {
                                if active {
                                    tint.set(Some(color));
                                }
                            });
                        if duplicate_labels {
                            for (i, label) in labels.iter().enumerate() {
                                bar = bar.content_description(i, label);
                            }
                        }
                        let response = ui.add(bar);
                        id = Some(response.id.with(("glass", 3usize, false, false)));
                    });
                },
            );
            (id.unwrap(), tint.get(), activated)
        };
        let before = ["Home", "Icon", "Color"];
        let after = ["Home", "Color", "Icon"];
        let (id, _, _) = draw(before, 1, vec![]);
        // Move Icon left on the very frame Tab is pressed. Home now
        // occupies Icon's old slot and must not be skipped by focus wrap.
        let left = ["Icon", "Home", "Color"];
        ctx.memory_mut(|m| m.request_focus(id.with(1usize)));
        draw(left, 0, vec![key(Key::Tab, true), key(Key::Tab, false)]);
        let events = vec![key(Key::Enter, true), key(Key::Enter, false)];
        assert_eq!(draw(left, 0, events).2, [1]);
        draw(before, 1, vec![]);
        ctx.memory_mut(|m| m.request_focus(id.with(1usize)));
        draw(before, 1, vec![key(Key::Enter, true)]);
        let (_, tint, _) = draw(after, 2, vec![]);
        assert_eq!(tint, Some(Color32::BLUE));
        assert!(ctx.memory(|m| m.has_focus(id.with(1usize))));
        assert_eq!(draw(after, 2, vec![key(Key::Enter, false)]).2, [2]);

        // A translated title or description changes Compose's value key.
        // Do not pass a pending release on to an unrelated replacement.
        draw(after, 2, vec![key(Key::Space, true)]);
        let translated = ["Accueil", "Couleur", "Icône"];
        assert!(
            draw(translated, 2, vec![key(Key::Space, false)])
                .2
                .is_empty()
        );
        assert!(!ctx.memory(|m| m.has_focus(id.with(1usize))));

        // The capsule still owns its drag across a label change.
        draw(translated, 2, mouse(Start, 48.));
        draw(before, 1, mouse(Move, 208.));
        assert_eq!(draw(before, 1, mouse(End, 208.)).2, [2]);
    }
}

#[test]
fn keyboard_navigation_moves_focus_without_transferring_a_held_key() {
    let mut s = Scene::default();
    s.frame(vec![]);
    s.focus(0);
    s.frame(vec![]);
    s.frame(vec![key(Key::Enter, true)]);
    s.frame(vec![
        key(Key::ArrowRight, true),
        key(Key::ArrowRight, false),
    ]);
    assert!(s.focused(1));
    assert!(
        matches!(&s.events[..], [egui::output::OutputEvent::FocusGained(info)]
        if info.label.as_deref() == Some("B") && info.selected == Some(false)),
        "{:?}",
        s.events
    );
    s.frame(vec![key(Key::Enter, true)]);
    s.frame(vec![key(Key::Enter, false)]);
    assert!(s.activations.is_empty());
    assert!(!s.clicked);
    for (direction, target) in [
        (Key::End, 2),
        (Key::Home, 0),
        (Key::ArrowRight, 1),
        (Key::ArrowLeft, 0),
    ] {
        s.frame(vec![key(direction, true), key(direction, false)]);
        assert!(s.focused(target), "{direction:?}");
        assert!(s.activations.is_empty());
    }
}

#[test]
fn spatial_arrow_traversal_in_rtl_does_not_skip_an_item_after_home_or_end() {
    let mut s = Scene {
        rtl: true,
        ..Default::default()
    };
    s.frame(vec![]);
    s.focus(0);
    for (direction, target) in [
        (Key::ArrowLeft, 1),
        (Key::ArrowRight, 0),
        (Key::End, 2),
        (Key::ArrowRight, 1),
    ] {
        s.frame(vec![key(direction, true), key(direction, false)]);
        assert!(s.focused(target), "{direction:?}");
        assert!(s.activations.is_empty());
    }
}

#[test]
fn focus_loss_escape_and_disposal_cancel_keyboard_activation() {
    for reason in 0..3 {
        let mut s = Scene::default();
        s.frame(vec![]);
        s.focus(2);
        s.frame(vec![key(Key::Space, true)]);
        match reason {
            0 => {
                s.blurred = true;
                s.frame(vec![]);
                s.blurred = false;
            }
            1 => {
                s.frame(vec![key(Key::Escape, true)]);
            }
            _ => s.absent_frame(false),
        }
        s.focus(2);
        s.frame(vec![key(Key::Space, false)]);
        assert!(s.activations.is_empty());
        assert!(!s.clicked);
    }
}

#[test]
fn holding_a_touch_past_eguis_context_menu_delay_keeps_the_primary_contact() {
    let mut s = Scene::default();
    s.frame(vec![]);
    s.frame(primary(Start, 120.));
    s.delay = 1.5;
    assert!(s.frame(vec![]).gesture.is_some());
    assert!(s.activations.is_empty());
    let other = (PRIMARY.0, TouchId(88));
    s.frame(vec![touch(other, Start, 20.), touch(other, Cancel, 20.)]);
    assert_eq!(s.frame(primary(Move, 205.)).gesture.unwrap().pressed, 2);
    s.frame(primary(End, 205.));
    assert_eq!(s.activations, [2]);
}

#[test]
fn cancellation_must_suppress_the_synthetic_pointer_click_too() {
    let mut s = Scene::default();
    s.frame(vec![]);
    s.frame(primary(Start, 120.));
    // Some hosts echo the last known coordinates on cancel.
    let mut cancel = primary(End, 120.);
    cancel[0] = touch(PRIMARY, Cancel, 120.);
    s.frame(cancel);
    assert!(s.activations.is_empty());
    assert!(!s.clicked);
    s.frame(mouse(Start, 205.));
    s.frame(vec![key(Key::Escape, true)]);
    s.frame(mouse(End, 205.));
    assert!(s.activations.is_empty());
    assert!(!s.clicked);
}

#[test]
fn controlled_row_becoming_empty_keeps_the_layout_cursor_and_cancels_input() {
    for input in [mouse, primary] {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let draw = |count: usize, external: usize, events| {
            let mut calls = Vec::new();
            let mut selected = external;
            let mut next = None;
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(320., 120.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        ui.spacing_mut().item_spacing.y = 7.;
                        let before = ui.next_widget_position();
                        let labels = ["A", "B"];
                        let bar = GlassNavigationBar::new(&mut selected, &labels[..count])
                            .horizontal_margin(0.)
                            .default_window_insets_padding(false)
                            .controlled(true)
                            .on_select(|i| calls.push(i));
                        let height = bar.height(ui);
                        let response = ui.add(bar);
                        assert!(!response.changed());
                        if count == 0 {
                            assert_eq!(height, 0.);
                            assert_eq!(response.rect.size(), Vec2::ZERO);
                            assert_eq!(ui.next_widget_position(), before);
                        } else {
                            let id = response.id.with("glass_motion");
                            let motion = session::Session::motion(ctx, id).unwrap();
                            if motion.gesture.is_none() {
                                let slot = (response.rect.width() - 2. * INSET) / count as f32;
                                assert_eq!(motion.target, at_slot(external.min(count - 1), slot));
                            }
                        }
                        next = Some(ui.next_auto_id());
                    });
                },
            );
            assert_eq!(selected, external);
            (next.unwrap(), calls)
        };
        let (following, _) = draw(2, 1, vec![]);
        draw(2, 1, input(Start, 230.));
        assert_eq!(draw(0, 1, vec![]), (following, vec![]));
        assert_eq!(draw(1, 1, input(End, 230.)), (following, vec![]));
        draw(1, 1, input(Start, 230.));
        assert_eq!(draw(1, 1, input(End, 230.)), (following, vec![0]));
        draw(2, 0, vec![]);
        draw(2, 1, input(Start, 230.));
        draw(1, 1, vec![]);
        assert_eq!(draw(1, 1, input(End, 230.)), (following, vec![]));
    }
}

#[test]
fn a_skipped_or_empty_bar_cancels_the_old_mouse_and_touch_press() {
    for input in [mouse, primary] {
        for empty in [false, true] {
            let mut scene = Scene {
                selected: 1,
                ..Default::default()
            };
            scene.frame(vec![]);
            assert!(scene.frame(input(Start, 120.)).gesture.is_some());
            scene.absent_frame(empty);
            let restored = scene.frame(input(End, 210.));
            assert_eq!(scene.selected, 1);
            assert!(scene.activations.is_empty());
            assert!(restored.gesture.is_none());
            assert_eq!(restored.target, at_slot(1, 80.));
            scene.frame(input(Start, 120.));
            scene.frame(input(End, 210.));
            assert_eq!(scene.activations, [2]);
        }
    }
}

#[test]
fn a_parent_taking_the_drag_cancels_selection_even_on_an_immediate_release() {
    for input in [mouse, primary] {
        for immediate in [false, true] {
            let mut scene = Scene::default();
            scene.frame(vec![]);
            scene.frame(input(Start, 120.));
            if immediate {
                scene.frame(input(Move, 210.));
            }
            let parent = egui::Id::new("parent scroll");
            scene.ctx.set_dragged_id(parent);
            if !immediate {
                // egui still retains the item's potential click at this point.
                assert!(scene.frame(vec![]).gesture.is_none());
            }
            let cancelled = scene.frame(input(End, 210.));
            assert_eq!(scene.ctx.drag_stopped_id(), Some(parent));
            assert_eq!(cancelled.target, at_slot(0, 80.));
            assert!(scene.activations.is_empty());
            assert!(!scene.clicked && !scene.changed);
            scene.frame(input(Start, 40.));
            scene.frame(input(End, 210.));
            assert_eq!(scene.activations, [2]);
        }
    }
}

#[test]
fn a_discarded_layout_pass_preserves_the_gesture_and_never_replays_release() {
    for input in [mouse, primary] {
        let mut scene = Scene::default();
        scene.frame(vec![]);
        assert!(scene.render(input(Start, 120.), true).gesture.is_some());
        assert!(scene.activations.is_empty());
        scene.render(input(End, 210.), true);
        assert!(scene.changed && scene.clicked);
        assert_eq!(scene.selected, 2);
        assert_eq!(scene.activations, [2]);
    }
}

#[test]
fn a_new_down_never_inherits_the_previous_drags_pending_trail_reset() {
    for input in [mouse, primary] {
        let mut s = Scene::default();
        s.frame(vec![]);
        s.frame(input(Start, 100.));
        assert_eq!(s.frame(input(Move, 112.)).target, [47., 185.]);
        let next = s.frame([input(End, 112.), input(Start, 210.)].concat());
        assert_eq!(next.target, at_slot(2, 80.));
        let held = s.frame(vec![]);
        assert_eq!(held.gesture.unwrap().pressed, 2);
        assert_eq!(held.target, at_slot(2, 80.));
        s.frame(input(End, 210.));
        assert_eq!(s.activations, [1, 2]);
    }
}

#[test]
fn changing_destinations_cancels_the_drag_but_keeps_the_indicator_in_motion() {
    for input in [mouse, primary] {
        let mut scene = Scene::default();
        scene.frame(vec![]);
        scene.frame(input(Start, 48.));
        scene.frame(input(Move, 208.));
        for _ in 0..30 {
            scene.frame(vec![]);
        }
        let held = scene.frame(vec![]);
        assert_eq!(held.gesture.unwrap().pressed, 2);
        assert_eq!(held.fill.value, 1.);
        scene.count = Some(2);
        let cancelled = scene.render(vec![], true);
        assert!(cancelled.gesture.is_none());
        assert_eq!(cancelled.target, at_slot(0, 120.));
        assert!(cancelled.edges[0].value > 120.);
        assert_eq!(cancelled.fill.value, held.fill.value);
        scene.frame(input(End, 208.));
        assert!(scene.activations.is_empty());
        assert!(!scene.clicked);
        for _ in 0..90 {
            scene.frame(vec![]);
        }
        let settled = scene.frame(vec![]);
        assert_eq!(settled.edges.map(|edge| edge.value), at_slot(0, 120.));
        assert_eq!(settled.fill.value, 0.);
        scene.count = Some(3);
        let growing = scene.frame(vec![]);
        assert_eq!(growing.edges.map(|edge| edge.value), at_slot(0, 120.));
        assert_eq!(growing.target, at_slot(0, 80.));
        scene.frame(input(Start, 208.));
        scene.frame(input(End, 208.));
        assert_eq!(scene.activations, [2]);
    }
}

#[test]
fn reversing_reading_direction_cancels_the_contact_without_resetting_the_springs() {
    let ctx = Context::default();
    let draw = |time, rtl, events| {
        let mut state = None;
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(256., 120.))),
                time: Some(time),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let mut host = ui.new_child(
                        egui::UiBuilder::new().ui_stack_info(crate::menus::direction_info(rtl)),
                    );
                    let mut index = 0;
                    let bar = host.add(
                        GlassNavigationBar::new(&mut index, &["A", "B", "C"])
                            .horizontal_margin(0.)
                            .on_select(|_| {
                                panic!("the old contact must not commit after mirroring")
                            }),
                    );
                    state = session::Session::motion(ctx, bar.id.with("glass_motion"));
                });
            },
        );
        state.unwrap()
    };
    draw(0., false, vec![]);
    draw(0.01, false, mouse(Start, 208.));
    let moving = draw(0.04, false, vec![]);
    assert_eq!(moving.gesture.unwrap().pressed, 2);
    let mirrored = draw(0.07, true, mouse(End, 208.));
    assert!(mirrored.gesture.is_none());
    assert_eq!(mirrored.target, at_slot(0, 80.));
    assert!(mirrored.edges[0].value > moving.edges[0].value);
    assert!(mirrored.fill.value > 0.);
}

#[test]
fn a_density_change_restarts_pointer_input_instead_of_reusing_old_pixel_slots() {
    for input in [mouse, primary] {
        let mut s = Scene::default();
        s.frame(vec![]);
        s.frame(input(Start, 120.));
        s.density = Some(1.25);
        let cancelled = s.frame(input(End, 210.));
        assert!(cancelled.gesture.is_none());
        assert!(s.activations.is_empty());
        assert!(!s.clicked);
        s.frame(input(Start, 120.));
        s.frame(input(End, 210.));
        assert_eq!(s.activations, [2]);
    }
}

#[test]
fn a_focus_round_trip_in_one_frame_cancels_pending_mouse_and_keyboard_releases() {
    let mut s = Scene {
        selected: 1,
        ..Default::default()
    };
    s.frame(vec![]);
    s.frame(mouse(Start, 120.));
    let outside = pos2(-100., -100.);
    s.frame(vec![
        Event::WindowFocused(false),
        Event::PointerMoved(outside),
        Event::PointerButton {
            pos: outside,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        },
        Event::PointerGone,
        Event::WindowFocused(true),
    ]);
    assert!(s.activations.is_empty());
    assert_eq!(s.selected, 1);
    s.focus(2);
    s.frame(vec![key(Key::Enter, true)]);
    s.frame(vec![
        Event::WindowFocused(false),
        Event::WindowFocused(true),
        key(Key::Enter, false),
    ]);
    assert!(s.activations.is_empty());
    s.frame(vec![key(Key::Enter, true), key(Key::Enter, false)]);
    assert_eq!(s.activations, [2]);
}

#[test]
fn additional_contact_cancellation_cannot_steal_the_primary_release() {
    for other in [(PRIMARY.0, TouchId(8)), (TouchDeviceId(2), PRIMARY.1)] {
        let mut scene = Scene::default();
        scene.frame(vec![]);
        scene.frame(primary(Start, 32.));
        let down = scene.frame(vec![touch(other, Start, 220.)]);
        assert_eq!(down.gesture.unwrap().contact, Some(PRIMARY));
        let moved = scene.frame(primary(Move, 110.));
        assert_eq!(moved.gesture.unwrap().pressed, 1);
        let retained = scene.frame(vec![touch(other, Cancel, 220.)]);
        assert_eq!(retained.gesture.unwrap().pressed, 1);
        assert!(scene.activations.is_empty());
        assert_eq!(scene.selected, 0);
        // The final displacement comes only from the release event.
        let released = scene.frame(primary(End, 200.));
        assert!(released.gesture.is_none());
        assert_eq!(scene.selected, 2);
        assert_eq!(scene.activations, [2]);
    }
}

#[test]
fn lifting_the_initiating_finger_commits_even_if_another_remains_down() {
    let mut scene = Scene::default();
    let other = (PRIMARY.0, TouchId(8));
    scene.frame(vec![]);
    scene.frame(primary(Start, 210.));
    scene.frame(vec![touch(other, Start, 45.)]);
    scene.frame(primary(End, 105.));
    assert_eq!(scene.activations, [1]);
    scene.frame(vec![touch(other, End, 210.)]);
    assert_eq!(scene.activations, [1]);
}

#[test]
fn another_gesture_waits_until_the_last_finger_leaves_the_bar() {
    for finish in [End, Cancel] {
        let mut scene = Scene::default();
        let other = (PRIMARY.0, TouchId(8));
        scene.frame(vec![]);
        scene.frame(primary(Start, 32.));
        scene.frame(vec![touch(other, Start, 210.)]);
        scene.frame(primary(End, 120.));
        assert_eq!(scene.activations, [1]);
        assert!(scene.frame(primary(Start, 32.)).gesture.is_none());
        scene.frame(vec![touch(other, finish, 210.)]);
        scene.frame(primary(End, 210.));
        assert_eq!(scene.activations, [1]);
        scene.frame(primary(Start, 32.));
        scene.frame(primary(End, 210.));
        assert_eq!(scene.activations, [1, 2]);
    }
}

#[test]
fn leaving_the_window_before_a_batched_synthetic_release_cancels_the_drag() {
    let mut scene = Scene::default();
    scene.frame(vec![]);
    scene.frame(mouse(Start, 120.));
    let outside = pos2(-100., -100.);
    let state = scene.frame(vec![
        Event::PointerGone,
        Event::PointerMoved(outside),
        Event::PointerButton {
            pos: outside,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Default::default(),
        },
        Event::PointerGone,
    ]);
    assert!(state.gesture.is_none());
    assert!(scene.activations.is_empty() && !scene.clicked);
    scene.frame(mouse(Start, 210.));
    scene.frame(mouse(End, 210.));
    assert_eq!(scene.activations, [2]);
}

#[test]
fn opposing_arrow_keys_between_redraws_do_not_move_focus_twice() {
    for rtl in [false, true] {
        let mut scene = Scene {
            rtl,
            ..Default::default()
        };
        scene.frame(vec![]);
        scene.focus(1);
        scene.frame(vec![
            key(Key::ArrowRight, true),
            key(Key::ArrowRight, false),
            key(Key::ArrowLeft, true),
            key(Key::ArrowLeft, false),
        ]);
        assert!(scene.focused(1));
        scene.frame(vec![key(Key::Enter, true), key(Key::Enter, false)]);
        assert_eq!(scene.activations, [1]);
    }
}

#[test]
fn cancelling_the_primary_restores_the_original_slot_and_ignores_synthetic_up() {
    let mut scene = Scene {
        selected: 1,
        ..Default::default()
    };
    scene.frame(vec![]);
    scene.frame(primary(Start, 120.));
    scene.frame(primary(Move, 215.));
    let cancelled = scene.frame(primary(Cancel, 215.));
    assert!(cancelled.gesture.is_none());
    assert_eq!(cancelled.target, at_slot(1, 80.));
    assert_eq!(scene.selected, 1);
    assert!(scene.activations.is_empty());
    let mut same_frame = primary(Start, 20.);
    same_frame.extend(primary(Cancel, 20.));
    scene.frame(same_frame);
    assert!(scene.activations.is_empty());
    scene.frame(primary(Start, 20.));
    scene.frame(primary(End, 20.));
    assert_eq!(scene.activations, [0]);
}

#[test]
fn touch_move_and_its_pointer_echo_drive_the_trail_only_once() {
    let mut scene = Scene::default();
    scene.frame(vec![]);
    scene.frame(primary(Start, 100.));
    let drag = scene.frame(primary(Move, 112.));
    assert_eq!(drag.target, [47., 185.]);
    assert_eq!(drag.specs, [FOLLOW; 2]);
    assert_eq!(drag.scale.value, 1.);
    let entering = scene.frame(vec![]);
    assert!(entering.scale.value < 1. && entering.scale.value > 0.9);
    for _ in 0..30 {
        scene.frame(vec![]);
    }
    let held = scene.frame(vec![]);
    assert_eq!(held.scale.value, 0.9);
    assert_eq!(held.fill.value, 1.);
    let release = scene.frame(primary(End, 113.));
    assert_eq!(release.scale.value, held.scale.value);
    assert_eq!(release.fill.value, held.fill.value);
    scene.frame(vec![]);
    let exiting = scene.frame(vec![]);
    assert!(exiting.scale.value > held.scale.value && exiting.scale.value < 1.);
    assert!(exiting.fill.value < held.fill.value && exiting.fill.value > 0.);
    assert_eq!(release.target, at_slot(1, 80.));
    assert_eq!(scene.activations, [1]);
}

fn close(a: f32, b: f32) {
    assert!((a - b).abs() < 0.001, "{a} != {b}");
}

#[test]
fn scaled_badges_keep_their_logical_icon_anchor_and_do_not_size_the_row() {
    use std::cell::RefCell;
    for rtl in [false, true] {
        for (scale, density) in [(1.5, 1.), (1.75, 1.75), (0.8, 1.25)] {
            let ctx = Context::default();
            let mut colors = crate::Colors::fixed(false);
            colors.error = Color32::from_rgb(212, 16, 77);
            colors.apply(&ctx);
            let render = |badged| {
                let icons = RefCell::new([Rect::NOTHING; 2]);
                let mut raw = RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(260., 200.))),
                    ..Default::default()
                };
                raw.viewports
                    .entry(raw.viewport_id)
                    .or_default()
                    .native_pixels_per_point = Some(density);
                let out = ctx.run(raw, |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        ui.add_space(36.);
                        let layout = if rtl {
                            egui::Layout::right_to_left(Align::Min)
                        } else {
                            egui::Layout::left_to_right(Align::Min)
                        };
                        ui.with_layout(layout, |ui| {
                            let mut active = 0;
                            let mut bar = GlassNavigationBar::new(&mut active, &["Home", "More"])
                                .font_scale(scale)
                                .icon_painter(|p, i, rect, tint, _| {
                                    icons.borrow_mut()[i] = rect;
                                    // Magnifying the drawing must not enlarge the anchor.
                                    p.circle_filled(rect.center(), rect.width() * 0.65, tint);
                                });
                            if badged {
                                bar = bar.badge(0, Badge::dot()).badge(1, Badge::new("99+"));
                            }
                            ui.add(bar);
                        });
                    });
                });
                let captions = out
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        Shape::Text(t) if matches!(t.galley.text(), "Home" | "More") => {
                            Some(t.visual_bounding_rect())
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                (icons.into_inner(), captions, out.shapes)
            };
            let (plain_icons, plain_captions, _) = render(false);
            let (icons, captions, shapes) = render(true);
            assert_eq!(icons, plain_icons);
            assert_eq!(captions, plain_captions);
            assert_eq!(captions.len(), 2);
            let font_size = shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Text(t) if t.galley.text() == "99+" => {
                        Some(t.galley.job.sections[0].format.font_id.size)
                    }
                    _ => None,
                })
                .unwrap();
            close(font_size, 11. * scale.min(1.2));
            let mut badges = shapes.iter().filter_map(|s| match &s.shape {
                Shape::Path(p) if p.fill == colors.error => Some(Rect::from_points(&p.points)),
                _ => None,
            });
            let dot = badges.next().unwrap();
            let count = badges.next().unwrap();
            let px = |d: f32| (d * density).round() / density;
            close(dot.width(), px(6.));
            close(dot.height(), px(6.));
            close(count.height(), px(16.).max(px(1.3 * font_size)));
            close(dot.top(), icons[0].top());
            close(count.bottom(), icons[1].top() + px(14.));
            if rtl {
                close(dot.left(), icons[0].left());
                close(count.right(), icons[1].left() + px(12.));
            } else {
                close(dot.right(), icons[0].right());
                close(count.left(), icons[1].right() - px(12.));
            }
        }
    }
}

// GlassNavigationBarBadgeTest measures the actual badge, before the
// capsule clips the corners. Keep the bar away from the viewport origin.
fn badge_frame(
    width: f32,
    density: f32,
    rtl: bool,
    badge_size: f32,
    draw: impl Fn(&mut Ui) -> Rect,
) -> (Rect, Vec<Rect>) {
    let ctx = crate::typography::test_metrics_context(true);
    let mut styles = crate::typography::TextStyles::default();
    styles.footnote2.font_size = badge_size;
    styles.apply(&ctx);
    let mut raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 120.))),
        ..Default::default()
    };
    raw.viewports
        .entry(raw.viewport_id)
        .or_default()
        .native_pixels_per_point = Some(density);
    let mut bar = Rect::NOTHING;
    let out = ctx.run(raw, |ctx| {
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            ui.add_space(20.);
            let layout = if rtl {
                egui::Layout::right_to_left(Align::Min)
            } else {
                egui::Layout::left_to_right(Align::Min)
            };
            bar = ui.with_layout(layout, &draw).inner;
        });
    });
    let badges = out
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            Shape::Path(path) if path.fill == Color32::RED => Some(Rect::from_points(&path.points)),
            _ => None,
        })
        .collect();
    (bar, badges)
}

#[test]
fn single_digit_badges_stay_at_least_circular_inside_the_bar_at_large_font_scale() {
    let (bar, badges) = badge_frame(360., 1., false, 11., |ui| {
        let mut selected = 2;
        GlassNavigationBar::new(&mut selected, &["Home", "Superuser", "Module", "Settings"])
            .default_window_insets_padding(false)
            .edge_stroke(None)
            .shadow_style(None)
            .icon_painter(|_, _, _, _, _| {})
            .font_scale(1.5)
            .badge(1, Badge::new("2").container_color(Color32::RED))
            .badge(2, Badge::new("1").container_color(Color32::RED))
            .render_with_bounds(ui, None)
            .1
    });
    assert_eq!(badges.len(), 2);
    for badge in badges {
        assert!(badge.width() >= badge.height() - 0.5);
        assert!(bar.contains_rect(badge));
    }
}

#[test]
fn oversized_badges_use_the_weighted_box_before_padding_and_hit_target_expansion() {
    // Override the badge role for the upstream 24 sp "999+" example.
    // The bar still substitutes its own caption size.
    for rtl in [false, true] {
        for (width, density, mixed) in [(220., 1., false), (164., 1.75, true)] {
            let (bar, badges) = badge_frame(width, density, rtl, 24., |ui| {
                let mut selected = 0;
                let labels = if mixed {
                    ["", "Two\nlines"]
                } else {
                    ["Home", "Settings"]
                };
                let badge = Badge::new("999+").container_color(Color32::RED);
                let mut nav = GlassNavigationBar::new(&mut selected, &labels)
                    .default_window_insets_padding(false)
                    .edge_stroke(None)
                    .shadow_style(None)
                    .icon_painter(|_, _, _, _, _| {});
                if mixed {
                    let tighter = ui.available_rect_before_wrap().shrink2(vec2(13., 0.));
                    nav = nav.badge(0, badge).badge(1, badge.bounds(tighter));
                } else {
                    nav = nav.badge(1, badge);
                }
                nav.render_with_bounds(ui, None).1
            });
            let end = |badge: Rect| {
                if rtl {
                    bar.right() - badge.left()
                } else {
                    badge.right() - bar.left()
                }
            };
            assert_eq!(badges.len(), if mixed { 2 } else { 1 });
            let last = *badges.last().unwrap();
            close(last.top(), bar.top());
            close(end(last), width - if mixed { 13. } else { 8. });
            if mixed {
                // The shorter icon-only item is centered beside a two-line
                // caption. The odd pixel belongs to the second weighted slot.
                let minimum = (54. * density).round() / density;
                assert!(bar.height() > minimum);
                close(
                    badges[0].top(),
                    bar.top() + centered(bar.height() - minimum, density),
                );
                close(end(badges[0]), (width * density * 0.5).floor() / density);
            }
        }
    }
}

#[test]
fn round_each_measured_edge_before_mirroring_and_scaling() {
    let density = 1.75;
    let bar = Rect::from_min_size(pos2(24., 10.), vec2(636. / density, HEIGHT));
    let selected = at_slot(1, (bar.width() - INSET * 2.) / 5.);
    let chip = |edges, rtl, scale| indicator_rect(bar, edges, selected, rtl, density, scale);
    let edges = [3., 90.1];
    let ltr = chip(edges, false, 1.);
    close((ltr.left() - bar.left()) * density, 5.);
    close((ltr.right() - bar.left()) * density, 158.);
    close(ltr.width() * density, 153.);
    close(ltr.height() * density, 85.);
    let rtl = chip(edges, true, 1.);
    close((bar.right() - rtl.left()) * density, 158.);
    close((bar.right() - rtl.right()) * density, 5.);
    let pressed = chip(edges, false, 0.9);
    close(pressed.center().x, ltr.center().x);
    close(pressed.width() * density, 153. * 0.9);
    assert_eq!(chip([99., 98.], false, 1.), chip(selected, false, 1.));
}

#[test]
fn rendering_a_spring_keeps_subpixel_motion_and_clamps_overshoot() {
    let density = 1.75;
    let bar = Rect::from_min_size(Pos2::ZERO, vec2(636. / density, HEIGHT));
    let slot = (bar.width() - 2. * INSET) / 5.;
    let mut state = Motion::new(at_slot(0, slot));
    state.aim(at_slot(4, slot), false, None);
    let mut overshot = false;
    for _ in 0..40 {
        for i in 0..2 {
            state.edges[i].step(state.target[i], state.specs[i], 1. / 60., 0.01 / density);
        }
        let edges = state.edges.map(|s| s.value);
        let rect = indicator_rect(bar, edges, state.target, false, density, 1.);
        close(rect.left() * density, (edges[0] * density).round());
        close(
            rect.right() * density,
            (edges[1] * density).round().min(631.),
        );
        overshot |= edges[1] > state.target[1];
    }
    assert!(overshot);
}

#[test]
fn multiple_releases_in_one_frame_keep_order_without_layout_replay() {
    for input in [mouse, primary] {
        let mut scene = Scene::default();
        scene.frame(vec![]);
        let events = [210., 120., 120., 32.]
            .into_iter()
            .flat_map(|x| [input(Start, x), input(End, x)].concat())
            .collect();
        scene.render(events, true);
        assert_eq!(scene.activations, [2, 1, 1, 0]);
        assert_eq!(scene.selected, 0);
        scene.frame(vec![]);
        assert!(!scene.clicked);
        assert_eq!(scene.activations.len(), 4);
    }
}

#[test]
fn enter_and_space_remain_independent_on_a_focused_tab() {
    let mut s = Scene::default();
    s.frame(vec![]);
    s.focus(1);
    s.frame(vec![key(Key::Enter, true), key(Key::Space, true)]);
    assert!(s.activations.is_empty());
    s.frame(vec![key(Key::Space, false), key(Key::Enter, false)]);
    assert_eq!(s.activations, [1, 1]);
    assert_eq!(s.selected, 1);
}

#[test]
fn resizing_below_the_capsule_insets_keeps_an_in_flight_release() {
    for input in [mouse, primary] {
        let mut s = Scene::default();
        s.frame(vec![]);
        s.frame(input(Start, 32.));
        s.width = Some(16.);
        let state = s.frame(input(End, 210.));
        assert_eq!(s.activations, [2]);
        assert!(state.gesture.is_none());
        s.width = None;
        s.frame(vec![]);
        assert_eq!(s.selected, 2);
    }
}

#[test]
fn an_empty_or_zero_width_action_row_clears_the_previous_result() {
    for count in [0, 3] {
        let ctx = Context::default();
        let mut fired = Some(1);
        let mut selected = 0;
        let _ = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                GlassNavigationBar::new(&mut selected, &["A", "B", "C"][..count])
                    .horizontal_margin(10000.)
                    .render(ui, Some(&mut fired));
            });
        });
        assert_eq!(fired, None);
    }
}

#[test]
fn primary_tint_follows_the_installed_scheme_and_an_explicit_override_wins() {
    use std::cell::Cell;
    for dark in [false, true] {
        for dynamic in [false, true] {
            for explicit in [None, Some(false), Some(true)] {
                let ctx = Context::default();
                let theme = if dynamic {
                    crate::Colors::platform_dynamic(dark)
                } else {
                    crate::Colors::fixed(dark)
                };
                let palette = theme.apply(&ctx);
                assert_eq!(crate::Colors::installed_in(&ctx), Some(theme));
                let ink = Cell::new([Color32::TRANSPARENT; 2]);
                let mut active = 1;
                let _ = ctx.run(Default::default(), |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let mut bar = GlassNavigationBar::new(&mut active, &["A", "B"])
                            .icon_painter(|_, i, _, tint, _| {
                                let mut colors = ink.get();
                                colors[i] = tint;
                                ink.set(colors);
                            });
                        if let Some(enable) = explicit {
                            bar = bar.dynamic_color(enable);
                        }
                        ui.add(bar);
                    });
                });
                let selected = if explicit.unwrap_or(dynamic) {
                    palette.primary
                } else {
                    palette.on_background
                };
                assert_eq!(ink.get(), [palette.on_background, selected]);
            }
        }
    }
}

#[test]
fn tonal_material_replaces_the_third_layer_on_a_uniform_backdrop() {
    let tint = Color32::from_rgb(180, 80, 20);
    // Black stays black through the first two light passes. The two dark
    // passes leave 0.4 * 86 in each channel, before source-over tinting.
    assert_eq!(
        material(Color32::BLACK, false, Some(tint)),
        Color32::from_rgb(108, 48, 12)
    );
    assert_eq!(
        material(Color32::BLACK, true, Some(tint)),
        Color32::from_rgb(122, 62, 26)
    );
}

#[test]
fn a_later_pointer_echo_cannot_reorder_a_secondary_contact() {
    let mut scene = Scene::default();
    scene.frame(vec![]);
    scene.frame(primary(Start, 32.));

    // desktop/events.rs only mirrors the primary. B reaches the bar,
    // A lifts, then C becomes the new primary at B's reported position.
    // All three events may arrive before the next redraw.
    let second = (PRIMARY.0, TouchId(8));
    let third = (PRIMARY.0, TouchId(9));
    let mut next = primary(Start, 120.);
    next[0] = touch(third, Start, 120.);
    let mut batch = vec![touch(second, Start, 120.)];
    batch.extend(primary(End, 210.));
    batch.extend(next);
    let result = scene.render(batch, true);
    assert_eq!(scene.activations, [2]);
    assert!(result.gesture.is_none());

    let mut up = primary(End, 120.);
    up[0] = touch(third, End, 120.);
    scene.frame(up);
    scene.frame(vec![touch(second, End, 120.)]);
    assert_eq!(scene.activations, [2]);
    scene.frame(primary(Start, 32.));
    scene.frame(primary(End, 120.));
    assert_eq!(scene.activations, [2, 1]);
}

#[test]
fn a_delayed_button_echo_keeps_the_native_press_before_its_release() {
    let mut scene = Scene::default();
    scene.frame(vec![]);
    let mut events = vec![touch(PRIMARY, Start, 32.), touch(PRIMARY, End, 210.)];
    events.extend(mouse(Start, 32.));
    events.extend(mouse(End, 210.));
    assert!(scene.frame(events).gesture.is_none());
    assert_eq!(scene.activations, [2]);
}

#[test]
fn repeated_touch_origins_pair_each_echo_with_a_new_contact() {
    for reverse in [false, true] {
        let mut s = Scene::default();
        s.frame(vec![]);
        let mut events = vec![];
        for (id, end) in [(7, 32.), (9, 210.)] {
            let mut down = primary(Start, 32.);
            let mut up = primary(End, end);
            down[0] = touch((PRIMARY.0, TouchId(id)), Start, 32.);
            up[0] = touch((PRIMARY.0, TouchId(id)), End, end);
            if reverse {
                down.swap(0, 2);
                up.swap(0, 1);
            }
            events.extend(down);
            events.extend(up);
        }
        s.frame(events);
        assert_eq!(s.activations, [0, 2]);
        assert_eq!(s.selected, 2);
    }
}

#[test]
fn escape_cancels_only_the_contact_still_held_at_that_instant() {
    for input in [mouse, primary] {
        let mut s = Scene::default();
        s.frame(vec![]);
        let events = [
            input(Start, 120.),
            input(End, 120.),
            input(Start, 200.),
            vec![key(Key::Escape, true)],
            input(End, 200.),
        ]
        .concat();
        s.frame(events);
        assert_eq!(s.activations, [1]);
        assert_eq!(s.selected, 1);
    }
}

#[test]
fn a_focused_tab_consumes_activation_but_leaves_other_shortcuts_alone() {
    let mut s = Scene::default();
    s.frame(vec![]);
    s.focus(1);
    s.frame(vec![
        key(Key::Space, true),
        key(Key::Space, false),
        key(Key::F1, true),
    ]);
    assert_eq!(s.activations, [1]);
    s.ctx.input(|i| {
        assert!(!i.key_pressed(Key::Space));
        assert!(!i.key_released(Key::Space));
        assert!(i.key_pressed(Key::F1));
    });
}
