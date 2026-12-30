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
    bounds: std::ops::RangeInclusive<i32>,
    enabled: bool,
    wrap: bool,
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
            bounds: 0..=50,
            enabled: true,
            wrap: false,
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
                    NumberPicker::new(&mut self.model, self.bounds.clone())
                        .controlled(true)
                        .wrap_around(self.wrap)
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
fn a_new_month_before_drag_capture_uses_the_new_last_day_without_another_down() {
    for on_first_move in [false, true] {
        let mut host = Parent::new();
        host.bounds = 1..=31;
        host.supply(31);
        host.touch(16, TouchPhase::Start, host.center);
        // The parent changes month while the finger is still below slop.
        // Keep its confirmed value untouched and display the clamped leap day.
        host.bounds = 1..=29;
        if !on_first_move {
            host.frame(16, vec![], true);
            host.assert_centered(29);
        }
        host.touch(80, TouchPhase::Move, host.finger + vec2(0., host.pitch));
        assert_eq!(host.requests, [28]);
        assert_eq!(host.visible.0, 28);
        assert_eq!(host.model, 31);
        host.stop();
        host.supply(29);
        host.settle(29);
        assert_eq!(host.requests, [28]);
    }
}

#[test]
fn a_new_hour_minimum_before_drag_capture_applies_to_the_pending_touch() {
    let mut host = Parent::new();
    host.bounds = 0..=23;
    host.supply(0);
    host.touch(16, TouchPhase::Start, host.center);
    host.bounds = 1..=12;
    host.step(80);
    assert_eq!(host.requests, [2]);
    assert_eq!(host.visible.0, 2);
    host.stop();
    host.supply(2);
    host.settle(2);
}

#[test]
fn changing_bounds_during_decay_still_retires_the_old_target() {
    let mut host = Parent::new();
    let target = host.flick();
    host.bounds = 1..=12;
    host.supply(7); // Matching an earlier request cannot extend the old fling.
    host.assert_centered(7);
    host.settle(7);
    assert_eq!(host.requests, [6, 7, 8, 9, target]);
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

#[test]
fn changing_hour_bounds_during_a_drag_keeps_the_index_and_fraction_until_release() {
    for move_again in [false, true] {
        let mut host = Parent::new();
        host.bounds = 0..=23;
        host.supply(5);
        host.grab();
        host.step(80);
        assert_eq!(host.requests, [6]);
        let offset = host.visible.1;

        // The same index now labels hour 7. A parent write and a layout
        // retry must not emit that hour or move the wheel to 2.
        host.bounds = 1..=12;
        host.supply(2);
        assert_eq!(host.visible.0, 7);
        assert!((host.visible.1 - offset).abs() < 0.01);
        if move_again {
            host.step(80);
            assert_eq!(host.visible.0, 8);
            assert_eq!(host.requests, [6, 8]);
        }
        host.stop();
        assert_eq!(host.requests, [6, if move_again { 8 } else { 7 }]);
        host.settle(2);
    }
}

#[test]
fn shortening_a_month_during_an_active_drag_uses_the_new_bounds_without_another_press() {
    let mut host = Parent::new();
    host.bounds = 1..=31;
    host.supply(30);
    host.grab();
    host.step(80);
    assert_eq!(host.requests, [31]);
    // The next downward movement starts at day 31. Clamp after applying
    // the delta, so the first step reaches 28 and the second reaches 27.
    host.bounds = 1..=28;
    for expected in [28, 27] {
        host.touch(80, TouchPhase::Move, host.finger + vec2(0., host.pitch));
        assert_eq!(host.visible.0, expected);
    }
    host.stop();
    assert_eq!(host.requests, [31, 28, 27]);
    host.supply(27);
    host.settle(27);
}

#[test]
fn a_wrapped_day_keeps_its_turn_when_the_month_length_changes_under_the_finger() {
    let mut host = Parent::new();
    host.wrap = true;
    host.bounds = 1..=31;
    host.supply(31);
    host.grab();
    host.step(80);
    assert_eq!(host.requests, [1]);
    host.bounds = 1..=28;
    host.supply(17);
    assert_eq!(host.visible.0, 4); // Raw index 31 is now the fourth day.
    host.step(80);
    assert_eq!(host.visible.0, 5);
    host.stop();
    assert_eq!(host.requests, [1, 5]);
    host.settle(17);
}

#[test]
fn catching_a_wrapped_day_before_it_settles_keeps_the_turn_across_months() {
    for (start, delta, wrapped, february) in [(31, -1_f32, 1, 4), (1, 1., 31, 28)] {
        let mut host = Parent::new();
        host.wrap = true;
        host.bounds = 1..=31;
        host.supply(start);
        host.touch(16, TouchPhase::Start, host.center);
        // Stop with a fractional row left to settle, then catch the spring
        // while it still represents index 31 or -1, not index 0 or 30.
        host.touch(
            80,
            TouchPhase::Move,
            host.center + vec2(0., delta * host.pitch * 1.25),
        );
        host.stop();
        assert_eq!(host.requests, [wrapped]);
        assert_eq!(host.visible.0, wrapped);
        assert!(host.visible.1 > 0.);
        host.touch(16, TouchPhase::Start, host.center);
        host.touch(
            16,
            TouchPhase::Move,
            host.center - vec2(0., delta * host.pitch * 0.25),
        );
        assert_eq!(host.visible.0, wrapped);
        host.bounds = 1..=28;
        host.supply(17);
        assert_eq!(host.visible.0, february);
        assert_eq!(host.requests, [wrapped]);
        host.touch(80, TouchPhase::End, host.finger);
        assert_eq!(host.requests, [wrapped, february]);
        host.settle(17);
    }
}

#[test]
fn catching_a_fling_after_wrap_retains_the_turn_visible_at_capture() {
    let mut host = Parent::new();
    host.wrap = true;
    host.bounds = 1..=31;
    host.supply(30);
    host.touch(16, TouchPhase::Start, host.center);
    // Launch from index 30.2 at twenty rows per second. The target is
    // index 33, but the animation has reached only index 31 at the catch.
    for step in 1..=3 {
        let pos = host.center - vec2(0., host.pitch * 0.4 * step as f32);
        host.touch(20, TouchPhase::Move, pos);
    }
    host.touch(1, TouchPhase::End, host.finger);
    assert_eq!(host.requests, [31, 3]);

    host.touch(80, TouchPhase::Start, host.center);
    assert_eq!(host.visible.0, 1);
    assert_eq!(host.requests, [31, 3]);
    host.touch(
        16,
        TouchPhase::Move,
        host.center + vec2(0., host.pitch * 0.25),
    );
    assert_eq!(host.requests, [31, 3, 1]);
    host.bounds = 1..=28;
    host.supply(17);
    assert_eq!(host.visible.0, 4);
    assert_eq!(host.requests, [31, 3, 1]);
    host.touch(80, TouchPhase::End, host.finger);
    assert_eq!(host.requests, [31, 3, 1, 4]);
    host.settle(17);
}
