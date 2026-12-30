// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of GlassPanel.kt (Apache-2.0).

//! A measured glass panel with a shared silhouette and an optional shadow.

use crate::glass_effect::{
    EdgeStroke, GlassEffect, GlassMaterial, GlassMaterialRequest, GlassShadow, GlassShape,
    GlassTarget,
};
use egui::{Color32, Frame, InnerResponse, Shape, TextureId, Ui};

/// Wrap content in a glass material with a regular shadow and optional
/// illuminated stroke. Without a backdrop, use the theme's surface container.
///
/// ```
/// # fn panel(ui: &mut egui::Ui, texture: egui::TextureId) {
/// use miuix::{GlassPanel, EdgeStroke};
/// GlassPanel::new().backdrop_texture(texture).corner_radius(20.0)
///     .stroke(EdgeStroke::small(ui.visuals().dark_mode)).padding(16)
///     .show(ui, |ui| ui.label("Downloads"));
/// # }
/// ```
#[must_use = "Call show on the panel"]
pub struct GlassPanel<'a> {
    effect: GlassEffect<'a>,
    shadow: Option<GlassShadow>,
    ink: Option<Color32>,
    padding: i8,
}

impl Default for GlassPanel<'_> {
    fn default() -> Self {
        Self::new()
    }
}

impl<'a> GlassPanel<'a> {
    pub fn new() -> Self {
        Self {
            effect: GlassEffect::new(),
            shadow: Some(GlassShadow::REGULAR),
            ink: None,
            padding: 0,
        }
    }

    /// Install a fully configured effect, replacing previous body and edge settings.
    pub fn effect(mut self, effect: GlassEffect<'a>) -> Self {
        self.effect = effect;
        self
    }

    pub fn backdrop_texture(mut self, texture: TextureId) -> Self {
        self.effect = self.effect.backdrop_texture(texture);
        self
    }

    /// Resolve the material once the panel's padded bounds are known.
    /// See [GlassEffect::material_with] for the screen-space texture contract.
    pub fn material_with(
        mut self,
        material: GlassMaterial,
        render: impl FnOnce(&Ui, GlassMaterialRequest) -> Option<TextureId> + 'a,
    ) -> Self {
        self.effect = self.effect.material_with(material, render);
        self
    }

    pub fn underlay_material(mut self, underlay: impl Into<Option<GlassMaterial>>) -> Self {
        self.effect = self.effect.underlay_material(underlay);
        self
    }

    pub fn noise_coefficient(mut self, coefficient: f32) -> Self {
        self.effect = self.effect.noise_coefficient(coefficient);
        self
    }

    pub fn shape(mut self, shape: GlassShape) -> Self {
        self.effect = self.effect.shape(shape);
        self
    }

    pub fn corner_radius(self, radius: f32) -> Self {
        self.shape(GlassShape::new(radius))
    }

    pub fn fill(mut self, fallback: Color32) -> Self {
        self.effect = self.effect.fill(fallback);
        self
    }

    pub fn tint(mut self, tint: Color32) -> Self {
        self.effect = self.effect.tint(tint);
        self
    }

    pub fn surface_alpha(mut self, alpha: f32) -> Self {
        self.effect = self.effect.alpha(alpha);
        self
    }

    pub fn shading(mut self, enabled: bool) -> Self {
        self.effect = self.effect.shading(enabled);
        self
    }

    pub fn stroke(mut self, stroke: impl Into<Option<EdgeStroke>>) -> Self {
        self.effect = self.effect.stroke(stroke);
        self
    }

    /// Choose additive or source-over compositing for the illuminated edge.
    pub fn stroke_blend_mode(mut self, mode: crate::EdgeBlendMode) -> Self {
        self.effect = self.effect.stroke_blend_mode(mode);
        self
    }

    pub fn stroke_with(mut self, read: impl FnOnce() -> Option<EdgeStroke> + 'a) -> Self {
        self.effect = self.effect.stroke_with(read);
        self
    }

    /// Replace the regular shadow, or pass `None` to omit it.
    pub fn shadow(mut self, shadow: impl Into<Option<GlassShadow>>) -> Self {
        self.shadow = shadow.into();
        self
    }

    pub fn padding(mut self, points: i8) -> Self {
        self.padding = points.max(0);
        self
    }

    /// Override the inherited ink for this panel's content.
    pub fn content_color(mut self, color: Color32) -> Self {
        self.ink = Some(color);
        self
    }

