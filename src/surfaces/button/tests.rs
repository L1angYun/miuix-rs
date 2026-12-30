// SPDX-License-Identifier: GPL-3.0-only
// Physical paint bounds shared by Button and TabRow.
use super::*;
use crate::typography::{FontWeight, set_platform_metrics};
use egui::{CentralPanel, Context, Event, Frame, FullOutput, Pos2, RawInput, ViewportId};

const SCALE: f32 = 1.75;

fn desktop() -> Context {
    let ctx = Context::default();
    Palette::LIGHT.apply(&ctx);
    let mut fonts = egui::FontDefinitions::default();
    let stack = fonts.families[&egui::FontFamily::Proportional].clone();
    fonts.families.insert(FontWeight::Normal.family(), stack);
    ctx.set_fonts(fonts);
    set_platform_metrics(&ctx, true);
    ctx
}

fn draw(ctx: &Context, time: f64, show: impl FnMut(&mut Ui)) -> FullOutput {
    draw_at_scale(ctx, time, SCALE, show)
}

fn draw_at_scale(
    ctx: &Context,
    time: f64,
    scale: f32,
    mut show: impl FnMut(&mut Ui),
) -> FullOutput {
    let mut input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 400.))),
        time: Some(time),
        ..Default::default()
    };
    input
        .viewports
        .get_mut(&ViewportId::ROOT)
        .unwrap()
        .native_pixels_per_point = Some(scale);
    ctx.run(input, |ctx| {
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            assert!(uses_platform_metrics(ui));
            ui.add_space(0.25);
            show(ui);
        });
    })
}

fn fill(output: &FullOutput, color: Color32) -> Rect {
    output
        .shapes
        .iter()
        .find_map(|entry| match &entry.shape {
            Shape::Path(path) if path.fill == color => Some(Rect::from_points(&path.points)),
            _ => None,
        })
        .expect("missing surface")
}

#[test]
fn desktop_button_fills_snap_independently_of_enabled_state_and_hit_box() {
    let mut hits = [Rect::NOTHING; 2];
    let out = draw(&desktop(), 0., |ui| {
        for (hit, enabled) in hits.iter_mut().zip([true, false]) {
            let button = Button::new("OK").primary().width(111.25);
            let response = ui.add_enabled(enabled, button);
            assert_eq!(response.enabled(), enabled);
            *hit = response.rect;
        }
    });
    let palette = Palette::LIGHT;
    for (hit, ink) in hits
        .into_iter()
        .zip([palette.primary, palette.disabled_primary])
    {
        let expected = hit.round_to_pixels(SCALE);
        assert_ne!(hit, expected);
        assert_eq!(fill(&out, ink), expected);
    }
}

#[test]
fn plain_tab_outline_is_one_dp_inside_the_aligned_bounds() {
    assert_plain_tab_outline(true, SCALE, 1., 6.6);
}

#[test]
fn circular_plain_tab_outline_rounds_up_in_physical_pixels() {
    // 1.25 distinguishes ceil from nearest-pixel rounding.
    for scale in [1.25, SCALE, 2.] {
        assert_plain_tab_outline(false, scale, 2. / scale, 6.);
    }
}

fn assert_plain_tab_outline(smooth: bool, scale: f32, width: f32, span: f32) {
    let ctx = desktop();
    ctx.tessellation_options_mut(|o| o.feathering = false);
    let mut hit = Rect::NOTHING;
    let out = draw_at_scale(&ctx, 0., scale, |ui| {
        let mut selected = 0;
        let row = TabRow::new(&mut selected, &["First", "Second"])
            .width(304.)
            .item_spacing(8.)
            .height(18.)
            .corner_radius(6.)
            .plain();
        hit = Squircle::new(smooth).scope(ui, |ui| ui.add(row).rect).inner;
    });
    let stroke = out
        .shapes
        .iter()
        .find_map(|entry| match &entry.shape {
            Shape::Mesh(mesh) => Some(mesh),
            _ => None,
        })
        .expect("missing 1dp border");
    // With feathering disabled the two rings are the actual paint edges.
    let (outer, inner) = stroke.vertices.split_at(stroke.vertices.len() / 2);
    for (ring, inset) in [(outer, 0.), (inner, width)] {
        let mut bounds = Rect::NOTHING;
        for v in ring {
            bounds.extend_with(v.pos);
        }
        let expected = hit.round_to_pixels(scale).shrink(inset);
        assert!((bounds.top() - expected.top()).abs() < 1e-4);
        assert!((bounds.bottom() - expected.bottom()).abs() < 1e-4);
        assert!((bounds.right() - expected.right()).abs() < 1e-4);
    }
    assert!((outer[0].pos.x - stroke.calc_bounds().left() - span).abs() < 1e-4);
}

