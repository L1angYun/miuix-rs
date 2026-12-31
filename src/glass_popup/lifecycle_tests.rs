// SPDX-License-Identifier: GPL-3.0-only

use super::{GlassDropdownPopup, Reveal};
use crate::{DropdownEntry, DropdownItem, GlassDropdownPreference, GlassIconDropdownMenu};
use egui::{
    CentralPanel, Context, Event, Id, Key, Modifiers, PointerButton, Popup, Pos2, RawInput, Rect,
    Sense, Ui, pos2, vec2,
};
use std::cell::{Cell, RefCell};

fn run(ctx: &Context, time: f64, events: Vec<Event>, mut render: impl FnMut(&mut Ui)) {
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 680.))),
        time: Some(time),
        events,
        ..Default::default()
    };
    let _ = ctx.run(raw, |ctx| {
        CentralPanel::default().show(ctx, &mut render);
    });
}

fn mouse(pos: Pos2, pressed: bool) -> Vec<Event> {
    vec![
        Event::PointerMoved(pos),
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        },
    ]
}

fn key(key: Key) -> Vec<Event> {
    [true, false]
        .into_iter()
        .map(|pressed| Event::Key {
            key,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
            physical_key: None,
        })
        .collect()
}

#[test]
fn custom_sizing_constrains_content_and_placement_regardless_of_builder_order() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let host = Rect::from_min_max(pos2(40., 60.), pos2(390., 600.));
    let anchor = Rect::from_min_size(pos2(367., 560.), vec2(20., 24.));
    let sizing = super::GlassPopupSizing {
        min_width: 112.,
        max_width: 264.,
        max_height: 118.,
        safe_margin: 28.,
    };
    for (time, requested, expected) in [(0., 315., 264.), (1., 80., 112.)] {
        let mut panel = Rect::NOTHING;
        let mut inner_width = 0.;
        run(&ctx, time, vec![], |ui| {
            let trigger = ui.button("Options");
            let menu = GlassDropdownPopup::new(&trigger)
                .window_bounds(host)
                .value_anchor(anchor)
                .padding(egui::Margin::same(16))
                .open(true);
            let menu = if time == 0. {
                menu.width(requested).sizing(sizing)
            } else {
                menu.sizing(sizing).width(requested)
            };
            let result = menu
                .show_content(|ui| {
                    inner_width = ui.available_width();
                    ui.allocate_space(vec2(inner_width, 260.));
                })
                .unwrap();
            panel = result.response.rect;
        });
        assert_eq!(panel.size(), vec2(expected, 118.));
        assert_eq!(panel.max, host.shrink(28.).max);
        assert_eq!(inner_width, expected - 32.);
    }
}

#[test]
fn custom_rows_limit_intrinsics_to_eight_and_keep_the_last_item_selectable() {
    use super::{GlassPopupItem, GlassPopupSizing};

    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let sizing = GlassPopupSizing {
        min_width: 100.,
        max_width: 310.,
        max_height: 500.,
        ..Default::default()
    };
    let selected = Cell::new(None);
    let frame = |time, events, to_end, wide_first| {
        let mut last = Rect::NOTHING;
        let mut panel = Rect::NOTHING;
        run(&ctx, time, events, |ui| {
            let anchor = ui.button("Menu");
            let popup = GlassDropdownPopup::new(&anchor)
                .open(true)
                .sizing(sizing)
                .show_content(|ui| {
                    for index in 0..24 {
                        let wide = index == 8 || (wide_first && index == 0);
                        let label = if wide {
                            "A very wide ninth option which would reach the menu width limit"
                        } else {
                            "I"
                        };
                        let hit = ui.add(
                            GlassPopupItem::new(label).selected(selected.get() == Some(index)),
                        );
                        if hit.clicked() {
                            selected.set(Some(index));
                        }
                        if index == 23 {
                            last = hit.interact_rect;
                            if to_end {
                                hit.scroll_to_me_animation(
                                    None,
                                    egui::style::ScrollAnimation::none(),
                                );
                            }
                        }
                    }
                })
                .unwrap();
            panel = popup.response.rect;
        });
        (panel, last)
    };
    frame(0., vec![], false, false);
    let (start, hidden) = frame(0.1, vec![], false, false);
    assert_eq!(start.size(), vec2(100., 8. * 44. + 16.));
    assert!(!hidden.is_positive());
    frame(0.2, vec![], true, false);
    let (end, last) = frame(0.3, vec![], false, false);
    assert_eq!(start.size(), end.size());
    assert!(last.is_positive() && end.contains(last.center()));
    frame(0.4, mouse(last.center(), true), false, false);
    frame(0.5, mouse(last.center(), false), false, false);
    assert_eq!(selected.get(), Some(23));
    let (resized, _) = frame(0.6, vec![], false, true);
    assert_eq!(resized.size(), vec2(310., end.height()));
}

#[test]
fn custom_secondary_rows_count_arrow_height_and_ignore_a_wide_ninth_summary() {
    use super::GlassPopupItem;
    use crate::GlassSecondaryPopup;
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let anchor = Rect::from_min_size(pos2(160., 180.), vec2(210., 52.));
    let frame = |time, wide| {
        let mut panel = Rect::NOTHING;
        let mut open = true;
        run(&ctx, time, vec![], |ui| {
            let result = GlassSecondaryPopup::new("custom submenu", anchor)
                .right_to_left(true)
                .show(ui.ctx(), &mut open, |ui| {
                    ui.add(
                        GlassPopupItem::new("Back")
                            .show_arrow(true)
                            .arrow_rotation(90.),
                    );
                    for index in 1..12 {
                        let mut item = DropdownItem::new("I");
                        if index == 8 || (wide && index == 2) {
                            item = item.summary("A description too wide for a compact menu");
                        }
                        let hit = ui.add(GlassPopupItem::from_item(item).enabled(false));
                        assert!(!hit.enabled());
                    }
                })
                .unwrap();
            panel = result.response.rect;
        });
        panel
    };
    let initial = frame(0., false);
    assert_eq!(initial.size(), vec2(210., 52. + 7. * 44. + 16.));
    let resized = frame(0.2, true);
    assert_eq!(resized.width(), 288.);
    assert!(resized.height() > initial.height());
    assert_eq!(resized.right(), anchor.right());
}

#[test]
fn glass_filter_composites_predictive_back_once_and_skips_resting_panels() {
    let ctx = Context::default();
    ctx.set_pixels_per_point(2.);
    ctx.style_mut(|s| s.animation_time = 0.);
    super::set_glass_popup_filter(&ctx, |painter, slot, _, alpha, radius| {
        assert_eq!(painter.opacity(), 1.);
        let painted = painter
            .ctx()
            .graphics(|graphics| graphics.get(painter.layer_id()).unwrap().next_idx().0 - slot.0);
        assert!(
            painted >= 3,
            "the filtered group includes the panel and its content"
        );
        painter.ctx().data_mut(|data| {
            data.insert_temp(Id::new("glass menu filter output"), (alpha, radius));
        });
    });
    let frame = |time, back| {
        run(&ctx, time, vec![], |ui| {
            let anchor = ui.button("Menu");
            GlassDropdownPopup::new(&anchor)
                .open(true)
                .back_progress(back)
                .show_content(|ui| {
                    let row = ui.allocate_response(vec2(ui.available_width(), 44.), Sense::hover());
                    ui.painter().rect_filled(row.rect, 0., egui::Color32::RED);
                });
        });
        ctx.data_mut(|data| data.remove_temp::<(f32, f32)>(Id::new("glass menu filter output")))
    };
    assert_eq!(frame(0., 0.), None);
    assert_eq!(frame(0.1, 0.5), Some((0.5, 30.)));
    assert_eq!(frame(0.2, 0.), None);
}

#[test]
fn opening_preference_holds_the_row_before_the_value_fades() {
    let ctx = Context::default();
    let popup = Cell::new(Id::NULL);
    let frame = |time, events| {
        let mut result = None;
        run(&ctx, time, events, |ui| {
            // Snap the row's indication and value to their targets, leaving
            // the popup's context clock animated.
            ui.style_mut().animation_time = 0.;
            let row = GlassDropdownPreference::new("Log", &mut 0, &["Debug", "Info"]).show(ui);
            popup.set(Popup::default_response_id(&row.response));
            row.response.surrender_focus();
            let rect = row.response.rect;
            let paint = ctx.graphics(|g| {
                let layer = g.get(ui.layer_id()).unwrap();
                let held = layer.all_entries().any(|e| {
                    matches!(&e.shape, egui::Shape::Path(path)
                        if path.fill.a() > 0 && Rect::from_points(&path.points) == rect)
                });
                let value = layer.all_entries().any(
                    |e| matches!(&e.shape, egui::Shape::Text(t) if t.galley.text() == "Debug"),
                );
                (held, value)
            });
            result = Some((rect, row.expanded, paint));
        });
        result.unwrap()
    };
    let (rect, _, idle) = frame(0., vec![]);
    assert_eq!(idle, (false, true));
    frame(0.01, mouse(rect.center(), true));
    assert!(frame(0.02, mouse(rect.center(), false)).1);
    // A slow frame outlasts the 200 ms press feedback while the host mounts.
    assert_eq!(frame(0.25, vec![Event::PointerGone]).2, (true, true));
    assert_eq!(frame(0.26, vec![]).2, (true, true));
    assert_eq!(frame(0.27, vec![]).2, (true, false));

    // Reverse the close both immediately and one clock sample later.
    // Neither case has unmounted the host or exposed the trailing label.
    assert_eq!(frame(1., vec![]).2, (true, false));
    for (time, wait_one_sample) in [(1.01, false), (1.1, true)] {
        assert!(!frame(time, key(Key::Escape)).1);
        if wait_one_sample {
            assert!(!frame(time + 0.01, vec![]).1);
        }
        Popup::open_id(&ctx, popup.get());
        let (_, expanded, paint) = frame(time + 0.02, vec![]);
        assert!(expanded);
        assert_eq!(paint, (true, false));
    }
}

