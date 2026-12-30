// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from MiuixPopupUtils.kt (Apache-2.0).

use super::{DismissState, Id, OverlayStack};
use crate::{SinOutEasing, list_popup::fade};
use egui::{Ui, Vec2, vec2};
use std::time::Duration;

/// Independent enter and exit timing for one layer. Curves map elapsed
/// fractions to progress towards the target. Both endpoints are exact.
/// Each layer samples its curve once per frame, including sizing passes.
#[derive(Clone, Copy, Debug)]
pub struct OverlayTransition {
    pub enter: Duration,
    pub exit: Duration,
    pub enter_easing: fn(f32) -> f32,
    pub exit_easing: fn(f32) -> f32,
}

impl OverlayTransition {
    /// Use the same easing in both directions, or override either field.
    pub const fn new(enter: Duration, exit: Duration, easing: fn(f32) -> f32) -> Self {
        Self {
            enter,
            exit,
            enter_easing: easing,
            exit_easing: easing,
        }
    }

    pub(crate) fn dim(enter: Duration, exit: Duration) -> Self {
        Self::new(enter, exit, |t| SinOutEasing.transform(t))
    }

    fn sample(
        self,
        elapsed: f64,
        exiting: bool,
        from: f32,
        cache: &mut Option<f32>,
    ) -> (f32, bool) {
        let (duration, ease, target) = if exiting {
            (self.exit, self.exit_easing, 0.)
        } else {
            (self.enter, self.enter_easing, 1.)
        };
        if from == target || duration.is_zero() {
            return (target, true);
        }
        let t = (elapsed / duration.as_secs_f64()) as f32;
        if !t.is_finite() || t >= 1. {
            return (target, true);
        }
        if t <= 0. {
            return (from, false);
        }
        // A queued reopen checks completion before painting. Reuse the same
        // curve sample for that paint and any subsequent sizing passes.
        let curved = *cache.get_or_insert_with(|| ease(t));
        let amount = if curved.is_finite() {
            curved.clamp(0., 1.)
        } else {
            t
        };
        // A custom curve may reach its target before its duration elapses.
        (egui::lerp(from..=target, amount), false)
    }
}

/// Popup timing shared by [crate::PopupLayout] and [OverlayStack].
/// Content uses the standard 200/150 ms tween. An unspecified dim layer
/// uses sine-out over 300/150 ms, or no transition when dimming is off.
#[derive(Clone, Copy, Debug)]
pub struct OverlayMotion {
    pub content: OverlayTransition,
    pub dim: Option<OverlayTransition>,
}

impl Default for OverlayMotion {
    fn default() -> Self {
        Self {
            content: OverlayTransition::new(
                Duration::from_millis(200),
                Duration::from_millis(150),
                fade,
            ),
            dim: None,
        }
    }
}

/// Visibility fractions, independent of whether the host accepts input.
/// Custom hosts can also use these fractions for translation or scale.
#[derive(Clone, Copy, Debug)]
pub struct OverlayProgress {
    pub content: f32,
    pub dim: f32,
    /// Both layers have reached the current target.
    pub settled: bool,
    /// An accepted exit has completed. Call [OverlayStack::finish] now.
    pub finished: bool,
    pub(crate) dim_done: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct OverlayClock {
    pub(crate) leaving: bool,
    since: f64,
    from: Vec2,
    frame: Option<u64>,
    frame_time: f64,
    curves: [Option<f32>; 2],
}

impl OverlayClock {
    pub(crate) fn new(now: f64) -> Self {
        Self {
            since: now,
            frame_time: now,
            ..Default::default()
        }
    }

    pub(crate) fn frame(ctx: &egui::Context) -> u64 {
        // Unlike cumulative_frame_nr this also advances with manual begin/end.
        ctx.cumulative_pass_nr()
            .wrapping_sub(ctx.current_pass_index() as u64)
    }

    pub(crate) fn sample(
        &mut self,
        frame: u64,
        motion: OverlayMotion,
        now: f64,
        animate: bool,
        backdrop: bool,
        standard_dim: bool,
    ) -> OverlayProgress {
        if self.frame != Some(frame) {
            self.frame = Some(frame);
            self.frame_time = now;
            self.curves = [None; 2];
        }
        // Without a host timestamp egui advances predicted time on every
        // sizing pass. Expiration must use the same instant as the curves.
        let elapsed = if animate && self.frame_time.is_finite() {
            self.frame_time - self.since
        } else {
            f64::INFINITY
        };
        let (content, content_done) =
            motion
                .content
                .sample(elapsed, self.leaving, self.from.x, &mut self.curves[0]);
        let (dim, dim_done) = if backdrop {
            motion
                .dim
                .unwrap_or_else(|| {
                    OverlayTransition::dim(Duration::from_millis(300), Duration::from_millis(150))
                })
                .sample(elapsed, self.leaving, self.from.y, &mut self.curves[1])
        } else {
            (0., true)
        };
        // The built-in sine rounds to its endpoint just before 1. Keep the
        // original opacity-based release for default and explicit dim_fade.
        let dim_done = dim_done || (standard_dim && dim == f32::from(!self.leaving));
        let settled = content_done && dim_done;
        OverlayProgress {
            content,
            dim,
            dim_done,
            settled,
            finished: self.leaving && settled,
        }
    }

