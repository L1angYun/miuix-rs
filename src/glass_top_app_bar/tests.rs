// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::Symbol;
use egui::{
    CentralPanel, Context, Event, Frame, Modifiers, PointerButton, Pos2, RawInput,
    epaint::Primitive,
};

fn frame(ctx: &Context, events: Vec<Event>, mut draw: impl FnMut(&mut Ui)) -> egui::FullOutput {
    ctx.run(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 640.))),
            events,
            ..Default::default()
        },
        |ctx| {
            CentralPanel::default()
                .frame(Frame::NONE)
                .show(ctx, |ui| draw(ui));
        },
    )
}

#[test]
fn opening_search_keeps_the_release_tint_under_an_undimmed_header_symbol() {
    for palette in [Palette::LIGHT, Palette::DARK] {
        let ctx = Context::default();
        let draw = |covered: bool, events| {
            let mut response = None;
            let out = frame(&ctx, events, |ui| {
                ui.visuals_mut().dark_mode = palette.dark;
                let mut page = ui.new_child(
                    UiBuilder::new()
                        .id_salt("page")
                        .ui_stack_info(crate::nav::page_stack_info(ui, !covered)),
                );
                if covered {
                    page.disable();
                    page.set_opacity(1.);
                }
                let mut slot = GlassTopAppBarSlot {
                    ui: page,
                    buttons: GlassTopAppBar::new("").surface_alpha(0.).buttons,
                    progress: 1.,
                };
                response = Some(slot.icon_button(Symbol::Search, "Search"));
            });
            let mut tint = 0;
            let mut icon = None;
            for command in out.shapes {
                match command.shape {
                    Shape::Path(path) => tint = path.fill.a(),
                    Shape::Mesh(mesh) if mesh.texture_id != TextureId::default() => {
                        icon = Some(mesh.vertices[0].color);
                    }
                    _ => {}
                }
            }
            assert_eq!(icon, Some(palette.on_surface));
            (response.unwrap(), tint)
        };
        let pos = draw(false, vec![]).0.rect.center();
        let pointer = |pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        assert_eq!(draw(false, vec![Event::PointerMoved(pos)]).1, 0);
        assert_eq!(draw(false, vec![pointer(true)]).1, 0);
        let pressed = draw(false, vec![]).1;
        assert!((3..=7).contains(&pressed), "{pressed}");
        let (released, on_release) = draw(false, vec![pointer(false)]);
        assert!(released.clicked() && on_release > pressed);
        let (behind, held) = draw(true, vec![]);
        assert!(!behind.enabled() && held > on_release);
        for _ in 0..44 {
            let _ = draw(true, vec![]);
        }
        assert_eq!(draw(true, vec![]).1, 0);
    }
}

fn pinned_frame(
    ctx: &Context,
    t: f64,
    obstruction: Option<f32>,
    back: bool,
) -> Option<(Rect, bool)> {
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(31., 20.), vec2(673., 350.))),
        time: Some(t),
        ..Default::default()
    };
    let out = ctx.run(raw, |ctx| {
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            let mut bar = GlassTopAppBar::new("Measured title")
                .expandable(false)
                .scroll_offset(0.)
                .title_blur_radius(0.);
            if let Some(start) = obstruction {
                bar = bar.center_obstruction_start(start);
            }
            bar.show(
                ui,
                |slot| {
                    if back {
                        slot.icon_button(Symbol::ChevronBackward, "Back");
                    }
                },
                |_| {},
            );
        });
    });
    out.shapes.iter().find_map(|command| match &command.shape {
        Shape::Text(text) => Some((
            text.galley.rect.translate(text.pos.to_vec2()),
            text.galley.elided,
        )),
        _ => None,
    })
}

#[test]
fn glass_title_and_summary_retarget_with_the_regular_header_color_clock() {
    for collapsed in [false, true] {
        let ctx = Context::default();
        let draw = |time, [title, summary]: [Color32; 2]| {
            let mut colors = crate::Colors::fixed(false);
            colors.on_surface = title;
            colors.on_surface_variant_summary = summary;
            colors.apply(&ctx);
            let out = ctx.run(
                RawInput {
                    time: Some(time),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        GlassTopAppBar::new("Compact")
                            .large_title("Large")
                            .subtitle("Info")
                            .collapsed_fraction(f32::from(collapsed))
                            .show(ui, |_| {}, |_| {});
                    });
                },
            );
            let mut lines = out.shapes.iter().filter_map(|s| match &s.shape {
                Shape::Text(line) => Some(line.galley.job.sections[0].format.color),
                _ => None,
            });
            let pair = [lines.next().unwrap(), lines.next().unwrap()];
            assert!(lines.next().is_none());
            pair
        };
        let old = [Color32::RED, Color32::BLUE];
        let new = [Color32::BLUE, Color32::RED];
        assert_eq!(draw(0., old), old);
        assert_eq!(draw(0.1, new), old);
        assert_eq!(draw(0.2, new), old);
        let mid = draw(0.225, new);
        for i in 0..2 {
            assert_ne!(mid[i], old[i]);
            assert_ne!(mid[i], new[i]);
        }
        assert_eq!(draw(0.26, new), new);
        ctx.style_mut(|s| s.animation_time = 0.);
        assert_eq!(draw(0.27, old), old);
    }
}

#[test]
fn compact_visibility_reverses_from_the_drawn_value_after_an_interrupted_drag() {
    let ctx = Context::default();
    let sample = |time, visible| {
        let mut value = 0.;
        let _ = ctx.run(
            RawInput {
                time: Some(time),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let id = ui.id().with("compact");
                    value = alignment::compact(ui, id, visible);
                    // An additional layout pass cannot consume another spring step.
                    assert_eq!(alignment::compact(ui, id, visible), value);
                });
            },
        );
        value
    };
    assert_eq!(sample(0., false), 0.);
    assert_eq!(sample(1., true), 0.);
    assert_eq!(sample(1.01, true), 0.);
    let entering = sample(1.08, true);
    assert!(entering > 0. && entering < 1.);
    assert_eq!(sample(3., false), entering);
    assert_eq!(sample(3.01, false), entering);
    let leaving = sample(3.08, false);
    assert!(leaving > 0. && leaving < entering);
    assert_eq!(sample(3.09, true), leaving);
    assert_eq!(sample(3.10, true), leaving);
    assert_eq!(sample(4., true), 1.);
    ctx.style_mut(|s| s.animation_time = 0.);
    assert_eq!(sample(4.01, false), 0.);
}

