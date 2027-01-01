// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{
    CentralPanel, Color32, Key, Modifiers, PointerButton, Pos2, RawInput, Shape, TouchPhase,
};

fn host() -> Rect {
    Rect::from_min_size(Pos2::ZERO, vec2(400., 600.))
}

fn anchor() -> Rect {
    Rect::from_min_size(pos2(100., 150.), vec2(180., 48.))
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn live_submenu_follows_the_relaid_out_row_and_freezes_the_last_valid_bounds() {
    let ctx = Context::default();
    let frame = |time, row, mut open| {
        let mut state = None;
        let _ = ctx.run(
            RawInput {
                time: Some(time),
                screen_rect: Some(host()),
                ..Default::default()
            },
            |ctx| {
                let popup = GlassSecondaryPopup::new("moved", row);
                let id = popup.id.with("state");
                let _ = popup.show(ctx, &mut open, |ui| {
                    ui.label("Sort");
                });
                state = ctx.data(|d| d.get_temp::<State>(id));
            },
        );
        state.unwrap().anchor.unwrap()
    };
    let moved = anchor().translate(vec2(10., 70.));
    assert_eq!(frame(0., anchor(), true), anchor());
    ctx.set_pixels_per_point(1.5);
    assert_eq!(frame(0.8, moved, true), moved);
    assert_eq!(frame(0.9, anchor(), false), moved);
}

#[test]
fn start_edge_tracks_direction_and_fits_the_host() {
    let size = vec2(220., 176.);
    for (rtl, x) in [(false, 100.), (true, 60.)] {
        let panel = place_glass_secondary_popup(anchor(), size, 12., host(), rtl);
        assert_eq!(panel.min, pos2(x, 150.));
        let end = place_glass_secondary_popup(
            anchor().translate(vec2(240., 370.)),
            size,
            12.,
            host(),
            rtl,
        );
        assert_eq!(end.max, pos2(388., 588.));
    }
    let small = place_glass_secondary_popup(anchor(), Vec2::splat(900.), 12., host(), false);
    assert_eq!(small, host().shrink(12.));
}

#[test]
fn cascade_measures_every_row_and_uses_the_primary_as_a_minimum() {
    use crate::{Colors, DropdownItem, glass_popup::dropdown_row};
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let wide = Rect::from_min_size(pos2(20., 30.), vec2(620., 500.));
    let row = Rect::from_min_size(pos2(240., 92.), vec2(204., 52.));
    let trigger = Rect::from_min_size(pos2(405., 42.), vec2(44., 44.));
    let render = |host, rtl, long| {
        let mut bounds = Rect::NOTHING;
        let mut open = true;
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(wide),
                ..Default::default()
            },
            |ctx| {
                let result = GlassSecondaryPopup::new("intrinsic width", row)
                    .primary(Id::new("parent"), trigger, 1.)
                    .window_bounds(host)
                    .right_to_left(rtl)
                    .max_height(112.)
                    .show(ctx, &mut open, |ui| {
                        let colors = Colors::of(ui);
                        for _ in 0..4 {
                            let _ =
                                dropdown_row(ui, DropdownItem::new("Short"), &colors, None, rtl);
                        }
                        if long {
                            // Even a summary below the viewport participates in measurement.
                            let item = DropdownItem::new("Next").summary(
                                "A secondary option that needs far more space than its parent",
                            );
                            let _ = dropdown_row(ui, item, &colors, None, rtl);
                        }
                    })
                    .unwrap();
                bounds = result.response.rect;
            },
        );
        bounds
    };
    for rtl in [false, true] {
        let expanded = render(wide, rtl, true);
        assert_eq!(expanded.width(), 288.);
        if rtl {
            assert_eq!(expanded.right(), row.right());
        } else {
            assert_eq!(expanded.left(), row.left());
        }
        let narrow = Rect::from_min_size(pos2(160., 70.), vec2(260., 300.));
        let bounded = render(narrow, rtl, true);
        assert_eq!(bounded.width(), narrow.width() - 24.);
        assert!(narrow.shrink(12.).contains_rect(bounded));
        assert_eq!(render(wide, rtl, false).width(), row.width());
    }
}

#[test]
fn clip_starts_at_the_row_with_both_vertical_paddings() {
    let end = Rect::from_min_size(pos2(80., 100.), vec2(240., 320.));
    let start = secondary_popup_rect(anchor(), end, 6., 14., 0.);
    assert_eq!(start.min, pos2(100., 144.));
    assert_eq!(start.max, pos2(280., 212.));
    assert_eq!(
        secondary_popup_rect(anchor(), end, 6., 14., 0.5).min,
        pos2(90., 122.)
    );
    assert_eq!(secondary_popup_rect(anchor(), end, 6., 14., 1.), end);
}

