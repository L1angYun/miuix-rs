// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from CascadingListPopupLayout.kt (Apache-2.0).

//! Physical springs for the cascading menu and its trigger chevron.

use crate::{SpringSpec, folme_spring};

/// Motion shared by cascading menus and custom submenu surfaces.
///
/// The panel and its chevron have separate springs. Use the opening or
/// closing specification each time the submenu changes direction.
pub struct CascadingPopupDefaults;

impl CascadingPopupDefaults {
    /// The scale of the primary panel behind a fully expanded submenu.
    pub const PRIMARY_SHRUNK_SCALE: f32 = 0.95;

    /// Rotation relative to the trigger's forward direction.
    #[must_use]
    pub const fn arrow_rotation_degrees(rtl: bool) -> f32 {
        if rtl { 90. } else { -90. }
    }

    /// The submenu opens on a longer spring than the one that closes it.
    #[must_use]
    pub fn expand_spring<T>(expanding: bool) -> SpringSpec<T> {
        if expanding {
            folme_spring(0.99, 0.45, None)
        } else {
            folme_spring(0.95, 0.2, None)
        }
    }

    /// The chevron turns back more slowly than the submenu collapses.
    #[must_use]
    pub fn arrow_spring<T>(expanding: bool) -> SpringSpec<T> {
        folme_spring(0.95, if expanding { 0.2 } else { 0.3 }, None)
    }