#[test]
fn obstruction_width_uses_the_same_integer_threshold_at_fractional_scales() {
    for scale in [1.25_f32, 1.375, 1.75, 2.625] {
        let px = |value: f32| (value * scale).round();
        let start = px(12.) + px(44.) + px(GAP);
        let cutoff = start + px(GAP) + px(48.);
        let limit =
            |edge| alignment::obstruction_limit(Some(edge / scale), start / scale, GAP, scale);
        assert_eq!(limit(cutoff - 1.), 0.);
        assert_eq!(limit(cutoff), px(48.) / scale);
    }
}

#[test]
fn pinned_measurement_effect_and_frame_clock_follow_the_center_spring() {
    for back in [false, true] {
        let ctx = Context::default();
        let sample = |frame: u32| {
            pinned_frame(&ctx, frame as f64 / 60., None, back)
                .unwrap()
                .0
        };
        let first = sample(0);
        let start = 31. + 2. * 12. + if back { 44. } else { 0. };
        let centered = 31. + ((673. - first.width().round()) / 2.).floor();
        assert_eq!(first.left(), centered);
        assert_eq!(sample(1).left(), start);
        assert_eq!(sample(2).left(), start);
        for (frame, millis) in [(3, 16.), (4, 33.), (5, 50.), (10, 133.), (60, 966.)] {
            let elapsed = millis / 1e3;
            let t = std::f32::consts::TAU * elapsed / 0.35;
            let progress = 1. - (1. + t) * (-t).exp();
            let left = egui::lerp(start..=centered, progress).round();
            assert_eq!(sample(frame).left(), left);
        }
    }
}

#[test]
fn title_alignment_carries_fractional_milliseconds_across_layouts_and_skipped_frames() {
    // Compose Home, 1.75 px/pt, 720 px viewport, 98 px compact title.
    // The spring starts at frame 2, even while the title is transparent.
    for (hz, checkpoints) in [
        (60., [(4, 74.), (5, 103.), (10, 227.), (15, 284.)]),
        (120., [(9, 117.), (10, 131.), (20, 244.), (30, 290.)]),
        (144., [(11, 124.), (12, 137.), (24, 245.), (36, 291.)]),
        (240., [(19, 138.), (20, 147.), (40, 250.), (60, 292.)]),
    ] {
        for skip in [false, true] {
            let ctx = Context::default();
            for frame in 0..=checkpoints[3].0 {
                let expected = checkpoints.iter().find(|&&(f, _)| f == frame);
                if skip && frame > 2 && expected.is_none() {
                    continue;
                }
                let raw = RawInput {
                    time: Some(f64::from(frame) / hz),
                    ..Default::default()
                };
                let _ = ctx.run(raw, |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let id = ui.id().with("center");
                        let progress = alignment::position(ui, id, true, false);
                        assert_eq!(alignment::position(ui, id, true, false), progress);
                        if let Some(&(_, x)) = expected {
                            let left = egui::lerp(42_f32..=311., progress).round();
                            assert_eq!(left, x, "hz={hz}, frame={frame}, skip={skip}");
                        }
                    });
                });
            }
        }
    }
}

#[test]
fn pinned_obstruction_restores_the_first_elided_layout_after_a_rail_retry() {
    let title = "A page heading longer than the available space";
    for (retry, reduced, text) in [
        (false, false, title),
        (true, false, title),
        (true, false, "Hi"),
        (true, true, title),
    ] {
        let ctx = Context::default();
        if reduced {
            ctx.style_mut(|style| style.animation_time = 0.);
        }
        let marker = Id::new("obstruction blur");
        let sample = |frame: u32| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(820., 480.))),
                time: Some(frame as f64 / 60.),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                ctx.data_mut(|d| d.insert_temp(marker, 1_f32));
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let mut bar = GlassTopAppBar::new(text)
                        .expandable(false)
                        .foreground_filter(|ui, _, _, opacity| {
                            ui.data_mut(|d| d.insert_temp(Id::new("obstruction blur"), opacity));
                        });
                    let probe = retry && frame == 0 && ctx.current_pass_index() == 0;
                    if !probe {
                        bar = bar.center_obstruction_start(168.);
                    }
                    bar.show(
                        ui,
                        |nav| {
                            nav.icon_button(Symbol::ChevronBackward, "Back");
                        },
                        |_| {},
                    );
                    if probe {
                        ctx.request_discard("rail measured after title");
                    }
                });
            });
            let layout = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Text(t) if t.galley.text() == text => Some(t),
                    _ => None,
                })
                .unwrap();
            assert_eq!(layout.galley.elided, text == title);
            let opacity = ctx.data(|d| d.get_temp::<f32>(marker)).unwrap();
            let alpha = layout.fallback_color.a() as f32 / 255. * opacity;
            ((1. - opacity) * 18., alpha)
        };
        assert_eq!(sample(0), (0., 1.));
        for (tick, millis) in [(1, 0.), (2, 0.), (3, 0.), (4, 16.), (5, 33.), (60, 950.)] {
            let elapsed = millis / 1e3;
            let time = std::f32::consts::TAU * elapsed / 0.35;
            let blur = if reduced || text != title {
                0.
            } else {
                (1. + time) * (-time).exp()
            };
            let (radius, alpha) = sample(tick);
            assert!(
                (radius - 0.5 * 8. * blur).abs() < 1e-5,
                "tick={tick}, radius={radius}"
            );
            assert!(
                (alpha - (1. - 0.75 * blur)).abs() <= 1. / 255.,
                "tick={tick}, alpha={alpha}"
            );
        }
    }
}

