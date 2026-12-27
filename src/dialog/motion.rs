// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from DialogMotion.kt and DialogContentLayout.kt (Apache-2.0).
use crate::easing::{DecelerateEasing, folme_spring};
#[derive(Clone, Copy, Default)]
pub(super) struct Motion {
    open: bool,
    pub position: f32,
    pub dim: f32,
    pub back: f32,
    velocity: f32,
    start: f64,
    prev: f64,
    from: f32,
    dim_from: f32,
    back_time: f64,
    back_from: f32,
    exit_dim: f32,
    threshold: f32,
    cancelling: bool,
    centered_at_start: bool,
    pub back_dim: f32,
}
impl Motion {
    pub fn update(
        &mut self,
        now: f64,
        open: bool,
        centered: bool,
        back: f32,
        distance: f32,
        animate: bool,
    ) {
        let changed = self.open != open;
        let dt = if changed {
            0.
        } else {
            (now - self.prev).clamp(0., 1.) as f32
        };
        self.prev = now;
        if changed {
            self.centered_at_start = centered;
            self.open = open;
            self.from = self.position;
            self.dim_from = self.dim;
            self.start = now;
            self.cancelling = false;
            if open {
                self.back = 0.;
                self.back_dim = 0.;
            } else {
                self.velocity = 0.;
                // The compact panel exits one dp before the edge. Invert
                // Decelerate(1.5) to synchronize its scrim to the millisecond.
                self.threshold = if centered {
                    0.
                } else {
                    (self.back + distance.max(1.).recip()).min(1.)
                };
                self.exit_dim = if centered {
                    0.35
                } else {
                    let fraction = (self.threshold / self.from.max(0.001)).min(1.);
                    (200. * (1. - fraction.cbrt())).ceil().max(1.) / 1000.
                };
            }
        }
        if !animate {
            self.position = f32::from(open);
            self.dim = self.position;
            self.velocity = 0.;
            self.back = back;
            self.back_dim = back;
            self.cancelling = false;
            return;
        }
        if open {
            if back > 0. {
                self.back = back;
                self.back_dim = back;
                self.cancelling = false;
            } else if self.back > 0. || self.cancelling {
                if !self.cancelling {
                    self.cancelling = true;
                    self.back_from = self.back;
                    self.back_time = now;
                }
                let t = ((now - self.back_time) as f32 / 0.15).clamp(0., 1.);
                self.back = self.back_from * (1. - crate::list_popup::fade(t));
                // Kotlin awaits cancellation of the panel before restoring the dim layer.
                let dim_t = (((now - self.back_time) as f32 - 0.15) / 0.15).clamp(0., 1.);
                self.back_dim = self.back_from * (1. - crate::list_popup::fade(dim_t));
                if dim_t >= 1. {
                    self.cancelling = false;
                }
            }
        }
        let elapsed = (now - self.start).max(0.) as f32;
        let eased = |duration: f32| {
            DecelerateEasing::new(1.5).transform((elapsed / duration.max(0.001)).min(1.))
        };
        if open {
            self.dim = egui::lerp(self.dim_from..=1., eased(0.30));
            let spec = folme_spring(
                if self.centered_at_start { 0.80 } else { 0.82 },
                0.30,
                Some(0.001_f32),
            );
            let decay = spec.damping_ratio * spec.stiffness.sqrt();
            let w = (spec.stiffness - decay * decay).sqrt();
            let (s, c) = (w * dt).sin_cos();
            let envelope = (-decay * dt).exp();
            let x = self.position - 1.;
            let v = self.velocity;
            self.position = 1. + envelope * (x * c + (v + decay * x) * s / w);
            self.velocity = envelope * (v * c - (decay * v + spec.stiffness * x) * s / w);
            if (1. - self.position).abs() < 0.001 && self.velocity.abs() < 0.02 {
                self.position = 1.;
                self.velocity = 0.;
            }
        } else {
            self.position = self.from * (1. - eased(0.20));
            self.dim = self.dim_from * (1. - eased(self.exit_dim));
            if self.position <= self.threshold {
                self.position = 0.;
                self.dim = 0.;
            }
        }
    }
    pub fn finished(self) -> bool {
        !self.open && self.position <= 0.
    }
    pub fn moving(self) -> bool {
        self.position != f32::from(self.open)
            || self.dim != f32::from(self.open)
            || self.velocity != 0.
            || self.cancelling
    }
    pub fn scale(self, longer_px: f32) -> f32 {
        let start = (1. - 60. / longer_px.max(1.)).max(0.8);
        (start + (1. - start) * self.position) * (1. - 0.2 * self.back)
    }
    pub fn slide(self, distance: f32, ppp: f32) -> f32 {
        ((1. - self.position + self.back) * distance * ppp).round() / ppp
    }
}
