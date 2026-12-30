// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from PredictiveBackHandler.kt and NavDisplay.kt (Apache-2.0).

use crate::nav::{
    CrossActivityEdge, CrossActivityGesture, NavController, NavDisplay, NavPredictiveBackSession,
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
    pub(in crate::nav) fn normalized(mut self) -> Option<Self> {
        if !self.progress.is_finite() || !self.touch_y.is_finite() {
            return None;
        }
        self.progress = self.progress.clamp(0., super::MAX_PROGRESS);
        Some(self)
    }
}

/// Tracks vertical displacement and the last measured platform velocity.
/// The stream owns no event queue. Deliver each callback in order, including
/// samples delivered between two egui frames, then call [Self::finish].
#[must_use = "finish the stream on either platform completion or cancellation"]
pub struct NavPredictiveBackStream {
    pub(in crate::nav) session: NavPredictiveBackSession,
    initial_y: Option<f32>,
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
            initial_y: None,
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
        if !self.session.is_active(display) {
            return false;
        }
        let Some(gesture) = self.sample(event, ctx.pixels_per_point()) else {
            return false;
        };
        self.session.progress(display, ctx, gesture)
    }

    pub(in crate::nav) fn sample(
        &mut self,
        event: NavBackEvent,
        density: f32,
    ) -> Option<CrossActivityGesture> {
        let event = event.normalized()?;
        let initial_y = self.initial_y.unwrap_or(event.touch_y);
        let progress = event.progress;
        let gesture = CrossActivityGesture {
            progress,
            edge: event.swipe_edge,
            touch_delta_y: (event.touch_y - initial_y) / density,
        };
        self.initial_y = Some(initial_y);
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
        Some(gesture)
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