#[test]
fn interrupted_spring_and_cancelled_predictive_back_are_continuous() {
    let mut motion = Motion::default();
    motion.update(0., true, 0., true);
    motion.update(0.1, true, 0., true);
    let before = motion.fraction();
    assert!(before > 0. && before < 1.);
    motion.update(0.1, false, 0., true);
    assert_eq!(motion.fraction(), before);
    motion.update(0.11, true, 0., true);
    motion.update(1., true, 0.6, true);
    assert!((motion.fraction() - 0.4).abs() < 0.001);
    motion.update(1.1, true, 0., true);
    assert!(motion.fraction() > 0.4 && motion.fraction() < 1.);
    motion.update(2., true, 0., true);
    assert_eq!(motion.fraction(), 1.);
    motion.update(2., false, 0., false);
    assert_eq!(motion.fraction(), 0.);
}

#[test]
fn reopening_after_committed_back_resets_only_the_gesture() {
    let mut motion = Motion::default();
    motion.update(0., true, 0., true);
    motion.update(1., true, 0.75, true);
    motion.update(1.01, false, 0., true);
    motion.update(1.06, false, 0., true);
    let (progress, velocity) = (motion.progress, motion.velocity);
    assert!(progress > 0. && progress < 1.);
    assert_eq!(motion.fraction(), progress * 0.25);
    motion.update(1.07, true, 0., true);
    assert_eq!((motion.fraction(), motion.velocity), (progress, velocity));
    assert_eq!((motion.back, motion.back_velocity), (0., 0.));
}

#[test]
fn cancellation_is_scoped_to_the_contact_that_pressed_the_backdrop() {
    let mut state = State {
        frame: Some(anchor()),
        ..Default::default()
    };
    let pos = pos2(50., 400.);
    let touch = |id, phase| Event::Touch {
        device_id: egui::TouchDeviceId(1),
        id: egui::TouchId(id),
        phase,
        pos,
        force: None,
    };
    for (cancel, dismiss) in [(1, false), (2, true)] {
        assert!(!state.outside_release(&[touch(1, TouchPhase::Start), button(pos, true)], host(),));
        assert_eq!(
            state.outside_release(
                &[touch(cancel, TouchPhase::Cancel), button(pos, false)],
                host(),
            ),
            dismiss
        );
    }
}

#[test]
fn single_pass_reflow_moves_the_ime_with_the_scaled_submenu() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    ctx.options_mut(|o| o.max_passes = 1.try_into().unwrap());
    let editor = Id::new("submenu editor");
    let row = anchor().translate(vec2(0., 346.));
    let trigger = Rect::from_min_size(pos2(30., 40.), Vec2::splat(36.));
    let mut open = true;
    let mut text = String::from("a");
    let mut frame = |expanded, events| {
        let out = ctx.run(
            RawInput {
                screen_rect: Some(host()),
                events,
                ..Default::default()
            },
            |ctx| {
                let _ = GlassSecondaryPopup::new("editor", row)
                    .primary(Id::new("primary"), trigger, 0.5)
                    .show(ctx, &mut open, |ui| {
                        ui.add(
                            crate::GlassTextField::new(&mut text)
                                .id(editor)
                                .single_line(true),
                        );
                        if expanded {
                            ui.allocate_space(vec2(80., 160.));
                        }
                    });
            },
        );
        out.platform_output.ime
    };
    let _ = frame(false, vec![]);
    let _ = frame(false, vec![]);
    ctx.memory_mut(|m| m.request_focus(editor));
    let old = frame(false, vec![]).unwrap();
    let mark = Event::Ime(egui::ImeEvent::Preedit("mi".into()));
    let moved = frame(true, vec![mark]).unwrap();
    let settled = frame(true, vec![]).unwrap();
    assert!(settled.rect.top() < old.rect.top() - 20.);
    assert!(moved.rect.min.distance(settled.rect.min) < 0.05);
    assert!(moved.cursor_rect.min.distance(settled.cursor_rect.min) < 0.05);
}

