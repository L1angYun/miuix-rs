// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::{
    ArrowPreference, Colors, GlassDropdownPreference, SliderPreference, SpinnerPreference,
    typography::{FontWeight, set_platform_metrics},
};
use egui::{
    CentralPanel, Context, FontDefinitions, FontFamily, Frame, FullOutput, Layout, Pos2, RawInput,
    UiBuilder, ViewportId,
};

fn frame(
    platform: bool,
    density: f32,
    width: f32,
    rtl: bool,
    mut show: impl FnMut(&mut Ui),
) -> FullOutput {
    let ctx = Context::default();
    let mut fonts = FontDefinitions::default();
    let family = fonts.families[&FontFamily::Proportional].clone();
    for weight in [FontWeight::Normal, FontWeight::Medium] {
        fonts.families.insert(weight.family(), family.clone());
    }
    ctx.set_fonts(fonts);
    set_platform_metrics(&ctx, platform);
    let mut raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 600.))),
        ..Default::default()
    };
    raw.viewports
        .get_mut(&ViewportId::ROOT)
        .unwrap()
        .native_pixels_per_point = Some(density);
    ctx.run(raw, |ctx| {
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            let align = if rtl { Align::Max } else { Align::Min };
            ui.with_layout(Layout::top_down(align), &mut show);
        });
    })
}

fn image(output: &FullOutput) -> &egui::epaint::Mesh {
    output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            Shape::Mesh(mesh) => Some(mesh.as_ref()),
            _ => None,
        })
        .expect("arrow image")
}

#[test]
fn dropdown_anchor_wraps_all_selected_lines_and_centers_the_unbounded_icon() {
    for scale in [1., 1.25, 1.75, 2.] {
        let mut anchor = Rect::NOTHING;
        let output = frame(true, scale, 320., false, |ui| {
            let bounds = Rect::from_min_size(egui::pos2(0., 40.), vec2(200., 20.));
            let mut slot = ui.new_child(
                UiBuilder::new()
                    .max_rect(bounds)
                    .layout(Layout::right_to_left(Align::Min)),
            );
            anchor = dropdown(&mut slot, "One\nTwo\nThree");
        });
        let (text, clip) = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                Shape::Text(text) => Some((text, shape.clip_rect)),
                _ => None,
            })
            .unwrap();
        assert_eq!(text.galley.rows.len(), 3);
        assert!(!text.galley.elided);
        assert_eq!(text.galley.job.halign, Align::Max);
        let px = |v: f32| (v * scale).round();
        let arrow = image(&output).calc_bounds();
        let fit_height = px(32.).min(px(14.) / Symbol::CallOutMenu.width_ratio());
        assert_eq!(
            px(arrow.width()),
            (fit_height * Symbol::CallOutMenu.width_ratio()).round()
        );
        assert_eq!(px(arrow.height()), fit_height.round());
        assert_eq!(px(anchor.right() - clip.right()), px(8.) + px(10.));
        assert_eq!(px(anchor.height()), px(clip.height()));
        assert!((arrow.center().y - anchor.center().y).abs() * scale <= 1.01);
        assert!(arrow.right() > anchor.right());
    }
}

#[test]
fn clipped_chevrons_keep_the_inherited_style_and_do_not_resolve_ink() {
    use std::sync::Arc;

    frame(true, 1., 320., false, |ui| {
        ui.spacing_mut().item_spacing.x = 8.;
        let mut slot = ui.new_child(
            UiBuilder::new()
                .max_rect(Rect::from_min_size(Pos2::ZERO, vec2(320., 24.)))
                .layout(Layout::right_to_left(Align::Min)),
        );
        slot.shrink_clip_rect(Rect::from_min_size(egui::pos2(0., 300.), vec2(320., 60.)));
        let inherited = slot.style().clone();
        let anchor = dropdown(&mut slot, "");
        assert!(anchor.is_positive());
        assert!(Arc::ptr_eq(&inherited, slot.style()));
        paint_arrow(
            &slot,
            Symbol::Next,
            anchor,
            || panic!("clipped ink"),
            true,
            true,
        );
    });
}

