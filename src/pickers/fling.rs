// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the Apache-2.0 basic/NumberPicker.kt.

use super::Wheel;

const STOP: f32 = 0.1;
const RATE: f32 = -4.2 * 2.;

/// A launch snapshot. The committed destination and visible row can differ.
/// Sample from the launch time, never by summing frame-local displacements.
#[derive(Clone, Copy)]
pub(super) struct Fling {
    row: i32,
    fraction: f64,
    velocity: f64,
    duration_ms: u64,
}

impl Fling {
    pub(super) fn new(row: i32, fraction: f64, velocity: f64) -> Self {
        let fraction = if fraction.is_finite() { fraction } else { 0. };
        let velocity = if velocity.is_finite() { velocity } else { 0. };
        let speed = velocity.abs() as f32;
        let duration_ms = if speed <= STOP {
            0
        } else if speed.is_finite() {
            // FloatExponentialDecaySpec truncates the duration to whole ms.
            (1000. * (STOP / speed).ln() / RATE) as u64
        } else {
            ((velocity.abs().ln() - 0.1_f64.ln()) * (1000. / 8.4)) as u64
        };
        Self {
            row,
            fraction,
            velocity,
            duration_ms,
        }
    }

    pub(super) fn target(self, wheel: Wheel) -> i32 {
        self.at_ms(wheel, self.duration_ms).0
    }

    /// Returns the painted row, signed remainder and whether to start the spring.
    pub(super) fn sample(self, wheel: Wheel, elapsed_seconds: f64) -> (i32, f64, bool) {
        let (row, carry, done, _) = self.sample_with_travel(wheel, elapsed_seconds);
        (row, carry, done)
    }

    // The final field is the continuous displacement from the launch row
    // before wrapping. One display interval may span several whole turns.
    pub(super) fn sample_with_travel(
        self,
        wheel: Wheel,
        elapsed_seconds: f64,
    ) -> (i32, f64, bool, f64) {
        let elapsed_ns = (elapsed_seconds * 1e9).round() as u64;
        self.at_ms(wheel, elapsed_ns / 1_000_000)
    }

