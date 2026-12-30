// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

use egui::{
    Align, CentralPanel, Context, Event, Frame, Layout, Modifiers, PointerButton, Pos2, RawInput,
    Rect, Response, pos2, vec2,
};
use std::cell::Cell;

fn pass(ctx: &Context, ppp: f32, time: f64, events: Vec<Event>, mut show: impl FnMut(&mut Ui)) {
    let mut input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 240.))),
        time: Some(time),
        events,
        ..Default::default()
    };
    input
        .viewports
        .get_mut(&input.viewport_id)
        .unwrap()
        .native_pixels_per_point = Some(ppp);
    let _ = ctx.run(input, |ctx| {
        CentralPanel::default()
            .frame(Frame::NONE)
            .show(ctx, &mut show);
    });
}

fn item(ctx: &Context, outer: &Response, n: usize, i: usize, rtl: bool) -> Rect {
    let key = outer.id.with(("glass", n, false, rtl)).with(i);
    ctx.read_response(key).unwrap().rect
}

fn near(a: f32, b: f32) {
    assert!((a - b).abs() < 0.025, "expected {a} near {b}");
}

#[test]
fn navigation_fills_the_safe_width_and_only_rounds_a_requested_margin() {
    for ppp in [1., 1.75] {
        let ctx = Context::default();
        pass(&ctx, ppp, 0., vec![], |ui| {
            for margin in [None, Some(24.), Some(10.5)] {
                let mut selected = 0;
                let mut bar =
                    GlassNavigationBar::new(&mut selected, &["", ""]).horizontal_insets(12., 4.);
                if let Some(value) = margin {
                    bar = bar.horizontal_margin(value);
                }
                let response = ui.add(bar);
                let face =
                    item(&ctx, &response, 2, 0, false).union(item(&ctx, &response, 2, 1, false));
                let margin_px = (margin.unwrap_or(0.) * ppp).round();
                near(face.left() * ppp, 12. * ppp + margin_px);
                near(face.right() * ppp, 396. * ppp - margin_px);
            }
        });
    }
}

#[test]
fn horizontal_cutouts_surround_the_hosts_margin_and_relocate_both_hit_and_icon() {
    for rtl in [false, true] {
        for cap in [280., 220.] {
            let ctx = Context::default();
            pass(&ctx, 1., 0., vec![], |ui| {
                let layout = if rtl {
                    Layout::right_to_left(Align::Min)
                } else {
                    Layout::left_to_right(Align::Min)
                };
                ui.with_layout(layout, |ui| {
                    let mut selected = 0;
                    let icon = Cell::new(Rect::NOTHING);
                    let bar = GlassNavigationBar::new(&mut selected, &["", ""])
                        .horizontal_margin(24.)
                        .horizontal_insets(60., 12.)
                        .capsule_max_width(cap)
                        .icon_painter(|_, index, rect, _, _| {
                            if index == 0 {
                                icon.set(rect)
                            }
                        });
                    assert_eq!(bar.height(ui), 75.);
                    let response = ui.add(bar);
                    assert_eq!(response.rect.width(), 400.);
                    let a = item(&ctx, &response, 2, 0, rtl);
                    let b = item(&ctx, &response, 2, 1, rtl);
                    let body = a.union(b);
                    let center = if rtl { 176. } else { 224. };
                    near(body.center().x, center);
                    near(body.width(), cap);
                    near(body.top(), response.rect.top());
                    near(response.rect.bottom() - body.bottom(), 21.);
                    let slot = (cap - 16.) / 2.;
                    let start = body.left() + 8. + if rtl { slot } else { 0. };
                    near(icon.get().left(), start + ((slot - 25.) * 0.5).round());
                    assert!(a.contains_rect(icon.get()));
                });
            });
        }
    }
}

#[test]
fn an_oppositely_packed_slot_preserves_logical_edges_icons_and_pointer_selection() {
    for rtl in [true, false] {
        let ctx = Context::default();
        let mut selected = 0;
        let mut draw = |time, events| {
            let mut target = Pos2::ZERO;
            pass(&ctx, 1., time, events, |ui| {
                let pack = if rtl {
                    Layout::left_to_right(Align::Min)
                } else {
                    Layout::right_to_left(Align::Min)
                };
                let slot = egui::UiBuilder::new()
                    .layout(pack)
                    .ui_stack_info(crate::menus::direction_info(rtl));
                ui.scope_builder(slot, |ui| {
                    let icon = Cell::new(Rect::NOTHING);
                    let bar = GlassNavigationBar::new(&mut selected, &["", ""])
                        .horizontal_margin(24.)
                        .horizontal_insets(60., 12.)
                        .capsule_max_width(280.)
                        .icon_painter(|_, index, rect, _, _| {
                            if index == 1 {
                                icon.set(rect);
                            }
                        });
                    let response = ui.add(bar);
                    let first = item(&ctx, &response, 2, 0, rtl);
                    let second = item(&ctx, &response, 2, 1, rtl);
                    assert_eq!(first.center().x > second.center().x, rtl);
                    near(
                        first.union(second).center().x,
                        if rtl { 176. } else { 224. },
                    );
                    assert!(second.contains_rect(icon.get()));
                    target = second.center();
                });
            });
            target
        };
        let pos = draw(0., vec![]);
        let event = |pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        draw(0.1, vec![Event::PointerMoved(pos), event(true)]);
        draw(0.2, vec![event(false)]);
        assert_eq!(selected, 1);
    }
}

