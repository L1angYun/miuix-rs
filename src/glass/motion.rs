// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from GlassNavigationBar.kt and GlassNavigationIndicator.kt (Apache-2.0).

use super::{EDGE, Motion, Spring, TAU};
use egui::Ui;

#[derive(Clone, Copy, Default)]
pub(super) struct Timing {
    pub(super) changed: bool,
    pub(super) stationary: Option<[f32; 2]>,
    running: bool,
    edge_ns: u32,
    held: bool,
    pending_press: bool,
    press_ns: u32,
    pub(super) fill_span: f32,
}

// FloatSpringSpec samples whole milliseconds of each animation's total play
// time. Keep fractional time until the spec is replaced by a new target.
fn millis(remainder: &mut u32, dt: f32) -> f32 {
    let ns = (f64::from(dt.clamp(0., 4.)) * 1e9).round() as u32 + *remainder;
    *remainder = ns % 1_000_000;
    (ns / 1_000_000) as f32 * 0.001
}

impl Spring {
    fn feedback(&mut self, target: f32, spec: (f32, f32), dt: f32, threshold: f32) -> bool {
        if !self.step(target, spec, dt) {
            return false;
        }
        // For an underdamped spring Compose uses the envelope, not the
        // instantaneous distance to the target, to decide when to snap.
        let (damping, response) = spec;
        let x = self.value - target;
        let remaining = if damping < 1. {
            let omega = TAU / response;
            let y = (self.velocity / omega + damping * x) / (1. - damping * damping).sqrt();
            x.hypot(y)
        } else {
            x.abs()
        };
        if remaining <= threshold {
            *self = Self::at(target);
            return false;
        }
        true
    }
}

impl Motion {
    fn step_edges(&mut self, dt: f32) -> bool {
        let start = self.timing.changed && !self.timing.running;
        if std::mem::take(&mut self.timing.changed) {
            self.timing.edge_ns = 0;
        }
        // A fresh Animatable starts with a zero-time frame. Retargeting
        // during a drag carries its velocity and last frame timestamp.
        let step = if start {
            0.
        } else {
            millis(&mut self.timing.edge_ns, dt)
        };
        let mut moving = false;
        for i in 0..2 {
            moving |= self.edges[i].step(self.target[i], self.specs[i], step);
        }
        self.timing.running = moving;
        moving
    }

    fn step_press(&mut self, held: bool, scale: f32, dt: f32) -> bool {
        // animate*AsState receives a target after composition. The next
        // frame initializes that animation without advancing its value.
        if self.timing.held != held {
            self.timing.held = held;
            self.timing.pending_press = true;
            self.timing.press_ns = 0;
            self.scale.velocity = 0.;
            self.fill.velocity = 0.;
            return true;
        }
        if std::mem::take(&mut self.timing.pending_press) {
            return true;
        }
        let step = millis(&mut self.timing.press_ns, dt);
        let scale_spec = if held { (0.99, 0.15) } else { (0.99, 0.3) };
        let fill_spec = if held { (1., 0.2) } else { (0.95, 0.35) };
        let mut moving = self.scale.feedback(scale, scale_spec, step, 0.01);
        moving |= self.fill.feedback(
            f32::from(held),
            fill_spec,
            step,
            0.01 / self.timing.fill_span.max(0.01),
        );
        moving
    }

    fn advance(&mut self, dt: f32, scale: f32, rest: [f32; 2]) -> bool {
        let held = self.gesture.is_some();
        let release = !held && self.timing.held;
        // A mouse in a remeasured bar has zero delta on the next layout.
        // Remove the transient stretch if no newer movement arrived.
        if !self.timing.changed
            && let Some(target) = self.timing.stationary.take()
        {
            self.aim(target, true, None);
        }
        if !held && !release {
            self.aim(rest, false, None);
        }
        let mut moving = self.step_edges(dt);
        moving |= self.step_press(held, scale, dt);
        if release {
            // The final drag step belongs to the old pointer handler.
            // Commit the selected slot after that frame, using its velocity.
            self.timing.stationary = None;
            self.aim(rest, false, None);
            moving |= self.timing.changed;
        }
        moving
    }

    pub(super) fn animate(&mut self, ui: &Ui, min_height: f32, rest: [f32; 2]) {
        let frame = ui.ctx().cumulative_frame_nr();
        let held = self.gesture.is_some();
        let scale = if held {
            crate::glass_press_scale(min_height - 2. * EDGE, 1.)
        } else {
            1.
        };
        if ui.style().animation_time <= 0. {
            if !held {
                self.aim(rest, false, None);
            }
            self.edges = self.target.map(Spring::at);
            self.scale = Spring::at(scale);
            self.fill = Spring::at(f32::from(held));
            self.timing = Timing {
                held,
                ..Timing::default()
            };
        } else if self.frame != frame && self.advance(ui.input(|i| i.stable_dt), scale, rest) {
            ui.ctx().request_repaint();
        }
        self.frame = frame;
    }
}

// animateColorAsState and animateFloatAsState start their 150 ms tween on
// the frame following a changed target. On a quick drag each tab must fade
// from its own current alpha, including a reversal short of the endpoint.
#[derive(Clone, Copy)]
struct ContentTween<T> {
    from: T,
    to: T,
    start: Option<f64>,
    frame: u64,
}

