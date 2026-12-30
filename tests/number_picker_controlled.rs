// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//! Controlled NumberPicker behavior, including the ignored callback case in
//! NumberPickerTest.kt (Apache-2.0). The parent alone writes the model.

use egui::{
    CentralPanel, Context, Event, Frame, PointerButton, Pos2, RawInput, Rect, Shape, TouchDeviceId,
    TouchId, TouchPhase, vec2,
};
use miuix::NumberPicker;

struct Parent {
    context: Context,
    time_ms: u32,
    model: i32,
    enabled: bool,
    requests: Vec<i32>,
    center: Pos2,
    pitch: f32,
    finger: Pos2,
    visible: (i32, f32),
}

impl Parent {
    fn new() -> Self {
        let mut host = Self {
            context: Context::default(),
            time_ms: 0,
            model: 5,
            enabled: true,
            requests: Vec::new(),
            center: Pos2::ZERO,
            pitch: 0.,
            finger: Pos2::ZERO,
            visible: (0, 0.),
        };
        host.frame(16, vec![], false);
        host.assert_centered(5);
        assert!(host.requests.is_empty());
        host
    }

    fn frame(&mut self, ms: u32, events: Vec<Event>, retry: bool) {
        self.time_ms += ms;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(360., 640.))),
            time: Some(f64::from(self.time_ms) / 1000.),
            predicted_dt: ms as f32 / 1000.,
            events,
            ..Default::default()
        };
        let supplied = self.model;
        let out = self.context.run(input, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                ui.add_space(ui.available_height() / 3.);
                let before = self.requests.len();
                let response = ui.add_enabled(
                    self.enabled,
                    NumberPicker::new(&mut self.model, 0..=50)
                        .controlled(true)
                        .on_value_change(|value| self.requests.push(value))
                        .visible_item_count(5)
                        .click_to_select(false),
                );
                self.center = response.rect.center();
                self.pitch = response.rect.height() / 5.;
                assert_eq!(response.enabled(), self.enabled);
                assert!(!response.changed());
                assert_eq!(self.model, supplied, "only the parent may accept a request");
                if ctx.current_pass_index() > 0 {
                    assert_eq!(self.requests.len(), before, "layout repeated a request");
                } else if retry {
                    ctx.request_discard("remeasure a controlled wheel");
                }
            });
        });
        if retry {
            assert!(out.platform_output.num_completed_passes > 1);
        }
        self.visible = out
            .shapes
            .iter()
            .filter_map(|entry| {
                let Shape::Text(text) = &entry.shape else {
                    return None;
                };
                let value = text.galley.text().parse::<i32>().ok()?;
                let y = text.pos.y + text.galley.rect.center().y;
                Some((value, (y - self.center.y).abs()))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .expect("visible picker row");
    }

    fn touch(&mut self, ms: u32, phase: TouchPhase, pos: Pos2) {
        self.finger = pos;
        let mut events = vec![Event::Touch {
            device_id: TouchDeviceId(1),
            id: TouchId(1),
            phase,
            pos,
            force: None,
        }];
        if phase != TouchPhase::End {
            events.push(Event::PointerMoved(pos));
        }
        if phase != TouchPhase::Move {
            events.push(Event::PointerButton {
                pos,
                pressed: phase == TouchPhase::Start,
                button: PointerButton::Primary,
                modifiers: Default::default(),
            });
        }
        if phase == TouchPhase::End {
            events.push(Event::PointerGone);
        }
        self.frame(ms, events, phase == TouchPhase::End);
    }

    fn grab(&mut self) {
        self.touch(16, TouchPhase::Start, self.center);
        let slop = self.context.options(|o| o.input_options.max_click_dist);
        self.touch(16, TouchPhase::Move, self.center - vec2(0., slop + 1.));
    }

    fn step(&mut self, ms: u32) {
        self.touch(ms, TouchPhase::Move, self.finger - vec2(0., self.pitch));
    }

    fn stop(&mut self) {
        self.touch(80, TouchPhase::Move, self.finger);
        self.touch(16, TouchPhase::End, self.finger);
    }

    fn flick(&mut self) -> i32 {
        self.grab();
        for _ in 0..4 {
            self.step(10);
        }
        assert_eq!(self.requests, [6, 7, 8, 9]);
        self.touch(1, TouchPhase::End, self.finger);
        let target = *self.requests.last().unwrap();
        assert!(target > 9 && self.visible.0 < target);
        assert_eq!(self.requests, [6, 7, 8, 9, target]);
        target
    }

    fn supply(&mut self, value: i32) {
        let count = self.requests.len();
        self.model = value;
        self.frame(16, vec![], true);
        assert_eq!(self.requests.len(), count, "parent update was re-emitted");
    }

    fn assert_centered(&self, value: i32) {
        assert_eq!(self.visible.0, value);
        assert!(self.visible.1 <= 0.5, "off-center label {:?}", self.visible);
    }

    fn settle(&mut self, expected: i32) {
        let count = self.requests.len();
        for _ in 0..125 {
            self.frame(16, vec![], false);
        }
        assert_eq!(self.requests.len(), count, "decay emitted another value");
        assert_eq!(self.model, expected);
        self.assert_centered(expected);
    }
}

