// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::{
    Colors, IconButton, ListPopup, ProgressIndicator, RangeSlider, ScrollOffsetAdapter, Slider,
    TopAppBar, VerticalScrollBar, geometry::squircle_points_with_extension,
};
use egui::{CentralPanel, Context, Frame, Id, RawInput, Sense, vec2};

fn frame(ctx: &Context, mut draw: impl FnMut(&mut Ui)) -> egui::FullOutput {
    ctx.run(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(480., 640.))),
            ..Default::default()
        },
        |ctx| {
            CentralPanel::default()
                .frame(Frame::NONE)
                .show(ctx, &mut draw);
        },
    )
}

#[test]
fn nested_subtrees_keep_other_tags_and_restore_the_sibling_default() {
    let ctx = Context::default();
    for outer in [false, true, false] {
        let _ = frame(&ctx, |ui| {
            assert!(Squircle::of(ui).enabled());
            let info = crate::menus::direction_info(true);
            let builder = UiBuilder::new().ui_stack_info(info);
            ui.scope_builder(Squircle::new(outer).attach(builder), |ui| {
                assert!(crate::controls::reading_rtl(ui));
                Colors::fixed(false).scope(ui, |ui| {
                    assert_eq!(Squircle::of(ui).enabled(), outer);
                    Squircle::new(!outer).scope(ui, |ui| {
                        assert_eq!(Squircle::of(ui).enabled(), !outer);
                        assert!(crate::controls::reading_rtl(ui));
                    });
                    assert_eq!(Squircle::of(ui).enabled(), outer);
                });
            });
            assert!(Squircle::of(ui).enabled());
        });
    }
}

#[test]
fn slider_and_range_share_the_track_curve_and_progress_can_override_it() {
    let ctx = Context::default();
    let mut previous = None;
    for smooth in [true, false, true] {
        let out = frame(&ctx, |ui| {
            Squircle::new(smooth).scope(ui, |ui| {
                let mut value = 0.5;
                let mut range = [0.25, 0.75];
                let response = ui.add(Slider::new(&mut value, 0.0..=1.).width(160.).thickness(20.));
                if let Some((id, rect)) = previous {
                    assert_eq!((response.id, response.rect), (id, rect));
                }
                previous = Some((response.id, response.rect));
                ui.add(
                    RangeSlider::new(&mut range, 0.0..=1.)
                        .width(160.)
                        .thickness(20.),
                );
                let bar = || ProgressIndicator::new(1.).width(160.).height(20.);
                ui.add(bar());
                ui.add(bar().squircle_enabled(!smooth));
            });
        });
        let paths: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Path(path) => Some(path),
                _ => None,
            })
            .collect();
        // Two tracks, two selected intervals and two complete progress bars.
        assert_eq!(paths.len(), 8);
        for (i, path) in paths.iter().enumerate() {
            let r = Rect::from_points(&path.points);
            let enabled = if i >= 6 { !smooth } else { smooth };
            let extension = if enabled { DEFAULT_EXTENSION } else { 1. };
            assert_eq!(
                path.points,
                squircle_points_with_extension(r, 10., extension)
            );
        }
    }
}

#[test]
fn scrollbar_track_thumb_and_top_bar_button_follow_the_same_setting() {
    let ctx = Context::default();
    for smooth in [false, true] {
        let out = frame(&ctx, |ui| {
            Squircle::new(smooth).scope(ui, |ui| {
                TopAppBar::new("Page").small().show(
                    ui,
                    |ui| {
                        ui.add(
                            IconButton::new("A", "Back")
                                .corner_radius(8.)
                                .background_color(Color32::RED),
                        );
                    },
                    |_| {},
                );
                let (view, response) = ui.allocate_exact_size(vec2(200., 240.), Sense::hover());
                let mut offset = 0.;
                let mut adapter = ScrollOffsetAdapter::new(&mut offset, 960., 240.);
                VerticalScrollBar::new()
                    .fade(false)
                    .thumb_width(8.)
                    .track_color(Color32::BLUE)
                    .thumb_color(Color32::GREEN)
                    .attach_adapter(ui, response.id, view, &mut adapter)
                    .unwrap();
            });
        });
        let extension = if smooth { DEFAULT_EXTENSION } else { 1. };
        for (fill, radius) in [
            (Color32::RED, 8.),
            (Color32::BLUE, 4.),
            (Color32::GREEN, 4.),
        ] {
            let path = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Path(p) if p.fill == fill => Some(p),
                    _ => None,
                })
                .unwrap();
            let rect = Rect::from_points(&path.points);
            assert_eq!(
                path.points,
                squircle_points_with_extension(rect, radius, extension)
            );
        }
    }
}

#[test]
fn detached_popup_inherits_live_corners_in_its_rows_fill_and_reveal() {
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    crate::menus::set_popup_filter(&ctx, |painter, _, points, _| {
        painter
            .ctx()
            .data_mut(|d| d.insert_temp(Id::new("clip"), points.to_vec()));
    });
    for smooth in [true, false, true] {
        let render = || {
            let mut rows = false;
            let output = frame(&ctx, |ui| {
                Squircle::new(smooth).scope(ui, |ui| {
                    let anchor = ui.button("Open");
                    let mut open = true;
                    let _ = ListPopup::new_in(ui, &anchor).open(&mut open).show(|ui| {
                        assert_eq!(Squircle::of(ui).enabled(), smooth);
                        ui.set_min_size(vec2(200., 96.));
                        rows = true;
                    });
                });
            });
            assert!(rows);
            output
        };
        // The first layout pass may only measure the detached popup.
        let _ = render();
        ctx.data_mut(|d| d.remove::<Vec<Pos2>>(Id::new("clip")));
        let output = render();
        let clip = ctx
            .data_mut(|d| d.remove_temp::<Vec<Pos2>>(Id::new("clip")))
            .unwrap();
        let r = Rect::from_points(&clip);
        let extension = if smooth { DEFAULT_EXTENSION } else { 1. };
        assert_eq!(clip, squircle_points_with_extension(r, 16., extension));
        assert!(
            output
                .shapes
                .iter()
                .any(|entry| matches!(&entry.shape, Shape::Path(p) if p.points == clip))
        );
    }
}

#[test]
fn glass_keeps_asymmetric_radii_and_mirroring_when_only_the_curve_changes() {
    let ctx = Context::default();
    let shape = crate::GlassShape::corners(0., 6., 15., 22.).extension(1.4);
    let rect = Rect::from_min_size(Pos2::ZERO, vec2(156., 60.));
    for smooth in [true, false, true] {
        let out = frame(&ctx, |ui| {
            Squircle::new(smooth).scope(ui, |ui| {
                crate::GlassSurface::new()
                    .shape(shape)
                    .right_to_left(true)
                    .shadow(false)
                    .stroke(false)
                    .paint(ui, rect);
            });
        });
        let expected = if smooth { shape } else { shape.extension(1.) }.contour(rect, true);
        assert!(out.shapes.iter().any(|entry| matches!(&entry.shape,
            Shape::Vec(layers) if matches!(layers.first(), Some(Shape::Path(p)) if p.points == expected)
        )));
    }
}
