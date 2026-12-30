// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the value synchronization in basic/NumberPicker.kt.

use std::collections::VecDeque;

/// Per-pass binding. The callback may borrow application state and must
/// never be kept in the egui cache between passes.
pub(super) struct Binding<'a> {
    initial: i32,
    target: Option<&'a mut i32>,
    callback: Option<Box<dyn FnMut(i32) + 'a>>,
}

impl<'a> Binding<'a> {
    pub(super) fn bound(target: &'a mut i32) -> Self {
        Self {
            initial: *target,
            target: Some(target),
            callback: None,
        }
    }

    pub(super) fn set_controlled(&mut self) {
        self.target = None;
    }

    #[cfg(test)]
    pub(super) fn controlled(value: i32) -> Self {
        Self {
            initial: value,
            target: None,
            callback: None,
        }
    }

    pub(super) fn observe(&mut self, callback: impl FnMut(i32) + 'a) {
        self.callback = Some(Box::new(callback));
    }

    /// Keep the existing mutable picker's silent bounds correction. The
    /// controlled value is always a snapshot owned by the parent.
    pub(super) fn model(&mut self, lo: i32, hi: i32, enabled: bool) -> i32 {
        let value = self.target.as_deref().copied().unwrap_or(self.initial);
        if lo > hi {
            return value;
        }
        let coerced = value.clamp(lo, hi);
        if enabled
            && value != coerced
            && let Some(slot) = self.target.as_deref_mut()
        {
            *slot = coerced;
        }
        coerced
    }

    /// Response::changed describes the net change to the mutable binding.
    pub(super) fn changed(&self) -> bool {
        self.target.as_deref().is_some_and(|n| *n != self.initial)
    }
}

/// Keep only for the duration of one drag, its fling and possible catches.
#[derive(Default)]
pub(super) struct ValueSync {
    observed: i32,
    emitted: i32,
    pending: VecDeque<i32>,
}

impl ValueSync {
    pub(super) fn new(coerced: i32) -> Self {
        Self {
            observed: coerced,
            emitted: coerced,
            pending: VecDeque::new(),
        }
    }

    /// Observe a parent update before advancing the animation. A true
    /// result tells the caller to drop this session and rebase on the model.
    pub(super) fn cancels_motion(
        &mut self,
        coerced: i32,
        dragging: bool,
        range_changed: bool,
    ) -> bool {
        // LaunchedEffect only runs for changed keys. In particular, an
        // unchanged parent may be ignoring all requests. Layout retries
        // must not consume another occurrence of a repeated value.
        if !range_changed && self.observed == coerced {
            return false;
        }
        self.observed = coerced;
        let matched = self.pending.iter().position(|&n| n == coerced);
        if let Some(index) = matched {
            self.pending.drain(..=index);
        }
        !dragging && (range_changed || (matched.is_none() && coerced != self.emitted))
    }

