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
fn docked_icon_slots_inherit_the_row_mode_without_leaking_to_other_bars() {
    use NavigationBarDisplayMode as Mode;

    frame(&Context::default(), vec![], |ui| {
        let mut selected = 0;
        assert_eq!(Mode::of(ui), Mode::IconAndText);
        Mode::IconWithSelectedLabel.scope(ui, |ui| {
            let seen = Cell::new(0);
            for mode in [
                None,
                Some(Mode::IconOnly),
                Some(Mode::IconWithSelectedLabel),
            ] {
                let mut dock = NavigationBar::new(&mut selected, &["Home"]);
                if let Some(mode) = mode {
                    dock = dock.mode(mode);
                }
                ui.add(dock.icon_content(|ui, _, tint, _| {
                    let expected = mode.unwrap_or_default();
                    assert_eq!(Mode::of(ui), expected);
                    let center = ui.max_rect().center();
                    ui.push_id("nested", |ui| {
                        assert_eq!(Mode::of(ui), expected);
                        let radius = if Mode::of(ui) == Mode::IconOnly {
                            10.
                        } else {
                            8.
                        };
                        ui.painter().circle_filled(center, radius, tint);
                    });
                    Mode::IconAndText.scope(ui, |ui| assert_eq!(Mode::of(ui), Mode::IconAndText));
                    assert_eq!(Mode::of(ui), expected);
                    seen.set(seen.get() + 1);
                }));
                assert_eq!(Mode::of(ui), Mode::IconWithSelectedLabel);
            }
            ui.add(
                FloatingNavigationBar::new(&mut selected, &["Home"]).icon_content(|ui, _, _, _| {
                    assert_eq!(Mode::of(ui), Mode::IconWithSelectedLabel);
                    assert_eq!(ui.max_rect().size(), Vec2::splat(28.));
                    seen.set(seen.get() + 1);
                }),
            );
            assert_eq!(seen.get(), 4);
            // The glass row keeps its own caption regardless of the docked mode.
            Mode::IconOnly.scope(ui, |ui| {
                let glass = crate::GlassNavigationBar::new(&mut selected, &["Home"])
                    .icons(&["H"])
                    .default_window_insets_padding(false)
                    .min_height(0.);
                let body = ui.add(glass).rect;
                assert!(body.height() > 25. + 12.);
                assert_eq!(Mode::of(ui), Mode::IconOnly);
            });
        });
        assert_eq!(Mode::of(ui), Mode::IconAndText);
    });
}

#[test]
fn scoped_icon_content_keeps_compaction_taps_and_disabled_destinations() {
    use NavigationBarDisplayMode as Mode;

    let ctx = Context::default();
    let mut selected = 0;
    let mut calls = Vec::new();
    let mut draw = |events| {
        let mut output = None;
        frame(&ctx, events, |ui| {
            let rects = Cell::new([Rect::NOTHING; 3]);
            let inset = NavigationBarInsets {
                start: 14.,
                end: 6.,
                bottom: 32.,
                ..Default::default()
            };
            let bar = NavigationBar::new(&mut selected, &["Home", "Files", "More"])
                .window_insets(Id::new("footer"), inset)
                .mode(Mode::IconOnly)
                .show_divider(false)
                .item_enabled(2, false)
                .on_select(|i| calls.push(i))
                .icon_content(|ui, i, tint, _| {
                    assert_eq!(Mode::of(ui), Mode::IconOnly);
                    assert_eq!(ui.is_enabled(), i != 2);
                    let icon = ui.max_rect();
                    assert_eq!(icon.size(), Vec2::splat(26.));
                    assert_eq!(ui.clip_rect(), icon);
                    ui.painter().circle_filled(icon.center(), 8., tint);
                    let mut items = rects.get();
                    items[i] = icon;
                    rects.set(items);
                });
            assert_eq!(bar.height(ui), 48. + 32.);
            assert_eq!(rects.get(), [Rect::NOTHING; 3]);
            let response = ui.add(bar);
            assert_eq!(response.rect.height(), 80.);
            let icons = rects.get();
            assert!(
                icons
                    .iter()
                    .all(|r| r.center().y == response.rect.top() + 24.)
            );
            output = Some((icons.map(|r| r.center()), response.clicked()));
        });
        output.unwrap()
    };
    let (centers, _) = draw(vec![]);
    for (pos, enabled) in [
        (centers[1], true),
        (centers[2], false),
        (pos2(70., 62.), false),
    ] {
        draw(vec![Event::PointerMoved(pos), button(pos.x, pos.y, true)]);
        assert_eq!(draw(vec![button(pos.x, pos.y, false)]).1, enabled);
    }
    assert_eq!(selected, 1);
    assert_eq!(calls, [1]);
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
            let label_height = Caption::layout(
                ui,
                "Home",
                Caption::rail_style(ui, 12. * 1.3),
                420.,
                true,
                false,
            )
            .size()
            .y;
            assert!(bar.rect.height() - 34. - label_height >= 8. - 0.5);
        }
    });
}

#[test]
fn badges_follow_the_logical_icon_end_in_both_layout_directions() {
    for rtl in [false, true] {
        check_badges::<false>(rtl, 1.);
        check_badges::<true>(rtl, 1.);
    }
}

#[test]
fn badge_text_scales_and_stays_within_the_item_without_moving_icons() {
    for rtl in [false, true] {
        check_badges::<false>(rtl, 1.5);
        check_badges::<true>(rtl, 1.5);
    }
}

fn check_badges<const FLOAT: bool>(rtl: bool, scale: f32) {
    let ctx = Context::default();
    Palette::LIGHT.apply(&ctx);
    let render = |badges| {
        let icons = Cell::new([Rect::NOTHING; 2]);
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(420., 180.))),
            ..Default::default()
        };
        let output = ctx.run(raw, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let layout = if rtl {
                    egui::Layout::right_to_left(Align::Min)
                } else {
                    egui::Layout::left_to_right(Align::Min)
                };
                ui.with_layout(layout, |ui| {
                    let mut active = 0;
                    let mut bar = Navigation::<false, FLOAT>::new(&mut active, &["Home", "More"])
                        .show_divider(false)
                        .font_scale(scale)
                        .icon_painter(|_, i, icon, _, _| {
                            let mut rects = icons.get();
                            rects[i] = icon;
                            icons.set(rects);
                        });
                    if badges {
                        bar = bar.badge(0, Badge::dot()).badge(1, Badge::new("99+"));
                    }
                    ui.add(bar);
                });
            });
        });
        (icons.get(), output.shapes)
    };
    let (icons, shapes) = render(true);
    assert_eq!(icons, render(false).0);
    let mut badges = shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Path(p) if p.fill == Color32::from_rgb(0xe9, 0x46, 0x34) => {
            Some(Rect::from_points(&p.points))
        }
        _ => None,
    });
    let dot = badges.next().unwrap();
    let count = badges.next().unwrap();
    assert!((dot.size() - Vec2::splat(6.)).length() < 0.01);
    let font = 11. * scale.min(1.2);
    let height = (font * 1.3).round().max(16.);
    assert!((count.height() - height).abs() < 0.01, "{count:?}");
    let sign = if rtl { -1. } else { 1. };
    let dot_end = dot.center().x + sign * 3.;
    assert!((dot_end - icons[0].center().x - sign * icons[0].width() * 0.5).abs() < 0.01);
    let end = (count.center().x - icons[1].center().x) * sign + count.width() * 0.5;
    let limit = if FLOAT { 24. } else { 105. };
    assert!((end - (icons[1].width() * 0.5 - 12. + count.width()).min(limit)).abs() < 0.01);
    let top = (icons[1].top() + 14. - count.height()).max(if FLOAT { 2. } else { 0. });
    assert!((count.top() - top).abs() < 0.01);
    assert!(
        shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t)
        if t.galley.text() == "99+" && t.galley.job.sections[0].format.font_id.size == font))
    );
}

