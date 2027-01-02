// SPDX-License-Identifier: GPL-3.0-only
// DialogContentLayout.kt exposes the outside tap as an onClick named "Dismiss".

use super::{Context, Dialog, Id, LayerId, ModalResponse, Popup, Rect};
use egui::{
    ViewportId,
    accesskit::{self, Action, NodeId, Role},
    accesskit_root_id,
};
use std::sync::Arc;

#[cfg(test)]
mod tests;

/// A viewport modal must remain reachable even when its owner (including
/// another dialog) is hidden. A pane leaves sibling scaffolds accessible.
pub(crate) fn with_modal_parent<R>(
    ctx: &Context,
    layer: LayerId,
    modal: bool,
    content: impl FnOnce() -> R,
) -> R {
    let root = accesskit_root_id();
    if ctx.accesskit_node_builder(root, |_| ()).is_none() {
        return content();
    }
    let create = || {
        ctx.accesskit_node_builder(layer.id, |node| {
            node.set_role(Role::Dialog);
            if modal {
                node.set_modal();
            }
        });
    };
    if modal {
        ctx.with_accessibility_parent(root, create);
        Modals::register(ctx, layer);
    } else {
        create();
    }
    ctx.with_accessibility_parent(layer.id, content)
}

// AccessKit requires the tree to remain connected. Move obscured siblings
// under a hidden group instead of dropping edges to live nodes.
fn hide_children_except(ctx: &Context, parent: Id, keep: Option<Id>) {
    let keep = keep.map(|id| NodeId(id.value()));
    let group = parent.with("miuix.hidden");
    let Some(hidden) = ctx.accesskit_node_builder(parent, |node| {
        if node.children().contains(&NodeId(group.value()))
            || keep.is_some_and(|id| !node.children().contains(&id))
        {
            return Vec::new();
        }
        let mut children = node.children().to_vec();
        children.retain(|child| Some(*child) != keep);
        if !children.is_empty() {
            if let Some(id) = keep {
                // `push_child` after `clear_children` leaves an empty vector in
                // accesskit 0.19; replacing the whole property keeps the edge.
                node.set_children([id]);
            } else {
                node.clear_children();
            }
        }
        children
    }) else {
        return;
    };
    if !hidden.is_empty() {
        ctx.with_accessibility_parent(parent, || {
            ctx.accesskit_node_builder(group, |node| {
                node.set_role(Role::Group);
                node.set_hidden();
                node.set_children(hidden);
            });
        });
        // `accesskit_node_builder` only links a new node through
        // `push_child`, which cannot revive a cleared children property in
        // accesskit 0.19. Link the group explicitly after creating it.
        ctx.accesskit_node_builder(parent, |node| {
            if let Some(id) = keep {
                node.set_children([id, NodeId(group.value())]);
            } else {
                node.set_children([NodeId(group.value())]);
            }
        });
    }
}

type Pending = egui::mutex::Mutex<Vec<(ViewportId, LayerId)>>;

#[derive(Default)]
struct Modals(Option<Arc<Pending>>);

// An end-of-pass hook belongs to the Context, not a clone of its Memory.
impl Clone for Modals {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl Modals {
    fn register(ctx: &Context, layer: LayerId) {
        let (queue, install) = ctx.data_mut(|data| {
            let slot = &mut data.get_temp_mut_or_default::<Self>(Id::NULL).0;
            let first = slot.is_none();
            (slot.get_or_insert_default().clone(), first)
        });
        let viewport = ctx.viewport_id();
        queue.lock().push((viewport, layer));
        if install {
            ctx.on_end_pass(
                "miuix::dialog::accessibility",
                Arc::new(move |ctx| Self::finish(ctx, &queue)),
            );
        }
    }

    fn finish(ctx: &Context, queue: &Pending) {
        if queue.lock().is_empty() {
            return;
        }
        // Siblings may be emitted after the panel. This pass's layer order
        // includes opening and closing panels, unlike top_modal_layer().
        let viewport = ctx.viewport_id();
        let layers = {
            let mut queue = queue.lock();
            let mut layers = Vec::new();
            queue.retain(|&(owner, layer)| {
                if viewport == owner {
                    layers.push(layer);
                }
                viewport != owner
            });
            layers
        };
        let top = ctx.memory(|memory| memory.layer_ids().filter(|l| layers.contains(l)).last());
        if let Some(layer) = top.or_else(|| layers.last().copied()) {
            hide_children_except(ctx, accesskit_root_id(), Some(layer.id));
        }
    }
}

// A synchronous close may happen after live widgets have been emitted.
// Keep the input barrier while the last picture exits without actions.
pub(crate) fn retire_modal(ctx: &Context, id: Id) {
    ctx.accesskit_node_builder(id, |node| node.set_disabled());
    hide_children_except(ctx, id, None);
}

fn bounds(rect: Rect) -> accesskit::Rect {
    accesskit::Rect {
        x0: rect.min.x.into(),
        y0: rect.min.y.into(),
        x1: rect.max.x.into(),
        y1: rect.max.y.into(),
    }
}

impl Dialog<'_> {
    pub(super) fn describe_dialog(&self, ctx: &Context, rect: Rect) -> bool {
        ctx.accesskit_node_builder(self.id, |node| {
            node.set_bounds(bounds(rect));
            let summary = self.summary.filter(|s| !s.is_empty());
            if !self.title.is_empty() {
                node.set_label(self.title);
                if let Some(summary) = summary {
                    node.set_description(summary);
                }
            } else if let Some(summary) = summary {
                node.set_label(summary);
            }
        })
        .is_some()
    }

    pub(super) fn describe_panel<R>(
        &self,
        ctx: &Context,
        mut modal: ModalResponse<R>,
    ) -> ModalResponse<R> {
        let panel = modal.response.rect;
        if !self.describe_dialog(ctx, panel)
            || !self.dismissible
            || modal.any_popup_open
            || Popup::is_any_open(ctx)
        {
            return modal;
        }
        // A full-screen button over the panel would win UIA hit tests over
        // its own contents. Use the exposed area above the panel instead.
        let mut scrim = modal.backdrop_response.rect;
        scrim.max.y = scrim.max.y.min(panel.top());
        let dismiss = self.id.with("miuix.dismiss");
        ctx.accesskit_node_builder(dismiss, |node| {
            node.set_role(Role::Button);
            node.set_label("Dismiss");
            node.add_action(Action::Click);
            if scrim.is_positive() {
                node.set_bounds(bounds(scrim));
            }
        });
        if modal.is_top_modal
            && ctx.input(|input| {
                input
                    .accesskit_action_requests(dismiss, Action::Click)
                    .any(|request| request.data.is_none())
            })
        {
            modal.response.set_close();
        }
        modal
    }
}

// Picture::paint transforms the recording, not the Area's input layer.
// Its zoom changes the panel outline but must not move the live targets.
// A nested menu is a semantic child with its own layer-to-window transform.
pub(super) fn painted_bounds(ctx: &Context, id: Id, visible: Rect) {
    ctx.accesskit_node_builder(id, |node| node.set_bounds(bounds(visible)));
}
