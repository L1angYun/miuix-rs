// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from GlassNavigationBar.kt and GlassNavigationIndicator.kt (Apache-2.0).

use super::motion_presets::{press_fill_spec, press_scale_spec};
use super::{EDGE, GlassMotion, GlassTween, Motion, Spring};
use crate::Easing;
use egui::{Color32, Ui};

// Default FloatSpringSpec displacement, in the animated value's own units.
const VISIBILITY_THRESHOLD: f32 = 0.01;

#[derive(Clone, Copy, Default)]
pub(super) struct Timing {
    pub(super) changed: bool,
    pub(super) stationary: Option<[f32; 2]>,
    running: [bool; 2],
    edge_ns: [u32; 2],
    slot: Option<f32>,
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

impl Motion {
    fn step_edges(&mut self, dt: f32, density: f32) -> bool {
        let changed = std::mem::take(&mut self.timing.changed);
        if changed {
            self.timing.edge_ns = [0; 2];
        }
        // Each edge has its own Animatable. One may have settled before
        // the other is interrupted. Only a running edge carries its clock.
        for i in 0..2 {
            if !changed && !self.timing.running[i] {
                continue;
            }
            let step = if changed && !self.timing.running[i] {
                0.
            } else {
                millis(&mut self.timing.edge_ns[i], dt)
            };
            self.timing.running[i] = self.edges[i].step(
                self.target[i],
                self.specs[i],
                step,
                VISIBILITY_THRESHOLD / density,
            );
        }
        self.timing.running.contains(&true)
    }

    fn step_press(&mut self, held: bool, pressed_scale: f32, dt: f32) -> bool {
        // animate*AsState receives the new target after composition. Sample
        // the previous animation on this frame, including a short release.
        let was_held = self.timing.held;
        let mut moving = std::mem::take(&mut self.timing.pending_press);
        if !moving {
            let step = millis(&mut self.timing.press_ns, dt);
            moving = self.scale.step(
                if was_held { pressed_scale } else { 1. },
                press_scale_spec(was_held),
                step,
                VISIBILITY_THRESHOLD,
            );
            moving |= self.fill.step(
                f32::from(was_held),
                press_fill_spec(was_held),
                step,
                VISIBILITY_THRESHOLD / self.timing.fill_span.max(VISIBILITY_THRESHOLD),
            );
        }
        if was_held != held {
            // Press feedback restarts from the displayed values with a
            // zero-time frame. A one-frame tap may already be at rest.
            self.timing.held = held;
            self.timing.press_ns = 0;
            self.scale = Spring::at(self.scale.value);
            self.fill = Spring::at(self.fill.value);
            let scale = if held { pressed_scale } else { 1. };
            moving = self.scale.value != scale || self.fill.value != f32::from(held);
            self.timing.pending_press = moving;
        }
        moving
    }

    fn advance(
        &mut self,
        dt: f32,
        pressed_scale: f32,
        rest: [f32; 2],
        density: f32,
        resized: bool,
    ) -> bool {
        let held = self.gesture.is_some();
        let after_layout = !held && (self.timing.held || resized);
        // A mouse in a remeasured bar has zero delta on the next layout.
        // Remove the transient stretch if no newer movement arrived.
        if !self.timing.changed
            && let Some(target) = self.timing.stationary.take()
        {
            self.aim(target, true, None);
        }
        if !held && !after_layout {
            self.aim(rest, false, None);
        }
        let mut moving = self.step_edges(dt, density);
        moving |= self.step_press(held, pressed_scale, dt);
        if after_layout {
            // GlassNavigationBar.kt observes onSizeChanged via snapshotFlow.
            // A moving trailing action changes the measured slot after this
            // frame's spring sample, just as release commits after the drag.
            // Keep the sampled velocity for the new destination.
            self.timing.stationary = None;
            self.aim(rest, false, None);
            moving |= self.timing.changed;
        }
        moving
    }

    pub(super) fn animate(
        &mut self,
        ui: &Ui,
        min_height: f32,
        active: usize,
        slot: f32,
        frame: u64,
        density: f32,
    ) -> ContentFrame {
        let rest = super::at_slot(active, slot);
        let (now, dt) = ui.input(|i| (i.time, i.stable_dt));
        let immediate = ui.style().animation_time <= 0.;
        let mut moving = false;
        let held = self.gesture.is_some();
        let pressed_scale = if held || self.timing.held {
            crate::glass_press_scale(min_height - 2. * EDGE, 1.)
        } else {
            1.
        };
        if immediate {
            if !held {
                self.aim(rest, false, None);
            }
            self.edges = self.target.map(Spring::at);
            self.scale = Spring::at(if held { pressed_scale } else { 1. });
            self.fill = Spring::at(f32::from(held));
            self.timing = Timing {
                held,
                ..Timing::default()
            };
        } else if self.frame != frame {
            let resized = self.timing.slot.replace(slot).is_some_and(|s| s != slot);
            moving = self.advance(dt, pressed_scale, rest, density, resized);
        }
        self.frame = frame;
        ContentFrame {
            frame,
            now,
            immediate,
            moving,
        }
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
        spec: GlassTween,
        interpolate: impl Fn(T, T, f32) -> T,
    ) -> T {
        self.sample_at(target, frame, now, |from, to, time| {
            let fraction = spec.fraction(time);
            (fraction < 1.).then(|| interpolate(from, to, spec.easing.transform(fraction)))
        })
    }

