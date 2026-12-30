// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from the Apache-2.0 NavEntryLifecycle.kt, NavPresentation.kt,
// LiveNavTransitionScope.kt and NavTransitionAnchor.kt.

//! Per-instance lifecycle ceilings and return-source tracking.
//!
//! Keep one [NavLifecycle] per navigation display. A route key can occur
//! repeatedly, so use the layer's instance ID for all operations. Entries
//! leaving the logical stack remain owned until their exit is complete.

use super::{NavDriver, NavExpandSourceBounds, NavLayer, NavPhase};
use egui::{Id, Rect, Response};
use std::collections::HashMap;

#[cfg(test)]
mod tests;

/// Presentation role of a route instance, independent of input and lifecycle.
/// Adapted from NavRole.kt and NavPresentation.kt (Apache-2.0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavRole {
    Top,
    Incoming,
    Outgoing,
    Covered,
}

impl super::NavTransitionScope {
    /// The top jitter zone includes both endpoints. A gesture alone does
    /// not remove an entry, even when it moves toward the back destination.
    pub fn role(&self) -> NavRole {
        const TOP_EPSILON: f32 = 0.001;
        if self.relative_depth > TOP_EPSILON {
            NavRole::Covered
        } else if self.relative_depth < -TOP_EPSILON {
            if self.removing {
                NavRole::Outgoing
            } else {
                NavRole::Incoming
            }
        } else {
            NavRole::Top
        }
    }

    /// Stays true across gesture release, including cancellation and
    /// settling, even if this particular page is already at rest.
    pub fn is_running(&self) -> bool {
        self.phase != NavPhase::Idle
    }
}

/// Maximum lifecycle of one route instance, ordered from least to most active.
/// Use `state.min(host_state)` to limit it to the containing window's lifecycle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum NavEntryLifecycle {
    /// The host released this instance. A subsequent visit gets a new ID.
    Destroyed,
    /// Retained for removal or an interrupted handoff at the endpoint.
    #[default]
    Created,
    /// Covered, entering, or waiting for a gesture to resolve.
    Started,
    /// The committed entry in the half-open midpoint window.
    Resumed,
}

impl NavEntryLifecycle {
    pub fn resumed(self) -> bool {
        self == Self::Resumed
    }
}

/// Map `driver.depth() - entry_index` to a lifecycle ceiling.
/// During a drag and a cancelled return both pages remain paused. Commit
/// hands promotion back to the midpoint rule without waiting for spring rest.
pub fn nav_max_lifecycle_for(
    relative_depth: f32,
    removing: bool,
    gesture_dragging: bool,
) -> NavEntryLifecycle {
    if removing || relative_depth <= -1. {
        NavEntryLifecycle::Created
    } else if !gesture_dragging && (-0.5..0.5).contains(&relative_depth) {
        NavEntryLifecycle::Resumed
    } else {
        NavEntryLifecycle::Started
    }
}

/// The touch context survives both settle phases, even though only an
/// uncommitted gesture suppresses lifecycle promotion. A covered entry does
/// not start its own return when the entry above it is dragged.
pub fn nav_is_returning(removing: bool, phase: NavPhase, covered: bool) -> bool {
    removing
        || (!covered
            && matches!(
                phase,
                NavPhase::Gesture | NavPhase::Cancel | NavPhase::Commit
            ))
}

#[derive(Clone, Copy, Debug)]
struct Return {
    anchor: Id,
    // None here means the centered fallback was locked at return start.
    last: Option<NavExpandSourceBounds>,
}

#[derive(Default, Debug)]
struct Entry {
    lifecycle: NavEntryLifecycle,
    returning: Option<Return>,
}

/// A display's route instances, including covered and animating-out entries.
#[derive(Default, Debug)]
pub struct NavLifecycle {
    entries: HashMap<Id, Entry>,
}

impl NavLifecycle {
    /// Update an instance even when its drawing has been culled. Reaching an
    /// animation endpoint alone must not destroy state needed on reversal.
    pub fn update(
        &mut self,
        id: Id,
        relative_depth: f32,
        removing: bool,
        gesture_dragging: bool,
    ) -> NavEntryLifecycle {
        let state = nav_max_lifecycle_for(relative_depth, removing, gesture_dragging);
        self.entries.entry(id).or_default().lifecycle = state;
        state
    }