impl<T: Copy + PartialEq> ContentTween<T> {
    fn still(to: T, frame: u64) -> Self {
        Self {
            from: to,
            to,
            start: None,
            frame,
        }
    }

    fn sample(
        &mut self,
        target: T,
        frame: u64,
        now: f64,
        interpolate: impl Fn(T, T, f32) -> T,
    ) -> T {
        if frame.wrapping_sub(self.frame) > 1 {
            *self = Self::still(target, frame);
        }
        let current = if self.from == self.to {
            self.to
        } else if self.frame == frame && self.start.is_none() {
            self.from
        } else {
            let start = *self.start.get_or_insert(now);
            let fraction = ((now - start) / 0.150).clamp(0., 1.) as f32;
            if fraction >= 1. {
                self.from = self.to;
                self.to
            } else {
                interpolate(self.from, self.to, super::nav_content(fraction))
            }
        };
        if target != self.to {
            self.from = current;
            self.to = target;
            self.start = None;
        }
        self.frame = frame;
        current
    }
}

pub(super) fn content<T: Copy + PartialEq + Send + Sync + 'static>(
    ui: &Ui,
    id: egui::Id,
    target: T,
    interpolate: impl Fn(T, T, f32) -> T,
) -> T {
    let frame = ui.ctx().cumulative_frame_nr();
    let now = ui.input(|i| i.time);
    let immediate = ui.style().animation_time <= 0.;
    let (value, moving) = ui.data_mut(|d| {
        let initial = ContentTween::still(target, frame);
        let state = d.get_temp_mut_or(id, initial);
        if immediate {
            *state = initial;
        }
        let value = state.sample(target, frame, now, interpolate);
        (value, state.from != state.to)
    });
    if moving {
        ui.ctx().request_repaint();
    }
    value
}

#[cfg(test)]
mod tests {
    use super::super::{DragLayout, Motion, at_slot};
    use super::ContentTween;

    #[test]
    fn content_fade_matches_compose_across_short_press_reversals() {
        let mut tabs = [ContentTween::still(0., 3); 3];
        for frame in 4..=27 {
            let pressed = match frame {
                4..=12 => 0,
                13..=18 => 1,
                19..=21 => 2,
                _ => 3,
            };
            let values: [f32; 3] = std::array::from_fn(|i| {
                let strength = tabs[i].sample(
                    f32::from(i == pressed),
                    frame,
                    frame as f64 / 60.,
                    |a, b, t| egui::lerp(a..=b, t),
                );
                1. - 0.4 * strength
            });
            let expected = match frame {
                5 => [1., 1., 1.],
                9 => [0.8330344, 1., 1.],
                15 => [0.6273184, 0.98609924, 1.],
                21 => [0.95088935, 0.775064, 0.98609924],
                22 => [0.9865824, 0.7966069, 0.9491212],
                27 => [1., 0.9703587, 0.9703587],
                _ => continue,
            };
            for (value, expected) in values.into_iter().zip(expected) {
                assert!(
                    (value - expected).abs() < 0.00002,
                    "frame {frame}: {value} vs {expected}"
                );
            }
        }
    }

    // Captured from a 636 px wide Compose bar at 1.75x. Keep the physical
    // edge positions before rounding and before applying the press scale.
    #[test]
    fn compose_drag_retargets_each_edge_and_carries_the_last_velocity() {
        let scale = 1.75;
        let layout = DragLayout {
            edge: 42. / scale,
            sign: 1.,
            width: 636. / scale,
            slot: 121.6 / scale,
            count: 5,
            density: scale,
            slop: 8.,
        };
        let mut state = Motion::new(at_slot(0, layout.slot));
        state.timing.fill_span = 35. / 255.;
        let mut active = 0;
        let mut last = 116.5 / scale;
        for frame in 4..=34 {
            match frame {
                4 => state.press(last, layout, None),
                10..=21 => {
                    last = (116.5 + 242.5 * ((frame - 9) as f32 / 12.)) / scale;
                    state.move_to(last, layout);
                }
                22 => active = state.release(last, layout).unwrap(),
                _ => {}
            }
            state.advance(
                1. / 60.,
                if frame < 22 { 0.9 } else { 1. },
                at_slot(active, layout.slot),
            );
            let expected = match frame {
                9 => [5.25, 144.35, 0.923271],
                15 => [23.787949, 212.86922, 0.9],
                21 => [136.39607, 333.91992, 0.9],
                22 => [162.70187, 351.98843, 0.9],
                27 => [253.19972, 395.76202, 0.940426],
                34 => [267.82025, 394.51428, 0.989945],
                _ => continue,
            };
            let actual = [
                state.edges[0].value * scale,
                state.edges[1].value * scale,
                state.scale.value,
            ];
            for i in 0..3 {
                let tolerance = if i == 2 { 0.00002 } else { 0.002 };
                assert!(
                    (actual[i] - expected[i]).abs() < tolerance,
                    "frame {frame}: {actual:?} vs {expected:?}"
                );
            }
            if frame == 22 {
                for (spring, speed) in state.edges.iter().zip([1807.5421, 973.8793]) {
                    assert!((spring.velocity * scale - speed).abs() < 0.01);
                }
            }
        }
        assert_eq!(active, 2);
    }
}