#[test]
fn clicked_transform_and_preference_start_at_their_first_transition_sample() {
    use super::{GlassPopupAnchor, GlassTransformPopup};
    for preference in [false, true] {
        let ctx = Context::default();
        let frame = |time, events| {
            let mut trigger = Rect::NOTHING;
            let mut id = Id::NULL;
            run(&ctx, time, events, |ui| {
                let hit = if preference {
                    let mut selected = 0;
                    GlassDropdownPreference::new("Log", &mut selected, &["Debug", "Info"])
                        .show(ui)
                        .response
                } else {
                    let anchor = GlassPopupAnchor::show(ui, |ui| {
                        ui.allocate_response(vec2(44., 44.), Sense::click())
                    });
                    GlassTransformPopup::anchored(&anchor).show(|ui| {
                        ui.allocate_space(vec2(ui.available_width(), 144.));
                    });
                    anchor.response
                };
                trigger = hit.rect;
                id = Popup::default_response_id(&hit);
                if ctx.current_pass_index() == 0 {
                    ctx.request_discard("repeat the layout at the same timestamp");
                }
            });
            let key = super::reveal_key(&ctx, id);
            let state = ctx.data(|d| d.get_temp::<Reveal>(key));
            (
                trigger,
                state,
                GlassDropdownPopup::anchor_progress(&ctx, id),
            )
        };
        let trigger = frame(0., vec![]).0;
        frame(0.01, mouse(trigger.center(), true));
        frame(0.02, mouse(trigger.center(), false));

        let check = |state: &Reveal, entering: bool, elapsed: f32| {
            let fraction = |response| {
                let mut value = f32::from(!entering);
                let mut velocity = 0.;
                super::spring(
                    &mut value,
                    &mut velocity,
                    elapsed,
                    f32::from(entering),
                    0.8,
                    response,
                );
                value
            };
            let end = state.picture.as_ref().unwrap().area;
            let rect = state.frame.unwrap();
            if preference {
                let size = fraction(if entering { 0.35 } else { 0.22 });
                let center = fraction(if entering { 0.22 } else { 0.35 });
                assert!((rect.width() - end.width() * (0.69 + 0.31 * size)).abs() < 0.001);
                assert!((state.position - center).abs() < 0.0001);
                let alpha = if entering {
                    (elapsed / 0.05).min(1.)
                } else {
                    1. - elapsed / 0.2
                };
                assert!((state.alpha - alpha).abs() < 0.0001);
                if !entering {
                    assert!((state.sharpness - alpha).abs() < 0.0001);
                }
            } else {
                let size = fraction(if entering { 0.4 } else { 0.28 });
                let center = fraction(if entering { 0.25 } else { 0.4 });
                let expected = trigger.size() + (end.size() - trigger.size()) * size;
                assert!((rect.size() - expected).length() < 0.001);
                assert!(
                    rect.center()
                        .distance(trigger.center().lerp(end.center(), center))
                        < 0.001
                );
            }
        };
        let (_, first, anchor) = frame(0.035, vec![]);
        check(&first.unwrap(), true, 0.);
        let start = if preference {
            assert!(anchor.is_none());
            let (_, mounting, anchor) = frame(0.058, vec![]);
            check(&mounting.unwrap(), true, 0.);
            assert!(anchor.is_none());
            let (_, mounted, anchor) = frame(0.09, vec![]);
            check(&mounted.unwrap(), true, 0.);
            assert!(anchor.is_some());
            0.09
        } else {
            0.035
        };
        check(&frame(0.17, vec![]).1.unwrap(), true, 0.17 - start);
        frame(0.94, vec![]);
        let outside = pos2(340., 560.);
        frame(0.97, mouse(outside, true));
        frame(1., mouse(outside, false));
        check(&frame(1.02, vec![]).1.unwrap(), false, 0.);
        // Only the hosted preference forwards its new show flag through
        // PopupLayout. Repeated layout passes must not consume that frame.
        let delay = if preference { 0.02 } else { 0. };
        check(&frame(1.04, vec![]).1.unwrap(), false, 0.02 - delay);
        check(&frame(1.11, vec![]).1.unwrap(), false, 0.09 - delay);
        assert!(frame(2., vec![]).1.is_none());
    }
}

#[test]
fn single_pass_sizing_keeps_the_icon_until_measured_content_can_replace_it() {
    let ctx = Context::default();
    ctx.options_mut(|options| options.max_passes = 1.try_into().unwrap());
    ctx.style_mut(|s| s.animation_time = 0.);
    let items = [DropdownItem::new("Open")];
    let entries = [DropdownEntry::new(&items)];
    let frame = |time| {
        let mut trigger_visible = false;
        run(&ctx, time, vec![], |ui| {
            let anchor = super::GlassPopupAnchor::show(ui, |ui| {
                let hit = ui.allocate_response(vec2(40., 40.), Sense::click());
                ui.painter().rect_filled(hit.rect, 0., egui::Color32::RED);
                hit
            });
            GlassIconDropdownMenu::new("…", "Menu", &entries)
                .open(true)
                .show_anchored(&anchor);
            trigger_visible = ctx.graphics(|g| {
                g.get(ui.layer_id()).unwrap().all_entries().any(|entry| {
                matches!(&entry.shape, egui::Shape::Rect(r) if r.fill == egui::Color32::RED)
            })
            });
        });
        trigger_visible
    };
    assert!(frame(0.));
    assert!(!frame(0.1));
}

#[test]
fn keyboard_wraps_only_enabled_rows_and_enter_does_not_reach_the_page() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let items = [
        DropdownItem::new("Disabled").enabled(false),
        DropdownItem::new("First").selected(true),
        DropdownItem::new("Unavailable").enabled(false),
        DropdownItem::new("Last"),
    ];
    let groups = [DropdownEntry::new(&items)];
    let activations = RefCell::new(Vec::new());
    let frame = |time, events| {
        run(&ctx, time, events, |ui| {
            GlassIconDropdownMenu::new("…", "Menu", &groups)
                .collapse_on_selection(false)
                .open(true)
                .on_item_click(|index| activations.borrow_mut().push(index))
                .show(ui);
            assert!(!ui.input(|input| input.key_pressed(Key::Enter)));
        });
    };
    frame(0., vec![]);
    frame(0.1, vec![]);
    frame(0.2, key(Key::ArrowDown));
    frame(0.3, key(Key::Enter));
    frame(0.4, key(Key::ArrowDown));
    frame(0.5, key(Key::Enter));
    frame(0.6, key(Key::ArrowUp));
    frame(0.7, key(Key::Enter));
    assert_eq!(*activations.borrow(), [(0, 3), (0, 1), (0, 3)]);
}

#[test]
fn value_placement_uses_nearest_safe_edge_and_flips_about_the_value() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let host = Rect::from_min_max(pos2(20., 40.), pos2(400., 600.));
    let frame = |time, value, rtl| {
        let mut bounds = Rect::NOTHING;
        run(&ctx, time, vec![], |ui| {
            let trigger = ui.button("Quality");
            let result = GlassDropdownPopup::new(&trigger)
                .open(true)
                .window_bounds(host)
                .right_to_left(rtl)
                .value_anchor(value)
                .show_content(|ui| ui.allocate_space(vec2(ui.available_width(), 120.)))
                .unwrap();
            bounds = result.response.rect;
        });
        bounds
    };
    let left = Rect::from_min_max(pos2(48., 150.), pos2(106., 182.));
    assert_eq!(frame(0., left, true).min, left.min);
    let right = Rect::from_min_max(pos2(290., 520.), pos2(372., 552.));
    assert_eq!(frame(0.2, right, false).max, right.max);
    let clipped = Rect::from_min_max(pos2(370., 220.), pos2(400., 252.));
    assert_eq!(frame(0.3, clipped, true).right_top(), pos2(388., 220.));
}

#[test]
fn outside_drag_belongs_to_initial_down_and_cancel_never_dismisses() {
    let ctx = Context::default();
    let requests = Cell::new(0);
    let frame = |time, events| {
        let mut inside = Pos2::ZERO;
        run(&ctx, time, events, |ui| {
            let anchor = ui.button("Options");
            let result = GlassDropdownPopup::new(&anchor)
                .open(true)
                .on_dismiss_request(|| requests.set(requests.get() + 1))
                .show_content(|ui| ui.label("Choose"))
                .unwrap();
            inside = result.response.rect.center();
        });
        inside
    };
    frame(0., vec![]);
    let inside = frame(0.8, vec![]);
    let outside = pos2(350., 500.);
    frame(1., mouse(inside, true));
    frame(1.01, mouse(outside, false));
    frame(1.1, mouse(outside, true));
    frame(1.11, vec![Event::PointerGone]);
    frame(1.12, mouse(outside, false));
    assert_eq!(requests.get(), 0);
    frame(1.2, mouse(outside, true));
    frame(1.21, vec![Event::PointerMoved(inside)]);
    assert_eq!(requests.get(), 0);
    frame(1.22, mouse(inside, false));
    assert_eq!(requests.get(), 1);
}

