// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from Apache-2.0 PagerGestureUtils.kt, PagerNonTouchScroll.kt and example AppContent.kt.

//! Horizontal page selection and fling settling for bottom bars and rails.

use egui::{
    Context, Event, InputState, MouseWheelUnit, Pos2, Rect, TouchDeviceId, TouchId, TouchPhase,
    util::History,
};

pub const PAGER_STIFFNESS: f32 = 322.2;
const DECAY: f32 = 32.31 / 2.;
const FLING_THRESHOLD: f32 = 400.; // logical points / second
const WHEEL_TIMEOUT: f64 = 0.050;

#[derive(Clone, Debug)]
struct Drag {
    id: (TouchDeviceId, TouchId),
    start: Pos2,
    // Capture the offset when horizontal motion wins, since a previous
    // animation may still be running while the finger rests on the screen.
    origin: Option<f32>,
    history: History<f32>,
}

#[derive(Clone, Debug)]
struct Wheel {
    last: f64,
    history: History<f32>,
    single_velocity: f32,
}

/// Continuous position measured in pages. Keep one instance per pager.
#[derive(Debug, Clone)]
pub struct PagerState {
    position: f32,
    velocity: f32,
    target: usize,
    drag: Option<Drag>,
    wheel: Option<Wheel>,
    viewport: Option<(Rect, f32)>,
    frame: Option<u64>,
}

impl PagerState {
    pub fn new(page: usize) -> Self {
        Self {
            position: page as f32,
            velocity: 0.,
            target: page,
            drag: None,
            wheel: None,
            viewport: None,
            frame: None,
        }
    }

    pub fn position(&self) -> f32 {
        self.position
    }

    pub fn is_dragging(&self) -> bool {
        self.drag.as_ref().is_some_and(|d| d.origin.is_some()) || self.wheel.is_some()
    }

    /// Visible page indices and their left offsets as fractions of the viewport.
    pub fn visible_pages(&self, count: usize) -> impl Iterator<Item = (usize, f32)> + use<> {
        let x = self.position;
        let first = x.floor() as usize;
        (first..=(x.ceil() as usize))
            .take_while(move |&i| i < count)
            .map(move |i| (i, i as f32 - x))
    }

    fn select(&mut self, page: usize) {
        if self.target != page {
            self.target = page;
            // springAnimateToPage restarts from the actual offset at rest.
            self.velocity = 0.;
            self.drag = None;
            self.wheel = None;
        }
    }

    fn release(&mut self, speed: f32, width: f32) {
        self.target = if speed > FLING_THRESHOLD {
            self.position.ceil()
        } else if speed < -FLING_THRESHOLD {
            self.position.floor()
        } else {
            self.position.round()
        } as usize;
        // Keep an exceptionally short sample from overshooting a whole page.
        self.velocity = if self.position == self.target as f32 {
            0.
        } else {
            (speed / width).clamp(-12., 12.)
        };
    }

    fn step(&mut self, dt: f32, scale: f32, last: usize) {
        let dest = self.target as f32;
        let omega = (PAGER_STIFFNESS - DECAY * DECAY).sqrt();
        let x = self.position - dest;
        let v = self.velocity;
        let envelope = (-DECAY * dt).exp();
        let (s, c) = (omega * dt).sin_cos();
        self.position = dest + envelope * (x * c + (v + DECAY * x) * s / omega);
        self.velocity = envelope * (v * c - (PAGER_STIFFNESS * x + DECAY * v) * s / omega);
        if self.position < 0. || self.position > last as f32 {
            self.position = self.position.clamp(0., last as f32);
            self.velocity = 0.;
        }
        if (self.position - dest).abs() * scale <= 0.5 && self.velocity.abs() * scale <= 31.25 {
            self.position = dest;
            self.velocity = 0.;
        }
    }

