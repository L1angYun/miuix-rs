// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::GlassBottomSheet;
use egui::{RawInput, pos2};

fn screen(height: f32) -> RawInput {
    RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(10., 8.), vec2(420., height))),
        ..Default::default()
    }
}

#[test]
fn first_visible_sheet_frame_and_nested_preference_use_the_current_label() {
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.2);
    let frame = |time, mut open: bool, label: &str| {
        let mut panel = None;
        let mut raw = screen(800.);
        raw.time = Some(time);
        let output = ctx.run(raw, |ctx| {
            panel = BottomSheet::new("opening update")
                .title(label)
                .show(ctx, &mut open, |ui| {
                    crate::Preference::new("Details")
                        .summary(&format!("State {label}"))
                        .show(ui, |_| ());
                    ui.add_space(500.);
                })
                .rect;
        });
        // Read the submitted text, not the value returned by the body closure.
        let painted: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|command| match &command.shape {
                Shape::Text(t) if command.clip_rect.intersects(t.visual_bounding_rect()) => {
                    Some(t.galley.text().to_owned())
                }
                _ => None,
            })
            .collect();
        (panel, painted)
    };
    assert!(frame(0., false, "Loading").1.is_empty());
    for time in [0.016, 0.032] {
        assert!(frame(time, true, "Loading").1.is_empty());
    }
    // Advance the slide enough to expose the child as well as the title.
    for (time, label, opening) in [
        (0.132, "Ready", true),
        (0.148, "Updated", true),
        (2., "Updated", false),
        (2.016, "Complete", false),
    ] {
        let (panel, mut painted) = frame(time, true, label);
        let rect = panel.unwrap();
        assert!(rect.top() < 808.);
        assert_eq!(rect.bottom() > 808., opening);
        painted.sort_unstable();
        let mut expected = [
            "Details".to_owned(),
            label.to_owned(),
            format!("State {label}"),
        ];
        expected.sort_unstable();
        assert_eq!(painted, expected, "frame at {time}s");
    }
}

#[test]
fn scrolling_sheets_track_every_keyboard_and_window_step_in_one_layout() {
    for glass in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let mut open = true;
        let mut frame = |height, ime| {
            let mut panel = None;
            let out = ctx.run(screen(height), |ctx| {
                let body = |ui: &mut Ui| ui.add_space(1200.);
                panel = if glass {
                    GlassBottomSheet::new("height")
                        .progressive_blur(true)
                        .window_insets(40., ime)
                        .show(ctx, &mut open, body)
                        .rect
                } else {
                    BottomSheet::new("height")
                        .window_insets(40., ime)
                        .show(ctx, &mut open, body)
                        .rect
                };
            });
            let rect = panel.unwrap();
            assert_eq!(rect.height(), height - ime.max(40.));
            assert_eq!(rect.bottom(), 8. + height - ime);
            out.platform_output
        };
        frame(800., 0.);
        frame(800., 0.);
        for (height, ime) in [
            (800., 120.),
            (800., 300.),
            (560., 230.),
            (560., 10.),
            (560., 0.),
            (920., 0.),
            (800., 0.),
        ] {
            let output = frame(height, ime);
            assert_eq!(output.num_completed_passes, 1);
            assert!(!output.requested_discard());
        }
    }
}

#[test]
fn changed_headers_and_rows_are_bottom_aligned_in_the_presented_frame() {
    for glass in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|style| {
            style.animation_time = 0.;
            style.spacing.item_spacing.y = 0.;
        });
        let mut open = true;
        for (header, body, progress) in [
            (24., 110., 0.),
            (60., 220., 0.),
            (12., 80., 0.),
            (12., 80., 0.5),
            (20., 160., 0.5),
            (20., 160., 0.),
        ] {
            let mut response = None;
            let _ = ctx.run(screen(800.), |ctx| {
                let rows = |ui: &mut Ui| {
                    let top = ui.cursor().top();
                    ui.add_space(body);
                    top
                };
                response = Some(if glass {
                    GlassBottomSheet::new("content")
                        .progressive_blur(true)
                        .back_progress(progress)
                        .header_bottom_content(|ui| ui.add_space(header))
                        .show(ctx, &mut open, rows)
                } else {
                    BottomSheet::new("content")
                        .back_progress(progress)
                        .header_bottom_content(|ui| ui.add_space(header))
                        .show(ctx, &mut open, rows)
                });
            });
            let response = response.unwrap();
            let rect = response.rect.unwrap();
            assert_eq!(rect.height(), 24. + header + body);
            assert_eq!(rect.bottom(), 808. + progress * rect.height());
            assert_eq!(response.inner.unwrap(), rect.top() + 24. + header);
        }
    }
}

