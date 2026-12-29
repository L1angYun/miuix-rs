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
