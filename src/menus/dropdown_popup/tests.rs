// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::{DropdownItem, DropdownRow, take_window_popup};
use egui::{
    CentralPanel, Context, Event, Frame, Key, Modifiers, PointerButton, Popup, Pos2, RawInput,
    Rect, UiBuilder, UiStackInfo, pos2, vec2,
};
use std::cell::RefCell;

fn key(key: Key) -> Vec<Event> {
    [true, false]
        .map(|pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        })
        .into()
}

fn frame(ctx: &Context, events: Vec<Event>, mut draw: impl FnMut(&mut Ui)) {
    let _ = ctx.run(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(680., 480.))),
            events,
            ..Default::default()
        },
        |ctx| {
            CentralPanel::default()
                .frame(Frame::NONE)
                .show(ctx, &mut draw);
        },
    );
}

#[test]
fn context_trigger_and_grouped_keyboard_actions_stay_in_their_pane() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let pane = Rect::from_min_max(pos2(340., 0.), pos2(680., 480.));
    let mut visible = false;
    let mut requests = 0;
    let mut run = |events| {
        let mut out = None;
        frame(&ctx, events, |ui| {
            let mut owner = ui.new_child(UiBuilder::new().max_rect(pane).ui_stack_info(
                UiStackInfo::default().with_tag_value("miuix.scaffold.bounds", pane),
            ));
            let anchor = owner.button("Document");
            if anchor.secondary_clicked() {
                visible = true;
            }
            let locked = [DropdownItem::new("Locked").selected(true)];
            let choices = [
                DropdownItem::new("Copy"),
                DropdownItem::new("Rename").selected(true),
            ];
            let groups = [
                DropdownEntry::new(&locked).enabled(false),
                DropdownEntry::new(&[]),
                DropdownEntry::new(&choices),
            ];
            out = Some(
                DropdownPopup::new(&anchor, &groups)
                    .visible(visible)
                    .render_in_root_scaffold(false)
                    .on_dismiss_request(|| requests += 1)
                    .show(&owner),
            );
        });
        (out.unwrap(), requests)
    };
    let anchor = run(vec![]).0.response;
    let id = Popup::default_response_id(&anchor);
    let pos = anchor.rect.center();
    let click = |button| {
        let event = |pressed| Event::PointerButton {
            pos,
            pressed,
            button,
            modifiers: Modifiers::NONE,
        };
        vec![Event::PointerMoved(pos), event(true), event(false)]
    };
    let primary = run(click(PointerButton::Primary)).0;
    assert!(primary.response.clicked() && !primary.expanded);
    assert!(run(click(PointerButton::Secondary)).0.expanded);
    run(vec![]);
    let row = ctx.read_response(id.with((2_usize, 1_usize))).unwrap();
    assert!(row.has_focus());
    assert!(pane.contains_rect(row.rect));
    assert_eq!(row.rect.width(), 200.);
    run(key(Key::ArrowDown));
    let (choice, requests) = run(key(Key::Enter));
    assert_eq!(choice.activated, Some((2, 0)));
    assert!(choice.expanded);
    assert_eq!(requests, 0);
    // The owner declines the request. Escape must not cause a close/reopen.
    let (menu, requests) = run(key(Key::Escape));
    assert!(menu.expanded);
    assert_eq!(requests, 1);
    assert_eq!(run(vec![]).1, 1);
    assert_eq!(
        ctx.memory(|m| m.focused()),
        Some(id.with((2_usize, 0_usize)))
    );
    let mut back = key(Key::BrowserBack);
    back.extend(key(Key::Enter));
    let (menu, requests) = run(back);
    assert_eq!(requests, 2);
    assert!(menu.expanded && menu.activated.is_none());
    run(key(Key::ArrowDown));
    assert_eq!(run(key(Key::Enter)).0.activated, Some((2, 1)));
}