#[test]
fn docked_badge_mirrors_the_end_ruler_about_the_pixel_aligned_icon() {
    for rtl in [false, true] {
        // At 284 dp the final weighted item and its 26 dp icon measure
        // 57/26, 99/46 and 114/52 px. Only the first two have odd slack.
        for (density, expected) in [(1., 1.), (1.75, 1.), (2., 0.)] {
            let ctx = crate::typography::test_metrics_context(true);
            let mut raw = RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(284., 104.))),
                ..Default::default()
            };
            raw.viewports
                .entry(raw.viewport_id)
                .or_default()
                .native_pixels_per_point = Some(density);
            let cell = Cell::new(Rect::NOTHING);
            let out = ctx.run(raw, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let flow = egui::Layout::bottom_up(if rtl { Align::Max } else { Align::Min });
                    ui.with_layout(flow, |ui| {
                        let mut selected = 4;
                        ui.add(
                            NavigationBar::new(&mut selected, &["A", "B", "C", "D", "E"])
                                .mode(NavigationBarDisplayMode::IconOnly)
                                .show_divider(false)
                                .default_window_insets_padding(false)
                                .icon_painter(|p, i, _, _, _| {
                                    if i == 4 {
                                        cell.set(p.clip_rect());
                                    }
                                })
                                .badge(4, Badge::new("9999+").container_color(Color32::BLUE)),
                        );
                    });
                });
            });
            let (badge, clip) = out
                .shapes
                .iter()
                .find_map(|entry| match &entry.shape {
                    egui::Shape::Path(path) if path.fill == Color32::BLUE => {
                        Some((Rect::from_points(&path.points), entry.clip_rect))
                    }
                    _ => None,
                })
                .unwrap();
            assert_eq!(clip, cell.get());
            let gap = if rtl {
                badge.left() - clip.left()
            } else {
                clip.right() - badge.right()
            };
            let expected = if rtl { expected } else { 0. };
            assert!(
                (gap * density - expected).abs() < 0.01,
                "{rtl} {density} {badge:?}"
            );
        }
    }
}

#[test]
fn tall_rail_badges_follow_the_item_rulers_even_in_a_centered_scroll_column() {
    for rtl in [false, true] {
        for (mode, inset) in [(None, 4.), (Some(false), 16.), (Some(true), 14.)] {
            let ctx = Context::default();
            crate::typography::TextStyles {
                footnote2: TextStyle::new(24.),
                ..Default::default()
            }
            .apply(&ctx);
            let icon = Cell::new(Rect::NOTHING);
            let cell = Cell::new(Rect::NOTHING);
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(240., 360.))),
                ..Default::default()
            };
            let out = ctx.run(input, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let layout = if rtl {
                        egui::Layout::right_to_left(Align::Min)
                    } else {
                        egui::Layout::left_to_right(Align::Min)
                    };
                    ui.with_layout(layout, |ui| {
                        let mut selected = 0;
                        let mut expanded = mode.unwrap_or_default();
                        let mut rail = NavigationRail::new(&mut selected, &["A"])
                            .width(60.)
                            .show_divider(false)
                            .icon_painter(|_, _, rect, _, _| icon.set(rect))
                            .badge(0, Badge::new("1").container_color(Color32::BLUE));
                        if mode.is_some() {
                            rail = rail.expanded_state(&mut expanded);
                        }
                        cell.set(ui.add(rail).rect);
                    });
                });
            });
            let count = out
                .shapes
                .iter()
                .find_map(|entry| match &entry.shape {
                    egui::Shape::Path(p) if p.fill == Color32::BLUE => {
                        Some(Rect::from_points(&p.points))
                    }
                    _ => None,
                })
                .unwrap();
            // A 31-point badge reaches the rail's trailing edge and top
            // ruler. Fixed items reserve 12 points above that ruler.
            assert!((count.height() - 31.).abs() < 0.01);
            assert!(
                (count.top() - (icon.get().top() - inset)).abs() < 0.01,
                "{mode:?} {count:?}"
            );
            let edge = if rtl {
                count.left() - cell.get().left()
            } else {
                cell.get().right() - count.right()
            };
            assert!(edge.abs() < 0.01, "{mode:?} rtl={rtl} {count:?}");
        }
    }
}

#[test]
fn docked_badges_inherit_corner_style_unless_overridden() {
    use crate::geometry::{DEFAULT_EXTENSION, squircle_points_with_extension};

    let ctx = Context::default();
    for mode in [
        NavigationBarDisplayMode::IconOnly,
        NavigationBarDisplayMode::IconAndText,
        NavigationBarDisplayMode::IconWithSelectedLabel,
    ] {
        let out = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                ui.with_layout(egui::Layout::right_to_left(Align::Min), |ui| {
                    let mut selected = 0;
                    ui.add(
                        NavigationBar::new(
                            &mut selected,
                            &["Home", "Notifications and privacy settings"],
                        )
                        .width(200.)
                        .mode(mode)
                        .icons(&["H", "S"])
                        .squircle_enabled(false)
                        .badge(0, Badge::new("99+").container_color(Color32::BLUE))
                        .badge(
                            1,
                            Badge::new("99+")
                                .container_color(Color32::GREEN)
                                .squircle_enabled(true),
                        ),
                    );
                });
            });
        });
        for (color, extension) in [(Color32::BLUE, 1.), (Color32::GREEN, DEFAULT_EXTENSION)] {
            let path = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Path(p) if p.fill == color => Some(&p.points),
                    _ => None,
                })
                .expect("badge");
            let bounds = Rect::from_points(path);
            assert!(bounds.width() > bounds.height());
            let expected = squircle_points_with_extension(bounds, bounds.height() * 0.5, extension);
            assert_eq!(path, &expected);
        }
    }
}