#[test]
fn cancelled_row_press_does_not_turn_a_synthetic_release_into_selection() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let clicks = Cell::new(0);
    let frame = |time, events| {
        let mut id = Id::NULL;
        run(&ctx, time, events, |ui| {
            let trigger = ui.button("Options");
            id = Popup::default_response_id(&trigger);
            GlassDropdownPopup::new(&trigger)
                .open(true)
                .collapse_on_selection(false)
                .on_item_click(|_| clicks.set(clicks.get() + 1))
                .show(&[DropdownEntry::new(&[DropdownItem::new("Choose")])]);
        });
        id
    };
    frame(0., vec![]);
    let id = frame(0.1, vec![]);
    let pos = ctx.read_response(id).unwrap().rect.center();
    frame(0.2, mouse(pos, true));
    frame(
        0.21,
        vec![Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: egui::TouchId(1),
            phase: egui::TouchPhase::Cancel,
            pos,
            force: None,
        }],
    );
    frame(0.22, mouse(pos, false));
    assert_eq!(clicks.get(), 0);
    frame(0.3, mouse(pos, true));
    frame(0.31, mouse(pos, false));
    assert_eq!(clicks.get(), 1);
}

#[test]
fn programmatic_back_wakes_a_settled_single_pass_icon_menu() {
    let ctx = Context::default();
    ctx.options_mut(|o| o.max_passes = 1.try_into().unwrap());
    ctx.style_mut(|s| s.animation_time = 0.);
    let children = [DropdownItem::new("Date")];
    let items = [DropdownItem::new("Sort").children(&children)];
    let frame = |time, events, back| {
        run(&ctx, time, events, |ui| {
            let trigger = ui.button("Menu");
            let menu =
                GlassIconDropdownMenu::from_entry("...", "Menu", &DropdownEntry::new(&items))
                    .open(true)
                    .show_at(&trigger);
            if back {
                assert!(GlassIconDropdownMenu::back(&menu.response));
            }
        });
        ctx.memory(|m| m.focused())
    };
    frame(0., vec![], false);
    frame(0.1, vec![], false);
    let parent = frame(0.2, vec![], false).unwrap();
    frame(0.3, key(Key::ArrowRight), false);
    for t in 4..12 {
        frame(f64::from(t) * 0.1, vec![], false);
    }
    assert_ne!(ctx.memory(|m| m.focused()).unwrap(), parent);
    assert!(!ctx.has_requested_repaint(), "{:?}", ctx.repaint_causes());
    frame(1.2, vec![], true);
    assert!(
        ctx.has_requested_repaint(),
        "the discard request was denied"
    );
    assert_eq!(frame(1.3, vec![], false), Some(parent));
}

#[test]
fn icon_submenu_has_its_own_focus_layer_and_back_restores_parent_geometry() {
    for rtl in [false, true] {
        let ctx = Context::default();
        let children = [DropdownItem::new("Date"), DropdownItem::new("Name")];
        let items = [
            DropdownItem::new("Refresh").enabled(false),
            DropdownItem::new("Sort").children(&children),
        ];
        let frame = |time, events| {
            let mut id = Id::NULL;
            run(&ctx, time, events, |ui| {
                let trigger = ui.button("Menu");
                id = Popup::default_response_id(&trigger);
                GlassIconDropdownMenu::from_entry("…", "Options", &DropdownEntry::new(&items))
                    .right_to_left(rtl)
                    .open(true)
                    .on_dismiss_request(|| panic!("Back should close only the child"))
                    .show_at(&trigger);
            });
            let state = ctx
                .data(|d| d.get_temp::<Reveal>(id.with("miuix.glass.reveal")))
                .unwrap();
            let focus = ctx
                .memory(|m| m.focused())
                .and_then(|id| ctx.read_response(id));
            (id, state.frame.unwrap(), focus)
        };
        frame(0., vec![]);
        let (id, panel, parent) = frame(0.8, vec![]);
        let parent = parent.expect("the first enabled parent has focus after measurement");
        assert_eq!(parent.layer_id.id, id);
        frame(1., key(if rtl { Key::ArrowLeft } else { Key::ArrowRight }));
        let (_, behind, child) = frame(1.9, vec![]);
        let child = child.expect("the first enabled child has focus after measurement");
        assert_ne!(child.layer_id, parent.layer_id);
        assert!((behind.width() - 0.95 * panel.width()).abs() < 0.01);
        assert_eq!(behind.left_top(), panel.left_top());
        frame(2., key(Key::BrowserBack));
        let (_, returned, focus) = frame(2.8, vec![]);
        assert_eq!((focus.unwrap().id, returned), (parent.id, panel));
    }
}

#[test]
fn returning_from_a_submenu_keeps_its_layer_until_collapse_finishes() {
    for animate in [true, false] {
        let ctx = Context::default();
        if !animate {
            ctx.style_mut(|s| s.animation_time = 0.);
        }
        let children = [DropdownItem::new("Choice")];
        let items = [
            DropdownItem::new("Sort").children(&children),
            DropdownItem::new("Filter").children(&children),
        ];
        let clicked = Cell::new(None);
        let frame = |time, events| {
            run(&ctx, time, events, |ui| {
                let trigger = ui.button("Menu");
                GlassIconDropdownMenu::from_entry("...", "Menu", &DropdownEntry::new(&items))
                    .open(true)
                    .collapse_on_selection(false)
                    .on_child_click(|index| clicked.set(Some(index)))
                    .show_at(&trigger);
            });
            ctx.memory(|m| m.focused())
                .and_then(|id| ctx.read_response(id))
        };

        frame(0., vec![]);
        let first = frame(0.9, vec![]).unwrap();
        frame(1., key(Key::ArrowRight));
        let child = frame(1.9, vec![]).unwrap();
        assert_ne!(first.layer_id, child.layer_id);
        frame(2., key(Key::BrowserBack));
        frame(2.01, vec![]);
        frame(2.02, key(Key::ArrowDown));
        let second = frame(2.03, vec![]).unwrap();
        assert_eq!(first.layer_id, second.layer_id);
        assert_ne!(first.id, second.id, "the parent remains navigable");

        frame(2.04, key(Key::ArrowRight));
        let next = frame(2.08, vec![]).unwrap();
        if animate {
            assert_eq!(next.id, second.id, "the old panel still owns its exit");
            frame(3., vec![]);
            frame(3.01, key(Key::ArrowRight));
        } else {
            assert_eq!(next.layer_id, child.layer_id, "no artificial delay");
        }
        let reopened = frame(4., vec![]).unwrap();
        assert_eq!(reopened.layer_id, child.layer_id);
        frame(4.01, key(Key::Enter));
        assert_eq!(clicked.get(), Some((0, 1, 0)));
    }
}

#[test]
fn centered_transform_records_aligned_rows_and_replays_the_fractional_origin() {
    use super::{GlassTransformPopup, MenuOptions};
    use egui::emath::RectAlign;

    for width in [44., 45.] {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let trigger = Rect::from_min_size(pos2(160., 112.), vec2(width, 44.));
        let frame = |time| {
            let mut row = None;
            let mut id = Id::NULL;
            run(&ctx, time, vec![], |ui| {
                let anchor = ui.interact(trigger, Id::new("center"), Sense::click());
                id = Popup::default_response_id(&anchor);
                GlassTransformPopup::new(&anchor)
                    .align(RectAlign::BOTTOM)
                    .width(200.)
                    .show_with(
                        MenuOptions {
                            open: Some(true),
                            ..Default::default()
                        },
                        |_, _| vec2(200., 64.),
                        |ui| {
                            row = Some(ui.allocate_response(vec2(200., 64.), Sense::click()));
                        },
                    );
            });
            (id, row)
        };
        frame(0.);
        let (id, row) = frame(1.);
        let row = row.unwrap();
        let key = super::reveal_key(&ctx, id);
        let state = ctx.data(|d| d.get_temp::<Reveal>(key)).unwrap();
        let picture = state.picture.unwrap();
        assert_eq!(picture.area.left().fract(), 0.);
        assert_eq!(picture.replay.center().x, trigger.center().x);
        let transform = ctx.layer_transform_to_global(row.layer_id);
        assert_eq!(transform.is_some(), width == 45.);
        let drawn = super::row_transform(picture.area, picture.replay) * row.rect;
        assert_eq!(drawn.center().x, trigger.center().x);
        assert_eq!(transform.unwrap_or_default() * row.rect, drawn);
    }
}

#[test]
fn frozen_transform_follows_a_moving_button_to_the_opposite_window_edge() {
    use super::{GlassTransformPopup, MenuOptions};
    for stacked in [false, true] {
        let ctx = Context::default();
        let host = Rect::from_min_max(pos2(20., 30.), pos2(400., 650.));
        let margin = super::GlassPopupSizing::default().safe_margin;
        let frame = |time, frozen| {
            let mut id = Id::NULL;
            run(&ctx, time, vec![], |ui| {
                let pos = if frozen {
                    host.right_bottom() - vec2(40., 40.)
                } else {
                    host.min
                };
                let button = ui.interact(
                    Rect::from_min_size(pos, vec2(40., 40.)),
                    Id::new("moving button"),
                    Sense::click(),
                );
                id = Popup::default_response_id(&button);
                GlassTransformPopup::new(&button)
                    .window_bounds(host)
                    .width(200.)
                    .stacked(frozen && stacked)
                    .show_with(
                        MenuOptions {
                            open: Some(!frozen || stacked),
                            ..Default::default()
                        },
                        |_, _| vec2(200., 100.),
                        |ui| {
                            assert!(!frozen, "moving the anchor must not re-run frozen content");
                            ui.allocate_space(vec2(200., 100.));
                        },
                    );
            });
            let key = super::reveal_key(&ctx, id);
            ctx.data(|data| data.get_temp::<Reveal>(key))
        };
        frame(0., false);
        let initial = frame(1., false).unwrap().picture.unwrap().area;
        assert_eq!(initial.left_top(), host.min + vec2(margin, 0.));
        let frozen = frame(1.1, true).unwrap();
        let picture = frozen.picture.unwrap();
        assert_eq!(picture.area, initial);
        assert_eq!(
            picture.replay.right_bottom(),
            host.max - vec2(margin, margin)
        );
        assert_eq!(frozen.frame, Some(picture.replay));
    }
}

