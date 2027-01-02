// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//! The egui widget info API has radio buttons but no selectable tabs.

use egui::{
    Context, Event, Id, Rect, Response, Ui,
    accesskit::{self, Action, Orientation, Role},
    response::Flags,
};

pub(crate) struct TabList(Id);

impl TabList {
    pub(crate) fn new(ui: &Ui, id: Id, bounds: Rect, vertical: bool, count: usize) -> Option<Self> {
        let disabled = !ui.is_enabled();
        ui.ctx().accesskit_node_builder(id, |node| {
            node.set_role(Role::TabList);
            node.set_orientation(if vertical {
                Orientation::Vertical
            } else {
                Orientation::Horizontal
            });
            node.set_size_of_set(count);
            node.set_bounds(accesskit::Rect {
                x0: bounds.left().into(),
                y0: bounds.top().into(),
                x1: bounds.right().into(),
                y1: bounds.bottom().into(),
            });
            if disabled {
                node.set_disabled();
            }
            Self(id)
        })
    }

    // egui attaches a node to its parent on first use. Create each node
    // before interact, including disabled tabs whose sense is hover-only.
    pub(crate) fn reserve(&self, ctx: &Context, id: Id, index: usize) {
        ctx.with_accessibility_parent(self.0, || {
            ctx.accesskit_node_builder(id, |node| node.set_position_in_set(index));
        });
    }

    // Keep egui's label, bounds and output events. Replace radio semantics
    // after widget_info so a client can query SelectionItem on each tab.
    pub(crate) fn finish(&self, hit: &Response, selected: bool) {
        hit.ctx.accesskit_node_builder(hit.id, |node| {
            node.set_role(Role::Tab);
            node.clear_toggled();
            node.set_selected(selected);
            if !hit.enabled() {
                node.set_disabled();
                node.clear_actions();
            }
        });
    }
}

/// egui folds keyboard presses and any number of accessibility clicks into
/// one flag. Recover each click in input order before handling key repeats.
pub(crate) fn clicks(ui: &Ui, hit: &mut Response, mut activate: impl FnMut(usize)) -> bool {
    if !hit.enabled() || !hit.flags.contains(Flags::FAKE_PRIMARY_CLICKED) {
        return false;
    }
    let target = accesskit::NodeId(hit.id.value());
    let mut found = false;
    ui.input(|input| {
        for (order, event) in input.events.iter().enumerate() {
            if let Event::AccessKitActionRequest(request) = event
                && request.target == target
                && request.action == Action::Click
            {
                activate(order);
                found = true;
            }
        }
    });
    if found {
        hit.flags.remove(Flags::FAKE_PRIMARY_CLICKED);
    }
    found
}

#[cfg(test)]
mod tests;