#[test]
fn a_trailing_space_does_not_force_a_third_caption_line_after_resize() {
    for platform in [false, true] {
        let ctx = crate::typography::test_metrics_context(platform);
        frame(&ctx, vec![], |ui| {
            let label = "MM MM MMM";
            let probe = Caption::layout(ui, label, TextStyle::new(24.), 420., false, false);
            let glyphs = &probe.galley.rows[0].glyphs;
            // The first two words fit, but their trailing blank does not.
            let slot = ((glyphs[4].max_x() + glyphs[5].max_x()) * 0.5).round();
            assert!(glyphs[4].max_x() <= slot && slot < glyphs[5].max_x());

            for align in [Align::Min, Align::Max] {
                let mut row = ui.new_child(UiBuilder::new().layout(egui::Layout::top_down(align)));
                let mut show = |text: &str, width| {
                    let mut page = 0;
                    let labels = ["A", text];
                    let bar = NavigationBar::new(&mut page, &labels)
                        .mode(NavigationBarDisplayMode::IconWithSelectedLabel)
                        .icons(&["X", "Y"])
                        .font_scale(2.)
                        .width(2. * width);
                    let height = bar.height(&row);
                    assert_eq!(height, row.add(bar).rect.height());
                    height
                };
                let two = show("MM MM\nMMM", slot);
                assert_eq!(show(label, slot), two);
                assert!(show(label, 2. * slot) < two);
                assert_eq!(show(label, slot), two);
            }
        });
    }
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
fn docked_cutout_gutters_pass_through_but_the_bottom_spacer_and_disabled_items_consume() {
    let ctx = Context::default();
    let mut selected = 0;
    let mut run = |events| {
        let mut passed = false;
        let mut clicked = false;
        frame(&ctx, events, |ui| {
            passed = ui
                .interact(ui.max_rect(), Id::new("under"), Sense::click())
                .clicked();
            clicked = ui
                .add(
                    NavigationBar::new(&mut selected, &["A", "B"])
                        .icons(&["A", "B"])
                        .horizontal_insets(28., 28.)
                        .bottom_inset(20.)
                        .item_enabled(1, false),
                )
                .clicked();
        });
        (passed, clicked)
    };
    run(vec![]);
    let mut tap = |x, y| {
        run(vec![Event::PointerMoved(pos2(x, y)), button(x, y, true)]);
        run(vec![button(x, y, false)])
    };
    assert_eq!(tap(12., 25.), (true, false));
    assert_eq!(tap(408., 25.), (true, false));
    assert_eq!(tap(12., 68.), (false, false));
    assert_eq!(tap(300., 25.), (false, false));
    assert_eq!(tap(100., 25.), (false, true));
}

#[test]
fn only_inner_gaps_and_disabled_tabs_consume_floating_bar_background_clicks() {
    let ctx = Context::default();
    let mut selected = 0;
    let mut run = |events| {
        let mut changed = false;
        let mut passed = false;
        frame(&ctx, events, |ui| {
            passed = ui
                .interact(ui.max_rect(), Id::new("under"), Sense::click())
                .clicked();
            changed = ui
                .add(
                    FloatingNavigationBar::new(&mut selected, &["A", "B", "C"])
                        .icons(&["A", "B", "C"])
                        .item_enabled(1, false),
                )
                .changed();
        });
        (selected, changed, passed)
    };
    run(vec![]);
    // The painted surface is x=114..306. The gesture consumer follows
    // the 12 dp horizontal padding and includes spaces between items.
    for (x, passed) in [(120., true), (300., true), (180., false), (210., false)] {
        run(vec![
            Event::PointerMoved(pos2(x, 26.)),
            button(x, 26., true),
        ]);
        assert_eq!(
            run(vec![button(x, 26., false)]),
            (0, false, passed),
            "x={x}"
        );
    }
    run(vec![
        Event::PointerMoved(pos2(270., 26.)),
        button(270., 26., true),
    ]);
    assert_eq!(run(vec![button(270., 26., false)]), (2, true, false));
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
fn controlled_bottom_bars_report_taps_without_selecting_a_missing_route() {
    fn check<const FLOAT: bool>() {
        let ctx = Context::default();
        let mut selected = usize::MAX;
        for (controlled, tap) in [(true, false), (true, true), (false, false)] {
            let mut reports = Vec::new();
            let events = if tap {
                vec![button(240., 25., true), button(240., 25., false)]
            } else {
                vec![]
            };
            frame(&ctx, events, |ui| {
                let painted = Cell::new([None; 2]);
                let response = ui.add(
                    Navigation::<false, FLOAT>::new(&mut selected, &["Home", "More"])
                        .controlled(controlled)
                        .on_select(|i| reports.push(i))
                        .icon_painter(|_, i, _, _, active| {
                            let mut items = painted.get();
                            items[i] = Some(active);
                            painted.set(items);
                        }),
                );
                assert_eq!(painted.get(), [Some(false), Some(!controlled)]);
                assert_eq!((response.clicked(), response.changed()), (tap, !controlled));
                if tap {
                    assert!(ui.output(|o| o.events.iter().any(|event| {
                        matches!(event, egui::output::OutputEvent::Clicked(info)
                            if info.label.as_deref() == Some("More") && info.selected == Some(false))
                    })));
                }
            });
            assert_eq!(selected, if controlled { usize::MAX } else { 1 });
            assert_eq!(reports, if tap { vec![1] } else { vec![] });
        }
    }
    check::<false>();
    check::<true>();
}

#[test]
fn host_controlled_bars_notify_on_taps_and_reselections_without_moving_selection() {
    fn run<const FLOAT: bool>() {
        let ctx = Context::default();
        let mut selected = 0;
        let mut draw = |events, controlled| {
            let mut reports = Vec::new();
            let mut flags = (false, false);
            let painted = Cell::new(None);
            frame(&ctx, events, |ui| {
                let response = ui.add(
                    Navigation::<false, FLOAT>::new(&mut selected, &["Home", "More"])
                        .controlled(controlled)
                        .on_select(|i| reports.push(i))
                        .icon_painter(|_, i, _, _, active| {
                            if active {
                                painted.set(Some(i));
                            }
                        }),
                );
                flags = (response.clicked(), response.changed());
            });
            (selected, painted.get(), flags, reports)
        };
        let tap = |x| vec![button(x, 25., true), button(x, 25., false)];
        draw(vec![], true);
        assert_eq!(draw(tap(240.), true), (0, Some(0), (true, false), vec![1]));
        assert_eq!(draw(tap(180.), true), (0, Some(0), (true, false), vec![0]));
        let mut batch = tap(240.);
        batch.extend(tap(240.));
        batch.extend(tap(180.));
        assert_eq!(
            draw(batch, true),
            (0, Some(0), (true, false), vec![1, 1, 0])
        );
        assert_eq!(draw(tap(240.), false), (1, Some(1), (true, true), vec![1]));
        assert_eq!(draw(tap(240.), false), (1, Some(1), (true, false), vec![1]));
    }
    run::<false>();
    run::<true>();
}

#[test]
fn a_final_disabled_tap_preserves_earlier_activations_in_the_batch() {
    fn check<const FLOAT: bool>() {
        let ctx = Context::default();
        let mut selected = 0;
        let mut draw = |taps: &[f32]| {
            let mut reports = Vec::new();
            let mut flags = (false, false);
            let events = taps
                .iter()
                .flat_map(|&x| [button(x, 25., true), button(x, 25., false)])
                .collect();
            frame(&ctx, events, |ui| {
                let response = ui.add(
                    Navigation::<false, FLOAT>::new(&mut selected, &["Home", "More"])
                        .icons(&["H", "M"])
                        .item_enabled(0, false)
                        .on_select(|i| reports.push(i)),
                );
                flags = (response.clicked(), response.changed());
            });
            (selected, flags, reports)
        };
        draw(&[]);
        assert_eq!(draw(&[180., 180.]), (0, (false, false), vec![]));
        assert_eq!(draw(&[240., 180.]), (1, (true, true), vec![1]));
        assert_eq!(draw(&[240., 240., 180.]), (1, (true, false), vec![1, 1]));
        assert_eq!(draw(&[180., 240.]), (1, (true, false), vec![1]));
    }
    check::<false>();
    check::<true>();
}

#[test]
fn rails_report_reselections_once_and_paint_only_the_accepted_index() {
    for glass in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let draw = |events, selected: &mut usize, controlled| {
            let targets = Cell::new([Rect::NOTHING; 3]);
            let mut reports = Vec::new();
            let mut passes = Vec::new();
            frame(&ctx, events, |ui| {
                let painted = Cell::new(None);
                let paint = |_: &Painter, i: usize, icon: Rect, _: Color32, active: bool| {
                    let mut rects = targets.get();
                    rects[i] = icon;
                    targets.set(rects);
                    if active {
                        assert_eq!(painted.replace(Some(i)), None);
                    }
                };
                let notify = |i| reports.push(i);
                let labels = ["Home", "Library", "Settings"];
                let response = if glass {
                    ui.add(
                        crate::GlassNavigationRail::new(selected, &labels, &[])
                            .secondary_start(2)
                            .controlled(controlled)
                            .on_select(notify)
                            .icon_painter(paint),
                    )
                } else {
                    ui.add(
                        NavigationRail::new(selected, &labels)
                            .expanded(true)
                            .controlled(controlled)
                            .on_select(notify)
                            .icon_painter(paint),
                    )
                };
                passes.push((painted.get(), response.clicked(), response.changed()));
                if ui.ctx().current_pass_index() == 0 {
                    ui.ctx().request_discard("test rail layout retry");
                }
            });
            (targets.get(), reports, passes)
        };
        let mut selected = 0;
        let (targets, _, _) = draw(vec![], &mut selected, true);
        let tap = |i: usize| {
            let pos = targets[i].center();
            vec![
                Event::PointerMoved(pos),
                button(pos.x, pos.y, true),
                button(pos.x, pos.y, false),
            ]
        };
        for i in [1, 2, 0] {
            let (_, reports, passes) = draw(tap(i), &mut selected, true);
            assert_eq!(reports, [i]);
            assert_eq!(selected, 0);
            assert_eq!(passes, [(Some(0), true, false); 2]);
        }
        for (value, active) in [(usize::MAX, None), (2, Some(2))] {
            selected = value;
            let (_, reports, passes) = draw(vec![], &mut selected, true);
            assert!(reports.is_empty());
            assert_eq!(selected, value);
            assert_eq!(passes, [(active, false, false); 2]);
        }
        for changed in [true, false] {
            let (_, reports, passes) = draw(tap(1), &mut selected, false);
            assert_eq!(reports, [1]);
            assert_eq!(selected, 1);
            assert_eq!(passes, [(Some(1), true, changed); 2]);
        }
    }
}

#[test]
fn ordered_key_releases_report_once_even_if_the_bar_is_measured_again() {
    let ctx = Context::default();
    let mut selected = 0;
    let mut draw = |events, discard| {
        let mut reports = Vec::new();
        let mut passes = Vec::new();
        frame(&ctx, events, |ui| {
            let response = ui.add(
                FloatingNavigationBar::new(&mut selected, &["Home", "More"])
                    .icons(&["A", "B"])
                    .on_select(|i| reports.push(i)),
            );
            ui.memory_mut(|m| m.request_focus(response.id.with(1_usize)));
            passes.push((response.clicked(), response.changed()));
            if discard && ui.ctx().current_pass_index() == 0 {
                ui.ctx().request_discard("test bar layout retry");
            }
        });
        (selected, passes, reports)
    };
    draw(vec![], false);
    let keys = vec![
        key(Key::Space, true),
        key(Key::Enter, true),
        key(Key::Space, false),
        key(Key::Enter, false),
    ];
    assert_eq!(draw(keys, true), (1, vec![(true, true); 2], vec![1, 1]));
    assert_eq!(draw(vec![], true), (1, vec![(false, false); 2], vec![]));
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
fn disabling_a_destination_drops_focus_cursor_and_its_pending_space_release() {
    for floating in [false, true] {
        let ctx = Context::default();
        let mut selected = 0;
        let mut run = |enabled, events| {
            let mut output = None;
            frame(&ctx, events, |ui| {
                let labels = ["One", "Two"];
                let row = if floating {
                    ui.add(
                        FloatingNavigationBar::new(&mut selected, &labels)
                            .icons(&labels)
                            .item_enabled(1, enabled),
                    )
                } else {
                    ui.add(
                        NavigationBar::new(&mut selected, &labels)
                            .icons(&labels)
                            .item_enabled(1, enabled),
                    )
                };
                let hit = ctx.read_response(row.id.with(1usize)).unwrap();
                output = Some((hit, row.clicked(), ui.output(|o| o.cursor_icon)));
            });
            output.unwrap()
        };
        let (target, _, _) = run(true, vec![]);
        let pos = target.rect.center();
        target.request_focus();
        let (_, clicked, cursor) = run(true, vec![Event::PointerMoved(pos), key(Key::Space, true)]);
        assert!(!clicked);
        assert_eq!(cursor, CursorIcon::PointingHand);
        let (disabled, clicked, cursor) = run(false, vec![]);
        assert!(!clicked && !disabled.has_focus() && !disabled.sense.is_focusable());
        assert_ne!(cursor, CursorIcon::PointingHand);
        target.request_focus();
        assert!(!run(true, vec![key(Key::Space, false)]).1);
        assert!(!run(true, vec![key(Key::Space, true)]).1);
        assert!(run(true, vec![key(Key::Space, false)]).1);
        assert_eq!(selected, 1);
    }
}

#[test]
fn repeating_a_key_after_focus_moves_cannot_activate_the_next_tab() {
    use egui::output::OutputEvent;

    fn check<const FLOAT: bool>(activation_key: Key) {
        let ctx = Context::default();
        let mut selected = 0;
        let mut run = |events, focus| {
            let mut result = (false, Vec::new());
            frame(&ctx, events, |ui| {
                let response = ui.add(
                    Navigation::<false, FLOAT>::new(&mut selected, &["Home", "Search"])
                        .icons(&["H", "S"]),
                );
                if focus {
                    ui.memory_mut(|m| m.request_focus(response.id.with(0usize)));
                }
                result = (response.clicked(), ui.output(|o| o.events.clone()));
            });
            (selected, result.0, result.1)
        };
        run(vec![], true);
        run(vec![], false);
        run(vec![key(activation_key, true)], false);
        let (_, _, focus) = run(vec![key(Key::ArrowRight, true)], false);
        assert!(matches!(&focus[..], [OutputEvent::FocusGained(info)]
            if info.label.as_deref() == Some("Search") && info.selected == Some(false)));
        run(vec![key(Key::ArrowRight, false)], false);
        // The OS repeats the held key. Only a new key down can arm Search.
        assert!(!run(vec![key(activation_key, true)], false).1);
        let (index, clicked, events) = run(vec![key(activation_key, false)], false);
        assert_eq!((index, clicked), (0, false));
        assert!(events.is_empty());
        run(vec![key(activation_key, true)], false);
        let (index, clicked, events) = run(vec![key(activation_key, false)], false);
        assert_eq!((index, clicked), (1, true));
        assert!(matches!(&events[..], [OutputEvent::Clicked(info)]
            if info.label.as_deref() == Some("Search") && info.selected == Some(true)));
    }

    for key in [Key::Space, Key::Enter] {
        check::<false>(key);
        check::<true>(key);
    }
}

#[test]
fn independent_activation_keys_and_a_removed_tab_follow_their_press_owner() {
    let ctx = Context::default();
    let mut selected = 0;
    let mut run = |events| {
        let mut clicked = false;
        frame(&ctx, events, |ui| {
            let response =
                ui.add(NavigationBar::new(&mut selected, &["Home", "More"]).icons(&["H", "M"]));
            ui.memory_mut(|m| m.request_focus(response.id.with(1usize)));
            clicked = response.clicked();
        });
        (selected, clicked)
    };
    run(vec![]);
    assert_eq!(run(vec![key(Key::Space, true)]), (0, false));
    frame(&ctx, vec![], |_| {});
    run(vec![]);
    assert_eq!(run(vec![key(Key::Space, false)]), (0, false));
    assert_eq!(
        run(vec![key(Key::Enter, true), key(Key::Space, true)]),
        (0, false)
    );
    assert_eq!(run(vec![key(Key::Enter, false)]), (1, true));
    assert_eq!(run(vec![key(Key::Space, false)]), (1, true));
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
fn a_clipped_bottom_destination_cannot_keep_focus_or_finish_a_press() {
    use egui::output::OutputEvent;

    fn check<const FLOAT: bool>(activation: Key) {
        let ctx = Context::default();
        let mut selected = 0;
        let mut draw = |clipped: bool, events, focus: Option<usize>| {
            let mut reports = Vec::new();
            let mut result = (false, false, Vec::new());
            frame(&ctx, events, |ui| {
                if clipped {
                    ui.shrink_clip_rect(Rect::from_min_size(ui.min_rect().min, vec2(160., 100.)));
                }
                let response = ui.add(
                    Navigation::<false, FLOAT>::new(&mut selected, &["Home", "Search"])
                        .width(320.)
                        .icons(&["H", "S"])
                        .on_select(|i| reports.push(i)),
                );
                if let Some(index) = focus {
                    ui.memory_mut(|m| m.request_focus(response.id.with(index)));
                }
                let second = ui.ctx().read_response(response.id.with(1usize)).unwrap();
                assert_eq!(second.interact_rect.is_positive(), !clipped);
                assert_eq!(second.sense.is_focusable(), !clipped);
                result = (
                    second.has_focus(),
                    response.clicked(),
                    ui.output(|o| o.events.clone()),
                );
            });
            (selected, reports, result)
        };

        draw(false, vec![], Some(1));
        assert!(draw(false, vec![key(activation, true)], None).2.0);
        assert!(!draw(true, vec![], None).2.0);
        let (index, reports, (_, clicked, events)) =
            draw(false, vec![key(activation, false)], None);
        assert_eq!(index, 0);
        assert!(reports.is_empty() && !clicked && events.is_empty());

        // Clipping cancels a touch as well, even if the same tab is
        // uncovered again before the contact ends.
        let touch = |phase| touch_events(1, phase, pos2(190., 25.), Echo::TouchOnly);
        draw(false, touch(egui::TouchPhase::Start), None);
        draw(true, vec![], None);
        let (index, reports, (_, clicked, events)) =
            draw(false, touch(egui::TouchPhase::End), None);
        assert_eq!(index, 0);
        assert!(reports.is_empty() && !clicked && events.is_empty());

        draw(true, vec![], Some(0));
        assert!(!draw(true, vec![key(Key::End, true)], None).2.0);
        draw(true, vec![key(Key::End, false)], None);
        let (_, _, (focused, _, events)) = draw(false, vec![key(Key::End, true)], None);
        assert!(focused);
        assert!(matches!(&events[..], [OutputEvent::FocusGained(info)]
            if info.label.as_deref() == Some("Search") && info.selected == Some(false)));
        draw(false, vec![key(Key::End, false)], None);
        draw(false, vec![key(activation, true)], None);
        let (index, reports, (_, clicked, events)) =
            draw(false, vec![key(activation, false)], None);
        assert_eq!(index, 1);
        assert_eq!(reports, [1]);
        assert!(clicked);
        assert!(matches!(&events[..], [OutputEvent::Clicked(info)]
            if info.label.as_deref() == Some("Search") && info.selected == Some(true)));
    }
    for key in [Key::Space, Key::Enter] {
        check::<false>(key);
        check::<true>(key);
    }
}

#[test]
fn a_reveal_clip_skips_hidden_icons_in_both_bottom_bars() {
    fn draw<const FLOAT: bool>(visible_width: f32) -> u32 {
        let drawn = Cell::new(0);
        frame(&Context::default(), vec![], |ui| {
            ui.shrink_clip_rect(Rect::from_min_size(
                ui.min_rect().min,
                vec2(visible_width, 100.),
            ));
            let mut selected = 1;
            let bar = Navigation::<false, FLOAT>::new(&mut selected, &["First", "Second"])
                .width(320.)
                .icon_painter(|_, i, _, _, _| drawn.set(drawn.get() | (1 << i)));
            assert_eq!(ui.add(bar).rect.width(), 320.);
            assert_eq!(selected, 1);
        });
        drawn.get()
    }
    for (width, seen) in [(0., 0), (160., 1), (320., 3)] {
        assert_eq!(draw::<false>(width), seen);
        assert_eq!(draw::<true>(width), seen);
    }
}

#[test]
fn clipped_selection_tweens_do_not_wake_the_host_and_reappear_at_elapsed_time() {
    let ctx = Context::default();
    let draw = |time, active, clipped| {
        let second = Cell::new(None);
        timed_frame(&ctx, time, |ui| {
            if clipped {
                ui.shrink_clip_rect(Rect::from_min_size(pos2(0., 150.), vec2(420., 100.)));
            }
            let mut selected = active;
            let bar = NavigationBar::new(&mut selected, &["First", "Second"])
                .mode(NavigationBarDisplayMode::IconWithSelectedLabel)
                .show_divider(false)
                .icon_painter(|_, index, bounds, _, _| {
                    if index == 1 {
                        second.set(Some(bounds.top()));
                    }
                });
            ui.add(bar);
        });
        second.get()
    };
    for i in 0..5 {
        assert_eq!(draw(i as f64 / 60., 0, true), None);
    }
    assert_eq!(draw(0.1, 1, true), None);
    assert!(!ctx.has_requested_repaint(), "{:?}", ctx.repaint_causes());
    assert!((8.0..15.).contains(&draw(0.25, 1, false).unwrap()));
    assert!(ctx.has_requested_repaint());
    for i in 0..5 {
        assert_eq!(draw(0.5 + i as f64 / 60., 1, false), Some(8.));
    }
    assert!(!ctx.has_requested_repaint(), "{:?}", ctx.repaint_causes());
}

#[test]
fn expanded_rail_stops_repainting_after_its_spring_settles() {
    let ctx = Context::default();
    let draw = |time, expanded| {
        let mut width = 0.;
        timed_frame(&ctx, time, |ui| {
            let mut selected = 0;
            let mut expanded = expanded;
            width = ui
                .add(
                    NavigationRail::new(&mut selected, &["First", "Second"])
                        .expanded_state(&mut expanded)
                        .show_divider(false),
                )
                .rect
                .width();
        });
        width
    };
    assert_eq!(draw(0., false), 80.);
    assert!((80.0..240.).contains(&draw(1. / 60., true)));
    assert!(ctx.has_requested_repaint());
    for i in 2..120 {
        if draw(i as f64 / 60., true) == 240. && !ctx.has_requested_repaint() {
            return;
        }
    }
    panic!("rail failed to settle: {:?}", ctx.repaint_causes());
}

#[test]
fn a_cancelled_press_cannot_click_on_return_or_on_a_late_pointer_release() {
    fn check<const FLOAT: bool>(x: f32) {
        let ctx = Context::default();
        let mut selected = 0;
        let mut run = |events| {
            let mut clicked = false;
            frame(&ctx, events, |ui| {
                clicked = ui
                    .add(
                        Navigation::<false, FLOAT>::new(&mut selected, &["Home", "More"])
                            .icons(&["H", "M"]),
                    )
                    .clicked();
            });
            (selected, clicked)
        };
        let pos = pos2(x, 25.);
        run(vec![]);
        for cancel in [
            // Crossing the left edge by one pixel stays within egui's click slop.
            Event::PointerMoved(pos2(x - 2., 25.)),
            Event::Touch {
                device_id: egui::TouchDeviceId(0),
                id: egui::TouchId(1),
                phase: egui::TouchPhase::Cancel,
                pos,
                force: None,
            },
        ] {
            run(vec![Event::PointerMoved(pos), button(x, 25., true)]);
            run(vec![cancel]);
            run(vec![Event::PointerMoved(pos)]);
            assert_eq!(run(vec![button(x, 25., false)]), (0, false));
        }
        // A complete new tap can arrive together in one frame.
        assert_eq!(
            run(vec![button(x, 25., true), button(x, 25., false)]),
            (1, true)
        );
    }
    check::<false>(211.);
    check::<true>(217.);
}

fn tab_scene<const FLOAT: bool>(ctx: &Context) -> impl FnMut(Vec<Event>) -> (usize, bool, bool) {
    let mut selected = 0;
    move |events| {
        let mut result = (false, false);
        frame(ctx, events, |ui| {
            let response = ui.add(
                Navigation::<false, FLOAT>::new(&mut selected, &["Home", "More"])
                    .icons(&["H", "M"]),
            );
            result = (response.clicked(), response.changed());
        });
        (selected, result.0, result.1)
    }
}

#[test]
fn queued_events_must_keep_the_press_inside_the_same_destination() {
    fn check<const FLOAT: bool>(x: f32) {
        let ctx = Context::default();
        let mut run = tab_scene::<FLOAT>(&ctx);
        run(vec![]);
        let down = button(x, 25., true);
        let up = button(x, 25., false);
        let outside = Event::PointerMoved(pos2(x - 2., 25.));
        let inside = Event::PointerMoved(pos2(x, 25.));
        // egui hit-tests at the final position. Neither a down in the
        // neighboring cell nor an excursion between repaints is a tap.
        assert_eq!(
            run(vec![button(x - 2., 25., true), up.clone()]),
            (0, false, false)
        );
        for cancel in [outside, Event::PointerGone] {
            run(vec![down.clone()]);
            assert_eq!(
                run(vec![cancel, inside.clone(), up.clone()]),
                (0, false, false)
            );
        }
        assert_eq!(
            run(vec![inside, down.clone(), up.clone(), Event::PointerGone]),
            (1, true, true)
        );
        // A reselect is still a click, with no new selection to animate.
        assert_eq!(run(vec![down, up]), (1, true, false));
    }
    check::<false>(211.);
    check::<true>(217.);
}

#[test]
fn disposed_destinations_cannot_complete_an_old_press() {
    fn check<const FLOAT: bool>() {
        let ctx = Context::default();
        let mut run = tab_scene::<FLOAT>(&ctx);
        run(vec![]);
        run(vec![button(240., 25., true)]);
        frame(&ctx, vec![], |_| {});
        run(vec![]);
        assert_eq!(run(vec![button(240., 25., false)]), (0, false, false));
        run(vec![button(240., 25., true)]);
        assert_eq!(run(vec![button(240., 25., false)]), (1, true, true));
    }
    check::<false>();
    check::<true>();
}

#[test]
fn only_the_contact_that_pressed_the_tab_can_cancel_it() {
    use egui::TouchPhase::{Cancel, End, Start};
    let touch = |id, phase| Event::Touch {
        device_id: egui::TouchDeviceId(1),
        id: egui::TouchId(id),
        phase,
        pos: pos2(240., 25.),
        force: None,
    };
    for (cancelled, remaining, expected) in [(1, 2, (0, false, false)), (2, 1, (1, true, true))] {
        let ctx = Context::default();
        let mut run = tab_scene::<false>(&ctx);
        run(vec![]);
        run(vec![touch(1, Start), button(240., 25., true)]);
        run(vec![touch(2, Start), touch(cancelled, Cancel)]);
        assert_eq!(
            run(vec![
                touch(remaining, End),
                button(240., 25., false),
                Event::PointerGone
            ]),
            expected
        );
    }
}

#[derive(Clone, Copy, Debug)]
enum Echo {
    TouchOnly,
    TouchFirst,
    PointerFirst,
}

fn touch_events(id: u64, phase: egui::TouchPhase, pos: egui::Pos2, echo: Echo) -> Vec<Event> {
    use egui::TouchPhase::{Cancel, End, Move, Start};
    let touch = Event::Touch {
        device_id: egui::TouchDeviceId(1),
        id: egui::TouchId(id),
        phase,
        pos,
        force: None,
    };
    if matches!(echo, Echo::TouchOnly) {
        return vec![touch];
    }
    let mut events = match phase {
        Start => vec![Event::PointerMoved(pos), button(pos.x, pos.y, true)],
        Move => vec![Event::PointerMoved(pos)],
        End | Cancel => vec![button(pos.x, pos.y, false), Event::PointerGone],
    };
    if matches!(echo, Echo::PointerFirst) {
        events.push(touch);
    } else {
        events.insert(0, touch);
    }
    events
}

#[test]
fn a_parent_taking_the_drag_cancels_a_pending_destination_tap() {
    use egui::TouchPhase::{End, Start};
    fn check<const FLOAT: bool>() {
        for echo in [None, Some(Echo::TouchFirst), Some(Echo::PointerFirst)] {
            let input = |pressed| match echo {
                None => vec![button(240., 25., pressed)],
                Some(echo) => {
                    touch_events(1, if pressed { Start } else { End }, pos2(240., 25.), echo)
                }
            };
            for immediate in [false, true] {
                let ctx = Context::default();
                let mut run = tab_scene::<FLOAT>(&ctx);
                run(vec![]);
                run(input(true));
                let parent = Id::new("parent scroll");
                ctx.set_dragged_id(parent);
                if !immediate {
                    run(vec![]);
                }
                assert_eq!(run(input(false)), (0, false, false));
                assert_eq!(ctx.drag_stopped_id(), Some(parent));
                run(input(true));
                assert_eq!(run(input(false)), (1, true, true));
            }
        }
    }
    check::<false>();
    check::<true>();
}

#[test]
fn an_overlapping_button_owns_paired_touch_in_either_echo_order() {
    use egui::TouchPhase::{End, Start};
    fn check<const FLOAT: bool>(echo: Echo) {
        let ctx = Context::default();
        let mut selected = 0;
        let mut run = |events| {
            let mut clicks = (false, false);
            frame(&ctx, events, |ui| {
                let bar = ui.add(
                    Navigation::<false, FLOAT>::new(&mut selected, &["Home", "More"])
                        .icons(&["H", "M"]),
                );
                let button = ui.interact(bar.rect, Id::new("overlay"), Sense::click());
                clicks = (bar.clicked(), button.clicked());
            });
            (selected, clicks)
        };
        let input = |phase| touch_events(1, phase, pos2(240., 25.), echo);
        run(vec![]);
        run(input(Start));
        assert_eq!(run(input(End)), (0, (false, true)));
        let mut tap = input(Start);
        tap.extend(input(End));
        assert_eq!(run(tap), (0, (false, true)));
    }
    for echo in [Echo::TouchFirst, Echo::PointerFirst] {
        check::<false>(echo);
        check::<true>(echo);
    }
}

#[test]
fn an_independent_mouse_drag_does_not_consume_a_touch_only_press() {
    use egui::TouchPhase::{End, Start};
    let ctx = Context::default();
    let mut run = tab_scene::<true>(&ctx);
    let touch = |phase| touch_events(1, phase, pos2(240., 25.), Echo::TouchOnly);
    run(vec![]);
    run(touch(Start));
    run(vec![button(20., 150., true)]);
    let parent = Id::new("independent drag");
    ctx.set_dragged_id(parent);
    assert_eq!(run(touch(End)), (1, true, true));
    assert_eq!(ctx.dragged_id(), Some(parent));
}

#[test]
fn a_drag_only_parent_present_at_down_still_allows_a_stationary_tap() {
    let ctx = Context::default();
    let parent = Id::new("parent scroll");
    let mut selected = 0;
    let mut run = |events| {
        let mut clicked = false;
        frame(&ctx, events, |ui| {
            let _ = ui.interact(ui.max_rect(), parent, Sense::drag());
            clicked = ui
                .add(NavigationBar::new(&mut selected, &["Home", "More"]))
                .clicked();
        });
        (selected, clicked)
    };
    run(vec![]);
    run(vec![button(240., 25., true)]);
    assert_eq!(ctx.dragged_id(), Some(parent));
    assert_eq!(run(vec![button(240., 25., false)]), (1, true));
}

#[test]
fn raw_and_echoed_touch_press_the_original_tab_and_commit_once() {
    use egui::TouchPhase::{Cancel, End, Move, Start};
    fn check<const FLOAT: bool>(echo: Echo) {
        let ctx = Context::default();
        let mut selected = 0;
        let mut run = |events| {
            let tint = Cell::new(0);
            let mut result = (false, false, 0);
            frame(&ctx, events, |ui| {
                let base = Color32::from_white_alpha(200);
                let response = ui.add(
                    Navigation::<false, FLOAT>::new(&mut selected, &["Home", "More"])
                        .colors(base, base)
                        .icon_painter(|_, i, _, color, _| {
                            if i == 1 {
                                tint.set(color.a());
                            }
                        }),
                );
                let clicks = ui.output(|o| {
                    o.events
                        .iter()
                        .filter(|event| matches!(event, egui::output::OutputEvent::Clicked(_)))
                        .count()
                });
                result = (response.clicked(), response.changed(), clicks);
            });
            (selected, tint.get(), result)
        };
        let home = pos2(180., 25.);
        let more = pos2(240., 25.);
        let input = |phase, pos| touch_events(1, phase, pos, echo);
        let idle = (0, 80, (false, false, 0));
        let pressed = (0, 120, (false, false, 0));
        assert_eq!(run(vec![]), idle);
        assert_eq!(run(input(Start, more)), pressed, "{echo:?}");
        assert_eq!(run(vec![]), pressed);
        let mut other = touch_events(2, Start, home, Echo::TouchOnly);
        other.extend(touch_events(2, End, home, Echo::TouchOnly));
        assert_eq!(run(other), pressed);
        assert_eq!(run(input(End, more)), (1, 200, (true, true, 1)));
        assert_eq!(run(vec![]), (1, 200, (false, false, 0)));
        let mut tap = input(Start, home);
        tap.extend(input(End, home));
        assert_eq!(run(tap), (0, 80, (true, true, 1)));
        for cancel in [input(Cancel, more), input(Move, home)] {
            assert_eq!(run(input(Start, more)), pressed);
            let mut end = cancel;
            end.extend(input(End, more));
            assert_eq!(run(end), idle);
        }
    }
    for echo in [Echo::TouchOnly, Echo::TouchFirst, Echo::PointerFirst] {
        check::<false>(echo);
        check::<true>(echo);
    }
}

#[test]
fn a_held_tab_does_not_open_a_context_menu_or_commit_after_leaving_its_edge() {
    use egui::TouchPhase::{End, Move, Start};
    fn check<const FLOAT: bool>(x: f32) {
        let ctx = Context::default();
        let mut selected = 0;
        let mut draw = |time, events| {
            let mut reports = Vec::new();
            let mut hit = None;
            let tint = Cell::new(0);
            let base = Color32::from_white_alpha(200);
            let _ = ctx.run(
                RawInput {
                    time: Some(time),
                    events,
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(420., 720.))),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        hit = Some(
                            ui.add(
                                Navigation::<false, FLOAT>::new(&mut selected, &["Home", "More"])
                                    .colors(base, base)
                                    .icon_painter(|_, index, _, color, _| {
                                        if index == 1 {
                                            tint.set(color.a());
                                        }
                                    })
                                    .on_select(|i| reports.push(i)),
                            ),
                        );
                    });
                },
            );
            let hit = hit.unwrap();
            assert!(!hit.secondary_clicked());
            (selected, hit.clicked(), tint.get(), reports)
        };
        let input = |phase, x| touch_events(1, phase, pos2(x, 25.), Echo::TouchFirst);
        draw(0., vec![]);
        for (time, leave) in [(0.1, true), (2., false)] {
            draw(time, input(Start, x));
            assert_eq!(draw(time + 1.5, vec![]), (0, false, 120, vec![]));
            assert!(ctx.interaction_snapshot(|s| s.long_touched.is_some()));
            if leave {
                assert_eq!(
                    draw(time + 1.6, input(Move, x - 2.)),
                    (0, false, 80, vec![])
                );
                assert_eq!(draw(time + 1.7, input(End, x)), (0, false, 80, vec![]));
            } else {
                assert_eq!(draw(time + 1.7, input(End, x)), (1, true, 200, vec![1]));
            }
        }
    }
    check::<false>(211.);
    check::<true>(217.);
}

