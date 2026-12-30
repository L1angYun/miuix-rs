// SPDX-License-Identifier: GPL-3.0-only
// SliderSection.kt samples, including the continuous Custom column.
use super::*;
use egui::{CentralPanel, Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape};

#[test]
fn demo_columns_distribute_both_signs_of_pixel_remainder() {
    for scale in [1., 1.25, 1.75, 2.] {
        let px = |w: f32| (w * scale).round() as i32;
        let equal = |width| demo_widths(width / scale, [1.; 5], scale).map(px);
        assert_eq!(equal(636.), [128, 127, 127, 127, 127]);
        assert_eq!(equal(638.), [127, 127, 128, 128, 128]);
        assert_eq!(
            demo_widths(601. / scale, [1., 1.], scale).map(px),
            [300, 301]
        );
        assert_eq!(
            demo_widths(340. / scale, [1.4, 1., 1.], scale).map(px),
            [140, 100, 100]
        );
    }
}

fn compact_slider_frame() -> (Context, RawInput, f32) {
    use miuix::typography::{FontWeight, set_platform_metrics};
    let ctx = Context::default();
    let mut fonts = egui::FontDefinitions::default();
    let stack = fonts.families[&egui::FontFamily::Proportional].clone();
    fonts.families.insert(FontWeight::Normal.family(), stack);
    ctx.set_fonts(fonts);
    set_platform_metrics(&ctx, true);
    let scale = 1.75;
    let mut input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(636. / scale, 320.))),
        ..Default::default()
    };
    input
        .viewports
        .get_mut(&input.viewport_id)
        .unwrap()
        .native_pixels_per_point = Some(scale);
    (ctx, input, scale)
}

#[test]
fn horizontal_track_edges_land_on_physical_rows_after_fractional_headers() {
    let (ctx, input, scale) = compact_slider_frame();
    let out = ctx.run(input, |ctx| {
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            ui.add_space(25.75 / scale);
            slider_row(ui, "Value", &mut 0.3, Some(percent), |ui, value| {
                ui.add(Slider::new(value, 0.0..=1.0));
            });
            slider_row(ui, "Range", &mut [0.2, 0.8], None, |ui, value| {
                ui.add(RangeSlider::new(value, 0.0..=1.0));
            });
        });
    });
    let mut count = 0;
    for shape in out.shapes {
        if let Shape::Path(path) = shape.shape {
            let r = Rect::from_points(&path.points);
            if r.width() * scale > 500. && (r.height() * scale - 49.).abs() < 0.1 {
                for edge in [r.top(), r.bottom()] {
                    let px = edge * scale;
                    assert!((px - px.round()).abs() < 0.03, "{px}");
                }
                count += 1;
            }
        }
    }
    assert_eq!(count, 2);
}

#[test]
fn vertical_tracks_and_two_line_captions_use_the_same_weighted_columns() {
    let (ctx, input, scale) = compact_slider_frame();
    let out = ctx.run(input, |ctx| {
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            // Preserve the fractional start of the compact demo after its
            // two horizontal slider groups, translated into a short viewport.
            ui.add_space(25.92 / scale);
            Sliders::default().vertical_row(ui);
        });
    });
    let mut tracks = Vec::new();
    let mut labels = 0;
    for shape in out.shapes {
        match shape.shape {
            Shape::Path(path) => {
                let rect = Rect::from_points(&path.points);
                if (rect.height() * scale - 280.).abs() < 0.1 {
                    assert!((rect.width() * scale - 44.).abs() < 0.1);
                    assert!((rect.top() * scale - 26.).abs() < 0.03);
                    tracks.push((rect.center().x * scale).round() as i32);
                }
            }
            Shape::Text(text) if text.galley.text().contains('\n') => {
                assert_eq!(text.galley.job.halign, egui::Align::Center);
                assert_eq!(text.galley.job.sections[0].format.font_id.size, 12.);
                labels += 1;
            }
            _ => {}
        }
    }
    assert_eq!(tracks, [64, 192, 319, 446, 573]);
    assert_eq!(labels, 5);
}