#[test]
fn title_filter_uses_a_physical_pixel_cutoff_and_preserves_logical_radius() {
    let marker = Id::new("title-filter-opacity");
    for (density, enabled) in [(1., false), (2., true)] {
        let ctx = Context::default();
        let mut input = RawInput::default();
        input
            .viewports
            .get_mut(&input.viewport_id)
            .unwrap()
            .native_pixels_per_point = Some(density);
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                // The large title is halfway through its fade. The 0.06 point
                // blur is visible at 2x, but below the 0.1 px cutoff at 1x.
                GlassTopAppBar::new("Title")
                    .collapsed_fraction(1. / 6.)
                    .title_blur_radius(0.12)
                    .foreground_filter(|ui, _, _, opacity| {
                        ui.data_mut(|d| d.insert_temp(Id::new("title-filter-opacity"), opacity));
                    })
                    .show(ui, |_| {}, |_| {});
            });
        });
        let opacity = ctx.data(|d| d.get_temp::<f32>(marker));
        assert_eq!(opacity.is_some(), enabled);
        if let Some(opacity) = opacity {
            assert!(((1. - opacity) * 18. - 0.06).abs() < 1e-5);
        }
    }
}

#[test]
fn interrupted_overlap_keeps_both_linear_fades_on_the_same_clock() {
    let ctx = Context::default();
    let sample = |time, raised| {
        let mut value = [0.; 2];
        let _ = ctx.run(
            RawInput {
                time: Some(time),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    value = paint::float_progress(ui, ui.id(), raised);
                    assert_eq!(paint::float_progress(ui, ui.id(), raised), value);
                });
            },
        );
        value
    };
    assert_eq!(sample(0., false), [0.; 2]);
    assert_eq!(sample(10., true), [0.; 2]);
    let halfway = sample(10.05, true);
    assert_eq!(halfway[0], 0.5);
    assert!((halfway[1] - 1. / 7.).abs() < 1e-6);
    assert_eq!(sample(10.05, false), halfway);
    assert_eq!(sample(10.10, false)[0], 0.25);
    let reversed = sample(10.225, false);
    assert_eq!(reversed[0], 0.);
    assert!((reversed[1] - halfway[1] * 0.5).abs() < 1e-6);
    assert_eq!(sample(10.4, false), [0.; 2]);
    ctx.style_mut(|s| s.animation_time = 0.);
    assert_eq!(sample(10.5, true), [1.; 2]);
}

#[test]
fn button_blur_stops_at_half_a_physical_pixel() {
    for (scale, enabled) in [(1., false), (2., true)] {
        let ctx = Context::default();
        let mut input = RawInput::default();
        input
            .viewports
            .get_mut(&input.viewport_id)
            .unwrap()
            .native_pixels_per_point = Some(scale);
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let bar = GlassTopAppBar::new("Title").foreground_filter(|ui, _, _, progress| {
                    ui.data_mut(|d| d.insert_temp(Id::new("button-blur"), progress));
                });
                let mut slot = GlassTopAppBarSlot {
                    ui: ui.new_child(UiBuilder::new()),
                    buttons: bar.buttons,
                    progress: 0.98,
                };
                slot.set_opacity(0.98);
                slot.icon_button(Symbol::Search, "Search");
            });
        });
        let progress = ctx.data(|d| d.get_temp::<f32>(Id::new("button-blur")));
        assert_eq!(progress, enabled.then_some(0.98));
    }
}

#[test]
fn progressive_blur_has_a_minimum_extension_and_linear_fallback() {
    let ctx = Context::default();
    assert_eq!(GlassTopAppBar::PROGRESSIVE_BLUR_RADIUS, 20.);
    let _ = frame(&ctx, vec![], |ui| {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(300., 100.));
        for overhang in [0_f32, 10., 24.] {
            let bar = || GlassTopAppBar::new("Header").band_overhang(overhang);
            let Shape::Mesh(plain) = bar()
                .progressive_blur(true)
                .band(ui, rect, 64., 0.)
                .shape(ui, 1.)
            else {
                panic!("expected gradient without any texture")
            };
            assert_eq!(plain.calc_bounds().bottom(), 100. + overhang);
            for dedicated in [true, false] {
                let texture = TextureId::User(123);
                let header = if dedicated {
                    bar().progressive_texture(texture)
                } else {
                    bar().progressive_blur(true).backdrop_texture(texture)
                };
                let Shape::Vec(layers) = header.band(ui, rect, 64., 0.).shape(ui, 1.) else {
                    panic!("expected progressive band")
                };
                let Shape::Mesh(image) = &layers[0] else {
                    panic!("missing texture")
                };
                assert_eq!(image.texture_id, texture);
                assert_eq!(image.calc_bounds().bottom(), 64. + overhang.max(18.));
                if !dedicated {
                    assert_eq!(image.vertices[16].color, Color32::WHITE.gamma_multiply(0.5));
                    assert_eq!(image.vertices.last().unwrap().color, Color32::TRANSPARENT);
                }
            }
        }
    });
}

#[test]
fn progressive_image_and_scrim_fade_as_a_single_layer() {
    let ctx = Context::default();
    let _ = frame(&ctx, vec![], |ui| {
        let rect = Rect::from_min_size(pos2(12., 9.), vec2(320., 64.));
        for (alpha, parent) in [(0.5, 1.), (1., 0.5), (0.6, 0.75)] {
            ui.set_opacity(parent);
            for color in [Color32::WHITE, Color32::from_white_alpha(140)] {
                let bar = GlassTopAppBar::new("Title")
                    .band_color(color)
                    .progressive_texture(TextureId::User(23));
                let Shape::Vec(layers) = bar.band(ui, rect, 64., 0.).shape(ui, alpha) else {
                    panic!("expected two progressive layers")
                };
                let [Shape::Mesh(image), Shape::Mesh(mask)] = layers.as_slice() else {
                    panic!("expected texture and scrim")
                };
                assert_eq!(image.vertices.len(), 12);
                for (image, mask) in image.vertices.iter().zip(&mask.vertices) {
                    assert_eq!(image.pos, mask.pos);
                    let source = parent * f32::from(image.color.a()) / 255.;
                    let tint = parent * f32::from(mask.color.a()) / 255.;
                    assert!((source * (1. - tint) + tint - alpha * parent).abs() <= 1. / 255.);
                }
            }
        }
    });
}

