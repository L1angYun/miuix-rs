// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Exercise the public widget with actual egui events, including animation frames.
use super::*;
use egui::{
    CentralPanel, Context, Event, Frame, MouseWheelUnit, PointerButton, Pos2, RawInput, Rect, Shape,
};

struct Scene {
    ctx: Context,
    value: i32,
    changes: Vec<i32>,
    ticks: usize,
    center: Pos2,
    labels: Vec<(i32, f32)>,
    info: Option<WidgetInfo>,
    focused: bool,
    focus_ring: bool,
    enabled: bool,
    wrap: bool,
    drag_only: bool,
    remeasure: bool,
    clipped: bool,
    width: f32,
    pitch: f32,
    range: RangeInclusive<i32>,
}

impl Scene {
    fn new(value: i32) -> Self {
        let mut scene = Self {
            ctx: Context::default(),
            value,
            changes: Vec::new(),
            ticks: 0,
            center: Pos2::ZERO,
            labels: vec![],
            info: None,
            focused: true,
            focus_ring: false,
            enabled: true,
            wrap: false,
            drag_only: false,
            remeasure: false,
            clipped: false,
            width: 160.,
            pitch: 40.,
            range: 0..=10,
        };
        scene.frame(vec![]);
        scene
    }

    fn frame(&mut self, events: Vec<Event>) -> f32 {
        let mut leftover = 0.;
        let mut source = egui::Id::NULL;
        let remeasure = self.remeasure && !events.is_empty();
        let out = self.ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(360., 480.))),
                events,
                focused: self.focused,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    ui.style_mut().animation_time = 0.3;
                    if self.clipped {
                        ui.set_clip_rect(Rect::NOTHING);
                    }
                    let before = self.value;
                    let mut picker = NumberPicker::new(&mut self.value, self.range.clone());
                    if self.drag_only {
                        picker = picker.click_to_select(false);
                    }
                    let response = ui.add_enabled(
                        self.enabled,
                        picker
                            .width(self.width)
                            .wrap_around(self.wrap)
                            .item_height(self.pitch),
                    );
                    source = response.id;
                    self.center = response.rect.center();
                    if response.changed() {
                        self.changes.push(self.value);
                    }
                    assert_eq!(response.changed(), self.value != before);
                    leftover = ui.input(|i| i.smooth_scroll_delta.y);
                    if remeasure && ctx.current_pass_index() == 0 {
                        ctx.request_discard("Repeat number picker layout");
                    }
                });
            },
        );
        if remeasure {
            assert_eq!(out.platform_output.num_completed_passes, 2);
        }
        for tick in crate::haptic::take_haptic_events(&self.ctx) {
            assert_eq!(tick.source, source);
            assert_eq!(tick.kind, HapticFeedbackType::TextHandleMove);
            assert!(tick.boundary.is_none());
            self.ticks += 1;
        }
        self.info = out
            .platform_output
            .events
            .iter()
            .map(|event| event.widget_info())
            .find(|info| info.typ == egui::WidgetType::Slider)
            .cloned();
        self.labels.clear();
        self.focus_ring = out
            .shapes
            .iter()
            .any(|item| matches!(&item.shape, Shape::Rect(r) if r.stroke.width > 0.));
        for item in out.shapes {
            if let Shape::Text(text) = item.shape {
                let y = text.pos.y + text.galley.rect.center().y - self.center.y;
                self.labels.push((text.galley.text().parse().unwrap(), y));
            }
        }
        leftover
    }

    fn y(&self, number: i32) -> f32 {
        self.labels.iter().find(|(v, _)| *v == number).unwrap().1
    }

    fn idle(&mut self, frames: usize) {
        for _ in 0..frames {
            self.frame(vec![]);
        }
    }

    fn down(&mut self, pos: Pos2) {
        self.frame(vec![Event::PointerMoved(pos), button(pos, true)]);
    }

    fn drag(&mut self, pixels: f32) -> Pos2 {
        self.down(self.center);
        let pos = self.center + vec2(0., pixels);
        self.frame(vec![Event::PointerMoved(pos)]);
        pos
    }

    fn flick(&mut self, pixels: f32) {
        let pos = self.drag(pixels);
        self.frame(vec![button(pos, false)]);
        assert_eq!(self.changes.last(), Some(&self.value));
    }

    fn wheel(&mut self, pixels: f32, packets: usize) -> f32 {
        // Trackpad packets under 8pt reach smooth_scroll_delta without an
        // additional smoothing tail, including when batched by a backend.
        let mut events = vec![Event::PointerMoved(self.center)];
        events.extend((0..packets).map(|_| Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(0., pixels),
            modifiers: Modifiers::NONE,
        }));
        self.frame(events)
    }

    fn assert_rest(&mut self, value: i32, changes: &[i32]) {
        self.idle(100);
        assert_eq!(self.changes, changes);
        assert_eq!(self.value, value);
        assert!(
            self.y(value).abs() < 0.01,
            "still displaced: {:?}",
            self.labels
        );
    }
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    }
}

fn touch(phase: egui::TouchPhase, pos: Pos2) -> Event {
    Event::Touch {
        device_id: egui::TouchDeviceId(1),
        id: egui::TouchId(2),
        phase,
        pos,
        force: None,
    }
}

