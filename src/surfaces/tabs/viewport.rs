// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from basic/TabRow.kt.

use super::{Metrics, State};

/// Scroll position of a plain or contoured [crate::TabRow], independent of
/// its selected index. Distances are in points from the logical start edge.
///
/// ```rust
/// # use miuix::{TabRow, TabRowState, egui};
/// # fn draw(ui: &mut egui::Ui, selected: &mut usize, view: &mut TabRowState) {
/// if ui.button("Show later tabs").clicked() {
///     view.scroll_to_item(3);
/// }
/// ui.add(TabRow::new(selected, &["A", "B", "C", "D", "E", "F"])
///     .width(160.)
///     .list_state(view));
/// # }
/// ```
#[derive(Clone, Copy, Debug, Default)]
pub struct TabRowState {
    last: Option<Position>,
    pub(super) request: Option<Request>,
}

// Keep drag momentum, callback delivery and keyboard focus local to the widget.
#[derive(Clone, Copy, Debug)]
struct Position {
    layout: Metrics,
    selected: usize,
    physical: f32,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Request {
    Offset(f32),
    Item(usize),
    Animate(usize),
}

impl TabRowState {
    /// Distance from the start edge at the last layout.
    pub fn offset(&self) -> f32 {
        self.last.map_or(0., |p| p.layout.reflect(p.physical))
    }

    pub fn max_offset(&self) -> f32 {
        self.last.map_or(0., |p| p.layout.max_scroll())
    }

    /// The first tab's index and the distance already scrolled past its
    /// start, including the following gap. Empty rows have no first item.
    pub fn first_visible_item(&self) -> Option<(usize, f32)> {
        let last = self.last?;
        let layout = last.layout;
        let step = layout.item + layout.gap;
        let distance = self.offset();
        let position = distance / step;
        // Fractional display scales and RTL subtraction can put an exact
        // jump just below a stride boundary. Match the actual laid-out edge.
        let nearest = position.round().min((layout.count - 1) as f32);
        let edge = nearest * step;
        if edge <= layout.max_scroll() && layout.reflect(edge) == last.physical {
            return Some((nearest as usize, 0.));
        }
        let index = (position as usize).min(layout.count - 1);
        Some((index, (distance - index as f32 * step).max(0.)))
    }

    /// Jump on the next visible layout. Only the last finite request is used.
    pub fn scroll_to(&mut self, offset: f32) {
        if offset.is_finite() {
            self.request = Some(Request::Offset(offset));
        }
    }

    /// Align the tab with the start edge as far as the scroll range permits.
    /// An index past the end targets the last tab.
    pub fn scroll_to_item(&mut self, index: usize) {
        self.request = Some(Request::Item(index));
    }

    /// Like [Self::scroll_to_item], with the row's selection scroll motion.
    /// Disabling animations makes this an immediate jump.
    pub fn animate_scroll_to_item(&mut self, index: usize) {
        self.request = Some(Request::Animate(index));
    }

    pub(super) fn clear(&mut self) {
        self.last = None;
    }

    pub(super) fn record(&mut self, state: &State) {
        if state.layout.item <= 0. || !state.layout.extent().is_finite() {
            self.clear();
            return;
        }
        self.last = Some(Position {
            layout: state.layout,
            selected: state.selected,
            physical: state.offset,
        });
    }

    // Reattaching a view restores its position, not another strip's private
    // motion. A new selection or width still triggers normal centering.
    pub(super) fn restore(
        &self,
        old: Option<State>,
        layout: Metrics,
        selected: usize,
    ) -> Option<State> {
        let last = self.last?;
        if old.as_ref().is_some_and(|s| {
            s.layout == last.layout && s.selected == last.selected && s.offset == last.physical
        }) {
            return old;
        }
        let previous = Metrics {
            rtl: layout.rtl,
            ..last.layout
        };
        if previous != layout || last.selected != selected {
            return None;
        }
        let offset = if last.layout.rtl == layout.rtl {
            last.physical
        } else {
            layout.reflect(self.offset())
        };
        Some(State {
            offset,
            ..State::new(layout, selected)
        })
    }
}
