// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::emath::GuiRounding;
use egui::{
    CentralPanel, Context, Event, Frame, FullOutput, PointerButton, Pos2, RawInput,
    output::OutputEvent,
};
use std::cell::Cell;

fn frame(
    ctx: &Context,
    density: f32,
    events: Vec<Event>,
    mut show: impl FnMut(&mut Ui),
) -> FullOutput {
    let mut input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(360., 200.))),
        events,
        ..Default::default()
    };
    input
        .viewports
        .get_mut(&input.viewport_id)
        .unwrap()
        .native_pixels_per_point = Some(density);
    ctx.run(input, |ctx| {
        CentralPanel::default()
            .frame(Frame::NONE)
            .show(ctx, &mut show);
    })
}

fn button(x: f32, y: f32, pressed: bool) -> Event {
    Event::PointerButton {
        pos: pos2(x, y),
        button: PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}

#[test]
fn navigation_alpha_only_fades_children_on_a_real_fallback() {
    let texture = TextureId::User(82);
    for alpha in [0., 0.5] {
        for (prepared, renderer, expected) in [
            (false, None, alpha),
            (true, None, 1.),
            (false, Some(false), alpha * 0.5),
            (true, Some(false), 1.),
            (false, Some(true), 1.),
        ] {
            let seen = Cell::new(None);
            frame(&Context::default(), 1., vec![], |ui| {
                ui.set_opacity(0.5);
                let mut active = 0;
                let mut bar = GlassNavigationBar::new(&mut active, &[""])
                    .surface_alpha(0.75)
                    .alpha(alpha)
                    .icon_painter(|p, _, _, _, _| seen.set(Some(p.opacity())));
                if prepared {
                    bar = bar.backdrop_texture(texture);
                }
                if renderer.is_some() {
                    bar = bar.effect(crate::GlassEffect::new().alpha(0.5).styled_material_with(
                        None,
                        |_, request| {
                            assert_eq!(request.request.alpha, alpha * 0.5);
                            (renderer == Some(true)).then_some(texture)
                        },
                    ));
                }
                ui.add(bar);
                assert_eq!(ui.opacity(), 0.5);
            });
            assert_eq!(
                seen.get(),
                Some(expected * 0.5),
                "{alpha} {prepared} {renderer:?}"
            );
        }
    }
}

#[test]
fn pressed_badge_and_icon_share_one_layer_inside_the_fallback() {
    // Inspect the actual groups sent to the compositor. A blue icon under
    // a green badge must not be attenuated before the two overlap.
    type Layers = Vec<(f32, Vec<Color32>)>;
    #[derive(Clone, Copy)]
    enum Mode {
        Flat,
        MaterialOnly,
        Uniform,
        KnownFlat,
    }
    let key = egui::Id::new("navigation layers");
    let ctx = Context::default();
    Palette::LIGHT.apply(&ctx);
    ctx.style_mut(|s| s.animation_time = 0.);
    crate::set_glass_popup_filter(&ctx, |p, first, _, alpha, radius| {
        assert_eq!(radius, 0.);
        let colors = p.ctx().graphics(|g| {
            g.get(p.layer_id())
                .unwrap()
                .all_entries()
                .skip(first.0 + 1)
                .filter_map(|entry| match &entry.shape {
                    Shape::Rect(r) => Some(r.fill),
                    Shape::Path(path) => Some(path.fill),
                    Shape::Vec(parts) => parts.iter().find_map(|part| match part {
                        Shape::Path(path) => Some(path.fill),
                        _ => None,
                    }),
                    _ => None,
                })
                .filter(|&c| {
                    [Color32::WHITE, Color32::RED, Color32::BLUE, Color32::GREEN].contains(&c)
                })
                .collect()
        });
        p.ctx().data_mut(|d| {
            d.get_temp_mut_or_default::<Layers>(egui::Id::new("navigation layers"))
                .push((alpha, colors))
        });
    });
    let draw = |events, mode| {
        frame(&ctx, 1., events, |ui| {
            let mut active = 0;
            let bar = GlassNavigationBar::new(&mut active, &["", ""])
                .min_height(150.)
                .alpha(0.5)
                .selected_color(Color32::RED)
                .unselected_color(Color32::BLUE)
                .icon_painter(|p, _, rect, tint, _| {
                    p.rect_filled(rect, 0., tint);
                })
                .badge(1, Badge::dot().container_color(Color32::GREEN));
            ui.add(match mode {
                Mode::Flat => bar,
                Mode::MaterialOnly => bar.surface_alpha(0.5),
                Mode::Uniform => bar.backdrop(Color32::GRAY),
                Mode::KnownFlat => bar.effect(crate::GlassEffect::new().alpha(0.5)),
            });
        });
        ctx.data_mut(|d| d.remove_temp::<Layers>(key).unwrap_or_default())
    };
    let pressed = (0.6, vec![Color32::BLUE, Color32::GREEN]);
    let all = vec![Color32::WHITE, Color32::RED, Color32::BLUE, Color32::GREEN];
    assert_eq!(draw(vec![], Mode::Flat), [(0.5, all.clone())]);
    assert_eq!(
        draw(vec![button(250., 116., true)], Mode::Flat),
        [pressed.clone(), (0.5, all.clone())]
    );
    for mode in [Mode::MaterialOnly, Mode::Uniform] {
        assert_eq!(
            draw(vec![], mode).as_slice(),
            std::slice::from_ref(&pressed)
        );
    }
    assert_eq!(draw(vec![], Mode::KnownFlat), [pressed, (0.25, all)]);
}

#[test]
fn measurement_tracks_wrapping_and_insets_without_allocating_or_drawing() {
    let ctx = Context::default();
    for density in [1., 1.75] {
        for gap in [false, true] {
            for (caption, min, wide) in [
                ("A", 54., true),
                ("Long title on two lines", 54., false),
                ("", 8., true),
                ("", 92., true),
            ] {
                frame(&ctx, density, vec![], |ui| {
                    let mut active = 0;
                    let draws = Cell::new(0);
                    let labels = [caption, ""];
                    let bar = GlassNavigationBar::new(&mut active, &labels)
                        .default_window_insets_padding(gap)
                        .min_height(min)
                        .capsule_max_width(if wide { 310. } else { 115. })
                        .icon_painter(|_, _, _, _, _| draws.set(draws.get() + 1));
                    let before = ui.cursor();
                    let height = bar.height(ui);
                    assert_eq!(before, ui.cursor());
                    assert_eq!(draws.get(), 0);
                    let body = height - if gap { 21. } else { 0. };
                    if !wide {
                        assert!(body > min);
                    } else {
                        assert_eq!(
                            body,
                            min.max((25. * density).round() / density + 12.).round_ui()
                        );
                    }
                    let shown = ui.add(bar);
                    assert_eq!(height, shown.rect.height());
                    assert_eq!(draws.get(), 2);
                    assert_eq!(GlassNavigationBar::new(&mut active, &[]).height(ui), 0.);
                });
            }
        }
    }
}

#[test]
fn descriptions_override_only_the_accessible_name_and_can_name_icon_only_tabs() {
    let ctx = Context::default();
    let mut active = 2;
    let mut draw = |events| {
        frame(&ctx, 1., events, |ui| {
            ui.add(
                GlassNavigationBar::new(&mut active, &["", "Inbox", "Files"])
                    .icons(&["A", "B", "C"])
                    .content_description(1, "Read mail")
                    .content_description(0, "Start")
                    .content_description(usize::MAX, "Unused"),
            );
        })
    };
    let first = draw(vec![]);
    let captions: Vec<_> = first
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            Shape::Text(t) => Some(t.galley.text()),
            _ => None,
        })
        .collect();
    assert!(captions.contains(&"Inbox"));
    assert!(!captions.contains(&"Read mail") && !captions.contains(&"Start"));
    for (x, name) in [(80., "Start"), (180., "Read mail"), (280., "Files")] {
        draw(vec![button(x, 24., true)]);
        let result = draw(vec![button(x, 24., false)]);
        assert!(result.platform_output.events.iter().any(|event| matches!(event,
            OutputEvent::Clicked(info) if info.label.as_deref() == Some(name) && info.selected == Some(true)
        )));
    }
}

