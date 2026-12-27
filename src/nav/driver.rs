// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of miuix-nav's NavDriver.kt and NavMotion.kt (Apache-2.0).

use super::{NAV_DURATION, settle_sample};

const STIFFNESS: f32 = 146.0;
const VISIBILITY_THRESHOLD: f32 = 0.0025;
const MAX_PROGRESS: f32 = 0.999;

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

/// One continuous depth coordinate shared by every page in a display.
/// Times use the same monotonically increasing seconds as egui's InputState.
#[derive(Clone, Copy, Debug)]
pub struct NavDriver {
    phase: NavPhase,
    depth: f32,
    velocity: f32,
    target: f32,
    from: f32,
    seed: f32,
    started: f64,
    tween: bool,
}

impl NavDriver {
    pub fn new(index: usize) -> Self {
        let depth = index as f32;
        Self {
            phase: NavPhase::Idle,
            depth,
            velocity: 0.0,
            target: depth,
            from: depth,
            seed: 0.0,
            started: 0.0,
            tween: false,
        }
    }

    pub fn phase(&self) -> NavPhase {
        self.phase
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
    /// spring even after the logical top has already changed.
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
        let distance = self.from - self.target;
        if self.tween {
            let duration = NAV_DURATION.as_secs_f32();
            if t >= duration {
                self.finish();
                return;
            }
            let (progress, slope) = settle_sample(t / duration);
            self.depth = self.from - distance * progress;
            self.velocity = -distance * slope / duration;
        } else {
            // Exact critically damped spring. Velocity at t=0 is the release
            // velocity or the derivative of the interrupted transition.
            let omega = STIFFNESS.sqrt();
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
        }
    }

    fn settle(&mut self, now: f64, phase: NavPhase, target: f32, velocity: f32) {
        self.target = target;
        self.started = now;
        self.from = self.depth;
        self.phase = phase;
        let distance = self.from - target;
        if distance == 0.0 || !now.is_finite() {
            self.finish();
            return;
        }
        self.tween = phase == NavPhase::Programmatic && velocity == 0.0 && distance.abs() >= 0.999;
        // Bound only a seed that would take the spring through its endpoint.
        let limit = -STIFFNESS.sqrt() * distance;
        self.seed = if distance > 0.0 {
            velocity.max(limit)
        } else {
            velocity.min(limit)
        };
        self.velocity = self.seed;
    }

    pub fn animate_to(&mut self, index: usize, now: f64) {
        self.advance(now);
        self.settle(now, NavPhase::Programmatic, index as f32, self.velocity);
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

    #[test]
    fn velocity_wins_over_position() {
        assert!(nav_back_commit_decision(0.02, 1.0));
        assert!(!nav_back_commit_decision(0.98, -1.0));
        assert!(nav_back_commit_decision(0.5, -0.99));
        assert!(!nav_back_commit_decision(0.49, 0.99));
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
