// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//! Rust adaptation of Miuix's CrossActivityTransition.kt (Apache-2.0).
//! All drawing coordinates are logical points. Scale about the layer center,
//! then apply translation. Directions are physical, independent of RTL.

use super::{NavPhase, driver::VISIBILITY_THRESHOLD};
use egui::{Rect, Vec2, emath::TSTransform, vec2};

/// Duration of classic slides and predictive commits, in seconds.
pub const CROSS_ACTIVITY_DURATION: f32 = 0.450;

const DRIFT: f32 = 96.0;
const EDGE_MARGIN: f32 = 8.0;
const MIN_SCALE: f32 = 0.9;
const MIN_SPAN: f32 = 0.001;
/// Critical damping is used for cancellation.
pub const CROSS_ACTIVITY_CANCEL_STIFFNESS: f32 = 1500.0;
const BOUNCE_STIFFNESS: f32 = 200.0;
const BOUNCE_DAMPING: f32 = 0.75;

/// Physical edge where the back gesture began.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CrossActivityEdge {
    #[default]
    None,
    Left,
    Right,
}

/// Live gesture values, frozen at release throughout commit or cancellation.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CrossActivityGesture {
    /// Fraction of the back gesture completed.
    pub progress: f32,
    pub edge: CrossActivityEdge,
    /// Current touch Y minus initial touch Y, in logical points.
    pub touch_delta_y: f32,
}

/// Inputs shared by both layers of a cross-activity transition.
///
/// Use [`Self::frame`] for the built-in motion tracks or
/// [`Self::frame_at_depth`] when a navigation host supplies its own depth.
/// A gesture takes precedence over the programmatic direction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CrossActivitySample {
    /// Viewport dimensions in logical points.
    pub size: Vec2,
    /// Physical pixels per logical point.
    pub pixels_per_point: f32,
    /// Selects classic close instead of open for programmatic navigation.
    pub pop: bool,
    pub phase: NavPhase,
    /// Seconds since the current settle began.
    pub elapsed_seconds: f32,
    /// Gesture progress per second, positive toward back.
    pub release_velocity: f32,
    pub gesture: Option<CrossActivityGesture>,
}

impl Default for CrossActivitySample {
    fn default() -> Self {
        Self {
            size: Vec2::ZERO,
            pixels_per_point: 1.0,
            pop: false,
            phase: NavPhase::Idle,
            elapsed_seconds: 0.0,
            release_velocity: 0.0,
            gesture: None,
        }
    }
}

/// Center-pivot layer transform and independent alpha tracks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CrossActivityFrame {
    pub translation: Vec2,
    pub scale: f32,
    pub opacity: f32,
    /// Fraction of the host's configured scrim strength.
    pub scrim: f32,
}

impl Default for CrossActivityFrame {
    fn default() -> Self {
        Self {
            translation: Vec2::ZERO,
            scale: 1.0,
            opacity: 1.0,
            scrim: 0.0,
        }
    }
}

// Invert the monotone cubic's X coordinate once for both Y and dy/dx.
// All three curves below have strictly positive dx/dt, including at the knot.
#[inline]
fn cubic(x: f32, a: (f32, f32), b: (f32, f32)) -> (f32, f32) {
    if x <= 0.0 || x >= 1.0 {
        // The second segment begins with a non-zero tangent at the join.
        let slope = if x == 0.0 { a.1 / a.0 } else { 0.0 };
        return (x.clamp(0.0, 1.0), slope);
    }
    let coord = |t: f64, u: f32, v: f32| {
        let s = 1.0 - t;
        3.0 * s * t * (s * f64::from(u) + t * f64::from(v)) + t * t * t
    };
    let derivative = |t: f64, u: f32, v: f32| {
        let s = 1.0 - t;
        let (u, v) = (f64::from(u), f64::from(v));
        3.0 * (s * s * u + 2.0 * s * t * (v - u) + t * t * (1.0 - v))
    };
    let x = f64::from(x);
    let mut t = x;
    let (mut lo, mut hi) = (0.0, 1.0);
    // Newton steps usually converge within a few iterations. Keep a bracket
    // for the steep section of the second segment and bound the fallback.
    for step in 0..40 {
        let delta = coord(t, a.0, b.0) - x;
        if delta.abs() <= f64::EPSILON {
            break;
        }
        if delta < 0.0 {
            lo = t;
        } else {
            hi = t;
        }
        if step < 8 {
            let next = t - delta / derivative(t, a.0, b.0);
            if next > lo && next < hi {
                t = next;
                continue;
            }
        }
        t = (lo + hi) * 0.5;
    }
    (
        coord(t, a.1, b.1) as f32,
        (derivative(t, a.1, b.1) / derivative(t, a.0, b.0)) as f32,
    )
}

