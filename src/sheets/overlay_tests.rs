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
        let _ = ctx.run(input(events), |ctx| {
            seen = None;
            BottomSheet::new("scroll")
                .overlay_header(true)
                .enable_nested_scroll(false)
                .scroll_offset(offset)
                .header_background(|s| {
                    seen = Some(s.scroll_offset);
                    Shape::Noop
                })
                .show(ctx, &mut open, |ui| ui.add_space(1600.));
        });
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
