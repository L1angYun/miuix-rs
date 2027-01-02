// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use egui::{
    Context, Id, Popup, Response, Ui,
    accesskit::{Action, Affine, HasPopup, Node, Rect, Role},
};

// egui 0.32.3 adds actions from Sense even when the Ui is disabled.
pub(super) fn restrict_actions(node: &mut Node) {
    if node.is_disabled() {
        node.remove_action(Action::Click);
        node.remove_action(Action::Focus);
    }
}

pub(super) fn context_request(anchor: &Response) -> bool {
    let _ = anchor.ctx.accesskit_node_builder(anchor.id, |node| {
        node.set_has_popup(HasPopup::Menu);
        node.add_action(Action::ShowContextMenu);
    });
    anchor
        .ctx
        .input(|i| i.has_accesskit_action_request(anchor.id, Action::ShowContextMenu))
}

fn menu_id(id: Id) -> Id {
    id.with("miuix.accesskit.menu")
}

pub(super) fn trigger(anchor: &Response, controlled: bool, expanded: bool, submenu: Option<Id>) {
    // An arbitrary controlled anchor can have an unrelated primary action.
    // Only attach menu state to actual triggers or explicit context anchors.
    let ctx = &anchor.ctx;
    if anchor.sense.is_focusable() {
        let _ = ctx.accesskit_node_builder(anchor.id, |node| {
            restrict_actions(node);
            if !controlled || node.supports_action(Action::ShowContextMenu) {
                node.set_has_popup(HasPopup::Menu);
                node.set_expanded(expanded);
            }
        });
    }
    if !expanded || (!anchor.sense.is_focusable() && submenu.is_none()) {
        return;
    }
    // The native popup host may expose only the menu subtree, without the
    // launcher. Copy the name of the immediate trigger to the active panel.
    let label = ctx.accesskit_node_builder(submenu.unwrap_or(anchor.id), |node| {
        if submenu.is_some() {
            node.set_expanded(true);
        }
        node.label().map(str::to_owned)
    });
    if let Some(Some(label)) = label {
        let id = Popup::default_response_id(anchor);
        let active = if submenu.is_some() {
            id.with("children")
        } else {
            id
        };
        let _ = ctx.accesskit_node_builder(menu_id(active), |node| node.set_label(label));
    }
}

// A sizing pass, an inactive cascade panel and a frozen exit may still draw
// a picture. Never expose those drawings as actionable live menus.
pub(super) fn hide(ctx: &Context, id: Id) {
    let _ = ctx.accesskit_node_builder(menu_id(id), |node| {
        node.set_role(Role::Menu);
        node.set_hidden();
    });
}

pub(super) fn menu<R>(ui: &mut Ui, id: Id, draw: impl FnOnce(&mut Ui) -> R) -> R {
    let ctx = ui.ctx().clone();
    let root = menu_id(id);
    // Registration fixes the parent on the first ui.interact, before
    // widget_info runs. Keep the caller's current dialog ancestor intact.
    if ctx
        .accesskit_node_builder(root, |node| node.set_role(Role::Menu))
        .is_none()
    {
        return draw(ui);
    }
    let result = ctx.with_accessibility_parent(root, || draw(ui));
    let rect = ui.min_rect().intersect(ui.clip_rect());
    if !ui.is_enabled() || ui.is_sizing_pass() || !rect.is_positive() {
        hide(&ctx, id);
        return result;
    }
    // Responses are in layer points. Apply the same reveal transform as
    // pointer input once at the menu root. egui handles pixel density above it.
    let transform = ctx
        .layer_transform_to_global(ui.layer_id())
        .unwrap_or_default();
    let s = f64::from(transform.scaling);
    let offset = transform.translation;
    let _ = ctx.accesskit_node_builder(root, |node| {
        node.set_transform(Affine::new([
            s,
            0.,
            0.,
            s,
            offset.x.into(),
            offset.y.into(),
        ]));
        node.set_bounds(Rect::new(
            rect.left().into(),
            rect.top().into(),
            rect.right().into(),
            rect.bottom().into(),
        ));
        node.set_clips_children();
    });
    result
}

#[cfg(test)]
mod tests;