impl CrossActivityFrame {
    /// Scale the page around the viewport center before applying translation.
    /// The host composites the resulting group at `opacity` and paints the
    /// lower layer's scrim across the whole viewport, outside the transform.
    pub fn transform(self, viewport: Rect) -> TSTransform {
        TSTransform::new(
            viewport.center().to_vec2() * (1. - self.scale) + self.translation,
            self.scale,
        )
    }
}

/// AOSP's two-segment `fast_out_extra_slow_in` interpolator.
pub fn cross_activity_easing(fraction: f32) -> f32 {
    easing_sample(fraction).0
}

pub(super) fn easing_sample(fraction: f32) -> (f32, f32) {
    const X: f32 = 0.166666;
    const Y: f32 = 0.4;
    if fraction < X {
        let (value, slope) = cubic(fraction / X, (0.05 / X, 0.0), (0.133333 / X, 0.06 / Y));
        (Y * value, Y / X * slope)
    } else {
        let (value, slope) = cubic(
            (fraction - X) / (1.0 - X),
            ((0.208333 - X) / (1.0 - X), (0.82 - Y) / (1.0 - Y)),
            ((0.25 - X) / (1.0 - X), 1.0),
        );
        (Y + (1.0 - Y) * value, (1.0 - Y) / (1.0 - X) * slope)
    }
}

fn back_easing(progress: f32) -> f32 {
    cubic(progress, (0.1, 0.1), (0.0, 1.0)).0
}

fn card_scale(top: f32) -> f32 {
    MIN_SCALE + (1.0 - MIN_SCALE) * top
}

// Kotlin fastRoundToInt resolves half-pixel ties toward positive infinity.
fn pixel(x: f32) -> f32 {
    (f64::from(x) + 0.5).floor() as f32
}

fn snap_edge(translation: f32, scale: f32, extent: f32) -> f32 {
    let inset = extent * (1.0 - scale) * 0.5;
    pixel(translation + inset) - inset
}

fn y_shift(delta: f32, height: f32, scale: f32, density: f32) -> f32 {
    if height <= 0.0 {
        return 0.0;
    }
    let ratio = delta.abs().min(height * 0.5) / (height * 0.5);
    let damped = 1.0 - (1.0 - ratio) * (1.0 - ratio);
    let limit = ((height - height * scale) * 0.5 - EDGE_MARGIN * density).max(0.0);
    (limit * damped).copysign(delta)
}

// Critically damped progress spring with the navigation driver's release seed.
fn cancel_progress(progress: f32, velocity: f32, t: f32) -> f32 {
    if progress <= 0.0 {
        return 0.0;
    }
    let omega = CROSS_ACTIVITY_CANCEL_STIFFNESS.sqrt();
    let seed = velocity.max(0.0);
    let decay = (-omega * t).exp();
    let travel = (seed + omega * progress) * t;
    let position = (progress + travel) * decay;
    let speed = (seed - omega * travel) * decay;
    if !position.is_finite()
        || (position.abs() < VISIBILITY_THRESHOLD && speed.abs() < VISIBILITY_THRESHOLD * omega)
    {
        0.0
    } else {
        position.clamp(0.0, 1.0)
    }
}