#[test]
fn drag_only_mouse_press_neither_selects_a_row_nor_stops_a_fling() {
    let mut s = Scene::new(5);
    s.drag_only = true;
    let below = s.center + vec2(0., s.pitch);
    s.down(below);
    s.idle(1);
    s.frame(vec![button(below, false)]);
    let above = s.center - vec2(0., s.pitch);
    s.frame(vec![
        Event::PointerMoved(above),
        button(above, true),
        button(above, false),
    ]);
    s.assert_rest(5, &[]);
    assert_eq!(s.ticks, 0);

    s.flick(-16.);
    s.down(below);
    s.idle(3);
    s.frame(vec![button(below, false)]);
    s.assert_rest(8, &[8]);
    assert_eq!(s.ticks, 3);
}

#[test]
fn a_touch_tap_does_not_select_the_adjacent_row_or_catch_a_fling() {
    for (fling, batched) in [(false, false), (false, true), (true, false)] {
        let mut s = Scene::new(5);
        if fling {
            s.flick(-16.);
        }
        let at = s.center - vec2(0., s.pitch);
        let mut events = vec![
            touch(egui::TouchPhase::Start, at),
            Event::PointerMoved(at),
            button(at, true),
        ];
        if !batched {
            s.frame(std::mem::take(&mut events));
            s.idle(3);
        }
        events.extend([
            touch(egui::TouchPhase::End, at),
            button(at, false),
            Event::PointerGone,
        ]);
        s.frame(events);
        if fling {
            s.assert_rest(8, &[8]);
            assert_eq!(s.ticks, 3);
        } else {
            s.assert_rest(5, &[]);
            assert_eq!(s.ticks, 0);
            s.down(at);
            s.frame(vec![button(at, false)]);
            s.assert_rest(4, &[4]);
        }
    }
}

#[test]
fn cancelling_a_touch_before_drag_capture_preserves_the_previous_fling() {
    for x in [0., 180.] {
        let mut s = Scene::new(5);
        s.flick(-16.);
        // Try the same wheel, then the space occupied by a neighboring column.
        let at = s.center + vec2(x, 0.);
        s.frame(vec![
            touch(egui::TouchPhase::Start, at),
            Event::PointerMoved(at),
            button(at, true),
        ]);
        s.frame(vec![touch(egui::TouchPhase::Cancel, at)]);
        s.frame(vec![button(at, false), Event::PointerGone]);
        assert_eq!(s.changes, [8]);
        s.assert_rest(8, &[8]);
        assert_eq!(s.ticks, 3);
    }
}

#[test]
fn touch_drag_reports_each_row_after_a_short_hold() {
    let mut s = Scene::new(5);
    let at = s.center;
    let end = at - vec2(0., s.pitch);
    s.frame(vec![
        touch(egui::TouchPhase::Start, at),
        Event::PointerMoved(at),
        button(at, true),
    ]);
    s.idle(3);
    s.frame(vec![
        touch(egui::TouchPhase::Move, end),
        Event::PointerMoved(end),
    ]);
    s.idle(12);
    assert_eq!(s.ticks, 1);
    assert_eq!(s.changes, [6]);
    s.frame(vec![
        touch(egui::TouchPhase::End, end),
        button(end, false),
        Event::PointerGone,
    ]);
    s.assert_rest(6, &[6]);
    assert_eq!(s.ticks, 1);
}

