// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from ListPopupDefaults and ListPopupLayout.kt (Apache-2.0).

use crate::SinOutEasing;
use egui::{Vec2, vec2};

#[derive(Clone, Default)]
struct Spring {
    x: f32,
    v: f32,
}

impl Spring {
    fn advance(&mut self, dt: f32, target: f32) {
        // Closed form of the unit-mass spring. Carry velocity across reversals.
        let stiffness = 362.5_f32;
        let decay = 0.82 * stiffness.sqrt();
        let frequency = (stiffness - decay * decay).sqrt();
        let envelope = (-decay * dt).exp();
        let (sin, cos) = (frequency * dt).sin_cos();
        let x = self.x - target;
        let s = sin / frequency;
        self.x = target + envelope * (x * cos + (self.v + decay * x) * s);
        self.v = envelope * (self.v * cos - (stiffness * x + decay * self.v) * s);
        if (self.x - target).abs() < 0.001 && self.v.abs() < 0.01 {
            self.x = target;
            self.v = 0.;
        }
    }
}

// Compose's default tween uses cubic-bezier(0.4, 0, 0.2, 1).
pub(crate) fn fade(t: f32) -> f32 {
    if t == 0. || t == 1. {
        return t;
    }
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..13 {
        let u = (lo + hi) * 0.5;
        if u * (1.2 + u * (1.6 * u - 1.8)) < t {
            lo = u;
        } else {
            hi = u;
        }
    }
    lo * lo * (3. - 2. * lo)
}

#[derive(Clone, Default)]
pub(crate) struct Motion {
    pub open: bool,
    last: f64,
    changed: f64,
    from: Vec2,
    opacity: Vec2,
    reveal: Spring,
    back: Spring,
    resetting: bool,
}

impl Motion {
    pub fn update(&mut self, now: f64, open: bool, back: f32, animate: bool) {
        let mut dt = (now - self.last).clamp(0., 1.) as f32;
        self.last = now;
        // A settled list or cascade can be repainted by its surrounding
        // page. Keep its clock current without solving the springs again.
        if open && self.open && self.back.x == back && !self.moving() {
            return;
        }
        if self.open != open {
            if open {
                self.back = Spring::default();
                self.resetting = false;
            }
            self.open = open;
            self.changed = now;
            self.from = self.opacity;
            dt = 0.;
        }
        let goal = f32::from(open);
        self.resetting = open && back == 0. && animate;
        if !animate {
            self.opacity = Vec2::splat(goal);
            self.reveal = Spring { x: goal, v: 0. };
            self.back = Spring { x: back, v: 0. };
            return;
        }
        self.reveal.advance(dt, goal);
        if back > 0. {
            self.back = Spring { x: back, v: 0. };
        } else if open {
            self.back.advance(dt, 0.);
        }
        let elapsed = (now - self.changed) as f32;
        let t = |enter: f32| (elapsed / if open { enter } else { 0.15 }).clamp(0., 1.);
        self.opacity = vec2(
            egui::lerp(self.from.x..=goal, fade(t(0.2))),
            egui::lerp(self.from.y..=goal, SinOutEasing.transform(t(0.3))),
        );
    }

    pub fn finished(&self) -> bool {
        !self.open && self.opacity.x <= 0.
    }

    pub fn moving(&self) -> bool {
        !self.open
            || self.opacity != Vec2::splat(1.)
            || self.reveal.x != 1.
            || self.reveal.v != 0.
            || (self.resetting && (self.back.x != 0. || self.back.v != 0.))
    }

    pub fn values(&self) -> (f32, f32, f32) {
        let remaining = 1. - self.back.x.clamp(0., 1.);
        (
            self.reveal.x * remaining,
            self.opacity.x * remaining,
            self.opacity.y * remaining,
        )
    }
}
