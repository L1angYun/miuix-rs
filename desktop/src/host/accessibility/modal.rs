// SPDX-License-Identifier: GPL-3.0-only
//! Select the live modal subtree from the final egui pass. TreeUpdate.nodes
//! is unordered. Only the child lists and egui's top layer encode order.

use super::{HashMap, HashSet, Node, NodeId, Role, TreeUpdate};
use egui::accesskit::Affine;

fn dialog(node: &Node) -> bool {
    matches!(node.role(), Role::Dialog | Role::AlertDialog) && node.is_modal()
}

/// Return a focus fallback inside the new scope. A hidden menu marker during
/// exit intentionally leaves only the window until the owner is presented.
pub(super) fn isolate(
    tree: &mut TreeUpdate,
    indices: &HashMap<NodeId, usize>,
    root: NodeId,
    top: Option<NodeId>,
    popup: bool,
) -> Option<NodeId> {
    if !tree
        .nodes
        .iter()
        .any(|(_, node)| dialog(node) || (popup && node.role() == Role::Menu))
    {
        return None;
    }

    let mut modal = None;
    let mut menus = Vec::new();
    let mut visited = HashSet::from([root]);
    let mut stack = vec![(root, Affine::IDENTITY, false)];
    while let Some((id, mut inherited, mut in_menu)) = stack.pop() {
        let node = &tree.nodes[indices[&id]].1;
        if id != root {
            if node.is_hidden() {
                continue;
            }
            if dialog(node) {
                modal = Some((id, inherited));
                if top == Some(id) {
                    break;
                }
            }
            if popup && !in_menu && node.role() == Role::Menu {
                menus.push((id, inherited));
                in_menu = true;
            }
            if let Some(transform) = node.transform() {
                inherited *= *transform;
            }
        }
        for &child in node.children().iter().rev() {
            if indices.contains_key(&child) && visited.insert(child) {
                stack.push((child, inherited, in_menu));
            }
        }
    }

    if let Some(modal) = modal {
        menus.clear();
        menus.push(modal);
    } else if !popup {
        return None;
    }
    // The window retains egui's device scale. Preserve any transforms from
    // omitted ancestors without exposing those ancestors' labels or actions.
    let mut roots = Vec::with_capacity(menus.len());
    for (id, inherited) in menus {
        if inherited != Affine::IDENTITY {
            let node = &mut tree.nodes[indices[&id]].1;
            let current = node.transform().copied().unwrap_or(Affine::IDENTITY);
            node.set_transform(inherited * current);
        }
        roots.push(id);
    }
    let fallback = roots.last().copied().unwrap_or(root);
    tree.nodes[indices[&root]].1.set_children(roots);
    Some(fallback)
}

/// consumer 0.28 dereferences relations such as controls() by ID. References
/// to discarded background elements must not survive the subtree cut.
pub(super) fn strip_external_references(node: &mut Node, ids: &HashSet<NodeId>) {
    macro_rules! many {
        ($get:ident, $set:ident) => {
            if node.$get().iter().any(|id| !ids.contains(id)) {
                let kept = node
                    .$get()
                    .iter()
                    .copied()
                    .filter(|id| ids.contains(id))
                    .collect::<Vec<_>>();
                node.$set(kept);
            }
        };
    }
    many!(controls, set_controls);
    many!(details, set_details);
    many!(described_by, set_described_by);
    many!(flow_to, set_flow_to);
    many!(labelled_by, set_labelled_by);
    many!(owns, set_owns);
    many!(radio_group, set_radio_group);
    macro_rules! one {
        ($get:ident, $clear:ident) => {
            if node.$get().is_some_and(|id| !ids.contains(&id)) {
                node.$clear();
            }
        };
    }
    one!(active_descendant, clear_active_descendant);
    one!(error_message, clear_error_message);
    one!(in_page_link_target, clear_in_page_link_target);
    one!(member_of, clear_member_of);
    one!(next_on_line, clear_next_on_line);
    one!(previous_on_line, clear_previous_on_line);
    one!(popup_for, clear_popup_for);
    if node
        .text_selection()
        .is_some_and(|s| !ids.contains(&s.anchor.node) || !ids.contains(&s.focus.node))
    {
        node.clear_text_selection();
    }
}

/// A simple reorder does not detach a child. Only a different parent for
/// the exact same ID requires resetting an already submitted native tree.
pub(super) fn reparented(previous: &mut HashMap<NodeId, NodeId>, tree: &TreeUpdate) -> bool {
    let mut current = HashMap::with_capacity(tree.nodes.len());
    let mut changed = false;
    for (id, node) in &tree.nodes {
        for &child in node.children() {
            changed |= previous.get(&child).is_some_and(|old| old != id);
            current.insert(child, *id);
        }
    }
    *previous = current;
    changed
}
