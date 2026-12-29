// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from GlassPopupItemLayout and MiuixIndication.kt (Apache-2.0).

use super::{dark_background, spring};
use egui::{Color32, Response, Ui};
use std::time::Duration;

#[derive(Clone, Copy, Default)]
struct Indication {
    active: [bool; 3],
    release: Option<f64>,
    frame: Option<u64>,
    value: f32,
    velocity: f32,
    spring: (f32, f32),
    press_alpha: Option<f32>,
}

fn target([press, hover, focus]: [bool; 3], press_alpha: Option<f32>) -> f32 {
    // The glass item supplies pressAlpha but leaves the two other arguments
    // at the MiuixIndication constructor defaults in either theme.
    f32::from(press) * press_alpha.unwrap_or(0.1)
        + f32::from(hover) * 0.08
        + f32::from(focus) * 0.08
}

impl Indication {
    fn sample(&mut self, mut active: [bool; 3], clicked: bool, now: f64, frame: u64, dt: f32) {
        if active[0] {
            self.release = None;
        } else if clicked {
            self.release = Some(now + 0.2);
        }
        if let Some(until) = self.release {
            if now < until {
                active[0] = true;
            } else {
                self.release = None;
            }
        }
        if let Some(i) = (0..3).find(|&i| active[i] != self.active[i]) {
            self.spring = match (i == 0, active[i]) {
                (true, true) => (0.99, 0.15),
                (true, false) => (0.99, 0.30),
                (false, true) => (1., 0.6),
                (false, false) => (0.96, 0.2),
            };
        }
        self.active = active;
        if self.frame.replace(frame) != Some(frame) {
            let (damping, response) = self.spring;
            spring(
                &mut self.value,
                &mut self.velocity,
                dt,
                target(active, self.press_alpha),
                damping,
                response,
            );
        }
    }

    fn moving(&self) -> bool {
        self.value != target(self.active, self.press_alpha) || self.velocity != 0.
    }
}

pub(super) fn overlay(
    ui: &Ui,
    hit: &Response,
    background: Color32,
    pressed: Option<Color32>,
) -> Option<Color32> {
    let active = [
        hit.is_pointer_button_down_on() && hit.contains_pointer(),
        hit.hovered(),
        hit.has_focus(),
    ];
    let press_alpha = pressed.map(|color| f32::from(color.a()) / 255.);
    let alpha = if ui.style().animation_time <= 0. {
        target(active, press_alpha)
    } else {
        let frame = ui.ctx().cumulative_frame_nr();
        let id = hit.id.with("glass.indication");
        let prior = ui
            .data_mut(|d| d.remove_temp::<Indication>(id))
            .filter(|s| s.frame.is_some_and(|last| frame.saturating_sub(last) <= 1));
        if prior.is_none() && !active.contains(&true) && !hit.clicked() {
            return None;
        }
        let mut state = prior.unwrap_or_default();
        state.press_alpha = press_alpha;
        let (now, dt) = ui.input(|i| (i.time, i.stable_dt));
        state.sample(active, hit.clicked(), now, frame, dt);
        if state.moving() {
            ui.ctx().request_repaint();
        } else if let Some(until) = state.release {
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f64(until - now));
        } else if state.value == 0. {
            return None;
        }
        ui.data_mut(|d| d.insert_temp(id, state));
        state.value
    };
    if alpha <= 0. {
        return None;
    }
    let ink = if let Some(color) = pressed {
        color.to_opaque()
    } else if dark_background(background) {
        Color32::WHITE
    } else {
        Color32::BLACK
    };
    Some(ink.gamma_multiply(alpha.clamp(0., 1.)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hover_and_focus_accumulate_and_only_a_completed_press_holds() {
        let mut s = Indication::default();
        s.sample([false, true, true], false, 0., 0, 0.05);
        assert!(s.value > 0. && s.value < 0.16);
        let first = s.value;
        s.sample([false, true, true], false, 0., 0, 0.05);
        assert_eq!(s.value, first);
        s.sample([true; 3], false, 0.1, 1, 0.1);
        assert!((target(s.active, None) - 0.26).abs() < 1e-5);
        assert!((target(s.active, Some(0.5)) - 0.66).abs() < 1e-5);
        s.sample([false; 3], false, 0.2, 2, 0.1);
        assert!(s.release.is_none() && !s.active[0]);
        s.sample([false; 3], true, 0.3, 3, 0.1);
        s.sample([false; 3], false, 0.49, 4, 0.19);
        assert!(s.active[0]);
        s.sample([false; 3], false, 0.51, 5, 0.02);
        assert!(!s.active[0]);
        s.sample([false; 3], false, 1.51, 6, 1.);
        assert!(!s.moving() && s.value == 0.);
    }
}