#[test]
fn leaving_a_dragged_wheel_keeps_keyboard_focus_without_a_pointer_outline() {
    let mut s = Scene::new(5);
    s.drag_only = true;
    let end = s.drag(-s.pitch);
    s.idle(12);
    s.frame(vec![button(end, false), Event::PointerGone]);
    s.idle(1);
    assert_eq!(s.value, 6);
    assert!(!s.focus_ring);
    s.frame(vec![Event::Key {
        key: Key::Home,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    assert_eq!(s.value, 0);
    assert!(s.focus_ring);
}

#[test]
fn catching_a_fling_keeps_the_visible_fraction_and_reports_the_caught_row() {
    let mut s = Scene::new(5);
    s.flick(-16.);
    assert!((s.y(5) + 16.).abs() < 0.01);
    let pos = s.drag(-12.);
    assert!((s.y(6) - 12.).abs() < 0.01);
    s.idle(12);
    s.frame(vec![button(pos, false)]);
    assert_eq!(s.changes, [8, 5, 6]);
    s.assert_rest(6, &[8, 5, 6]);
}

#[test]
fn reversing_the_wheel_at_a_bound_cancels_the_fling_then_hands_off() {
    let mut s = Scene::new(10);
    s.flick(16.);
    assert!((s.y(10) - 16.).abs() < 0.01);
    assert_eq!(s.wheel(-5., 8), 0.);
    assert_eq!(s.wheel(-5., 8), -40.);
    s.assert_rest(10, &[7, 10]);
}

#[test]
fn rolling_while_holding_an_interrupted_fling_does_not_commit_a_second_click_on_release() {
    for fling in [true, false] {
        let mut s = Scene::new(5);
        if fling {
            s.flick(-16.);
        }
        s.down(s.center);
        assert_eq!(s.wheel(-5., 8), 0.);
        let expected: &[i32] = if fling { &[8, 5, 6] } else { &[6] };
        assert_eq!(s.changes, expected);
        s.frame(vec![button(s.center, false)]);
        s.assert_rest(6, expected);
    }
}

#[test]
fn fractional_trackpad_packets_do_not_restart_an_existing_snap() {
    for (start, wrap, target) in [(5, false, 6), (10, true, 0)] {
        let mut s = Scene::new(start);
        s.wrap = wrap;
        s.idle(1);
        s.wheel(-5., 8);
        assert_eq!(s.changes, [target]);
        assert!((s.y(target) - s.pitch).abs() < 0.01);
        for _ in 0..3 {
            s.wheel(-0.25, 1);
        }
        // After 50 ms the original spring is at (1 + 1) / e.
        assert!((s.y(target) - s.pitch * 2. / std::f32::consts::E).abs() < 0.01);
        for _ in 3..20 {
            s.wheel(-0.25, 1);
        }
        assert!(s.y(target).abs() < 0.01);
        assert_eq!(s.changes, [target]);
        assert_eq!(s.ticks, 0);
    }
}

#[test]
fn a_half_row_commits_before_release_and_uses_the_float_spring_threshold() {
    for (start, wrap, target) in [(5, false, 6), (10, true, 0)] {
        let mut s = Scene::new(start);
        s.wrap = wrap;
        s.idle(1);
        let end = s.drag(-s.pitch / 2.);
        assert_eq!(s.changes, [target]);
        s.idle(12);
        s.frame(vec![button(end, false)]);
        // Even a stationary lift runs the zero-distance decay first.
        // The spring starts on the next frame, still at half a row.
        assert!((s.y(target) - s.pitch * 0.5).abs() < 0.01);
        s.idle(1);
        assert!((s.y(target) - s.pitch * 0.5).abs() < 0.01);
        // The same 292 ms threshold falls 18 frames after spring start.
        s.idle(17);
        assert_eq!(s.changes, [target]);
        assert!(s.y(target) > 0.);
        s.idle(1);
        assert_eq!(s.changes, [target]);
        assert!(s.y(target).abs() < 0.01);
        s.assert_rest(target, &[target]);
        assert_eq!(s.ticks, 1);
    }
}

#[test]
fn moving_between_time_columns_does_not_transfer_a_wheel_tail() {
    let ctx = Context::default();
    let mut values = [16, 30];
    let mut draw = |events| {
        let mut centers = [Pos2::ZERO; 2];
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(360., 480.))),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        for (i, hi) in [23, 59].into_iter().enumerate() {
                            centers[i] = ui
                                .add(
                                    NumberPicker::new(&mut values[i], 0..=hi)
                                        .width(140.)
                                        .item_height(40.)
                                        .wrap_around(true)
                                        .click_to_select(false),
                                )
                                .rect
                                .center();
                        }
                    });
                });
            },
        );
        (values, centers)
    };
    let (_, [hour, minute]) = draw(vec![]);
    for (from, to, expected) in [(hour, minute, [17, 30]), (minute, hour, [17, 31])] {
        draw(vec![
            Event::PointerMoved(from),
            Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: vec2(0., -40.),
                modifiers: Modifiers::NONE,
            },
        ]);
        draw(vec![Event::PointerMoved(to)]);
        for _ in 0..20 {
            draw(vec![]);
        }
        assert_eq!(draw(vec![]).0, expected);
    }
}

#[test]
fn a_smoothed_wheel_tail_is_not_a_new_wheel_gesture_during_a_tap() {
    let mut s = Scene::new(5);
    s.wheel(-40., 1);
    s.idle(3);
    assert_eq!(s.changes, [6]);
    let pos = s.center + vec2(0., s.y(5));
    s.down(pos);
    s.frame(vec![button(pos, false)]);
    s.assert_rest(5, &[6, 5]);
}

#[test]
fn losing_a_hold_during_a_fling_retains_the_caught_row() {
    let mut s = Scene::new(5);
    s.flick(-48.);
    assert!((s.y(6) + 8.).abs() < 0.01);
    s.down(s.center);
    let outside = s.center + vec2(240., 0.);
    s.frame(vec![Event::PointerMoved(outside), button(outside, false)]);
    assert_eq!(s.changes, [6, 10, 6]);
    s.assert_rest(6, &[6, 10, 6]);
}

#[test]
fn changing_month_drops_the_day_preview_and_clamps_the_bound_only_once() {
    // A leap February followed by a non-leap year, then a longer month.
    // Each new range must invalidate the pending motion in the same UI slot.
    let mut s = Scene::new(5);
    s.value = 31;
    s.range = 1..=31;
    s.idle(1);
    let pos = s.drag(48.);
    s.idle(12);
    s.frame(vec![button(pos, false)]);
    assert_eq!(s.changes, [30]);
    assert!((s.y(30) - 8.).abs() < 0.01);
    s.range = 1..=29;
    s.idle(1);
    assert_eq!(s.value, 29);
    assert!(s.y(29).abs() < 0.01);
    let end = s.drag(12.);
    s.range = 1..=28;
    s.idle(1);
    s.frame(vec![button(end, false)]);
    s.range = 1..=31;
    s.assert_rest(28, &[30, 29, 28]);
}

#[test]
fn closing_a_minute_picker_keeps_the_target_and_discards_the_animation() {
    use egui::cache::CacheTrait;
    let mut s = Scene::new(5);
    s.value = 59;
    s.range = 0..=59;
    s.wrap = true;
    s.idle(1);
    let cached = |ctx: &Context| ctx.memory_mut(|m| m.caches.cache::<Wheels>().len());
    assert_eq!(cached(&s.ctx), 0);
    s.flick(-48.);
    assert!((s.y(0) + 8.).abs() < 0.01);
    assert_eq!(cached(&s.ctx), 1);
    let _ = s.ctx.run(RawInput::default(), |_| {});
    assert_eq!(cached(&s.ctx), 0);
    s.assert_rest(9, &[0, 9]);
    assert_eq!(s.ticks, 1);
}