#[test]
fn moving_a_parent_uses_screen_motion_and_the_current_cell_bounds() {
    use egui::TouchPhase::{End, Move, Start};
    for echo in [Echo::TouchOnly, Echo::TouchFirst, Echo::PointerFirst] {
        let ctx = Context::default();
        let mut selected = 0;
        let mut run = |dy, events| {
            let mut clicked = false;
            frame(&ctx, events, |ui| {
                let rect = ui.max_rect().translate(vec2(0., dy));
                let mut parent = ui.new_child(UiBuilder::new().max_rect(rect));
                clicked = parent
                    .add(NavigationBar::new(&mut selected, &["Home", "More"]).icons(&["H", "M"]))
                    .clicked();
            });
            (selected, clicked)
        };
        let input = |phase, y| touch_events(1, phase, pos2(240., y), echo);
        run(0., vec![]);
        run(0., input(Start, 25.));
        // Scrolling the cell away and back cancels a stationary contact.
        run(80., vec![]);
        run(0., vec![]);
        assert_eq!(run(0., input(End, 25.)), (0, false));
        run(0., input(Start, 25.));
        // A parent following a drag keeps the local position fixed.
        run(18., input(Move, 43.));
        assert_eq!(run(18., input(End, 43.)), (0, false));
        run(18., input(Start, 43.));
        assert_eq!(run(19., input(End, 44.)), (1, true));
    }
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

fn timed_frame(ctx: &Context, time: f64, mut show: impl FnMut(&mut Ui)) {
    let input = RawInput {
        time: Some(time),
        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(420., 720.))),
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| {
        CentralPanel::default()
            .frame(Frame::NONE)
            .show(ctx, |ui| show(ui));
    });
}

