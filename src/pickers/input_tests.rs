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
    center: Pos2,
    labels: Vec<(i32, f32)>,
    info: Option<WidgetInfo>,
    focused: bool,
    enabled: bool,
    remeasure: bool,
    pitch: f32,
}

impl Scene {
    fn new(value: i32) -> Self {
        let mut scene = Self {
            ctx: Context::default(),
            value,
            changes: Vec::new(),
            center: Pos2::ZERO,
            labels: vec![],
            info: None,
            focused: true,
            enabled: true,
            remeasure: false,
            pitch: 40.,
        };
        scene.frame(vec![]);
        scene
    }

    fn frame(&mut self, events: Vec<Event>) -> f32 {
        let mut leftover = 0.;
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
                    let response = ui.add_enabled(
                        self.enabled,
                        NumberPicker::new(&mut self.value, 0..=10)
                            .width(160.)
                            .item_height(self.pitch),
                    );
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
        self.info = out
            .platform_output
            .events
            .iter()
            .map(|event| event.widget_info())
            .find(|info| info.typ == egui::WidgetType::Slider)
            .cloned();
        self.labels.clear();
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
    assert!((s.y(6) + 5.).abs() < 0.01);
    s.frame(vec![Event::PointerMoved(s.center)]);
    s.idle(12);
    s.frame(vec![button(s.center, false)]);
    s.assert_rest(5, &[]);
}

#[test]
fn a_free_fling_commits_once_after_snap_and_stays_settled() {
    let mut s = Scene::new(5);
    s.flick(-16.);
    s.idle(8);
    assert!(s.changes.is_empty());
    assert!(s.y(6) < 0.);
    s.assert_rest(7, &[7]);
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
fn interrupted_drags_never_restart_on_stale_movement_or_release() {
    for interruption in ["touch", "focus", "refocus", "escape", "disabled", "stolen"] {
        let mut s = Scene::new(5);
        let touch = |phase, pos| Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: egui::TouchId(2),
            phase,
            pos,
            force: None,
        };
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
