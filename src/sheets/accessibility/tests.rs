// Copyright 2027, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::GlassBottomSheet;
use egui::{
    Event, PointerButton, RawInput,
    accesskit::{ActionRequest, Node, NodeId, TreeUpdate},
    pos2, vec2,
};

fn draw(ctx: &Context, events: Vec<Event>, mut show: impl FnMut()) -> Option<TreeUpdate> {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(4., 6.), vec2(420., 720.))),
        events,
        ..Default::default()
    };
    ctx.run(input, |_| show()).platform_output.accesskit_update
}

fn node(tree: &TreeUpdate, id: Id) -> &Node {
    &tree
        .nodes
        .iter()
        .find(|(key, _)| key.0 == id.value())
        .expect("node")
        .1
}

fn request(target: Id, action: Action) -> Event {
    Event::AccessKitActionRequest(ActionRequest {
        action,
        target: NodeId(target.value()),
        data: None,
    })
}

#[test]
fn both_sheet_styles_group_the_title_handle_and_body_and_close_once() {
    for glass in [false, true] {
        let ctx = Context::default();
        ctx.enable_accesskit();
        ctx.style_mut(|s| s.animation_time = 0.);
        let panel = if glass {
            BottomSheet::new(("glass", "account")).id
        } else {
            BottomSheet::new("account").id
        };
        let handle = panel.with("handle");
        let mut open = true;
        let mut frame = |events| {
            let mut dismissed = 0;
            let tree = draw(&ctx, events, || {
                let body = |ui: &mut Ui| ui.button("Done").id;
                let response = if glass {
                    GlassBottomSheet::new("account")
                        .title("Account")
                        .show(&ctx, &mut open, body)
                } else {
                    BottomSheet::new("account")
                        .window(true)
                        .title("Account")
                        .show(&ctx, &mut open, body)
                };
                dismissed += usize::from(response.dismiss_requested);
            })
            .unwrap();
            (tree, dismissed)
        };
        frame(vec![]);
        let (tree, _) = frame(vec![]);
        let dialog = node(&tree, panel);
        assert_eq!(dialog.role(), Role::Dialog);
        assert_eq!(dialog.label(), Some("Account"));
        assert!(dialog.is_modal() && !dialog.is_disabled());
        assert!(dialog.children().contains(&NodeId(handle.value())));
        assert!(
            tree.nodes
                .iter()
                .any(|(id, child)| child.label() == Some("Done") && dialog.children().contains(id))
        );
        let button = node(&tree, handle);
        assert_eq!(button.role(), Role::Button);
        assert_eq!(button.label(), Some("Dismiss"));
        assert!(button.supports_action(Action::Click) && button.supports_action(Action::Collapse));
        assert!(button.supports_action(Action::Focus) && !button.supports_action(Action::Expand));
        assert!(button.is_expanded().is_none(), "preserve UIA Invoke");
        let rect = ctx.read_response(handle).unwrap().interact_rect;
        assert_eq!(button.bounds(), Some(bounds(rect)));
        assert!(dialog.bounds().unwrap().y0 <= bounds(rect).y0);
        let (focused, dismissed) = frame(vec![request(handle, Action::Focus)]);
        assert_eq!(focused.focus, NodeId(handle.value()));
        assert_eq!(dismissed, 0);
        let close = if glass {
            Action::Click
        } else {
            Action::Collapse
        };
        let (exit, dismissed) = frame(vec![request(handle, close), request(handle, close)]);
        assert_eq!(dismissed, 1);
        assert!(node(&exit, panel).is_disabled());
        assert!(!node(&exit, handle).supports_action(Action::Click));
        let (gone, dismissed) = frame(vec![request(handle, Action::Click)]);
        assert_eq!(dismissed, 0);
        assert!(gone.nodes.iter().all(|(id, _)| id.0 != panel.value()));
        assert!(!open);
    }
}

