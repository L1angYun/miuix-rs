// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from GlassMotion.kt (Apache-2.0).

//! Spring and tween presets for glass components. The navigation solver
//! consumes the same damping ratios and response times as the public springs.

use crate::{Easing, SpringSpec, folme_spring};
use egui::Color32;

// Keep the response in seconds for the analytical solver. Recovering it
// from a rounded stiffness would change the trajectory at subpixel scales.
pub(super) const LEAD: (f32, f32) = (0.7, 0.4);
pub(super) const TRAIL: (f32, f32) = (0.75, 0.5);
pub(super) const FOLLOW: (f32, f32) = (1., 0.15);
const TRANSFORM_VISIBILITY_THRESHOLD: f32 = 0.0015;

pub(super) fn press_fill_spec(held: bool) -> (f32, f32) {
    if held { (1., 0.2) } else { (0.95, 0.35) }
}

pub(super) fn press_scale_spec(held: bool) -> (f32, f32) {
    if held { (0.99, 0.15) } else { (0.99, 0.3) }
}

/// Timing curves used by glass tweens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlassEasing {
    Linear,
    /// Cubic Bézier with control points (0.33, 0) and (0.67, 1).
    NavContent,
}

impl Easing for GlassEasing {
    fn transform(&self, fraction: f32) -> f32 {
        match self {
            Self::Linear => fraction,
            Self::NavContent => super::nav_content(fraction),
        }
    }
}

/// Timing independent of the value being animated. A zero duration snaps
/// to the target when the delay expires.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlassTween {
    pub duration_ms: u32,
    pub delay_ms: u32,
    pub easing: GlassEasing,
}

impl GlassTween {
    const fn linear(duration_ms: u32, delay_ms: u32) -> Self {
        Self {
            duration_ms,
            delay_ms,
            easing: GlassEasing::Linear,
        }
    }

    // Test completion before easing, which can round to 1 early.
    pub(super) fn fraction(self, elapsed_seconds: f64) -> f32 {
        let elapsed_ms = elapsed_seconds * 1000. - f64::from(self.delay_ms);
        if elapsed_ms.is_nan() || elapsed_ms < 0. {
            0.
        } else if elapsed_ms >= f64::from(self.duration_ms) {
            1.
        } else {
            (elapsed_ms / f64::from(self.duration_ms)) as f32
        }
    }

    /// Sample eased progress from 0 to 1, including the start delay.
    #[must_use]
    pub fn progress(self, elapsed_seconds: f64) -> f32 {
        self.easing.transform(self.fraction(elapsed_seconds))
    }
}

/// Miuix glass motion presets. A spring's type parameter determines the
/// representation of its visibility threshold.
///
/// ```
/// use miuix::glass::GlassMotion;
/// let edge = GlassMotion::edge_spring::<f32>(true);
/// assert_eq!(edge.damping_ratio, 0.7);
/// assert_eq!(GlassMotion::fade_in().progress(0.040), 0.5);
/// ```
pub struct GlassMotion;

impl GlassMotion {
    pub const TRANSFORM_MATERIAL_MS: u32 = 80;
    pub const TRANSFORM_MATERIAL_DELAY_MS: u32 = 50;
    pub const TRANSFORM_BLUR_PX: f32 = 50.;
    pub const POPUP_START_WIDTH: f32 = 0.15;
    pub const POPUP_START_RATIO: f32 = 0.2;
    pub const POPUP_START_CORNER_DP: f32 = 4.;
    pub const POPUP_MORPH_BLUR_PX: f32 = 40.;
    pub const ARC_START_WIDTH: f32 = 0.69;
    pub const ARC_START_RATIO: f32 = 0.2;
    pub const ARC_EXIT_BLUR_DP: f32 = 30.;
    pub const ARC_VISIBLE_FRACTION: f32 = 0.1;
    pub const POPUP_ENTER_SCALE: f32 = 0.2;
    pub const POPUP_EXIT_SCALE: f32 = 0.5;
    pub const PRESS_SCALE_MIN: f32 = 0.9;
    pub const PRESS_INSET_DP: f32 = 10.;
    pub const NAV_HIDE_SCALE: f32 = 0.6;
    pub const NAV_HIDE_BLUR_DP: f32 = 18.;
    pub const NAV_SHOW_DELAY_MS: u64 = 100;