#[test]
fn clipped_end_actions_keep_anchor_and_custom_geometry_without_painting() {
    for rtl in [false, true] {
        for icon in [Symbol::Next, Symbol::CallOutMenu] {
            let draw = |clipped: bool| {
                let mut bounds = (Rect::NOTHING, Rect::NOTHING);
                let output = frame(true, 1.25, 360., rtl, |ui| {
                    let layout = if rtl {
                        Layout::left_to_right(Align::Min)
                    } else {
                        Layout::right_to_left(Align::Min)
                    };
                    let mut slot = ui.new_child(
                        UiBuilder::new()
                            .max_rect(Rect::from_min_size(Pos2::ZERO, vec2(360., 20.)))
                            .layout(layout),
                    );
                    if clipped {
                        slot.shrink_clip_rect(Rect::from_min_size(
                            egui::pos2(0., 400.),
                            vec2(360., 120.),
                        ));
                    }
                    let arrow = slot.next_auto_id();
                    bounds = group(&mut slot, Some(icon), "First\nSecond", None, None, |ui| {
                        ui.allocate_space(vec2(18., 24.)).1
                    });
                    assert!(slot.ctx().read_response(arrow).is_none());
                });
                (bounds, output)
            };
            let (visible, output) = draw(false);
            assert!(image(&output).calc_bounds().is_positive());
            assert_eq!(label(&output, "First\nSecond").0.rows.len(), 2);
            let (hidden, output) = draw(true);
            assert_eq!(hidden, visible);
            assert!(
                !output
                    .shapes
                    .iter()
                    .any(|s| { matches!(s.shape, Shape::Text(_) | Shape::Mesh(_)) })
            );
        }
    }
}

#[test]
fn empty_or_constrained_values_do_not_reserve_a_phantom_gap() {
    for (value, width) in [("", 200.), ("Long", 7.), ("Narrow", 0.)] {
        frame(true, 1.75, 340., false, |ui| {
            let bounds = Rect::from_min_size(Pos2::ZERO, vec2(width, 20.));
            let mut slot = ui.new_child(
                UiBuilder::new()
                    .max_rect(bounds)
                    .layout(Layout::right_to_left(Align::Min)),
            );
            let anchor = dropdown(&mut slot, value);
            assert_eq!(
                (anchor.width() * 1.75).round(),
                (width * 1.75).round().min(18.)
            );
            assert_eq!((anchor.height() * 1.75).round(), 28.);
        });
    }
}

#[test]
fn glass_and_classic_spinners_share_value_geometry_in_both_font_modes() {
    for platform in [false, true] {
        for width in [166., 400.] {
            let draw = |glass| {
                let mut rect = Rect::NOTHING;
                let output = frame(platform, 1.75, width, false, |ui| {
                    let mut index = 0;
                    let labels = ["Automatic contrast adjustment"];
                    rect = if glass {
                        ui.add(GlassDropdownPreference::new("Mode", &mut index, &labels))
                    } else {
                        ui.add(SpinnerPreference::new("Mode", &mut index, &labels))
                    }
                    .rect;
                });
                let clip = output
                    .shapes
                    .iter()
                    .find_map(|shape| match &shape.shape {
                        Shape::Text(text) if text.galley.text().starts_with("Automatic") => {
                            if platform && width < 200. {
                                assert!(text.galley.rows.len() > 1);
                                assert!(!text.galley.elided);
                            }
                            Some(shape.clip_rect)
                        }
                        _ => None,
                    })
                    .unwrap();
                let icon = image(&output).calc_bounds();
                assert!(clip.right() < icon.left());
                assert!(rect.contains_rect(clip));
                (rect, clip, icon)
            };
            assert_eq!(draw(false), draw(true));
        }
    }
}

fn label<'a>(output: &'a FullOutput, value: &str) -> (&'a egui::Galley, Rect) {
    output
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.text() == value => Some((t.galley.as_ref(), s.clip_rect)),
            _ => None,
        })
        .unwrap()
}

