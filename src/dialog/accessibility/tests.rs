// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::dialog::host::Host;
use egui::{
    CentralPanel, Event, RawInput, Ui,
    accesskit::{ActionRequest, Affine, Node, TreeUpdate},
    pos2, vec2,
};

fn node(tree: &TreeUpdate, id: NodeId) -> &Node {
    &tree.nodes.iter().find(|(key, _)| *key == id).unwrap().1
}

fn visible(tree: &TreeUpdate) -> Vec<NodeId> {
    let mut all = Vec::new();
    let mut visible = Vec::new();
    let mut stack = vec![(tree.tree.as_ref().unwrap().root, false)];
    while let Some((id, hidden)) = stack.pop() {
        assert!(!all.contains(&id), "repeated parent or cycle at {id:?}");
        all.push(id);
        let current = node(tree, id);
        let hidden = hidden || current.is_hidden();
        if !hidden {
            visible.push(id);
        }
        stack.extend(current.children().iter().map(|&id| (id, hidden)));
    }
    assert_eq!(all.len(), tree.nodes.len(), "unreachable nodes");
    visible
}

fn frame(
    ctx: &Context,
    time: f64,
    click: Option<NodeId>,
    mut content: impl FnMut(&Context),
) -> TreeUpdate {
    let mut input = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(4., 8.), vec2(960., 640.))),
        time: Some(time),
        ..Default::default()
    };
    if let Some(target) = click {
        input
            .events
            .push(Event::AccessKitActionRequest(ActionRequest {
                action: Action::Click,
                target,
                data: None,
            }));
    }
    ctx.run(input, |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            ui.label("Before");
            content(ctx);
            ui.label("After");
        });
    })
    .platform_output
    .accesskit_update
    .unwrap()
}

#[test]
fn plain_and_glass_mask_siblings_and_keep_only_the_barrier_during_replay() {
    for glass in [false, true] {
        let ctx = Context::default();
        ctx.enable_accesskit();
        let id = Id::new("modal");
        let parent = NodeId(id.value());
        let mut open = true;
        let mut run = |time, dismissible, click| {
            let mut rect = None;
            let tree = frame(&ctx, time, click, |ctx| {
                let body = |ui: &mut Ui| ui.button("Confirm").id;
                let result = if glass {
                    Dialog::glass("Remove")
                        .id(id)
                        .summary("This cannot be undone")
                        .allow_dismiss(dismissible)
                        .show(ctx, &mut open, body)
                } else {
                    Dialog::new("Remove")
                        .id(id)
                        .summary("This cannot be undone")
                        .allow_dismiss(dismissible)
                        .show_open(ctx, &mut open, body)
                };
                rect = result.rect;
            });
            (tree, rect, open)
        };
        run(0., true, None);
        let (tree, rect, _) = run(0.08, true, None);
        let panel = node(&tree, parent);
        let bounds = panel
            .transform()
            .copied()
            .unwrap_or(Affine::IDENTITY)
            .transform_rect_bbox(panel.bounds().unwrap());
        let rect = rect.unwrap();
        assert!((bounds.x0 - f64::from(rect.min.x)).abs() < 0.001);
        assert!((bounds.y1 - f64::from(rect.max.y)).abs() < 0.001);

        let (tree, _, _) = run(1., true, None);
        let shown = visible(&tree);
        let panel = node(&tree, parent);
        assert!(
            node(&tree, tree.tree.as_ref().unwrap().root)
                .children()
                .contains(&parent)
        );
        assert_eq!(panel.role(), Role::Dialog);
        assert!(panel.is_modal() && shown.contains(&parent));
        assert_eq!(panel.label(), Some("Remove"));
        assert_eq!(panel.description(), Some("This cannot be undone"));
        assert!(
            panel
                .children()
                .iter()
                .any(|&id| node(&tree, id).label() == Some("Confirm"))
        );
        for text in ["Before", "After"] {
            assert!(
                tree.nodes
                    .iter()
                    .any(|(id, n)| n.value() == Some(text) && !shown.contains(id))
            );
        }
        let dismiss = *panel
            .children()
            .iter()
            .find(|&&id| node(&tree, id).label() == Some("Dismiss"))
            .unwrap();
        assert!(node(&tree, dismiss).supports_action(Action::Click));
        let (locked, _, still_open) = run(1.1, false, Some(dismiss));
        assert!(still_open && !visible(&locked).contains(&dismiss));
        let (closing, _, still_open) = run(1.2, true, Some(dismiss));
        assert!(!still_open);
        assert!(node(&closing, parent).is_disabled());
        assert_eq!(visible(&closing).len(), 2);
        let (exiting, _, _) = run(1.3, true, None);
        assert!(node(&exiting, parent).is_disabled());
        assert!(node(&exiting, parent).children().is_empty());
        assert_eq!(visible(&exiting).len(), 2);
        let (done, _, _) = run(3., true, None);
        let active = visible(&done);
        assert!(!active.contains(&parent));
        assert!(
            active
                .iter()
                .any(|&id| node(&done, id).value() == Some("After"))
        );
    }
}

