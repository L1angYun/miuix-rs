// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from utils/Pressable.kt (Apache-2.0).

use super::PressInput;
use egui::{Id, PointerButton, Pos2, Response, ViewportId};
use std::time::Duration;

/// The original down, reused by the matching release or cancellation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PressOrigin {
    pub widget: Id,
    /// Position in points relative to the widget's top-left corner.
    pub position: Pos2,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PressInteraction {
    Press(PressOrigin),
    Release(PressOrigin),
    Cancel(PressOrigin),
}

#[derive(Debug)]
struct Active {
    origin: PressOrigin,
    down: Option<Pos2>,
    deadline: Option<f64>,
}

/// Observe primary pointer presses without consuming input or changing
/// the target's click, keyboard or accessibility behavior. Keep one observer
/// per target. By default the press is delayed by 150 ms to allow scrolling.
///
/// ```
/// # fn example(ui: &mut egui::Ui, press: &mut miuix::Pressable, visible: bool,
/// #            events: &mut Vec<miuix::PressInteraction>) {
/// let hit = visible.then(|| ui.button("Preview"));
/// press.observe(hit.as_ref(), |event| events.push(event));
/// if press.is_pressed() {
///     ui.label("Holding");
/// }
/// # }
/// ```
#[derive(Debug)]
pub struct Pressable {
    delay: Duration,
    last: Option<(ViewportId, u64)>,
    active: Option<Active>,
}

impl Default for Pressable {
    fn default() -> Self {
        Self::new()
    }
}

impl Pressable {
    pub const fn new() -> Self {
        Self {
            delay: Duration::from_millis(150),
            last: None,
            active: None,
        }
    }

    /// Use `Duration::ZERO` for immediate feedback, as on cards.
    pub fn delay(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }

    /// True from the first emitted press until its matching end event.
    pub fn is_pressed(&self) -> bool {
        self.active.as_ref().is_some_and(|s| s.deadline.is_none())
    }

    fn cancel(&mut self, emit: &mut impl FnMut(PressInteraction)) {
        if let Some(s) = self.active.take()
            && s.deadline.is_none()
        {
            emit(PressInteraction::Cancel(s.origin));
        }
    }

