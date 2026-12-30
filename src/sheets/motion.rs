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
    pub(super) travel: f32,
    pub(super) limit: f32,
    pub(super) wait_for_settle: bool,
    glass: bool,
    end: f32,
}

impl Exit {
    pub(super) fn new(held: f32, drag_alpha: f32, wait_for_settle: bool) -> Self {
        Self {
            held,
            drag_alpha,
            wait_for_settle,
            ..Self::default()
        }
    }

    /// LaunchedEffect(show) samples the crossing and dim duration once.
    /// Run the spring in those original units until it finishes or reverses.
    pub(super) fn target(
        &mut self,
        travel: f32,
        limit: f32,
        glass: bool,
        position: (f32, f32),
    ) -> f32 {
        if self.travel == 0. {
            let (y, v) = position;
            let millis = if self.wait_for_settle {
                // SheetMotion.dimExitSpec(null) applies to both presets.
                250
            } else {
                Spring::slide().exit_millis(y, v, travel + self.held, limit)
            };
            self.travel = travel;
            self.limit = limit;
            self.glass = glass;
            self.end = millis as f32 / 1000.;
            if glass {
                self.end = self.end.min(0.25);
            }
        }
        self.travel + self.held
    }

    pub(super) fn alpha(self, elapsed: f32) -> f32 {
        let t = if elapsed >= self.end {
            1.
        } else {
            elapsed / self.end
        };
        if self.glass {
            1. - t.powi(3)
        } else {
            (1. - t).powi(3)
        }
    }
}