#[test]
fn circular_plain_tab_outline_fills_a_one_pixel_high_tab() {
    let mut ink = Color32::TRANSPARENT;
    let out = draw(&desktop(), 0., |ui| {
        ink = Colors::of(ui).outline;
        Squircle::new(false).scope(ui, |ui| {
            let mut selected = 0;
            ui.add(
                TabRow::new(&mut selected, &["A", "B"])
                    .plain()
                    .width(304.)
                    .height(1. / SCALE),
            );
        });
    });
    let border = fill(&out, ink);
    assert!((border.height() * SCALE - 1.).abs() < 1e-4);
    assert!(border.left() > 150.);
}

#[test]
fn contour_indicator_keeps_fractional_travel_between_aligned_tabs() {
    let ctx = desktop();
    let frame = |time, mut selected| {
        let mut ink = Color32::TRANSPARENT;
        let out = draw(&ctx, time, |ui| {
            ink = Colors::of(ui).surface_container;
            ui.add(TabRow::new(&mut selected, &["First", "Second"]).width(300.));
        });
        fill(&out, ink).left() * SCALE
    };
    let start = frame(0., 0);
    frame(1., 1);
    let quarter = frame(1.05, 1);
    let end = frame(1.3, 1);
    assert!((quarter - quarter.round()).abs() > 0.1);
    assert!((quarter - egui::lerp(start..=end, 0.25)).abs() < 1e-3);
}

#[test]
fn compact_and_subpixel_surfaces_keep_their_geometry() {
    let row = Rect::from_min_size(egui::pos2(0.25, 1.), vec2(130., 46.5));
    assert_eq!(surface_bounds(row, SCALE, false), row);
    let tiny = Rect::from_min_size(Pos2::ZERO, vec2(0.125, 42.));
    assert_eq!(surface_bounds(tiny, SCALE, true), tiny);
}

#[test]
fn disabled_primary_uses_the_button_role_in_both_disabled_scopes() {
    let ctx = desktop();
    let mut colors = Colors::fixed(false);
    colors.disabled_primary = Color32::GREEN;
    colors.disabled_primary_button = Color32::RED;
    colors.disabled_on_primary_button = Color32::BLUE;
    colors.apply(&ctx);
    for (time, outer) in [(0., false), (0.1, true)] {
        let mut rect = Rect::NOTHING;
        let output = draw(&ctx, time, |ui| {
            let r = ui.add_enabled(!outer, Button::new("Save").primary().enabled(outer));
            assert!(!r.enabled());
            rect = r.rect;
        });
        assert_eq!(fill(&output, Color32::RED), rect.round_to_pixels(SCALE));
        assert!(output.shapes.iter().any(|s| matches!(&s.shape, Shape::Text(t)
            if t.galley.text() == "Save" && t.galley.job.sections[0].format.color == Color32::BLUE)));
    }
}

fn frame<T>(
    ctx: &Context,
    time: f64,
    events: Vec<Event>,
    mut show: impl FnMut(&mut Ui) -> T,
) -> (T, FullOutput) {
    let mut result = None;
    let output = ctx.run(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(360., 360.))),
            time: Some(time),
            events,
            ..Default::default()
        },
        |ctx| {
            result = Some(
                CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, &mut show)
                    .inner,
            );
        },
    );
    (result.unwrap(), output)
}