#[test]
fn replaying_a_disabled_dropdown_preserves_its_value_layout_and_clip() {
    use crate::list_popup::{RecordedRows, replay_rows};
    use egui::emath::TSTransform;

    const VALUE: &str = "One\nTwo";
    for rtl in [false, true] {
        let draw = |record: bool| {
            let (output, labels) = crate::typography::MeshLabels::capture(|| {
                frame(true, 1.25, 320., rtl, |ui| {
                    let layer = ui.layer_id();
                    let host = ui.clip_rect();
                    let start = ui.ctx().graphics_mut(|g| g.entry(layer).next_idx().0);
                    ui.add_enabled(false, SpinnerPreference::new("Mode", &mut 0, &[VALUE]));
                    if record {
                        let rows = RecordedRows::capture(ui.ctx(), layer, start, host, None);
                        replay_rows(ui.painter(), &rows.shapes, host, TSTransform::IDENTITY);
                    }
                })
            });
            output
                .shapes
                .iter()
                .find_map(|shape| {
                    let galley = match &shape.shape {
                        Shape::Text(text) => text.galley.as_ref(),
                        Shape::Mesh(mesh) => labels.get(mesh)?,
                        _ => return None,
                    };
                    (galley.text() == VALUE).then(|| {
                        assert_eq!(galley.rows.len(), 2);
                        assert_eq!(galley.job.halign, if rtl { Align::Min } else { Align::Max });
                        (
                            galley.job.sections[0].format.clone(),
                            galley.size(),
                            shape.clip_rect,
                        )
                    })
                })
                .expect("selected value")
        };
        assert_eq!(draw(true), draw(false));
    }
}

#[test]
fn multiline_values_use_scoped_body2_and_center_the_icon_in_both_directions() {
    const VALUE: &str = "One\nTwo\nThree\nFour";
    for platform in [false, true] {
        for rtl in [false, true] {
            for dropdown in [false, true] {
                let mut header = Rect::NOTHING;
                let output = frame(platform, 1.25, 400., rtl, |ui| {
                    let mut styles = TextStyles::of(ui);
                    styles.body2 = crate::typography::TextStyle::new(21.);
                    styles.scope(ui, |ui| {
                        header = if dropdown {
                            ui.add(GlassDropdownPreference::new("Mode", &mut 0, &[VALUE]))
                        } else {
                            SliderPreference::new("Mode", &mut 0.5, 0.0..=1.)
                                .clickable()
                                .value_text(VALUE)
                                .show(ui)
                                .response
                        }
                        .rect;
                    });
                });
                let (text, clip) = label(&output, VALUE);
                assert_eq!(text.rows.len(), 4);
                assert!(!text.elided);
                assert_eq!(text.job.sections[0].format.font_id.size, 21.);
                assert_eq!(text.job.halign == Align::Max, dropdown != rtl);
                assert!(header.expand(0.02).contains_rect(clip));
                assert!((text.size().y - clip.height()).abs() <= 0.5);
                let icon = image(&output).calc_bounds();
                assert!((icon.center().y - clip.center().y).abs() * 1.25 <= 1.01);
                assert_eq!(icon.center().x < clip.center().x, rtl);
            }
        }
    }
}

#[test]
fn trailing_values_inherit_the_main_face_and_leading_with_body2_size() {
    let output = frame(true, 1.25, 400., false, |ui| {
        let mut styles = TextStyles::of(ui);
        styles.main = styles.main.medium().line_height(1.5);
        styles.body2 = crate::typography::TextStyle::new(16.).line_height(2.);
        styles.scope(ui, |ui| {
            ui.add(SpinnerPreference::new("Mode", &mut 0, &["Manual"]));
            ui.add(SliderPreference::new("Gain", &mut 0.5, 0.0..=1.).value_text("50%"));
        });
    });
    for value in ["Manual", "50%"] {
        let format = &label(&output, value).0.job.sections[0].format;
        assert_eq!(format.font_id.family, FontWeight::Medium.family());
        assert_eq!(format.font_id.size, 16.);
        assert_eq!(format.line_height, Some(24.));
    }
}

