// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust implementation of the desktop Compose UI LSQ2 velocity model.

const N: usize = 20;
const PAUSE_MS: u64 = 40;
const HORIZON_MS: u64 = 100;

/// One pointer, one axis. Record DOWN and actual MOVE events, including
/// sub-slop moves. Placements may repeat a sample. Idle paints never do.
#[derive(Clone, Default)]
pub(super) struct PickerVelocity {
    time: [u64; N],
    position: [f32; N],
    len: usize,
    next: usize,
}

impl PickerVelocity {
    pub(super) fn down(&mut self, ms: u64, y: f32) {
        self.len = 0;
        self.add(ms, y);
    }

    fn last(&self) -> usize {
        (self.next + N - 1) % N
    }

    pub(super) fn add(&mut self, ms: u64, y: f32) {
        if !y.is_finite() {
            return;
        }
        if self.len > 0 {
            let i = self.last();
            let last = self.time[i];
            if ms == last {
                // egui can deliver a batch with a single timestamp. Its final
                // coordinate is the only one with a distinct time to fit.
                self.position[i] = y;
                return;
            }
            if ms < last || ms - last > PAUSE_MS {
                self.len = 0;
            }
        }
        self.push(ms, y);
    }

    // A desktop placement change dispatches a new Move with the previous
    // coordinate AND timestamp. It has weight in LSQ2 but cannot make a
    // stale pointer look like a fresh physical move.
    pub(super) fn layout_move(&mut self) {
        if self.len != 0 {
            let last = self.last();
            self.push(self.time[last], self.position[last]);
        }
    }

    fn push(&mut self, ms: u64, y: f32) {
        self.time[self.next] = ms;
        self.position[self.next] = y;
        self.next = (self.next + 1) % N;
        self.len = (self.len + 1).min(N);
    }

