// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//! Public NumberPicker input contracts adapted from NumberPickerTest.kt (Apache-2.0).
//! Observe the caller's integer and the rendered labels independently.

use egui::{
    CentralPanel, Context, Event, Frame, PointerButton, Pos2, RawInput, Rect, Shape, TouchDeviceId,
    TouchId, TouchPhase, WidgetType, vec2,
};
use miuix::{HapticFeedbackType, NumberPicker, take_haptic_events};

const PITCH: f32 = 42.;

struct Host {
    ctx: Context,
    ms: u32,
    value: i32,
    max: i32,
    wrap: bool,
    ticks: usize,
    changes: Vec<i32>,
    requests: Vec<i32>,
    source: egui::Id,
    refocus: bool,
    center: Pos2,
    pointer: Pos2,
    painted: (i32, f32),
}

impl Host {
    fn new(value: i32, max: i32) -> Self {
        let mut host = Self {
            ctx: Context::default(),
            ms: 0,
            value,
            max,
            wrap: false,
            ticks: 0,
            changes: vec![],
            requests: vec![],
            source: egui::Id::NULL,
            refocus: false,
            center: Pos2::ZERO,
            pointer: Pos2::ZERO,
            painted: (value, 0.),
        };
        host.frame(16, vec![]);
        host
    }

    fn frame(&mut self, dt_ms: u32, events: Vec<Event>) {
        self.ms += dt_ms;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(360., 640.))),
            time: Some(f64::from(self.ms) / 1000.),
            predicted_dt: dt_ms as f32 / 1000.,
            events,
            ..Default::default()
        };
        let before = self.value;
        let mut source = egui::Id::NULL;
        let refocus = std::mem::take(&mut self.refocus);
        let out = self.ctx.run(input, |ctx| {
            if refocus {
                ctx.memory_mut(|m| m.request_focus(self.source));
            }
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                ui.add_space(200.);
                let previous = self.value;
                let response = ui.add(
                    NumberPicker::new(&mut self.value, 0..=self.max)
                        .wrap_around(self.wrap)
                        .on_value_change(|n| self.requests.push(n)),
                );
                source = response.id;
                self.center = response.rect.center();
                assert_eq!(response.changed(), previous != self.value);
                if response.changed() {
                    self.changes.push(self.value);
                }
            });
        });
        self.source = source;
        let ticks = take_haptic_events(&self.ctx);
        self.ticks = ticks.len();
        for tick in ticks {
            assert_eq!(tick.source, source);
            assert_eq!(tick.kind, HapticFeedbackType::TextHandleMove);
            assert!(tick.boundary.is_none());
        }
        if self.value != before || refocus {
            let info = out
                .platform_output
                .events
                .iter()
                .map(|event| event.widget_info())
                .find(|info| info.typ == WidgetType::Slider)
                .expect("the selection must be accessible on change and refocus");
            assert_eq!(info.value, Some(f64::from(self.value)));
            let label = format!("{}, 0 - {}", self.value, self.max);
            assert_eq!(info.label.as_deref(), Some(label.as_str()));
        }
        self.painted = out
            .shapes
            .iter()
            .filter_map(|entry| {
                let Shape::Text(text) = &entry.shape else {
                    return None;
                };
                let y = text.pos.y + text.galley.rect.center().y - self.center.y;
                Some((text.galley.text().parse::<i32>().unwrap(), y))
            })
            .min_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
            .expect("picker must paint a visible number");
    }

    fn touch(&mut self, dt_ms: u32, phase: TouchPhase, pos: Pos2) {
        self.pointer = pos;
        let mut events = vec![Event::Touch {
            device_id: TouchDeviceId(1),
            id: TouchId(1),
            phase,
            pos,
            force: None,
        }];
        // The desktop adapter cancels buttons outside the window.
        let pos = if phase == TouchPhase::Cancel {
            egui::pos2(-100., -100.)
        } else {
            pos
        };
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
        if matches!(phase, TouchPhase::End | TouchPhase::Cancel) {
            events.push(Event::PointerGone);
        }
        self.frame(dt_ms, events);
    }

    fn take_hold(&mut self) {
        self.touch(16, TouchPhase::Start, self.center);
        let slop = self.ctx.options(|o| o.input_options.max_click_dist);
        self.touch(16, TouchPhase::Move, self.center - vec2(0., slop + 1.));
    }

    fn drag(&mut self, dt_ms: u32, rows: f32) {
        self.touch(
            dt_ms,
            TouchPhase::Move,
            self.pointer - vec2(0., rows * PITCH),
        );
    }

    fn flick(&mut self, steps: usize, rows: f32) -> i32 {
        self.take_hold();
        for _ in 0..steps {
            self.drag(10, rows);
        }
        let dragged = self.value;
        self.touch(1, TouchPhase::End, self.pointer);
        dragged
    }

    fn assert_settles_without_more_changes(&mut self) {
        let committed = self.value;
        let count = self.changes.len();
        let reports = self.requests.len();
        for _ in 0..125 {
            self.frame(16, vec![]);
            assert_eq!(self.value, committed);
        }
        // Query the semantics after the motion, separately from the
        // release event. Regaining focus must not resend a selection.
        self.ctx.memory_mut(|m| m.surrender_focus(self.source));
        self.frame(16, vec![]);
        self.refocus = true;
        self.frame(16, vec![]);
        assert_eq!(self.requests.len(), reports);
        assert_eq!(self.changes.len(), count);
        assert_eq!(self.painted.0, committed);
        assert!(self.painted.1.abs() < 0.01);
    }
}

