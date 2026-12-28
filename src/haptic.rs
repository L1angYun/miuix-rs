// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from utils/{ScrollEndHaptic,Overscroll}.kt (Apache-2.0).

//! Optional haptic requests for a native host. Drain requests after
//! [`Context::run`] to dispatch them to a platform callback. Hosts without
//! an actuator can ignore them.

use egui::{Context, Id, ViewportId};

/// Semantic equivalents of Compose's HapticFeedbackType.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HapticFeedbackType {
    ToggleOn,
    ToggleOff,
    SegmentTick,
    GestureThresholdActivate,
    TextHandleMove,
    ContextClick,
    Confirm,
    LongPress,
}

/// Vertical boundary reached by the remaining velocity of a fling.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScrollBoundary {
    Top,
    Bottom,
}

/// A request emitted by a specific widget or scrollable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct HapticEvent {
    pub source: Id,
    pub kind: HapticFeedbackType,
    /// Present only for a vertical scroll-end request.
    pub boundary: Option<ScrollBoundary>,
}

// Bound both storage and the linear duplicate check for custom widgets.
const MAX_EVENTS: usize = 64;

#[derive(Clone, Default)]
struct Events {
    frame: u64,
    items: Vec<(HapticEvent, Option<usize>)>,
}

fn queue_id(viewport: ViewportId) -> Id {
    Id::new(("miuix.haptic.events", viewport))
}

fn emit(ctx: &Context, event: HapticEvent) {
    enqueue(ctx, event, None);
}

// A widget may cross the same threshold several times during a single OS
// event batch. Keep each real crossing, but coalesce a repeated layout pass.
pub(crate) fn perform_haptic_feedback_at(
    ctx: &Context,
    source: Id,
    kind: HapticFeedbackType,
    input_index: usize,
) {
    enqueue(
        ctx,
        HapticEvent {
            source,
            kind,
            boundary: None,
        },
        Some(input_index),
    );
}

fn enqueue(ctx: &Context, event: HapticEvent, input_index: Option<usize>) {
    let key = queue_id(ctx.viewport_id());
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|data| {
        let queue = data.get_temp_mut_or_default::<Events>(key);
        if queue.frame != frame {
            queue.frame = frame;
            queue.items.clear();
        }
        let item = (event, input_index);
        if queue.items.len() < MAX_EVENTS && !queue.items.contains(&item) {
            queue.items.push(item);
        }
    });
}

/// Request feedback for an actual interaction. Use the stable widget ID
/// so multiple layout passes emit one event for the same source and kind.
pub fn perform_haptic_feedback(ctx: &Context, source: Id, kind: HapticFeedbackType) {
    emit(
        ctx,
        HapticEvent {
            source,
            kind,
            boundary: None,
        },
    );
}

/// Take the root viewport's requests immediately after [`Context::run`].
///
/// The first 64 distinct requests are returned in order, including input
/// handled in a discarded layout pass. A second read or a later empty frame
/// returns an empty vector. Reading never requests another repaint.
pub fn take_haptic_events(ctx: &Context) -> Vec<HapticEvent> {
    take_haptic_events_for(ctx, ViewportId::ROOT)
}

/// As [`take_haptic_events`] for an explicitly rendered viewport.
pub fn take_haptic_events_for(ctx: &Context, viewport: ViewportId) -> Vec<HapticEvent> {
    let completed = ctx.cumulative_frame_nr_for(viewport);
    ctx.data_mut(|data| data.remove_temp::<Events>(queue_id(viewport)))
        .filter(|queue| queue.frame.wrapping_add(1) == completed)
        .map_or_else(Vec::new, |queue| {
            queue.items.into_iter().map(|(event, _)| event).collect()
        })
}

#[derive(Clone, Copy, Default)]
struct ScrollPreference {
    disabled: bool,
    generation: u64,
}

fn preference_id() -> Id {
    Id::new("miuix.haptic.scroll-end")
}

