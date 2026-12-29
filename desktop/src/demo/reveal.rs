// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//! Shared fade and vertical reveal from AppContent.kt and GroupedCardItems.kt.
//! Both use the AndroidX critically damped spring with stiffness 400.

use egui::Ui;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Reveal {
    value: f32,
    speed: f32,
    target: f32,
    remainder_ns: u32,
    time: f64,
    frame: u64,
}

impl Reveal {
    fn moving(self) -> bool {
        self.value != self.target || self.speed != 0.
    }

    /// Sample the previous trajectory before changing its target. An idle
    /// interval does not count toward an entrance, and reversals keep velocity.
    pub(crate) fn sample(state: &mut Option<Self>, ui: &Ui, visible: bool) -> f32 {
        let time = ui.input(|i| i.time);
        let frame = ui.ctx().cumulative_frame_nr();
        let target = f32::from(visible);
        let rest = Self {
            value: target,
            speed: 0.,
            target,
            remainder_ns: 0,
            time,
            frame,
        };
        let r = state.get_or_insert(rest);
        if ui.style().animation_time <= 0.
            || !time.is_finite()
            || !r.time.is_finite()
            || time < r.time
        {
            *r = rest;
        } else if frame != r.frame {
            if r.moving() {
                // FloatSpringSpec samples cumulative play time in whole
                // milliseconds. Keep the unused fraction until retargeting.
                let elapsed = (time * 1e9).round() - (r.time * 1e9).round();
                let ns = elapsed.min(2e9) as u32 + r.remainder_ns;
                r.remainder_ns = ns % 1_000_000;
                let dt = (ns / 1_000_000) as f32 * 0.001;
                let displacement = r.value - r.target;
                let shift = (r.speed + 20. * displacement) * dt;
                let decay = (-20. * dt).exp();
                r.value = r.target + (displacement + shift) * decay;
                r.speed = (r.speed - 20. * shift) * decay;
            }
            if target != r.target {
                r.remainder_ns = 0;
                r.target = target;
            }
            r.time = time;
            r.frame = frame;
            if (r.value - target).abs() < 0.0005 && r.speed.abs() < 0.01 {
                *r = rest;
            }
        }
        // A settings switch runs after the scaffold measurement. A layout
        // retry may see its new value, but cannot start the spring a frame
        // earlier than a single-pass render. Wake the next frame in either case.
        if r.target != target || r.moving() {
            ui.ctx().request_repaint();
        }
        r.value.clamp(0., 1.)
    }
}