#[test]
fn submenu_hit_layer_follows_the_trigger_while_both_levels_expand() {
    let ctx = Context::default();
    let trigger = Rect::from_min_size(pos2(30., 40.), Vec2::splat(36.));
    let id = Id::new("primary");
    let mut open = true;
    let _ = ctx.run(
        RawInput {
            screen_rect: Some(host()),
            ..Default::default()
        },
        |ctx| {
            let popup =
                GlassSecondaryPopup::new("animated submenu", anchor()).primary(id, trigger, 0.5);
            let key = popup.id.with("state");
            let output = popup
                .show(ctx, &mut open, |ui| {
                    ui.allocate_response(vec2(ui.available_width(), 72.), Sense::click())
                })
                .unwrap();
            let transform = ctx
                .layer_transform_to_global(output.inner.layer_id)
                .unwrap();
            assert!((transform * trigger.center()).distance(trigger.center()) < 0.01);
            let frame = ctx
                .data(|d| d.get_temp::<State>(key))
                .unwrap()
                .frame
                .unwrap();
            assert_eq!(frame, transform * output.response.rect);
            assert!(frame.contains(transform * output.inner.interact_rect.center()));
        },
    );
}

#[test]
fn only_an_outside_down_can_dismiss_and_cancellation_forgets_it() {
    let mut state = State {
        frame: Some(anchor()),
        ..Default::default()
    };
    let outside = pos2(50., 400.);
    let press = button(outside, true);
    let release = button(outside, false);
    assert!(!state.outside_release(&[button(anchor().center(), true), release.clone()], host()));
    for cancel in [
        Event::PointerGone,
        Event::WindowFocused(false),
        Event::Touch {
            device_id: egui::TouchDeviceId(0),
            id: egui::TouchId(1),
            phase: TouchPhase::Cancel,
            pos: outside,
            force: None,
        },
    ] {
        assert!(!state.outside_release(std::slice::from_ref(&press), host()));
        assert!(!state.outside_release(&[cancel, release.clone()], host()));
    }
    assert!(!state.outside_release(&[press], host()));
    assert!(state.outside_release(&[button(anchor().center(), false)], host()));
}

#[test]
fn back_keys_close_only_the_secondary_layer_once() {
    for key in [Key::Escape, Key::BrowserBack] {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut open = true;
        let mut requests = 0;
        let mut finished = 0;
        for press in [false, true, false] {
            let events = if press {
                vec![Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }]
            } else {
                vec![]
            };
            let _ = ctx.run(
                RawInput {
                    events,
                    screen_rect: Some(host()),
                    ..Default::default()
                },
                |ctx| {
                    GlassSecondaryPopup::new("options", anchor())
                        .on_dismiss_request(|| requests += 1)
                        .on_dismiss_finished(|| finished += 1)
                        .show(ctx, &mut open, |ui| ui.label("Name"));
                },
            );
        }
        assert_eq!((open, requests, finished), (false, 1, 1));
    }
}

#[test]
fn dismiss_request_can_replace_the_submenu_without_an_old_exit_overwriting_it() {
    for animate in [false, true] {
        let ctx = Context::default();
        ctx.options_mut(|o| o.max_passes = 1.try_into().unwrap());
        ctx.style_mut(|s| s.animation_time = f32::from(animate));
        let moved = anchor().translate(vec2(0., 90.));
        let mut open = true;
        let mut finished = 0;
        for (time, back) in [(0., false), (0.9, false), (1., true)] {
            let mut raw = RawInput {
                time: Some(time),
                screen_rect: Some(host()),
                ..Default::default()
            };
            if back {
                raw.events.push(Event::Key {
                    key: Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                });
            }
            let _ = ctx.run(raw, |ctx| {
                GlassSecondaryPopup::new("replace", anchor())
                    .on_dismiss_request(|| {
                        let mut replacement = true;
                        GlassSecondaryPopup::new("replace", moved)
                            .show(ctx, &mut replacement, |ui| ui.button("Second"))
                            .unwrap();
                    })
                    .on_dismiss_finished(|| finished += 1)
                    .show(ctx, &mut open, |ui| ui.button("First"));
            });
        }
        assert!(!open);
        assert_eq!(finished, 0);
        let key = GlassSecondaryPopup::new("replace", moved).id.with("state");
        let state = ctx.data(|d| d.get_temp::<State>(key)).unwrap();
        assert!(state.motion.open && state.picture.is_some());
        assert_eq!(state.anchor, Some(moved));
    }
}