#[test]
fn stationary_band_reuses_only_meshes_and_evicted_or_hidden_bands_do_not_capture() {
    use egui::cache::CacheTrait;
    use std::sync::Arc;

    let ctx = Context::default();
    let draw = |opacity, texture| {
        let out = frame(&ctx, vec![], |ui| {
            ui.set_opacity(opacity);
            GlassTopAppBar::new("Title")
                .expandable(false)
                .progressive_texture(texture)
                .progressive_capture(|_, id, _| egui::PaintCallback {
                    rect: Rect::NOTHING,
                    callback: Arc::new(id),
                })
                .show(ui, |_| {}, |_| {});
        });
        let captures = out
            .shapes
            .iter()
            .filter(|s| matches!(s.shape, Shape::Callback(_)))
            .count();
        assert_eq!(captures, usize::from(opacity > 0.));
        out.shapes.into_iter().find_map(|s| {
            let Shape::Vec(layers) = s.shape else {
                return None;
            };
            match layers.into_iter().next()? {
                Shape::Mesh(image) if image.texture_id == texture => Some(image),
                _ => None,
            }
        })
    };
    let texture = TextureId::User(9);
    let first = draw(1., texture).unwrap();
    let second = draw(1., texture).unwrap();
    assert!(Arc::ptr_eq(&first, &second));
    assert!(!Arc::ptr_eq(
        &first,
        &draw(1., TextureId::User(10)).unwrap()
    ));
    assert!(draw(0., texture).is_none());
    ctx.memory_mut(|m| assert_eq!(m.caches.cache::<band::BandCache>().len(), 0));
}

#[test]
fn wrapped_title_taller_than_the_bar_preserves_the_remaining_coverage() {
    let ctx = Context::default();
    let mut height = 0.;
    let out = frame(&ctx, vec![], |ui| {
        let bar = GlassTopAppBar::new("Title")
            .large_title("One\nTwo\nThree\nFour\nFive")
            .collapsed_fraction(0.85)
            .progressive_texture(TextureId::User(37))
            .progressive_capture(|_, _, _| egui::PaintCallback {
                rect: Rect::NOTHING,
                callback: std::sync::Arc::new(()),
            });
        let travel = bar.large(ui, ui.available_width()).unwrap().height();
        height = bar.show(ui, |_| {}, |_| {}).rect.height();
        assert!(travel > height);
    });
    let band = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Callback(callback) => Some(callback.rect),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        band.height(),
        (height + GlassTopAppBar::PROGRESSIVE_BLUR_OVERHANG).round()
    );
}

#[test]
fn capture_precedes_the_measured_progressive_band_and_survives_fade_out() {
    let ctx = Context::default();
    let texture = TextureId::User(58);
    let sample = |floating: bool, progressive: bool, extra: f32| {
        let out = frame(&ctx, vec![], |ui| {
            GlassTopAppBar::new("Title")
                .expandable(false)
                .is_content_scrolled(floating)
                .progressive_texture(texture)
                .progressive_blur(progressive)
                .progressive_capture(|_, texture, start| egui::PaintCallback {
                    rect: Rect::NOTHING,
                    callback: std::sync::Arc::new((texture, start)),
                })
                .show_with_bottom(
                    ui,
                    |_| {},
                    |_| {},
                    |ui| {
                        ui.allocate_space(vec2(350., extra));
                    },
                );
        });
        let mut shapes = out.shapes.iter().map(|s| &s.shape);
        let marker = shapes.find_map(|shape| match shape {
            Shape::Callback(c) => Some(c),
            _ => None,
        })?;
        let (target, start) = marker.callback.downcast_ref::<(TextureId, f32)>().unwrap();
        assert_eq!(*target, texture);
        let Shape::Vec(band) = shapes.next().unwrap() else {
            panic!("missing band after capture")
        };
        let Shape::Mesh(image) = &band[0] else {
            panic!("missing progressive texture")
        };
        assert_eq!(image.texture_id, texture);
        assert_eq!(image.calc_bounds(), marker.rect);
        assert_eq!(marker.rect.height(), 8. + 56. + extra + 18.);
        Some(*start)
    };
    assert_eq!(sample(true, true, 0.), Some(0.));
    assert_eq!(sample(true, true, 60.), Some(60. / 142.));
    assert_eq!(sample(false, true, 40.), Some(40. / 122.));
    for _ in 0..8 {
        sample(false, true, 40.);
    }
    assert_eq!(sample(false, true, 40.), None);
    assert_eq!(sample(true, false, 40.), None);
}

#[test]
fn shared_scroll_state_separates_title_and_material_on_classic_and_glass_bars() {
    use crate::appbar::{TopAppBar, TopAppBarState};
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let _ = frame(&ctx, vec![], |ui| {
        let classic = || TopAppBar::new("Title");
        let glass = || GlassTopAppBar::new("Title").top_inset(0.);
        let travel = classic().title_travel(ui);
        assert!(travel > 0.);
        assert_eq!(glass().title_travel(ui), travel);
        assert_eq!(classic().small().title_travel(ui), 0.);
        assert_eq!(glass().expandable(false).title_travel(ui), 0.);
        for t in [0., 0.25, 0.75, 1.] {
            let state = TopAppBarState::from_scroll_offset(travel, t * travel);
            let bar = glass().scroll_state(&state);
            assert!(!bar.floating(travel, 1.));
            let first = classic().scroll_state(&state).show(ui, |_| {}, |_| {});
            let second = bar.show(ui, |_| {}, |_| {});
            assert!((first.rect.height() - second.rect.height()).abs() < 0.1);
        }
        let mut state = TopAppBarState::from_scroll_offset(travel, travel + 1.);
        assert!(!glass().scroll_state(&state).floating(travel, 1.));
        assert!(glass().scroll_state(&state).floating(travel, 2.));
        state.jump_to(0.);
        state.set_overscroll_offset(-2.);
        assert!(glass().scroll_state(&state).floating(travel, 1.));
        assert_eq!(state.collapsed_fraction(), 0.);
    });
}

