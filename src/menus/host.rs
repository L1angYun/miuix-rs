// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from Scaffold.kt and MiuixPopupUtils.kt (Apache-2.0).

//! egui tracks just one open popup per viewport. Keep the newest one in
//! that slot for back handling, while independent Scaffold hosts stay live.

use egui::{Context, Id, LayerId, Order, Popup, Pos2, Rect, Vec2};

type Locals = Vec<(Id, u64)>;

fn registry(ctx: &Context) -> Id {
    Id::new(("miuix.local.popups", ctx.viewport_id()))
}

// A committed Back can restore another host before its layout, including
// in a sizing pass. Do not apply the same preview to that host as well.
pub(crate) fn claim_preview(ctx: &Context, layer: LayerId, progress: f32) -> f32 {
    let frame = crate::dismiss::OverlayClock::frame(ctx);
    let key = Id::new(("miuix.popup.preview", ctx.viewport_id()));
    if let Some((seen, owner)) = ctx.data(|d| d.get_temp::<Option<(u64, LayerId)>>(key).flatten())
        && seen == frame
    {
        return if owner == layer { progress } else { 0. };
    }
    // A recreated viewport can reuse both its ID and the frame counter.
    crate::list_popup::store_popup_state(ctx, key, Some((frame, layer)), [None; 2]);
    progress
}

#[derive(Clone, Copy)]
pub(crate) struct Host {
    pub id: Id,
    pub layer: LayerId,
    pub bounds: Rect,
    pub window: bool,
    local: bool,
}

impl Host {
    pub fn new(ctx: &Context, id: Id, bounds: Rect, window: bool) -> Self {
        Self {
            id,
            // Popup memory is local to each viewport, but egui's transform
            // table is shared. Keep the owner's logical id for Popup::open_id.
            layer: LayerId::new(Order::Foreground, crate::list_popup::viewport_key(ctx, id)),
            bounds,
            window,
            local: !window && bounds != ctx.screen_rect(),
        }
    }

    // Custom layouts may stack even when they share the root scaffold.
    pub fn stacked(mut self) -> Self {
        self.local = true;
        self
    }

    pub fn is_open(self, ctx: &Context) -> bool {
        if Popup::is_id_open(ctx, self.id) {
            return true;
        }
        if !self.local || !Popup::is_any_open(ctx) {
            return false;
        }
        let pass = ctx.cumulative_pass_nr();
        let key = registry(ctx);
        ctx.data(|d| {
            d.get_temp::<Locals>(key).is_some_and(|stack| {
                stack
                    .iter()
                    .any(|&(id, seen)| id == self.id && pass.wrapping_sub(seen) <= 1)
            })
        })
    }

    pub fn keep_open(self, ctx: &Context) {
        let current = Popup::is_id_open(ctx, self.id);
        if self.local {
            let pass = ctx.cumulative_pass_nr();
            let key = registry(ctx);
            ctx.data_mut(|d| {
                let stack = d.get_temp_mut_or_default::<Locals>(key);
                stack.retain(|&(_, seen)| pass.wrapping_sub(seen) <= 1);
                if current && stack.last().is_none_or(|&(id, _)| id != self.id) {
                    stack.retain(|&(id, _)| id != self.id);
                    stack.push((self.id, pass));
                } else if let Some((_, seen)) = stack.iter_mut().find(|(id, _)| *id == self.id) {
                    *seen = pass;
                }
            });
            // Drop the history with its viewport, even if there was no final close.
            crate::list_popup::store_popup_with_input::<Locals>(ctx, key, None, [None; 2], None);
        }
        if current {
            Popup::open_id(ctx, self.id);
        }
    }

    pub fn close(self, ctx: &Context) {
        let current = Popup::is_id_open(ctx, self.id);
        let pass = ctx.cumulative_pass_nr();
        let key = registry(ctx);
        let previous = ctx.data_mut(|d| {
            let mut stack = d.remove_temp::<Locals>(key)?;
            stack.retain(|&(id, seen)| id != self.id && pass.wrapping_sub(seen) <= 1);
            let &(previous, _) = stack.last()?;
            d.insert_temp(key, stack);
            Some(previous)
        });
        if current {
            Popup::close_id(ctx, self.id);
            if let Some(previous) = previous {
                Popup::open_id(ctx, previous);
            }
        }
    }

    // The owner can move focus to another control while accepting dismissal,
    // for example a rename field opened by a menu command. Only hand back
    // focus that still belongs to the closing popup, or is now vacant.
    pub fn release_focus(self, anchor: &egui::Response, input: Option<LayerId>, restore: bool) {
        let ctx = &anchor.ctx;
        if let Some(focused) = ctx.memory(|m| m.focused()) {
            if !ctx
                .read_response(focused)
                .is_some_and(|r| r.layer_id == self.layer || Some(r.layer_id) == input)
            {
                return;
            }
            ctx.memory_mut(|m| m.surrender_focus(focused));
        }
        if restore && anchor.sense.is_focusable() && !Popup::is_any_open(ctx) {
            anchor.request_focus();
        }
    }

    pub fn takes_back(self, ctx: &Context) -> bool {
        Popup::is_id_open(ctx, self.id) && ctx.memory(|m| m.allows_interaction(self.layer))
    }

    pub fn preview(self, ctx: &Context, progress: f32, opening: bool) -> f32 {
        if progress > 0. && (self.takes_back(ctx) || (opening && !Popup::is_any_open(ctx))) {
            claim_preview(ctx, self.layer, progress)
        } else {
            0.
        }
    }

    // Use the layer that actually received the tap, even if the upper
    // popup was just dismissed earlier in this same pass.
    pub fn tap(self, ctx: &Context) -> Option<Pos2> {
        self.tap_on(ctx, None)
    }

    pub(super) fn tap_on(self, ctx: &Context, input: Option<LayerId>) -> Option<Pos2> {
        let pos = ctx.input(|i| {
            // The side button pops a submenu on press. Its release can
            // arrive a frame later over the newly exposed parent scrim.
            (i.pointer.any_click() && !i.pointer.button_clicked(egui::PointerButton::Extra1))
                .then(|| i.pointer.interact_pos())
                .flatten()
        })?;
        if !self.bounds.contains(pos) {
            return None;
        }
        let target = ctx
            .interaction_snapshot(|i| i.clicked)
            .and_then(|id| ctx.read_response(id));
        let owns = match target {
            Some(hit) => hit.layer_id == self.layer || input == Some(hit.layer_id),
            None => self.takes_back(ctx),
        };
        owns.then_some(pos)
    }

    // Let the menu scroll first, then consume the remainder over its host.
    // An adjacent Scaffold must still be able to scroll its own content.
    pub fn consume_scroll(self, ctx: &Context) {
        let Some(pos) = ctx.input(|i| {
            i.pointer
                .hover_pos()
                .filter(|_| i.smooth_scroll_delta != Vec2::ZERO)
        }) else {
            return;
        };
        if self.bounds.contains(pos)
            && !ctx
                .layer_id_at(pos)
                .is_some_and(|layer| layer.order >= Order::Foreground && layer != self.layer)
        {
            ctx.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
        }
    }
}

#[cfg(test)]
mod tests;