#[test]
fn clipping_a_fling_or_spring_retires_the_preview_and_stops_repainting() {
    for fling in [true, false] {
        let mut s = Scene::new(5);
        let target = if fling {
            s.flick(-16.);
            8
        } else {
            s.wheel(-5., 8);
            6
        };
        s.idle(3);
        assert_eq!(s.changes, [target]);
        assert!(s.y(6).abs() > 0.01);
        assert!(s.ctx.has_requested_repaint());

        // Keep presenting the same widget. egui grants one extra frame
        // after the last immediate repaint request, even without input.
        s.clipped = true;
        s.idle(2);
        assert!(s.labels.is_empty());
        assert!(
            !s.ctx.has_requested_repaint(),
            "{:?}",
            s.ctx.repaint_causes()
        );

        // Neither motion would have finished in this time on screen.
        s.clipped = false;
        s.idle(1);
        assert_eq!(s.value, target);
        assert!(s.y(target).abs() < 0.01);
        s.assert_rest(target, &[target]);
    }
}

#[test]
fn a_pending_press_on_a_clipped_fling_cannot_drive_repaints() {
    let mut s = Scene::new(5);
    s.drag_only = true;
    s.flick(-16.);
    s.down(s.center);
    // With no movement past slop the press has not caught the fling.
    assert_eq!(s.changes, [8]);
    s.clipped = true;
    s.idle(2);
    assert!(s.labels.is_empty());
    assert!(
        !s.ctx.has_requested_repaint(),
        "{:?}",
        s.ctx.repaint_causes()
    );
    s.frame(vec![button(s.center, false), Event::PointerGone]);
    s.clipped = false;
    s.idle(1);
    assert!(s.y(8).abs() < 0.01);
    assert_eq!(s.changes, [8]);
}

#[test]
fn a_captured_drag_keeps_its_fraction_when_clipped_and_released_outside() {
    let mut s = Scene::new(5);
    let end = s.drag(-16.);
    assert!(s.changes.is_empty());
    s.clipped = true;
    s.idle(2);
    // Neither move crosses half a 40-point row on its own. Only the
    // captured drag can combine them after leaving the wheel horizontally.
    let outside = end + vec2(220., -8.);
    s.frame(vec![Event::PointerMoved(outside)]);
    assert!(s.labels.is_empty());
    assert_eq!(s.changes, [6]);
    s.idle(12);
    s.frame(vec![button(outside, false), Event::PointerGone]);
    s.clipped = false;
    s.idle(1);
    assert!(s.y(6).abs() < 0.01);
    s.assert_rest(6, &[6]);
}

#[test]
fn changing_the_bound_value_during_a_drag_or_fling_discards_the_old_preview() {
    for released in [true, false] {
        let mut s = Scene::new(5);
        let end = s.drag(-48.);
        if released {
            s.frame(vec![button(end, false)]);
        }
        s.value = 3;
        s.frame(vec![Event::PointerMoved(end - vec2(0., 20.))]);
        if !released {
            s.frame(vec![button(end, false)]);
        }
        s.assert_rest(3, if released { &[6, 10] } else { &[6] });
        assert_eq!(s.ticks, 1);
    }
}

#[test]
fn an_external_override_during_a_focused_fling_announces_the_new_bound_value_once() {
    let mut s = Scene::new(5);
    s.range = i32::MIN..=i32::MAX;
    s.width = 320.; // Leave room for the sign and all ten digits.
    s.wrap = true;
    s.value = i32::MAX - 1;
    s.idle(1);
    s.flick(-16.);
    let target = s.value;
    assert!(target < 0, "fling should cross the upper bound");
    assert_ne!(s.y(i32::MAX - 1), 0.);
    let ticks = s.ticks;
    let replacement = i32::MIN + 32;
    s.value = replacement;
    s.frame(vec![]);
    assert!(s.y(replacement).abs() < 0.01);
    let info = s.info.as_ref().expect("replacement on focused wheel");
    assert_eq!(info.value, Some(f64::from(replacement)));
    assert_eq!(
        info.label,
        Some(format!("{replacement}, {} - {}", i32::MIN, i32::MAX))
    );
    assert_eq!(s.changes, [target]);
    assert_eq!(s.ticks, ticks);
    s.frame(vec![]);
    assert!(s.info.is_none());
}

#[test]
fn tapping_visible_animated_rows_uses_the_painted_displacement_even_at_the_clip_edge() {
    for (initial, delta, target) in [(6, -5., 6), (6, -5., 5), (6, -5., 3), (4, 5., 7)] {
        let mut s = Scene::new(5);
        s.wheel(delta, 8);
        s.idle(3);
        assert!((26.0..34.).contains(&s.y(initial).abs()));
        let pos = s.center + vec2(0., s.y(target));
        s.down(pos);
        s.frame(vec![button(pos, false)]);
        let mut expected = vec![initial];
        if target != initial {
            expected.push(target);
        }
        s.assert_rest(target, &expected);
    }
}

#[test]
fn moving_and_releasing_in_one_packet_after_a_hold_cannot_freeze_a_snap() {
    let mut s = Scene::new(5);
    s.wheel(-5., 8);
    s.idle(3);
    assert!(s.y(6) > 20.);
    s.down(s.center);
    let outside = s.center + vec2(240., 0.);
    s.frame(vec![Event::PointerMoved(outside), button(outside, false)]);
    s.assert_rest(6, &[6]);
}

