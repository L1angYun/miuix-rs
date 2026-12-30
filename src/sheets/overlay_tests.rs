// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{Event, Modifiers, MouseWheelUnit, PointerButton, RawInput, pos2};

fn input(events: Vec<Event>) -> RawInput {
    RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(6., 9.), vec2(420., 720.))),
        events,
        ..Default::default()
    }
}

fn context() -> Context {
    let ctx = Context::default();
    ctx.style_mut(|s| {
        s.animation_time = 0.;
        s.spacing.item_spacing.y = 0.;
    });
    ctx
}

fn mark(rect: Rect, index: u8) -> Shape {
    Shape::rect_filled(rect, 0., Color32::from_rgb(index, 43, 98))
}

#[test]
fn measured_overlay_orders_the_capture_body_band_actions_and_foreground() {
    let ctx = context();
    let mut open = true;
    let mut frame = |overlay, extra| {
        let mut panel = Rect::NOTHING;
        let out = ctx.run(input(vec![]), |ctx| {
            panel = BottomSheet::new("order")
                .overlay_header(overlay)
                .window_insets(0., 120.)
                .surface(|s| mark(s.rect, 1))
                .background_modifier(|s| {
                    Shape::Callback(egui::PaintCallback {
                        rect: s.rect,
                        callback: std::sync::Arc::new(2_u8),
                    })
                })
                .body_modifier(|s| mark(s.rect, 4))
                .header_background(|s| mark(s.header_rect, 5))
                .header_bottom_content(|ui| {
                    let (_, row) = ui.allocate_space(vec2(20., extra));
                    ui.painter().add(mark(row, 6));
                })
                .foreground_surface(|s| mark(s.rect, 7))
                .show(ctx, &mut open, |ui| {
                    let (_, row) = ui.allocate_space(vec2(20., 100.));
                    ui.painter().add(mark(row, 3));
                })
                .rect
                .unwrap();
        });
        let mut order = Vec::new();
        let mut rects = [Rect::NOTHING; 8];
        for entry in out.shapes {
            let (index, rect) = match entry.shape {
                Shape::Rect(r) if r.fill.g() == 43 && r.fill.b() == 98 => (r.fill.r(), r.rect),
                Shape::Callback(c) => (*c.callback.downcast_ref::<u8>().unwrap(), c.rect),
                _ => continue,
            };
            order.push(index);
            rects[index as usize] = rect;
        }
        (panel, rects, order)
    };
    frame(true, 10.);
    for extra in [10., 28.] {
        let (panel, rects, order) = frame(true, extra);
        assert_eq!(order, [1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(panel.bottom(), 609.);
        assert_eq!(panel.height(), 24. + extra + 100.);
        for layer in [1, 2, 4, 7] {
            assert_eq!(rects[layer], panel);
        }
        assert_eq!(rects[5].width(), panel.width());
        assert_eq!(rects[5].height(), 24. + extra);
        assert_eq!(rects[5].bottom(), rects[6].bottom());
        assert_eq!(rects[3].top(), rects[5].bottom());
    }
    let (_, _, order) = frame(false, 28.);
    assert_eq!(order, [1, 6, 3]);
}

#[test]
fn background_children_follow_paint_and_hit_order_without_reflow_or_id_changes() {
    let ctx = context();
    let mut open = true;
    let mut frame = |events, overlay, slots| {
        let mut panel = Rect::NOTHING;
        let mut header = None;
        let mut body = None;
        let hit = std::cell::Cell::new(None);
        let mark_hit = |ui: &Ui, row: &egui::Response, n| {
            ui.painter().add(mark(row.rect, n));
            if row.clicked() {
                assert!(hit.replace(Some(n)).is_none());
            }
        };
        let output = ctx.run(input(events), |ctx| {
            let mut sheet = BottomSheet::new("background children")
                .overlay_header(overlay)
                .surface(|s| mark(s.rect, 1))
                .background_modifier(|s| mark(s.rect, 2))
                .body_modifier(|s| mark(s.rect, 5))
                .header_background(|s| mark(s.header_rect, 6))
                .header_bottom_content(|ui| {
                    let row = ui.allocate_response(vec2(ui.available_width(), 32.), Sense::click());
                    mark_hit(ui, &row, 8);
                    header = Some(row.id);
                })
                .foreground_surface(|s| mark(s.rect, 9));
            if slots {
                sheet = sheet
                    .background_ui(|ui, s| {
                        assert_eq!(ui.max_rect(), s.rect);
                        assert_eq!(ui.min_rect(), s.rect);
                        let row = ui.interact(s.rect, ui.id().with("fill"), Sense::click());
                        mark_hit(ui, &row, 3);
                    })
                    .header_background_ui(|ui, s| {
                        assert_eq!(ui.max_rect(), s.rect);
                        let band = vec2(s.rect.width(), s.header_rect.height() + 30.);
                        let row = ui.allocate_response(band, Sense::click());
                        mark_hit(ui, &row, 7);
                        // A background cannot contribute to the measured body.
                        ui.add_space(900.);
                    });
            }
            panel = sheet
                .show(ctx, &mut open, |ui| {
                    let row =
                        ui.allocate_response(vec2(ui.available_width(), 124.), Sense::click());
                    mark_hit(ui, &row, 4);
                    body = Some(row.id);
                })
                .rect
                .unwrap();
        });
        let order = output
            .shapes
            .into_iter()
            .filter_map(|entry| match entry.shape {
                Shape::Rect(r) if r.fill.g() == 43 && r.fill.b() == 98 => Some(r.fill.r()),
                _ => None,
            })
            .collect::<Vec<_>>();
        (panel, (body.unwrap(), header.unwrap()), order, hit.get())
    };
    frame(vec![], true, false);
    let (panel, ids, _, _) = frame(vec![], true, false);
    let (with_slots, new_ids, order, _) = frame(vec![], true, true);
    assert_eq!((with_slots, new_ids), (panel, ids));
    assert_eq!(panel.height(), 180.);
    assert_eq!(order, [1, 2, 3, 4, 5, 6, 7, 8, 9]);
    for (x, y, expected) in [
        (12., 120., 3),
        (160., 120., 4),
        (160., 72., 7),
        (160., 40., 8),
    ] {
        let pos = panel.min + vec2(x, y);
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(vec![Event::PointerMoved(pos), button(true)], true, true);
        assert_eq!(frame(vec![button(false)], true, true).3, Some(expected));
    }
    assert_eq!(frame(vec![], false, true).2, [1, 8, 4]);
}

#[test]
fn wrapping_and_ime_changes_submit_each_background_once_at_the_final_inset() {
    // BottomSheetOverlayColumn measures the header first. Background gets
    // totalHeight but HeaderBackground has bodyHeight as its upper bound.
    for body in [90., 1500.] {
        let ctx = context();
        let mut open = true;
        let mut frame = |width, ime, events| {
            let mut raw = input(events);
            raw.screen_rect = Some(Rect::from_min_size(pos2(6., 9.), vec2(width, 720.)));
            let mut base = Vec::new();
            let mut band = Vec::new();
            let mut painted = None;
            let mut body_rect = Rect::NOTHING;
            let output = ctx.run(raw, |ctx| {
                body_rect = BottomSheet::new("wrap")
                    .overlay_header(true)
                    .title("Choose the folders that should be available offline on this device")
                    .header_bottom_content(|ui| ui.add_space(12.))
                    .window_insets(0., ime)
                    .background_ui(|_, layer| base.push(layer))
                    .header_background_ui(|_, layer| band.push(layer))
                    .header_background(|layer| {
                        painted = Some(layer);
                        Shape::Noop
                    })
                    .show(ctx, &mut open, |ui| ui.add_space(body))
                    .rect
                    .unwrap();
            });
            let actual = painted.unwrap();
            assert_eq!(band, [actual]);
            assert_eq!(base.len(), 1);
            let panel = base[0];
            assert_eq!(panel.header_rect, actual.header_rect);
            assert_eq!(actual.rect, body_rect);
            assert_eq!(panel.rect.min, body_rect.min);
            assert_eq!(panel.rect.bottom(), 729. - ime);
            assert!(panel.rect.contains_rect(body_rect));
            (actual, output.platform_output.num_completed_passes)
        };
        let (wide, _) = frame(520., 0., vec![]);
        let (wrapped, _) = frame(218., 0., vec![]);
        assert!(wrapped.header_rect.height() > wide.header_rect.height());
        let (limited, _) = frame(218., 670., vec![]);
        assert_eq!(limited.header_rect.height(), 50.);
        let (restored, _) = frame(218., 0., vec![]);
        assert_eq!(restored, wrapped);
        if body > 720. {
            let (scrolled, passes) = frame(
                218.,
                0.,
                vec![
                    Event::PointerMoved(pos2(120., 500.)),
                    Event::MouseWheel {
                        unit: MouseWheelUnit::Point,
                        delta: vec2(0., -6.),
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
            assert!(scrolled.scroll_offset > 0.);
            assert_eq!(passes, 1);
        } else {
            let start = restored.rect.center_top() + vec2(0., 12.);
            frame(
                218.,
                0.,
                vec![
                    Event::PointerMoved(start),
                    Event::PointerButton {
                        pos: start,
                        button: PointerButton::Primary,
                        pressed: true,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
            let (held, _) = frame(520., 0., vec![Event::PointerMoved(start - vec2(0., 100.))]);
            assert_eq!(held.header_rect.height(), wide.header_rect.height());
            assert!(held.rect.bottom() < wide.rect.bottom());
        }
    }
}

#[test]
fn body_can_place_the_measured_padding_inside_its_page() {
    for glass in [false, true] {
        let ctx = context();
        let mut open = true;
        let mut frame = |overlay, extra, place_inset| {
            let mut sample = None;
            let _ = ctx.run(input(vec![]), |ctx| {
                let header = |ui: &mut Ui| ui.add_space(extra);
                let body = |ui: &mut Ui, top: f32| {
                    let viewport = BottomSheet::body_viewport(ui).unwrap();
                    let origin = ui.cursor().min.y;
                    if place_inset {
                        ui.add_space(top);
                    }
                    let (_, item) = ui.allocate_space(vec2(20., 100.));
                    (top, origin, item.top(), viewport.top())
                };
                let output = if glass {
                    crate::GlassBottomSheet::new("padding")
                        .progressive_blur(overlay)
                        .inside_margin(egui::Vec2::ZERO)
                        .body_scroll_id(0)
                        .header_bottom_content(header)
                        .show_with_padding(ctx, &mut open, body)
                } else {
                    BottomSheet::new("padding")
                        .overlay_header(overlay)
                        .inside_margin(egui::Vec2::ZERO)
                        .body_scroll_id(0)
                        .header_bottom_content(header)
                        .show_with_padding(ctx, &mut open, body)
                };
                sample = Some((output.rect.unwrap(), output.inner.unwrap()));
            });
            sample.unwrap()
        };
        for (overlay, extra, place_inset) in [
            (true, 10., true),
            (true, 28., true),
            (true, 28., false),
            (false, 28., true),
        ] {
            frame(overlay, extra, place_inset);
            let (panel, (top, origin, item, scroll)) = frame(overlay, extra, place_inset);
            let height = 24. + extra;
            assert_eq!(top, if overlay { height } else { 0. });
            assert_eq!(origin, panel.top() + if overlay { 0. } else { height });
            assert_eq!(item, origin + if place_inset { top } else { 0. });
            assert_eq!(panel.bottom(), item + 100.);
            assert_eq!(scroll, 0.);
        }
    }
}

#[test]
fn overlay_scroll_reading_tracks_wheel_and_supports_external_values_without_moving_the_body() {
    let ctx = context();
    let mut open = true;
    let mut frame = |events, offset| {
        let mut seen = None;
        let mut band = None;
        let _ = ctx.run(input(events), |ctx| {
            seen = None;
            band = None;
            BottomSheet::new("scroll")
                .overlay_header(true)
                .enable_nested_scroll(false)
                .scroll_offset(offset)
                .header_background(|s| {
                    seen = Some(s.scroll_offset);
                    Shape::Noop
                })
                .header_background_ui(|_, s| band = Some(s.scroll_offset))
                .show(ctx, &mut open, |ui| ui.add_space(1600.));
        });
        assert_eq!(seen, band);
        let key = BottomSheet::new("scroll").id.with("motion");
        (
            seen,
            ctx.data(|d| d.get_temp::<State>(key)).unwrap().scroll_y,
        )
    };
    frame(vec![], f32::NAN);
    assert_eq!(frame(vec![], f32::NAN), (Some(0.), 0.));
    let wheel = vec![
        Event::PointerMoved(pos2(200., 200.)),
        Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(0., -6.),
            modifiers: Modifiers::NONE,
        },
    ];
    let (seen, offset) = frame(wheel, f32::NAN);
    assert!(offset > 0.);
    assert_eq!(seen, Some(offset));
    let (seen, actual) = frame(vec![], 123.5);
    assert_eq!(seen, Some(123.5));
    assert!(actual > 0. && actual < 123.);
    let (seen, actual) = frame(vec![], f32::INFINITY);
    assert_eq!(seen, Some(actual));
}

#[test]
fn upward_pull_keeps_one_foreground_and_limits_the_header_to_the_natural_body() {
    let ctx = context();
    let mut open = true;
    let mut frame = |events| {
        let mut body = Rect::NOTHING;
        let mut seen = Vec::new();
        let mut background = None;
        let mut header = None;
        let out = ctx.run(input(events), |ctx| {
            seen.clear();
            body = BottomSheet::new("pull")
                .overlay_header(true)
                .window_insets(0., 120.)
                .dim_color(Color32::from_black_alpha(95))
                .surface_with_overscroll(|s| {
                    seen.push(s);
                    Shape::Noop
                })
                .background_modifier(|s| mark(s.rect, 2))
                .background_ui(|_, s| background = Some(s.rect))
                .header_background_ui(|_, s| header = Some(s.rect))
                .header_background(|s| mark(s.rect, 5))
                .foreground_surface(|s| {
                    assert!(!s.is_overscroll);
                    assert_eq!(s.scrim_color.a(), 95);
                    mark(s.rect, 7)
                })
                .show(ctx, &mut open, |ui| ui.add_space(160.))
                .rect
                .unwrap();
        });
        if !seen.is_empty() {
            assert_eq!(header, Some(body));
            assert_eq!(
                background,
                Some(seen.iter().fold(body, |r, s| r.union(s.rect)))
            );
        }
        (body, seen, out)
    };
    let _ = frame(vec![]);
    let (rest, _, _) = frame(vec![]);
    let start = rest.center_top() + vec2(0., 12.);
    let _ = frame(vec![
        Event::PointerMoved(start),
        Event::PointerButton {
            pos: start,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        },
    ]);
    let (held, seen, out) = frame(vec![Event::PointerMoved(start - vec2(0., 160.))]);
    assert_eq!(seen.len(), 2);
    assert!(seen[1].is_overscroll);
    assert_eq!(held, seen[0].rect);
    assert_eq!(held.height(), rest.height());
    let panel = held.union(seen[1].rect);
    assert_eq!(panel.bottom(), rest.bottom());
    let mut order = Vec::new();
    for entry in out.shapes {
        if let Shape::Rect(r) = entry.shape
            && r.fill.g() == 43
            && r.fill.b() == 98
        {
            let index = r.fill.r();
            order.push(index);
            assert_eq!(r.rect, if index == 5 { held } else { panel });
            assert_eq!(entry.clip_rect, r.rect);
        }
    }
    assert_eq!(order, [2, 5, 7]);
}