#[test]
fn fractional_safe_edges_and_capped_bar_center_in_integer_pixels_relative_to_start() {
    let ppp = 1.75;
    for rtl in [false, true] {
        let ctx = Context::default();
        pass(&ctx, ppp, 0., vec![], |ui| {
            let layout = if rtl {
                Layout::right_to_left(Align::Min)
            } else {
                Layout::left_to_right(Align::Min)
            };
            ui.with_layout(layout, |ui| {
                let mut selected = 0;
                let bar = GlassNavigationBar::new(&mut selected, &["A"])
                    .horizontal_margin(24.)
                    .horizontal_insets(31.1, 7.2)
                    .capsule_max_width(200.);
                let response = ui.add(bar);
                let face = item(&ctx, &response, 1, 0, rtl);
                // 700 - 54 - 13 - 2*42 - 350 = 199 px left over. The
                // Layout places 99 px on the start side, 100 on the end.
                let origin = if rtl {
                    response.rect.right() - face.right()
                } else {
                    face.left() - response.rect.left()
                };
                near(origin * ppp, 195.);
                near(face.width() * ppp, 350.);
            });
        });
    }
}

#[test]
#[cfg(not(target_os = "ios"))]
fn corner_floor_cutout_and_navigation_are_unioned_without_compacting_the_body() {
    let ctx = Context::default();
    for (index, (corner, nav, cutout, gap)) in [
        (0., 0., 0., 21.),
        (20., 0., 0., 12.),
        (50., 0., 0., 19.),
        (120., 0., 0., 28.),
        (50., 23., 17., 23.),
        (50., 23., 34., 34.),
        (50., 56., 34., 56.),
        (f32::NAN, -30., f32::INFINITY, 21.),
    ]
    .into_iter()
    .enumerate()
    {
        pass(&ctx, 1., index as f64, vec![], |ui| {
            ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
                let mut selected = 0;
                let icon = Cell::new(Rect::NOTHING);
                let bar = GlassNavigationBar::new(&mut selected, &[""])
                    .screen_corner_radius(corner)
                    .bottom_inset(nav)
                    .bottom_cutout_inset(cutout)
                    .icon_painter(|_, _, r, _, _| icon.set(r));
                let expected = 54. + gap;
                near(bar.height(ui), expected);
                let response = ui.add(bar);
                near(response.rect.height(), expected);
                let body = item(&ctx, &response, 1, 0, false);
                near(body.bottom(), 240. - gap);
                near(body.height(), 54.);
                near(icon.get().center().y, 240. - gap - 27.);
            });
        });
    }
}

#[test]
#[cfg(not(target_os = "ios"))]
fn caption_tween_survives_intervening_widgets_and_reverses_from_the_live_value() {
    let ctx = Context::default();
    for (frame, (time, caption, enabled, gap)) in [
        (0., 0., true, 21.),
        (0.1, 64., true, 21.),
        (0.25, 64., true, 50.),
        (0.25, 32., true, 50.),
        (0.4, 32., true, 36.),
        (0.56, 32., true, 32.),
        (0.6, 70., false, 0.),
        (0.61, 45., true, 45.),
    ]
    .into_iter()
    .enumerate()
    {
        pass(&ctx, 1., time, vec![], |ui| {
            let mut selected = 0;
            let bar = GlassNavigationBar::new(&mut selected, &["A"])
                .default_window_insets_padding(enabled)
                .caption_inset(caption);
            let measured = bar.height(ui);
            near(measured, 54. + gap);
            ui.skip_ahead_auto_ids(frame + 1);
            let response = ui.add(bar);
            near(response.rect.height(), measured);
            near(
                response.rect.bottom() - item(&ctx, &response, 1, 0, false).bottom(),
                gap,
            );
        });
    }
}

#[test]
#[cfg(not(target_os = "ios"))]
fn caption_union_rounds_to_physical_pixels_and_honors_reduced_motion() {
    let ctx = Context::default();
    let ppp = 1.75;
    for (time, caption, reduced, gap_px) in [
        (0., 0., false, 40.),
        (0.1, 40., false, 40.),
        (0.25, 40., false, 54.),
        (0.3, 50.4, true, 88.),
        (0.31, 0., true, 40.),
    ] {
        pass(&ctx, ppp, time, vec![], |ui| {
            if reduced {
                ui.style_mut().animation_time = 0.;
            }
            let mut selected = 0;
            let bar = GlassNavigationBar::new(&mut selected, &[""])
                .bottom_inset(22.9)
                .caption_inset(caption);
            let height = bar.height(ui);
            let response = ui.add(bar);
            let body = item(&ctx, &response, 1, 0, false);
            assert_eq!(height, response.rect.height());
            assert_eq!(
                ((response.rect.bottom() - body.bottom()) * ppp).round(),
                gap_px
            );
        });
    }
}