#[test]
fn coalesced_vertical_move_and_release_preserve_the_final_drag_delta() {
    for (start, pixels, target) in [(9, -48., 10), (1, 48., 0)] {
        let mut s = Scene::new(start);
        s.down(s.center);
        let end = s.center + vec2(0., pixels);
        // No intermediate frame marked the picker as dragged.
        s.frame(vec![Event::PointerMoved(end), button(end, false)]);
        s.assert_rest(target, &[target]);
    }
}

#[test]
fn each_coalesced_move_clamps_before_reversing_or_wrapping() {
    for remeasure in [false, true] {
        for (start, sign, expected) in [(0, 1., 1), (10, -1., 9)] {
            let mut s = Scene::new(start);
            s.remeasure = remeasure;
            s.pitch = 42.;
            s.idle(1);
            s.down(s.center);
            let end = s.center + vec2(0., sign * s.pitch);
            s.frame(vec![
                Event::PointerMoved(s.center + vec2(0., 2. * sign * s.pitch)),
                Event::PointerMoved(end),
            ]);
            assert_eq!(s.changes, [expected]);
            assert!(s.y(expected).abs() < 0.01);
            assert_eq!(s.ticks, 1);
            s.idle(12);
            s.frame(vec![button(end, false)]);
            s.assert_rest(expected, &[expected]);
            assert_eq!(s.ticks, 1);
        }
        let mut s = Scene::new(10);
        s.remeasure = remeasure;
        s.wrap = true;
        s.idle(1);
        s.down(s.center);
        let row = vec2(0., s.pitch);
        // The effective index changes 10 -> 0 -> 1 -> 10 in one packet.
        s.frame(vec![
            Event::PointerMoved(s.center - row),
            Event::PointerMoved(s.center - row * 2.),
            Event::PointerMoved(s.center),
        ]);
        assert_eq!(s.ticks, 3);
        s.idle(12);
        s.frame(vec![button(s.center, false)]);
        s.assert_rest(10, &[]);
        assert_eq!(s.ticks, 3);
    }
}

#[test]
fn braking_drag_uses_the_final_move_tangent_and_commits_at_release() {
    // NumberPicker at 60 Hz and 1.75 px/point. DOWN is at 116 ms, then an
    // idle frame and five MOVE events at 150, 166, 183, 200 and 216 ms.
    // The last MOVE repeats the coordinate. UP at 233 ms adds no sample.
    let density = 1.75;
    for step in [-1, 1] {
        let mut s = Scene::new(5);
        s.drag_only = true;
        s.ctx.set_pixels_per_point(density);
        s.pitch = 42.;
        s.idle(5);
        assert_eq!(s.ctx.pixels_per_point(), density);
        s.down(s.center);
        s.idle(1);
        let mut end = s.center;
        for pixels in [22., 47., 72., 77., 77.] {
            end = s.center - vec2(0., step as f32 * pixels / density);
            s.frame(vec![Event::PointerMoved(end)]);
        }
        s.frame(vec![button(end, false)]);
        // With no active header the only repeated sample comes from a
        // row replacement at 47 px. This is the measured Desktop result
        // after the header settles, not a fit to the six raw inputs.
        let speed = 533.610_2_f32;
        for (frames, elapsed) in [(3, 0.05_f32), (6, 0.15)] {
            s.idle(frames);
            let coast = speed * (1. - (-8.4 * elapsed).exp()) / 8.4;
            let painted = s.y(5 + step) * density * step as f32;
            // The first drag delta excludes the mouse slop in px.
            let expected = s.pitch * density - (77. - 0.125) - coast;
            assert!((painted - expected).abs() < 0.02, "{painted} vs {expected}");
            assert_eq!(s.changes, [5 + step, 5 + 2 * step]);
        }
        let target = 5 + 2 * step;
        // The 510 ms decay finishes 31 frames after UP. The first
        // spring frame preserves that residual before the 50 ms sample.
        s.idle(22);
        let rest = s.y(target);
        assert!(rest.abs() > 1.);
        s.idle(1);
        assert!((s.y(target) - rest).abs() < 0.01);
        s.idle(3);
        assert!((s.y(target) - rest * 2. / std::f32::consts::E).abs() < 0.01);
        s.idle(13);
        assert_eq!(s.changes, [5 + step, target]);
        assert!(s.y(target).abs() < 0.01);
    }
}

#[test]
fn hover_motion_after_pointer_up_does_not_change_release_velocity() {
    for (pixels, idle, target, ticks) in [(-16., 0, 8, 3), (-40., 12, 6, 1)] {
        let mut s = Scene::new(5);
        let end = s.drag(pixels);
        s.idle(idle);
        s.frame(vec![
            button(end, false),
            Event::PointerMoved(s.center + vec2(0., 88.)),
        ]);
        s.assert_rest(target, &[target]);
        assert_eq!(s.ticks, ticks);
    }
}

#[test]
fn a_horizontal_swipe_cannot_become_a_vertical_fling() {
    let mut s = Scene::new(5);
    s.down(s.center);
    let side = s.center + vec2(48., -8.);
    let end = side - vec2(0., 40.);
    s.frame(vec![Event::PointerMoved(side)]);
    s.frame(vec![Event::PointerMoved(end)]);
    assert!(s.y(5).abs() < 0.01);
    s.frame(vec![button(end, false)]);
    s.assert_rest(5, &[]);
}

