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
                    let before = self.value;
                    let mut picker = NumberPicker::new(&mut self.value, self.range.clone());
                    if self.drag_only {
                        picker = picker.click_to_select(false);
                    }
                    let response = ui.add_enabled(
                        self.enabled,
                        picker
                            .width(160.)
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
        assert!(self.changes.is_empty());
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
    s.assert_rest(7, &[7]);
    assert_eq!(s.ticks, 2);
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
            s.assert_rest(7, &[7]);
            assert_eq!(s.ticks, 2);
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
        assert!(s.changes.is_empty());
        s.assert_rest(7, &[7]);
        assert_eq!(s.ticks, 2);
    }
}

#[test]
fn touch_drag_still_previews_and_commits_after_a_short_hold() {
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
    assert!(s.changes.is_empty());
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
fn catching_a_fling_keeps_the_visible_fraction_without_an_intermediate_commit() {
    let mut s = Scene::new(5);
    s.flick(-16.);
    assert!((s.y(5) + 16.).abs() < 0.01);
    let pos = s.drag(-12.);
    assert!((s.y(6) - 12.).abs() < 0.01);
    s.idle(12);
    s.frame(vec![button(pos, false)]);
    assert!(s.changes.is_empty());
    s.assert_rest(6, &[6]);
}

#[test]
fn reversing_the_wheel_at_a_bound_cancels_the_fling_then_hands_off() {
    let mut s = Scene::new(10);
    s.flick(16.);
    assert!((s.y(10) - 16.).abs() < 0.01);
    assert_eq!(s.wheel(-5., 8), 0.);
    assert_eq!(s.wheel(-5., 8), -40.);
    s.assert_rest(10, &[]);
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
        assert_eq!(s.changes, [6]);
        s.frame(vec![button(s.center, false)]);
        s.assert_rest(6, &[6]);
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
fn a_half_row_release_commits_at_the_float_spring_threshold() {
    for (start, wrap, target) in [(5, false, 6), (10, true, 0)] {
        let mut s = Scene::new(start);
        s.wrap = wrap;
        s.idle(1);
        let end = s.drag(-s.pitch / 2.);
        s.idle(12);
        s.frame(vec![button(end, false)]);
        // A critically damped spring from 0.5 rows reaches 0.01 at
        // 292 ms. At 60 Hz the first settled frame is number 18.
        s.idle(17);
        assert!(s.changes.is_empty());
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
fn losing_a_hold_during_a_fling_settles_the_preview_before_committing() {
    let mut s = Scene::new(5);
    s.flick(-48.);
    assert!((s.y(6) + 8.).abs() < 0.01);
    s.down(s.center);
    let outside = s.center + vec2(240., 0.);
    s.frame(vec![Event::PointerMoved(outside), button(outside, false)]);
    assert!(s.changes.is_empty());
    s.assert_rest(6, &[6]);
}

#[test]
fn changing_month_drops_the_day_preview_and_clamps_the_bound_only_once() {
    // A leap February followed by a non-leap year, then a longer month.
    // Each new range must invalidate the pending motion in the same UI slot.
    let mut s = Scene::new(5);
    s.value = 31;
    s.range = 1..=31;
    s.idle(1);
    s.flick(48.);
    assert!((s.y(30) - 8.).abs() < 0.01);
    s.range = 1..=29;
    s.idle(1);
    assert_eq!(s.value, 29);
    assert!(s.y(29).abs() < 0.01);
    let end = s.drag(80.);
    s.range = 1..=28;
    s.idle(1);
    s.frame(vec![button(end, false)]);
    s.range = 1..=31;
    s.assert_rest(28, &[29, 28]);
}

#[test]
fn closing_a_minute_picker_drops_its_wrapping_fling_before_reopening() {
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
    s.assert_rest(59, &[]);
    assert_eq!(s.ticks, 1);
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
        s.assert_rest(3, &[]);
        assert_eq!(s.ticks, 1);
    }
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
            assert!(s.changes.is_empty());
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
fn braking_drag_uses_the_final_move_tangent_and_commits_after_snap() {
    // NumberPicker at 60 Hz and 1.75 px/point. DOWN is at 116 ms, then an
    // idle frame and five MOVE events at 150, 166, 183, 200 and 216 ms.
    // The last MOVE repeats the coordinate. UP at 233 ms adds no sample.
    let density = 1.75;
    for step in [-1, 1] {
        let mut s = Scene::new(5);
        s.drag_only = true;
        s.pitch = 42.;
        s.idle(5);
        s.down(s.center);
        s.idle(1);
        let mut end = s.center;
        for pixels in [22., 47., 72., 77., 77.] {
            end = s.center - vec2(0., step as f32 * pixels / density);
            s.frame(vec![Event::PointerMoved(end)]);
        }
        s.frame(vec![button(end, false)]);
        // Endpoint derivative of the quadratic fit to these six samples,
        // in px/s. The frame-window average here would be 770 px/s.
        let speed = 520.81445_f32;
        for (frames, elapsed) in [(3, 0.05_f32), (6, 0.15)] {
            s.idle(frames);
            let coast = speed * (1. - (-8.4 * elapsed).exp()) / 8.4;
            let painted = s.y(5 + step) * density * step as f32;
            assert!((painted - (s.pitch * density - 77. - coast)).abs() < 0.02);
            assert!(s.changes.is_empty());
        }
        s.idle(39);
        let target = 5 + 2 * step;
        assert_eq!(s.changes, [target]);
        assert!(s.y(target).abs() < 0.01);
    }
}

#[test]
fn hover_motion_after_pointer_up_does_not_change_release_velocity() {
    for (pixels, idle, target, ticks) in [(-16., 0, 7, 2), (-40., 12, 6, 1)] {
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
fn previewing_another_row_then_returning_does_not_fire_a_change() {
    let mut s = Scene::new(5);
    s.drag(-45.);
    assert_eq!(s.ticks, 1);
    assert!((s.y(6) + 5.).abs() < 0.01);
    s.frame(vec![Event::PointerMoved(s.center)]);
    assert_eq!(s.ticks, 2);
    s.idle(12);
    s.frame(vec![button(s.center, false)]);
    s.assert_rest(5, &[]);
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
        assert!(s.changes.is_empty());
        s.idle(12);
        s.frame(vec![button(end, false)]);
        s.idle(100);
        assert_eq!(s.value, if wrap { 0 } else { 10 });
        assert_eq!(s.ticks, count);
    }
}

#[test]
fn a_free_fling_commits_once_after_snap_and_stays_settled() {
    let mut s = Scene::new(5);
    s.flick(-16.);
    assert_eq!(s.ticks, 0);
    s.idle(8);
    assert!(s.changes.is_empty());
    assert!(s.ticks > 0);
    assert!(s.y(6) < 0.);
    s.assert_rest(7, &[7]);
    assert_eq!(s.ticks, 2);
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
        s.frame(vec![Event::PointerMoved(end)]);
        s.frame(vec![button(end, false)]);
        assert!(s.changes.is_empty());
        s.assert_rest(target, &[target]);
    }
}

#[test]
fn focus_reports_the_committed_value_until_the_drag_finishes() {
    let mut s = Scene::new(5);
    let pos = s.drag(-40.);
    assert!(s.y(6).abs() < 0.01);
    let info = s.info.as_ref().unwrap();
    assert_eq!(info.value, Some(5.));
    assert_eq!(info.label.as_deref(), Some("5, 0 - 10"));
    s.idle(12);
    s.frame(vec![button(pos, false)]);
    let info = s.info.as_ref().unwrap();
    assert_eq!(info.value, Some(6.));
    assert_eq!(info.label.as_deref(), Some("6, 0 - 10"));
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
        assert!(s.changes.is_empty(), "{interruption}: {:?}", s.changes);
        assert_eq!(s.value, 5);
        assert!(s.y(5).abs() < 0.01);
        let next = s.center + vec2(0., s.pitch);
        s.down(next);
        s.frame(vec![button(next, false)]);
        s.assert_rest(6, &[6]);
    }
}