    fn touch(&mut self, e: &Event, rect: Rect, last: usize, cross_axis: bool, now: f64) {
        let Event::Touch {
            device_id,
            id,
            phase,
            pos,
            ..
        } = *e
        else {
            return;
        };
        let finger = (device_id, id);
        if phase == TouchPhase::Start {
            if self.drag.is_none() && rect.contains(pos) {
                self.wheel = None;
                let mut history = History::new(1..32, 0.1);
                history.add(now, pos.x);
                self.drag = Some(Drag {
                    id: finger,
                    start: pos,
                    origin: None,
                    history,
                });
            }
            return;
        }
        let Some(drag) = self.drag.as_mut().filter(|d| d.id == finger) else {
            return;
        };
        if phase == TouchPhase::Cancel {
            self.drag = None;
            return;
        }
        drag.history.add(now, pos.x);
        let delta = pos - drag.start;
        if drag.origin.is_none() && delta.length() >= 8. {
            if delta.x.abs() <= delta.y.abs() * if cross_axis { 1. } else { 2. } {
                self.drag = None;
                return;
            }
            drag.origin = Some(self.position);
        }
        if let Some(origin) = drag.origin {
            self.velocity = 0.;
            self.position = (origin - delta.x / rect.width()).clamp(0., last as f32);
            if phase == TouchPhase::End {
                let speed = -drag.history.velocity().unwrap_or_default();
                self.release(speed, rect.width());
            }
        }
        if phase == TouchPhase::End {
            self.drag = None;
        }
    }

    fn scroll(&mut self, input: &mut InputState, viewport: Rect, last: usize) {
        let width = viewport.width();
        let now = input.time;
        // Winit exposes wheel deltas without a reliable end event. Settle
        // after a quiet interval, using the velocity before that interval.
        if let Some(wheel) = &self.wheel
            && now >= wheel.last + WHEEL_TIMEOUT
        {
            let speed = wheel.history.velocity().unwrap_or(wheel.single_velocity);
            self.wheel = None;
            self.release(speed, width);
        }
        // egui already normalizes units and projects Shift+wheel onto x.
        let delta = input.raw_scroll_delta;
        if delta.x.abs() <= delta.y.abs()
            || !delta.is_finite()
            || input.pointer.any_down()
            || !input
                .pointer
                .hover_pos()
                .is_some_and(|p| viewport.contains(p))
        {
            return;
        }
        let mut notch = false;
        for event in &input.events {
            if let Event::MouseWheel {
                unit,
                modifiers,
                delta,
            } = event
            {
                if modifiers.command || modifiers.ctrl {
                    return;
                }
                notch |= *unit == MouseWheelUnit::Line && delta.abs().max_elem() >= 1.;
            }
        }
        let next = (self.position - delta.x / width).clamp(0., last as f32);
        if next == self.position && self.wheel.is_none() {
            return;
        }
        self.position = next;
        self.velocity = 0.;
        let wheel = self.wheel.get_or_insert_with(|| Wheel {
            last: now,
            history: History::new(1..32, 0.1),
            single_velocity: 0.,
        });
        wheel.last = now;
        wheel.history.add(now, next * width);
        // A single wheel tick has no inter-event velocity. Model a 100ms
        // scroll, allowing a full line notch to advance even on small screens.
        wheel.single_velocity = -delta.x.signum()
            * if notch {
                1000.
            } else {
                (delta.x.abs() / 0.1).min(1000.)
            };
        input.raw_scroll_delta.x = 0.;
        input.smooth_scroll_delta.x = 0.;
    }