#[test]
fn selecting_another_row_then_returning_fires_both_changes() {
    let mut s = Scene::new(5);
    s.drag(-45.);
    assert_eq!(s.ticks, 1);
    assert!((s.y(6) + 5.).abs() < 0.01);
    s.frame(vec![Event::PointerMoved(s.center)]);
    assert_eq!(s.ticks, 2);
    s.idle(12);
    s.frame(vec![button(s.center, false)]);
    s.assert_rest(5, &[6, 5]);
    assert_eq!(s.ticks, 2);
}

#[test]
fn drag_feedback_follows_the_nearest_row_after_clamping_or_wrapping() {
    for wrap in [false, true] {
        let mut s = Scene::new(10);
        s.wrap = wrap;
        s.idle(1);
        s.drag(-19.);
        assert_eq!(s.ticks, 0);
        let end = s.center - vec2(0., s.pitch * 0.5);
        s.frame(vec![Event::PointerMoved(end)]);
        let count = usize::from(wrap);
        assert_eq!(s.ticks, count);
        assert_eq!(s.changes.len(), count);
        s.idle(12);
        s.frame(vec![button(end, false)]);
        s.idle(100);
        assert_eq!(s.value, if wrap { 0 } else { 10 });
        assert_eq!(s.ticks, count);
    }
}

#[test]
fn a_free_fling_commits_once_on_release_and_stays_settled() {
    let mut s = Scene::new(5);
    s.flick(-16.);
    assert_eq!(s.ticks, 0);
    s.idle(8);
    assert_eq!(s.changes, [8]);
    assert!(s.ticks > 0);
    assert!(s.y(6) < 0.);
    s.assert_rest(8, &[8]);
    assert_eq!(s.ticks, 3);
}

#[test]
fn fling_reaches_the_actual_edge_even_when_the_nearest_row_is_already_the_last() {
    for (start, pixels, target) in [(9, -24., 10), (1, 24., 0)] {
        let mut s = Scene::new(start);
        s.flick(pixels);
        assert!((s.y(target).abs() - 16.).abs() < 0.01);
        // At 18 rows/s the remaining 0.4 rows fit in two 60 Hz decay frames.
        s.idle(2);
        assert!(s.y(target).abs() < 0.01);
        assert_eq!(s.changes, [target]);
        s.assert_rest(target, &[target]);
    }
}

#[test]
fn slow_release_can_still_coast_past_half_a_row() {
    for (sign, target) in [(-1., 6), (1., 4)] {
        let mut s = Scene::new(5);
        let end = s.drag(sign * 17.) + vec2(0., sign * 2.);
        s.idle(12);
        s.frame(vec![Event::PointerMoved(end - vec2(0., sign))]);
        s.frame(vec![Event::PointerMoved(end)]);
        s.frame(vec![button(end, false)]);
        assert_eq!(s.changes, [target]);
        s.assert_rest(target, &[target]);
    }
}