#[test]
fn measured_and_rendered_caption_gap_follow_the_same_interrupted_tween() {
    let ctx = Context::default();
    let run = |time, caption| {
        let mut height = 0.;
        timed_frame(&ctx, time, |ui| {
            let mut selected = 0;
            let bar = NavigationBar::new(&mut selected, &["Home"])
                .icons(&["X"])
                .mode(NavigationBarDisplayMode::IconOnly)
                .show_divider(false)
                .caption_inset(caption);
            height = bar.height(ui);
            if caption > 0. {
                ui.label("Additional page content");
            }
            assert_eq!(height, ui.add(bar).rect.height());
        });
        height
    };
    assert_eq!(run(0., 0.), 56.);
    assert_eq!(run(0.1, 40.), 56.);
    // At half-time the easing is 0.7756. The 31-pixel gap compacts by 8.
    assert_eq!(run(0.25, 40.), 48. + 31.);
    assert_eq!(run(0.25, 0.), 48. + 31.);
    assert_eq!(run(0.4, 0.), 56. + 7.);
    assert_eq!(run(0.6, 0.), 56.);
}

#[test]
fn hidden_label_icon_tweens_on_compaction_and_selection_retargets_it() {
    let ctx = Context::default();
    let run = |time, inset, active| {
        let top = Cell::new(f32::NAN);
        timed_frame(&ctx, time, |ui| {
            let mut selected = active;
            ui.add(
                NavigationBar::new(&mut selected, &["One", "Two"])
                    .show_divider(false)
                    .bottom_inset(inset)
                    .mode(NavigationBarDisplayMode::IconWithSelectedLabel)
                    .icon_painter(|_, i, r, _, _| {
                        if i == 1 {
                            top.set(r.top());
                        }
                    }),
            );
        });
        top.get()
    };
    assert_eq!(run(0., 0., 0), 15.);
    assert_eq!(run(0.1, 32., 0), 15.);
    // First frame-clock sample of the new padding, before the intermediate value.
    assert_eq!(run(0.11, 32., 0), 15.);
    assert_eq!(run(0.25, 32., 0), 12.);
    assert_eq!(run(0.25, 32., 1), 12.);
    assert_eq!(run(0.26, 32., 1), 12.);
    assert_eq!(run(0.4, 32., 1), 9.);
    assert_eq!(run(0.6, 32., 1), 8.);
    ctx.style_mut(|s| s.animation_time = 0.);
    assert_eq!(run(0.61, 32., 0), 11.);
}