#[test]
fn title_travel_is_consumed_before_the_list_raises_the_buttons() {
    for scale in [1., 1.75, 2.] {
        let travel = 42.;
        let edge = travel + 1. / scale;
        for (offset, raised) in [
            (0., false),
            (travel, false),
            (edge, false),
            (edge + 0.1, true),
            (edge, false),
            (0., false),
        ] {
            let bar = GlassTopAppBar::new("Title").scroll_offset(offset);
            assert_eq!(bar.floating(travel, scale), raised);
        }
        for (pixels, raised) in [(-1., false), (-1.1, true), (0., false)] {
            let bar = GlassTopAppBar::new("Title")
                .is_content_scrolled(false)
                .overscroll_offset(pixels / scale);
            assert_eq!(bar.floating(travel, scale), raised);
        }
    }
}

#[test]
fn resize_after_idle_starts_the_alignment_clock_when_the_target_changes() {
    let ctx = Context::default();
    let sample = |t, obstruction| pinned_frame(&ctx, t, obstruction, false).unwrap().0.left();
    let first = sample(0., None);
    sample(0.01, None);
    sample(0.02, None);
    assert_eq!(sample(1., None), first);
    let narrow = Some(254.);
    assert_eq!(sample(12., narrow), first);
    sample(12.01, narrow);
    sample(12.02, narrow);
    let moving = sample(12.07, narrow);
    assert!(moving > 31. + 24. && moving < first);
    assert_eq!(sample(13., narrow), 31. + 24.);
}

#[test]
fn pinned_obstruction_limits_elides_and_restores_the_last_visible_layout() {
    let ctx = Context::default();
    let sample = |t, obstruction| pinned_frame(&ctx, t, obstruction, true);
    let (first, elided) = sample(0., None).unwrap();
    assert!(!elided);
    let edge = 68. + 12. + 48.;
    let (narrow, elided) = sample(0.01, Some(edge)).unwrap();
    assert!(elided);
    assert_eq!(narrow.left(), 31. + 68.);
    assert!(narrow.width() < first.width());
    let hidden = Some(edge - 1.);
    assert_eq!(sample(0.02, hidden).unwrap().0, narrow);
    sample(0.03, hidden);
    sample(0.04, hidden);
    assert!(sample(1., hidden).is_none());
    sample(1.01, None);
    sample(1.02, None);
    sample(1.03, None);
    assert_eq!(sample(2., None).unwrap().0, first);
}

#[test]
fn reduced_motion_keeps_the_pinned_title_at_its_measured_destination() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let sample = |t, obstruction| pinned_frame(&ctx, t, obstruction, false);
    let (centered, _) = sample(0., None).unwrap();
    assert_eq!(sample(0.01, None).unwrap().0, centered);
    assert_eq!(sample(0.02, Some(253.)).unwrap().0.left(), 31. + 24.);
    assert!(sample(0.03, Some(69.)).is_none());
    assert_eq!(sample(0.04, None).unwrap().0, centered);
}

#[test]
fn back_glyphs_mirror_with_the_header_instead_of_the_slot_packing_order() {
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let draw = |rtl| {
        let out = frame(&ctx, vec![], |ui| {
            ui.with_layout(
                Layout::top_down(if rtl { Align::Max } else { Align::Min }),
                |ui| {
                    let back = |ui: &mut Ui| {
                        ui.add(crate::IconButton::symbol(Symbol::Back, "Back"));
                    };
                    // Both slots must share one reading direction even though
                    // each lays out icons from its own edge.
                    crate::TopAppBar::new("").show(ui, back, back);
                    GlassTopAppBar::new("").show(
                        ui,
                        |nav| {
                            nav.icon_button(Symbol::ChevronBackward, "Back");
                        },
                        |actions| {
                            actions.icon_button(Symbol::Search, "Search");
                        },
                    );
                },
            );
        });
        out.shapes
            .into_iter()
            .filter_map(|entry| match entry.shape {
                Shape::Mesh(mesh) if mesh.texture_id != TextureId::default() => {
                    let reversed = mesh.vertices[0].uv.x > mesh.vertices[1].uv.x;
                    Some((mesh.texture_id, reversed, mesh.calc_bounds()))
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let left = draw(false);
    let right = draw(true);
    assert_eq!((left.len(), right.len()), (4, 4));
    for (index, ((a, normal, first), (b, mirrored, second))) in
        left.into_iter().zip(right).enumerate()
    {
        assert_eq!(a, b);
        assert!(!normal);
        assert_eq!(mirrored, index != 3);
        assert_eq!(first.left() + second.right(), 400.);
    }
}

#[test]
fn rtl_mirrors_control_hits_and_reserves_the_logical_start_for_titles() {
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let draw = |events| {
        let mut clicked = [false; 3];
        let out = frame(&ctx, events, |ui| {
            ui.with_layout(Layout::top_down(Align::Max), |ui| {
                let [nav, more, search] = &mut clicked;
                GlassTopAppBar::new("Title")
                    .subtitle("Hint")
                    .expandable(false)
                    .center_obstruction_start(200.)
                    .show_with_bottom(
                        ui,
                        |slot| {
                            let button = slot.icon_button(Symbol::ChevronBackward, "Back");
                            assert_eq!(button.rect.center(), pos2(366., 34.));
                            *nav = button.clicked();
                        },
                        |slot| {
                            let a = slot.icon_button(Symbol::More, "More");
                            let b = slot.icon_button(Symbol::Search, "Search");
                            assert_eq!(a.rect.center(), pos2(34., 34.));
                            assert_eq!(b.rect.center(), pos2(86., 34.));
                            *more = a.clicked();
                            *search = b.clicked();
                        },
                        |ui| {
                            assert!(ui.layout().prefer_right_to_left());
                            assert_eq!(ui.allocate_space(vec2(24., 16.)).1.right(), 400.);
                        },
                    );
            });
        });
        let mut lines = 0;
        for command in out.shapes {
            if let Shape::Text(text) = command.shape {
                let rect = text.galley.rect.translate(text.pos.to_vec2());
                assert!((rect.right() - 332.).abs() < 0.1);
                assert!(rect.left() >= 212.);
                lines += 1;
            }
        }
        assert_eq!(lines, 2);
        clicked
    };
    draw(vec![]);
    for (index, x) in [366., 34., 86.].into_iter().enumerate() {
        let pos = pos2(x, 34.);
        let button = |pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        draw(vec![Event::PointerMoved(pos), button(true)]);
        assert_eq!(
            draw(vec![button(false)]),
            std::array::from_fn::<_, 3, _>(|i| i == index)
        );
    }
}

#[test]
fn collapsed_glass_actions_never_steal_a_back_press_or_keyboard_focus() {
    for rtl in [false, true] {
        for nested in [false, true] {
            let ctx = Context::default();
            ctx.style_mut(|s| s.animation_time = 0.);
            let draw = |width, events| {
                let mut responses = [None, None, None];
                let _ = ctx.run(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 240.))),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                            ui.with_layout(
                                Layout::top_down(if rtl { Align::Max } else { Align::Min }),
                                |ui| {
                                    let [back, more, search] = &mut responses;
                                    let button =
                                        |slot: &mut GlassTopAppBarSlot,
                                         icon: Symbol,
                                         label: &str| {
                                            if nested {
                                                slot.add(crate::material::GlassIconButton::new(
                                                    icon, label,
                                                ))
                                            } else {
                                                slot.icon_button(icon, label)
                                            }
                                        };
                                    GlassTopAppBar::new("Title").expandable(false).show(
                                        ui,
                                        |nav| {
                                            *back =
                                                Some(button(nav, Symbol::ChevronBackward, "Back"))
                                        },
                                        |actions| {
                                            *more = Some(button(actions, Symbol::More, "More"));
                                            *search =
                                                Some(button(actions, Symbol::Search, "Search"));
                                        },
                                    );
                                },
                            );
                        });
                    },
                );
                responses.map(Option::unwrap)
            };
            let click = |width, pos| {
                let event = |pressed| Event::PointerButton {
                    pos,
                    pressed,
                    button: PointerButton::Primary,
                    modifiers: Modifiers::NONE,
                };
                draw(width, vec![Event::PointerMoved(pos), event(true)]);
                draw(width, vec![event(false)]).map(|hit| hit.clicked())
            };
            // The second action starts inside Back once the inter-button
            // spacing exhausts the remainder of the row.
            let [back, more, hidden] = draw(116., vec![]);
            let at = hidden.rect.center();
            assert!(back.rect.contains(at));
            assert_eq!(click(116., at), [true, false, false]);
            assert_eq!(click(116., more.rect.center()), [false, true, false]);
            // A single point remains, too small to paint the icon.
            let [_, _, visible] = draw(240., vec![]);
            visible.request_focus();
            let [_, _, tiny] = draw(
                121.,
                vec![Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
            );
            assert_eq!(tiny.rect.width(), 1.);
            assert!(!tiny.has_focus() && !tiny.clicked());
            assert!(!tiny.sense.is_focusable() && !tiny.sense.senses_click());
            let [_, _, restored] = draw(240., vec![]);
            assert_eq!(tiny.id, restored.id);
            assert_eq!(click(240., restored.rect.center()), [false, false, true]);
        }
    }
}

