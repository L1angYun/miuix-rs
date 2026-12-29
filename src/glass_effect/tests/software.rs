// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{Align2, FontId, FullOutput, Id, ImageData, epaint::PathStroke};

fn frame(ctx: &Context, mut paint: impl FnMut(&mut Ui, Rect)) -> FullOutput {
    let screen = Rect::from_min_size(pos2(12., 24.), vec2(96., 48.));
    ctx.run(
        RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ctx| {
            CentralPanel::default()
                .frame(Frame::NONE)
                .show(ctx, |ui| paint(ui, screen));
        },
    )
}

fn paints(output: &FullOutput, id: TextureId) -> bool {
    output.shapes.iter().any(|entry| {
        matches!(&entry.shape, Shape::Vec(parts) if parts.iter().any(
            |part| matches!(part, Shape::Mesh(mesh) if mesh.texture_id == id)
        ))
    })
}

fn upload(output: &FullOutput, id: TextureId) -> Option<&egui::ColorImage> {
    let (_, delta) = output
        .textures_delta
        .set
        .iter()
        .find(|(key, _)| *key == id)?;
    let ImageData::Color(image) = &delta.image;
    Some(image)
}

#[test]
fn repeated_recordings_and_animated_strokes_and_lights_skip_software_uploads() {
    let ctx = Context::default();
    let source = LayerBackdrop::new(Id::new("recording")).background(Color32::RED);
    let mut texture = None;
    let mut first = None;
    for index in 0..12 {
        let result = frame(&ctx, |ui, screen| {
            source.record(ui, screen, |ui| {
                ui.painter().text(
                    screen.center(),
                    Align2::CENTER_CENTER,
                    "Backdrop",
                    FontId::default(),
                    Color32::WHITE,
                );
            });
            let mut style = GlassDefaults::STYLE;
            style.light.direction_x += index as f32 * 0.05;
            GlassEffect::new()
                .style(style)
                .software_backdrop(&source, None, &mut texture)
                .stroke(EdgeStroke::middle(index % 2 == 0))
                .paint(ui, screen.shrink(4.));
        });
        let id = texture.as_ref().unwrap().id();
        assert!(paints(&result, id));
        if index == 0 {
            first = Some(id);
            assert_eq!(upload(&result, id).unwrap().size, [96, 48]);
        } else {
            assert_eq!(Some(id), first);
            assert!(upload(&result, id).is_none());
            assert!(!result.textures_delta.free.contains(&id));
        }
    }
    drop(texture);
    assert!(ctx.tex_manager().read().meta(first.unwrap()).is_none());
}

#[test]
fn unshaded_blur_reuses_pixels_through_corner_and_opacity_changes_until_a_layer_fades() {
    let ctx = Context::default();
    let source = LayerBackdrop::new(Id::new("blur")).background(Color32::RED);
    let primary = GlassMaterial::new(
        GlassDefaults::STYLE.blur.small / GlassDefaults::SOURCE_DENSITY,
        GlassMaterialLayer::new(Color32::BLUE, GlassColorBlendMode::SrcOver),
    );
    let mut texture = None;
    let mut previous = None;
    for (i, alpha) in [1., 0.5, 0., 0.5, 0.].into_iter().enumerate() {
        let result = frame(&ctx, |ui, screen| {
            source.record(ui, screen, |_| {});
            GlassEffect::new()
                .shape(GlassShape::new(i as f32 * 3.))
                .tint(if i % 2 == 0 {
                    Color32::BLUE
                } else {
                    Color32::WHITE
                })
                .shading(false)
                .noise_coefficient(0.)
                .software_backdrop(&source, (i >= 3).then_some(primary), &mut texture)
                .alpha(alpha)
                .paint(ui, screen.shrink(4.));
        });
        let id = texture.as_ref().unwrap().id();
        assert!(paints(&result, id));
        if matches!(i, 1 | 2) {
            assert_eq!(Some(id), previous);
            assert!(upload(&result, id).is_none());
        } else {
            assert_ne!(Some(id), previous);
            let color = upload(&result, id).unwrap()[(48, 24)];
            assert_eq!(
                color,
                if i == 3 {
                    Color32::from_rgb(128, 0, 128)
                } else {
                    Color32::RED
                }
            );
        }
        previous = Some(id);
    }
}

#[test]
fn only_a_declined_panel_fades_its_children_and_its_surface_together() {
    use crate::{GlassPanel, backdrop::BackdropEffects};
    let ctx = Context::default();
    for (panel, shading, available) in [
        (false, false, false),
        (true, false, false),
        (true, true, false),
        (true, true, true),
    ] {
        let mut called = false;
        let _ = frame(&ctx, |ui, screen| {
            let source = LayerBackdrop::new(ui.id()).background(Color32::GREEN);
            source.record(ui, screen, |ui| {
                let effect = GlassEffect::new()
                    .shape(GlassShape::CAPSULE)
                    .shading(shading)
                    .fill(Color32::BLUE)
                    .alpha(if panel { 0. } else { 0.5 })
                    .styled_material_with(None, |_, _| {
                        called = true;
                        available.then_some(TextureId::User(7))
                    });
                if panel {
                    GlassPanel::new().effect(effect).show(ui, |ui| {
                        let rect = ui
                            .allocate_exact_size(screen.size(), egui::Sense::hover())
                            .0;
                        ui.painter().rect_filled(rect, 0, Color32::RED);
                    });
                } else {
                    effect.paint_with(ui, screen, |p| p.rect_filled(screen, 0, Color32::RED));
                }
            });
            let result = source
                .sample(ui, screen, &BackdropEffects::new(), |s| s.image())
                .unwrap();
            assert_eq!(result[(2, 2)], Color32::GREEN);
            assert_eq!(
                result[(48, 24)],
                if panel && !available {
                    Color32::GREEN
                } else {
                    Color32::RED
                }
            );
        });
        assert!(called);
    }
}

