// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from SheetMotion.kt, BottomSheetContentLayout.kt and
// DialogMotion.kt's findExitThresholdMillis (Apache-2.0).

use std::f32::consts::{PI, TAU};

/// Closed-form underdamped Folme spring, shared by layout and the scrim clock.
#[derive(Clone, Copy)]
pub(super) struct Spring {
    omega: f32,
    decay: f32,
    frequency: f32,
}

impl Spring {
    pub(super) fn slide() -> Self {
        Self::new(0.9, 0.38)
    }

    pub(super) fn new(damping: f32, response: f32) -> Self {
        let omega = TAU / response;
        let decay = damping * omega;
        Self {
            omega,
            decay,
            frequency: (omega * omega - decay * decay).sqrt(),
        }
    }

    fn sample(self, x: f32, v: f32, dt: f32) -> (f32, f32) {
        let envelope = (-self.decay * dt).exp();
        let (sin, cos) = (self.frequency * dt).sin_cos();
        let s = sin / self.frequency;
        (
            envelope * (x * cos + (v + self.decay * x) * s),
            envelope * (v * cos - (self.omega * self.omega * x + self.decay * v) * s),
        )
    }

    pub(super) fn step(self, y: f32, v: f32, target: f32, dt: f32) -> (f32, f32) {
        let (x, v) = self.sample(y - target, v, dt);
        if x.abs() < 0.01 && v.abs() < 0.01 * self.omega {
            (target, 0.)
        } else {
            (target + x, v)
        }
    }

    /// First crossing, rounded up to a millisecond as in the Compose tween.
    /// At half a damped period the sine term vanishes and displacement
    /// changes sign, even when the slide initially moves away from the exit.
    fn exit_millis(self, y: f32, v: f32, target: f32, limit: f32) -> u32 {
        if y >= limit {
            return 0;
        }
        let mut lo = 1;
        let mut hi = (1000. * PI / self.frequency).ceil() as u32;
        while lo < hi {
            let mid = (lo + hi) / 2;
            let (x, _) = self.sample(y - target, v, mid as f32 / 1000.);
            if x >= limit - target {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        hi
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Exit {
    pub(super) held: f32,
    pub(super) drag_alpha: f32,
    target: f32,
    limit: f32,
    glass: bool,
    from: f32,
    start: f32,
    end: f32,
}

impl Exit {
    pub(super) fn new(held: f32, drag_alpha: f32) -> Self {
        Self {
            held,
            drag_alpha,
            ..Self::default()
        }
    }

    /// The slide is added to the stationary downward drag. Only solve
    /// once per exit, or when resizing changes the remaining travel.
    pub(super) fn target(
        &mut self,
        travel: f32,
        limit: f32,
        glass: bool,
        elapsed: f32,
        position: (f32, f32),
    ) -> f32 {
        let target = travel + self.held;
        if self.target != target || self.limit != limit || self.glass != glass {
            let (y, v) = position;
            let millis = Spring::slide().exit_millis(y, v, target, limit);
            // Keep the current point on the easing curve across a resize.
            // The launcher cap is measured from the original dismissal.
            self.from = if self.target > 0. {
                self.fraction(elapsed)
            } else {
                0.
            };
            self.target = target;
            self.limit = limit;
            self.glass = glass;
            self.start = elapsed;
            self.end = elapsed + millis as f32 / 1000.;
            if glass {
                self.end = self.end.min(0.25);
            }
        }
        target
    }

    fn fraction(self, elapsed: f32) -> f32 {
        if elapsed >= self.end {
            1.
        } else {
            self.from + (1. - self.from) * (elapsed - self.start) / (self.end - self.start)
        }
    }

    pub(super) fn alpha(self, elapsed: f32) -> f32 {
        let t = self.fraction(elapsed);
        if self.glass {
            1. - t.powi(3)
        } else {
            (1. - t).powi(3)
        }
    }
}
