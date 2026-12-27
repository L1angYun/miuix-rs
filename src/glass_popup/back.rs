// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//! Predictive popup back gestures, adapted from GlassPopupBackProgress.kt
//! and GlassMotion.kt (Apache-2.0).

use super::spring;

/// Apply predictive back without clipping the popup's own spring overshoot.
#[inline]
pub fn popup_fraction_with_back(fraction: f32, back_progress: f32) -> f32 {
    fraction * (1.0 - back_progress.clamp(0.0, 1.0))
}

/// Scale the anchor's closing rebound by the square root of the visible fraction.
#[inline]
pub fn back_rebound_momentum(back_progress: f32) -> f32 {
    popup_fraction_with_back(1.0, back_progress).sqrt()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum BackPhase {
    #[default]
    Idle,
    Tracking,
    Recovering,
    Held,
}

/// Predictive back progress independent of the popup's entrance and exit springs.
///
/// Keep one tracker per popup. Call [`Self::sync`] with its lifecycle state,
/// advance recovery using elapsed seconds, and feed back gesture samples directly.
/// A successful [`Self::commit`] or [`Self::immediate`] requests dismissal.
///
/// Completed gestures retain their last sample throughout the exit animation.
/// Cancellation instead springs back to zero without dismissing the popup.
#[derive(Clone, Copy, Debug)]
pub struct GlassPopupBackProgress {
    value: f32,
    velocity: f32,
    phase: BackPhase,
    show: bool,
    active: bool,
    enabled: bool,
    retain_when_inactive: bool,
    damping: f32,
    response: f32,
}

impl Default for GlassPopupBackProgress {
    fn default() -> Self {
        Self {
            value: 0.0,
            velocity: 0.0,
            phase: BackPhase::Idle,
            show: true,
            active: true,
            enabled: true,
            retain_when_inactive: false,
            // GlassMotion.transformBounds(true)
            damping: 0.8,
            response: 0.4,
        }
    }
}

impl GlassPopupBackProgress {
    /// Create a tracker ready to receive gestures for an open popup.
    pub fn new() -> Self {
        Self::default()
    }

    /// Configure the cancellation spring's damping ratio and response in seconds.
    ///
    /// # Panics
    /// Panics if damping is outside (0, 1), response is nonpositive, or either is nonfinite.
    #[must_use]
    pub fn with_reset_spring(mut self, damping: f32, response: f32) -> Self {
        assert!(damping > 0. && damping < 1.);
        assert!(response.is_finite() && response > 0.0);
        self.damping = damping;
        self.response = response;
        self
    }

    /// Synchronize visibility, animation lifetime, and back handling.
    ///
    /// `active` stays true while an outgoing popup is still animating.
    /// With `retain_when_inactive`, the final fraction survives until reopening.
    /// Repeated calls with unchanged lifecycle keys preserve gesture progress.
    pub fn sync(&mut self, show: bool, active: bool, enabled: bool, retain_when_inactive: bool) {
        let changed = self.show != show
            || self.active != active
            || self.retain_when_inactive != retain_when_inactive;

        self.show = show;
        self.active = active;
        self.enabled = enabled;
        self.retain_when_inactive = retain_when_inactive;

        if changed && (show || (!active && !retain_when_inactive)) {
            self.reset();
        } else if self.is_tracking() {
            if !show {
                self.phase = BackPhase::Held;
            } else if !enabled {
                self.cancel();
            }
        }
    }

    /// Current back progress, including any cancellation spring overshoot.
    #[inline]
    pub fn progress(&self) -> f32 {
        self.value
    }

    /// Whether a predictive gesture currently owns the progress.
    #[inline]
    pub fn is_tracking(&self) -> bool {
        self.phase == BackPhase::Tracking
    }

    /// Whether cancellation recovery needs further animation frames.
    #[inline]
    pub fn is_recovering(&self) -> bool {
        self.phase == BackPhase::Recovering
    }

    /// Combine the current back progress with a popup animation fraction.
    #[inline]
    pub fn popup_fraction(&self, fraction: f32) -> f32 {
        popup_fraction_with_back(fraction, self.value)
    }

    /// Momentum multiplier for the anchor's closing rebound.
    #[inline]
    pub fn rebound_momentum(&self) -> f32 {
        back_rebound_momentum(self.value)
    }

    /// Begin a gesture at its first sample, interrupting cancellation recovery.
    pub fn start(&mut self, progress: f32) {
        if !self.show || !self.enabled || self.phase == BackPhase::Held || progress.is_nan() {
            return;
        }
        self.phase = BackPhase::Tracking;
        self.velocity = 0.0;
        self.update(progress);
    }

    /// Snap to the latest gesture sample, including movement back toward zero.
    pub fn update(&mut self, progress: f32) {
        if self.is_tracking() && !progress.is_nan() {
            self.value = progress.clamp(0.0, 1.0);
        }
    }

    /// Cancel the current gesture and independently animate back to zero.
    pub fn cancel(&mut self) {
        if !self.is_tracking() {
            return;
        }
        self.velocity = 0.0;
        self.phase = if self.value == 0.0 {
            BackPhase::Idle
        } else {
            BackPhase::Recovering
        };
    }

    /// Complete a gesture without forcing its final sample to one.
    ///
    /// Returns true exactly once when the host should request dismissal.
    #[must_use]
    pub fn commit(&mut self) -> bool {
        if !self.is_tracking() {
            return false;
        }
        self.phase = BackPhase::Held;
        self.velocity = 0.0;
        true
    }

    /// Request a regular back dismissal without predictive gesture progress.
    ///
    /// Suitable for an Escape key or a platform back event without samples.
    #[must_use]
    pub fn immediate(&mut self) -> bool {
        self.start(0.0);
        self.commit()
    }

    /// Advance cancellation recovery by `dt` seconds.
    ///
    /// Returns true while another recovery frame is needed. Tracking and
    /// completed gestures remain stationary regardless of elapsed time.
    pub fn advance(&mut self, dt: f32) -> bool {
        if !self.is_recovering() || !dt.is_finite() || dt <= 0.0 {
            return self.is_recovering();
        }

        // GlassMotion's normalized transform visibility threshold.
        const POSITION_THRESHOLD: f32 = 0.0015;
        const VELOCITY_THRESHOLD: f32 = POSITION_THRESHOLD * (1000.0 / 16.0);

        // Keep ordinary dropped frames in small integration steps.
        let steps = (dt * 120.0).ceil().clamp(1.0, 240.0) as u32;
        let step = dt / steps as f32;
        for _ in 0..steps {
            spring(
                &mut self.value,
                &mut self.velocity,
                step,
                0.0,
                self.damping,
                self.response,
            );

            if !self.value.is_finite()
                || !self.velocity.is_finite()
                || (self.value.abs() <= POSITION_THRESHOLD
                    && self.velocity.abs() <= VELOCITY_THRESHOLD)
            {
                self.reset();
                break;
            }
        }
        self.is_recovering()
    }

    /// Clear gesture progress and recovery velocity immediately.
    pub fn reset(&mut self) {
        self.value = 0.0;
        self.velocity = 0.0;
        self.phase = BackPhase::Idle;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancellation_recovers_without_dismissal() {
        let mut back = GlassPopupBackProgress::new();
        back.start(0.0);
        back.update(0.75);
        back.cancel();

        assert!(back.is_recovering());
        assert!(!back.commit());
        assert_eq!(back.progress(), 0.75);
        assert!(back.advance(0.0));
        assert_eq!(back.progress(), 0.75);

        assert!(back.advance(1.0 / 60.0));
        assert!(back.progress() > 0.0 && back.progress() < 0.75);

        for _ in 0..180 {
            if !back.advance(1.0 / 60.0) {
                break;
            }
        }
        assert!(!back.is_recovering());
        assert_eq!(back.progress(), 0.0);
        assert_eq!(back.rebound_momentum(), 1.0);
    }

    #[test]
    fn partial_completion_survives_exit() {
        let mut back = GlassPopupBackProgress::new();
        back.start(0.25);
        back.update(0.75);
        assert!(back.commit());
        assert!(!back.commit());

        back.sync(false, true, false, false);
        back.cancel();
        back.update(1.0);
        assert!(!back.advance(0.5));
        assert_eq!(back.progress(), 0.75);
        assert_eq!(back.popup_fraction(0.8), 0.2);
        assert_eq!(back.rebound_momentum(), 0.5);

        back.sync(false, false, false, false);
        assert_eq!(back.progress(), 0.0);
    }

    #[test]
    fn retained_completion_resets_on_reopening() {
        let mut back = GlassPopupBackProgress::new();
        back.sync(true, true, true, true);
        back.start(0.625);
        back.sync(true, true, true, true);
        assert!(back.commit());

        back.sync(false, true, false, true);
        back.sync(false, false, false, true);
        assert_eq!(back.progress(), 0.625);
        assert!(!back.immediate());

        back.sync(true, true, true, true);
        assert_eq!(back.progress(), 0.0);
        assert!(back.immediate());
        assert!(!back.immediate());
        assert_eq!(back.rebound_momentum(), 1.0);
    }

    #[test]
    fn new_gesture_interrupts_recovery() {
        let mut back = GlassPopupBackProgress::new();
        back.start(0.8);
        back.cancel();
        back.advance(1.0 / 60.0);

        back.start(0.4);
        assert!(back.is_tracking());
        assert!(!back.advance(0.2));
        assert_eq!(back.progress(), 0.4);

        back.update(-0.2);
        assert_eq!(back.progress(), 0.0);
        back.update(1.2);
        assert_eq!(back.progress(), 1.0);
        assert!(back.commit());
        assert_eq!(back.rebound_momentum(), 0.0);
    }

    #[test]
    fn disabled_back_ignores_input() {
        let mut back = GlassPopupBackProgress::new();
        back.sync(true, true, false, false);
        back.start(0.5);
        back.update(0.8);
        assert!(!back.is_tracking());
        assert!(!back.commit());
        assert!(!back.immediate());
        assert_eq!(back.progress(), 0.0);
    }

    #[test]
    fn only_back_progress_is_clamped() {
        assert_eq!(popup_fraction_with_back(1.25, -0.5), 1.25);
        assert_eq!(popup_fraction_with_back(1.25, 0.5), 0.625);
        assert_eq!(popup_fraction_with_back(-0.25, 0.5), -0.125);
        assert_eq!(popup_fraction_with_back(1.25, 1.5), 0.0);
        assert_eq!(back_rebound_momentum(-0.5), 1.0);
        assert_eq!(back_rebound_momentum(0.75), 0.5);
        assert_eq!(back_rebound_momentum(1.5), 0.0);
    }
}