#[test]
fn a_pulled_handle_can_be_expanded_without_dismissing_or_consuming_a_tap() {
    let ctx = Context::default();
    ctx.enable_accesskit();
    ctx.style_mut(|s| s.animation_time = 0.);
    let panel = BottomSheet::new("pull").id;
    let handle = panel.with("handle");
    let mut open = true;
    let drawn = std::cell::Cell::new(None);
    let mut frame = |events| {
        let tree = draw(&ctx, events, || {
            let sheet = BottomSheet::new("pull").show(&ctx, &mut open, |ui| ui.add_space(200.));
            assert!(!sheet.dismiss_requested);
            // egui only reflects a widget's current rect while the frame is
            // still being built; after Context::run this pass has been swapped out.
            drawn.set(
                ctx.read_response(handle)
                    .map(|response| response.rect.center()),
            );
        });
        tree.unwrap()
    };
    frame(vec![]);
    frame(vec![]);
    let start = drawn.get().unwrap();
    let press = |pressed| Event::PointerButton {
        pos: start,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    frame(vec![Event::PointerMoved(start), press(true)]);
    frame(vec![press(false)]);
    frame(vec![press(true)]);
    let moved = frame(vec![Event::PointerMoved(start + vec2(0., 60.))]);
    let grip = node(&moved, handle);
    assert_eq!(grip.label(), Some("Expand"));
    assert!(grip.supports_action(Action::Expand) && !grip.supports_action(Action::Collapse));
    frame(vec![request(handle, Action::Expand)]);
    assert_ne!(ctx.dragged_id(), Some(handle));
    let settled = frame(vec![press(false), request(handle, Action::Click)]);
    assert_eq!(node(&settled, handle).label(), Some("Dismiss"));
    assert_eq!(drawn.get(), Some(start));
    assert!(open);
}

#[test]
fn locked_obscured_and_inactive_handles_ignore_dismissal() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let panel = BottomSheet::new("locked").id;
    let id = panel.with("handle");
    let mut open = true;
    let mut frame = |allow, popup| {
        draw(&ctx, vec![request(id, Action::Click)], || {
            let sheet =
                BottomSheet::new("locked")
                    .allow_dismiss(allow)
                    .show(&ctx, &mut open, |ui| {
                        ui.add_space(100.);
                        if popup {
                            Popup::open_id(&ctx, Id::new("child"));
                        }
                    });
            assert!(!sheet.dismiss_requested);
        })
    };
    assert!(frame(true, false).is_none());
    assert!(!ctx.read_response(id).unwrap().sense.is_focusable());
    ctx.enable_accesskit();
    for (allow, popup) in [(false, false), (true, true)] {
        let tree = frame(allow, popup).unwrap();
        assert_eq!(node(&tree, panel).label(), Some("Bottom sheet"));
        let grip = node(&tree, id);
        assert!(grip.is_disabled());
        assert!(!grip.supports_action(Action::Click));
        assert!(!grip.supports_action(Action::Focus));
    }
    assert!(open);
}

#[test]
fn a_scaffold_sheet_keeps_the_sibling_accessible_during_exit() {
    let ctx = Context::default();
    ctx.enable_accesskit();
    ctx.style_mut(|s| s.animation_time = 0.);
    let frame = |mut open| {
        draw(&ctx, vec![], || {
            egui::CentralPanel::default().show(&ctx, |ui| {
                let _ = ui.button("Sibling");
                crate::Scaffold::new().show(ui, |owner| {
                    GlassBottomSheet::new("pane")
                        .render_in_root_scaffold(false)
                        .show_in_ui(owner, &mut open, |ui| ui.add_space(120.));
                });
            });
        })
        .unwrap()
    };
    frame(true);
    frame(true);
    ctx.style_mut(|s| s.animation_time = 0.2);
    let exit = frame(false);
    let root = node(&exit, egui::accesskit_root_id());
    let (_, dialog) = exit
        .nodes
        .iter()
        .find(|(_, n)| n.role() == Role::Dialog)
        .unwrap();
    assert!(!dialog.is_modal() && dialog.is_disabled());
    assert!(
        exit.nodes
            .iter()
            .any(|(id, n)| n.label() == Some("Sibling") && root.children().contains(id))
    );
    assert!(
        exit.nodes
            .iter()
            .any(|(id, n)| n.is_hidden() && dialog.children().contains(id))
    );
}