#[test]
fn controlled_window_calls_item_before_dismiss_and_finishes_once() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let log = RefCell::new(Vec::new());
    let mut visible = true;
    let mut run = |events| {
        let mut out = None;
        frame(&ctx, events, |ui| {
            let anchor = ui.button("Actions");
            let choices = [DropdownItem::new("Copy")];
            let groups = [DropdownEntry::new(&choices)];
            out = Some(
                OverlayDropdownPopup::new(&anchor, &groups)
                    .window(true)
                    .visible(visible)
                    .on_item_click(|index| {
                        assert_eq!(index, (0, 0));
                        log.borrow_mut().push("item");
                    })
                    .on_dismiss_request(|| {
                        log.borrow_mut().push("dismiss");
                        visible = false;
                    })
                    .on_dismiss_finished(|| log.borrow_mut().push("finished"))
                    .show(ui),
            );
        });
        out.unwrap()
    };
    let id = Popup::default_response_id(&run(vec![]).response);
    assert!(run(vec![]).expanded && take_window_popup(&ctx));
    let pos = ctx
        .read_response(id.with((0_usize, 0_usize)))
        .unwrap()
        .interact_rect
        .center();
    let click = |pressed| {
        vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                pressed,
                button: PointerButton::Primary,
                modifiers: Modifiers::NONE,
            },
        ]
    };
    run(click(true));
    assert_eq!(run(click(false)).activated, Some((0, 0)));
    assert_eq!(*log.borrow(), ["item", "dismiss"]);
    let closed = run(vec![]);
    assert!(!closed.expanded && !take_window_popup(&ctx));
    assert!(closed.response.has_focus());
    run(vec![]);
    assert_eq!(*log.borrow(), ["item", "dismiss", "finished"]);
}

#[test]
fn closing_a_controlled_popup_preserves_the_owners_new_keyboard_target() {
    for cascade in [false, true] {
        for window in [false, true] {
            let ctx = Context::default();
            ctx.style_mut(|s| s.animation_time = 0.);
            let run = |visible, move_focus, events| {
                let mut next = None;
                frame(&ctx, events, |ui| {
                    let target = ui.button("Rename");
                    let anchor = ui.button("Actions");
                    if move_focus {
                        target.request_focus();
                    }
                    let items = [DropdownItem::new("Edit")];
                    let entries = [DropdownEntry::new(&items)];
                    if cascade {
                        crate::OverlayCascadingListPopup::new(&anchor, &entries)
                            .visible(visible)
                            .window(window)
                            .show(ui);
                    } else {
                        DropdownPopup::new(&anchor, &entries)
                            .visible(visible)
                            .window(window)
                            .show(ui);
                    }
                    if move_focus {
                        assert!(target.has_focus());
                    }
                    next = Some(target);
                });
                next.unwrap()
            };
            run(true, false, vec![]);
            let target = run(true, false, vec![]);
            assert!(Popup::is_any_open(&ctx) && !target.has_focus());
            let target = run(false, true, vec![]);
            assert!(!Popup::is_any_open(&ctx) && target.has_focus());
            assert!(run(false, false, key(Key::Enter)).clicked());
        }
    }
}

#[test]
fn standalone_dropdown_follows_live_corner_changes_while_open() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    crate::menus::set_popup_filter(&ctx, |painter, _, points, _| {
        painter
            .ctx()
            .data_mut(|d| d.insert_temp(egui::Id::new("clip"), points.to_vec()));
    });
    let choices = [DropdownItem::new("Copy"), DropdownItem::new("Rename")];
    let groups = [DropdownEntry::new(&choices)];
    for smooth in [true, false, true] {
        let corners = crate::Squircle::new(smooth);
        for _ in 0..2 {
            frame(&ctx, vec![], |ui| {
                corners.scope(ui, |ui| {
                    let anchor = ui.button("Actions");
                    let menu = DropdownPopup::new(&anchor, &groups).visible(true).show(ui);
                    assert!(menu.expanded);
                });
            });
        }
        let clip = ctx
            .data_mut(|d| d.remove_temp::<Vec<Pos2>>(egui::Id::new("clip")))
            .expect("dropdown clip");
        assert_eq!(clip, corners.points(Rect::from_points(&clip), 16.));
    }
}

#[test]
fn standalone_list_forwards_reading_direction_to_submenu_triggers() {
    for rtl in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let run = |events| {
            let mut out = None;
            frame(&ctx, events, |ui| {
                let anchor = ui.button("Menu");
                out = ListPopup::new(&anchor)
                    .rtl(rtl)
                    .visible(true)
                    .show(|panel| panel.add(DropdownRow::new("More").has_submenu(true)));
            });
            out.unwrap().inner
        };
        run(vec![]);
        run(vec![]).request_focus();
        assert!(run(vec![]).has_focus());
        let forward = if rtl { Key::ArrowLeft } else { Key::ArrowRight };
        assert!(run(key(forward)).clicked());
        assert!(!run(vec![]).clicked());
    }
}
