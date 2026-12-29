// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Regression coverage for GlassNavigationRail.kt (Apache-2.0).

use super::*;
use crate::typography::TextStyle;
use egui::{Context, Frame, FullOutput, Id, RawInput, output::OutputEvent};
use std::cell::Cell;

fn frame(ctx: &Context, mut draw: impl FnMut(&mut Ui)) -> FullOutput {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800., 600.))),
        ..Default::default()
    };
    ctx.run(input, |ctx| {
        egui::CentralPanel::default()
            .frame(Frame::NONE)
            .show(ctx, |ui| {
                ui.style_mut().animation_time = 0.;
                draw(ui);
            });
    })
}

#[test]
fn custom_artwork_uses_the_original_icon_column_and_hides_in_the_capsule() {
    for rtl in [false, true] {
        let ctx = Context::default();
        let id = Id::new("custom icons");
        for mut expanded in [true, false, true] {
            let mut selected = 1;
            frame(&ctx, |ui| {
                let layout = if rtl {
                    egui::Layout::right_to_left(egui::Align::Min)
                } else {
                    egui::Layout::left_to_right(egui::Align::Min)
                };
                ui.with_layout(layout, |ui| {
                    let icons = Cell::new(0);
                    // No symbol or caption is required to paint the primary icon.
                    ui.add(
                        GlassNavigationRail::new(&mut selected, &["", "More"], &[])
                            .id(id)
                            .overlay(true)
                            .expanded(&mut expanded)
                            .secondary_start(1)
                            .selected_color(Color32::RED)
                            .unselected_color(Color32::BLUE)
                            .icon_painter(|p, i, rect, tint, active| {
                                // All row hits have been registered. Read them before
                                // end_pass swaps egui's current and previous widgets.
                                let row = p.ctx().read_response(id.with(i)).unwrap().rect;
                                assert_eq!(i, icons.get());
                                icons.set(icons.get() + 1);
                                assert_eq!(row.height(), ROW);
                                assert_eq!(p.clip_rect(), row);
                                assert_eq!(rect.size(), Vec2::splat(28.));
                                assert_eq!(rect.center().y, row.center().y);
                                assert_eq!(
                                    rect.center().x,
                                    relative_x(row, CONTENT_PADDING + 14., rtl)
                                );
                                assert_eq!(active, i == 1);
                                assert_eq!(tint, if active { Color32::RED } else { Color32::BLUE });
                            }),
                    );
                    assert_eq!(icons.get(), if expanded { 2 } else { 0 });
                });
            });
        }
    }
}

#[test]
fn disabling_the_rim_and_shadow_keeps_the_live_face_and_independent_content() {
    let ctx = Context::default();
    let texture = TextureId::User(19);
    for alpha in [0.5, 0., 1.] {
        let mut selected = 0;
        let out = frame(&ctx, |ui| {
            ui.add(
                GlassNavigationRail::new(&mut selected, &["Library"], &[])
                    .show_toggle(false)
                    .overlay(true)
                    .selected_color(Color32::BLUE)
                    .backdrop_texture(texture)
                    .edge_stroke(None)
                    .shadow_style(None)
                    .surface_alpha(alpha),
            );
        });
        let face = out.shapes.iter().find_map(|entry| match &entry.shape {
            Shape::Vec(layers) => match layers.as_slice() {
                [Shape::Mesh(mesh)] if mesh.texture_id == texture => Some(mesh),
                _ => None,
            },
            _ => None,
        });
        if alpha == 0. {
            assert!(face.is_none());
        } else {
            assert_eq!(
                face.unwrap().vertices.iter().map(|v| v.color.a()).max(),
                Some(Color32::WHITE.gamma_multiply(alpha).a()),
            );
        }
        assert!(out.shapes.iter().any(|entry| {
            matches!(&entry.shape, Shape::Text(text)
                if text.galley.text() == "Library"
                    && text.galley.job.sections[0].format.color == Color32::BLUE)
        }));
    }
}

#[test]
fn destination_and_toggle_names_follow_the_focused_control() {
    let id = Id::new("accessible rail");
    for (mut expanded, target, name) in [
        (false, id.with(0_usize), "Open library"),
        (true, id.with(1_usize), "More settings"),
        (true, id.with(2_usize), "Help"),
        (false, id.with("toggle"), "展开导航"),
        (true, id.with("toggle"), "收起导航"),
    ] {
        let mut selected = 0;
        let out = frame(&Context::default(), |ui| {
            ui.memory_mut(|m| m.request_focus(target));
            ui.add(
                GlassNavigationRail::new(&mut selected, &["Books", "More", "Help"], &[])
                    .id(id)
                    .overlay(true)
                    .expanded(&mut expanded)
                    .secondary_start(1)
                    .content_description(0, "Open library")
                    .content_description(1, "More settings")
                    .content_description(usize::MAX, "ignored")
                    .toggle_descriptions("展开导航", "收起导航"),
            );
        });
        assert!(out.platform_output.events.iter().any(|event| {
            matches!(event, OutputEvent::FocusGained(info) if info.label.as_deref() == Some(name))
        }), "{name}");
    }
}

#[test]
fn local_label_style_resizes_the_capsule_and_only_the_collapsed_top_moves() {
    let ctx = Context::default();
    let id = Id::new("styled rail");
    let render = |mut expanded, safe, size| {
        let mut selected = 0;
        let mut rect = Rect::NOTHING;
        frame(&ctx, |ui| {
            rect = ui
                .add(
                    GlassNavigationRail::new(&mut selected, &["Library"], &[])
                        .id(id)
                        .expanded(&mut expanded)
                        .overlay(true)
                        .label_style(TextStyle::new(size))
                        .collapsed_top(15.)
                        .horizontal_insets(31., 15.)
                        .window_insets(25., 34.)
                        .default_window_insets_padding(safe),
                )
                .rect;
        });
        rect
    };
    let small = render(false, true, 14.);
    let large = render(false, true, 22.);
    assert!(large.width() > small.width());
    assert_eq!(large.top(), 40.);
    assert_eq!(large.center().x, (31. + 800. - 15.) * 0.5);
    assert_eq!(
        GlassNavigationRail::collapsed_start(&ctx, id),
        Some(large.left())
    );
    assert_eq!(
        GlassNavigationRail::collapsed_width(&ctx, id),
        Some(large.width())
    );
    let expanded = render(true, true, 22.);
    assert_eq!(expanded.left(), 31. + MARGIN);
    assert_eq!(expanded.top(), 25. + GlassNavigationRail::COLLAPSED_TOP);
    assert_eq!(expanded.bottom(), 600. - 34.);
    let bare = render(false, false, 22.);
    assert_eq!(bare.center().x, 400.);
    assert_eq!(bare.top(), 15.);
    let expanded = render(true, false, 22.);
    assert_eq!(expanded.top(), GlassNavigationRail::COLLAPSED_TOP);
    assert_eq!(expanded.bottom(), 600. - MARGIN);
}