    /// UP only expires the history. Returns signed units per second.
    pub(super) fn velocity_before_up(&self, up_ms: u64) -> f32 {
        let end = self.time[self.last()];
        if self.len < 2 || up_ms < end || up_ms - end > PAUSE_MS {
            return 0.;
        }
        let mut time = [0.; N];
        let mut y = [0.; N];
        let mut n = 0;
        for j in 0..self.len {
            let i = (self.last() + N - j) % N;
            let age = end - self.time[i];
            if age > HORIZON_MS {
                break;
            }
            time[j] = -(age as f32);
            y[j] = self.position[i];
            n += 1;
        }
        let speed = 1000. * tangent(&time[..n], &y[..n]);
        if speed.is_finite() { speed } else { 0. }
    }
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

fn unit(v: &mut [f32]) {
    let inv = 1. / dot(v, v).sqrt().max(1e-6);
    for x in v {
        *x *= inv;
    }
}

fn remove_component(v: &mut [f32], basis: &[f32]) {
    let scale = dot(v, basis);
    for (x, q) in v.iter_mut().zip(basis) {
        *x -= scale * q;
    }
}

// Solve y = a + b*t + c*t² for b using the same f32 Gram-Schmidt
// order as Compose's polyFitLeastSquares. Two samples fit a line.
fn tangent(t: &[f32], y: &[f32]) -> f32 {
    let n = t.len();
    // Samples are newest first. A repeated event contributes weight, but
    // the degree of a fit is limited by the number of distinct timestamps.
    if n < 2 || t[0] == t[n - 1] {
        return 0.;
    }
    if n > 2 {
        let split = t.iter().take_while(|&&x| x == t[0]).count();
        if t[split] == t[n - 1] {
            // Exactly two timestamps. The linear least-squares fit goes
            // through their mean positions, even for conflicting samples.
            let mean = |values: &[f32]| {
                values.iter().copied().map(f64::from).sum::<f64>() / values.len() as f64
            };
            let (newer, older) = y.split_at(split);
            return ((mean(newer) - mean(older)) / f64::from(t[0] - t[split])) as f32;
        }
    }
    let q0 = &mut [1.; N][..n];
    unit(q0);
    let q1 = &mut [0.; N][..n];
    q1.copy_from_slice(t);
    remove_component(q1, q0);
    unit(q1);
    let mut rhs = dot(q1, y);
    if n >= 3 {
        let t2 = &mut [0.; N][..n];
        for (s, x) in t2.iter_mut().zip(t) {
            *s = x * x;
        }
        let q2 = &mut [0.; N][..n];
        q2.copy_from_slice(t2);
        remove_component(q2, q0);
        remove_component(q2, q1);
        unit(q2);
        let c = dot(q2, y) / dot(q2, t2);
        rhs -= dot(q1, t2) * c;
    }
    rhs / dot(q1, t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_times_do_not_create_a_quadratic_fit() {
        assert_eq!(tangent(&[0.; N], &[277.; N]), 0.);
        assert_eq!(tangent(&[0., 0.], &[277., 333.]), 0.);

        // Prefix of picker-both minute: DOWN at 300, MOVE at 333.
        // The slope must not depend on screen origin or refresh count.
        for gap in [17., 33.] {
            for origin in [0., 277., 1000.] {
                for total in 3..=N {
                    for newer in 1..total {
                        let mut time = [-gap; N];
                        time[..newer].fill(0.);
                        let mut y = [origin; N];
                        y[..newer].fill(origin + 56.);
                        assert_eq!(tangent(&time[..total], &y[..total]), 56. / gap);
                        y[..newer].fill(origin - 56.);
                        assert_eq!(tangent(&time[..total], &y[..total]), -56. / gap);
                    }
                }
            }
        }
        // Two observations at each instant, with distinct screen positions.
        assert_eq!(tangent(&[0., 0., -10., -10.], &[4., 6., 10., 20.]), -1.);
    }

    #[test]
    fn repeated_times_keep_their_weight_in_a_full_rank_fit() {
        // c27bc93 desktop picker-both: release velocities in physical px/s.
        let hour_t = [0., 0., -17., -17., -34., -34., -50., -50., -84., -84., -84.];
        let hour_y = [
            285., 285., 352., 352., 419., 419., 486., 486., 553., 553., 553.,
        ];
        assert_eq!(1000. * tangent(&hour_t, &hour_y), -4_880.897_5);

        let minute_t = [0., 0., -17., -17., -33., -33., -50., -50., -83., -83., -83.];
        let minute_y = [
            529., 529., 462., 462., 396., 396., 333., 333., 277., 277., 277.,
        ];
        assert_eq!(1000. * tangent(&minute_t, &minute_y), 4_993.148);
    }

    #[test]
    fn number_picker_release_and_catch_trajectories() {
        // c27bc93 NumberPickerTest.kt:102–110, 195–216, 417–423.
        // Density 1, five 42 px rows and 18 px touch slop.
        for (count, step, expected) in [
            (3, 0.5, -2_499.58),
            (4, 1.2, -6582.328),
            (3, 0.8, -4311.327),
        ] {
            let mut m = PickerVelocity::default();
            m.down(0, 105.);
            let mut y = 86.;
            m.add(16, y);
            for i in 1..=count {
                y -= 42. * step;
                m.add(16 + 10 * i, y);
            }
            let up = 16 + 10 * count;
            assert!((m.velocity_before_up(up) - expected).abs() < 0.02);
            // A fresh catch with a deliberate pause must not launch again.
            m.down(up + 48, 105.);
            m.add(up + 64, 86.);
            m.add(up + 144, 86.);
            assert_eq!(m.velocity_before_up(up + 144), 0.);
        }
    }

    #[test]
    fn placement_moves_keep_the_event_timestamp_and_their_lsq_weight() {
        // Mouse trace on a 1.75x desktop, NumberPicker.kt at c27bc93.
        // The compact header is moving as the minute wheel is caught.
        let mut m = PickerVelocity::default();
        m.down(300, 277.);
        m.layout_move();
        m.layout_move();
        for (ms, y) in [(333, 333.), (350, 396.), (366, 462.), (383, 529.)] {
            m.add(ms, y);
            m.layout_move();
        }
        assert!((m.velocity_before_up(400) - 4993.148).abs() < 0.01);
        m.layout_move();
        assert_eq!(m.velocity_before_up(424), 0.);
    }

    #[test]
    fn two_samples_use_last_move_not_lift_and_a_pause_restarts_tracking() {
        let mut m = PickerVelocity::default();
        m.down(116, 100.);
        m.add(133, 84.);
        assert!((m.velocity_before_up(150) + 941.1765).abs() < 0.01);
        assert_eq!(m.velocity_before_up(173), m.velocity_before_up(150));
        assert_eq!(m.velocity_before_up(174), 0.);
        m.add(174, 56.);
        assert_eq!(m.velocity_before_up(174), 0.);
        m.add(185, 67.);
        assert!((m.velocity_before_up(185) - 1000.).abs() < 0.01);
    }

    #[test]
    fn real_braking_move_and_inclusive_horizon() {
        // src/pickers/input_tests.rs:620–645. Positions are relative pixels.
        let mut m = PickerVelocity::default();
        m.down(116, 0.);
        for (ms, y) in [
            (150, -22.),
            (166, -47.),
            (183, -72.),
            (200, -77.),
            (216, -77.),
        ] {
            m.add(ms, y);
        }
        assert!((m.velocity_before_up(233) + 520.81445).abs() < 0.02);
    }

    #[test]
    fn pre_slop_motion_and_forty_ms_gaps_are_part_of_the_fit() {
        let mut m = PickerVelocity::default();
        m.down(0, 100.);
        m.add(12, 98.);
        m.add(24, 88.);
        m.add(34, 68.);
        assert!((m.velocity_before_up(34) + 2246.194).abs() < 0.02);
        m.down(0, 0.);
        m.add(40, 40.);
        m.add(80, 60.);
        assert!((m.velocity_before_up(80) - 250.).abs() < 0.02);
    }

    #[test]
    fn final_event_per_batch_and_twenty_sample_ring() {
        let mut m = PickerVelocity::default();
        m.down(0, 200.);
        for i in 1..=20 {
            m.add(4 * i, -200.);
            m.add(4 * i, 2. * i as f32);
        }
        assert!((m.velocity_before_up(80) - 500.).abs() < 0.03);
    }
}
