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
        for frame in [3, 5, 60] {
            let elapsed = (frame as f32 - 2.) / 60.;
            let t = std::f32::consts::TAU * elapsed / 0.35;
            let progress = 1. - (1. + t) * (-t).exp();
            let left = egui::lerp(start..=centered, progress).round();
            assert_eq!(sample(frame).left(), left);
        }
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
            let Shape::Mesh(plain) = bar().progressive_blur(true).band(ui, rect, 64., 0., 1.)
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
                let Shape::Vec(layers) = header.band(ui, rect, 64., 0., 1.) else {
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
                        close = slot.icon_button(Symbol::Close1, "Close").clicked();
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
                let Shape::Vec(shapes) = bar.band(ui, rect, 56., 0., 1.) else {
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
