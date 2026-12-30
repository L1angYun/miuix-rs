// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from NavSwipeDismiss.kt (Apache-2.0).

use super::{Swipe, SwipeCapture, refresh_swipe};
use crate::nav::{CrossActivityEdge, NavDriver, NavMotion, NavPhase, NavSwipeDirection};
use egui::{Id, Rect, Ui};
use std::hash::Hash;

/// A pointer-driven gesture, in points relative to the unshifted surface.
/// The last pressed sample stays fixed throughout release, even if UP moved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavSwipeGesture {
    pub progress: f32,
    pub edge: CrossActivityEdge,
    pub initial_touch_y: f32,
    pub touch_y: f32,
}

/// One swipe sample. The two notification flags are emitted once each time
/// their respective event occurs.
#[derive(Clone, Copy, Debug)]
pub struct NavSwipeResponse {
    /// Animated fraction of the full extent, including both release curves.
    pub progress: f32,
    /// Last finger position, held through release and cleared after rebound.
    pub gesture: Option<NavSwipeGesture>,
    /// True immediately on an accepted lift, before the settle finishes.
    pub committed: bool,
    /// True after the cancel curve returns to rest. Regrabbing the spring
    /// supersedes the previous cancellation.
    pub cancel_finished: bool,
    pub phase: NavPhase,
}

/// Standalone swipe recognition and motion for a dismissible surface.
/// Keep one instance per surface and call [Self::update] every frame.
/// The owner paints the offset and decides when to unmount a committed
/// surface. Create a new instance when presenting it again.
///
/// ```
/// # use miuix::nav::{NavSwipeDirection, NavSwipeDismiss};
/// # fn draw(ui: &mut egui::Ui, swipe: &mut NavSwipeDismiss, open: &mut bool) {
/// let bounds = ui.available_rect_before_wrap();
/// let response = swipe.update(ui, bounds, Some(NavSwipeDirection::LeftToRight));
/// if response.committed {
///     *open = false;
/// }
/// # }
/// ```
pub struct NavSwipeDismiss {
    id: Id,
    driver: NavDriver,
    swipe: Option<Swipe>,
    gesture: Option<NavSwipeGesture>,
    dismissed: bool,
    pub motion: NavMotion,
}

impl NavSwipeDismiss {
    pub fn new(id_salt: impl Hash) -> Self {
        Self {
            id: Id::new(("miuix.swipe", id_salt)),
            driver: NavDriver::new(1),
            swipe: None,
            gesture: None,
            dismissed: false,
            motion: NavMotion::DEFAULT,
        }
    }

    /// Use local, unshifted bounds. Clipping restricts starts but does not
    /// shorten the travel distance. Pass None to disable new swipes and
    /// return a held surface to rest. This does not consume keyboard Back.
    pub fn update(
        &mut self,
        ui: &Ui,
        bounds: Rect,
        direction: Option<NavSwipeDirection>,
    ) -> NavSwipeResponse {
        let ctx = ui.ctx();
        let now = ui.input(|i| i.time);
        self.driver.set_motion(Some(self.motion));
        refresh_swipe(ctx, &mut self.swipe, &mut self.driver, now);
        self.driver.advance(now);
        let mut cancel_finished = self.finish_cancel();
        let mut committed = false;

        if !self.dismissed && ctx.current_pass_index() == 0 {
            if let Some(direction) = direction
                && ui.is_enabled()
                && ui.is_visible()
                && bounds.is_positive()
                && bounds.is_finite()
                && ctx.memory(|m| m.allows_interaction(ui.layer_id()))
            {
                let global = ctx
                    .layer_transform_to_global(ui.layer_id())
                    .unwrap_or_default();
                let mut hit = global * bounds.intersect(ui.clip_rect());
                if self.swipe.is_none()
                    && let Some(pos) = ui.input(|i| i.pointer.press_origin())
                    && ctx
                        .layer_id_at(pos)
                        .is_some_and(|layer| layer != ui.layer_id())
                {
                    hit = Rect::NOTHING;
                }
                let mut capture = SwipeCapture {
                    id: self.id,
                    bounds: global * bounds,
                    scale: global.scaling,
                    swipe: &mut self.swipe,
                    driver: &mut self.driver,
                    gesture: None,
                };
                let commit = capture.poll(ctx, hit, now, direction);
                self.gesture = capture.gesture.or(self.gesture);
                if let Some(velocity) = commit {
                    self.driver.release_back(now, true, velocity);
                    self.dismissed = true;
                    committed = true;
                }
            } else {
                self.swipe = None;
                self.driver.release_back(now, false, 0.);
            }
        }
        if self.swipe.is_none() && ctx.is_being_dragged(self.id.with("back")) {
            ctx.stop_dragging();
        }
        if matches!(self.driver.phase(), NavPhase::Commit | NavPhase::Cancel) {
            if ui.style().animation_time > 0. {
                ctx.request_repaint();
            } else {
                self.driver = NavDriver::new(usize::from(!self.dismissed));
            }
        }
        cancel_finished |= self.finish_cancel();
        NavSwipeResponse {
            progress: (1. - self.driver.depth()).clamp(0., 1.),
            gesture: self.gesture,
            phase: self.driver.phase(),
            committed,
            cancel_finished,
        }
    }