fn path(output: &FullOutput, fill: Color32) -> &[Pos2] {
    output
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Path(p) if p.fill == fill => Some(p.points.as_slice()),
            _ => None,
        })
        .expect("painted geometry with the requested fill")
}

#[test]
fn custom_palette_and_height_follow_a_press_below_the_default_bar() {
    let rest = Color32::from_rgba_unmultiplied(90, 13, 75, 100);
    let held = Color32::from_rgba_unmultiplied(10, 221, 17, 177);
    for dynamic in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let mut selected = 0;
        let ink = Cell::new([Color32::TRANSPARENT; 2]);
        let mut draw = |events| {
            frame(&ctx, 1., events, |ui| {
                ui.add(
                    GlassNavigationBar::new(&mut selected, &["", ""])
                        .min_height(150.)
                        .dynamic_color(dynamic)
                        .indicator_color(rest)
                        .indicator_pressed_color(held)
                        .selected_color(Color32::RED)
                        .unselected_color(Color32::BLUE)
                        .icon_painter(|_, i, _, tint, _| {
                            let mut colors = ink.get();
                            colors[i] = tint;
                            ink.set(colors);
                        }),
                );
            })
        };
        let first = draw(vec![]);
        assert_eq!(ink.get(), [Color32::RED, Color32::BLUE]);
        let before = Rect::from_points(path(&first, rest));
        assert_eq!(before.height(), 144.);
        let press = draw(vec![button(250., 116., true)]);
        let scale = crate::glass_press_scale(144., 1.);
        let chip = Rect::from_points(path(&press, held));
        assert!((chip.height() - 144. * scale).abs() < 0.01);
        assert!(chip.center().x > before.center().x);
        assert_eq!(ink.get(), [Color32::RED, Color32::BLUE.gamma_multiply(0.6)]);
        let release = draw(vec![button(250., 116., false)]);
        assert_eq!(ink.get(), [Color32::BLUE, Color32::RED]);
        assert_eq!(Rect::from_points(path(&release, rest)).height(), 144.);
        assert_eq!(selected, 1);
    }
}