    /// Call for a caught row, each drag sample and the predicted release
    /// target. Rows passed during decay affect drawing and haptics only.
    pub(super) fn emit(&mut self, binding: &mut Binding<'_>, value: i32) -> bool {
        if self.emitted == value {
            return false;
        }
        self.emitted = value;
        if let Some(slot) = binding.target.as_deref_mut() {
            *slot = value;
            // This owner acknowledges synchronously, even when a pass
            // contains several samples. Never allocate an echo queue here.
            self.observed = value;
        } else {
            self.pending.push_back(value);
        }
        if let Some(callback) = binding.callback.as_mut() {
            callback(value);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writable_binding_needs_no_callback_or_queue_and_observers_see_distinct_steps() {
        let mut raw = 5;
        let mut events = Vec::new();
        {
            let mut owner = Binding::bound(&mut raw);
            let mut sync = ValueSync::new(owner.model(0, 23, true));
            assert!(sync.emit(&mut owner, 6));
            assert!(owner.changed());
            assert_eq!(owner.model(0, 23, true), 6);
            owner.observe(|n| events.push(n));
            for n in [6, 7, 7, 8, 14, 14] {
                sync.emit(&mut owner, n);
            }
            assert_eq!(sync.pending.capacity(), 0);
            assert!(!sync.cancels_motion(14, false, false));
        }
        assert_eq!(raw, 14);
        assert_eq!(events, [7, 8, 14]);
    }

    #[test]
    fn wheel_passes_move_the_pending_queue_and_forget_stale_motion() {
        use super::super::{PickerState, Wheels};
        use egui::cache::CacheTrait;

        let id = egui::Id::new("hour");
        let config = id.with(23);
        let mut wheels = Wheels::default();
        let mut state = PickerState::new(23);
        let mut owner = Binding::controlled(23);
        for n in [0, 1, 0, 23, 0, 12] {
            state.sync.emit(&mut owner, n);
        }
        let storage = state.sync.pending.as_slices().0.as_ptr();
        for _ in 0..3 {
            wheels.publish(id, config, state);
            wheels.update();
            state = wheels.take(id, config).unwrap();
            assert_eq!(state.sync.pending.as_slices().0.as_ptr(), storage);
            assert!(!state.sync.cancels_motion(23, false, false));
        }
        assert!(!state.sync.cancels_motion(1, false, false));
        assert_eq!(state.sync.pending, [0, 23, 0, 12]);
        wheels.publish(id, config, state);
        assert!(wheels.take(id, id.with(12)).is_none());
        assert!(wheels.take(id, config).is_none());

        wheels.publish(id, config, PickerState::new(3));
        wheels.update();
        wheels.update();
        assert!(wheels.take(id, config).is_none());
    }

    #[test]
    fn delayed_echoes_acknowledge_only_the_first_matching_prefix() {
        let mut owner = Binding::controlled(23);
        let mut sync = ValueSync::new(23);
        for n in [0, 1, 0, 23, 0, 12] {
            sync.emit(&mut owner, n);
        }
        assert!(!sync.cancels_motion(23, false, false)); // Unchanged parent
        assert!(!sync.cancels_motion(0, false, false));
        assert!(!sync.cancels_motion(0, false, false)); // Layout retry
        assert_eq!(sync.pending, [1, 0, 23, 0, 12]);
        assert!(!sync.cancels_motion(23, false, false)); // Coalesced updates
        assert_eq!(sync.pending, [0, 12]);
        assert!(!sync.cancels_motion(12, false, false));
        assert!(sync.pending.is_empty());
        assert!(sync.cancels_motion(1, false, false)); // No longer an echo
    }

    #[test]
    fn ignored_requests_do_not_change_the_next_drag_origin() {
        let mut events = Vec::new();
        {
            let mut owner = Binding::controlled(5);
            owner.observe(|n| events.push(n));
            for values in [&[6, 7, 7][..], &[6][..]] {
                let mut sync = ValueSync::new(owner.model(0, 10, true));
                for &n in values {
                    sync.emit(&mut owner, n);
                }
                assert!(!sync.cancels_motion(5, false, false));
                assert_eq!(owner.model(0, 10, true), 5);
                assert!(!owner.changed());
            }
        }
        assert_eq!(events, [6, 7, 6]);
    }

    #[test]
    fn a_drag_owns_motion_but_an_external_override_or_range_shift_stops_the_fling() {
        let mut owner = Binding::controlled(5);
        let mut sync = ValueSync::new(5);
        sync.emit(&mut owner, 9);
        assert!(!sync.cancels_motion(3, true, false));
        assert!(!sync.cancels_motion(3, false, false));
        assert!(sync.cancels_motion(4, false, false));
        let mut sync = ValueSync::new(5);
        sync.emit(&mut owner, 9);
        assert!(sync.cancels_motion(9, false, true));
    }

    #[test]
    fn coercion_is_silent_and_only_writes_to_an_enabled_mutable_owner() {
        let mut raw = 31;
        {
            let mut owner = Binding::bound(&mut raw);
            owner.observe(|_| panic!("coercion emitted a user event"));
            assert_eq!(owner.model(1, 29, false), 29);
            assert!(!owner.changed());
            assert_eq!(owner.model(3, 2, true), 31);
            assert_eq!(owner.model(1, 29, true), 29);
            assert!(owner.changed());
        }
        assert_eq!(raw, 29);
        let mut controlled = Binding::controlled(31);
        assert_eq!(controlled.model(1, 29, true), 29);
        assert_eq!(controlled.model(1, 31, true), 31);
    }
}
