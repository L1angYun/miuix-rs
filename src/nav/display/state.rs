// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from NavSaveableStateHolder.kt and NavDisplay.kt (Apache-2.0).

use super::{NavController, NavDisplay};
use crate::nav::NavTransitionContext;
use egui::{Color32, Id, Ui};
use std::{collections::HashMap, fmt};

#[cfg(test)]
mod tests;

/// One snapshot row: stable visit number, destination, optional page state.
/// Keeping all three in a single row prevents a missing state from shifting
/// the remaining pages. Tuples work with ordinary application serializers.
pub type NavSavedPage<K, S> = (u64, K, Option<S>);

#[derive(Debug, PartialEq, Eq)]
pub enum NavPageStateError<E> {
    /// Retry after the display has reconciled the last controller edit.
    PendingChange,
    /// The decoder returned two rows sharing one state slot.
    DuplicateVisit(u64),
    Codec(E),
}

impl<E: fmt::Display> fmt::Display for NavPageStateError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PendingChange => f.write_str("navigation stack has a pending change"),
            Self::DuplicateVisit(visit) => write!(f, "duplicate navigation visit {visit}"),
            Self::Codec(error) => error.fmt(f),
        }
    }
}

impl<E: std::error::Error + 'static> std::error::Error for NavPageStateError<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Codec(error) => Some(error),
            _ => None,
        }
    }
}

/// Saveable fields for the visits of one [NavDisplay]. Choose an application
/// type for `S`, e.g. a draft and scroll offset, or an enum for mixed routes.
/// Keep transient widgets, gestures and focus in the host. Runtime IDs only
/// bind state within a session and never reach the codec.
///
/// Use [NavDisplay::show_with_page_states] for automatic cleanup. Custom hosts
/// can call [Self::get_or_insert_with] with a layer ID and [Self::retain] after
/// updating the display.
pub struct NavPageStates<S> {
    visits: HashMap<Id, u64>,
    slots: HashMap<u64, Option<S>>,
    next: u64,
}

impl<S> Default for NavPageStates<S> {
    fn default() -> Self {
        Self {
            visits: HashMap::new(),
            slots: HashMap::new(),
            next: 1,
        }
    }
}

impl<S> NavPageStates<S> {
    fn visit(&mut self, id: Id) -> u64 {
        *self.visits.entry(id).or_insert_with(|| {
            // Restored visit numbers can be sparse and in any order.
            while self.slots.contains_key(&self.next) {
                self.next = self.next.wrapping_add(1);
            }
            let visit = self.next;
            self.next = self.next.wrapping_add(1);
            self.slots.insert(visit, None);
            visit
        })
    }

    pub fn get(&self, id: Id) -> Option<&S> {
        self.slots.get(self.visits.get(&id)?)?.as_ref()
    }

    /// Initialize only on first use, including for a restored but previously
    /// unvisited destination. An interrupted pop retains the original value.
    pub fn get_or_insert_with(&mut self, id: Id, init: impl FnOnce() -> S) -> &mut S {
        let visit = self.visit(id);
        self.slots.get_mut(&visit).unwrap().get_or_insert_with(init)
    }

    /// Keep covered and exiting pages until the display unloads their instance.
    pub fn retain<K: Clone + PartialEq>(&mut self, display: &NavDisplay<K>) {
        self.visits.retain(|&id, visit| {
            if display.contains(id) {
                true
            } else {
                self.slots.remove(visit);
                false
            }
        });
    }

    /// Encode every live visit in stack order. The codec receives no leaving
    /// pages, even when they are still visible. A pending edit skips the codec.
    pub fn try_save_with<K: Clone + PartialEq, E>(
        &mut self,
        display: &NavDisplay<K>,
        nav: &NavController<K>,
        encode: impl FnOnce(&[NavSavedPage<&K, &S>]) -> Result<String, E>,
    ) -> Result<String, NavPageStateError<E>> {
        let visits = display
            .save_entry_states_with(nav, |id, key| (self.visit(id), key))
            .ok_or(NavPageStateError::PendingChange)?;
        self.retain(display);
        let rows: Vec<_> = visits
            .into_iter()
            .map(|(visit, key)| (visit, key, self.slots[&visit].as_ref()))
            .collect();
        encode(&rows).map_err(NavPageStateError::Codec)
    }

    /// Decode and validate all rows before changing any live state. The
    /// decoder validates application fields, including route/state pairings.
    /// Duplicate route values are allowed, duplicate visit numbers are not.
    /// Restore before drawing to start at the saved top without an animation.
    pub fn try_restore_with<'a, K: Clone + PartialEq, E>(
        &mut self,
        display: &mut NavDisplay<K>,
        nav: &mut NavController<K>,
        encoded: &'a str,
        decode: impl FnOnce(&'a str) -> Result<Vec<NavSavedPage<K, S>>, E>,
    ) -> Result<(), NavPageStateError<E>> {
        let rows = decode(encoded).map_err(NavPageStateError::Codec)?;
        let mut restored = Self::default();
        let mut stack = Vec::with_capacity(rows.len());
        let mut order = Vec::with_capacity(rows.len());
        for (visit, key, state) in rows {
            if restored.slots.insert(visit, state).is_some() {
                return Err(NavPageStateError::DuplicateVisit(visit));
            }
            order.push(visit);
            stack.push(key);
        }
        if let Some(visit) = order.iter().max() {
            restored.next = visit.wrapping_add(1);
        }

        // Emptying first retires existing instances even if all keys match.
        // Reuse the host's configuration and monotonic widget ID sequence.
        display.reconcile(&[], 0.);
        display.window_gesture = None;
        display.predictive_progress = None;
        display.predictive_gesture = None;
        display.swipe_gesture = None;
        display.reconcile(&stack, 0.);
        for (entry, visit) in display.entries.iter().zip(order) {
            restored.visits.insert(entry.id, visit);
        }
        nav.back_stack = stack;
        *self = restored;
        Ok(())
    }
}

impl<K: Clone + PartialEq> NavDisplay<K> {
    /// Like [Self::show_with_context] with a separate saveable value per
    /// visit. A restored value is available on the very first content call.
    pub fn show_with_page_states<S>(
        &mut self,
        ui: &mut Ui,
        nav: &mut NavController<K>,
        background: Color32,
        states: &mut NavPageStates<S>,
        mut init: impl FnMut(&K) -> S,
        mut content: impl FnMut(&mut Ui, NavTransitionContext<'_, K>, &mut S, &mut NavController<K>),
    ) {
        self.show_with_context(ui, nav, background, |ui, page, nav| {
            let value = states.get_or_insert_with(page.scope.id, || init(page.route_key));
            content(ui, page, value, nav);
        });
        states.retain(self);
    }
}
