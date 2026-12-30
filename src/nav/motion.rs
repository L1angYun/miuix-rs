// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from NavMotion.kt and runtime/NavDriver.kt (Apache-2.0).

use super::{
    CROSS_ACTIVITY_CANCEL_STIFFNESS, CROSS_ACTIVITY_DURATION, NAV_DURATION, NavPhase,
    driver::VISIBILITY_THRESHOLD, nav_settle_sample,
};
use std::time::Duration;

pub(super) const STIFFNESS: f32 = 300.;

#[derive(Clone, Copy, Debug)]
enum Curve {
    Spring {
        stiffness: f32,
        damping: f32,
        clamp: bool,
    },
    Tween {
        duration: Duration,
        easing: fn(f32) -> (f32, f32),
    },
}

/// Timing for a single depth change. A spring can retain an initial velocity.
#[derive(Clone, Copy, Debug)]
pub struct NavSettleSpec(Curve);

impl NavSettleSpec {
    /// Unit-mass spring. Overshoot protection bounds the velocity of a fling.
    ///
    /// # Panics
    /// Stiffness and damping ratio must be finite and positive. Underdamped
    /// springs inherently bounce and require an explicit opt-out of clamping.
    pub const fn spring(stiffness: f32, damping_ratio: f32, clamp_overshoot: bool) -> Self {
        assert!(stiffness.is_finite() && stiffness > 0.);
        assert!(damping_ratio.is_finite() && damping_ratio > 0.);
        assert!(damping_ratio >= 1. || !clamp_overshoot);
        Self(Curve::Spring {
            stiffness,
            damping: damping_ratio,
            clamp: clamp_overshoot,
        })
    }

    /// Supply the value and derivative with respect to normalized time.
    /// For instance, a quadratic ease-in returns (t², 2t). The derivative
    /// carries velocity across retargets. A zero duration snaps immediately.
    pub const fn tween(duration: Duration, easing: fn(f32) -> (f32, f32)) -> Self {
        Self(Curve::Tween { duration, easing })
    }

    pub const fn linear(duration: Duration) -> Self {
        Self::tween(duration, |t| (t, 1.))
    }

    pub(super) fn seed(self, phase: NavPhase, distance: f32, velocity: f32) -> Option<f32> {
        match self.0 {
            Curve::Tween { duration, .. } => (!duration.is_zero()).then_some(0.),
            Curve::Spring { .. } if phase == NavPhase::Programmatic && velocity * distance > 0. => {
                Some(0.)
            }
            Curve::Spring {
                stiffness,
                clamp: true,
                ..
            } if phase == NavPhase::Commit => {
                Some(velocity.max(-stiffness.sqrt() * distance.max(0.)))
            }
            Curve::Spring { .. } => Some(velocity),
        }
    }

    // One analytic sample per timestamp. None means at rest.
    pub(super) fn sample(
        self,
        from: f32,
        target: f32,
        seed: f32,
        time: f32,
        cancel: bool,
    ) -> Option<(f32, f32)> {
        let x = from - target;
        let (depth, velocity) = match self.0 {
            Curve::Tween { duration, easing } => {
                let seconds = duration.as_secs_f32();
                if time >= seconds {
                    return None;
                }
                let (progress, slope) = easing(time / seconds);
                (from - x * progress, -x * (slope / seconds))
            }
            Curve::Spring {
                stiffness, damping, ..
            } => {
                let omega = stiffness.sqrt();
                let (offset, velocity) = spring(x, seed, omega, damping, time, cancel)?;
                let depth = target + offset;
                if (depth - target).abs() < VISIBILITY_THRESHOLD
                    && velocity.abs() < VISIBILITY_THRESHOLD * omega
                {
                    return None;
                }
                (depth, velocity)
            }
        };
        (depth.is_finite() && velocity.is_finite() && !(cancel && depth >= target))
            .then_some((depth, velocity))
    }
}

fn spring(x: f32, v: f32, omega: f32, damping: f32, t: f32, cancel: bool) -> Option<(f32, f32)> {
    if damping == 1. {
        // Keep the critical path identical for both built-in presets.
        let decay = (-omega * t).exp();
        let travel = (v + omega * x) * t;
        return Some(((x + travel) * decay, (v - omega * travel) * decay));
    }
    let decay = omega * damping;
    if damping < 1. {
        let frequency = omega * (1. - damping * damping).sqrt();
        let angle = frequency * t;
        // Cancel pins the upper bound at rest. A skipped frame must not
        // reintroduce an oscillation after the first crossing.
        if cancel && angle >= (-x * frequency).atan2(v + decay * x) {
            return None;
        }
        let envelope = (-decay * t).exp();
        let (sin, cos) = angle.sin_cos();
        let s = sin / frequency;
        return Some((
            envelope * (x * cos + (v + decay * x) * s),
            envelope * (v * cos - (omega * omega * x + decay * v) * s),
        ));
    }
    // Real roots. The reciprocal avoids cancellation in the slow mode.
    let factor = damping + (damping * damping - 1.).sqrt();
    let slow = -omega / factor;
    let fast = -omega * factor;
    let a = (v - fast * x) / (slow - fast);
    let u = a * (slow * t).exp();
    let w = (x - a) * (fast * t).exp();
    Some((u + w, slow * u + fast * w))
}

