// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from DialogMotion.kt and DialogContentLayout.kt (Apache-2.0).
use crate::easing::{DecelerateEasing, SpringSpec, folme_spring};

/// Advance an underdamped spring and preserve its velocity when reversing.
fn spring(spec: SpringSpec, x: f32, v: f32, dt: f32) -> (f32, f32) {
    let decay = spec.damping_ratio * spec.stiffness.sqrt();
    let w = (spec.stiffness - decay * decay).sqrt();
    let (s, c) = (w * dt).sin_cos();
    let envelope = (-decay * dt).exp();
    (
        envelope * (x * c + (v + decay * x) * s / w),
        envelope * (v * c - (decay * v + spec.stiffness * x) * s / w),
    )
}

fn glass_dim_duration(spec: SpringSpec, position: f32, velocity: f32, threshold: f32) -> f32 {
    // Glass dimExitSpec caps the time to the off-screen threshold at 100 ms.
    // Search only this part of the trajectory, rounded up to whole milliseconds.
    let mut lo = 1;
    let mut hi = 100;
    while lo < hi {
        let mid = (lo + hi) / 2;
        if spring(spec, position, velocity, mid as f32 / 1000.).0 <= threshold {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    hi as f32 / 1000.
}

#[derive(Clone, Copy, Default)]
pub(super) struct Motion {
    open: bool,
    glass: bool,
    interrupted: bool,
    pub position: f32,
    alpha: f32,
    alpha_from: f32,
    alpha_velocity: f32,
    pub dim: f32,
    skip_dim: bool,
    pub back: f32,
    velocity: f32,
    start: f64,
    previous_ms: u64,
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
    pub fn set_preset(&mut self, preset: super::DialogMotion, dim: bool) {
        self.glass = preset == super::DialogMotion::Glass;
        // LaunchedEffect(show) only starts a dim job when enabled at launch.
        self.skip_dim = !dim;
    }

    #[cfg(test)]
    pub fn new(glass: bool) -> Self {
        Self {
            glass,
            ..Self::default()
        }
    }

    pub fn is_open(self) -> bool {
        self.open
    }

    pub fn start_clock(&mut self, now: f64) {
        self.start = now;
        self.previous_ms = 0;
    }

    fn glass_exit(self) -> SpringSpec {
        folme_spring(
            0.97,
            if self.interrupted { 0.45 } else { 0.33 },
            Some(0.001),
        )
    }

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
        if changed {
            self.centered_at_start = centered;
            self.open = open;
            self.from = self.position;
            self.alpha_from = self.alpha;
            self.alpha_velocity = 0.;
            self.dim_from = self.dim;
            self.start_clock(now);
            self.cancelling = false;
            if open {
                self.back = 0.;
                self.back_dim = 0.;
                if !centered {
                    // The compact panel is opaque, even if it becomes
                    // centered before its slide reaches the resting position.
                    self.alpha = 1.;
                }
            } else {
                self.interrupted = self.position != 1. || self.velocity != 0.;
                if centered || !self.glass {
                    self.velocity = 0.;
                }
                // A compact panel exits one dp before the edge. Keep any
                // committed back translation, including during a spring exit.
                self.threshold = if centered {
                    0.
                } else {
                    (self.back + distance.max(1.).recip()).min(1.)
                };
                self.exit_dim = if self.glass && !centered {
                    glass_dim_duration(
                        self.glass_exit(),
                        self.position,
                        self.velocity,
                        self.threshold,
                    )
                } else if self.glass {
                    0.10
                } else if centered {
                    0.35
                } else {
                    let fraction = (self.threshold / self.from.max(0.001)).min(1.);
                    (200. * (1. - fraction.cbrt())).ceil().max(1.) / 1000.
                };
            }
        }
        if !animate {
            self.position = f32::from(open);
            self.alpha = self.position;
            self.alpha_velocity = 0.;
            if !open || !self.skip_dim {
                self.dim = self.position;
            }
            self.dim_from = self.dim;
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
            let dim_progress = if self.glass {
                (elapsed / 0.10).min(1.)
            } else {
                eased(0.30)
            };
            if !self.skip_dim {
                self.dim = egui::lerp(self.dim_from..=1., dim_progress);
            }
            let damping = if self.centered_at_start {
                0.8
            } else if self.glass {
                0.84
            } else {
                0.82
            };
            self.advance_spring(folme_spring(damping, 0.30, Some(0.001)), 1., now);
        } else {
            if self.glass && !self.centered_at_start {
                self.advance_spring(self.glass_exit(), 0., now);
            } else {
                let remaining = 1. - eased(0.20);
                self.position = self.from * remaining;
                if self.centered_at_start {
                    self.alpha = self.alpha_from * remaining;
                }
            }
            let dim_progress = if self.glass {
                (elapsed / self.exit_dim).min(1.)
            } else {
                eased(self.exit_dim)
            };
            if !self.skip_dim {
                self.dim = self.dim_from * (1. - dim_progress);
            }
            if self.position <= self.threshold && (!self.centered_at_start || self.alpha <= 0.) {
                self.position = 0.;
                self.alpha = 0.;
                self.dim = 0.;
                self.velocity = 0.;
            }
        }
    }
    fn advance_spring(&mut self, spec: SpringSpec, target: f32, now: f64) {
        let fade_in = self.open && self.centered_at_start;
        if self.position == target
            && self.velocity == 0.
            && (!fade_in || (self.alpha == target && self.alpha_velocity == 0.))
        {
            return;
        }
        // Compose samples a spring at whole milliseconds of play time.
        // Subtract cumulative ticks, never round each frame's interval.
        // The independent tween retains its fractional elapsed time.
        let ms = std::time::Duration::try_from_secs_f64(now - self.start)
            .unwrap_or_default()
            .as_millis() as u64;
        if ms <= self.previous_ms {
            return;
        }
        let dt = (ms - self.previous_ms).min(1000) as f32 / 1000.;
        self.previous_ms = ms;
        let advance = |value: f32, velocity: f32| {
            let (x, v) = spring(spec, value - target, velocity, dt);
            if x.abs() < 0.001 && v.abs() < spec.stiffness.sqrt() * 0.001 {
                (target, 0.)
            } else {
                (target + x, v)
            }
        };
        let next = advance(self.position, self.velocity);
        if fade_in {
            // Reuse the panel sample until an interrupted compact slide
            // gives the two Animatables different starting conditions.
            (self.alpha, self.alpha_velocity) =
                if (self.alpha, self.alpha_velocity) == (self.position, self.velocity) {
                    next
                } else {
                    advance(self.alpha, self.alpha_velocity)
                };
        }
        (self.position, self.velocity) = next;
    }
    pub fn finished(self) -> bool {
        !self.open && self.position <= 0. && self.alpha <= 0.
    }
    pub fn moving(self) -> bool {
        self.position != f32::from(self.open)
            || (!self.skip_dim && self.dim != f32::from(self.open))
            || (self.centered_at_start
                && (self.alpha != f32::from(self.open) || self.alpha_velocity != 0.))
            || self.velocity != 0.
            || self.cancelling
    }
    pub fn scale(self, longer_px: f32) -> f32 {
        let start = (1. - 60. / longer_px.max(1.)).max(0.8);
        (start + (1. - start) * self.position) * (1. - 0.2 * self.back)
    }
    pub fn centered_alpha(self) -> f32 {
        self.alpha.clamp(0., 1.)
    }
    pub fn slide(self, distance: f32, ppp: f32) -> f32 {
        ((1. - self.position + self.back) * distance * ppp).round() / ppp
    }
}