#[test]
fn ignoring_requests_restores_the_supplied_row_for_the_next_gesture() {
    let mut host = Parent::new();
    host.grab();
    host.step(80);
    host.step(80);
    assert_eq!(host.visible.0, 7);
    assert_eq!(host.model, 5);
    host.stop();
    assert_eq!(host.requests, [6, 7]);
    host.settle(5);
    host.grab();
    host.step(80);
    assert_eq!(host.requests, [6, 7, 6]);
    assert_eq!(host.visible.0, 6);
    host.stop();
    host.settle(5);
    assert_eq!(host.requests, [6, 7, 6]);
}

#[test]
fn disabling_a_rejected_fling_restarts_from_the_last_confirmation() {
    for accept_drag_step in [false, true] {
        let mut host = Parent::new();
        let target = host.flick();
        if accept_drag_step {
            // Accept the penultimate drag step, but not the release target.
            host.supply(host.requests[host.requests.len() - 3]);
        }
        let confirmed = host.model;
        assert_ne!(confirmed, target);
        assert_ne!(host.visible.0, confirmed);
        let count = host.requests.len();
        host.enabled = false;
        host.frame(16, vec![], true);
        host.assert_centered(confirmed);
        host.enabled = true;
        host.frame(16, vec![], true);
        host.assert_centered(confirmed);
        assert_eq!(host.requests.len(), count);
        host.grab();
        host.step(80);
        host.stop();
        host.settle(confirmed);
        assert_eq!(&host.requests[count..], &[confirmed + 1]);
    }
}

#[test]
fn delayed_and_coalesced_acknowledgements_leave_the_fling_in_motion() {
    let mut host = Parent::new();
    let target = host.flick();
    // The owner returns a drag value after release, skips 7, then
    // acknowledges the target before the animation has reached it.
    host.supply(6);
    assert!(host.visible.0 >= 9 && host.visible.0 < target);
    host.supply(8);
    assert!(host.visible.0 > 8 && host.visible.0 < target);
    host.supply(target);
    assert!(host.visible.0 > 9 && host.visible.0 < target);
    host.settle(target);
    assert_eq!(host.requests, [6, 7, 8, 9, target]);
}

#[test]
fn an_external_override_cancels_the_fling_and_rebases_the_next_drag() {
    for replacement in [2, 6] {
        let mut host = Parent::new();
        let target = host.flick();
        host.supply(8);
        assert!(host.visible.0 > 8 && host.visible.0 < target);
        // 2 was never requested. Acknowledging 8 also retired 6 and 7,
        // so a later 6 is now an external correction too.
        host.supply(replacement);
        host.assert_centered(replacement);
        host.settle(replacement);
        assert_eq!(host.requests, [6, 7, 8, 9, target]);
        host.grab();
        host.step(80);
        assert_eq!(host.requests, [6, 7, 8, 9, target, replacement + 1]);
        assert_eq!(host.visible.0, replacement + 1);
    }
}

#[test]
fn a_correction_before_drag_capture_rebases_without_dropping_the_new_touch() {
    for on_first_move in [false, true] {
        let mut host = Parent::new();
        let target = host.flick();

        // A second press alone does not catch the moving wheel. Returning
        // 8 acknowledges 6, 7 and 8, so the later 6 is now a correction.
        host.touch(16, TouchPhase::Start, host.center);
        host.supply(8);
        assert!(host.visible.0 > 8 && host.visible.0 < target);
        if on_first_move {
            host.model = 6;
        } else {
            host.supply(6);
            host.assert_centered(6);
        }
        host.step(80);
        assert_eq!(host.requests, [6, 7, 8, 9, target, 7]);
        assert_eq!(host.visible.0, 7);

        // Reject the new drag. Releasing must not revive the old target.
        host.stop();
        host.settle(6);
        assert_eq!(host.requests, [6, 7, 8, 9, target, 7]);
    }
}

#[test]
fn neither_a_late_echo_nor_an_override_rewinds_a_drag_under_the_finger() {
    let mut host = Parent::new();
    host.grab();
    host.step(80);
    host.step(80);
    host.supply(6);
    assert_eq!(host.visible.0, 7);
    host.step(80);
    assert_eq!(host.visible.0, 8);
    host.supply(2);
    assert_eq!(host.visible.0, 8);
    host.step(80);
    assert_eq!(host.visible.0, 9);
    host.stop();
    assert_eq!(host.requests, [6, 7, 8, 9]);
    host.settle(2);
}
