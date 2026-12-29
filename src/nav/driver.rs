// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of miuix-nav's NavDriver.kt and NavMotion.kt (Apache-2.0).

use super::{
    CROSS_ACTIVITY_CANCEL_STIFFNESS, CROSS_ACTIVITY_DURATION, CrossActivityEdge,
    CrossActivityGesture, CrossActivitySample, NAV_DURATION, NavEntryLifecycle, settle_sample,
};

mod predictive;
pub use predictive::{NavBackEvent, NavPredictiveBackStream};

const STIFFNESS: f32 = 300.0;
pub(super) const VISIBILITY_THRESHOLD: f32 = 0.0025;
pub(super) const MAX_PROGRESS: f32 = 0.999;

/// Fling speed is measured in viewport widths per second, positive toward back.
pub fn nav_back_commit_decision(progress: f32, velocity: f32) -> bool {
    if velocity.abs() >= 1.0 {
        velocity > 0.0
    } else {
        progress >= 0.5
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavPhase {
    Idle,
    Programmatic,
    Gesture,
    Commit,
    Cancel,
}

#[derive(Clone, Copy, Debug)]
enum Curve {
    Tween,
    CrossActivity,
    Spring { omega: f32 },
}

// Sample a unit push. The driver applies the signed remaining distance, so
// commits start exactly at the release depth even when a pop was interrupted.
fn activity_tween(t: f32) -> (f32, f32) {
    let (travel, slope) = super::cross_activity::easing_sample(t / CROSS_ACTIVITY_DURATION);
    (travel, slope / CROSS_ACTIVITY_DURATION)
}

/// One continuous depth coordinate shared by every page in a display.
/// Times use the same monotonically increasing seconds as egui's InputState.
#[derive(Clone, Copy, Debug)]
pub struct NavDriver {
    phase: NavPhase,
    // Shared by visible layers and lifecycle observers of the same display.
    pub(super) parent_lifecycle: NavEntryLifecycle,
    depth: f32,
    velocity: f32,
    target: f32,
    from: f32,
    seed: f32,
    started: f64,
    sampled_elapsed: f32,
    curve: Curve,
    cross_activity: bool,
    release_velocity: f32,
}

impl NavDriver {
    pub fn new(index: usize) -> Self {
        let depth = index as f32;
        Self {
            phase: NavPhase::Idle,
            parent_lifecycle: NavEntryLifecycle::Resumed,
            depth,
            velocity: 0.0,
            target: depth,
            from: depth,
            seed: 0.0,
            started: 0.0,
            sampled_elapsed: -1.,
            curve: Curve::Tween,
            cross_activity: false,
            release_velocity: 0.0,
        }
    }

    pub fn phase(&self) -> NavPhase {
        self.phase
    }

    /// Select AOSP motion for subsequent settles. Calling this every frame
    /// preserves the curve and clock of a transition that's already running.
    pub fn set_cross_activity(&mut self, enabled: bool) {
        self.cross_activity = enabled;
    }

    /// Capture the tracks for both layers after advancing to `now`. Supply
    /// physical-edge and vertical touch information on the returned gesture
    /// when available. Use `frame_at_depth` to follow interrupted transitions.
    pub fn cross_activity_sample(
        &self,
        size: egui::Vec2,
        pixels_per_point: f32,
        now: f64,
    ) -> CrossActivitySample {
        let released = matches!(self.phase, NavPhase::Commit | NavPhase::Cancel);
        let progress = match self.phase {
            NavPhase::Gesture => Some(self.progress()),
            NavPhase::Commit => Some(self.target + 1.0 - self.from),
            NavPhase::Cancel => Some(self.target - self.from),
            NavPhase::Idle | NavPhase::Programmatic => None,
        };
        CrossActivitySample {
            size,
            pixels_per_point,
            pop: progress.is_some()
                || (self.phase == NavPhase::Programmatic && self.from > self.target),
            phase: self.phase,
            elapsed_seconds: if now.is_finite()
                && (released || self.phase == NavPhase::Programmatic)
            {
                (now - self.started).max(0.0) as f32
            } else {
                0.0
            },
            release_velocity: if released { self.release_velocity } else { 0.0 },
            gesture: progress.map(|progress| CrossActivityGesture {
                progress: progress.clamp(0.0, MAX_PROGRESS),
                edge: CrossActivityEdge::Left,
                touch_delta_y: 0.0,
            }),
        }
    }

    /// A cancelled gesture keeps both pages paused until the spring returns
    /// to rest. A committed gesture hands control to the new top immediately.
    pub fn gesture_dragging(&self) -> bool {
        matches!(self.phase, NavPhase::Gesture | NavPhase::Cancel)
    }

    pub(super) fn lifecycle_for(&self, index: usize, removing: bool) -> NavEntryLifecycle {
        self.parent_lifecycle.min(super::nav_max_lifecycle_for(
            self.depth - index as f32,
            removing,
            self.gesture_dragging(),
        ))
    }

    /// Fractional top index, including a leaving page until it clears the viewport.
    pub fn depth(&self) -> f32 {
        self.depth
    }

    /// Signed derivative of depth in pages per second.
    pub fn velocity(&self) -> f32 {
        self.velocity
    }

    /// Progress toward revealing the previous entry, including the release
    /// settle even after the logical top has already changed.
    pub fn progress(&self) -> f32 {
        let top = if self.phase == NavPhase::Commit {
            self.target + 1.0
        } else {
            self.target
        };
        (top - self.depth).clamp(0.0, 1.0)
    }

    fn finish(&mut self) {
        self.phase = NavPhase::Idle;
        self.depth = self.target;
        self.velocity = 0.0;
    }

    /// Sample the analytic curve, independent of the frame rate.
    pub fn advance(&mut self, now: f64) {
        if matches!(self.phase, NavPhase::Idle | NavPhase::Gesture) || !now.is_finite() {
            return;
        }
        let t = (now - self.started).max(0.0) as f32;
        // Reconciliation, a second layout pass and an interrupting grab can
        // sample the same frame. Reuse the already evaluated depth and slope.
        if t == self.sampled_elapsed {
            return;
        }
        self.sampled_elapsed = t;
        let distance = self.from - self.target;
        if let Curve::Spring { omega } = self.curve {
            // Exact critically damped spring. Velocity at t=0 is the release
            // velocity or the derivative of the interrupted transition.
            let decay = (-omega * t).exp();
            let travel = (self.seed + omega * distance) * t;
            self.depth = self.target + (distance + travel) * decay;
            self.velocity = (self.seed - omega * travel) * decay;
            if !self.depth.is_finite()
                || (self.depth - self.target).abs() < VISIBILITY_THRESHOLD
                    && self.velocity.abs() < VISIBILITY_THRESHOLD * omega
            {
                self.finish();
            }
            return;
        }
        let activity = matches!(self.curve, Curve::CrossActivity);
        let duration = if activity {
            CROSS_ACTIVITY_DURATION
        } else {
            NAV_DURATION.as_secs_f32()
        };
        if t >= duration {
            self.finish();
            return;
        }
        let (progress, speed) = if activity {
            activity_tween(t)
        } else {
            let (progress, slope) = settle_sample(t / duration);
            (progress, slope / duration)
        };
        self.depth = self.from - distance * progress;
        self.velocity = -distance * speed;
    }

    fn settle(&mut self, now: f64, phase: NavPhase, target: f32, velocity: f32) {
        self.target = target;
        self.started = now;
        self.sampled_elapsed = -1.;
        self.from = self.depth;
        self.phase = phase;
        let distance = self.from - target;
        if distance == 0.0 || !now.is_finite() {
            self.finish();
            return;
        }
        let full_step =
            phase == NavPhase::Programmatic && velocity == 0.0 && distance.abs() >= 0.999;
        if full_step || (self.cross_activity && phase == NavPhase::Commit) {
            self.curve = if self.cross_activity {
                Curve::CrossActivity
            } else {
                Curve::Tween
            };
            // The release speed drives the predictive overlay only. A fixed
            // duration tween has its own derivative and cannot take a seed.
            self.velocity = 0.0;
            return;
        }
        let omega = if self.cross_activity && phase == NavPhase::Cancel {
            CROSS_ACTIVITY_CANCEL_STIFFNESS.sqrt()
        } else {
            STIFFNESS.sqrt()
        };
        self.curve = Curve::Spring { omega };
        // Select the curve using the live velocity first. Reversing a running
        // transition still uses the spring, but never drifts away from target.
        let velocity = if phase == NavPhase::Programmatic && velocity * distance > 0.0 {
            0.0
        } else {
            velocity
        };
        // Bound only a seed that would take the spring through its endpoint.
        let limit = -omega * distance;
        self.seed = if distance > 0.0 {
            velocity.max(limit)
        } else {
            velocity.min(limit)
        };
        self.velocity = self.seed;
    }

    pub fn animate_to(&mut self, index: usize, now: f64) {
        self.advance(now);
        // Reconciliation can see the target of a gesture commit that already
        // owns the settle. Preserve its release state, clock and phase.
        if self.target == index as f32 && self.phase != NavPhase::Gesture {
            return;
        }
        self.settle(now, NavPhase::Programmatic, index as f32, self.velocity);
    }

    /// Replacing a route at the same depth supersedes its gesture. A
    /// programmatic push to that depth keeps its original curve and clock.
    pub(super) fn replace_top(&mut self, now: f64) {
        self.advance(now);
        if matches!(
            self.phase,
            NavPhase::Gesture | NavPhase::Cancel | NavPhase::Commit
        ) {
            self.settle(now, NavPhase::Programmatic, self.target, self.velocity);
        }
    }

    /// Grab the current position, including an unfinished push or pop.
    pub fn begin_back(&mut self, now: f64) -> bool {
        if self.target < 1.0 || self.phase == NavPhase::Gesture || !now.is_finite() {
            return false;
        }
        self.advance(now);
        // During a multi-push the logical top might still be several pages
        // offscreen. Wait for it to enter before allowing a one-page gesture.
        if self.target - self.depth > MAX_PROGRESS {
            return false;
        }
        self.from = self.depth;
        self.velocity = 0.0;
        self.phase = NavPhase::Gesture;
        true
    }

    /// Apply absolute finger travel since the grab. Only a committed pop can
    /// reach the boundary at which the outgoing page is unloaded.
    pub fn predict_back(&mut self, travel: f32) {
        if self.phase == NavPhase::Gesture && travel.is_finite() {
            let anchor = self.target - self.from;
            let progress = (anchor + travel).clamp(anchor.min(0.0), MAX_PROGRESS);
            self.depth = self.target - progress;
        }
    }

    /// Resolve a gesture once. The caller removes one logical entry on commit.
    pub fn release_back(&mut self, now: f64, commit: bool, velocity: f32) {
        if self.phase != NavPhase::Gesture {
            return;
        }
        let velocity = if velocity.is_finite() { velocity } else { 0.0 };
        self.release_velocity = velocity;
        if commit {
            self.settle(now, NavPhase::Commit, self.target - 1.0, -velocity);
        } else {
            self.settle(now, NavPhase::Cancel, self.target, (-velocity).min(0.0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(driver: &NavDriver, now: f64) -> CrossActivitySample {
        driver.cross_activity_sample(egui::vec2(400.0, 850.0), 1.75, now)
    }

    #[test]
    fn repeated_samples_and_a_same_frame_retarget_preserve_the_new_clock() {
        for cross in [false, true] {
            let mut d = NavDriver::new(0);
            d.set_cross_activity(cross);
            d.animate_to(1, 0.);
            d.advance(0.125);
            let initial = (d.depth(), d.velocity());
            d.advance(0.125);
            assert_eq!((d.depth(), d.velocity()), initial);
            assert!(d.begin_back(0.125));
            d.predict_back(0.);
            assert!((d.depth() - initial.0).abs() < 1e-6);
            d.release_back(0.125, false, 0.);
            let mut direct = d;
            for frame in 1..=45 {
                let time = 0.125 + frame as f64 / 360.;
                d.advance(time);
                d.advance(time);
            }
            direct.advance(0.25);
            assert!(d.depth() > initial.0);
            assert_eq!(d.depth(), direct.depth());
            assert_eq!(d.velocity(), direct.velocity());
        }
    }

    #[test]
    fn activity_full_steps_share_the_clock_in_both_directions() {
        for (from, to) in [(0, 3), (3, 0)] {
            let mut d = NavDriver::new(from);
            d.set_cross_activity(true);
            d.animate_to(to, 1.0);
            d.advance(1.075);
            let push = to > from;
            assert!((d.depth() - if push { 1.2 } else { 1.8 }).abs() < 0.0001);
            d.set_cross_activity(true);
            d.animate_to(to, 1.1);
            let s = sample(&d, 1.1);
            assert_eq!(s.phase, NavPhase::Programmatic);
            assert_eq!(s.pop, !push);
            assert!(s.gesture.is_none());
            assert_eq!(s.elapsed_seconds, 0.1);
            assert!((d.depth() - 3.0 * s.depth_fraction()).abs() < 1e-6);
            assert_eq!(d.velocity() > 0.0, push);
            let mut left = d;
            let mut right = d;
            left.advance(1.0998);
            right.advance(1.1002);
            assert!((d.velocity() - (right.depth() - left.depth()) / 0.0004).abs() < 0.01);
            d.advance(1.449);
            assert_eq!(d.phase(), NavPhase::Programmatic);
            d.advance(1.45);
            assert_eq!(d.phase(), NavPhase::Idle);
            assert_eq!(d.depth(), to as f32);
            assert_eq!(d.velocity(), 0.0);
        }
    }

    #[test]
    fn activity_commit_freezes_the_gesture_and_reserves_speed_for_the_overlay() {
        let mut d = NavDriver::new(2);
        d.set_cross_activity(true);
        assert!(d.begin_back(0.5));
        d.predict_back(0.25);
        let drag = sample(&d, 0.8);
        assert_eq!(drag.size, egui::vec2(400.0, 850.0));
        assert_eq!(drag.pixels_per_point, 1.75);
        assert_eq!(drag.elapsed_seconds, 0.0);
        assert_eq!(
            drag.gesture,
            Some(CrossActivityGesture {
                progress: 0.25,
                edge: CrossActivityEdge::Left,
                touch_delta_y: 0.0,
            })
        );
        let mut slow = d;
        slow.release_back(1.0, true, 0.0);
        d.release_back(1.0, true, 4.0);
        assert_eq!(d.velocity(), 0.0);
        d.animate_to(1, 1.06);
        slow.advance(1.06);
        let s = sample(&d, 1.06);
        assert_eq!(s.phase, NavPhase::Commit);
        assert_eq!(s.gesture, drag.gesture);
        assert_eq!(s.release_velocity, 4.0);
        assert_eq!(s.elapsed_seconds, 0.06);
        assert!((d.depth() - 1.0 - s.depth_fraction()).abs() < 1e-6);
        assert_eq!(d.depth(), slow.depth());
        assert_eq!(d.velocity(), slow.velocity());
        assert!(s.frame(true).scale < sample(&slow, 1.06).frame(true).scale);
        d.advance(1.45);
        assert_eq!(d.phase(), NavPhase::Idle);
        assert_eq!(d.depth(), 1.0);
        assert_eq!(sample(&d, 1.45).gesture, None);
        assert_eq!(sample(&d, 1.45).release_velocity, 0.0);
    }

    #[test]
    fn activity_cancel_follows_the_stiffer_spring_and_keeps_the_signed_release() {
        for velocity in [-2.0_f32, 0.4] {
            let mut d = NavDriver::new(1);
            d.set_cross_activity(true);
            assert!(d.begin_back(0.0));
            d.predict_back(0.375);
            d.release_back(0.3, false, velocity);
            assert_eq!(d.velocity(), -velocity.max(0.0));
            d.advance(0.35);
            let s = sample(&d, 0.35);
            assert_eq!(s.phase, NavPhase::Cancel);
            assert_eq!(s.gesture.unwrap().progress, 0.375);
            assert_eq!(s.release_velocity, velocity);
            assert!((d.depth() - s.depth_fraction()).abs() < 1e-6);
            d.advance(0.55);
            assert_eq!(d.phase(), NavPhase::Idle);
            assert_eq!(d.depth(), 1.0);
        }
    }

    #[test]
    fn activity_retarget_uses_live_spring_and_mode_changes_apply_to_next_settle() {
        let mut d = NavDriver::new(0);
        d.set_cross_activity(true);
        d.animate_to(1, 0.0);
        d.advance(0.12);
        let (x, v) = (d.depth(), d.velocity());
        let mut forward = d;
        forward.animate_to(2, 0.12);
        assert_eq!((forward.depth(), forward.velocity()), (x, v));
        let mut reverse = d;
        reverse.animate_to(0, 0.12);
        assert_eq!((reverse.depth(), reverse.velocity()), (x, 0.0));
        reverse.advance(0.19);
        let wt = STIFFNESS.sqrt() * 0.07;
        assert!((reverse.depth() - x * (1.0 + wt) * (-wt).exp()).abs() < 1e-6);
        d.set_cross_activity(false);
        d.advance(0.45);
        assert_eq!(d.phase(), NavPhase::Idle);
        d.animate_to(0, 1.0);
        d.advance(1.45);
        assert_eq!(d.phase(), NavPhase::Programmatic);
        d.advance(1.5);
        assert_eq!(d.phase(), NavPhase::Idle);
    }

    #[test]
    fn velocity_wins_over_position() {
        assert!(nav_back_commit_decision(0.02, 1.0));
        assert!(!nav_back_commit_decision(0.98, -1.0));
        assert!(nav_back_commit_decision(0.5, -0.99));
        assert!(!nav_back_commit_decision(0.49, 0.99));
    }

    #[test]
    fn reversing_a_running_push_removes_only_opposing_momentum() {
        let mut driver = NavDriver::new(0);
        driver.animate_to(1, 0.0);
        driver.advance(0.12);
        let position = driver.depth();
        let velocity = driver.velocity();
        assert!(velocity > 0.0);
        let mut forward = driver;
        forward.animate_to(2, 0.12);
        assert_eq!(forward.velocity(), velocity);
        driver.animate_to(0, 0.12);
        assert_eq!(driver.depth(), position);
        assert_eq!(driver.velocity(), 0.0);
        for frame in 1..=36 {
            let previous = driver.depth();
            driver.advance(0.12 + frame as f64 * 0.016);
            assert!((0.0..=previous).contains(&driver.depth()));
        }
        assert_eq!(driver.phase(), NavPhase::Idle);
        assert_eq!(driver.depth(), 0.0);
    }

    #[test]
    fn rapid_retargets_finish_on_the_programmatic_timescale() {
        let mut driver = NavDriver::new(0);
        for step in 0..5 {
            driver.animate_to(1 - step % 2, step as f64 * 0.25);
        }
        driver.advance(1.400);
        assert!(1.0 - driver.depth() <= 0.02);
        driver.advance(1.560);
        assert_eq!(driver.phase(), NavPhase::Idle);
        assert_eq!(driver.depth(), 1.0);
    }

    #[test]
    fn duplicate_commit_target_keeps_the_release_spring() {
        let mut driver = NavDriver::new(1);
        assert!(driver.begin_back(0.0));
        driver.predict_back(0.55);
        driver.release_back(0.2, true, 1.7);
        let mut uninterrupted = driver;
        driver.animate_to(0, 0.23);
        assert_eq!(driver.phase(), NavPhase::Commit);
        driver.advance(0.31);
        uninterrupted.advance(0.31);
        assert_eq!(driver.depth(), uninterrupted.depth());
        assert_eq!(driver.velocity(), uninterrupted.velocity());
    }

    #[test]
    fn interrupt_push_then_commit_without_jumps_or_overshoot() {
        let mut d = NavDriver::new(0);
        d.animate_to(1, 0.0);
        d.advance(0.1);
        let before = d.depth();
        assert!(d.velocity() > 0.0 && d.begin_back(0.1));
        d.predict_back(0.0);
        assert!((d.depth() - before).abs() < 1e-6);
        d.predict_back(0.1);
        assert!((d.depth() - before + 0.1).abs() < 1e-6);
        d.predict_back(f32::NAN);
        let release = d.depth();
        d.release_back(0.2, true, 2.0);
        assert_eq!(d.depth(), release);
        assert_eq!(d.velocity(), -2.0);
        for i in 1..=100 {
            let previous = d.depth();
            d.advance(0.2 + i as f64 / 100.0);
            assert!((0.0..=previous).contains(&d.depth()));
        }
        assert_eq!(d.phase(), NavPhase::Idle);
        assert_eq!(d.depth(), 0.0);
    }

    #[test]
    fn interrupted_tween_preserves_speed_and_cancel_returns_to_rest() {
        let mut d = NavDriver::new(2);
        d.animate_to(3, 0.0);
        d.advance(0.1);
        let sample = (d.depth(), d.velocity());
        d.animate_to(4, 0.1);
        assert_eq!((d.depth(), d.velocity()), sample);
        d.advance(1.2);
        assert!(d.begin_back(1.2));
        d.predict_back(1.5);
        assert!(d.depth() > 3.0);
        d.predict_back(0.3);
        d.release_back(1.3, false, 0.4);
        assert_eq!(d.phase(), NavPhase::Cancel);
        assert_eq!(d.velocity(), -0.4);
        d.advance(1.38);
        assert!(d.depth() > 3.7 && d.depth() < 4.0);
        d.advance(2.5);
        assert_eq!(d.depth(), 4.0);
        assert_eq!(d.velocity(), 0.0);
    }

    #[test]
    fn pop_can_be_grabbed_while_the_outgoing_page_is_still_visible() {
        let mut d = NavDriver::new(2);
        d.animate_to(1, 0.0);
        d.advance(0.1);
        let old = d.depth();
        assert!(d.begin_back(0.1));
        d.predict_back(-0.5);
        assert!((d.depth() - old).abs() < 1e-6);
        d.predict_back(0.8);
        assert!((d.depth() - old + 0.8).abs() < 1e-6);
        d.release_back(0.2, true, 200.0);
        d.advance(0.3);
        assert!(d.depth() > 0.0);
        d.advance(1.2);
        assert_eq!(d.depth(), 0.0);
    }
}