#[test]
fn mouse_click_uses_the_nearest_painted_label_in_a_fractional_container() {
    use miuix::typography::{FontWeight, set_platform_metrics};

    let density = 1.75;
    let names = ["Mon", "Tue", "Wed", "Thu", "Fri"];
    // The two fractional origins round in opposite directions. The last
    // case keeps the same pointer and opts out of device-pixel placement.
    for (platform, top, pointer_px, expected) in [
        (true, 130.5, 449., 4),
        (true, 129.5, 374., 2),
        (false, 129.5, 374., 3),
    ] {
        let ctx = Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let stack = fonts.families[&egui::FontFamily::Proportional].clone();
        fonts.families.insert(FontWeight::Normal.family(), stack);
        ctx.set_fonts(fonts);
        set_platform_metrics(&ctx, platform);
        let mut value = 3;
        let mut frame = |events| {
            let mut input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(240., 400.))),
                events,
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&input.viewport_id)
                .unwrap()
                .native_pixels_per_point = Some(density);
            let mut changed = false;
            let out = ctx.run(input, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    ui.add_space(top);
                    let response = ui.add(NumberPicker::new(&mut value, 1..=5).labels(&names));
                    assert_eq!(response.rect.top(), top);
                    changed |= response.changed();
                });
            });
            (out, changed)
        };
        let pos = egui::pos2(120., pointer_px / density);
        let (idle, _) = frame(vec![]);
        let nearest = idle
            .shapes
            .iter()
            .filter_map(|item| {
                let Shape::Text(t) = &item.shape else {
                    return None;
                };
                let y = t.pos.y + t.galley.rect.center().y;
                Some(((y - pos.y).abs(), t.galley.text()))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .unwrap()
            .1;
        assert_eq!(nearest, names[(expected - 1) as usize]);
        let button = |pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        let (_, changed) = frame(vec![Event::PointerMoved(pos), button(true), button(false)]);
        assert_eq!(value, expected);
        assert_eq!(changed, expected != 3);
    }
}

#[test]
fn drag_reports_each_crossed_row_while_the_finger_is_down() {
    let mut host = Host::new(5, 20);
    host.take_hold();
    assert!(host.changes.is_empty());
    for row in 6..=8 {
        host.drag(60, 1.);
        assert_eq!(host.value, row);
        assert_eq!(host.painted.0, row);
    }
    assert_eq!(host.changes, [6, 7, 8]);
    assert_eq!(host.requests, [6, 7, 8]);
    host.touch(60, TouchPhase::End, host.pointer);
    host.assert_settles_without_more_changes();
    assert_eq!(host.changes, [6, 7, 8]);
    assert_eq!(host.requests, [6, 7, 8]);
}

#[test]
fn release_commits_before_the_picker_is_removed() {
    let mut host = Host::new(0, 50);
    let dragged = host.flick(3, 0.5);
    let committed = host.value;
    assert!(committed > dragged);
    assert!(host.painted.0 < committed);
    assert_eq!(host.changes.last(), Some(&committed));
    assert_eq!(host.requests.last(), Some(&committed));

    // Skip the picker in the very next layout. No decay frame may apply
    // another selection before the host reads the result and reopens it.
    host.ms += 1000;
    let input = RawInput {
        time: Some(f64::from(host.ms) / 1000.),
        ..Default::default()
    };
    let _ = host.ctx.run(input, |_| {});
    assert_eq!(host.value, committed);
    host.frame(16, vec![]);
    assert_eq!(host.value, committed);
    assert_eq!(host.painted.0, committed);
    assert!(host.painted.1.abs() < 0.01);
}

