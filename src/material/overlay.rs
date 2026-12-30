// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from GlassOverlays.kt, EdgeStrokeDrawing.kt and EdgeStrokeModifier.kt (Apache-2.0).

//! Cache the immutable shadow and edge rings and at most one faded copy.
//! Keep the live backdrop, fill, content and feedback out of these slots.

use super::{EdgeStroke, GlassShadow, GlassShape, GlassSurface};
use crate::EdgeBlendMode;
use egui::{Mesh, Painter, Pos2, Rect, Response, Shape, Ui, Widget, cache::ComputerMut};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Layer {
    Hollow,
    Shadow(GlassShadow),
    Stroke(EdgeStroke, EdgeBlendMode),
}

impl Layer {
    fn build(self, path: &[Pos2], rect: Rect, density: f32, alpha: f32) -> Mesh {
        match self {
            Self::Hollow => GlassSurface::hollow_shadow(path, density),
            Self::Shadow(shadow) => shadow.mesh(path, density, alpha),
            Self::Stroke(stroke, blend) => {
                let mut mesh =
                    crate::glass_effect::lighting(path, rect, density, alpha, Some(stroke), None);
                blend.apply_to_stroke(&mut mesh);
                mesh
            }
        }
    }

    fn can_fade(self) -> bool {
        let Self::Stroke(s, _) = self else {
            return true;
        };
        // Overbright additive lights must be scaled before 8-bit saturation.
        // Each normalized light contributes at most its own intensity.
        (0..3).all(|i| {
            let peak = f32::from(s.color[i])
                + f32::from(s.primary.color[i]) * s.primary.intensity.max(0.)
                + f32::from(s.secondary.color[i]) * s.secondary.intensity.max(0.);
            peak.round() <= 255.
        })
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Style {
    shape: GlassShape,
    rtl: bool,
    layer: Layer,
    alpha: f32,
}

#[derive(Default)]
struct Overlays;

type Bounds = ([u32; 5], bool);
type Slot = Arc<Mutex<Option<CachedLayer>>>;

struct CachedLayer {
    style: Style,
    base: Arc<Mesh>,
    faded: Option<(f32, Arc<Mesh>)>,
}

impl CachedLayer {
    fn at_alpha(&mut self, alpha: f32) -> Arc<Mesh> {
        if self.style.alpha == alpha {
            self.faded = None;
            return Arc::clone(&self.base);
        }
        // Skiko modulates the immutable shader with Paint.alpha. In egui
        // keep just the latest modulated mesh, reusing its positions and
        // indices unless an earlier frame still holds it. Always multiply
        // the original colors so repeated fades cannot accumulate rounding.
        let (previous, output) = self
            .faded
            .get_or_insert_with(|| (self.style.alpha, Arc::clone(&self.base)));
        if *previous != alpha {
            let vertices = &mut Arc::make_mut(output).vertices;
            for (v, original) in vertices.iter_mut().zip(&self.base.vertices) {
                v.color = original.color.gamma_multiply(alpha);
            }
            *previous = alpha;
        }
        Arc::clone(output)
    }
}

impl ComputerMut<Bounds, Slot> for Overlays {
    fn compute(&mut self, _: Bounds) -> Slot {
        // Generate the rings outside egui's memory lock. Replacing a style
        // at the same bounds does not leave a trail of animation frames.
        Slot::default()
    }
}

impl GlassSurface {
    pub(super) fn overlay(
        self,
        painter: &Painter,
        rect: Rect,
        path: &[Pos2],
        layer: Layer,
    ) -> Option<Shape> {
        self.cached_overlay(painter, rect, layer, |density, alpha| {
            layer.build(path, rect, density, alpha)
        })
    }

    fn cached_overlay(
        self,
        painter: &Painter,
        rect: Rect,
        layer: Layer,
        build: impl FnOnce(f32, f32) -> Mesh,
    ) -> Option<Shape> {
        let density = painter.pixels_per_point();
        let alpha = if layer.can_fade() { 1. } else { self.alpha };
        let build = || build(density, alpha);
        let mesh = if self.fallback_shape.is_some() {
            // A host callback can change its path without changing identity.
            let mut mesh = build();
            if self.alpha != alpha {
                for v in &mut mesh.vertices {
                    v.color = v.color.gamma_multiply(self.alpha);
                }
            }
            Arc::new(mesh)
        } else {
            let bounds = [
                rect.left(),
                rect.top(),
                rect.right(),
                rect.bottom(),
                density,
            ];
            let key = (bounds.map(f32::to_bits), matches!(layer, Layer::Stroke(..)));
            let style = Style {
                shape: self.shape,
                rtl: self.rtl.unwrap_or_default(),
                layer,
                alpha,
            };
            let slot = crate::presented::get::<Slot, Overlays, _>(painter.ctx(), key);
            let mut entry = slot.lock().unwrap_or_else(|e| e.into_inner());
            if entry.as_ref().is_some_and(|cached| cached.style != style) {
                *entry = None;
            }
            entry
                .get_or_insert_with(|| CachedLayer {
                    style,
                    base: Arc::new(build()),
                    faded: None,
                })
                .at_alpha(self.alpha)
        };
        if mesh.vertices.is_empty() {
            return None;
        }
        Some(Shape::Mesh(mesh))
    }
}

impl GlassShape {
    /// Light an existing rectangle without painting a body, clipping content
    /// or adding a hit target. Call after painting the underlying content.
    /// The outline follows this shape's extension and logical corners.
    /// Reuses the mesh while the geometry and lighting remain unchanged.
    pub fn draw_edge_stroke(
        self,
        ui: &Ui,
        rect: Rect,
        stroke: EdgeStroke,
        alpha: f32,
        blend: EdgeBlendMode,
    ) {
        if !rect.is_finite()
            || !rect.is_positive()
            || !stroke.width.is_finite()
            || stroke.width <= 0.
            || !alpha.is_finite()
            || alpha <= 0.
            || !ui.is_rect_visible(rect)
        {
            return;
        }
        let rtl = crate::controls::reading_rtl(ui);
        let surface = GlassSurface::new()
            .shape(self)
            .right_to_left(rtl)
            .surface_alpha(alpha);
        let layer = Layer::Stroke(stroke, blend);
        if let Some(edge) = surface.cached_overlay(ui.painter(), rect, layer, |density, alpha| {
            let path = self.contour(rect, rtl);
            layer.build(&path, rect, density, alpha)
        }) {
            ui.painter().add(edge);
        }
    }

    /// Draw a widget and read its edge and opacity from its final response.
    /// Returning `None` skips the opacity callback and leaves the widget alone.
    /// The widget keeps its own layout, input and clipping.
    ///
    /// ```
    /// # fn example(ui: &mut egui::Ui) {
    /// use miuix::{EdgeBlendMode, EdgeStroke, GlassShape};
    /// let dark = ui.visuals().dark_mode;
    /// let response = GlassShape::new(8.).edge_stroke_with(
    ///     ui,
    ///     egui::Button::new("Files"),
    ///     EdgeBlendMode::Plus,
    ///     |_| Some(EdgeStroke::middle(dark)),
    ///     |r| if r.is_pointer_button_down_on() { 1. } else { 0.5 },
    /// );
    /// # }
    /// ```
    pub fn edge_stroke_with(
        self,
        ui: &mut Ui,
        widget: impl Widget,
        blend: EdgeBlendMode,
        stroke: impl FnOnce(&Response) -> Option<EdgeStroke>,
        alpha: impl FnOnce(&Response) -> f32,
    ) -> Response {
        let response = ui.add(widget);
        if ui.is_rect_visible(response.rect)
            && let Some(edge) = stroke(&response)
        {
            self.draw_edge_stroke(ui, response.rect, edge, alpha(&response), blend);
        }
        response
    }
}
