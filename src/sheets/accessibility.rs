// Copyright 2027, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// BottomSheetContentLayout.kt (Apache-2.0), scrim semantics and DragHandleArea.

use super::{BottomSheet, Phase, State};
use egui::{
    Context, Id, Key, Modifiers, Popup, Rect, Sense, Ui,
    accesskit::{self, Action, Role},
};

fn bounds(rect: Rect) -> accesskit::Rect {
    accesskit::Rect {
        x0: rect.min.x.into(),
        y0: rect.min.y.into(),
        x1: rect.max.x.into(),
        y1: rect.max.y.into(),
    }
}

pub(super) fn handle_sense(ui: &Ui, id: Id, strip: Rect, dismissible: bool) -> Sense {
    // Register under the sheet before leaving its accessibility scope. Keep
    // pointer capture drag-only: a physical tap on the handle isn't a dismissal.
    let active = ui
        .ctx()
        .accesskit_node_builder(id, |node| node.set_role(Role::Button));
    if active.is_some()
        && dismissible
        && ui.is_enabled()
        && ui.is_rect_visible(strip)
        && !Popup::is_any_open(ui.ctx())
    {
        Sense::drag()
    } else {
        Sense::DRAG
    }
}

impl BottomSheet<'_> {
    pub(super) fn accessible_dismiss(
        &self,
        ctx: &Context,
        state: &mut State,
        previous: Option<&State>,
        panel: Rect,
        available: bool,
        dismiss: bool,
    ) -> bool {
        let id = self.id.with("handle");
        let active = ctx.accesskit_node_builder(self.id, |node| {
            let title = self.title.map(str::trim).filter(|s| !s.is_empty());
            node.set_label(title.unwrap_or("Bottom sheet"));
            if panel.is_positive() {
                node.set_bounds(bounds(panel));
            }
        });
        if active.is_none() {
            return dismiss;
        }
        let Some(handle) = ctx.read_response(id) else {
            return dismiss;
        };
        let rect = handle.interact_rect.intersect(panel);
        let layer = handle.layer_id;
        let enabled = available
            && !dismiss
            && self.dismissible
            && state.phase != Phase::Closing
            && handle.enabled()
            && handle.sense.is_focusable()
            && rect.is_positive()
            && ctx.memory(|m| m.top_modal_layer().is_none_or(|top| top == layer))
            && !self.host.sheet_covered(ctx, layer);
        // A displaced sheet can be caught until it clears the viewport.
        // Its fully expanded position is the measured resting anchor.
        let density = ctx.pixels_per_point();
        let displaced = |s: &State| {
            s.phase == Phase::Fling || (s.phase == Phase::Settling && (s.y * density).round() > 0.)
        };
        let expand = displaced(state);
        let action = if expand {
            Action::Expand
        } else {
            Action::Collapse
        };
        let activate = enabled && {
            // A queued Invoke for "Expand" must not become "Dismiss" on the
            // very frame the sheet returns to its resting position.
            let unchanged = previous.is_some_and(|s| displaced(s) == expand);
            let focused = handle.has_focus();
            ctx.input_mut(|i| {
                let mut requested = false;
                i.consume_accesskit_action_requests(id, |r| {
                    let matches = r.data.is_none()
                        && ((unchanged && r.action == Action::Click) || r.action == action);
                    requested |= matches;
                    matches
                });
                requested
                    || (focused
                        && unchanged
                        && (i.consume_key(Modifiers::NONE, Key::Enter)
                            || i.consume_key(Modifiers::NONE, Key::Space)))
            })
        };
        if activate && expand {
            self.release_drag(ctx, state);
            state.begin(Phase::Settling);
            state.velocity = 0.;
            ctx.request_repaint();
        }
        let dismiss = dismiss || (activate && !expand);
        ctx.accesskit_node_builder(id, |node| {
            if rect.is_positive() {
                node.set_bounds(bounds(rect));
            } else {
                node.set_hidden();
            }
            if enabled && !dismiss {
                // accesskit_windows 0.27 implements Invoke via Click. Setting
                // expanded on the button would suppress Invoke in the consumer.
                node.set_label(if expand { "Expand" } else { "Dismiss" });
                node.add_action(action);
                node.add_action(Action::Click);
            } else {
                node.set_label("Drag handle");
                node.clear_actions();
                node.set_disabled();
            }
        });
        if dismiss || state.phase == Phase::Closing || !panel.is_positive() {
            crate::dialog::retire_modal(ctx, self.id);
        }
        dismiss
    }
}

#[cfg(test)]
mod tests;
