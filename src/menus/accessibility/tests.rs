// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::menus::{
    CascadingListPopup, DropdownEntry, DropdownItem, DropdownPopup, IconDropdownMenu,
    context_menu_requested, take_window_popup,
};
use egui::{
    CentralPanel, Event, Frame, Pos2, RawInput,
    accesskit::{ActionRequest, NodeId, Toggled, TreeUpdate},
    vec2,
};

fn context() -> Context {
    let ctx = Context::default();
    ctx.enable_accesskit();
    ctx.style_mut(|s| s.animation_time = 0.);
    ctx
}

fn frame<R>(
    ctx: &Context,
    events: Vec<Event>,
    mut draw: impl FnMut(&mut Ui) -> R,
) -> (TreeUpdate, R) {
    let mut result = None;
    let output = ctx.run(
        RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(680., 480.))),
            events,
            ..Default::default()
        },
        |ctx| {
            result = Some(
                CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, &mut draw)
                    .inner,
            );
        },
    );
    (
        output.platform_output.accesskit_update.unwrap(),
        result.unwrap(),
    )
}

fn action(target: NodeId, action: Action) -> Event {
    Event::AccessKitActionRequest(ActionRequest {
        target,
        action,
        data: None,
    })
}

fn node(tree: &TreeUpdate, id: NodeId) -> &Node {
    &tree.nodes.iter().find(|(key, _)| *key == id).unwrap().1
}

fn menus(tree: &TreeUpdate) -> impl Iterator<Item = &(NodeId, Node)> {
    tree.nodes
        .iter()
        .filter(|(_, n)| n.role() == Role::Menu && !n.is_hidden())
}

fn only_menu(tree: &TreeUpdate) -> &Node {
    let mut active = menus(tree);
    let menu = &active.next().expect("missing menu").1;
    assert!(active.next().is_none(), "overlapping active menus");
    assert!(menu.bounds().is_some() && menu.clips_children());
    menu
}

#[test]
fn accesskit_menu_routes_click_by_id_independently_of_keyboard_focus() {
    let ctx = context();
    let parent = Id::new("dialog");
    let run = |enabled, events| {
        frame(&ctx, events, |ui| {
            let _ = ctx.accesskit_node_builder(parent, |node| node.set_role(Role::Dialog));
            ctx.with_accessibility_parent(parent, || {
                let locked = [DropdownItem::new("Locked")];
                let rows = [
                    DropdownItem::new("Copy").summary("Text"),
                    DropdownItem::new("Paste").selected(true),
                ];
                let groups = [
                    DropdownEntry::new(&locked).enabled(false),
                    DropdownEntry::new(&[]),
                    DropdownEntry::new(&rows),
                ];
                IconDropdownMenu::new(crate::Symbol::More, &groups)
                    .enabled(enabled)
                    .collapse_on_selection(true)
                    .content_description("Edit")
                    .show(ui)
            })
        })
    };
    let (closed, initial) = run(true, vec![]);
    let trigger = NodeId(initial.response.id.value());
    let launcher = node(&closed, trigger);
    assert_eq!(launcher.role(), Role::Button);
    assert_eq!(launcher.has_popup(), Some(HasPopup::Menu));
    assert_eq!(launcher.is_expanded(), Some(false));
    assert!(launcher.supports_action(Action::Click));
    assert!(!closed.nodes.iter().any(|(_, n)| n.role() == Role::Menu));
    let (tree, disabled) = run(false, vec![action(trigger, Action::Click)]);
    assert!(!disabled.expanded);
    assert!(node(&tree, trigger).is_disabled());
    assert!(!node(&tree, trigger).supports_action(Action::Click));
    assert!(!node(&tree, trigger).supports_action(Action::Focus));

    assert!(run(true, vec![action(trigger, Action::Click)]).1.expanded);
    let (tree, open) = run(true, vec![]);
    assert!(open.expanded && open.activated.is_none());
    assert_eq!(node(&tree, trigger).is_expanded(), Some(true));
    let root = menus(&tree).next().unwrap().0;
    assert!(
        node(&tree, NodeId(parent.value()))
            .children()
            .contains(&root)
    );
    let menu = only_menu(&tree);
    assert_eq!(menu.label(), Some("Edit"));
    let [locked, copy, paste] = <[NodeId; 3]>::try_from(menu.children()).unwrap();
    assert_eq!(tree.focus, paste);
    assert_eq!(node(&tree, copy).label(), Some("Copy, Text"));
    assert_eq!(node(&tree, copy).role(), Role::MenuItemRadio);
    assert_eq!(node(&tree, copy).toggled(), Some(Toggled::False));
    assert_eq!(node(&tree, paste).toggled(), Some(Toggled::True));
    for kind in [Action::Click, Action::Focus] {
        assert!(!node(&tree, locked).supports_action(kind));
        assert!(node(&tree, copy).supports_action(kind));
    }
    let (tree, unchanged) = run(
        true,
        vec![action(locked, Action::Focus), action(locked, Action::Click)],
    );
    assert!(unchanged.expanded && unchanged.activated.is_none());
    assert_eq!(tree.focus, paste);
    let (tree, moved) = run(true, vec![action(copy, Action::Focus)]);
    assert!(moved.expanded && moved.activated.is_none());
    assert_eq!(tree.focus, copy);
    let (tree, picked) = run(true, vec![action(paste, Action::Click)]);
    assert_eq!(picked.activated, Some((2, 1)));
    assert!(!picked.expanded);
    assert_eq!(tree.focus, trigger);
    assert_eq!(node(&tree, trigger).is_expanded(), Some(false));
    assert!(menus(&tree).next().is_none());
    let (tree, stale) = run(true, vec![action(copy, Action::Click)]);
    assert!(stale.activated.is_none() && !stale.expanded);
    assert!(!tree.nodes.iter().any(|(id, _)| *id == copy));
}