fn tab_press() -> Event {
    Event::Key {
        key: egui::Key::Tab,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn screen_reader_announces_the_active_title_and_subtitle_once() {
    for glass in [false, true] {
        for (fraction, expandable, expected) in [
            (0., true, "Full, Hint"),
            (0.32, true, "Full, Hint"),
            (1. / 3., true, "Short, Hint"),
            (1., true, "Short, Hint"),
            (0., false, "Short, Hint"),
        ] {
            let ctx = Context::default();
            ctx.options_mut(|o| o.screen_reader = true);
            let out = frame(&ctx, vec![tab_press()], |ui| {
                if glass {
                    GlassTopAppBar::new("Short")
                        .large_title("Full")
                        .subtitle("Hint")
                        .expandable(expandable)
                        .collapsed_fraction(fraction)
                        .show(ui, |_| {}, |_| {});
                } else {
                    crate::TopAppBar::new("Short")
                        .large_title("Full")
                        .subtitle("Hint")
                        .expandable(expandable)
                        .collapsed_fraction(fraction)
                        .show(ui, |_| {}, |_| {});
                }
            });
            let labels: Vec<_> = out
                .platform_output
                .events
                .iter()
                .map(|e| e.widget_info())
                .filter(|info| info.typ == WidgetType::Label)
                .filter_map(|info| info.label.as_deref())
                .collect();
            assert_eq!(labels, [expected]);
        }
    }
}

#[test]
fn transparent_title_skips_focus_but_keeps_back_and_the_pointer_barrier() {
    let ctx = Context::default();
    ctx.options_mut(|o| o.screen_reader = true);
    let draw = |alpha, events| {
        let mut result = None;
        let out = frame(&ctx, events, |ui| {
            let mut back = None;
            let header = GlassTopAppBar::new("Settings")
                .subtitle("Version")
                .expandable(false)
                .title_alpha(alpha)
                .show(ui, |slot| back = Some(slot.button("Back")), |_| {});
            result = Some((header, back.unwrap()));
        });
        let (header, back) = result.unwrap();
        if alpha == 0. {
            assert!(
                !out.platform_output
                    .events
                    .iter()
                    .any(|e| e.widget_info().typ == WidgetType::Label)
            );
        }
        (header, back)
    };
    let (hidden, back) = draw(0., vec![tab_press()]);
    assert!(back.has_focus());
    assert!(hidden.sense.senses_click() && !hidden.sense.is_focusable());
    let pos = hidden.rect.center();
    let pointer = |pressed| Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    };
    let _ = draw(0., vec![Event::PointerMoved(pos), pointer(true)]);
    assert!(draw(0., vec![pointer(false)]).0.clicked());
    let (shown, _) = draw(1., vec![]);
    assert!(shown.sense.is_focusable());
    shown.request_focus();
    let (hidden, _) = draw(0., vec![]);
    assert_eq!(hidden.id, shown.id);
    assert!(!hidden.has_focus());
}

#[test]
fn tab_reaches_the_first_custom_control_before_and_after_title_collapse() {
    for variant in 0..3 {
        let ctx = Context::default();
        let draw = |key: Option<egui::Key>, fraction| {
            let mut result = None;
            let events = key
                .into_iter()
                .map(|key| Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                })
                .collect();
            let _ = frame(&ctx, events, |ui| {
                let mut back = None;
                let mut nav = |slot: &mut Ui| back = Some(slot.button("Back"));
                let bar = crate::TopAppBar::new("Page").collapsed_fraction(fraction);
                let header = match variant {
                    0 => bar.show(ui, nav, |_| {}),
                    1 => bar.small().show(ui, nav, |_| {}),
                    _ => GlassTopAppBar::new("Page")
                        .collapsed_fraction(fraction)
                        .show(ui, |slot| nav(slot), |_| {}),
                };
                result = Some((header, back.unwrap()));
            });
            result.unwrap()
        };
        let (header, back) = draw(Some(egui::Key::Tab), 0.);
        assert!(back.has_focus());
        assert!(header.sense.senses_click() && !header.sense.is_focusable());
        let (header, back) = draw(Some(egui::Key::Enter), 1.);
        assert!(back.clicked() && !header.clicked());

        ctx.options_mut(|opts| opts.screen_reader = true);
        let (header, _) = draw(None, 1.);
        assert!(header.sense.is_focusable());
    }
}