    /// Build a Folme spring with the driver's default settling threshold.
    ///
    /// # Panics
    /// Panics unless the response period in seconds is positive.
    #[must_use]
    pub fn spring_of<T>(damping: f32, response: f32) -> SpringSpec<T> {
        assert!(
            response > 0.,
            "spring response must be positive, got {response}"
        );
        folme_spring(damping, response, None)
    }

    fn from_pair<T>((damping, response): (f32, f32)) -> SpringSpec<T> {
        Self::spring_of(damping, response)
    }

    fn transform_spring(damping: f32, response: f32) -> SpringSpec {
        folme_spring(damping, response, Some(TRANSFORM_VISIBILITY_THRESHOLD))
    }

    /// Leading edge of the navigation capsule.
    #[must_use]
    pub fn nav_indicator<T>() -> SpringSpec<T> {
        Self::from_pair(LEAD)
    }

    /// Trailing edge, which lags behind the leading edge during travel.
    #[must_use]
    pub fn nav_indicator_trail<T>() -> SpringSpec<T> {
        Self::from_pair(TRAIL)
    }

    #[must_use]
    pub fn nav_drag_follow<T>() -> SpringSpec<T> {
        Self::from_pair(FOLLOW)
    }

    #[must_use]
    pub fn edge_spring<T>(leading: bool) -> SpringSpec<T> {
        if leading {
            Self::nav_indicator()
        } else {
            Self::nav_indicator_trail()
        }
    }

    #[must_use]
    pub fn nav_press_enter() -> SpringSpec<Color32> {
        Self::from_pair(press_fill_spec(true))
    }

    #[must_use]
    pub fn nav_press_exit() -> SpringSpec<Color32> {
        Self::from_pair(press_fill_spec(false))
    }

    #[must_use]
    pub fn popup_press_exit() -> SpringSpec<Color32> {
        Self::spring_of(1., 0.15)
    }

    #[must_use]
    pub fn nav_show_hide<T>() -> SpringSpec<T> {
        Self::spring_of(1., 0.3)
    }

    /// Default spring for a segmented tab indicator.
    #[must_use]
    pub fn default_spring<T>() -> SpringSpec<T> {
        Self::spring_of(0.95, 0.35)
    }

    #[must_use]
    pub fn secondary_popup(expanding: bool) -> SpringSpec {
        Self::transform_spring(0.95, if expanding { 0.35 } else { 0.2 })
    }

    #[must_use]
    pub fn bar_expand<T>() -> SpringSpec<T> {
        Self::spring_of(1., 0.3)
    }

    #[must_use]
    pub fn bar_collapse<T>() -> SpringSpec<T> {
        Self::spring_of(1., 0.15)
    }

    /// Large title tracking scroll.
    #[must_use]
    pub fn bar_track<T>() -> SpringSpec<T> {
        Self::spring_of(1., 0.6)
    }

    #[must_use]
    pub const fn top_bar_button_float() -> GlassTween {
        GlassTween::linear(350, 0)
    }

    #[must_use]
    pub fn popup_enter<T>() -> SpringSpec<T> {
        Self::spring_of(0.8, 0.28)
    }

    #[must_use]
    pub fn popup_exit<T>() -> SpringSpec<T> {
        Self::spring_of(0.95, 0.2)
    }

    #[must_use]
    pub fn dialog_enter<T>() -> SpringSpec<T> {
        Self::spring_of(0.95, 0.35)
    }

    #[must_use]
    pub fn dialog_exit<T>() -> SpringSpec<T> {
        Self::spring_of(0.95, 0.15)
    }

    #[must_use]
    pub fn press_down<T>() -> SpringSpec<T> {
        Self::from_pair(press_scale_spec(true))
    }

    #[must_use]
    pub fn press_up<T>() -> SpringSpec<T> {
        Self::from_pair(press_scale_spec(false))
    }

    #[must_use]
    pub fn scale_in<T>() -> SpringSpec<T> {
        Self::spring_of(0.6, 0.35)
    }

    #[must_use]
    pub fn scale_out<T>() -> SpringSpec<T> {
        Self::spring_of(0.75, 0.2)
    }

    /// Destination tint and navigation indicator color.
    #[must_use]
    pub const fn nav_content() -> GlassTween {
        GlassTween {
            duration_ms: 150,
            delay_ms: 0,
            easing: GlassEasing::NavContent,
        }
    }

    /// Numerical counterpart of the destination tint tween.
    #[must_use]
    pub const fn nav_content_float() -> GlassTween {
        Self::nav_content()
    }

