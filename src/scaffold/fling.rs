// Copyright 2020 The Android Open Source Project
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of Compose Animation FlingCalculator and SplineBasedDecay
// (Apache-2.0). Inputs and offsets here are logical points.

use super::PullToRefreshState;

const STEPS: usize = 100;
const POSITIONS: [f32; STEPS + 1] = positions();

// Read distance at uniform times on the Bézier. Compute one static table
// for all lists and densities, with no allocation on the first swipe.
const fn positions() -> [f32; STEPS + 1] {
    let mut values = [0.; STEPS + 1];
    let mut low = 0.;
    let mut i = 0;
    while i < STEPS {
        let t = i as f32 / STEPS as f32;
        let mut high = 1.;
        loop {
            let u = (low + high) * 0.5;
            let weight = 3. * u * (1. - u);
            let cube = u * u * u;
            let time = weight * ((1. - u) * 0.175 + u * (1. - (1. - 0.35))) + cube;
            if (time - t).abs() < 1e-5 {
                values[i] = weight * ((1. - u) * 0.5 + u) + cube;
                break;
            }
            if time < t {
                low = u;
            } else {
                high = u;
            }
        }
        i += 1;
    }
    values[STEPS] = 1.;
    values
}

// Match the millisecond resolution of the desktop pointer event clock.
pub(super) fn event_time(t: f64) -> f64 {
    (t * 1e9).round().div_euclid(1e6) / 1e3
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Spline {
    start: f64,
    duration_ms: u32,
    distance: f32,
    position: f32,
}

impl Spline {
    pub(super) fn launch(time: f64, velocity: f32) -> Option<Self> {
        if !velocity.is_finite() || velocity == 0. {
            return None;
        }
        // The physical coefficient and finger speed both scale by density.
        // Cancel that common factor before evaluating the logarithm.
        const FRICTION: f32 = 0.015 * (9.80665 * 39.37 * 160. * 0.84);
        let rate = f64::from((0.78_f64.ln() / 0.9_f64.ln()) as f32);
        let power = f64::from(0.35 * velocity.abs() / FRICTION).ln() / (rate - 1.);
        let duration_ms = (1000. * power.exp()) as u32;
        let distance = (f64::from(FRICTION) * (power * rate).exp()) as f32;
        (duration_ms != 0 && distance.is_finite()).then_some(Self {
            start: time,
            duration_ms,
            distance: distance.copysign(velocity),
            position: 0.,
        })
    }

    fn speed(&self, segment: usize) -> f32 {
        let slope = (POSITIONS[segment + 1] - POSITIONS[segment]) * STEPS as f32;
        self.distance * slope * 1000. / self.duration_ms as f32
    }

    fn sample(&self, now: f64) -> (f32, f32) {
        let nanos = (now * 1e9).round() - (self.start * 1e9).round();
        let elapsed = nanos.max(0.) as u64 / 1_000_000;
        if elapsed >= u64::from(self.duration_ms) {
            return (self.distance, 0.);
        }
        let t = elapsed as f32 / self.duration_ms as f32;
        let i = ((t * STEPS as f32) as usize).min(STEPS - 1);
        let fraction = t * STEPS as f32 - i as f32;
        let traveled = POSITIONS[i] + (POSITIONS[i + 1] - POSITIONS[i]) * fraction;
        (traveled * self.distance, self.speed(i))
    }
}

impl PullToRefreshState {
    pub(super) fn coast_touch(
        &mut self,
        now: f64,
        max: f32,
        density: f32,
        header: f32,
    ) -> Option<f32> {
        let fling = self.spline.as_mut()?;
        let (position, speed) = fling.sample(now);
        let delta = position - fling.position;
        self.haptic.on_pre_scroll(delta * density);
        let start = self.offset.clamp(0., max);
        // A partially collapsed header also participates in nested
        // pre-scroll during decay. Keep sampling the unmodified spline.
        let consumed = if start < header && delta < 0. {
            delta.max(start - header)
        } else {
            delta
        };
        self.offset = (start - consumed).clamp(0., max);
        self.pending_header = self.offset.min(header) - start.min(header);
        if consumed > start || consumed < start - max {
            // Transfer speed at contact, even if a delayed frame sampled
            // the end of the curve. Search only when an edge is hit.
            let progress = (fling.position + (start - self.offset)) / fling.distance;
            let segment = POSITIONS
                .partition_point(|&d| d <= progress)
                .saturating_sub(1);
            let impact = fling.speed(segment.min(STEPS - 1));
            self.edge.start(impact / 1.53333, density);
            self.velocity = 0.;
            self.spline = None;
            return Some(impact);
        }
        // Keep the fractional travel lost when adding a small step to a
        // large list offset. Only carry rounding error, never the part of
        // the packet deliberately consumed by the collapsing header.
        let applied = start - self.offset;
        fling.position = position - (consumed - applied);
        self.velocity = speed;
        if speed == 0. {
            self.spline = None;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_release_lengths_and_millisecond_samples() {
        for (px, end, first) in [(546.425, 45., 9.), (728.567, 74., 12.)] {
            for sign in [-1., 1.] {
                let ppp = 1.75;
                let fling = Spline::launch(0., px * sign / ppp).unwrap();
                assert_eq!((fling.sample(1. / 60.).0 * ppp).round(), sign * first);
                assert_eq!((fling.sample(1.).0 * ppp).round(), sign * end);
                assert_eq!(fling.sample(1.).1, 0.);
            }
        }
        assert!(Spline::launch(0., 0.).is_none());
        assert!(Spline::launch(0., f32::NAN).is_none());
        assert!(Spline::launch(0., f32::MAX).is_none());
    }

    #[test]
    fn long_lists_accumulate_subpixel_travel_without_frame_rate_drift() {
        for velocity in [-1500., 1500.] {
            let fling = Spline::launch(1., velocity).unwrap();
            let start = 2_000_000.;
            for hz in [1, 30, 60, 90, 120, 144, 240] {
                let mut state = PullToRefreshState {
                    offset: start,
                    velocity,
                    spline: Some(fling),
                    ..Default::default()
                };
                for i in 1..=hz {
                    let time = 1. + i as f64 / hz as f64;
                    assert_eq!(state.coast_touch(time, 2. * start, 2., 0.), None);
                }
                assert_eq!(state.offset, start - fling.distance, "hz={hz}");
                assert_eq!(state.velocity, 0.);
                assert!(state.spline.is_none());
            }
        }
    }

    #[test]
    fn a_header_consumed_packet_never_returns_on_the_next_spline_sample() {
        let fling = Spline::launch(0., -1000.).unwrap();
        let mut state = PullToRefreshState {
            offset: 38.,
            velocity: -1000.,
            spline: Some(fling),
            ..Default::default()
        };
        let first = fling.sample(0.016).0;
        let second = fling.sample(0.032).0;
        assert!(first < -2.);
        assert_eq!(state.coast_touch(0.016, 500., 1., 40.), None);
        assert_eq!(state.offset, 40.);
        assert_eq!(state.coast_touch(0.032, 500., 1., 40.), None);
        assert_eq!(state.offset, 40. - (second - first));
    }

    #[test]
    fn fling_contact_speed_is_independent_of_repaint_frequency() {
        for velocity in [-1000., 1000.] {
            let mut expected = None;
            for hz in [1, 30, 60, 90, 120, 240] {
                let mut state = PullToRefreshState {
                    offset: 100.,
                    velocity,
                    spline: Spline::launch(1., velocity),
                    ..Default::default()
                };
                let impacts = (1..=hz)
                    .filter_map(|frame| {
                        state.coast_touch(1. + frame as f64 / hz as f64, 200., 2., 0.)
                    })
                    .collect::<Vec<_>>();
                assert_eq!(impacts.len(), 1);
                let speed = impacts[0];
                assert_eq!(speed, *expected.get_or_insert(speed));
                assert!(speed * velocity > 0. && speed.abs() < velocity.abs());
                assert_eq!(state.offset, if velocity > 0. { 0. } else { 200. });
                assert!(state.spline.is_none());
            }
        }
    }
}
