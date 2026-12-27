// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of Glass.kt and GlassMaterial.kt (Apache-2.0).

//! Glass decoration for existing rectangles. The host supplies the screen-space
//! blur and optional refracted texture. egui renders the silhouette, color
//! layers, highlights and shadow without an extra layout or input target.

mod geometry;
mod light;
#[cfg(test)]
mod tests;
pub use geometry::{GlassShadow, GlassShape, glass_shadow};
pub(crate) use light::lighting;
pub use light::{EdgeLightSource, EdgePeak, EdgeStroke, GlassRim};

use crate::{Palette, material::backdrop};
use egui::{Color32, Painter, Rect, Shape, Stroke, TextureId, Ui, layers::ShapeIdx};

/// Color operations available with egui's premultiplied alpha blending.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlassColorLayer {
    SrcOver(Color32),
    PlusLighter(Color32),
}

/// A glass modifier without layout, hit targets or an implicit shadow.
/// Use [glass_shadow] before it to cast an independent shadow.
///
/// ```
/// # fn decorate(ui: &egui::Ui, rect: egui::Rect, texture: egui::TextureId) {
/// use miuix::{GlassEffect, GlassShape, GlassShadow, EdgeStroke, glass_shadow};
/// let shape = GlassShape::CAPSULE;
/// glass_shadow(ui, rect, shape, GlassShadow::FLOAT, 1.0);
/// GlassEffect::new().backdrop_texture(texture).shape(shape)
///     .stroke(EdgeStroke::middle(ui.visuals().dark_mode)).paint(ui, rect);
/// # }
/// ```
#[must_use = "Call paint or paint_with on the effect"]
pub struct GlassEffect<'a> {
    texture: Option<TextureId>,
    shaded_texture: Option<TextureId>,
    shape: GlassShape,
    fallback: Option<Color32>,
    tint: Option<Color32>,
    layers: [Option<GlassColorLayer>; 3],
    stroke: Option<EdgeStroke>,
    deferred: Option<Box<dyn FnOnce() -> Option<EdgeStroke> + 'a>>,
    rim: Option<GlassRim>,
    alpha: f32,
    shading: bool,
    enabled: bool,
}

impl Default for GlassEffect<'_> {
    fn default() -> Self {
        Self::new()
    }
}

impl<'a> GlassEffect<'a> {
    pub fn new() -> Self {
        Self {
            texture: None,
            shaded_texture: None,
            shape: GlassShape::default(),
            fallback: None,
            tint: None,
            layers: [None; 3],
            stroke: None,
            deferred: None,
            rim: None,
            alpha: 1.0,
            shading: true,
            enabled: true,
        }
    }

    /// Supply the host's screen-space backdrop, including any blur and dither.
    pub fn backdrop_texture(mut self, texture: TextureId) -> Self {
        self.texture = Some(texture);
        self
    }

    /// An optional host-refracted texture, preferred when shading is enabled.
    pub fn shaded_backdrop_texture(mut self, texture: TextureId) -> Self {
        self.shaded_texture = Some(texture);
        self
    }

    pub fn shape(mut self, shape: GlassShape) -> Self {
        self.shape = shape;
        self
    }

    /// Flat fallback used without a texture. Defaults to the theme's surface container.
    pub fn fill(mut self, color: Color32) -> Self {
        self.fallback = Some(color);
        self
    }

    /// Add a tint over the shaded material. Its alpha sets the tint strength.
    pub fn tint(mut self, color: impl Into<Option<Color32>>) -> Self {
        self.tint = color.into();
        self
    }

    /// Supply up to three ordered color layers, starting nearest the backdrop.
    pub fn material(mut self, layers: impl IntoIterator<Item = GlassColorLayer>) -> Self {
        let mut layers = layers.into_iter().fuse();
        self.layers = std::array::from_fn(|_| layers.next());
        self
    }

    pub fn alpha(mut self, alpha: f32) -> Self {
        if alpha.is_finite() {
            self.alpha = alpha.clamp(0.0, 1.0);
        }
        self
    }

    /// Control the rim independently of the optional edge stroke.
    pub fn rim(mut self, rim: GlassRim) -> Self {
        self.rim = Some(rim);
        self
    }

