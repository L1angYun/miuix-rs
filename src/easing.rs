// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//
// Adapted from the Apache-2.0-licensed compose-miuix-ui animation sources.

//! Miuix animation easing curves and Folme spring parameters.
//!
//! Easing curves map an elapsed fraction to an interpolated fraction.
//! Inputs are normally in `0.0..=1.0` and are deliberately left unclamped,
//! matching the upstream implementations.
//!
//! # Examples
//!
//! | Expression | Result |
//! |---|---:|
//! | `AccelerateEasing::default().transform(0.5)` | `0.25` |
//! | `AccelerateEasing::new(2.0).transform(0.5)` | `0.0625` |
//! | `DecelerateEasing::default().transform(0.5)` | `0.75` |
//! | `DecelerateEasing::new(2.0).transform(0.5)` | `0.9375` |
//! | `SinOutEasing.transform(0.5)` | `≈ 0.707107` |

use std::f64::consts::{FRAC_PI_2, TAU};

/// A curve that maps elapsed animation time to interpolated progress.
pub trait Easing {
    /// Transforms a fraction without clamping its input or output.
    #[must_use]
    fn transform(&self, fraction: f32) -> f32;
}

/// An accelerating curve equivalent to Android's `AccelerateInterpolator`.
///
/// The curve follows `y = x^(2 × factor)`. The default factor of `1.0`
/// produces a quadratic curve. Larger factors give a slower start and
/// a faster finish.
///
/// For example, `AccelerateEasing::new(0.5)` produces linear interpolation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AccelerateEasing {
    double_factor: f32,
}

impl AccelerateEasing {
    /// Creates an accelerating curve with the specified factor.
    #[must_use]
    pub const fn new(factor: f32) -> Self {
        Self {
            double_factor: 2.0 * factor,
        }
    }

    /// Returns the accelerated progress at `fraction`.
    #[inline]
    #[must_use]
    pub fn transform(&self, fraction: f32) -> f32 {
        if self.double_factor == 2.0 {
            fraction * fraction
        } else {
            fraction.powf(self.double_factor)
        }
    }
}

impl Default for AccelerateEasing {
    fn default() -> Self {
        Self::new(1.0)
    }
}

impl Easing for AccelerateEasing {
    #[inline]
    fn transform(&self, fraction: f32) -> f32 {
        Self::transform(self, fraction)
    }
}

/// A decelerating curve equivalent to Android's `DecelerateInterpolator`.
///
/// The curve follows `y = 1 − (1 − x)^(2 × factor)`. The default factor
/// of `1.0` produces an inverted quadratic curve. Larger factors give
/// a faster start and a slower finish.
///
/// For example, `DecelerateEasing::new(2.0).transform(0.5)` returns `0.9375`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DecelerateEasing {
    accelerate: AccelerateEasing,
}

impl DecelerateEasing {
    /// Creates a decelerating curve with the specified factor.
    #[must_use]
    pub const fn new(factor: f32) -> Self {
        Self {
            accelerate: AccelerateEasing::new(factor),
        }
    }

    /// Returns the decelerated progress at `fraction`.
    #[inline]
    #[must_use]
    pub fn transform(&self, fraction: f32) -> f32 {
        1.0 - self.accelerate.transform(1.0 - fraction)
    }
}

impl Easing for DecelerateEasing {
    #[inline]
    fn transform(&self, fraction: f32) -> f32 {
        Self::transform(self, fraction)
    }
}

/// A sine ease-out curve following `y = sin(x × π / 2)`.
///
/// Progress starts quickly and gradually slows to a stop.
///
/// For example, `SinOutEasing.transform(1.0)` returns `1.0`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SinOutEasing;

impl SinOutEasing {
    /// Creates the parameter-free sine ease-out curve.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Returns the sine-eased progress at `fraction`.
    #[inline]
    #[must_use]
    pub fn transform(&self, fraction: f32) -> f32 {
        // Kotlin evaluates the angle in Double before converting to Float.
        ((f64::from(fraction) * FRAC_PI_2) as f32).sin()
    }
}

impl Easing for SinOutEasing {
    #[inline]
    fn transform(&self, fraction: f32) -> f32 {
        Self::transform(self, fraction)
    }
}

/// Spring parameters derived from the Folme damping and response model.
///
/// The value type determines the representation of the settling threshold.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpringSpec<T = f32> {
    /// Damping ratio. A value of `1.0` is critically damped.
    pub damping_ratio: f32,

    /// Spring stiffness for unit mass, calculated as `(2π / response)²`.
    pub stiffness: f32,

    /// Displacement below which the animation can be considered settled.
    ///
    /// `None` leaves the threshold to the animation driver.
    pub visibility_threshold: Option<T>,
}