    /// Call each frame with a click-sensing response, or `None` on removal.
    /// A quick tap emits Press and Release together. A cancelled pending
    /// press emits nothing. Notifications run outside egui's context locks.
    pub fn observe(&mut self, hit: Option<&Response>, mut emit: impl FnMut(PressInteraction)) {
        let Some(hit) = hit else {
            self.cancel(&mut emit);
            return;
        };
        let clicked = hit.clicked_by(PointerButton::Primary);
        if self.active.is_none() && !hit.is_pointer_button_down_on() && !clicked {
            return;
        }
        let ctx = &hit.ctx;
        let stamp = (ctx.viewport_id(), ctx.cumulative_frame_nr());
        let previous = self.last.replace(stamp);
        if !hit.enabled()
            || !hit.sense.senses_click()
            || !hit.interact_rect.is_positive()
            || !ctx.memory(|m| m.allows_interaction(hit.layer_id))
        {
            self.cancel(&mut emit);
            return;
        }
        if previous
            .is_some_and(|(view, frame)| view != stamp.0 || stamp.1.saturating_sub(frame) > 1)
            || self
                .active
                .as_ref()
                .is_some_and(|s| s.origin.widget != hit.id)
        {
            self.cancel(&mut emit);
        }
        // A discarded layout pass must not replay a tap or restart a drag.
        if previous == Some(stamp) {
            return;
        }
        let input = PressInput::read(hit);
        let (now, down, end) = ctx.input(|i| {
            let up = i.pointer.primary_released() && !crate::controls::pointer_cancelled(i);
            (
                i.time,
                i.pointer.press_origin(),
                i.pointer.interact_pos().filter(|_| up),
            )
        });
        // A stationary hold may outlive egui's click timeout. Distinguish
        // that release from a drag whose first movement arrived with up.
        let up = end.is_some_and(|end| {
            clicked
                || self
                    .active
                    .as_ref()
                    .and_then(|s| s.down)
                    .is_some_and(|start| {
                        start.distance(end) <= ctx.options(|o| o.input_options.max_click_dist)
                    })
        });
        if (!hit.contains_pointer() && !clicked)
            || hit.dragged()
            || hit.drag_stopped()
            || (!input.pointer_down && !up)
        {
            self.cancel(&mut emit);
            return;
        }
        if let Some(pos) = input.pointer_start {
            self.cancel(&mut emit);
            self.active = Some(Active {
                origin: PressOrigin {
                    widget: hit.id,
                    position: pos - hit.rect.min.to_vec2(),
                },
                down,
                deadline: Some(now + self.delay.as_secs_f64()),
            });
        }
        let Some(s) = &mut self.active else { return };
        if let Some(end) = s.deadline {
            if !up && end > now {
                ctx.request_repaint_after(
                    Duration::try_from_secs_f64(end - now).unwrap_or(self.delay),
                );
                return;
            }
            s.deadline = None;
            emit(PressInteraction::Press(s.origin));
        }
        if up {
            let origin = s.origin;
            self.active = None;
            emit(PressInteraction::Release(origin));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{PressInteraction::*, *};
    use egui::{CentralPanel, Context, Event, Frame, Modifiers, RawInput, Rect, Sense, pos2, vec2};

    fn button(pressed: bool) -> Event {
        Event::PointerButton {
            pos: pos2(24., 28.),
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    fn down() -> Vec<Event> {
        vec![Event::PointerMoved(pos2(24., 28.)), button(true)]
    }

    fn origin() -> PressOrigin {
        PressOrigin {
            widget: Id::new("preview"),
            position: pos2(16., 18.),
        }
    }

    fn draw(
        ctx: &Context,
        press: &mut Pressable,
        time: f64,
        events: Vec<Event>,
        target: &str,
    ) -> Vec<PressInteraction> {
        let mut sent = Vec::new();
        let _ = ctx.run(
            RawInput {
                time: Some(time),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    if target == "disabled" {
                        ui.disable();
                    }
                    let hit = (target != "hidden").then(|| {
                        ui.interact(
                            Rect::from_min_size(pos2(8., 10.), vec2(100., 64.)),
                            Id::new(if target == "disabled" {
                                "preview"
                            } else {
                                target
                            }),
                            Sense::click(),
                        )
                    });
                    for _ in 0..2 {
                        press.observe(hit.as_ref(), |event| sent.push(event));
                    }
                });
            },
        );
        sent
    }

    #[test]
    fn short_taps_are_paired_and_never_replayed() {
        let ctx = Context::default();
        let mut press = Pressable::new();
        let mut frame = |t, events| draw(&ctx, &mut press, t, events, "preview");
        assert!(frame(0., vec![]).is_empty());
        assert!(frame(0.1, down()).is_empty());
        let pair = [Press(origin()), Release(origin())];
        assert_eq!(frame(0.15, vec![button(false)]), pair);
        let mut tap = down();
        tap.extend([button(false), Event::PointerGone]);
        assert_eq!(frame(0.2, tap), pair);
        assert!(!press.is_pressed());
    }

    #[test]
    fn delayed_press_keeps_its_origin_through_a_long_hold() {
        let ctx = Context::default();
        let mut press = Pressable::default();
        let mut frame = |t, events| draw(&ctx, &mut press, t, events, "preview");
        assert!(frame(0., vec![]).is_empty());
        assert!(frame(0.1, down()).is_empty());
        assert!(frame(0.249, vec![Event::PointerMoved(pos2(25., 28.))]).is_empty());
        assert_eq!(frame(0.25, vec![]), [Press(origin())]);
        assert!(frame(1., vec![]).is_empty());
        assert_eq!(frame(1.1, vec![button(false)]), [Release(origin())]);
        assert!(!press.is_pressed());
    }

    #[test]
    fn cancellation_only_ends_published_presses_and_never_restarts() {
        for delay in [Duration::ZERO, Duration::from_millis(150)] {
            for (target, cancel) in [
                ("hidden", vec![]),
                ("disabled", vec![]),
                ("replacement", vec![]),
                ("preview", vec![Event::WindowFocused(false), button(false)]),
                (
                    "preview",
                    vec![
                        Event::Touch {
                            device_id: egui::TouchDeviceId(1),
                            id: egui::TouchId(1),
                            phase: egui::TouchPhase::Cancel,
                            pos: pos2(24., 28.),
                            force: None,
                        },
                        button(false),
                    ],
                ),
                (
                    "preview",
                    vec![
                        Event::PointerMoved(pos2(80., 28.)),
                        Event::PointerButton {
                            pos: pos2(80., 28.),
                            button: PointerButton::Primary,
                            pressed: false,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                ),
                ("preview", vec![Event::PointerMoved(pos2(200., 200.))]),
            ] {
                let ctx = Context::default();
                let mut press = Pressable::default().delay(delay);
                assert!(draw(&ctx, &mut press, 0., vec![], "preview").is_empty());
                let start = draw(&ctx, &mut press, 0.05, down(), "preview");
                assert_eq!(press.is_pressed(), delay.is_zero());
                let end = draw(&ctx, &mut press, 0.08, cancel, target);
                if delay.is_zero() {
                    assert_eq!(start, [Press(origin())]);
                    assert_eq!(end, [Cancel(origin())]);
                } else {
                    assert!(start.is_empty() && end.is_empty());
                }
                assert!(draw(&ctx, &mut press, 0.3, vec![button(false)], "preview").is_empty());
                assert!(!press.is_pressed());
            }
        }
    }
}
