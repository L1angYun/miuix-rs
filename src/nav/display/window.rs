// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from WindowNavigationEventScope.kt, WindowNavigationEventBridge.kt
// and PredictiveBackHandler.kt (Apache-2.0).

use super::{NavController, NavDisplay, take_discrete_back};
use crate::nav::{
    NavBackEvent, NavBackSample, NavEntryLifecycle, NavPredictiveBackSession,
    NavPredictiveBackStream,
};
use egui::{Context, Id, InputState, ViewportId};
use std::sync::Arc;

mod handler;
pub use handler::{NavBackAction, NavBackUpdate, PredictiveBackHandler};

#[cfg(test)]
mod tests;

fn minimized(input: &InputState) -> bool {
    input
        .raw
        .viewports
        .get(&input.raw.viewport_id)
        .is_some_and(|v| v.minimized == Some(true))
}

// RawInput defaults to focused so native callbacks can arrive before the first
// egui pass. InputState::focused is only initialized during that pass.
pub(super) fn accepts_back(input: &InputState) -> bool {
    input.raw.focused && !minimized(input)
}

// A predictive stream cannot span a focus loss, even if the source
// regained focus before its next frame or terminal callback.
pub(super) fn accepts_prediction(input: &InputState) -> bool {
    accepts_back(input)
        && !input
            .raw
            .events
            .iter()
            .any(|e| matches!(e, egui::Event::WindowFocused(false)))
}

pub(super) fn unobstructed(ctx: &Context) -> bool {
    ctx.memory(|m| m.top_modal_layer().is_none())
        && !egui::Popup::is_any_open(ctx)
        && !crate::dialog::has_local_dialog(ctx)
}

/// The egui context and viewport that own a navigation stack. Capture this
/// inside the owning window. Different contexts can both have a ROOT viewport.
#[derive(Clone, Debug, PartialEq)]
pub struct WindowNavigationEventScope {
    ctx: Context,
    viewport: ViewportId,
}

impl WindowNavigationEventScope {
    pub fn new(ctx: &Context) -> Self {
        Self {
            ctx: ctx.clone(),
            viewport: ctx.viewport_id(),
        }
    }

    /// Cap the instance's presentation lifecycle by window visibility and
    /// focus. Unloaded entries are absent, even if the window is still live.
    pub fn lifecycle<K: Clone + PartialEq>(
        &self,
        display: &NavDisplay<K>,
        id: Id,
    ) -> Option<NavEntryLifecycle> {
        let state = display.lifecycle(id)?;
        let host = self.ctx.input_for(self.viewport, |i| {
            if minimized(i) {
                NavEntryLifecycle::Created
            } else if i.focused {
                NavEntryLifecycle::Resumed
            } else {
                NavEntryLifecycle::Started
            }
        });
        Some(state.min(host))
    }

    /// Give an inner stack first refusal before drawing an enclosing display.
    /// A disabled stack or a stack at its root leaves Back for its parent.
    /// Returns true when consumed, even if a custom handler kept the page.
    pub fn handle_input<K: Clone + PartialEq>(
        &self,
        display: &mut NavDisplay<K>,
        nav: &mut NavController<K>,
    ) -> bool {
        self.take_input(display, nav) && self.back(display, nav)
    }

    /// Bind a separate native window to this inherited stack. Keep the
    /// bridge for the window's lifetime. A same-window dialog needs no bridge.
    ///
    /// ```
    /// use miuix::nav::{NavController, NavDisplay, WindowNavigationEventScope};
    /// let owner = egui::Context::default();
    /// let dialog = egui::Context::default();
    /// let scope = WindowNavigationEventScope::new(&owner);
    /// let mut bridge = scope.bridge_from(&dialog).unwrap();
    /// let mut stack = NavController::new("home");
    /// let mut display = NavDisplay::new("application");
    /// stack.push("settings");
    /// let _ = dialog.run(Default::default(), |_| {
    ///     bridge.forward_input(&mut display, &mut stack);
    /// });
    /// ```
    pub fn bridge_from(&self, ctx: &Context) -> Option<WindowNavigationEventBridge> {
        let source = Self::new(ctx);
        (source != *self).then(|| WindowNavigationEventBridge {
            source,
            target: self.clone(),
            active: None,
        })
    }

