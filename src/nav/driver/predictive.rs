// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from PredictiveBackHandler.kt and NavDisplay.kt (Apache-2.0).

use crate::nav::{
    CrossActivityEdge, CrossActivityGesture, NavController, NavDisplay, NavPredictiveBackSession,
    NavSwipeDirection,
};
use egui::Context;

/// One platform predictive-back sample, before adding the grab anchor.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NavBackEvent {
    pub progress: f32,
    pub swipe_edge: CrossActivityEdge,
    /// Absolute vertical position in physical pixels.
    pub touch_y: f32,
    /// Time from the platform event clock. Zero means no timestamp.
    pub frame_time_millis: u64,
}

impl NavBackEvent {
    /// Preserve the horizontal coordinate when the native source supplies it.
    /// Like `touch_y`, this is measured in physical pixels of the source window.
    pub fn with_touch_x(self, x: f32) -> NavBackSample {
        NavBackSample {
            event: self,
            touch_x: Some(x),
        }
    }

    pub(in crate::nav) fn normalized(mut self) -> Option<Self> {
        if !self.progress.is_finite() || !self.touch_y.is_finite() {
            return None;
        }
        self.progress = self.progress.clamp(0., super::MAX_PROGRESS);
        Some(self)
    }
}

/// An absolute platform event. The common Miuix event only supplies Y.
/// Converting it with `into()` leaves X unknown, including at the first sample.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavBackSample {
    pub event: NavBackEvent,
    pub touch_x: Option<f32>,
}

impl From<NavBackEvent> for NavBackSample {
    fn from(event: NavBackEvent) -> Self {
        Self {
            event,
            touch_x: None,
        }
    }
}

impl NavBackSample {
    pub(in crate::nav) fn normalized(self) -> Option<Self> {
        if self.touch_x.is_some_and(|x| !x.is_finite()) {
            return None;
        }
        Some(Self {
            event: self.event.normalized()?,
            ..self
        })
    }

    pub(in crate::nav) fn gesture(self, previous: Option<NavBackGesture>) -> NavBackGesture {
        NavBackGesture {
            progress: self.event.progress,
            swipe_edge: self.event.swipe_edge,
            initial_touch_x: previous.map_or(self.touch_x, |g| g.initial_touch_x),
            initial_touch_y: previous.map_or(self.event.touch_y, |g| g.initial_touch_y),
            touch_x: self.touch_x,
            touch_y: self.event.touch_y,
        }
    }
}

/// The first and latest accepted platform samples, before any grab anchor.
/// Positions remain in source-window physical pixels across a window bridge.
/// X is absent when the producer only knows Y. A later X cannot fill in a
/// missing DOWN coordinate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavBackGesture {
    pub progress: f32,
    pub swipe_edge: CrossActivityEdge,
    pub initial_touch_x: Option<f32>,
    pub initial_touch_y: f32,
    pub touch_x: Option<f32>,
    pub touch_y: f32,
}

impl NavBackGesture {
    /// Physical dismissal direction away from the reported edge. Independent
    /// of RTL, the route's pointer policy and the instantaneous drag velocity.
    pub fn direction(&self) -> Option<NavSwipeDirection> {
        match self.swipe_edge {
            CrossActivityEdge::Left => Some(NavSwipeDirection::LeftToRight),
            CrossActivityEdge::Right => Some(NavSwipeDirection::RightToLeft),
            CrossActivityEdge::None => None,
        }
    }
}

/// Tracks vertical displacement and the last measured platform velocity.
/// The stream owns no event queue. Deliver each callback in order, including
/// samples delivered between two egui frames, then call [Self::finish].
#[must_use = "finish the stream on either platform completion or cancellation"]
pub struct NavPredictiveBackStream {
    pub(in crate::nav) session: NavPredictiveBackSession,
    pub(in crate::nav) gesture: Option<NavBackGesture>,
    last_time: u64,
    last_progress: f32,
    pub(in crate::nav) velocity: f32,
}

impl<K: Clone + PartialEq> NavDisplay<K> {
    /// Start a stream for a platform that reports absolute touch positions
    /// and timestamps. Hosts supplying their own release velocity can use
    /// [Self::begin_predictive_back_session] instead.
    pub fn begin_predictive_back_stream(
        &mut self,
        ctx: &Context,
        nav: &NavController<K>,
    ) -> Option<NavPredictiveBackStream> {
        self.begin_predictive_back_session(ctx, nav)
            .map(NavPredictiveBackStream::new)
    }
}

impl NavPredictiveBackStream {
    pub(in crate::nav) fn new(session: NavPredictiveBackSession) -> Self {
        Self {
            session,
            gesture: None,
            last_time: 0,
            last_progress: 0.,
            velocity: 0.,
        }
    }

    /// Returns false for stale streams or malformed events without changing
    /// the next velocity estimate.
    pub fn progress<K: Clone + PartialEq>(
        &mut self,
        display: &mut NavDisplay<K>,
        ctx: &Context,
        event: NavBackEvent,
    ) -> bool {
        self.progress_sample(display, ctx, event.into())
    }

    /// As [Self::progress], also accepting an optional absolute X coordinate.
    pub fn progress_sample<K: Clone + PartialEq>(
        &mut self,
        display: &mut NavDisplay<K>,
        ctx: &Context,
        sample: NavBackSample,
    ) -> bool {
        if !self.session.is_active(display) {
            return false;
        }
        let Some(sample) = sample.normalized() else {
            return false;
        };
        let gesture = self.sample(sample, ctx.pixels_per_point());
        display.apply_prediction(ctx, gesture, self.gesture)
    }

    pub(in crate::nav) fn sample(
        &mut self,
        sample: NavBackSample,
        density: f32,
    ) -> CrossActivityGesture {
        let event = sample.event;
        let absolute = sample.gesture(self.gesture);
        self.gesture = Some(absolute);
        let progress = event.progress;
        let gesture = CrossActivityGesture {
            progress,
            edge: event.swipe_edge,
            touch_delta_y: (event.touch_y - absolute.initial_touch_y) / density,
        };
        let time = event.frame_time_millis;
        // A repeated timestamp replaces the baseline but does not erase a
        // valid velocity. Untimed samples affect only the visible gesture.
        if time > self.last_time && self.last_time != 0 {
            self.velocity =
                (progress - self.last_progress) * 1000. / (time - self.last_time) as f32;
        }
        if time != 0 {
            self.last_progress = progress;
            self.last_time = time;
        }
        gesture
    }

    /// Resolve once. A deliberate reverse fling may veto platform completion.
    pub fn finish<K: Clone + PartialEq>(
        self,
        display: &mut NavDisplay<K>,
        ctx: &Context,
        nav: &mut NavController<K>,
        completed: bool,
    ) -> bool {
        self.session
            .finish(display, ctx, nav, completed, self.velocity)
    }
}