#[test]
fn wrapped_vertical_captions_center_the_whole_track_and_label_column() {
    let ctx = Context::default();
    let mut input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(520., 320.))),
        ..Default::default()
    };
    let scale = 1.75;
    input
        .viewports
        .get_mut(&input.viewport_id)
        .unwrap()
        .native_pixels_per_point = Some(scale);
    let draw = |narrow| {
        ctx.run(input.clone(), |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                // Fit "Steps", but make "Disabled" wrap even with a different fallback face.
                let measure = |name: &str| {
                    miuix::Text::new(name)
                        .font_size(12.)
                        .text_align(egui::Align::Center)
                        .layout(ui, ui.available_size())
                        .size
                        .x
                };
                let column = if narrow {
                    ((measure("Steps") + measure("Disabled")) * 0.5 * scale).round() / scale
                } else {
                    96.
                };
                let area = Rect::from_min_size(ui.cursor().min, vec2(column * 5., 320.));
                let mut row = ui.new_child(egui::UiBuilder::new().max_rect(area));
                Sliders::default().vertical_row(&mut row);
            });
        })
    };
    // No reflow for the normal row or a repeated frame at either width.
    assert_eq!(draw(false).platform_output.num_completed_passes, 1);
    let out = draw(true);
    assert_eq!(out.platform_output.num_completed_passes, 2);
    assert_eq!(draw(true).platform_output.num_completed_passes, 1);
    assert_eq!(draw(false).platform_output.num_completed_passes, 2);
    assert_eq!(draw(false).platform_output.num_completed_passes, 1);
    let mut tracks = Vec::new();
    let mut captions = Vec::new();
    for entry in out.shapes {
        match entry.shape {
            Shape::Path(path) => {
                let rect = Rect::from_points(&path.points);
                if (rect.height() - 160.).abs() < 0.1 {
                    tracks.push(rect);
                }
            }
            Shape::Text(text) if text.galley.text().contains('\n') => {
                captions.push(entry.clip_rect);
            }
            _ => {}
        }
    }
    assert_eq!((tracks.len(), captions.len()), (5, 5));
    assert!(captions[4].height() > captions[1].height());
    let center = (tracks[4].top() + captions[4].bottom()) * 0.5;
    for (track, caption) in tracks.iter().zip(captions) {
        assert!((caption.top() - track.bottom()).abs() * scale <= 1.);
        let mid = (track.top() + caption.bottom()) * 0.5;
        assert!((mid - center).abs() * scale <= 1.);
    }
}

#[test]
fn slider_values_use_body2_and_nonnegative_half_percentages_round_up() {
    use miuix::typography::{TextStyle, TextStyles};
    assert_eq!(percent(0.125), "13%");
    assert_eq!(percent(0.124), "12%");
    let ctx = Context::default();
    let mut sliders = Sliders {
        value: 0.125,
        range: [0.125, 0.875],
        ..Default::default()
    };
    let styles = TextStyles {
        body2: TextStyle::new(16.),
        ..Default::default()
    };
    styles.apply(&ctx);
    let out = ctx.run(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 1200.))),
            ..Default::default()
        },
        |ctx| {
            CentralPanel::default().show(ctx, |ui| sliders.show(ui));
        },
    );
    // The Kotlin range demo intentionally truncates both endpoints.
    for label in ["13%", "3/8", "12% - 87%", "2 - 6"] {
        assert!(
            out.shapes
                .iter()
                .any(|shape| matches!(&shape.shape, Shape::Text(t)
            if t.galley.text() == label && t.galley.job.sections[0].format.font_id.size == 16.))
        );
    }
}

#[test]
fn drag_captions_show_the_new_logical_value_before_the_thumb_settles() {
    for range in [false, true] {
        let ctx = Context::default();
        miuix::Colors::fixed(false).apply(&ctx);
        let mut sliders = Sliders::default();
        let mut render = |events| {
            let out = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 1200.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                        sliders.show(ui);
                    });
                },
            );
            let expected = if range {
                let [a, b] = sliders.range.map(|v| (100. * v) as i32);
                format!("{a}% - {b}%")
            } else {
                percent(sliders.value)
            };
            (out, expected)
        };
        let (initial, old) = render(vec![]);
        let track = initial
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Path(path) => {
                    let r = Rect::from_points(&path.points);
                    (r.width() > 340. && (r.height() - 28.).abs() < 0.01).then_some(r)
                }
                _ => None,
            })
            .nth(if range { 3 } else { 0 })
            .unwrap();
        let travel = track.width() - 28.;
        let start = track.left_center() + vec2(14. + travel * if range { 0.2 } else { 0.3 }, 0.);
        render(vec![
            Event::PointerMoved(start),
            Event::PointerButton {
                pos: start,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
        ]);
        let (out, current) = render(vec![Event::PointerMoved(start + vec2(0.25 * travel, 0.))]);
        assert_ne!(old, current);
        let labels: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Text(t) => Some(t.galley.text()),
                _ => None,
            })
            .collect();
        assert!(
            labels.contains(&current.as_str()),
            "{current} absent from {labels:?}"
        );
        assert!(!labels.contains(&old.as_str()));
    }
}

#[test]
fn slider_examples_keep_disabled_labels_and_vertical_geometry_in_sync() {
    let ctx = Context::default();
    let mut sliders = Sliders::default();
    let mut run = |events| {
        ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 1200.))),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                    sliders.show(ui);
                });
            },
        )
    };
    let output = run(vec![]);
    let labels = output
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            Shape::Text(t) => Some(t.galley.text()),
            _ => None,
        })
        .collect::<Vec<_>>();
    for sample in [
        "30%",
        "3/8",
        "20% - 80%",
        "2 - 6",
        "Custom\n50%",
        "Disabled\n70%",
    ] {
        assert!(labels.contains(&sample), "{sample:?} not in {labels:?}");
    }
    assert!(!labels.contains(&"50%") && !labels.contains(&"30% - 70%"));
    let tracks = output
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            Shape::Path(path) => {
                let rect = Rect::from_points(&path.points);
                ((rect.size() - vec2(25., 160.)).length() < 0.01).then_some(rect)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(tracks.len(), 5);
    let custom = tracks[3];
    let pos = custom.center_bottom() - vec2(0., 12.5 + 135. * 0.35);
    for pressed in [true, false] {
        run(vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                pressed,
                button: PointerButton::Primary,
                modifiers: Modifiers::NONE,
            },
        ]);
    }
    assert!((sliders.vertical[3] - 35.).abs() < 0.01);
    assert_eq!(sliders.vertical[4], 0.7);
}