    pub(super) fn primary_scale(fraction: f32) -> f32 {
        egui::lerp(1.0..=Self::PRIMARY_SHRUNK_SCALE, fraction)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Spring {
    x: f64,
    v: f64,
}

impl Spring {
    fn rest(x: f64) -> Self {
        Self { x, v: 0.0 }
    }

    fn settled(self, target: f64) -> bool {
        self.x == target && self.v == 0.0
    }

    fn advance(&mut self, dt: f64, target: f64, spec: SpringSpec) {
        if dt <= 0.0 || self.settled(target) {
            return;
        }

        let k = f64::from(spec.stiffness);
        let decay = f64::from(spec.damping_ratio) * k.sqrt();
        let frequency = (k - decay * decay).sqrt();

        // Exact underdamped solution of y'' + 2ζω y' + ω²y = 0,
        // where y = x - target and ω² = k for unit mass.
        let y = self.x - target;
        let envelope = (-decay * dt).exp();
        let (sin, cos) = (frequency * dt).sin_cos();
        let s = sin / frequency;

        self.x = target + envelope * (y * cos + (self.v + decay * y) * s);
        self.v = envelope * (self.v * cos - (k * y + decay * self.v) * s);

        // Match the list popup's displacement and velocity tolerances.
        if (self.x - target).abs() < 0.001 && self.v.abs() < 0.01 {
            *self = Self::rest(target);
        }
    }
}

/// Submenu expansion, chevron rotation and predictive-back preview.
///
/// The panel and arrow retain independent velocities across reversals.
#[derive(Clone, Default)]
pub(super) struct Morph {
    expanded: bool,
    last: f64,
    panel: Spring,
    arrow: Spring,
    back: Spring,
    back_held: bool,
}

impl Morph {
    /// Updates the springs using egui time in seconds.
    ///
    /// Positive back progress directly controls the preview. Releasing it
    /// while expanded springs back, while committing preserves the preview
    /// until the panel finishes collapsing.
    pub(super) fn update(&mut self, now: f64, expanded: bool, back: f32, animate: bool) {
        let now = if now.is_finite() { now } else { self.last };
        let changed = expanded != self.expanded;
        let goal = f64::from(expanded);
        let back = if expanded && back.is_finite() {
            f64::from(back.clamp(0.0, 1.0))
        } else {
            0.0
        };

        // Retarget from the exact displayed position and velocity. Time
        // preceding the change must not advance the new spring.
        let dt = if changed {
            0.0
        } else {
            (now - self.last).clamp(0.0, 1.0)
        };
        self.last = now;
        self.expanded = expanded;

        if !animate {
            self.panel = Spring::rest(goal);
            self.arrow = self.panel;
            self.back = Spring::rest(back);
            self.back_held = back > 0.0;
            return;
        }

        let panel_spec = CascadingPopupDefaults::expand_spring(expanded);
        let arrow_spec = CascadingPopupDefaults::arrow_spring(expanded);
        self.panel.advance(dt, goal, panel_spec);
        self.arrow.advance(dt, goal, arrow_spec);

        if !expanded && self.panel.settled(0.0) {
            // The slower arrow must not prolong the secondary's lifetime.
            self.back = Spring::default();
            self.back_held = false;
        } else if expanded && (changed || back > 0.0) {
            // A fresh expansion discards any previous collapse preview.
            self.back = Spring::rest(back);
            self.back_held = back > 0.0;
        } else if !self.back_held {
            self.back
                .advance(dt, 0.0, CascadingPopupDefaults::expand_spring(true));
        } else if expanded {
            // Cancellation starts at the last gesture sample. A committed
            // gesture instead stays frozen throughout the collapse.
            self.back_held = false;
        }
    }

    /// Returns expansion and unsigned chevron progress, both in `0..=1`.
    ///
    /// The caller applies the layout direction and quarter-turn angle.
    pub(super) fn values(&self) -> (f32, f32) {
        let remaining = 1.0 - self.back.x.clamp(0.0, 1.0);
        (
            (self.panel.x.clamp(0.0, 1.0) * remaining) as f32,
            (self.arrow.x.clamp(0.0, 1.0) * remaining) as f32,
        )
    }

    pub(super) fn collapsed(&self) -> bool {
        !self.expanded && self.panel.settled(0.0)
    }

    /// Whether another animation frame is needed.
    pub(super) fn moving(&self) -> bool {
        let goal = f64::from(self.expanded);
        !self.panel.settled(goal)
            || !self.arrow.settled(goal)
            || (!self.back_held && !self.back.settled(0.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    fn near(actual: f32, expected: f64) {
        assert!(
            (f64::from(actual) - expected).abs() < 1e-6,
            "expected {expected}, got {actual}"
        );
    }

    // Normalized displacement for a unit step starting at rest.
    fn remaining(damping: f64, response: f64, elapsed: f64) -> f64 {
        let phase = TAU * elapsed / response;
        let q = (1.0 - damping * damping).sqrt();
        (-damping * phase).exp() * ((q * phase).cos() + damping / q * (q * phase).sin())
    }

    #[test]
    fn custom_panels_can_share_the_cascading_defaults() {
        use crate::CascadingPopupDefaults as Defaults;

        assert_eq!(Defaults::PRIMARY_SHRUNK_SCALE, 0.95);
        assert_eq!(Defaults::arrow_rotation_degrees(false), -90.);
        assert_eq!(Defaults::arrow_rotation_degrees(true), 90.);
        for (opening, damping, panel, arrow) in [(true, 0.99, 0.45, 0.2), (false, 0.95, 0.2, 0.3)] {
            assert_eq!(
                Defaults::expand_spring::<egui::Vec2>(opening),
                folme_spring(damping, panel, None)
            );
            assert_eq!(
                Defaults::arrow_spring::<f32>(opening),
                folme_spring(0.95, arrow, None)
            );
        }
    }

    #[test]
    fn opening_uses_independent_folme_springs() {
        let mut morph = Morph::default();
        assert_eq!(morph.values(), (0.0, 0.0));
        assert!(!morph.moving());

        morph.update(10.0, true, 0.0, true);
        assert_eq!(morph.values(), (0.0, 0.0));
        assert!(morph.moving());

        morph.update(10.1, true, 0.0, true);
        let (panel, arrow) = morph.values();
        near(panel, 1.0 - remaining(0.99, 0.45, 0.1));
        near(arrow, 1.0 - remaining(0.95, 0.2, 0.1));
        assert!(arrow > panel);

        morph.update(11.1, true, 0.0, true);
        assert_eq!(morph.values(), (1.0, 1.0));
        assert!(!morph.moving());
    }

    #[test]
    fn collapse_finishes_before_arrow() {
        let mut morph = Morph::default();
        morph.update(0.0, true, 0.0, false);
        morph.update(1.0, false, 0.0, true);
        assert_eq!(morph.values(), (1.0, 1.0));

        morph.update(1.1, false, 0.0, true);
        let (panel, arrow) = morph.values();
        near(panel, remaining(0.95, 0.2, 0.1));
        near(arrow, remaining(0.95, 0.3, 0.1));
        assert!(panel < arrow);

        morph.update(1.3, false, 0.0, true);
        assert_eq!(morph.values().0, 0.0);
        assert!(morph.values().1 > 0.0);
        assert!(morph.moving());

        morph.update(2.0, false, 0.0, true);
        assert_eq!(morph.values(), (0.0, 0.0));
        assert!(!morph.moving());
    }

    #[test]
    fn retarget_preserves_exact_position_and_velocity() {
        let mut morph = Morph::default();
        morph.update(0.0, true, 0.0, true);
        morph.update(0.05, true, 0.0, true);

        let opening = (morph.panel, morph.arrow);
        assert!(opening.0.v > 0.0 && opening.1.v > 0.0);

        morph.update(0.07, false, 0.0, true);
        assert_eq!((morph.panel, morph.arrow), opening);

        // Both tracks initially continue forward under their own momentum.
        morph.update(0.0701, false, 0.0, true);
        assert!(morph.panel.x > opening.0.x);
        assert!(morph.arrow.x > opening.1.x);

        morph.update(0.17, false, 0.0, true);
        let closing = (morph.panel, morph.arrow);
        assert!(closing.0.v < 0.0 && closing.1.v < 0.0);

        morph.update(0.19, true, 0.0, true);
        assert_eq!((morph.panel, morph.arrow), closing);
        morph.update(0.19, true, 0.0, true);
        assert_eq!((morph.panel, morph.arrow), closing);
    }

    #[test]
    fn closed_form_is_frame_rate_independent() {
        let mut single = Morph::default();
        single.update(0.0, true, 0.0, true);
        let mut stepped = single.clone();

        single.update(0.15, true, 0.0, true);
        for frame in 1..=15 {
            stepped.update(f64::from(frame) * 0.01, true, 0.0, true);
        }

        assert_eq!(single.values(), stepped.values());
        assert!((single.panel.v - stepped.panel.v).abs() < 1e-10);
        assert!((single.arrow.v - stepped.arrow.v).abs() < 1e-10);
    }

    #[test]
    fn back_preview_snaps_and_cancellation_uses_expansion_spring() {
        let mut morph = Morph::default();
        morph.update(0.0, true, 0.0, false);
        morph.update(0.1, true, 0.5, true);
        assert_eq!(morph.values(), (0.5, 0.5));
        assert!(!morph.moving());

        morph.update(0.2, true, 0.0, true);
        assert_eq!(morph.values(), (0.5, 0.5));
        assert!(morph.moving());

        morph.update(0.3, true, 0.0, true);
        let expected = 1.0 - 0.5 * remaining(0.99, 0.45, 0.1);
        near(morph.values().0, expected);
        near(morph.values().1, expected);

        morph.update(1.3, true, 0.0, true);
        assert_eq!(morph.values(), (1.0, 1.0));
        assert!(!morph.moving());
    }

    #[test]
    fn committed_back_holds_until_panel_settles() {
        let mut morph = Morph::default();
        morph.update(0.0, true, 0.0, false);
        morph.update(0.1, true, 0.5, true);
        morph.update(0.2, false, 0.0, true);
        assert_eq!(morph.values(), (0.5, 0.5));

        // A subsequent depth-zero gesture belongs to the popup entry track.
        morph.update(0.3, false, 0.8, true);
        near(morph.values().0, 0.5 * remaining(0.95, 0.2, 0.1));
        near(morph.values().1, 0.5 * remaining(0.95, 0.3, 0.1));

        morph.update(0.5, false, 0.0, true);
        assert!(morph.panel.settled(0.0));
        assert!(morph.back.settled(0.0));
        assert!(!morph.arrow.settled(0.0));
        near(morph.values().1, remaining(0.95, 0.3, 0.3));
    }

    #[test]
    fn reopening_clears_committed_back_preview() {
        let mut morph = Morph::default();
        morph.update(0.0, true, 0.5, false);
        morph.update(0.1, false, 0.0, true);
        morph.update(0.15, false, 0.0, true);
        let before = (morph.panel, morph.arrow);

        morph.update(0.16, true, 0.0, true);
        assert_eq!((morph.panel, morph.arrow), before);
        assert!(morph.back.settled(0.0));
        assert_eq!(morph.values(), (before.0.x as f32, before.1.x as f32));
    }

    #[test]
    fn reduced_motion_snaps_and_discards_all_velocity() {
        let mut morph = Morph::default();
        morph.update(0.0, true, 0.0, true);
        morph.update(0.1, true, 0.0, true);
        assert!(morph.moving());

        morph.update(0.11, true, 0.25, false);
        assert_eq!(morph.values(), (0.75, 0.75));
        assert!(morph.panel.settled(1.0));
        assert!(morph.arrow.settled(1.0));
        assert!(morph.back.settled(0.25));
        assert!(!morph.moving());

        morph.update(0.12, true, 0.0, false);
        assert_eq!(morph.values(), (1.0, 1.0));
        assert!(!morph.moving());

        morph.update(0.13, false, 0.0, true);
        morph.update(0.17, false, 0.0, true);
        assert!(morph.moving());

        morph.update(0.18, false, 0.0, false);
        assert_eq!(morph.values(), (0.0, 0.0));
        assert!(!morph.moving());

        morph.update(1.0, false, 0.0, true);
        assert_eq!(morph.values(), (0.0, 0.0));
        assert!(!morph.moving());
    }
}