#[test]
fn versioned_stacked_content_redraws_once_without_input_focus_or_output_events() {
    use super::{GlassPopupItem, GlassTransformPopup};
    use egui::{Color32, Shape, WidgetInfo, WidgetType};
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let focus = Id::new("foreground");
    let frame = |time, open, stacked, revision, change| {
        let mut calls = 0;
        let mut events = if change { key(Key::ArrowDown) } else { vec![] };
        if change {
            let pos = pos2(80., 50.);
            events.extend(mouse(pos, true));
            events.extend(mouse(pos, false));
        }
        let output = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 680.))),
                time: Some(time),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let anchor = ui.button("Menu");
                    let id = Popup::default_response_id(&anchor);
                    if open {
                        Popup::open_id(ctx, id);
                    } else {
                        Popup::close_id(ctx, id);
                    }
                    if stacked {
                        ui.interact(ui.max_rect(), focus, Sense::focusable_noninteractive())
                            .request_focus();
                    }
                    ctx.set_cursor_icon(egui::CursorIcon::Text);
                    let old_events = ctx.output(|o| o.events.len());
                    let old_commands = ctx.output(|o| o.commands.len());
                    let result = GlassTransformPopup::new(&anchor)
                        .stacked(stacked)
                        .content_version(revision)
                        .show(|ui| {
                            calls += 1;
                            let label = if revision == 0 {
                                "Downloading"
                            } else {
                                "Complete"
                            };
                            let mut hit = ui.add(GlassPopupItem::new(label));
                            if stacked {
                                assert!(
                                    !hit.enabled() && !hit.clicked() && !hit.sense.is_focusable()
                                );
                                assert!(!ui.input(|i| i.pointer.any_click()));
                                assert!(
                                    !ui.input_mut(
                                        |i| i.consume_key(Modifiers::NONE, Key::ArrowDown)
                                    )
                                );
                                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                                ui.ctx().copy_text("covered".to_owned());
                                hit.request_focus();
                                hit.mark_changed();
                                hit.widget_info(|| {
                                    WidgetInfo::labeled(WidgetType::Button, false, label)
                                });
                                ui.close();
                            }
                            let color = if revision == 0 {
                                Color32::RED
                            } else {
                                Color32::GREEN
                            };
                            ui.painter().rect_filled(hit.rect, 0., color);
                        });
                    if stacked {
                        assert!(result.is_none());
                        assert_eq!(ctx.memory(|m| m.focused()), Some(focus));
                        assert_eq!(ctx.output(|o| o.events.len()), old_events);
                        assert_eq!(ctx.output(|o| o.commands.len()), old_commands);
                        assert_eq!(ctx.output(|o| o.cursor_icon), egui::CursorIcon::Text);
                        assert_eq!(Popup::is_id_open(ctx, id), open);
                    }
                    if change && ctx.current_pass_index() == 0 {
                        assert!(ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown)));
                        assert!(ui.input(|i| i.pointer.any_click()));
                        ctx.request_discard("repeat the updated panel");
                    }
                });
            },
        );
        let painted = |color| {
            output
                .shapes
                .iter()
                .any(|s| matches!(&s.shape, Shape::Rect(r) if r.fill == color))
        };
        (calls, painted(Color32::RED), painted(Color32::GREEN))
    };
    frame(0., true, false, 0, false);
    frame(0.1, true, false, 0, false);
    assert_eq!(frame(0.2, true, true, 0, false), (0, true, false));
    assert_eq!(frame(0.3, true, true, 1, true), (1, false, true));
    assert_eq!(frame(0.4, true, true, 1, false), (0, false, true));
    assert_eq!(frame(0.5, false, true, 2, false), (0, false, false));
    assert_eq!(frame(0.6, true, true, 0, false), (1, true, false));
    assert!(frame(0.7, true, false, 0, false).0 > 0);
}

#[test]
fn updating_a_covered_icon_menu_preserves_parent_scroll_and_submenu_keyboard_input() {
    use egui::{Color32, Shape, scroll_area::State};
    for rtl in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let clicked = Cell::new(None);
        let frame = |time, events, complete| {
            let mut id = Id::NULL;
            run(&ctx, time, events, |ui| {
                let trigger = ui.button("Menu");
                id = Popup::default_response_id(&trigger);
                let children = [DropdownItem::new("Date"), DropdownItem::new("Title")];
                let mut items = [DropdownItem::new("Other"); 12];
                items[1] = DropdownItem::new("Sort").children(&children).selected(true);
                items[2] = if complete {
                    DropdownItem::new("Complete").swatch(Color32::GREEN)
                } else {
                    DropdownItem::new("Downloading").swatch(Color32::RED)
                };
                GlassIconDropdownMenu::from_entry("...", "Menu", &DropdownEntry::new(&items))
                    .open(true)
                    .right_to_left(rtl)
                    .collapse_on_selection(false)
                    .content_version(complete)
                    .on_item_click(|_| panic!("a covered parent must not activate"))
                    .on_child_click(|index| clicked.set(Some(index)))
                    .show_at(&trigger);
            });
            ctx.data(|d| d.get_temp::<Reveal>(id.with("miuix.glass.reveal")))
                .unwrap()
                .picture
                .unwrap()
        };
        frame(0., vec![], false);
        let parent = frame(0.1, vec![], false);
        let mut state = State::load(&ctx, parent.scroll).unwrap();
        state.offset.y = 32.;
        state.store(&ctx, parent.scroll);
        frame(0.2, vec![], false);
        let forward = if rtl { Key::ArrowLeft } else { Key::ArrowRight };
        frame(0.3, key(forward), false);
        let initial = frame(0.4, vec![], false);
        let changed = frame(0.5, key(Key::ArrowDown), true);
        let swatch = |p: &super::Picture, color| {
            p.rows
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Path(path) if path.fill == color => Some(path.points[0]),
                    _ => None,
                })
                .unwrap()
        };
        assert_eq!(
            swatch(&initial, Color32::RED),
            swatch(&changed, Color32::GREEN)
        );
        assert_eq!(changed.scroll, parent.scroll);
        assert_eq!(State::load(&ctx, parent.scroll).unwrap().offset.y, 32.);
        let stable = frame(0.6, vec![], true);
        assert!(std::sync::Arc::ptr_eq(
            &changed.rows.shapes,
            &stable.rows.shapes
        ));
        frame(0.7, key(Key::Enter), true);
        assert_eq!(clicked.get(), Some((0, 1, 1)));
    }
}

#[test]
fn measured_icon_rows_use_local_type_and_reserve_the_unselected_tick() {
    use crate::typography::{TextStyle, TextStyles};
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let frame = |time, selected, large| {
        let mut id = Id::NULL;
        run(&ctx, time, vec![], |ui| {
            let styles = TextStyles {
                body1: TextStyle::new(if large { 32. } else { 12. }),
                ..TextStyles::of(ui)
            };
            styles.scope(ui, |ui| {
                let items = [DropdownItem::new("Measuring the width").selected(selected)];
                let menu =
                    GlassIconDropdownMenu::from_entry("…", "Sort", &DropdownEntry::new(&items))
                        .open(true)
                        .show(ui);
                id = Popup::default_response_id(&menu.response);
            });
        });
        let state = ctx
            .data(|d| d.get_temp::<Reveal>(id.with("miuix.glass.reveal")))
            .unwrap();
        let painted = state.picture.unwrap().area.size();
        assert_eq!(painted, ctx.read_response(id).unwrap().rect.size());
        painted
    };
    frame(0., false, true);
    let large = frame(0.5, false, true);
    assert_eq!(large, frame(0.6, true, true));
    let regular = frame(0.8, true, false);
    assert!(
        large.x > regular.x && large.y > regular.y,
        "{large:?} vs {regular:?}"
    );
    assert_eq!(regular, vec2(200., 60.));
}

#[test]
fn ignored_request_stays_live_then_accepting_releases_rows_in_the_same_frame() {
    let ctx = Context::default();
    let open = Cell::new(true);
    let accept = Cell::new(false);
    let log = RefCell::new(Vec::new());
    let items = [
        DropdownItem::new("Disabled").enabled(false),
        DropdownItem::new("Choose"),
    ];
    let frame = |time, events| {
        let mut id = Id::NULL;
        run(&ctx, time, events, |ui| {
            let anchor = ui.button("Options");
            id = Popup::default_response_id(&anchor);
            if ui
                .allocate_response(ui.available_size(), Sense::click())
                .clicked()
            {
                log.borrow_mut().push("page");
            }
            let result = GlassDropdownPopup::new(&anchor)
                .on_item_click(|index| {
                    assert_eq!(index, (0, 1));
                    log.borrow_mut().push("item");
                })
                .on_dismiss_request(|| {
                    log.borrow_mut().push("request");
                    if accept.get() {
                        open.set(false);
                    }
                })
                .on_dismiss_finished(|| log.borrow_mut().push("finished"))
                .show_controlled(open.get(), &[DropdownEntry::new(&items)]);
            if let Some(index) = result {
                assert_eq!(index, (0, 1));
            }
        });
        id
    };
    frame(0., vec![]);
    frame(0.03, vec![]);
    let id = frame(0.6, vec![]);
    let first = ctx.read_response(id).unwrap().rect.center_top() + vec2(0., 30.);
    let second = first + vec2(0., 44.);
    frame(0.61, mouse(first, true));
    frame(0.62, mouse(first, false));
    assert!(log.borrow().is_empty());
    frame(0.63, mouse(second, true));
    frame(0.64, mouse(second, false));
    assert_eq!(*log.borrow(), ["item", "request"]);
    assert!(Popup::is_id_open(&ctx, id));
    log.borrow_mut().clear();
    accept.set(true);
    frame(0.65, mouse(second, true));
    frame(0.66, mouse(second, false));
    assert!(!Popup::is_id_open(&ctx, id));
    frame(0.67, mouse(second, true));
    frame(0.68, mouse(second, false));
    assert_eq!(*log.borrow(), ["item", "request", "page"]);
    frame(1., vec![]);
    frame(2., vec![]);
    assert_eq!(*log.borrow(), ["item", "request", "page", "finished"]);
}