    pub(crate) fn leave(&mut self, current: OverlayProgress) {
        self.curves = [None; 2];
        self.from = vec2(current.content, current.dim);
        self.leaving = true;
        self.since = self.frame_time;
    }
}

impl OverlayStack {
    /// Sample one entry every frame, including while exiting. A pending
    /// request may still be vetoed. Only [Self::hide] or an accepted
    /// [DismissState::begin_exit] starts fading from the current values.
    /// The caller owns painting and cleanup. Input remains blocked until
    /// [Self::finish], even when one layer fades out first.
    ///
    /// ```
    /// use miuix::{OverlayStack, OverlayMotion, egui::{Id, Ui, Color32}};
    /// fn paint(ui: &Ui, stack: &mut OverlayStack, id: Id, panel: egui::Rect) {
    ///     let Some(p) = stack.transition(ui, id, OverlayMotion::default()) else { return };
    ///     if p.finished {
    ///         let _removed = stack.finish(id);
    ///         return;
    ///     }
    ///     ui.painter().rect_filled(ui.max_rect(), 0., Color32::BLACK.gamma_multiply(0.3 * p.dim));
    ///     let offset = egui::vec2(0., 16. * (1. - p.content));
    ///     ui.painter().rect_filled(panel.translate(offset), 12., Color32::WHITE.gamma_multiply(p.content));
    /// }
    /// ```
    pub fn transition(
        &mut self,
        ui: &Ui,
        id: Id,
        motion: OverlayMotion,
    ) -> Option<OverlayProgress> {
        let entry = self.0.iter_mut().find(|e| e.id == id)?;
        let now = ui.input(|input| input.time);
        let animate = ui.style().animation_time > 0.;
        let clock = entry.clock.get_or_insert_with(|| OverlayClock::new(now));
        let frame = OverlayClock::frame(ui.ctx());
        let sample = |clock: &mut OverlayClock| {
            clock.sample(frame, motion, now, animate, true, motion.dim.is_none())
        };
        let mut progress = sample(clock);
        if let DismissState::Exiting { reopen } = entry.overlay.dismiss {
            if !clock.leaving {
                clock.leave(progress);
                progress = sample(clock);
            }
            if progress.finished && reopen {
                ui.ctx().request_repaint();
            }
        }
        if !progress.settled {
            ui.ctx().request_repaint();
        }
        Some(progress)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{CentralPanel, Context, RawInput, Rect, pos2};

    #[test]
    fn default_popup_curves_keep_their_original_timing() {
        let motion = OverlayMotion::default();
        let mut clock = OverlayClock::new(0.);
        let entering = clock.sample(0, motion, 0.1, true, true, true);
        assert_eq!(entering.content, fade(0.5));
        assert_eq!(entering.dim, SinOutEasing.transform(1. / 3.));
        let open = clock.sample(1, motion, 0.3, true, true, true);
        assert!(open.settled && !open.finished);
        clock.leave(open);
        let leaving = clock.sample(2, motion, 0.375, true, true, true);
        assert_eq!(leaving.content, 1. - fade(0.5));
        assert_eq!(leaving.dim, 1. - SinOutEasing.transform(0.5));
        assert!(clock.sample(3, motion, 0.45, true, true, true).finished);
    }

    #[test]
    fn independent_curves_reverse_from_live_values_and_block_until_finish() {
        let ctx = Context::default();
        let mut stack = OverlayStack::default();
        let id = Id::new("notice");
        let bounds = Rect::from_min_max(pos2(10., 10.), pos2(100., 100.));
        let ms = Duration::from_millis;
        let motion = OverlayMotion {
            content: OverlayTransition {
                exit_easing: |t| t,
                ..OverlayTransition::new(ms(500), ms(250), |t| t * t)
            },
            dim: Some(OverlayTransition {
                exit_easing: |t| t * t,
                ..OverlayTransition::new(ms(1000), ms(500), |t| t)
            }),
        };
        let draw = |stack: &mut OverlayStack, time| {
            let mut out = None;
            let _ = ctx.run(
                RawInput {
                    time: Some(time),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        out = stack.transition(ui, id, motion);
                    });
                },
            );
            out.unwrap()
        };
        stack.open(Id::new("base"), None, bounds).unwrap();
        stack.open(id, None, bounds).unwrap();
        assert_eq!(draw(&mut stack, 0.).content, 0.);
        assert!(stack.back());
        let pending = draw(&mut stack, 0.25);
        assert_eq!((pending.content, pending.dim), (0.25, 0.25));
        stack.get_mut(id).unwrap().dismiss.begin_exit().unwrap();
        assert_eq!(draw(&mut stack, 0.25).content, pending.content);
        let half = draw(&mut stack, 0.375);
        assert_eq!((half.content, half.dim), (0.125, 0.234375));
        stack.open(id, None, bounds).unwrap();
        let tail = draw(&mut stack, 0.5);
        assert_eq!((tail.content, tail.dim), (0., 0.1875));
        assert!(!tail.finished && !stack.back());
        assert!(!stack.outside_click(pos2(1., 1.), pos2(1., 1.)));
        assert!(draw(&mut stack, 0.75).finished);
        assert!(stack.finish(id).is_empty());
        assert_eq!(draw(&mut stack, 0.75).content, 0.);
        ctx.style_mut(|style| style.animation_time = 0.);
        assert!(draw(&mut stack, 0.8).settled);
        assert!(stack.hide(id));
        assert!(draw(&mut stack, 0.8).finished);
        assert_eq!(stack.finish(id), [id]);
        assert!(stack.back());
    }
}