    #[must_use]
    pub const fn fade_in() -> GlassTween {
        GlassTween::linear(80, 0)
    }

    #[must_use]
    pub const fn fade_out() -> GlassTween {
        GlassTween::linear(150, 0)
    }

    /// Width and aspect ratio of an anchored menu.
    #[must_use]
    pub fn popup_morph() -> SpringSpec {
        Self::spring_of(0.82, 0.33)
    }

    #[must_use]
    pub const fn popup_morph_fade(entering: bool) -> GlassTween {
        GlassTween::linear(if entering { 200 } else { 150 }, 0)
    }

    #[must_use]
    pub const fn popup_morph_blur() -> GlassTween {
        GlassTween::linear(200, 0)
    }

    #[must_use]
    pub fn transform_bounds(entering: bool) -> SpringSpec {
        Self::transform_spring(0.8, if entering { 0.4 } else { 0.28 })
    }

    #[must_use]
    pub fn transform_center(entering: bool) -> SpringSpec {
        Self::transform_spring(0.8, if entering { 0.25 } else { 0.4 })
    }

    #[must_use]
    pub const fn transform_icon_material(entering: bool) -> GlassTween {
        GlassTween::linear(
            Self::TRANSFORM_MATERIAL_MS,
            if entering {
                0
            } else {
                Self::TRANSFORM_MATERIAL_DELAY_MS
            },
        )
    }

    #[must_use]
    pub const fn transform_content_material(entering: bool) -> GlassTween {
        Self::transform_icon_material(!entering)
    }

    #[must_use]
    pub fn arc_bounds<T>(entering: bool) -> SpringSpec<T> {
        Self::spring_of(0.8, if entering { 0.35 } else { 0.22 })
    }

    #[must_use]
    pub fn arc_position<T>(entering: bool) -> SpringSpec<T> {
        Self::arc_bounds(!entering)
    }

    #[must_use]
    pub const fn arc_fade(entering: bool) -> GlassTween {
        GlassTween::linear(if entering { 50 } else { 200 }, 0)
    }

    /// Enter without blur. On exit, animate towards the exit blur radius.
    #[must_use]
    pub const fn arc_blur(entering: bool) -> GlassTween {
        GlassTween::linear(if entering { 0 } else { 200 }, 0)
    }
}

#[cfg(test)]
mod tests {
    use super::{GlassEasing, GlassMotion as M, GlassTween, SpringSpec};

    fn check_spring<T>(spec: SpringSpec<T>, damping: f32, response: f32) {
        assert_eq!(spec.damping_ratio, damping);
        let period = std::f32::consts::TAU / spec.stiffness.sqrt();
        assert!((period - response).abs() < 1e-6);
    }

    #[test]
    fn ordinary_springs_leave_settling_to_the_driver() {
        for (spec, damping, response) in [
            (M::spring_of::<f32>(0.42, 0.5), 0.42, 0.5),
            (M::nav_indicator(), 0.7, 0.4),
            (M::nav_indicator_trail(), 0.75, 0.5),
            (M::nav_drag_follow(), 1., 0.15),
            (M::edge_spring(true), 0.7, 0.4),
            (M::edge_spring(false), 0.75, 0.5),
            (M::nav_show_hide(), 1., 0.3),
            (M::default_spring(), 0.95, 0.35),
            (M::bar_expand(), 1., 0.3),
            (M::bar_collapse(), 1., 0.15),
            (M::bar_track(), 1., 0.6),
            (M::popup_enter(), 0.8, 0.28),
            (M::popup_exit(), 0.95, 0.2),
            (M::dialog_enter(), 0.95, 0.35),
            (M::dialog_exit(), 0.95, 0.15),
            (M::press_down(), 0.99, 0.15),
            (M::press_up(), 0.99, 0.3),
            (M::scale_in(), 0.6, 0.35),
            (M::scale_out(), 0.75, 0.2),
            (M::popup_morph(), 0.82, 0.33),
            (M::arc_bounds(true), 0.8, 0.35),
            (M::arc_bounds(false), 0.8, 0.22),
            (M::arc_position(true), 0.8, 0.22),
            (M::arc_position(false), 0.8, 0.35),
        ] {
            assert_eq!(spec.visibility_threshold, None);
            check_spring(spec, damping, response);
        }
        for (spec, damping, response) in [
            (M::nav_press_enter(), 1., 0.2),
            (M::nav_press_exit(), 0.95, 0.35),
            (M::popup_press_exit(), 1., 0.15),
        ] {
            assert_eq!(spec.visibility_threshold, None);
            check_spring(spec, damping, response);
        }
    }