#[test]
fn fractional_density_rounds_the_system_threshold_and_corner_gaps_in_pixels() {
    let ctx = Context::default();
    let ppp = 1.75;
    ctx.set_pixels_per_point(ppp);
    frame(&ctx, vec![], |ui| {
        let mut selected = 0;
        let mode = NavigationBarDisplayMode::IconOnly;
        let docked = NavigationBar::new(&mut selected, &["Home"])
            .mode(mode)
            .icons(&["X"])
            .show_divider(false)
            .screen_corner_radius(55.);
        assert!((docked.height(ui) * ppp - (98. + 24.)).abs() < 0.01);
        ui.add(docked);
        let compact = NavigationBar::new(&mut selected, &["Home"])
            .mode(mode)
            .icons(&["X"])
            .show_divider(false)
            .bottom_inset(39. / ppp);
        // The threshold rounds to 37 px, so the 98 px item shrinks by 2 px.
        assert!((compact.height(ui) * ppp - (96. + 39.)).abs() < 0.01);
        ui.add(compact);
        let floating = FloatingNavigationBar::new(&mut selected, &["Home"])
            .icons(&["X"])
            .screen_corner_radius(55.);
        assert!((floating.height(ui) * ppp - (91. + 37.)).abs() < 0.01);
    });
}