#[test]
fn arrows_skip_a_disabled_inner_action_even_after_it_was_focusable() {
    let key = |key| {
        vec![Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]
    };
    for rtl in [false, true] {
        for variant in 0..3 {
            let ctx = Context::default();
            let draw = |enabled: bool, events| {
                let mut responses = [None, None, None];
                let _ = frame(&ctx, events, |ui| {
                    let mut header = ui.new_child(
                        UiBuilder::new()
                            .max_rect(Rect::from_min_size(Pos2::ZERO, vec2(180., 180.)))
                            .layout(Layout::top_down(if rtl { Align::Max } else { Align::Min })),
                    );
                    let [back, more, search] = &mut responses;
                    GlassTopAppBar::new("Title").expandable(false).show(
                        &mut header,
                        |nav| *back = Some(nav.icon_button(Symbol::ChevronBackward, "Back")),
                        |actions| {
                            *more = Some(actions.icon_button(Symbol::More, "More"));
                            if !enabled {
                                actions.disable();
                            }
                            *search = Some(match variant {
                                0 => actions.icon_button(Symbol::Search, "Search"),
                                1 => actions.add(crate::material::GlassIconButton::custom(
                                    "Search",
                                    |_| {},
                                )),
                                _ => actions.add(crate::IconButton::new("?", "Search")),
                            });
                        },
                    );
                });
                responses.map(Option::unwrap)
            };
            // Search is between Back and More. Seed the directional cache,
            // then disable Search for just the frame that moves focus.
            let [back, _, search] = draw(true, vec![]);
            assert!(search.sense.is_focusable());
            back.request_focus();
            let arrow = if rtl {
                egui::Key::ArrowLeft
            } else {
                egui::Key::ArrowRight
            };
            let [_, more, disabled] = draw(false, key(arrow));
            assert_eq!(search.id, disabled.id);
            assert!(!disabled.enabled() && !disabled.has_focus());
            assert!(more.has_focus());
            let restored = draw(true, key(egui::Key::Enter));
            assert_eq!(restored.map(|r| r.clicked()), [false, true, false]);
        }
    }
}

#[test]
fn rtl_expanded_title_aligns_each_line_to_the_right_and_compact_stays_centered() {
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    for collapsed in [false, true] {
        let out = frame(&ctx, vec![], |ui| {
            ui.with_layout(Layout::top_down(Align::Max), |ui| {
                GlassTopAppBar::new("Title")
                    .large_title("First line\nLast")
                    .collapsed_fraction(f32::from(collapsed))
                    .show(ui, |_| {}, |_| {});
            });
        });
        let text = out
            .shapes
            .iter()
            .find_map(|command| match &command.shape {
                Shape::Text(text) => Some(text),
                _ => None,
            })
            .expect("visible title");
        let bounds = text.galley.rect.translate(text.pos.to_vec2());
        if collapsed {
            assert!((bounds.center().x - 200.).abs() < 0.1);
        } else {
            assert_eq!(text.galley.job.halign, Align::Max);
            assert_eq!(text.galley.rows.len(), 2);
            assert!((bounds.right() - 374.).abs() < 0.1);
        }
    }
}

#[test]
fn measured_header_reserves_only_visible_title_and_bottom_slot() {
    let ctx = Context::default();
    let _ = frame(&ctx, vec![], |ui| {
        let header = || {
            GlassTopAppBar::new("Settings")
                .large_title("Account settings")
                .subtitle("Profile")
        };
        let expanded = header().expanded_height(ui);
        let compact = 8. + 52. + 8.;
        assert!(expanded > compact);
        for f in [0., 0.5, 1.] {
            let mut bottom = Rect::NOTHING;
            let r = header().collapsed_fraction(f).show_with_bottom(
                ui,
                |_| {},
                |_| {},
                |ui| {
                    bottom = ui.allocate_exact_size(vec2(400., 44.), Sense::hover()).0;
                },
            );
            let visible = egui::lerp(expanded..=compact, f);
            assert!((r.rect.height() - visible - 44.).abs() < 0.1);
            assert!((bottom.top() - r.rect.top() - visible).abs() < 0.1);
        }
        let pinned = header().expandable(false).show(ui, |_| {}, |_| {});
        assert_eq!(pinned.rect.height(), compact);
    });
}

#[test]
fn explicit_overlap_and_short_page_overscroll_control_button_material() {
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let id = TextureId::User(76);
    let drawn = |overlap, displacement| {
        let output = frame(&ctx, vec![], |ui| {
            GlassTopAppBar::new("Page")
                .backdrop_texture(id)
                .scroll_offset(0.)
                .is_content_scrolled(overlap)
                .overscroll_offset(displacement)
                .show(
                    ui,
                    |nav| {
                        nav.icon_button(Symbol::ChevronBackward, "Back");
                    },
                    |_| {},
                );
        });
        ctx.tessellate(output.shapes, output.pixels_per_point)
            .iter()
            .any(|job| matches!(&job.primitive, Primitive::Mesh(mesh) if mesh.texture_id == id))
    };
    assert!(!drawn(false, 0.));
    assert!(drawn(true, 0.));
    assert!(!drawn(false, 30.));
    assert!(!drawn(false, -1.));
    assert!(drawn(false, -48.));
    assert!(!drawn(false, 0.));
}

