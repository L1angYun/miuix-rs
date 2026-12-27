// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{CentralPanel, Context, Event, Frame, Modifiers, PointerButton, RawInput};
use std::cell::Cell;

fn frame(ctx: &Context, events: Vec<Event>, mut show: impl FnMut(&mut Ui)) {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(420., 720.))),
        events,
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| {
        CentralPanel::default()
            .frame(Frame::NONE)
            .show(ctx, |ui| show(ui));
    });
}

fn button(x: f32, y: f32, pressed: bool) -> Event {
    Event::PointerButton {
        pos: pos2(x, y),
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

fn key(key: Key, pressed: bool) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn scaled_labels_reserve_space_above_the_system_inset() {
    frame(&Context::default(), vec![], |ui| {
        for inset in [0., 2., 4., 8., 16.] {
            let mut selected = 0;
            let bar = ui.add(
                NavigationBar::new(&mut selected, &["Home"])
                    .icons(&["X"])
                    .show_divider(false)
                    .bottom_inset(inset)
                    .font_scale(1.3),
            );
            let label_height = Caption::new(ui, "Home", 12. * 1.3, 420., true, false)
                .size()
                .y;
            assert!(bar.rect.height() - 34. - label_height >= 8. - 0.5);
        }
    });
}

#[test]
fn hidden_wrapped_label_still_reserves_height() {
    frame(&Context::default(), vec![], |ui| {
        let mut selected = 0;
        let labels = ["Home", "Notification and privacy settings"];
        let mut heights = vec![];
        for mode in [
            NavigationBarDisplayMode::IconAndText,
            NavigationBarDisplayMode::IconWithSelectedLabel,
            NavigationBarDisplayMode::IconOnly,
        ] {
            let bar = ui.add(
                NavigationBar::new(&mut selected, &labels)
                    .show_divider(false)
                    .width(144.)
                    .icons(&["X", "Y"])
                    .mode(mode),
            );
            heights.push(bar.rect.height());
        }
        assert_eq!(heights[0], heights[1]);
        assert!(heights[1] > heights[2]);
        assert_eq!(heights[2], 56.);
    });
}

#[test]
fn cutout_and_screen_radius_affect_only_the_safe_edges() {
    frame(&Context::default(), vec![], |ui| {
        let mut selected = 0;
        let bar = ui.add(
            NavigationBar::new(&mut selected, &["A", "B"])
                .horizontal_insets(20., 40.)
                .screen_corner_radius(120.)
                .show_divider(false)
                .icon_painter(|_, i, r, _, _| {
                    assert_eq!(r.center().x, 110. + 180. * i as f32);
                }),
        );
        assert_eq!(bar.rect.height(), 56. + 21.);
        let compact = ui.add(
            NavigationBar::new(&mut selected, &["A"])
                .mode(NavigationBarDisplayMode::IconOnly)
                .icons(&["A"])
                .bottom_inset(32.)
                .show_divider(false),
        );
        assert_eq!(compact.rect.height(), 48. + 32.);
        for (radius, gap) in [(0., 21.), (8., 12.), (50., 19.), (100., 28.)] {
            let float = ui.add(
                FloatingNavigationBar::new(&mut selected, &["A"])
                    .icons(&["A"])
                    .screen_corner_radius(radius),
            );
            assert_eq!(float.rect.height(), 52. + gap);
        }
    });
}

#[test]
fn original_bar_uses_start_center_and_end_with_real_icon_pitch() {
    frame(&Context::default(), vec![], |ui| {
        for (align, left) in [(Align::Min, 36.), (Align::Center, 114.), (Align::Max, 192.)] {
            let mut selected = 0;
            let bar = ui.add(
                FloatingNavigationBar::new(&mut selected, &["A", "B", "C"])
                    .horizontal_alignment(align)
                    .icon_painter(|_, i, r, _, _| {
                        assert_eq!(r.center().x, left + 36. + 60. * i as f32);
                        assert_eq!(r.size(), Vec2::splat(28.));
                    }),
            );
            assert_eq!(bar.rect.height(), 73.);
        }
    });
}

#[test]
fn original_bar_padding_and_disabled_tabs_consume_clicks() {
    let ctx = Context::default();
    let mut selected = 0;
    let mut run = |events| {
        let mut changed = false;
        frame(&ctx, events, |ui| {
            let under = ui.interact(ui.max_rect(), Id::new("under"), Sense::click());
            assert!(!under.clicked());
            changed = ui
                .add(
                    FloatingNavigationBar::new(&mut selected, &["A", "B", "C"])
                        .icons(&["A", "B", "C"])
                        .item_enabled(1, false),
                )
                .changed();
        });
        (selected, changed)
    };
    run(vec![]);
    for x in [120., 180., 210.] {
        run(vec![
            Event::PointerMoved(pos2(x, 26.)),
            button(x, 26., true),
        ]);
        assert_eq!(run(vec![button(x, 26., false)]), (0, false));
    }
    run(vec![
        Event::PointerMoved(pos2(270., 26.)),
        button(270., 26., true),
    ]);
    assert_eq!(run(vec![button(270., 26., false)]), (2, true));
}

#[test]
fn pressed_tints_and_selection_update_together() {
    let ctx = Context::default();
    let mut selected = 0;
    let unselected = Color32::from_white_alpha(200);
    let chosen = Color32::from_black_alpha(160);
    let mut run = |events| {
        let tint = Cell::new(Color32::TRANSPARENT);
        frame(&ctx, events, |ui| {
            ui.add(
                NavigationBar::new(&mut selected, &["One", "Two"])
                    .item_colors(1, unselected, chosen)
                    .icon_painter(|_, i, _, color, _| {
                        if i == 1 {
                            tint.set(color);
                        }
                    }),
            );
        });
        (selected, tint.get().a())
    };
    assert_eq!(run(vec![]), (0, 80));
    assert_eq!(
        run(vec![
            Event::PointerMoved(pos2(300., 20.)),
            button(300., 20., true)
        ]),
        (0, 120)
    );
    assert_eq!(run(vec![button(300., 20., false)]), (1, 160));
    assert_eq!(run(vec![button(300., 20., true)]), (1, 80));
    assert_eq!(run(vec![button(300., 20., false)]), (1, 160));
}

#[test]
fn keyboard_focus_skips_disabled_destinations_and_activates_on_release() {
    let ctx = Context::default();
    let mut selected = 0;
    let mut run = |events, focus| {
        let mut changed = false;
        frame(&ctx, events, |ui| {
            let response = ui.add(
                NavigationBar::new(&mut selected, &["One", "Two", "Three"])
                    .icons(&["A", "B", "C"])
                    .item_enabled(1, false)
                    .mode(NavigationBarDisplayMode::IconOnly),
            );
            if focus {
                ui.memory_mut(|m| m.request_focus(response.id.with(0usize)));
            }
            changed = response.changed();
        });
        (selected, changed)
    };
    run(vec![], true);
    run(vec![], false);
    run(vec![key(Key::ArrowRight, true)], false);
    run(vec![key(Key::ArrowRight, false)], false);
    assert_eq!(run(vec![key(Key::Space, true)], false), (0, false));
    assert_eq!(run(vec![key(Key::Space, false)], false), (2, true));
}

#[test]
fn expanded_toggle_does_not_select_a_destination() {
    let ctx = Context::default();
    let mut selected = 1;
    let mut expanded = false;
    let mut run = |events| {
        let mut width = 0.;
        frame(&ctx, events, |ui| {
            ui.style_mut().animation_time = 0.;
            let response = ui.add(
                NavigationRail::new(&mut selected, &["A", "B"])
                    .expanded_state(&mut expanded)
                    .icons(&["A", "B"]),
            );
            width = response.rect.width();
            assert!(!response.changed());
        });
        (selected, expanded, width)
    };
    assert_eq!(run(vec![]), (1, false, 80.75));
    run(vec![
        Event::PointerMoved(pos2(40., 52.)),
        button(40., 52., true),
    ]);
    run(vec![button(40., 52., false)]);
    assert_eq!(run(vec![]), (1, true, 240.75));
}

#[test]
fn rail_header_and_insets_keep_the_icon_in_the_start_column() {
    frame(&Context::default(), vec![], |ui| {
        let mut selected = 0;
        let mut expanded = true;
        let response = ui.add(
            NavigationRail::new(&mut selected, &["A long caption that needs truncation"])
                .header(|ui| {
                    ui.allocate_exact_size(vec2(10., 20.), Sense::hover());
                })
                .top_inset(8.)
                .horizontal_insets(6., 15.)
                .expanded_state(&mut expanded)
                .item_enabled(0, false)
                .icon_painter(|_, _, r, _, active| {
                    assert!(active);
                    assert_eq!(
                        r.center(),
                        pos2(46., 8. + 24. + 56. + 24. + 20. + 24. + 28.)
                    );
                }),
        );
        assert_eq!(response.rect.width(), 246.75);
    });
}

#[test]
fn measure_reports_the_same_wrapped_height_as_paint() {
    frame(&Context::default(), vec![], |ui| {
        let mut selected = 0;
        let bar = NavigationBar::new(&mut selected, &["A", "A very long title"])
            .width(110.)
            .icons(&["1", "2"])
            .default_window_insets_padding(false)
            .bottom_inset(100.);
        let height = bar.height(ui);
        assert!(height > 56.75 && height < 156.75);
        assert_eq!(height, ui.add(bar).rect.height());
    });
}

#[test]
fn dragging_out_cancels_activation_and_restores_tint() {
    let ctx = Context::default();
    let mut selected = 0;
    let mut run = |events| {
        let tint = Cell::new(Color32::TRANSPARENT);
        frame(&ctx, events, |ui| {
            ui.add(
                NavigationBar::new(&mut selected, &["A", "B"])
                    .colors(Color32::from_white_alpha(200), Color32::BLACK)
                    .icon_painter(|_, i, _, color, _| {
                        if i == 1 {
                            tint.set(color);
                        }
                    }),
            );
        });
        (selected, tint.get().a())
    };
    run(vec![]);
    run(vec![
        Event::PointerMoved(pos2(300., 20.)),
        button(300., 20., true),
    ]);
    assert_eq!(run(vec![Event::PointerMoved(pos2(20., 20.))]), (0, 80));
    assert_eq!(run(vec![button(20., 20., false)]), (0, 80));
}