    /// Convenience for hosts driving the display via its visible layers.
    pub fn update_layer<K>(
        &mut self,
        layer: &NavLayer<'_, K>,
        driver: &NavDriver,
    ) -> NavEntryLifecycle {
        let state = driver.lifecycle_for(layer.index, layer.removing);
        self.entries.entry(layer.id).or_default().lifecycle = state;
        state
    }

    /// None before the first observation and after the host unloads an entry.
    pub fn state(&self, id: Id) -> Option<NavEntryLifecycle> {
        self.entries.get(&id).map(|entry| entry.lifecycle)
    }

    /// Measure the full source and its clipped portion in window points.
    /// Pass a response from the current frame only. A detached source should
    /// be supplied to [Self::return_bounds] as None.
    pub fn source_bounds(source: &Response, host: Rect) -> Option<NavExpandSourceBounds> {
        let transform = source.ctx.layer_transform_to_global(source.layer_id);
        let global = |rect: Rect| transform.map_or(rect, |t| t * rect);
        let full = global(source.rect);
        let visible = global(source.interact_rect).intersect(host).intersect(full);
        (valid_rect(full) && valid_rect(visible)).then(|| NavExpandSourceBounds::new(full, visible))
    }

    /// Sample an expansion's return. Supply the same anchor ID even when its
    /// widget is temporarily absent. On the first returning frame, a missing
    /// source locks the centered fallback. A present source continues to track
    /// scrolling and retains its latest bounds across gaps in visibility.
    ///
    /// Pass `returning = false` after cancellation or forward navigation to
    /// allow the next return to make a fresh decision.
    pub fn return_bounds(
        &mut self,
        id: Id,
        anchor: Id,
        returning: bool,
        current: Option<NavExpandSourceBounds>,
    ) -> Option<NavExpandSourceBounds> {
        self.return_bounds_with(id, anchor, returning, || current)
    }

    /// Measure lazily when collecting geometry requires another layout read.
    /// An inactive or already-fallback return never invokes the closure.
    pub fn return_bounds_with(
        &mut self,
        id: Id,
        anchor: Id,
        returning: bool,
        measure: impl FnOnce() -> Option<NavExpandSourceBounds>,
    ) -> Option<NavExpandSourceBounds> {
        if !returning {
            if let Some(entry) = self.entries.get_mut(&id) {
                entry.returning = None;
            }
            return None;
        }
        let slot = &mut self.entries.entry(id).or_default().returning;
        let sample = || {
            let mut bounds = measure()?;
            if !bounds.is_live_visible || !valid_rect(bounds.full) || !valid_rect(bounds.visible) {
                return None;
            }
            bounds.visible = bounds.visible.intersect(bounds.full);
            valid_rect(bounds.visible).then_some(bounds)
        };
        if let Some(active) = slot.as_mut().filter(|r| r.anchor == anchor) {
            let last = active.last?;
            if let Some(current) = sample() {
                active.last = Some(current);
                return Some(current);
            }
            return Some(last.with_live_visibility(false));
        }
        let last = sample();
        *slot = Some(Return { anchor, last });
        last
    }

    /// Drop an instance and its return decision. Only an existing instance
    /// emits a terminal transition, so repeated unloads are harmless.
    pub fn remove(&mut self, id: Id) -> Option<NavEntryLifecycle> {
        self.entries
            .remove(&id)
            .map(|_| NavEntryLifecycle::Destroyed)
    }

    /// Prune after reconciliation with `retain(|id| display.contains(id))`.
    /// The logical stack alone would discard entries in the middle of an exit.
    pub fn retain(&mut self, mut contains: impl FnMut(Id) -> bool) {
        self.entries.retain(|&id, _| contains(id));
    }
}

fn valid_rect(rect: Rect) -> bool {
    rect.is_positive() && rect.is_finite() && rect.size().is_finite()
}