    fn input(&mut self, ctx: &Context, viewport: Rect, last: usize, mode: Option<PagerGesture>) {
        let geometry = (viewport, ctx.pixels_per_point());
        let resized = self
            .viewport
            .replace(geometry)
            .is_some_and(|old| old != geometry);
        if resized && (self.drag.is_some() || self.wheel.is_some()) {
            self.drag = None;
            self.wheel = None;
            self.position = self.target as f32;
            self.velocity = 0.;
            return;
        }
        if mode.is_none()
            || last == 0
            || !viewport.is_finite()
            || !viewport.is_positive()
            || ctx.memory(|m| m.top_modal_layer().is_some())
            || egui::Popup::is_any_open(ctx)
            || ctx.input(|i| !i.focused || i.multi_touch().is_some())
        {
            self.drag = None;
            self.wheel = None;
            return;
        }

        // A ScrollArea takes a drag-only response immediately on press.
        // Give click-and-drag controls (sliders, switches, text fields) the
        // first choice of axis, including on a fast press-release sequence.
        let child_drag = |id| {
            ctx.read_response(id)
                .is_some_and(|r| r.enabled() && r.sense.senses_drag() && r.sense.senses_click())
        };
        if ctx
            .dragged_id()
            .or_else(|| ctx.drag_stopped_id())
            .is_some_and(child_drag)
        {
            self.drag = None;
            self.wheel = None;
            return;
        }
        let over_control = self.drag.is_none()
            && self.wheel.is_none()
            && ctx.input(|i| i.pointer.any_pressed() || i.raw_scroll_delta.x != 0.)
            && ctx
                .interaction_snapshot(|s| s.hovered.clone())
                .into_iter()
                .any(child_drag);
        if over_control {
            return;
        }
        ctx.input_mut(|i| {
            for event in &i.events {
                self.touch(
                    event,
                    viewport,
                    last,
                    mode == Some(PagerGesture::CrossAxis),
                    i.time,
                );
            }
            if self.drag.is_none() {
                self.scroll(i, viewport, last);
            }
        });
        if let Some(wheel) = &self.wheel {
            ctx.request_repaint_after_secs(
                (wheel.last + WHEEL_TIMEOUT - ctx.input(|i| i.time)) as f32,
            );
        } else if self.is_dragging() && ctx.dragged_id().is_some() {
            ctx.stop_dragging();
        }
    }

    /// Follow a selected tab, returning the selected page after a possible swipe.
    /// The viewport excludes fixed navigation controls.
    pub fn update(
        &mut self,
        ctx: &Context,
        selected: usize,
        count: usize,
        viewport: Rect,
        gesture: Option<PagerGesture>,
        snap: bool,
    ) -> usize {
        let last = count.saturating_sub(1);
        self.select(selected.min(last));
        self.position = self.position.min(last as f32);
        let frame = ctx.cumulative_frame_nr();
        if self.frame != Some(frame) {
            self.frame = Some(frame);
            self.input(ctx, viewport, last, gesture);
            if !self.is_dragging() {
                if snap || ctx.style().animation_time <= 0. {
                    self.position = self.target as f32;
                    self.velocity = 0.;
                } else if self.position != self.target as f32 || self.velocity != 0. {
                    self.step(
                        ctx.input(|i| i.stable_dt),
                        (viewport.width() * ctx.pixels_per_point()).max(1.),
                        last,
                    );
                }
            }
        }
        if !self.is_dragging() && (self.position != self.target as f32 || self.velocity != 0.) {
            ctx.request_repaint();
        }
        self.target
    }
}