#[test]
fn slider_tracks_match_the_headers_physical_insets_at_fractional_scale() {
    use crate::RangeSliderPreference;

    let margin = egui::Margin {
        left: 10,
        right: 14,
        top: 6,
        bottom: 10,
    };
    for density in [1.25, 1.75] {
        for rtl in [false, true] {
            frame(true, density, 400., rtl, |ui| {
                for range in [false, true] {
                    let row = ui.scope(|ui| {
                        if range {
                            RangeSliderPreference::new("Range", &mut [0., 1.], 0.0..=1.)
                                .inside_margin(margin)
                                .show(ui)
                        } else {
                            SliderPreference::new("Level", &mut 0.5, 0.0..=1.)
                                .inside_margin(margin)
                                .show(ui)
                        }
                    });
                    let track = row.inner.inner.rect;
                    let outer = row.response.rect;
                    for (inset, points) in [
                        (track.left() - outer.left(), margin.left),
                        (outer.right() - track.right(), margin.right),
                        (outer.bottom() - track.bottom(), margin.bottom),
                    ] {
                        let expected = (f32::from(points) * density).round();
                        assert!((inset * density - expected).abs() < 0.05);
                    }
                }
            });
        }
    }
}

#[test]
fn short_end_actions_are_centered_beside_their_indicators() {
    use crate::{CheckboxPreference, ChoiceLocation, RadioButtonPreference, SwitchPreference};

    for rtl in [false, true] {
        let mut rows = [(Rect::NOTHING, Rect::NOTHING); 3];
        frame(true, 1., 400., rtl, |ui| {
            ui.spacing_mut().item_spacing.x = 17.;
            for (kind, result) in rows.iter_mut().enumerate() {
                let mut action = Rect::NOTHING;
                let end = |ui: &mut Ui| {
                    action = ui.allocate_exact_size(vec2(25., 12.), Sense::click()).0;
                };
                let row = match kind {
                    0 => ui.add(SwitchPreference::new("Active", &mut false).end_actions(end)),
                    1 => ui.add(
                        CheckboxPreference::read_only("Sync", false)
                            .location(ChoiceLocation::End)
                            .end_actions(end),
                    ),
                    _ => ui.add(
                        RadioButtonPreference::new("Mode", true)
                            .location(ChoiceLocation::End)
                            .end_actions(end),
                    ),
                };
                *result = (row.rect, action);
            }
        });
        for ((row, action), width) in rows.into_iter().zip([49., 26., 26.]) {
            let inset = if rtl {
                action.left() - row.left()
            } else {
                row.right() - action.right()
            };
            assert_eq!(inset, 16. + width + 8.);
            assert_eq!(action.center().y, row.center().y);
        }
    }
}

#[test]
fn choice_actions_use_their_measured_height_and_both_logical_gaps() {
    use crate::{CheckboxPreference, ChoiceLocation, RadioButtonPreference};

    let density = 1.25;
    let px = |dp: f32| (dp * density).round() as i32;
    for rtl in [false, true] {
        for location in [ChoiceLocation::Start, ChoiceLocation::End] {
            for radio in [false, true] {
                let mut action = Rect::NOTHING;
                let mut row = Rect::NOTHING;
                let output = frame(true, density, 400., rtl, |ui| {
                    let start = |ui: &mut Ui| {
                        action = ui.allocate_exact_size(vec2(20., 60.), Sense::click()).0;
                    };
                    row = if radio {
                        ui.add(
                            RadioButtonPreference::new("Label", true)
                                .location(location)
                                .start_action(start),
                        )
                    } else {
                        ui.add(
                            CheckboxPreference::read_only("Label", true)
                                .location(location)
                                .start_action(start),
                        )
                    }
                    .rect;
                });
                let (_, text) = label(&output, "Label");
                let indicator = if location == ChoiceLocation::Start {
                    px(26.) + px(5.)
                } else {
                    0
                };
                let (inset, gap) = if rtl {
                    (row.right() - action.right(), action.left() - text.right())
                } else {
                    (action.left() - row.left(), text.left() - action.right())
                };
                assert_eq!(px(inset), px(16.) + indicator);
                assert_eq!(px(gap), px(5.) + px(8.));
                assert_eq!(px(row.height()), 2 * px(16.) + px(60.));
                assert_eq!(px(action.top() - row.top()), px(16.));
            }
        }
    }
}