#[test]
fn repeated_custom_row_close_in_one_frame_requests_only_once() {
    let ctx = Context::default();
    let mut requests = 0;
    run(&ctx, 0., vec![], |ui| {
        let trigger = ui.button("Menu");
        GlassDropdownPopup::new(&trigger)
            .open(true)
            .on_dismiss_request(|| requests += 1)
            .show_content(|ui| {
                ui.label("Unavailable");
                ui.close();
            });
    });
    assert!(ctx.cumulative_pass_nr() > 1);
    assert_eq!(requests, 1);
}

#[test]
fn completion_can_reopen_the_same_controlled_menu_before_the_next_click() {
    for animate in [false, true] {
        let ctx = Context::default();
        if !animate {
            ctx.style_mut(|style| style.animation_time = 0.);
        }
        let visible = Cell::new(true);
        let finished = Cell::new(0);
        let selected = Cell::new(0);
        let frame = |time, events| {
            let mut id = Id::NULL;
            run(&ctx, time, events, |ui| {
                let anchor = ui.button("Menu");
                id = Popup::default_response_id(&anchor);
                GlassDropdownPopup::new(&anchor)
                    .open(visible.get())
                    .on_item_click(|_| selected.set(selected.get() + 1))
                    .on_dismiss_request(|| visible.set(false))
                    .on_dismiss_finished(|| {
                        finished.set(finished.get() + 1);
                        if finished.get() == 1 {
                            visible.set(true);
                        }
                    })
                    .show(&[DropdownEntry::new(&[DropdownItem::new("Again")])]);
            });
            id
        };
        frame(0., vec![]);
        let id = frame(0.8, vec![]);
        visible.set(false);
        frame(0.9, vec![]);
        if animate {
            frame(1.1, vec![]);
        }
        assert_eq!(finished.get(), 1);
        assert!(visible.get() && Popup::is_id_open(&ctx, id));
        // The callback has mounted a fresh arc in the very same frame.
        // egui hit-tests the last presented widgets before advancing the
        // spring. Their Response rects are still in unscaled layer space.
        let popup = ctx.read_response(id).unwrap();
        let local = popup.rect.center_top() + vec2(0., 30.);
        let transform = ctx.layer_transform_to_global(popup.layer_id);
        assert_eq!(transform.is_some(), animate);
        let row = transform.unwrap_or_default() * local;
        let clip = ctx
            .data(|d| d.get_temp::<Reveal>(id.with("miuix.glass.reveal")))
            .unwrap()
            .frame
            .unwrap();
        assert!(clip.contains(row));
        assert_eq!(clip.contains(local), !animate);
        frame(1.7, mouse(row, true));
        frame(1.72, mouse(row, false));
        assert_eq!(
            selected.get(),
            1,
            "animate={animate}, point={row:?}, clip={clip:?}"
        );
        assert!(!visible.get());
        frame(2., vec![]);
        frame(3., vec![]);
        assert_eq!(finished.get(), 2);
        assert!(!Popup::is_id_open(&ctx, id));
    }
}

#[test]
fn completing_menu_does_not_clear_a_reentrant_show_with_the_same_id() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut id = Id::NULL;
    let mut finished = 0;
    for (time, open) in [(0., true), (0.1, false)] {
        run(&ctx, time, vec![], |ui| {
            let anchor = ui.button("Menu");
            id = Popup::default_response_id(&anchor);
            GlassDropdownPopup::new(&anchor)
                .open(open)
                .on_dismiss_finished(|| {
                    finished += 1;
                    GlassDropdownPopup::new(&anchor)
                        .open(true)
                        .show_content(|ui| ui.label("Replacement"));
                })
                .show_content(|ui| ui.label("Original"));
        });
    }
    assert_eq!(finished, 1);
    assert!(Popup::is_id_open(&ctx, id));
    let state = ctx
        .data(|d| d.get_temp::<Reveal>(id.with("miuix.glass.reveal")))
        .unwrap();
    assert!(state.open && state.has_opened && state.picture.is_some());
}

#[test]
fn outside_click_is_owned_by_the_menu_until_its_request_is_accepted() {
    let ctx = Context::default();
    let shown = Cell::new(true);
    let accept = Cell::new(false);
    let requests = Cell::new(0);
    let page = Cell::new(0);
    let frame = |time, events| {
        run(&ctx, time, events, |ui| {
            let anchor = ui.button("Menu");
            if ui
                .allocate_response(ui.available_size(), Sense::click())
                .clicked()
            {
                page.set(page.get() + 1);
            }
            GlassDropdownPopup::new(&anchor)
                .open(shown.get())
                .on_dismiss_request(|| {
                    requests.set(requests.get() + 1);
                    if accept.get() {
                        shown.set(false);
                    }
                })
                .show_content(|ui| {
                    ui.label("Choose");
                });
        });
    };
    frame(0., vec![]);
    frame(0.8, vec![]);
    let outside = pos2(380., 610.);
    frame(1., mouse(outside, true));
    frame(1.01, mouse(outside, false));
    assert_eq!((requests.get(), page.get(), shown.get()), (1, 0, true));
    accept.set(true);
    frame(1.02, mouse(outside, true));
    frame(1.03, mouse(outside, false));
    assert_eq!((requests.get(), page.get(), shown.get()), (2, 0, false));
    frame(1.04, mouse(outside, true));
    frame(1.05, mouse(outside, false));
    assert_eq!((requests.get(), page.get()), (2, 1));
}

#[test]
fn back_on_the_first_submenu_pass_never_reaches_the_page() {
    for rtl in [false, true] {
        let ctx = Context::default();
        ctx.options_mut(|o| o.max_passes = 1.try_into().unwrap());
        ctx.style_mut(|s| s.animation_time = 0.);
        let children = [DropdownItem::new("Date")];
        let items = [DropdownItem::new("Sort").children(&children)];
        let (forward, reverse) = if rtl {
            (Key::ArrowLeft, Key::ArrowRight)
        } else {
            (Key::ArrowRight, Key::ArrowLeft)
        };
        let frame = |time, events| {
            run(&ctx, time, events, |ui| {
                let trigger = ui.button("Menu");
                GlassIconDropdownMenu::from_entry("...", "Options", &DropdownEntry::new(&items))
                    .right_to_left(rtl)
                    .open(true)
                    .on_dismiss_request(|| panic!("Back should close only the child"))
                    .show_at(&trigger);
                assert!(!ui.input_mut(crate::nav::take_discrete_back));
                assert!(!ui.input_mut(|i| i.consume_key(Modifiers::NONE, reverse)));
            });
            ctx.memory(|m| m.focused())
        };
        frame(0., vec![]);
        frame(0.1, vec![]);
        let parent = frame(0.2, vec![]).unwrap();
        frame(0.3, key(forward));
        frame(0.31, key(Key::Escape));
        assert_eq!(frame(0.4, vec![]), Some(parent));

        frame(0.5, key(forward));
        frame(0.6, vec![]);
        assert_ne!(frame(0.7, vec![]).unwrap(), parent);
        let mut back = key(reverse);
        back.extend(key(Key::BrowserBack));
        frame(0.8, back);
        assert_eq!(frame(0.9, vec![]), Some(parent));
    }
}

#[test]
fn side_button_exits_the_glass_submenu_before_requesting_parent_dismissal() {
    let ctx = Context::default();
    let requests = Cell::new(0);
    let children = [DropdownItem::new("Date"), DropdownItem::new("Name")];
    let items = [DropdownItem::new("Sort").children(&children)];
    let frame = |time, events| {
        run(&ctx, time, events, |ui| {
            let trigger = ui.button("Menu");
            GlassIconDropdownMenu::from_entry("…", "Options", &DropdownEntry::new(&items))
                .open(true)
                .on_dismiss_request(|| requests.set(requests.get() + 1))
                .show_at(&trigger);
        });
        ctx.memory(|m| m.focused())
    };
    let side = |pressed| Event::PointerButton {
        pos: pos2(240., 300.),
        button: PointerButton::Extra1,
        modifiers: Modifiers::NONE,
        pressed,
    };
    frame(0., vec![]);
    let parent = frame(0.8, vec![]).unwrap();
    frame(1., key(Key::ArrowRight));
    let child = frame(1.9, vec![]).unwrap();
    assert_ne!(parent, child);
    frame(2., vec![side(true)]);
    assert_eq!(frame(2.8, vec![]), Some(parent));
    frame(2.9, vec![side(false)]);
    assert_eq!(requests.get(), 0);
    frame(3., vec![side(true)]);
    assert_eq!(requests.get(), 1);
}

