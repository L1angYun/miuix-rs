// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from Apache-2.0 NumberPickerTest.kt at c27bc93, tests 5, 6, 8 and 9.
// Exercise only the public binding, response and painted rows.

use std::ops::RangeInclusive;

use egui::{
    CentralPanel, Context, Event, Frame, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape,
    TouchDeviceId, TouchId, TouchPhase, vec2,
};
use miuix::NumberPicker;

struct Picker {
    ctx: Context,
    millis: u64,
    value: i32,
    range: RangeInclusive<i32>,
    wrap: bool,
    enabled: bool,
    changes: Vec<i32>,
    reports: Vec<i32>,
    center: Pos2,
    pitch: f32,
}

impl Picker {
    fn new(value: i32, range: RangeInclusive<i32>, wrap: bool) -> Self {
        let mut picker = Self {
            ctx: Context::default(),
            millis: 0,
            value,
            range,
            wrap,
            enabled: true,
            changes: vec![],
            reports: vec![],
            center: Pos2::ZERO,
            pitch: 0.,
        };
        picker.expect_idle(16, value);
        picker
    }

    // Return the closest painted number and its distance from the selection line.
    fn frame(&mut self, delay: u64, events: Vec<Event>) -> (i32, f32) {
        self.millis += delay;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(360., 640.))),
            time: Some(self.millis as f64 / 1000.),
            events,
            ..Default::default()
        };
        let output = self.ctx.run(input, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                // Leave room above the wheel for a four-step upward flick.
                ui.add_space(ui.available_height() / 3.);
                ui.style_mut().animation_time = 0.3;
                let before = self.value;
                let response = ui.add_enabled(
                    self.enabled,
                    NumberPicker::new(&mut self.value, self.range.clone())
                        .on_value_change(|value| self.reports.push(value))
                        .visible_item_count(5)
                        .wrap_around(self.wrap)
                        .click_to_select(false),
                );
                self.center = response.rect.center();
                self.pitch = response.rect.height() / 5.;
                assert_eq!(response.enabled(), self.enabled);
                assert_eq!(response.changed(), before != self.value);
                if response.changed() {
                    self.changes.push(self.value);
                }
            });
        });
        output
            .shapes
            .iter()
            .filter_map(|shape| {
                let Shape::Text(text) = &shape.shape else {
                    return None;
                };
                let number = text.galley.text().parse::<i32>().ok()?;
                let y = text.pos.y + text.galley.rect.center().y;
                Some((number, (y - self.center.y).abs()))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .expect("painted number")
    }

    fn advance(&mut self, mut millis: u64) -> (i32, f32) {
        while millis > 16 {
            self.frame(16, vec![]);
            millis -= 16;
        }
        self.frame(millis, vec![])
    }

    fn expect_idle(&mut self, millis: u64, expected: i32) {
        let (shown, distance) = self.advance(millis);
        assert!(
            self.changes.is_empty(),
            "unexpected write: {:?}",
            self.changes
        );
        assert_eq!(self.value, expected);
        assert_eq!(shown, expected);
        assert!(
            distance <= 0.5,
            "label {shown} still displaced by {distance}"
        );
    }

    fn touch(&mut self, delay: u64, phase: TouchPhase, pos: Pos2) {
        // A primary touch supplies both the contact and egui's pointer stream.
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let mut events = vec![Event::Touch {
            device_id: TouchDeviceId(1),
            id: TouchId(1),
            phase,
            pos,
            force: None,
        }];
        match phase {
            TouchPhase::Start => events.extend([Event::PointerMoved(pos), button(true)]),
            TouchPhase::Move => events.push(Event::PointerMoved(pos)),
            TouchPhase::End => events.extend([button(false), Event::PointerGone]),
            TouchPhase::Cancel => unreachable!(),
        }
        self.frame(delay, events);
    }

    fn start(&mut self, direction: f32) -> Pos2 {
        self.touch(16, TouchPhase::Start, self.center);
        let slop = self.ctx.options(|o| o.input_options.max_click_dist);
        let pos = self.center + vec2(0., direction * (slop + 1.));
        self.touch(16, TouchPhase::Move, pos);
        pos
    }

    fn drag(&mut self, direction: f32, expected: &[i32]) {
        let first = self.reports.len();
        let mut pos = self.start(direction);
        for &next in expected {
            pos.y += direction * self.pitch;
            self.touch(80, TouchPhase::Move, pos);
            assert_eq!(self.value, next, "binding while the finger is still down");
        }
        self.touch(80, TouchPhase::Move, pos);
        self.touch(16, TouchPhase::End, pos);
        assert_eq!(self.changes.as_slice(), expected);
        self.changes.clear();
        self.expect_idle(1_000, *expected.last().unwrap());
        assert_eq!(&self.reports[first..], expected);
    }

    fn fling_up(&mut self, steps: usize, stride: f32) -> i32 {
        let mut pos = self.start(-1.);
        for _ in 0..steps {
            pos.y -= stride * self.pitch;
            self.touch(10, TouchPhase::Move, pos);
        }
        self.changes.clear();
        self.touch(10, TouchPhase::End, pos);
        let (shown, _) = self.advance(32);
        let target = self.value;
        assert_eq!(self.changes, [target], "one fling target before settling");
        assert_ne!(shown, target, "the intervention must occur mid-fling");
        self.changes.clear();
        target
    }
}