    pub fn show<R>(self, ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        let slot = ui.painter().add(Shape::Noop);
        let result = Frame::NONE.inner_margin(self.padding).show(ui, |ui| {
            // The upstream fallback applies opacity to the whole graphics
            // layer. With a backdrop, opacity applies to the material alone.
            ui.multiply_opacity(self.effect.fallback_opacity());
            // Modifier.glassPanel decorates the caller's content without
            // providing a new LocalContentColor, unlike GlassCard.
            if let Some(ink) = self.ink {
                crate::text::with_content_color(ui, ink, content).inner
            } else {
                content(ui)
            }
        });
        self.effect.decorate(
            ui,
            result.response.rect,
            slot,
            GlassTarget::Panel(self.shadow),
        );
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{CentralPanel, Context, Sense, vec2};
    use std::cell::Cell;

    #[test]
    fn panel_inherits_parent_ink_and_marks_an_explicit_surface_color() {
        use crate::{Palette, content_color, with_content_color};

        let ctx = Context::default();
        let palette = Palette::DARK;
        let _ = ctx.run(Default::default(), |ctx| {
            palette.apply(ctx);
            CentralPanel::default().show(ctx, |ui| {
                with_content_color(ui, Color32::GREEN, |ui| {
                    GlassPanel::new().show(ui, |ui| {
                        assert_eq!(content_color(ui), Color32::GREEN);
                        ui.allocate_space(vec2(60., 24.));
                    });
                });
                GlassPanel::new()
                    .content_color(palette.on_surface)
                    .show(ui, |ui| {
                        assert_eq!(content_color(ui), palette.on_surface);
                        ui.allocate_space(vec2(60., 24.));
                    });
                assert_eq!(content_color(ui), palette.on_background);
            });
        });
    }

    #[test]
    fn padding_and_foreground_are_scoped_to_the_measured_content() {
        let _ = Context::default().run(Default::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let old = ui.visuals().override_text_color;
                let ink = Color32::from_rgb(12, 34, 56);
                let result = GlassPanel::new()
                    .padding(6)
                    .content_color(ink)
                    .surface_alpha(0.4)
                    .show(ui, |ui| {
                        assert_eq!(ui.visuals().override_text_color, Some(ink));
                        assert_eq!(ui.opacity(), 0.4);
                        ui.allocate_exact_size(vec2(80.0, 32.0), Sense::hover()).0
                    });
                assert_eq!(result.response.rect, result.inner.expand(6.0));
                assert_eq!(ui.visuals().override_text_color, old);
                assert_eq!(ui.opacity(), 1.0);
            });
        });
    }

    #[test]
    fn backdrop_precedes_content_and_the_deferred_edge_is_drawn_last() {
        let texture = TextureId::User(9);
        let ctx = Context::default();
        let out = ctx.run(Default::default(), |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let phase = Cell::new(0);
                let panel = GlassPanel::new()
                    .backdrop_texture(texture)
                    .shadow(None)
                    .shading(false)
                    .surface_alpha(0.5)
                    .stroke_with(|| {
                        assert_eq!(phase.replace(2), 1);
                        Some(EdgeStroke::middle(false))
                    })
                    .show(ui, |ui| {
                        assert_eq!(phase.replace(1), 0);
                        assert_eq!(ui.opacity(), 1.0);
                        let (rect, _) = ui.allocate_exact_size(vec2(96.0, 42.0), Sense::hover());
                        ui.painter()
                            .rect_filled(rect.shrink(10.0), 0.0, Color32::RED);
                        42
                    });
                assert_eq!(panel.inner, 42);
                assert_eq!(phase.get(), 2);
            });
        });
        let jobs = ctx.tessellate(out.shapes, out.pixels_per_point);
        let mut meshes = jobs.iter().filter_map(|job| match &job.primitive {
            egui::epaint::Primitive::Mesh(mesh) => Some(mesh),
            _ => None,
        });
        let body = meshes
            .find(|m| m.texture_id == texture)
            .expect("glass body");
        assert!(body.vertices.iter().all(|v| v.color.a() <= 128));
        let vertices = meshes
            .flat_map(|m| &m.vertices)
            .map(|v| v.color)
            .collect::<Vec<_>>();
        let content = vertices.iter().position(|c| *c == Color32::RED).unwrap();
        assert!(
            vertices[content + 1..]
                .iter()
                .any(|c| c.a() == 0 && c.r() > 0)
        );
    }
}