#[test]
fn back_keys_are_consumed_while_live_and_propagate_during_exit() {
    for back in [Key::BrowserBack, Key::Escape] {
        let ctx = Context::default();
        let shown = Cell::new(true);
        let requests = Cell::new(0);
        let page = Cell::new(0);
        let trigger = Cell::new(Id::NULL);
        let frame = |time, events| {
            run(&ctx, time, events, |ui| {
                let anchor = ui.button("Menu");
                trigger.set(anchor.id);
                GlassDropdownPopup::new(&anchor)
                    .open(shown.get())
                    .on_dismiss_request(|| {
                        requests.set(requests.get() + 1);
                        if requests.get() == 2 {
                            shown.set(false);
                        }
                    })
                    .show_content(|ui| {
                        ui.label("Choose");
                    });
                if ui.input_mut(|i| i.consume_key(Modifiers::NONE, back)) {
                    page.set(page.get() + 1);
                }
            });
        };
        frame(0., vec![]);
        frame(0.8, vec![]);
        frame(1., key(back));
        assert_eq!(
            (requests.get(), page.get(), shown.get()),
            (1, 0, true),
            "{back:?}"
        );
        frame(1.01, key(back));
        assert_eq!(
            (requests.get(), page.get(), shown.get()),
            (2, 0, false),
            "{back:?}"
        );
        assert!(ctx.memory(|m| m.has_focus(trigger.get())));
        frame(1.02, key(back));
        assert_eq!((requests.get(), page.get()), (2, 1), "{back:?}");
    }
}

#[test]
fn a_scaled_dropdown_distinguishes_disabled_visible_and_clipped_rows() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let selected = Cell::new(None);
    let requests = Cell::new(0);
    let items = [
        DropdownItem::new("Disabled").enabled(false),
        DropdownItem::new("Visible"),
        DropdownItem::new("Clipped"),
    ];
    let frame = |time, events| {
        let mut id = Id::NULL;
        run(&ctx, time, events, |ui| {
            let trigger = ui.button("Menu");
            id = Popup::default_response_id(&trigger);
            GlassDropdownPopup::new(&trigger)
                .open(true)
                .back_progress(0.5)
                .collapse_on_selection(false)
                .on_item_click(|index| selected.set(Some(index)))
                .on_dismiss_request(|| requests.set(requests.get() + 1))
                .show(&[DropdownEntry::new(&items)]);
        });
        id
    };
    frame(0., vec![]);
    let id = frame(0.1, vec![]);
    let popup = ctx.read_response(id).unwrap();
    let transform = ctx.layer_transform_to_global(popup.layer_id).unwrap();
    let clip = ctx
        .data(|d| d.get_temp::<Reveal>(id.with("miuix.glass.reveal")))
        .unwrap()
        .frame
        .unwrap();
    let rows = popup.rect.shrink2(vec2(0., 8.));
    let [disabled, visible, hidden] = [0, 1, 2].map(|i| {
        transform
            * (rows.center_top() + vec2(0., rows.height() * (i as f32 + 0.5) / items.len() as f32))
    });
    assert!(clip.contains(disabled) && clip.contains(visible));
    assert!(!clip.contains(hidden));
    let click = |time, point| {
        frame(time, mouse(point, true));
        frame(time + 0.01, mouse(point, false));
    };
    click(0.2, disabled);
    assert_eq!((selected.get(), requests.get()), (None, 0));
    click(0.3, hidden);
    assert_eq!((selected.get(), requests.get()), (None, 1));
    click(0.4, visible);
    assert_eq!((selected.get(), requests.get()), (Some((0, 1)), 1));
}

#[test]
fn preview_clips_live_rows_to_the_same_fraction_as_the_painted_arc() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let clicks = Cell::new(0);
    let requests = Cell::new(0);
    let frame = |time, events, back| {
        let mut last = None;
        let mut id = Id::NULL;
        run(&ctx, time, events, |ui| {
            let anchor = ui.button("Menu");
            id = Popup::default_response_id(&anchor);
            GlassDropdownPopup::new(&anchor)
                .open(true)
                .back_progress(back)
                .on_dismiss_request(|| requests.set(requests.get() + 1))
                .show_content(|ui| {
                    for _ in 0..3 {
                        let hit =
                            ui.allocate_response(vec2(ui.available_width(), 60.), Sense::click());
                        if hit.clicked() {
                            clicks.set(clicks.get() + 1);
                        }
                        last = Some(hit);
                    }
                });
        });
        let panel = ctx
            .data(|d| d.get_temp::<Reveal>(id.with("miuix.glass.reveal")))
            .unwrap()
            .frame
            .unwrap();
        (panel, last.unwrap())
    };
    frame(0., vec![], 0.);
    let (full, last) = frame(0.1, vec![], 0.);
    let pos = last.rect.center();
    assert!(full.contains(pos));
    let (panel, clipped) = frame(0.2, vec![], 0.5);
    assert!(!panel.contains(pos));
    assert!(!clipped.interact_rect.is_positive());
    let transform = ctx.layer_transform_to_global(clipped.layer_id).unwrap();
    assert!((transform * full.min).distance(panel.min) < 0.01);
    assert!(((transform * full).width() - panel.width()).abs() < 0.01);
    frame(0.3, mouse(pos, true), 0.5);
    frame(0.31, mouse(pos, false), 0.5);
    assert_eq!((requests.get(), clicks.get()), (1, 0));
    frame(0.4, vec![], 0.);
    assert!(ctx.layer_transform_to_global(last.layer_id).is_none());
    frame(0.5, mouse(pos, true), 0.);
    frame(0.51, mouse(pos, false), 0.);
    assert_eq!(clicks.get(), 1);
}

#[test]
fn glass_wheel_scroll_stays_in_the_open_host_and_releases_on_exit() {
    let host = Rect::from_min_max(pos2(20., 20.), pos2(260., 640.));
    let wheel = |pos| {
        vec![
            Event::PointerMoved(pos),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0., -4.),
                modifiers: Modifiers::NONE,
            },
        ]
    };
    for secondary in [false, true] {
        let ctx = Context::default();
        let frame = |time, events, open| {
            let mut outer = 0.;
            let mut top = None;
            run(&ctx, time, events, |ui| {
                let area = egui::ScrollArea::vertical().show(ui, |ui| {
                    let anchor = ui.button("Menu");
                    let rows = |ui: &mut Ui| {
                        let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 900.));
                        top = Some(rect.top());
                    };
                    let sizing = super::GlassPopupSizing {
                        max_height: 160.,
                        ..Default::default()
                    };
                    if secondary {
                        let mut shown = open;
                        crate::GlassSecondaryPopup::new("child", anchor.rect)
                            .window_bounds(host)
                            .sizing(sizing)
                            .show(ui.ctx(), &mut shown, rows);
                    } else {
                        GlassDropdownPopup::new(&anchor)
                            .window_bounds(host)
                            .sizing(sizing)
                            .open(open)
                            .show_content(rows);
                    }
                    ui.allocate_space(vec2(360., 1200.));
                });
                outer = area.state.offset.y;
            });
            (outer, top)
        };
        frame(0., vec![], true);
        let (_, top) = frame(1., vec![], true);
        frame(1.1, wheel(pos2(120., 110.)), true);
        let (outer, scrolled) = frame(1.2, vec![], true);
        assert!(
            scrolled.unwrap() < top.unwrap(),
            "popup rows get the wheel first"
        );
        assert_eq!(outer, 0.);
        let backdrop = pos2(120., 550.);
        assert_eq!(frame(1.3, wheel(backdrop), true).0, 0.);
        let adjacent = frame(1.4, wheel(pos2(320., 550.)), true).0;
        assert!(adjacent > 0., "outside the host the page stays scrollable");
        assert!(frame(1.5, wheel(backdrop), false).0 > adjacent);
    }
}

#[test]
fn an_interrupted_exit_keeps_scroll_but_a_finished_exit_drops_it() {
    use egui::scroll_area::State;
    let ctx = Context::default();
    let frame = |time, open| {
        let mut id = Id::NULL;
        run(&ctx, time, vec![], |ui| {
            let anchor = ui.button("Menu");
            id = Popup::default_response_id(&anchor);
            GlassDropdownPopup::new(&anchor)
                .open(open)
                .show_content(|ui| {
                    ui.allocate_space(vec2(ui.available_width(), 900.));
                });
        });
        ctx.data(|d| d.get_temp::<Reveal>(id.with("miuix.glass.reveal")))
            .and_then(|state| state.picture.map(|p| p.scroll))
    };
    frame(0., true);
    let scroll = frame(1., true).unwrap();
    let mut state = State::load(&ctx, scroll).unwrap();
    state.offset.y = 130.;
    state.store(&ctx, scroll);
    frame(1.01, false);
    frame(1.05, false);
    assert_eq!(frame(1.06, true), Some(scroll));
    assert_eq!(State::load(&ctx, scroll).unwrap().offset.y, 130.);
    frame(2., true);
    frame(2.01, false);
    assert!(frame(3., false).is_none());
    assert!(State::load(&ctx, scroll).is_none());
    let reopened = frame(4., true).unwrap();
    assert_eq!(State::load(&ctx, reopened).unwrap().offset.y, 0.);
}