#[test]
fn custom_rows_mirror_padding_and_keep_their_measurement_when_disabled() {
    let colors = ButtonColors {
        color: Color32::RED,
        content_color: Color32::WHITE,
        disabled_color: Color32::GREEN,
        disabled_content_color: Color32::BLUE,
    };
    for rtl in [false, true] {
        let ctx = Context::default();
        Palette::LIGHT.apply(&ctx);
        let mut id = None;
        for (time, enabled) in [(0., true), (0.1, false), (0.2, true)] {
            let (row, output) = frame(&ctx, time, vec![], |ui| {
                ui.with_layout(
                    Layout::top_down(if rtl { Align::Max } else { Align::Min }),
                    |ui| {
                        Button::new("Go")
                            .primary()
                            .colors(colors)
                            .enabled(enabled)
                            .min_width(100.)
                            .min_height(34.)
                            .corner_radius(0.)
                            .inside_margin(Margin {
                                left: 14,
                                right: 2,
                                top: 3,
                                bottom: 7,
                            })
                            .show(ui, |ui| {
                                assert_eq!(ui.is_enabled(), enabled);
                                assert_eq!(
                                    crate::text::content_color(ui),
                                    if enabled {
                                        colors.content_color
                                    } else {
                                        colors.disabled_content_color
                                    }
                                );
                                ui.allocate_exact_size(vec2(24., 24.), Sense::hover()).0
                            })
                    },
                )
                .inner
            });
            let r = row.response;
            assert_eq!(r.enabled(), enabled);
            assert_eq!(r.rect.size(), vec2(100., 34.));
            assert_eq!(
                row.inner.center() - r.rect.center(),
                vec2(if rtl { -6. } else { 6. }, -2.)
            );
            let bg = if enabled {
                colors.color
            } else {
                colors.disabled_color
            };
            assert!(
                output
                    .shapes
                    .iter()
                    .any(|s| matches!(&s.shape, Shape::Path(p)
                if p.fill == bg && p.points.len() == 4 && Rect::from_points(&p.points) == r.rect))
            );
            if let Some(previous) = id.replace(r.id) {
                assert_eq!(r.id, previous);
                assert_eq!(output.platform_output.num_completed_passes, 1);
            }
        }
    }
}

#[test]
fn compact_text_can_shrink_below_default_minima_and_fixed_width_wins() {
    frame(&Context::default(), 0., vec![], |ui| {
        let button = || Button::new("X").min_height(0.).inside_margin(Vec2::ZERO);
        let small = ui.add(button().min_width(0.));
        assert_eq!(small.rect.height(), 20.5);
        assert!(small.rect.width() < 58.);
        assert_eq!(
            ui.add(button().min_width(128.).width(80.)).rect.width(),
            80.
        );
    });
}