/// Enable or disable scroll-boundary requests for this context. Enabled by
/// default. This does not affect control, selection or refresh feedback.
pub fn set_scroll_end_haptic(ctx: &Context, enabled: bool) {
    ctx.data_mut(|data| {
        let pref = data.get_temp_mut_or_default::<ScrollPreference>(preference_id());
        if pref.disabled == enabled {
            pref.disabled = !enabled;
            pref.generation = pref.generation.wrapping_add(1);
        }
    });
}

/// Keep one instance with each vertical list. Positive Y means finger
/// motion towards the bottom of the screen, i.e. towards the list's start.
/// This observer never consumes motion or requests animation frames.
#[derive(Clone, Copy, Debug, Default)]
pub struct ScrollEndHaptic {
    last: Option<ScrollBoundary>,
    generation: u64,
    frame: Option<u64>,
    initial_velocity: Option<f32>,
    kind: Option<HapticFeedbackType>,
}

impl ScrollEndHaptic {
    /// Use an alternative feedback type instead of `TextHandleMove`.
    pub fn feedback_type(mut self, kind: HapticFeedbackType) -> Self {
        self.kind = Some(kind);
        self
    }

    /// Call once per layout. Returns false for repeated passes of this
    /// frame. A gap in presentation acts like detaching the modifier.
    pub fn begin_frame(&mut self, ctx: &Context) -> bool {
        let frame = ctx.cumulative_frame_nr();
        if let Some(last) = self.frame.replace(frame) {
            if last == frame {
                return false;
            }
            if frame.wrapping_sub(last) > 1 {
                self.reset();
            }
        }
        true
    }

    /// Clear the latch and pending fling when detaching from a list.
    pub fn reset(&mut self) {
        self.last = None;
        self.initial_velocity = None;
    }

    /// Observe an available vertical delta in physical pixels before
    /// consumption. Moving into the list by more than one pixel rearms it.
    pub fn on_pre_scroll(&mut self, available_y: f32) {
        let inward = match self.last {
            Some(ScrollBoundary::Top) => available_y < -1.,
            Some(ScrollBoundary::Bottom) => available_y > 1.,
            None => false,
        };
        if inward && available_y.is_finite() {
            self.last = None;
        }
    }

    /// Observe nested post-fling velocities in physical pixels per second,
    /// after child scroll and any inner overscroll consumption.
    pub fn on_post_fling(&mut self, ctx: &Context, source: Id, consumed_y: f32, available_y: f32) {
        if !consumed_y.is_finite()
            || !available_y.is_finite()
            || consumed_y.abs() < 25.
            || available_y.abs() <= 1.
        {
            return;
        }
        let pref = ctx
            .data(|data| data.get_temp::<ScrollPreference>(preference_id()))
            .unwrap_or_default();
        if self.generation != pref.generation {
            self.generation = pref.generation;
            self.last = None;
        }
        let boundary = if available_y > 0. {
            ScrollBoundary::Top
        } else {
            ScrollBoundary::Bottom
        };
        if pref.disabled || self.last == Some(boundary) {
            return;
        }
        self.last = Some(boundary);
        emit(
            ctx,
            HapticEvent {
                source,
                kind: self.kind.unwrap_or(HapticFeedbackType::TextHandleMove),
                boundary: Some(boundary),
            },
        );
    }

    /// For a list with the Miuix vertical overscroll modifier, supply the
    /// velocity in logical points per second passed to the list on release.
    /// Pass zero to cancel an interrupted fling.
    pub fn begin_fling(&mut self, velocity_y: f32) {
        self.initial_velocity = (velocity_y.is_finite() && velocity_y != 0.).then_some(velocity_y);
    }

    /// Finish a [`Self::begin_fling`] at a boundary with the remaining
    /// list velocity in logical points per second, before the spring takes it.
    pub fn finish_overscroll(&mut self, ctx: &Context, source: Id, remaining_y: f32) {
        if let Some(initial) = self.initial_velocity.take() {
            let density = ctx.pixels_per_point();
            // PageUtils.kt puts scrollEndHaptic outside overScrollVertical.
            let available = remaining_y - remaining_y / 1.53333;
            self.on_post_fling(
                ctx,
                source,
                (initial - available) * density,
                available * density,
            );
        }
    }
}

#[cfg(test)]
mod tests;