    fn at_ms(self, wheel: Wheel, ms: u64) -> (i32, f64, bool, f64) {
        if wheel.len() <= 1 {
            return (wheel.lo, 0., true, 0.);
        }
        let done = ms >= self.duration_ms;
        let index = f64::from(self.row) - f64::from(wheel.lo);
        let v = self.velocity as f32;
        let mut carry = self.fraction;
        let rows = if v.abs() <= STOP {
            0.
        } else if wheel.len() > i64::from(i32::MAX)
            || index + self.fraction.abs() + self.velocity.abs() / 8.4 >= (1 << 23) as f64
        {
            // Ranges wider than Compose's Int itemCount use relative
            // displacement throughout, including near their lower end.
            // Otherwise even a 3/8-row launch can round to a half-row at
            // index 2^22. At 2^23 f32 cannot represent half-rows at all.
            if done {
                // Divide in tenths so an exact half-row stays a tie.
                // (29.5 - 0.1) / 8.4 is one f64 step short of 3.5.
                let tenths = self.velocity.abs().mul_add(10., -1.);
                if tenths.is_finite() {
                    tenths.copysign(self.velocity) / 84.
                } else {
                    self.velocity / 8.4
                }
            } else {
                -(-8.4 * ms as f64 / 1000.).exp_m1() * self.velocity / 8.4
            }
        } else {
            let start = (index + self.fraction) as f32;
            let q = v / RATE;
            let factor = if done {
                // DecayAnimation uses the projected endpoint when finished,
                // not the exponential sampled at the truncated duration.
                (STOP / v).abs()
            } else {
                f64::from(RATE * ms as f32 / 1000.).exp() as f32
            };
            // Preserve Compose's Float operation order near half-row ties.
            carry = 0.;
            f64::from((start - q) + q * factor) - index
        };
        let travel = rows + carry;
        let value = wheel.advance(self.row, rows, &mut carry);
        (
            value,
            carry,
            done || wheel.at_edge(value, carry, self.velocity),
            travel,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHEEL: Wheel = Wheel {
        lo: 0,
        hi: 9,
        wrap: false,
    };

    #[test]
    fn threshold_and_float_order_decide_the_committed_row() {
        assert_eq!(Fling::new(5, 0., 4.25).target(WHEEL), 5);
        let tie = Fling::new(5, 0., 29.5);
        assert_eq!(tie.target(WHEEL), 9);
        assert_eq!(tie.sample(WHEEL, 0.676).0, 8);
        assert_eq!(tie.sample(WHEEL, 0.677), (9, -0.5, true));
        assert_eq!(Fling::new(5, 0., -29.5).target(WHEEL), 1);
        assert_eq!(Fling::new(8, 0., -29.5).target(WHEEL), 5);
    }

    #[test]
    fn catching_reads_the_painted_row_on_the_total_millisecond_clock() {
        let fling = Fling::new(5, 0., 32.6);
        assert_eq!(fling.target(WHEEL), 9);
        let first = fling.sample(WHEEL, 1. / 60.);
        assert_eq!(first.0, 5);
        assert!((first.1 - 0.488067626953125).abs() < 1e-6);
        assert!(!first.2);
        assert_eq!(fling.sample(WHEEL, 0.016), first);
        assert_eq!(fling.sample(WHEEL, 0.017).0, 6);
        assert_eq!(fling.sample(WHEEL, 0.048).0, 6);
        assert_eq!(fling.sample(WHEEL, 0.688).0, fling.target(WHEEL));
    }

    #[test]
    fn an_interrupted_decay_reports_complete_turns_even_after_a_skipped_frame() {
        let wheel = Wheel {
            lo: 1,
            hi: 5,
            wrap: true,
        };
        for direction in [1., -1.] {
            let fling = Fling::new(3, 0., direction * 168.);
            for (elapsed, expected) in [(0.12, 13), (0.12, 13), (0.40, 19), (1., 20)] {
                let (row, carry, done, travel) = fling.sample_with_travel(wheel, elapsed);
                assert_eq!((row, carry, done), fling.sample(wheel, elapsed));
                let crossed = super::super::nearest_row(travel) as i64;
                assert_eq!(crossed, expected * direction as i64);
                assert_eq!(wheel.wrapped(3, crossed), row);
                assert!((travel - crossed as f64 - carry).abs() < 1e-6);
            }
        }
    }

    #[test]
    fn stop_only_at_the_center_of_the_endpoint_or_wrap() {
        let fling = Fling::new(8, 0., 42.);
        let near = fling.sample(WHEEL, 0.016);
        assert_eq!(near.0, 9);
        assert!(near.1 < 0. && !near.2);
        assert_eq!(fling.sample(WHEEL, 0.030), (9, 0., true));
        let wrapped = Wheel {
            wrap: true,
            ..WHEEL
        };
        assert_eq!(fling.target(wrapped), 3);
        assert_eq!(Fling::new(0, 0., -42.).target(wrapped), 5);
    }

    #[test]
    fn full_range_fling_preserves_the_same_subrow_launch_at_every_origin() {
        for wrap in [false, true] {
            let full = Wheel {
                lo: i32::MIN,
                hi: i32::MAX,
                wrap,
            };
            for sign in [-1., 1.] {
                let fraction = sign * 3. / 8.;
                let velocity = sign * 0.5;
                let reference = Fling::new(0, fraction, velocity);
                for row in [i32::MIN + 2, i32::MIN + (1 << 22) + 2, i32::MAX - 2] {
                    let fling = Fling::new(row, fraction, velocity);
                    assert_eq!(fling.sample(full, 0.), (row, fraction, false));
                    // The remaining travel is below 1/8 row in both directions.
                    assert_eq!(fling.target(full), row);
                    for time in [0.016, 0.080, 1.] {
                        let (_, offset, done) = reference.sample(full, time);
                        assert_eq!(fling.sample(full, time), (row, offset, done));
                    }
                }
            }
        }
    }

    #[test]
    fn relative_half_row_ties_round_toward_increasing_values_even_across_wrap() {
        let full = Wheel {
            lo: i32::MIN,
            hi: i32::MAX,
            wrap: true,
        };
        let row = i32::MIN + 5;
        let speed = 29.5_f64;
        assert_eq!(Fling::new(row, 0., speed.next_down()).target(full), row + 3);
        assert_eq!(Fling::new(row, 0., speed).target(full), row + 4);
        let forward = Fling::new(i32::MAX, 0., speed);
        let reverse = Fling::new(i32::MIN, 0., -speed);
        assert_eq!(forward.sample(full, 1.), (i32::MIN + 3, -0.5, true));
        assert_eq!(reverse.sample(full, 1.), (i32::MAX - 2, -0.5, true));
        let bounded = Wheel {
            wrap: false,
            ..full
        };
        assert_eq!(forward.sample(bounded, 1.), (i32::MAX, 0., true));
        assert_eq!(reverse.sample(bounded, 1.), (i32::MIN, 0., true));
    }

    #[test]
    fn retain_fraction_at_extreme_indices_and_ignore_nonfinite_speed() {
        let full = Wheel {
            lo: i32::MIN,
            hi: i32::MAX,
            wrap: true,
        };
        assert_eq!(Fling::new(i32::MAX, 0.25, 4.25).target(full), i32::MIN);
        assert_eq!(
            Fling::new(i32::MAX, 0.25, f64::NAN).sample(full, 1.),
            (i32::MAX, 0.25, true)
        );
        assert_eq!(Fling::new(5, -0.5, 0.1).sample(WHEEL, 0.), (5, -0.5, true));
    }
}