    // Native callbacks can arrive between passes, when viewport_id() has
    // already reverted to the parent. Only consult the popup state of the
    // source viewport. Focus and density always come from its own input.
    fn native_density(&self) -> Option<f32> {
        let density = self.ctx.input_for(self.viewport, |i| {
            (i.focused && accepts_prediction(i)).then_some(i.pixels_per_point)
        })?;
        (self.ctx.viewport_id() != self.viewport || unobstructed(&self.ctx)).then_some(density)
    }

    pub(super) fn accepts_native_back(&self) -> bool {
        self.native_density().is_some()
    }

    fn take_input<K: Clone + PartialEq>(
        &self,
        display: &NavDisplay<K>,
        nav: &NavController<K>,
    ) -> bool {
        display.accepts_system_back() && nav.back_stack.len() > 1 && self.take_back_input()
    }

    fn take_back_input(&self) -> bool {
        self.ctx.current_pass_index() == 0
            && self.ctx.viewport_id() == self.viewport
            && unobstructed(&self.ctx)
            && self.ctx.input_mut(take_discrete_back)
    }

    fn time(&self) -> f64 {
        self.ctx.input_for(self.viewport, |i| i.time)
    }

    fn repaint(&self) {
        self.ctx.request_repaint_of(self.viewport);
    }

    fn back<K: Clone + PartialEq>(
        &self,
        display: &mut NavDisplay<K>,
        nav: &mut NavController<K>,
    ) -> bool {
        let now = self.time();
        display.driver.set_cross_activity(display.cross_activity);
        display.reconcile(&nav.back_stack, now);
        let handled = display.discrete_back(nav, now);
        if handled {
            self.repaint();
        }
        handled
    }
}

/// Forwards Back from a separate window to the inherited navigation stack.
/// Call [Self::forward_input] in the source window for keyboard and mouse
/// events. Native callbacks can use [Self::begin], [Self::progress] and
/// [Self::finish]. No registration or event queue outlives the window.
pub struct WindowNavigationEventBridge {
    source: WindowNavigationEventScope,
    target: WindowNavigationEventScope,
    active: Option<(NavPredictiveBackStream, Arc<WindowNavigationEventScope>)>,
}

impl WindowNavigationEventBridge {
    // The owner can skip a frame while a separate window has focus. Once
    // that window observes a disabled stack, a late completion must not pop
    // a subsequently restored route, even if all the keys match again.
    fn check_source<K: Clone + PartialEq>(
        &mut self,
        display: &mut NavDisplay<K>,
        nav: &NavController<K>,
    ) -> Option<f32> {
        if display.accepts_system_back()
            && nav.back_stack.len() > 1
            && let Some(density) = self.source.native_density()
        {
            return Some(density);
        }
        if let Some((stream, _)) = &self.active
            && stream.session.is_active(display)
        {
            self.active = None;
            let now = self.target.time();
            display.reconcile(&nav.back_stack, now);
            display.cancel_prediction(now);
            self.target.repaint();
        }
        None
    }

    /// Forward only an unconsumed physical Back action in the source window.
    pub fn forward_input<K: Clone + PartialEq>(
        &mut self,
        display: &mut NavDisplay<K>,
        nav: &mut NavController<K>,
    ) -> bool {
        if self.active.is_some() {
            // A fresh press after refocus in the same batch is still valid.
            let _ = self.check_source(display, nav);
        }
        if !self.source.take_input(display, nav) {
            return false;
        }
        self.active = None;
        self.target.back(display, nav)
    }

