// Copyright 2020 The Android Open Source Project
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of Compose Animation FlingCalculator and SplineBasedDecay
// (Apache-2.0). Keep the spline in device pixels until the layout boundary.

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
            let u = low + (high - low) * 0.5;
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
    distance_px: f32,
    density: f32,
    position: f32,
    body_handoff: bool,
    // Keep the child separate from the taller combined offset. Adding the
    // collapsed title first can lose the bit needed on an interrupted fling.
    body_origin_px: Option<f32>,
    body_sample_px: f32,
    body_at: f32,
}

impl Spline {
    #[cfg(test)]
    pub(super) fn launch(time: f64, velocity: f32) -> Option<Self> {
        Self::launch_scaled(time, velocity, 1.)
    }

    fn launch_scaled(time: f64, velocity: f32, density: f32) -> Option<Self> {
        let speed_px = velocity * density;
        if !speed_px.is_finite() || speed_px == 0. || density <= 0. {
            return None;
        }
        // FlingCalculator works in pixels. Cancelling the common density
        // factor can change the last bit when a drag interrupts the decay.
        let friction = 0.015_f32 * (9.80665 * 39.37 * density * 160. * 0.84);
        let rate = f64::from((0.78_f64.ln() / 0.9_f64.ln()) as f32);
        let decel = (f64::from(0.35 * speed_px.abs()) / f64::from(friction)).ln();
        let power = decel / (rate - 1.);
        let duration_ms = (1000. * power.exp()) as u32;
        let distance = (f64::from(friction) * ((rate / (rate - 1.)) * decel).exp()) as f32;
        (duration_ms != 0 && distance.is_finite()).then_some(Self {
            start: time,
            duration_ms,
            distance_px: distance.copysign(velocity),
            density,
            position: 0.,
            body_handoff: false,
            body_origin_px: None,
            body_sample_px: 0.,
            body_at: 0.,
        })
    }

    pub(super) fn interrupted_body_px(self, offset: f32, header: f32, density: f32) -> Option<f32> {
        // A wheel or programmatic jump can replace the last painted target.
        self.body_origin_px
            .filter(|_| self.density == density && self.body_at == (offset - header) * density)
            .map(|origin| origin - self.body_sample_px)
    }

    fn segment(i: usize) -> (f32, f32) {
        let start = i as f32 / STEPS as f32;
        let end = (i + 1) as f32 / STEPS as f32;
        let slope = (POSITIONS[i + 1] - POSITIONS[i]) / (end - start);
        (start, slope)
    }

    fn speed(&self, slope: f32) -> f32 {
        slope * self.distance_px / self.duration_ms as f32 * 1000. / self.density
    }

    // Return the unrounded child displacement in pixels and the logical
    // speed used to transfer momentum to the elastic edge.
    fn sample(&self, now: f64) -> (f32, f32) {
        let nanos = (now * 1e9).round() - (self.start * 1e9).round();
        let elapsed = nanos.max(0.) as u64 / 1_000_000;
        if elapsed >= u64::from(self.duration_ms) {
            return (self.distance_px, 0.);
        }
        let t = elapsed as f32 / self.duration_ms as f32;
        let i = ((t * STEPS as f32) as usize).min(STEPS - 1);
        let (start, slope) = Self::segment(i);
        let traveled = POSITIONS[i] + (t - start) * slope;
        (traveled * self.distance_px, self.speed(slope))
    }
}

impl PullToRefreshState {
    pub(super) fn launch_touch(
        &mut self,
        now: f64,
        header: f32,
        previous_padding: f32,
        density: f32,
    ) {
        self.spline = Spline::launch_scaled(now, self.velocity, density);
        if let Some(fling) = &mut self.spline {
            // UP can carry the last MOVE or follow it in a separate frame.
            let change = if self.pending_header != 0. {
                self.pending_header
            } else {
                previous_padding
            };
            fling.body_handoff = change < 0. && self.offset - change >= header;
        } else {
            self.velocity = 0.;
        }
    }

