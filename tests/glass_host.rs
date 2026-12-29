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

fn frame(mut show: impl FnMut(&mut Ui)) -> Vec<Shape> {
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
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(320., 120.))),
        ..Default::default()
    };
    let out = Context::default().run(input, |ctx| {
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
