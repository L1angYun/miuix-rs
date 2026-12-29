// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of NavController.kt, NavBackStack.kt and NavSettleEasing.kt.

//! Typed destinations with interruptible forward and predictive back transitions.
//! The controller owns the logical stack. The display keeps outgoing entries
//! alive until their visible part has left the viewport.

mod cross_activity;
mod display;
mod expand;
mod lifecycle;
mod outline;
mod renderer;
mod source;
mod transition;
mod velocity;
pub use cross_activity::*;
pub(crate) use display::{pending_discrete_back, take_discrete_back};
pub use expand::*;
pub use lifecycle::*;
pub use outline::NavSourceShape;
pub(crate) use renderer::mix as mix_oklab;
pub use renderer::{NavExpansion, NavFilter, nav_transform_group};
pub use source::NavTransitionSource;
pub use transition::{
    NavGraphicsTransition, NavTransform, NavTransition, NavTransitionScope, NavTransitionSpec,
};
pub(crate) use velocity::GestureVelocity;
mod driver;
mod motion;
pub use motion::{NavMotion, NavSettleSpec};
#[cfg(test)]
mod gesture_tests;
mod snapshot;
pub use display::{
    NavCornerClipMode, NavDisplay, NavDisplayEffects, NavExpansionHost, NavLayer,
    NavPredictiveBackSession, NavSwipeDirection, WindowNavigationEventBridge,
    WindowNavigationEventScope,
};
pub use driver::{
    NavBackEvent, NavDriver, NavPhase, NavPredictiveBackStream, nav_back_commit_decision,
};

/// Destinations in root-to-current order. See [`NavController::try_save_state_with`]
/// and [`NavController::try_restore_state_with`] for persistence.
pub type NavBackStack<K> = Vec<K>;

#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct NavController<K> {
    pub back_stack: NavBackStack<K>,
}
impl<K> NavController<K> {
    pub fn new(root: K) -> Self {
        Self {
            back_stack: vec![root],
        }
    }
    pub fn current(&self) -> Option<&K> {
        self.back_stack.last()
    }
    pub fn push(&mut self, key: K) {
        self.back_stack.push(key);
    }
    /// Retains the root even when the predicate never matches.
    pub fn pop_until(&mut self, mut predicate: impl FnMut(&K) -> bool) {
        while self.back_stack.len() > 1 && !predicate(self.back_stack.last().unwrap()) {
            self.back_stack.pop();
        }
    }
    pub fn pop(&mut self) -> bool {
        self.back_stack.len() > 1 && self.back_stack.pop().is_some()
    }
    pub fn replace(&mut self, key: K) {
        if let Some(current) = self.back_stack.last_mut() {
            *current = key;
        } else {
            self.push(key);
        }
    }
}

const PAINT_ENABLED: &str = "miuix-nav-paint-enabled";

/// Stack information for a page underneath a modal or navigation layer.
/// When blocking input, call `disable` on the child and restore the parent
/// opacity. This tag keeps Miuix labels in their normal palette without
/// re-enabling interactions or overriding a disabled parent.
pub fn page_stack_info(ui: &egui::Ui, interactive: bool) -> egui::UiStackInfo {
    let info = egui::UiStackInfo::default();
    if !interactive && paint_enabled(ui) {
        info.with_tag(PAINT_ENABLED)
    } else {
        info
    }
}

/// Input suppression by the navigator must not recolor a covered page.
/// Used only by color selection, never to opt a control back into input.
pub(crate) fn paint_enabled(ui: &egui::Ui) -> bool {
    ui.is_enabled() || ui.stack().iter().any(|n| n.tags().contains(PAINT_ENABLED))
}

pub const NAV_DURATION: std::time::Duration = std::time::Duration::from_millis(500);

/// Programmatic 500 ms navigation uses the fixed response 0.8, damping 0.95
/// underdamped step. The driver snaps to its final target at the deadline.
pub fn nav_settle(fraction: f32) -> f32 {
    settle_sample(fraction).0
}

// The second component is the analytic derivative per unit of tween time.
fn settle_sample(fraction: f32) -> (f32, f32) {
    let t = fraction.clamp(0., 1.) as f64;
    let omega = std::f64::consts::TAU / 0.8;
    let rate = -0.95 * omega;
    let freq = (omega * omega - rate * rate).sqrt();
    let (sin, cos) = (freq * t).sin_cos();
    let decay = (rate * t).exp();
    (
        (1. + decay * (rate / freq * sin - cos)) as f32,
        (decay * omega * omega / freq * sin) as f32,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pop_retains_root_replace_can_seed_empty_stack() {
        let mut nav = NavController::default();
        nav.replace("Home");
        assert!(!nav.pop());
        nav.push("Settings");
        nav.push("Theme");
        nav.replace("About");
        nav.pop_until(|k| *k == "Settings");
        assert_eq!(nav.current(), Some(&"Settings"));
        nav.pop_until(|_| false);
        assert_eq!(nav.back_stack, ["Home"]);
    }
    #[test]
    fn upstream_settle_is_monotone_before_snap() {
        assert_eq!(nav_settle(0.), 0.);
        assert!((nav_settle(0.2) - 0.48).abs() < 0.01);
        assert!((nav_settle(1.) - 0.99933).abs() < 0.00001);
        for i in 1..=100 {
            assert!(nav_settle(i as f32 / 100.) >= nav_settle((i - 1) as f32 / 100.));
        }
    }
}