fn bounce_scale(gesture: CrossActivityGesture, velocity: f32, t: f32) -> f32 {
    let factor = if gesture.edge == CrossActivityEdge::None {
        1.0
    } else {
        2.0
    };
    let floor = if gesture.progress < 0.1 { 120.0 } else { 0.0 };
    let kick = (velocity.abs() * 100.0 * (1.0 - MIN_SCALE) * factor).clamp(floor, 1000.0);
    if kick <= 0.0 {
        return 1.0;
    }
    let omega = BOUNCE_STIFFNESS.sqrt();
    let damped = omega * (1.0 - BOUNCE_DAMPING * BOUNCE_DAMPING).sqrt();
    let overlay = -(kick / damped) * (-BOUNCE_DAMPING * omega * t).exp() * (damped * t).sin();
    ((100.0 + overlay) / 100.0).min(1.0)
}

impl CrossActivitySample {
    fn predictive(self) -> bool {
        self.gesture.is_some()
            || matches!(
                self.phase,
                NavPhase::Gesture | NavPhase::Commit | NavPhase::Cancel
            )
    }

    fn velocity(self) -> f32 {
        if self.release_velocity.is_finite() {
            self.release_velocity
        } else {
            0.0
        }
    }

    fn time(self) -> f32 {
        self.elapsed_seconds.max(0.0)
    }

    fn gesture(self) -> Option<CrossActivityGesture> {
        self.gesture.map(|mut g| {
            // A finger never reaches the unload boundary. A commit can.
            g.progress = if g.progress.is_finite() {
                g.progress.clamp(0., 1. - MIN_SPAN)
            } else {
                0.
            };
            if !g.touch_delta_y.is_finite() {
                g.touch_delta_y = 0.;
            }
            g
        })
    }

    /// Fraction of the upper page's travel, from absent (0) to covering (1).
    /// For a pair of adjacent pages this is also the lower page's relative
    /// depth. Pass live gesture data during dragging and freeze it at release.
    pub fn depth_fraction(self) -> f32 {
        let t = self.time();
        let travel = || cross_activity_easing(t / CROSS_ACTIVITY_DURATION);
        if self.predictive() {
            let release = self.gesture().map_or(0., |g| g.progress);
            match self.phase {
                NavPhase::Commit => (1. - release) * (1. - travel()),
                NavPhase::Cancel => 1. - cancel_progress(release, self.velocity(), t),
                _ => 1. - release,
            }
        } else {
            let travel = if self.phase == NavPhase::Programmatic {
                travel()
            } else {
                1.
            };
            if self.pop { 1. - travel } else { travel }
        }
    }

    /// Sample either side of a single transition using the preset's own clock.
    /// The upper page enters on push and leaves on pop. The lower page carries
    /// the scrim fraction, which is multiplied by the host's dim amount.
    pub fn frame(self, upper: bool) -> CrossActivityFrame {
        let depth = self.depth_fraction() - f32::from(upper);
        let removing = if self.predictive() {
            self.phase == NavPhase::Commit
        } else {
            self.pop
        };
        self.frame_at_depth(depth, upper && removing)
    }