#[test]
fn constrained_floating_bar_reserves_outside_padding_before_measuring_the_row() {
    frame(&Context::default(), vec![], |ui| {
        for rtl in [false, true] {
            for (align, start) in [(Align::Min, 36.), (Align::Max, 0.)] {
                let layout = if rtl {
                    egui::Layout::right_to_left(Align::Min)
                } else {
                    egui::Layout::left_to_right(Align::Min)
                };
                ui.with_layout(layout, |ui| {
                    let mut selected = 0;
                    let bounds = Cell::new([Rect::NOTHING; 4]);
                    let response = ui.add(
                        FloatingNavigationBar::new(&mut selected, &["A", "B", "C", "D"])
                            .width(270.)
                            .horizontal_alignment(align)
                            .icon_painter(|_, i, r, _, _| {
                                let mut rects = bounds.get();
                                rects[i] = r;
                                bounds.set(rects);
                            }),
                    );
                    for (i, r) in bounds.get().iter().enumerate() {
                        let x = if rtl {
                            response.rect.right() - r.center().x
                        } else {
                            r.center().x - response.rect.left()
                        };
                        assert_eq!(x, start + [36., 96., 156., 207.][i]);
                        assert_eq!(r.size(), Vec2::splat(if i == 3 { 10. } else { 28. }));
                    }
                });
            }
        }
    });
}

