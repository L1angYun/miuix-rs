// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use crate::{
    FloatingNavigationBar, GlassNavigationBar, NavigationBar, Palette,
    typography::{FontWeight, TextStyle, set_platform_metrics},
};
use egui::{
    CentralPanel, Color32, Context, FontDefinitions, FontFamily, Frame, Pos2, RawInput, Rect,
    Shape, TextureId, Ui, vec2,
};
use std::cell::Cell;

fn context() -> Context {
    let ctx = Context::default();
    let mut defs = FontDefinitions::default();
    for weight in [FontWeight::Normal, FontWeight::Bold] {
        defs.families.insert(
            weight.family(),
            defs.families[&FontFamily::Proportional].clone(),
        );
    }
    ctx.set_fonts(defs);
    ctx
}

fn frame(ctx: &Context, desktop: bool, mut body: impl FnMut(&mut Ui)) -> egui::FullOutput {
    let mut input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 180.))),
        ..Default::default()
    };
    input
        .viewports
        .get_mut(&input.viewport_id)
        .unwrap()
        .native_pixels_per_point = Some(1.75);
    set_platform_metrics(ctx, desktop);
    ctx.run(input, |ctx| {
        CentralPanel::default()
            .frame(Frame::NONE)
            .show(ctx, &mut body);
    })
}

#[test]
fn glass_column_uses_font_line_box_and_two_separately_rounded_paddings() {
    let ctx = context();
    let mut selected = 0;
    for desktop in [true, false, true] {
        frame(&ctx, desktop, |ui| {
            let ppp = ui.pixels_per_point();
            let label = TextStyle::new(11.).line_height_for(ui);
            let icon = Cell::new(Rect::NOTHING);
            let bar = GlassNavigationBar::new(&mut selected, &["Ab"])
                .default_window_insets_padding(false)
                .min_height(0.)
                .icon_painter(|_, _, rect, _, _| icon.set(rect));
            let measured = bar.height(ui);
            let shown = ui.add(bar).rect;
            assert_eq!(shown.height(), measured);
            let image = icon.get();
            if desktop {
                let padding = (6. * ppp).round();
                let expected = 2. * padding + (25. * ppp).round() + (label * ppp).round();
                assert_eq!((measured * ppp).round(), expected);
                assert!((image.top() * ppp - padding).abs() < 0.01);
            } else {
                let expected = shown.center().y - 11. * 1.12 * 0.5;
                assert!((image.center().y - expected).abs() < 0.03);
            }
        });
    }
}

#[test]
fn glass_row_assigns_odd_pixels_to_the_first_logical_destinations() {
    for rtl in [false, true] {
        let ctx = context();
        frame(&ctx, true, |ui| {
            let mut selected = 0;
            let centers = std::cell::RefCell::new([0.; 5]);
            let layout = if rtl {
                egui::Layout::right_to_left(egui::Align::Min)
            } else {
                egui::Layout::left_to_right(egui::Align::Min)
            };
            ui.with_layout(layout, |ui| {
                ui.add(
                    GlassNavigationBar::new(&mut selected, &[""; 5]).icon_painter(
                        |_, i, rect, _, _| centers.borrow_mut()[i] = rect.center().x * 1.75,
                    ),
                );
            });
            // 700px minus 42px margins and 14px row insets on each side
            // leaves 588px, divided as 117, 117, 118, 118, 118.
            for (i, left) in [56., 173., 290., 408., 526.].into_iter().enumerate() {
                let width = if i < 2 { 117. } else { 118. };
                let start = if rtl { 700. - left - width } else { left };
                assert!((centers.borrow()[i] - start - 59.).abs() < 0.01);
            }
        });
    }
}