    pub(super) fn coast_touch(
        &mut self,
        now: f64,
        max: f32,
        density: f32,
        header: f32,
    ) -> Option<f32> {
        let fling = self.spline.as_mut()?;
        let (position_px, speed) = fling.sample(now);
        let position = position_px / fling.density;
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
        if header > 0. && start >= header && fling.distance_px < 0. && density == fling.density {
            // A repeated millisecond can have zero (or slightly reversed)
            // logical delta. Preserve the physical origin unless the layout
            // moved the child, e.g. when the measured title height changes.
            if fling.body_at != (start - header) * density {
                fling.body_origin_px = None;
            }
            fling
                .body_origin_px
                .get_or_insert(start * density - header * density + fling.position * density);
            fling.body_sample_px = position_px;
            fling.body_at = (self.offset - header) * density;
        } else {
            fling.body_origin_px = None;
        }
        self.pending_header = self.offset.min(header) - start.min(header);
        // A LazyColumn returning to its first item uses the previous
        // padding for the handoff, then measures the expanding bar in
        // the same frame. A drag already inside the bar keeps its lag.
        if start >= header && self.offset < header {
            fling.body_handoff = true;
        } else if fling.body_handoff && fling.position > 0. && speed > 0. {
            self.pending_header = 0.;
        }
        // DefaultFlingBehavior cancels only for more than half a physical
        // pixel of unconsumed travel. Never replay a tolerated top packet.
        let past_title =
            header > 0. && consumed > start && consumed * density - start * density <= 0.5;
        if (consumed > start && !past_title) || consumed < start - max {
            // Transfer speed at contact, even if a delayed frame sampled
            // the end of the curve. Search only when an edge is hit.
            let progress =
                (fling.position + (start - self.offset)) * fling.density / fling.distance_px;
            let segment = POSITIONS
                .partition_point(|&d| d <= progress)
                .saturating_sub(1);
            let impact = fling.speed(Spline::segment(segment.min(STEPS - 1)).1);
            // Nested post-fling observes the decay velocity on the frame
            // that bounced, rather than the earlier subframe contact.
            // Keep contact speed as the fallback after a skipped decay.
            let remaining = if speed == 0. { impact } else { speed };
            self.edge
                .start_after_touch_fling(remaining / 1.53333, density);
            self.velocity = 0.;
            self.spline = None;
            return Some(impact);
        }
        // Keep the fractional travel lost when adding a small step to a
        // large list offset. Only carry rounding error, never the part of
        // the packet deliberately consumed by the collapsing header.
        let applied = if past_title {
            consumed
        } else {
            start - self.offset
        };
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
    fn child_origin_survives_a_duplicate_sample_but_tracks_a_resized_title() {
        let mut state = PullToRefreshState {
            offset: 80.,
            velocity: -1000.,
            ..Default::default()
        };
        state.launch_touch(0., 60., 0., 1.);
        for time in [0.032, 0.0325] {
            assert_eq!(state.coast_touch(time, 600., 1., 60.), None);
            let fling = state.spline.unwrap();
            assert_eq!(
                fling.interrupted_body_px(state.offset, 60., 1.),
                Some(20. - fling.sample(0.032).0)
            );
        }
        assert_eq!(state.coast_touch(0.050, 600., 1., 20.), None);
        let fling = state.spline.unwrap();
        assert_eq!(
            fling.interrupted_body_px(state.offset, 20., 1.),
            Some(60. - fling.sample(0.050).0)
        );
    }

    #[test]
    fn regrab_keeps_the_child_sample_before_adding_the_header() {
        let density = 1.75;
        let header = 74. / density;
        let mut state = PullToRefreshState {
            offset: 86. / density,
            velocity: -728.532 / density,
            ..Default::default()
        };
        state.launch_touch(0., header, 0., density);
        for time in [0.016, 0.033] {
            assert_eq!(state.coast_touch(time, 600., density, header), None);
        }
        let fling = state.spline.unwrap();
        // Exact f32 sample from the Compose Desktop nested-scroll trace.
        // A one-ULP change flips the sign of a later unconsumed packet.
        assert_eq!(fling.sample(0.033).0, -22.815_891);
        assert_eq!(fling.sample(0.033).1, -621.730_83 / density);
        let slow = Spline::launch_scaled(0., 500. / density, density).unwrap();
        assert_eq!(slow.distance_px.to_bits(), 0x421a_8249);
        assert_eq!(
            Spline::launch(0., 1000.).unwrap().sample(0.006).1.to_bits(),
            0x4479_60a7
        );
        let body = 12. - fling.sample(0.033).0;
        assert_eq!(
            fling.interrupted_body_px(state.offset, header, density),
            Some(body)
        );
        assert_eq!(fling.interrupted_body_px(header, header, density), None);
    }

    #[test]
    fn only_the_title_tolerates_half_a_physical_pixel_without_replay() {
        let density = 2.;
        let fling = Spline::launch(0., 1000.).unwrap();
        let first = fling.sample(0.016).0;
        for (header, over, hit) in [(40., 0.5, false), (40., 0.51, true), (0., 0.5, true)] {
            let mut state = PullToRefreshState {
                offset: first - over / density,
                velocity: 1000.,
                spline: Some(fling),
                ..Default::default()
            };
            assert_eq!(
                state.coast_touch(0.016, 600., density, header).is_some(),
                hit
            );
            assert_eq!(state.offset, 0.);
            if !hit {
                assert_eq!(state.spline.unwrap().position, first);
                assert!(!state.edge.active());
                assert!(state.coast_touch(0.032, 600., density, header).is_some());
            }
        }
    }

    #[test]
    fn reversing_touch_uses_the_desktop_tangent_before_title_measurement() {
        // Last 100 ms of the Home turn trace. The last three moves are
        // +12, +3 and +1 px. A stationary UP must not extend the fit.
        let density = 1.75;
        let mut tracker = crate::nav::GestureVelocity::default();
        for (ms, y) in [
            (216, 622.35),
            (233, 613.35),
            (250, 604.35),
            (266, 595.35),
            (283, 607.35),
            (300, 610.35),
            (316, 611.35),
        ] {
            tracker.add(f64::from(ms) / 1000., y / density);
        }
        let velocity = tracker.touch_release(0.333, 611.35 / density, density);
        assert!((velocity * density - 573.5643).abs() < 0.001);
        let mut state = PullToRefreshState {
            offset: 67. / density,
            velocity,
            ..Default::default()
        };
        let header = 74. / density;
        state.launch_touch(20. / 60., header, -1. / density, density);
        for (frame, expected) in (21..).zip([67., 58., 49., 42., 37., 32., 29., 26., 23., 22.]) {
            let _ = state.coast_touch(f64::from(frame) / 60., 600., density, header);
            let painted = (state.offset - state.pending_header) * density;
            assert_eq!(painted.round(), expected, "frame {frame}");
        }
    }

    #[test]
    fn returning_from_the_body_and_releasing_inside_the_title_differ() {
        // Same 67px release at frame 20 in both Home traces. The
        // preceding painted title was 74px in edge and 68px in turn.
        let density = 1.75;
        let header = 74. / density;
        for (previous, speed, expected) in [
            (74., 841.85, [67., 40., 29., 19., 10., 3., 0.]),
            (68., 573.532, [67., 58., 49., 42., 37., 32., 29.]),
        ] {
            let mut state = PullToRefreshState {
                offset: 67. / density,
                velocity: speed / density,
                ..Default::default()
            };
            state.launch_touch(
                20. / 60.,
                header,
                state.offset - previous / density,
                density,
            );
            for (frame, px) in (21..).zip(expected) {
                let _ = state.coast_touch(frame as f64 / 60., 600., density, header);
                let painted = (state.offset - state.pending_header) * density;
                assert_eq!(painted.round(), px, "frame {frame}");
            }
        }
    }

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
                assert_eq!(
                    state.offset,
                    start - fling.distance_px / fling.density,
                    "hz={hz}"
                );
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