fn press(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn completed_tap_holds_indication_for_200_ms_unless_suppressed() {
    for indicate in [true, false] {
        let ctx = Context::default();
        Palette::DARK.apply(&ctx);
        ctx.style_mut(|s| s.animation_time = 0.);
        let draw = |t, events| {
            frame(&ctx, t, events, |ui| {
                ui.add(Button::new("Tap").show_indication(indicate))
            })
        };
        let p = draw(0., vec![]).0.rect.center();
        draw(0.1, vec![Event::PointerMoved(p), press(p, true)]);
        assert!(draw(0.2, vec![press(p, false)]).0.clicked());
        let ink = Palette::DARK.on_background.gamma_multiply(36. / 255.);
        let held = |o: &FullOutput| {
            o.shapes
                .iter()
                .any(|s| matches!(&s.shape, Shape::Path(path) if path.fill == ink))
        };
        assert_eq!(
            held(&draw(0.39, vec![Event::PointerMoved(egui::pos2(300., 300.))]).1),
            indicate
        );
        assert!(!held(&draw(0.41, vec![]).1));
    }
}

#[test]
fn custom_indication_follows_hover_focus_and_release_on_both_button_paths_and_surface() {
    fn contains(shape: &Shape, ink: Color32) -> bool {
        match shape {
            Shape::Vec(layers) => layers.iter().any(|s| contains(s, ink)),
            Shape::Path(path) => path.fill == ink,
            Shape::Rect(rect) => rect.fill == ink,
            _ => false,
        }
    }
    let style = crate::MiuixIndication {
        color: Color32::RED,
        press_alpha: 0.5,
        hover_alpha: 0.125,
        focus_alpha: 0.25,
    };
    let tinted = |out: &FullOutput, alpha| {
        let ink = style.color.gamma_multiply(alpha);
        out.shapes.iter().any(|s| contains(&s.shape, ink))
    };
    for target in ["label", "row", "surface"] {
        let ctx = Context::default();
        Palette::LIGHT.apply(&ctx);
        ctx.style_mut(|s| s.animation_time = 0.);
        let draw = |time, events, show, enabled| {
            frame(&ctx, time, events, |ui| {
                if target == "surface" {
                    return crate::Surface::new()
                        .clickable(true)
                        .enabled(enabled)
                        .indication_style(style)
                        .show_indication(show)
                        .show(ui, |ui| ui.allocate_space(vec2(96., 48.)))
                        .response;
                }
                let button = Button::new("Tap")
                    .width(96.)
                    .enabled(enabled)
                    .indication(show)
                    .indication_style(style);
                if target == "row" {
                    button
                        .show(ui, |ui| ui.allocate_space(vec2(20., 16.)))
                        .response
                } else {
                    ui.add(button)
                }
            })
        };
        let p = draw(0., vec![], true, true).0.rect.center();
        let (hit, hover) = draw(0.1, vec![Event::PointerMoved(p)], true, true);
        assert!(tinted(&hover, 0.125), "{target}");
        hit.request_focus();
        let (focused, both) = draw(0.11, vec![], true, true);
        assert!(tinted(&both, 0.375), "{target}");
        focused.surrender_focus();
        draw(0.2, vec![press(p, true)], true, true);
        assert!(draw(0.25, vec![press(p, false)], true, true).0.clicked());
        assert!(
            tinted(&draw(0.4, vec![Event::PointerGone], true, true).1, 0.5),
            "{target}"
        );
        assert!(!tinted(&draw(0.46, vec![], true, true).1, 0.5), "{target}");
        let (_, hidden) = draw(0.5, vec![Event::PointerMoved(p)], false, true);
        assert!(!tinted(&hidden, 0.125), "{target}");
        draw(0.55, vec![press(p, true)], false, true);
        assert!(draw(0.6, vec![press(p, false)], false, true).0.clicked());
        let (disabled, out) = draw(0.7, vec![], true, false);
        assert!(!disabled.enabled() && !tinted(&out, 0.125), "{target}");
    }
}

#[test]
fn surface_indication_uses_the_current_style_during_a_hold_and_can_revert_to_theme() {
    let ctx = Context::default();
    Palette::DARK.apply(&ctx);
    ctx.style_mut(|s| s.animation_time = 0.);
    let draw = |time, style, clickable, show| {
        let (_, output) = frame(&ctx, time, vec![], |ui| {
            crate::Surface::new()
                .clickable(clickable)
                .hold_down(true)
                .indication(show)
                .indication_style(crate::MiuixIndication::default())
                .indication_style(style)
                .show(ui, |ui| ui.allocate_space(vec2(96., 48.)))
        });
        output.shapes.iter().find_map(|s| match &s.shape {
            Shape::Vec(layers) => match layers.as_slice() {
                [_, Shape::Path(tint)] => Some(tint.fill),
                _ => None,
            },
            _ => None,
        })
    };
    let red = Some(crate::MiuixIndication {
        color: Color32::RED,
        press_alpha: 1.,
        ..Default::default()
    });
    assert_eq!(
        draw(0., red, true, true),
        Some(Color32::RED.gamma_multiply(20. / 255.))
    );
    assert_eq!(
        draw(0.1, None, true, true),
        Some(Palette::DARK.on_background.gamma_multiply(20. / 255.))
    );
    assert_eq!(draw(0.2, red, false, true), None);
    assert_eq!(draw(0.3, red, true, false), None);
}

#[test]
fn cancelled_and_interrupted_presses_do_not_activate_the_next_frame() {
    for cancel in [false, true] {
        let ctx = Context::default();
        let draw = |t, events, enabled| {
            frame(&ctx, t, events, |ui| {
                ui.add(Button::new("Tap").enabled(enabled))
            })
            .0
        };
        let p = draw(0., vec![], true).rect.center();
        draw(0.01, vec![Event::PointerMoved(p), press(p, true)], true);
        if cancel {
            draw(
                0.02,
                vec![Event::Touch {
                    device_id: egui::TouchDeviceId(1),
                    id: egui::TouchId(1),
                    phase: egui::TouchPhase::Cancel,
                    pos: p,
                    force: None,
                }],
                true,
            );
        } else {
            assert!(!draw(0.02, vec![], false).enabled());
        }
        assert!(!draw(0.03, vec![press(p, false)], true).clicked());
        assert!(draw(0.04, vec![press(p, true), press(p, false)], true).clicked());
    }
}