#[test]
fn custom_actions_follow_the_chevron_across_height_width_and_enabled_changes() {
    for rtl in [false, true] {
        for slider in [false, true] {
            let ctx = Context::default();
            set_platform_metrics(&ctx, true);
            for (width, enabled, height) in [(120., false, 8.), (400., true, 32.), (120., true, 8.)]
            {
                let mut action = Rect::NOTHING;
                let output = ctx.run(RawInput::default(), |ctx| {
                    let align = if rtl { Align::Max } else { Align::Min };
                    let mut ui = Ui::new(
                        ctx.clone(),
                        egui::Id::new("action"),
                        UiBuilder::new()
                            .max_rect(Rect::from_min_size(Pos2::ZERO, vec2(width, 300.)))
                            .layout(Layout::top_down(align)),
                    );
                    let end = |ui: &mut Ui| {
                        let (rect, response) =
                            ui.allocate_exact_size(vec2(12., height), Sense::click());
                        assert_eq!(response.enabled(), enabled);
                        action = rect;
                    };
                    if slider {
                        ui.add_enabled(
                            enabled,
                            SliderPreference::new("Gain", &mut 0.5, 0.0..=1.)
                                .clickable()
                                .end_actions(end),
                        );
                    } else {
                        ui.add_enabled(enabled, ArrowPreference::new("Gain").end_actions(end));
                    }
                });
                let icon = image(&output).calc_bounds();
                assert!((icon.center().y - action.center().y).abs() <= 1.);
                assert_eq!(icon.center().x < action.center().x, rtl);
            }
        }
    }
}

#[test]
fn custom_scale_value_centers_the_chevron_and_preserves_the_response() {
    for rtl in [false, true] {
        let mut value = Rect::NOTHING;
        let output = frame(true, 1.75, 400., rtl, |ui| {
            let row = ArrowPreference::new("Global Scale")
                .end_actions(|ui| {
                    value = ui
                        .add(Text::new("100%").style(TextStyles::default().body2))
                        .rect;
                })
                .show(ui, |_| 37);
            assert_eq!(row.inner, 37);
        });
        let mesh = image(&output);
        let icon = mesh.calc_bounds();
        assert!((icon.center().y - value.center().y).abs() * 1.75 <= 1.01);
        assert_eq!(icon.center().x < value.center().x, rtl);
        assert_eq!((icon.width() * 1.75).round(), 20.);
        let left = mesh
            .vertices
            .iter()
            .find(|v| v.pos.x == icon.left())
            .unwrap();
        assert_eq!(left.uv.x, f32::from(rtl));
    }
}

#[test]
fn slider_chevron_tracks_the_full_custom_action_even_without_value_text() {
    let mut custom = Rect::NOTHING;
    let output = frame(true, 1.75, 400., false, |ui| {
        ui.add(
            SliderPreference::new("Contrast", &mut 0.5, 0.0..=1.0)
                .clickable()
                .end_actions(|ui| {
                    custom = ui.allocate_exact_size(vec2(60., 32.), Sense::hover()).0;
                }),
        );
    });
    let icon = image(&output).calc_bounds();
    assert!((icon.center().y - custom.center().y).abs() <= 0.01);
    assert!(custom.right() < icon.left());
}

#[test]
fn unbounded_painter_overhang_respects_the_parent_clip_and_disabled_tint() {
    let viewport = Rect::from_min_max(egui::pos2(0., 21.), egui::pos2(386., 59.));
    let mut disabled = Color32::TRANSPARENT;
    let output = frame(true, 1.75, 400., false, |ui| {
        ui.shrink_clip_rect(viewport);
        disabled = Colors::of(ui).disabled_on_secondary_variant;
        ui.add_enabled(false, SpinnerPreference::new("Mode", &mut 0, &["Glass"]));
    });
    let arrow = output
        .shapes
        .iter()
        .find(|s| matches!(s.shape, Shape::Mesh(_)))
        .unwrap();
    assert_eq!(arrow.clip_rect, viewport);
    assert!(image(&output).calc_bounds().right() > viewport.right());
    let (value, clip) = output
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.text() == "Glass" => Some((t, s.clip_rect)),
            _ => None,
        })
        .unwrap();
    assert_eq!(value.galley.job.sections[0].format.color, disabled);
    assert!(viewport.contains_rect(clip));
    assert!(clip.right() < image(&output).calc_bounds().left());
}