#[test]
fn floating_divider_precedes_the_squircle_shadow_and_fill() {
    let ctx = Context::default();
    for shadow in [true, false] {
        let out = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let mut selected = 0;
                ui.add(
                    FloatingNavigationBar::new(&mut selected, &["A", "B"])
                        .width(320.)
                        .icon_painter(|_, _, _, _, _| {})
                        .color(Color32::RED)
                        .show_divider(true)
                        .shadow_elevation(f32::from(shadow)),
                );
            });
        });
        let layers: Vec<_> = out
            .shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                egui::Shape::Path(p) if p.fill == Color32::RED => Some("fill"),
                egui::Shape::Path(_) => Some("outline"),
                egui::Shape::Mesh(m) => {
                    assert_eq!(m.vertices.iter().map(|v| v.color.a()).max(), Some(51));
                    Some("shadow")
                }
                _ => None,
            })
            .collect();
        if shadow {
            assert_eq!(layers, ["outline", "shadow", "fill"]);
        } else {
            assert_eq!(layers, ["outline", "fill"]);
        }
    }
}

#[test]
fn changing_to_a_wider_bold_face_remeasures_before_the_frame_is_presented() {
    let ctx = Context::default();
    let mut fonts = egui::FontDefinitions::default();
    let monospace = fonts.families[&egui::FontFamily::Monospace].clone();
    fonts
        .families
        .insert(crate::typography::FontWeight::Bold.family(), monospace);
    ctx.set_fonts(fonts);
    let mut selected = 0;
    let mut run = |events| {
        let mut height = 0.;
        frame(&ctx, events, |ui| {
            height = ui
                .add(
                    NavigationBar::new(&mut selected, &["A", "iiiiiiiiiiiiiiiiii"])
                        .width(136.)
                        .icons(&["X", "Y"])
                        .show_divider(false),
                )
                .rect
                .height();
        });
        height
    };
    let old = run(vec![]);
    run(vec![
        Event::PointerMoved(pos2(100., 22.)),
        button(100., 22., true),
    ]);
    let changed = run(vec![button(100., 22., false)]);
    assert!(changed > old);
    assert_eq!(changed, run(vec![]));
}

#[test]
fn collapsed_hosts_do_not_create_fallback_destinations() {
    frame(&Context::default(), vec![], |ui| {
        let mut selected = 0;
        let empty = Rect::from_min_size(ui.min_rect().min, vec2(0., 180.));
        let mut child = ui.new_child(UiBuilder::new().max_rect(empty));
        let dock = NavigationBar::new(&mut selected, &["a", "b"])
            .mode(NavigationBarDisplayMode::IconOnly)
            .icon_content(|_, _, _, _| panic!("collapsed dock"));
        assert_eq!(child.add(dock).rect.width(), 0.);
        let floating = FloatingNavigationBar::new(&mut selected, &["a", "b"])
            .icon_content(|_, _, _, _| panic!("collapsed floating bar"));
        assert_eq!(child.add(floating).rect.width(), 0.);
    });
}

#[test]
fn an_oppositely_packed_parent_keeps_navigation_order_and_insets() {
    for rtl in [false, true] {
        frame(&Context::default(), vec![], |ui| {
            let pack = if rtl {
                egui::Layout::left_to_right(Align::Min)
            } else {
                egui::Layout::right_to_left(Align::Min)
            };
            let slot = UiBuilder::new()
                .layout(pack)
                .ui_stack_info(crate::menus::direction_info(rtl));
            ui.scope_builder(slot, |ui| {
                let mut selected = 0;
                let centers = Cell::new([0.; 2]);
                let draw = |child: &mut Ui, i: usize, _: Color32, _: bool| {
                    assert_eq!(child.layout().prefer_right_to_left(), rtl);
                    let mut xs = centers.get();
                    xs[i] = child.max_rect().center().x;
                    centers.set(xs);
                };
                let offsets = |r: Rect| {
                    centers
                        .get()
                        .map(|x| if rtl { r.right() - x } else { x - r.left() })
                };
                let dock = NavigationBar::new(&mut selected, &["a", "b"])
                    .width(200.)
                    .horizontal_insets(24., 8.)
                    .mode(NavigationBarDisplayMode::IconOnly)
                    .icon_content(draw);
                assert_eq!(offsets(ui.add(dock).rect), [66., 150.]);
                let floating = FloatingNavigationBar::new(&mut selected, &["a", "b"])
                    .width(200.)
                    .horizontal_insets(24., 8.)
                    .horizontal_alignment(Align::Min)
                    .icon_content(draw);
                assert_eq!(offsets(ui.add(floating).rect), [96., 156.]);
            });
        });
    }
}

#[test]
fn a_constrained_docked_icon_fits_inside_its_weighted_slot() {
    frame(&Context::default(), vec![], |ui| {
        let mut selected = 0;
        let icons = Cell::new([Rect::NOTHING; 2]);
        let response = ui.add(
            NavigationBar::new(&mut selected, &["Left", "Right"])
                .width(40.)
                .mode(NavigationBarDisplayMode::IconOnly)
                .icon_painter(|_, i, rect, _, _| {
                    let mut bounds = icons.get();
                    bounds[i] = rect;
                    icons.set(bounds);
                }),
        );
        let [left, right] = icons.get();
        assert_eq!(left.size(), Vec2::splat(20.));
        assert_eq!(right.size(), Vec2::splat(20.));
        assert_eq!(left.left(), response.rect.left());
        assert_eq!(left.right(), right.left());
        assert_eq!(right.right(), response.rect.right());
    });
}

#[test]
fn a_constrained_floating_badge_keeps_the_full_height_icon_anchor() {
    let ctx = Context::default();
    Palette::LIGHT.apply(&ctx);
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(420., 180.))),
        ..Default::default()
    };
    let output = ctx.run(raw, |ctx| {
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            let mut selected = 0;
            ui.add(
                FloatingNavigationBar::new(&mut selected, &["A", "B", "C", "D"])
                    .width(270.)
                    .horizontal_alignment(Align::Min)
                    .icon_painter(|_, _, _, _, _| {})
                    .badge(3, Badge::dot()),
            );
        });
    });
    let dot = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Path(p) if p.fill == Color32::from_rgb(0xe9, 0x46, 0x34) => {
                Some(Rect::from_points(&p.points))
            }
            _ => None,
        })
        .expect("a badge on the narrow last destination");
    assert!((dot.top() - 12.).abs() < 0.01, "{dot:?}");
}