/// Directional threshold for horizontal gestures inside vertically scrolling pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PagerGesture {
    Horizontal,
    CrossAxis,
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Id, Modifiers, RawInput, Sense, Vec2, pos2, vec2};

    struct Scene {
        ctx: Context,
        pager: PagerState,
        viewport: Rect,
        child: Option<Sense>,
        modal: bool,
        popup: bool,
    }

    impl Scene {
        fn new() -> Self {
            Self {
                ctx: Context::default(),
                pager: PagerState::new(1),
                viewport: Rect::from_min_size(Pos2::ZERO, vec2(400., 800.)),
                child: None,
                modal: false,
                popup: false,
            }
        }

        fn frame(&mut self, time: f64, events: Vec<Event>) -> usize {
            let input = RawInput {
                time: Some(time),
                screen_rect: Some(self.viewport),
                events,
                ..Default::default()
            };
            let mut selected = self.pager.target;
            let _ = self.ctx.run(input, |ctx| {
                selected = self.pager.update(
                    ctx,
                    selected,
                    5,
                    self.viewport,
                    Some(PagerGesture::CrossAxis),
                    false,
                );
                if self.popup {
                    egui::Popup::open_id(ctx, Id::new("popup"));
                }
                if self.modal {
                    ctx.memory_mut(|m| {
                        m.set_modal_layer(egui::LayerId::new(
                            egui::Order::Foreground,
                            Id::new("modal"),
                        ))
                    });
                }
                if let Some(sense) = self.child {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.interact(ui.max_rect(), Id::new("child"), sense);
                    });
                }
            });
            selected
        }
    }

    // Mirror the primary-touch pointer stream from the desktop event adapter.
    fn finger(phase: TouchPhase, x: f32) -> Vec<Event> {
        let pos = pos2(x, 100.);
        let mut events = vec![
            Event::Touch {
                device_id: TouchDeviceId(1),
                id: TouchId(1),
                phase,
                pos,
                force: None,
            },
            Event::PointerMoved(pos),
        ];
        if phase != TouchPhase::Move {
            events.push(Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: phase == TouchPhase::Start,
                modifiers: Modifiers::NONE,
            });
            if phase != TouchPhase::Start {
                events.push(Event::PointerGone);
            }
        }
        events
    }

    fn wheel(delta: Vec2, unit: MouseWheelUnit, modifiers: Modifiers) -> Vec<Event> {
        vec![
            Event::PointerMoved(pos2(150., 100.)),
            Event::MouseWheel {
                delta,
                unit,
                modifiers,
            },
        ]
    }

    #[test]
    fn fast_short_swipes_use_recent_velocity_in_both_directions() {
        for (end, release, target) in [(220., 0.08, 2), (370., 0.08, 0), (220., 0.35, 1)] {
            let mut scene = Scene::new();
            scene.frame(0., finger(TouchPhase::Start, 300.));
            scene.frame(0.05, finger(TouchPhase::Move, end));
            assert!(scene.pager.is_dragging());
            assert_eq!(scene.frame(release, finger(TouchPhase::End, end)), target);
            assert!(!scene.pager.is_dragging());
        }
    }

    #[test]
    fn trackpad_and_shift_wheel_settle_once_and_leave_vertical_scroll_alone() {
        let mut scene = Scene::new();
        let pad = |x, y| wheel(vec2(x, y), MouseWheelUnit::Point, Modifiers::NONE);
        scene.frame(0., pad(-2., -70.));
        assert_eq!(scene.pager.position(), 1.);
        assert_eq!(scene.ctx.input(|i| i.raw_scroll_delta.y), -70.);
        scene.frame(0.02, pad(-20., 0.));
        scene.frame(0.04, pad(-30., 0.));
        assert!((scene.pager.position() - 1.125).abs() < 0.001);
        assert!(scene.pager.is_dragging());
        assert_eq!(scene.frame(0.11, vec![]), 2);
        assert!(!scene.pager.is_dragging());
        assert_eq!(scene.frame(1., vec![]), 2);
        scene.frame(
            1.1,
            wheel(vec2(0., 1.), MouseWheelUnit::Line, Modifiers::SHIFT),
        );
        assert_eq!(scene.frame(1.2, vec![]), 1);
    }

    #[test]
    fn rotation_cancels_touch_and_pending_trackpad_fling() {
        for touch in [true, false] {
            let mut scene = Scene::new();
            if touch {
                scene.frame(0., finger(TouchPhase::Start, 350.));
                scene.frame(0.04, finger(TouchPhase::Move, 65.));
            } else {
                scene.frame(
                    0.04,
                    wheel(vec2(-260., 0.), MouseWheelUnit::Point, Modifiers::NONE),
                );
            }
            assert!(scene.pager.is_dragging());
            scene.viewport = Rect::from_min_size(Pos2::ZERO, vec2(800., 400.));
            scene.frame(0.06, vec![]);
            assert!(!scene.pager.is_dragging());
            assert_eq!(scene.pager.position(), 1.);
            let events = if touch {
                finger(TouchPhase::End, 10.)
            } else {
                vec![]
            };
            assert_eq!(scene.frame(0.12, events), 1);
        }
    }

    #[test]
    fn popup_and_modal_block_page_content_gestures() {
        for modal in [false, true] {
            let mut scene = Scene::new();
            scene.modal = modal;
            scene.popup = !modal;
            scene.frame(0., vec![]);
            scene.frame(0.02, finger(TouchPhase::Start, 350.));
            scene.frame(0.04, finger(TouchPhase::Move, 70.));
            assert_eq!(scene.frame(0.06, finger(TouchPhase::End, 30.)), 1);
            scene.frame(
                0.08,
                wheel(vec2(-240., 0.), MouseWheelUnit::Point, Modifiers::NONE),
            );
            assert_eq!(scene.frame(0.2, vec![]), 1);
            assert_eq!(scene.pager.position(), 1.);
        }
    }

    #[test]
    fn slider_owns_touch_but_drag_only_scroll_area_yields_the_horizontal_axis() {
        for (sense, expected) in [(Sense::click_and_drag(), 1), (Sense::drag(), 2)] {
            let mut scene = Scene::new();
            scene.child = Some(sense);
            scene.frame(0., vec![]);
            scene.frame(0.02, finger(TouchPhase::Start, 350.));
            scene.frame(0.05, finger(TouchPhase::Move, 90.));
            assert_eq!(scene.pager.is_dragging(), expected == 2);
            assert_eq!(scene.frame(0.08, finger(TouchPhase::End, 20.)), expected);
        }
    }

    #[test]
    fn spring_samples_are_independent_of_frame_rate() {
        let mut p = PagerState::new(0);
        p.select(4);
        let mut q = p.clone();
        p.step(0.1, 720., 4);
        for _ in 0..10 {
            q.step(0.01, 720., 4);
        }
        assert!((p.position() - q.position()).abs() < 0.00001);
        let visible = p.visible_pages(5).collect::<Vec<_>>();
        assert_eq!(visible.len(), 2);
        assert_eq!(visible[1].1 - visible[0].1, 1.);
        let at = p.position();
        p.select(0);
        assert_eq!(p.position(), at);
        for _ in 0..60 {
            p.step(1. / 60., 720., 4);
        }
        assert_eq!(p.position(), 0.);
        assert_eq!(p.visible_pages(5).count(), 1);
    }

    #[test]
    fn touch_tracks_one_finger_and_cancel_returns_to_selected_page() {
        let mut p = PagerState::new(1);
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(400., 800.));
        let touch = |id, phase, x, y| Event::Touch {
            device_id: TouchDeviceId(1),
            id: TouchId(id),
            phase,
            pos: pos2(x, y),
            force: None,
        };
        p.touch(&touch(1, TouchPhase::Start, 300., 100.), rect, 4, true, 0.);
        p.touch(&touch(1, TouchPhase::Move, 60., 105.), rect, 4, true, 0.02);
        assert_eq!(p.position(), 1.6);
        p.touch(&touch(2, TouchPhase::End, 300., 100.), rect, 4, true, 0.04);
        assert!(p.is_dragging());
        p.touch(
            &touch(1, TouchPhase::Cancel, 60., 105.),
            rect,
            4,
            true,
            0.05,
        );
        assert_eq!(p.target, 1);
        assert!(!p.is_dragging());
        p.touch(&touch(3, TouchPhase::Start, 250., 90.), rect, 4, true, 0.1);
        p.touch(&touch(3, TouchPhase::End, 230., 520.), rect, 4, true, 0.2);
        assert_eq!(p.target, 1);
        assert!(!p.is_dragging());
    }
}