#[test]
fn completion_reopens_the_submenu_even_when_the_last_spring_has_settled() {
    use std::cell::Cell;
    for passes in [1usize, 2] {
        let ctx = Context::default();
        ctx.options_mut(|o| o.max_passes = passes.try_into().unwrap());
        let visible = Cell::new(true);
        let finished = Cell::new(0);
        let frame = |time| {
            let _ = ctx.run(
                RawInput {
                    time: Some(time),
                    screen_rect: Some(host()),
                    ..Default::default()
                },
                |ctx| {
                    let mut open = visible.get();
                    GlassSecondaryPopup::new("again", anchor())
                        .on_dismiss_finished(|| {
                            finished.set(finished.get() + 1);
                            visible.set(true);
                        })
                        .show(ctx, &mut open, |ui| ui.button("Choice"));
                },
            );
        };
        frame(0.);
        frame(0.9);
        visible.set(false);
        frame(1.);
        frame(2.);
        assert_eq!(finished.get(), 1);
        if passes == 1 {
            assert!(ctx.has_requested_repaint());
            frame(2.01);
        }
        let key = GlassSecondaryPopup::new("again", anchor()).id.with("state");
        let state = ctx.data(|d| d.get_temp::<State>(key)).unwrap();
        assert!(state.motion.open && state.picture.is_some());
        frame(3.);
        assert_eq!(finished.get(), 1);
    }
}

#[test]
fn a_zero_alpha_cascade_skips_replay_and_releases_input_on_a_single_pass_host() {
    let ctx = Context::default();
    ctx.options_mut(|options| options.max_passes = 1.try_into().unwrap());
    let parent = Id::new("primary");
    let trigger = Rect::from_min_size(pos2(26., 40.), Vec2::splat(44.));
    let replay = LayerId::new(Order::Foreground, parent.with("glass.replay"));
    let mut open = true;
    let mut clicks = 0;
    let mut frame = |time, pressed: Option<bool>| {
        let pos = anchor().center();
        let events = pressed.map_or_else(Vec::new, |pressed| {
            vec![Event::PointerMoved(pos), button(pos, pressed)]
        });
        let mut captured = false;
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(host()),
                time: Some(time),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let under = ui.interact(ui.max_rect(), Id::new("under"), Sense::click());
                    clicks += usize::from(under.clicked());
                });
                let visible = open;
                GlassSecondaryPopup::new("choices", anchor())
                    .primary(parent, trigger, f32::from(visible))
                    .show(ctx, &mut open, |ui| {
                        assert!(visible);
                        let hit =
                            ui.allocate_response(vec2(ui.available_width(), 72.), Sense::click());
                        ui.painter().rect_filled(hit.rect, 0., Color32::RED);
                        if hit.clicked() {
                            ui.close();
                        }
                    });
                captured =
                    ctx.graphics(|g| g.get(replay).is_some_and(|list| list.next_idx().0 > 0));
            },
        );
        (open, clicks, captured)
    };
    frame(0., None);
    frame(0.8, None);
    assert_eq!(frame(0.9, Some(true)), (true, 0, true));
    assert_eq!(frame(0.91, Some(false)), (false, 0, true));
    assert_eq!(frame(0.92, Some(true)), (false, 0, false));
    assert_eq!(frame(0.93, Some(false)), (false, 1, false));
}

#[test]
fn outside_release_replays_inert_rows_and_returns_input_to_the_parent() {
    let ctx = Context::default();
    let mut open = true;
    let mut calls = 0;
    let mut clicks = 0;
    let mut frame = |time, pointer: Option<(Pos2, bool)>| {
        let events = pointer.map_or_else(Vec::new, |(pos, pressed)| {
            vec![Event::PointerMoved(pos), button(pos, pressed)]
        });
        let out = ctx.run(
            RawInput {
                time: Some(time),
                screen_rect: Some(host()),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let parent = ui.interact(ui.max_rect(), Id::new("parent"), Sense::click());
                    clicks += usize::from(parent.clicked());
                });
                GlassSecondaryPopup::new("options", anchor()).show(ctx, &mut open, |ui| {
                    calls += 1;
                    let (r, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 160.), Sense::click());
                    ui.painter().rect_filled(r, 0., Color32::RED);
                });
            },
        );
        let red = out
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, Shape::Rect(r) if r.fill == Color32::RED));
        (open, calls, clicks, red)
    };
    frame(0., None);
    frame(0.6, None);
    let outside = pos2(340., 500.);
    let (live, count, _, red) = frame(0.62, Some((outside, true)));
    assert!(live && red);
    assert_eq!(frame(0.64, Some((outside, false))), (false, count, 0, true));
    frame(0.66, Some((anchor().center(), true)));
    assert_eq!(
        frame(0.68, Some((anchor().center(), false))),
        (false, count, 1, true)
    );
    assert_eq!(frame(1.4, None), (false, count, 1, false));
}