#[test]
fn focus_reports_the_current_selection_before_release() {
    let mut s = Scene::new(5);
    let pos = s.drag(-40.);
    assert!(s.y(6).abs() < 0.01);
    let info = s.info.as_ref().unwrap();
    assert_eq!(info.value, Some(6.));
    assert_eq!(info.label.as_deref(), Some("6, 0 - 10"));
    s.idle(12);
    s.frame(vec![button(pos, false)]);
    assert_eq!(s.changes, [6]);
    assert!(s.info.is_none(), "release repeated the accessibility event");
    s.frame(vec![Event::Key {
        key: Key::ArrowDown,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    let info = s.info.as_ref().unwrap();
    assert_eq!(info.value, Some(7.));
    assert_eq!(info.label.as_deref(), Some("7, 0 - 10"));
}

#[test]
fn a_second_layout_pass_does_not_replay_a_drag_a_wheel_packet_or_a_click() {
    let mut s = Scene::new(5);
    s.remeasure = true;
    let pos = s.drag(-28.);
    assert_eq!(s.ticks, 1);
    assert!((s.y(6) - 12.).abs() < 0.01);
    s.idle(12);
    s.frame(vec![button(pos, false)]);
    s.assert_rest(6, &[6]);
    s.wheel(-5., 8);
    s.assert_rest(7, &[6, 7]);
    let pos = s.center - vec2(0., s.pitch);
    s.frame(vec![
        Event::PointerMoved(pos),
        button(pos, true),
        button(pos, false),
    ]);
    s.assert_rest(6, &[6, 7, 6]);
    assert_eq!(s.ticks, 1);
}

#[test]
fn trackpad_packets_share_one_half_row_tie_and_commit_only_the_next_increment() {
    for batched in [true, false] {
        let mut s = Scene::new(5);
        s.pitch = 42.;
        s.idle(1);
        if batched {
            s.wheel(7., 3);
        } else {
            for _ in 0..3 {
                s.wheel(7., 1);
            }
        }
        assert!(s.changes.is_empty());
        s.wheel(1., 1);
        s.assert_rest(4, &[4]);
    }
}

#[test]
fn one_point_packets_keep_exact_half_row_ties_at_both_wrap_boundaries() {
    for (start, pitch, sign, half_value, next) in [(0, 42., 1., 0, 10), (10, 38., -1., 0, 0)] {
        for batched in [false, true] {
            let mut s = Scene::new(start);
            s.pitch = pitch;
            s.wrap = true;
            s.idle(1);
            let half = pitch as usize / 2;
            if batched {
                s.wheel(sign, half);
            } else {
                for _ in 0..half {
                    s.wheel(sign, 1);
                }
            }
            assert_eq!(s.value, half_value);
            s.wheel(sign, 1);
            s.assert_rest(next, &[next]);
            assert_eq!(s.ticks, 0);
        }
        let mut s = Scene::new(start);
        s.pitch = pitch;
        s.wrap = true;
        s.idle(1);
        s.down(s.center);
        let mut pos = s.center;
        for _ in 0..pitch as usize / 2 {
            pos.y += sign;
            s.frame(vec![Event::PointerMoved(pos)]);
        }
        assert_eq!(s.ticks, usize::from(half_value != start));
        pos.y += sign;
        s.frame(vec![Event::PointerMoved(pos)]);
        s.idle(12);
        s.frame(vec![button(pos, false)]);
        s.assert_rest(next, &[next]);
        assert_eq!(s.ticks, 1);
    }
}

#[test]
fn interrupted_drags_never_restart_on_stale_movement_or_release() {
    for interruption in ["touch", "focus", "refocus", "escape", "disabled", "stolen"] {
        let mut s = Scene::new(5);
        let pos = if interruption == "touch" {
            let start = s.center;
            let end = start - vec2(0., 48.);
            s.frame(vec![
                touch(egui::TouchPhase::Start, start),
                Event::PointerMoved(start),
                button(start, true),
            ]);
            s.frame(vec![
                touch(egui::TouchPhase::Move, end),
                Event::PointerMoved(end),
            ]);
            end
        } else {
            s.drag(-48.)
        };
        let events = match interruption {
            "touch" => vec![touch(egui::TouchPhase::Cancel, pos)],
            "focus" => {
                s.focused = false;
                vec![Event::WindowFocused(false)]
            }
            "refocus" => vec![Event::WindowFocused(false), Event::WindowFocused(true)],
            "escape" => vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            "disabled" => {
                s.enabled = false;
                vec![]
            }
            "stolen" => {
                s.ctx.stop_dragging();
                vec![]
            }
            _ => unreachable!(),
        };
        s.frame(events);
        s.enabled = true;
        s.focused = true;
        let end = pos - vec2(0., 8.);
        s.frame(vec![Event::PointerMoved(end)]);
        s.frame(vec![button(end, false)]);
        s.idle(100);
        assert_eq!(s.changes, [6], "{interruption}");
        assert_eq!(s.value, 6);
        assert!(s.y(6).abs() < 0.01);
        let next = s.center + vec2(0., s.pitch);
        s.down(next);
        s.frame(vec![button(next, false)]);
        s.assert_rest(7, &[6, 7]);
    }
}

#[test]
fn layout_moves_track_the_real_header_and_the_newly_visible_rows() {
    // c27bc93 Compose Desktop. Replay the same mouse drag while the
    // transparent compact title is aligning, then after it settles. A
    // layout refresh repeats the last timestamp and changes LSQ weights.
    for (start, last_y, expected) in [(18, 485., 22), (39, 485., 21), (18, 529., 18)] {
        let ctx = Context::default();
        crate::Colors::fixed(false).apply(&ctx);
        let mut minute = 30;
        let point = |y| egui::pos2(532., y) / 1.75;
        for frame in 0..=start + 6 {
            let events = match frame - start {
                -1 => vec![Event::PointerMoved(point(277.))],
                0 => vec![button(point(277.), true)],
                2 => vec![Event::PointerMoved(point(333.))],
                3 => vec![Event::PointerMoved(point(396.))],
                4 => vec![Event::PointerMoved(point(462.))],
                5 => vec![Event::PointerMoved(point(last_y))],
                6 => vec![button(point(last_y), false)],
                _ => vec![],
            };
            let mut raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(720., 1563.) / 1.75)),
                time: Some(f64::from(frame) / 60.),
                events,
                ..Default::default()
            };
            raw.viewports
                .get_mut(&raw.viewport_id)
                .unwrap()
                .native_pixels_per_point = Some(1.75);
            let _ = ctx.run(raw, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let view = ui.max_rect();
                    ui.add_space(120.);
                    let response = ui.add(
                        NumberPicker::new(&mut minute, 0..=59)
                            .wrap_around(true)
                            .click_to_select(false),
                    );
                    assert!(response.rect.contains(point(277.)));
                    let mut header =
                        ui.new_child(egui::UiBuilder::new().id_salt("header").max_rect(view));
                    crate::GlassTopAppBar::new("NumberPicker").show(&mut header, |_| {}, |_| {});
                });
            });
        }
        assert_eq!(minute, expected, "press at {start}, last y={last_y}");
    }
}

#[test]
fn late_regrab_reflows_the_committed_label_before_the_next_row_change() {
    // Two real mouse drags, including MOVE events at repeated coordinates.
    // The compact title has stopped by the second DOWN. At the catch the
    // wheel still shows 17, but the previous prediction was 18.
    let ctx = Context::default();
    crate::Colors::fixed(false).apply(&ctx);
    let point = |y| egui::pos2(188., y) / 1.75;
    let mut hour = 16;
    for frame in 0..=47 {
        let moved = |y| vec![Event::PointerMoved(point(y))];
        let events = match frame {
            30 => moved(485.),
            31 => vec![button(point(485.), true)],
            33 => moved(463.),
            34 => moved(438.),
            35 => moved(413.),
            36 | 37 => moved(408.),
            38 => vec![button(point(408.), false)],
            39 => moved(335.),
            40 => vec![button(point(335.), true)],
            42 => moved(357.),
            43 => moved(382.),
            44 => moved(407.),
            45 | 46 => moved(412.),
            47 => vec![button(point(412.), false)],
            _ => vec![],
        };
        let mut raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(720., 1563.) / 1.75)),
            time: Some(f64::from(frame) / 60.),
            events,
            ..Default::default()
        };
        raw.viewports
            .get_mut(&raw.viewport_id)
            .unwrap()
            .native_pixels_per_point = Some(1.75);
        let _ = ctx.run(raw, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let view = ui.max_rect();
                ui.add_space(120.);
                let response = ui.add(
                    NumberPicker::new(&mut hour, 0..=23)
                        .wrap_around(true)
                        .click_to_select(false),
                );
                assert!(response.rect.contains(point(485.)));
                assert!(response.rect.contains(point(335.)));
                ui.label(format!("Selected {hour:02}∶30"));
                let mut header =
                    ui.new_child(egui::UiBuilder::new().id_salt("header").max_rect(view));
                crate::GlassTopAppBar::new("NumberPicker").show(&mut header, |_| {}, |_| {});
            });
        });
        match frame {
            38..=41 => assert_eq!(hour, 18),
            42 | 43 => assert_eq!(hour, 17),
            44..=46 => assert_eq!(hour, 16),
            47 => assert_eq!(hour, 15),
            _ => {}
        }
    }
}