    /// Sample a host-controlled position using `driver.depth() - layer.index as f32`
    /// and `layer.removing`. Only an incoming or outgoing layer can run an alpha
    /// ramp. A resident page at zero depth remains fully opaque.
    pub fn frame_at_depth(self, depth: f32, removing: bool) -> CrossActivityFrame {
        // NavPresentation.roleFor keeps the endpoint in Top across tiny jitter.
        let outgoing = removing && depth < -0.001;
        let incoming = !removing && depth < -0.001;
        let density = if self.pixels_per_point.is_finite() && self.pixels_per_point > 0.0 {
            self.pixels_per_point
        } else {
            1.0
        };
        let drift = DRIFT * density;
        let p = (1.0 + depth).clamp(0.0, 1.0);
        let covered = depth.clamp(0.0, 1.0);
        let t = self.time();

        if !self.predictive() {
            let tx = if depth <= 0.0 {
                (1.0 - p) * drift
            } else {
                -covered * drift
            };
            let timed = self.phase == NavPhase::Programmatic;
            let opacity = match self.pop {
                false if incoming => {
                    if timed {
                        (t * 1000.0 - 50.0) / 83.0
                    } else {
                        (p - 0.12) / 0.71
                    }
                }
                true if outgoing => {
                    if timed {
                        1.0 - (t * 1000.0 - 35.0) / 83.0
                    } else {
                        (p - 0.21) / 0.74
                    }
                }
                _ => 1.0,
            };
            return CrossActivityFrame {
                translation: vec2(pixel(tx) / density, 0.0),
                opacity: opacity.clamp(0.0, 1.0),
                ..Default::default()
            };
        }

        let width = self.size.x.max(0.0) * density;
        let height = self.size.y.max(0.0) * density;
        let committing = self.phase == NavPhase::Commit;
        let clock = t / CROSS_ACTIVITY_DURATION;
        let gesture = self.gesture();
        let span = gesture.map_or(1.0, |g| (1.0 - g.progress).max(MIN_SPAN));
        let scrim = if committing {
            (1.0 - clock).clamp(0.0, 1.0)
        } else {
            (covered / span).clamp(0.0, 1.0)
        };
        let bounce = match gesture {
            Some(g) if committing => bounce_scale(g, self.velocity(), t),
            _ => 1.0,
        };
        let hug = if gesture.is_some_and(|g| g.edge == CrossActivityEdge::Right) {
            0.0
        } else {
            (width * (1.0 - MIN_SCALE) * 0.5 - EDGE_MARGIN * density).max(0.0)
        };

        let (mut scale, tx, opacity) = if depth <= 0.0 {
            let post = (1.0 - p / span).clamp(0.0, 1.0);
            if outgoing && committing && gesture.is_some() {
                let release_top = 1.0 - back_easing(1.0 - span);
                let start = card_scale(release_top);
                let grown = start + (1.0 - start) * post;
                let tx = (1.0 - release_top) * hug + post * drift;
                (grown * bounce, tx, (1.0 - 5.0 * clock).max(0.0))
            } else {
                let top = if gesture.is_some() {
                    1.0 - back_easing(1.0 - p)
                } else {
                    p
                };
                let opacity = match gesture {
                    Some(_) if outgoing => (1.0 - post * 3.5).max(0.0),
                    Some(_) => 1.0,
                    None => (p / 0.2).clamp(0.0, 1.0),
                };
                (card_scale(top) * bounce, (1.0 - top) * hug, opacity)
            }
        } else {
            let post = match gesture {
                Some(g) => ((1.0 - covered - g.progress) / (1.0 - g.progress)).clamp(0.0, 1.0),
                None => 1.0 - covered,
            };
            let scale = gesture.map_or(1.0, |g| {
                let travel = if committing {
                    g.progress
                } else {
                    1.0 - covered
                };
                let live = card_scale(1.0 - back_easing(travel));
                (live + (1.0 - live) * post) * bounce
            });
            (scale, -(1.0 - post) * drift, 1.0)
        };

        if width > 0.0 && (depth <= 0.0 || gesture.is_some()) {
            scale = pixel(scale * width) / width;
        }
        let ty = gesture.map_or(0.0, |g| {
            y_shift(g.touch_delta_y * density, height, scale, density)
        });
        CrossActivityFrame {
            translation: vec2(snap_edge(tx, scale, width), snap_edge(ty, scale, height)) / density,
            scale,
            opacity,
            scrim,
        }
    }
}

#[cfg(test)]
mod tests;