#[test]
fn release_and_settle_report_the_same_target_once() {
    let mut host = Host::new(0, 50);
    host.flick(3, 0.6);
    assert!(host.value > 2);
    assert!(host.painted.0 < host.value);
    assert_eq!(
        host.requests.iter().filter(|&&n| n == host.value).count(),
        1
    );
    host.assert_settles_without_more_changes();
}

#[test]
fn catching_a_fling_replaces_its_target_with_the_visible_row() {
    let mut host = Host::new(0, 50);
    let dragged = host.flick(4, 1.2);
    let target = host.value;
    assert!(target >= 12);
    for _ in 0..3 {
        host.frame(16, vec![]);
        assert_eq!(host.value, target);
    }
    host.take_hold();
    let caught = host.painted.0;
    assert!(dragged < caught && caught < target);
    assert_eq!(host.value, caught);
    assert_eq!(host.changes.last(), Some(&caught));
    host.drag(80, 0.);
    host.touch(1, TouchPhase::End, host.pointer);
    assert_eq!(host.value, caught);
    host.assert_settles_without_more_changes();
}

#[test]
fn haptics_ignore_cancel_and_synthetic_release_outside_the_window() {
    for acquired in [false, true] {
        let mut host = Host::new(5, 10);
        host.touch(16, TouchPhase::Start, host.center);
        assert_eq!(host.ticks, 0);
        if acquired {
            host.drag(16, 1.);
            assert_eq!((host.value, host.ticks), (6, 1));
        }
        let held = host.value;
        host.touch(1, TouchPhase::Cancel, host.pointer);
        for _ in 0..4 {
            assert_eq!((host.value, host.painted.0, host.ticks), (held, held, 0));
            host.frame(16, vec![]);
        }
        host.touch(16, TouchPhase::Start, host.center);
        host.drag(60, -1.);
        assert_eq!((host.value, host.ticks), (held - 1, 1));
    }
}

#[test]
fn haptics_compare_normalized_indices_at_both_edges() {
    for wrap in [false, true] {
        for (initial, step) in [(2, 1.), (0, -1.)] {
            let mut host = Host::new(initial, 2);
            host.wrap = wrap;
            host.touch(16, TouchPhase::Start, host.center);
            host.drag(60, step);
            let edge = if wrap { 2 - initial } else { initial };
            assert_eq!((host.value, host.ticks), (edge, usize::from(wrap)));
            // One packet either stays clamped or covers a whole period.
            host.drag(60, 3. * step);
            assert_eq!((host.value, host.ticks), (edge, 0));
            host.drag(60, -step);
            let back = if wrap { initial } else { 1 };
            assert_eq!((host.value, host.ticks), (back, 1));
            host.touch(60, TouchPhase::End, host.pointer);
            assert_eq!((host.value, host.ticks), (back, 0));
        }
    }
}

#[test]
fn haptics_follow_the_painted_row_while_the_fling_target_is_committed() {
    let mut host = Host::new(0, 50);
    let dragged = host.flick(3, 0.6);
    let target = host.value;
    assert!(target > dragged);
    assert_eq!((host.painted.0, host.ticks), (dragged, 0));
    let mut last = dragged;
    let mut ticks = 0;
    for _ in 0..125 {
        host.frame(16, vec![]);
        let shown = host.painted.0;
        assert_eq!(host.value, target);
        assert_eq!(host.ticks, usize::from(shown != last), "t={} ms", host.ms);
        ticks += host.ticks;
        last = shown;
    }
    assert!(ticks > 0);
    assert_eq!((last, host.ticks), (target, 0));
}

#[test]
fn haptics_stay_quiet_on_same_row_catch_and_external_replacement() {
    for catch in [false, true] {
        let mut host = Host::new(0, 50);
        host.flick(3, 0.6);
        let target = host.value;
        host.frame(16, vec![]);
        if catch {
            host.touch(16, TouchPhase::Start, host.center);
            let (shown, y) = host.painted;
            assert!(shown < target);
            // Move towards the selection line, staying within the same row.
            let slop = host.ctx.options(|o| o.input_options.max_click_dist);
            let pos = host.center - vec2(0., (slop + 1.).copysign(y));
            host.touch(16, TouchPhase::Move, pos);
            assert_eq!((host.value, host.painted.0, host.ticks), (shown, shown, 0));
            host.touch(60, TouchPhase::End, pos);
        } else {
            host.value = 49;
            host.frame(16, vec![]);
            assert_eq!((host.value, host.painted.0), (49, 49));
        }
        let committed = host.value;
        for _ in 0..64 {
            assert_eq!(host.ticks, 0);
            host.frame(16, vec![]);
            assert_eq!(host.value, committed);
        }
        assert_eq!((host.painted.0, host.ticks), (committed, 0));
    }
}