#[test]
fn navigation_bar_and_rail_use_the_theme_fill_only_without_a_prepared_texture() {
    let ctx = Context::default();
    let texture = TextureId::User(79);
    let fill = Color32::from_rgb(45, 173, 91);
    for rail in [false, true] {
        for textured in [false, true, false] {
            let out = ctx.run(Default::default(), |ctx| {
                Palette {
                    surface_container: fill,
                    surface_container_high: Color32::RED,
                    ..Palette::DARK
                }
                .apply(ctx);
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    ui.disable();
                    let mut selected = 0;
                    if rail {
                        let mut panel =
                            crate::GlassNavigationRail::new(&mut selected, &["Home"], &[])
                                .show_toggle(false)
                                .edge_stroke(None)
                                .shadow_style(None);
                        if textured {
                            panel = panel.backdrop_texture(texture);
                        }
                        ui.add(panel);
                    } else {
                        let mut bar = GlassNavigationBar::new(&mut selected, &["Home"])
                            .edge_stroke(None)
                            .shadow_style(None);
                        if textured {
                            bar = bar.backdrop_texture(texture);
                        }
                        ui.add(bar);
                    }
                });
            });
            let jobs = ctx.tessellate(out.shapes, out.pixels_per_point);
            let has_color = |id, color| {
                jobs.iter().any(|job| {
                    matches!(
                        &job.primitive, egui::epaint::Primitive::Mesh(m)
                            if m.texture_id == id && m.vertices.iter().any(|v| v.color == color)
                    )
                })
            };
            assert_eq!(
                has_color(TextureId::default(), fill),
                !textured,
                "rail={rail}"
            );
            assert_eq!(has_color(texture, Color32::WHITE), textured, "rail={rail}");
        }
    }
}

#[test]
fn uniform_navigation_backdrop_matches_the_thin_glass_preset_and_dynamic_tint() {
    use crate::{GlassColorBlendMode, GlassMaterial, GlassMaterialLayer};

    for dark in [false, true] {
        let base = GlassMaterial::pured_thin_glass(dark);
        let second = base.layers().nth(1).unwrap();
        let finish = GlassMaterialLayer::from_argb(0x99248cd3, GlassColorBlendMode::SrcOver);
        for (preset, tint) in [
            (base, None),
            (
                base.with_overlays(second, Some(finish)),
                Some(Color32::from_rgb(0x24, 0x8c, 0xd3)),
            ),
        ] {
            for backdrop in [
                Color32::BLACK,
                Color32::from_rgb(80, 173, 251),
                Color32::WHITE,
            ] {
                assert_eq!(material(backdrop, dark, tint), preset.blend(backdrop, 1.));
            }
        }
    }
}