    #[test]
    #[should_panic(expected = "spring response must be positive")]
    fn zero_response_is_invalid() {
        let _ = M::spring_of::<f32>(1., 0.);
    }

    #[test]
    fn transform_springs_use_a_finer_threshold_in_both_directions() {
        for (spec, damping, response) in [
            (M::secondary_popup(true), 0.95, 0.35),
            (M::secondary_popup(false), 0.95, 0.2),
            (M::transform_bounds(true), 0.8, 0.4),
            (M::transform_bounds(false), 0.8, 0.28),
            (M::transform_center(true), 0.8, 0.25),
            (M::transform_center(false), 0.8, 0.4),
        ] {
            assert_eq!(spec.visibility_threshold, Some(0.0015));
            check_spring(spec, damping, response);
        }
    }

    #[test]
    fn navigation_color_and_alpha_share_a_cubic_curve() {
        let tween = M::nav_content();
        assert_eq!(tween, M::nav_content_float());
        assert_eq!(tween.duration_ms, 150);
        assert_eq!(tween.delay_ms, 0);
        assert_eq!(tween.easing, GlassEasing::NavContent);
        assert!((tween.progress(0.0375) - 0.157_304_67).abs() < 1e-6);
        assert!((tween.progress(0.1125) - 0.842_695_36).abs() < 1e-6);
        assert_eq!(tween.progress(0.150), 1.);
    }

    #[test]
    fn linear_fades_include_the_material_handoff_and_arc_snap() {
        for (spec, duration_ms, delay_ms) in [
            (M::top_bar_button_float(), 350, 0),
            (M::fade_in(), 80, 0),
            (M::fade_out(), 150, 0),
            (M::popup_morph_fade(true), 200, 0),
            (M::popup_morph_fade(false), 150, 0),
            (M::popup_morph_blur(), 200, 0),
            (M::transform_icon_material(true), 80, 0),
            (M::transform_icon_material(false), 80, 50),
            (M::transform_content_material(true), 80, 50),
            (M::transform_content_material(false), 80, 0),
            (M::arc_fade(true), 50, 0),
            (M::arc_fade(false), 200, 0),
            (M::arc_blur(true), 0, 0),
            (M::arc_blur(false), 200, 0),
        ] {
            assert_eq!(
                spec,
                GlassTween {
                    duration_ms,
                    delay_ms,
                    easing: GlassEasing::Linear
                }
            );
        }
        let delayed = M::transform_content_material(true);
        assert_eq!(delayed.progress(0.049), 0.);
        assert_eq!(delayed.progress(0.050), 0.);
        assert_eq!(delayed.progress(0.090), 0.5);
        assert_eq!(delayed.progress(0.130), 1.);
        assert_eq!(M::arc_blur(true).progress(-0.001), 0.);
        assert_eq!(M::arc_blur(true).progress(0.), 1.);
    }

    #[test]
    fn glass_geometry_and_press_limits_match_their_native_units() {
        assert_eq!(M::TRANSFORM_BLUR_PX, 50.);
        assert_eq!(M::POPUP_START_WIDTH, 0.15);
        assert_eq!(M::POPUP_START_RATIO, 0.2);
        assert_eq!(M::POPUP_START_CORNER_DP, 4.);
        assert_eq!(M::POPUP_MORPH_BLUR_PX, 40.);
        assert_eq!(M::ARC_START_WIDTH, 0.69);
        assert_eq!(M::ARC_START_RATIO, 0.2);
        assert_eq!(M::ARC_EXIT_BLUR_DP, 30.);
        assert_eq!(M::ARC_VISIBLE_FRACTION, 0.1);
        assert_eq!(M::POPUP_ENTER_SCALE, 0.2);
        assert_eq!(M::POPUP_EXIT_SCALE, 0.5);
        assert_eq!(M::PRESS_SCALE_MIN, 0.9);
        assert_eq!(M::PRESS_INSET_DP, 10.);
        assert_eq!(M::NAV_HIDE_SCALE, 0.6);
        assert_eq!(M::NAV_HIDE_BLUR_DP, 18.);
        assert_eq!(M::NAV_SHOW_DELAY_MS, 100);
    }
}