    /// A discrete completion from the platform, without a predictive stream.
    /// Returns true when consumed, even if a custom handler kept the page.
    pub fn back<K: Clone + PartialEq>(
        &mut self,
        display: &mut NavDisplay<K>,
        nav: &mut NavController<K>,
    ) -> bool {
        if self.check_source(display, nav).is_none() {
            return false;
        }
        self.active = None;
        self.target.back(display, nav)
    }

    /// Deliver the start event immediately. Keep the returned token with the
    /// platform callbacks so a late terminal event cannot pop the next page.
    pub fn begin<K: Clone + PartialEq>(
        &mut self,
        display: &mut NavDisplay<K>,
        nav: &NavController<K>,
        event: NavBackEvent,
    ) -> Option<NavPredictiveBackSession> {
        self.begin_sample(display, nav, event.into())
    }

    /// Begin with a source-window sample, optionally including X. Validate
    /// before claiming the target driver so a malformed start cannot own it.
    pub fn begin_sample<K: Clone + PartialEq>(
        &mut self,
        display: &mut NavDisplay<K>,
        nav: &NavController<K>,
        sample: NavBackSample,
    ) -> Option<NavPredictiveBackSession> {
        let sample = sample.normalized()?;
        let density = self.check_source(display, nav)?;
        if !display.begin_back_at(nav, self.target.time()) {
            return None;
        }
        let session = display.predictive_session()?;
        let mut stream = NavPredictiveBackStream::new(session);
        let gesture = stream.sample(sample, density);
        display.set_prediction(gesture, stream.gesture);
        let lease = Arc::new(self.source.clone());
        display.window_gesture = Some(Arc::downgrade(&lease));
        self.active = Some((stream, lease));
        self.target.repaint();
        Some(session)
    }

    /// Sample at the source window's DPI. A duplicate sample can still
    /// change the velocity estimate without requesting another frame.
    pub fn progress<K: Clone + PartialEq>(
        &mut self,
        session: NavPredictiveBackSession,
        display: &mut NavDisplay<K>,
        event: NavBackEvent,
    ) -> bool {
        self.progress_sample(session, display, event.into())
    }

    /// Forward absolute source positions, using the source DPI for motion.
    pub fn progress_sample<K: Clone + PartialEq>(
        &mut self,
        session: NavPredictiveBackSession,
        display: &mut NavDisplay<K>,
        sample: NavBackSample,
    ) -> bool {
        let Some((stream, _)) = &mut self.active else {
            return false;
        };
        if stream.session != session || !session.is_active(display) {
            return false;
        }
        let Some(density) = self
            .source
            .native_density()
            .filter(|_| display.accepts_system_back())
        else {
            // Focus can return before the target's next pass. Invalidate
            // this lease now so a delayed completion cannot pop the route.
            self.active = None;
            display.cancel_prediction(self.target.time());
            self.target.repaint();
            return false;
        };
        let Some(sample) = sample.normalized() else {
            return false;
        };
        let gesture = stream.sample(sample, density);
        if display.set_prediction(gesture, stream.gesture) {
            self.target.repaint();
        }
        true
    }

    /// Resolve one stream in callback order, returning whether it popped.
    /// Cancellation, loss of focus and a strong reverse fling retain the page.
    pub fn finish<K: Clone + PartialEq>(
        &mut self,
        session: NavPredictiveBackSession,
        display: &mut NavDisplay<K>,
        nav: &mut NavController<K>,
        completed: bool,
    ) -> bool {
        let Some((stream, _)) = &self.active else {
            return false;
        };
        if session != stream.session || !session.is_active(display) {
            return false;
        }
        let velocity = stream.velocity;
        self.active = None;
        let commit =
            completed && display.accepts_system_back() && self.source.accepts_native_back();
        let popped = display.end_back_at(nav, self.target.time(), commit, velocity);
        self.target.repaint();
        popped
    }
}

impl Drop for WindowNavigationEventBridge {
    fn drop(&mut self) {
        // Wake the target after invalidating the lease. The next update can
        // cancel a lost terminal callback without retaining a stack reference.
        if self.active.take().is_some() {
            self.target.repaint();
        }
    }
}