#[test]
fn nested_modal_escapes_its_hidden_parent_and_a_local_pane_preserves_siblings() {
    let ctx = Context::default();
    ctx.enable_accesskit();
    let nested = frame(&ctx, 0., None, |ctx| {
        Dialog::new("Outer").show(ctx, |_| {
            Dialog::new("Inner").show(ctx, |ui| ui.label("Nested"));
        });
    });
    let shown = visible(&nested);
    let dialogs = shown
        .iter()
        .map(|&id| node(&nested, id))
        .filter(|n| n.role() == Role::Dialog)
        .map(|n| n.label())
        .collect::<Vec<_>>();
    assert_eq!(dialogs, [Some("Inner")]);

    let ctx = Context::default();
    ctx.enable_accesskit();
    let local = frame(&ctx, 0., None, |ctx| {
        let mut dialog = Dialog::new("").summary("Local");
        dialog.host = Host::Pane(Rect::from_min_size(pos2(8., 12.), vec2(400., 520.)));
        dialog.show_open(ctx, &mut true, |ui| ui.label("Only this pane"));
    });
    let shown = visible(&local);
    assert!(
        shown
            .iter()
            .any(|&id| node(&local, id).value() == Some("Before"))
    );
    assert!(shown.iter().any(|&id| {
        let n = node(&local, id);
        n.role() == Role::Dialog && !n.is_modal() && n.label() == Some("Local")
    }));
    ctx.disable_accesskit();
    let out = ctx.run(Default::default(), |ctx| {
        Dialog::new("No tree").show(ctx, |ui| ui.label("Still rendered"));
    });
    assert!(out.platform_output.accesskit_update.is_none());
}

#[test]
fn a_zooming_dialog_and_its_revealing_menu_keep_independent_hit_coordinates() {
    use crate::menus::{DropdownEntry, DropdownItem, DropdownPopup};
    use egui::{Modifiers, PointerButton};

    let ctx = Context::default();
    ctx.enable_accesskit();
    let id = Id::new("menu parent");
    let mut open = true;
    let mut run = |time, events| {
        let mut result = None;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(4., 8.), vec2(960., 640.))),
            time: Some(time),
            events,
            ..Default::default()
        };
        let out = ctx.run(input, |ctx| {
            result = Some(
                Dialog::new("Document")
                    .id(id)
                    .show_open(ctx, &mut open, |ui| {
                        let anchor = ui.button("Actions");
                        let items = [DropdownItem::new("Rename")];
                        let entries = [DropdownEntry::new(&items)];
                        DropdownPopup::new(&anchor, &entries)
                            .visible(true)
                            .collapse_on_selection(false)
                            .show(ui)
                    }),
            );
        });
        let dialog = result.unwrap();
        (
            out.platform_output.accesskit_update.unwrap(),
            dialog.rect.unwrap(),
            dialog.inner.unwrap(),
        )
    };
    // Warm both Areas and freeze the two springs mid-flight so the next
    // pointer event uses exactly the frame whose tree is being inspected.
    for time in [0., 0., 0.04, 0.08, 0.1] {
        run(time, Vec::new());
    }
    let (tree, visible_panel, output) = run(0.1, Vec::new());
    assert!(visible_panel.width() < ctx.memory(|m| m.area_rect(id)).unwrap().width() - 0.5);
    let panel = node(&tree, NodeId(id.value()));
    let parent = panel.transform().copied().unwrap_or(Affine::IDENTITY);
    let anchor = output.response;
    let trigger = node(&tree, NodeId(anchor.id.value()));
    assert_eq!(
        parent.transform_rect_bbox(trigger.bounds().unwrap()),
        bounds(anchor.rect)
    );
    let menu = panel
        .children()
        .iter()
        .map(|&id| node(&tree, id))
        .find(|n| n.role() == Role::Menu && !n.is_hidden())
        .unwrap();
    let row_id = Popup::default_response_id(&anchor).with((0usize, 0usize));
    let row = ctx.read_response(row_id).unwrap();
    let item = NodeId(row_id.value());
    assert!(menu.children().contains(&item));
    assert_ne!(row.layer_id, anchor.layer_id);
    let layer = ctx.layer_transform_to_global(row.layer_id).unwrap();
    assert!(layer.scaling < 1.);
    let transform = parent * menu.transform().copied().unwrap_or(Affine::IDENTITY);
    let actual = transform.transform_rect_bbox(node(&tree, item).bounds().unwrap());
    let expected = bounds(layer * row.rect);
    assert!((actual.x0 - expected.x0).abs() < 0.001 && (actual.y1 - expected.y1).abs() < 0.001);

    let hit = row.interact_rect.intersect(row.rect);
    assert!(hit.is_positive());
    let point = transform.transform_rect_bbox(bounds(hit));
    let pos = pos2(
        (point.x0 + point.x1) as f32 * 0.5,
        (point.y0 + point.y1) as f32 * 0.5,
    );
    let button = |pressed| Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    };
    run(0.1, vec![Event::PointerMoved(pos), button(true)]);
    assert_eq!(run(0.1, vec![button(false)]).2.activated, Some((0, 0)));
}