#[test]
fn changed_commands_repaint_and_frozen_handles_keep_their_pixels() {
    let ctx = Context::default();
    let source = LayerBackdrop::new(Id::new("recording"));
    let mut texture = None;
    let mut frozen = None;
    for color in [Color32::RED, Color32::BLUE] {
        let result = frame(&ctx, |ui, screen| {
            source.record(ui, screen, |ui| {
                ui.painter().rect_filled(screen, 0, color);
            });
            GlassEffect::new()
                .shading(false)
                .noise_coefficient(0.)
                .software_backdrop(&source, None, &mut texture)
                .paint(ui, screen.shrink(4.));
        });
        let id = texture.as_ref().unwrap().id();
        assert_eq!(upload(&result, id).unwrap()[(48, 24)], color);
        if let Some(previous) = frozen.as_ref().map(TextureHandle::id) {
            assert_ne!(id, previous);
            assert!(upload(&result, previous).is_none());
            assert!(!result.textures_delta.free.contains(&previous));
        }
        frozen = texture.clone();
    }
}

#[test]
fn styled_callbacks_run_each_pass_and_texture_reuse_checks_the_final_request() {
    let ctx = Context::default();
    let source = LayerBackdrop::new(Id::new("recording")).background(Color32::WHITE);
    let mut texture = None;
    let mut style = GlassDefaults::STYLE;
    style.background.un_shade = 1.;
    style.inner.alpha = 1.;
    style.blur.small = 0.;
    for index in 0..6 {
        let mut called = false;
        if index == 3 {
            style.inner.alpha = 0.5;
        }
        let result = frame(&ctx, |ui, screen| {
            source.record(ui, screen, |_| {});
            GlassEffect::new()
                .styled_material_with(None, |ui, panel| {
                    called = true;
                    panel.texture(ui, &source, &mut texture)
                })
                .style(style)
                .noise_coefficient(0.)
                .tint(if index < 2 {
                    Color32::RED
                } else {
                    Color32::BLUE
                })
                .alpha(if index < 4 { 1. } else { 0.5 })
                .paint(ui, screen.shrink(if index < 5 { 4. } else { 8. }));
        });
        assert!(called);
        let id = texture.as_ref().unwrap().id();
        if index == 1 {
            assert!(upload(&result, id).is_none());
            continue;
        }
        let center = upload(&result, id).unwrap()[(48, 24)];
        match index {
            0 => assert_eq!(center, Color32::RED),
            2 => assert_eq!(center, Color32::BLUE),
            3 => assert_eq!(center.to_array(), [0, 0, 128, 128]),
            _ => assert_eq!(center.to_array(), [0, 0, 64, 64]),
        }
    }
}

#[test]
fn missing_or_unsupported_recordings_never_replay_a_previous_panel() {
    let ctx = Context::default();
    let source = LayerBackdrop::new(Id::new("recording")).background(Color32::GREEN);
    let mut texture = None;
    for index in 0..3 {
        let result = frame(&ctx, |ui, screen| {
            if index != 1 {
                source.record(ui, screen, |ui| {
                    if index == 2 {
                        let uv = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));
                        ui.painter()
                            .image(TextureId::User(1), screen, uv, Color32::WHITE);
                    }
                });
            }
            GlassEffect::new()
                .software_backdrop(&source, None, &mut texture)
                .paint(ui, screen.shrink(4.));
        });
        assert_eq!(paints(&result, texture.as_ref().unwrap().id()), index == 0);
    }
}

#[test]
fn dynamic_stroke_colors_are_evaluated_on_each_capture() {
    let ctx = Context::default();
    let source = LayerBackdrop::new(Id::new("recording"));
    let mut texture = None;
    let mut style = GlassDefaults::STYLE;
    style.blur.small = 0.;
    for color in [Color32::RED, Color32::BLUE] {
        let result = frame(&ctx, |ui, screen| {
            source.record(ui, screen, |ui| {
                let stroke = PathStroke::new_uv(8_f32, move |_, _| color);
                let line = Shape::line(vec![screen.left_center(), screen.right_center()], stroke);
                ui.painter().add(Shape::Vec(vec![line]));
            });
            GlassEffect::new()
                .style(style)
                .shading(false)
                .noise_coefficient(0.)
                .software_backdrop(&source, None, &mut texture)
                .paint(ui, screen.shrink(4.));
        });
        let id = texture.as_ref().unwrap().id();
        assert_eq!(upload(&result, id).unwrap()[(48, 24)], color);
    }
}