#[test]
fn docked_bar_uses_native_descent_only_for_platform_hosts() {
    let ctx = context();
    let mut selected = 0;
    for desktop in [false, true, false] {
        frame(&ctx, desktop, |ui| {
            let ppp = ui.pixels_per_point();
            let line = if desktop {
                TextStyle::new(12.).bold().line_height_for(ui)
            } else {
                14.
            };
            let px = |points: f32| (points * ppp).round();
            let expected = px(0.75) + px(56.).max(px(8.) * 2. + px(26.) + px(line));
            let bar =
                NavigationBar::new(&mut selected, &["Label"]).icon_painter(|_, _, _, _, _| {});
            assert_eq!((bar.height(ui) * ppp).round(), expected);
            assert_eq!((ui.add(bar).rect.height() * ppp).round(), expected);
        });
    }
}

#[test]
fn transparent_bar_fill_keeps_the_theme_blur_tint_in_both_modes() {
    let ctx = context();
    let texture = TextureId::User(81);
    for palette in [
        Palette::LIGHT,
        Palette::DARK,
        Palette {
            page_surface: Color32::from_black_alpha(128),
            surface_container: Color32::from_white_alpha(128),
            ..Palette::LIGHT
        },
    ] {
        palette.apply(&ctx);
        for transparent in [false, true] {
            let output = frame(&ctx, true, |ui| {
                let mut selected = 0;
                let mut dock = NavigationBar::new(&mut selected, &["A", "B"])
                    .backdrop_texture(texture)
                    .icons(&["A", "B"]);
                if transparent {
                    dock = dock.color(Color32::TRANSPARENT);
                }
                ui.add(dock);
                let mut floating = FloatingNavigationBar::new(&mut selected, &["A", "B"])
                    .backdrop_texture(texture)
                    .icons(&["A", "B"]);
                if transparent {
                    floating = floating.color(Color32::TRANSPARENT);
                }
                ui.add(floating);
            });
            let tints: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    Shape::Vec(parts) => match parts.as_slice() {
                        [Shape::Mesh(face), Shape::Path(tint), ..]
                            if face.texture_id == texture =>
                        {
                            Some(tint.fill)
                        }
                        _ => None,
                    },
                    _ => None,
                })
                .collect();
            assert_eq!(
                tints,
                [
                    palette.page_surface.to_opaque().gamma_multiply(0.8),
                    palette.surface_container.to_opaque().gamma_multiply(0.6)
                ]
            );
        }
    }
}

#[test]
fn blurred_toolbar_samples_before_its_own_shadow_and_applies_tint_below_the_rim() {
    let ctx = context();
    let texture = TextureId::User(82);
    let out = frame(&ctx, true, |ui| {
        let mut selected = 0;
        ui.add(
            FloatingNavigationBar::new(&mut selected, &["A", "B"])
                .color(Color32::RED)
                .icon_painter(|_, _, _, _, _| {})
                .backdrop_texture(texture),
        );
    });
    let face = out
        .shapes
        .iter()
        .position(|shape| {
            matches!(&shape.shape,Shape::Vec(parts)
        if matches!(parts.first(), Some(Shape::Mesh(mesh)) if mesh.texture_id==texture))
        })
        .unwrap();
    assert!(
        !out.shapes[..face]
            .iter()
            .any(|shape| matches!(&shape.shape, Shape::Mesh(_)))
    );
    let Shape::Vec(layers) = &out.shapes[face].shape else {
        unreachable!()
    };
    assert!(matches!(&layers[1],Shape::Path(tint) if tint.fill==Color32::RED.gamma_multiply(0.6)));
    assert!(
        matches!(&layers[2],Shape::Mesh(lights) if lights.vertices.iter().any(|v|v.color.r()>0))
    );
    let Shape::Mesh(shadow) = &out.shapes[face + 1].shape else {
        panic!("missing outer shadow")
    };
    let center = shadow.calc_bounds().center();
    assert!(shadow.vertices.iter().all(|v| v.color.a() <= 26));
    // No triangle may cover the middle of the sampled panel.
    for tri in shadow.triangles() {
        let [a, b, c] = tri.map(|i| shadow.vertices[i as usize].pos);
        assert!(!Rect::from_points(&[a, b, c]).contains(center));
    }
}