    fn sample_at(
        &mut self,
        target: T,
        frame: u64,
        now: f64,
        interpolate: impl Fn(T, T, f64) -> Option<T>,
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
            if let Some(value) = interpolate(self.from, self.to, now - start) {
                value
            } else {
                self.from = self.to;
                self.to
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

// One clock and one repaint request for the entire bar. Each destination
// still owns independent tint and press transitions, including reversals.
#[derive(Clone, Default)]
pub(super) struct Content(Option<(ContentTween<Color32>, ContentTween<f32>)>);

pub(super) struct ContentFrame {
    frame: u64,
    now: f64,
    immediate: bool,
    pub(super) moving: bool,
}

impl ContentFrame {
    pub(super) fn sample(
        &mut self,
        item: &mut Content,
        target: Color32,
        held: bool,
    ) -> (Color32, f32) {
        self.sample_with(item, target, held, |color, frame, now| {
            color.sample(
                target,
                frame,
                now,
                GlassMotion::nav_content(),
                crate::nav::mix_oklab,
            )
        })
    }

    // GlassActionBar has a constant icon tint. Its per-item color animation
    // belongs to the indicator, independently of the 150 ms content fade.
    pub(super) fn action(
        &mut self,
        item: &mut Content,
        pressed: Color32,
        held: bool,
    ) -> (Color32, f32) {
        let target = if held { pressed } else { Color32::TRANSPARENT };
        self.sample_with(item, target, held, |color, frame, now| {
            color.sample_at(target, frame, now, |from, to, time| {
                // On reversal this sample still belongs to the previous target.
                let spec = press_fill_spec(to != Color32::TRANSPARENT);
                let mut amount = Spring::at(0.);
                let elapsed = (time.clamp(0., 4.) * 1000.).floor() as f32 * 0.001;
                amount
                    .step(1., spec, elapsed, VISIBILITY_THRESHOLD)
                    .then(|| crate::nav::mix_oklab(from, to, amount.value))
            })
        })
    }

    fn sample_with(
        &mut self,
        item: &mut Content,
        target: Color32,
        held: bool,
        sample_color: impl FnOnce(&mut ContentTween<Color32>, u64, f64) -> Color32,
    ) -> (Color32, f32) {
        let strength = f32::from(held);
        if self.immediate {
            item.0 = None;
        }
        let (color, press) = item.0.get_or_insert_with(|| {
            (
                ContentTween::still(target, self.frame),
                ContentTween::still(strength, self.frame),
            )
        });
        let tint = sample_color(color, self.frame, self.now);
        let alpha = press.sample(
            strength,
            self.frame,
            self.now,
            GlassMotion::nav_content_float(),
            |a, b, t| egui::lerp(a..=b, t),
        );
        self.moving |= color.from != color.to || press.from != press.to;
        (tint, alpha)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{DragLayout, Motion, at_slot};
    use super::{Color32, ContentFrame, ContentTween, GlassMotion};

    #[test]
    fn action_fill_springs_independently_of_the_content_fade() {
        let mut item = super::Content::default();
        let ink = Color32::from_rgba_unmultiplied(23, 157, 31, 177);
        let mut sample = |frame, now, held| {
            let mut clock = ContentFrame {
                frame,
                now,
                immediate: false,
                moving: false,
            };
            let (fill, strength) = clock.action(&mut item, ink, held);
            (fill, strength, clock.moving)
        };
        assert_eq!(sample(1, 0., false), (Color32::TRANSPARENT, 0., false));
        assert_eq!(sample(2, 0.1, true), (Color32::TRANSPARENT, 0., true));
        assert_eq!(sample(3, 0.125, true), (Color32::TRANSPARENT, 0., true));
        // The old target is sampled at release. GlassMotion.navPressEnter()
        // is critically damped while navContentFloat() is halfway through.
        let (peak, alpha, moving) = sample(4, 0.2, false);
        let x = std::f32::consts::TAU * 0.075 / 0.2;
        let t = 1. - (1. + x) * (-x).exp();
        assert_eq!(peak, crate::nav::mix_oklab(Color32::TRANSPARENT, ink, t));
        assert!(moving && (alpha - 0.5).abs() < 0.0001);
        assert_eq!(sample(5, 0.25, false), (peak, alpha, true));
        let (tail, alpha, moving) = sample(6, 0.45, false);
        assert!(moving && tail.a() > 0 && tail.a() < peak.a());
        assert_eq!(alpha, 0.);
        assert_eq!(sample(7, 0.8, false), (Color32::TRANSPARENT, 0., false));
    }

    #[test]
    fn a_still_neighbor_cannot_cancel_the_shared_content_repaint() {
        let mut tabs = [super::Content::default(), super::Content::default()];
        let mut sample = |frame, now, held, immediate| {
            let mut clock = ContentFrame {
                frame,
                now,
                immediate,
                moving: false,
            };
            let target = if held { Color32::RED } else { Color32::BLUE };
            let result = clock.sample(&mut tabs[0], target, held);
            let still = clock.sample(&mut tabs[1], Color32::WHITE, false);
            assert_eq!(still, (Color32::WHITE, 0.));
            (result, clock.moving)
        };
        assert_eq!(sample(1, 0., false, false), ((Color32::BLUE, 0.), false));
        assert_eq!(sample(2, 0.01, true, false), ((Color32::BLUE, 0.), true));
        assert_eq!(sample(3, 0.02, true, false), ((Color32::BLUE, 0.), true));
        let ((color, strength), moving) = sample(4, 0.095, true, false);
        assert!(moving && color != Color32::RED && color != Color32::BLUE);
        assert!((strength - 0.5).abs() < 0.0001);
        assert_eq!(sample(5, 0.18, true, false), ((Color32::RED, 1.), false));
        assert_eq!(sample(6, 0.2, false, true), ((Color32::BLUE, 0.), false));
    }

    #[test]
    fn wide_bar_edges_stop_requesting_frames_even_at_high_refresh_rates() {
        for (hz, density, left) in [(120, 1.75, 2560.), (240, 3.5, 16381.)] {
            let mut state = Motion::new([3., 93.]);
            let rest = [left, left + 90.];
            let advance =
                |state: &mut Motion| state.advance(1. / hz as f32, 0.9, rest, density, false);
            let mut frames = 0;
            while advance(&mut state) {
                frames += 1;
                assert!(frames < 2 * hz, "still moving at {hz} Hz, target {left}");
            }
            assert!(frames > hz);
            assert_eq!(state.edges.map(|edge| edge.value), rest);
            assert_eq!(state.edges.map(|edge| edge.velocity), [0.; 2]);
            assert!(!advance(&mut state));
        }
    }

    #[test]
    fn a_short_press_samples_the_last_down_frame_before_reversing() {
        // Compose click trace, 60 Hz. Release arrives on frame 10 and
        // the new animate*AsState transition initializes on frame 11.
        let mut state = Motion::new([3., 93.]);
        state.timing.fill_span = 35. / 255.;
        for frame in 4..=25 {
            let moving = state.step_press(frame < 10, 0.9, 1. / 60.);
            assert_eq!(moving, frame < 24);
            let (scale, alpha) = match frame {
                10 | 11 => (0.9134019, 57.),
                12 => (0.9173108, 56.),
                15 => (0.9484103, 48.),
                23 => (1., 34.),
                24 => (1., 31.),
                _ => continue,
            };
            assert!((state.scale.value - scale).abs() < 0.00002, "frame {frame}");
            assert_eq!((31. + 35. * state.fill.value).round(), alpha);
        }
        assert!(state.step_press(true, 0.9, 1. / 60.));
        assert!(!state.step_press(false, 0.9, 1. / 60.));
        assert_eq!(state.scale.value, 1.);
        assert_eq!(state.fill.value, 0.);
    }

    #[test]
    fn retarget_only_carries_the_clock_of_an_unfinished_edge() {
        // The leading and trailing edges in the Compose click trace reach
        // their individual FloatSpringSpec durations on frames 58 and 67.
        let density = 1.75;
        let first = [5.25 / density, 144.35 / density];
        let second = [126.85 / density, 265.95 / density];
        let mut state = Motion::new(first);
        for frame in 4..=67 {
            let moving = state.advance(1. / 60., 0.9, second, density, false);
            assert_eq!(moving, frame < 67);
            assert_eq!(state.timing.running, [frame < 67, frame < 58]);
            if frame == 58 {
                let mut reversed = state;
                assert!(reversed.advance(1. / 60., 0.9, first, density, false));
                assert_ne!(reversed.edges[0].value, state.edges[0].value);
                assert_eq!(reversed.edges[1].value, second[1]);
                assert_eq!(reversed.edges[1].velocity, 0.);
                assert!(reversed.advance(1. / 60., 0.9, first, density, false));
                assert!(reversed.edges[1].value < second[1]);
            }
        }
        assert_eq!(state.edges.map(|edge| edge.value), second);
    }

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
                    GlassMotion::nav_content_float(),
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
            state.advance(1. / 60., 0.9, at_slot(active, layout.slot), scale, false);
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