/// The three independent settles governed by the topmost presented route.
#[derive(Clone, Copy, Debug)]
pub struct NavMotion {
    pub commit: NavSettleSpec,
    pub cancel: NavSettleSpec,
    pub programmatic: NavSettleSpec,
}

impl NavMotion {
    pub const DEFAULT: Self = Self {
        commit: NavSettleSpec::spring(STIFFNESS, 1., true),
        cancel: NavSettleSpec::spring(STIFFNESS, 1., true),
        programmatic: NavSettleSpec::tween(NAV_DURATION, nav_settle_sample),
    };

    pub(super) fn preset(cross_activity: bool) -> Self {
        if !cross_activity {
            return Self::DEFAULT;
        }
        let tween = NavSettleSpec::tween(
            Duration::from_secs_f32(CROSS_ACTIVITY_DURATION),
            super::cross_activity::easing_sample,
        );
        Self {
            commit: tween,
            cancel: NavSettleSpec::spring(CROSS_ACTIVITY_CANCEL_STIFFNESS, 1., true),
            programmatic: tween,
        }
    }

    pub(super) fn resolve(self, phase: NavPhase, velocity: f32, distance: f32) -> NavSettleSpec {
        match phase {
            NavPhase::Commit => self.commit,
            NavPhase::Cancel => self.cancel,
            _ if velocity == 0. && distance.abs() >= 0.999 => self.programmatic,
            // An interruption needs a live spring even if commit uses a tween.
            _ if matches!(self.commit.0, Curve::Spring { .. }) => self.commit,
            _ => Self::DEFAULT.commit,
        }
    }
}

impl Default for NavMotion {
    fn default() -> Self {
        Self::DEFAULT
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nav::NavDriver;

    #[test]
    fn interrupted_custom_tween_uses_its_slope_and_a_live_spring_in_both_directions() {
        let mut driver = NavDriver::new(0);
        driver.set_motion(Some(NavMotion {
            programmatic: NavSettleSpec::tween(Duration::from_millis(200), |t| (t * t, 2. * t)),
            commit: NavSettleSpec::linear(Duration::from_millis(40)),
            ..NavMotion::DEFAULT
        }));
        driver.animate_to(1, 0.);
        driver.advance(0.1);
        assert_eq!((driver.depth(), driver.velocity()), (0.25, 5.));
        let mut reversed = driver;
        for (d, target, speed) in [(&mut driver, 2, 5.), (&mut reversed, 0, 0.)] {
            d.animate_to(target, 0.1);
            assert_eq!((d.depth(), d.velocity()), (0.25, speed));
            d.advance(0.15);
            let x = 0.25 - target as f32;
            let w = STIFFNESS.sqrt();
            let expected = target as f32 + (x + (speed + w * x) * 0.05) * (-w * 0.05).exp();
            assert!((d.depth() - expected).abs() < 1e-6);
        }
    }

    #[test]
    fn custom_commit_limits_fling_velocity_only_when_selected() {
        for damping in [1., 2., 0.8] {
            let mut d = NavDriver::new(1);
            d.set_motion(Some(NavMotion {
                commit: NavSettleSpec::spring(100., damping, damping >= 1.),
                ..NavMotion::DEFAULT
            }));
            assert!(d.begin_back(0.));
            d.predict_back(0.5);
            d.release_back(0., true, 15.);
            assert_eq!(d.velocity(), if damping < 1. { -15. } else { -5. });
            d.advance(0.08);
            assert_eq!(d.depth() < 0., damping < 1.);
            d.advance(4.);
            assert_eq!((d.phase(), d.depth()), (NavPhase::Idle, 0.));
        }
    }

    #[test]
    fn cancel_is_pinned_at_the_first_crossing_even_across_skipped_frames() {
        let mut d = NavDriver::new(1);
        d.set_motion(Some(NavMotion {
            cancel: NavSettleSpec::spring(100., 0.25, false),
            ..NavMotion::DEFAULT
        }));
        assert!(d.begin_back(0.));
        d.predict_back(0.5);
        d.release_back(0., false, 0.);
        d.advance(0.08);
        assert!(d.depth() > 0.5 && d.depth() < 1.);
        assert_eq!(d.phase(), NavPhase::Cancel);
        for time in [0.2, 0.6] {
            let mut skipped = d;
            skipped.advance(time);
            assert_eq!((skipped.phase(), skipped.depth()), (NavPhase::Idle, 1.));
        }
    }

    #[test]
    #[should_panic]
    fn underdamped_motion_requires_explicit_bounce() {
        NavSettleSpec::spring(100., 0.8, true);
    }
}