#[test]
fn nested_controls_inherit_material_only_inside_the_three_header_slots() {
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let glass = TextureId::User(149);
    for raised in [false, true, false] {
        let output = frame(&ctx, vec![], |ui| {
            let icon = |child: &mut Ui| {
                let material = crate::sheets::header_material(child).unwrap();
                assert_eq!(material.backdrop, Some(glass));
                assert_eq!(material.alpha, if raised { 0.6 } else { 0. });
                child.add(crate::material::GlassIconButton::new(
                    Symbol::Search,
                    "Search",
                ));
            };
            GlassTopAppBar::new("Header")
                .is_content_scrolled(raised)
                .backdrop_texture(glass)
                .progressive_texture(TextureId::User(150))
                .background_alpha(0.)
                .surface_alpha(0.6)
                .show_with_bottom(ui, |slot| icon(slot), |slot| icon(slot), icon);
            assert!(crate::sheets::header_material(ui).is_none());
        });
        let has_glass = ctx
            .tessellate(output.shapes, output.pixels_per_point)
            .iter()
            .any(|job| matches!(&job.primitive, Primitive::Mesh(mesh) if mesh.texture_id == glass));
        assert_eq!(has_glass, raised);
    }
}

#[test]
fn progressive_band_includes_tabs_and_overhang_and_precedes_buttons() {
    let ctx = Context::default();
    let texture = TextureId::User(42);
    let glass = TextureId::User(43);
    let output = frame(&ctx, vec![], |ui| {
        GlassTopAppBar::new("Glass")
            .backdrop_texture(glass)
            .progressive_texture(texture)
            .scroll_offset(120.)
            .show_with_bottom(
                ui,
                |_| {},
                |actions| {
                    let more = actions.icon_button(Symbol::More, "More");
                    let search = actions.icon_button(Symbol::Search, "Search");
                    assert_eq!(more.rect.center(), pos2(366., 34.));
                    assert_eq!(search.rect.center(), pos2(314., 34.));
                },
                |ui| {
                    ui.allocate_space(vec2(400., 140.));
                },
            );
    });
    let jobs = ctx.tessellate(output.shapes, output.pixels_per_point);
    let mut layers = jobs.iter().filter_map(|job| match &job.primitive {
        Primitive::Mesh(mesh) if matches!(mesh.texture_id, TextureId::User(_)) => Some(mesh),
        _ => None,
    });
    let band = layers.next().expect("progressive band");
    assert_eq!(band.texture_id, texture);
    assert_eq!(band.calc_bounds().bottom(), 8. + 56. + 140. + 18.);
    assert_eq!(layers.next().expect("button surface").texture_id, glass);
    for vertex in &band.vertices {
        assert!((vertex.uv.to_vec2() * vec2(400., 640.) - vertex.pos.to_vec2()).length() < 0.001);
    }
}

#[test]
fn replacing_and_restoring_a_held_button_cancels_its_click_only() {
    for motion in [0., 0.2] {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = motion);
        let draw = |alternate, x, pressed: Option<bool>| {
            let pos = pos2(x, 34.);
            let mut events = vec![Event::PointerMoved(pos)];
            if let Some(pressed) = pressed {
                events.push(Event::PointerButton {
                    pos,
                    pressed,
                    button: PointerButton::Primary,
                    modifiers: Modifiers::NONE,
                });
            }
            let (mut back, mut close, mut more) = (false, false, false);
            let _ = frame(&ctx, events, |ui| {
                let under = ui.interact(ui.max_rect(), Id::new("under"), Sense::click());
                GlassTopAppBar::new("Title")
                    .expandable(false)
                    .show_alternate_buttons(alternate)
                    .alternate_navigation_icon(|slot| {
                        close = slot.icon_button(Symbol::Close, "Close").clicked();
                    })
                    .show(
                        ui,
                        |slot| {
                            back = slot.icon_button(Symbol::ChevronBackward, "Back").clicked();
                        },
                        |slot| {
                            more = slot.icon_button(Symbol::More, "More").clicked();
                        },
                    );
                assert!(!under.clicked());
            });
            (back, close, more)
        };
        let none = (false, false, false);
        draw(false, 34., None);
        draw(false, 34., Some(true));
        draw(true, 34., None);
        draw(false, 34., None);
        assert_eq!(draw(false, 34., Some(false)), none);
        draw(false, 34., None);
        draw(false, 34., Some(true));
        assert_eq!(draw(false, 34., Some(false)), (true, false, false));
        draw(true, 366., None);
        draw(true, 366., Some(true));
        assert_eq!(draw(true, 366., Some(false)), (false, false, true));
        draw(true, 200., Some(true));
        assert_eq!(draw(true, 200., Some(false)), none);
    }
}

#[test]
fn progressive_mask_uses_the_page_surface_and_preserves_a_custom_band() {
    let ctx = Context::default();
    for palette in [Palette::LIGHT, Palette::DARK] {
        palette.apply(&ctx);
        for supplied in [None, Some(Color32::from_rgb(30, 120, 248))] {
            let _ = frame(&ctx, vec![], |ui| {
                let mut bar = GlassTopAppBar::new("Title").progressive_texture(TextureId::User(7));
                if let Some(color) = supplied {
                    bar = bar.band_color(color);
                }
                let rect = Rect::from_min_size(Pos2::ZERO, vec2(400., 56.));
                let Shape::Vec(shapes) = bar.band(ui, rect, 56., 0.).shape(ui, 1.) else {
                    panic!("missing band")
                };
                let Shape::Mesh(mask) = &shapes[1] else {
                    panic!("missing mask")
                };
                let tint = supplied.unwrap_or(palette.page_surface);
                assert_eq!(mask.vertices[0].color, tint.gamma_multiply(0.56));
                assert_eq!(mask.vertices[4].color, tint.gamma_multiply(0.34));
                assert_eq!(mask.vertices.last().unwrap().color, Color32::TRANSPARENT);
            });
        }
    }
}
