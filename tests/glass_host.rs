// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

//! A host using only the public API. Inspect the paint order before egui
//! batches adjacent meshes, which could hide a duplicated surface.

use egui::{
    CentralPanel, Color32, Context, Frame, Pos2, RawInput, Rect, Shape, TextureId, Ui, vec2,
};
use miuix::{
    EdgeBlendMode, EdgeStroke, GlassActionBar, GlassColorLayer, GlassDefaults, GlassEffect,
    GlassFloatingToolbar, GlassNavigationBar, GlassShape, Squircle,
};

const BLUR: TextureId = TextureId::User(1);
const SHADED: TextureId = TextureId::User(2);

fn frame(show: impl FnMut(&mut Ui)) -> Vec<Shape> {
    frame_at(&Context::default(), None, show)
}

fn frame_at(ctx: &Context, time: Option<f64>, mut show: impl FnMut(&mut Ui)) -> Vec<Shape> {
    fn collect(shape: Shape, commands: &mut Vec<Shape>) {
        match shape {
            Shape::Vec(parts) => {
                for part in parts {
                    collect(part, commands);
                }
            }
            Shape::Path(_) | Shape::Mesh(_) => commands.push(shape),
            _ => {}
        }
    }
    let input = RawInput {
        time,
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(320., 120.))),
        ..Default::default()
    };
    let out = ctx.run(input, |ctx| {
        CentralPanel::default()
            .frame(Frame::NONE)
            .show(ctx, &mut show);
    });
    let mut commands = Vec::new();
    for entry in out.shapes {
        collect(entry.shape, &mut commands);
    }
    commands
}

#[test]
fn rendered_actions_use_one_texture_one_stroke_and_one_rim() {
    let commands = frame(|ui| {
        let mut style = GlassDefaults::STYLE;
        style.background.un_shade = 0.;
        let effect = GlassEffect::new()
            .style(style)
            .alpha(0.5)
            .tint(Color32::BLUE)
            .material([GlassColorLayer::SrcOver(Color32::RED)])
            .styled_material_with(None, |_, styled| {
                assert_eq!(styled.request.alpha, 0.25);
                assert_eq!(styled.tint, Some(Color32::BLUE));
                Some(SHADED)
            })
            .stroke_with(|| panic!("the bar owns the stroke"))
            .stroke_blend_mode(EdgeBlendMode::SrcOver);
        let _ = GlassActionBar::new(&["Move"])
            .backdrop_texture(BLUR)
            .surface_alpha(0.5)
            .shadow_style(None)
            .edge_stroke(EdgeStroke::bloom_middle(false))
            .effect(effect)
            .show(ui);
    });
    let [Shape::Mesh(face), Shape::Mesh(stroke), Shape::Mesh(rim)] = commands.as_slice() else {
        panic!("expected a rendered face with two lighting passes");
    };
    assert_eq!(face.texture_id, SHADED);
    assert!(face.vertices.iter().any(|v| v.color == Color32::WHITE));
    assert_eq!(stroke.texture_id, TextureId::default());
    assert!(stroke.vertices.iter().any(|v| v.color.a() > 0));
    assert_eq!(rim.texture_id, TextureId::default());
    assert!(rim.vertices.iter().all(|v| v.color.a() == 0));
    assert!(rim.vertices.iter().any(|v| v.color != Color32::TRANSPARENT));
}

#[test]
fn a_wide_action_edge_covers_the_icon_and_disabling_glass_leaves_the_icon_alone() {
    let icon = TextureId::User(3);
    for (dark, enabled) in [(false, true), (true, true), (false, false)] {
        let commands = frame(|ui| {
            let material = miuix::GlassMaterial::pured_thin_glass(dark);
            let mut style = GlassDefaults::style(dark);
            style.background.un_shade = 0.;
            let effect = GlassEffect::new()
                .enabled(enabled)
                .style(style)
                .stroke_blend_mode(EdgeBlendMode::SrcOver)
                .styled_material_with(material, |_, request| {
                    assert!(enabled);
                    assert_eq!(request.request.material, material);
                    assert_eq!(request.style, style);
                    Some(SHADED)
                });
            let _ = GlassActionBar::new(&[""])
                .icon_painter(|p, _, rect, _| {
                    // Extend the icon up to the top of the lit band.
                    let dest = Rect::from_center_size(rect.center(), vec2(24., 48.));
                    let uv = Rect::from_min_size(Pos2::ZERO, vec2(1., 1.));
                    p.image(icon, dest, uv, Color32::WHITE);
                })
                .edge_stroke(EdgeStroke {
                    width: 10.,
                    ..EdgeStroke::middle(dark)
                })
                .shadow_style(None)
                .effect(effect)
                .show(ui);
        });
        if !enabled {
            assert!(
                matches!(commands.as_slice(), [Shape::Mesh(child)] if child.texture_id == icon)
            );
            continue;
        }
        let [
            Shape::Mesh(body),
            Shape::Mesh(child),
            Shape::Mesh(stroke),
            Shape::Mesh(rim),
        ] = commands.as_slice()
        else {
            panic!("expected the body, icon, source-over edge and additive rim");
        };
        assert_eq!(body.texture_id, SHADED);
        assert_eq!(child.texture_id, icon);
        assert!(stroke.vertices.iter().any(|v| v.color.a() > 0));
        assert!(rim.vertices.iter().all(|v| v.color.a() == 0));
    }
}