#[test]
fn vertical_and_preference_demos_emit_ticks_on_their_interior_steps() {
    for vertical in [false, true] {
        let ctx = Context::default();
        let mut preferences = Preferences::default();
        let mut sliders = Sliders::default();
        let mut draw = |events| {
            ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 4800.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                        if vertical {
                            sliders.vertical_row(ui);
                        } else {
                            preferences.show(ui, false);
                        }
                    });
                },
            )
        };
        let output = draw(vec![]);
        let tracks = output
            .shapes
            .iter()
            .filter_map(|shape| {
                let Shape::Path(path) = &shape.shape else {
                    return None;
                };
                let rect = Rect::from_points(&path.points);
                let track = if vertical {
                    (rect.size() - vec2(25., 160.)).length() < 0.01
                } else {
                    rect.width() > 340. && (rect.height() - 28.).abs() < 0.01
                };
                track.then_some(rect)
            })
            .collect::<Vec<_>>();
        let mut drag = |track: Rect, to: f32| {
            let at = |fraction: f32| {
                if vertical {
                    let radius = 0.5 * track.width();
                    track.center_bottom()
                        - vec2(0., radius + fraction * (track.height() - track.width()))
                } else {
                    let radius = 0.5 * track.height();
                    track.left_center()
                        + vec2(radius + fraction * (track.width() - track.height()), 0.)
                }
            };
            let button = |pos, pressed| Event::PointerButton {
                pos,
                pressed,
                button: PointerButton::Primary,
                modifiers: Modifiers::NONE,
            };
            draw(vec![Event::PointerMoved(at(0.)), button(at(0.), true)]);
            draw(vec![Event::PointerMoved(at(0.125))]);
            draw(vec![Event::PointerMoved(at(to))]);
            let ticks = miuix::take_haptic_events(&ctx);
            assert_eq!(ticks.len(), 1, "{track:?}");
            assert_eq!(ticks[0].kind, miuix::HapticFeedbackType::TextHandleMove);
            draw(vec![button(at(to), false)]);
            assert!(miuix::take_haptic_events(&ctx).is_empty());
        };
        if vertical {
            for &track in &tracks[1..=3] {
                drag(track, 0.25);
            }
        } else {
            for (title, stop) in [
                ("Steps", 0.25),
                ("Steps with Key Points", 0.25),
                ("Custom Key Points", 0.25),
                ("Range with Key Points", 0.375),
                ("Custom Range Points", 0.4),
            ] {
                let y = output
                    .shapes
                    .iter()
                    .find_map(|shape| match &shape.shape {
                        Shape::Text(t) if t.galley.text() == title => {
                            Some(t.visual_bounding_rect().center().y)
                        }
                        _ => None,
                    })
                    .unwrap();
                let track = tracks.iter().find(|r| r.top() > y).unwrap();
                drag(*track, stop);
            }
        }
    }
}

#[test]
fn custom_preference_preserves_lower_keyboard_step_while_snapping_upper_pointer() {
    let ctx = Context::default();
    let mut preferences = Preferences::default();
    let mut run = |events| {
        let out = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 4800.))),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                    preferences.show(ui, false);
                });
            },
        );
        (preferences.custom_range, out)
    };
    let (_, out) = run(vec![]);
    let row = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.text() == "Custom Range Points" => {
                Some(t.visual_bounding_rect().center().y)
            }
            _ => None,
        })
        .unwrap();
    let track = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Path(p) => {
                let rect = Rect::from_points(&p.points);
                (rect.top() > row && rect.width() > 340. && (rect.height() - 28.).abs() < 0.01)
                    .then_some(rect)
            }
            _ => None,
        })
        .unwrap();
    let tap = |t: f32| {
        let pos = track.left_center() + vec2(14. + (track.width() - 28.) * t, 0.);
        [true, false]
            .map(|pressed| Event::PointerButton {
                pos,
                pressed,
                button: PointerButton::Primary,
                modifiers: Modifiers::NONE,
            })
            .into()
    };
    run(tap(0.2));
    let right = [true, false]
        .map(|pressed| Event::Key {
            key: egui::Key::ArrowRight,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        })
        .into();
    assert_eq!(run(right).0, [21., 80.]);
    assert_eq!(run(tap(0.61)).0, [21., 60.]);
}