#[test]
fn wrap_around_drag_crosses_boundary_and_normalizes_when_idle() {
    let mut picker = Picker::new(23, 0..=23, true);
    picker.drag(-1., &[0, 1]);
    picker.drag(1., &[0, 23]);
}

#[test]
fn external_value_change_syncs_when_idle_and_cancels_active_fling() {
    let mut picker = Picker::new(5, 0..=50, false);
    picker.value = 12;
    picker.expect_idle(32, 12);
    picker.drag(-1., &[13]);
    let target = picker.fling_up(4, 1.2);
    assert!(target > 18, "expected target above 18, got {target}");
    picker.value = 2;
    picker.expect_idle(1_000, 2);
    picker.drag(-1., &[3]);
}

#[test]
fn range_shift_mid_fling_realigns_index_space() {
    let mut picker = Picker::new(5, 0..=30, false);
    let target = picker.fling_up(3, 0.8);
    assert!(target >= 10, "expected target at least 10, got {target}");
    picker.range = 5..=35;
    picker.expect_idle(1_000, target);
    picker.drag(-1., &[target + 1]);
}

#[test]
fn disabling_mid_fling_preserves_committed_value_and_allows_future_drag() {
    let mut picker = Picker::new(0, 0..=50, false);
    let target = picker.fling_up(3, 0.8);
    assert!(target > 3, "expected target above 3, got {target}");
    picker.enabled = false;
    picker.expect_idle(200, target);
    picker.enabled = true;
    picker.expect_idle(1_000, target);
    picker.drag(-1., &[target + 1]);
}

#[test]
fn a_disabled_fling_at_the_upper_bound_has_no_late_callback_or_wrap() {
    let mut picker = Picker::new(8, 0..=12, false);
    let mut pos = picker.start(-1.);
    for _ in 0..3 {
        pos.y -= picker.pitch * 0.8;
        picker.touch(10, TouchPhase::Move, pos);
    }
    assert!(picker.value < 12);
    picker.touch(10, TouchPhase::End, pos);
    assert_eq!(picker.value, 12);
    let reports = picker.reports.clone();
    assert_eq!(reports.iter().filter(|&&value| value == 12).count(), 1);
    picker.changes.clear();
    picker.enabled = false;
    picker.expect_idle(200, 12);
    picker.enabled = true;
    picker.expect_idle(1_000, 12);
    let pos = picker.start(-1.) - vec2(0., picker.pitch);
    picker.touch(80, TouchPhase::Move, pos);
    picker.touch(80, TouchPhase::End, pos);
    picker.expect_idle(1_000, 12);
    assert_eq!(picker.reports, reports);
    picker.drag(1., &[11]);
}