#[test]
fn entry_uses_the_window_until_glass_has_an_unrestricted_measurement() {
    for glass in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|style| {
            style.animation_time = 0.2;
            style.spacing.item_spacing.y = 0.;
        });
        let key = if glass {
            BottomSheet::new(("glass", "entry")).id
        } else {
            BottomSheet::new("entry").id
        }
        .with("motion");
        let mut open = true;
        for (height, ime) in [(800., 300.), (640., 200.), (640., 0.), (560., 0.)] {
            let _ = ctx.run(screen(height), |ctx| {
                let body = |ui: &mut Ui| ui.add_space(160.);
                if glass {
                    GlassBottomSheet::new("entry")
                        .window_insets(40., ime)
                        .show(ctx, &mut open, body);
                } else {
                    BottomSheet::new("entry")
                        .window_insets(40., ime)
                        .show(ctx, &mut open, body);
                }
            });
            let state = ctx.data(|d| d.get_temp::<State>(key)).unwrap();
            let distance = if glass && ime == 0. { 184. } else { height };
            let (y, velocity) = Spring::slide().step(distance, 0., 0., state.elapsed);
            assert!((state.y - y).abs() < 0.001);
            assert!((state.velocity - velocity).abs() < 0.01);
        }
    }
}

#[test]
fn half_sheet_entry_rounds_the_offset_without_rounding_the_spring() {
    // 24a light/dark-half-sheet-early, 33 ms after the first animation frame.
    // Compose places the 904 px panel at y=1466 and the grip at y=1487.5.
    let ctx = Context::default();
    ctx.style_mut(|style| style.spacing.item_spacing.y = 0.);
    let density = 1.75;
    let mut open = true;
    let mut top = 0.;
    for frame in 0..=3 {
        let mut raw = RawInput {
            screen_rect: Some(Rect::from_min_size(
                pos2(0., 0.),
                vec2(720., 1563.) / density,
            )),
            time: Some(f64::from(frame) / 60.),
            ..Default::default()
        };
        raw.viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(density);
        let _ = ctx.run(raw, |ctx| {
            let response = GlassBottomSheet::new("pixel entry")
                .show(ctx, &mut open, |ui| ui.add_space(904. / density - 24.));
            top = response.rect.unwrap().top() * density;
        });
    }
    let key = BottomSheet::new(("glass", "pixel entry")).id.with("motion");
    let state = ctx.data(|d| d.get_temp::<State>(key)).unwrap();
    let expected = Spring::slide().step(904., 0., 0., 0.033).0;
    let tolerance = 2. * egui::emath::GUI_ROUNDING * density;
    assert!((state.y * density - expected).abs() < tolerance);
    assert!((top - 1466.).abs() < tolerance);
}

#[test]
fn capped_width_centers_on_an_odd_pixel_before_padding_and_keyboard_insets() {
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let mut open = true;
    for (width, keyboard, left) in [
        (661., 0., 23.),
        (661., 220., 23.),
        (639., 220., 12.),
        (663., 0., 24.),
    ] {
        let mut raw = screen(800.);
        raw.screen_rect = Some(Rect::from_min_size(pos2(10., 8.), vec2(width, 800.)));
        let mut panel = Rect::NOTHING;
        let _ = ctx.run(raw, |ctx| {
            panel = BottomSheet::new("pixel center")
                .window_insets(40., keyboard)
                .outside_margin(vec2(12., 0.))
                .show(ctx, &mut open, |ui| ui.add_space(120.))
                .rect
                .unwrap();
        });
        assert_eq!(panel.left(), 10. + left);
        assert_eq!(panel.width(), width.min(640.) - 24.);
        assert_eq!(panel.bottom(), 808. - keyboard);
    }
}

#[test]
fn resizing_scales_entry_velocity_and_preserves_drag_position() {
    let mut state = State::new(800.);
    state.advance(0.1, 800., SheetMotion::Default, true);
    let (position, velocity, dim) = (state.y, state.velocity, state.dim);
    state.resize_entry(400.);
    assert_eq!((state.y, state.velocity), (position * 0.5, velocity * 0.5));
    assert_eq!(state.dim, dim);
    state.begin(Phase::Settling);
    state.resize_entry(800.);
    assert_eq!((state.y, state.velocity), (position * 0.5, velocity * 0.5));
}
