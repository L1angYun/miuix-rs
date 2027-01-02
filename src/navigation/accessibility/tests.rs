// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::{
    FloatingNavigationBar, GlassActionBar, GlassNavigationBar, GlassNavigationRail, NavigationBar,
    NavigationRail, Symbol,
};
use egui::{
    CentralPanel, Frame, Pos2, RawInput,
    accesskit::{ActionRequest, Node, NodeId, TreeUpdate},
    vec2,
};

fn frame(ctx: &Context, events: Vec<Event>, mut show: impl FnMut(&mut Ui)) -> Option<TreeUpdate> {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 720.))),
        events,
        ..Default::default()
    };
    ctx.run(input, |ctx| {
        CentralPanel::default()
            .frame(Frame::NONE)
            .show(ctx, &mut show);
    })
    .platform_output
    .accesskit_update
}

fn request(action: Action, target: NodeId) -> Event {
    Event::AccessKitActionRequest(ActionRequest {
        action,
        target,
        data: None,
    })
}

fn node(tree: &TreeUpdate, id: NodeId) -> &Node {
    &tree.nodes.iter().find(|(key, _)| *key == id).unwrap().1
}

fn tabs(tree: &TreeUpdate, vertical: bool, selected: usize) -> &[NodeId] {
    let (id, group) = tree
        .nodes
        .iter()
        .find(|(_, n)| n.role() == Role::TabList)
        .unwrap();
    assert!(tree.nodes.iter().any(|(_, n)| n.children().contains(id)));
    let orientation = if vertical {
        Orientation::Vertical
    } else {
        Orientation::Horizontal
    };
    assert_eq!(group.orientation(), Some(orientation));
    assert_eq!(group.size_of_set(), Some(3));
    assert_eq!(group.children().len(), 3);
    for (i, &target) in group.children().iter().enumerate() {
        let item = node(tree, target);
        assert_eq!(item.role(), Role::Tab);
        assert_eq!(item.position_in_set(), Some(i));
        assert_eq!(item.is_selected(), Some(i == selected));
        assert_eq!(item.toggled(), None);
        assert!(item.bounds().is_some());
        assert_eq!(item.supports_action(Action::Focus), !item.is_disabled());
        assert_eq!(item.supports_action(Action::Click), !item.is_disabled());
    }
    group.children()
}

const ICONS: &[Symbol] = &[Symbol::HomeFill, Symbol::Share, Symbol::Settings];
const LABELS: &[&str] = &["", "Share", "  "];

#[test]
fn disabled_destinations_keep_their_position_and_selection_but_ignore_actions() {
    fn check<const V: bool, const F: bool>() {
        let ctx = Context::default();
        let mut selected = 1;
        let mut calls = Vec::new();
        let mut draw = |events| {
            frame(&ctx, events, |ui| {
                ui.add(
                    crate::navigation::Navigation::<V, F>::new(&mut selected, LABELS)
                        .symbols(ICONS)
                        .content_description(0, "  ")
                        .content_description(2, "Preferences")
                        .item_enabled(1, false)
                        .on_select(|index| calls.push(index)),
                );
            })
        };
        assert!(draw(vec![]).is_none());
        ctx.enable_accesskit();
        let first = draw(vec![]).unwrap();
        let ids = tabs(&first, V, 1);
        assert_eq!(node(&first, ids[0]).label(), Some("HomeFill"));
        assert_eq!(node(&first, ids[1]).label(), Some("Share"));
        assert!(node(&first, ids[1]).is_disabled());
        assert_eq!(node(&first, ids[2]).label(), Some("Preferences"));
        let rejected = draw(vec![
            request(Action::Focus, ids[1]),
            request(Action::Click, ids[1]),
        ])
        .unwrap();
        assert_ne!(rejected.focus, ids[1]);
        assert_eq!(tabs(&rejected, V, 1), ids);
        let focused = draw(vec![request(Action::Focus, ids[2])]).unwrap();
        assert_eq!(focused.focus, ids[2]);
        assert_eq!(tabs(&focused, V, 1), ids);
        ctx.disable_accesskit();
        assert!(draw(vec![]).is_none());
        assert!(calls.is_empty());
    }
    check::<false, false>();
    check::<false, true>();
    check::<true, false>();
}

#[derive(Clone, Copy)]
enum Bar {
    Docked,
    Floating,
    Rail,
    Glass,
    GlassRail(bool),
}

