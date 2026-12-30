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
                    GlassNavigationBar::new(&mut selected, &[""; 5])
                        .horizontal_margin(24.)
                        .icon_painter(|_, i, rect, _, _| {
                            centers.borrow_mut()[i] = rect.center().x * 1.75
                        }),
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
fn centered_bar_keeps_its_physical_origin_when_destinations_reverse() {
    fn check<const FLOAT: bool>(rtl: bool) {
        let ctx = context();
        frame(&ctx, true, |ui| {
            let ppp = ui.pixels_per_point();
            let mut selected = 0;
            let labels = [
                "Home",
                "Notifications and privacy settings",
                "Edit",
                "Recent",
                "More",
            ];
            let parent = ui.max_rect().translate(vec2(0.25, 0.25));
            let align = if rtl {
                egui::Align::Max
            } else {
                egui::Align::Min
            };
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(parent)
                    .layout(egui::Layout::top_down(align)),
            );
            let painted = Cell::new(0);
            let bar = super::Navigation::<false, FLOAT>::new(&mut selected, &labels).icon_painter(
                |_, i, rect, _, _| {
                    // 700 px parent. A 551 px floating face starts at 75 px
                    // in both directions, with a 21 px gutter and 18 px padding.
                    let column = if rtl { 4 - i } else { i } as f32;
                    let left = if FLOAT {
                        75. + 21. + 18. + 106. * column
                    } else {
                        47. + 140. * column
                    };
                    assert!(
                        (rect.left() * ppp - left).abs() < 0.001,
                        "{FLOAT} {rtl} {i} {rect:?}"
                    );
                    let top = rect.top() * ppp;
                    assert!((top - top.round()).abs() < 0.001);
                    painted.set(painted.get() + 1);
                },
            );
            let measured = bar.height(&child);
            let shown = child.add(bar).rect;
            assert!((shown.height() - measured).abs() < 0.04);
            if !FLOAT {
                assert!(measured > 60., "long label must wrap");
            }
            assert_eq!(painted.get(), labels.len());
        });
    }
    for rtl in [false, true] {
        check::<false>(rtl);
        check::<true>(rtl);
    }
}

#[test]
fn selected_labels_keep_their_weight_with_only_a_regular_face() {
    for alias in [false, true] {
        let ctx = Context::default();
        let mut defs = FontDefinitions::default();
        let stack = defs.families[&FontFamily::Proportional].clone();
        defs.families
            .insert(FontWeight::Normal.family(), stack.clone());
        if alias {
            defs.families.insert(FontWeight::Medium.family(), stack);
        }
        ctx.set_fonts(defs);
        for desktop in [false, true] {
            let mut page = 0;
            let out = frame(&ctx, desktop, |ui| {
                ui.add(NavigationBar::new(&mut page, &["Home", "Icon"]).icons(&["A", "B"]));
                ui.add(FloatingNavigationBar::new(&mut page, &["Text", "More"]));
            });
            for label in ["Home", "Text"] {
                // The two synthetic ink passes must survive the platform mask shortcut.
                let passes = out
                    .shapes
                    .iter()
                    .filter(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text() == label))
                    .count();
                assert_eq!(passes, 2, "{label}, alias={alias}, desktop={desktop}");
            }
        }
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
fn docked_divider_draws_its_fringe_beyond_the_rounded_layout_height() {
    let ctx = context();
    for palette in [Palette::LIGHT, Palette::DARK] {
        palette.apply(&ctx);
        let mut selected = 0;
        let out = frame(&ctx, true, |ui| {
            let bar = NavigationBar::new(&mut selected, &["Home"])
                .mode(crate::NavigationBarDisplayMode::IconOnly)
                .icons(&["X"]);
            let ppp = ui.pixels_per_point();
            assert_eq!((bar.height(ui) * ppp).round(), 1. + (56. * ppp).round());
            ui.add(bar);
        });
        let divider = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Mesh(mesh) if mesh.vertices.first()?.color == palette.divider => Some(mesh),
                _ => None,
            })
            .unwrap();
        assert_eq!(divider.vertices.len(), 8);
        assert_eq!(divider.calc_bounds().top(), 0.);
        assert!((divider.calc_bounds().height() * out.pixels_per_point - 2.).abs() < 1e-4);
        assert!(
            divider.vertices[..4]
                .iter()
                .all(|v| v.color == palette.divider)
        );
        assert!(
            divider.vertices[4..]
                .iter()
                .all(|v| v.color == palette.divider.gamma_multiply(0.25))
        );
    }
}

#[test]
fn rail_rounds_individual_constraints_and_places_the_icon_on_the_pixel_grid() {
    for expanded in [false, true] {
        let ctx = context();
        let mut selected = 0;
        frame(&ctx, true, |ui| {
            let icon = Cell::new(Rect::NOTHING);
            let response = ui.add(
                crate::NavigationRail::new(&mut selected, &["Item"])
                    .expanded(expanded)
                    .icon_painter(|_, _, rect, _, _| icon.set(rect)),
            );
            let d = ui.pixels_per_point();
            let bounds = icon.get();
            let offset = (bounds.min - response.rect.min) * d;
            // At 1.75x the icon is 49 px, the margins 21 px and insets 25 px.
            assert!((bounds.width() * d - 49.).abs() < 0.05);
            assert!((offset.x - 46.).abs() < 0.05, "{offset:?}");
            let y = if expanded { 67. } else { 70. };
            assert!((offset.y - y).abs() < 0.05, "{offset:?}");
            let width = if expanded { 421. } else { 141. };
            assert!((response.rect.width() * d - width).abs() < 0.05);
        });
    }
}

#[test]
fn rail_scroll_binding_moves_the_column_below_the_inset_and_reports_clamping() {
    let ctx = context();
    let mut selected = 0;
    let mut offset = 0.;
    let mut draw = |offset: &mut f32| {
        let first = Cell::new(None);
        frame(&ctx, true, |ui| {
            let rail = crate::NavigationRail::new(&mut selected, &["One", "Two", "Three", "Four"])
                .top_inset(8.)
                .scroll_offset(offset)
                .icon_painter(|_, i, rect, _, _| {
                    if i == 0 {
                        first.set(Some(rect.top()));
                    }
                });
            assert!(!ui.add(rail).changed());
        });
        first.get()
    };
    let start = draw(&mut offset).unwrap();
    offset = 16.;
    let scrolled = draw(&mut offset).unwrap();
    assert!((start - scrolled - 16.).abs() < 0.05);
    assert_eq!(offset, 16.);
    offset = 1000.;
    draw(&mut offset);
    assert!(offset > 16. && offset < 1000.);
    offset = f32::NAN;
    assert_eq!(draw(&mut offset), Some(start));
    assert_eq!(offset, 0.);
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