/// Converts Folme damping and response parameters into a spring specification.
///
/// A damping ratio below `1.0` permits oscillation, `1.0` gives critical
/// damping, and values above `1.0` produce overdamping. Response is measured
/// in seconds. Smaller positive response values produce faster animation.
///
/// For example, `folme_spring(0.8, 0.5, Some(0.001_f32))` produces a
/// stiffness of approximately `157.914`. Use
/// `folme_spring::<f32>(1.0, 0.5, None)` for the driver's default threshold.
#[must_use]
pub fn folme_spring<T>(
    damping: f32,
    response: f32,
    visibility_threshold: Option<T>,
) -> SpringSpec<T> {
    let angular_frequency = TAU / f64::from(response);

    SpringSpec {
        damping_ratio: damping,
        stiffness: (angular_frequency * angular_frequency) as f32,
        visibility_threshold,
    }
}

/// Compose tween's default cubic-bezier(0.4, 0, 0.2, 1).
pub fn fast_out_slow_in(x: f32) -> f32 {
    if x <= 0. || x >= 1. {
        return x;
    }
    // Invert 8t³ - 9t² + 6t = 5x with Newton's method. The denominator is
    // at least 21/8. Match both endpoints and the inverse slope 5/12 at x = 1.
    let x = f64::from(x);
    let mut t = x + (7. / 12.) * x * (1. - x);
    for _ in 0..4 {
        t = (5. * x + t * t * (16. * t - 9.)) / (6. + t * (24. * t - 18.));
    }
    (t * t * (3. - 2. * t)) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() <= 1e-6,
            "expected {expected}, got {actual}"
        );
    }

    #[test]
    fn default_curves_preserve_endpoints_and_are_monotonic() {
        let curves: [&dyn Easing; 3] = [
            &AccelerateEasing::default(),
            &DecelerateEasing::default(),
            &SinOutEasing,
        ];

        for curve in curves {
            assert_close(curve.transform(0.0), 0.0);
            assert_close(curve.transform(1.0), 1.0);

            let mut previous = 0.0;
            for step in 1..=100 {
                let current = curve.transform(step as f32 / 100.0);
                assert!(current >= previous);
                previous = current;
            }
        }
    }

    #[test]
    fn fast_out_slow_in_tracks_the_parametric_curve() {
        for x in [-1., 0., 1., 2.] {
            assert_eq!(fast_out_slow_in(x), x);
        }
        let mut previous = 0.;
        for i in 0..=1024 {
            let t = f64::from(i) / 1024.;
            let u = 1. - t;
            let x = 1.2 * u * u * t + 0.6 * u * t * t + t * t * t;
            let y = t * t * (3. * u + t);
            let value = fast_out_slow_in(x as f32);
            assert!(value >= previous);
            assert!((f64::from(value) - y).abs() <= f64::from(f32::EPSILON));
            previous = value;
        }
    }

    #[test]
    fn default_factors_produce_quadratic_curves() {
        assert_eq!(AccelerateEasing::default().transform(0.5), 0.25);
        assert_eq!(DecelerateEasing::default().transform(0.5), 0.75);
    }

    #[test]
    fn custom_factors_control_curve_strength() {
        assert_close(AccelerateEasing::new(2.0).transform(0.5), 0.0625);
        assert_close(DecelerateEasing::new(2.0).transform(0.5), 0.9375);

        for fraction in [0.0, 0.25, 0.5, 0.75, 1.0] {
            assert_close(AccelerateEasing::new(0.5).transform(fraction), fraction);
            assert_close(DecelerateEasing::new(0.5).transform(fraction), fraction);
        }
    }

    #[test]
    fn acceleration_and_deceleration_are_mirrored() {
        for factor in [0.25, 0.75, 1.0, 1.5, 3.0] {
            let accelerate = AccelerateEasing::new(factor);
            let decelerate = DecelerateEasing::new(factor);

            for fraction in [0.1, 0.3, 0.5, 0.9] {
                assert_close(
                    decelerate.transform(fraction),
                    1.0 - accelerate.transform(1.0 - fraction),
                );
            }
        }
    }

    #[test]
    fn sine_out_matches_known_angles() {
        assert_close(SinOutEasing.transform(1.0 / 3.0), 0.5);
        assert_close(SinOutEasing.transform(0.5), std::f32::consts::FRAC_1_SQRT_2);
    }

    #[test]
    fn fractions_are_not_clamped() {
        assert_eq!(AccelerateEasing::default().transform(-0.5), 0.25);
        assert_eq!(AccelerateEasing::default().transform(1.5), 2.25);
        assert_eq!(DecelerateEasing::default().transform(1.5), 0.75);
        assert_close(SinOutEasing.transform(2.0), 0.0);
    }

    #[test]
    fn folme_spring_preserves_parameters_and_scales_stiffness() {
        let spring = folme_spring(0.8, 0.5, Some(0.001_f32));
        assert_eq!(spring.damping_ratio, 0.8);
        assert_eq!(spring.visibility_threshold, Some(0.001));
        assert!((spring.stiffness - 157.91367).abs() < 1e-4);

        let faster = folme_spring::<f32>(1.0, 0.25, None);
        assert_eq!(faster.visibility_threshold, None);
        assert_eq!(faster.stiffness, spring.stiffness * 4.0);
    }
}