    fn finish_cancel(&mut self) -> bool {
        !self.dismissed && self.driver.phase() == NavPhase::Idle && self.gesture.take().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nav::NavSettleSpec;
    use egui::{CentralPanel, Context, Event, Frame, PointerButton, RawInput, pos2, vec2};
    use std::time::Duration;

    fn button(x: f32, pressed: bool) -> Event {
        Event::PointerButton {
            pos: pos2(x, 80.),
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        }
    }

    fn scene() -> impl FnMut(f64, Vec<Event>) -> NavSwipeResponse {
        let ctx = Context::default();
        let mut swipe = NavSwipeDismiss::new("card");
        swipe.motion.cancel = NavSettleSpec::linear(Duration::from_millis(200));
        move |time, events| {
            let mut result = None;
            let _ = ctx.run(
                RawInput {
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        ui.set_clip_rect(Rect::from_min_max(pos2(40., 0.), pos2(220., 210.)));
                        let bounds = Rect::from_min_size(pos2(10., 20.), vec2(200., 180.));
                        result =
                            Some(swipe.update(ui, bounds, Some(NavSwipeDirection::RightToLeft)));
                    });
                },
            );
            result.unwrap()
        }
    }

    #[test]
    fn clipped_starts_are_ignored_and_rebound_notifies_once_at_rest() {
        let mut frame = scene();
        frame(0., vec![button(30., true)]);
        let skipped = frame(
            0.1,
            vec![Event::PointerMoved(pos2(0., 80.)), button(0., false)],
        );
        assert!(skipped.gesture.is_none() && !skipped.cancel_finished);
        frame(0.2, vec![button(180., true)]);
        let drag = frame(0.3, vec![Event::PointerMoved(pos2(132., 94.))]);
        assert!((drag.progress - 0.2).abs() < 0.001);
        assert_eq!(drag.gesture.unwrap().edge, CrossActivityEdge::Right);
        assert_eq!(drag.gesture.unwrap().initial_touch_y, 60.);
        assert_eq!(drag.gesture.unwrap().touch_y, 74.);
        let up = frame(0.4, vec![button(132., false)]);
        assert!(!up.cancel_finished && !up.committed);
        let middle = frame(0.5, vec![]);
        assert_eq!(middle.gesture, drag.gesture);
        assert!((middle.progress - 0.1).abs() < 0.001 && !middle.cancel_finished);
        let done = frame(0.61, vec![]);
        assert!(done.cancel_finished && done.gesture.is_none());
        assert!(!frame(0.7, vec![]).cancel_finished);
    }

    #[test]
    fn disabling_a_claimed_swipe_without_motion_completes_cancellation_in_place() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut swipe = NavSwipeDismiss::new("disabled");
        for (i, events) in [
            vec![button(180., true)],
            vec![Event::PointerMoved(pos2(132., 80.))],
            vec![],
            vec![button(20., false)],
        ]
        .into_iter()
        .enumerate()
        {
            let _ = ctx.run(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let direction = (i != 2).then_some(NavSwipeDirection::RightToLeft);
                        let sample = swipe.update(ui, ui.max_rect(), direction);
                        assert_eq!(sample.cancel_finished, i == 2);
                        assert_eq!(sample.gesture.is_some(), i == 1);
                        assert!(!sample.committed);
                    });
                },
            );
        }
    }

    #[test]
    fn regrab_commits_at_lift_without_delivering_the_interrupted_cancel() {
        let mut frame = scene();
        frame(0., vec![button(180., true)]);
        frame(0.1, vec![Event::PointerMoved(pos2(132., 80.))]);
        frame(0.2, vec![button(132., false)]);
        frame(0.25, vec![button(180., true)]);
        let drag = frame(0.3, vec![Event::PointerMoved(pos2(82., 80.))]);
        assert!((drag.progress - 0.55).abs() < 0.001);
        let up = frame(0.41, vec![button(82., false)]);
        assert!(up.committed && !up.cancel_finished);
        assert_eq!(up.phase, NavPhase::Commit);
        let done = frame(2., vec![]);
        assert_eq!(done.progress, 1.);
        assert!(!done.committed && !done.cancel_finished);
    }

    #[test]
    fn transformed_swipe_uses_the_same_local_touch_and_slop_as_a_display() {
        use crate::nav::{NavController, NavDisplay};
        use egui::emath::TSTransform;

        for standalone in [false, true] {
            let ctx = Context::default();
            let mut swipe = NavSwipeDismiss::new("nested-card");
            let mut display = NavDisplay::new("nested-display");
            let mut nav = NavController {
                back_stack: vec![0, 1],
            };
            let bounds = Rect::from_min_size(pos2(20., 50.), vec2(200., 180.));
            let transform = TSTransform::new(vec2(80., -80.), 2.);
            // DOWN at (30, 30) relative to the host. Travel 58 local
            // points, including 8 of slop, despite the ancestor's scale.
            for (time, events) in [
                (0., vec![button(180., true)]),
                (0.1, vec![Event::PointerMoved(pos2(296., 108.))]),
                (0.2, vec![button(310., false)]),
                (1., vec![]),
            ] {
                let _ = ctx.run(
                    RawInput {
                        time: Some(time),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                            ctx.set_transform_layer(ui.layer_id(), transform);
                            ui.set_clip_rect(bounds.with_min_x(40.));
                            let gesture = if standalone {
                                swipe
                                    .update(ui, bounds, Some(NavSwipeDirection::LeftToRight))
                                    .gesture
                            } else {
                                display.update_in(ui, &mut nav, bounds, true);
                                let page = display
                                    .transition_context(display.current_id().unwrap())
                                    .unwrap();
                                if let Some(sample) = page.scope.gesture {
                                    assert_eq!(sample.touch_delta_y, 28.);
                                }
                                page.swipe
                            };
                            if time == 0.1 || time == 0.2 {
                                assert_eq!(
                                    gesture,
                                    Some(NavSwipeGesture {
                                        progress: 0.25,
                                        edge: CrossActivityEdge::Left,
                                        initial_touch_y: 30.,
                                        touch_y: 44.,
                                    })
                                );
                            } else {
                                assert!(gesture.is_none());
                            }
                        });
                    },
                );
            }
        }
    }
}