#[test]
fn accesskit_context_menu_preserves_primary_click_and_controlled_dismissal() {
    let ctx = context();
    let mut visible = false;
    let mut run = |events| {
        frame(&ctx, events, |ui| {
            let anchor = ui.button("Document");
            if context_menu_requested(&anchor) {
                visible = true;
            }
            let items = [DropdownItem::new("Rename")];
            let entries = [DropdownEntry::new(&items)];
            DropdownPopup::new(&anchor, &entries)
                .window(true)
                .visible(visible)
                .on_dismiss_request(|| visible = false)
                .show(ui)
        })
    };
    let (tree, output) = run(vec![]);
    let id = NodeId(output.response.id.value());
    assert!(node(&tree, id).supports_action(Action::ShowContextMenu));
    assert!(node(&tree, id).supports_action(Action::Click));
    let (_, primary) = run(vec![action(id, Action::Click)]);
    assert!(primary.response.clicked() && !primary.expanded);
    let (_, secondary) = run(vec![action(id, Action::ShowContextMenu)]);
    assert!(!secondary.response.clicked() && secondary.expanded);
    let (tree, _) = run(vec![]);
    assert!(take_window_popup(&ctx));
    let rename = only_menu(&tree).children()[0];
    let (_, picked) = run(vec![action(rename, Action::Click)]);
    assert_eq!(picked.activated, Some((0, 0)));
    let (tree, closed) = run(vec![]);
    assert!(!closed.expanded && !take_window_popup(&ctx));
    assert!(menus(&tree).next().is_none());
    assert_eq!(tree.focus, id);
}

#[test]
fn accesskit_cascade_exposes_only_the_active_panel_and_routes_back() {
    let ctx = context();
    let run = |events| {
        frame(&ctx, events, |ui| {
            let anchor = ui.button("Actions");
            let sort = [DropdownItem::new("Name"), DropdownItem::new("Date")];
            let rows = [DropdownItem::new("Sort").children(&sort)];
            let entries = [DropdownEntry::new(&rows)];
            CascadingListPopup::new(&anchor, &entries).show(ui)
        })
    };
    let (tree, closed) = run(vec![]);
    let trigger = NodeId(closed.response.id.value());
    assert_eq!(node(&tree, trigger).is_expanded(), Some(false));
    run(vec![action(trigger, Action::Click)]);
    let (tree, _) = run(vec![]);
    let sort = only_menu(&tree).children()[0];
    assert_eq!(node(&tree, sort).role(), Role::MenuItem);
    assert_eq!(node(&tree, sort).toggled(), None);
    assert_eq!(node(&tree, sort).has_popup(), Some(HasPopup::Menu));
    let (tree, opened) = run(vec![action(sort, Action::Click)]);
    assert_eq!(opened.submenu, Some((0, 0)));
    assert_eq!(node(&tree, sort).is_expanded(), Some(true));
    assert_eq!(only_menu(&tree).label(), Some("Sort"));
    let [header, name, date] = <[NodeId; 3]>::try_from(only_menu(&tree).children()).unwrap();
    assert_eq!(tree.focus, name);
    assert_eq!(node(&tree, header).role(), Role::MenuItem);
    assert_eq!(node(&tree, header).toggled(), None);
    let (tree, back) = run(vec![action(header, Action::Click)]);
    assert!(back.expanded && back.submenu.is_none() && back.activated.is_none());
    assert_eq!(only_menu(&tree).children(), &[sort]);
    assert_eq!(tree.focus, sort);
    run(vec![action(sort, Action::Click)]);
    let (tree, chosen) = run(vec![action(date, Action::Click)]);
    assert_eq!(chosen.activated, Some((0, 0, Some(1))));
    assert!(!chosen.expanded);
    assert_eq!(tree.focus, trigger);
    assert!(menus(&tree).next().is_none());
}