#[test]
fn repeated_accessibility_clicks_follow_host_order_and_respect_controlled_selection() {
    use Bar::*;
    for bar in [
        Docked,
        Floating,
        Rail,
        Glass,
        GlassRail(false),
        GlassRail(true),
    ] {
        let ctx = Context::default();
        ctx.enable_accesskit();
        ctx.style_mut(|s| s.animation_time = 0.);
        let vertical = matches!(bar, Rail | GlassRail(true));
        let mut selected = 0;
        let mut calls = Vec::new();
        let mut draw = |events, controlled, disabled: bool| {
            frame(&ctx, events, |ui| {
                if disabled {
                    ui.disable();
                }
                let mut select = |index| calls.push(index);
                let mut expanded = matches!(bar, GlassRail(true));
                match bar {
                    Docked => ui.add(
                        NavigationBar::new(&mut selected, LABELS)
                            .symbols(ICONS)
                            .controlled(controlled)
                            .on_select(&mut select),
                    ),
                    Floating => ui.add(
                        FloatingNavigationBar::new(&mut selected, LABELS)
                            .symbols(ICONS)
                            .controlled(controlled)
                            .on_select(&mut select),
                    ),
                    Rail => ui.add(
                        NavigationRail::new(&mut selected, LABELS)
                            .symbols(ICONS)
                            .controlled(controlled)
                            .on_select(&mut select),
                    ),
                    Glass => ui.add(
                        GlassNavigationBar::new(&mut selected, LABELS)
                            .icons(&["HomeFill", "S", "Settings"])
                            .controlled(controlled)
                            .on_select(&mut select),
                    ),
                    GlassRail(_) => ui.add(
                        GlassNavigationRail::new(&mut selected, LABELS, ICONS)
                            .expanded(&mut expanded)
                            .controlled(controlled)
                            .on_select(&mut select),
                    ),
                };
            })
            .unwrap()
        };
        let first = draw(vec![], false, false);
        let ids = tabs(&first, vertical, 0);
        assert_eq!(node(&first, ids[0]).label(), Some("HomeFill"));
        assert_eq!(node(&first, ids[2]).label(), Some("Settings"));
        let click = |i: usize| request(Action::Click, ids[i]);
        let result = draw(vec![click(2), click(0), click(2), click(1)], false, false);
        assert_eq!(tabs(&result, vertical, 1), ids);
        let rejected = draw(vec![click(2), click(2)], true, false);
        assert_eq!(tabs(&rejected, vertical, 1), ids);
        let disabled = draw(vec![click(0)], false, true);
        for &id in tabs(&disabled, vertical, 1) {
            assert!(node(&disabled, id).is_disabled());
        }
        assert_eq!(calls, [2, 0, 2, 1, 2, 2]);
        assert_eq!(selected, 1);
    }
}

#[test]
fn a_keyboard_press_does_not_erase_accessibility_clicks_in_the_same_batch() {
    let key = |pressed| Event::Key {
        key: egui::Key::Space,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    for glass in [false, true] {
        let ctx = Context::default();
        ctx.enable_accesskit();
        let mut selected = 0;
        let mut calls = Vec::new();
        let mut draw = |events| {
            frame(&ctx, events, |ui| {
                if glass {
                    ui.add(
                        GlassNavigationBar::new(&mut selected, LABELS)
                            .icons(&["H", "S", "T"])
                            .on_select(|i| calls.push(i)),
                    );
                } else {
                    ui.add(
                        NavigationBar::new(&mut selected, LABELS)
                            .symbols(ICONS)
                            .on_select(|i| calls.push(i)),
                    );
                }
            })
            .unwrap()
        };
        let first = draw(vec![]);
        let ids = tabs(&first, false, 0);
        let focused = draw(vec![request(Action::Focus, ids[1])]);
        assert_eq!(focused.focus, ids[1]);
        let last = draw(vec![
            request(Action::Click, ids[1]),
            key(true),
            request(Action::Click, ids[2]),
            key(false),
            request(Action::Click, ids[0]),
        ]);
        assert_eq!(tabs(&last, false, 0), ids);
        assert_eq!(calls, [1, 2, 1, 0]);
    }
}

#[test]
fn action_symbols_stay_buttons_and_do_not_replay_on_a_discarded_pass() {
    let ctx = Context::default();
    ctx.enable_accesskit();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut calls = Vec::new();
    let mut draw = |events, retry: bool| {
        frame(&ctx, events, |ui| {
            GlassActionBar::new(&["", ""])
                .icons(&[Symbol::Share, Symbol::More])
                .content_description(1, "More actions")
                .on_action(|i| calls.push(i))
                .show(ui);
            if retry && ctx.current_pass_index() == 0 {
                ctx.request_discard("check callback count");
            }
        })
        .unwrap()
    };
    let first = draw(vec![], false);
    assert!(!first.nodes.iter().any(|(_, n)| n.role() == Role::TabList));
    let click = |name: &str| {
        let (id, _) = first
            .nodes
            .iter()
            .find(|(_, n)| n.role() == Role::Button && n.label() == Some(name))
            .unwrap();
        request(Action::Click, *id)
    };
    draw(
        vec![click("More actions"), click("Share"), click("Share")],
        true,
    );
    assert_eq!(calls, [1, 0, 0]);
}