#[test]
fn interrupted_exit_uses_raw_bounds_and_latest_completion_once() {
    let ctx = Context::default();
    let finished = RefCell::new(Vec::new());
    let frame = |time, open, back, generation| {
        let mut id = Id::NULL;
        run(&ctx, time, vec![], |ui| {
            let anchor = ui.button("Options");
            id = Popup::default_response_id(&anchor);
            GlassDropdownPopup::new(&anchor)
                .open(open)
                .back_progress(back)
                .on_dismiss_request(|| panic!("programmatic close"))
                .on_dismiss_finished(|| {
                    finished.borrow_mut().push(generation);
                    ctx.request_discard("settled popup removed");
                })
                .show_content(|ui| {
                    assert!(open);
                    ui.label("Retained contents");
                });
        });
        ctx.data(|data| data.get_temp::<Reveal>(id.with("miuix.glass.reveal")))
    };
    assert!(frame(0., false, 0., 0).is_none());
    frame(0.1, true, 0., 1);
    let preview = frame(0.8, true, 1., 1).unwrap();
    assert_eq!(preview.back.popup_fraction(preview.progress), 0.);
    assert_eq!(preview.progress, 1.);
    frame(0.81, false, 0., 2);
    let partial = frame(0.86, false, 0., 2).unwrap();
    assert!(partial.progress > 0. && partial.progress < 1.);
    assert_eq!(partial.back.progress(), 1.);
    let reversed = frame(0.87, true, 0., 3).unwrap();
    assert_eq!(partial.progress, reversed.progress);
    assert_eq!(partial.speed, reversed.speed);
    assert_eq!(reversed.back.progress(), 0.);
    frame(1.6, true, 0., 3);
    frame(1.61, false, 0., 4);
    assert!(finished.borrow().is_empty());
    // The arc spring has crossed zero while the 200ms fade still runs.
    assert!(frame(1.77, false, 0., 5).is_none());
    frame(2., false, 0., 6);
    assert_eq!(*finished.borrow(), [5]);
}

#[test]
fn immediate_exit_and_never_opened_sibling_finish_independently() {
    for animate in [true, false] {
        let ctx = Context::default();
        if !animate {
            ctx.style_mut(|s| s.animation_time = 0.);
        }
        let mut finished = Vec::new();
        for (frame, shown) in [None, Some(0), None, None, Some(1), None, None]
            .into_iter()
            .enumerate()
        {
            run(&ctx, frame as f64 * 0.016, vec![], |ui| {
                for n in 0..2 {
                    let anchor = ui.button("Menu");
                    GlassDropdownPopup::new(&anchor)
                        .on_dismiss_finished(|| finished.push(n))
                        .show_controlled(
                            shown == Some(n),
                            &[DropdownEntry::new(&[DropdownItem::new("Choose")])],
                        );
                }
            });
        }
        assert_eq!(finished, [0, 1]);
    }
}

#[test]
fn preference_outside_and_back_request_dismissal_without_mutating_visibility() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let requests = Cell::new(0);
    let finishes = Cell::new(0);
    let mut index = 0;
    let mut frame = |time, events, open| {
        run(&ctx, time, events, |ui| {
            let result = GlassDropdownPreference::new("Quality", &mut index, &["Normal", "High"])
                .open(open)
                .on_dismiss_request(|| requests.set(requests.get() + 1))
                .on_dismiss_finished(|| finishes.set(finishes.get() + 1))
                .show(ui);
            assert_eq!(result.expanded, open);
        });
    };
    frame(0., vec![], true);
    frame(0.1, vec![], true);
    let outside = pos2(370., 510.);
    frame(0.2, mouse(outside, true), true);
    frame(0.3, mouse(outside, false), true);
    frame(0.4, key(Key::Escape), true);
    frame(0.5, key(Key::BrowserBack), true);
    assert_eq!((requests.get(), finishes.get()), (3, 0));
    frame(0.6, vec![], false);
    frame(0.7, vec![], false);
    assert_eq!((requests.get(), finishes.get()), (3, 1));
}

#[test]
fn preference_only_hides_the_trailing_value_and_preview_can_restore_it() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut index = 1;
    let mut frame = |time, open, back| {
        let mut labels = Vec::new();
        run(&ctx, time, vec![], |ui| {
            GlassDropdownPreference::new("Quality", &mut index, &["Normal", "High"])
                .open(open)
                .back_progress(back)
                .show(ui);
            labels = ctx.graphics(|g| {
                g.get(ui.layer_id())
                    .unwrap()
                    .all_entries()
                    .filter_map(|entry| {
                        if let egui::Shape::Text(text) = &entry.shape {
                            Some(text.galley.text().to_owned())
                        } else {
                            None
                        }
                    })
                    .collect::<Vec<_>>()
            });
        });
        assert!(labels.iter().any(|text| text == "Quality"));
        labels.iter().any(|text| text == "High")
    };
    assert!(frame(0., false, 0.));
    assert!(!frame(0.1, true, 0.));
    assert!(frame(0.2, true, 1.));
    assert!(!frame(0.3, true, 0.));
    assert!(frame(0.4, false, 0.));
}

#[test]
fn preference_filters_only_the_fading_value_at_display_density() {
    let ctx = Context::default();
    ctx.set_pixels_per_point(2.);
    ctx.style_mut(|s| s.animation_time = 0.);
    super::set_glass_popup_filter(&ctx, |painter, slot, _, alpha, radius| {
        // The popup itself has an independent foreground filter.
        if painter.layer_id().order != egui::Order::Background {
            return;
        }
        let labels = painter.ctx().graphics(|g| {
            g.get(painter.layer_id())
                .unwrap()
                .all_entries()
                .skip(slot.0 + 1)
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        });
        assert_eq!(labels, ["High"]);
        painter
            .ctx()
            .data_mut(|data| data.insert_temp(Id::new("value filter"), (alpha, radius)));
    });
    let frame = |time, back| {
        run(&ctx, time, vec![], |ui| {
            GlassDropdownPreference::new("Quality", &mut 1, &["Normal", "High"])
                .summary("Choose an option")
                .open(true)
                .back_progress(back)
                .show(ui);
        });
        ctx.data_mut(|d| d.remove_temp::<(f32, f32)>(Id::new("value filter")))
    };
    assert_eq!(frame(0., 0.), None);
    assert_eq!(frame(0.1, 0.5), Some((0.5, 4.)));
    assert_eq!(frame(0.2, 1.), None);
}

#[test]
fn icon_click_keeps_empty_source_group_indices_and_current_selection() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let clicks = RefCell::new(Vec::new());
    let items = [DropdownItem::new("Name").selected(true)];
    let groups = [DropdownEntry::new(&[]), DropdownEntry::new(&items)];
    let frame = |time, events| {
        run(&ctx, time, events, |ui| {
            let result = GlassIconDropdownMenu::new("…", "Sort", &groups)
                .open(true)
                .on_item_click(|index| clicks.borrow_mut().push(index))
                .on_dismiss_request(|| panic!("two groups must not collapse by default"))
                .show(ui);
            assert!(result.expanded);
        });
    };
    frame(0., vec![]);
    frame(0.1, vec![]);
    frame(0.2, key(Key::Enter));
    frame(0.3, key(Key::Space));
    assert_eq!(*clicks.borrow(), [(1, 0), (1, 0)]);
}

#[test]
fn inline_child_back_returns_to_primary_and_only_a_leaf_requests_dismissal() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let log = RefCell::new(Vec::new());
    let children = [
        DropdownItem::new("Disabled").enabled(false),
        DropdownItem::new("Name"),
    ];
    let items = [DropdownItem::new("Sort").children(&children)];
    let frame = |time, events, open| {
        run(&ctx, time, events, |ui| {
            let trigger = ui.button("Menu");
            let result =
                GlassIconDropdownMenu::from_entry("…", "Options", &DropdownEntry::new(&items))
                    .open(open)
                    .on_item_click(|_| panic!("submenu trigger is not a leaf"))
                    .on_child_click(|index| {
                        assert_eq!(index, (0, 0, 1));
                        log.borrow_mut().push("child");
                    })
                    .on_dismiss_request(|| log.borrow_mut().push("request"))
                    .on_dismiss_finished(|| log.borrow_mut().push("finished"))
                    .show_at(&trigger);
            assert_eq!(result.expanded, open);
        });
    };
    frame(0., vec![], true);
    frame(0.1, vec![], true);
    frame(0.2, key(Key::ArrowRight), true);
    frame(0.3, key(Key::BrowserBack), true);
    assert!(log.borrow().is_empty());
    frame(0.4, key(Key::ArrowRight), true);
    frame(0.5, vec![], true);
    frame(0.6, key(Key::Enter), true);
    assert_eq!(*log.borrow(), ["child", "request"]);
    frame(0.7, vec![], false);
    assert_eq!(*log.borrow(), ["child", "request", "finished"]);
}

