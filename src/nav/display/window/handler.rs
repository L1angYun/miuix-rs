// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from PredictiveBackHandler.kt (Apache-2.0).

use super::{NavBackEvent, NavBackSample, NavPredictiveBackSession, WindowNavigationEventScope};
use crate::nav::NavBackGesture;

/// Ordered callbacks for one host-owned predictive interaction. A discrete
/// Back has no progress samples and delivers only [Self::Commit].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NavBackAction {
    Progress(NavBackEvent),
    Commit,
    Cancel,
}

/// One component callback. A terminal action carries the final accepted
/// gesture, including on cancellation. Discrete Back has no touch sample.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavBackUpdate {
    pub action: NavBackAction,
    pub gesture: Option<NavBackGesture>,
}

/// A Back target independent of a navigation stack. Keep it in the owning
/// window and offer input to the frontmost enabled target first.
#[must_use]
pub struct PredictiveBackHandler<F: FnMut(A), A = NavBackAction> {
    window: WindowNavigationEventScope,
    enabled: bool,
    active: Option<NavPredictiveBackSession>,
    gesture: Option<NavBackGesture>,
    payload: fn(NavBackUpdate) -> A,
    callback: F,
}

impl WindowNavigationEventScope {
    /// Register a host callback for a component such as an inline editor.
    /// Call [PredictiveBackHandler::handle_input] before the enclosing stack.
    /// For native gestures, route the start and every subsequent sample to
    /// the same handler, using the token returned by [PredictiveBackHandler::begin].
    ///
    /// ```
    /// use miuix::nav::{NavBackAction, WindowNavigationEventScope};
    /// let ctx = egui::Context::default();
    /// let scope = WindowNavigationEventScope::new(&ctx);
    /// let mut offset = 0.;
    /// let mut open = true;
    /// let mut editor = scope.predictive_back_handler(|action| match action {
    ///     NavBackAction::Progress(sample) => offset = sample.progress,
    ///     NavBackAction::Cancel => offset = 0.,
    ///     NavBackAction::Commit => open = false,
    /// });
    /// let _ = ctx.run(Default::default(), |_| {
    ///     editor.handle_input();
    /// });
    /// ```
    pub fn predictive_back_handler<F: FnMut(NavBackAction)>(
        &self,
        callback: F,
    ) -> PredictiveBackHandler<F> {
        PredictiveBackHandler::new(self, callback, |update| update.action)
    }

    /// Like [Self::predictive_back_handler], retaining absolute positions
    /// for the first sample, each movement and the matching terminal action.
    ///
    /// ```
    /// use miuix::nav::{NavBackAction, NavBackEvent, WindowNavigationEventScope};
    /// let ctx = egui::Context::default();
    /// let _ = ctx.run(Default::default(), |_| {});
    /// let window = WindowNavigationEventScope::new(&ctx);
    /// let mut handler = window.predictive_back_handler_with_gesture(|update| {
    ///     if update.action == NavBackAction::Cancel {
    ///         assert_eq!(update.gesture.unwrap().initial_touch_x, Some(8.));
    ///     }
    /// });
    /// let start = NavBackEvent { touch_y: 24., ..Default::default() };
    /// let token = handler.begin_sample(start.with_touch_x(8.)).unwrap();
    /// assert!(handler.finish(token, false));
    /// ```
    pub fn predictive_back_handler_with_gesture<F: FnMut(NavBackUpdate)>(
        &self,
        callback: F,
    ) -> PredictiveBackHandler<F, NavBackUpdate> {
        PredictiveBackHandler::new(self, callback, |update| update)
    }
}

impl<F: FnMut(A), A> PredictiveBackHandler<F, A> {
    fn new(
        window: &WindowNavigationEventScope,
        callback: F,
        payload: fn(NavBackUpdate) -> A,
    ) -> Self {
        Self {
            window: window.clone(),
            enabled: true,
            active: None,
            gesture: None,
            payload,
            callback,
        }
    }

    /// Disabling an active handler cancels its preview exactly once.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.cancel();
        }
    }

    /// Consume an unhandled Escape, BrowserBack or mouse Back press. A
    /// disabled handler leaves all aliases for the next eligible target.
    pub fn handle_input(&mut self) -> bool {
        if self.active.is_some() && !self.window.accepts_native_back() {
            self.cancel();
            // A fresh Back after refocus still belongs to this component.
            // The discrete path independently checks focus and overlays.
        }
        if !self.enabled || !self.window.take_back_input() {
            return false;
        }
        self.resolve(true);
        true
    }

    /// Complete a discrete native Back without reading keyboard input.
    pub fn back(&mut self) -> bool {
        if !self.available() {
            return false;
        }
        self.resolve(true);
        true
    }

    /// Dispatch the initial sample synchronously. Keep this token with the
    /// native callbacks. A second start cannot take over a live gesture.
    pub fn begin(&mut self, event: NavBackEvent) -> Option<NavPredictiveBackSession> {
        self.begin_sample(event.into())
    }

    /// Start a component preview with optional source-window X.
    pub fn begin_sample(&mut self, sample: NavBackSample) -> Option<NavPredictiveBackSession> {
        if !self.available() || self.active.is_some() {
            return None;
        }
        let sample = sample.normalized()?;
        let session = NavPredictiveBackSession::new(self.window.viewport.0);
        self.active = Some(session);
        self.gesture = Some(sample.gesture(None));
        self.notify(NavBackAction::Progress(sample.event));
        Some(session)
    }

    /// Forward samples in delivery order, even between two drawing passes.
    pub fn progress(&mut self, session: NavPredictiveBackSession, event: NavBackEvent) -> bool {
        self.progress_sample(session, event.into())
    }

    /// Deliver an absolute movement without replacing the original DOWN.
    pub fn progress_sample(
        &mut self,
        session: NavPredictiveBackSession,
        sample: NavBackSample,
    ) -> bool {
        if self.active != Some(session) || !self.available() {
            return false;
        }
        let Some(sample) = sample.normalized() else {
            return false;
        };
        self.gesture = Some(sample.gesture(self.gesture));
        self.notify(NavBackAction::Progress(sample.event));
        true
    }

    /// Return true for a matching terminal event, including cancellation.
    /// Follow the platform result. Velocity overrides belong to NavDisplay.
    pub fn finish(&mut self, session: NavPredictiveBackSession, completed: bool) -> bool {
        if self.active != Some(session) {
            return false;
        }
        self.resolve(completed && self.window.accepts_native_back());
        true
    }

    fn available(&mut self) -> bool {
        if self.enabled && self.window.accepts_native_back() {
            return true;
        }
        self.cancel();
        false
    }

    fn cancel(&mut self) {
        if self.active.is_some() {
            self.resolve(false);
        }
    }

    fn resolve(&mut self, committed: bool) {
        self.active = None;
        self.notify(if committed {
            NavBackAction::Commit
        } else {
            NavBackAction::Cancel
        });
    }

    fn notify(&mut self, action: NavBackAction) {
        let gesture = if self.active.is_some() {
            self.gesture
        } else {
            self.gesture.take()
        };
        // All context and input borrows have ended before entering host code.
        (self.callback)((self.payload)(NavBackUpdate { action, gesture }));
        self.window.repaint();
    }
}

impl<F: FnMut(A), A> Drop for PredictiveBackHandler<F, A> {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            self.cancel();
        }
    }
}