#[test]
fn navigation_overrides_scoped_corners_before_requesting_glass() {
    let shape = GlassShape::corners(6., 12., 16., 8.).extension(1.6);
    for enabled in [true, false] {
        let mut seen = None;
        let _ = frame(|ui| {
            Squircle::new(!enabled).scope(ui, |ui| {
                let mut selected = 0;
                let effect = GlassEffect::new().styled_material_with(None, |_, styled| {
                    seen = Some(styled.request.shape);
                    Some(SHADED)
                });
                ui.add(
                    GlassNavigationBar::new(&mut selected, &["A", "B"])
                        .shape(shape)
                        .squircle_enabled(enabled)
                        .effect(effect),
                );
            });
        });
        assert_eq!(
            seen,
            Some(if enabled { shape } else { shape.extension(1.) })
        );
    }
}

#[test]
fn toolbar_and_action_layers_fade_once_over_the_same_unshaded_blur() {
    let layers = [
        GlassColorLayer::SrcOver(Color32::RED),
        GlassColorLayer::PlusLighter(Color32::BLUE),
    ];
    for alpha in [0.5, 0.] {
        let actions = frame(|ui| {
            let effect = GlassEffect::new()
                .shading(false)
                .shaded_backdrop_texture(SHADED)
                .material(layers)
                .alpha(0.5);
            let _ = GlassActionBar::new(&["Move"])
                .backdrop_texture(BLUR)
                .surface_alpha(alpha)
                .edge_stroke(None)
                .shadow_style(None)
                .effect(effect)
                .show(ui);
        });
        let opacity = alpha * 0.5;
        let toolbar = frame(|ui| {
            GlassFloatingToolbar::new()
                .backdrop_texture(BLUR)
                .material(layers)
                .surface_alpha(opacity)
                .edge_stroke(None)
                .shadow_style(None)
                .show(ui, |ui| ui.set_min_size(vec2(120., 48.)));
        });
        for commands in [actions, toolbar] {
            let [Shape::Mesh(base), rest @ ..] = commands.as_slice() else {
                panic!("unshaded glass retains its blur even at zero material opacity");
            };
            assert_eq!(base.texture_id, BLUR);
            assert!(base.vertices.iter().any(|v| v.color == Color32::WHITE));
            if opacity == 0. {
                assert!(rest.is_empty());
                continue;
            }
            let [Shape::Path(color), Shape::Path(light)] = rest else {
                panic!("expected one pass for each explicit layer");
            };
            assert_eq!(color.fill, Color32::RED.gamma_multiply(opacity));
            assert_eq!(light.fill, Color32::BLUE.additive().gamma_multiply(opacity));
        }
    }
}

#[test]
fn a_retained_action_keeps_the_full_sample_and_front_order_during_exit() {
    let ctx = Context::default();
    let icon = TextureId::User(3);
    let sample = |time, visible: bool| {
        let commands = frame_at(&ctx, Some(time), |ui| {
            let rect = Rect::from_min_size(egui::pos2(10., 25.), vec2(300., 54.));
            miuix::GlassNavigationLayout::new("controls", vec2(72., 54.))
                .layer_backdrop_texture(BLUR)
                .show_retained_at(
                    ui,
                    rect,
                    visible.then_some(()),
                    |_| {},
                    |ui, _| {
                        let _ = GlassActionBar::new(&[""])
                            .horizontal_margin(0.)
                            .default_window_insets_padding(false)
                            .icon_painter(|p, _, dest, _| {
                                let uv = Rect::from_min_size(Pos2::ZERO, vec2(1., 1.));
                                p.image(icon, dest, uv, Color32::WHITE);
                            })
                            .shadow_style(None)
                            .edge_stroke(EdgeStroke::middle(false))
                            .backdrop_texture(BLUR)
                            .effect(GlassEffect::new().shading(false))
                            .show(ui);
                    },
                );
        });
        let [Shape::Mesh(body), Shape::Mesh(child), Shape::Mesh(edge)] = commands.as_slice() else {
            panic!("expected a single face, icon and front edge");
        };
        assert_eq!(body.texture_id, BLUR);
        assert_eq!(child.texture_id, icon);
        assert_eq!(edge.texture_id, TextureId::default());
        let uv = |mesh: &egui::Mesh| {
            let points: Vec<_> = mesh.vertices.iter().map(|v| v.uv).collect();
            Rect::from_points(&points).width()
        };
        assert_eq!(uv(child), 1.);
        (body.calc_bounds().width(), uv(body))
    };
    let (width, span) = sample(0., true);
    sample(0.01, false);
    let (scaled, sampled) = sample(0.06, false);
    assert!(scaled > 0. && scaled < width);
    assert!(span > 0. && (sampled - span).abs() < 1e-5);
}