#[test]
fn half_row_ties_preserve_touch_and_clickable_mouse_displacement() {
    use egui::TouchPhase;
    for (finger, drag_only, crosses) in [
        (false, false, true),
        (false, true, false),
        (true, false, true),
        (true, true, true),
    ] {
        let mut s = Scene::new(5);
        s.drag_only = drag_only;
        s.remeasure = true;
        let from = s.center;
        let to = from - vec2(0., s.pitch * 0.5);
        let mut down = vec![Event::PointerMoved(from), button(from, true)];
        let mut movement = vec![Event::PointerMoved(to)];
        let mut up = vec![button(to, false)];
        if finger {
            down.insert(0, touch(TouchPhase::Start, from));
            movement.insert(0, touch(TouchPhase::Move, to));
            up.insert(0, touch(TouchPhase::End, to));
            up.push(Event::PointerGone);
        }
        s.frame(down);
        s.frame(movement);
        assert_eq!(s.value, if crosses { 6 } else { 5 });
        assert_eq!(s.ticks, usize::from(crosses));
        s.idle(3); // Expire velocity so the lift only settles the fraction.
        s.frame(up);
        if crosses {
            s.assert_rest(6, &[6]);
        } else {
            s.assert_rest(5, &[]);
        }
    }
}

#[test]
fn picker_layout_refresh_is_mouse_only_and_once_per_frame() {
    use egui::TouchPhase;
    // Five distinct picker-both samples. Row replacements alone repeat
    // the three intermediate moves. Continuous layout also repeats the
    // press over two frames and the final move, but never adds a second
    // refresh on a discarded pass. Touch always uses the five raw samples.
    for (finger, header, expected_speed, expected_value) in [
        (false, false, 5_094.393_f32, 18),
        (false, true, 4_993.148, 18),
        (true, false, 4_984.187, 19),
        (true, true, 4_984.187, 19),
    ] {
        for clickable in [false, true] {
            for retry in [false, true] {
                let ctx = Context::default();
                crate::Colors::fixed(false).apply(&ctx);
                let mut minute = 30;
                let point = |y| egui::pos2(532., y) / 1.75;
                for frame in 16..=24 {
                    let mut events = vec![];
                    match frame {
                        18 => {
                            let pos = point(277.);
                            if finger {
                                events.push(touch(TouchPhase::Start, pos));
                            }
                            events.extend([Event::PointerMoved(pos), button(pos, true)]);
                        }
                        20..=23 => {
                            let pos = point([333., 396., 462., 529.][frame - 20]);
                            if finger {
                                events.push(touch(TouchPhase::Move, pos));
                            }
                            events.push(Event::PointerMoved(pos));
                        }
                        24 => {
                            let pos = point(529.);
                            if finger {
                                events.push(touch(TouchPhase::End, pos));
                            }
                            events.push(button(pos, false));
                            if finger {
                                events.push(Event::PointerGone);
                            }
                        }
                        _ => {}
                    }
                    let mut raw = RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            Pos2::ZERO,
                            vec2(720., 1563.) / 1.75,
                        )),
                        time: Some(frame as f64 / 60.),
                        events,
                        ..Default::default()
                    };
                    raw.viewports
                        .get_mut(&raw.viewport_id)
                        .unwrap()
                        .native_pixels_per_point = Some(1.75);
                    let out = ctx.run(raw, |ctx| {
                        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                            if header {
                                crate::controls::schedule_pointer_refresh(ui);
                            }
                            ui.add_space(120.);
                            ui.add(
                                NumberPicker::new(&mut minute, 0..=59)
                                    .wrap_around(true)
                                    .click_to_select(clickable),
                            );
                            if retry && ctx.current_pass_index() == 0 {
                                ctx.request_discard("Repeat the same timed pointer frame");
                            }
                        });
                    });
                    if retry {
                        assert_eq!(out.platform_output.num_completed_passes, 2);
                    }
                }
                // A duplicate refresh need not change the rounded value.
                // Check the endpoint derivative as well as the binding.
                let key = egui::Id::new(("miuix.number_picker.velocity", ctx.viewport_id()));
                let (_, _, tracker) = ctx
                    .data(|data| {
                        data.get_temp::<(egui::Id, Option<u64>, velocity::PickerVelocity)>(key)
                    })
                    .unwrap();
                assert_eq!(tracker.velocity_before_up(400), expected_speed);
                assert_eq!(minute, expected_value);
            }
        }
    }
}