    pub fn stroke(mut self, stroke: impl Into<Option<EdgeStroke>>) -> Self {
        self.stroke = stroke.into();
        self.deferred = None;
        self
    }

    /// Read an animated edge exactly once when the visible front is drawn.
    pub fn stroke_with(mut self, read: impl FnOnce() -> Option<EdgeStroke> + 'a) -> Self {
        self.deferred = Some(Box::new(read));
        self
    }

    /// Disable rim lighting and tint for bars and menus. Explicit color layers
    /// and the optional edge stroke still apply to the plain backdrop.
    pub fn shading(mut self, shading: bool) -> Self {
        self.shading = shading;
        self
    }

    /// Disabling the effect leaves the caller's content unchanged.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn paint(self, ui: &Ui, rect: Rect) {
        if self.enabled && self.alpha > 0.0 && ui.is_rect_visible(rect) {
            let slot = ui.painter().add(Shape::Noop);
            self.decorate(ui, rect, slot, None);
        }
    }

    /// Paint content between the glass body and its lit edge. The content
    /// painter has egui's rectangular clip. The material uses the full contour.
    pub fn paint_with<R>(self, ui: &Ui, rect: Rect, content: impl FnOnce(&Painter) -> R) -> R {
        if !self.enabled {
            return content(ui.painter());
        }
        let slot = ui.painter().add(Shape::Noop);
        let result = content(&ui.painter_at(rect));
        self.decorate(ui, rect, slot, None);
        result
    }

    fn texture(&self) -> Option<TextureId> {
        if self.shading {
            self.shaded_texture.or(self.texture)
        } else {
            self.texture
        }
    }

    pub(crate) fn fallback_opacity(&self) -> f32 {
        if self.enabled && self.texture().is_none() {
            self.alpha
        } else {
            1.0
        }
    }

    // Reserving the body before the caller draws keeps children out of the
    // host capture even when a panel learns its final size from its content.
    pub(crate) fn decorate(self, ui: &Ui, rect: Rect, slot: ShapeIdx, shadow: Option<GlassShadow>) {
        if !self.enabled || self.alpha <= 0.0 || !ui.is_rect_visible(rect) {
            return;
        }
        let path = self.shape.contour(rect, ui.layout().prefer_right_to_left());
        if path.len() < 3 {
            return;
        }
        let palette = Palette::of(ui);
        let density = ui.pixels_per_point();
        let mut body = Vec::with_capacity(5);
        if let Some(shadow) = shadow {
            let mesh = shadow.mesh(&path, density, self.alpha);
            if !mesh.vertices.is_empty() {
                body.push(Shape::mesh(mesh));
            }
        }
        let flat = |color: Color32| {
            Shape::convex_polygon(path.clone(), color.gamma_multiply(self.alpha), Stroke::NONE)
        };
        let texture = self
            .texture()
            .and_then(|id| backdrop(ui.painter(), &path, id, self.alpha));
        let mut rim = None;
        if let Some(mesh) = texture {
            body.push(Shape::mesh(mesh));
            for layer in self.layers.into_iter().flatten() {
                body.push(flat(match layer {
                    GlassColorLayer::SrcOver(color) => color,
                    GlassColorLayer::PlusLighter(color) => color.additive(),
                }));
            }
            if self.shading {
                if let Some(tint) = self.tint {
                    body.push(flat(tint));
                }
                let surface =
                    self.tint
                        .unwrap_or(Color32::from_gray(if palette.dark { 15 } else { 230 }));
                rim = Some((
                    self.rim
                        .unwrap_or_else(|| GlassRim::for_theme(palette.dark)),
                    surface,
                ));
            }
        } else {
            body.push(flat(self.fallback.unwrap_or(palette.surface_container)));
        }
        ui.painter().set(slot, Shape::Vec(body));
        let stroke = self.deferred.map_or(self.stroke, |read| read());
        if stroke.is_some() || rim.is_some() {
            let mesh = light::lighting(&path, rect, density, self.alpha, stroke, rim);
            if !mesh.vertices.is_empty() {
                ui.painter().add(mesh);
            }
        }
    }
}
