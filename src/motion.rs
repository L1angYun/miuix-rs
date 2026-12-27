// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//
// Rust adaptation of miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/
// basic/Switch.kt (ThumbPositionSpring) and anim/MiuixEasing.kt (folmeSpring).

//! Interruptible Miuix switch motion, stored per widget in the egui context.

use egui::{Id, Ui};
use std::f32::consts::TAU;

const DAMPING: f32 = 0.6;
const RESPONSE: f32 = 0.346;
const THRESHOLD: f32 = 0.001;
const OMEGA: f32 = TAU / RESPONSE;

#[derive(Clone, Copy)]
struct Spring {
    position: f32,
    velocity: f32,
    frame: u64,
}

impl Spring {
    fn resting(position: f32, frame: u64) -> Self {
        Self {
            position,
            velocity: 0.0,
            frame,
        }
    }

    // Exact underdamped or critically damped oscillator. Retain velocity when the target
    // changes, including a reversal between two pointer events.
    fn advance(&mut self, target: f32, dt: f32, damping: f32, omega: f32) {
        let x = self.position - target;
        let v = self.velocity;
        let decay = damping * omega;
        let frequency = omega * (1.0 - damping * damping).sqrt();
        let envelope = (-decay * dt).exp();
        let (sin, cos) = (frequency * dt).sin_cos();
        let s = if frequency == 0.0 {
            dt
        } else {
            sin / frequency
        };
        self.position = target + envelope * (x * cos + (v + decay * x) * s);
        self.velocity = envelope * (v * cos - (omega * omega * x + decay * v) * s);
        if (self.position - target).abs() < THRESHOLD && self.velocity.abs() < THRESHOLD * omega {
            self.position = target;
            self.velocity = 0.0;
        }
    }
}

/// Place a spring at `value` with no residual velocity, e.g. during a drag.
pub fn snap(ui: &Ui, id: Id, value: f32) {
    let state = Spring::resting(value, ui.ctx().cumulative_frame_nr());
    ui.data_mut(|data| data.insert_temp(id, state));
}

/// Animate a normalized scalar toward `target` using Miuix's switch spring.
///
/// Use a separate stable ID for each animated property. The first call and
/// calls with `style.animation_time == 0` immediately return the target.
/// The thumb deliberately overshoots. Clamp the result when blending colors.
pub fn spring(ui: &Ui, id: Id, target: f32) -> f32 {
    oscillator(ui, id, target, DAMPING, OMEGA)
}

/// Compose spring with unit mass, for independent press, hover and color motion.
pub(crate) fn spring_with(ui: &Ui, id: Id, target: f32, damping: f32, stiffness: f32) -> f32 {
    debug_assert!((0.0..=1.0).contains(&damping) && stiffness > 0.);
    oscillator(ui, id, target, damping, stiffness.sqrt())
}

fn oscillator(ui: &Ui, id: Id, target: f32, damping: f32, omega: f32) -> f32 {
    if ui.style().animation_time <= 0.0 {
        snap(ui, id, target);
        return target;
    }
    let frame = ui.ctx().cumulative_frame_nr();
    let dt = ui.input(|input| input.stable_dt);
    let state = ui.data_mut(|data| {
        let state = data.get_temp_mut_or_insert_with(id, || Spring::resting(target, frame));
        // Multiple layout passes in the same egui frame share one sample.
        if state.frame != frame {
            state.frame = frame;
            if state.position != target || state.velocity != 0.0 {
                state.advance(target, dt, damping, omega);
            }
        }
        *state
    });
    if state.position != target || state.velocity != 0.0 {
        ui.ctx().request_repaint();
    }
    state.position
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folme_peak_and_settle() {
        let mut spring = Spring::resting(0.0, 0);
        let peak_time = RESPONSE / (2.0 * (1.0 - DAMPING * DAMPING).sqrt());
        spring.advance(1.0, peak_time, DAMPING, OMEGA);
        assert!((spring.position - 1.09478).abs() < 0.0001);
        assert!(spring.velocity.abs() < 0.0001);
        spring.advance(1.0, 1.0, DAMPING, OMEGA);
        assert_eq!((spring.position, spring.velocity), (1.0, 0.0));
    }

    #[test]
    fn color_spring_has_a_finite_critical_damping_limit() {
        let mut spring = Spring::resting(0., 0);
        let omega = 1500_f32.sqrt();
        spring.advance(1., 1. / omega, 1., omega);
        assert!((spring.position - (1. - 2. / std::f32::consts::E)).abs() < 1e-6);
        assert!((spring.velocity - omega / std::f32::consts::E).abs() < 1e-5);
        spring.advance(1., 1., 1., omega);
        assert_eq!((spring.position, spring.velocity), (1., 0.));
    }

    #[test]
    fn time_partition_and_retarget_preserve_motion() {
        let mut a = Spring::resting(0.0, 0);
        let mut b = a;
        a.advance(1.0, 0.1, DAMPING, OMEGA);
        for _ in 0..12 {
            b.advance(1.0, 1.0 / 120.0, DAMPING, OMEGA);
        }
        assert!((a.position - b.position).abs() < 1e-5);
        assert!((a.velocity - b.velocity).abs() < 1e-4);
        let start = a.position;
        a.advance(0.0, 0.001, DAMPING, OMEGA);
        assert!(a.position > start);
        a.advance(0.0, 1.0, DAMPING, OMEGA);
        assert_eq!(a.position, 0.0);
    }

    #[test]
    fn id_isolation_drag_and_reduced_motion() {
        let ctx = egui::Context::default();
        let id = Id::new("thumb");
        for step in 0..3 {
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| match step {
                    0 => {
                        assert_eq!(spring(ui, id, 0.0), 0.0);
                        assert_eq!(spring(ui, id.with("other"), 1.0), 1.0);
                    }
                    1 => {
                        let sample = spring(ui, id, 1.0);
                        assert!(sample > 0.0 && sample < 1.0);
                        assert_eq!(spring(ui, id, 1.0), sample);
                        assert_eq!(spring(ui, id.with("other"), 1.0), 1.0);
                        snap(ui, id, 0.75);
                        assert_eq!(spring(ui, id, 0.0), 0.75);
                        ui.style_mut().animation_time = 0.0;
                        assert_eq!(spring(ui, id, 0.0), 0.0);
                    }
                    _ => assert_eq!(spring(ui, id, 0.0), 0.0),
                });
            });
        }
    }
}