#[test]
fn glass_defaults_follow_linear_background_luminance_and_replace_indicator_alpha() {
    let backdrop = Color32::from_rgb(80, 173, 251);
    // 160 is above half the sRGB range but below half the linear range.
    for (gray, dark, tint, rest, held) in [
        (160, true, Color32::WHITE, 0.12, 0.26),
        (200, false, Color32::BLACK, 0.06, 0.16),
    ] {
        for dynamic in [false, true] {
            let ctx = Context::default();
            let mut theme = if dynamic {
                crate::Colors::platform_dynamic(!dark)
            } else {
                crate::Colors::fixed(!dark)
            };
            theme.background = Color32::from_gray(gray);
            theme.primary = Color32::from_rgba_unmultiplied(255, 0, 0, 128);
            theme.apply(&ctx);
            ctx.style_mut(|style| style.animation_time = 0.);
            let mut active = 0;
            let ink = Cell::new(Color32::TRANSPARENT);
            let mut draw = |events| {
                frame(&ctx, 1., events, |ui| {
                    ui.add(
                        GlassNavigationBar::new(&mut active, &["", ""])
                            .backdrop(backdrop)
                            .icon_painter(|_, i, _, color, _| {
                                if i == 0 {
                                    ink.set(color);
                                }
                            }),
                    );
                })
            };
            let first = draw(vec![]);
            let body = material(
                backdrop,
                dark,
                dynamic.then_some(theme.surface_container_high),
            );
            assert!(!path(&first, body).is_empty());
            let indicator = if dynamic { Color32::RED } else { tint };
            assert!(!path(&first, indicator.gamma_multiply(rest)).is_empty());
            assert_eq!(
                ink.get(),
                if dynamic {
                    theme.primary
                } else {
                    theme.on_background
                }
            );
            let press = draw(vec![button(90., 26., true)]);
            assert!(!path(&press, indicator.gamma_multiply(held)).is_empty());
        }
    }
}

#[test]
fn one_indicator_override_preserves_the_other_dynamic_theme_endpoint() {
    let ctx = Context::default();
    let theme = crate::Colors::platform_dynamic(true);
    let p = theme.apply(&ctx);
    let rest = p.primary.gamma_multiply(0.12);
    let target = Color32::from_rgba_unmultiplied(120, 255, 80, 190);
    let mut active = 0;
    let amount = Cell::new(0.);
    let mut draw = |events| {
        frame(&ctx, 1.75, events, |ui| {
            let output = ui.add(
                GlassNavigationBar::new(&mut active, &["A", "B"]).indicator_pressed_color(target),
            );
            let id = output.id.with("glass_motion");
            amount.set(session::Session::motion(ui.ctx(), id).unwrap().fill.value);
        })
    };
    let first = draw(vec![]);
    assert!(!path(&first, rest).is_empty());
    let down = draw(vec![button(90., 20., true)]);
    assert!(!path(&down, rest).is_empty());
    draw(vec![]);
    let press = draw(vec![]);
    assert!(amount.get() > 0. && amount.get() < 1.);
    let expected = crate::nav::mix_oklab(rest, target, amount.get());
    assert!(!path(&press, expected).is_empty());
}

#[test]
fn circular_setting_applies_to_panel_indicator_and_badge_together() {
    let ctx = Context::default();
    let theme = crate::Colors::fixed(false);
    let p = theme.apply(&ctx);
    let draw = |enabled: Option<bool>| {
        frame(&ctx, 1., vec![], |ui| {
            let mut active = 0;
            let mut bar = GlassNavigationBar::new(&mut active, &["", ""])
                .icons(&["A", "B"])
                .badge(0, Badge::new("1234"))
                .indicator_color(Color32::RED);
            if let Some(enabled) = enabled {
                bar = bar.squircle_enabled(enabled);
            }
            ui.add(bar.corner_extension(1.5));
        })
    };
    let default = draw(None);
    let smooth = draw(Some(true));
    let circular = draw(Some(false));
    for fill in [p.surface_container, Color32::RED, theme.error] {
        assert_eq!(path(&default, fill), path(&smooth, fill));
        let points = path(&circular, fill);
        let rect = Rect::from_points(points);
        assert_eq!(
            points,
            squircle_points_with_extension(rect, rect.height() * 0.5, 1.)
        );
        assert_ne!(points, path(&smooth, fill));
    }
}

#[test]
fn nested_squircle_scope_applies_until_the_bar_overrides_it() {
    let ctx = Context::default();
    let theme = crate::Colors::fixed(false);
    let p = theme.apply(&ctx);
    let draw = |scope: bool, enabled: Option<bool>| {
        frame(&ctx, 1., vec![], |ui| {
            crate::Squircle::new(scope).scope(ui, |ui| {
                let mut active = 0;
                let mut bar = GlassNavigationBar::new(&mut active, &["", ""])
                    .icons(&["A", "B"])
                    .badge(0, Badge::new("1234"))
                    .indicator_color(Color32::RED)
                    .corner_extension(1.5);
                if let Some(enabled) = enabled {
                    bar = bar.squircle_enabled(enabled);
                }
                ui.add(bar);
            });
        })
    };
    let off = draw(false, None);
    let on = draw(true, None);
    let forced_off = draw(true, Some(false));
    let forced_on = draw(false, Some(true));
    for fill in [p.surface_container, Color32::RED, theme.error] {
        assert_eq!(path(&off, fill), path(&forced_off, fill));
        assert_eq!(path(&on, fill), path(&forced_on, fill));
        assert_ne!(path(&off, fill), path(&on, fill));
    }
}
