// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use TouchPhase::{Cancel, End, Move, Start};
use egui::{
    CentralPanel, Context, Event, Frame, PointerButton, Pos2, RawInput, TouchDeviceId, TouchId,
};

const PRIMARY: Contact = (TouchDeviceId(1), TouchId(7));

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
    selected: usize,
    activations: Vec<usize>,
}

impl Scene {
    fn frame(&mut self, events: Vec<Event>) -> Motion {
        self.render(events, false)
    }

    fn render(&mut self, events: Vec<Event>, repeat: bool) -> Motion {
        let mut state = None;
        let input = RawInput {
            events,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(256., 180.))),
            ..Default::default()
        };
        let mut passes = 0;
        let _ = self.ctx.run(input, |ctx| {
            passes += 1;
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let response = ui.add(
                    GlassNavigationBar::new(&mut self.selected, &["A", "B", "C"])
                        .horizontal_margin(0.)
                        .on_select(|index| self.activations.push(index)),
                );
                let id = response.id.with(("glass", 3usize, false, false));
                state = ui.data(|data| data.get_temp::<Motion>(id));
            });
            if repeat && ctx.current_pass_index() == 0 {
                ctx.request_discard("Repeat navigation layout");
            }
        });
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

fn mouse(phase: TouchPhase, x: f32) -> Vec<Event> {
    let pos = pos2(x, 24.);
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
fn a_discarded_layout_pass_preserves_the_gesture_and_never_replays_release() {
    for input in [mouse, primary] {
        let mut scene = Scene::default();
        scene.frame(vec![]);
        assert!(scene.render(input(Start, 120.), true).gesture.is_some());
        assert!(scene.activations.is_empty());
        scene.render(input(End, 210.), true);
        assert_eq!(scene.selected, 2);
        assert_eq!(scene.activations, [2]);
    }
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
    assert!(drag.scale.value < 1. && drag.scale.value > 0.9);
    for _ in 0..30 {
        scene.frame(vec![]);
    }
    let held = scene.frame(vec![]);
    assert_eq!(held.scale.value, 0.9);
    assert_eq!(held.fill.value, 1.);
    let release = scene.frame(primary(End, 113.));
    assert!(release.scale.value > held.scale.value && release.scale.value < 1.);
    assert!(release.fill.value < held.fill.value && release.fill.value > 0.);
    assert_eq!(release.target, at_slot(1, 80.));
    assert_eq!(scene.activations, [1]);
}

fn close(a: f32, b: f32) {
    assert!((a - b).abs() < 0.001, "{a} != {b}");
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
            state.edges[i].step(state.target[i], state.specs[i], 1. / 60.);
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