#[test]
fn caller_managed_insets_leave_the_custom_margin_and_exact_desktop_endpoint() {
    // Modifier.padding(10.dp) rounds each physical edge, including half pixels.
    for (ppp, margin_px) in [(1., 10.), (1.75, 18.), (2.75, 28.)] {
        let ctx = Context::default();
        pass(&ctx, ppp, 0., vec![], |ui| {
            let mut selected = 0;
            let bar = GlassNavigationBar::new(&mut selected, &["One", "Two"]);
            assert_eq!(bar.height(ui), 75.);
            assert_eq!(ui.add(bar).rect.height(), 75.);
            let external = GlassNavigationBar::new(&mut selected, &["One", "Two"])
                .default_window_insets_padding(false)
                .horizontal_insets(70., 5.)
                .horizontal_margin(10.)
                .screen_corner_radius(100.)
                .bottom_inset(43.)
                .bottom_cutout_inset(55.)
                .caption_inset(60.);
            assert_eq!(external.height(ui), 54.);
            let shown = ui.add(external);
            let a = item(&ctx, &shown, 2, 0, false);
            let b = item(&ctx, &shown, 2, 1, false);
            near(a.left() * ppp, margin_px);
            near((400. - b.right()) * ppp, margin_px);
            near(b.bottom(), shown.rect.bottom());
        });
    }
}

#[test]
fn click_in_cutout_or_bottom_gap_cannot_select_a_destination() {
    let ctx = Context::default();
    let mut selected = 1;
    for (i, pos) in [
        None,
        Some(pos2(38., 20.)),
        Some(pos2(107., 70.)),
        Some(pos2(107., 20.)),
    ]
    .into_iter()
    .enumerate()
    {
        let events = pos.map_or_else(Vec::new, |pos| {
            [true, false]
                .into_iter()
                .map(|pressed| Event::PointerButton {
                    pos,
                    pressed,
                    button: PointerButton::Primary,
                    modifiers: Modifiers::NONE,
                })
                .collect()
        });
        pass(&ctx, 1., i as f64, events, |ui| {
            ui.add(
                GlassNavigationBar::new(&mut selected, &["A", "B"])
                    .horizontal_insets(60., 12.)
                    .bottom_inset(48.),
            );
        });
        assert_eq!(selected, if i == 3 { 0 } else { 1 });
    }
}

#[test]
fn narrow_glass_icons_fit_between_the_two_rounded_padding_edges() {
    for rtl in [false, true] {
        for (ppp, size_px) in [(1., 10.), (1.75, 17.)] {
            let ctx = crate::typography::test_metrics_context(true);
            pass(&ctx, ppp, 0., vec![], |ui| {
                let layout = if rtl {
                    Layout::right_to_left(Align::Min)
                } else {
                    Layout::left_to_right(Align::Min)
                };
                ui.with_layout(layout, |ui| {
                    let mut selected = 0;
                    let count = Cell::new(0);
                    let bar = GlassNavigationBar::new(&mut selected, &["Very long label", "B"])
                        .font_scale(1.6)
                        .capsule_max_width(56.)
                        .icon_painter(|_, _, rect, _, _| {
                            near(rect.width() * ppp, size_px);
                            near(rect.height() * ppp, size_px);
                            count.set(count.get() + 1);
                        });
                    let height = bar.height(ui);
                    near(ui.add(bar).rect.height(), height);
                    assert_eq!(count.get(), 2);
                });
            });
        }
    }
}

#[test]
fn narrower_safe_area_remeasures_wrapped_captions_before_allocation() {
    let ctx = Context::default();
    pass(&ctx, 1., 0., vec![], |ui| {
        let labels = ["Internal storage", "DataBackup"];
        let mut selected = 0;
        near(
            GlassNavigationBar::new(&mut selected, &labels)
                .horizontal_margin(24.)
                .icons(&["a", "b"])
                .height(ui),
            75.,
        );
        let constrained = GlassNavigationBar::new(&mut selected, &labels)
            .horizontal_margin(24.)
            .icons(&["a", "b"])
            .horizontal_insets(116., 90.);
        let height = constrained.height(ui);
        assert!(height > 75.);
        let response = ui.add(constrained);
        assert_eq!(height, response.rect.height());
        let a = item(&ctx, &response, 2, 0, false);
        let b = item(&ctx, &response, 2, 1, false);
        near(a.left(), 140.);
        near(b.right(), 286.);
        near(response.rect.bottom() - a.bottom(), 21.);
    });
}

#[test]
fn ios_reduces_only_the_home_indicator_before_applying_cutout_and_minimum() {
    assert_eq!(ios_bottom(0., 0., 2.), 21.);
    assert_eq!(ios_bottom(34., 0., 3.), 21.);
    assert_eq!(ios_bottom(40., 0., 2.), 27.);
    assert_eq!(ios_bottom(40., 34., 2.), 34.);
    assert_eq!(ios_bottom(39.8, 0., 1.75) * 1.75, 47.);
}