#[test]
fn identical_glass_anchors_own_separate_transforms_and_unmount_cleanly() {
    use egui::ViewportId;
    for secondary in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let child = ViewportId::from_hash_of("second glass host");
        let draw = |viewport_id, preview| {
            let mut input = RawInput {
                viewport_id,
                ..Default::default()
            };
            input.viewports.entry(child).or_default().parent = Some(ViewportId::ROOT);
            let mut layer = None;
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let bounds = Rect::from_min_size(pos2(160., 120.), vec2(200., 52.));
                    let anchor = ui.interact(bounds, Id::new("same menu"), Sense::click());
                    let content =
                        |ui: &mut Ui| ui.allocate_response(vec2(160., 44.), Sense::click());
                    let mut open = true;
                    let menu = if secondary {
                        let icon = Rect::from_center_size(bounds.center(), vec2(44., 44.));
                        crate::GlassSecondaryPopup::new("same submenu", bounds)
                            .primary(Popup::default_response_id(&anchor), icon, 1. - preview)
                            .show(ctx, &mut open, content)
                    } else {
                        GlassDropdownPopup::new(&anchor)
                            .open(true)
                            .back_progress(preview)
                            .show_content(content)
                    }
                    .unwrap();
                    layer = Some(menu.inner.layer_id);
                });
            });
            layer.unwrap()
        };
        draw(ViewportId::ROOT, 0.);
        draw(child, 0.25);
        let other = draw(child, 0.25);
        let transform = ctx.layer_transform_to_global(other).unwrap();
        let root = draw(ViewportId::ROOT, 0.5);
        assert_ne!(root, other);
        assert_eq!(ctx.layer_transform_to_global(other), Some(transform));
        assert!(ctx.layer_transform_to_global(root).is_some());
        let _ = ctx.run(RawInput::default(), |_| {});
        assert!(ctx.layer_transform_to_global(other).is_none());
        assert!(ctx.layer_transform_to_global(root).is_none());
    }
}

#[test]
fn unmounting_a_submenu_or_its_viewport_releases_pending_keyboard_focus() {
    use egui::ViewportId;
    let ctx = Context::default();
    ctx.options_mut(|o| o.max_passes = 1.try_into().unwrap());
    ctx.style_mut(|s| s.animation_time = 0.);
    let other = ViewportId::from_hash_of("second glass menu");
    let children = [DropdownItem::new("Date"), DropdownItem::new("Name")];
    let items = [DropdownItem::new("Sort").children(&children)];
    let _ = ctx.run(RawInput::default(), |_| {});
    let pending = |id| ctx.data(|d| d.get_temp::<Option<(u64, Id)>>(id).flatten());
    let navigate = |viewport_id| {
        let frame = |events| {
            let mut input = RawInput {
                viewport_id,
                events,
                ..Default::default()
            };
            input.viewports.entry(other).or_default().parent = Some(ViewportId::ROOT);
            let mut focused = None;
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let trigger = ui.button("Menu");
                    GlassIconDropdownMenu::from_entry(
                        "...",
                        "Options",
                        &DropdownEntry::new(&items),
                    )
                    .open(true)
                    .show_at(&trigger);
                    focused = ctx
                        .memory(|m| m.focused())
                        .and_then(|id| ctx.read_response(id));
                });
            });
            focused
        };
        frame(vec![]);
        frame(vec![]);
        let parent = frame(vec![]).unwrap();
        frame(key(Key::ArrowRight));
        frame(vec![]);
        let first = frame(vec![]).unwrap();
        assert_ne!(parent.layer_id, first.layer_id);
        let second = frame(key(Key::ArrowDown)).unwrap();
        assert_ne!(first.id, second.id);
        let key = first.layer_id.id.with("glass.focus");
        let key = if viewport_id == ViewportId::ROOT {
            key
        } else {
            key.with(viewport_id)
        };
        assert_eq!(pending(key).unwrap().1, second.id);
        key
    };

    let child_key = navigate(other);
    let root_key = navigate(ViewportId::ROOT);
    assert_ne!(root_key, child_key);
    assert!(pending(child_key).is_some());
    let _ = ctx.run(RawInput::default(), |_| {
        assert!(
            pending(child_key).is_none(),
            "the second viewport was removed"
        );
        assert!(
            pending(root_key).is_some(),
            "the root still owns its correction"
        );
    });
    assert!(pending(root_key).is_none(), "the parent menu left the page");
}

#[test]
fn child_viewport_row_close_releases_the_shifted_hit_map_after_one_pass() {
    use egui::ViewportId;
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    ctx.options_mut(|options| options.max_passes = 1.try_into().unwrap());
    let child = ViewportId::from_hash_of("automatic glass host");
    let input = || {
        let mut input = RawInput {
            viewport_id: child,
            ..Default::default()
        };
        input.viewports.entry(child).or_default().parent = Some(ViewportId::ROOT);
        input
    };
    let _ = ctx.run(RawInput::default(), |_| {});
    let mut layer = None;
    for step in 0..3 {
        let _ = ctx.run(input(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let anchor = ui.button("Menu");
                let id = Popup::default_response_id(&anchor);
                if step == 0 {
                    Popup::open_id(ctx, id);
                }
                let menu = GlassDropdownPopup::new(&anchor)
                    .show_content(|ui| {
                        let row = ui.button("Done");
                        if step == 2 {
                            ui.close();
                        }
                        row
                    })
                    .unwrap();
                assert_eq!(Popup::is_id_open(ctx, id), step != 2);
                layer = Some(menu.inner.layer_id);
            });
        });
    }
    let layer = layer.unwrap();
    assert!(ctx.layer_transform_to_global(layer).is_some());
    let _ = ctx.run(input(), |_| {});
    assert!(ctx.layer_transform_to_global(layer).is_none());
}

#[test]
fn dropdown_stays_alive_until_the_raw_arc_radius_reaches_one_thousandth() {
    let mut state = Reveal {
        dropdown: true,
        ..Default::default()
    };
    state.progress = 0.001;
    assert!(state.collapsed());
    state.progress = 0.0005;
    assert!(state.collapsed());
    state.progress = 0.0001;
    assert!(state.collapsed());
    state.progress = 0.0015;
    assert!(!state.collapsed());
}

#[test]
fn rapid_clicking_across_open_and_exit_transitions_never_sticks_open() {
    for step_ms in [16u64, 32, 48, 64, 96, 128, 160, 192, 224] {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 1.0);
        let row = Cell::new(Rect::NOTHING);
        let popup = Cell::new(Id::NULL);
        let shown = Cell::new(false);
        let finishes = Cell::new(0);
        let frame = |time: f64, events: Vec<Event>| {
            run(&ctx, time, events, |ui| {
                let result =
                    GlassDropdownPreference::new("Log level", &mut 0, &["Debug", "Warn", "Error"])
                        .on_dismiss_finished(|| finishes.set(finishes.get() + 1))
                        .show(ui);
                row.set(result.response.rect);
                popup.set(Popup::default_response_id(&result.response));
                shown.set(result.expanded);
            });
            let id = popup.get();
            let state = ctx.data(|d| d.get_temp::<Reveal>(super::reveal_key(&ctx, id)));
            let live = state.as_ref().is_some_and(|state| state.open);
            assert_eq!(
                shown.get(),
                live,
                "expanded state diverged from the popup at {step_ms}ms cadence"
            );
            state
        };
        frame(0., vec![]);
        let center = row.get().center();
        let step = step_ms as f64 / 1000.;
        let mut time = 0.1;
        for _ in 0..6 {
            frame(time, mouse(center, true));
            frame(time + 0.001, mouse(center, false));
            time += step;
        }
        assert!(!shown.get(), "six clicks must leave the row collapsed");
        let mut settle = time;
        for _ in 0..25 {
            settle += 0.05;
            frame(settle, vec![]);
        }
        assert!(!Popup::is_id_open(&ctx, popup.get()));
        assert!(
            ctx.data(|d| d.get_temp::<Reveal>(super::reveal_key(&ctx, popup.get())))
                .is_none(),
            "the popup must finish dismissing after the {step_ms}ms burst"
        );

        // A fresh click must reliably reopen and close it again.
        frame(settle + 0.05, mouse(center, true));
        frame(settle + 0.06, mouse(center, false));
        assert!(shown.get());
        settle += 0.06;
        for _ in 0..25 {
            settle += 0.05;
            let state = frame(settle, vec![]);
            if settle > 1.4 {
                assert!(state.as_ref().is_some_and(|state| state.picture.is_some()));
            }
        }
        let before_close = finishes.get();
        frame(settle + 0.05, mouse(center, true));
        frame(settle + 0.06, mouse(center, false));
        assert!(!shown.get());
        settle += 0.06;
        for _ in 0..25 {
            settle += 0.05;
            frame(settle, vec![]);
        }
        assert!(
            ctx.data(|d| d.get_temp::<Reveal>(super::reveal_key(&ctx, popup.get())))
                .is_none(),
            "the reopened popup must dismiss cleanly after {step_ms}ms cadence"
        );
        assert_eq!(finishes.get(), before_close + 1);
    }
}

#[test]
fn immediate_double_tap_before_the_popup_settles_can_still_reopen() {
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 1.0);
    let row = Cell::new(Rect::NOTHING);
    let popup = Cell::new(Id::NULL);
    let shown = Cell::new(false);
    let frame = |time: f64, events: Vec<Event>| {
        run(&ctx, time, events, |ui| {
            let result =
                GlassDropdownPreference::new("Log level", &mut 0, &["Debug", "Warn"]).show(ui);
            row.set(result.response.rect);
            popup.set(Popup::default_response_id(&result.response));
            shown.set(result.expanded);
        });
    };
    frame(0., vec![]);
    let center = row.get().center();
    frame(0.1, mouse(center, true));
    frame(0.11, mouse(center, false));
    assert!(shown.get());
    frame(0.126, mouse(center, true));
    frame(0.136, mouse(center, false));
    assert!(!shown.get());
    let mut time = 0.136;
    for _ in 0..30 {
        time += 0.05;
        frame(time, vec![]);
    }
    assert!(
        ctx.data(|d| d.get_temp::<Reveal>(super::reveal_key(&ctx, popup.get())))
            .is_none()
    );
    frame(time + 0.05, mouse(center, true));
    frame(time + 0.06, mouse(center, false));
    assert!(shown.get());
    assert!(
        ctx.data(|d| d.get_temp::<Reveal>(super::reveal_key(&ctx, popup.get())))
            .is_some()
    );
}
