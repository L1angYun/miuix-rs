// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::VecDeque;

// Compose UI VelocityTracker1D: the most recent contiguous run of samples.
const HISTORY_SIZE: usize = 20;
const HORIZON: f64 = 0.100;
const STOPPED_AFTER: f64 = 0.040;

/// One-axis equivalent of the velocity trackers used by NavSwipeDismiss
/// and PagerGestureUtils. Sampling is cheap. Fit only on release, when a
/// reversal near the end must outweigh travel earlier in the gesture.
#[derive(Clone, Debug, Default)]
pub(crate) struct GestureVelocity {
    // Down alone and coalesced input need no heap allocation.
    latest: Option<(f64, f32)>,
    samples: VecDeque<(f64, f32)>,
}

impl GestureVelocity {
    pub(crate) fn add(&mut self, time: f64, position: f32) {
        if !time.is_finite() || !position.is_finite() {
            return;
        }
        // Only the final position at an egui timestamp supplies a distinct
        // point on the time axis, even for a move and lift in one batch.
        let Some(previous) = self.latest.replace((time, position)) else {
            return;
        };
        if time == previous.0 {
            return;
        }
        if time < previous.0 || time > previous.0 + STOPPED_AFTER {
            self.samples.clear();
            return;
        }
        while self.samples.len() >= HISTORY_SIZE - 1
            || self
                .samples
                .front()
                .is_some_and(|&(t, _)| time > t + HORIZON)
        {
            self.samples.pop_front();
        }
        self.samples.push_back(previous);
    }

    pub(crate) fn velocity(&self) -> Option<f32> {
        let (end, last) = self.latest?;
        let &(start, first) = self.samples.front()?;
        let span = end - start;
        if span < 0.001 {
            return None;
        }
        let average = (last - first) / span as f32;
        // A stationary UP is a timestamp for expiry, not a new movement.
        // With too few motion samples, retain the measured displacement
        // over the whole interval (including any short hold).
        let mut points = self.samples.iter().rev().copied().peekable();
        let mut origin = end;
        while let Some((time, _)) = points.next_if(|&(_, x)| x == last) {
            origin = time;
        }
        if points.len() < 2 {
            return Some(average);
        }

        // Quadratic least-squares fit at t=0 (the last movement). Subtract
        // the mean from t, t² and x to eliminate the constant coefficient.
        let n = (points.len() + 1) as f64;
        let (mut t1, mut t2, mut t3, mut t4) = (0., 0., 0., 0.);
        let (mut x0, mut x1, mut x2) = (0., 0., 0.);
        let mut previous = (origin, last);
        let (mut min_speed, mut max_speed) = (0_f64, 0_f64);
        for (time, position) in points {
            let speed = f64::from(previous.1 - position) / (previous.0 - time);
            min_speed = min_speed.min(speed);
            max_speed = max_speed.max(speed);
            previous = (time, position);
            let t = time - origin;
            let x = f64::from(position - last);
            t1 += t;
            t2 += t * t;
            t3 += t * t * t;
            t4 += t * t * t * t;
            x0 += x;
            x1 += x * t;
            x2 += x * t * t;
        }
        let a = t2 - t1 * t1 / n;
        let b = t3 - t1 * t2 / n;
        let c = t4 - t2 * t2 / n;
        let det = a * c - b * b;
        if det <= f64::EPSILON * a * c {
            return Some(average);
        }
        let slope = ((x1 - x0 * t1 / n) * c - (x2 - x0 * t2 / n) * b) / det;
        // Sparse, uneven frames mustn't invent a reverse fling from
        // monotone movement, or exceed the fastest observed segment.
        Some(slope.clamp(min_speed, max_speed) as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_coalesced_move_has_one_timestamp_and_a_pause_expires_velocity() {
        let mut v = GestureVelocity::default();
        v.add(0., 0.);
        v.add(0.02, 100.);
        v.add(0.02, 20.);
        assert_eq!(v.velocity(), Some(1000.));
        v.add(0.04, 40.);
        assert!((v.velocity().unwrap() - 1000.).abs() < 0.01);
        v.add(0.2, 40.);
        assert_eq!(v.velocity(), None);
    }

    #[test]
    fn taps_stay_inline_and_a_gap_restarts_the_velocity_window() {
        let mut v = GestureVelocity::default();
        v.add(0., 0.);
        v.add(0., 3.);
        assert_eq!(v.samples.capacity(), 0);
        v.add(0.04, 43.);
        assert_eq!(v.velocity(), Some(1000.));
        v.add(0.081, 43.);
        assert_eq!(v.velocity(), None);
        v.add(0.101, 33.);
        assert_eq!(v.velocity(), Some(-500.));
        v.add(0.080, 100.);
        assert_eq!(v.velocity(), None);
    }

    #[test]
    fn fast_displays_fit_the_latest_twenty_points_including_the_last_batch() {
        let mut v = GestureVelocity::default();
        for sample in 0..=30 {
            let time = sample as f64 / 360.;
            v.add(time, 150.);
            v.add(
                time,
                if sample <= 10 {
                    0.
                } else {
                    (30 - sample) as f32
                },
            );
        }
        assert_eq!(v.samples.len(), HISTORY_SIZE - 1);
        assert!((v.velocity().unwrap() + 360.).abs() < 0.001);
    }

    #[test]
    fn braking_without_reversing_cannot_produce_an_opposing_fling() {
        for sign in [-1., 1.] {
            let mut v = GestureVelocity::default();
            v.add(0., 0.);
            v.add(0.02, 100. * sign);
            v.add(0.04, 101. * sign);
            assert_eq!(v.velocity(), Some(0.));
        }
    }
}
